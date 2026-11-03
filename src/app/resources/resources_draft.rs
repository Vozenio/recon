//! Saving and restoring the unsaved resource form.
use super::*;

impl Workspace {
    pub(super) fn resource_draft(&self, cx: &App) -> ResourceDraft {
        let panel = &self.resources;
        ResourceDraft {
            shared: true,
            selected: panel.selected,
            name: panel.name.read(cx).text().into(),
            description: panel.description.read(cx).text().into(),
            value: if panel.kind == ResourceKind::Credential {
                panel.credential.read(cx).value().to_string()
            } else {
                panel.content.read(cx).text().into()
            },
            kind: panel.kind,
            duration: panel.duration.read(cx).text().into(),
            expires_at: panel.expires_at,
        }
    }
    pub(super) fn resource_changed(&self, cx: &App) -> bool {
        self.resources.editing && self.resources.baseline.as_ref() != Some(&self.resource_draft(cx))
    }
    pub(super) fn resource_field_errors(&self, cx: &App) -> (Option<String>, Option<String>) {
        let draft = self.resource_draft(cx);
        let name = crate::resource::validate_name(draft.name.trim())
            .err()
            .or_else(|| {
                self.resources
                    .store
                    .entries
                    .iter()
                    .any(|r| r.name == draft.name.trim() && Some(r.id) != draft.selected)
                    .then(|| "A resource with this name already exists".to_string())
            });
        let duration = crate::resource::parse_duration(&draft.duration)
            .err()
            .map(str::to_owned);
        (name, duration)
    }
    pub(in crate::app) fn persist_resource_draft(&self, cx: &App) -> Result<(), String> {
        if let Some(error) = &self.resources.draft_error {
            return Err(error.clone());
        }
        let Some(directory) = self.resources_directory() else {
            return Ok(());
        };
        let path = directory.join("resource-draft.json");
        if self.resource_changed(cx) {
            crate::paths::write_json_bounded(
                &path,
                &self.resource_draft(cx),
                false,
                4 * 1024 * 1024,
                "Resource draft exceeds 4 MB",
            )
            .map_err(|e| format!("Could not save resource draft: {e}"))
        } else {
            match std::fs::remove_file(path) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(format!("Could not remove resource draft: {e}")),
            }
        }
    }
    pub(in crate::app) fn restore_resource_draft(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(directory) = self.resources_directory() else {
            return;
        };
        let result = crate::paths::read_bounded_checked(
            &directory.join("resource-draft.json"),
            4 * 1024 * 1024,
        );
        match result {
            Ok(Some(text)) => match serde_json::from_str::<ResourceDraft>(&text) {
                Ok(mut draft) => {
                    if !draft.shared
                        && let Some(local_id) = draft.selected
                    {
                        let binding = self.resources.store.legacy_bindings.iter().find(|binding| {
                            binding.project == self.current_project.id().unwrap_or("temporary")
                                && binding.local_id == Some(local_id)
                        });
                        draft.selected = binding.map(|binding| binding.id);
                        if let Some(binding) = binding
                            && draft.name == binding.name
                            && let Some(entry) = self
                                .resources
                                .store
                                .entries
                                .iter()
                                .find(|entry| entry.id == binding.id)
                        {
                            draft.name = entry.name.clone();
                        }
                    }
                    let original = draft.selected.and_then(|id| {
                        self.resources
                            .store
                            .entries
                            .iter()
                            .find(|r| r.id == id)
                            .cloned()
                    });
                    let original = original.unwrap_or_else(|| Resource {
                        kind: draft.kind,
                        ..Default::default()
                    });
                    self.populate_resource(Some(&original), window, cx);
                    self.resources
                        .name
                        .update(cx, |e, cx| e.set_text(draft.name, cx));
                    self.resources
                        .description
                        .update(cx, |e, cx| e.set_text(draft.description, cx));
                    self.resources
                        .content
                        .update(cx, |e, cx| e.set_text(draft.value.clone(), cx));
                    self.resources
                        .credential
                        .update(cx, |e, cx| e.set_value(draft.value, window, cx));
                    self.resources
                        .duration
                        .update(cx, |e, cx| e.set_text(draft.duration, cx));
                    self.sync_resource_expiry(window, cx);
                    self.resources.kind = draft.kind;
                    self.resources.expires_at = draft.expires_at;
                    self.resources.error = Some(crate::i18n::text("Recovered unsaved resource"));
                }
                Err(_) => {
                    let error = "Could not restore resource draft; the original file has been kept"
                        .to_owned();
                    self.resources.draft_error = Some(error.clone());
                    self.report_failure(error, cx);
                }
            },
            Ok(None) => {}
            Err(error) => {
                let error = format!("Could not restore resource draft: {error}");
                self.resources.draft_error = Some(error.clone());
                self.report_failure(error, cx);
            }
        }
    }
}
