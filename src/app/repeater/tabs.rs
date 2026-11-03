use super::*;
pub(super) struct RepeaterPanel {
    pub(super) renaming: Option<usize>,
    pub(super) hovered_tab: Option<usize>,
    pub(super) rename_field: Entity<Editor>,
    rename_blur: Option<gpui_kit::Subscription>,
    pub(super) rename_mouse_out: bool,
    pub(super) tabs: Vec<Tab>,
    pub(super) active: usize,
    pub(super) next_id: usize,
    pub(super) closed: Vec<SavedTab>,
    pub(super) message: message_area::MessageState,
    pub(super) save_task: Option<Task<()>>,
    pub(super) save_response_task: Option<Task<()>>,
    pub(super) last_written: std::cell::RefCell<LastWritten>,
    pub(super) inspector: inspector::Inspector,
    pub(super) groups: Vec<crate::session::RequestGroup>,
    pub(super) profiles: crate::identity::Profiles,
    pub(super) workbench: workbench::Workbench,
}
impl RepeaterPanel {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let mut sample = Tab::new(SAMPLE_REQUEST, cx);
        sample.id = 1;
        Self {
            renaming: None,
            hovered_tab: None,
            rename_blur: None,
            rename_mouse_out: false,
            rename_field: cx.new(|cx| {
                Editor::single_line(cx)
                    .context("TabName")
                    .ui_font(true)
                    .placeholder("Tab name")
            }),
            tabs: vec![sample],
            active: 0,
            next_id: 2,
            closed: Vec::new(),
            message: message_area::MessageState::default(),
            save_task: None,
            save_response_task: None,
            last_written: std::cell::RefCell::new(LastWritten::default()),
            inspector: inspector::Inspector::new(cx),
            groups: Vec::new(),
            profiles: Default::default(),
            workbench: workbench::Workbench::new(cx),
        }
    }
}
impl Workspace {
    pub fn rename_tab(&mut self, _: &RenameTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        self.begin_rename(self.repeater.active, window, cx);
    }
    pub fn begin_rename(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.repeater.tabs.len() {
            return;
        }
        self.select_tab(index, window, cx);
        let label = self.tab_label(index, cx);
        self.repeater.renaming = Some(self.repeater.tabs[index].id);
        self.repeater.rename_mouse_out = false;
        let field = self.repeater.rename_field.clone();
        field.update(cx, |editor, cx| {
            editor.set_text(label.to_string(), cx);
            editor.select_all(&editor::SelectAll, window, cx);
        });
        self.repeater.rename_blur = Some(cx.subscribe_in(
            &field,
            window,
            |this, _, event: &gpui_kit::component::input::InputEvent, _, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Blur)
                    && !this.repeater.rename_mouse_out
                {
                    this.save_rename(cx);
                }
            },
        ));
        self.restore_focus = Some(field.read(cx).focus_handle.clone());
        cx.notify();
    }
    pub fn commit_rename(&mut self, _: &CommitRename, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_rename(cx) {
            self.finish_rename(window, cx);
        }
    }
    pub(super) fn save_rename(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(id) = self.repeater.renaming.take() else {
            return false;
        };
        self.repeater.rename_blur = None;
        self.repeater.rename_mouse_out = false;
        let typed = self
            .repeater
            .rename_field
            .read(cx)
            .text()
            .trim()
            .to_string();
        let Some(tab) = self.repeater.tabs.iter_mut().find(|tab| tab.id == id) else {
            return false;
        };
        tab.name = (!typed.is_empty()).then(|| typed.into());
        self.schedule_save(cx);
        cx.notify();
        true
    }
    pub fn cancel_rename(&mut self, _: &CancelRename, window: &mut Window, cx: &mut Context<Self>) {
        if self.repeater.renaming.take().is_none() {
            return;
        }
        self.repeater.rename_blur = None;
        self.repeater.rename_mouse_out = false;
        self.finish_rename(window, cx);
    }
    fn finish_rename(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.restore_focus = Some(
            self.active_tab()
                .request_surface()
                .read(cx)
                .focus_handle
                .clone(),
        );
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn is_renaming(&self, index: usize) -> bool {
        self.repeater
            .tabs
            .get(index)
            .is_some_and(|tab| self.repeater.renaming == Some(tab.id))
    }
    pub fn close_other_tabs_action(
        &mut self,
        _: &CloseOtherTabs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_other_tabs(self.repeater.active, window, cx);
    }
    pub fn set_tab_colour_action(
        &mut self,
        action: &SetTabColour,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_tab_colour(self.repeater.active, action.0, cx);
    }
    pub fn set_tab_colour(
        &mut self,
        index: usize,
        colour: Option<TabColour>,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.repeater.tabs.get_mut(index) {
            tab.colour = colour;
            self.schedule_save(cx);
            cx.notify();
        }
    }
    pub(super) fn saved_tab(&self, tab: &Tab, cx: &App) -> SavedTab {
        let raw = tab.request.read(cx).text();
        let part = tab.request_part.read(cx).text();
        let request = if tab.request_view != ResponseView::Raw && part != tab.part_shown {
            tab.request_view.apply(part, raw)
        } else {
            raw.to_string()
        };
        SavedTab {
            id: tab.id,
            target: tab.target.clone(),
            request,
            response: tab.raw_response.clone(),
            sent_request: tab
                .history
                .get(tab.cursor)
                .filter(|exchange| exchange.response == tab.raw_response)
                .map(|exchange| exchange.request.clone()),
            status: tab.status,
            meta: tab.meta.to_string(),
            notes: tab.notes.to_string(),
            view: tab.view.name().to_string(),
            request_view: tab.request_view.name().to_string(),
            follow_redirects: tab.follow_redirects,
            wrap: tab.request.read(cx).wrap,
            response_dropped: tab.response_dropped,
            name: tab
                .name
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default(),
            colour: tab
                .colour
                .map(TabColour::name)
                .unwrap_or_default()
                .to_string(),
            group: tab.group,
            identity: tab.identity.clone(),
            history: tab
                .history
                .iter()
                .map(|entry| crate::session::SavedExchange {
                    target: entry.target.clone(),
                    request: entry.request.clone(),
                    response: entry.response.clone(),
                    status: entry.status,
                    meta: entry.meta.clone(),
                    notes: entry.notes.clone(),
                    context: entry.context.clone(),
                    ..Default::default()
                })
                .collect(),
            cursor: tab.cursor,
            draft: tab.draft.clone(),
            draft_target: tab.draft_target.clone(),
            history_open: tab.history_open,
            ..SavedTab::default()
        }
    }
    pub fn close_tab_at(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.repeater.tabs.len() {
            return;
        }
        self.repeater.active = index;
        self.close_tab(&CloseTab, window, cx);
    }
    pub fn close_other_tabs(&mut self, keep: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.repeater_configuration_dirty(cx) {
            self.report_failure(
                "Save or discard session profile changes before closing requests",
                cx,
            );
            return;
        }
        if keep >= self.repeater.tabs.len() || self.repeater.tabs.len() == 1 {
            return;
        }
        self.save_rename(cx);
        for index in (0..self.repeater.tabs.len()).rev() {
            if index != keep {
                self.cancel_tab_send(index, cx);
                let gone = self.repeater.tabs.remove(index);
                self.repeater.closed.push(self.saved_tab(&gone, cx));
            }
        }
        while self.repeater.closed.len() > MAX_CLOSED {
            self.repeater.closed.remove(0);
        }
        self.repeater.active = 0;
        self.repeater.renaming = None;
        cx.focus_view(&self.active_tab().request_surface(), window);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER
            && !self.guard_tool_navigation(super::tool_draft::ToolNavigation::NewRepeaterTab, cx)
        {
            return;
        }
        if self.create_repeater_tab(cx) {
            cx.focus_view(&self.active_tab().request_surface(), window);
        }
    }
    pub(super) fn create_repeater_tab(&mut self, cx: &mut Context<Self>) -> bool {
        // Create only after navigation succeeds; cancellation cannot mutate hidden tabs.
        self.select_tool(REPEATER, cx);
        if self.tool != REPEATER {
            return false;
        }
        let request = self.new_tab_with(BLANK_REQUEST, cx);
        self.restore_focus = Some(request.read(cx).focus_handle.clone());
        true
    }
    /// A copy of the open request in a tab of its own, the Repeater's "Send to Repeater".
    pub(super) fn request_to_repeater(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.flush_request_part(cx);
        let seed = self.active_tab().request.read(cx).text().to_string();
        let active = self.repeater.active;
        let target = self.active_tab().target.clone();
        self.new_tab_with(&seed, cx);
        self.active_tab_mut().target = target;
        self.delivered(REPEATER, "Sent to Repeater", cx);
        self.repeater.active = active;
    }
    pub(super) fn new_tab_with(&mut self, seed: &str, cx: &mut Context<Self>) -> Entity<Editor> {
        self.save_rename(cx);
        let mut tab = Tab::new(seed, cx);
        tab.group = self.active_tab().group;
        tab.id = self.repeater.next_id;
        tab.follow_redirects = self.settings.new_tab.follow_redirects;
        let wrap = self.settings.new_tab.wrap;
        for editor in [
            tab.request.clone(),
            tab.request_part.clone(),
            tab.response.clone(),
        ] {
            editor.update(cx, |editor, cx| editor.set_wrap(wrap, cx));
        }
        let request = tab.request_surface();
        self.repeater.next_id += 1;
        self.repeater.tabs.push(tab);
        self.repeater.active = self.repeater.tabs.len() - 1;
        self.schedule_save(cx);
        cx.notify();
        request
    }
    pub fn reopen_tab(&mut self, _: &ReopenTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        let Some(closed) = self.repeater.closed.pop() else {
            self.report_failure("No recently closed tab", cx);
            return;
        };
        let mut tab = Tab::new(&closed.request, cx);
        tab.id = self.repeater.next_id;
        self.repeater.next_id += 1;
        tab.raw_response = closed.response.clone();
        tab.status = closed.status;
        tab.meta = closed.meta.clone().into();
        tab.notes = closed.notes.clone().into();
        tab.view = ResponseView::from_name(&closed.view);
        tab.show_request_as(ResponseView::from_name(&closed.request_view), cx);
        tab.follow_redirects = closed.follow_redirects;
        tab.target = closed.target.clone();
        tab.response_dropped = closed.response_dropped;
        for editor in [
            tab.request.clone(),
            tab.request_part.clone(),
            tab.response.clone(),
        ] {
            editor.update(cx, |editor, cx| editor.set_wrap(closed.wrap, cx));
        }
        tab.name = (!closed.name.is_empty()).then(|| closed.name.clone().into());
        tab.colour = TabColour::from_name(&closed.colour);
        if !closed.response.is_empty() {
            let text = tab.view.render(&closed.response);
            tab.response
                .update(cx, |editor, cx| editor.set_text(text, cx));
            if let Some(request) = &closed.sent_request {
                tab.history.push(Exchange {
                    target: None,
                    request: request.clone(),
                    response: closed.response.clone(),
                    status: closed.status,
                    meta: closed.meta.clone(),
                    notes: closed.notes.clone(),
                    context: None,
                });
            }
            tab.cursor = 0;
        }
        self.restore_repeater_tab_state(&mut tab, &closed, cx);
        let focus = tab.request_surface();
        self.repeater.tabs.push(tab);
        self.repeater.active = self.repeater.tabs.len() - 1;
        cx.focus_view(&focus, window);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn minimize(&mut self, _: &Minimize, window: &mut Window, _: &mut Context<Self>) {
        window.minimize_window();
    }
    pub fn zoom(&mut self, _: &Zoom, window: &mut Window, _: &mut Context<Self>) {
        window.zoom_window();
    }
    pub fn about(&mut self, _: &About, _: &mut Window, cx: &mut Context<Self>) {
        self.open_about(cx);
    }
    pub(super) fn open_about(&mut self, cx: &mut Context<Self>) {
        if let Some(error) = crate::updater::previous_failure() {
            self.update = super::update::UpdateState::Failed(error);
        }
        let app = cx.entity();
        cx.defer(move |cx| {
            let existing = app.read(cx).about_window;
            if let Some(handle) = existing
                && handle
                    .update(cx, |_, window, _| window.activate_window())
                    .is_ok()
            {
                return;
            }
            let display_id = app
                .read(cx)
                .main_window
                .update(cx, |_, window, cx| {
                    window.display(cx).map(|display| display.id())
                })
                .ok()
                .flatten();
            let bounds = gpui_kit::Bounds::centered(
                display_id,
                gpui_kit::size(gpui_kit::px(480.0), gpui_kit::px(380.0)),
                cx,
            );
            let opened = gpui_kit::open_window(
                gpui_kit::WindowOptions {
                    window_bounds: Some(gpui_kit::WindowBounds::Windowed(bounds)),
                    display_id,
                    window_min_size: Some(gpui_kit::size(gpui_kit::px(480.0), gpui_kit::px(380.0))),
                    titlebar: Some(gpui_kit::TitlebarOptions {
                        title: Some("About Recon".into()),
                        appears_transparent: !cfg!(windows),
                        traffic_light_position: Some(gpui_kit::point(
                            gpui_kit::px(12.0),
                            gpui_kit::px(8.0),
                        )),
                    }),
                    is_resizable: false,
                    is_minimizable: false,
                    ..Default::default()
                },
                cx,
                {
                    let app = app.clone();
                    move |window, cx: &mut gpui_kit::App| {
                        cx.new(|cx| super::about_window::AboutWindow::new(app, window, cx))
                    }
                },
            );
            app.update(cx, |this, cx| match opened {
                Ok((handle, _view)) => this.about_window = Some(handle),
                Err(error) => this.report_failure(
                    rust_i18n::t!("ui.feedback.about_open_error", error = (error).to_string())
                        .to_string(),
                    cx,
                ),
            });
        });
    }
    pub fn send_feedback(&mut self, _: &SendFeedback, _: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        let os_version = std::process::Command::new("sw_vers")
            .arg("-productVersion")
            .output()
            .ok()
            .and_then(|out| String::from_utf8(out.stdout).ok())
            .map(|text| text.trim().to_string())
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| "unknown".into());
        #[cfg(not(target_os = "macos"))]
        let os_version = std::env::consts::OS.to_string();
        let url = feedback_issue_url(
            env!("CARGO_PKG_VERSION"),
            &if cfg!(target_os = "macos") {
                format!("macOS {os_version}")
            } else {
                os_version
            },
        );
        cx.open_url(&url);
        self.notify_user("Opening a feedback issue in your browser", cx);
    }
    pub fn release_notes(&mut self, _: &ReleaseNotes, _: &mut Window, cx: &mut Context<Self>) {
        cx.open_url("https://github.com/Vozenio/recon/releases");
    }
    pub fn close_settings(&mut self, _: &CloseSettings, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(handle) = self.settings_window.take() {
            self.finish_settings(cx);
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, window, _| window.remove_window())
                    .ok();
            });
        }
        if self.tool == Tool::Settings {
            let previous = self.settings_previous_tool.unwrap_or(DASHBOARD);
            self.select_tool(previous, cx);
        }
    }
    pub fn select_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        if tool == Tool::Settings {
            self.show_settings(self.settings_section, cx);
            return;
        }
        // Re-selecting the current tool must not take focus from its open decision.
        if self.mcp.tools_ui.confirmation.is_some() {
            return;
        }
        if tool != self.tool
            && !self.guard_tool_navigation(super::tool_draft::ToolNavigation::Tool(tool), cx)
        {
            return;
        }
        if tool != self.tool {
            // The clear confirmation belongs to the page that asked for it.
            self.confirm_clear = false;
        }
        if self.tool == MCP && tool != MCP && !self.save_context_note(cx) {
            return;
        }
        if self.tool == FINDINGS
            && tool != FINDINGS
            && !self.save_document(super::document_view::DocumentKind::Finding, cx)
        {
            return;
        }
        if self.tool == Tool::Resources && tool != Tool::Resources {
            if !self.save_document(super::document_view::DocumentKind::Resource, cx) {
                return;
            }
            self.conceal_resource_secrets(cx);
        }
        if tool == Tool::Settings && self.tool != Tool::Settings {
            self.settings_previous_tool = Some(self.tool);
        } else if tool != Tool::Settings {
            self.settings_previous_tool = None;
        }
        self.tool = tool;
        self.schedule_save(cx);
        if self.tool == PROJECTS {
            self.refresh_projects();
            self.refresh_project_stats(cx);
        }
        self.close_context_menu(cx);
        self.restore_focus = Some(match self.tool {
            REPEATER => self
                .active_tab()
                .request_surface()
                .read(cx)
                .focus_handle
                .clone(),
            FINDINGS | PROJECTS | Tool::Resources => self.startup_focus(cx),
            INTRUDER => self.intruder_focus(cx),
            PROXY => match self.held_message() {
                Some(entry) => entry.surface().read(cx).focus_handle.clone(),
                None => self.focus_handle.clone(),
            },
            _ => self.focus_handle.clone(),
        });
        cx.notify();
    }
    pub fn open_settings(&mut self, _: &OpenSettings, _: &mut Window, cx: &mut Context<Self>) {
        self.show_settings(self.settings_section, cx);
    }
    pub fn show_settings(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        if self.mcp.tools_ui.confirmation.is_some() {
            return;
        }
        if self.settings_section != section || self.settings_window.is_none() {
            self.choose_settings_section(section, cx);
        }
        self.show_settings_window(cx);
    }
    pub fn choose_settings_section(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.settings_section = section;
        match section {
            SettingsSection::Appearance => self.sync_size_field(SizeField::Text, cx),
            SettingsSection::Editor => {
                self.sync_font_field(cx);
                self.sync_size_field(SizeField::Message, cx);
            }
            SettingsSection::Network => {
                self.sync_timeout_field(cx);
                self.sync_upstream_proxy_field(cx);
            }
            SettingsSection::Proxy => self.sync_proxy_port_field(cx),
            SettingsSection::Logger => self.sync_capture_query_field(cx),
            _ => {}
        }
        if self.settings_notice.take().is_some() {
            self.settings_notice_task = None;
        }
        cx.notify();
    }
    pub(super) fn settings_section_label(&self) -> &'static str {
        SettingsSection::ALL
            .into_iter()
            .find(|(candidate, _, _)| *candidate == self.settings_section)
            .map(|(_, label, _)| label)
            .unwrap_or("Settings")
    }
    pub fn section_is_default(&self, section: SettingsSection, _cx: &App) -> bool {
        match section {
            SettingsSection::Appearance => {
                self.settings.appearance.language == crate::i18n::Language::default()
                    && self.settings.appearance.scheme == Appearance::System
                    && !self.settings.appearance.translucent
                    && (self.settings.appearance.text_size - 13.0).abs() < 0.01
            }
            SettingsSection::Editor => {
                self.settings.editor.font.trim().is_empty()
                    && (self.settings.editor.font_size - 12.0).abs() < 0.01
                    && !self.settings.new_tab.follow_redirects
                    && !self.settings.new_tab.wrap
            }
            SettingsSection::Network => self.network_is_default(),
            SettingsSection::Proxy => self.proxy_is_default(),
            SettingsSection::Intercept => self.intercept_is_default(),
            SettingsSection::Logger => self.capture_is_default(),
        }
    }
    pub fn sync_font_field(&self, cx: &mut Context<Self>) {
        let stored = self.settings.editor.font.clone();
        let field = self.settings_form.font_field.clone();
        field.update(cx, |field, cx| {
            if field.text() != stored {
                field.set_text(stored, cx);
            }
        });
    }
    pub(super) fn apply_font_field(&mut self, cx: &mut Context<Self>) {
        let typed = self
            .settings_form
            .font_field
            .read(cx)
            .text()
            .trim()
            .to_string();
        if typed == self.settings_form.font_typed {
            return;
        }
        self.settings_form.font_typed = typed.clone();
        self.settings_form.font_pick = 0;
        let stored = match cx.global::<crate::theme::FontCatalog>().lookup(&typed) {
            (Some(found), _) => found,
            (None, _) => typed.into(),
        };
        self.set_mono_font(stored, cx);
    }
    pub fn font_suggestions(&self, cx: &App) -> Vec<SharedString> {
        cx.global::<crate::theme::FontCatalog>().suggest(
            self.settings_form.font_field.read(cx).text(),
            FONT_SUGGESTIONS,
        )
    }
    pub fn next_font_suggestion(
        &mut self,
        _: &NextFontSuggestion,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.font_suggestions(cx).len();
        if count > 0 {
            self.settings_form.font_pick = (self.settings_form.font_pick + 1) % count;
            cx.notify();
        }
    }
    pub fn previous_font_suggestion(
        &mut self,
        _: &PreviousFontSuggestion,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.font_suggestions(cx).len();
        if count > 0 {
            self.settings_form.font_pick = (self.settings_form.font_pick + count - 1) % count;
            cx.notify();
        }
    }
    pub fn accept_font_suggestion(
        &mut self,
        _: &AcceptFontSuggestion,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let suggestions = self.font_suggestions(cx);
        match suggestions.get(
            self.settings_form
                .font_pick
                .min(suggestions.len().saturating_sub(1)),
        ) {
            Some(name) => self.choose_font_suggestion(name.clone(), cx),
            None => cx.propagate(),
        }
    }
    pub fn choose_font_suggestion(&mut self, name: SharedString, cx: &mut Context<Self>) {
        let field = self.settings_form.font_field.clone();
        field.update(cx, |field, cx| field.set_text(name.to_string(), cx));
        self.apply_font_field(cx);
    }
    pub fn apply_typography(&self, cx: &mut App) {
        let mono = cx
            .global::<crate::theme::FontCatalog>()
            .resolve(&self.settings.editor.font, cx);
        cx.set_global(Typography::new(
            mono,
            self.settings.editor.font_size,
            self.settings.appearance.text_size,
            cx,
        ));
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        crate::theme::apply_to_components(&theme, &typography, cx);
        cx.refresh_windows();
    }
    pub(super) fn set_mono_font(&mut self, family: SharedString, cx: &mut Context<Self>) {
        if self.settings.editor.font == family.as_ref() {
            return;
        }
        let catalog = cx.global::<crate::theme::FontCatalog>();
        let before = catalog.resolve(&self.settings.editor.font, cx);
        let after = catalog.resolve(&family, cx);
        self.settings.editor.font = family.to_string();
        if before != after {
            self.apply_typography(cx);
            self.invalidate_wrap(cx);
        }
        self.schedule_save(cx);
        cx.notify();
    }
    pub(super) fn set_mono_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        if self.settings.editor.font_size == size {
            return;
        }
        self.settings.editor.font_size = size;
        self.apply_typography(cx);
        self.invalidate_wrap(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub(super) fn set_ui_font_size(&mut self, size: f32, cx: &mut Context<Self>) {
        if self.settings.appearance.text_size == size {
            return;
        }
        self.settings.appearance.text_size = size;
        self.apply_typography(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub(super) fn size_field(&self, which: SizeField) -> &Entity<Editor> {
        match which {
            SizeField::Text => &self.settings_form.text_size_field,
            SizeField::Message => &self.settings_form.message_size_field,
        }
    }
    pub(super) fn size_value(&self, which: SizeField) -> f32 {
        match which {
            SizeField::Text => self.settings.appearance.text_size,
            SizeField::Message => self.settings.editor.font_size,
        }
    }
    pub(super) fn set_size(&mut self, which: SizeField, size: f32, cx: &mut Context<Self>) {
        let range = which.range();
        let size = size.round().clamp(*range.start(), *range.end());
        match which {
            SizeField::Text => self.set_ui_font_size(size, cx),
            SizeField::Message => self.set_mono_font_size(size, cx),
        }
        self.sync_size_field(which, cx);
    }
    pub fn sync_size_field(&self, which: SizeField, cx: &mut Context<Self>) {
        let shown = format!("{:.0}", self.size_value(which));
        self.size_field(which).update(cx, |field, cx| {
            if field.text() != shown {
                field.set_text(shown, cx);
            }
        });
    }
    pub(super) fn commit_size_field(&mut self, which: SizeField, cx: &mut Context<Self>) {
        match parse_size(self.size_field(which).read(cx).text()) {
            Some(size) => self.set_size(which, size, cx),
            None => self.sync_size_field(which, cx),
        }
    }
    pub(super) fn step_size(&mut self, which: SizeField, delta: f32, cx: &mut Context<Self>) {
        let typed = parse_size(self.size_field(which).read(cx).text());
        let from = typed.unwrap_or_else(|| self.size_value(which)).round();
        self.set_size(which, from + delta, cx);
    }
    fn focused_size_field(&self, window: &Window, cx: &App) -> Option<SizeField> {
        [SizeField::Text, SizeField::Message]
            .into_iter()
            .find(|which| {
                self.size_field(*which)
                    .read(cx)
                    .focus_handle
                    .is_focused(window)
            })
    }
    pub fn commit_size(&mut self, _: &CommitSize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(which) = self.focused_size_field(window, cx) {
            self.commit_size_field(which, cx);
        }
    }
    pub fn increase_size(&mut self, _: &IncreaseSize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(which) = self.focused_size_field(window, cx) {
            self.step_size(which, 1.0, cx);
        }
    }
    pub fn decrease_size(&mut self, _: &DecreaseSize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(which) = self.focused_size_field(window, cx) {
            self.step_size(which, -1.0, cx);
        }
    }
    fn invalidate_wrap(&self, cx: &mut Context<Self>) {
        for tab in &self.repeater.tabs {
            for editor in [
                tab.request.clone(),
                tab.request_part.clone(),
                tab.response.clone(),
            ] {
                editor.update(cx, |editor, cx| {
                    if editor.wrap {
                        editor.set_wrap(true, cx);
                    }
                });
            }
        }
    }
    pub fn toggle_translucent(
        &mut self,
        _: &ToggleTranslucent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let wanted = !self.settings.appearance.translucent;
        self.set_translucent(wanted, window, cx);
    }
    pub(super) fn set_translucent(
        &mut self,
        translucent: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.settings.appearance.translucent == translucent {
            return;
        }
        self.settings.appearance.translucent = translucent;
        let background = window_background(&self.settings);
        if window.window_handle() == self.main_window {
            window.set_background_appearance(background);
            crate::platform::set_liquid_glass(window, translucent);
        } else {
            let main = self.main_window;
            cx.defer(move |cx| {
                main.update(cx, |_, window, _| {
                    window.set_background_appearance(background);
                    crate::platform::set_liquid_glass(window, translucent);
                })
                .ok();
            });
        }
        self.refresh_menus(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn window_background(&self) -> gpui_kit::WindowBackgroundAppearance {
        window_background(&self.settings)
    }
    pub(super) fn set_appearance(&mut self, appearance: Appearance, cx: &mut Context<Self>) {
        if self.settings.appearance.scheme == appearance {
            return;
        }
        self.settings.appearance.scheme = appearance;
        self.apply_appearance(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn note_system_appearance(&mut self, appearance: gpui_kit::WindowAppearance, cx: &mut App) {
        self.system_appearance = appearance;
        self.apply_appearance(cx);
    }
    pub fn apply_appearance(&self, cx: &mut App) {
        let mut theme = match self.settings.appearance.scheme {
            Appearance::Light => Theme::light(),
            Appearance::Dark => Theme::dark(),
            Appearance::System => Theme::for_appearance(self.system_appearance),
        };
        if let Some(accent) = crate::platform::system_accent() {
            theme = theme.with_accent(accent);
        }
        cx.set_global(theme);
        let typography = cx.global::<Typography>().clone();
        crate::theme::apply_to_components(&theme, &typography, cx);
        cx.refresh_windows();
    }
    pub fn toggle_default_redirects(
        &mut self,
        _: &ToggleDefaultRedirects,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.new_tab.follow_redirects = !self.settings.new_tab.follow_redirects;
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn toggle_default_wrap(
        &mut self,
        _: &ToggleDefaultWrap,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.new_tab.wrap = !self.settings.new_tab.wrap;
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool == Tool::Settings {
            self.close_settings(&CloseSettings, window, cx);
            return;
        }
        if self.tool != REPEATER {
            // Off the Repeater there is no tab to close: ⌘W closes the window, as it does on
            // the last tab.
            if self.prepare_to_close(cx) {
                window.remove_window();
                cx.quit();
            }
            return;
        }
        self.save_rename(cx);
        if self.repeater_configuration_dirty(cx) {
            self.report_failure(
                "Save or discard session profile changes before closing requests",
                cx,
            );
            return;
        }
        if self.repeater.tabs.len() == 1 {
            if !self.prepare_to_close(cx) {
                return;
            }
            window.remove_window();
            cx.quit();
            return;
        }
        self.cancel_tab_send(self.repeater.active, cx);
        let gone = self.repeater.tabs.remove(self.repeater.active);
        self.repeater.closed.push(self.saved_tab(&gone, cx));
        self.repeater.renaming = None;
        if self.repeater.closed.len() > MAX_CLOSED {
            self.repeater.closed.remove(0);
        }
        self.repeater.active = self.repeater.active.min(self.repeater.tabs.len() - 1);
        self.sync_request_inspector(cx);
        cx.focus_view(&self.active_tab().request_surface(), window);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn select_tab_action(
        &mut self,
        action: &SelectTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tool != REPEATER {
            return;
        }
        let target = if action.0 == usize::MAX {
            self.repeater.tabs.len() - 1
        } else if action.0 < self.repeater.tabs.len() {
            action.0
        } else {
            return;
        };
        self.select_tab(target, window, cx);
    }
    pub fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        self.select_tab(
            (self.repeater.active + 1) % self.repeater.tabs.len(),
            window,
            cx,
        );
    }
    pub fn previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        let last = self.repeater.tabs.len() - 1;
        let target = if self.repeater.active == 0 {
            last
        } else {
            self.repeater.active - 1
        };
        self.select_tab(target, window, cx);
    }
    pub(super) fn select_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.save_rename(cx);
        // Leaving a tab that was shown without passing through here must not bring its mark back.
        if let Some(tab) = self.repeater.tabs.get_mut(self.repeater.active) {
            tab.finished_unseen = false;
        }
        self.repeater.active = index.min(self.repeater.tabs.len() - 1);
        self.repeater.tabs[self.repeater.active].finished_unseen = false;
        self.sync_request_inspector(cx);
        cx.focus_view(&self.active_tab().request_surface(), window);
        self.refresh_menus(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.sidebar_is_compact(window) {
            self.compact_sidebar_open = !self.compact_sidebar_open;
            cx.notify();
            return;
        }
        self.settings.window.sidebar = !self.settings.window.sidebar;
        self.refresh_menus(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn toggle_request_wrap(
        &mut self,
        _: &ToggleRequestWrap,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(host) = self.visible_message_host() {
            self.toggle_host_wrap(host, Pane::Request, cx);
            return;
        }
        if self.intercept_on_screen() {
            self.toggle_held_wrap(cx);
            return;
        }
        let wrap = !self.active_tab().request.read(cx).wrap;
        for editor in self.active_tab().request_editors() {
            editor.update(cx, |editor, cx| editor.set_wrap(wrap, cx));
        }
        self.refresh_menus(cx);
        cx.notify();
    }
    pub fn toggle_response_wrap(
        &mut self,
        _: &ToggleResponseWrap,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(host) = self.visible_message_host() {
            self.toggle_host_wrap(host, Pane::Response, cx);
            return;
        }
        let response = self.active_tab().response.clone();
        response.update(cx, |editor, cx| editor.set_wrap(!editor.wrap, cx));
        self.refresh_menus(cx);
        cx.notify();
    }
    pub fn toggle_layout(&mut self, _: &ToggleLayout, _: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(self.settings.window.layout.next(), cx);
    }
    pub fn layout_side_by_side(
        &mut self,
        _: &LayoutSideBySide,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.set_layout(Layout::Columns, cx);
    }
    pub fn layout_stacked(&mut self, _: &LayoutStacked, _: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(Layout::Rows, cx);
    }
    pub fn layout_tabs(&mut self, _: &LayoutTabs, _: &mut Window, cx: &mut Context<Self>) {
        self.set_layout(Layout::Tabs, cx);
    }
    pub(super) fn set_layout(&mut self, layout: Layout, cx: &mut Context<Self>) {
        if self.settings.window.layout == layout {
            return;
        }
        self.settings.window.layout = layout;
        self.refresh_menus(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub(super) fn hold_wrap_while_dragging(&mut self, cx: &mut Context<Self>) {
        self.set_wrap_hold(true, cx);
        self.resize_settle = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(120))
                .await;
            this.update(&mut *cx, |this, cx| {
                this.resize_settle = None;
                this.set_wrap_hold(false, cx);
            })
            .ok();
        }));
    }
    fn set_wrap_hold(&mut self, hold: bool, cx: &mut Context<Self>) {
        let tab = self.active_tab();
        for editor in [
            tab.request.clone(),
            tab.request_part.clone(),
            tab.response.clone(),
        ] {
            editor.update(cx, |editor, cx| {
                if editor.hold_wrap != hold {
                    editor.hold_wrap = hold;
                    cx.notify();
                }
            });
        }
    }
    /// Forgets both dragged sizes so the dividers go back to the middle and follow the window.
    pub fn reset_split(
        &mut self,
        _: &ResetSplit,
        stacked_split: &Entity<gpui_kit::component::ResizableState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.window.request_size = None;
        self.settings.window.request_height = None;
        self.columns_hold.reset();
        self.rows_hold.reset();
        let (width, height) = self.repeater_room(window);
        let (even_width, even_height) = self.repeater_even(window);
        self.columns_hold
            .follow(&self.resize_state, even_width, width, window, cx);
        self.rows_hold
            .follow(stacked_split, even_height, height, window, cx);
        self.schedule_save(cx);
        cx.notify();
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SizeField {
    Text,
    Message,
}
impl SizeField {
    pub fn range(self) -> std::ops::RangeInclusive<f32> {
        match self {
            SizeField::Text => crate::settings::TEXT_SIZES,
            SizeField::Message => crate::settings::MESSAGE_SIZES,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            SizeField::Text => "ui-size",
            SizeField::Message => "mono-size",
        }
    }
}
pub(super) fn parse_size(typed: &str) -> Option<f32> {
    let typed = typed.trim();
    let number = typed.strip_suffix("pt").unwrap_or(typed).trim();
    number.parse::<f32>().ok().filter(|size| size.is_finite())
}
pub(super) fn feedback_issue_url(version: &str, macos: &str) -> String {
    let body = format!(
        "<!-- Describe the bug or idea. What did you expect, and what happened? -->\n\n\n\
         ---\nRecon {version} · {macos}",
    );
    format!(
        "https://github.com/Vozenio/recon/issues/new?body={}",
        crate::inspect::url_encode(&body),
    )
}
