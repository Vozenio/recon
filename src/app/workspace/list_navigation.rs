use super::*;

/// Computes selection in visible order, including Home/End and stale selections.
pub(super) fn next_selection(current: Option<usize>, count: usize, delta: isize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match delta {
        isize::MIN => 0,
        isize::MAX => count - 1,
        _ => match current.filter(|ix| *ix < count) {
            Some(ix) => ix.saturating_add_signed(delta).min(count - 1),
            None if delta < 0 => count - 1,
            None => 0,
        },
    })
}

#[derive(Clone, Copy)]
pub(super) enum ListKind {
    Activity,
    Context,
    Findings,
}

/// One reversible removal, scoped to the project where it happened.
pub(super) struct DeletedContext {
    project: Option<String>,
    packet: crate::agent_context::Packet,
    index: usize,
    selected: Option<u64>,
    detail_open: bool,
    scroll_offset: gpui_kit::Point<gpui_kit::Pixels>,
}

impl Workspace {
    fn list_ids(&self, kind: ListKind, cx: &App) -> Vec<u64> {
        match kind {
            ListKind::Activity => self
                .mcp
                .activity
                .calls()
                .filter(|call| self.mcp_call_matches(call, cx))
                .map(|call| call.id)
                .collect(),
            ListKind::Context => self.mcp.context.iter().map(|packet| packet.id).collect(),
            ListKind::Findings => findings_view::visible_findings(
                &self.findings.store.findings,
                self.findings.ui.filter,
                self.findings.ui.search.read(cx).text(),
                &self.findings.ui.severities,
                self.findings.ui.project.as_deref(),
            )
            .into_iter()
            .map(|finding| finding.id)
            .collect(),
        }
    }
    pub(super) fn move_list_selection(
        &mut self,
        kind: ListKind,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.list_ids(kind, cx);
        let selected = match kind {
            ListKind::Activity => self.mcp.selected_call,
            ListKind::Context => self.mcp.selected_context,
            ListKind::Findings => self.findings.selected,
        };
        let Some(next) = next_selection(
            ids.iter().position(|id| Some(*id) == selected),
            ids.len(),
            delta,
        ) else {
            return;
        };
        let id = ids[next];
        match kind {
            ListKind::Activity => {
                if self.mcp.selected_call != Some(id) {
                    self.mcp.activity_json = false;
                    self.mcp.detail_tab = 1;
                    self.mcp.message.side = Pane::Request;
                }
                self.mcp.selected_call = Some(id);
                self.sync_mcp_detail(cx);
                if self.mcp_content_width(window) < 900.0 {
                    self.mcp.activity_detail_open = false;
                }
                self.mcp.activity_scroll.scroll_to_item(next);
                window.focus(&self.mcp.activity_focus, cx);
            }
            ListKind::Context => {
                if !self.save_context_note(cx) {
                    return;
                }
                let detail_open = self.mcp.context_detail_open
                    && !crate::ui::master_detail_compact(
                        self.mcp_content_width(window),
                        cx.global::<crate::theme::Typography>(),
                    );
                self.choose_context(id, cx);
                self.mcp.context_detail_open = detail_open;
                self.mcp.context_scroll.scroll_to_item(next);
                window.focus(&self.mcp.context_focus, cx);
            }
            ListKind::Findings => {
                self.select_finding(id, cx);
                self.findings
                    .ui
                    .table_scroll
                    .scroll_to_item(next, gpui_kit::ScrollStrategy::Nearest);
                window.focus(&self.findings.ui.list_focus, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn open_list_selection(
        &mut self,
        kind: ListKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match kind {
            ListKind::Activity => {
                self.mcp.activity_detail_open = true;
                self.sync_mcp_detail(cx);
                let editor = if self.mcp.http || self.mcp.detail_tab == 0 {
                    &self.mcp.detail_left
                } else {
                    &self.mcp.detail_right
                };
                self.restore_focus = Some(editor.read(cx).focus_handle.clone());
                cx.notify();
            }
            ListKind::Context => {
                if let Some(id) = self.mcp.selected_context {
                    self.choose_context(id, cx);
                    if self.mcp.context_detail_open {
                        cx.focus_view(&self.mcp.detail_left, window);
                    }
                }
            }
            ListKind::Findings => {
                let ids = self.list_ids(kind, cx);
                let Some(id) = self
                    .findings
                    .selected
                    .filter(|id| ids.contains(id))
                    .or_else(|| ids.first().copied())
                else {
                    return;
                };
                self.select_finding(id, cx);
                if !self.findings.ui.detail_open {
                    self.findings.ui.closed_list_offset =
                        Some(self.findings.ui.list_scroll.offset());
                }
                self.findings.ui.detail_open = true;
                self.ensure_editors(cx);
                window.focus(&self.findings.ui.detail_focus, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn delete_list_selection(
        &mut self,
        kind: ListKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = match kind {
            ListKind::Activity => self.mcp.selected_call,
            ListKind::Context => self.mcp.selected_context,
            ListKind::Findings => self.findings.selected,
        };
        if !self
            .list_ids(kind, cx)
            .iter()
            .any(|id| Some(*id) == selected)
        {
            return;
        }
        match kind {
            ListKind::Activity => {
                if let Some(id) = self.mcp.selected_call {
                    self.mcp.activity.remove(id);
                    self.mcp.selected_call = self.list_ids(kind, cx).first().copied();
                    self.mcp.activity_detail_open = false;
                    self.sync_mcp_detail(cx);
                }
                window.focus(&self.mcp.activity_focus, cx);
            }
            ListKind::Context => {
                if let Some(id) = self.mcp.selected_context {
                    self.remove_context_packet(id, cx);
                }
                window.focus(&self.mcp.context_focus, cx);
            }
            ListKind::Findings => {
                if let Some(id) = self.findings.selected {
                    self.ask_delete_finding(id, cx);
                }
            }
        }
        cx.notify();
    }
    pub(super) fn remove_context_packet(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.save_context_note(cx) {
            return;
        }
        let Some(index) = self.mcp.context.iter().position(|packet| packet.id == id) else {
            return;
        };
        let undo = DeletedContext {
            project: self.current_project.id().map(str::to_owned),
            packet: self.mcp.context[index].clone(),
            index,
            selected: self.mcp.selected_context,
            detail_open: self.mcp.context_detail_open,
            scroll_offset: self.mcp.context_scroll.offset(),
        };
        let packets = self
            .mcp
            .context
            .iter()
            .filter(|packet| packet.id != id)
            .cloned()
            .collect();
        if self.store_agent_context(packets, cx) {
            let next = undo
                .selected
                .filter(|selected| {
                    *selected != id && self.mcp.context.iter().any(|packet| packet.id == *selected)
                })
                .or_else(|| {
                    self.mcp
                        .context
                        .get(index.min(self.mcp.context.len().saturating_sub(1)))
                        .map(|packet| packet.id)
                });
            self.mcp.deleted_context = Some(undo);
            self.mcp.selected_context = next;
            self.mcp.context_note_id = None;
            self.open_context_page(cx);
            self.mcp.context_detail_open = false;
            self.deleted("Context removed", super::Undo::Context, cx);
        }
    }

    pub(super) fn can_undo_context_delete(&self) -> bool {
        self.mcp.deleted_context.as_ref().is_some_and(|undo| {
            undo.project.as_deref() == self.current_project.id()
                && self.mcp.context.len() < crate::agent_context::MAX_PACKETS
        })
    }

    pub(super) fn undo_context_delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_undo_context_delete() || !self.save_context_note(cx) {
            return;
        }
        let undo = self.mcp.deleted_context.as_ref().unwrap();
        let mut packets = self.mcp.context.clone();
        let mut packet = undo.packet.clone();
        // Newly added snapshots can reuse the removed highest ID. Never replace one.
        if packets.iter().any(|existing| existing.id == packet.id) {
            packet.id = packets
                .iter()
                .map(|existing| existing.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
        }
        let restored_id = packet.id;
        let selected = match undo.selected {
            Some(id) if id == undo.packet.id => Some(restored_id),
            other => other,
        };
        let detail_open = undo.detail_open;
        let offset = undo.scroll_offset;
        packets.insert(undo.index.min(packets.len()), packet);
        if !self.store_agent_context(packets, cx) {
            return;
        }
        self.mcp.deleted_context = None;
        self.mcp.selected_context = selected.or(Some(restored_id));
        self.mcp.context_note_id = None;
        self.open_context_page(cx);
        self.mcp.context_detail_open = detail_open;
        self.mcp.context_scroll.set_offset(offset);
        if detail_open {
            cx.focus_view(&self.mcp.detail_left, window);
        } else {
            window.focus(&self.mcp.context_focus, cx);
        }
        self.notify_user("Context restored", cx);
    }
}
