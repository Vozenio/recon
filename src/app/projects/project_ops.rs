use super::*;
use crate::project::{self, ActiveProject, ProjectMeta};
impl Workspace {
    fn fresh_project_id(&self, index: &project::ProjectIndex, name: &str) -> String {
        let reserved = |id: &str| {
            // A folder left by an earlier failed attempt would make `create_dir` fail forever.
            crate::paths::projects_root().is_some_and(|root| root.join(id).exists())
                || index.contains(id)
                || self
                    .findings
                    .store
                    .imported_projects
                    .iter()
                    .any(|project| project == id)
                || self
                    .findings
                    .store
                    .findings
                    .iter()
                    .any(|finding| finding.project.as_ref().is_some_and(|owner| owner.id == id))
                || self
                    .resources
                    .store
                    .imported_projects
                    .iter()
                    .any(|project| project == id)
        };
        let base = project::slugify(name);
        if !reserved(&base) {
            return base;
        }
        for n in 2u64.. {
            let candidate = format!("{base}-{n}");
            if !reserved(&candidate) {
                return candidate;
            }
        }
        unreachable!()
    }

    pub(super) fn open_project(&mut self, meta: ProjectMeta, cx: &mut Context<Self>) -> bool {
        if self.current_project.id() == Some(meta.id.as_str()) {
            return true;
        }
        if !self.save_context_note(cx) {
            return false;
        }
        if let Err(error) = self.persist_tool_draft(cx) {
            self.report_failure(error, cx);
            return false;
        }
        self.cancel_project_sends(cx);
        if !self.flush_and_save(cx) {
            return false;
        }
        let next = ActiveProject::Disk(meta.clone());
        let session = match Self::read_project_session(&next) {
            Ok(session) => session,
            Err(error) => {
                self.report_failure(error, cx);
                return false;
            }
        };
        let mut index = match project::load_index_checked() {
            Ok(index) => index,
            Err(error) => {
                self.report_failure(error.to_string(), cx);
                return false;
            }
        };
        if let Some(existing) = index.get_mut(&meta.id) {
            existing.last_opened = project::now();
        }
        index.current = Some(meta.id.clone());
        if let Err(error) = project::save_index(&index) {
            self.report_failure(
                rust_i18n::t!(
                    "ui.feedback.project_open_error",
                    error = (error).to_string()
                )
                .to_string(),
                cx,
            );
            return false;
        }
        self.switch_to(next, true, session, cx);
        cx.notify();
        true
    }
    pub(super) fn open_project_by_id(
        &mut self,
        id: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(meta) = self
            .projects
            .list
            .iter()
            .find(|meta| meta.id == id)
            .cloned()
        {
            self.open_project(meta, cx);
            self.refresh_projects();
        }
    }
    pub(super) fn create_project(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Result<ProjectMeta, String> {
        self.cancel_project_sends(cx);
        if !self.flush_and_save(cx) {
            return Err("Current workspace could not be saved; project was not created".into());
        }
        let result: Result<ProjectMeta, String> = (|| {
            let mut index = project::load_index_checked().map_err(|e| e.to_string())?;
            let id = self.fresh_project_id(&index, name);
            let meta = ProjectMeta {
                id: id.clone(),
                name: clean_name(name),
                created: project::now(),
                last_opened: project::now(),
                archived: false,
            };
            let dir = meta.create_dir().map_err(|e| e.to_string())?;
            crate::settings::ProjectFile::default()
                .save(&dir)
                .map_err(|e| e.to_string())?;
            index.upsert(meta.clone());
            index.current = Some(id);
            project::save_index(&index).map_err(|e| e.to_string())?;
            self.switch_to(
                ActiveProject::Disk(meta.clone()),
                true,
                Session::default(),
                cx,
            );
            cx.notify();
            Ok(meta)
        })();
        if let Err(error) = &result {
            self.report_failure(
                rust_i18n::t!(
                    "ui.feedback.project_create_error",
                    error = (error).to_string()
                )
                .to_string(),
                cx,
            );
        }
        result
    }
    pub(super) fn save_temporary_as(
        &mut self,
        name: &str,
        cx: &mut Context<Self>,
    ) -> Option<ProjectMeta> {
        if !self.current_project.is_temporary() {
            return None;
        }
        if !self.save_context_note(cx) {
            return None;
        }
        if !self.flush_and_save(cx) {
            return None;
        }
        let result: Result<ProjectMeta, String> = (|| {
            let mut index = project::load_index_checked().map_err(|e| e.to_string())?;
            let id = self.fresh_project_id(&index, name);
            let meta = ProjectMeta {
                id: id.clone(),
                name: clean_name(name),
                created: project::now(),
                last_opened: project::now(),
                archived: false,
            };
            let dir = meta.create_dir().map_err(|e| e.to_string())?;
            self.settings
                .extract_project()
                .save(&dir)
                .map_err(|e| e.to_string())?;
            crate::session::save_in(&dir, &self.session(cx)).map_err(|e| e.to_string())?;
            crate::agent_context::save(&dir, &self.mcp.context)?;
            self.export_traffic_review_to(&dir, cx)
                .map_err(|error| error.to_string())?;
            if let Some(source) = crate::paths::state_dir() {
                let draft = source.join("resource-draft.json");
                if draft.exists() {
                    std::fs::copy(draft, dir.join("resource-draft.json"))
                        .map_err(|error| error.to_string())?;
                }
            }
            self.canaries.save(&dir).map_err(|e| e.to_string())?;
            if let Some(src) = Self::log_path()
                && src.try_exists().map_err(|e| e.to_string())?
            {
                std::fs::copy(&src, dir.join(project::HISTORY_FILE)).map_err(|e| e.to_string())?;
                for (_, archive) in crate::logger::store::archives(&src) {
                    if let Some(name) = archive.file_name() {
                        std::fs::copy(&archive, dir.join(name)).map_err(|e| e.to_string())?;
                    }
                }
            }
            if self.tool_draft_changed(cx) {
                self.persist_tool_draft_in(&dir.join("local-tool-draft.json"), cx)?;
            }
            if let Some(source) = crate::paths::state_dir() {
                let messages = source.join("messages");
                if messages.is_dir() {
                    project::copy_dir(&messages, &dir.join("messages"))
                        .map_err(|error| error.to_string())?;
                }
            }
            let mut resources = self.resources.store.clone();
            let aliases: Vec<_> = resources
                .legacy_bindings
                .iter()
                .filter(|binding| binding.project == "temporary")
                .cloned()
                .map(|mut binding| {
                    binding.project = meta.id.clone();
                    binding
                })
                .collect();
            resources.legacy_bindings.extend(aliases);
            if !self.store_resources(resources, cx) {
                return Err("Could not save shared resources".into());
            }
            let previous = self.findings.store.clone();
            for finding in &mut self.findings.store.findings {
                if finding
                    .project
                    .as_ref()
                    .is_some_and(|project| project.id == "temporary")
                {
                    finding.project = Some(crate::finding::FindingProject {
                        id: meta.id.clone(),
                        name: meta.name.clone(),
                        local_id: None,
                    });
                }
            }
            if let Err(error) = self.save_findings() {
                self.findings.store = previous;
                return Err(error);
            }
            // The index goes last: until it names the project, a failure leaves the temporary
            // workspace exactly where it was.
            index.upsert(meta.clone());
            index.current = Some(id);
            if let Err(error) = project::save_index(&index) {
                self.findings.store = previous;
                let _ = self.save_findings();
                return Err(error.to_string());
            }
            self.remove_tool_draft();
            self.current_project = ActiveProject::Disk(meta.clone());
            self.reload_traffic_review(cx);
            self.reset_save_digests();
            cx.notify();
            Ok(meta)
        })();
        match result {
            Ok(meta) => Some(meta),
            Err(error) => {
                self.report_failure(
                    rust_i18n::t!(
                        "ui.feedback.project_save_error",
                        error = (error).to_string()
                    )
                    .to_string(),
                    cx,
                );
                None
            }
        }
    }
    pub(super) fn duplicate_project(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.flush_and_save(cx) {
            return;
        }
        let mut index = match project::load_index_checked() {
            Ok(index) => index,
            Err(error) => {
                self.report_failure(error.to_string(), cx);
                return;
            }
        };
        let Some(source) = index.get(id).cloned() else {
            return;
        };
        let name =
            rust_i18n::t!("ui.extra.project_copy", p0 = (source.name).to_string()).to_string();
        let meta = ProjectMeta {
            id: self.fresh_project_id(&index, &name),
            name: clean_name(&name),
            created: project::now(),
            last_opened: project::now(),
            archived: source.archived,
        };
        let to = match meta.create_dir() {
            Ok(dir) => dir,
            Err(error) => {
                self.report_failure(
                    rust_i18n::t!(
                        "ui.feedback.project_duplicate_error",
                        error = (error).to_string()
                    )
                    .to_string(),
                    cx,
                );
                return;
            }
        };
        if let Some(from) = source.dir() {
            if let Err(error) = project::copy_dir(&from, &to) {
                self.report_failure(
                    rust_i18n::t!(
                        "ui.feedback.project_duplicate_error",
                        error = (error).to_string()
                    )
                    .to_string(),
                    cx,
                );
                return;
            }
        } else {
            self.report_failure("Could not locate the project directory", cx);
            return;
        }
        for name in ["resources.json", "findings.json", "resource-draft.json"] {
            let path = to.join(name);
            if path.exists()
                && let Err(error) = std::fs::remove_file(&path)
            {
                self.report_failure(error.to_string(), cx);
                return;
            }
        }
        index.upsert(meta);
        if let Err(error) = project::save_index(&index) {
            self.report_failure(
                rust_i18n::t!(
                    "ui.feedback.project_duplicate_error",
                    error = (error).to_string()
                )
                .to_string(),
                cx,
            );
            return;
        }
        self.refresh_projects();
        cx.notify();
    }
    pub(super) fn confirm_delete_project(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.projects.confirm_delete.take() {
            self.delete_project(&id, cx);
            self.refresh_projects();
        }
        cx.notify();
    }
    pub(super) fn cancel_delete_project(&mut self, cx: &mut Context<Self>) {
        self.projects.confirm_delete = None;
        self.restore_focus = Some(self.projects.focus.clone());
        cx.notify();
    }
    pub(super) fn toggle_archive_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut index = project::load_index();
        if let Some(meta) = index.get_mut(id) {
            meta.archived = !meta.archived;
        }
        if let Err(error) = project::save_index(&index) {
            self.report_failure(
                rust_i18n::t!(
                    "ui.feedback.project_archive_error",
                    error = (error).to_string()
                )
                .to_string(),
                cx,
            );
            return;
        }
        self.refresh_projects();
        cx.notify();
    }
    pub(super) fn rename_project(&mut self, id: &str, name: &str, cx: &mut Context<Self>) {
        let cleaned = clean_name(name);
        let mut index = project::load_index();
        if let Some(meta) = index.get_mut(id) {
            meta.name = cleaned.clone();
        }
        if let Err(error) = project::save_index(&index) {
            self.report_failure(
                rust_i18n::t!(
                    "ui.feedback.project_rename_error",
                    error = (error).to_string()
                )
                .to_string(),
                cx,
            );
            return;
        }
        if let ActiveProject::Disk(meta) = &mut self.current_project
            && meta.id == id
        {
            meta.name = cleaned.clone();
        }
        for finding in &mut self.findings.store.findings {
            if let Some(project) = &mut finding.project
                && project.id == id
            {
                project.name = cleaned.clone();
            }
        }
        self.save_findings_with_feedback(cx);
        self.refresh_projects();
        cx.notify();
    }
    pub(super) fn delete_project(&mut self, id: &str, cx: &mut Context<Self>) {
        let was_open = self.current_project.id() == Some(id);
        if was_open {
            self.cancel_project_sends(cx);
        }
        if was_open && !self.flush_and_save(cx) {
            return;
        }
        let mut index = match project::load_index_checked() {
            Ok(index) => index,
            Err(error) => {
                self.report_failure(error.to_string(), cx);
                return;
            }
        };
        let original = index.clone();
        let dir = index.get(id).and_then(ProjectMeta::dir);
        index.remove(id);
        let next = if was_open {
            let next = index
                .projects
                .first()
                .cloned()
                .map(ActiveProject::Disk)
                .unwrap_or_default();
            let session = match Self::read_project_session(&next) {
                Ok(session) => session,
                Err(error) => {
                    self.report_failure(error, cx);
                    return;
                }
            };
            index.current = next.id().map(str::to_owned);
            Some((next, session))
        } else {
            None
        };
        if let Err(error) = project::save_index(&index) {
            self.report_failure(
                rust_i18n::t!(
                    "ui.feedback.project_delete_error",
                    error = (error).to_string()
                )
                .to_string(),
                cx,
            );
            return;
        }
        if let Some(dir) = dir
            && let Err(error) = std::fs::remove_dir_all(&dir)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            let restored = project::save_index(&original);
            let detail = restored
                .err()
                .map(|e| {
                    rust_i18n::t!("ui.feedback.project_index_error", e = e.to_string()).to_string()
                })
                .unwrap_or_default();
            self.report_failure(
                rust_i18n::t!(
                    "ui.feedback.project_delete_named_error",
                    p0 = dir.display().to_string(),
                    error = error.to_string(),
                    p1 = detail
                )
                .to_string(),
                cx,
            );
            return;
        }
        if let Some((next, session)) = next {
            self.switch_to(next, true, session, cx);
        }
        cx.notify();
    }
    fn read_project_session(next: &ActiveProject) -> Result<Session, String> {
        let saved = match next.dir() {
            Some(dir) => crate::session::load_from_checked(&dir),
            None => crate::session::load_checked(),
        };
        saved
            .map(|session| session.unwrap_or_default())
            .map_err(|error| {
                rust_i18n::t!(
                    "ui.feedback.tabs_restore_error",
                    error = (error).to_string()
                )
                .to_string()
            })
    }
    fn switch_to(
        &mut self,
        next: ActiveProject,
        overlay: bool,
        session: Session,
        cx: &mut Context<Self>,
    ) {
        self.clear_approvals(cx);
        self.project_epoch += 1;
        self.findings.pending_evidence = None;
        self.deleted_entry = None;
        // Row ids restart in every project, so a pending confirmation or menu must not carry over.
        self.confirm_clear = false;
        self.bulk_confirm = None;
        self.history_menu_row = None;
        self.mcp.activity.clear();
        self.mcp.selected_call = None;
        self.mcp.activity_json = false;
        self.mcp.selected_context = None;
        self.mcp.tools_ui.reset_project(cx);
        self.findings.ui.detail_open = false;
        self.mcp.http = false;
        self.mcp.raw_request.clear();
        self.mcp.raw_response.clear();
        self.mcp.http_room.set(None);
        self.mcp.http_find.open = false;
        self.mcp.http_find.key = None;
        self.mcp.detail_find_open = false;
        self.target_tables.detail.clear(cx);
        self.current_project = next;
        let dir = self.current_project.dir();
        if overlay {
            let slice = match &dir {
                Some(dir) => crate::settings::ProjectFile::load(dir),
                None => crate::settings::ProjectFile::default(),
            };
            self.settings.apply_project(slice);
            self.sync_tool_catalog();
        }
        self.reset_save_digests();
        self.install_session(session, cx);
        self.restore_log(cx);
        self.reload_traffic_review(cx);
        self.restore_project_files(cx);
        self.sync_rule_rows(cx);
        self.apply_proxy(cx);
        let name = self.current_project.name();
        self.log_event(
            crate::events::Level::Info,
            rust_i18n::t!("ui.feedback.project_opened", name = (name).to_string()).to_string(),
            cx,
        );
    }
    fn reset_save_digests(&self) {
        *self.repeater.last_written.borrow_mut() = LastWritten::default();
    }
}
fn clean_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "Untitled".to_string()
    } else {
        trimmed.to_string()
    }
}
