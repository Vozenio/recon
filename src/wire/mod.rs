use crate::net::NetworkClient;
use bytes::Bytes;
use futures::FutureExt;
use http_client::http::{
    HeaderName, HeaderValue, Method, Request as HttpRequest, StatusCode, Uri,
    Version as HttpVersion,
};
use http_client::{AsyncBody, HttpClient, Request, Response, Url};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HEAD_BYTES: usize = 256 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    Http11,
    Http2,
}

pub fn request_version(raw: &str) -> Version {
    let token = raw
        .lines()
        .next()
        .unwrap_or("")
        .split_whitespace()
        .nth(2)
        .unwrap_or("");
    if token.eq_ignore_ascii_case("HTTP/2") || token.eq_ignore_ascii_case("HTTP/2.0") {
        Version::Http2
    } else {
        Version::Http11
    }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub tls: bool,
}

impl Endpoint {
    pub fn from_url(url: &str) -> Result<Self, String> {
        let uri = url
            .parse::<Uri>()
            .map_err(|error| format!("invalid URL `{url}`: {error}"))?;
        let host = uri
            .host()
            .ok_or_else(|| format!("the URL `{url}` has no host to connect to"))?
            .to_string();
        let tls = uri.scheme_str() != Some("http");
        let port = uri.port_u16().unwrap_or(if tls { 443 } else { 80 });
        Ok(Self { host, port, tls })
    }
    fn bare_host(&self) -> &str {
        self.host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or(&self.host)
    }
}

#[derive(Clone)]
pub struct Wire {
    pub head: String,
    pub body: Vec<u8>,
    pub version: Version,
    pub endpoint: Endpoint,
    pub verify_tls: bool,
    pub proxy: Option<Proxy>,
    pub timeout: Duration,
    pub limit: usize,
}

#[derive(Clone, Debug)]
pub struct Proxy {
    pub host: String,
    pub port: u16,
}

impl Proxy {
    pub fn parse(setting: &str) -> Option<Self> {
        let setting = setting.trim();
        if setting.is_empty() {
            return None;
        }
        let rest = setting
            .split_once("://")
            .map(|(_, rest)| rest)
            .unwrap_or(setting);
        let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        let authority = authority
            .rsplit_once('@')
            .map(|(_, a)| a)
            .unwrap_or(authority);
        let (host, port) = authority.rsplit_once(':')?;
        let host = host.trim_matches(['[', ']']);
        if host.is_empty() {
            return None;
        }
        Some(Self {
            host: host.to_string(),
            port: port.trim().parse::<u16>().ok().filter(|port| *port > 0)?,
        })
    }
}

#[derive(Clone, Copy)]
pub struct Downgraded;

/// Proxy forwards the entire body; its history capture limit is independent.
#[derive(Clone, Copy)]
pub struct StreamResponse;

mod stream;

pub struct Client {
    inner: NetworkClient,
}

impl Client {
    pub fn new() -> http_client::Result<Self> {
        Ok(Self {
            inner: NetworkClient::new()?,
        })
    }
}

impl HttpClient for Client {
    fn user_agent(&self) -> Option<&HeaderValue> {
        self.inner.user_agent()
    }
    fn proxy(&self) -> Option<&Url> {
        self.inner.proxy()
    }
    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> futures::future::BoxFuture<'static, http_client::Result<Response<AsyncBody>>> {
        let Some(wire) = request.extensions().get::<Wire>().cloned() else {
            return self.inner.send(request);
        };
        let handle = crate::net::background().handle().clone();
        let streaming = request.extensions().get::<StreamResponse>().is_some();
        async move {
            handle
                .spawn(async move {
                    if streaming {
                        stream::send(wire).await
                    } else {
                        send(wire).await
                    }
                })
                .await?
        }
        .boxed()
    }
}

pub async fn send(wire: Wire) -> http_client::Result<Response<AsyncBody>> {
    let timeout = wire.timeout;
    let attempt = async move {
        match wire.version {
            Version::Http11 => send_http1(wire).await,
            Version::Http2 => send_http2(wire).await,
        }
    };
    match tokio::time::timeout(timeout, attempt).await {
        Ok(result) => result,
        Err(_elapsed) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!("the request timed out after {} seconds", timeout.as_secs()),
        )
        .into()),
    }
}

pub trait Duplex: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send> Duplex for T {}

pub async fn open(
    endpoint: &Endpoint,
    verify_tls: bool,
    proxy: Option<&Proxy>,
) -> http_client::Result<Box<dyn Duplex>> {
    if endpoint.tls {
        Ok(Box::new(
            tls_connect(endpoint, verify_tls, false, proxy).await?,
        ))
    } else {
        Ok(Box::new(connect(endpoint, proxy).await?))
    }
}

async fn connect(endpoint: &Endpoint, proxy: Option<&Proxy>) -> http_client::Result<TcpStream> {
    match proxy {
        Some(proxy) => connect_via_proxy(endpoint, proxy).await,
        None => connect_direct(endpoint.bare_host(), endpoint.port, &endpoint.host).await,
    }
}

async fn connect_direct(host: &str, port: u16, display: &str) -> http_client::Result<TcpStream> {
    let target = (host.to_string(), port);
    match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(target)).await {
        Ok(result) => Ok(result?),
        Err(_elapsed) => Err(std::io::Error::new(
            std::io::ErrorKind::TimedOut,
            format!(
                "connecting to {display}:{port} timed out after {} seconds",
                CONNECT_TIMEOUT.as_secs()
            ),
        )
        .into()),
    }
}

async fn connect_via_proxy(endpoint: &Endpoint, proxy: &Proxy) -> http_client::Result<TcpStream> {
    let mut stream = connect_direct(&proxy.host, proxy.port, &proxy.host).await?;
    // `host` keeps an IPv6 literal in its brackets, which CONNECT requires.
    let authority = format!("{}:{}", endpoint.host, endpoint.port);
    let request = format!(
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\nProxy-Connection: keep-alive\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await?;
    stream.flush().await?;
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).await? == 0 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                format!(
                    "the proxy at {}:{} closed before answering CONNECT",
                    proxy.host, proxy.port
                ),
            )
            .into());
        }
        head.push(byte[0]);
        if head.len() > MAX_HEAD_BYTES {
            return Err(http_client::anyhow!(
                "the proxy's CONNECT response head is larger than 256 KiB"
            ));
        }
    }
    let status_line = String::from_utf8_lossy(&head);
    let status_line = status_line.lines().next().unwrap_or("");
    let status = status_line.split_whitespace().nth(1).unwrap_or("");
    if !status.starts_with('2') {
        return Err(http_client::anyhow!(
            "the proxy at {}:{} refused CONNECT to {authority}: {}",
            proxy.host,
            proxy.port,
            status_line.trim()
        ));
    }
    Ok(stream)
}

async fn send_http1(wire: Wire) -> http_client::Result<Response<AsyncBody>> {
    let bytes = serialize_http1(&wire.head, &wire.body);
    if wire.endpoint.tls {
        let tls = tls_connect(&wire.endpoint, wire.verify_tls, false, wire.proxy.as_ref()).await?;
        http1_exchange(tls, &bytes, wire.limit, false).await
    } else {
        let tcp = connect(&wire.endpoint, wire.proxy.as_ref()).await?;
        http1_exchange(tcp, &bytes, wire.limit, false).await
    }
}

async fn send_http2(wire: Wire) -> http_client::Result<Response<AsyncBody>> {
    if wire.endpoint.tls {
        let tls = tls_connect(&wire.endpoint, wire.verify_tls, true, wire.proxy.as_ref()).await?;
        let took_h2 = tls.get_ref().1.alpn_protocol() == Some(b"h2");
        if took_h2 {
            let sender = h2_connect(tls).await?;
            let head = h2_send_head(sender, &wire).await?;
            h2_read_body(head, wire.limit, false).await
        } else {
            let bytes = serialize_http2_as_http1(&wire.head, &wire.body);
            http1_exchange(tls, &bytes, wire.limit, true).await
        }
    } else {
        // Decide the protocol first, on a connection that carries no request: once the real
        // request has been sent, a slow answer must not be mistaken for a server that does not
        // speak HTTP/2 and have the request sent a second time.
        let probe = connect(&wire.endpoint, wire.proxy.as_ref()).await?;
        if speaks_h2c(probe).await {
            let tcp = connect(&wire.endpoint, wire.proxy.as_ref()).await?;
            let sender = h2_connect(tcp).await?;
            let head = h2_send_head(sender, &wire).await?;
            h2_read_body(head, wire.limit, false).await
        } else {
            let bytes = serialize_http2_as_http1(&wire.head, &wire.body);
            let tcp = connect(&wire.endpoint, wire.proxy.as_ref()).await?;
            http1_exchange(tcp, &bytes, wire.limit, true).await
        }
    }
}

/// How long a cleartext server has to answer the HTTP/2 preface before it is taken for HTTP/1.1.
const H2C_PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// Whether the server on `tcp` speaks HTTP/2 without TLS: it answers the client preface with its
/// own SETTINGS frame, where an HTTP/1.1 server answers with an error, closes, or stays silent.
async fn speaks_h2c(mut tcp: TcpStream) -> bool {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    const PREFACE: &[u8] = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
    const EMPTY_SETTINGS: [u8; 9] = [0, 0, 0, 4, 0, 0, 0, 0, 0];
    let probe = async {
        tcp.write_all(PREFACE).await.ok()?;
        tcp.write_all(&EMPTY_SETTINGS).await.ok()?;
        let mut frame = [0u8; 9];
        tcp.read_exact(&mut frame).await.ok()?;
        Some(frame[3] == 4)
    };
    tokio::time::timeout(H2C_PROBE_TIMEOUT, probe)
        .await
        .ok()
        .flatten()
        .unwrap_or(false)
}

fn serialize_http1(head: &str, body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(head.len() + body.len() + 4);
    for line in head.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        out.extend_from_slice(line.as_bytes());
        out.extend_from_slice(b"\r\n");
    }
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(body);
    out
}

fn serialize_http2_as_http1(head: &str, body: &[u8]) -> Vec<u8> {
    let joined = crate::format::join_request_cookies(head);
    let mut lines = joined.lines();
    let first = lines.next().unwrap_or_default();
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let mut converted = format!("{method} {target} HTTP/1.1");
    for line in lines {
        converted.push('\n');
        converted.push_str(line);
    }
    serialize_http1(&converted, body)
}

async fn http1_exchange<S>(
    stream: S,
    request: &[u8],
    limit: usize,
    downgraded: bool,
) -> http_client::Result<Response<AsyncBody>>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut reader = BufReader::new(stream);
    reader.get_mut().write_all(request).await?;
    reader.get_mut().flush().await?;
    let (version, status, mut headers) = loop {
        let response = read_http1_head(&mut reader).await?;
        if !(100..200).contains(&response.1) || response.1 == 101 {
            break response;
        }
    };
    let method = request
        .split(|byte| *byte == b' ')
        .next()
        .unwrap_or_default();
    let bodyless = method == b"HEAD"
        || (100..200).contains(&status)
        || matches!(status, 204 | 304)
        || (method == b"CONNECT" && (200..300).contains(&status));
    let body = if bodyless {
        Vec::new()
    } else {
        let codings = crate::net::parse_transfer_codings(
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_str())),
        )
        .map_err(|error| http_client::anyhow!(error))?;
        if version == HttpVersion::HTTP_10 && !codings.is_empty() {
            return Err(http_client::anyhow!(
                "Transfer-Encoding is not valid in an HTTP/1.0 response"
            ));
        }
        let framing = body_framing(&headers)?;
        let body = read_http1_body(&mut reader, framing, limit).await?;
        let body = decode_transfer_body(&codings, body, limit).await?;
        if !codings.is_empty() {
            headers.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("transfer-encoding")
                    && !name.eq_ignore_ascii_case("content-length")
            });
            headers.push(("Content-Length".into(), body.len().to_string()));
        }
        body
    };
    build_response(version, status, headers, body, downgraded)
}

async fn read_http1_head<S>(
    reader: &mut BufReader<S>,
) -> http_client::Result<(HttpVersion, u16, Vec<(String, String)>)>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let mut lines: Vec<String> = Vec::new();
    let mut seen = 0usize;
    loop {
        let mut line = Vec::new();
        let read = reader.read_until(b'\n', &mut line).await?;
        if read == 0 {
            if lines.is_empty() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "the server closed the connection before sending a response",
                )
                .into());
            }
            return Err(incomplete_response(
                "the response headers ended before the empty line",
            ));
        }
        seen += read;
        if seen > MAX_HEAD_BYTES {
            return Err(http_client::anyhow!(
                "the response head is larger than 256 KiB"
            ));
        }
        if !line.ends_with(b"\n") {
            return Err(incomplete_response(
                "a response header line was not terminated",
            ));
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            break;
        }
        lines.push(text.to_string());
    }
    let status_line = lines
        .first()
        .ok_or_else(|| http_client::anyhow!("the response had no status line"))?;
    let (version, status) = parse_status_line(status_line)
        .ok_or_else(|| http_client::anyhow!("`{status_line}` is not an HTTP status line"))?;
    let mut headers = Vec::new();
    for line in &lines[1..] {
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_string(), value.trim().to_string()));
        }
    }
    Ok((version, status, headers))
}

enum Framing {
    Chunked,
    Length(usize),
    ToEnd,
}

fn body_framing(headers: &[(String, String)]) -> http_client::Result<Framing> {
    let fields = || {
        headers
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
    };
    let codings = crate::net::parse_transfer_codings(fields())
        .map_err(|error| http_client::anyhow!(error))?;
    if let Some(last) = codings.last() {
        return Ok(if last == "chunked" {
            Framing::Chunked
        } else {
            Framing::ToEnd
        });
    }
    Ok(
        match crate::net::parse_content_length(fields())
            .map_err(|error| http_client::anyhow!(error))?
        {
            Some(length) => Framing::Length(length),
            None => Framing::ToEnd,
        },
    )
}

fn incomplete_response(reason: &str) -> crate::net::Failure {
    std::io::Error::new(
        std::io::ErrorKind::UnexpectedEof,
        format!("Incomplete HTTP response: {reason}"),
    )
    .into()
}

async fn read_http1_body<S>(
    reader: &mut BufReader<S>,
    framing: Framing,
    limit: usize,
) -> http_client::Result<Vec<u8>>
where
    S: AsyncRead + Unpin,
{
    let mut body = Vec::new();
    match framing {
        Framing::Length(length) => {
            let want = length.min(limit) as u64;
            reader.take(want).read_to_end(&mut body).await?;
            if body.len() < want as usize {
                return Err(incomplete_response(&format!(
                    "expected {want} body bytes, received {}",
                    body.len()
                )));
            }
        }
        Framing::ToEnd => {
            reader.take(limit as u64).read_to_end(&mut body).await?;
        }
        Framing::Chunked => loop {
            let mut line = Vec::new();
            if reader.read_until(b'\n', &mut line).await? == 0 {
                return Err(incomplete_response(
                    "the terminating zero-sized chunk is missing",
                ));
            }
            if line.len() > MAX_HEAD_BYTES {
                return Err(http_client::anyhow!(
                    "the chunk header is larger than 256 KiB"
                ));
            }
            if !line.ends_with(b"\r\n") {
                return Err(incomplete_response(
                    "a chunk header was not terminated by CRLF",
                ));
            }
            let header = String::from_utf8_lossy(&line);
            let size = match crate::net::parse_chunk_size(&header) {
                Ok(Some(size)) => size,
                Ok(None) => return Err(http_client::anyhow!("the chunk size is empty")),
                Err(message) => return Err(http_client::anyhow!(message)),
            };
            if size == 0 {
                let mut seen = 0;
                loop {
                    let mut trailer = Vec::new();
                    if reader.read_until(b'\n', &mut trailer).await? == 0 {
                        return Err(incomplete_response(
                            "the chunked trailer section was not terminated",
                        ));
                    }
                    seen += trailer.len();
                    if seen > MAX_HEAD_BYTES {
                        return Err(http_client::anyhow!(
                            "the trailer section is larger than 256 KiB"
                        ));
                    }
                    if !trailer.ends_with(b"\r\n") {
                        return Err(incomplete_response(
                            "a trailer line was not terminated by CRLF",
                        ));
                    }
                    if trailer == b"\r\n" {
                        break;
                    }
                }
                break;
            }
            if body.len() >= limit {
                break;
            }
            let take = size.min(limit - body.len());
            let mut chunk = vec![0u8; take];
            reader.read_exact(&mut chunk).await.map_err(|error| {
                if error.kind() == std::io::ErrorKind::UnexpectedEof {
                    incomplete_response("the connection ended inside a chunk")
                } else {
                    error.into()
                }
            })?;
            body.extend_from_slice(&chunk);
            if take < size {
                break;
            }
            let mut crlf = [0u8; 2];
            reader
                .read_exact(&mut crlf)
                .await
                .map_err(|_| incomplete_response("a chunk terminator is missing"))?;
            if &crlf != b"\r\n" {
                return Err(http_client::anyhow!("a chunk was not terminated by CRLF"));
            }
            if body.len() == limit {
                break;
            }
        },
    }
    Ok(body)
}

/// Decode remaining transfer codings in reverse order. A final `chunked` coding
/// has already been removed while reading the framed body from the connection.
pub(crate) async fn decode_transfer_body(
    codings: &[String],
    mut body: Vec<u8>,
    limit: usize,
) -> http_client::Result<Vec<u8>> {
    for (index, coding) in codings.iter().enumerate().rev() {
        if coding == "chunked" {
            if index + 1 != codings.len() {
                body = read_http1_body(
                    &mut BufReader::new(body.as_slice()),
                    Framing::Chunked,
                    limit,
                )
                .await?;
            }
        } else {
            body = crate::codec::decode(coding, &body, limit).map_err(|error| {
                http_client::anyhow!("Could not decode Transfer-Encoding: {error}")
            })?;
        }
    }
    Ok(body)
}

async fn h2_connect<S>(io: S) -> http_client::Result<h2::client::SendRequest<Bytes>>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (sender, connection) = h2::client::handshake(io).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    Ok(sender)
}

struct H2Head {
    status: u16,
    headers: Vec<(String, String)>,
    recv: h2::RecvStream,
}

async fn h2_send_head(
    sender: h2::client::SendRequest<Bytes>,
    wire: &Wire,
) -> http_client::Result<H2Head> {
    let request = build_http2_request(wire)?;
    let has_body = !wire.body.is_empty();
    let mut sender = sender.ready().await?;
    let (response, mut send_stream) = sender.send_request(request, !has_body)?;
    if has_body {
        send_stream.send_data(Bytes::from(wire.body.clone()), true)?;
    }
    let response = response.await?;
    let status = response.status().as_u16();
    let mut headers = Vec::new();
    for (name, value) in response.headers() {
        headers.push((
            name.as_str().to_string(),
            String::from_utf8_lossy(value.as_bytes()).to_string(),
        ));
    }
    Ok(H2Head {
        status,
        headers,
        recv: response.into_body(),
    })
}

async fn h2_read_body(
    mut head: H2Head,
    limit: usize,
    downgraded: bool,
) -> http_client::Result<Response<AsyncBody>> {
    let mut body = Vec::new();
    while let Some(chunk) = head.recv.data().await {
        let chunk = chunk?;
        let len = chunk.len();
        if body.len() < limit {
            let room = limit - body.len();
            body.extend_from_slice(&chunk[..room.min(chunk.len())]);
        }
        let _ = head.recv.flow_control().release_capacity(len);
        if body.len() >= limit {
            break;
        }
    }
    build_response(
        HttpVersion::HTTP_2,
        head.status,
        head.headers,
        body,
        downgraded,
    )
}

fn build_http2_request(wire: &Wire) -> http_client::Result<HttpRequest<()>> {
    let (method, target, _version) = parse_request_line(&wire.head)
        .ok_or_else(|| http_client::anyhow!("the request line is missing or malformed"))?;
    let headers = head_headers(&wire.head);
    let authority = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.clone())
        .unwrap_or_else(|| {
            if wire.endpoint.port == if wire.endpoint.tls { 443 } else { 80 } {
                wire.endpoint.host.clone()
            } else {
                format!("{}:{}", wire.endpoint.host, wire.endpoint.port)
            }
        });
    let scheme = if wire.endpoint.tls { "https" } else { "http" };
    let path = if target.starts_with("http://") || target.starts_with("https://") {
        target
            .parse::<Uri>()
            .ok()
            .and_then(|uri| uri.path_and_query().map(|pq| pq.to_string()))
            .unwrap_or_else(|| "/".to_string())
    } else {
        target
    };
    let uri: Uri = format!("{scheme}://{authority}{path}")
        .parse()
        .map_err(|error| http_client::anyhow!("cannot build an HTTP/2 request URL: {error}"))?;
    let method = method
        .parse::<Method>()
        .map_err(|_| http_client::anyhow!("`{method}` is not a valid method"))?;
    let mut builder = HttpRequest::builder().method(method).uri(uri);
    for (name, value) in headers {
        if forbidden_in_http2(&name) {
            continue;
        }
        if name.eq_ignore_ascii_case("te") && !value.eq_ignore_ascii_case("trailers") {
            continue;
        }
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_str(&value),
        ) {
            builder = builder.header(name, value);
        }
    }
    builder
        .body(())
        .map_err(|error| http_client::anyhow!("cannot build an HTTP/2 request: {error}"))
}

fn forbidden_in_http2(name: &str) -> bool {
    [
        "host",
        "connection",
        "keep-alive",
        "proxy-connection",
        "transfer-encoding",
        "upgrade",
    ]
    .iter()
    .any(|forbidden| name.eq_ignore_ascii_case(forbidden))
}

fn build_response(
    version: HttpVersion,
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    downgraded: bool,
) -> http_client::Result<Response<AsyncBody>> {
    build_stream_response(version, status, headers, AsyncBody::from(body), downgraded)
}

fn build_stream_response(
    version: HttpVersion,
    status: u16,
    headers: Vec<(String, String)>,
    body: AsyncBody,
    downgraded: bool,
) -> http_client::Result<Response<AsyncBody>> {
    let status = StatusCode::from_u16(status)
        .map_err(|_| http_client::anyhow!("the server sent an invalid status code {status}"))?;
    let mut builder = Response::builder().status(status).version(version);
    for (name, value) in headers {
        if let (Ok(name), Ok(value)) = (
            HeaderName::from_bytes(name.as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) && let Some(map) = builder.headers_mut()
        {
            map.append(name, value);
        }
    }
    if downgraded {
        builder = builder.extension(Downgraded);
    }
    builder
        .body(body)
        .map_err(|error| http_client::anyhow!("cannot assemble the response: {error}"))
}

fn parse_status_line(line: &str) -> Option<(HttpVersion, u16)> {
    let mut parts = line.split_whitespace();
    let version = match parts.next()? {
        v if v.eq_ignore_ascii_case("HTTP/1.0") => HttpVersion::HTTP_10,
        v if v.eq_ignore_ascii_case("HTTP/1.1") => HttpVersion::HTTP_11,
        v if v.eq_ignore_ascii_case("HTTP/2") || v.eq_ignore_ascii_case("HTTP/2.0") => {
            HttpVersion::HTTP_2
        }
        v if v.starts_with("HTTP/") => HttpVersion::HTTP_11,
        _ => return None,
    };
    let status = parts.next()?.parse::<u16>().ok()?;
    Some((version, status))
}

fn parse_request_line(head: &str) -> Option<(String, String, String)> {
    let mut parts = head.lines().next()?.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();
    let version = parts.next().unwrap_or("HTTP/1.1").to_string();
    Some((method, target, version))
}

fn head_headers(head: &str) -> Vec<(String, String)> {
    head.lines()
        .skip(1)
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        .collect()
}

async fn tls_connect(
    endpoint: &Endpoint,
    verify_tls: bool,
    prefer_http2: bool,
    proxy: Option<&Proxy>,
) -> http_client::Result<tokio_rustls::client::TlsStream<TcpStream>> {
    let tcp = connect(endpoint, proxy).await?;
    let mut config = client_config(verify_tls)?;
    config.alpn_protocols = if prefer_http2 {
        vec![b"h2".to_vec(), b"http/1.1".to_vec()]
    } else {
        vec![b"http/1.1".to_vec()]
    };
    let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
    let name = rustls::pki_types::ServerName::try_from(endpoint.bare_host().to_string()).map_err(
        |error| http_client::anyhow!("`{}` is not a valid TLS name: {error}", endpoint.host),
    )?;
    Ok(connector.connect(name, tcp).await?)
}

fn system_roots() -> Arc<rustls::RootCertStore> {
    static ROOTS: std::sync::OnceLock<Arc<rustls::RootCertStore>> = std::sync::OnceLock::new();
    ROOTS
        .get_or_init(|| {
            let mut roots = rustls::RootCertStore::empty();
            for certificate in rustls_native_certs::load_native_certs().certs {
                let _ = roots.add(certificate);
            }
            Arc::new(roots)
        })
        .clone()
}
fn client_config(verify_tls: bool) -> http_client::Result<rustls::ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = rustls::ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?;
    let config = if verify_tls {
        let roots = system_roots();
        if roots.is_empty() {
            return Err(http_client::anyhow!(
                "No trusted root certificates could be loaded from the system store, so no \
                 server can be verified. Turn off Verify TLS certificates to send anyway."
            ));
        }
        builder.with_root_certificates(roots).with_no_client_auth()
    } else {
        builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(danger::AcceptAny::new(provider)))
            .with_no_client_auth()
    };
    Ok(config)
}

mod danger {
    use rustls::DigitallySignedStruct;
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
    use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
    use std::sync::Arc;

    #[derive(Debug)]
    pub(super) struct AcceptAny {
        provider: Arc<CryptoProvider>,
    }

    impl AcceptAny {
        pub(super) fn new(provider: Arc<CryptoProvider>) -> Self {
            Self { provider }
        }
    }

    impl ServerCertVerifier for AcceptAny {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }
        fn verify_tls12_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls12_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }
        fn verify_tls13_signature(
            &self,
            message: &[u8],
            cert: &CertificateDer<'_>,
            dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            verify_tls13_signature(
                message,
                cert,
                dss,
                &self.provider.signature_verification_algorithms,
            )
        }
        fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
            self.provider
                .signature_verification_algorithms
                .supported_schemes()
        }
    }
}

#[cfg(test)]
mod tests;
