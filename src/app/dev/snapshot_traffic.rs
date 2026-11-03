//! Snapshot setup for the traffic steps.
use super::*;

/// Prepares `step` when it belongs here; returns whether it did.
pub(super) fn prepare(this: &mut Workspace, step: &str, cx: &mut Context<Workspace>) -> bool {
    match step {
        "clear-history" => {
            this.select_tool(LOGGER, cx);
            this.confirm_clear = true;
        }
        "proxy-websockets" | "proxy-websocket-connections" => {
            this.proxy.sockets.clear();
            for (id, url) in [
                (13, "wss://push.services.example/live"),
                (12, "wss://api.example.com/ws/notification/"),
            ] {
                this.proxy.sockets.open(id, url.into(), "api.example.com".into(),
                    "GET /ws/notification/ HTTP/1.1\r\nHost: api.example.com\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n".into(),
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\r\n".into(), true, crate::logger::now_ms());
                for n in 0..12 {
                    let body = format!(
                        "{{\"messageType\":\"notification\",\"sequence\":{n},\"data\":{{\"status\":\"ready\"}}}}"
                    );
                    this.proxy.sockets.message(
                        id,
                        n % 2 == 0,
                        crate::websocket::Message {
                            opcode: crate::websocket::Opcode::Text,
                            payload: body.as_bytes().to_vec(),
                            compressed: false,
                            frames: 1,
                        },
                        body.len(),
                        crate::logger::now_ms(),
                    );
                }
            }
            this.socket_opened(12, cx);
            this.select_socket(12, cx);
            this.select_socket_frame(1, cx);
            this.proxy.socket_pretty = true;
            this.select_socket_frame(1, cx);
            this.proxy.socket_connections = step == "proxy-websocket-connections";
            if this.proxy.socket_connections {
                this.select_socket(12, cx);
            }
            this.proxy
                .socket_search
                .update(cx, |editor, cx| editor.set_text("", cx));
            this.select_tool(PROXY, cx);
            this.proxy.proxy_body = ProxyBody::Sockets;
        }
        "logger-filter-error" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(LOGGER, cx);
            this.history(Which::Logger)
                .filter
                .clone()
                .update(cx, |editor, cx| {
                    editor.set_text("req.method eq eq www.example.com", cx)
                });
            this.refresh_history(Which::Logger, cx);
            this.reveal_filter_error(Which::Logger, cx);
        }
        "logger-failed" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(LOGGER, cx);
            let id = this.log.record(crate::logger::Entry {
                at: crate::logger::now_ms(),
                host: "api.example.test".into(),
                method: "GET".into(),
                target: "/session".into(),
                request: "GET /session HTTP/1.1\r\nHost: api.example.test\r\nAccept: application/json\r\n\r\n".into(),
                error: "Could not send the request to api.example.test: the request timed out after 60 seconds.".into(),
                tool: crate::logger::Tool::Repeater,
                ..Default::default()
            });
            if let Some(id) = id {
                this.select_history_row(Which::Logger, id, cx);
                this.history_mut(Which::Logger).message.side = Pane::Response;
            }
        }
        "content-stress"
        | "content-stress-no-response"
        | "content-stress-empty-body"
        | "logger-actions" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(LOGGER, cx);
            let host = "api.0o1il.example.test";
            let path = "/v1/organizations/org_0O1Il/projects/project_11234/exports/quarterly-access-review?cursor=0O1Il&include=members%2Croles%2Caudit_events&locale=zh-CN";
            let selected_request = if step == "content-stress-no-response" {
                "11234"
            } else {
                "7"
            };
            let mut selected_id = None;
            for (request_id, path, status, millis, body) in [
                (
                    "7",
                    path,
                    Some(200),
                    8,
                    r#"{"id":"7","name":"研发组织 · 权限复核","glyphs":"0 O o 1 I l","verified":false}"#,
                ),
                (
                    "108",
                    "/v1/projects/108/members",
                    Some(403),
                    1188,
                    r#"{"error":{"code":"forbidden","message":"The viewer cannot read this project."}}"#,
                ),
                ("11234", "/v1/projects/11234/exports/pending", None, 0, ""),
            ] {
                let response = match status {
                    Some(code) => format!(
                        "HTTP/1.1 {code} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}",
                        if code == 200 { "OK" } else { "Forbidden" },
                        body.len(),
                    ),
                    None => String::new(),
                };
                let existing = this
                    .log
                    .entries()
                    .find(|entry| entry.host == host && entry.target == path)
                    .map(|entry| entry.id);
                let id = existing.or_else(|| this.log.record(crate::logger::Entry {
                    at: crate::logger::now_ms(),
                    host: host.into(),
                    method: "GET".into(),
                    target: path.into(),
                    request: format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nAccept: application/json\r\nX-Request-ID: {request_id}\r\nX-Review-Sample: fictional\r\n\r\n"),
                    response,
                    status,
                    bytes: body.len(),
                    millis,
                    tool: crate::logger::Tool::Proxy,
                    tls: true,
                    ..Default::default()
                }));
                if request_id == selected_request {
                    selected_id = id;
                }
            }
            this.history_mut(Which::Logger).in_scope_only = false;
            this.history(Which::Logger)
                .filter
                .update(cx, |editor, cx| editor.set_text("", cx));
            this.refresh_history(Which::Logger, cx);
            if let Some(id) = selected_id {
                this.select_history_row(Which::Logger, id, cx);
            }
            this.history_mut(Which::Logger).message.side = if step == "content-stress-no-response" {
                Pane::Response
            } else {
                Pane::Request
            };
            if step == "content-stress-empty-body" {
                this.set_host_view(
                    super::message_host::Host::History(Which::Logger),
                    Pane::Request,
                    ResponseView::Body,
                    cx,
                );
            }
            if step == "logger-actions" {
                this.open_anchored_menu(
                    gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(0.0)),
                    MenuTarget::HistoryActions(Which::Logger),
                    cx,
                );
            }
        }
        "proxy-history" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(PROXY, cx);
            this.proxy.proxy_body = ProxyBody::History;
            let first = this.log.entries().nth(1).map(|entry| entry.id);
            if let Some(first) = first {
                this.select_history_row(Which::Proxy, first, cx);
            }
        }
        "proxy-multiselect" => {
            this.set_layout(Layout::Columns, cx);
            this.select_tool(PROXY, cx);
            this.proxy.proxy_body = ProxyBody::History;
            let ids: Vec<u64> = this.log.entries().map(|entry| entry.id).take(4).collect();
            if let Some(shown) = ids.first().copied() {
                let picked = ids.iter().copied().skip(1).step_by(1).take(2);
                let marks = picked.chain([shown]).collect();
                this.select_history_row(Which::Proxy, shown, cx);
                this.set_marks(Which::Proxy, marks, Some(shown), cx);
            }
        }
        "proxy-intercept" => {
            this.select_tool(PROXY, cx);
            this.proxy.proxy_body = ProxyBody::Intercept;
        }
        "logger" => this.select_tool(LOGGER, cx),
        _ => return false,
    }
    true
}
