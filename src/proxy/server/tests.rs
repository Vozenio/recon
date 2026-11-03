use super::*;
use crate::proxy::bridge::Command;
use std::sync::Mutex;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedReceiver;
fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}
struct Origin {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<String>>>,
}
impl Origin {
    async fn start(response: &'static str) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = seen.clone();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let recorded = recorded.clone();
                tokio::spawn(async move {
                    let mut buffered = Vec::new();
                    let mut chunk = vec![0u8; 64 * 1024];
                    loop {
                        let Ok(read) = stream.read(&mut chunk).await else {
                            return;
                        };
                        if read == 0 {
                            return;
                        }
                        buffered.extend_from_slice(&chunk[..read]);
                        let Some(end) = head_end(&buffered[..buffered.len().min(MAX_HEAD_BYTES)])
                        else {
                            continue;
                        };
                        let head = String::from_utf8_lossy(&buffered[..end]).to_string();
                        let length = header_value(&head, "content-length")
                            .and_then(|value| value.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if buffered.len() < end + length {
                            continue;
                        }
                        let whole = String::from_utf8_lossy(&buffered[..end + length]).to_string();
                        recorded.lock().unwrap().push(whole);
                        let _ = stream.write_all(response.as_bytes()).await;
                        let _ = stream.flush().await;
                        buffered.drain(..end + length);
                    }
                });
            }
        });
        Self { addr, seen }
    }
    fn requests(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}
struct TestCa {
    root: rcgen::Certificate,
    issuer: rcgen::Issuer<'static, rcgen::KeyPair>,
}
impl TestCa {
    fn new() -> Arc<Self> {
        let key = rcgen::KeyPair::generate().unwrap();
        let mut params = rcgen::CertificateParams::new(Vec::<String>::new()).unwrap();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        params
            .distinguished_name
            .push(rcgen::DnType::CommonName, "recon test CA");
        let root = params.self_signed(&key).unwrap();
        Arc::new(Self {
            root,
            issuer: rcgen::Issuer::new(params, key),
        })
    }
    fn root_der(&self) -> rustls::pki_types::CertificateDer<'static> {
        self.root.der().clone()
    }
}
impl Certs for TestCa {
    fn server_config(&self, host: &str) -> Result<Arc<rustls::ServerConfig>, String> {
        let key = rcgen::KeyPair::generate().map_err(|e| e.to_string())?;
        let leaf = rcgen::CertificateParams::new(vec![host.to_string()])
            .map_err(|e| e.to_string())?
            .signed_by(&key, &self.issuer)
            .map_err(|e| e.to_string())?;
        let mut config = rustls::ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone(), self.root.der().clone()],
                rustls::pki_types::PrivateKeyDer::Pkcs8(key.serialize_der().into()),
            )
            .map_err(|e| e.to_string())?;
        config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
        Ok(Arc::new(config))
    }
}
struct Canned {
    seen: Arc<Mutex<Vec<String>>>,
    response: &'static str,
}
impl HttpClient for Canned {
    fn user_agent(&self) -> Option<&reqwest::header::HeaderValue> {
        None
    }
    fn proxy(&self) -> Option<&http_client::Url> {
        None
    }
    fn send(
        &self,
        request: http_client::Request<AsyncBody>,
    ) -> futures::future::BoxFuture<'static, http_client::Result<http_client::Response<AsyncBody>>>
    {
        let seen = self.seen.clone();
        let response = self.response;
        Box::pin(async move {
            let (parts, mut body) = request.into_parts();
            let mut bytes = Vec::new();
            futures::AsyncReadExt::read_to_end(&mut body, &mut bytes)
                .await
                .ok();
            let mut text = format!("{} {} HTTP/1.1\r\n", parts.method, parts.uri);
            for (name, value) in &parts.headers {
                text.push_str(&format!(
                    "{}: {}\r\n",
                    name.as_str(),
                    value.to_str().unwrap_or_default()
                ));
            }
            text.push_str("\r\n");
            text.push_str(&String::from_utf8_lossy(&bytes));
            seen.lock().unwrap().push(text);
            let (head, canned_body) = split_message(response);
            let mut lines = head.split("\r\n");
            let status = lines
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|code| code.parse::<u16>().ok())
                .unwrap_or(200);
            let mut builder = http_client::Response::builder().status(status);
            for line in lines {
                if let Some((name, value)) = line.split_once(':') {
                    builder = builder.header(name.trim(), value.trim());
                }
            }
            Ok(builder
                .body(AsyncBody::from(canned_body.as_bytes().to_vec()))
                .unwrap())
        })
    }
}
fn outbound() -> Arc<dyn HttpClient> {
    Arc::new(crate::wire::Client::new().unwrap())
}
fn proxy(client: Arc<dyn HttpClient>) -> (Server, Arc<Intercept>, UnboundedReceiver<Command>) {
    let (bridge, commands) = Bridge::new();
    let intercept = Intercept::new();
    let server = start(
        0,
        false,
        client,
        TestCa::new(),
        intercept.clone(),
        Passthrough::new(),
        Rewrite::new(),
        bridge,
    )
    .unwrap();
    (server, intercept, commands)
}
async fn through(port: u16, request: &str) -> String {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    stream.flush().await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    String::from_utf8_lossy(&answer).to_string()
}
const OK: &str = "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: 5\r\n\r\nhello";

#[test]
fn conflicting_request_lengths_are_logged_and_not_forwarded() {
    runtime().block_on(async {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (server, _, mut commands) = proxy(Arc::new(Canned {
            seen: seen.clone(),
            response: OK,
        }));
        for length in [
            "Content-Length: 1\r\nContent-Length: 2",
            "Content-Length: 1, 2",
            "Content-Length: +2",
        ] {
            let raw = format!(
                "POST http://example.test/up HTTP/1.1\r\nHost: example.test\r\n{length}\r\n\r\n"
            );
            let answer = through(server.port(), &raw).await;
            assert!(answer.starts_with("HTTP/1.1 400"), "{answer}");
            let Some(Command::Record {
                request,
                status,
                error,
                ..
            }) = commands.recv().await
            else {
                panic!("the failure must be recorded");
            };
            assert_eq!(request, raw);
            assert_eq!(status, Some(400));
            assert!(error.contains("Content-Length"));
        }
        assert!(seen.lock().unwrap().is_empty());
    });
}

#[test]
fn proxy_equal_request_lengths_forward_the_original_body() {
    runtime().block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _, _) = proxy(Arc::new(crate::wire::Client::new().unwrap()));
        for length in ["Content-Length: 4\r\nContent-Length: 4", "Content-Length: 4, 4"] {
            let raw = format!("POST http://{}/up HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n{length}\r\n\r\na\r\nb", origin.addr, origin.addr);
            assert!(through(server.port(), &raw).await.starts_with("HTTP/1.1 200"));
        }
        let requests = origin.requests();
        assert_eq!(requests.len(), 2);
        assert!(requests.iter().all(|raw| raw.ends_with("\r\n\r\na\r\nb")));
    });
}

#[test]
fn proxy_chunked_requests_override_lengths_and_close_before_a_pipelined_request() {
    runtime().block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _, _) = proxy(Arc::new(crate::wire::Client::new().unwrap()));
        let raw = format!("POST http://{}/up HTTP/1.1\r\nHost: {}\r\nTransfer-Encoding: chunked\r\nContent-Length: 999999999\r\n\r\n2\r\nok\r\n0\r\n\r\nGET http://{}/extra HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", origin.addr, origin.addr, origin.addr, origin.addr);
        assert!(through(server.port(), &raw).await.starts_with("HTTP/1.1 200"));
        let requests = origin.requests();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].ends_with("\r\n\r\nok"));
        assert!(!requests[0].to_ascii_lowercase().contains("transfer-encoding:"));
        assert!(requests[0].to_ascii_lowercase().contains("content-length: 2"));
    });
}

#[test]
fn proxy_request_transfer_encoding_requires_chunked_as_the_final_coding() {
    for coding in ["notchunked", "chunked, gzip", "chunked, chunked", "gzip"] {
        assert!(
            request_body_framing(&format!(
                "POST / HTTP/1.1\r\nTransfer-Encoding: {coding}\r\n\r\n"
            ))
            .is_err(),
            "{coding}"
        );
    }
    assert_eq!(
        request_body_framing(
            "POST / HTTP/1.1\r\nTransfer-Encoding: gzip\r\nTransfer-Encoding: Chunked\r\n\r\n"
        )
        .unwrap(),
        (0, true)
    );
}

#[test]
fn malformed_or_incomplete_request_bodies_return_a_recorded_error() {
    runtime().block_on(async {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (server, _, mut commands) = proxy(Arc::new(Canned { seen: seen.clone(), response: OK }));
        for (headers, body) in [("Transfer-Encoding: chunked", "2\r\nokXX"), ("Content-Length: 5", "hi")] {
            let raw = format!("POST http://example.test/up HTTP/1.1\r\nHost: example.test\r\n{headers}\r\n\r\n{body}");
            let mut stream = TcpStream::connect(server.addr()).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            stream.shutdown().await.unwrap();
            let mut answer = Vec::new();
            stream.read_to_end(&mut answer).await.unwrap();
            assert!(answer.starts_with(b"HTTP/1.1 400"), "{}", String::from_utf8_lossy(&answer));
            let Some(Command::Record { status, error, .. }) = commands.recv().await else { panic!("the body failure must be recorded"); };
            assert_eq!(status, Some(400));
            assert!(!error.is_empty());
        }
        assert!(seen.lock().unwrap().is_empty());
    });
}

#[test]
fn proxy_gzip_chunked_request_bodies_are_decoded_before_forwarding() {
    runtime().block_on(async {
        use std::io::Write;
        let origin = Origin::start(OK).await;
        let (server, _, _) = proxy(Arc::new(crate::wire::Client::new().unwrap()));
        let plain = "第一行\r\n第二行";
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(plain.as_bytes()).unwrap();
        let compressed = gzip.finish().unwrap();
        let mut request = format!("POST http://{}/up HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nTransfer-Encoding: gzip\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n", origin.addr, origin.addr, compressed.len()).into_bytes();
        request.extend_from_slice(&compressed);
        request.extend_from_slice(b"\r\n0\r\n\r\n");
        let mut stream = TcpStream::connect(server.addr()).await.unwrap();
        stream.write_all(&request).await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        assert!(answer.starts_with(b"HTTP/1.1 200"));
        let requests = origin.requests();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].ends_with(plain));
        assert!(!requests[0].to_ascii_lowercase().contains("transfer-encoding:"));
    });
}
async fn through_tunnel(
    addr: SocketAddr,
    host: &str,
    root: rustls::pki_types::CertificateDer<'static>,
    request: &str,
) -> String {
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(format!("CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n").as_bytes())
        .await
        .unwrap();
    let mut established = vec![0u8; 128];
    let read = stream.read(&mut established).await.unwrap();
    let established = String::from_utf8_lossy(&established[..read]).to_string();
    assert!(
        established.starts_with("HTTP/1.1 200"),
        "the tunnel was refused: {established}"
    );
    let mut roots = rustls::RootCertStore::empty();
    roots.add(root).unwrap();
    let mut config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    let name = rustls::pki_types::ServerName::try_from(host.to_string()).unwrap();
    let mut tls = tokio_rustls::TlsConnector::from(Arc::new(config))
        .connect(name, stream)
        .await
        .expect("the client must accept the minted leaf");
    assert_eq!(
        tls.get_ref().1.alpn_protocol(),
        Some(&b"http/1.1"[..]),
        "nothing downstream of here can show an h2 frame as text"
    );
    tls.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    tls.read_to_end(&mut answer).await.unwrap();
    String::from_utf8_lossy(&answer).to_string()
}
#[test]
fn a_proxied_request_reaches_the_origin_and_the_answer_comes_back_whole() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, _commands) = proxy(outbound());
        let answer = through(
            server.port(),
            &format!(
                "GET http://{}/x HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(answer.contains("content-type: text/plain"), "{answer}");
        assert!(answer.ends_with("hello"), "{answer}");
        let seen = origin.requests();
        assert_eq!(seen.len(), 1, "{seen:?}");
        assert!(seen[0].starts_with("GET /x HTTP/1.1"), "{}", seen[0]);
    });
}
#[test]
fn a_body_arrives_at_the_origin_unchanged() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, _commands) = proxy(outbound());
        through(
            server.port(),
            &format!(
                "POST http://{}/p HTTP/1.1\r\nHost: {}\r\nContent-Length: 9\r\n\
                     Connection: close\r\n\r\n{{\"a\":123}}",
                origin.addr, origin.addr
            ),
        )
        .await;
        let seen = origin.requests();
        assert!(seen[0].ends_with("{\"a\":123}"), "{}", seen[0]);
    });
}
#[test]
fn a_client_waiting_on_100_continue_is_let_through() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, _commands) = proxy(outbound());
        let mut stream = TcpStream::connect(("127.0.0.1", server.port()))
            .await
            .unwrap();
        stream
            .write_all(
                format!(
                    "POST http://{}/upload HTTP/1.1\r\nHost: {}\r\nContent-Length: 4\r\n\
                         Expect: 100-continue\r\nConnection: close\r\n\r\n",
                    origin.addr, origin.addr
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut interim = vec![0u8; 64];
        let read = stream.read(&mut interim).await.unwrap();
        assert!(
            String::from_utf8_lossy(&interim[..read]).starts_with("HTTP/1.1 100 Continue"),
            "{}",
            String::from_utf8_lossy(&interim[..read])
        );
        stream.write_all(b"body").await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        assert!(
            String::from_utf8_lossy(&answer).starts_with("HTTP/1.1 200 OK"),
            "{}",
            String::from_utf8_lossy(&answer)
        );
        let seen = origin.requests().remove(0);
        assert!(seen.ends_with("body"), "{seen}");
        assert!(
            !seen.to_ascii_lowercase().contains("expect:"),
            "the origin is not asked to negotiate something already done: {seen}"
        );
    });
}
#[test]
fn hop_by_hop_headers_do_not_leave_the_proxy() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, _commands) = proxy(outbound());
        through(
            server.port(),
            &format!(
                "GET http://{}/x HTTP/1.1\r\nHost: {}\r\nProxy-Connection: keep-alive\r\n\
                     Proxy-Authorization: Basic c2VjcmV0\r\nKeep-Alive: timeout=5\r\n\
                     TE: trailers\r\nTrailer: X-Late\r\nUpgrade: h2c\r\n\
                     X-Kept: yes\r\nConnection: close, X-Also-Hop\r\nX-Also-Hop: no\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        let seen = origin.requests().remove(0).to_ascii_lowercase();
        for gone in [
            "proxy-connection",
            "proxy-authorization",
            "keep-alive:",
            "te:",
            "trailer:",
            "upgrade:",
            "x-also-hop",
        ] {
            assert!(!seen.contains(gone), "`{gone}` reached the origin:\n{seen}");
        }
        assert!(seen.contains("x-kept: yes"), "{seen}");
    });
}
#[test]
fn the_exchange_reaches_the_bridge() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, mut commands) = proxy(outbound());
        through(
            server.port(),
            &format!(
                "GET http://{}/logged HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        let Some(Command::Record {
            request,
            response,
            host,
            status,
            bytes,
            error,
            ..
        }) = commands.recv().await
        else {
            panic!("the exchange never reached the Logger");
        };
        assert!(request.starts_with("GET http://"), "{request}");
        assert!(request.contains("/logged"), "{request}");
        assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");
        assert_eq!(host, origin.addr.to_string());
        assert_eq!(status, Some(200));
        assert_eq!(bytes, 5);
        assert!(error.is_empty(), "{error}");
    });
}
#[test]
fn a_failure_is_recorded_rather_than_swallowed() {
    let runtime = runtime();
    runtime.block_on(async {
        let (server, _intercept, mut commands) = proxy(outbound());
        let answer = through(
            server.port(),
            "GET http://127.0.0.1:1/ HTTP/1.1\r\nHost: 127.0.0.1:1\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 502 Bad Gateway"), "{answer}");
        let Some(Command::Record { error, status, .. }) = commands.recv().await else {
            panic!("a failed exchange must still reach the Logger");
        };
        assert_eq!(status, Some(502));
        assert!(error.contains("refused the connection"), "{error}");
    });
}
fn decide(mut commands: UnboundedReceiver<Command>, decision: Decision) -> Arc<Mutex<Vec<String>>> {
    let held = Arc::new(Mutex::new(Vec::new()));
    let recorded = held.clone();
    tokio::spawn(async move {
        while let Some(command) = commands.recv().await {
            if let Command::Hold { raw, reply, .. } = command {
                recorded.lock().unwrap().push(raw);
                let _ = reply.send(decision.clone());
            }
        }
    });
    held
}
fn window(
    mut commands: UnboundedReceiver<Command>,
    answer: impl Fn(Direction, String) -> Decision + Send + 'static,
) -> UnboundedReceiver<Command> {
    let (records, recorded) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Some(command) = commands.recv().await {
            match command {
                Command::Hold {
                    direction,
                    raw,
                    reply,
                    ..
                } => {
                    let _ = reply.send(answer(direction, raw));
                }
                record => {
                    let _ = records.send(record);
                }
            }
        }
    });
    recorded
}
#[test]
fn a_held_request_arrives_at_the_origin_as_it_was_edited() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, intercept, commands) = proxy(outbound());
        intercept.set(Rules {
            enabled: true,
            requests: true,
            ..Rules::default()
        });
        let replacement = format!(
            "GET http://{}/edited HTTP/1.1\r\nHost: {}\r\nX-Added: by-the-user\r\n\
                 Connection: close\r\n\r\n",
            origin.addr, origin.addr
        );
        let held = Arc::new(Mutex::new(Vec::new()));
        let shown = held.clone();
        let mut records = window(commands, move |_, raw| {
            shown.lock().unwrap().push(raw);
            Decision::Forward(replacement.clone())
        });
        let answer = through(
            server.port(),
            &format!(
                "GET http://{}/original HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(
            held.lock().unwrap()[0].contains("/original"),
            "the user is shown what arrived"
        );
        let seen = origin.requests().remove(0);
        assert!(
            seen.starts_with("GET /edited"),
            "the edit is what is sent: {seen}"
        );
        assert!(
            seen.to_ascii_lowercase().contains("x-added: by-the-user"),
            "{seen}"
        );
        let Some(Command::Record {
            edited, request, ..
        }) = records.recv().await
        else {
            panic!("an edited exchange must still reach the Logger");
        };
        assert!(edited, "the row has to say the user changed this one");
        assert!(
            request.contains("/edited"),
            "and the row keeps what went out, not what came in: {request}"
        );
    });
}
#[test]
fn a_message_forwarded_unchanged_is_not_recorded_as_edited() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, intercept, commands) = proxy(outbound());
        intercept.set(Rules {
            enabled: true,
            requests: true,
            responses: true,
            ..Rules::default()
        });
        let mut records = window(commands, |_, raw| Decision::Forward(raw));
        let answer = through(
            server.port(),
            &format!(
                "GET http://{}/untouched HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(answer.ends_with("hello"), "{answer}");
        assert_eq!(origin.requests().len(), 1);
        let Some(Command::Record { edited, .. }) = records.recv().await else {
            panic!("a held-then-released exchange must reach the Logger");
        };
        assert!(
            !edited,
            "a tick here would be a lie, and one lie makes the column useless"
        );
    });
}
#[test]
fn an_exchange_that_was_never_held_is_not_recorded_as_edited() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, mut commands) = proxy(outbound());
        through(
            server.port(),
            &format!(
                "GET http://{}/straight-through HTTP/1.1\r\nHost: {}\r\n\
                     Connection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        let Some(Command::Record { edited, .. }) = commands.recv().await else {
            panic!("the exchange never reached the Logger");
        };
        assert!(!edited);
    });
}
#[test]
fn an_edited_response_is_recorded_as_edited() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, intercept, commands) = proxy(outbound());
        intercept.set(Rules {
            enabled: true,
            responses: true,
            ..Rules::default()
        });
        let mut records = window(commands, |direction, raw| {
            assert_eq!(direction, Direction::Response, "only answers are held here");
            assert!(
                raw.starts_with("HTTP/1.1 200 OK"),
                "the user sees the real answer: {raw}"
            );
            Decision::Forward("HTTP/1.1 418 I'm a teapot\r\nContent-Length: 6\r\n\r\nteapot".into())
        });
        let answer = through(
            server.port(),
            &format!(
                "GET http://{}/answered HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        assert!(
            answer.starts_with("HTTP/1.1 418") && answer.ends_with("teapot"),
            "the client is given the rewrite byte for byte: {answer}"
        );
        let Some(Command::Record {
            edited, response, ..
        }) = records.recv().await
        else {
            panic!("an edited answer must still reach the Logger");
        };
        assert!(edited, "the user rewrote the answer this row is about");
        assert!(response.starts_with("HTTP/1.1 418"), "{response}");
    });
}
#[test]
fn a_dropped_request_never_reaches_the_origin() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, intercept, commands) = proxy(outbound());
        intercept.set(Rules {
            enabled: true,
            requests: true,
            ..Rules::default()
        });
        decide(commands, Decision::Drop);
        let answer = through(
            server.port(),
            &format!(
                "GET http://{}/never HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        assert!(
            answer.is_empty(),
            "a dropped request answers nothing: {answer}"
        );
        assert!(origin.requests().is_empty(), "{:?}", origin.requests());
    });
}
#[test]
fn interception_only_holds_the_hosts_it_was_scoped_to() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, intercept, commands) = proxy(outbound());
        intercept.set(Rules {
            enabled: true,
            requests: true,
            hosts: vec!["example.com".into()],
            ..Rules::default()
        });
        decide(commands, Decision::Drop);
        let answer = through(
            server.port(),
            &format!(
                "GET http://{}/out-of-scope HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert_eq!(origin.requests().len(), 1);
    });
}
#[test]
fn a_non_utf8_body_reaches_the_client_byte_for_byte() {
    let runtime = runtime();
    runtime.block_on(async {
        let png: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let body = png.to_vec();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let body = body.clone();
                tokio::spawn(async move {
                    let mut scratch = [0u8; 2048];
                    let _ = stream.read(&mut scratch).await;
                    let mut answer = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
                        body.len()
                    )
                    .into_bytes();
                    answer.extend_from_slice(&body);
                    let _ = stream.write_all(&answer).await;
                    let _ = stream.flush().await;
                });
            }
        });
        let (server, _intercept, mut commands) = proxy(outbound());
        let mut stream = TcpStream::connect(("127.0.0.1", server.port()))
            .await
            .unwrap();
        stream
            .write_all(
                format!(
                    "GET http://{addr}/i.png HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        assert!(answer.ends_with(png), "the wire gets the original bytes");
        let Some(Command::Record {
            response, notes, ..
        }) = commands.recv().await
        else {
            panic!("no record");
        };
        assert_eq!(
            notes,
            vec!["Binary body (8 bytes, image/png) not shown".to_string()],
            "the Logger says why it looks like that"
        );
        assert!(
            !response.contains('['),
            "and the explanation stays out of the message: {response}"
        );
    });
}
#[test]
fn the_proxy_refuses_to_proxy_to_itself() {
    let runtime = runtime();
    runtime.block_on(async {
        let (server, _intercept, _commands) = proxy(outbound());
        let port = server.port();
        let answer = through(
            port,
            &format!(
                "GET http://127.0.0.1:{port}/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\
                     Connection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 421"), "{answer}");
    });
}
#[test]
fn a_keep_alive_connection_carries_a_second_request() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, _commands) = proxy(outbound());
        let mut stream = TcpStream::connect(("127.0.0.1", server.port()))
            .await
            .unwrap();
        for path in ["/one", "/two"] {
            stream
                .write_all(
                    format!(
                        "GET http://{}{path} HTTP/1.1\r\nHost: {}\r\n\r\n",
                        origin.addr, origin.addr
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            let mut answer = vec![0u8; 512];
            let read = stream.read(&mut answer).await.unwrap();
            assert!(
                String::from_utf8_lossy(&answer[..read]).starts_with("HTTP/1.1 200 OK"),
                "{path} was not answered on the reused connection"
            );
        }
        let seen = origin.requests();
        assert_eq!(seen.len(), 2, "{seen:?}");
    });
}
#[test]
fn https_through_connect_is_decrypted_and_re_encrypted() {
    let runtime = runtime();
    runtime.block_on(async {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let client = Arc::new(Canned {
            seen: seen.clone(),
            response: OK,
        });
        let (bridge, mut commands) = Bridge::new();
        let ca = TestCa::new();
        let root = ca.root_der();
        let server = start(
            0,
            false,
            client,
            ca,
            Intercept::new(),
            Passthrough::new(),
            Rewrite::new(),
            bridge,
        )
        .unwrap();
        let answer = through_tunnel(
            server.addr(),
            "secret.example",
            root,
            "GET /inside HTTP/1.1\r\nHost: secret.example\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(answer.ends_with("hello"), "{answer}");
        let forwarded = seen.lock().unwrap().clone();
        assert!(
            forwarded[0].starts_with("GET https://secret.example/inside"),
            "the tunnelled request is forwarded as https to the name in the CONNECT: {}",
            forwarded[0]
        );
        let Some(Command::Record { host, status, .. }) = commands.recv().await else {
            panic!("a tunnelled exchange must reach the Logger too");
        };
        assert_eq!(host, "secret.example");
        assert_eq!(status, Some(200));
    });
}
#[test]
fn https_h2_through_connect_is_translated_and_supports_multiple_streams() {
    let runtime = runtime();
    runtime.block_on(async {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let client = Arc::new(Canned {
            seen: seen.clone(),
            response: OK,
        });
        let (bridge, mut commands) = Bridge::new();
        let ca = TestCa::new();
        let root = ca.root_der();
        let server = start(
            0,
            false,
            client,
            ca,
            Intercept::new(),
            Passthrough::new(),
            Rewrite::new(),
            bridge,
        )
        .unwrap();
        let host = "h2.example";
        let mut stream = TcpStream::connect(server.addr()).await.unwrap();
        stream
            .write_all(
                format!("CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n").as_bytes(),
            )
            .await
            .unwrap();
        let mut established = [0u8; 128];
        let read = stream.read(&mut established).await.unwrap();
        assert!(String::from_utf8_lossy(&established[..read]).starts_with("HTTP/1.1 200"));
        let mut roots = rustls::RootCertStore::empty();
        roots.add(root).unwrap();
        let mut config = rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"h2".to_vec()];
        let name = rustls::pki_types::ServerName::try_from(host.to_string()).unwrap();
        let tls = tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(name, stream)
            .await
            .unwrap();
        assert_eq!(tls.get_ref().1.alpn_protocol(), Some(&b"h2"[..]));
        let (mut sender, connection) = h2::client::handshake(tls).await.unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        let (first, _) = sender
            .send_request(
                http_client::http::Request::builder()
                    .method("GET")
                    .uri("https://h2.example/one")
                    .body(())
                    .unwrap(),
                true,
            )
            .unwrap();
        let (second, _) = sender
            .send_request(
                http_client::http::Request::builder()
                    .method("POST")
                    .uri("https://h2.example/two")
                    .header("content-type", "application/json")
                    .header("cookie", "csrf=a")
                    .header("cookie", "session=b==")
                    .body(())
                    .unwrap(),
                true,
            )
            .unwrap();
        let mut response = first.await.unwrap();
        assert_eq!(response.status(), 200);
        let mut first_body = Vec::new();
        while let Some(chunk) = response.body_mut().data().await {
            first_body.extend_from_slice(&chunk.unwrap());
        }
        assert_eq!(first_body, b"hello");
        let mut second_response = second.await.unwrap();
        assert_eq!(second_response.status(), 200);
        while second_response.body_mut().data().await.is_some() {}
        let forwarded = seen.lock().unwrap().clone();
        assert_eq!(forwarded.len(), 2, "{forwarded:?}");
        assert!(
            forwarded
                .iter()
                .any(|request| request.starts_with("GET https://h2.example/one"))
        );
        assert!(
            forwarded
                .iter()
                .any(|request| request.starts_with("POST https://h2.example/two"))
        );
        let mut records = 0;
        while records < 2 {
            if let Some(Command::Record {
                request,
                secure,
                status,
                ..
            }) = commands.recv().await
            {
                assert!(secure);
                assert_eq!(status, Some(200));
                if request.starts_with("POST ") {
                    assert_eq!(
                        crate::inspect::inspect(&request)
                            .cookies
                            .iter()
                            .map(|param| (param.name.as_str(), param.value.as_str()))
                            .collect::<Vec<_>>(),
                        [("csrf", "a"), ("session", "b==")]
                    );
                    assert_eq!(
                        request
                            .lines()
                            .filter(|line| line.starts_with("cookie:"))
                            .count(),
                        2,
                        "the captured H2 fields remain available for inspection"
                    );
                }
                records += 1;
            }
        }
    });
}
#[test]
fn the_real_certificate_authority_is_what_the_listener_asks_for() {
    let runtime = runtime();
    runtime.block_on(async {
        let state = tempfile::tempdir().unwrap();
        let authority = crate::proxy::ca::CertificateAuthority::load_or_create_in(state.path())
            .map_err(|error| error.to_string())
            .expect("a throwaway authority");
        let root = rustls_pemfile::certs(&mut authority.root_certificate_pem().as_bytes())
            .next()
            .expect("a root certificate in the PEM")
            .expect("valid PEM");
        let seen = Arc::new(Mutex::new(Vec::new()));
        let client = Arc::new(Canned {
            seen: seen.clone(),
            response: OK,
        });
        let (bridge, _commands) = Bridge::new();
        let server = start(
            0,
            false,
            client,
            Arc::new(authority),
            Intercept::new(),
            Passthrough::new(),
            Rewrite::new(),
            bridge,
        )
        .unwrap();
        let answer = through_tunnel(
            server.addr(),
            "real.example",
            root,
            "GET /x HTTP/1.1\r\nHost: real.example\r\nConnection: close\r\n\r\n",
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
        assert!(
            seen.lock().unwrap()[0].starts_with("GET https://real.example/x"),
            "{:?}",
            seen.lock().unwrap()
        );
    });
}
#[test]
fn the_window_owns_the_switch_and_the_connections_read_it() {
    let intercept = Intercept::new();
    assert_eq!(intercept.rules(), Rules::default());
    assert!(!intercept.holds(Direction::Request, "example.com"));
    let reader = intercept.clone();
    intercept.set(Rules {
        enabled: true,
        requests: true,
        responses: false,
        hosts: vec!["example.com".into()],
        ..Rules::default()
    });
    assert!(reader.holds(Direction::Request, "example.com"));
    assert!(!reader.holds(Direction::Response, "example.com"));
    assert!(!reader.holds(Direction::Request, "other.test"));
    let mut scoped = reader.rules();
    scoped.in_scope_only = true;
    scoped.scope_hosts = vec!["api.example.com".into()];
    reader.set(scoped);
    assert!(reader.holds(Direction::Request, "api.example.com"));
    assert!(!reader.holds(Direction::Request, "example.com"));
    assert_eq!(reader.rules().hosts, vec!["example.com".to_string()]);
}
#[test]
#[ignore = "makes a real request to example.com"]
fn a_client_that_trusts_our_root_reaches_a_real_host_through_the_tunnel() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let authority = crate::proxy::ca::CertificateAuthority::load_or_create_in(directory.path())
        .expect("an authority");
    let root = authority.root_certificate_pem().to_string();
    let (bridge, mut commands) = Bridge::new();
    let server = start(
        0,
        false,
        outbound(),
        Arc::new(authority),
        Intercept::new(),
        Passthrough::new(),
        Rewrite::new(),
        bridge,
    )
    .expect("a listener");
    let runtime = runtime();
    let status = runtime.block_on(async {
        let client = reqwest::Client::builder()
            .add_root_certificate(reqwest::Certificate::from_pem(root.as_bytes()).expect("a root"))
            .proxy(
                reqwest::Proxy::all(format!("http://127.0.0.1:{}", server.port()))
                    .expect("a proxy"),
            )
            .build()
            .expect("a client");
        client
            .get("https://example.com/")
            .send()
            .await
            .expect("a response through the tunnel")
            .status()
    });
    assert!(status.is_success(), "{status}");
    let recorded = commands.try_recv().expect("an exchange reached the bridge");
    match recorded {
        Command::Record { host, status, .. } => {
            assert_eq!(host, "example.com");
            assert_eq!(status, Some(200));
        }
        _ => panic!("nothing was being intercepted"),
    }
}
#[test]
fn dropping_the_listener_frees_the_port() {
    let (bridge, _commands) = Bridge::new();
    let first = start(
        0,
        false,
        outbound(),
        TestCa::new(),
        Intercept::new(),
        Passthrough::new(),
        Rewrite::new(),
        bridge.clone(),
    )
    .unwrap();
    let port = first.port();
    drop(first);
    let second = start(
        port,
        false,
        outbound(),
        TestCa::new(),
        Intercept::new(),
        Passthrough::new(),
        Rewrite::new(),
        bridge,
    )
    .expect("the port must be free once dropped");
    assert_eq!(second.port(), port);
}

#[test]
fn passthrough_matches_named_hosts_and_their_subdomains_only() {
    let passthrough = Passthrough::default();
    assert!(
        !passthrough.matches("accounts.google.com"),
        "an empty list passes nothing through — the opposite of an empty scope"
    );
    passthrough.set(vec!["*.apple.com".into(), "push.example.io".into()]);
    assert!(passthrough.matches("push.example.io"));
    assert!(passthrough.matches("gateway.push.apple.com"));
    assert!(passthrough.matches("apple.com"));
    assert!(passthrough.matches("apple.com:443"));
    assert!(!passthrough.matches("notapple.com"));
    assert!(!passthrough.matches("apple.com.evil.test"));
}
#[test]
fn match_and_replace_rewrites_a_request_header_and_body_and_fixes_content_length() {
    let rewrite = Rewrite::default();
    rewrite.set(vec![
        Rule {
            part: Part::RequestHeader,
            find: "^User-Agent:.*".into(),
            replace: "User-Agent: recon-test".into(),
            regex: true,
            hosts: Vec::new(),
        },
        Rule {
            part: Part::RequestBody,
            find: "admin".into(),
            replace: "anonymous".into(),
            regex: false,
            hosts: vec!["example.com".into()],
        },
        Rule {
            part: Part::RequestBody,
            find: "user".into(),
            replace: "nobody".into(),
            regex: false,
            hosts: vec!["other.test".into()],
        },
    ]);
    let raw = "POST /login HTTP/1.1\r\nHost: example.com\r\n\
               User-Agent: curl/8\r\nContent-Length: 11\r\n\r\nuser=admin!";
    let out = rewrite
        .request(raw.as_bytes(), "example.com")
        .expect("the request changed");
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("User-Agent: recon-test"), "{text}");
    assert!(
        !text.contains("curl/8"),
        "the whole header line was replaced"
    );
    assert!(text.ends_with("user=anonymous!"), "{text}");
    assert!(
        !text.contains("nobody"),
        "the other.test rule is out of scope here"
    );
    assert!(
        text.contains("Content-Length: 15"),
        "the length follows the longer body: {text}"
    );
    let scoped = Rewrite::default();
    scoped.set(vec![Rule {
        part: Part::RequestBody,
        find: "admin".into(),
        replace: "x".into(),
        regex: false,
        hosts: vec!["other.test".into()],
    }]);
    assert!(scoped.request(raw.as_bytes(), "example.com").is_none());
    assert!(scoped.request(raw.as_bytes(), "sub.other.test").is_some());
}
#[test]
fn match_and_replace_rewrites_a_response_body_and_ignores_the_request_side() {
    let rewrite = Rewrite::default();
    rewrite.set(vec![Rule {
        part: Part::ResponseBody,
        find: "</head>".into(),
        replace: "<script></head>".into(),
        regex: false,
        hosts: Vec::new(),
    }]);
    let raw = "HTTP/1.1 200 OK\r\nContent-Length: 13\r\n\r\n<html></head>";
    let out = rewrite
        .response(raw.as_bytes(), "any.host")
        .expect("the response changed");
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("<html><script></head>"), "{text}");
    assert!(text.contains("Content-Length: 21"), "{text}");
    assert!(
        rewrite.request(raw.as_bytes(), "any.host").is_none(),
        "a response rule never touches the request side"
    );
}
#[test]
fn a_request_line_that_was_rewritten_into_origin_form_keeps_its_scheme() {
    let parsed = dissect("GET /p HTTP/1.1\r\nHost: origin.test\r\n\r\n", None).unwrap();
    assert_eq!(parsed.url, "http://origin.test/p");
    let tunnelled = dissect("GET /p HTTP/1.1\r\n\r\n", Some("origin.test")).unwrap();
    assert_eq!(tunnelled.url, "https://origin.test/p");
}
#[test]
fn chunked_body_reassembles_across_chunks_trailers_and_crlf_data() {
    let runtime = runtime();
    runtime.block_on(async {
        use tokio::io::AsyncWriteExt as _;
        let raw = "4\r\nWiki\r\n5\r\npedia\r\ne\r\n in\r\n\r\nchunks.\r\n0\r\nTrailer: x\r\n\r\n";
        let (mut client, server) = tokio::io::duplex(4096);
        client.write_all(raw.as_bytes()).await.unwrap();
        drop(client);
        let mut wire = Wire::new(server);
        let body = wire.chunked().await.unwrap();
        assert_eq!(body, b"Wikipedia in\r\n\r\nchunks.");
    });
}
#[test]
fn a_non_hex_chunk_size_is_an_error() {
    let runtime = runtime();
    runtime.block_on(async {
        use tokio::io::AsyncWriteExt as _;
        let (mut client, server) = tokio::io::duplex(64);
        client.write_all(b"zz\r\ndata\r\n0\r\n\r\n").await.unwrap();
        drop(client);
        let mut wire = Wire::new(server);
        assert!(wire.chunked().await.is_err());
    });
}
struct Big {
    size: usize,
    declared: bool,
}
impl HttpClient for Big {
    fn user_agent(&self) -> Option<&reqwest::header::HeaderValue> {
        None
    }
    fn proxy(&self) -> Option<&http_client::Url> {
        None
    }
    fn send(
        &self,
        _: http_client::Request<AsyncBody>,
    ) -> futures::future::BoxFuture<'static, http_client::Result<http_client::Response<AsyncBody>>>
    {
        let size = self.size;
        let declared = self.declared;
        Box::pin(async move {
            let mut builder = http_client::Response::builder()
                .status(200)
                .header("Content-Type", "application/octet-stream");
            if declared {
                builder = builder.header("Content-Length", size.to_string());
            }
            Ok(builder.body(AsyncBody::from(vec![b'x'; size])).unwrap())
        })
    }
}
fn body_of(answer: &[u8]) -> &[u8] {
    let end = head_end(answer).expect("the answer has a head");
    &answer[end..]
}
async fn through_bytes(port: u16, request: &str) -> Vec<u8> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    answer
}

async fn binary_origin(reply: Vec<u8>) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = Vec::new();
        let mut byte = [0];
        while !request.ends_with(b"\r\n\r\n") {
            if stream.read(&mut byte).await.unwrap() == 0 {
                return;
            }
            request.push(byte[0]);
        }
        stream.write_all(&reply).await.unwrap();
    });
    addr
}

#[test]
fn the_shipping_client_forwards_large_fixed_chunked_and_encoded_responses_whole() {
    use std::io::Write;
    runtime().block_on(async {
        let payload = vec![b'x'; 6 * 1024 * 1024];
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::none());
        encoder.write_all(&payload).unwrap();
        let gzip = encoder.finish().unwrap();
        for mode in 0..4 {
            let (header, data, expected) = match mode {
                0 => (format!("Content-Length: {}\r\n", payload.len()), payload.clone(), payload.as_slice()),
                1 => ("Transfer-Encoding: chunked\r\n".into(), payload.clone(), payload.as_slice()),
                2 => (format!("Content-Encoding: gzip\r\nContent-Length: {}\r\n", gzip.len()), gzip.clone(), gzip.as_slice()),
                _ => ("Transfer-Encoding: gzip, chunked\r\n".into(), gzip.clone(), payload.as_slice()),
            };
            let mut reply = format!("HTTP/1.1 200 OK\r\n{header}Connection: close\r\n\r\n").into_bytes();
            if mode == 1 || mode == 3 {
                for chunk in data.chunks(32001) {
                    reply.extend_from_slice(format!("{:x}\r\n", chunk.len()).as_bytes());
                    reply.extend_from_slice(chunk);
                    reply.extend_from_slice(b"\r\n");
                }
                reply.extend_from_slice(b"0\r\nX-Trailer: complete\r\n\r\n");
            } else { reply.extend_from_slice(&data); }
            let origin = binary_origin(reply).await;
            let (server, _, mut commands) = proxy(outbound());
            let request = format!("GET http://{origin}/fixture HTTP/1.1\r\nHost: {origin}\r\nConnection: close\r\n\r\n");
            let response = tokio::time::timeout(Duration::from_secs(15), through_bytes(server.port(), &request)).await.unwrap();
            assert_eq!(body_of(&response), expected, "encoding mode {mode}");
            let Some(Command::Record { bytes, response, error, .. }) = commands.recv().await else { panic!("missing capture"); };
            assert_eq!(bytes, expected.len());
            assert!(error.is_empty(), "{error}");
            assert!(response.len() <= MAX_BODY_BYTES + 1024);
        }
    });
}

#[test]
fn an_interrupted_large_response_is_recorded_as_incomplete() {
    runtime().block_on(async {
        let size = 6 * 1024 * 1024;
        let mut reply =
            format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", size + 1000).into_bytes();
        reply.extend(vec![b'x'; size]);
        let origin = binary_origin(reply).await;
        let (server, _, mut commands) = proxy(outbound());
        let request = format!(
            "GET http://{origin}/fixture HTTP/1.1\r\nHost: {origin}\r\nConnection: close\r\n\r\n"
        );
        let _ = tokio::time::timeout(
            Duration::from_secs(15),
            through_bytes(server.port(), &request),
        )
        .await
        .unwrap();
        let Some(Command::Record { error, notes, .. }) = commands.recv().await else {
            panic!("missing capture");
        };
        assert!(error.contains("stopped early"), "{error}");
        assert!(
            notes
                .iter()
                .any(|note| note.contains("not forwarded completely"))
        );
    });
}
#[test]
fn a_response_over_the_history_limit_reaches_the_client_whole() {
    let runtime = runtime();
    runtime.block_on(async {
        let size = MAX_BODY_BYTES + 1024 * 1024;
        for declared in [true, false] {
            let (server, _intercept, mut commands) = proxy(Arc::new(Big { size, declared }));
            let answer = through_bytes(
                server.port(),
                "GET http://example.test/big HTTP/1.1\r\nHost: example.test\r\n\r\n",
            )
            .await;
            let head = String::from_utf8_lossy(&answer[..head_end(&answer).unwrap()]).to_string();
            assert!(head.starts_with("HTTP/1.1 200"), "{head}");
            assert_eq!(body_of(&answer).len(), size, "declared: {declared}");
            if declared {
                assert!(head.contains(&format!("Content-Length: {size}")), "{head}");
            } else {
                assert!(head.contains("Connection: close"), "{head}");
            }
            let Some(Command::Record {
                bytes,
                notes,
                response,
                ..
            }) = commands.recv().await
            else {
                panic!("a streamed response must still be logged");
            };
            assert_eq!(bytes, size);
            assert!(
                notes.iter().any(|note| note.contains("streamed")),
                "{notes:?}"
            );
            assert!(
                response.len() <= MAX_BODY_BYTES + 1024,
                "history keeps a bounded copy"
            );
        }
    });
}
#[test]
fn an_upload_over_the_limit_gets_a_413_before_any_body_is_sent() {
    let runtime = runtime();
    runtime.block_on(async {
        let (server, _intercept, mut commands) = proxy(outbound());
        let answer = through(
            server.port(),
            &format!(
                "POST http://example.test/up HTTP/1.1\r\nHost: example.test\r\n\
                 Content-Length: {}\r\nExpect: 100-continue\r\n\r\n",
                MAX_REQUEST_BYTES + 1
            ),
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 413"), "{answer}");
        assert!(!answer.contains("100 Continue"), "{answer}");
        let Some(Command::Record { status, error, .. }) = commands.recv().await else {
            panic!("a refused upload must be logged");
        };
        assert_eq!(status, Some(413));
        assert!(error.contains("larger than"), "{error}");
    });
}
#[test]
fn a_body_between_the_history_and_upload_limits_is_forwarded_whole() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(OK).await;
        let (server, _intercept, mut commands) = proxy(outbound());
        let size = MAX_BODY_BYTES + 1024 * 1024;
        let request = format!(
            "POST http://{}/up HTTP/1.1\r\nHost: {}\r\nContent-Length: {size}\r\n\
             Connection: close\r\n\r\n{}",
            origin.addr,
            origin.addr,
            "y".repeat(size)
        );
        let answer = through(server.port(), &request).await;
        assert!(
            answer.starts_with("HTTP/1.1 200"),
            "{}",
            &answer[..answer.len().min(900)]
        );
        let seen = origin.requests();
        assert_eq!(body_of(seen[0].as_bytes()).len(), size);
        let Some(Command::Record { notes, request, .. }) = commands.recv().await else {
            panic!("the upload must be logged");
        };
        assert!(
            notes.iter().any(|note| note.contains("untouched")),
            "{notes:?}"
        );
        assert!(request.len() < size, "history keeps a bounded copy");
    });
}
#[test]
fn a_chunk_size_that_would_overflow_is_refused_not_a_panic() {
    let runtime = runtime();
    runtime.block_on(async {
        use tokio::io::AsyncWriteExt as _;
        let (mut client, server) = tokio::io::duplex(256);
        client
            .write_all(b"4\r\nabcd\r\nffffffffffffffff\r\nzz\r\n")
            .await
            .unwrap();
        drop(client);
        let mut wire = Wire::new(server);
        let error = wire.chunked().await.unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::FileTooLarge);
    });
}

async fn echo_socket_origin() -> SocketAddr {
    use crate::websocket::{Opcode, Watcher, accept_for, encode_frame};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let Ok((mut stream, _)) = listener.accept().await else {
            return;
        };
        let mut wire = Wire::new(&mut stream);
        let head = wire.head().await.unwrap().unwrap();
        let head = String::from_utf8_lossy(&head).to_string();
        assert!(
            head.starts_with("GET /chat HTTP/1.1"),
            "origin-form target: {head}"
        );
        assert!(
            !head.to_ascii_lowercase().contains("proxy-connection"),
            "{head}"
        );
        let key = header_value(&head, "sec-websocket-key")
            .unwrap()
            .to_string();
        let answer = format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Accept: {}\r\n\r\n",
            accept_for(&key)
        );
        wire.write_all(answer.as_bytes()).await.unwrap();
        let mut watcher = Watcher::new(None, true);
        let leftover = std::mem::take(&mut wire.buffered);
        let mut pending = watcher.push(&leftover);
        let mut chunk = [0u8; 1024];
        loop {
            for message in pending.drain(..) {
                if message.opcode == Opcode::Close {
                    let close = encode_frame(Opcode::Close, &message.payload, true, false, None);
                    let _ = wire.write_all(&close).await;
                    return;
                }
                let upper = message.text().to_uppercase();
                let frame = encode_frame(Opcode::Text, upper.as_bytes(), true, false, None);
                wire.write_all(&frame).await.unwrap();
            }
            let read = wire.stream.read(&mut chunk).await.unwrap_or(0);
            if read == 0 {
                return;
            }
            pending = watcher.push(&chunk[..read]);
        }
    });
    addr
}
#[test]
fn a_websocket_is_relayed_both_ways_and_its_messages_reach_history() {
    use crate::websocket::{Opcode, Watcher, encode_frame};
    let runtime = runtime();
    runtime.block_on(async {
        let origin = echo_socket_origin().await;
        let (server, _intercept, mut commands) = proxy(outbound());
        let mut stream = TcpStream::connect(("127.0.0.1", server.port()))
            .await
            .unwrap();
        let handshake = format!(
            "GET http://{origin}/chat HTTP/1.1\r\nHost: {origin}\r\nUpgrade: websocket\r\n\
             Connection: Upgrade\r\nProxy-Connection: keep-alive\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        let mut first = handshake.into_bytes();
        first.extend(encode_frame(
            Opcode::Text,
            b"hello",
            true,
            false,
            Some([1, 2, 3, 4]),
        ));
        stream.write_all(&first).await.unwrap();
        let mut wire = Wire::new(&mut stream);
        let head = wire.head().await.unwrap().unwrap();
        let head = String::from_utf8_lossy(&head).to_string();
        assert!(head.starts_with("HTTP/1.1 101"), "{head}");
        assert!(head.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "{head}");
        let mut watcher = Watcher::new(None, false);
        let mut received = watcher.push(&std::mem::take(&mut wire.buffered));
        let mut chunk = [0u8; 256];
        while received.is_empty() {
            let read = wire.stream.read(&mut chunk).await.unwrap();
            assert!(read > 0, "the echo never came back");
            received.extend(watcher.push(&chunk[..read]));
        }
        assert_eq!(received[0].text(), "HELLO");
        let close = encode_frame(
            Opcode::Close,
            &1000u16.to_be_bytes(),
            true,
            false,
            Some([9; 4]),
        );
        wire.write_all(&close).await.unwrap();
        let mut rest = Vec::new();
        let _ = wire.stream.read_to_end(&mut rest).await;
        let mut opened = None;
        let mut texts = Vec::new();
        let mut closed = None;
        while closed.is_none() {
            match commands
                .recv()
                .await
                .expect("the relay reports until it closes")
            {
                Command::Record { status, notes, .. } => {
                    assert_eq!(status, Some(101));
                    assert!(notes.iter().any(|note| note == "WebSocket"), "{notes:?}");
                }
                Command::SocketOpened { socket, url, .. } => {
                    assert!(url.starts_with("ws://"), "{url}");
                    assert!(url.ends_with("/chat"), "{url}");
                    opened = Some(socket);
                }
                Command::SocketMessage {
                    socket,
                    from_client,
                    message,
                    real_len: _,
                } => {
                    assert_eq!(Some(socket), opened);
                    texts.push((from_client, message.opcode, message.text()));
                }
                Command::SocketClosed { socket, reason } => {
                    assert_eq!(Some(socket), opened);
                    closed = Some(reason);
                }
                Command::Hold { .. } => panic!("nothing was intercepted"),
            }
        }
        assert_eq!(texts[0], (true, Opcode::Text, "hello".to_string()));
        assert_eq!(texts[1], (false, Opcode::Text, "HELLO".to_string()));
        assert!(
            texts
                .iter()
                .any(|(from_client, opcode, _)| *from_client && *opcode == Opcode::Close)
        );
        assert_eq!(
            closed.as_deref(),
            Some(""),
            "a close frame was seen, so it closed cleanly"
        );
    });
}
#[test]
fn an_upgrade_the_origin_refuses_is_passed_back_and_logged() {
    let runtime = runtime();
    runtime.block_on(async {
        let origin = Origin::start(
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 4\r\nContent-Type: text/plain\r\n\r\nnope",
        )
        .await;
        let (server, _intercept, mut commands) = proxy(outbound());
        let answer = through(
            server.port(),
            &format!(
                "GET http://{}/ws HTTP/1.1\r\nHost: {}\r\nUpgrade: websocket\r\n\
                 Connection: Upgrade\r\nSec-WebSocket-Key: a2V5a2V5a2V5a2V5a2V5aw==\r\n\r\n",
                origin.addr, origin.addr
            ),
        )
        .await;
        assert!(answer.starts_with("HTTP/1.1 403"), "{answer}");
        assert!(answer.ends_with("nope"), "{answer}");
        let Some(Command::Record { status, notes, .. }) = commands.recv().await else {
            panic!("the refused upgrade must be logged");
        };
        assert_eq!(status, Some(403));
        assert!(notes[0].contains("refused"), "{notes:?}");
    });
}
#[test]
fn the_upstream_head_preserves_order_and_strips_hop_by_hop() {
    let raw = "POST http://api.example.com/v1/log?x=1 HTTP/2\r\n\
               Host: api.example.com\r\n\
               X-First: 1\r\n\
               Connection: keep-alive, x-drop\r\n\
               X-Drop: gone\r\n\
               Keep-Alive: timeout=5\r\n\
               Content-Length: 999\r\n\
               X-Last: 2\r\n\r\n\
               hello";
    let nominated = connection_tokens(raw);
    let head = upstream_head(raw, "http://api.example.com/v1/log?x=1", &nominated, 5);
    assert!(head.starts_with("POST /v1/log?x=1 HTTP/1.1\r\n"), "{head}");
    let names: Vec<&str> = head
        .lines()
        .skip(1)
        .filter_map(|line| line.split(':').next())
        .collect();
    assert_eq!(
        names,
        ["Host", "X-First", "X-Last", "Content-Length"],
        "{head}"
    );
    assert!(head.contains("Content-Length: 5\r\n"), "recomputed: {head}");
    assert!(!head.to_ascii_lowercase().contains("keep-alive"), "{head}");
    assert!(
        !head.contains("X-Drop"),
        "connection-nominated token survived: {head}"
    );
}

#[test]
fn an_emptied_body_keeps_an_explicit_zero_content_length() {
    let head = "HTTP/1.1 200 OK\r\nContent-Length: 12\r\nX-A: 1";
    assert_eq!(
        set_content_length(head, 0),
        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nX-A: 1"
    );
    assert_eq!(
        set_content_length("GET / HTTP/1.1\r\nHost: a", 0),
        "GET / HTTP/1.1\r\nHost: a"
    );
}

#[test]
fn the_own_address_guard_ignores_case_and_mapped_loopback() {
    assert!(points_at_us("LOCALHOST:8080", 8080));
    assert!(points_at_us("[::ffff:127.0.0.1]:8080", 8080));
    assert!(!points_at_us("localhost:8081", 8080));
    assert!(!points_at_us("example.com:8080", 8080));
}

#[test]
fn a_large_download_reaches_an_http2_client_whole_through_the_bounded_pipe() {
    let runtime = runtime();
    runtime.block_on(async {
        let size = MAX_BODY_BYTES + 3 * 1024 * 1024;
        let (bridge, _commands) = Bridge::new();
        let ca = TestCa::new();
        let root = ca.root_der();
        let server = start(
            0,
            false,
            Arc::new(Big {
                size,
                declared: true,
            }),
            ca,
            Intercept::new(),
            Passthrough::new(),
            Rewrite::new(),
            bridge,
        )
        .unwrap();
        let host = "h2.example";
        let mut stream = TcpStream::connect(server.addr()).await.unwrap();
        stream
            .write_all(
                format!("CONNECT {host}:443 HTTP/1.1\r\nHost: {host}:443\r\n\r\n").as_bytes(),
            )
            .await
            .unwrap();
        let mut established = [0u8; b"HTTP/1.1 200 Connection Established\r\n\r\n".len()];
        stream.read_exact(&mut established).await.unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(root).unwrap();
        let mut config = rustls::ClientConfig::builder()
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"h2".to_vec()];
        let name = rustls::pki_types::ServerName::try_from(host.to_string()).unwrap();
        let tls = tokio_rustls::TlsConnector::from(Arc::new(config))
            .connect(name, stream)
            .await
            .unwrap();
        let (mut sender, connection) = h2::client::handshake(tls).await.unwrap();
        tokio::spawn(async move {
            let _ = connection.await;
        });
        let (future, _) = sender
            .send_request(
                http_client::http::Request::builder()
                    .method("GET")
                    .uri("https://h2.example/big")
                    .body(())
                    .unwrap(),
                true,
            )
            .unwrap();
        let mut response = future.await.unwrap();
        assert_eq!(response.status(), 200);
        let mut total = 0usize;
        while let Some(chunk) = response.body_mut().data().await {
            let chunk = chunk.unwrap();
            total += chunk.len();
            let _ = response
                .body_mut()
                .flow_control()
                .release_capacity(chunk.len());
        }
        assert_eq!(total, size);
    });
}
