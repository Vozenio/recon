use futures::{FutureExt, TryStreamExt};
use http_client::{AsyncBody, HttpClient, Inner, Method, Request, Response, Url};
use reqwest::header::HeaderValue;
use std::{mem, time::Duration};
pub const MAX_RESPONSE_BYTES: u64 = 5 * 1024 * 1024;
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub trait ErrorOf {
    type Error;
}
impl<T, E> ErrorOf for Result<T, E> {
    type Error = E;
}
pub type Failure = <http_client::Result<()> as ErrorOf>::Error;
pub struct NetworkClient {
    pub client: reqwest::Client,
    pub user_agent: HeaderValue,
}
impl NetworkClient {
    pub fn new() -> http_client::Result<Self> {
        Self::configured(true, None)
    }
    pub fn configured(
        verify_tls: bool,
        proxy: Option<&crate::wire::Proxy>,
    ) -> http_client::Result<Self> {
        let user_agent = HeaderValue::from_static("recon/0.1.0");
        let mut builder = reqwest::Client::builder()
            .user_agent(user_agent.clone())
            .redirect_policy(reqwest::redirect::Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .danger_accept_invalid_certs(!verify_tls);
        if let Some(proxy) = proxy {
            builder = builder.proxy(reqwest::Proxy::all(format!(
                "http://{}:{}",
                proxy.host, proxy.port
            ))?);
        }
        let client = builder.build()?;
        Ok(Self { client, user_agent })
    }
}
pub fn background() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("recon-background")
            .enable_all()
            .build()
            .expect("a two-thread runtime always builds")
    })
}
impl HttpClient for NetworkClient {
    fn user_agent(&self) -> Option<&HeaderValue> {
        Some(&self.user_agent)
    }
    fn proxy(&self) -> Option<&Url> {
        None
    }
    fn send(
        &self,
        request: Request<AsyncBody>,
    ) -> futures::future::BoxFuture<'static, http_client::Result<Response<AsyncBody>>> {
        let (parts, body) = request.into_parts();
        let body = match body.0 {
            Inner::Empty => reqwest::Body::default(),
            Inner::Bytes(bytes) => bytes.into_inner().into(),
            Inner::AsyncReader(_) => {
                return async {
                    Err(http_client::anyhow!(
                        "streaming request bodies are not supported"
                    ))
                }
                .boxed();
            }
        };
        let request = self
            .client
            .request(parts.method, parts.uri.to_string())
            .headers(parts.headers)
            .body(body);
        let handle = background().handle().clone();
        async move {
            let mut response = handle.spawn(async move { request.send().await }).await??;
            let headers = mem::take(response.headers_mut());
            let mut builder = Response::builder()
                .status(response.status())
                .version(response.version());
            *builder.headers_mut().unwrap() = headers;
            let body = response
                .bytes_stream()
                .map_err(std::io::Error::other)
                .into_async_read();
            Ok(builder.body(AsyncBody::from_reader(body))?)
        }
        .boxed()
    }
}
pub fn describe_failure(error: &Failure) -> String {
    describe(error, None)
}
/// Like `describe_failure`, for a failure that did not come from the HTTP client and so carries no
/// URL: the connection the proxy or a WebSocket replay opened itself.
pub fn describe_failure_at(error: &Failure, host: &str, port: u16) -> String {
    describe(error, Some((host, port)))
}
fn describe(error: &Failure, fallback: Option<(&str, u16)>) -> String {
    let reqwest_error = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<reqwest::Error>());
    let url = reqwest_error.and_then(|error| error.url());
    let host = url
        .and_then(|url| url.host_str())
        .or(fallback.map(|(host, _)| host))
        .unwrap_or("the host")
        .to_string();
    let authority = match (
        url.and_then(|url| url.host_str()),
        url.and_then(Url::port_or_known_default),
    ) {
        (Some(host), Some(port)) => format!("{host}:{port}"),
        _ => match fallback {
            Some((host, port)) => format!("{host}:{port}"),
            None => host.clone(),
        },
    };
    let timed_out = reqwest_error.is_some_and(reqwest::Error::is_timeout);
    let connecting = reqwest_error.is_some_and(reqwest::Error::is_connect);
    let io_kind = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
        .map(std::io::Error::kind);
    let detail = error
        .chain()
        .filter(|cause| cause.downcast_ref::<reqwest::Error>().is_none())
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    let mentions = |needle: &str| detail.iter().any(|text| text.contains(needle));
    if mentions("Incomplete HTTP response") {
        return detail
            .iter()
            .find(|text| text.contains("Incomplete HTTP response"))
            .cloned()
            .unwrap();
    }
    if mentions("dns error")
        || mentions("failed to lookup address information")
        || mentions("nodename nor servname")
        || mentions("Name or service not known")
    {
        return format!(
            "Could not resolve `{host}`. Check the hostname, or set a Target to send these bytes to an address that does resolve."
        );
    }
    if mentions("invalid peer certificate") || mentions("handshake") || mentions("certificate") {
        if mentions("Expired") || mentions("certificate expired") {
            return format!(
                "The TLS certificate for `{host}` has expired. Either the host needs a current certificate, or this machine's clock is wrong."
            );
        }
        if mentions("UnknownIssuer") || mentions("self-signed") || mentions("self signed") {
            return format!(
                "The TLS certificate for `{host}` is signed by an issuer this machine does not trust. Add its CA to the system keychain if the host is meant to use a private one."
            );
        }
        if mentions("NotValidForName") || mentions("not valid for name") {
            return format!(
                "The TLS certificate `{host}` presented is for a different name. Send to the name the certificate covers, and keep the original in the Host header if that is what you are testing."
            );
        }
        let reason = detail
            .last()
            .map(String::as_str)
            .unwrap_or("the handshake failed");
        return format!("The TLS handshake with `{host}` failed: {reason}.");
    }
    if io_kind == Some(std::io::ErrorKind::ConnectionRefused) {
        return format!(
            "`{authority}` refused the connection. Check the port, and that the service is still listening on it."
        );
    }
    if connecting && (timed_out || io_kind == Some(std::io::ErrorKind::TimedOut)) {
        return format!(
            "`{authority}` did not answer within {} seconds. A firewall that drops packets looks exactly like this — check the port, and whether reaching this host needs a VPN.",
            CONNECT_TIMEOUT.as_secs()
        );
    }
    if timed_out {
        return format!(
            "`{host}` took the request but sent no response within {} seconds. Send it again, or give the request less to do.",
            REQUEST_TIMEOUT.as_secs()
        );
    }
    if matches!(
        io_kind,
        Some(std::io::ErrorKind::HostUnreachable | std::io::ErrorKind::NetworkUnreachable)
    ) {
        return format!(
            "There is no route from this machine to `{host}`. Check the network, or connect the VPN that reaches it."
        );
    }
    if matches!(
        io_kind,
        Some(
            std::io::ErrorKind::ConnectionReset
                | std::io::ErrorKind::ConnectionAborted
                | std::io::ErrorKind::BrokenPipe
                | std::io::ErrorKind::UnexpectedEof
        )
    ) {
        return format!(
            "`{authority}` closed the connection before answering. A TLS port sent a plain `http://` request does this, and so does a server that refused the request outright."
        );
    }
    let chain = error
        .chain()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(": ");
    format!("Could not send the request to `{host}`. {chain}.")
}
#[derive(Debug)]
pub struct ParsedRequest {
    pub method: Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Target {
    pub host: String,
    pub port: u16,
    pub tls: bool,
}
impl Target {
    fn origin(&self) -> Option<String> {
        let host = self.host.trim();
        if host.is_empty() {
            return None;
        }
        let scheme = if self.tls { "https" } else { "http" };
        let default = if self.tls { 443 } else { 80 };
        Some(if self.port == 0 || self.port == default {
            format!("{scheme}://{host}")
        } else {
            format!("{scheme}://{host}:{}", self.port)
        })
    }
    pub fn is_set(&self) -> bool {
        !self.host.trim().is_empty()
    }
    pub fn port_or_default(&self) -> u16 {
        match self.port {
            0 if self.tls => 443,
            0 => 80,
            port => port,
        }
    }
    pub fn address(&self) -> String {
        let scheme = if self.tls { "https" } else { "http" };
        format!("{scheme}://{}:{}", self.host, self.port_or_default())
    }
    pub fn same_place(&self, other: &Self) -> bool {
        self.tls == other.tls
            && self.host.eq_ignore_ascii_case(&other.host)
            && self.port_or_default() == other.port_or_default()
    }
    pub fn from_url(url: &str) -> Self {
        let Ok(uri) = url.parse::<http_client::Uri>() else {
            return Self::default();
        };
        let tls = uri.scheme_str() != Some("http");
        Self {
            host: uri.host().unwrap_or_default().to_string(),
            port: uri.port_u16().unwrap_or(0),
            tls,
        }
    }
}
pub fn parse_target(text: &str) -> Result<Target, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Target::default());
    }
    let (tls, rest) = match text.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("https") => (true, rest),
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") => (false, rest),
        Some(_) => return Err("Use http:// or https://.".into()),
        None => (true, text),
    };
    let authority = match rest.find(['/', '?', '#']) {
        Some(at) if rest[at..] == *"/" => &rest[..at],
        Some(_) => {
            return Err("Only scheme, host and port go here; the path is in the request.".into());
        }
        None => rest,
    };
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (address, after) = inner
            .split_once(']')
            .ok_or("An IPv6 address needs a closing ].")?;
        let port = match after {
            "" => None,
            _ => Some(
                after
                    .strip_prefix(':')
                    .ok_or("Put the port after a colon.")?,
            ),
        };
        (format!("[{address}]"), port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_string(), Some(port)),
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() || host == "[]" {
        return Err("Enter a host, like https://example.com.".into());
    }
    let valid = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_');
    let bracketed = host.starts_with('[');
    if !bracketed && !host.chars().all(valid) {
        return Err(format!("“{}” is not a valid host name.", elide(&host)));
    }
    let port = match port {
        None => 0,
        Some(port) => match port.parse::<u16>() {
            Ok(port) if port > 0 => port,
            _ => return Err("Port must be a number from 1 to 65535.".into()),
        },
    };
    let target = Target { host, port, tls };
    target
        .address()
        .parse::<http_client::Uri>()
        .map_err(|_| format!("“{}” is not a valid host name.", elide(&target.host)))?;
    Ok(target)
}
pub fn retarget(request: &mut ParsedRequest, target: &Target) -> Result<(), String> {
    let Some(origin) = target.origin() else {
        return Ok(());
    };
    let uri = request
        .url
        .parse::<http_client::Uri>()
        .map_err(|e| format!("Invalid request URL: {e}"))?;
    let path = uri.path_and_query().map(|pq| pq.as_str()).unwrap_or("/");
    let url = format!("{origin}{path}");
    url.parse::<http_client::Uri>()
        .map_err(|e| format!("Invalid target: {e}"))?;
    request.url = url;
    Ok(())
}
fn elide(text: &str) -> String {
    const LIMIT: usize = 40;
    if text.chars().count() <= LIMIT {
        return text.to_string();
    }
    format!("{}…", text.chars().take(LIMIT - 1).collect::<String>())
}
pub fn parse_request(raw: &str) -> Result<ParsedRequest, String> {
    let (head, body) = crate::format::split_message(raw);
    let mut lines = head.lines();
    let request_line = lines.next().ok_or("Line 1: the request line is missing")?;
    let mut parts = request_line.split_whitespace();
    let method_text = parts.next().ok_or("Line 1: the request line is empty")?;
    let method = method_text
        .parse::<Method>()
        .map_err(|_| format!("Line 1: `{}` is not an HTTP method", elide(method_text)))?;
    let target = parts
        .next()
        .ok_or("Line 1: the request line has no target")?;
    let mut headers = Vec::new();
    for (offset, line) in lines.enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("Line {}: `{}` is not a header", offset + 2, elide(line)))?;
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    let host = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("host"))
        .map(|(_, value)| value.as_str());
    let url = if target.starts_with("http://") || target.starts_with("https://") {
        target.to_string()
    } else {
        format!(
            "https://{}{}",
            host.ok_or("No Host header, and the target is not an absolute URL")?,
            target
        )
    };
    url.parse::<http_client::Uri>()
        .map_err(|_| format!("Line 1: `{}` is not a valid URL", elide(&url)))?;
    Ok(ParsedRequest {
        method,
        url,
        headers,
        body: body.to_string(),
    })
}

/// RFC 9112 §6.3 permits repeated lengths only when every decimal value agrees.
pub(crate) fn parse_content_length<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Option<usize>, String> {
    let mut length = None;
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("content-length") {
            continue;
        }
        for value in value.split(',') {
            let value = value.trim_matches([' ', '\t']);
            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err("Invalid Content-Length: expected a decimal byte count".into());
            }
            let parsed = value
                .parse::<usize>()
                .map_err(|_| "Content-Length exceeds the supported byte count".to_string())?;
            if length.is_some_and(|length| length != parsed) {
                return Err(
                    "Conflicting Content-Length fields: the message boundary is ambiguous".into(),
                );
            }
            length = Some(parsed);
        }
    }
    Ok(length)
}

pub(crate) fn parse_transfer_codings<'a>(
    headers: impl IntoIterator<Item = (&'a str, &'a str)>,
) -> Result<Vec<String>, String> {
    let mut codings = Vec::new();
    for (name, value) in headers {
        if !name.eq_ignore_ascii_case("transfer-encoding") {
            continue;
        }
        for field in value.split(',') {
            let coding = field.trim_matches([' ', '\t']);
            // Supported transfer codings have no parameters. Do not guess past an invalid token.
            if coding.is_empty()
                || !coding
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&byte))
            {
                return Err("Invalid Transfer-Encoding: expected a list of coding names".into());
            }
            let coding = coding.to_ascii_lowercase();
            if coding == "chunked" && codings.iter().any(|existing| existing == "chunked") {
                return Err("Invalid Transfer-Encoding: chunked occurs more than once".into());
            }
            codings.push(coding);
        }
    }
    Ok(codings)
}
pub fn try_fill_random(buf: &mut [u8]) -> bool {
    getrandom::getrandom(buf).is_ok()
}
pub fn fill_random(buf: &mut [u8]) {
    if getrandom::getrandom(buf).is_ok() {
        return;
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0x2545F4914F6CDD1D);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1);
    let mut state = nanos ^ COUNTER.fetch_add(0x9E3779B97F4A7C15, Ordering::Relaxed);
    for byte in buf.iter_mut() {
        state = state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        *byte = (z ^ (z >> 31)) as u8;
    }
}
pub fn parse_chunk_size(line: &str) -> Result<Option<usize>, String> {
    let field = line.split(';').next().unwrap_or("").trim();
    if field.is_empty() {
        return Ok(None);
    }
    if !field.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("`{field}` is not a chunk size"));
    }
    usize::from_str_radix(field, 16)
        .map(Some)
        .map_err(|_| format!("`{field}` is not a chunk size"))
}
#[derive(Debug)]
pub(crate) enum PreparationError {
    Request(String),
    Target(String),
}
impl std::fmt::Display for PreparationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Request(message) | Self::Target(message) => f.write_str(message),
        }
    }
}

pub(crate) struct PreparedRequest {
    pub(crate) raw: String,
    pub(crate) parsed: ParsedRequest,
}

pub(crate) fn content_length_applied(update: bool, raw: &str) -> String {
    if update {
        crate::inspect::with_content_length(raw)
    } else {
        raw.to_string()
    }
}

/// Prepare the resolved bytes for a destination without changing the captured Host header.
pub(crate) fn prepare_request(
    raw: String,
    target: &Target,
    update_length: bool,
) -> Result<PreparedRequest, PreparationError> {
    let raw = if update_length {
        content_length_applied(true, &raw)
    } else {
        raw
    };
    let mut parsed = parse_request(&raw).map_err(PreparationError::Request)?;
    retarget(&mut parsed, target).map_err(PreparationError::Target)?;
    Ok(PreparedRequest { raw, parsed })
}

#[cfg(test)]
mod failure_tests {
    use super::*;

    #[test]
    fn a_refused_connection_names_the_address_even_without_a_url() {
        let error: Failure = std::io::Error::from(std::io::ErrorKind::ConnectionRefused).into();
        let message = describe_failure_at(&error, "bretias.test", 443);
        assert!(
            message.starts_with("`bretias.test:443` refused the connection"),
            "{message}"
        );
        assert!(describe_failure(&error).starts_with("`the host` refused"));
    }
}
