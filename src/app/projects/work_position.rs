use super::*;
use crate::session::{HistoryPosition, WorkPosition};

pub(super) fn saved_offset(handle: &gpui_kit::ScrollHandle) -> [f32; 2] {
    let offset = handle.offset();
    [f32::from(offset.x), f32::from(offset.y)]
}
pub(super) fn restore_offset(handle: &gpui_kit::ScrollHandle, offset: [f32; 2]) {
    let finite = |value: f32| {
        if value.is_finite() {
            value.min(0.0)
        } else {
            0.0
        }
    };
    handle.set_offset(gpui_kit::point(
        gpui_kit::px(finite(offset[0])),
        gpui_kit::px(finite(offset[1])),
    ));
}
impl Workspace {
    pub(super) fn work_position(&self, cx: &App) -> WorkPosition {
        WorkPosition {
            shared_catalog: true,
            repeater: self.repeater_position(),
            projects: crate::session::ProjectsPosition {
                query: self.projects.filter.read(cx).text().into(),
                selected: self.projects.selected.clone(),
                show_archived: self.projects.show_archived,
                scroll: saved_offset(&self.projects.scroll),
            },
            resources: self.resource_work_position(cx),
            histories: Which::ALL
                .into_iter()
                .map(|which| {
                    let history = self.history(which);
                    let table = history.table.read(cx);
                    HistoryPosition {
                        query: history.filter.read(cx).text().into(),
                        in_scope_only: history.in_scope_only,
                        selected: history.selected,
                        request_view: history.request_view.name().into(),
                        response_view: history.response_view.name().into(),
                        scroll: saved_offset(&table.vertical_scroll_handle.0.borrow().base_handle),
                    }
                })
                .collect(),
            findings_query: self.findings.ui.search.read(cx).text().into(),
            findings_filter: self.findings.ui.filter.label().to_ascii_lowercase(),
            findings_severities: self.findings.ui.severities.clone(),
            findings_project: self.findings.ui.project.clone(),
            finding: self.findings.selected,
            findings_tab: serde_json::to_value(self.findings.tab)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default(),
            evidence: self.shown_evidence().map(|evidence| evidence.hash.clone()),
            findings_scroll: saved_offset(&self.findings.ui.list_scroll),
            findings_detail: self.findings.ui.detail_open,
            context: self.mcp.selected_context,
            context_scroll: saved_offset(&self.mcp.context_scroll),
            context_detail: self.mcp.context_detail_open,
            context_note_open: self.mcp.note_open,
            mcp_page: self.mcp.page as u8,
            target_host: self.proxy.sitemap_selected.clone(),
            target_endpoint: self.proxy.sitemap_endpoint_selected,
            target_sort: Some(self.proxy.sitemap_sort),
            target_host_scroll: saved_offset(&self.target_tables.hosts.scroll),
            target_endpoint_scroll: saved_offset(&self.target_tables.endpoints.scroll),
        }
    }
    pub(super) fn restore_work_position(&mut self, cx: &mut Context<Self>) {
        let Some(mut position) = self.restored_position.take() else {
            return;
        };
        if !position.shared_catalog {
            let project = self.current_project.id().unwrap_or("temporary");
            position.finding = position.finding.and_then(|id| {
                self.findings
                    .store
                    .findings
                    .iter()
                    .find(|finding| {
                        finding
                            .project
                            .as_ref()
                            .is_some_and(|owner| owner.id == project && owner.local_id == Some(id))
                    })
                    .map(|finding| finding.id)
            });
            position.resources.selected = position.resources.selected.and_then(|id| {
                self.resources
                    .store
                    .legacy_bindings
                    .iter()
                    .find(|binding| binding.project == project && binding.local_id == Some(id))
                    .map(|binding| binding.id)
            });
        }
        if self.projects.list.is_empty() {
            self.refresh_projects();
        }
        self.projects.show_archived = position.projects.show_archived;
        self.projects
            .filter
            .update(cx, |e, cx| e.set_text(position.projects.query, cx));
        self.projects.selected = position
            .projects
            .selected
            .filter(|id| self.projects.list.iter().any(|p| &p.id == id));
        restore_offset(&self.projects.scroll, position.projects.scroll);
        self.restore_resource_position(position.resources, cx);
        for (which, saved) in Which::ALL.into_iter().zip(position.histories) {
            let history = self.history_mut(which);
            history.in_scope_only = saved.in_scope_only;
            history.request_view = ResponseView::from_name(&saved.request_view);
            history.response_view = ResponseView::from_name(&saved.response_view);
            history.selected = None;
            history.marked = Default::default();
            let filter = history.filter.clone();
            filter.update(cx, |editor, cx| editor.set_text(saved.query, cx));
            self.refresh_history(which, cx);
            if let Some(id) = saved.selected.filter(|id| {
                self.history(which)
                    .table
                    .read(cx)
                    .delegate()
                    .index_of(*id)
                    .is_some()
            }) {
                self.show_history_row(which, id, cx);
                let table = self.history(which).table.clone();
                self.history_mut(which).marked = std::rc::Rc::new([id].into_iter().collect());
                table.update(cx, |table, cx| {
                    if let Some(ix) = table.delegate().index_of(id) {
                        table.set_selected_row(ix, cx);
                    }
                });
            }
            let handle = self
                .history(which)
                .table
                .read(cx)
                .vertical_scroll_handle
                .0
                .borrow()
                .base_handle
                .clone();
            self.history(which)
                .table
                .read(cx)
                .vertical_scroll_handle
                .0
                .borrow_mut()
                .deferred_scroll_to_item = None;
            restore_offset(&handle, saved.scroll);
        }
        self.findings.ui.filter =
            serde_json::from_value(serde_json::Value::String(position.findings_filter))
                .unwrap_or_default();
        self.findings.ui.severities = position.findings_severities;
        // Findings open on the current project; another project survives only while it has findings.
        self.findings.ui.project = position
            .findings_project
            .filter(|project| {
                self.findings
                    .store
                    .findings
                    .iter()
                    .any(|finding| findings_view::finding_project_id(finding) == project)
            })
            .or_else(|| Some(self.current_finding_project().id));
        self.findings.ui.search.update(cx, |editor, cx| {
            editor.set_text(position.findings_query, cx)
        });
        if let Some(id) = position
            .finding
            .filter(|id| self.findings.store.get(*id).is_some())
        {
            self.select_finding(id, cx);
            self.findings.tab =
                serde_json::from_value(serde_json::Value::String(position.findings_tab))
                    .unwrap_or_default();
            if let Some(hash) = position.evidence {
                self.findings.ui.index = self
                    .findings
                    .store
                    .get(id)
                    .and_then(|finding| {
                        finding
                            .evidence
                            .iter()
                            .position(|evidence| evidence.hash == hash)
                    })
                    .unwrap_or(0);
            }
            self.findings.ui.detail_open = position.findings_detail;
        }
        restore_offset(&self.findings.ui.list_scroll, position.findings_scroll);
        self.mcp.page = McpPage::from_saved(position.mcp_page);
        if let Some(id) = position
            .context
            .filter(|id| self.mcp.context.iter().any(|packet| packet.id == *id))
        {
            self.choose_context(id, cx);
            self.mcp.context_detail_open = position.context_detail;
        }
        self.mcp.note_open = position.context_note_open;
        restore_offset(&self.mcp.context_scroll, position.context_scroll);
        self.proxy.sitemap_selected = position.target_host;
        self.proxy.sitemap_endpoint_selected = position
            .target_endpoint
            .filter(|id| self.target_endpoint_exists(*id));
        let sort = position.target_sort.unwrap_or((1, true));
        self.proxy.sitemap_sort = (sort.0.min(4), sort.1);
        restore_offset(
            &self.target_tables.hosts.scroll,
            position.target_host_scroll,
        );
        restore_offset(
            &self.target_tables.endpoints.scroll,
            position.target_endpoint_scroll,
        );
        self.restore_page_focus(cx);
        cx.notify();
    }
}
