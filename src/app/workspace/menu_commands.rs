use super::*;
use crate::ui::{self};
use gpui_kit::{div, px};
impl Workspace {
    pub(super) fn more_menu_button(
        &self,
        id: &'static str,
        target: MenuTarget,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        use crate::ui::Named as _;
        self.anchored_menu_button(
            ui::icon_button(id, Icon::Ellipsis, false, theme)
                .accessibility_label(crate::i18n::text("More actions"))
                .when(!self.menu_is_open(target), |button| {
                    button.hinted("More actions", None)
                })
                .debug_selector(move || id.into()),
            target,
            cx,
        )
        .flex_none()
    }
    pub(super) fn anchored_menu_button(
        &self,
        button: gpui_kit::component::button::Button,
        target: MenuTarget,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        div()
            .relative()
            .child(button.on_click(cx.listener(move |this, _, _, cx| {
                this.open_anchored_menu(gpui_kit::point(px(0.0), px(0.0)), target, cx);
            })))
            .child(ui::anchor_probe(self.menu_anchor(target)))
    }
    pub(super) fn menu_editor(&self, target: MenuTarget) -> Option<Entity<Editor>> {
        match target {
            MenuTarget::Pane(pane) => {
                Some(self.message_editor(super::message_area::Place::Repeater, pane))
            }
            MenuTarget::HistoryPane(which, pane) => Some(self.history_editor(which, pane)),
            MenuTarget::Evidence(pane) => {
                Some(self.host_editor(super::message_host::Host::Evidence, pane))
            }
            MenuTarget::McpMessage(pane) => {
                Some(self.host_editor(super::message_host::Host::Mcp, pane))
            }
            MenuTarget::TargetMessage(pane) => {
                Some(self.host_editor(super::message_host::Host::Target, pane))
            }
            MenuTarget::Text(field) => self.text_field_editor(field),
            MenuTarget::Held => self.held_message().map(|held| held.surface()),
            MenuTarget::ToolResult => Some(self.mcp.tools_ui.result.clone()),
            _ => None,
        }
    }
    pub(super) fn run_menu_command(
        &mut self,
        command: MenuCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let MenuCommand::Edit(op, TextField::Input) = command {
            if let Some(editor) = self.text_field_editor(TextField::Input) {
                self.run_editor_edit(op, editor, window, cx);
            }
            return;
        }
        if let Some(menu) = &self.context_menu {
            self.last_menu_position = Some(menu.position);
        }
        if matches!(
            command,
            MenuCommand::CopyMcpMessage(_)
                | MenuCommand::CopyToolResult
                | MenuCommand::CopyAgentContext(_)
                | MenuCommand::CopyContextReference(_)
                | MenuCommand::CopyContextInstruction(_)
                | MenuCommand::ResourceCopyName(_)
                | MenuCommand::ResourceCopyContent(_)
                | MenuCommand::ResourceCopyReference(_)
                | MenuCommand::ResourceCopyForAgent(_)
        ) {
            self.close_context_menu(cx);
        } else if let Some(menu) = self.take_context_menu(cx) {
            if let Some(editor) = menu.editor {
                window.focus(&editor.read(cx).focus_handle.clone(), cx);
            } else if let Some(focus) = menu.return_focus {
                window.focus(&focus, cx);
            }
        }
        match command {
            MenuCommand::ResourceFilterState(index) => {
                self.set_resource_state_filter(index, window, cx)
            }
            MenuCommand::ResourceFilterType(index) => {
                self.set_resource_type_filter(index, window, cx)
            }
            MenuCommand::ResourceNew(kind) => self.new_resource_of(kind, window, cx),
            MenuCommand::FindingsFilterStatus(index) => self.set_finding_status_filter(index, cx),
            MenuCommand::FindingsFilterProject(index) => self.set_finding_project_filter(index, cx),
            MenuCommand::Intruder(action) => self.run_intruder_action(action, cx),
            MenuCommand::ScanFindings => self.scan_traffic_into_findings(cx),
            MenuCommand::ExportFindings => self.export_findings_report(cx),
            MenuCommand::ToolsEnabledOnly => {
                self.mcp.tools_ui.enabled_only = !self.mcp.tools_ui.enabled_only;
                cx.notify();
            }
            MenuCommand::ToolsApplySet(preset) => self.apply_builtin_tool_set(preset, cx),
            MenuCommand::LocalToolToggle(index) | MenuCommand::LocalToolDelete(index) => {
                window.focus(&self.mcp.tools_ui.detail_focus, cx);
                if !self.menu_command_is_enabled(command, cx) {
                    return;
                }
                let name = self.settings.mcp.tools[index].name.clone();
                if matches!(command, MenuCommand::LocalToolToggle(_)) {
                    let available = self.tool_catalog().local(&name).is_some();
                    self.toggle_project_tool(&name, !available, true, cx);
                } else {
                    self.mcp.tools_ui.confirmation =
                        Some(super::tool_draft::ToolConfirmation::Delete(name));
                    cx.notify();
                }
            }
            MenuCommand::ResourceEdit(_)
            | MenuCommand::ResourceCopyName(_)
            | MenuCommand::ResourceCopyContent(_)
            | MenuCommand::ResourceCopyReference(_)
            | MenuCommand::ResourceCopyForAgent(_)
            | MenuCommand::ResourceDelete(_) => self.run_resource_command(command, window, cx),
            MenuCommand::CopyMcpMessage(pane) => {
                let text = if self.mcp.http {
                    match pane {
                        Pane::Request => self.mcp.raw_request.clone(),
                        Pane::Response => self.mcp.raw_response.clone(),
                    }
                } else {
                    self.host_editor(super::message_host::Host::Mcp, pane)
                        .read(cx)
                        .text()
                        .to_string()
                };
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
                self.notify_user(
                    match (self.mcp.http, pane) {
                        (true, Pane::Request) => "Copied request",
                        (true, Pane::Response) => "Copied response",
                        (false, Pane::Request) => "Copied arguments",
                        (false, Pane::Response) => "Copied result",
                    },
                    cx,
                );
            }
            MenuCommand::CopyToolResult => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                    self.mcp.tools_ui.result.read(cx).text().to_string(),
                ));
                self.notify_user("Copied output", cx);
            }
            MenuCommand::CopyAgentContext(id) => {
                if self.mcp.selected_context == Some(id) && !self.save_context_note(cx) {
                    return;
                }
                if let Some(packet) = self.mcp.context.iter().find(|packet| packet.id == id) {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(packet.markdown()));
                    self.notify_user("Copied Agent context", cx);
                }
            }
            MenuCommand::CopyContextReference(id) => self.copy_context_reference(id, false, cx),
            MenuCommand::CopyContextInstruction(id) => self.copy_context_reference(id, true, cx),
            MenuCommand::ShareWithAgent(target) => self.share_with_agent(target, cx),
            MenuCommand::Send => self.send(&Send, window, cx),
            MenuCommand::Format => self.format_request(&FormatRequest, window, cx),
            MenuCommand::Minify => self.minify_request(&MinifyRequest, window, cx),
            MenuCommand::CopyAsCurl => self.copy_as_curl(&CopyAsCurl, window, cx),
            MenuCommand::PasteFromCurl => self.paste_from_curl(&PasteFromCurl, window, cx),
            MenuCommand::AddHeader => self.add_request_header(&AddHeader, window, cx),
            MenuCommand::ChangeMethod => self.change_method(&ChangeMethod, window, cx),
            MenuCommand::CopyBody => self.copy_response_body(&CopyResponseBody, window, cx),
            MenuCommand::SaveResponse => self.save_response(&SaveResponse, window, cx),
            MenuCommand::CopySelection => {
                let response = self.active_tab().response.clone();
                response.update(cx, |editor, cx| editor.copy(&editor::Copy, window, cx));
            }
            MenuCommand::Show(view) => self.set_view(view, cx),
            MenuCommand::Find(pane) => self.open_repeater_find(pane, window, cx),
            MenuCommand::TargetFind(pane) => {
                self.open_host_find(super::message_host::Host::Target, pane, window, cx)
            }
            MenuCommand::TargetToLogger => self.target_to_logger(cx),
            MenuCommand::TargetToRepeater => self.target_to_repeater(cx),
            MenuCommand::ToDecoder(target) => self.send_to_decoder(target, cx),
            MenuCommand::Row(row, action) => self.run_row_action(row, action, cx),
            MenuCommand::AttachEvidence(target) => self.attach_pending_evidence(target, cx),
            MenuCommand::ComparerSlot(index, slot) => self.set_compare_slot(index, slot, cx),
            MenuCommand::CompareMessage(target, slot) => {
                self.compare_message_slot(target, slot, cx)
            }
            MenuCommand::ComparerCopy(index) => {
                if let Some(item) = self.comparer.items.get(index) {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(item.raw.clone()));
                    self.notify_user("Copied", cx);
                }
            }
            MenuCommand::ComparerEdit(index) => self.edit_comparison(index, cx),
            MenuCommand::ComparerSwap => self.swap_compare_sides(cx),
            MenuCommand::ComparerRemove(index) => self.remove_compare_item(index, cx),
            MenuCommand::FindingSeverity(id, severity) => {
                self.set_finding_severity(id, severity, cx)
            }
            MenuCommand::TargetHostToScope | MenuCommand::TargetHostCopy => {
                self.run_target_host_command(command, cx)
            }
            MenuCommand::TabToFinding => self.tab_to_finding(cx),
            MenuCommand::EvidenceRename => self.start_evidence_rename(window, cx),
            MenuCommand::ToggleWrap(Pane::Request) => {
                self.toggle_request_wrap(&ToggleRequestWrap, window, cx)
            }
            MenuCommand::ToggleWrap(Pane::Response) => {
                self.toggle_response_wrap(&ToggleResponseWrap, window, cx)
            }
            MenuCommand::FollowRedirect => self.follow_redirect(&FollowRedirect, window, cx),
            MenuCommand::ClearHistory(Which::Proxy) => {
                self.clear_proxy_history_action(&ClearProxyHistory, window, cx)
            }
            MenuCommand::ClearHistory(Which::Logger) => {
                self.clear_log_action(&ClearLog, window, cx)
            }
            MenuCommand::ExportHistory => self.export_har(cx),
            MenuCommand::RowToRepeater(which) => self.menu_to_repeater(which, window, cx),
            MenuCommand::RequestToComparer => self.request_to_comparer(cx),
            MenuCommand::ResponseToComparer => self.response_to_comparer(cx),
            MenuCommand::RowToComparer(which) => self.menu_to_comparer(which, cx),
            MenuCommand::HeldForward => self.forward_held(&ForwardHeld, window, cx),
            MenuCommand::HeldDrop => self.drop_held(&DropHeld, window, cx),
            MenuCommand::HeldToRepeater => self.held_to_repeater(cx),
            MenuCommand::HeldToIntruder => self.held_to_intruder(cx),
            MenuCommand::HeldToComparer => self.held_to_comparer(cx),
            MenuCommand::HeldAsCurl => self.copy_held_as_curl(cx),
            MenuCommand::HeldUrl => self.copy_held_url(cx),
            MenuCommand::RequestToRepeater => self.request_to_repeater(window, cx),
            MenuCommand::RequestToIntruder => self.request_to_intruder(cx),
            MenuCommand::RowToIntruder(which) => self.menu_to_intruder(which, cx),
            MenuCommand::RowToFinding(which) => self.menu_to_finding(which, cx),
            MenuCommand::RowToScope(which) => self.add_menu_row_to_scope(which, cx),
            MenuCommand::RowAsCurl(which) => self.menu_copy_curls(which, cx),
            MenuCommand::RowUrl(which) => self.menu_copy_urls(which, cx),
            MenuCommand::RowDelete(which) => self.menu_delete(which, cx),
            MenuCommand::RenameTab(index) => self.begin_rename(index, window, cx),
            MenuCommand::ColourTab(index, colour) => self.set_tab_colour(index, colour, cx),
            MenuCommand::CloseOneTab(index) => self.close_tab_at(index, window, cx),
            MenuCommand::CloseOtherTabs(index) => self.close_other_tabs(index, window, cx),
            MenuCommand::ShowTab(index) => self.select_tab(index, window, cx),
            MenuCommand::ForwardAllHeld => self.forward_all_held(&ForwardAllHeld, window, cx),
            MenuCommand::DropAllHeld => self.drop_all_held(&DropAllHeld, window, cx),
            MenuCommand::ProjectOpen(index) => {
                if let Some(meta) = self.projects.list.get(index).cloned() {
                    self.open_project(meta, cx);
                    self.refresh_projects();
                }
            }
            MenuCommand::ProjectNew => {
                self.select_tool(Tool::Projects, cx);
                self.new_project_from_ui(window, cx);
            }
            MenuCommand::ProjectManage => self.select_tool(Tool::Projects, cx),
            MenuCommand::ProjectRename(index) => {
                if let Some(id) = self.projects.list.get(index).map(|meta| meta.id.clone()) {
                    self.begin_project_rename(&id, window, cx);
                }
            }
            MenuCommand::ProjectDuplicate(index) => {
                if let Some(id) = self.projects.list.get(index).map(|meta| meta.id.clone()) {
                    self.duplicate_project(&id, cx);
                }
            }
            MenuCommand::ProjectArchive(index) => {
                if let Some(id) = self.projects.list.get(index).map(|meta| meta.id.clone()) {
                    self.toggle_archive_project(&id, cx);
                }
            }
            MenuCommand::FindingCopyId(id) => self.copy_finding_id(id, cx),
            MenuCommand::FindingCopyTitle(id) => self.copy_finding_title(id, cx),
            MenuCommand::FindingCopyForAgent(id) => self.copy_finding_for_agent(id, cx),
            MenuCommand::FindingCopyMarkdown(id) => self.copy_finding_markdown(id, cx),
            MenuCommand::FindingDelete(id) => self.ask_delete_finding(id, cx),
            MenuCommand::FindingUndoDelete => self.undo_finding_change(cx),

            MenuCommand::Edit(op, field) => self.run_edit(op, field, window, cx),
            MenuCommand::EvidenceToRepeater => self.evidence_to_repeater(cx),
            MenuCommand::EvidenceToIntruder => self.evidence_to_intruder(cx),
            MenuCommand::EvidenceToComparer => self.evidence_to_comparer(cx),
            MenuCommand::EvidenceAsCurl => self.copy_evidence_as_curl(cx),
            MenuCommand::EvidenceUrl => self.copy_evidence_url(cx),
            MenuCommand::ProjectDelete(index) => {
                if let Some(id) = self.projects.list.get(index).map(|meta| meta.id.clone()) {
                    self.projects.confirm_delete = Some(id);
                    self.restore_focus = Some(self.projects.focus.clone());
                    cx.notify();
                }
            }
        }
    }
    pub(super) fn menu_command_is_enabled(&self, command: MenuCommand, cx: &App) -> bool {
        let tab = self.active_tab();
        match command {
            MenuCommand::Intruder(action) => self.intruder_action_enabled(action),
            MenuCommand::FindingCopyForAgent(id) => self.findings.store.get(id).is_some(),
            MenuCommand::LocalToolToggle(index) | MenuCommand::LocalToolDelete(index) => {
                !self.mcp.tools_ui.running
                    && !self.mcp.tools_ui.editing
                    && self.settings.mcp.tools.get(index).is_some_and(|tool| {
                        self.mcp.tools_ui.selected.as_deref() == Some(tool.name.as_str())
                    })
            }
            MenuCommand::ResourceEdit(_)
            | MenuCommand::ResourceCopyName(_)
            | MenuCommand::ResourceCopyContent(_)
            | MenuCommand::ResourceCopyReference(_)
            | MenuCommand::ResourceCopyForAgent(_)
            | MenuCommand::ResourceDelete(_) => self.resource_command_enabled(command),
            MenuCommand::Send => !tab.running(),
            MenuCommand::ToDecoder(target) => self
                .menu_editor(target)
                .is_some_and(|editor| !editor.read(cx).text().is_empty()),
            MenuCommand::CopySelection => !tab.response.read(cx).selection().is_empty(),
            MenuCommand::CopyBody => !split_message(&tab.raw_response).1.is_empty(),
            MenuCommand::SaveResponse | MenuCommand::ResponseToComparer => {
                !tab.raw_response.is_empty()
            }
            MenuCommand::ShareWithAgent(
                MenuTarget::History(which) | MenuTarget::HistoryPane(which, _),
            ) => self.menu_row(which, cx).is_some(),
            MenuCommand::CompareMessage(target, _) => self
                .comparison_message(target, cx)
                .is_some_and(|(raw, _)| !raw.is_empty()),
            MenuCommand::RowToComparer(which) => {
                self.menu_row(which, cx).is_some() && self.menu_target_count(which) <= 2
            }
            MenuCommand::Minify => {
                let raw = tab.request.read(cx).text();
                format::minify_json(split_message(raw).1).is_some()
            }
            MenuCommand::FollowRedirect => self.redirect_target(cx).is_some(),
            MenuCommand::ClearHistory(which) => self.scoped_len(which) > 0,
            MenuCommand::ExportHistory => !self.log.is_empty(),
            MenuCommand::RowToRepeater(which)
            | MenuCommand::RowAsCurl(which)
            | MenuCommand::RowUrl(which)
            | MenuCommand::RowToScope(which)
            | MenuCommand::RowDelete(which) => self.menu_row(which, cx).is_some(),
            MenuCommand::CloseOtherTabs(_) => self.repeater.tabs.len() > 1,
            MenuCommand::CloseOneTab(_) => true,
            MenuCommand::RenameTab(_) | MenuCommand::ColourTab(..) => true,
            MenuCommand::ChangeMethod => {
                inspect::change_method(tab.request.read(cx).text()).is_ok()
            }
            MenuCommand::Show(view) => self.active_tab().view != view,
            MenuCommand::ForwardAllHeld | MenuCommand::DropAllHeld => self.held_count() > 1,
            MenuCommand::Edit(op, field) => self.edit_is_enabled(op, field, cx),
            MenuCommand::EvidenceToRepeater
            | MenuCommand::EvidenceToIntruder
            | MenuCommand::EvidenceAsCurl
            | MenuCommand::EvidenceUrl => self
                .shown_evidence()
                .is_some_and(|item| crate::inspect::is_http_message(&item.request)),
            MenuCommand::EvidenceToComparer => self
                .shown_evidence()
                .is_some_and(|item| !item.request.is_empty() || !item.response.is_empty()),
            MenuCommand::HeldForward
            | MenuCommand::HeldDrop
            | MenuCommand::HeldToRepeater
            | MenuCommand::HeldToIntruder
            | MenuCommand::HeldToComparer
            | MenuCommand::HeldAsCurl
            | MenuCommand::HeldUrl => self.held_message().is_some(),
            MenuCommand::Row(row, action) => self.request_row_enabled(row, action, cx),
            MenuCommand::TabToFinding => {
                !self.active_tab().raw_response.is_empty()
                    || crate::inspect::is_http_message(self.active_tab().request.read(cx).text())
            }
            MenuCommand::ComparerCopy(index) => self
                .comparer
                .items
                .get(index)
                .is_some_and(|item| !item.raw.is_empty()),
            MenuCommand::ComparerEdit(index) => self
                .comparer
                .items
                .get(index)
                .is_some_and(|item| item.pane.as_ref().is_some_and(|pane| !pane.is_building())),
            MenuCommand::ComparerSwap => self.comparer.selected.len() == 2,
            _ => true,
        }
    }
    pub(super) fn menu_command_is_active(&self, command: MenuCommand, cx: &App) -> bool {
        match command {
            MenuCommand::ResourceFilterState(index) => {
                self.resource_state_filter_index(cx) == index
            }
            MenuCommand::ResourceFilterType(index) => self.resource_type_filter_index(cx) == index,
            MenuCommand::FindingsFilterStatus(index) => self.findings.ui.filter as usize == index,
            MenuCommand::FindingsFilterProject(index) => {
                self.finding_project_filter_index() == index
            }
            MenuCommand::Intruder(action) => self.intruder_action_active(action),
            MenuCommand::ToolsEnabledOnly => self.mcp.tools_ui.enabled_only,
            MenuCommand::ToolsApplySet(preset) => preset.is_active(&self.settings.disabled_tools),
            MenuCommand::Show(view) => self.active_tab().view == view,
            MenuCommand::ShowTab(index) => index == self.repeater.active,
            MenuCommand::ColourTab(index, colour) => self
                .repeater
                .tabs
                .get(index)
                .is_some_and(|tab| tab.colour == colour),
            MenuCommand::FindingSeverity(id, severity) => self
                .findings
                .store
                .get(id)
                .is_some_and(|finding| finding.severity == severity),
            MenuCommand::ToggleWrap(Pane::Request) => self.active_tab().request.read(cx).wrap,
            MenuCommand::ToggleWrap(Pane::Response) => self.active_tab().response.read(cx).wrap,

            _ => false,
        }
    }
}
