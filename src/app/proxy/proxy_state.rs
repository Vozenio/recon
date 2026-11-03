use super::*;
pub(super) struct ProxyPanel {
    pub(super) held_find: search::FindState,
    _held_find_subscription: Subscription,
    pub(super) server: Option<crate::proxy::server::Server>,
    pub(super) proxy_task: Option<Task<()>>,
    pub(super) proxy_ca: Option<std::sync::Arc<CertificateAuthority>>,
    pub(super) proxy_ca_dir: Option<std::path::PathBuf>,
    pub(super) last_export_dir: Option<std::path::PathBuf>,
    pub(super) intercept: std::sync::Arc<crate::proxy::server::Intercept>,
    pub(super) passthrough: std::sync::Arc<crate::proxy::server::Passthrough>,
    pub(super) rewrite: std::sync::Arc<crate::proxy::server::Rewrite>,
    pub(super) proxy_error: Option<SharedString>,
    pub(super) proxy_port_taken: bool,
    pub(super) proxy_body: ProxyBody,
    pub(super) held: Vec<Held>,
    pub(super) held_selected: Option<u64>,
    pub(super) listen_banner_dismissed: bool,
    pub(super) next_held_id: u64,
    pub(super) save_certificate_task: Option<Task<()>>,
    pub(super) confirm_regenerate_root: bool,
    pub(super) confirm_reset_proxy: bool,
    pub(super) sockets: crate::socket_log::Sockets,
    /// The Messages table built for one state of the log and filter; busy connections repaint far
    /// more often than they gain frames.
    pub(super) socket_frames: std::cell::RefCell<Option<super::sockets_view::FrameRows>>,
    pub(super) socket_selected: Option<u64>,
    pub(super) socket_frame_selected: Option<usize>,
    pub(super) socket_viewer: Option<Entity<Editor>>,
    pub(super) socket_search: Entity<Editor>,
    pub(super) socket_split: Entity<gpui_kit::component::ResizableState>,
    pub(super) socket_connections: bool,
    pub(super) socket_handshake: bool,
    pub(super) socket_pretty: bool,
    pub(super) socket_detail_open: bool,
    _socket_watch: Subscription,
    _socket_split_watch: Subscription,
    pub(super) next_replay_socket: u64,
    pub(super) sitemap_selected: Option<String>,
    pub(super) sitemap_endpoint_selected: Option<u64>,
    pub(super) sitemap_sort: (usize, bool),
    /// The site map derived from the log, rebuilt only when the log changes.
    pub(super) site_cache:
        std::cell::RefCell<Option<(u64, std::rc::Rc<Vec<crate::sitemap::Site>>)>>,
}
impl ProxyPanel {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let held_find = search::FindState::new(cx);
        let held_find_subscription = cx.observe(&held_find.query, |this, _, cx| {
            this.refresh_held_matches(cx)
        });
        let socket_search = cx.new(|cx| {
            Editor::single_line(cx)
                .ui_font(true)
                .placeholder("Filter by URL, content or #connection ID")
        });
        let socket_watch = cx.observe(&socket_search, |_, _, cx| cx.notify());
        let socket_split = cx.new(|_| gpui_kit::component::ResizableState::default());
        let socket_split_watch = Workspace::remember_split(
            &socket_split,
            1,
            120.0,
            |window| &mut window.socket_detail_height,
            cx,
        );
        Self {
            held_find,
            _held_find_subscription: held_find_subscription,
            server: None,
            proxy_task: None,
            proxy_ca: None,
            proxy_ca_dir: None,
            last_export_dir: None,
            intercept: crate::proxy::server::Intercept::new(),
            passthrough: crate::proxy::server::Passthrough::new(),
            rewrite: crate::proxy::server::Rewrite::new(),
            proxy_error: None,
            proxy_port_taken: false,
            proxy_body: ProxyBody::History,
            held: Vec::new(),
            held_selected: None,
            listen_banner_dismissed: false,
            next_held_id: 1,
            save_certificate_task: None,
            confirm_regenerate_root: false,
            confirm_reset_proxy: false,
            sockets: crate::socket_log::Sockets::default(),
            socket_frames: Default::default(),
            socket_selected: None,
            socket_frame_selected: None,
            socket_viewer: None,
            socket_search,
            socket_split,
            socket_connections: false,
            socket_handshake: true,
            socket_pretty: false,
            socket_detail_open: false,
            _socket_watch: socket_watch,
            _socket_split_watch: socket_split_watch,
            next_replay_socket: 1 << 40,
            sitemap_selected: None,
            site_cache: Default::default(),
            sitemap_endpoint_selected: None,
            sitemap_sort: (1, true),
        }
    }
}
impl Workspace {
    pub fn held_message(&self) -> Option<&Held> {
        self.proxy.held.get(self.selected_held_index()?)
    }
    pub fn held_count(&self) -> usize {
        self.proxy.held.len()
    }
    pub(super) fn selected_held_index(&self) -> Option<usize> {
        if self.proxy.held.is_empty() {
            return None;
        }
        Some(
            self.proxy
                .held_selected
                .and_then(|id| self.proxy.held.iter().position(|entry| entry.id == id))
                .unwrap_or(0),
        )
    }
    pub(super) fn intercept_on_screen(&self) -> bool {
        self.tool == PROXY && self.proxy.proxy_body == ProxyBody::Intercept
    }
    pub fn select_held(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.proxy.held.iter().any(|entry| entry.id == id) {
            return;
        }
        if self.held_message().is_some_and(|entry| entry.id == id) {
            self.proxy.held_selected = Some(id);
            return;
        }
        self.clear_held_matches(cx);
        self.proxy.held_selected = Some(id);
        self.refresh_held_matches(cx);
        self.focus_held(cx);
        cx.notify();
    }
    fn take_selected_held(&mut self, cx: &mut Context<Self>) -> Option<Held> {
        let index = self.selected_held_index()?;
        self.flush_held_part(cx);
        self.clear_held_matches(cx);
        let entry = self.proxy.held.remove(index);
        self.proxy.held_selected = self
            .proxy
            .held
            .get(index.min(self.proxy.held.len().saturating_sub(1)))
            .map(|next| next.id);
        self.proxy.held_find.key = None;
        self.refresh_held_matches(cx);
        Some(entry)
    }
    pub fn forward_held(&mut self, _: &ForwardHeld, _: &mut Window, cx: &mut Context<Self>) {
        let Some(mut entry) = self.take_selected_held(cx) else {
            self.report_failure("Nothing is being held", cx);
            return;
        };
        let edited = entry.editor.read(cx).text().to_string();
        if !entry.answer(Decision::Forward(edited)) {
            self.report_failure("That connection had already gone", cx);
        }
        drop(entry);
        self.focus_held(cx);
        cx.notify();
    }
    pub fn drop_held(&mut self, _: &DropHeld, _: &mut Window, cx: &mut Context<Self>) {
        if self.take_selected_held(cx).is_none() {
            self.report_failure("Nothing is being held", cx);
            return;
        }
        self.focus_held(cx);
        cx.notify();
    }
    pub fn forward_all_held(&mut self, _: &ForwardAllHeld, _: &mut Window, cx: &mut Context<Self>) {
        let Some(failed) = self.forward_all_held_messages(cx) else {
            self.report_failure("Nothing is being held", cx);
            return;
        };
        if failed {
            self.report_failure("Some connections had already gone", cx);
        }
    }
    fn forward_all_held_messages(&mut self, cx: &mut Context<Self>) -> Option<bool> {
        if self.proxy.held.is_empty() {
            return None;
        }
        self.flush_held_parts(cx);
        let mut failed = false;
        for mut entry in self.proxy.held.drain(..) {
            let edited = entry.editor.read(cx).text().to_string();
            if !entry.answer(Decision::Forward(edited)) {
                failed = true;
            }
        }
        self.proxy.held_selected = None;
        self.close_held_find_state();
        self.focus_held(cx);
        cx.notify();
        Some(failed)
    }
    pub fn drop_all_held(&mut self, _: &DropAllHeld, _: &mut Window, cx: &mut Context<Self>) {
        if self.proxy.held.is_empty() {
            self.report_failure("Nothing is being held", cx);
            return;
        }
        if self.proxy.held.len() == 1 {
            self.drop_every_held(cx);
            return;
        }
        self.bulk_confirm = Some(BulkAction::DropAllHeld);
        cx.notify();
    }
    pub(super) fn drop_every_held(&mut self, cx: &mut Context<Self>) {
        self.proxy.held.clear();
        self.proxy.held_selected = None;
        self.close_held_find_state();
        self.focus_held(cx);
        cx.notify();
    }
    fn held_request(&mut self, cx: &mut Context<Self>) -> Option<String> {
        self.selected_held_index()?;
        self.flush_held_part(cx);
        let entry = self.held_message()?;
        Some(match entry.direction {
            Direction::Request => entry.editor.read(cx).text().to_string(),
            Direction::Response => entry.request.clone(),
        })
    }
    pub(super) fn held_to_repeater(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.held_request(cx) else {
            return;
        };
        self.new_tab_with(&request, cx);
        self.delivered(REPEATER, "Sent to Repeater · the message stays held", cx);
    }
    pub(super) fn held_to_intruder(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.held_request(cx) else {
            return;
        };
        self.load_into_intruder(request, "Proxy · intercept", cx);
    }
    pub(super) fn held_to_comparer(&mut self, cx: &mut Context<Self>) {
        self.flush_held_part(cx);
        let Some(entry) = self.held_message() else {
            return;
        };
        let raw = entry.editor.read(cx).text().to_string();
        self.load_into_comparer(raw, "Proxy · intercept", cx);
    }
    pub(super) fn copy_held_as_curl(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.held_request(cx) else {
            return;
        };
        self.copy_request_as_curl(&request, cx);
    }
    pub(super) fn copy_held_url(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.held_request(cx) else {
            return;
        };
        match parse_request(&request) {
            Ok(parsed) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(parsed.url));
                self.notify_user("Copied URL", cx);
            }
            Err(error) => self.report_failure(format!("Copy URL failed: {error}"), cx),
        }
    }
    pub(super) fn focus_held(&mut self, cx: &mut Context<Self>) {
        if self.tool != PROXY {
            return;
        }
        self.restore_focus = Some(match self.held_message() {
            Some(entry) => entry.surface().read(cx).focus_handle.clone(),
            None => self.focus_handle.clone(),
        });
    }
    fn held_mut(&mut self, id: u64) -> Option<&mut Held> {
        self.proxy.held.iter_mut().find(|entry| entry.id == id)
    }
    pub(super) fn sync_held_raw(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.held_mut(id) else {
            return;
        };
        if entry.view == ResponseView::Raw {
            return;
        }
        let edited = entry.part.read(cx).text().to_string();
        if edited == entry.part_shown {
            return;
        }
        let raw = entry.editor.read(cx).text().to_string();
        let next = entry.view.apply(&edited, &raw);
        entry.part_shown = edited;
        entry.raw_synced = next.clone();
        if next != raw {
            entry
                .editor
                .update(cx, |editor, cx| editor.replace_keeping_caret(next, cx));
        }
    }
    pub(super) fn sync_held_part(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.held_mut(id) else {
            return;
        };
        let raw = entry.editor.read(cx).text();
        if entry.view == ResponseView::Raw || raw == entry.raw_synced {
            return;
        }
        let shown = entry.view.render(raw);
        entry.raw_synced = raw.to_string();
        if shown != entry.part_shown || shown != entry.part.read(cx).text() {
            entry.part_shown = shown.clone();
            entry.part.update(cx, |editor, cx| {
                editor.replace_keeping_caret(shown, cx);
            });
        }
    }
    pub(super) fn flush_held_part(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.held_message().map(|entry| entry.id) {
            self.sync_held_raw(id, cx);
        }
    }
    pub(super) fn flush_held_parts(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<u64> = self.proxy.held.iter().map(|entry| entry.id).collect();
        for id in ids {
            self.sync_held_raw(id, cx);
        }
    }
    pub(super) fn set_held_view(
        &mut self,
        view: ResponseView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush_held_part(cx);
        let Some(index) = self.selected_held_index() else {
            return;
        };
        if self.proxy.held[index].view == view {
            return;
        }
        let focused = self.proxy.held[index]
            .surface()
            .read(cx)
            .focus_handle
            .is_focused(window);
        self.clear_held_matches(cx);
        let entry = &mut self.proxy.held[index];
        entry.view = view;
        if view != ResponseView::Raw {
            let raw = entry.editor.read(cx).text().to_string();
            let shown = view.render(&raw);
            entry.part_shown = shown.clone();
            entry.raw_synced = raw;
            entry
                .part
                .update(cx, |editor, cx| editor.set_text(shown, cx));
        }
        if focused {
            cx.focus_view(&self.proxy.held[index].surface(), window);
        }
        self.proxy.held_find.key = None;
        self.refresh_held_matches(cx);
        cx.notify();
    }
    pub(super) fn toggle_held_wrap(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.held_message() else {
            return;
        };
        let wrap = !entry.surface().read(cx).wrap;
        for editor in [entry.editor.clone(), entry.part.clone()] {
            editor.update(cx, |editor, cx| editor.set_wrap(wrap, cx));
        }
        cx.notify();
    }
    fn clear_held_matches(&mut self, cx: &mut Context<Self>) {
        if let Some(entry) = self.held_message() {
            for editor in [entry.editor.clone(), entry.part.clone()] {
                editor.update(cx, |editor, cx| {
                    if !editor.matches.is_empty() || editor.active_match.is_some() {
                        editor.matches.clear();
                        editor.active_match = None;
                        cx.notify();
                    }
                });
            }
        }
        self.proxy.held_find.key = None;
    }
    fn close_held_find_state(&mut self) {
        self.proxy.held_find.open = false;
        self.proxy.held_find.key = None;
        self.proxy.held_find.count = 0;
    }
    pub(super) fn open_held_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.proxy.held.is_empty() {
            return;
        }
        self.proxy.held_find.open(window, cx);
        self.proxy.held_find.key = None;
        self.refresh_held_matches(cx);
        cx.notify();
    }
    pub(super) fn close_held_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.proxy.held_find.open {
            return false;
        }
        self.clear_held_matches(cx);
        self.close_held_find_state();
        if let Some(entry) = self.held_message() {
            cx.focus_view(&entry.surface(), window);
        }
        cx.notify();
        true
    }
    pub(super) fn refresh_held_matches(&mut self, cx: &mut Context<Self>) {
        let Some(target) = self.held_message().map(Held::surface) else {
            return;
        };
        self.proxy.held_find.pane = Pane::Request;
        if self.proxy.held_find.refresh(&target, cx) {
            cx.notify();
        }
    }
    pub(super) fn step_held_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some(target) = self.held_message().map(Held::surface) else {
            return;
        };
        self.proxy.held_find.step(&target, delta, cx);
        cx.notify();
    }
    pub(super) fn toggle_held_find_option(&mut self, whole_word: bool, cx: &mut Context<Self>) {
        self.proxy.held_find.toggle_option(whole_word);
        self.refresh_held_matches(cx);
        cx.notify();
    }
    pub fn listen_banner_visible(&self) -> bool {
        self.proxy.server.is_none() && !self.proxy.listen_banner_dismissed
    }
    pub fn dismiss_listen_banner(&mut self, cx: &mut Context<Self>) {
        self.proxy.listen_banner_dismissed = true;
        cx.notify();
    }
    pub fn enable_listening(&mut self, cx: &mut Context<Self>) {
        if self.settings.proxy.enabled {
            self.apply_proxy(cx);
        } else {
            self.set_proxy_enabled(true, cx);
        }
        match (&self.proxy.server, &self.proxy.proxy_error) {
            (Some(_), _) => {
                let status = self.proxy_status().1;
                self.log_event(
                    crate::events::Level::Info,
                    format!("Proxy listening on {status}"),
                    cx,
                );
                self.notify_user(
                    rust_i18n::t!("ui.extra.proxy_running", status = (status).to_string())
                        .to_string(),
                    cx,
                )
            }
            (None, Some(error)) => {
                let error = error.clone();
                self.log_event(
                    crate::events::Level::Error,
                    rust_i18n::t!("ui.extra.proxy_start_error", error = (error).to_string())
                        .to_string(),
                    cx,
                );
                self.report_failure(
                    rust_i18n::t!("ui.extra.proxy_start_error", error = (error).to_string())
                        .to_string(),
                    cx,
                )
            }
            (None, None) => {}
        }
    }
    pub fn apply_intercept(&mut self, cx: &mut Context<Self>) {
        self.proxy
            .intercept
            .set(self.settings.proxy.intercept.rules(&self.settings.scope));
        cx.notify();
    }
    pub fn set_proxy_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.settings.proxy.enabled == enabled {
            return;
        }
        if !self.proxy.held.is_empty() {
            self.report_failure(
                "Forward or drop held messages before changing proxy settings",
                cx,
            );
            return;
        }
        self.settings.proxy.enabled = enabled;
        self.apply_proxy(cx);
        self.schedule_save(cx);
    }
    pub fn set_proxy_port(&mut self, port: u16, cx: &mut Context<Self>) {
        if self.settings.proxy.port == port {
            return;
        }
        if !self.proxy.held.is_empty() {
            self.report_failure(
                "Forward or drop held messages before changing proxy settings",
                cx,
            );
            return;
        }
        self.settings.proxy.port = port;
        self.settings.sanitize();
        self.apply_proxy(cx);
        self.schedule_save(cx);
    }
    pub fn sync_proxy_port_field(&self, cx: &mut Context<Self>) {
        let port = self.settings.proxy.port.to_string();
        self.settings_form
            .proxy_port_field
            .update(cx, |field, cx| field.set_text(port, cx));
    }
    pub fn commit_proxy_port_field(
        &mut self,
        _: &CommitProxyPort,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let typed = self
            .settings_form
            .proxy_port_field
            .read(cx)
            .text()
            .trim()
            .to_string();
        if let Ok(port) = typed.parse::<u16>()
            && port != 0
        {
            self.set_proxy_port(port, cx);
        }
        self.sync_proxy_port_field(cx);
    }
    pub fn set_intercept_enabled(&mut self, on: bool, cx: &mut Context<Self>) -> bool {
        if self.settings.proxy.intercept.enabled == on {
            return false;
        }
        self.settings.proxy.intercept.enabled = on;
        self.apply_intercept(cx);
        let failed = !on && self.forward_all_held_messages(cx).unwrap_or(false);
        self.refresh_menus(cx);
        self.schedule_save(cx);
        failed
    }
    pub fn set_intercept_requests(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.proxy.intercept.requests = on;
        self.apply_intercept(cx);
        self.refresh_menus(cx);
        self.schedule_save(cx);
    }
    pub fn set_intercept_responses(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.proxy.intercept.responses = on;
        self.apply_intercept(cx);
        self.refresh_menus(cx);
        self.schedule_save(cx);
    }
    pub fn set_intercept_in_scope_only(&mut self, on: bool, cx: &mut Context<Self>) {
        self.settings.proxy.intercept.in_scope_only = on;
        self.apply_intercept(cx);
        self.schedule_save(cx);
    }
    pub fn set_intercept_default_state(
        &mut self,
        default_state: crate::settings::InterceptDefault,
        cx: &mut Context<Self>,
    ) {
        self.settings.proxy.intercept.default_state = default_state;
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn intercept_rules(&self) -> crate::proxy::server::Rules {
        self.settings.proxy.intercept.rules(&self.settings.scope)
    }
    pub fn reset_proxy_action(&mut self, _: &ResetProxy, _: &mut Window, cx: &mut Context<Self>) {
        self.show_settings(SettingsSection::Proxy, cx);
        self.confirm_reset_proxy(cx);
    }
    pub fn confirm_reset_proxy(&mut self, cx: &mut Context<Self>) {
        if !self.proxy.held.is_empty() {
            self.report_failure(
                "Forward or drop held messages before restoring defaults",
                cx,
            );
            return;
        }
        if self.proxy_is_default() {
            return;
        }
        self.proxy.confirm_reset_proxy = true;
        cx.notify();
    }
    pub fn reset_proxy(&mut self, cx: &mut Context<Self>) {
        if !self.proxy.held.is_empty() {
            self.report_failure(
                "Forward or drop held messages before restoring defaults",
                cx,
            );
            return;
        }
        let shipped = crate::settings::Proxy::default();
        self.settings.proxy.port = shipped.port;
        self.settings.proxy.enabled = shipped.enabled;
        self.apply_proxy(cx);
        self.schedule_save(cx);
        self.sync_proxy_port_field(cx);
        self.settings_feedback(Severity::Info, "Reset to defaults", cx);
    }
    pub fn proxy_is_default(&self) -> bool {
        let shipped = crate::settings::Proxy::default();
        self.settings.proxy.enabled == shipped.enabled && self.settings.proxy.port == shipped.port
    }
    pub fn apply_rewrite(&mut self, cx: &mut Context<Self>) {
        let rules = self
            .settings
            .proxy
            .rules
            .iter()
            .filter(|rule| rule.enabled && !rule.find.is_empty())
            .map(|rule| crate::proxy::server::Rule {
                part: match rule.part {
                    crate::settings::RulePart::RequestHeader => {
                        crate::proxy::server::Part::RequestHeader
                    }
                    crate::settings::RulePart::RequestBody => {
                        crate::proxy::server::Part::RequestBody
                    }
                    crate::settings::RulePart::ResponseHeader => {
                        crate::proxy::server::Part::ResponseHeader
                    }
                    crate::settings::RulePart::ResponseBody => {
                        crate::proxy::server::Part::ResponseBody
                    }
                },
                find: rule.find.clone(),
                replace: rule.replace.clone(),
                regex: rule.regex,
                hosts: rule.hosts.clone(),
            })
            .collect();
        self.proxy.rewrite.set(rules);
        cx.notify();
    }
    pub(super) fn sync_rule_rows(&mut self, cx: &mut Context<Self>) {
        let rules = self.settings.proxy.rules.clone();
        self.settings_form.rule_rows.truncate(rules.len());
        for (index, rule) in rules.iter().enumerate() {
            match self.settings_form.rule_rows.get(index) {
                Some(row) => {
                    let find = row.find.clone();
                    let replace = row.replace.clone();
                    find.update(cx, |editor, cx| {
                        if editor.text() != rule.find {
                            editor.set_text(rule.find.clone(), cx);
                        }
                    });
                    replace.update(cx, |editor, cx| {
                        if editor.text() != rule.replace {
                            editor.set_text(rule.replace.clone(), cx);
                        }
                    });
                }
                None => {
                    let row = self.new_rule_row(&rule.find, &rule.replace, cx);
                    self.settings_form.rule_rows.push(row);
                }
            }
        }
    }
    fn new_rule_row(&self, find: &str, replace: &str, cx: &mut Context<Self>) -> RuleRow {
        let find_field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("RuleField")
                .placeholder("User-Agent: .*")
                .value(find.to_string(), cx)
        });
        let replace_field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("RuleField")
                .placeholder("User-Agent: recon-test")
                .value(replace.to_string(), cx)
        });
        let subscriptions = vec![
            cx.observe(&find_field, |this, editor, cx| {
                this.commit_rule_field(&editor, true, cx)
            }),
            cx.observe(&replace_field, |this, editor, cx| {
                this.commit_rule_field(&editor, false, cx)
            }),
        ];
        RuleRow {
            find: find_field,
            replace: replace_field,
            _subscriptions: subscriptions,
        }
    }
    fn commit_rule_field(
        &mut self,
        editor: &Entity<Editor>,
        is_find: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.settings_form.rule_rows.iter().position(|row| {
            if is_find {
                &row.find == editor
            } else {
                &row.replace == editor
            }
        }) else {
            return;
        };
        let Some(rule) = self.settings.proxy.rules.get_mut(index) else {
            return;
        };
        let text = editor.read(cx).text().to_string();
        let changed = if is_find {
            let differs = rule.find != text;
            rule.find = text;
            differs
        } else {
            let differs = rule.replace != text;
            rule.replace = text;
            differs
        };
        if !changed {
            return;
        }
        self.apply_rewrite(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn add_rule(&mut self, cx: &mut Context<Self>) {
        self.settings
            .proxy
            .rules
            .push(crate::settings::Rule::default());
        self.sync_rule_rows(cx);
        self.apply_rewrite(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn remove_rule(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.settings.proxy.rules.len() {
            return;
        }
        self.settings.proxy.rules.remove(index);
        self.sync_rule_rows(cx);
        self.apply_rewrite(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn toggle_rule(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        let Some(rule) = self.settings.proxy.rules.get_mut(index) else {
            return;
        };
        rule.enabled = on;
        self.apply_rewrite(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn cycle_rule_part(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(rule) = self.settings.proxy.rules.get_mut(index) else {
            return;
        };
        rule.part = rule.part.next();
        self.apply_rewrite(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn toggle_rule_regex(&mut self, index: usize, on: bool, cx: &mut Context<Self>) {
        let Some(rule) = self.settings.proxy.rules.get_mut(index) else {
            return;
        };
        rule.regex = on;
        self.apply_rewrite(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn intercept_is_default(&self) -> bool {
        let rules = &self.settings.proxy.intercept;
        let shipped = crate::settings::Intercept::default();
        rules.requests == shipped.requests
            && rules.responses == shipped.responses
            && rules.hosts.is_empty()
            && rules.in_scope_only == shipped.in_scope_only
            && rules.default_state == shipped.default_state
    }
    pub fn capture_is_default(&self) -> bool {
        self.settings.mcp.capture_hosts.is_empty()
            && self.settings.mcp.capture_classes.is_empty()
            && self.settings.mcp.capture_query.is_empty()
    }
    pub fn show_root_certificate_dir(&mut self, cx: &mut Context<Self>) {
        let Some(directory) = self.root_certificate_dir().filter(|path| path.exists()) else {
            self.settings_feedback(
                Severity::Failure,
                "The root has not been created yet — switch the proxy on once",
                cx,
            );
            return;
        };
        cx.reveal_path(&directory);
    }
    pub fn proxy_status(&self) -> (bool, SharedString) {
        match (&self.proxy.server, &self.proxy.proxy_error) {
            (Some(server), _) => (true, format!("http://{}", server.addr()).into()),
            (None, Some(error)) => (false, error.clone()),
            (None, None) => (false, "Not listening".into()),
        }
    }
    pub fn confirm_regenerate_root_certificate(&mut self, cx: &mut Context<Self>) {
        if self.root_certificate().is_none() {
            self.settings_feedback(
                Severity::Failure,
                "The root has not been created yet — switch the proxy on once",
                cx,
            );
            return;
        }
        if !self.proxy.held.is_empty() {
            self.report_failure(
                "Forward or drop held messages before regenerating the root",
                cx,
            );
            return;
        }
        self.proxy.confirm_regenerate_root = true;
        cx.notify();
    }
    pub fn regenerate_root_certificate(&mut self, cx: &mut Context<Self>) {
        if !self.proxy.held.is_empty() {
            self.report_failure(
                "Forward or drop held messages before regenerating the root",
                cx,
            );
            return;
        }
        let Some(directory) = self.root_certificate_dir() else {
            self.settings_feedback(Severity::Failure, "No place to keep the root", cx);
            return;
        };
        match CertificateAuthority::regenerate_in(&directory) {
            Ok(authority) => self.proxy.proxy_ca = Some(std::sync::Arc::new(authority)),
            Err(error) => {
                self.settings_feedback(
                    Severity::Failure,
                    rust_i18n::t!("ui.extra.root_generate_error", error = (error).to_string())
                        .to_string(),
                    cx,
                );
                return;
            }
        }
        if self.settings.proxy.enabled {
            self.apply_proxy(cx);
        }
        self.settings_feedback(Severity::Info, "New root — trust it again", cx);
        cx.notify();
    }
    pub fn root_certificate(&self) -> Option<RootCertificate> {
        let authority = self.proxy.proxy_ca.as_ref()?;
        let expires = authority
            .root_expires_at()
            .to_zoned(jiff::tz::TimeZone::system());
        Some(RootCertificate {
            pem: authority.root_certificate_pem().to_string(),
            fingerprint: authority.root_fingerprint().to_string().into(),
            expires: format!(
                "{}-{:02}-{:02}",
                expires.year(),
                expires.month(),
                expires.day()
            )
            .into(),
        })
    }
    pub fn root_certificate_dir(&self) -> Option<std::path::PathBuf> {
        match &self.proxy.proxy_ca_dir {
            Some(directory) => Some(directory.clone()),
            None => Some(crate::paths::state_dir()?.join("proxy")),
        }
    }
    pub fn save_root_certificate(
        &mut self,
        _: &SaveRootCertificate,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(root) = self.root_certificate() else {
            self.report_failure(
                "There is no root certificate yet — switch the proxy on once and it will be created.",
                cx,
            );
            return;
        };
        let directory = self
            .proxy
            .last_export_dir
            .clone()
            .or_else(|| crate::paths::home_dir().map(|home| home.join("Downloads")))
            .unwrap_or_else(std::env::temp_dir);
        let prompt = cx.prompt_for_new_path(
            &directory,
            Some(if cfg!(windows) {
                "recon-root.crt"
            } else {
                "recon-root.pem"
            }),
        );
        self.proxy.save_certificate_task = Some(cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = prompt.await else {
                return;
            };
            let target = path.clone();
            let written = cx
                .background_executor()
                .spawn(async move { std::fs::write(&target, root.pem) })
                .await;
            this.update(&mut *cx, |this, cx| match written {
                Ok(()) => {
                    if let Some(parent) = path.parent() {
                        this.proxy.last_export_dir = Some(parent.to_path_buf());
                    }
                    this.notify_user(
                        rust_i18n::t!(
                            "ui.extra.root_saved",
                            p0 = (path.file_name().unwrap_or_default().to_string_lossy())
                                .to_string()
                        )
                        .to_string(),
                        cx,
                    )
                }
                Err(error) => this.report_failure(format!("Save failed: {error}"), cx),
            })
            .ok();
        }));
    }
    pub fn open_proxy(&mut self, _: &OpenProxy, _: &mut Window, cx: &mut Context<Self>) {
        self.select_tool(PROXY, cx);
    }
    pub fn toggle_proxy(&mut self, _: &ToggleProxy, _: &mut Window, cx: &mut Context<Self>) {
        let enabled = !self.settings.proxy.enabled;
        self.set_proxy_enabled(enabled, cx);
        match (enabled, &self.proxy.proxy_error) {
            (true, None) => self.notify_user(
                rust_i18n::t!(
                    "ui.extra.proxy_running_value",
                    p0 = (self.proxy_status().1).to_string()
                )
                .to_string(),
                cx,
            ),
            (true, Some(error)) => {
                let error = error.clone();
                self.report_failure(
                    rust_i18n::t!("ui.extra.proxy_start_error", error = (error).to_string())
                        .to_string(),
                    cx,
                )
            }
            (false, _) => self.notify_user("Proxy off", cx),
        }
    }
    pub fn toggle_intercept(
        &mut self,
        _: &ToggleIntercept,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let on = !self.settings.proxy.intercept.enabled;
        if self.set_intercept_enabled(on, cx) {
            self.report_failure("Some connections had already gone", cx);
        } else {
            self.notify_user(if on { "Intercept on" } else { "Intercept off" }, cx);
        }
    }
}
