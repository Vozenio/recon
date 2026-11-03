use super::*;
use futures::AsyncReadExt as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap()
}

fn loopback(port: u16) -> Endpoint {
    Endpoint {
        host: "127.0.0.1".into(),
        port,
        tls: false,
    }
}

async fn drain_body(response: Response<AsyncBody>) -> Vec<u8> {
    let mut body = Vec::new();
    response.into_body().read_to_end(&mut body).await.unwrap();
    body
}

async fn read_request(stream: &mut TcpStream, body_len: usize) -> Vec<u8> {
    let mut got = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let read = stream.read(&mut chunk).await.unwrap();
        if read == 0 {
            break;
        }
        got.extend_from_slice(&chunk[..read]);
        if let Some(end) = got
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map(|at| at + 4)
            && got.len() >= end + body_len
        {
            break;
        }
    }
    got
}

async fn response_fixture(
    request: &[u8],
    response: &[u8],
    keep_open: bool,
) -> http_client::Result<Response<AsyncBody>> {
    let (client, mut server) = tokio::io::duplex(4096);
    let response = response.to_vec();
    let server_task = tokio::spawn(async move {
        let mut byte = [0u8; 1];
        let mut received = Vec::new();
        while !received.ends_with(b"\r\n\r\n") {
            server.read_exact(&mut byte).await.unwrap();
            received.push(byte[0]);
        }
        server.write_all(&response).await.unwrap();
        if keep_open {
            std::future::pending::<()>().await;
        }
    });
    let answer = tokio::time::timeout(
        Duration::from_millis(500),
        http1_exchange(client, request, 1024, false),
    )
    .await;
    server_task.abort();
    answer.map_err(|_| http_client::anyhow!("reading the response timed out"))?
}

#[test]
fn http1_bodyless_responses_finish_while_the_connection_stays_open() {
    runtime().block_on(async {
        for (method, status) in [
            ("HEAD", 200),
            ("GET", 204),
            ("GET", 304),
            ("GET", 101),
            ("CONNECT", 200),
        ] {
            let request = format!("{method} / HTTP/1.1\r\nHost: example.test\r\n\r\n");
            let response = format!("HTTP/1.1 {status} Test\r\nContent-Length: 999\r\n\r\n");
            let answer = response_fixture(request.as_bytes(), response.as_bytes(), true)
                .await
                .unwrap();
            assert_eq!(answer.status().as_u16(), status);
            assert!(drain_body(answer).await.is_empty());
        }
    });
}

#[test]
fn http1_informational_responses_are_followed_by_the_final_response() {
    runtime().block_on(async {
        let answer = response_fixture(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n",
            b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 103 Early Hints\r\nLink: </a>\r\n\r\nHTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok", true).await.unwrap();
        assert_eq!(answer.status().as_u16(), 200);
        assert_eq!(drain_body(answer).await, b"ok");
    });
}

#[test]
fn http1_incomplete_headers_lengths_and_chunks_are_reported_as_errors() {
    runtime().block_on(async {
        for response in [
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhi",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhiXX0\r\n\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\nhi\r\n",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n0\r\nX-Trailer: yes\r\n",
        ] {
            assert!(
                response_fixture(
                    b"GET / HTTP/1.1\r\nHost: h\r\n\r\n",
                    response.as_bytes(),
                    false
                )
                .await
                .is_err(),
                "{response:?}"
            );
        }
    });
}

#[test]
fn http1_conflicting_or_invalid_lengths_are_errors_but_equal_lengths_are_supported() {
    runtime().block_on(async {
        for headers in [
            "Content-Length: 1\r\nContent-Length: 2",
            "Content-Length: 1, 2",
            "Content-Length: +2",
            "Content-Length: nope",
        ] {
            let response = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\nab");
            assert!(
                response_fixture(
                    b"GET / HTTP/1.1\r\nHost: h\r\n\r\n",
                    response.as_bytes(),
                    false
                )
                .await
                .is_err(),
                "{headers}"
            );
        }
        for headers in [
            "Content-Length: 2\r\ncontent-length: 2",
            "Content-Length: 2, 2",
        ] {
            let response = format!("HTTP/1.1 200 OK\r\n{headers}\r\n\r\nab");
            let answer = response_fixture(
                b"GET / HTTP/1.1\r\nHost: h\r\n\r\n",
                response.as_bytes(),
                true,
            )
            .await
            .unwrap();
            assert_eq!(drain_body(answer).await, b"ab");
        }
    });
}

#[test]
fn http1_transfer_codings_decode_in_order_and_override_content_length() {
    runtime().block_on(async {
        use std::io::Write;
        let plain = "第一行\r\n第二行".as_bytes();
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(plain).unwrap();
        let compressed = gzip.finish().unwrap();
        for split_headers in [false, true] {
            let headers = if split_headers {
                "Transfer-Encoding: gzip\r\nTransfer-Encoding: CHUNKED"
            } else {
                "Transfer-Encoding: gzip, chunked"
            };
            let mut response = format!(
                "HTTP/1.1 200 OK\r\n{headers}\r\nContent-Length: 999\r\n\r\n{:x};extension=yes\r\n",
                compressed.len()
            )
            .into_bytes();
            response.extend_from_slice(&compressed);
            response.extend_from_slice(b"\r\n0\r\nX-Trailer: done\r\n\r\n");
            let answer = response_fixture(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n", &response, true)
                .await
                .unwrap();
            assert!(!answer.headers().contains_key("transfer-encoding"));
            assert_eq!(
                answer.headers()["content-length"].to_str().unwrap(),
                plain.len().to_string()
            );
            assert_eq!(drain_body(answer).await, plain);
        }
        // A response whose last coding is not chunked is delimited by connection close.
        let mut response =
            b"HTTP/1.1 200 OK\r\nTransfer-Encoding: gzip\r\nContent-Length: 1\r\n\r\n".to_vec();
        response.extend_from_slice(&compressed);
        assert_eq!(
            drain_body(
                response_fixture(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n", &response, false)
                    .await
                    .unwrap()
            )
            .await,
            plain
        );
    });
}

#[test]
fn http1_chunked_as_a_nonfinal_response_coding_is_not_used_as_the_socket_boundary() {
    runtime().block_on(async {
        use std::io::Write;
        let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        gzip.write_all(b"2\r\nok\r\n0\r\n\r\n").unwrap();
        let mut response = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked, gzip\r\n\r\n".to_vec();
        response.extend_from_slice(&gzip.finish().unwrap());
        let answer = response_fixture(b"GET / HTTP/1.1\r\nHost: h\r\n\r\n", &response, false)
            .await
            .unwrap();
        assert_eq!(drain_body(answer).await, b"ok");
    });
}

#[test]
fn http1_invalid_transfer_encodings_do_not_guess_a_message_boundary() {
    runtime().block_on(async {
        for coding in ["notchunked", "chunked, chunked", "chunked;bogus=1", "gzip,"] {
            let response = format!(
                "HTTP/1.1 200 OK\r\nTransfer-Encoding: {coding}\r\n\r\n2\r\nok\r\n0\r\n\r\n"
            );
            assert!(
                response_fixture(
                    b"GET / HTTP/1.1\r\nHost: h\r\n\r\n",
                    response.as_bytes(),
                    false
                )
                .await
                .is_err(),
                "{coding}"
            );
        }
    });
}

#[test]
fn response_capture_limits_keep_a_prefix_without_calling_it_a_network_truncation() {
    runtime().block_on(async {
        let mut fixed = BufReader::new(b"abcdef".as_slice());
        assert_eq!(
            read_http1_body(&mut fixed, Framing::Length(6), 4)
                .await
                .unwrap(),
            b"abcd"
        );
        let mut chunked = BufReader::new(b"6\r\nabcdef\r\n0\r\n\r\n".as_slice());
        assert_eq!(
            read_http1_body(&mut chunked, Framing::Chunked, 4)
                .await
                .unwrap(),
            b"abcd"
        );
        let mut incomplete = BufReader::new(b"ab".as_slice());
        let error = read_http1_body(&mut incomplete, Framing::Length(6), 4)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("Incomplete HTTP response"));
    });
}

#[test]
fn the_head_goes_out_exactly_as_typed_only_lf_becomes_crlf() {
    let head = "POST /x?y=1 HTTP/1.1\nHost: example.test\nX-One: a\nx-one: b\nContent-Length: 999";
    let wire = serialize_http1(head, b"abcd");
    assert_eq!(
        String::from_utf8(wire).unwrap(),
        "POST /x?y=1 HTTP/1.1\r\nHost: example.test\r\nX-One: a\r\nx-one: b\r\nContent-Length: 999\r\n\r\nabcd"
    );
}

#[test]
fn no_user_agent_or_any_header_is_invented() {
    let wire = serialize_http1("GET / HTTP/1.1\nHost: h", b"");
    let text = String::from_utf8(wire).unwrap();
    assert_eq!(text, "GET / HTTP/1.1\r\nHost: h\r\n\r\n");
    assert!(
        !text.to_ascii_lowercase().contains("user-agent"),
        "nothing the user did not type is added: {text}"
    );
}

#[test]
fn http2_downgrade_joins_cookies_and_preserves_binary_body_and_other_fields() {
    // Proxy forwards H2 using a human-readable HTTP/1.1 head plus Version::Http2.
    for version in ["HTTP/2", "HTTP/2.0", "HTTP/1.1"] {
        let head = format!(
            "POST /graphql {version}\r\nHost: example.test\r\ncookie: a=1\r\nX-Repeat: first\r\nCookie: b=2==\r\nX-Repeat: second\r\nContent-Length: 3"
        );
        let mut expected = b"POST /graphql HTTP/1.1\r\nHost: example.test\r\ncookie: a=1; b=2==\r\nX-Repeat: first\r\nX-Repeat: second\r\nContent-Length: 3\r\n\r\n".to_vec();
        expected.extend_from_slice(&[0, 255, 10]);
        assert_eq!(serialize_http2_as_http1(&head, &[0, 255, 10]), expected);
    }
    let head = "GET / HTTP/1.1\nHost: example.test\nCookie: a=1\nCookie: b=2";
    assert_eq!(
        serialize_http1(head, b""),
        b"GET / HTTP/1.1\r\nHost: example.test\r\nCookie: a=1\r\nCookie: b=2\r\n\r\n",
        "a deliberately duplicated HTTP/1 request must remain untouched"
    );
}

#[test]
fn the_written_version_picks_the_protocol() {
    assert_eq!(request_version("GET / HTTP/1.1\nHost: h"), Version::Http11);
    assert_eq!(request_version("GET / HTTP/2\nHost: h"), Version::Http2);
    assert_eq!(request_version("GET / HTTP/2.0\nHost: h"), Version::Http2);
    assert_eq!(request_version("GET /"), Version::Http11);
}

#[test]
fn an_endpoint_reads_host_port_and_scheme_from_the_url() {
    let tls = Endpoint::from_url("https://example.com/x").unwrap();
    assert_eq!(
        (tls.host.as_str(), tls.port, tls.tls),
        ("example.com", 443, true)
    );
    let plain = Endpoint::from_url("http://example.com:8080/").unwrap();
    assert_eq!(
        (plain.host.as_str(), plain.port, plain.tls),
        ("example.com", 8080, false)
    );
    let v6 = Endpoint::from_url("http://[::1]:9000/").unwrap();
    assert_eq!(v6.bare_host(), "::1");
    assert!(Endpoint::from_url("not a url").is_err());
}

#[test]
fn an_http1_request_reaches_the_socket_verbatim_and_the_response_comes_back() {
    let runtime = runtime();
    runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let captured = seen.clone();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let request = read_request(&mut stream, 4).await;
            *captured.lock().unwrap() = request;
            stream
                .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\n\r\nhi")
                .await
                .unwrap();
            stream.flush().await.unwrap();
        });
        let wire = Wire {
            head: "POST /x HTTP/1.1\nHost: example.test\nContent-Length: 999".into(),
            body: b"abcd".to_vec(),
            version: Version::Http11,
            endpoint: loopback(addr.port()),
            verify_tls: true,
            proxy: None,
            timeout: std::time::Duration::from_secs(30),
            limit: 1024,
        };
        let response = send(wire).await.unwrap();
        assert_eq!(response.status().as_u16(), 201);
        assert!(response.extensions().get::<Downgraded>().is_none());
        assert_eq!(drain_body(response).await, b"hi");
        assert_eq!(
            String::from_utf8(seen.lock().unwrap().clone()).unwrap(),
            "POST /x HTTP/1.1\r\nHost: example.test\r\nContent-Length: 999\r\n\r\nabcd",
            "the disagreeing Content-Length and the bytes went out untouched"
        );
    });
}

#[test]
fn a_chunked_response_is_dechunked_into_its_body() {
    let runtime = runtime();
    runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let _ = read_request(&mut stream, 0).await;
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n\
                      5\r\nhello\r\n1\r\n!\r\n0\r\n\r\n",
                )
                .await
                .unwrap();
            stream.flush().await.unwrap();
        });
        let wire = Wire {
            head: "GET / HTTP/1.1\nHost: example.test".into(),
            body: Vec::new(),
            version: Version::Http11,
            endpoint: loopback(addr.port()),
            verify_tls: true,
            proxy: None,
            timeout: std::time::Duration::from_secs(30),
            limit: 1024,
        };
        let response = send(wire).await.unwrap();
        assert_eq!(response.status().as_u16(), 200);
        assert_eq!(drain_body(response).await, b"hello!");
    });
}

#[test]
fn cleartext_http2_speaks_h2c_when_the_server_does() {
    let runtime = runtime();
    runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let path = Arc::new(Mutex::new(String::new()));
        let recorded = path.clone();
        let cookies = Arc::new(Mutex::new(Vec::new()));
        let recorded_cookies = cookies.clone();
        let streams = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = streams.clone();
        // The client first probes with a connection that carries no request, then sends the
        // request on a second one, so every connection is served.
        tokio::spawn(async move {
            loop {
                let Ok((io, _)) = listener.accept().await else {
                    return;
                };
                let recorded = recorded.clone();
                let recorded_cookies = recorded_cookies.clone();
                let counted = counted.clone();
                tokio::spawn(async move {
                    let Ok(mut connection) = h2::server::handshake(io).await else {
                        return;
                    };
                    if let Some(Ok((request, mut respond))) = connection.accept().await {
                        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        *recorded.lock().unwrap() = request.uri().path().to_string();
                        *recorded_cookies.lock().unwrap() = request
                            .headers()
                            .get_all("cookie")
                            .iter()
                            .map(|value| value.to_str().unwrap().to_string())
                            .collect();
                        let response = http_client::http::Response::builder()
                            .status(200)
                            .body(())
                            .unwrap();
                        let mut send = respond.send_response(response, false).unwrap();
                        send.send_data(Bytes::from_static(b"h2-ok"), true).unwrap();
                    }
                    let _ = tokio::time::timeout(std::time::Duration::from_secs(1), async {
                        while connection.accept().await.is_some() {}
                    })
                    .await;
                });
            }
        });
        let wire = Wire {
            head: "GET /over-h2 HTTP/2\nHost: example.test\ncookie: csrf=a\ncookie: session=b=="
                .into(),
            body: Vec::new(),
            version: Version::Http2,
            endpoint: loopback(addr.port()),
            verify_tls: true,
            proxy: None,
            timeout: std::time::Duration::from_secs(30),
            limit: 1024,
        };
        let response = send(wire).await.unwrap();
        assert_eq!(response.status().as_u16(), 200);
        assert_eq!(response.version(), HttpVersion::HTTP_2);
        assert!(
            response.extensions().get::<Downgraded>().is_none(),
            "the server spoke h2, so there is no downgrade to note"
        );
        assert_eq!(drain_body(response).await, b"h2-ok");
        assert_eq!(path.lock().unwrap().as_str(), "/over-h2");
        assert_eq!(*cookies.lock().unwrap(), ["csrf=a", "session=b=="]);
        assert_eq!(
            streams.load(std::sync::atomic::Ordering::SeqCst),
            1,
            "the probe carries no request, so the server sees the request once"
        );
    });
}

#[test]
fn the_shipping_http2_stream_keeps_all_bytes_beyond_the_capture_limit() {
    runtime().block_on(async {
        let size = 6 * 1024 * 1024;
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let (io, _) = listener.accept().await.unwrap();
            let mut connection = h2::server::handshake(io).await.unwrap();
            let (_, mut respond) = connection.accept().await.unwrap().unwrap();
            let response = http_client::http::Response::builder()
                .status(200)
                .header("content-length", size)
                .body(())
                .unwrap();
            let mut sender = respond.send_response(response, false).unwrap();
            sender
                .send_data(Bytes::from(vec![b'h'; size]), true)
                .unwrap();
            while connection.accept().await.is_some() {}
        });
        let client = Client::new().unwrap();
        let wire = Wire {
            head: "GET /fixture HTTP/2\nHost: fixture.test".into(),
            body: Vec::new(),
            version: Version::Http2,
            endpoint: loopback(addr.port()),
            verify_tls: true,
            proxy: None,
            timeout: Duration::from_secs(15),
            limit: 1024,
        };
        let request = Request::builder()
            .method("GET")
            .uri(format!("http://{addr}/fixture"))
            .extension(wire)
            .extension(StreamResponse)
            .body(AsyncBody::empty())
            .unwrap();
        let response = client.send(request).await.unwrap();
        assert_eq!(response.version(), HttpVersion::HTTP_2);
        let mut body = Vec::new();
        tokio::time::timeout(
            Duration::from_secs(15),
            response.into_body().read_to_end(&mut body),
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(body, vec![b'h'; size]);
    });
}

#[test]
fn asking_for_http2_over_a_server_that_only_speaks_http1_downgrades_and_says_so() {
    let runtime = runtime();
    runtime.block_on(async {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let connections = Arc::new(AtomicUsize::new(0));
        let counter = connections.clone();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let recorded = seen.clone();
        tokio::spawn(async move {
            loop {
                let Ok((mut stream, _)) = listener.accept().await else {
                    return;
                };
                let index = counter.fetch_add(1, Ordering::SeqCst);
                let recorded = recorded.clone();
                tokio::spawn(async move {
                    if index == 0 {
                        drop(stream);
                        return;
                    }
                    *recorded.lock().unwrap() = read_request(&mut stream, 0).await;
                    let _ = stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nok!")
                        .await;
                    let _ = stream.flush().await;
                });
            }
        });
        let wire = Wire {
            head: "GET / HTTP/2\nHost: example.test\ncookie: csrf=a\nCookie: session=b==".into(),
            body: Vec::new(),
            version: Version::Http2,
            endpoint: loopback(addr.port()),
            verify_tls: true,
            proxy: None,
            timeout: std::time::Duration::from_secs(30),
            limit: 1024,
        };
        let response = send(wire).await.unwrap();
        assert_eq!(response.status().as_u16(), 200);
        assert_eq!(response.version(), HttpVersion::HTTP_11);
        assert!(
            response.extensions().get::<Downgraded>().is_some(),
            "a real downgrade must be marked so the status bar can note it"
        );
        assert_eq!(drain_body(response).await, b"ok!");
        assert_eq!(
            String::from_utf8(seen.lock().unwrap().clone()).unwrap(),
            "GET / HTTP/1.1\r\nHost: example.test\r\ncookie: csrf=a; session=b==\r\n\r\n"
        );
        assert!(
            connections.load(Ordering::SeqCst) >= 2,
            "it reconnected for HTTP/1.1"
        );
    });
}

#[test]
fn a_refused_port_surfaces_as_a_connection_error() {
    let runtime = runtime();
    runtime.block_on(async {
        let wire = Wire {
            head: "GET / HTTP/1.1\nHost: h".into(),
            body: Vec::new(),
            version: Version::Http11,
            endpoint: loopback(1),
            verify_tls: true,
            proxy: None,
            timeout: std::time::Duration::from_secs(30),
            limit: 1024,
        };
        let error = match send(wire).await {
            Ok(_) => panic!("port 1 is not listening"),
            Err(error) => error,
        };
        let message = crate::net::describe_failure(&error);
        assert!(
            message.contains("refused") || message.contains("1"),
            "{message}"
        );
    });
}
