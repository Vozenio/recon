use super::message_host::Host;
use super::*;
impl Workspace {
    pub(super) fn claim_menu_focus(&mut self, window: &mut Window, cx: &mut App) {
        if !self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.window == window.window_handle())
        {
            return;
        }
        if let Some(focus) = self.pending_menu_focus.take() {
            window.focus(&focus, cx);
        }
    }
    pub(super) fn pulse_tool(&mut self, tool: Tool, cx: &mut Context<Self>) {
        self.pulse_seq = self.pulse_seq.wrapping_add(1);
        let id = self.pulse_seq;
        self.sidebar_pulse = Some((tool, id));
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(900))
                .await;
            this.update(cx, |this, cx| {
                if this.sidebar_pulse.map(|(_, seq)| seq) == Some(id) {
                    this.sidebar_pulse = None;
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }
    pub(super) fn open_context_menu(
        &mut self,
        position: gpui_kit::Point<gpui_kit::Pixels>,
        target: MenuTarget,
        cx: &mut Context<Self>,
    ) {
        if self.context_menu.is_some() {
            self.take_context_menu(cx);
        }
        let editor = self.menu_editor(target);
        if let Some(editor) = &editor {
            editor.update(cx, |editor, cx| editor.retain_menu_selection(true, cx));
        }
        let focus = cx.focus_handle();
        self.context_menu = Some(ContextMenu {
            window: cx.active_window().unwrap_or(self.main_window),
            position,
            target,
            popup: None,
            focus: focus.clone(),
            return_focus: None,
            anchor: gpui_kit::Anchor::TopLeft,
            editor,
        });
        let this = cx.entity().downgrade();
        cx.defer(move |cx| {
            let owner = this
                .read_with(cx, |this, _| {
                    this.context_menu.as_ref().map(|menu| menu.window)
                })
                .ok()
                .flatten();
            let Some(owner) = owner else {
                return;
            };
            owner
                .update(cx, |_, window, cx| {
                    this.update(cx, |this, cx| {
                        if this
                            .context_menu
                            .as_ref()
                            .is_some_and(|menu| menu.focus == focus)
                        {
                            this.build_context_menu(window, cx);
                        }
                    })
                    .ok();
                })
                .ok();
        });
        cx.notify();
    }
    pub(super) fn menu_anchor(
        &self,
        target: MenuTarget,
    ) -> impl FnOnce(gpui_kit::Bounds<gpui_kit::Pixels>, &mut Window, &mut App) + 'static {
        let anchors = self.menu_anchors.clone();
        move |bounds, _, _| {
            let mut anchors = anchors.borrow_mut();
            anchors.retain(|(kept, _)| *kept != target);
            anchors.push((target, bounds));
        }
    }

    /// While a button's menu is open its tooltip would cover the menu's first items.
    pub(super) fn menu_is_open(&self, target: MenuTarget) -> bool {
        self.context_menu
            .as_ref()
            .is_some_and(|menu| menu.target == target)
    }
    pub(super) fn open_anchored_menu(
        &mut self,
        fallback: gpui_kit::Point<gpui_kit::Pixels>,
        target: MenuTarget,
        cx: &mut Context<Self>,
    ) {
        let bounds = self
            .menu_anchors
            .borrow()
            .iter()
            .find(|(kept, _)| *kept == target)
            .map(|(_, bounds)| *bounds);
        let position = bounds
            .map(|bounds| menu_anchor_point(bounds, target))
            .unwrap_or(fallback);
        self.open_context_menu(position, target, cx);
        if let Some(menu) = self.context_menu.as_mut() {
            menu.anchor = if upward_menu(target) {
                gpui_kit::Anchor::BottomLeft
            } else if right_aligned_menu(target) {
                gpui_kit::Anchor::TopRight
            } else {
                gpui_kit::Anchor::TopLeft
            };
        }
    }
    pub(super) fn take_context_menu(&mut self, cx: &mut Context<Self>) -> Option<ContextMenu> {
        let menu = self.context_menu.take()?;
        if let Some(editor) = &menu.editor {
            editor.update(cx, |editor, cx| editor.retain_menu_selection(false, cx));
        }
        self.pending_menu_focus = None;
        cx.notify();
        Some(menu)
    }
    pub(super) fn close_context_menu(&mut self, cx: &mut Context<Self>) {
        self.history_menu_row = None;
        let Some(menu) = self.context_menu.take() else {
            return;
        };
        // The pending evidence is kept: the popup's dismissal can arrive before the picked
        // entry's command runs, and the next picker replaces it anyway.
        if menu.window != self.main_window {
            if let Some(editor) = &menu.editor {
                editor.update(cx, |editor, cx| editor.retain_menu_selection(false, cx));
            }
            let focus = menu
                .editor
                .as_ref()
                .map(|editor| editor.read(cx).focus_handle.clone())
                .or(menu.return_focus);
            let owner = menu.window;
            self.pending_menu_focus = None;
            cx.defer(move |cx| {
                owner
                    .update(cx, |_, window, cx| {
                        if let Some(focus) = focus {
                            window.focus(&focus, cx);
                        }
                    })
                    .ok();
            });
            cx.notify();
            return;
        }
        if let Some(editor) = &menu.editor {
            editor.update(cx, |editor, cx| editor.retain_menu_selection(false, cx));
            self.restore_focus = Some(editor.read(cx).focus_handle.clone());
            self.pending_menu_focus = None;
            cx.notify();
            return;
        }
        self.pending_menu_focus = None;
        if matches!(
            menu.target,
            MenuTarget::ForwardBatch | MenuTarget::DropBatch | MenuTarget::Held
        ) {
            self.focus_held(cx);
            cx.notify();
            return;
        }
        self.restore_focus = match menu.target {
            MenuTarget::HistoryActions(_) => menu.return_focus,
            MenuTarget::RequestRow(RowRef::Comparer(_) | RowRef::Socket(_)) => menu.return_focus,
            MenuTarget::McpMessage(pane) => Some(
                self.host_editor(Host::Mcp, pane)
                    .read(cx)
                    .focus_handle
                    .clone(),
            ),
            MenuTarget::ToolResult => Some(self.mcp.tools_ui.result.read(cx).focus_handle.clone()),
            MenuTarget::LocalTool(_) => Some(self.mcp.tools_ui.detail_focus.clone()),
            MenuTarget::ToolFilters | MenuTarget::ToolSets => {
                Some(self.mcp.tools_ui.list_focus.clone())
            }
            MenuTarget::Resource(_)
            | MenuTarget::ResourceFilters
            | MenuTarget::ResourceTypes
            | MenuTarget::ResourceNew => Some(self.resource_list_focus()),
            MenuTarget::FindingsList
            | MenuTarget::Finding(_)
            | MenuTarget::FindingsStatuses
            | MenuTarget::FindingsProjects
            | MenuTarget::FindingsActions => Some(self.startup_focus(cx)),
            MenuTarget::AgentContext(_) => Some(self.mcp.context_focus.clone()),
            _ if self.tool == REPEATER => {
                let pane = match menu.target {
                    MenuTarget::Pane(Pane::Response) => self.active_tab().response.clone(),
                    _ => self.active_tab().request_surface(),
                };
                Some(pane.read(cx).focus_handle.clone())
            }
            _ => self.restore_focus.clone(),
        };
        cx.notify();
    }
    pub(super) fn apply_focus(&mut self, window: &mut Window, cx: &mut App) {
        if let Some(focus) = self.restore_focus.take() {
            window.focus(&focus, cx);
        }
        self.claim_menu_focus(window, cx);
    }
    pub(super) fn set_view(&mut self, view: ResponseView, cx: &mut Context<Self>) {
        let tab = self.active_tab_mut();
        if tab.view == view {
            return;
        }
        let previous = tab.view;
        tab.view = view;
        let text = view.render(&tab.raw_response);
        let response = tab.response.clone();
        response.update(cx, |editor, cx| {
            editor.set_view_text(Some(previous.name()), view.name(), text, cx)
        });
        self.refresh_matches(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    fn focus_findings_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let search = self.findings.ui.search.clone();
        search.update(cx, |editor, cx| {
            editor.select_all(&editor::SelectAll, window, cx)
        });
        window.focus(&search.read(cx).focus_handle.clone(), cx);
        cx.notify();
    }
    pub fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool == Tool::Settings {
            return;
        }
        if self.tool == Tool::Projects {
            let field = self.projects.filter.clone();
            field.update(cx, |editor, cx| {
                editor.select_all(&editor::SelectAll, window, cx)
            });
            window.focus(&field.read(cx).focus_handle.clone(), cx);
            return;
        }
        if self.tool == Tool::Resources {
            self.focus_resource_search(window, cx);
            return;
        }
        if self.tool == FINDINGS
            && (!self.findings.ui.detail_open
                || self.findings.ui.list_focus.is_focused(window)
                || self
                    .findings
                    .ui
                    .search
                    .read(cx)
                    .focus_handle
                    .is_focused(window))
        {
            self.focus_findings_search(window, cx);
            return;
        }
        if self.tool == MCP && self.mcp.page == McpPage::Activity && !self.mcp.activity_detail_open
        {
            let field = self.mcp.activity_search.clone();
            field.update(cx, |editor, cx| {
                editor.select_all(&editor::SelectAll, window, cx)
            });
            window.focus(&field.read(cx).focus_handle.clone(), cx);
            return;
        }
        if self.tool == MCP && self.mcp.page == McpPage::Context && !self.mcp.context_detail_open {
            window.focus(&self.mcp.context_focus, cx);
            return;
        }
        if self.tool == Tool::Target
            && !self.target_scope_open
            && self.target_tables.detail.selected.is_some()
        {
            let pane = self
                .focused_message_pane(Host::Target.place(), window, cx)
                .unwrap_or(self.target_tables.detail.message.side);
            self.open_host_find(Host::Target, pane, window, cx);
            return;
        }
        if self.mcp_http_on_screen() {
            let pane = self
                .focused_message_pane(Host::Mcp.place(), window, cx)
                .unwrap_or(self.mcp.message.side);
            self.open_host_find(Host::Mcp, pane, window, cx);
            return;
        }
        if self.tool == MCP && matches!(self.mcp.page, McpPage::Activity | McpPage::Context) {
            if self
                .mcp
                .detail_right
                .read(cx)
                .focus_handle
                .is_focused(window)
            {
                self.mcp.detail_tab = 1;
            } else if self
                .mcp
                .detail_left
                .read(cx)
                .focus_handle
                .is_focused(window)
            {
                self.mcp.detail_tab = 0;
            }
            self.mcp.detail_find_open = true;
            cx.focus_view(&self.mcp.detail_search, window);
            cx.notify();
            return;
        }
        if self.evidence_on_screen() {
            let host = Host::Evidence;
            let pane = self
                .focused_message_pane(host.place(), window, cx)
                .or_else(|| {
                    let find = self.host_find(host);
                    let field = find.query.read(cx).focus_handle.is_focused(window);
                    (find.open && field).then_some(find.pane)
                });
            if let Some(pane) = pane {
                self.open_host_find(host, pane, window, cx);
                return;
            }
        }
        if let Some(which) = self.history_on_screen() {
            let pane = self
                .focused_message_pane(super::message_area::Place::History(which), window, cx)
                .or_else(|| {
                    let find = &self.history(which).find;
                    let field = find.query.read(cx).focus_handle.is_focused(window);
                    (find.open && field).then_some(find.pane)
                });
            if let Some(pane) = pane {
                self.open_host_find(Host::History(which), pane, window, cx);
                return;
            }
        }
        if self.intercept_on_screen() {
            self.open_held_find(window, cx);
            return;
        }
        if self.tool == FINDINGS {
            self.focus_findings_search(window, cx);
            return;
        }
        if self.tool == PROXY {
            return;
        }
        if self.tool == LOGGER {
            let field = self.history(Which::Logger).filter.clone();
            field.update(cx, |editor, cx| {
                editor.select_all(&editor::SelectAll, window, cx)
            });
            cx.focus_view(&field, window);
            cx.notify();
            return;
        }
        let request_focused = self
            .active_tab()
            .request_surface()
            .read(cx)
            .focus_handle
            .is_focused(window);
        let wanted = if request_focused {
            Pane::Request
        } else if self.repeater.message.drawn == crate::settings::Layout::Tabs {
            self.repeater.message.side
        } else {
            Pane::Response
        };
        self.open_repeater_find(wanted, window, cx);
    }
    pub(super) fn open_repeater_find(
        &mut self,
        wanted: Pane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.retarget_find(wanted, cx);
        self.active_tab_mut().find.open(window, cx);
        self.refresh_matches(cx);
        cx.notify();
    }
    pub(super) fn retarget_find(&mut self, pane: Pane, cx: &mut Context<Self>) {
        let previous =
            self.message_editor(message_area::Place::Repeater, self.active_tab().find.pane);
        if self.active_tab_mut().find.retarget(pane, &previous, cx) {
            self.refresh_matches(cx);
        }
    }
    pub fn dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::WindowExt as _;
        if window.root::<gpui_kit::base::Root>().flatten().is_some() && window.has_active_dialog(cx)
        {
            window.close_dialog(cx);
            return;
        }
        if self.sidebar_is_compact(window) && self.compact_sidebar_open {
            self.compact_sidebar_open = false;
            cx.notify();
            return;
        }
        if self.close_resource(window, cx) {
            return;
        }
        if self.tool == PROJECTS && self.projects.confirm_delete.is_some() {
            self.cancel_delete_project(cx);
            return;
        }
        if self.close_mcp_popovers(cx) {
            return;
        }
        if self.mcp_http_on_screen() && self.close_host_find(Host::Mcp, window, cx) {
            return;
        }
        if self.tool == MCP && self.mcp.detail_find_open {
            self.mcp.detail_find_open = false;
            let editor = if self.mcp.detail_tab == 0 {
                &self.mcp.detail_left
            } else {
                &self.mcp.detail_right
            };
            cx.focus_view(editor, window);
            cx.notify();
            return;
        }
        if self.confirm_clear {
            self.confirm_clear = false;
            cx.notify();
            return;
        }
        if self.tool == FINDINGS && self.findings.ui.severity_filter_open {
            self.findings.ui.severity_filter_open = false;
            cx.notify();
            return;
        }
        if self.bulk_confirm.take().is_some() {
            cx.notify();
            return;
        }
        if self.mcp.tools_ui.confirmation.take().is_some() {
            cx.notify();
            return;
        }
        if self.context_menu.is_some() {
            self.close_context_menu(cx);
            return;
        }
        if self.tool == REPEATER && self.dismiss_repeater_auxiliary(window, cx) {
            return;
        }
        if self.tool == Tool::Target
            && !self.target_scope_open
            && self.target_tables.detail.selected.is_some()
        {
            if !self.close_host_find(Host::Target, window, cx) {
                self.target_tables.detail.clear(cx);
                window.focus(&self.target_tables.endpoints.focus, cx);
                cx.notify();
            }
            return;
        }
        if self.collapse_history_selection(window, cx) {
            return;
        }
        if let Some(which) = self.current_history()
            && self.clear_history_filter(which, window, cx)
        {
            return;
        }
        if let Some(which) = self.history_on_screen()
            && self.close_host_find(Host::History(which), window, cx)
        {
            return;
        }
        if self.evidence_on_screen() && self.close_host_find(Host::Evidence, window, cx) {
            return;
        }
        if self.intercept_on_screen() && self.close_held_find(window, cx) {
            return;
        }
        if self.tool == REPEATER && self.close_find(window, cx) {
            return;
        }
        if self.tool == FINDINGS && self.findings.ui.detail_open {
            self.close_finding_detail(window, cx);
            return;
        }
        if self.tool == MCP
            && self.mcp.page == McpPage::Tools
            && (self.mcp.tools_ui.editing || self.mcp.tools_ui.detail_open)
        {
            self.request_tool_close(cx);
            return;
        }
        if self.tool == MCP && self.mcp.page == McpPage::Activity && self.mcp.activity_detail_open {
            self.close_mcp_activity_detail(window, cx);
            return;
        }
        if self.tool == MCP && self.mcp.page == McpPage::Context && self.mcp.context_detail_open {
            self.close_mcp_context_detail(window, cx);
            return;
        }
        if self.tool == Tool::Settings {
            self.close_settings(&CloseSettings, window, cx);
            return;
        }
        if self.active_tab().running() {
            if self.visible_notice().is_some() {
                self.clear_notice(cx);
                return;
            }
            self.cancel(&Cancel, window, cx);
            return;
        }
        self.clear_notice(cx);
    }
    fn clear_history_filter(
        &mut self,
        which: Which,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let field = self.history(which).filter.clone();
        if !field.read(cx).focus_handle.is_focused(window) || field.read(cx).text().is_empty() {
            return false;
        }
        field.update(cx, |editor, cx| editor.set_text("", cx));
        cx.notify();
        true
    }
    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let target =
            self.message_editor(message_area::Place::Repeater, self.active_tab().find.pane);
        if !self.active_tab_mut().find.close(&target, window, cx) {
            return false;
        }
        cx.notify();
        true
    }
    pub(super) fn refresh_matches(&mut self, cx: &mut Context<Self>) {
        let tab = self.active_tab();
        let target = match tab.find.pane {
            Pane::Request => tab.request_surface(),
            Pane::Response => tab.response.clone(),
        };
        if self.active_tab_mut().find.refresh(&target, cx) {
            cx.notify();
        }
    }
    pub(super) fn forget_find_results(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.repeater.tabs.get_mut(index) else {
            return;
        };
        tab.find.key = None;
        tab.find.count = 0;
        if index == self.repeater.active {
            self.refresh_matches(cx);
        }
        cx.notify();
    }
    pub fn toggle_find_case(&mut self, _: &ToggleFindCase, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_active_find_option(false, cx);
    }
    pub fn toggle_find_word(&mut self, _: &ToggleFindWord, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_active_find_option(true, cx);
    }
    fn toggle_active_find_option(&mut self, whole_word: bool, cx: &mut Context<Self>) {
        if let Some(host) = self.visible_message_host() {
            self.toggle_host_find_option(host, whole_word, cx);
            return;
        }
        if self.intercept_on_screen() {
            self.toggle_held_find_option(whole_word, cx);
            return;
        }
        self.active_tab_mut().find.toggle_option(whole_word);
        self.refresh_matches(cx);
        cx.notify();
    }
    pub fn find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(1, cx);
    }
    pub fn find_previous(&mut self, _: &FindPrevious, _: &mut Window, cx: &mut Context<Self>) {
        self.step_match(-1, cx);
    }
    fn step_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(host) = self.visible_message_host() {
            self.step_host_match(host, delta, cx);
            return;
        }
        if self.tool == MCP && matches!(self.mcp.page, McpPage::Activity | McpPage::Context) {
            if self.mcp.page == McpPage::Activity && self.mcp.activity_detail_open {
                self.step_mcp_match(delta, cx);
            }
            return;
        }
        if self.intercept_on_screen() {
            self.step_held_match(delta, cx);
            return;
        }
        let tab = self.active_tab();
        if !tab.find.open {
            return;
        }
        let target = match tab.find.pane {
            Pane::Request => tab.request_surface(),
            Pane::Response => tab.response.clone(),
        };
        tab.find.step(&target, delta, cx);
        cx.notify();
    }
    pub fn history_back(&mut self, _: &HistoryBack, _: &mut Window, cx: &mut Context<Self>) {
        let tab = self.active_tab();
        if tab.history.is_empty() || tab.cursor == 0 {
            return;
        }
        let target = tab.cursor - 1;
        self.flush_request_part(cx);
        self.park_draft(cx);
        self.load_exchange(target, cx);
    }
    pub fn history_forward(&mut self, _: &HistoryForward, _: &mut Window, cx: &mut Context<Self>) {
        let tab = self.active_tab();
        if tab.history.is_empty() || tab.cursor + 1 >= tab.history.len() {
            return;
        }
        let target = tab.cursor + 1;
        self.flush_request_part(cx);
        self.park_draft(cx);
        self.load_exchange(target, cx);
    }
    pub(super) fn park_draft(&mut self, cx: &mut Context<Self>) {
        let live = self.active_tab().request.read(cx).text().to_string();
        let tab = self.active_tab_mut();
        let Some(entry) = tab.history.get(tab.cursor) else {
            return;
        };
        let source = entry
            .context
            .as_ref()
            .map_or(entry.request.as_str(), |context| context.source.as_str());
        if source != live
            || entry
                .target
                .as_ref()
                .map_or(tab.target.is_set(), |target| *target != tab.target)
        {
            tab.draft = Some((tab.cursor, live));
            tab.draft_target = Some(tab.target.clone());
        } else if tab.draft.as_ref().is_some_and(|(at, _)| *at == tab.cursor) {
            tab.draft = None;
            tab.draft_target = None;
        }
    }
    pub(super) fn load_exchange(&mut self, index: usize, cx: &mut Context<Self>) {
        let tab = self.active_tab_mut();
        let Some(exchange) = tab.history.get(index) else {
            return;
        };
        let request_text = exchange.context.as_ref().map_or_else(
            || exchange.request.clone(),
            |context| context.source.clone(),
        );
        let raw_response = exchange.response.clone();
        let status = exchange.status;
        let meta: SharedString = exchange.meta.clone().into();
        let notes: SharedString = exchange.notes.clone().into();
        let target = if tab.draft.as_ref().is_some_and(|(at, _)| *at == index) {
            tab.draft_target.clone().or_else(|| exchange.target.clone())
        } else {
            exchange.target.clone()
        };
        // Old saved exchanges have no recorded override; never reuse another entry's target.
        tab.target = target.unwrap_or_default();
        tab.target_editing = false;
        tab.target_blur = None;
        tab.cursor = index;
        tab.raw_response = raw_response.clone();
        tab.status = status;
        tab.meta = meta;
        tab.notes = notes;
        let view = tab.view;
        let request = tab.request.clone();
        let response = tab.response.clone();
        let restored = tab
            .draft
            .as_ref()
            .filter(|(at, _)| *at == index)
            .map(|(_, text)| text.clone());
        let shown = restored.unwrap_or(request_text);
        request.update(cx, |editor, cx| {
            editor.replace_keeping_caret(shown, cx);
        });
        response.update(cx, |editor, cx| {
            editor.set_text(view.render(&raw_response), cx)
        });
        self.refresh_matches(cx);
        cx.notify();
    }
}
pub(super) const MENU_GAP: f32 = 4.0;
pub(super) fn menu_anchor_point(
    bounds: gpui_kit::Bounds<gpui_kit::Pixels>,
    target: MenuTarget,
) -> gpui_kit::Point<gpui_kit::Pixels> {
    if upward_menu(target) {
        let corner = bounds.origin;
        return gpui_kit::point(corner.x, corner.y - gpui_kit::px(MENU_GAP));
    }
    let corner = if right_aligned_menu(target) {
        bounds.bottom_right()
    } else {
        bounds.bottom_left()
    };
    gpui_kit::point(corner.x, corner.y + gpui_kit::px(MENU_GAP))
}
/// The project switcher sits at the foot of the sidebar, so its menu grows upward from it.
pub(super) fn upward_menu(target: MenuTarget) -> bool {
    matches!(target, MenuTarget::ProjectSwitcher)
}
pub(super) fn right_aligned_menu(target: MenuTarget) -> bool {
    matches!(target, MenuTarget::Project(_) | MenuTarget::AllTabs)
}
