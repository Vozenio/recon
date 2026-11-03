//! The byte layer under an exchange: a buffered stream that reads heads and bodies by their
//! framing, and a stream that replays bytes already read.
use super::*;

pub(super) struct Wire<S> {
    pub(super) stream: S,
    pub(super) buffered: Vec<u8>,
}
impl<S: AsyncRead + AsyncWrite + Unpin> Wire<S> {
    pub(super) fn new(stream: S) -> Self {
        Self {
            stream,
            buffered: Vec::new(),
        }
    }
    pub(super) fn into_parts(self) -> (S, Vec<u8>) {
        (self.stream, self.buffered)
    }
    pub(super) async fn head(&mut self) -> std::io::Result<Option<Vec<u8>>> {
        let mut started: Option<Instant> = (!self.buffered.is_empty()).then(Instant::now);
        loop {
            if let Some(end) = head_end(&self.buffered) {
                return Ok(Some(self.take(end)));
            }
            if self.buffered.len() > MAX_HEAD_BYTES {
                return Err(std::io::Error::other(
                    "the request head is larger than 64 KiB",
                ));
            }
            if started.is_some_and(|at| at.elapsed() > HEAD_DEADLINE) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the request head did not arrive within 30 seconds",
                ));
            }
            if self.fill().await? == 0 {
                return if self.buffered.is_empty() {
                    Ok(None)
                } else {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "the connection ended part-way through a request",
                    ))
                };
            }
            if started.is_none() && !self.buffered.is_empty() {
                started = Some(Instant::now());
            }
        }
    }
    pub(super) async fn body(&mut self, head: &str) -> std::io::Result<Vec<u8>> {
        let (length, chunked) = request_body_framing(head)?;
        if chunked {
            let body = self.chunked().await?;
            let codings = crate::net::parse_transfer_codings(request_fields(head))
                .map_err(std::io::Error::other)?;
            return crate::wire::decode_transfer_body(&codings, body, MAX_REQUEST_BYTES)
                .await
                .map_err(std::io::Error::other);
        }
        if length > MAX_REQUEST_BYTES {
            return Err(too_large("request body"));
        }
        self.exactly(length).await
    }
    pub(super) async fn chunked(&mut self) -> std::io::Result<Vec<u8>> {
        let mut body = Vec::new();
        loop {
            let line = self.line().await?;
            let size = match crate::net::parse_chunk_size(&line) {
                Ok(Some(size)) => size,
                Ok(None) | Err(_) => {
                    return Err(std::io::Error::other(format!(
                        "`{line}` is not a chunk size"
                    )));
                }
            };
            if size == 0 {
                while !self.line().await?.trim().is_empty() {}
                return Ok(body);
            }
            if body
                .len()
                .checked_add(size)
                .is_none_or(|total| total > MAX_REQUEST_BYTES)
            {
                return Err(too_large("request body"));
            }
            let chunk = self.exactly(size + 2).await?;
            if &chunk[size..] != b"\r\n" {
                return Err(std::io::Error::other("a chunk was not terminated by CRLF"));
            }
            body.extend_from_slice(&chunk[..size]);
        }
    }
    async fn line(&mut self) -> std::io::Result<String> {
        loop {
            if let Some(at) = self.buffered.iter().position(|byte| *byte == b'\n') {
                let line = self.take(at + 1);
                return Ok(String::from_utf8_lossy(&line).trim_end().to_string());
            }
            if self.buffered.len() > MAX_HEAD_BYTES {
                return Err(std::io::Error::other("a chunk header is absurdly long"));
            }
            if self.fill().await? == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the connection ended part-way through a chunked body",
                ));
            }
        }
    }
    async fn exactly(&mut self, count: usize) -> std::io::Result<Vec<u8>> {
        while self.buffered.len() < count {
            if self.fill().await? == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the connection ended part-way through a body",
                ));
            }
        }
        Ok(self.take(count))
    }
    async fn fill(&mut self) -> std::io::Result<usize> {
        let mut chunk = [0u8; 8192];
        let read = match tokio::time::timeout(READ_TIMEOUT, self.stream.read(&mut chunk)).await {
            Ok(read) => read?,
            Err(_) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    "the client sent nothing for 60 seconds",
                ));
            }
        };
        self.buffered.extend_from_slice(&chunk[..read]);
        Ok(read)
    }
    fn take(&mut self, count: usize) -> Vec<u8> {
        let rest = self.buffered.split_off(count);
        std::mem::replace(&mut self.buffered, rest)
    }
    pub(super) async fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.stream.write_all(bytes).await?;
        self.stream.flush().await
    }
    pub(super) async fn shutdown(&mut self) -> std::io::Result<()> {
        self.stream.shutdown().await
    }
    pub(super) async fn pipe(
        &mut self,
        mut tail: AsyncBody,
        total: &mut usize,
    ) -> std::io::Result<()> {
        let mut chunk = vec![0u8; 64 * 1024];
        loop {
            let read = tail.read(&mut chunk).await?;
            if read == 0 {
                break;
            }
            self.stream.write_all(&chunk[..read]).await?;
            *total += read;
        }
        self.stream.flush().await?;
        Ok(())
    }
}

pub(super) fn request_fields(head: &str) -> impl Iterator<Item = (&str, &str)> {
    head.lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim(), value.trim()))
}

pub(super) fn request_body_framing(head: &str) -> std::io::Result<(usize, bool)> {
    let codings =
        crate::net::parse_transfer_codings(request_fields(head)).map_err(std::io::Error::other)?;
    if let Some(last) = codings.last() {
        if head
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(2))
            == Some("HTTP/1.0")
        {
            return Err(std::io::Error::other(
                "Transfer-Encoding is not valid in an HTTP/1.0 request",
            ));
        }
        if last != "chunked" {
            return Err(std::io::Error::other(
                "The final request Transfer-Encoding must be chunked",
            ));
        }
        return Ok((0, true));
    }
    let length = crate::net::parse_content_length(request_fields(head))
        .map_err(std::io::Error::other)?
        .unwrap_or(0);
    Ok((length, false))
}
pub(super) fn head_end(buffered: &[u8]) -> Option<usize> {
    let crlf = buffered
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| at + 4);
    let lf = buffered
        .windows(2)
        .position(|window| window == b"\n\n")
        .map(|at| at + 2);
    match (crlf, lf) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}
pub(super) struct Replay<S> {
    inner: S,
    pending: Vec<u8>,
    at: usize,
}
impl<S> Replay<S> {
    pub(super) fn new(inner: S, pending: Vec<u8>) -> Self {
        Self {
            inner,
            pending,
            at: 0,
        }
    }
}
impl<S: AsyncRead + Unpin> AsyncRead for Replay<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        if this.at < this.pending.len() {
            let take = (this.pending.len() - this.at).min(buf.remaining());
            buf.put_slice(&this.pending[this.at..this.at + take]);
            this.at += take;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut this.inner).poll_read(cx, buf)
    }
}
impl<S: AsyncWrite + Unpin> AsyncWrite for Replay<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}
