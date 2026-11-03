use super::listener::port_failure;
use super::*;

impl Workspace {
    pub fn apply_proxy(&mut self, cx: &mut Context<Self>) {
        if !self.proxy.held.is_empty() {
            // Restarting the listener would drop what is held, but the rules (scope, intercept,
            // match and replace) are plain state and must follow the project that is now open.
            self.apply_intercept(cx);
            self.apply_passthrough(cx);
            self.apply_rewrite(cx);
            self.report_failure(
                "Forward or drop held messages before changing proxy settings",
                cx,
            );
            return;
        }
        self.proxy.server = None;
        self.proxy.proxy_task = None;
        self.proxy.proxy_error = None;
        self.proxy.proxy_port_taken = false;
        self.apply_intercept(cx);
        self.apply_passthrough(cx);
        self.apply_rewrite(cx);
        if !self.settings.proxy.enabled {
            cx.notify();
            return;
        }
        let authority = match self.proxy.proxy_ca.clone() {
            Some(authority) => authority,
            None => {
                let loaded = match &self.proxy.proxy_ca_dir {
                    Some(directory) => CertificateAuthority::load_or_create_in(directory),
                    None => CertificateAuthority::load_or_create(),
                };
                match loaded {
                    Ok(authority) => {
                        let authority = std::sync::Arc::new(authority);
                        self.proxy.proxy_ca = Some(authority.clone());
                        authority
                    }
                    Err(error) => {
                        self.proxy.proxy_error = Some(error.to_string().into());
                        cx.notify();
                        return;
                    }
                }
            }
        };
        let (bridge, commands) = crate::proxy::bridge::Bridge::new();
        let proxy_client: std::sync::Arc<dyn http_client::HttpClient> =
            match crate::wire::Client::new() {
                Ok(client) => std::sync::Arc::new(client),
                Err(error) => {
                    self.proxy.proxy_error = Some(error.to_string().into());
                    cx.notify();
                    return;
                }
            };
        match crate::proxy::server::start(
            self.settings.proxy.port,
            self.settings.proxy.allow_lan,
            proxy_client,
            authority,
            self.proxy.intercept.clone(),
            self.proxy.passthrough.clone(),
            self.proxy.rewrite.clone(),
            bridge,
        ) {
            Ok(server) => {
                self.settings.proxy.port = server.port();
                server
                    .upstream()
                    .set(self.settings.sending.verify_tls, self.upstream_proxy());
                self.proxy.server = Some(server);
                self.proxy.listen_banner_dismissed = false;
                self.serve_proxy(commands, cx);
            }
            Err(error) => {
                let (message, taken) = port_failure(self.settings.proxy.port, &error);
                self.proxy.proxy_error = Some(message);
                self.proxy.proxy_port_taken = taken;
            }
        }
        cx.notify();
    }
    pub fn serve_proxy(
        &mut self,
        mut commands: tokio::sync::mpsc::UnboundedReceiver<ProxyCommand>,
        cx: &mut Context<Self>,
    ) {
        self.proxy.proxy_task = Some(cx.spawn(async move |this, cx| {
            while let Some(command) = commands.recv().await {
                let delivered = match command {
                    ProxyCommand::Record {
                        request,
                        response,
                        host,
                        status,
                        bytes,
                        millis,
                        error,
                        edited,
                        secure,
                        notes,
                    } => this.update(&mut *cx, |this, cx| {
                        this.record_proxied(
                            &request, response, &host, status, bytes, millis, error, edited,
                            secure, notes, cx,
                        );
                    }),
                    ProxyCommand::SocketOpened {
                        socket,
                        url,
                        host,
                        request,
                        response,
                        secure,
                    } => this.update(&mut *cx, |this, cx| {
                        let at = crate::logger::now_ms();
                        this.proxy
                            .sockets
                            .open(socket, url, host, request, response, secure, at);
                        this.socket_opened(socket, cx);
                        cx.notify();
                    }),
                    ProxyCommand::SocketMessage {
                        socket,
                        from_client,
                        message,
                        real_len,
                    } => this.update(&mut *cx, |this, cx| {
                        let at = crate::logger::now_ms();
                        this.proxy
                            .sockets
                            .message(socket, from_client, message, real_len, at);
                        if this.tool == PROXY && this.proxy.proxy_body == ProxyBody::Sockets {
                            cx.notify();
                        }
                    }),
                    ProxyCommand::SocketClosed { socket, reason } => {
                        this.update(&mut *cx, |this, cx| {
                            let at = crate::logger::now_ms();
                            this.proxy.sockets.close(socket, reason, at);
                            cx.notify();
                        })
                    }
                    ProxyCommand::Hold {
                        direction,
                        host,
                        raw,
                        request,
                        secure,
                        reply,
                    } => this.update(&mut *cx, |this, cx| {
                        let arrival = HeldArrival {
                            direction,
                            host,
                            raw,
                            request,
                            secure,
                        };
                        this.hold(arrival, reply, cx);
                    }),
                };
                if delivered.is_err() {
                    return;
                }
            }
        }));
    }
    #[allow(clippy::too_many_arguments)]
    fn record_proxied(
        &mut self,
        request: &str,
        response: String,
        host: &str,
        status: Option<u16>,
        bytes: usize,
        millis: u64,
        error: String,
        edited: bool,
        secure: bool,
        notes: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let mut line = request
            .lines()
            .next()
            .unwrap_or_default()
            .split_whitespace();
        let method = line.next().unwrap_or_default().to_string();
        let target = line.next().unwrap_or("/");
        let url = if target.starts_with("http://") || target.starts_with("https://") {
            target.to_string()
        } else if method.eq_ignore_ascii_case("CONNECT") {
            format!("https://{target}")
        } else {
            format!("https://{host}{target}")
        };
        let Some(id) = self.record_sent(
            crate::logger::Tool::Proxy,
            String::new(),
            request,
            &url,
            &method,
            cx,
        ) else {
            return;
        };
        self.log.complete(id, |entry| {
            entry.edited = edited;
            entry.tls = secure;
        });
        self.complete_log_entry(
            id,
            status,
            response,
            bytes,
            millis,
            error,
            notes.join(" · "),
            cx,
        );
    }
    fn hold(
        &mut self,
        arrival: HeldArrival,
        reply: tokio::sync::oneshot::Sender<Decision>,
        cx: &mut Context<Self>,
    ) {
        if !self.proxy.intercept.holds(arrival.direction, &arrival.host) {
            let _ = reply.send(Decision::Forward(arrival.raw));
            return;
        }
        let id = self.proxy.next_held_id;
        self.proxy.next_held_id += 1;
        let row = proxy_view::held_row(&arrival, crate::logger::now_ms());
        let request = arrival.request;
        let raw = arrival.raw;
        let editor = cx.new(|cx| Editor::new(raw.clone(), cx).context_menu(false));
        let view = ResponseView::Pretty;
        let shown = view.render(&raw);
        let part = cx.new(|cx| Editor::new(shown.clone(), cx).context_menu(false));
        let subscriptions = vec![
            cx.observe(&editor, move |this: &mut Workspace, _, cx| {
                this.sync_held_part(id, cx);
                this.refresh_held_matches(cx);
                cx.notify();
            }),
            cx.observe(&part, move |this: &mut Workspace, _, cx| {
                this.sync_held_raw(id, cx);
                this.refresh_held_matches(cx);
                cx.notify();
            }),
        ];
        self.proxy.held.push(Held {
            id,
            direction: arrival.direction,
            arrived: raw.clone(),
            editor,
            part,
            view,
            part_shown: shown,
            raw_synced: raw,
            row,
            request,
            reply: Some(reply),
            _subscriptions: subscriptions,
        });
        if self.proxy.held_selected.is_none() {
            self.proxy.held_selected = Some(id);
        }
        cx.notify();
    }
}
