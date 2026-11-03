use super::message_host::Host;
use super::*;

impl Workspace {
    pub fn log_path() -> Option<std::path::PathBuf> {
        Some(crate::paths::state_dir()?.join(crate::project::HISTORY_FILE))
    }
    pub fn active_log_path(&self) -> Option<std::path::PathBuf> {
        match self.current_project.dir() {
            Some(dir) => Some(dir.join(crate::project::HISTORY_FILE)),
            None => Self::log_path(),
        }
    }
    pub(super) fn record_sent(
        &mut self,
        tool: crate::logger::Tool,
        client: String,
        raw: &str,
        url: &str,
        method: &str,
        cx: &mut Context<Self>,
    ) -> Option<u64> {
        let (host, target) = split_url(url);
        let id = self.log.record(crate::logger::Entry {
            at: crate::logger::now_ms(),
            tool,
            client,
            method: method.to_string(),
            host,
            target,
            request: raw.to_string(),
            ..Default::default()
        })?;
        for which in Which::ALL {
            if self
                .history(which)
                .selected
                .is_some_and(|open| self.log.get(open).is_none())
            {
                self.deselect_history_row(which, cx);
            }
        }
        self.refresh_histories_soon(cx);
        Some(id)
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn complete_log_entry(
        &mut self,
        id: u64,
        status: Option<u16>,
        response: String,
        bytes: usize,
        millis: u64,
        error: String,
        notes: String,
        cx: &mut Context<Self>,
    ) {
        let filled = self.log.complete(id, |entry| {
            entry.status = status;
            entry.response = response;
            entry.bytes = bytes;
            entry.millis = millis;
            entry.error = error;
            entry.notes = notes;
        });
        if !filled {
            return;
        }
        self.observe_canaries(id, cx);
        if let Some(entry) = self.log.get(id) {
            self.log_unwritten.borrow_mut().push(entry.persisted());
        }
        for which in Which::ALL {
            if self.history(which).selected == Some(id) {
                self.fill_history_panes(which, id, cx);
            }
        }
        self.schedule_save(cx);
        self.refresh_histories_soon(cx);
    }
    /// Refreshes every history table now, then at most every `HISTORY_REFRESH_EVERY` while
    /// traffic keeps arriving, so a busy proxy filters and sorts the log a few times a second
    /// instead of on every request.
    pub(super) fn refresh_histories_soon(&mut self, cx: &mut Context<Self>) {
        if self.history_refresh.is_some() {
            self.history_dirty = true;
            return;
        }
        for which in Which::ALL {
            self.refresh_history(which, cx);
        }
        self.history_refresh = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(super::HISTORY_REFRESH_EVERY)
                    .await;
                let more = this
                    .update(&mut *cx, |this, cx| {
                        if !std::mem::take(&mut this.history_dirty) {
                            this.history_refresh = None;
                            return false;
                        }
                        for which in Which::ALL {
                            this.refresh_history(which, cx);
                        }
                        true
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        }));
    }
    pub(super) fn history(&self, which: Which) -> &logger_view::History {
        &self.histories[which as usize]
    }
    pub(super) fn history_mut(&mut self, which: Which) -> &mut logger_view::History {
        &mut self.histories[which as usize]
    }
    pub(super) fn current_history(&self) -> Option<Which> {
        match self.tool {
            LOGGER => Some(Which::Logger),
            PROXY => Some(Which::Proxy),
            _ => None,
        }
    }
    pub(super) fn sync_column_order(&mut self, cx: &mut Context<Self>) {
        for which in Which::ALL {
            let keys = match which {
                Which::Logger => self.settings.columns.logger.clone(),
                Which::Proxy => self.settings.columns.proxy.clone(),
            };
            let table = self.history(which).table.clone();
            table.update(cx, |state, cx| {
                state.delegate_mut().apply_order(&keys);
                state.refresh(cx);
            });
        }
    }
    pub(super) fn persist_column_order(&mut self, which: Which, cx: &mut Context<Self>) {
        let keys = self.history(which).table.read(cx).delegate().order_keys();
        match which {
            Which::Logger => self.settings.columns.logger = keys,
            Which::Proxy => self.settings.columns.proxy = keys,
        }
        self.schedule_save(cx);
    }
    pub fn select_history_row(&mut self, which: Which, id: u64, cx: &mut Context<Self>) {
        if self.history(which).selected == Some(id) {
            return;
        }
        let Some(entry) = self.log.get(id) else {
            return;
        };
        if which.scope().is_some_and(|tool| entry.tool != tool) {
            return;
        }
        self.show_history_row(which, id, cx);
        let marks = std::collections::BTreeSet::from([id]);
        self.set_marks(which, marks, Some(id), cx);
    }
    /// Makes `id` the row the detail cards show, leaving the selected set to the caller.
    pub(super) fn show_history_row(&mut self, which: Which, id: u64, cx: &mut Context<Self>) {
        if self.history(which).selected == Some(id) {
            return;
        }
        let Some(entry) = self.log.get(id) else {
            return;
        };
        if which.scope().is_some_and(|tool| entry.tool != tool) {
            return;
        }
        self.history_mut(which).selected = Some(id);
        self.fill_history_panes(which, id, cx);
    }
    pub(super) fn deselect_history_row(&mut self, which: Which, cx: &mut Context<Self>) {
        let view = self.history_mut(which);
        if view.selected.take().is_none() {
            return;
        }
        self.set_marks(which, Default::default(), None, cx);
        let view = self.history_mut(which);
        for editor in [view.request.clone(), view.response.clone()] {
            editor.update(cx, |editor, cx| editor.set_text("", cx));
        }
        self.refresh_host_matches(Host::History(which), cx);
        cx.notify();
    }
    fn fill_history_panes(&mut self, which: Which, id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.log.get(id) else {
            return;
        };
        let view = self.history(which);
        let request = view.request_view.render(&entry.request);
        let response = view.response_view.render(&entry.response);
        let (request_pane, response_pane) = (view.request.clone(), view.response.clone());
        request_pane.update(cx, |editor, cx| editor.set_text(request, cx));
        response_pane.update(cx, |editor, cx| editor.set_text(response, cx));
        self.refresh_host_matches(Host::History(which), cx);
        cx.notify();
    }
    pub fn send_to_repeater(
        &mut self,
        _: &SendToRepeater,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tool == REPEATER {
            self.request_to_repeater(window, cx);
            return;
        }
        let Some(entry) = self
            .current_history()
            .and_then(|which| self.history(which).selected)
            .and_then(|id| self.log.get(id))
        else {
            return;
        };
        let request = entry.request.clone();
        let label = format!("{} {}", entry.method, entry.target);
        let _ = window;
        self.new_tab_with(&request, cx);
        self.delivered(
            REPEATER,
            rust_i18n::t!(
                "ui.feedback.request_added_named",
                label = (label).to_string()
            )
            .to_string(),
            cx,
        );
    }
    pub fn open_logger(&mut self, _: &OpenLogger, _: &mut Window, cx: &mut Context<Self>) {
        self.select_tool(LOGGER, cx);
    }
    pub fn clear_log(&mut self, cx: &mut Context<Self>) {
        self.log.clear();
        self.log_unwritten.borrow_mut().clear();
        self.confirm_clear = false;
        self.deleted_entry = None;
        for which in Which::ALL {
            self.history_mut(which).selected = None;
            let view = self.history(which);
            for editor in [view.request.clone(), view.response.clone()] {
                editor.update(cx, |editor, cx| editor.set_text("", cx));
            }
        }
        self.log_rewrite.set(true);
        self.schedule_save(cx);
        for which in Which::ALL {
            self.refresh_history(which, cx);
        }
    }
    pub fn clear_history(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(tool) = which.scope() else {
            self.clear_log(cx);
            return;
        };
        self.confirm_clear = false;
        self.log.purge_tool(tool);
        self.forget_entries(|entry| entry.tool != tool, cx);
    }
    pub(super) fn menu_row(&self, _which: Which, _cx: &App) -> Option<u64> {
        self.history_menu_row
    }
    pub(super) fn delete_menu_row(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(id) = self.menu_row(which, cx) else {
            return;
        };
        let Some(entry) = self.log.get(id).cloned() else {
            return;
        };
        self.forget_entries(|entry| entry.id != id, cx);
        self.deleted_entry = Some(entry);
        self.deleted(
            rust_i18n::t!("ui.feedback.row_deleted", id = id.to_string()).to_string(),
            Undo::LogEntry,
            cx,
        );
    }
    pub(super) fn restore_deleted_entry(&mut self, cx: &mut Context<Self>) {
        let Some(entry) = self.deleted_entry.take() else {
            return;
        };
        if !self.log.restore(entry) {
            self.report_failure("The row could not be restored", cx);
            return;
        }
        self.log_rewrite.set(true);
        self.schedule_save(cx);
        for view in Which::ALL {
            self.refresh_history(view, cx);
        }
        cx.notify();
    }
    pub(super) fn copy_menu_row_as_curl(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(request) = self
            .menu_row(which, cx)
            .and_then(|id| self.log.get(id))
            .map(|entry| entry.request.clone())
        else {
            return;
        };
        self.copy_request_as_curl(&request, cx);
    }
    pub(super) fn copy_menu_row_url(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(request) = self
            .menu_row(which, cx)
            .and_then(|id| self.log.get(id))
            .map(|entry| entry.request.clone())
        else {
            return;
        };
        match parse_request(&request) {
            Ok(parsed) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(parsed.url));
                self.notify_user("Copied URL", cx);
            }
            Err(error) => self.report_failure(
                rust_i18n::t!("ui.feedback.url_copy_error", error = (error).to_string())
                    .to_string(),
                cx,
            ),
        }
    }
    pub(super) fn toggle_in_scope_only(&mut self, which: Which, cx: &mut Context<Self>) {
        let view = self.history_mut(which);
        view.in_scope_only = !view.in_scope_only;
        self.refresh_history(which, cx);
    }
    pub(super) fn add_menu_row_to_scope(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(host) = self
            .menu_row(which, cx)
            .and_then(|id| self.log.get(id))
            .map(|entry| entry.host.clone())
        else {
            return;
        };
        self.add_host_to_scope(&host, cx);
    }
    pub(super) fn add_host_to_scope(&mut self, host: &str, cx: &mut Context<Self>) {
        let host = crate::proxy::server::host_of(host.trim())
            .trim_end_matches('.')
            .to_lowercase();
        if host.is_empty() {
            return;
        }
        if self
            .settings
            .scope
            .hosts
            .iter()
            .any(|held| held.eq_ignore_ascii_case(&host))
        {
            self.notify_user(
                rust_i18n::t!("ui.feedback.host_exists", host = (host).to_string()).to_string(),
                cx,
            );
            return;
        }
        self.settings.scope.hosts.push(host.clone());
        self.apply_scope(cx);
        self.notify_user(
            rust_i18n::t!("ui.feedback.host_added", host = (host).to_string()).to_string(),
            cx,
        );
    }
    pub(super) fn forget_entries(
        &mut self,
        mut keep: impl FnMut(&crate::logger::Entry) -> bool,
        cx: &mut Context<Self>,
    ) {
        self.log.retain(&mut keep);
        self.log_unwritten.borrow_mut().retain(keep);
        for view in Which::ALL {
            let gone = self
                .history(view)
                .selected
                .is_some_and(|id| self.log.get(id).is_none());
            if gone {
                self.history_mut(view).selected = None;
                let panes = self.history(view);
                for editor in [panes.request.clone(), panes.response.clone()] {
                    editor.update(cx, |editor, cx| editor.set_text("", cx));
                }
            }
        }
        self.log_rewrite.set(true);
        self.schedule_save(cx);
        for view in Which::ALL {
            self.refresh_history(view, cx);
        }
    }
    pub fn clear_proxy_history_action(
        &mut self,
        _: &ClearProxyHistory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let any = self
            .log
            .entries()
            .any(|entry| entry.tool == crate::logger::Tool::Proxy);
        if !any {
            return;
        }
        if self.tool != PROXY {
            self.select_tool(PROXY, cx);
            if self.tool != PROXY {
                return;
            }
        }
        self.proxy.proxy_body = ProxyBody::History;
        self.confirm_clear = true;
        cx.notify();
    }
    pub fn clear_log_action(&mut self, _: &ClearLog, window: &mut Window, cx: &mut Context<Self>) {
        if self.log.is_empty() {
            return;
        }
        if self.tool != LOGGER {
            self.select_tool(LOGGER, cx);
            if self.tool != LOGGER {
                return;
            }
        }
        self.confirm_clear_log(window, cx);
    }
    pub fn restore_log(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.active_log_path() else {
            return;
        };
        self.log = crate::logger::Log::load(&path, crate::logger::DEFAULT_LIMIT);
        crate::logger::store::maintain_in_background(path, Default::default());
        for which in Which::ALL {
            self.refresh_history(which, cx);
        }
    }
}
