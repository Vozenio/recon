use super::*;

impl Workspace {
    pub fn add_host(&mut self, _: &AddHost, window: &mut Window, cx: &mut Context<Self>) {
        for which in [
            HostList::Capture,
            HostList::Intercept,
            HostList::Passthrough,
            HostList::Scope,
        ] {
            if self
                .host_field(which)
                .read(cx)
                .focus_handle
                .is_focused(window)
            {
                self.add_hosts(which, cx);
                break;
            }
        }
    }
    pub(super) fn add_hosts(&mut self, which: HostList, cx: &mut Context<Self>) {
        let field = self.host_field(which);
        let hosts = crate::settings::parse_host_input(field.read(cx).text());
        if hosts.is_empty() {
            return;
        }
        field.update(cx, |editor, cx| editor.set_text("", cx));
        let list = self.host_list_mut(which);
        for host in hosts {
            if !list.iter().any(|saved| saved.eq_ignore_ascii_case(&host)) {
                list.push(host);
            }
        }
        self.after_host_change(which, cx);
    }
    pub fn remove_host(&mut self, which: HostList, index: usize, cx: &mut Context<Self>) {
        let list = self.host_list_mut(which);
        if index < list.len() {
            list.remove(index);
        }
        self.after_host_change(which, cx);
    }
    pub(super) fn host_field(&self, which: HostList) -> Entity<Editor> {
        match which {
            HostList::Capture => self.settings_form.capture_host_field.clone(),
            HostList::Intercept => self.settings_form.intercept_host_field.clone(),
            HostList::Passthrough => self.settings_form.passthrough_host_field.clone(),
            HostList::Scope => self.settings_form.scope_host_field.clone(),
        }
    }
    fn host_list_mut(&mut self, which: HostList) -> &mut Vec<String> {
        match which {
            HostList::Capture => &mut self.settings.mcp.capture_hosts,
            HostList::Intercept => &mut self.settings.proxy.intercept.hosts,
            HostList::Passthrough => &mut self.settings.proxy.passthrough,
            HostList::Scope => &mut self.settings.scope.hosts,
        }
    }
    fn after_host_change(&mut self, which: HostList, cx: &mut Context<Self>) {
        match which {
            HostList::Capture => self.apply_capture(cx),
            HostList::Intercept => {
                self.apply_intercept(cx);
                self.schedule_save(cx);
            }
            HostList::Passthrough => {
                self.apply_passthrough(cx);
                self.schedule_save(cx);
            }
            HostList::Scope => self.apply_scope(cx),
        }
    }
    pub fn apply_scope(&mut self, cx: &mut Context<Self>) {
        self.apply_capture(cx);
        self.apply_intercept(cx);
        for which in Which::ALL {
            self.refresh_history(which, cx);
        }
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn toggle_capture_class(&mut self, class: u8, cx: &mut Context<Self>) {
        let classes = &mut self.settings.mcp.capture_classes;
        if classes.is_empty() {
            *classes = (1u8..=5).filter(|other| *other != class).collect();
        } else if let Some(at) = classes.iter().position(|other| *other == class) {
            classes.remove(at);
        } else {
            classes.push(class);
            classes.sort_unstable();
        }
        if classes.len() == 5 {
            classes.clear();
        }
        self.apply_capture(cx);
    }
    pub fn apply_capture(&mut self, cx: &mut Context<Self>) {
        let previous = self.log.capture.query.clone();
        let query = match crate::query::Query::parse(&self.settings.mcp.capture_query) {
            Ok(query) => {
                self.settings_form.capture_query_error = None;
                query
            }
            Err(error) => {
                self.settings_form.capture_query_error = Some(error);
                previous
            }
        };
        self.log.capture = crate::logger::Capture {
            hosts: self.settings.mcp.capture_hosts.clone(),
            classes: self.settings.mcp.capture_classes.clone(),
            query,
            scope: self.settings.scope.hosts.clone(),
        };
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn apply_capture_query(&mut self, cx: &mut Context<Self>) {
        let text = self
            .settings_form
            .capture_query_field
            .read(cx)
            .text()
            .trim()
            .to_string();
        if text == self.settings.mcp.capture_query {
            return;
        }
        self.settings.mcp.capture_query = text;
        self.apply_capture(cx);
    }
    pub fn sync_capture_query_field(&self, cx: &mut Context<Self>) {
        let stored = self.settings.mcp.capture_query.clone();
        let field = self.settings_form.capture_query_field.clone();
        field.update(cx, |field, cx| {
            if field.text() != stored {
                field.set_text(stored, cx);
            }
        });
    }
    pub(super) fn send_timeout(&self) -> std::time::Duration {
        std::time::Duration::from_secs(self.settings.sending.timeout_secs as u64)
    }
    pub(super) fn upstream_proxy(&self) -> Option<crate::wire::Proxy> {
        crate::wire::Proxy::parse(&self.settings.sending.upstream_proxy)
    }
    pub(super) fn sync_proxy_upstream(&self) {
        if let Some(server) = &self.proxy.server {
            server
                .upstream()
                .set(self.settings.sending.verify_tls, self.upstream_proxy());
        }
    }
    pub fn set_verify_tls(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.sending.verify_tls == on {
            return;
        }
        self.settings.sending.verify_tls = on;
        self.sync_proxy_upstream();
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn set_update_content_length(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.sending.update_content_length == on {
            return;
        }
        self.settings.sending.update_content_length = on;
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn set_timeout_secs(&mut self, secs: u32, cx: &mut Context<Self>) {
        let secs = secs.clamp(
            *crate::settings::TIMEOUT_SECS.start(),
            *crate::settings::TIMEOUT_SECS.end(),
        );
        if self.settings.sending.timeout_secs != secs {
            self.settings.sending.timeout_secs = secs;
            self.schedule_save(cx);
        }
        self.sync_timeout_field(cx);
        cx.notify();
    }
    pub fn step_timeout(&mut self, delta: i32, cx: &mut Context<Self>) {
        let from = parse_timeout(self.settings_form.timeout_field.read(cx).text())
            .unwrap_or(self.settings.sending.timeout_secs);
        let next = (from as i32 + delta).max(0) as u32;
        self.set_timeout_secs(next, cx);
    }
    pub fn sync_timeout_field(&self, cx: &mut Context<Self>) {
        let shown = self.settings.sending.timeout_secs.to_string();
        self.settings_form.timeout_field.update(cx, |field, cx| {
            if field.text() != shown {
                field.set_text(shown, cx);
            }
        });
    }
    pub(super) fn commit_timeout_field(&mut self, cx: &mut Context<Self>) {
        match parse_timeout(self.settings_form.timeout_field.read(cx).text()) {
            Some(secs) => self.set_timeout_secs(secs, cx),
            None => self.sync_timeout_field(cx),
        }
    }
    pub fn commit_timeout(&mut self, _: &CommitTimeout, _: &mut Window, cx: &mut Context<Self>) {
        self.commit_timeout_field(cx);
    }
    pub fn increase_timeout(
        &mut self,
        _: &IncreaseTimeout,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_timeout(1, cx);
    }
    pub fn decrease_timeout(
        &mut self,
        _: &DecreaseTimeout,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_timeout(-1, cx);
    }
    pub fn sync_upstream_proxy_field(&self, cx: &mut Context<Self>) {
        let stored = self.settings.sending.upstream_proxy.clone();
        self.settings_form
            .upstream_proxy_field
            .update(cx, |field, cx| {
                if field.text() != stored {
                    field.set_text(stored, cx);
                }
            });
    }
    pub(super) fn commit_upstream_proxy_field(&mut self, cx: &mut Context<Self>) {
        let typed = self
            .settings_form
            .upstream_proxy_field
            .read(cx)
            .text()
            .trim()
            .to_string();
        // A value that does not parse would be saved yet traffic would silently go direct.
        let unusable = !typed.is_empty()
            && (typed.to_ascii_lowercase().starts_with("socks")
                || crate::wire::Proxy::parse(&typed).is_none());
        if unusable {
            self.report_failure(
                "The upstream proxy must be an HTTP proxy such as host:port or http://host:port",
                cx,
            );
            self.sync_upstream_proxy_field(cx);
            return;
        }
        if typed != self.settings.sending.upstream_proxy {
            self.settings.sending.upstream_proxy = typed;
            self.sync_proxy_upstream();
            self.schedule_save(cx);
        }
        self.sync_upstream_proxy_field(cx);
        cx.notify();
    }
    pub fn commit_upstream_proxy(
        &mut self,
        _: &CommitUpstreamProxy,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_upstream_proxy_field(cx);
    }
    pub fn set_allow_lan(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.proxy.allow_lan == on {
            return;
        }
        if !self.proxy.held.is_empty() {
            self.report_failure(
                "Forward or drop held messages before changing proxy settings",
                cx,
            );
            return;
        }
        self.settings.proxy.allow_lan = on;
        self.apply_proxy(cx);
        self.schedule_save(cx);
    }
    pub fn apply_passthrough(&mut self, cx: &mut Context<Self>) {
        self.proxy
            .passthrough
            .set(self.settings.proxy.passthrough.clone());
        cx.notify();
    }
    pub fn network_is_default(&self) -> bool {
        self.settings.sending == crate::settings::Sending::default()
            && !self.settings.proxy.allow_lan
            && self.settings.proxy.passthrough.is_empty()
    }
}
fn parse_timeout(text: &str) -> Option<u32> {
    let text = text.trim();
    let digits = text.strip_suffix('s').unwrap_or(text).trim();
    digits.parse::<u32>().ok().filter(|secs| *secs > 0)
}
