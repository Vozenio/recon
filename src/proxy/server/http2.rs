//! HTTP/2 on a decrypted tunnel: each stream is translated to the request text the rest of the
//! proxy handles, and its response is streamed back through a bounded pipe.
use super::*;

pub(super) async fn serve_h2<S>(io: S, shared: Arc<Shared>, host: String) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // Each stream buffers its own request body, so bound how many one connection may open.
    let mut connection = h2::server::Builder::new()
        .max_concurrent_streams(32)
        .handshake::<_, Bytes>(io)
        .await
        .map_err(|error| std::io::Error::other(format!("HTTP/2 handshake failed: {error}")))?;
    while let Some(result) = connection.accept().await {
        let (request, respond) = result
            .map_err(|error| std::io::Error::other(format!("HTTP/2 stream failed: {error}")))?;
        let shared = shared.clone();
        let host = host.clone();
        tokio::spawn(async move {
            let _ = handle_h2_stream(request, respond, shared, host).await;
        });
    }
    Ok(())
}

pub(super) async fn handle_h2_stream(
    mut request: http_client::http::Request<h2::RecvStream>,
    mut respond: h2::server::SendResponse<Bytes>,
    shared: Arc<Shared>,
    host: String,
) -> std::io::Result<()> {
    if request.method() == http_client::http::Method::CONNECT {
        respond.send_reset(h2::Reason::PROTOCOL_ERROR);
        return Ok(());
    }
    let mut body = Vec::new();
    while let Some(chunk) = request.body_mut().data().await {
        let chunk = chunk.map_err(|error| {
            std::io::Error::other(format!("HTTP/2 request body failed: {error}"))
        })?;
        if body.len() + chunk.len() > MAX_REQUEST_BYTES {
            respond.send_reset(h2::Reason::ENHANCE_YOUR_CALM);
            return Ok(());
        }
        body.extend_from_slice(&chunk);
        let _ = request
            .body_mut()
            .flow_control()
            .release_capacity(chunk.len());
    }
    let raw = h2_request_text(&request, &body, &host)?;
    // The exchange writes its response into one end of a bounded pipe while this task forwards the
    // other end to the client, so a large download is paced by the client's window, not held whole.
    let (near, far) = tokio::io::duplex(H2_PIPE_BYTES);
    let exchange_side = async {
        let mut wire = Wire::new(H2Pipe::new(raw, near));
        let head = wire
            .head()
            .await?
            .ok_or_else(|| std::io::Error::other("HTTP/2 request has no head"))?;
        exchange(&mut wire, &shared, Some(&host), true, head)
            .await
            .map(|_| ())
        // Dropping the wire closes the pipe, which ends the response.
    };
    let (exchanged, sent) = tokio::join!(exchange_side, stream_h2_response(&mut respond, far));
    let finished = sent?;
    match (exchanged, finished) {
        (Ok(()), Some(mut send)) => send.send_data(Bytes::new(), true).map_err(|error| {
            std::io::Error::other(format!("HTTP/2 response body failed: {error}"))
        }),
        // The exchange failed part-way: a reset tells the client the body is incomplete, where an
        // orderly end would pass a cut-off download off as whole.
        (Err(error), Some(mut send)) => {
            send.send_reset(h2::Reason::INTERNAL_ERROR);
            Err(error)
        }
        (Err(error), None) => Err(error),
        (Ok(()), None) => Ok(()),
    }
}

pub(super) fn h2_request_text(
    request: &http_client::http::Request<h2::RecvStream>,
    body: &[u8],
    secure_host: &str,
) -> std::io::Result<Vec<u8>> {
    let authority = request
        .uri()
        .authority()
        .map(|value| value.as_str())
        .unwrap_or(secure_host);
    let target = request
        .uri()
        .path_and_query()
        .map(|value| value.as_str())
        .unwrap_or("/");
    let mut text = format!(
        "{} {target} HTTP/2\r\nHost: {authority}\r\n",
        request.method()
    );
    for (name, value) in request.headers() {
        if name.as_str().eq_ignore_ascii_case("host")
            || HOP_BY_HOP.contains(&name.as_str())
            || name.as_str().eq_ignore_ascii_case("content-length")
        {
            continue;
        }
        let value = value
            .to_str()
            .map_err(|_| std::io::Error::other("HTTP/2 header is not valid UTF-8"))?;
        text.push_str(name.as_str());
        text.push_str(": ");
        text.push_str(value);
        text.push_str("\r\n");
    }
    if !body.is_empty() {
        text.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    text.push_str("\r\n");
    let mut raw = text.into_bytes();
    raw.extend_from_slice(body);
    Ok(raw)
}

pub(super) const H2_PIPE_BYTES: usize = 256 * 1024;

pub(super) async fn stream_h2_response(
    respond: &mut h2::server::SendResponse<Bytes>,
    mut pipe: tokio::io::DuplexStream,
) -> std::io::Result<Option<h2::SendStream<Bytes>>> {
    use tokio::io::AsyncReadExt;
    let mut received = Vec::new();
    let mut chunk = vec![0u8; 64 * 1024];
    let (head_end, separator) = loop {
        if let Some(split) = message_split(&received) {
            break split;
        }
        let read = pipe.read(&mut chunk).await?;
        if read == 0 || received.len() > MAX_HEAD_BYTES {
            respond.send_reset(h2::Reason::INTERNAL_ERROR);
            return Ok(None);
        }
        received.extend_from_slice(&chunk[..read]);
    };
    let head = String::from_utf8_lossy(&received[..head_end]).into_owned();
    let mut lines = head.lines();
    let status = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(502);
    let mut response = http_client::http::Response::builder().status(status);
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let lower_name = name.to_ascii_lowercase();
        if HOP_BY_HOP.contains(&lower_name.as_str()) {
            continue;
        }
        response = response.header(name, value.trim());
    }
    let response = response
        .body(())
        .map_err(|error| std::io::Error::other(format!("invalid HTTP/2 response: {error}")))?;
    let mut send = respond
        .send_response(response, false)
        .map_err(|error| std::io::Error::other(format!("HTTP/2 response failed: {error}")))?;
    let mut pending = Bytes::copy_from_slice(&received[head_end + separator..]);
    loop {
        while !pending.is_empty() {
            send.reserve_capacity(pending.len().min(H2_PIPE_BYTES));
            let granted = match std::future::poll_fn(|cx| send.poll_capacity(cx)).await {
                Some(Ok(granted)) => granted,
                // The client reset the stream or went away; the pipe closing stops the exchange.
                _ => return Ok(None),
            };
            let part = pending.split_to(granted.min(pending.len()));
            send.send_data(part, false).map_err(|error| {
                std::io::Error::other(format!("HTTP/2 response body failed: {error}"))
            })?;
        }
        let read = pipe.read(&mut chunk).await?;
        if read == 0 {
            break;
        }
        pending = Bytes::copy_from_slice(&chunk[..read]);
    }
    Ok(Some(send))
}

/// The request side reads from bytes already buffered; the response side writes into a bounded pipe.
pub(super) struct H2Pipe {
    input: Vec<u8>,
    input_at: usize,
    output: tokio::io::DuplexStream,
}
impl H2Pipe {
    fn new(input: Vec<u8>, output: tokio::io::DuplexStream) -> Self {
        Self {
            input,
            input_at: 0,
            output,
        }
    }
}
impl AsyncRead for H2Pipe {
    fn poll_read(
        mut self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let remaining = self.input.len().saturating_sub(self.input_at);
        let count = remaining.min(buffer.remaining());
        if count > 0 {
            buffer.put_slice(&self.input[self.input_at..self.input_at + count]);
            self.input_at += count;
        }
        Poll::Ready(Ok(()))
    }
}
impl AsyncWrite for H2Pipe {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.output).poll_write(cx, bytes)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.output).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.output).poll_shutdown(cx)
    }
}
