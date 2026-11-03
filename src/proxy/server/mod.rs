use crate::format::{header_value, split_message};
use crate::net::{MAX_RESPONSE_BYTES, describe_failure, parse_request};
use crate::proxy::bridge::Bridge;
use crate::proxy::{Decision, Direction};
pub(crate) use crate::scope::{host_of, in_scope};
use bytes::Bytes;
use futures::AsyncReadExt as _;
use http_client::{AsyncBody, HttpClient};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::{Arc, RwLock};
use std::task::{Context, Poll};
use std::time::Instant;
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsAcceptor;
mod http2;
mod routing;
mod rules;
mod wire;
use http2::serve_h2;
use routing::*;
pub use rules::*;
use wire::*;
const MAX_HEAD_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = MAX_RESPONSE_BYTES as usize;
const MAX_REQUEST_BYTES: usize = 64 * 1024 * 1024;
const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const HEAD_DEADLINE: std::time::Duration = std::time::Duration::from_secs(30);
const GLOBAL_BODY_BUDGET: usize = 512 * 1024 * 1024;
const MAX_CONNECTIONS: usize = 1024;
const HOP_BY_HOP: [&str; 8] = [
    "connection",
    "proxy-connection",
    "keep-alive",
    "te",
    "trailer",
    "transfer-encoding",
    "upgrade",
    "proxy-authorization",
];
pub trait Certs: Send + Sync + 'static {
    fn server_config(&self, host: &str) -> Result<Arc<rustls::ServerConfig>, String>;
}
impl Certs for crate::proxy::ca::CertificateAuthority {
    fn server_config(&self, host: &str) -> Result<Arc<rustls::ServerConfig>, String> {
        self.configuration_for_host(host)
            .map_err(|error| error.to_string())
    }
}
fn message_split(message: &[u8]) -> Option<(usize, usize)> {
    let crlf = message
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|at| (at, 4));
    let lf = message
        .windows(2)
        .position(|window| window == b"\n\n")
        .map(|at| (at, 2));
    match (crlf, lf) {
        (Some(a), Some(b)) => Some(if a.0 <= b.0 { a } else { b }),
        (a, b) => a.or(b),
    }
}
fn set_content_length(head: &str, len: usize) -> String {
    let eol = if head.contains('\r') { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = Vec::new();
    let mut found = false;
    for raw_line in head.split('\n') {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let is_length = line
            .split_once(':')
            .is_some_and(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"));
        if is_length {
            found = true;
            // An emptied body keeps `Content-Length: 0`; without it a keep-alive peer waits for the
            // connection to close.
            let name = line
                .split_once(':')
                .map(|(name, _)| name)
                .unwrap_or("Content-Length");
            lines.push(format!("{name}: {len}"));
            continue;
        }
        lines.push(line.to_string());
    }
    if !found && len > 0 {
        lines.push(format!("Content-Length: {len}"));
    }
    lines.join(eol)
}

fn too_large(what: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::FileTooLarge,
        format!("the {what} is larger than {} MiB", MAX_REQUEST_BYTES >> 20),
    )
}
#[derive(Debug)]
pub struct Upstream {
    settings: RwLock<(bool, Option<crate::wire::Proxy>)>,
}
impl Default for Upstream {
    fn default() -> Self {
        Self {
            settings: RwLock::new((true, None)),
        }
    }
}
impl Upstream {
    pub fn set(&self, verify_tls: bool, proxy: Option<crate::wire::Proxy>) {
        if let Ok(mut held) = self.settings.write() {
            *held = (verify_tls, proxy);
        }
    }
    fn get(&self) -> (bool, Option<crate::wire::Proxy>) {
        self.settings
            .read()
            .map(|held| held.clone())
            .unwrap_or((true, None))
    }
}
static NEXT_SOCKET: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
struct Shared {
    upstream: Arc<Upstream>,
    client: Arc<dyn HttpClient>,
    certs: Arc<dyn Certs>,
    intercept: Arc<Intercept>,
    passthrough: Arc<Passthrough>,
    rewrite: Arc<Rewrite>,
    bridge: Bridge,
    port: u16,
    body_budget: Arc<std::sync::atomic::AtomicUsize>,
}
pub struct Server {
    upstream: Arc<Upstream>,
    addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
    pub fn port(&self) -> u16 {
        self.addr.port()
    }
    pub fn upstream(&self) -> &Arc<Upstream> {
        &self.upstream
    }
}
impl Drop for Server {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
#[allow(clippy::too_many_arguments)]
pub fn start(
    port: u16,
    allow_lan: bool,
    client: Arc<dyn HttpClient>,
    certs: Arc<dyn Certs>,
    intercept: Arc<Intercept>,
    passthrough: Arc<Passthrough>,
    rewrite: Arc<Rewrite>,
    bridge: Bridge,
) -> std::io::Result<Server> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let host = if allow_lan {
        [0, 0, 0, 0]
    } else {
        [127, 0, 0, 1]
    };
    let wanted = SocketAddr::from((host, port));
    let listener = std::net::TcpListener::bind(wanted)?;
    let addr = listener.local_addr()?;
    listener.set_nonblocking(true)?;
    let upstream = Arc::new(Upstream::default());
    let shared = Arc::new(Shared {
        upstream: upstream.clone(),
        client,
        certs,
        intercept,
        passthrough,
        rewrite,
        bridge,
        port: addr.port(),
        body_budget: Arc::new(std::sync::atomic::AtomicUsize::new(GLOBAL_BODY_BUDGET)),
    });
    let (stop, mut stopped) = tokio::sync::oneshot::channel();
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    let thread = std::thread::Builder::new()
        .name("recon-proxy".into())
        .spawn(move || {
            runtime.block_on(async move {
                let Ok(listener) = tokio::net::TcpListener::from_std(listener) else {
                    return;
                };
                loop {
                    let accepted = tokio::select! {
                        biased;
                        _ = &mut stopped => break,
                        accepted = listener.accept() => accepted,
                    };
                    let Ok((stream, _)) = accepted else { continue };
                    let _ = stream.set_nodelay(true);
                    let shared = shared.clone();
                    let Ok(slot) = slots.clone().acquire_owned().await else {
                        break;
                    };
                    tokio::task::spawn(async move {
                        let _ = serve(stream, shared).await;
                        drop(slot);
                    });
                }
            });
        })?;
    Ok(Server {
        upstream,
        addr,
        stop: Some(stop),
        thread: Some(thread),
    })
}
async fn serve(stream: TcpStream, shared: Arc<Shared>) -> std::io::Result<()> {
    let mut wire = Wire::new(stream);
    let Some(head) = wire.head().await? else {
        return Ok(());
    };
    if request_line(&head).0.eq_ignore_ascii_case("CONNECT") {
        return tunnel(wire, head, shared).await;
    }
    let mut pending = Some(head);
    loop {
        let head = match pending.take() {
            Some(head) => head,
            None => match wire.head().await? {
                Some(head) => head,
                None => return Ok(()),
            },
        };
        if !exchange(&mut wire, &shared, None, false, head).await? {
            return Ok(());
        }
    }
}
async fn tunnel(wire: Wire<TcpStream>, head: Vec<u8>, shared: Arc<Shared>) -> std::io::Result<()> {
    let head_text = String::from_utf8_lossy(&head).to_string();
    let authority = request_line(&head).1;
    let host = host_of(&authority).to_string();
    if host.is_empty() {
        return Ok(());
    }
    let (mut stream, buffered) = wire.into_parts();
    if shared.passthrough.matches(&host) {
        return pass_through(stream, buffered, &authority, head_text, &shared).await;
    }
    if points_at_us(&authority, shared.port) {
        stream.write_all(loopback_refusal().as_bytes()).await?;
        shared.bridge.record(
            head_text,
            loopback_refusal(),
            authority.clone(),
            Some(421),
            0,
            0,
            format!("{authority} is this proxy's own port"),
            false,
            true,
            Vec::new(),
        );
        return Ok(());
    }
    let config = match shared.certs.server_config(&host) {
        Ok(config) => config,
        Err(error) => {
            let refusal = gateway_refusal(&error);
            stream.write_all(refusal.as_bytes()).await?;
            shared.bridge.record(
                head_text,
                refusal,
                authority,
                Some(502),
                0,
                0,
                format!("Could not mint a certificate for `{host}`: {error}"),
                false,
                true,
                Vec::new(),
            );
            return Ok(());
        }
    };
    stream
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    stream.flush().await?;
    let replayed = Replay::new(stream, buffered);
    let accepted = match TlsAcceptor::from(config).accept(replayed).await {
        Ok(accepted) => accepted,
        Err(error) => {
            shared.bridge.record(
                head_text,
                String::new(),
                authority,
                None,
                0,
                0,
                format!(
                    "The TLS handshake with the client failed: {error}. If this keeps \
                     happening for every host, the root certificate is not installed \
                     or not trusted."
                ),
                false,
                true,
                Vec::new(),
            );
            return Ok(());
        }
    };
    if accepted.get_ref().1.alpn_protocol() == Some(b"h2") {
        return serve_h2(accepted, shared, host).await;
    }
    let mut wire = Wire::new(accepted);
    while let Some(head) = wire.head().await? {
        if !exchange(&mut wire, &shared, Some(&host), false, head).await? {
            break;
        }
    }
    let _ = wire.shutdown().await;
    Ok(())
}
async fn pass_through(
    mut client: TcpStream,
    buffered: Vec<u8>,
    authority: &str,
    head_text: String,
    shared: &Shared,
) -> std::io::Result<()> {
    let started = Instant::now();
    let mut origin = match TcpStream::connect(authority).await {
        Ok(origin) => origin,
        Err(error) => {
            let refusal = gateway_refusal(&format!("Could not reach `{authority}`: {error}"));
            let _ = client.write_all(refusal.as_bytes()).await;
            shared.bridge.record(
                head_text,
                refusal,
                authority.to_string(),
                Some(502),
                0,
                started.elapsed().as_millis() as u64,
                format!("TLS pass-through could not reach `{authority}`: {error}"),
                false,
                true,
                vec!["TLS pass-through".into()],
            );
            return Ok(());
        }
    };
    let _ = origin.set_nodelay(true);
    client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .await?;
    client.flush().await?;
    if !buffered.is_empty() {
        origin.write_all(&buffered).await?;
        origin.flush().await?;
    }
    shared.bridge.record(
        head_text,
        String::new(),
        authority.to_string(),
        None,
        0,
        started.elapsed().as_millis() as u64,
        String::new(),
        false,
        true,
        vec!["TLS pass-through — not decrypted".into()],
    );
    let _ = tokio::io::copy_bidirectional(&mut client, &mut origin).await;
    Ok(())
}
async fn exchange<S>(
    wire: &mut Wire<S>,
    shared: &Shared,
    secure: Option<&str>,
    client_h2: bool,
    head: Vec<u8>,
) -> std::io::Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let started = Instant::now();
    let head_text = String::from_utf8_lossy(&head).to_string();
    let host = authority_of(&head_text, secure);
    if !client_h2 && crate::websocket::is_upgrade(&head_text) {
        return websocket(wire, shared, secure, head_text, host, started).await;
    }
    let (declared, chunked) = match request_body_framing(&head_text) {
        Ok(framing) => framing,
        Err(error) => {
            return refuse_invalid_request(wire, shared, head_text, host, secure, started, error)
                .await;
        }
    };
    if declared > MAX_REQUEST_BYTES {
        return refuse_upload(wire, shared, head_text, host, secure, started).await;
    }
    let want = if chunked { MAX_REQUEST_BYTES } else { declared };
    let _body_reservation = if want > 0 {
        match BodyReservation::reserve(&shared.body_budget, want) {
            Some(reservation) => Some(reservation),
            None => return refuse_busy(wire, shared, head_text, host, secure, started).await,
        }
    } else {
        None
    };
    if header_value(&head_text, "expect")
        .is_some_and(|value| value.trim().eq_ignore_ascii_case("100-continue"))
    {
        wire.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").await?;
    }
    let body = match wire.body(&head_text).await {
        Ok(body) => body,
        Err(error) if error.kind() == std::io::ErrorKind::FileTooLarge => {
            return refuse_upload(wire, shared, head_text, host, secure, started).await;
        }
        Err(error) => {
            return refuse_invalid_request(wire, shared, head_text, host, secure, started, error)
                .await;
        }
    };
    // TE takes precedence over CL, but this ambiguous framing cannot reuse the connection.
    let keep_alive = keeps_alive(&head_text)
        && !(chunked && header_value(&head_text, "content-length").is_some());
    let mut extra_notes: Vec<String> = Vec::new();
    if body.len() > MAX_BODY_BYTES {
        let mut raw = head_text.clone();
        raw.push_str(&String::from_utf8_lossy(&body[..MAX_BODY_BYTES]));
        extra_notes.push(format!(
            "Request body of {} bytes forwarded untouched; intercept and match & replace skip \
             bodies over 5 MiB and history keeps the first 5 MiB",
            body.len()
        ));
        return finish(
            wire,
            shared,
            secure,
            client_h2,
            host,
            started,
            keep_alive,
            raw,
            Some(body),
            false,
            extra_notes,
        )
        .await;
    }
    let mut message = head.clone();
    message.extend_from_slice(&body);
    let (mut raw, mut sent_body) = match shared.rewrite.request(&message, &host) {
        Some(rewritten) => {
            let (head_end, sep_len) = message_split(&rewritten).unwrap_or((rewritten.len(), 0));
            let new_body = rewritten[(head_end + sep_len).min(rewritten.len())..].to_vec();
            extra_notes.push("Request changed by match & replace".to_string());
            (
                String::from_utf8_lossy(&rewritten).into_owned(),
                Some(new_body),
            )
        }
        None => {
            let mut raw = head_text.clone();
            raw.push_str(&String::from_utf8_lossy(&body));
            (raw, Some(body))
        }
    };
    let mut edited = false;
    if shared.intercept.holds(Direction::Request, &host) {
        match shared
            .bridge
            .hold(
                Direction::Request,
                host.clone(),
                raw.clone(),
                String::new(),
                secure.is_some(),
            )
            .await
        {
            Decision::Drop => {
                shared.bridge.record(
                    raw,
                    String::new(),
                    host,
                    None,
                    0,
                    started.elapsed().as_millis() as u64,
                    "Dropped by the user".into(),
                    false,
                    secure.is_some(),
                    extra_notes.clone(),
                );
                return Ok(false);
            }
            Decision::Forward(returned) => {
                if returned != raw {
                    raw = returned;
                    sent_body = None;
                    edited = true;
                }
            }
        }
    }
    finish(
        wire,
        shared,
        secure,
        client_h2,
        host,
        started,
        keep_alive,
        raw,
        sent_body,
        edited,
        extra_notes,
    )
    .await
}
#[allow(clippy::too_many_arguments, clippy::result_large_err)]
async fn websocket<S>(
    wire: &mut Wire<S>,
    shared: &Shared,
    secure: Option<&str>,
    head_text: String,
    host: String,
    started: Instant,
) -> std::io::Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let fail = |status: u16, reason: String| {
        let answer = refusal(status, &reason);
        (answer, reason)
    };
    let refused = if points_at_us(&host, shared.port) {
        Some(fail(421, loopback_reason(&host)))
    } else {
        None
    };
    let parsed = match refused {
        Some(refused) => Err(refused),
        None => dissect(&head_text, secure).map_err(|problem| fail(400, problem)),
    };
    let prepared = parsed.and_then(|parsed| {
        crate::wire::Endpoint::from_url(&parsed.url)
            .map(|endpoint| (parsed, endpoint))
            .map_err(|problem| fail(400, problem))
    });
    let (verify_tls, proxy) = shared.upstream.get();
    let connected = match prepared {
        Ok((parsed, endpoint)) => {
            match crate::wire::open(&endpoint, verify_tls, proxy.as_ref()).await {
                Ok(origin) => Ok((parsed, origin)),
                Err(error) => Err(fail(
                    502,
                    crate::net::describe_failure_at(
                        &error,
                        endpoint.host.trim_matches(['[', ']']),
                        endpoint.port,
                    ),
                )),
            }
        }
        Err(refused) => Err(refused),
    };
    let (parsed, origin) = match connected {
        Ok(connected) => connected,
        Err((answer, reason)) => {
            let written = wire.write_all(&answer.wire_bytes).await;
            shared.bridge.record(
                head_text,
                answer.log,
                host,
                answer.status,
                answer.bytes,
                started.elapsed().as_millis() as u64,
                reason,
                false,
                secure.is_some(),
                vec!["WebSocket".into()],
            );
            written?;
            return Ok(false);
        }
    };
    let mut upstream = Wire::new(origin);
    let handshake = origin_form_head(&head_text, &parsed.url);
    let answered = async {
        upstream.write_all(handshake.as_bytes()).await?;
        upstream.head().await
    }
    .await;
    let response_head = match answered {
        Ok(Some(head)) => head,
        Ok(None) | Err(_) => {
            let reason = format!("`{host}` closed the connection without answering the upgrade");
            let answer = refusal(502, &reason);
            let written = wire.write_all(&answer.wire_bytes).await;
            shared.bridge.record(
                head_text,
                answer.log,
                host,
                Some(502),
                answer.bytes,
                started.elapsed().as_millis() as u64,
                reason,
                false,
                secure.is_some(),
                vec!["WebSocket".into()],
            );
            written?;
            return Ok(false);
        }
    };
    let response_text = String::from_utf8_lossy(&response_head).into_owned();
    let status = response_text
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok());
    wire.write_all(&response_head).await?;
    let millis = started.elapsed().as_millis() as u64;
    if status != Some(101) {
        let body = upstream.body(&response_text).await.unwrap_or_default();
        let written = wire.write_all(&body).await;
        let mut log = response_text;
        log.push_str(&String::from_utf8_lossy(
            &body[..body.len().min(MAX_BODY_BYTES)],
        ));
        shared.bridge.record(
            head_text,
            log,
            host,
            status,
            body.len(),
            millis,
            String::new(),
            false,
            secure.is_some(),
            vec!["WebSocket upgrade refused by the origin".into()],
        );
        written?;
        return Ok(false);
    }
    let socket = NEXT_SOCKET.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let scheme = if secure.is_some() { "wss" } else { "ws" };
    let url = parsed
        .url
        .replacen("https://", &format!("{scheme}://"), 1)
        .replacen("http://", &format!("{scheme}://"), 1);
    shared.bridge.record(
        head_text.clone(),
        response_text.clone(),
        host.clone(),
        status,
        0,
        millis,
        String::new(),
        false,
        secure.is_some(),
        vec!["WebSocket".into()],
    );
    shared.bridge.socket_opened(
        socket,
        url,
        host,
        head_text,
        response_text.clone(),
        secure.is_some(),
    );
    let deflate = crate::websocket::Deflate::negotiated(&response_text);
    let reason = relay(wire, upstream, deflate, socket, &shared.bridge).await;
    shared.bridge.socket_closed(socket, reason);
    Ok(false)
}
fn origin_form_head(head: &str, url: &str) -> String {
    let target = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .and_then(|rest| rest.find('/').map(|at| &rest[at..]))
        .unwrap_or("/");
    let mut lines = head.lines();
    let first = lines.next().unwrap_or_default();
    let version = first.split_whitespace().nth(2).unwrap_or("HTTP/1.1");
    let method = first.split_whitespace().next().unwrap_or("GET");
    let mut out = format!("{method} {target} {version}\r\n");
    let mut has_host = false;
    for line in lines {
        if line.trim().is_empty() {
            break;
        }
        let name = line.split(':').next().unwrap_or_default().trim();
        if name.eq_ignore_ascii_case("proxy-connection")
            || name.eq_ignore_ascii_case("proxy-authorization")
        {
            continue;
        }
        has_host |= name.eq_ignore_ascii_case("host");
        out.push_str(line.trim_end_matches('\r'));
        out.push_str("\r\n");
    }
    if !has_host {
        let authority = url
            .split_once("://")
            .map(|(_, rest)| rest.split('/').next().unwrap_or(rest))
            .unwrap_or_default();
        out.push_str(&format!("Host: {authority}\r\n"));
    }
    out.push_str("\r\n");
    out
}
fn upstream_head(raw: &str, url: &str, nominated: &[String], body_len: usize) -> String {
    let (head_text, _) = split_message(raw);
    let target = url
        .split_once("://")
        .map(|(_, rest)| rest)
        .and_then(|rest| rest.find('/').map(|at| &rest[at..]))
        .unwrap_or("/");
    let mut lines = head_text.lines();
    let first = lines.next().unwrap_or_default();
    let method = first.split_whitespace().next().unwrap_or("GET");
    let mut out = format!("{method} {target} HTTP/1.1\r\n");
    let mut has_host = false;
    for line in lines {
        if line.trim().is_empty() {
            break;
        }
        let name = line.split(':').next().unwrap_or_default().trim();
        let lower = name.to_ascii_lowercase();
        if HOP_BY_HOP.contains(&lower.as_str()) || nominated.contains(&lower) {
            continue;
        }
        if lower == "content-length" || lower == "expect" {
            continue;
        }
        has_host |= lower == "host";
        out.push_str(line.trim_end_matches('\r'));
        out.push_str("\r\n");
    }
    if !has_host {
        let authority = url
            .split_once("://")
            .map(|(_, rest)| rest.split('/').next().unwrap_or(rest))
            .unwrap_or_default();
        out.push_str(&format!("Host: {authority}\r\n"));
    }
    if body_len > 0 {
        out.push_str(&format!("Content-Length: {body_len}\r\n"));
    }
    out
}
async fn relay<S>(
    client: &mut Wire<S>,
    origin: Wire<Box<dyn crate::wire::Duplex>>,
    deflate: Option<crate::websocket::Deflate>,
    socket: u64,
    bridge: &Bridge,
) -> String
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    use crate::websocket::{Opcode, Watcher};
    let mut sent = Watcher::new(deflate, true);
    let mut received = Watcher::new(deflate, false);
    let mut saw_close = false;
    let report = |watcher: &mut Watcher, from_client: bool, bytes: &[u8], closed: &mut bool| {
        let was_broken = watcher.broken().is_some();
        for message in watcher.push(bytes) {
            *closed |= message.opcode == Opcode::Close;
            bridge.socket_message(socket, from_client, message);
        }
        if !was_broken && let Some(problem) = watcher.broken() {
            bridge.socket_message(
                socket,
                from_client,
                crate::websocket::Message {
                    opcode: Opcode::Reserved,
                    payload: format!("Stopped decoding this direction: {problem}").into_bytes(),
                    compressed: false,
                    frames: 0,
                },
            );
        }
    };
    let (mut origin, origin_leftover) = origin.into_parts();
    let client_leftover = std::mem::take(&mut client.buffered);
    let result: std::io::Result<()> = async {
        if !client_leftover.is_empty() {
            origin.write_all(&client_leftover).await?;
            report(&mut sent, true, &client_leftover, &mut saw_close);
        }
        if !origin_leftover.is_empty() {
            client.stream.write_all(&origin_leftover).await?;
            report(&mut received, false, &origin_leftover, &mut saw_close);
        }
        client.stream.flush().await?;
        origin.flush().await?;
        let mut up = vec![0u8; 16 * 1024];
        let mut down = vec![0u8; 16 * 1024];
        loop {
            tokio::select! {
                read = client.stream.read(&mut up) => {
                    let read = read?;
                    if read == 0 {
                        let _ = origin.shutdown().await;
                        return Ok(());
                    }
                    origin.write_all(&up[..read]).await?;
                    origin.flush().await?;
                    report(&mut sent, true, &up[..read], &mut saw_close);
                }
                read = origin.read(&mut down) => {
                    let read = read?;
                    if read == 0 {
                        let _ = client.stream.shutdown().await;
                        return Ok(());
                    }
                    client.stream.write_all(&down[..read]).await?;
                    client.stream.flush().await?;
                    report(&mut received, false, &down[..read], &mut saw_close);
                }
            }
        }
    }
    .await;
    match result {
        Ok(()) if saw_close => String::new(),
        Ok(()) => "The connection ended without a close frame".into(),
        Err(error) => format!("The connection failed: {error}"),
    }
}
struct BodyReservation {
    budget: Arc<std::sync::atomic::AtomicUsize>,
    bytes: usize,
}
impl BodyReservation {
    fn reserve(budget: &Arc<std::sync::atomic::AtomicUsize>, bytes: usize) -> Option<Self> {
        use std::sync::atomic::Ordering;
        let mut current = budget.load(Ordering::Relaxed);
        loop {
            if bytes > current {
                return None;
            }
            match budget.compare_exchange_weak(
                current,
                current - bytes,
                Ordering::AcqRel,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    return Some(Self {
                        budget: budget.clone(),
                        bytes,
                    });
                }
                Err(observed) => current = observed,
            }
        }
    }
}
impl Drop for BodyReservation {
    fn drop(&mut self) {
        self.budget
            .fetch_add(self.bytes, std::sync::atomic::Ordering::AcqRel);
    }
}
async fn refuse_busy<S>(
    wire: &mut Wire<S>,
    shared: &Shared,
    head_text: String,
    host: String,
    secure: Option<&str>,
    started: Instant,
) -> std::io::Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let reason = "The proxy is buffering too many request bodies right now; try again.";
    let answer = refusal(503, reason);
    let written = wire.write_all(&answer.wire_bytes).await;
    shared.bridge.record(
        head_text,
        answer.log,
        host,
        Some(503),
        answer.bytes,
        started.elapsed().as_millis() as u64,
        reason.to_string(),
        false,
        secure.is_some(),
        Vec::new(),
    );
    written?;
    Ok(false)
}
async fn refuse_upload<S>(
    wire: &mut Wire<S>,
    shared: &Shared,
    head_text: String,
    host: String,
    secure: Option<&str>,
    started: Instant,
) -> std::io::Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let reason = format!(
        "The request body is larger than {} MiB, the most the proxy will buffer.",
        MAX_REQUEST_BYTES >> 20
    );
    let answer = refusal(413, &reason);
    let written = wire.write_all(&answer.wire_bytes).await;
    shared.bridge.record(
        head_text,
        answer.log,
        host,
        Some(413),
        answer.bytes,
        started.elapsed().as_millis() as u64,
        reason,
        false,
        secure.is_some(),
        Vec::new(),
    );
    written?;
    Ok(false)
}
async fn refuse_invalid_request<S>(
    wire: &mut Wire<S>,
    shared: &Shared,
    head_text: String,
    host: String,
    secure: Option<&str>,
    started: Instant,
    error: std::io::Error,
) -> std::io::Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let reason = error.to_string();
    let answer = refusal(400, &reason);
    let written = wire.write_all(&answer.wire_bytes).await;
    shared.bridge.record(
        head_text,
        answer.log,
        host,
        Some(400),
        answer.bytes,
        started.elapsed().as_millis() as u64,
        reason,
        false,
        secure.is_some(),
        Vec::new(),
    );
    written?;
    Ok(false)
}
#[allow(clippy::too_many_arguments)]
async fn finish<S>(
    wire: &mut Wire<S>,
    shared: &Shared,
    secure: Option<&str>,
    client_h2: bool,
    host: String,
    started: Instant,
    keep_alive: bool,
    raw: String,
    sent_body: Option<Vec<u8>>,
    mut edited: bool,
    extra_notes: Vec<String>,
) -> std::io::Result<bool>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let answer = forward(shared, &raw, sent_body, secure, client_h2, &host).await;
    let Answer {
        mut wire_bytes,
        log,
        status,
        mut bytes,
        mut error,
        notes,
        tail,
        close,
    } = answer;
    let mut log = log;
    let mut notes = notes;
    for note in extra_notes.iter().rev() {
        notes.insert(0, note.clone());
    }
    if let Some(tail) = tail {
        let written = async {
            wire.write_all(&wire_bytes).await?;
            wire.pipe(tail, &mut bytes).await
        }
        .await;
        if let Err(failure) = &written {
            error = format!("Response forwarding stopped early: {failure}");
            notes.push("The response was not forwarded completely".into());
        }
        shared.bridge.record(
            raw,
            log,
            host,
            status,
            bytes,
            started.elapsed().as_millis() as u64,
            error,
            edited,
            secure.is_some(),
            notes,
        );
        written?;
        return Ok(false);
    }
    let mut response_changed = false;
    if let Some(rewritten) = shared.rewrite.response(&wire_bytes, &host) {
        wire_bytes = rewritten;
        response_changed = true;
    }
    if let Some(rewritten) = shared.rewrite.response(log.as_bytes(), &host) {
        log = String::from_utf8_lossy(&rewritten).into_owned();
        response_changed = true;
    }
    if response_changed {
        notes.push("Response changed by match & replace".to_string());
    }
    if shared.intercept.holds(Direction::Response, &host) {
        let shown = String::from_utf8_lossy(&wire_bytes).to_string();
        match shared
            .bridge
            .hold(
                Direction::Response,
                host.clone(),
                shown.clone(),
                raw.clone(),
                secure.is_some(),
            )
            .await
        {
            Decision::Drop => {
                shared.bridge.record(
                    raw,
                    log,
                    host,
                    status,
                    bytes,
                    started.elapsed().as_millis() as u64,
                    "Response dropped by the user".into(),
                    edited,
                    secure.is_some(),
                    notes.clone(),
                );
                return Ok(false);
            }
            Decision::Forward(returned) => {
                if returned != shown {
                    // The edit may have changed the body length; the client must be told the new one.
                    let (head, body) = crate::format::split_message(&returned);
                    // A HEAD/204/304 response carries a length without a body, and an untouched body
                    // needs no new length.
                    let framed = if header_value(head, "transfer-encoding").is_some()
                        || matches!(status, Some(204 | 304))
                        || body == crate::format::split_message(&shown).1
                    {
                        returned.clone()
                    } else {
                        let eol = if head.contains("\r\n") {
                            "\r\n\r\n"
                        } else {
                            "\n\n"
                        };
                        format!("{}{eol}{body}", set_content_length(head, body.len()))
                    };
                    wire_bytes = framed.into_bytes();
                    log = returned;
                    edited = true;
                }
            }
        }
    }
    let written = wire.write_all(&wire_bytes).await;
    shared.bridge.record(
        raw,
        log,
        host,
        status,
        bytes,
        started.elapsed().as_millis() as u64,
        error.clone(),
        edited,
        secure.is_some(),
        notes,
    );
    written?;
    Ok(keep_alive && !close && error.is_empty())
}
struct Answer {
    wire_bytes: Vec<u8>,
    log: String,
    notes: Vec<String>,
    status: Option<u16>,
    bytes: usize,
    error: String,
    tail: Option<AsyncBody>,
    close: bool,
}
async fn forward(
    shared: &Shared,
    raw: &str,
    original_body: Option<Vec<u8>>,
    secure: Option<&str>,
    client_h2: bool,
    host: &str,
) -> Answer {
    let parsed = match dissect(raw, secure) {
        Ok(parsed) => parsed,
        Err(problem) => return refusal(400, &problem),
    };
    if points_at_us(host, shared.port) {
        return refusal(421, &loopback_reason(host));
    }
    let body = original_body.unwrap_or_else(|| parsed.body.clone().into_bytes());
    let nominated = connection_tokens(raw);
    let endpoint = match crate::wire::Endpoint::from_url(&parsed.url) {
        Ok(endpoint) => endpoint,
        Err(problem) => return refusal(400, &problem),
    };
    let (verify_tls, upstream_proxy) = shared.upstream.get();
    let wire = crate::wire::Wire {
        // Wire adds the final header-line terminator and the empty line itself.
        head: upstream_head(raw, &parsed.url, &nominated, body.len())
            .trim_end_matches("\r\n")
            .to_string(),
        body: body.clone(),
        version: if client_h2 {
            crate::wire::Version::Http2
        } else {
            crate::wire::Version::Http11
        },
        endpoint,
        verify_tls,
        proxy: upstream_proxy,
        timeout: crate::net::REQUEST_TIMEOUT,
        limit: MAX_BODY_BYTES + 1,
    };
    let mut builder = http_client::Request::builder()
        .method(parsed.method.clone())
        .uri(&parsed.url);
    for (name, value) in &parsed.headers {
        let lower = name.to_ascii_lowercase();
        if HOP_BY_HOP.contains(&lower.as_str()) || nominated.contains(&lower) {
            continue;
        }
        if lower == "content-length" || lower == "expect" {
            continue;
        }
        builder = builder.header(name, value);
    }
    let request = match builder
        .extension(wire)
        .extension(crate::wire::StreamResponse)
        .body(AsyncBody::from(body))
    {
        Ok(request) => request,
        Err(problem) => return refusal(400, &problem.to_string()),
    };
    let response = match shared.client.send(request).await {
        Ok(response) => response,
        Err(error) => {
            return refusal(502, &describe_failure(&error));
        }
    };
    let status = response.status();
    let version = response.version();
    let head_only =
        parsed.method == http_client::Method::HEAD || matches!(status.as_u16(), 204 | 304);
    let mut head = format!(
        "HTTP/1.1 {} {}\r\n",
        status.as_u16(),
        status.canonical_reason().unwrap_or("")
    );
    let mut carried_length = None;
    for (name, value) in response.headers() {
        let lower = name.as_str().to_ascii_lowercase();
        if HOP_BY_HOP.contains(&lower.as_str()) {
            continue;
        }
        if lower == "content-length" {
            carried_length = Some(value.to_str().unwrap_or("0").to_string());
            continue;
        }
        head.push_str(name.as_str());
        head.push_str(": ");
        // UTF-8 values (a filename, a cookie) pass through exactly; only invalid bytes are replaced.
        head.push_str(&String::from_utf8_lossy(value.as_bytes()));
        head.push_str("\r\n");
    }
    let header = |name| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .map(str::to_string)
    };
    let encoding = header(http_client::http::header::CONTENT_ENCODING);
    let content_type = header(http_client::http::header::CONTENT_TYPE);
    let mut body = Vec::new();
    let mut reader = response.into_body();
    let mut chunk = vec![0u8; 64 * 1024];
    let mut streamed = false;
    if !head_only {
        loop {
            let read = match reader.read(&mut chunk).await {
                Ok(read) => read,
                Err(error) => {
                    return refusal(
                        502,
                        &format!("The response body from `{host}` stopped early: {error}."),
                    );
                }
            };
            if read == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read]);
            if body.len() > MAX_BODY_BYTES {
                streamed = true;
                break;
            }
        }
    }
    let bytes = body.len();
    let mut close = false;
    match (head_only || streamed, carried_length) {
        (true, Some(length)) => head.push_str(&format!("Content-Length: {length}\r\n")),
        (true, None) if streamed => {
            head.push_str("Connection: close\r\n");
            close = true;
        }
        (true, None) => {}
        _ => head.push_str(&format!("Content-Length: {bytes}\r\n")),
    }
    head.push_str("\r\n");
    let mut wire_bytes = head.clone().into_bytes();
    if !head_only {
        wire_bytes.extend_from_slice(&body);
    }
    let mut log = head;
    let (body_text, notes) = if head_only {
        (String::new(), Vec::new())
    } else {
        crate::codec::readable(
            encoding.as_deref(),
            content_type.as_deref(),
            &body[..body.len().min(MAX_BODY_BYTES)],
            MAX_BODY_BYTES,
        )
    };
    log.push_str(&body_text);
    let mut notes = notes;
    if streamed {
        notes.insert(
            0,
            "Response over 5 MiB streamed to the client; history keeps the first 5 MiB \
             and intercept and match & replace were skipped"
                .into(),
        );
    }
    if version != http_client::http::Version::HTTP_11 && !client_h2 {
        notes.push(format!(
            "The origin answered {version:?}; the client was given HTTP/1.1"
        ));
    }
    Answer {
        wire_bytes,
        log,
        notes,
        status: Some(status.as_u16()),
        bytes,
        error: String::new(),
        tail: streamed.then_some(reader),
        close,
    }
}

#[cfg(test)]
mod tests;
