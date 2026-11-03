use super::*;

impl Workspace {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let fallback = cx.global::<crate::theme::FontCatalog>().resolve("", cx);
        let font_field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("FontField")
                .ui_font(true)
                .placeholder(fallback)
        });
        let font_subscription = cx.observe(&font_field, |this, _, cx| this.apply_font_field(cx));
        let histories = Which::ALL.map(|which| logger_view::History::new(which, window, cx));
        let resize_state = cx.new(|_| gpui_kit::component::ResizableState::default());
        let sidebar_split = cx.new(|_| gpui_kit::component::ResizableState::default());
        let sidebar_split_subscription = cx.subscribe(
            &sidebar_split,
            |this: &mut Self, state, _: &gpui_kit::component::ResizablePanelEvent, cx| {
                if let Some(width) = state.read(cx).sizes().first().copied() {
                    this.settings.window.sidebar_width = Some(f32::from(width));
                    this.schedule_save(cx);
                    cx.notify();
                }
            },
        );
        let sidebar_split_observation = cx.observe(&sidebar_split, |_, _, cx| cx.notify());
        let resize_watch = cx.subscribe(
            &resize_state,
            |this: &mut Self, state, _: &gpui_kit::component::ResizablePanelEvent, cx| {
                let Some(first) = state.read(cx).sizes().first().copied() else {
                    return;
                };
                let size = f32::from(first);
                match this.settings.window.request_size {
                    Some(stored) if (size - stored).abs() < 0.5 => return,
                    // Our own centring moved the divider; that is not the user's choice.
                    None if this.columns_hold.is_echo(size) => return,
                    _ => {}
                }
                this.settings.window.request_size = Some(size);
                this.hold_wrap_while_dragging(cx);
                this.schedule_save(cx);
                cx.notify();
            },
        );
        let capture_query_field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("HostField")
                .placeholder("resp.code gte 500")
        });
        let capture_subscription = cx.observe(&capture_query_field, |this, _, cx| {
            this.apply_capture_query(cx)
        });
        let size_field = |size: f32, which: SizeField, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut field = Editor::single_line(cx).ui_font(true);
                field.context = "SizeField";
                field.number_range =
                    Some((*which.range().start() as f64, *which.range().end() as f64));
                field.set_text(format!("{size:.0}"), cx);
                field
            })
        };
        let defaults = Settings::default();
        let text_size_field = size_field(defaults.appearance.text_size, SizeField::Text, cx);
        let message_size_field = size_field(defaults.editor.font_size, SizeField::Message, cx);
        let mcp_port_field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("McpPortField")
                .ui_font(true)
                .value(crate::settings::Mcp::default().port.to_string(), cx)
        });
        let mcp_port_blur = cx.subscribe_in(
            &mcp_port_field,
            window,
            |this, _, event: &gpui_kit::component::input::InputEvent, window, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Blur) {
                    this.commit_mcp_port_field(&CommitMcpPort, window, cx);
                }
            },
        );
        let host_field = |cx: &mut Context<Self>| {
            cx.new(|cx| {
                Editor::single_line(cx)
                    .context("HostField")
                    .placeholder("api.example.com, *.example.org")
            })
        };
        let mut this = Self {
            #[cfg(windows)]
            menu_bar: gpui_kit::component::menu::AppMenuBar::new(cx),
            repeater: tabs::RepeaterPanel::new(cx),
            tool: DASHBOARD,
            main_window: window.window_handle(),
            target_scope_open: false,
            settings_previous_tool: None,
            about_window: None,
            settings_window: None,
            update: update::UpdateState::Idle,
            settings: Settings::default(),
            settings_section: SettingsSection::Editor,
            _font_subscription: font_subscription,
            log: crate::logger::Log::default(),
            histories,
            log_unwritten: std::cell::RefCell::new(Vec::new()),
            history_refresh: None,
            history_dirty: false,
            log_rewrite: std::cell::Cell::new(false),
            mcp: mcp_view::McpPanel::new(cx),
            proxy: proxy_state::ProxyPanel::new(cx),
            settings_notice: None,
            settings_notice_task: None,
            system_appearance: gpui_kit::WindowAppearance::Light,
            resize_state,
            sidebar_split,
            _sidebar_split_subscriptions: [sidebar_split_subscription, sidebar_split_observation],
            compact_sidebar_open: false,
            columns_hold: Default::default(),
            rows_hold: Default::default(),
            _resize_subscription: resize_watch,
            confirm_clear: false,
            resize_settle: None,
            context_menu: None,
            menu_subscription: None,
            palette: palette::Palette::new(cx),
            shortcuts: shortcuts::Shortcuts::new(cx),
            menu_anchors: MenuAnchors::default(),
            comparer: comparer::Comparer::new(cx),
            intruder: intruder::Intruder::new(cx),
            agent: agent::AgentGuard::default(),
            deleted_entry: None,
            bulk_confirm: None,
            target_tables: tables::TargetNavigation::new(cx),
            restored_position: None,
            save_error: Default::default(),
            project_epoch: 0,
            findings: findings_state::FindingsPanel::new(window, cx),
            documents: document_view::DocumentState::default(),
            decoder: decoder_view::Decoder::new(cx),
            canaries: crate::oob::Canaries::default(),
            events: crate::events::EventLog::default(),
            events_filter: None,
            dashboard_events_open: false,
            settings_form: settings_form::SettingsForm {
                _input_subscriptions: Vec::new(),
                font_field,
                font_typed: String::new(),
                font_pick: 0,
                capture_host_field: host_field(cx),
                intercept_host_field: host_field(cx),
                passthrough_host_field: host_field(cx),
                scope_host_field: host_field(cx),
                rule_rows: Vec::new(),
                capture_query_field,
                capture_query_error: None,
                proxy_port_field: cx.new(|cx| {
                    Editor::single_line(cx)
                        .context("ProxyPortField")
                        .ui_font(true)
                        .value(crate::proxy::DEFAULT_PORT.to_string(), cx)
                }),
                text_size_field,
                message_size_field,
                mcp_port_field,
                timeout_field: cx.new(|cx| {
                    let mut field = Editor::single_line(cx).ui_font(true);
                    field.context = "TimeoutField";
                    field.number_range = Some((
                        *crate::settings::TIMEOUT_SECS.start() as f64,
                        *crate::settings::TIMEOUT_SECS.end() as f64,
                    ));
                    field.set_text(crate::settings::DEFAULT_TIMEOUT_SECS.to_string(), cx);
                    field
                }),
                upstream_proxy_field: cx.new(|cx| {
                    Editor::single_line(cx)
                        .context("UpstreamProxyField")
                        .placeholder("http://127.0.0.1:9090")
                }),
                search_field: cx.new(|cx| {
                    Editor::single_line(cx)
                        .ui_font(true)
                        .placeholder("Search Settings")
                }),
            },
            _capture_subscription: capture_subscription,
            _mcp_port_blur: mcp_port_blur,
            pending_menu_focus: None,
            last_menu_position: None,
            history_menu_row: None,
            sidebar_pulse: None,
            pulse_seq: 0,
            restore_focus: None,
            transient: None,
            notice_serial: 0,
            transient_task: None,
            focus_handle: cx.focus_handle(),
            sidebar_focus: cx.focus_handle(),
            native_undo_label: None,
            shown_window_title: String::new(),
            top_bar: Default::default(),
            rebuild_sidebar_split: Default::default(),
            _collection_subscriptions: Vec::new(),
            current_project: crate::project::ActiveProject::default(),
            projects: projects_view::ProjectsPanel::new(cx),
            resources: resources_view::ResourcesPanel::new(window, cx),
        };
        this.subscribe_settings_inputs(window, cx);
        // Selection emphasis follows input ownership; focus itself stays in GPUI.
        for focus in [
            this.sidebar_focus.clone(),
            this.resource_list_focus(),
            this.findings.ui.list_focus.clone(),
            this.projects.focus.clone(),
            this.comparer.list_focus.clone(),
            this.intruder.list_focus.clone(),
            this.mcp.activity_focus.clone(),
            this.mcp.context_focus.clone(),
            this.mcp.tools_ui.list_focus.clone(),
            this.target_tables.hosts.focus.clone(),
            this.target_tables.endpoints.focus.clone(),
        ] {
            this._collection_subscriptions
                .push(cx.on_focus_in(&focus, window, |_, _, cx| cx.notify()));
            this._collection_subscriptions
                .push(cx.on_focus_out(&focus, window, |_, _, _, cx| cx.notify()));
        }
        this._collection_subscriptions
            .push(cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.apply_appearance(cx);
                }
                cx.notify();
            }));
        this._collection_subscriptions.push(cx.on_focus(
            &this.findings.ui.detail_focus,
            window,
            |_, _, cx| cx.notify(),
        ));
        this._collection_subscriptions.push(cx.on_blur(
            &this.findings.ui.detail_focus,
            window,
            |_, _, cx| cx.notify(),
        ));
        this.reload_traffic_review(cx);
        this
    }
    pub fn set_current_project(&mut self, project: crate::project::ActiveProject) {
        self.current_project = project;
    }
    /// Restore project-owned work and refresh the shared catalogs before accepting edits.
    /// Catalog migration markers prevent project switches from importing legacy records twice.
    pub fn restore_project_files(&mut self, cx: &mut Context<Self>) {
        self.restore_findings(cx);
        self.restore_agent_context(cx);
        self.restore_resources(cx);
        self.restore_tool_draft(cx);
        self.canaries = match self.current_project.dir() {
            Some(dir) => crate::oob::Canaries::load(&dir),
            None => crate::oob::Canaries::default(),
        };
        self.restore_work_position(cx);
    }
    pub(super) fn save_project(&self) -> std::io::Result<()> {
        let Some(dir) = self.current_project.dir() else {
            return Ok(());
        };
        self.settings.extract_project().save(&dir)
    }
    pub fn restored(session: Session, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut this = Self::new(window, cx);
        this.install_session(session, cx);
        this
    }
    pub(super) fn install_session(&mut self, session: Session, cx: &mut Context<Self>) {
        self.restored_position = Some(session.position.clone());
        self.repeater.groups = session.position.repeater.groups.clone();
        self.repeater.profiles = session.position.repeater.profiles.clone();
        self.repeater.closed.clear();
        self.repeater.workbench = workbench::Workbench::new(cx);
        self.repeater.inspector = inspector::Inspector::new(cx);
        self.tool = Tool::ALL
            .into_iter()
            .find(|tool| tool.label().eq_ignore_ascii_case(session.page.trim()))
            .unwrap_or(DASHBOARD);
        self.settings_previous_tool = None;
        self.target_scope_open = false;
        self.dashboard_events_open = false;
        if session.tabs.is_empty() {
            let mut blank = Tab::new(SAMPLE_REQUEST, cx);
            blank.id = 1;
            self.repeater.tabs = vec![blank];
            self.repeater.next_id = 2;
            self.repeater.active = 0;
            self.restore_page_focus(cx);
            cx.notify();
            return;
        }
        let mut tabs = Vec::with_capacity(session.tabs.len());
        for (index, saved) in session.tabs.iter().enumerate() {
            let mut tab = Tab::new(&saved.request, cx);
            let taken = |id: usize| tabs.iter().any(|other: &Tab| other.id == id);
            tab.id = if saved.id > 0 && !taken(saved.id) {
                saved.id
            } else {
                (index + 1..).find(|id| !taken(*id)).unwrap_or(index + 1)
            };
            tab.raw_response = saved.response.clone();
            tab.response_dropped = saved.response_dropped;
            tab.status = saved.status;
            tab.meta = saved.meta.clone().into();
            tab.notes = saved.notes.clone().into();
            tab.view = ResponseView::from_name(&saved.view);
            tab.show_request_as(ResponseView::from_name(&saved.request_view), cx);
            tab.follow_redirects = saved.follow_redirects;
            tab.target = saved.target.clone();
            tab.name = (!saved.name.is_empty()).then(|| saved.name.clone().into());
            tab.colour = TabColour::from_name(&saved.colour);
            for editor in [
                tab.request.clone(),
                tab.request_part.clone(),
                tab.response.clone(),
            ] {
                editor.update(cx, |editor, cx| editor.set_wrap(saved.wrap, cx));
            }
            if !saved.response.is_empty() {
                let text = tab.view.render(&saved.response);
                tab.response
                    .update(cx, |editor, cx| editor.set_text(text, cx));
                if let Some(request) = &saved.sent_request {
                    tab.history.push(Exchange {
                        target: None,
                        request: request.clone(),
                        response: saved.response.clone(),
                        status: saved.status,
                        meta: saved.meta.clone(),
                        notes: saved.notes.clone(),
                        context: None,
                    });
                }
                tab.cursor = 0;
            }
            self.restore_repeater_tab_state(&mut tab, saved, cx);
            tabs.push(tab);
        }
        self.repeater.next_id = tabs.iter().map(|tab| tab.id).max().unwrap_or(0) + 1;
        self.repeater.active = session.active.min(tabs.len() - 1);
        self.repeater.tabs = tabs;
        self.sync_request_inspector(cx);
        self.restore_page_focus(cx);
        cx.notify();
    }
    pub(super) fn restore_page_focus(&mut self, cx: &mut Context<Self>) {
        if self.tool == PROJECTS {
            self.refresh_projects();
            self.refresh_project_stats(cx);
        }
        self.restore_focus = Some(self.startup_focus(cx));
    }
    pub fn startup_focus(&self, cx: &App) -> FocusHandle {
        if self.tool == REPEATER {
            self.active_tab()
                .request_surface()
                .read(cx)
                .focus_handle
                .clone()
        } else if self.tool == Tool::Projects {
            self.projects.focus.clone()
        } else if self.tool == Tool::Resources {
            if self.resources_detail_visible() {
                self.focus_handle.clone()
            } else {
                self.resource_list_focus()
            }
        } else if self.tool == FINDINGS {
            if self.findings.ui.detail_open {
                self.findings.ui.detail_focus.clone()
            } else {
                self.findings.ui.list_focus.clone()
            }
        } else if self.tool == Tool::Target
            && self.log.entries().any(|entry| !entry.host.is_empty())
        {
            if self.proxy.sitemap_endpoint_selected.is_some() {
                self.target_tables.endpoints.focus.clone()
            } else {
                self.target_tables.hosts.focus.clone()
            }
        } else if self.tool == MCP
            && self.mcp.page == McpPage::Context
            && self
                .mcp
                .selected_context
                .is_some_and(|id| self.mcp.context.iter().any(|packet| packet.id == id))
        {
            if self.mcp.context_detail_open {
                self.mcp.detail_left.read(cx).focus_handle.clone()
            } else {
                self.mcp.context_focus.clone()
            }
        } else {
            self.focus_handle.clone()
        }
    }
    pub fn adopt(&mut self, settings: Settings, cx: &mut Context<Self>) {
        // The saved colour scheme is the user's choice: System follows macOS, Light and Dark stay.
        self.settings = settings;
        self.apply_appearance(cx);
        self.settings.appearance.language.apply();
        self.refresh_menus(cx);
        cx.refresh_windows();
        self.sync_agent_limits(cx);
        self.sync_font_field(cx);
        self.sync_size_field(SizeField::Text, cx);
        self.sync_size_field(SizeField::Message, cx);
        self.sync_capture_query_field(cx);
        self.sync_timeout_field(cx);
        self.sync_upstream_proxy_field(cx);
        self.sync_mcp_port_field(cx);
        self.sync_rule_rows(cx);
        self.sync_column_order(cx);
        self.apply_capture(cx);
        self.apply_proxy(cx);
    }
    pub fn session(&self, cx: &App) -> Session {
        let mut session = Session {
            version: Session::default().version,
            tabs: self
                .repeater
                .tabs
                .iter()
                .map(|tab| self.saved_tab(tab, cx))
                .collect(),
            active: self.repeater.active,
            page: self
                .settings_previous_tool
                .unwrap_or(self.tool)
                .label()
                .to_ascii_lowercase(),
            position: self.work_position(cx),
        };
        session.position.repeater = self.repeater_position();
        session.sanitize();
        session
    }
    pub fn save_now(&self, cx: &App) -> Result<(), String> {
        let mut errors = Vec::new();
        let mut record = |result: Result<(), String>| match result {
            Ok(()) => true,
            Err(error) => {
                errors.push(error);
                false
            }
        };
        record(self.persist_tool_draft(cx));
        record(self.persist_resource_draft(cx));
        record(self.retry_findings_save());
        if let Some(directory) = self.current_project.dir() {
            record(
                self.canaries
                    .save(&directory)
                    .map_err(|error| format!("Could not save canaries: {error}")),
            );
        }
        if self.context_note_changed(cx)
            && let Some(dir) = self.current_project.dir()
        {
            record(crate::agent_context::save(
                &dir,
                &self.context_with_pending_note(cx),
            ));
        }
        let settings = self.settings.to_toml();
        let session = self.session(cx).to_json();
        let mut written = self.repeater.last_written.borrow_mut();
        if written.settings != Some(digest(&settings)) {
            let global = record(crate::settings::save(&self.settings).map_err(|error| {
                rust_i18n::t!("ui.extra.settings_save_error", error = (error).to_string())
                    .to_string()
            }));
            let project = record(self.save_project().map_err(|error| {
                rust_i18n::t!(
                    "ui.extra.project_settings_save_error",
                    error = (error).to_string()
                )
                .to_string()
            }));
            if global && project {
                written.settings = Some(digest(&settings));
            }
        }
        if written.session != Some(digest(&session)) {
            let saved = match self.current_project.dir() {
                Some(dir) => crate::session::save_in(&dir, &self.session(cx)),
                None => crate::session::save(&self.session(cx)),
            };
            if record(saved.map_err(|error| {
                rust_i18n::t!("ui.extra.tabs_save_error", error = (error).to_string()).to_string()
            })) {
                written.session = Some(digest(&session));
            }
        }
        drop(written);
        record(self.flush_log().map_err(|error| {
            rust_i18n::t!("ui.extra.history_save_error", error = (error).to_string()).to_string()
        }));
        if errors.is_empty() {
            self.save_error.borrow_mut().take();
            Ok(())
        } else {
            let error = errors.join("\n");
            *self.save_error.borrow_mut() = Some(error.clone().into());
            Err(error)
        }
    }
    pub(super) fn flush_log(&self) -> std::io::Result<()> {
        let mut pending = self.log_unwritten.borrow_mut();
        let rewrite = self.log_rewrite.get();
        if pending.is_empty() && !rewrite {
            return Ok(());
        }
        let Some(path) = self.active_log_path() else {
            return Err(std::io::Error::other(
                "Could not locate the history directory",
            ));
        };
        if rewrite {
            let cleared = self.log.cleared();
            self.log.compact(&path, &pending)?;
            if cleared {
                crate::logger::store::remove_archives(&path);
            }
            // Compaction already writes every retained entry, including pending ones.
            pending.clear();
            self.log_rewrite.set(false);
            return Ok(());
        }
        let mut written = 0;
        let mut failure = None;
        pending.retain(|entry| {
            if failure.is_some() {
                return true;
            }
            if let Err(error) = crate::logger::Log::append(&path, entry) {
                failure = Some(error);
                return true;
            }
            written += 1;
            false
        });
        if written > 0 {
            crate::logger::store::note_appended(&path, written, Default::default());
        }
        match failure {
            Some(error) => Err(error),
            None => Ok(()),
        }
    }
    pub(super) fn save_with_feedback(&mut self, cx: &mut Context<Self>) -> bool {
        let failed_before = self.save_error.borrow().is_some();
        match self.save_now(cx) {
            Ok(()) => {
                if failed_before {
                    cx.notify();
                }
                true
            }
            Err(error) => {
                self.report_save_failure(error, cx);
                false
            }
        }
    }
    pub(super) fn report_save_failure(&mut self, error: String, cx: &mut Context<Self>) {
        *self.save_error.borrow_mut() = Some(error.clone().into());
        let message =
            rust_i18n::t!("ui.extra.workspace_save_error", error = (error).to_string()).to_string();
        self.log_event(crate::events::Level::Error, error, cx);
        self.settings_feedback(Severity::Failure, message.clone(), cx);
        self.report_failure(message, cx);
    }
    pub fn prepare_to_close(&mut self, cx: &mut Context<Self>) -> bool {
        if self.repeater_configuration_dirty(cx) {
            self.report_failure(
                "Save or discard session profile changes before leaving this project",
                cx,
            );
            return false;
        }
        self.cancel_project_sends(cx);
        self.flush_and_save(cx)
    }
    pub(super) fn cancel_project_sends(&mut self, cx: &mut Context<Self>) {
        self.stop_attack(cx);
        for index in 0..self.repeater.tabs.len() {
            self.cancel_tab_send(index, cx);
        }
    }
    pub fn sync_menus(&self, cx: &mut App) {
        #[cfg(windows)]
        {
            let menus = crate::app_menus(self.menu_state(cx))
                .into_iter()
                .map(gpui_kit::Menu::owned)
                .collect();
            gpui_kit::base::GlobalState::global_mut(cx).set_app_menus(menus);
            self.menu_bar.update(cx, |bar, cx| bar.reload(cx));
        }
        #[cfg(not(windows))]
        cx.set_menus(crate::app_menus(self.menu_state(cx)));
    }
    pub fn menu_state(&self, cx: &App) -> crate::MenuState {
        let tab = self.active_tab();
        crate::MenuState {
            undo_label: self.native_undo_label,
            sidebar_open: self.settings.window.sidebar,
            layout: self.settings.window.layout,
            translucent: self.settings.appearance.translucent,
            request_wrapped: tab.request.read(cx).wrap,
            response_wrapped: tab.response.read(cx).wrap,
            follow_redirects: tab.follow_redirects,
            find_case: tab.find.case_sensitive,
            find_word: tab.find.whole_word,
            proxy_on: self.settings.proxy.enabled,
            intercept_enabled: self.settings.proxy.intercept.enabled,
        }
    }
    pub(super) fn refresh_menus(&self, cx: &mut Context<Self>) {
        self.sync_menus(cx);
    }
    pub(super) fn notify_user(&mut self, message: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.post_notice(Severity::Info, message, cx);
    }
    pub(super) fn report_failure(
        &mut self,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.post_notice(Severity::Failure, message, cx);
    }
    pub fn report_restore_failure(&mut self, message: String, cx: &mut Context<Self>) {
        self.log_event(crate::events::Level::Error, message.clone(), cx);
        self.report_failure(message, cx);
    }
    pub(super) fn post_notice(
        &mut self,
        severity: Severity,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.notice_serial += 1;
        self.transient = Some(Notice {
            severity,
            message: message.into(),
            tool: self.tool,
            tab: self.active_tab().id,
            open: None,
            destination: None,
            project_epoch: self.project_epoch,
            undo: None,
            reveal: None,
        });
        self.transient_task = match severity {
            Severity::Info => Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TRANSIENT_LIFETIME).await;
                this.update(&mut *cx, |this, cx| {
                    this.transient = None;
                    cx.notify();
                })
                .ok();
            })),
            Severity::Failure => None,
        };
        cx.notify();
    }
    pub(super) fn settings_feedback(
        &mut self,
        severity: Severity,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.settings_notice = Some((severity, message.into()));
        self.settings_notice_task = match severity {
            Severity::Info => Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(TRANSIENT_LIFETIME).await;
                this.update(&mut *cx, |this, cx| {
                    this.settings_notice = None;
                    cx.notify();
                })
                .ok();
            })),
            Severity::Failure => None,
        };
        cx.notify();
    }
    pub(super) fn settings_notice(&self) -> Option<&(Severity, SharedString)> {
        self.settings_notice.as_ref()
    }
    pub(super) fn visible_notice(&self) -> Option<&Notice> {
        self.transient.as_ref().filter(|notice| {
            notice.project_epoch == self.project_epoch
                && (notice.open.is_some()
                    || notice.undo.is_some()
                    || notice.reveal.is_some()
                    || (notice.tool == self.tool
                        && (self.tool != REPEATER || notice.tab == self.active_tab().id)))
        })
    }
    /// Report that something landed in another tool. Sending never switches tools: the
    /// destination's sidebar entry pulses and a notice, visible from every tool, offers Open.
    pub(super) fn delivered(
        &mut self,
        destination: Tool,
        message: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        self.pulse_tool(destination, cx);
        self.post_notice(Severity::Info, message, cx);
        let object = match destination {
            REPEATER => Some(DeliveryTarget::Repeater(self.active_tab().id)),
            COMPARER => self
                .comparer
                .items
                .last()
                .map(|item| DeliveryTarget::Comparer(item.id)),
            _ => None,
        };
        if let Some(notice) = self.transient.as_mut() {
            notice.open = Some(destination);
            notice.destination = object;
        }
    }
    pub(super) fn open_delivery(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(notice) = self.visible_notice().cloned() else {
            return;
        };
        if notice.project_epoch != self.project_epoch {
            return;
        }
        let Some(tool) = notice.open else { return };
        self.select_tool(tool, cx);
        if self.tool != tool {
            return;
        }
        match notice.destination {
            Some(DeliveryTarget::Repeater(id)) => {
                if let Some(index) = self.repeater.tabs.iter().position(|tab| tab.id == id) {
                    self.select_tab(index, window, cx);
                }
            }
            Some(DeliveryTarget::Finding(id, hash)) => self.open_delivered_evidence(id, &hash, cx),
            Some(DeliveryTarget::Comparer(id)) => {
                if let Some(index) = self.comparer.items.iter().position(|item| item.id == id) {
                    if !self.comparer.selected.contains(&index) {
                        self.set_compare_slot(index, 1, cx);
                    }
                    self.ensure_comparer_panes(window, cx);
                    self.comparer.cursor = Some(index);
                    self.comparer.scroll_to(index);
                    self.restore_focus = self.comparer.items[index]
                        .pane
                        .as_ref()
                        .map(|pane| gpui_kit::Focusable::focus_handle(pane.state().read(cx), cx));
                }
            }
            None => {}
        }
    }
    /// Report a file that was just written, with a link that shows it in its folder.
    pub(super) fn wrote_file(
        &mut self,
        message: impl Into<SharedString>,
        path: std::path::PathBuf,
        cx: &mut Context<Self>,
    ) {
        self.post_notice(Severity::Info, message, cx);
        if let Some(notice) = self.transient.as_mut() {
            notice.reveal = Some(path);
        }
    }
    /// Keep a split's dragged size in the window settings. `panel` picks which side the
    /// setting measures; sizes under `floor` (a collapsed or hidden panel) are not kept.
    pub(super) fn remember_split(
        state: &Entity<gpui_kit::component::ResizableState>,
        panel: usize,
        floor: f32,
        field: fn(&mut crate::settings::Window) -> &mut Option<f32>,
        cx: &mut Context<Self>,
    ) -> Subscription {
        cx.subscribe(
            state,
            move |this: &mut Self, state, _: &gpui_kit::component::ResizablePanelEvent, cx| {
                let Some(size) = state.read(cx).sizes().get(panel).copied().map(f32::from) else {
                    return;
                };
                let slot = field(&mut this.settings.window);
                if size < floor || slot.is_some_and(|held| (held - size).abs() < 0.5) {
                    return;
                }
                *slot = Some(size);
                this.schedule_save(cx);
                cx.notify();
            },
        )
    }
    /// The size a remembered split draws at: the live drag, else the saved size, else the default.
    pub(super) fn split_size(
        state: &Entity<gpui_kit::component::ResizableState>,
        panel: usize,
        saved: Option<f32>,
        default: f32,
        cx: &App,
    ) -> f32 {
        state
            .read(cx)
            .sizes()
            .get(panel)
            .copied()
            .map(f32::from)
            .filter(|size| *size > 0.0)
            .or(saved)
            .unwrap_or(default)
    }
    /// Report a single deletion with an Undo link. Undo notices stay a little longer than
    /// plain feedback so the link can still be reached after a glance away.
    pub(super) fn deleted(
        &mut self,
        message: impl Into<SharedString>,
        undo: Undo,
        cx: &mut Context<Self>,
    ) {
        self.post_notice(Severity::Info, message, cx);
        if let Some(notice) = self.transient.as_mut() {
            notice.undo = Some(undo);
        }
        self.transient_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TRANSIENT_LIFETIME * 2).await;
            this.update(&mut *cx, |this, cx| {
                this.transient = None;
                cx.notify();
            })
            .ok();
        }));
    }
    pub(super) fn undo_notice(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(undo) = self.transient.as_ref().and_then(|notice| notice.undo) else {
            return;
        };
        self.clear_notice(cx);
        match undo {
            Undo::LogEntry => self.restore_deleted_entry(cx),
            Undo::Finding => self.undo_finding_change(cx),
            Undo::Resource => self.undo_resource_delete(cx),
            Undo::Context => self.undo_context_delete(window, cx),
            Undo::Comparer => self.restore_compare_item(cx),
        }
    }
    pub(super) fn clear_notice(&mut self, cx: &mut Context<Self>) -> bool {
        if self.transient.take().is_none() {
            return false;
        }
        self.transient_task = None;
        cx.notify();
        true
    }
    pub(super) fn schedule_save(&mut self, cx: &mut Context<Self>) {
        if self.repeater.save_task.is_some() {
            return;
        }
        self.repeater.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_INTERVAL).await;
            this.update(&mut *cx, |this, cx| {
                this.repeater.save_task = None;
                this.save_with_feedback(cx);
            })
            .ok();
        }));
    }
    pub fn active_tab(&self) -> &Tab {
        &self.repeater.tabs[self.repeater.active]
    }
    pub(super) fn active_tab_mut(&mut self) -> &mut Tab {
        &mut self.repeater.tabs[self.repeater.active]
    }
    pub(super) fn sync_request_from_part(&mut self, part: &Entity<Editor>, cx: &mut Context<Self>) {
        let Some(tab) = self
            .repeater
            .tabs
            .iter_mut()
            .find(|tab| tab.request_part == *part)
        else {
            return;
        };
        if tab.request_view == ResponseView::Raw {
            return;
        }
        let edited = part.read(cx).text().to_string();
        if edited == tab.part_shown {
            return;
        }
        let raw = tab.request.read(cx).text().to_string();
        let next = tab.request_view.apply(&edited, &raw);
        tab.part_shown = edited;
        tab.raw_synced = next.clone();
        if next != raw {
            tab.request
                .update(cx, |editor, cx| editor.replace_keeping_caret(next, cx));
        }
    }
    pub(super) fn sync_part_from_request(
        &mut self,
        request: &Entity<Editor>,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self
            .repeater
            .tabs
            .iter_mut()
            .find(|tab| tab.request == *request)
        else {
            return;
        };
        let raw = request.read(cx).text();
        if tab.request_view == ResponseView::Raw || raw == tab.raw_synced {
            return;
        }
        let shown = tab.request_view.render(raw);
        tab.raw_synced = raw.to_string();
        if shown != tab.part_shown || shown != tab.request_part.read(cx).text() {
            tab.part_shown = shown.clone();
            tab.request_part.update(cx, |editor, cx| {
                editor.replace_keeping_caret(shown, cx);
            });
        }
    }
    pub(super) fn flush_request_part(&mut self, cx: &mut Context<Self>) {
        let part = self.active_tab().request_part.clone();
        self.sync_request_from_part(&part, cx);
    }
    pub(super) fn set_request_view(
        &mut self,
        view: ResponseView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.flush_request_part(cx);
        let tab = self.active_tab();
        if tab.request_view == view {
            return;
        }
        let focused = tab
            .request_surface()
            .read(cx)
            .focus_handle
            .is_focused(window);
        let find_here = tab.find.open && tab.find.pane == Pane::Request;
        if find_here {
            tab.request_surface().update(cx, |editor, cx| {
                editor.matches.clear();
                editor.active_match = None;
                cx.notify();
            });
        }
        let tab = self.active_tab_mut();
        tab.find.key = None;
        tab.show_request_as(view, cx);
        if focused {
            cx.focus_view(&self.active_tab().request_surface(), window);
        }
        self.refresh_matches(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn tab_label(&self, index: usize, cx: &App) -> SharedString {
        let Some(tab) = self.repeater.tabs.get(index) else {
            return "".into();
        };
        match &tab.name {
            Some(name) => name.clone(),
            None => derive_tab_label(tab.request.read(cx).text()).into(),
        }
    }
    /// Whether the tab's draft differs from the request behind the response it shows.
    pub(crate) fn tab_unsent(&self, index: usize, cx: &App) -> bool {
        self.repeater.tabs.get(index).is_some_and(|tab| {
            !tab.running()
                && tab.history.get(tab.cursor).is_some_and(|sent| {
                    sent.target
                        .as_ref()
                        .is_some_and(|target| *target != tab.target)
                        || sent.context.as_ref().map_or_else(
                            || sent.request != tab.request.read(cx).text(),
                            |context| {
                                context.source != tab.request.read(cx).text()
                                    || context.selection != tab.identity
                            },
                        )
                })
        })
    }
    /// The trailing mark a tab carries, if any: unsent edits outrank a finished background send.
    pub(crate) fn tab_mark(&self, index: usize, cx: &App) -> Option<TabMark> {
        let tab = self.repeater.tabs.get(index)?;
        if self.tab_unsent(index, cx) {
            Some(TabMark::Unsent)
        } else if tab.finished_unseen && index != self.repeater.active {
            Some(TabMark::Finished)
        } else {
            None
        }
    }
    pub fn tab_description(&self, index: usize, cx: &App) -> SharedString {
        let Some(tab) = self.repeater.tabs.get(index) else {
            return "".into();
        };
        let derived = derive_tab_label(tab.request.read(cx).text());
        let summary = match self.effective_target(tab, cx) {
            Some(target) if target.is_set() => format!("{derived} · {}", target.host),
            _ => derived,
        };
        let summary = match &tab.name {
            Some(name) => format!("{name} — {summary}"),
            None => summary,
        };
        match self.tab_mark(index, cx) {
            Some(mark) => format!("{summary} · {}", crate::i18n::text(mark.label())).into(),
            None => summary.into(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TabMark {
    Unsent,
    Finished,
}
impl TabMark {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Unsent => "Changed since the last send",
            Self::Finished => "Finished in the background",
        }
    }
}
