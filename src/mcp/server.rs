use super::bridge::Bridge;
use super::tools::Tools;
use http_body_util::{BodyExt, Full, combinators::BoxBody};
use hyper::body::Bytes;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use rmcp::transport::streamable_http_server::{
    StreamableHttpService, session::local::LocalSessionManager,
};
use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use tower_service::Service as _;
pub const ENDPOINT: &str = "/mcp";
pub struct Server {
    addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}
impl Server {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
    pub fn url(&self) -> String {
        format!("http://{}{ENDPOINT}", self.addr())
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
pub fn start(port: u16, token: String, bridge: Bridge) -> std::io::Result<Server> {
    if token.is_empty() {
        return Err(std::io::Error::other(
            "refusing to listen without a token: an unauthenticated port on this \
             machine is reachable by every process on it",
        ));
    }
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let wanted = SocketAddr::from(([127, 0, 0, 1], port));
    let listener = runtime.block_on(async move { tokio::net::TcpListener::bind(wanted).await })?;
    let addr = listener.local_addr()?;
    let mut config = rmcp::transport::streamable_http_server::StreamableHttpServerConfig::default();
    config.json_response = true;
    let protocol = StreamableHttpService::new(
        move || Ok(Tools::new(bridge.clone())),
        Arc::new(LocalSessionManager::default()),
        config,
    );
    let (stop, mut stopped) = tokio::sync::oneshot::channel();
    let thread = std::thread::Builder::new()
        .name("recon-mcp".into())
        .spawn(move || {
            runtime.block_on(async move {
                loop {
                    let accepted = tokio::select! {
                        biased;
                        _ = &mut stopped => break,
                        accepted = listener.accept() => accepted,
                    };
                    let Ok((stream, _)) = accepted else { continue };
                    let protocol = protocol.clone();
                    let token = token.clone();
                    tokio::task::spawn(async move {
                        let service = service_fn(move |request| {
                            answer(request, protocol.clone(), token.clone())
                        });
                        let _ = hyper::server::conn::http1::Builder::new()
                            .serve_connection(hyper_util::rt::TokioIo::new(stream), service)
                            .await;
                    });
                }
            });
        })?;
    Ok(Server {
        addr,
        stop: Some(stop),
        thread: Some(thread),
    })
}
async fn answer(
    request: Request<hyper::body::Incoming>,
    mut protocol: StreamableHttpService<Tools, LocalSessionManager>,
    token: String,
) -> Result<Response<BoxBody<Bytes, Infallible>>, Infallible> {
    if request.uri().path() != ENDPOINT {
        return Ok(reply(StatusCode::NOT_FOUND, "Not found"));
    }
    if !origin_is_local(&request) {
        return Ok(reply(StatusCode::FORBIDDEN, "Origin not allowed"));
    }
    if !token_matches(bearer(&request), &token) {
        return Ok(reply(StatusCode::UNAUTHORIZED, "Bad or missing token"));
    }
    let listening = request.method() == hyper::Method::GET;
    let Ok(answered) = protocol.call(request).await;
    let (mut parts, body) = answered.into_parts();
    if listening {
        return Ok(Response::from_parts(parts, body));
    }
    let collected = match body.collect().await {
        Ok(collected) => collected.to_bytes(),
        Err(_) => return Ok(reply(StatusCode::INTERNAL_SERVER_ERROR, "")),
    };
    let is_event_stream = parts
        .headers
        .get(hyper::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/event-stream"));
    let payload = if is_event_stream {
        single_sse_event(&collected)
    } else if looks_like_json(&collected) {
        std::str::from_utf8(&collected).ok().map(str::to_string)
    } else {
        None
    };
    if let Some(json) = payload {
        parts.headers.insert(
            hyper::header::CONTENT_TYPE,
            hyper::header::HeaderValue::from_static("application/json"),
        );
        parts.headers.remove(hyper::header::CONTENT_LENGTH);
        parts.headers.remove(hyper::header::CACHE_CONTROL);
        parts.headers.remove("x-accel-buffering");
        return Ok(Response::from_parts(parts, full(Bytes::from(json))));
    }
    Ok(Response::from_parts(parts, full(collected)))
}
fn full(bytes: Bytes) -> BoxBody<Bytes, Infallible> {
    Full::new(bytes).boxed()
}
fn token_matches(presented: Option<&str>, token: &str) -> bool {
    let Some(presented) = presented else {
        return false;
    };
    let (a, b) = (presented.as_bytes(), token.as_bytes());
    let mut difference = a.len() ^ b.len();
    for (index, byte) in b.iter().enumerate() {
        difference |= usize::from(a.get(index).copied().unwrap_or(0) ^ byte);
    }
    difference == 0
}
fn looks_like_json(body: &[u8]) -> bool {
    matches!(body.iter().find(|b| !b.is_ascii_whitespace()), Some(b'{'))
}
fn single_sse_event(body: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(body).ok()?;
    let mut payloads = text
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .map(|data| data.strip_prefix(' ').unwrap_or(data).trim())
        .filter(|data| !data.is_empty());
    let first = payloads.next()?;
    if payloads.next().is_some() {
        return None;
    }
    Some(first.to_string())
}
fn bearer<B>(request: &Request<B>) -> Option<&str> {
    let value = request
        .headers()
        .get(hyper::header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .trim();
    let (scheme, token) = value.split_once(' ')?;
    scheme
        .eq_ignore_ascii_case("bearer")
        .then(|| token.trim_start())
}
fn origin_is_local<B>(request: &Request<B>) -> bool {
    let Some(origin) = request.headers().get(hyper::header::ORIGIN) else {
        return true;
    };
    let Ok(origin) = origin.to_str() else {
        return false;
    };
    let host = origin
        .split_once("://")
        .map(|(_, rest)| rest)
        .unwrap_or(origin);
    let authority = host.split('/').next().unwrap_or(host);
    let host = crate::proxy::server::host_of(authority);
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}
fn reply(status: StatusCode, message: &str) -> Response<BoxBody<Bytes, Infallible>> {
    Response::builder()
        .status(status)
        .header("content-type", "text/plain")
        .body(full(Bytes::from(message.to_string())))
        .expect("a static response always builds")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exchange_pages_and_completed_send_failures_survive_the_mcp_transport() {
        use crate::mcp::bridge::Command;
        use serde_json::json;
        let raw = format!("HTTP/1.1 200 OK\r\n\r\n{}", "中文\0🙂".repeat(10000));
        let expected = raw.clone();
        let (bridge, mut commands) = Bridge::new();
        let sends = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen = sends.clone();
        let worker = std::thread::spawn(move || {
            while let Some(command) = commands.blocking_recv() {
                let command = match command {
                    Command::Scoped { command, .. } => *command,
                    command => command,
                };
                match command {
                    Command::Exchange { id: 7, reply } => {
                        let _ = reply.send(Some((
                            "GET / HTTP/1.1\r\nHost: example.test\r\n\r\n".into(),
                            raw.clone(),
                        )));
                    }
                    Command::Send { reply, .. } => {
                        seen.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        let _ = reply.send(Err(crate::mcp::failure::ToolFailure::new(
                            "persistence_failed",
                            "Request finished; do not resend",
                            Some(true),
                            false,
                            Some(7),
                        )
                        .encode()));
                    }
                    _ => {}
                }
            }
        });
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        let ask = |id, method, params| {
            message(
                &post(
                    &url,
                    Some("test-token"),
                    &json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params})
                        .to_string(),
                    None,
                    Some(&session),
                )
                .body,
            )
        };
        let summary = ask(
            3,
            "tools/call",
            json!({"name":"get_exchange", "arguments":{"id":7}}),
        );
        let summary = &summary["result"]["structuredContent"];
        assert_eq!(summary["part"], "summary");
        assert_eq!(summary["sizes"]["response"], expected.len());
        assert!(summary.get("response").is_none());
        let page = ask(
            4,
            "tools/call",
            json!({"name":"get_exchange", "arguments":{"id":7, "part":"response", "limit":25}}),
        );
        let page = &page["result"]["structuredContent"];
        let resource = ask(
            5,
            "resources/read",
            json!({"uri":"recon://exchanges/7/response?limit=25"}),
        );
        let same: serde_json::Value =
            serde_json::from_str(resource["result"]["contents"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(*page, same);
        let next = page["next_offset"].as_u64().unwrap() as usize;
        assert_eq!(page["content"], &expected[..next]);
        let remainder = ask(6, "resources/read", json!({"uri":page["next_uri"]}));
        let remainder: serde_json::Value =
            serde_json::from_str(remainder["result"]["contents"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(remainder["offset"], next);
        assert_eq!(
            remainder["content"],
            &expected[next..next + remainder["content"].as_str().unwrap().len()]
        );
        let failed = ask(
            7,
            "tools/call",
            json!({"name":"send_request", "arguments":{"request":"GET / HTTP/1.1\r\nHost: example.test\r\n\r\n"}}),
        );
        assert_eq!(failed["result"]["isError"], true);
        let recovery = &failed["result"]["structuredContent"];
        assert_eq!(recovery["code"], "persistence_failed");
        assert_eq!(recovery["action_completed"], true);
        assert_eq!(recovery["retryable"], false);
        assert_eq!(recovery["exchange_id"], 7);
        assert_eq!(sends.load(std::sync::atomic::Ordering::SeqCst), 1);
        drop(server);
        drop(bridge);
        worker.join().unwrap();
    }
    #[test]
    fn connected_clients_are_notified_when_shared_context_resources_change() {
        let (bridge, _commands) = Bridge::new();
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(3))
                    .build()
                    .unwrap();
                let mut stream = client
                    .get(&url)
                    .header("authorization", "Bearer test-token")
                    .header("accept", "text/event-stream")
                    .header("mcp-session-id", session)
                    .header("mcp-protocol-version", "2025-06-18")
                    .send()
                    .await
                    .unwrap();
                assert_eq!(stream.status(), 200);
                for resources in [
                    vec![(
                        "recon://projects/p/context/0123456789abcdef0123456789abcdef".into(),
                        "GET /".into(),
                    )],
                    Vec::new(),
                ] {
                    bridge.set_context_resources(resources);
                    let mut output = String::new();
                    while !output.contains("notifications/resources/list_changed") {
                        let chunk = stream
                            .chunk()
                            .await
                            .unwrap()
                            .expect("a resource-list notification");
                        output.push_str(&String::from_utf8_lossy(&chunk));
                    }
                }
            });
        drop(server);
    }
    #[test]
    fn connected_clients_are_notified_when_the_tool_catalog_changes() {
        let (bridge, _commands) = Bridge::new();
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let sessions = [handshake(&url), handshake(&url)];
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = reqwest::Client::builder()
                    .timeout(std::time::Duration::from_secs(3))
                    .build()
                    .unwrap();
                let mut streams = Vec::new();
                for session in &sessions {
                    let stream = client
                        .get(&url)
                        .header("authorization", "Bearer test-token")
                        .header("accept", "text/event-stream")
                        .header("mcp-session-id", session)
                        .header("mcp-protocol-version", "2025-06-18")
                        .send()
                        .await
                        .unwrap();
                    assert_eq!(stream.status(), 200);
                    streams.push(stream);
                }
                bridge.set_catalog(super::super::bridge::ToolCatalog {
                    disabled: vec!["send_request".into()],
                    ..Default::default()
                });
                for mut stream in streams {
                    let mut output = String::new();
                    while !output.contains("notifications/tools/list_changed") {
                        let chunk = stream
                            .chunk()
                            .await
                            .unwrap()
                            .expect("a tool-list notification");
                        output.push_str(&String::from_utf8_lossy(&chunk));
                    }
                }
            });
        let listed = message(
            &post(
                &url,
                Some("test-token"),
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
                None,
                Some(&sessions[0]),
            )
            .body,
        );
        assert!(
            listed["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .all(|tool| tool["name"] != "send_request")
        );
    }
    #[test]
    fn manage_tool_arguments_and_results_travel_through_the_real_mcp_transport() {
        let (bridge, mut commands) = Bridge::new();
        bridge.set_catalog(super::super::bridge::ToolCatalog {
            epoch: 7,
            ..Default::default()
        });
        let worker = std::thread::spawn(move || {
            let mut calls = 0;
            while let Some(command) = commands.blocking_recv() {
                let command = match command {
                    super::super::bridge::Command::Scoped { command, .. } => *command,
                    command => command,
                };
                if let super::super::bridge::Command::ManageTool {
                    request,
                    client,
                    epoch,
                    reply,
                } = command
                {
                    assert_eq!(request.action, crate::local_tool::ManageAction::List);
                    assert_eq!(request.name.as_deref(), Some("sandbox"));
                    assert_eq!(request.limit, Some(2));
                    assert_eq!(client, "test");
                    assert_eq!(epoch, 7);
                    calls += 1;
                    reply.send(Ok(r#"{"tools":[{"name":"sandbox_2fa","enabled":false}],"total":1,"next_offset":null}"#.into())).unwrap();
                }
            }
            calls
        });
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        let listed = message(
            &post(
                &url,
                Some("test-token"),
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#,
                None,
                Some(&session),
            )
            .body,
        );
        let tool = listed["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|tool| tool["name"] == "manage_tool")
            .unwrap();
        assert_eq!(
            tool["inputSchema"]["properties"]["action"]["enum"],
            serde_json::json!(["list", "add", "update", "disable"])
        );
        let called = post(
            &url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"manage_tool","arguments":{"action":"LIST","name":"sandbox","limit":"2"}}}"#,
            None,
            Some(&session),
        );
        assert_eq!(called.status, 200);
        let result = message(&called.body);
        assert_ne!(result["result"]["isError"], true);
        let output: serde_json::Value =
            serde_json::from_str(result["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(output["tools"][0]["enabled"], false);
        assert_eq!(result["result"]["structuredContent"], output);
        let invalid = post(
            &url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"manage_tool","arguments":{"action":"update","name":"sandbox","defaults":{"attempts":2.5}}}}"#,
            None,
            Some(&session),
        );
        assert_eq!(message(&invalid.body)["result"]["isError"], true);
        drop(server);
        drop(bridge);
        assert_eq!(
            worker.join().unwrap(),
            1,
            "invalid arguments never reached the application"
        );
    }
    #[test]
    fn tool_sets_keep_typed_discovery_and_reject_disabled_sends_on_both_protocols() {
        use super::super::{bridge::ToolCatalog, tools::BuiltinToolSet};
        use crate::local_tool::{LocalTool, ProjectTool};
        let (bridge, _commands) = Bridge::new();
        let mut catalog = ToolCatalog::default();
        BuiltinToolSet::Review.apply(&mut catalog.disabled);
        for name in ["z_capture", "a_capture"] {
            catalog.tools.push(LocalTool {
                name: name.into(),
                description: "Inspect a local capture".into(),
                when_to_use: "When reviewing a local capture".into(),
                command: "cat".into(),
                timeout_secs: 30,
                ..Default::default()
            });
            catalog.project.push(ProjectTool {
                name: name.into(),
                enabled: true,
                ..Default::default()
            });
        }
        bridge.set_catalog(catalog);
        let server = start(0, "test-token".into(), bridge).unwrap();
        let url = server.url();
        let session = handshake(&url);
        for protocol in [None, Some("2026-07-28")] {
            let request = |method: &str, params: serde_json::Value| {
                let body =
                    serde_json::json!({"jsonrpc":"2.0","id":3,"method":method,"params":params});
                let response = post_with_protocol(
                    &url,
                    Some("test-token"),
                    &body.to_string(),
                    None,
                    protocol.is_none().then_some(session.as_str()),
                    protocol,
                );
                assert_eq!(response.status, 200, "{}", response.body);
                message(&response.body)
            };
            let listed = request("tools/list", serde_json::json!({}));
            let tools = listed["result"]["tools"].as_array().unwrap();
            let names: Vec<_> = tools
                .iter()
                .map(|tool| tool["name"].as_str().unwrap())
                .collect();
            assert_eq!(
                names.len(),
                16,
                "14 review tools plus two explicitly enabled shell tools"
            );
            assert!(names.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(!names.contains(&"send_request"));
            let exchange = tools
                .iter()
                .find(|tool| tool["name"] == "get_exchange")
                .unwrap();
            assert_eq!(
                exchange["inputSchema"]["properties"]["id"]["type"],
                "integer"
            );
            assert_eq!(exchange["annotations"]["readOnlyHint"], true);
            let failed = request(
                "tools/call",
                serde_json::json!({
                    "name":"send_request", "arguments":{"request":"GET / HTTP/1.1\r\nHost: example.test\r\n\r\n"}
                }),
            );
            assert_eq!(failed["result"]["isError"], true);
            assert_eq!(
                failed["result"]["structuredContent"]["code"],
                "tool_disabled"
            );
            assert_eq!(
                failed["result"]["structuredContent"]["action_completed"],
                false
            );
            let guide = request(
                "resources/read",
                serde_json::json!({"uri":"recon://guides/tools"}),
            );
            let content: serde_json::Value =
                serde_json::from_str(guide["result"]["contents"][0]["text"].as_str().unwrap())
                    .unwrap();
            assert_eq!(content["tool_sets"].as_array().unwrap().len(), 4);
        }
    }
    fn serve() -> (Server, String) {
        let (bridge, _commands) = Bridge::new();
        let server = start(0, "test-token".into(), bridge).expect("bind an ephemeral port");
        let url = server.url();
        (server, url)
    }
    struct Reply {
        status: u16,
        body: String,
        session: Option<String>,
    }
    fn post(
        url: &str,
        token: Option<&str>,
        body: &str,
        origin: Option<&str>,
        session: Option<&str>,
    ) -> Reply {
        post_with_protocol(url, token, body, origin, session, None)
    }
    fn post_with_protocol(
        url: &str,
        token: Option<&str>,
        body: &str,
        origin: Option<&str>,
        session: Option<&str>,
        protocol: Option<&str>,
    ) -> Reply {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let client = reqwest::Client::new();
            let mut request = client
                .post(url)
                .header("content-type", "application/json")
                .header("accept", "application/json, text/event-stream")
                .body(body.to_string());
            if let Some(token) = token {
                request = request.header("authorization", format!("Bearer {token}"));
            }
            if let Some(origin) = origin {
                request = request.header("origin", origin);
            }
            if let Some(session) = session {
                request = request.header("mcp-session-id", session);
            }
            if let Some(protocol) = protocol {
                let mut message: serde_json::Value = serde_json::from_str(body).unwrap();
                message["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] =
                    protocol.into();
                message["params"]["_meta"]["io.modelcontextprotocol/clientCapabilities"] =
                    serde_json::json!({});
                message["params"]["_meta"]["io.modelcontextprotocol/clientInfo"] =
                    serde_json::json!({"name":"test","version":"0"});
                request = request
                    .header("mcp-protocol-version", protocol)
                    .header("mcp-method", message["method"].as_str().unwrap());
                if let Some(name) = message["params"]["name"]
                    .as_str()
                    .or_else(|| message["params"]["uri"].as_str())
                {
                    request = request.header("mcp-name", name);
                }
                request = request.body(message.to_string());
            }
            let response = request.send().await.expect("a reply");
            let status = response.status().as_u16();
            let session = response
                .headers()
                .get("mcp-session-id")
                .and_then(|value| value.to_str().ok())
                .map(str::to_string);
            Reply {
                status,
                session,
                body: response.text().await.unwrap_or_default(),
            }
        })
    }
    fn handshake(url: &str) -> String {
        let opened = post(
            url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
            None,
            None,
        );
        assert_eq!(opened.status, 200, "initialize failed: {}", opened.body);
        let session = opened.session.expect("a session id");
        let ready = post(
            url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            None,
            Some(&session),
        );
        assert_eq!(
            ready.status, 202,
            "a notification is acknowledged, not answered"
        );
        assert!(ready.body.is_empty());
        session
    }
    #[test]
    fn initialization_preserves_the_sdk_negotiated_protocol() {
        let (_server, url) = serve();
        let opened = post(
            &url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"test","version":"0"}}}"#,
            None,
            None,
        );
        assert_eq!(
            message(&opened.body)["result"]["protocolVersion"],
            "2025-06-18"
        );
    }
    #[test]
    fn resource_reads_and_catalogs_supply_required_cache_hints_on_both_protocols() {
        let (_server, url) = serve();
        let session = handshake(&url);
        for protocol in [None, Some("2026-07-28")] {
            for (method, field) in [
                ("tools/list", "tools"),
                ("resources/list", "resources"),
                ("resources/templates/list", "resourceTemplates"),
                ("prompts/list", "prompts"),
                ("resources/read", "contents"),
            ] {
                let mut body = serde_json::json!({"jsonrpc":"2.0","id":2,"method":method});
                if method == "resources/read" {
                    body["params"] = serde_json::json!({"uri":"recon://guides/context"});
                }
                let response = post_with_protocol(
                    &url,
                    Some("test-token"),
                    &body.to_string(),
                    None,
                    protocol.is_none().then_some(session.as_str()),
                    protocol,
                );
                assert_eq!(
                    response.status, 200,
                    "{protocol:?} {method}: {}",
                    response.body
                );
                let value = message(&response.body);
                let result = &value["result"];
                assert!(result[field].is_array(), "{protocol:?} {method}: {value}");
                assert_eq!(result["ttlMs"], 0, "{protocol:?} {method}");
                assert_eq!(result["cacheScope"], "private", "{protocol:?} {method}");
                if protocol.is_some() {
                    assert_eq!(result["resultType"], "complete");
                } else {
                    assert!(result.get("resultType").is_none());
                }
                if method == "resources/list" {
                    assert!(!result[field].as_array().unwrap().is_empty());
                }
                if method == "resources/read" {
                    assert_eq!(result[field][0]["uri"], "recon://guides/context");
                    let guide: serde_json::Value =
                        serde_json::from_str(result[field][0]["text"].as_str().unwrap()).unwrap();
                    assert!(guide.is_object());
                }
            }
        }
        let discovery = post_with_protocol(
            &url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":3,"method":"server/discover","params":{}}"#,
            None,
            None,
            Some("2026-07-28"),
        );
        assert_eq!(discovery.status, 200, "{}", discovery.body);
        let value = message(&discovery.body);
        assert_eq!(value["result"]["ttlMs"], 0);
        assert_eq!(value["result"]["cacheScope"], "private");
        assert!(value["result"]["capabilities"]["resources"].is_object());
    }
    #[test]
    fn a_project_finding_reference_reads_the_same_summary_through_resources_and_tools() {
        use super::super::bridge::Command;
        let reference = "recon://projects/acme%2Dredteam/findings/4";
        let (bridge, mut commands) = Bridge::new();
        let worker = std::thread::spawn(move || {
            let mut reads = 0;
            while let Some(command) = commands.blocking_recv() {
                let command = match command {
                    Command::Scoped { command, .. } => *command,
                    command => command,
                };
                if let Command::ReadFinding {
                    id,
                    reference: target,
                    reply,
                } = command
                {
                    assert_eq!(id, 4);
                    assert_eq!(target.as_deref(), Some(reference));
                    reads += 1;
                    reply
                        .send(Ok(serde_json::json!({
                            "id":4,"uri":reference,"title":"Saved finding",
                            "description":"Report body that should be read separately",
                            "evidence":[],"updated_at":reads
                        })))
                        .unwrap();
                }
            }
            reads
        });
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        for protocol in [None, Some("2026-07-28")] {
            for method in ["resources/read", "tools/call"] {
                let params = if method == "resources/read" {
                    serde_json::json!({"uri":reference})
                } else {
                    serde_json::json!({"name":"get_finding","arguments":{
                        "reference":reference,"part":"summary"
                    }})
                };
                let body =
                    serde_json::json!({"jsonrpc":"2.0","id":4,"method":method,"params":params});
                let response = post_with_protocol(
                    &url,
                    Some("test-token"),
                    &body.to_string(),
                    None,
                    protocol.is_none().then_some(session.as_str()),
                    protocol,
                );
                assert_eq!(response.status, 200, "{}", response.body);
                let value = message(&response.body);
                let result = &value["result"];
                let text = if method == "resources/read" {
                    assert_eq!(result["ttlMs"], 0);
                    assert_eq!(result["cacheScope"], "private");
                    assert_eq!(result["contents"][0]["uri"], reference);
                    &result["contents"][0]["text"]
                } else {
                    assert_ne!(result["isError"], true);
                    &result["content"][0]["text"]
                };
                let summary: serde_json::Value =
                    serde_json::from_str(text.as_str().unwrap()).unwrap();
                assert_eq!(summary["id"], 4);
                assert_eq!(summary["uri"], reference);
                assert!(summary.get("description").is_none());
                assert_eq!(
                    summary["parts"]["description"],
                    format!("{reference}/description")
                );
                assert_eq!(
                    summary["updated_at"],
                    match (protocol, method) {
                        (None, "resources/read") => 1,
                        (None, _) => 2,
                        (_, "resources/read") => 3,
                        _ => 4,
                    }
                );
            }
        }
        drop(server);
        drop(bridge);
        assert_eq!(
            worker.join().unwrap(),
            4,
            "each read fetches the current record"
        );
    }
    #[test]
    fn finding_tools_accept_submitted_evidence_without_recorded_traffic() {
        use super::super::bridge::{Command, FindingDetail};
        let (bridge, mut commands) = Bridge::new();
        let worker = std::thread::spawn(move || {
            let mut writes = 0;
            while let Some(command) = commands.blocking_recv() {
                let command = match command {
                    Command::Scoped { command, .. } => *command,
                    command => command,
                };
                match command {
                    Command::AddFinding {
                        evidence,
                        exchange_id,
                        reply,
                        ..
                    } => {
                        assert_eq!(exchange_id, None);
                        assert_eq!(evidence[0].request, "GET /external HTTP/1.1\r\n\r\n");
                        writes += 1;
                        reply.send(Ok(4)).unwrap();
                    }
                    Command::UpdateFinding {
                        id, patch, reply, ..
                    } => {
                        assert_eq!(id, 4);
                        assert_eq!(patch.exchange_id, None);
                        assert_eq!(patch.evidence[0].response, "External response");
                        writes += 1;
                        reply
                            .send(Ok(FindingDetail {
                                id: 4,
                                uri: "recon://projects/example/findings/4".into(),
                                project_id: "example".into(),
                                project: "Example".into(),
                                title: "External report".into(),
                                severity: "Medium".into(),
                                status: "Open".into(),
                                description: String::new(),
                                evidence: vec![],
                                created: 1,
                                updated: 2,
                            }))
                            .unwrap();
                    }
                    _ => {}
                }
            }
            writes
        });
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        for (name, arguments) in [
            (
                "add_finding",
                serde_json::json!({"title":"External report",
                "evidence":[{"label":"External reproduction", "request":"GET /external HTTP/1.1\r\n\r\n"}]}),
            ),
            (
                "update_finding",
                serde_json::json!({"id":4,
                "evidence":[{"label":"Additional evidence", "response":"External response"}]}),
            ),
        ] {
            let body = serde_json::json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":name,"arguments":arguments}});
            let response = post(
                &url,
                Some("test-token"),
                &body.to_string(),
                None,
                Some(&session),
            );
            assert_eq!(response.status, 200, "{}", response.body);
            let result = message(&response.body);
            assert_ne!(result["result"]["isError"], true, "{result}");
            assert_eq!(result["result"]["structuredContent"]["id"], 4);
        }
        drop(server);
        drop(bridge);
        assert_eq!(worker.join().unwrap(), 2);
    }
    #[test]
    fn a_plain_result_and_a_one_event_stream_reduce_to_the_same_json() {
        let stream = b"event: message\ndata: {\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{}}\n\n";
        assert_eq!(
            single_sse_event(stream).as_deref(),
            Some(r#"{"jsonrpc":"2.0","id":3,"result":{}}"#)
        );
        assert!(single_sse_event(b"data: {}\n\ndata: {}\n").is_none());
    }
    fn message(body: &str) -> serde_json::Value {
        if let Ok(value) = serde_json::from_str(body) {
            return value;
        }
        body.lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .find_map(|data| serde_json::from_str(data).ok())
            .unwrap_or_else(|| panic!("not a JSON-RPC message: {body}"))
    }
    #[test]
    fn project_tools_are_discovered_executed_and_disabled_over_mcp() {
        use crate::local_tool::{LocalTool, ProjectTool};
        use crate::mcp::bridge::{Command, ToolCatalog};
        let (bridge, mut commands) = Bridge::new();
        let tool = LocalTool {
            name: "sandbox_2fa".into(),
            description: "Read a sandbox code".into(),
            when_to_use: "When the sandbox asks for a second factor".into(),
            command: if cfg!(windows) { "[Console]::Out.Write([Console]::In.ReadToEnd())" } else { "cat" }.into(),
            timeout_secs: 30,
            parameters: serde_json::from_value(serde_json::json!([{"name":"account","description":"Sandbox account","type":"string","required":true}])).unwrap(),
            ..Default::default()
        };
        let project = ProjectTool {
            name: tool.name.clone(),
            enabled: true,
            parameters: [("account".into(), "test@example.com".into())].into(),
            ..Default::default()
        };
        let catalog = ToolCatalog {
            tools: vec![tool.clone()],
            project: vec![project.clone()],
            disabled: vec!["get_history".into()],
            ..Default::default()
        };
        bridge.set_catalog(catalog.clone());
        let worker = std::thread::spawn(move || {
            while let Some(command) = commands.blocking_recv() {
                let command = match command {
                    super::super::bridge::Command::Scoped { command, .. } => *command,
                    command => command,
                };
                if let Command::PrepareLocalTool {
                    arguments, reply, ..
                } = command
                {
                    let parameters = tool.arguments(&arguments, &project.parameters).unwrap();
                    let _ = reply.send(Ok((tool, parameters, None)));
                    return;
                }
            }
        });
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        let ask = |id: u32, body: &str| {
            let request = format!(r#"{{"jsonrpc":"2.0","id":{id},{body}}}"#);
            message(&post(&url, Some("test-token"), &request, None, Some(&session)).body)
        };
        let listed = ask(2, r#""method":"tools/list""#);
        let tools = listed["result"]["tools"].as_array().unwrap();
        assert!(!tools.iter().any(|tool| tool["name"] == "get_history"));
        let custom = tools
            .iter()
            .find(|tool| tool["name"] == "sandbox_2fa")
            .unwrap();
        assert!(
            custom["description"]
                .as_str()
                .unwrap()
                .contains("second factor")
        );
        assert!(
            custom["inputSchema"]["required"]
                .as_array()
                .unwrap()
                .is_empty()
        );
        let called = ask(
            3,
            r#""method":"tools/call","params":{"name":"sandbox_2fa","arguments":{}}"#,
        );
        assert_ne!(called["result"]["isError"], true);
        let output: serde_json::Value =
            serde_json::from_str(called["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(output["stdout"], r#"{"account":"test@example.com"}"#);
        worker.join().unwrap();
        let denied = ask(
            4,
            r#""method":"tools/call","params":{"name":"get_history","arguments":{}}"#,
        );
        assert_eq!(denied["result"]["isError"], true);
        let mut disabled = catalog;
        disabled.project[0].enabled = false;
        bridge.set_catalog(disabled);
        let listed = ask(5, r#""method":"tools/list""#);
        assert!(
            !listed["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|tool| tool["name"] == "sandbox_2fa")
        );
    }
    #[test]
    fn a_tool_call_goes_all_the_way_through_the_transport() {
        let (server, url) = serve();
        let session = handshake(&url);
        let listed = post(
            &url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            None,
            Some(&session),
        );
        assert_eq!(listed.status, 200);
        let names: Vec<String> = message(&listed.body)["result"]["tools"]
            .as_array()
            .expect("a tool list")
            .iter()
            .map(|tool| tool["name"].as_str().unwrap_or_default().to_string())
            .collect();
        assert!(names.contains(&"encode_text".to_string()), "{names:?}");
        let called = post(
            &url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"encode_text","arguments":{"format":"url","text":"a b"}}}"#,
            None,
            Some(&session),
        );
        assert_eq!(called.status, 200);
        let value = message(&called.body);
        assert_eq!(value["result"]["content"][0]["text"], "a%20b");
        assert_ne!(value["result"]["isError"], true);
        drop(server);
    }
    #[test]
    fn shared_snapshots_are_discoverable_and_readable_by_their_stable_reference() {
        use super::super::bridge::Command;
        let (bridge, mut commands) = Bridge::new();
        let uri = "recon://projects/example/context/0123456789abcdef0123456789abcdef";
        bridge.set_context_resources(vec![(uri.into(), "GET /draft".into())]);
        let worker = std::thread::spawn(move || {
            let mut reads = 0;
            while let Some(command) = commands.blocking_recv() {
                let command = match command {
                    Command::Scoped { command, .. } => *command,
                    command => command,
                };
                if let Command::SharedContext {
                    reference,
                    read,
                    reply,
                } = command
                {
                    assert_eq!(reference, uri);
                    reads += 1;
                    let packet = crate::agent_context::Packet {
                        reference_id: "0123456789abcdef0123456789abcdef".into(),
                        request: "GET /draft HTTP/1.1\r\nHost: example\r\n\r\n".into(),
                        response_relation: crate::agent_context::ResponseRelation::Absent,
                        ..Default::default()
                    };
                    reply
                        .send(packet.read("example", read).map(|value| value.to_string()))
                        .unwrap();
                }
            }
            reads
        });
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        let ask = |id: u32, method: &str, params: serde_json::Value| {
            let request =
                serde_json::json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
                    .to_string();
            message(&post(&url, Some("test-token"), &request, None, Some(&session)).body)
        };
        let listed = ask(2, "resources/list", serde_json::json!({}));
        assert!(
            listed["result"]["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|resource| resource["uri"] == uri)
        );
        let read = ask(3, "resources/read", serde_json::json!({"uri":uri}));
        let snapshot: serde_json::Value =
            serde_json::from_str(read["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(snapshot["response_relation"], "absent");
        assert!(
            snapshot.get("request").is_none(),
            "the root reference reads a summary"
        );
        assert_eq!(snapshot["parts"]["request"], format!("{uri}/request"));
        let fallback = ask(
            4,
            "tools/call",
            serde_json::json!({"name":"get_agent_context","arguments":{"reference":uri}}),
        );
        assert_ne!(fallback["result"]["isError"], true);
        assert_eq!(fallback["result"]["structuredContent"]["uri"], uri);
        assert_eq!(
            fallback["result"]["structuredContent"], snapshot,
            "tool and resource return the same summary"
        );
        let part_uri = format!("{uri}/request?limit=8");
        let part = ask(6, "resources/read", serde_json::json!({"uri":part_uri}));
        let part: serde_json::Value =
            serde_json::from_str(part["result"]["contents"][0]["text"].as_str().unwrap()).unwrap();
        let tool_part = ask(
            7,
            "tools/call",
            serde_json::json!({"name":"get_agent_context", "arguments":{"reference":uri,"part":"request", "limit":8}}),
        );
        assert_eq!(part, tool_part["result"]["structuredContent"]);
        assert_eq!(part["content"], "GET /dra");
        assert_eq!(part["next_offset"], 8);
        let remaining = ask(
            8,
            "resources/read",
            serde_json::json!({"uri":part["next_uri"]}),
        );
        let remaining: serde_json::Value =
            serde_json::from_str(remaining["result"]["contents"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(remaining["offset"], 8);
        assert_eq!(remaining["content"], "ft HTTP/");
        let invalid = ask(
            9,
            "tools/call",
            serde_json::json!({"name":"get_agent_context", "arguments":{"reference":uri,"part":"summary", "offset":1}}),
        );
        assert_eq!(invalid["result"]["isError"], true);
        let guide = ask(
            10,
            "resources/read",
            serde_json::json!({"uri":"recon://guides/context"}),
        );
        assert!(
            guide["result"]["contents"][0]["text"]
                .as_str()
                .unwrap()
                .contains("get_agent_context")
        );
        let malformed = ask(
            5,
            "resources/read",
            serde_json::json!({"uri":"recon://projects/example/context/1"}),
        );
        assert_eq!(malformed["error"]["code"], -32602);
        drop(server);
        drop(bridge);
        assert_eq!(worker.join().unwrap(), 5);
    }
    #[test]
    fn the_transport_carries_annotations_resources_prompts_and_actionable_errors() {
        let (server, url) = serve();
        let session = handshake(&url);
        let ask = |id: u32, body: &str| {
            let request = format!(r#"{{"jsonrpc":"2.0","id":{id},{body}}}"#);
            message(&post(&url, Some("test-token"), &request, None, Some(&session)).body)
        };
        let tools = ask(10, r#""method":"tools/list""#);
        let find = |name: &str| {
            tools["result"]["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|tool| tool["name"] == name)
                .cloned()
                .unwrap_or_else(|| panic!("no tool {name}"))
        };
        assert_eq!(find("get_history")["annotations"]["readOnlyHint"], true);
        assert_eq!(find("send_request")["annotations"]["openWorldHint"], true);
        assert_eq!(
            find("resolve_intercepted")["annotations"]["destructiveHint"],
            true
        );
        assert_eq!(
            find("resolve_intercepted")["inputSchema"]["properties"]["action"]["enum"][1],
            "drop"
        );
        let resources = ask(11, r#""method":"resources/list""#);
        assert!(
            resources["result"]["resources"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r["uri"] == "recon://findings")
        );
        let templates = ask(12, r#""method":"resources/templates/list""#);
        assert!(
            templates["result"]["resourceTemplates"]
                .as_array()
                .unwrap()
                .iter()
                .any(|template| template["uriTemplate"] == "recon://findings/{id}")
        );
        let prompts = ask(13, r#""method":"prompts/list""#);
        assert_eq!(prompts["result"]["prompts"][0]["name"], "review_traffic");
        let prompt = ask(
            14,
            r#""method":"prompts/get","params":{"name":"write_finding","arguments":{"exchange_id":"5"}}"#,
        );
        assert!(
            prompt["result"]["messages"][0]["content"]["text"]
                .as_str()
                .unwrap()
                .contains("exchange 5")
        );
        let wrong = ask(
            15,
            r#""method":"tools/call","params":{"name":"resolve_intercepted","arguments":{"id":1,"action":"maybe"}}"#,
        );
        assert_eq!(wrong["result"]["isError"], true);
        let text = wrong["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("one of forward, drop"), "{text}");
        drop(server);
    }
    #[test]
    fn a_failing_tool_is_a_result_not_a_transport_error() {
        let (server, url) = serve();
        let session = handshake(&url);
        let called = post(
            &url,
            Some("test-token"),
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"decode_text","arguments":{"format":"url","text":"%zz"}}}"#,
            None,
            Some(&session),
        );
        assert_eq!(called.status, 200, "the transport succeeded");
        let value = message(&called.body);
        assert!(
            value["error"].is_null(),
            "the model has to be able to read the failure and try again"
        );
        assert_eq!(value["result"]["isError"], true);
        drop(server);
    }
    #[test]
    fn unknown_tools_are_protocol_errors_and_partial_or_needs_input_results_are_tool_errors() {
        use super::super::bridge::Command;
        let (bridge, mut commands) = Bridge::new();
        let worker = std::thread::spawn(move || {
            while let Some(command) = commands.blocking_recv() {
                let command = match command {
                    Command::Scoped { command, .. } => *command,
                    command => command,
                };
                match command {
                    Command::Send { reply, .. } => {
                        let _ = reply.send(Err(
                            r#"{"status":"needs_input","reference":"{{recon:login.password}}"}"#
                                .into(),
                        ));
                    }
                    Command::SendRequests { reply, .. } => {
                        let _ = reply.send(Ok(vec![Err("connection failed".into())]));
                    }
                    Command::ReadFinding { id, reply, .. } => {
                        let _ = reply.send(Err(if id == 6 {
                            "No finding with id 6".into()
                        } else {
                            "Could not restore Findings: damaged original".into()
                        }));
                    }
                    _ => {}
                }
            }
        });
        let server = start(0, "test-token".into(), bridge.clone()).unwrap();
        let url = server.url();
        let session = handshake(&url);
        let ask = |body| message(&post(&url, Some("test-token"), body, None, Some(&session)).body);
        let unknown = ask(
            r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"missing_tool","arguments":{}}}"#,
        );
        assert_eq!(unknown["error"]["code"], -32602);
        let input = ask(
            r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"send_request","arguments":{"request":"GET / HTTP/1.1\r\nHost: example.test\r\n\r\n"}}}"#,
        );
        assert_eq!(input["result"]["isError"], true);
        assert_eq!(
            input["result"]["structuredContent"]["status"],
            "needs_input"
        );
        let partial = ask(
            r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"send_requests","arguments":{"requests":["GET / HTTP/1.1\r\nHost: example.test\r\n\r\n"]}}}"#,
        );
        assert_eq!(partial["result"]["isError"], true);
        let text: serde_json::Value =
            serde_json::from_str(partial["result"]["content"][0]["text"].as_str().unwrap())
                .unwrap();
        assert_eq!(text, partial["result"]["structuredContent"]);
        assert!(text.to_string().contains("connection failed"));
        let missing = ask(
            r#"{"jsonrpc":"2.0","id":6,"method":"resources/read","params":{"uri":"recon://findings/6"}}"#,
        );
        assert_eq!(missing["error"]["code"], -32002);
        let damaged = ask(
            r#"{"jsonrpc":"2.0","id":7,"method":"resources/read","params":{"uri":"recon://findings/7"}}"#,
        );
        assert_eq!(damaged["error"]["code"], -32603);
        drop(server);
        drop(bridge);
        worker.join().unwrap();
    }
    #[test]
    fn the_port_is_shut_before_the_protocol_is_reached() {
        let (server, url) = serve();
        let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"0"}}}"#;
        assert_eq!(post(&url, None, hello, None, None).status, 401, "no token");
        assert_eq!(post(&url, Some("wrong"), hello, None, None).status, 401);
        assert_eq!(
            post(
                &url,
                Some("test-token"),
                hello,
                Some("https://evil.example"),
                None
            )
            .status,
            403,
            "a foreign Origin is refused even with the right token"
        );
        assert_eq!(
            post(
                &url,
                Some("test-token"),
                hello,
                Some("http://localhost:3000"),
                None
            )
            .status,
            200,
            "a local Origin is fine"
        );
        drop(server);
    }
    #[test]
    fn a_request_off_the_endpoint_is_not_found() {
        let (server, url) = serve();
        let elsewhere = url.replace(ENDPOINT, "/nope");
        assert_eq!(
            post(&elsewhere, Some("test-token"), "{}", None, None).status,
            404
        );
        drop(server);
    }
    #[test]
    fn a_server_without_a_token_refuses_to_listen() {
        let (bridge, _commands) = Bridge::new();
        let Err(error) = start(0, String::new(), bridge) else {
            panic!("a server with no token must refuse to listen");
        };
        assert!(error.to_string().contains("token"), "{error}");
    }
    #[test]
    fn dropping_the_server_frees_the_port() {
        let (bridge, _commands) = Bridge::new();
        let first = start(0, "test-token".into(), bridge.clone()).unwrap();
        let port = first.addr().port();
        drop(first);
        let second =
            start(port, "test-token".into(), bridge).expect("the port must be free once dropped");
        assert_eq!(second.addr().port(), port);
    }
    fn with_headers(pairs: &[(&str, &str)]) -> Request<()> {
        let mut builder = Request::builder().uri(ENDPOINT);
        for (name, value) in pairs {
            builder = builder.header(*name, *value);
        }
        builder.body(()).unwrap()
    }
    #[test]
    fn the_bearer_scheme_is_case_insensitive_but_the_token_is_not() {
        let request = with_headers(&[("authorization", "bearer test-token")]);
        assert!(token_matches(bearer(&request), "test-token"));
        let request = with_headers(&[("authorization", "BEARER  test-token")]);
        assert!(token_matches(bearer(&request), "test-token"));
        let request = with_headers(&[("authorization", "Bearer TEST-TOKEN")]);
        assert!(!token_matches(bearer(&request), "test-token"));
        let request = with_headers(&[("authorization", "Basic test-token")]);
        assert!(!token_matches(bearer(&request), "test-token"));
        assert!(!token_matches(Some("test-toke"), "test-token"));
        assert!(!token_matches(Some("test-tokenx"), "test-token"));
        assert!(!token_matches(None, "test-token"));
    }
    #[test]
    fn only_loopback_origins_are_allowed_including_ipv6() {
        for origin in [
            "http://localhost:3000",
            "http://127.0.0.1",
            "http://[::1]:8080",
            "https://[::1]",
        ] {
            assert!(
                origin_is_local(&with_headers(&[("origin", origin)])),
                "{origin}"
            );
        }
        for origin in [
            "https://evil.example",
            "http://localhost.evil.example",
            "http://127.0.0.1.nip.io",
            "null",
        ] {
            assert!(
                !origin_is_local(&with_headers(&[("origin", origin)])),
                "{origin}"
            );
        }
        assert!(origin_is_local(&with_headers(&[])));
    }
    #[test]
    fn a_foreign_origin_is_refused_over_the_wire() {
        let (server, url) = serve();
        let refused = post(
            &url,
            Some("test-token"),
            "{}",
            Some("https://evil.example"),
            None,
        );
        assert_eq!(refused.status, 403);
        drop(server);
    }
}
