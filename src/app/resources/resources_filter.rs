//! The Resources list's filters, selection and keyboard movement.
use super::*;

impl Workspace {
    pub(in crate::app) fn resource_search_focus(&self, cx: &App) -> gpui_kit::FocusHandle {
        self.resources.search.read(cx).focus_handle.clone()
    }
    pub(in crate::app) fn resource_list_focus(&self) -> gpui_kit::FocusHandle {
        self.resources.list_focus.clone()
    }
    pub(in crate::app) fn visible_resource_ids(&self, cx: &App) -> Vec<u64> {
        let query = self.resources.search.read(cx).text().trim().to_lowercase();
        let kind = self
            .resources
            .type_filter
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or(ResourceChoice::AllTypes);
        let state = self
            .resources
            .state_filter
            .read(cx)
            .selected_value()
            .copied()
            .unwrap_or(ResourceChoice::AllStates);
        let now = crate::project::now();
        self.resources
            .store
            .entries
            .iter()
            .filter(|r| {
                let matches_kind = match kind {
                    ResourceChoice::Guide => r.kind == ResourceKind::Guide,
                    ResourceChoice::Variable => r.kind == ResourceKind::Variable,
                    ResourceChoice::Credential => r.kind == ResourceKind::Credential,
                    _ => true,
                };
                let matches_state = match state {
                    ResourceChoice::Available => r.status(now) == "available",
                    ResourceChoice::Expired => r.status(now) == "expired",
                    ResourceChoice::NeedsInput => r.status(now) == "needs_input",
                    _ => true,
                };
                matches_kind
                    && matches_state
                    && format!("{} {}", r.name, r.description)
                        .to_lowercase()
                        .contains(&query)
            })
            .map(|r| r.id)
            .collect()
    }
    pub(in crate::app) fn resource_agent_instruction(&self, id: u64) -> Option<String> {
        let resource = self.resources.store.entries.iter().find(|r| r.id == id)?;
        let arguments = serde_json::json!({"name": resource.name});
        Some(format!(
            "Recon Resource · Shared across projects\n{}\nget_project_resource {}\nCredentials return an opaque reference only.",
            resource.name, arguments
        ))
    }
    pub(in crate::app) fn resource_type_filter_index(&self, cx: &App) -> usize {
        let selected = self.resources.type_filter.read(cx).selected_value();
        ResourceChoice::TYPES
            .iter()
            .position(|choice| Some(choice) == selected)
            .unwrap_or(0)
    }
    pub(in crate::app) fn set_resource_type_filter(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index < ResourceChoice::TYPES.len() {
            self.navigate_resource(ResourceNavigation::FilterType(index), window, cx);
        }
    }
    pub(in crate::app) fn resource_state_filter_index(&self, cx: &App) -> usize {
        let selected = self.resources.state_filter.read(cx).selected_value();
        ResourceChoice::STATES
            .iter()
            .position(|choice| Some(choice) == selected)
            .unwrap_or(0)
    }
    pub(in crate::app) fn set_resource_state_filter(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index < ResourceChoice::STATES.len() {
            self.navigate_resource(ResourceNavigation::FilterState(index), window, cx);
        }
    }
    pub(super) fn reconcile_resource_selection(&mut self, cx: &mut Context<Self>) {
        if !self.save_resource_document(cx) {
            return;
        }
        if self
            .resources
            .selected
            .is_some_and(|id| !self.visible_resource_ids(cx).contains(&id))
            && !self.resource_changed(cx)
        {
            self.resources.revealed_secret = None;
            self.resources.selected = None;
            self.resources.detail_open = false;
            self.resources.editing = false;
            self.resources.baseline = None;
            self.resources.expanded_code.clear();
        }
    }
    pub(in crate::app) fn clear_resource_filters(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.resources.search.update(cx, |e, cx| e.set_text("", cx));
        for filter in [&self.resources.type_filter, &self.resources.state_filter] {
            filter.update(cx, |state, cx| {
                state.set_selected_index(Some(IndexPath::new(0)), window, cx)
            });
        }
        self.schedule_save(cx);
        self.focus_resource_search(window, cx);
        cx.notify();
    }
    pub(super) fn move_resource_selection(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.visible_resource_ids(cx);
        let Some(next) = crate::app::list_navigation::next_selection(
            ids.iter()
                .position(|id| Some(*id) == self.resources.selected),
            ids.len(),
            delta,
        ) else {
            return;
        };
        if self.resource_changed(cx) {
            self.navigate_resource(ResourceNavigation::Select(ids[next]), window, cx);
            return;
        }
        self.resources.revealed_secret = None;
        self.resources
            .credential
            .update(cx, |state, cx| state.set_masked(true, window, cx));
        if !self.save_document(crate::app::document_view::DocumentKind::Resource, cx) {
            return;
        }
        self.resources.selected = Some(ids[next]);
        self.bind_resource_document(cx);
        self.resources.detail_open =
            !ui::master_detail_compact(self.page_width(window), cx.global::<Typography>());
        self.resources.editing = false;
        self.resources
            .list_scroll
            .scroll_to_item(next, gpui_kit::ScrollStrategy::Nearest);
        window.focus(&self.resources.list_focus, cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub(in crate::app) fn focus_resource_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let field = self.resources.search.clone();
        field.update(cx, |editor, cx| {
            editor.select_all(&editor::SelectAll, window, cx)
        });
        window.focus(&self.resource_search_focus(cx), cx);
    }
}
