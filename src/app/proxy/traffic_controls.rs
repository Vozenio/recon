use super::*;

impl Workspace {
    pub(in crate::app) fn reload_traffic_review(&mut self, cx: &mut Context<Self>) {
        let store = review::Store::load(
            self.current_project.id().map(str::to_owned),
            self.current_project.dir(),
        );
        let filters = store.data.views.clone();
        self.history_mut(Which::Logger).review = store;
        for which in Which::ALL {
            let saved = &filters[which as usize];
            let view = self.history_mut(which);
            view.in_scope_only = saved.in_scope;
            view.active_expression = saved.source.clone();
            view.active_scope = saved.in_scope;
            view.filter_error = None;
            view.error_visible = false;
            view.error_task = None;
            let source = saved.source.clone();
            view.filter
                .update(cx, |editor, cx| editor.set_text(source, cx));
        }
        cx.notify();
    }
    pub(super) fn ensure_traffic_review(&mut self, cx: &mut Context<Self>) {
        let store = &self.history(Which::Logger).review;
        if !store.initialized || store.project.as_deref() != self.current_project.id() {
            self.reload_traffic_review(cx);
        }
    }
    pub(in crate::app) fn export_traffic_review_to(
        &mut self,
        directory: &std::path::Path,
        cx: &mut Context<Self>,
    ) -> std::io::Result<()> {
        self.ensure_traffic_review(cx);
        self.history(Which::Logger).review.export_to(directory)
    }
    pub(super) fn remember_traffic_filter(
        &mut self,
        which: Which,
        source: &str,
        _: &mut Context<Self>,
    ) {
        let view = self.history(which);
        let filter = review::Filter {
            source: source.into(),
            quick: Default::default(),
            in_scope: view.in_scope_only,
        };
        let store = &self.history(Which::Logger).review;
        if !store.writable() || store.data.views[which as usize] == filter {
            return;
        }
        let mut data = store.data.as_ref().clone();
        data.views[which as usize] = filter;
        self.history_mut(Which::Logger).review.commit(data);
    }
}
