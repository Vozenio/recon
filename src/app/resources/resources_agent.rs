//! What an agent may do to resources, and resolving `{{recon:name}}` references.
use super::*;

impl Workspace {
    pub(in crate::app) fn check_resource_management(
        &self,
        request: &crate::resource::ManageResource,
        epoch: u64,
        cx: &App,
    ) -> Result<(), String> {
        if epoch != self.project_epoch {
            return Err("Project changed before resource management could finish".into());
        }
        if let Some(error) = &self.resources.load_error {
            return Err(error.clone());
        }
        let draft_targets_resource = self.resources.name.read(cx).text().trim() == request.name
            || self
                .resources
                .selected
                .and_then(|id| self.resources.store.entries.iter().find(|r| r.id == id))
                .is_some_and(|r| r.name == request.name);
        if draft_targets_resource
            && (self.resource_changed(cx) || self.resource_document_revision(cx).is_some())
        {
            return Err(
                "Resources has unsaved edits; save or discard them before making MCP changes"
                    .into(),
            );
        }
        self.resources
            .store
            .managed(request, crate::project::now())
            .map(|_| ())
    }
    pub(in crate::app) fn apply_resource_management(
        &mut self,
        request: &crate::resource::ManageResource,
        epoch: u64,
        baseline: &Resources,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        self.check_resource_management(request, epoch, cx)?;
        if self.resources.store.get(&request.name) != baseline.get(&request.name) {
            return Err("Shared resources changed while approval was pending; retry with the latest resource".into());
        }
        let now = crate::project::now();
        let (store, resource) = self.resources.store.managed(request, now)?;
        if !self.store_resources(store, cx) {
            return Err(self
                .resources
                .error
                .clone()
                .unwrap_or_else(|| "Could not save resources".into()));
        }
        let deleted = request.action == crate::resource::ManageAction::Delete;
        let selected = self.resources.selected == Some(resource.id);
        if selected && deleted {
            self.resources.selected = None;
            self.resources.editing = false;
            self.resources.detail_open = false;
            self.resources.baseline = None;
            self.resources.document_id = None;
        } else if selected && !self.resources.editing {
            self.bind_resource_document(cx);
        } else if selected && self.resources.editing {
            let view = cx.entity().downgrade();
            let main = self.main_window;
            let resource_id = resource.id;
            cx.defer(move |cx| {
                main.update(cx, |_, window, cx| {
                    view.update(cx, |this, cx| {
                        if this.project_epoch == epoch
                            && this.resources.selected == Some(resource_id)
                            && !this.resource_changed(cx)
                        {
                            // Several MCP updates can commit before this deferred window update.
                            let latest = this
                                .resources
                                .store
                                .entries
                                .iter()
                                .find(|r| r.id == resource_id)
                                .cloned();
                            if let Some(latest) = latest {
                                this.populate_resource(Some(&latest), window, cx);
                            }
                        }
                    })
                    .ok();
                })
                .ok();
            });
        }
        self.notify_user(
            if deleted {
                "Deleted resource"
            } else {
                "Saved resource"
            },
            cx,
        );
        let mut result = resource.summary(now);
        result["scope"] = "global".into();
        result["action"] = serde_json::to_value(request.action).unwrap_or_default();
        if deleted {
            result["status"] = "deleted".into();
        }
        Ok(result.to_string())
    }
    pub(in crate::app) fn resources_directory(&self) -> Option<std::path::PathBuf> {
        self.current_project.dir().or_else(crate::paths::state_dir)
    }
    pub(in crate::app) fn restore_resources(&mut self, cx: &mut Context<Self>) {
        self.reset_document_save(crate::app::document_view::DocumentKind::Resource);
        self.conceal_resource_secrets(cx);
        self.resources.store = Resources::default();
        self.resources.deleted = None;
        self.resources.selected = None;
        self.resources.document_id = None;
        self.resources.editing = false;
        self.resources.expanded_code.clear();
        self.resources.info_open = true;
        self.resources.detail_open = false;
        self.resources.baseline = None;
        self.resources.error = None;
        self.resources.load_error = None;
        self.resources.draft_error = None;
        if let Some(directory) = crate::shared_library::directory() {
            match crate::shared_library::sources(&self.current_project)
                .and_then(|sources| crate::shared_library::load_resources(&directory, &sources))
            {
                Ok(store) => self.resources.store = store,
                Err(error) => {
                    self.resources.load_error = Some(error.clone());
                    self.report_failure(error, cx);
                }
            }
        }
        let epoch = self.project_epoch;
        let view = cx.entity().downgrade();
        let main = self.main_window;
        cx.defer(move |cx| {
            main.update(cx, |_, window, cx| {
                view.update(cx, |this, cx| {
                    if epoch == this.project_epoch {
                        this.restore_resource_draft(window, cx);
                    }
                })
                .ok();
            })
            .ok();
        });
    }
    pub(in crate::app) fn resolve_resource_request(&self, request: &str) -> Result<String, String> {
        if request.contains("{{recon:")
            && let Some(error) = &self.resources.load_error
        {
            return Err(error.clone());
        }
        self.resources.store.resolve_for_project(
            request,
            crate::project::now(),
            self.current_project.id().unwrap_or("temporary"),
        )
    }
    /// Puts a credential's `{{recon:name}}` reference back in place of its value, for any text that
    /// is returned to an agent: an error built from a substituted request must not echo the secret.
    pub(in crate::app) fn hide_credentials(&self, text: &str) -> String {
        let mut shown = text.to_string();
        for resource in &self.resources.store.entries {
            if resource.kind == crate::resource::ResourceKind::Credential
                && resource.value.len() >= 4
                && shown.contains(&resource.value)
            {
                shown = shown.replace(&resource.value, &resource.reference());
            }
        }
        shown
    }
}
