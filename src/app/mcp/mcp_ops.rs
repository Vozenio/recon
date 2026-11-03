use super::*;
use crate::mcp::failure::ToolFailure;

impl Workspace {
    pub fn serve_mcp(
        &mut self,
        mut commands: tokio::sync::mpsc::UnboundedReceiver<McpCommand>,
        cx: &mut Context<Self>,
    ) {
        self.mcp.task = Some(cx.spawn(async move |this, cx| {
            while let Some(command) = commands.recv().await {
                let this = this.clone();
                cx.spawn(async move |cx| {
                    let (command, rejection) = match command {
                        McpCommand::Scoped { epoch, command, rejection } => {
                            if rejection.is_closed() { return; }
                            match this.read_with(&*cx, |this, _| {
                                if this.project_epoch != epoch {
                                    return Err(ToolFailure::new("project_changed", "Project changed before the MCP operation started; retry in the intended project", Some(false), false, None).encode());
                                }
                                match command.as_ref() {
                                    McpCommand::ListFindings { .. } | McpCommand::ReadFinding { .. } | McpCommand::AddFinding { .. } | McpCommand::UpdateFinding { .. } => this.findings_ready()?,
                                    McpCommand::GetScope { .. } | McpCommand::SetScope { .. } | McpCommand::SetIntercept { .. } | McpCommand::ManageTool { .. } | McpCommand::PrepareLocalTool { .. } => {
                                        if let Some(directory) = this.current_project.dir() { crate::settings::ProjectFile::load_checked(&directory).map_err(|error| error.to_string())?; }
                                    }
                                    McpCommand::NewRepeaterTab { .. } => {
                                        match this.current_project.dir() {
                                            Some(directory) => { crate::session::load_from_checked(&directory).map_err(|error| error.to_string())?; }
                                            None => { crate::session::load_checked().map_err(|error| error.to_string())?; }
                                        }
                                    }
                                    McpCommand::ProjectResources { .. } | McpCommand::ManageProjectResource { .. } => {
                                        if let Some(directory) = crate::shared_library::directory() { crate::resource::Resources::load(&directory)?; }
                                    }
                                    McpCommand::CheckCanary { .. } | McpCommand::MintCanary { .. } => {
                                        if let Some(directory) = this.current_project.dir() { crate::oob::Canaries::load_checked(&directory).map_err(|error| error.to_string())?; }
                                    }
                                    McpCommand::AgentContext { .. } | McpCommand::SharedContext { .. } => {
                                        if let Some(directory) = this.current_project.dir() { crate::agent_context::load(&directory)?; }
                                    }
                                    _ => {}
                                }
                                Ok::<_, String>(())
                            }) {
                                Ok(Ok(())) => (*command, Some(rejection)),
                                Ok(Err(error)) => {
                                    let _ = rejection.send(error);
                                    return;
                                }
                                Err(_) => {
                                    let _ = rejection.send("Recon is closing".into());
                                    return;
                                }
                            }
                        }
                        command => (command, None),
                    };
                    // Retain the error channel until the command has replied.
                    let _rejection = rejection;
                    match command {
                    McpCommand::Scoped { .. } => unreachable!("MCP requests have only one scope envelope"),
                    command @ McpCommand::ManageProjectResource { .. } => Self::on_manage_project_resource(&this, &mut *cx, command).await,
                    command @ McpCommand::ProjectResources { .. } => Self::on_project_resources(&this, &mut *cx, command).await,
                    command @ McpCommand::ManageTool { .. } => Self::on_manage_tool(&this, &mut *cx, command).await,
                    command @ McpCommand::Send { .. } => Self::on_send(&this, &mut *cx, command).await,
                    command @ McpCommand::History { .. } => Self::on_history(&this, &mut *cx, command).await,
                    command @ McpCommand::Exchange { .. } => Self::on_exchange(&this, &mut *cx, command).await,
                    command @ McpCommand::NewRepeaterTab { .. } => Self::on_new_repeater_tab(&this, &mut *cx, command).await,
                    command @ McpCommand::ListTabs { .. } => Self::on_list_tabs(&this, &mut *cx, command).await,
                    command @ McpCommand::GetTab { .. } => Self::on_get_tab(&this, &mut *cx, command).await,
                    command @ McpCommand::GetScope { .. } => Self::on_get_scope(&this, &mut *cx, command).await,
                    command @ McpCommand::SetScope { .. } => Self::on_set_scope(&this, &mut *cx, command).await,
                    command @ McpCommand::SendRequests { .. } => Self::on_send_requests(&this, &mut *cx, command).await,
                    command @ McpCommand::SiteMap { .. } => Self::on_site_map(&this, &mut *cx, command).await,
                    command @ McpCommand::ListHeld { .. } => Self::on_list_held(&this, &mut *cx, command).await,
                    command @ McpCommand::ResolveHeld { .. } => Self::on_resolve_held(&this, &mut *cx, command).await,
                    command @ McpCommand::SetIntercept { .. } => Self::on_set_intercept(&this, &mut *cx, command).await,
                    command @ McpCommand::ListFindings { .. } => Self::on_list_findings(&this, &mut *cx, command).await,
                    command @ McpCommand::ReadFinding { .. } => Self::on_read_finding(&this, &mut *cx, command).await,
                    command @ McpCommand::UpdateFinding { .. } => Self::on_update_finding(&this, &mut *cx, command).await,
                    command @ McpCommand::AddFinding { .. } => Self::on_add_finding(&this, &mut *cx, command).await,
                    command @ McpCommand::ImportHar { .. } => Self::on_import_har(&this, &mut *cx, command).await,
                    command @ McpCommand::MintCanary { .. } => Self::on_mint_canary(&this, &mut *cx, command).await,
                    command @ McpCommand::CheckCanary { .. } => Self::on_check_canary(&this, &mut *cx, command).await,
                    command @ McpCommand::PassiveScan { .. } => Self::on_passive_scan(&this, &mut *cx, command).await,
                    command @ McpCommand::WebSocket { .. } => Self::on_web_socket(&this, &mut *cx, command).await,
                    command @ McpCommand::Status { .. } => Self::on_status(&this, &mut *cx, command).await,
                    command @ McpCommand::ListProjects { .. } => Self::on_list_projects(&this, &mut *cx, command).await,
                    command @ McpCommand::CreateProject { .. } => Self::on_create_project(&this, &mut *cx, command).await,
                    command @ McpCommand::SwitchProject { .. } => Self::on_switch_project(&this, &mut *cx, command).await,
                    command @ McpCommand::AgentContext { .. } => Self::on_agent_context(&this, &mut *cx, command).await,
                    command @ McpCommand::SharedContext { .. } => Self::on_shared_context(&this, &mut *cx, command).await,
                    command @ McpCommand::PrepareLocalTool { .. } => Self::on_prepare_local_tool(&this, &mut *cx, command).await,
                    command @ McpCommand::Activity { .. } => Self::on_activity(&this, &mut *cx, command).await,
                    }
                })
                .detach();
            }
        }));
    }
    pub(super) fn agent_tab_list(&self, cx: &App) -> Vec<crate::mcp::bridge::TabInfo> {
        self.repeater
            .tabs
            .iter()
            .map(|tab| {
                let raw = tab.request.read(cx).text();
                let request_line = raw.lines().next().unwrap_or_default().to_string();
                let host = header_value(raw, "host").unwrap_or_default().to_string();
                let name = tab
                    .name
                    .as_ref()
                    .map(|name| name.to_string())
                    .unwrap_or_else(|| derive_tab_label(raw));
                crate::mcp::bridge::TabInfo {
                    id: tab.id,
                    name,
                    request_line,
                    host,
                }
            })
            .collect()
    }
    pub(super) fn agent_tab_detail(
        &self,
        id: usize,
        cx: &App,
    ) -> Option<crate::mcp::bridge::TabDetail> {
        let tab = self.repeater.tabs.iter().find(|tab| tab.id == id)?;
        let raw = tab.request.read(cx).text().to_string();
        let name = tab
            .name
            .as_ref()
            .map(|name| name.to_string())
            .unwrap_or_else(|| derive_tab_label(&raw));
        Some(crate::mcp::bridge::TabDetail {
            id: tab.id,
            name,
            request: raw,
            response: tab.raw_response.clone(),
            status: tab.status,
        })
    }
    pub(super) fn agent_site_map(&self, host: Option<&str>) -> String {
        let visits: Vec<crate::sitemap::Visit> = self
            .log
            .entries()
            .filter(|entry| host.is_none_or(|want| entry.host.eq_ignore_ascii_case(want)))
            .filter_map(|entry| {
                let target = crate::net::Target::from_url(&format!(
                    "{}{}",
                    if entry.tls { "https://" } else { "http://" },
                    entry.host
                ));
                (!entry.host.is_empty()).then(|| crate::sitemap::Visit {
                    host: entry.host.clone(),
                    port: target.port,
                    tls: entry.tls,
                    method: &entry.method,
                    path: &entry.target,
                    status: entry.status,
                    bytes: entry.bytes,
                    content_type: &entry.content_type,
                })
            })
            .collect();
        let sites = crate::sitemap::build(visits);
        if sites.is_empty() {
            return "No traffic recorded yet.".to_string();
        }
        sites
            .iter()
            .map(crate::sitemap::outline)
            .collect::<Vec<_>>()
            .join("\n")
    }
    pub(super) fn observe_canaries(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.canaries.is_empty() {
            return;
        }
        let Some(entry) = self.log.get(id) else {
            return;
        };
        let new = self
            .canaries
            .observe(id, entry.at, &entry.host, &entry.request, &entry.response);
        if new > 0 {
            if let Some(dir) = self.current_project.dir()
                && let Err(error) = self.canaries.save(&dir)
            {
                self.report_failure(format!("Could not save canary observations: {error}"), cx);
            }
            self.notify_user("An out-of-band canary fired", cx);
            cx.notify();
        }
    }
    pub(super) fn import_har_text(
        &mut self,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        let imported = crate::har::import(text)?;
        // Keep the UI and id allocator unchanged until the complete import is durable.
        self.flush_log()
            .map_err(|error| format!("Could not save existing history before import: {error}"))?;
        let mut log = self.log.clone();
        let mut entries = Vec::new();
        let mut added = 0;
        for exchange in imported {
            let target = crate::net::Target::from_url(&exchange.url);
            let (host, path) = super::split_url(&exchange.url);
            let method = exchange
                .request
                .split_whitespace()
                .next()
                .unwrap_or("GET")
                .to_string();
            let status = status_of(&exchange.response);
            let content_type = crate::logger::content_type_of(&exchange.response);
            let bytes = crate::format::split_message(&exchange.response).1.len();
            let id = log.record(crate::logger::Entry {
                at: if exchange.started_at > 0 {
                    exchange.started_at
                } else {
                    crate::logger::now_ms()
                },
                tool: crate::logger::Tool::Proxy,
                client: "HAR import".into(),
                method,
                host,
                target: path,
                status,
                request: exchange.request,
                response: exchange.response,
                bytes,
                millis: exchange.time_ms,
                tls: target.tls,
                content_type,
                ..Default::default()
            });
            if let Some(id) = id {
                log.complete(id, |_| {});
                if let Some(entry) = log.get(id) {
                    entries.push(entry.clone());
                }
                added += 1;
            }
        }
        if added > 0 {
            let path = self
                .active_log_path()
                .ok_or("Could not locate the history directory")?;
            if let Err(error) = crate::logger::Log::append_batch(&path, &entries) {
                let error =
                    format!("HAR was not imported because history could not be saved: {error}");
                self.report_failure(error.clone(), cx);
                return Err(error);
            }
            self.log = log;
            for entry in &entries {
                self.canaries.observe(
                    entry.id,
                    entry.at,
                    &entry.host,
                    &entry.request,
                    &entry.response,
                );
            }
            if let Some(dir) = self.current_project.dir()
                && let Err(error) = self.canaries.save(&dir)
            {
                self.report_failure(
                    format!("HAR was saved, but canary observations could not be saved: {error}"),
                    cx,
                );
            }
            crate::logger::store::note_appended(&path, added, Default::default());
            for which in Which::ALL {
                self.refresh_history(which, cx);
            }
            self.schedule_save(cx);
            cx.notify();
        }
        Ok(added)
    }
    pub(super) fn mint_canary(
        &mut self,
        note: String,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        let token = self
            .canaries
            .mint(note, crate::logger::now_ms())
            .ok_or_else(|| {
                "rng_unavailable: the system random source failed, so no canary was minted"
                    .to_string()
            })?;
        if let Some(dir) = self.current_project.dir()
            && let Err(error) = self.canaries.save(&dir)
        {
            self.canaries
                .canaries
                .retain(|canary| canary.token != token);
            let error = format!("Could not save canary; it was not created: {error}");
            self.report_failure(error.clone(), cx);
            return Err(error);
        }
        cx.notify();
        Ok(token)
    }
    pub(super) fn run_passive_scan(&self, host: Option<&str>) -> Vec<crate::passive::Note> {
        let mut seen = std::collections::HashSet::new();
        let mut notes = Vec::new();
        for entry in self.log.entries().rev() {
            if host.is_some_and(|want| !entry.host.eq_ignore_ascii_case(want)) {
                continue;
            }
            if entry.response.is_empty() {
                continue;
            }
            let (head, _) = crate::format::split_message(&entry.response);
            let url = format!(
                "{}{}{}",
                if entry.tls { "https://" } else { "http://" },
                entry.host,
                entry.target
            );
            let observed = crate::passive::Observed {
                url: &url,
                tls: entry.tls,
                status: entry.status,
                response_head: head,
                content_type: &entry.content_type,
            };
            for note in crate::passive::scan(&observed) {
                if seen.insert((note.rule, entry.host.clone())) {
                    notes.push(note);
                }
            }
        }
        notes
    }
    pub(super) fn agent_list_held(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<crate::mcp::bridge::HeldInfo> {
        self.flush_held_parts(cx);
        self.proxy
            .held
            .iter()
            .map(|held| crate::mcp::bridge::HeldInfo {
                id: held.id,
                direction: super::proxy_view::direction_label(held.direction),
                host: held.row.destination.to_string(),
                message: held.editor.read(cx).text().to_string(),
            })
            .collect()
    }
    pub(super) async fn agent_resolve_held(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        id: u64,
        action: crate::mcp::bridge::HeldAction,
    ) -> Result<String, String> {
        this.update(cx, |this, cx| {
            let Some(index) = this.proxy.held.iter().position(|held| held.id == id) else {
                return Err(format!("No held message with id {id}"));
            };
            // An edit can point the request somewhere else, which is a send like any other.
            let is_request = this.proxy.held[index].direction == crate::proxy::Direction::Request;
            if is_request
                && let crate::mcp::bridge::HeldAction::Forward(Some(edited)) = &action
            {
                let rails = &this.settings.mcp.guardrails;
                if rails.send == crate::guard::Stance::Deny {
                    return Err("capability_off: Sending requests is turned off for agents in this workspace, so a held request cannot be forwarded with edits.".into());
                }
                let target = crate::format::split_message(edited)
                    .0
                    .split_whitespace()
                    .nth(1)
                    .filter(|target| target.starts_with("http://") || target.starts_with("https://"))
                    .and_then(|target| http_client::Url::parse(target).ok())
                    .and_then(|url| url.host_str().map(str::to_string))
                    .or_else(|| {
                        crate::format::header_value(edited, "host").map(|host| host.trim().to_string())
                    });
                if let Some(host) = target
                    && rails.enforce_scope
                    && !this.settings.scope.hosts.is_empty()
                    && !crate::scope::in_scope(&this.settings.scope.hosts, &host)
                {
                    return Err(format!("scope_denied: `{host}` is outside the target scope, so the edited request was not forwarded."));
                }
            }
            let mut held = this.proxy.held.remove(index);
            if this.proxy.held_selected == Some(id) {
                this.proxy.held_selected = this.proxy.held.first().map(|h| h.id);
            }
            let (decision, label) = match action {
                crate::mcp::bridge::HeldAction::Drop => {
                    (crate::proxy::Decision::Drop, "dropped".to_string())
                }
                crate::mcp::bridge::HeldAction::Forward(None) => {
                    let text = held.editor.read(cx).text().to_string();
                    (
                        crate::proxy::Decision::Forward(text),
                        "forwarded".to_string(),
                    )
                }
                crate::mcp::bridge::HeldAction::Forward(Some(edited)) => (
                    crate::proxy::Decision::Forward(edited),
                    "forwarded with edits".to_string(),
                ),
            };
            let sent = held.answer(decision);
            cx.notify();
            if sent {
                Ok(format!("Message {id} {label}"))
            } else {
                Err("That connection had already gone".to_string())
            }
        })
        .map_err(|_| "Recon is closing".to_string())?
    }
    pub(super) fn agent_set_intercept(
        &mut self,
        enabled: bool,
        requests: bool,
        responses: bool,
        hosts: Option<Vec<String>>,
        cx: &mut Context<Self>,
    ) -> Result<crate::proxy::server::Rules, String> {
        let mut settings = self.settings.clone();
        settings.proxy.intercept.enabled = enabled;
        settings.proxy.intercept.requests = requests;
        settings.proxy.intercept.responses = responses;
        if let Some(hosts) = hosts {
            settings.proxy.intercept.hosts = crate::settings::clean_hosts(&hosts);
        }
        self.persist_agent_project_settings(&settings, cx)?;
        self.settings = settings;
        self.apply_intercept(cx);
        self.refresh_menus(cx);
        self.schedule_save(cx);
        Ok(self.intercept_rules())
    }
    pub(super) async fn agent_websocket<T>(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        url: String,
        messages: Vec<(crate::websocket::Opcode, Vec<u8>)>,
        client: String,
        reply: &mut tokio::sync::oneshot::Sender<T>,
    ) -> Result<crate::websocket_client::Transcript, String> {
        let http_url = crate::websocket_client::http_url(&url);
        let host = super::split_url(&http_url).0;
        let gate = this
            .update(cx, |this, cx| {
                this.agent_gate(
                    crate::guard::Capability::SendRequest,
                    "websocket_send",
                    &client,
                    vec![host],
                    1,
                    cx,
                )
            })
            .map_err(|_| "Recon is closing".to_string())?;
        if let Some(error) = Self::await_gate(this, cx, gate, reply).await {
            return Err(error);
        }
        let (epoch, verify_tls, proxy) = this
            .read_with(cx, |this, _| {
                (
                    this.project_epoch,
                    this.settings.sending.verify_tls,
                    this.upstream_proxy(),
                )
            })
            .map_err(|_| "Recon is closing".to_string())?;
        let replay = crate::websocket_client::Replay {
            url,
            headers: Vec::new(),
            messages,
            listen: std::time::Duration::from_secs(3),
            verify_tls,
            proxy,
        };
        let result = crate::net::background()
            .spawn(crate::websocket_client::replay(replay))
            .await
            .map_err(|error| format!("the WebSocket task stopped: {error}"))?;
        if !this
            .read_with(cx, |this, _| this.project_epoch == epoch)
            .unwrap_or(false)
        {
            return Err("Project changed while the WebSocket was running; its result belongs to the previous project".into());
        }
        result
    }
    pub(super) fn agent_status(&self) -> crate::mcp::bridge::StatusInfo {
        let (listening, proxy) = self.proxy_status();
        crate::mcp::bridge::StatusInfo {
            project: self.current_project.name(),
            project_id: self.current_project.id().map(str::to_string),
            scope: self.settings.scope.hosts.clone(),
            proxy_listening: listening,
            proxy: proxy.to_string(),
            history: self.log.len(),
            findings: self
                .findings
                .store
                .findings
                .iter()
                .filter(|finding| {
                    finding
                        .project
                        .as_ref()
                        .is_some_and(|owner| Some(owner.id.as_str()) == self.current_project.id())
                })
                .count(),
            canaries: self.canaries.len(),
            pending_approvals: self.pending_approvals(),
        }
    }
    pub(super) fn agent_list_projects(
        &self,
    ) -> Result<Vec<crate::mcp::bridge::ProjectSummary>, String> {
        let index = crate::project::load_index_checked()
            .map_err(|error| format!("Could not read project index: {error}"))?;
        let current = self.current_project.id();
        Ok(index
            .projects
            .into_iter()
            .map(|meta| crate::mcp::bridge::ProjectSummary {
                current: current == Some(meta.id.as_str()),
                id: meta.id,
                name: meta.name,
                archived: meta.archived,
            })
            .collect())
    }
    pub(super) fn set_agent_scope(
        &mut self,
        hosts: Vec<String>,
        cx: &mut Context<Self>,
    ) -> Result<Vec<String>, String> {
        let mut cleaned: Vec<String> = Vec::new();
        for host in hosts {
            let host = host.trim().to_lowercase();
            if !host.is_empty() && !cleaned.contains(&host) {
                cleaned.push(host);
            }
        }
        let mut settings = self.settings.clone();
        settings.scope.hosts = cleaned.clone();
        self.persist_agent_project_settings(&settings, cx)?;
        self.settings = settings;
        self.apply_scope(cx);
        Ok(cleaned)
    }
    fn persist_agent_project_settings(
        &mut self,
        settings: &crate::settings::Settings,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        if let Some(directory) = self.current_project.dir() {
            let saved = crate::settings::ProjectFile::load_checked(&directory)
                .and_then(|_| settings.extract_project().save(&directory));
            if let Err(error) = saved {
                let error = format!(
                    "Could not save project configuration; the change was not applied: {error}"
                );
                self.report_failure(error.clone(), cx);
                return Err(error);
            }
        }
        Ok(())
    }
    pub(super) fn validate_mcp_project(meta: &crate::project::ProjectMeta) -> Result<(), String> {
        let directory = meta.dir().ok_or("Could not locate project directory")?;
        crate::settings::ProjectFile::load_checked(&directory)
            .map_err(|error| error.to_string())?;
        if let Some(shared) = crate::shared_library::directory() {
            crate::finding::Findings::load(&shared)?;
            crate::resource::Resources::load(&shared)?;
        }
        crate::agent_context::load(&directory)?;
        crate::oob::Canaries::load_checked(&directory).map_err(|error| error.to_string())?;
        Ok(())
    }
}
