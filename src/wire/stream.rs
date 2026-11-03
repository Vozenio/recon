//! Bounded transport buffers, without a limit on bytes forwarded to the browser.
use super::*;
use futures::{SinkExt, TryStreamExt};
use std::io;

type Sender = futures::channel::mpsc::Sender<Result<Vec<u8>, io::Error>>;
type Reader = Box<dyn futures::io::AsyncRead + Send + Sync + Unpin>;

pub(super) async fn send(wire: Wire) -> http_client::Result<Response<AsyncBody>> {
    let timeout = wire.timeout;
    tokio::time::timeout(timeout, start(wire))
        .await
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::TimedOut,
                "Timed out waiting for response headers",
            )
        })?
}

async fn start(wire: Wire) -> http_client::Result<Response<AsyncBody>> {
    if wire.version == Version::Http2 {
        if wire.endpoint.tls {
            let tls =
                tls_connect(&wire.endpoint, wire.verify_tls, true, wire.proxy.as_ref()).await?;
            if tls.get_ref().1.alpn_protocol() == Some(b"h2") {
                let head = h2_send_head(h2_connect(tls).await?, &wire).await?;
                return http2(head, wire.timeout, &wire.head);
            }
            return http1(
                Box::new(tls),
                &serialize_http2_as_http1(&wire.head, &wire.body),
                wire.timeout,
                true,
            )
            .await;
        }
        let tcp = connect(&wire.endpoint, wire.proxy.as_ref()).await?;
        let attempt = tokio::time::timeout(CONNECT_TIMEOUT, async {
            h2_send_head(h2_connect(tcp).await?, &wire).await
        })
        .await;
        if let Ok(Ok(head)) = attempt {
            return http2(head, wire.timeout, &wire.head);
        }
        let tcp = connect(&wire.endpoint, wire.proxy.as_ref()).await?;
        return http1(
            Box::new(tcp),
            &serialize_http2_as_http1(&wire.head, &wire.body),
            wire.timeout,
            true,
        )
        .await;
    }
    let connection = open(&wire.endpoint, wire.verify_tls, wire.proxy.as_ref()).await?;
    http1(
        connection,
        &serialize_http1(&wire.head, &wire.body),
        wire.timeout,
        false,
    )
    .await
}

fn channel() -> (Sender, Reader) {
    let (tx, rx) = futures::channel::mpsc::channel(2);
    (tx, Box::new(rx.into_async_read()))
}

async fn http1(
    connection: Box<dyn Duplex>,
    request: &[u8],
    timeout: Duration,
    downgraded: bool,
) -> http_client::Result<Response<AsyncBody>> {
    let mut reader = BufReader::new(connection);
    reader.get_mut().write_all(request).await?;
    reader.get_mut().flush().await?;
    let (version, status, mut headers) = loop {
        let head = read_http1_head(&mut reader).await?;
        if !(100..200).contains(&head.1) || head.1 == 101 {
            break head;
        }
    };
    let method = request
        .split(|byte| *byte == b' ')
        .next()
        .unwrap_or_default();
    if method == b"HEAD"
        || (100..200).contains(&status)
        || matches!(status, 204 | 304)
        || (method == b"CONNECT" && (200..300).contains(&status))
    {
        return build_response(version, status, headers, Vec::new(), downgraded);
    }
    let codings =
        crate::net::parse_transfer_codings(headers.iter().map(|(k, v)| (k.as_str(), v.as_str())))
            .map_err(|e| http_client::anyhow!(e))?;
    if version == HttpVersion::HTTP_10 && !codings.is_empty() {
        return Err(http_client::anyhow!(
            "Transfer-Encoding is not valid in an HTTP/1.0 response"
        ));
    }
    let framing = body_framing(&headers)?;
    let (mut tx, body) = channel();
    let body = decode_transfer(&codings, body, timeout)?;
    if !codings.is_empty() {
        headers.retain(|(name, _)| {
            !name.eq_ignore_ascii_case("transfer-encoding")
                && !name.eq_ignore_ascii_case("content-length")
        });
    }
    tokio::spawn(async move {
        if let Err(error) = pump_http1(&mut reader, framing, timeout, &mut tx).await {
            let _ = tx.send(Err(error)).await;
        }
    });
    build_stream_response(
        version,
        status,
        headers,
        AsyncBody::from_reader(body),
        downgraded,
    )
}

fn decode_transfer(
    codings: &[String],
    mut reader: Reader,
    timeout: Duration,
) -> http_client::Result<Reader> {
    use async_compression::futures::bufread::{BrotliDecoder, GzipDecoder};
    for (index, coding) in codings.iter().enumerate().rev() {
        if coding == "chunked" && index + 1 == codings.len() {
            continue;
        }
        reader = match coding.as_str() {
            "chunked" => chunked_reader(reader, timeout),
            "gzip" | "x-gzip" => {
                let mut decoder = GzipDecoder::new(futures::io::BufReader::new(reader));
                decoder.multiple_members(true);
                Box::new(decoder)
            }
            "deflate" => {
                // Keep the transport's existing support for both zlib and raw deflate.
                // Detection happens lazily in a separate producer, never before spawning it.
                deflate_reader(reader)
            }
            "br" => Box::new(BrotliDecoder::new(futures::io::BufReader::new(reader))),
            "zstd" => zstd_reader(reader),
            _ => {
                return Err(http_client::anyhow!(
                    "Unsupported streaming Transfer-Encoding: {coding}"
                ));
            }
        };
    }
    Ok(reader)
}

struct TokioReader(Reader);
impl AsyncRead for TokioReader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        output: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<io::Result<()>> {
        let read = std::task::ready!(futures::AsyncRead::poll_read(
            std::pin::Pin::new(&mut self.0),
            cx,
            output.initialize_unfilled()
        ))?;
        output.advance(read);
        std::task::Poll::Ready(Ok(()))
    }
}
fn chunked_reader(reader: Reader, timeout: Duration) -> Reader {
    let (mut tx, body) = channel();
    tokio::spawn(async move {
        if let Err(error) = pump_http1(
            &mut BufReader::new(TokioReader(reader)),
            Framing::Chunked,
            timeout,
            &mut tx,
        )
        .await
        {
            let _ = tx.send(Err(error)).await;
        }
    });
    body
}

struct BlockingReader(Reader);
impl io::Read for BlockingReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        futures::executor::block_on(futures::AsyncReadExt::read(&mut self.0, output))
    }
}
fn zstd_reader(reader: Reader) -> Reader {
    let (mut tx, body) = channel();
    // ruzstd's decoder is synchronous. Keep it off the transport runtime, with
    // the same bounded channels on either side and read errors preserved.
    tokio::task::spawn_blocking(move || {
        let result = (|| {
            let mut decoder = ruzstd::decoding::StreamingDecoder::new(BlockingReader(reader))
                .map_err(io::Error::other)?;
            let mut chunk = vec![0; 64 * 1024];
            loop {
                let n = io::Read::read(&mut decoder, &mut chunk)?;
                if n == 0 {
                    return Ok::<_, io::Error>(());
                }
                if futures::executor::block_on(tx.send(Ok(chunk[..n].to_vec()))).is_err() {
                    return Ok(());
                }
            }
        })();
        if let Err(error) = result {
            let _ = futures::executor::block_on(tx.send(Err(error)));
        }
    });
    body
}

fn deflate_reader(reader: Reader) -> Reader {
    let (mut tx, result) = channel();
    tokio::spawn(async move {
        let result = async {
            let mut reader = futures::io::BufReader::new(reader);
            let prefix = futures::AsyncBufReadExt::fill_buf(&mut reader).await?;
            let zlib = prefix.first().is_some_and(|b| b & 0x0f == 8);
            let mut decoder: Reader = if zlib {
                Box::new(async_compression::futures::bufread::ZlibDecoder::new(
                    reader,
                ))
            } else {
                Box::new(async_compression::futures::bufread::DeflateDecoder::new(
                    reader,
                ))
            };
            let mut chunk = vec![0; 64 * 1024];
            loop {
                let n = futures::AsyncReadExt::read(&mut decoder, &mut chunk).await?;
                if n == 0 {
                    return Ok::<_, io::Error>(());
                }
                if tx.send(Ok(chunk[..n].to_vec())).await.is_err() {
                    return Ok(());
                }
            }
        }
        .await;
        if let Err(error) = result {
            let _ = tx.send(Err(error)).await;
        }
    });
    result
}

async fn timed<T>(
    timeout: Duration,
    future: impl std::future::Future<Output = io::Result<T>>,
) -> io::Result<T> {
    tokio::time::timeout(timeout, future)
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, "Response body stopped arriving"))?
}

async fn pump_http1<S: AsyncRead + Unpin>(
    reader: &mut BufReader<S>,
    framing: Framing,
    timeout: Duration,
    tx: &mut Sender,
) -> io::Result<()> {
    let mut chunk = vec![0u8; 64 * 1024];
    let mut remaining = match framing {
        Framing::Length(n) => Some(n),
        _ => None,
    };
    loop {
        if matches!(framing, Framing::Chunked) {
            let mut line = Vec::new();
            timed(
                timeout,
                reader
                    .take((MAX_HEAD_BYTES + 1) as u64)
                    .read_until(b'\n', &mut line),
            )
            .await?;
            if line.len() > MAX_HEAD_BYTES || !line.ends_with(b"\r\n") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "Invalid or incomplete chunk header",
                ));
            }
            let size = crate::net::parse_chunk_size(&String::from_utf8_lossy(&line))
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "Empty chunk size"))?;
            if size == 0 {
                let mut seen = 0;
                loop {
                    line.clear();
                    timed(
                        timeout,
                        reader
                            .take((MAX_HEAD_BYTES + 1) as u64)
                            .read_until(b'\n', &mut line),
                    )
                    .await?;
                    seen += line.len();
                    if seen > MAX_HEAD_BYTES || !line.ends_with(b"\r\n") {
                        return Err(io::Error::new(
                            io::ErrorKind::UnexpectedEof,
                            "Invalid or incomplete chunk trailers",
                        ));
                    }
                    if line == b"\r\n" {
                        return Ok(());
                    }
                }
            }
            remaining = Some(size);
        }
        while remaining != Some(0) {
            let want = remaining.unwrap_or(chunk.len()).min(chunk.len());
            let n = timed(timeout, reader.read(&mut chunk[..want])).await?;
            if n == 0 {
                return if remaining.is_some() {
                    Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "Incomplete HTTP response body",
                    ))
                } else {
                    Ok(())
                };
            }
            if tx.send(Ok(chunk[..n].to_vec())).await.is_err() {
                return Ok(());
            }
            if let Some(left) = remaining.as_mut() {
                *left -= n;
            }
        }
        if !matches!(framing, Framing::Chunked) {
            return Ok(());
        }
        let mut crlf = [0; 2];
        timed(timeout, reader.read_exact(&mut crlf)).await?;
        if &crlf != b"\r\n" {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Invalid chunk terminator",
            ));
        }
    }
}

fn http2(
    mut head: H2Head,
    timeout: Duration,
    request_head: &str,
) -> http_client::Result<Response<AsyncBody>> {
    if request_head.split_whitespace().next() == Some("HEAD") || matches!(head.status, 204 | 304) {
        return build_response(
            HttpVersion::HTTP_2,
            head.status,
            head.headers,
            Vec::new(),
            false,
        );
    }
    let expected = crate::net::parse_content_length(
        head.headers.iter().map(|(k, v)| (k.as_str(), v.as_str())),
    )
    .map_err(|e| http_client::anyhow!(e))?;
    let (mut tx, body) = channel();
    tokio::spawn(async move {
        let result = async {
            let mut total = 0usize;
            loop {
                let data = tokio::time::timeout(timeout, head.recv.data())
                    .await
                    .map_err(|_| {
                        io::Error::new(io::ErrorKind::TimedOut, "Response body stopped arriving")
                    })?;
                let Some(data) = data else {
                    break;
                };
                let data = data.map_err(io::Error::other)?;
                total = total
                    .checked_add(data.len())
                    .ok_or_else(|| io::Error::other("Response size overflow"))?;
                if tx.send(Ok(data.to_vec())).await.is_err() {
                    return Ok(());
                }
                head.recv
                    .flow_control()
                    .release_capacity(data.len())
                    .map_err(io::Error::other)?;
            }
            if expected.is_some_and(|n| n != total) {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Incomplete HTTP/2 response body",
                ));
            }
            Ok::<_, io::Error>(())
        }
        .await;
        if let Err(error) = result {
            let _ = tx.send(Err(error)).await;
        }
    });
    build_stream_response(
        HttpVersion::HTTP_2,
        head.status,
        head.headers,
        AsyncBody::from_reader(body),
        false,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn streaming_preserves_deflate_zstd_and_nested_chunked_transfer_decoding() {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let plain = b"the complete transfer payload";
            let mut zlib =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            zlib.write_all(plain).unwrap();
            let mut deflate =
                flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
            deflate.write_all(plain).unwrap();
            let chunked = format!(
                "{:x}\r\n{}\r\n0\r\n\r\n",
                plain.len(),
                String::from_utf8_lossy(plain)
            );
            let mut gzip =
                flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
            gzip.write_all(chunked.as_bytes()).unwrap();
            let zstd = ruzstd::encoding::compress_to_vec(
                plain.as_slice(),
                ruzstd::encoding::CompressionLevel::Fastest,
            );
            for (coding, data) in [
                ("deflate", zlib.finish().unwrap()),
                ("deflate", deflate.finish().unwrap()),
                ("chunked, gzip", gzip.finish().unwrap()),
                ("zstd", zstd),
            ] {
                let (client, mut server) = tokio::io::duplex(1024);
                let mut reply = format!(
                    "HTTP/1.1 200 OK\r\nTransfer-Encoding: {coding}\r\nConnection: close\r\n\r\n"
                )
                .into_bytes();
                reply.extend(data);
                let request = b"GET /fixture HTTP/1.1\r\nHost: fixture\r\n\r\n";
                tokio::spawn(async move {
                    let mut received = vec![0; request.len()];
                    server.read_exact(&mut received).await.unwrap();
                    assert_eq!(received.as_slice(), request);
                    server.write_all(&reply).await.unwrap();
                });
                let response = http1(Box::new(client), request, Duration::from_secs(5), false)
                    .await
                    .unwrap();
                let mut result = Vec::new();
                futures::AsyncReadExt::read_to_end(&mut response.into_body(), &mut result)
                    .await
                    .unwrap();
                assert_eq!(result, plain, "{coding}");
            }
        });
    }
}
