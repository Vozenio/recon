use super::*;

impl Workspace {
    pub(in crate::app) fn current_finding_project(&self) -> crate::finding::FindingProject {
        crate::finding::FindingProject {
            id: self.current_project.id().unwrap_or("temporary").into(),
            name: self.current_project.name(),
            local_id: None,
        }
    }
    pub(in crate::app) fn finding_project_name(&self, finding: &Finding) -> String {
        finding
            .project
            .as_ref()
            .map(|project| {
                if self.current_project.id() == Some(project.id.as_str()) {
                    return self.current_project.name();
                }
                self.projects
                    .list
                    .iter()
                    .find(|meta| meta.id == project.id)
                    .map(|meta| meta.name.clone())
                    .unwrap_or_else(|| project.name.clone())
            })
            .unwrap_or_else(|| self.current_project.name())
    }

    pub(in crate::app) fn restore_findings(&mut self, cx: &mut Context<Self>) {
        self.reset_document_save(super::super::document_view::DocumentKind::Finding);
        self.findings.ui.severities.clear();
        self.findings.ui.project = Some(self.current_finding_project().id);
        self.findings.ui.restore_error = None;
        *self.findings.ui.save_error.borrow_mut() = None;
        self.findings.ui.undo = None;
        self.findings.ui.new_draft = None;
        self.findings.ui.severity_filter_open = false;
        self.findings.ui.expanded_code.clear();
        let restored = match crate::shared_library::directory() {
            Some(dir) => crate::shared_library::sources(&self.current_project)
                .and_then(|sources| crate::shared_library::load_findings(&dir, &sources)),
            None => Ok(crate::finding::Findings::default()),
        };
        self.findings.store = match restored {
            Ok(findings) => findings,
            Err(error) => {
                self.findings.ui.restore_error = Some(error.clone());
                *self.save_error.borrow_mut() = Some(error.clone().into());
                self.report_restore_failure(error, cx);
                crate::finding::Findings::default()
            }
        };
        self.end_evidence_draft(cx);
        self.findings.ui.evidence_name = None;
        self.findings.selected = self.findings.store.findings.first().map(|f| f.id);
        self.findings.editor = None;
        self.findings.ui.index = 0;
        self.findings.report = None;
        cx.notify();
    }
    pub(in crate::app) fn save_findings(&self) -> Result<(), String> {
        let previous_error = self.findings.ui.save_error.borrow().clone();
        let result = if let Some(error) = &self.findings.ui.restore_error {
            Err(error.clone())
        } else if let Some(dir) = crate::shared_library::directory() {
            self.findings
                .store
                .save(&dir)
                .map_err(|error| format!("Could not save Findings: {error}"))
        } else {
            Ok(())
        };
        *self.findings.ui.save_error.borrow_mut() = result.as_ref().err().cloned();
        if let Err(error) = &result {
            *self.save_error.borrow_mut() = Some(error.clone().into());
        } else if previous_error.is_some()
            && self
                .save_error
                .borrow()
                .as_ref()
                .map(|error| error.as_ref())
                == previous_error.as_deref()
        {
            self.save_error.borrow_mut().take();
        }
        result
    }
    pub(in crate::app) fn retry_findings_save(&self) -> Result<(), String> {
        if self.findings.ui.restore_error.is_some()
            || self.findings.ui.save_error.borrow().is_some()
        {
            self.save_findings()
        } else {
            Ok(())
        }
    }
    pub(in crate::app) fn save_findings_with_feedback(&mut self, cx: &mut Context<Self>) -> bool {
        match self.save_findings() {
            Ok(()) => true,
            Err(error) => {
                self.report_failure(error, cx);
                false
            }
        }
    }
    pub(in crate::app) fn findings_ready(&self) -> Result<(), String> {
        self.findings.ui.restore_error.clone().map_or(Ok(()), Err)
    }
    pub(in crate::app) fn can_change_findings(&mut self, cx: &mut Context<Self>) -> bool {
        match self.findings_ready() {
            Ok(()) => true,
            Err(error) => {
                self.report_failure(error, cx);
                false
            }
        }
    }
    pub(in crate::app) fn add_to_finding(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(id) = self.menu_row(which, cx) else {
            self.report_failure("Select a row first", cx);
            return;
        };
        let Some(entry) = self.log.get(id) else {
            return;
        };
        let mut evidence = Evidence::capture(
            format!("{} {}", entry.method, self.hide_credentials(&entry.target)),
            entry.host.clone(),
            // Agents read evidence back, so credential references stay unresolved.
            entry.agent_request().to_string(),
            entry.response.clone(),
            crate::logger::now_ms(),
        );
        evidence.source = Some(format!(
            "{} · #{id}",
            if which == Which::Proxy {
                "Proxy"
            } else {
                "Logger"
            }
        ));
        let host = entry.host.clone();
        self.offer_finding_picker(vec![evidence], host, cx);
    }
    /// Preview the captured snapshot before choosing a new or existing finding.
    pub(in crate::app) fn offer_finding_picker(
        &mut self,
        evidence: Vec<Evidence>,
        host: String,
        cx: &mut Context<Self>,
    ) {
        if evidence.is_empty() || !self.can_change_findings(cx) {
            return;
        }
        self.findings.pending_evidence = Some((evidence, host));
        let position = self
            .last_menu_position
            .unwrap_or_else(|| gpui_kit::point(px(160.0), px(120.0)));
        self.open_context_menu(position, MenuTarget::FindingPicker, cx);
    }
    pub(in crate::app) fn finding_picker_entries(&self) -> Vec<Option<MenuEntry>> {
        let mut entries = vec![Some(MenuEntry::new(
            "New finding",
            "",
            MenuCommand::AttachEvidence(None),
        ))];
        let current = self.current_finding_project().id;
        let mut recent: Vec<&Finding> = self
            .findings
            .store
            .findings
            .iter()
            .filter(|finding| finding_project_id(finding) == current)
            .collect();
        recent.sort_by_key(|finding| std::cmp::Reverse(finding.updated));
        if !recent.is_empty() {
            entries.push(None);
        }
        entries.extend(
            recent
                .into_iter()
                .take(FINDING_PICKER_RECENT)
                .map(|finding| {
                    Some(MenuEntry::new(
                        SharedString::from(finding.title.clone()),
                        "",
                        MenuCommand::AttachEvidence(Some(finding.id)),
                    ))
                }),
        );
        entries
    }
    pub(in crate::app) fn attach_pending_evidence(
        &mut self,
        target: Option<u64>,
        cx: &mut Context<Self>,
    ) {
        let Some((evidence, host)) = self.findings.pending_evidence.take() else {
            return;
        };
        if !self.can_change_findings(cx) {
            return;
        }
        if target.is_some_and(|id| self.findings.store.get(id).is_none()) {
            return;
        }
        let original = target.and_then(|id| self.findings.store.get(id).cloned());
        let evidence: Vec<Evidence> = match target.and_then(|id| self.findings.store.get(id)) {
            Some(finding) => evidence
                .into_iter()
                .filter(|item| !finding.evidence.iter().any(|held| held.hash == item.hash))
                .collect(),
            None => evidence,
        };
        if evidence.is_empty() {
            self.notify_user("Already in this finding", cx);
            return;
        }
        let next_id = self.findings.store.next_id;
        let now = crate::logger::now_ms();
        let count = evidence.len();
        let (id, first) = match target.and_then(|id| self.findings.store.get_mut(id)) {
            Some(finding) => {
                let first = finding.evidence.len();
                finding.evidence.extend(evidence);
                finding.record(
                    crate::finding::YOU,
                    if count == 1 {
                        "Evidence attached".to_string()
                    } else {
                        rust_i18n::t!("ui.feedback.evidence_attached", count = count.to_string())
                            .to_string()
                    },
                    now,
                );
                (finding.id, first)
            }
            None => {
                let new_id = self.findings.store.add(
                    Finding {
                        project: Some(self.current_finding_project()),
                        title: evidence[0].label.clone(),
                        evidence,
                        ..Default::default()
                    },
                    now,
                );
                (new_id, 0)
            }
        };
        if !self.save_findings_with_feedback(cx) {
            let evidence = self
                .findings
                .store
                .get_mut(id)
                .unwrap()
                .evidence
                .split_off(first);
            if let Some(original) = original {
                *self.findings.store.get_mut(id).unwrap() = original;
            } else {
                self.findings.store.remove(id);
            }
            self.findings.store.next_id = next_id;
            self.offer_finding_picker(evidence, host, cx);
            cx.notify();
            return;
        }
        // Show the finding that was just added, whatever the list was filtered to.
        self.findings.ui.filter = Filter::All;
        self.findings.ui.severities.clear();
        self.findings.ui.project = self
            .findings
            .store
            .get(id)
            .map(|finding| finding_project_id(finding).to_owned());
        self.findings
            .ui
            .search
            .update(cx, |editor, cx| editor.set_text("", cx));
        let message = if count == 1 {
            "Added to Findings".to_string()
        } else {
            rust_i18n::t!("ui.feedback.findings_requests", count = count.to_string()).to_string()
        };
        self.delivered(FINDINGS, message, cx);
        let hash = self.findings.store.get(id).unwrap().evidence[first].reference_id();
        if let Some(notice) = self.transient.as_mut() {
            notice.destination = Some(super::super::DeliveryTarget::Finding(id, hash));
        }
        cx.notify();
    }
    pub(in crate::app) fn open_delivered_evidence(
        &mut self,
        id: u64,
        hash: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self
            .findings
            .store
            .get(id)
            .and_then(|f| f.evidence.iter().position(|e| e.reference_id() == hash))
        else {
            return;
        };
        self.select_finding(id, cx);
        if self.findings.selected != Some(id) {
            return;
        }
        self.findings.ui.filter = Filter::All;
        self.findings.ui.project = self
            .findings
            .store
            .get(id)
            .map(|finding| finding_project_id(finding).to_owned());
        self.findings.ui.severities.clear();
        self.findings
            .ui
            .search
            .update(cx, |editor, cx| editor.set_text("", cx));
        self.findings.ui.index = index;
        self.findings.tab = FindingsTab::Evidence;
        self.findings.ui.detail_open = true;
        self.ensure_evidence_pane(cx);
        self.findings.ui.pane.message.side =
            if self.shown_evidence().is_some_and(|e| e.request.is_empty()) {
                super::super::Pane::Response
            } else {
                super::super::Pane::Request
            };
        self.restore_focus = Some(self.findings.ui.detail_focus.clone());
        cx.notify();
    }
    pub fn scan_traffic_into_findings(&mut self, cx: &mut Context<Self>) {
        if !self.can_change_findings(cx) {
            return;
        }
        let notes = self.run_passive_scan(None);
        if notes.is_empty() {
            self.notify_user("Passive scan found nothing to add", cx);
            return;
        }
        let now = crate::logger::now_ms();
        let mut added = 0;
        for note in notes {
            if self.findings.store.findings.iter().any(|finding| {
                finding.title == note.title
                    && finding.project.as_ref().is_some_and(|project| {
                        project.id == self.current_project.id().unwrap_or("temporary")
                    })
            }) {
                continue;
            }
            self.findings.store.add(
                Finding {
                    project: Some(self.current_finding_project()),
                    title: note.title,
                    severity: note.severity,
                    status: Status::Open,
                    description: note.detail,
                    author: crate::finding::PASSIVE_SCAN.into(),
                    ..Default::default()
                },
                now,
            );
            added += 1;
        }
        if !self.save_findings_with_feedback(cx) {
            cx.notify();
            return;
        }
        self.notify_user(
            rust_i18n::t!(
                "ui.feedback.scan_added",
                p0 = added.to_string(),
                p1 = if added == 1 { "" } else { "s" }
            )
            .to_string(),
            cx,
        );
        cx.notify();
    }
    pub fn clear_findings_filter(&mut self, cx: &mut Context<Self>) {
        self.findings.ui.filter = Filter::All;
        self.findings.ui.severities.clear();
        self.findings.ui.project = Some(self.current_finding_project().id);
        self.findings
            .ui
            .search
            .update(cx, |editor, cx| editor.set_text("", cx));
        cx.notify();
    }
    pub(super) fn selected_finding(&self) -> Option<&Finding> {
        self.findings.selected.and_then(|id| {
            self.findings
                .ui
                .new_draft
                .as_ref()
                .filter(|draft| draft.id == id)
                .or_else(|| self.findings.store.get(id))
        })
    }
    pub(in crate::app) fn ensure_editors(&mut self, cx: &mut Context<Self>) {
        let Some(finding) = self.selected_finding().cloned() else {
            self.findings.editor = None;
            return;
        };
        if self.findings.editor.as_ref().map(|e| e.id) == Some(finding.id) {
            return;
        }
        self.reset_document_save(super::super::document_view::DocumentKind::Finding);
        let title = cx.new(|cx| {
            let mut editor = Editor::single_line(cx)
                .placeholder("Title")
                .ui_font(true)
                .value(finding.title, cx);
            editor.bold = true;
            editor
        });
        let description = cx.new(|cx| {
            Editor::prose(finding.description, cx)
                .context_menu(false)
                .placeholder("What the issue is and why it matters")
                .ui_font(true)
                .context("MarkdownField")
        });
        let extensions = self.findings.ui.markdown_extensions.clone();
        let document = cx.new(|cx| {
            super::super::markdown_document::MarkdownDocument::new(
                super::super::document_view::DocumentKind::Finding,
                description.clone(),
                Some(title.clone()),
                extensions,
                cx,
            )
        });
        let watches = vec![
            cx.observe(&title, |this, _, cx| {
                this.schedule_document_save(super::super::document_view::DocumentKind::Finding, cx)
            }),
            cx.observe(&description, |this, _, cx| {
                this.schedule_document_save(super::super::document_view::DocumentKind::Finding, cx)
            }),
            cx.subscribe(&document, |this, _, event, cx| match event {
                super::super::markdown_document::DocumentEvent::OpenLink(url) => {
                    this.ask_open_link(url, cx)
                }
            }),
        ];
        self.findings.editor = Some(Editors {
            id: finding.id,
            title,
            description,
            document,
            _watches: watches,
        });
    }
    pub(in crate::app) fn finding_text_dirty(&self, cx: &App) -> bool {
        self.findings
            .editor
            .as_ref()
            .zip(self.selected_finding())
            .is_some_and(|(editors, finding)| {
                editors.title.read(cx).text() != finding.title
                    || editors.description.read(cx).text() != finding.description
            })
    }
    pub(in crate::app) fn check_finding_editor_update(
        &self,
        original: &Finding,
        edited: &Finding,
        cx: &App,
    ) -> Result<(), String> {
        let Some(editors) = self
            .findings
            .editor
            .as_ref()
            .filter(|e| e.id == original.id)
        else {
            return Ok(());
        };
        for (field, editor, saved, incoming) in [
            ("title", &editors.title, &original.title, &edited.title),
            (
                "description",
                &editors.description,
                &original.description,
                &edited.description,
            ),
        ] {
            let draft = editor.read(cx).text();
            if incoming != saved && draft != saved && draft != incoming {
                return Err(format!(
                    "Finding {} has an unsaved {field} in Recon. Save or discard that edit before updating this field.",
                    original.id
                ));
            }
        }
        Ok(())
    }
    pub(in crate::app) fn sync_finding_editors(
        &mut self,
        original: &Finding,
        cx: &mut Context<Self>,
    ) {
        let Some(editors) = self
            .findings
            .editor
            .as_ref()
            .filter(|e| e.id == original.id)
        else {
            return;
        };
        let Some(committed) = self.findings.store.get(original.id) else {
            return;
        };
        // Rebase clean fields without replacing the editor entity or discarding a human draft.
        for (editor, saved, incoming) in [
            (&editors.title, &original.title, &committed.title),
            (
                &editors.description,
                &original.description,
                &committed.description,
            ),
        ] {
            if incoming != saved && editor.read(cx).text() == saved {
                editor.update(cx, |editor, cx| editor.set_text(incoming.clone(), cx));
            }
        }
    }
    pub(super) fn empty_finding_draft(&self, cx: &App) -> bool {
        self.findings.ui.new_draft.as_ref().is_some_and(|draft| {
            let (title, description) = self
                .findings
                .editor
                .as_ref()
                .map(|editors| {
                    (
                        editors.title.read(cx).text().to_owned(),
                        editors.description.read(cx).text().to_owned(),
                    )
                })
                .unwrap_or_else(|| (draft.title.clone(), draft.description.clone()));
            (title.trim().is_empty() || title == draft.title)
                && description.trim().is_empty()
                && draft.evidence.is_empty()
                && draft.status == Status::Open
                && draft.severity == Severity::Medium
        })
    }
    pub fn flush_and_save(&mut self, cx: &mut Context<Self>) -> bool {
        if self.repeater_configuration_dirty(cx) {
            self.report_failure(
                "Save or discard session profile changes before leaving this project",
                cx,
            );
            return false;
        }
        if !self.save_document(super::super::document_view::DocumentKind::Resource, cx)
            || !self.save_document(super::super::document_view::DocumentKind::Finding, cx)
        {
            return false;
        }
        if !self.save_context_note(cx) {
            return false;
        }
        self.save_with_feedback(cx)
    }
    pub fn save_workspace(&mut self, cx: &mut Context<Self>) {
        if self.flush_and_save(cx) {
            self.notify_user("Workspace saved", cx);
        }
    }
    pub(in crate::app) fn commit_finding_edits(&mut self, cx: &mut Context<Self>) -> bool {
        if self.empty_finding_draft(cx) {
            self.discard_finding_edits(cx);
            return true;
        }
        let Some(editors) = &self.findings.editor else {
            return true;
        };
        let title = editors.title.read(cx).text().to_owned();
        let description = editors.description.read(cx).text().to_owned();
        let id = editors.id;
        let Some(original) = self
            .selected_finding()
            .filter(|finding| finding.id == id)
            .cloned()
        else {
            return true;
        };
        let is_new = self.findings.ui.new_draft.is_some();
        if !is_new && original.title == title && original.description == description {
            return if self.findings.ui.save_error.borrow().is_some() {
                self.save_findings_with_feedback(cx)
            } else {
                true
            };
        }
        let mut edited = original.clone();
        let now = crate::logger::now_ms();
        edited.set_title(title, crate::finding::YOU, now);
        edited.set_description(description, crate::finding::YOU, now);
        if self.store_finding(edited, cx).is_ok() {
            self.findings.ui.new_draft = None;
            return true;
        }
        false
    }

    pub fn select_finding(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.findings.selected != Some(id) && self.evidence_draft_has_content(cx) {
            self.report_failure("Add or cancel the evidence you are writing first", cx);
            return;
        }
        if !self.commit_finding_edits(cx) {
            return;
        }
        if self.findings.selected != Some(id) {
            self.end_evidence_draft(cx);
            self.findings.ui.evidence_name = None;
            self.findings.ui.expanded_code.clear();
        }
        self.findings.selected = Some(id);
        self.findings.editor = None;
        self.findings.ui.index = 0;
        cx.notify();
    }
    pub fn new_finding(&mut self, cx: &mut Context<Self>) {
        if !self.can_change_findings(cx) {
            return;
        }
        if !self.commit_finding_edits(cx) {
            return;
        }
        let id = self.findings.store.add(
            Finding {
                project: Some(self.current_finding_project()),
                title: crate::i18n::text("New finding"),
                ..Default::default()
            },
            crate::logger::now_ms(),
        );
        self.findings.ui.previous_selection = self.findings.selected;
        self.findings.ui.new_draft = self.findings.store.get(id).cloned();
        self.findings.store.remove(id);
        self.findings.selected = Some(id);
        self.findings.editor = None;
        self.findings.ui.index = 0;
        self.findings.ui.detail_open = true;
        self.findings.tab = FindingsTab::Details;
        self.findings.ui.expanded_code.clear();
        self.ensure_editors(cx);
        self.restore_focus = self
            .findings
            .editor
            .as_ref()
            .map(|editors| editors.title.read(cx).focus_handle.clone());
        cx.notify();
    }
    pub fn delete_finding(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(index) = self
            .findings
            .store
            .findings
            .iter()
            .position(|finding| finding.id == id)
        else {
            return;
        };
        let neighbours = visible_findings(
            &self.findings.store.findings,
            self.findings.ui.filter,
            self.findings.ui.search.read(cx).text(),
            &self.findings.ui.severities,
            self.findings.ui.project.as_deref(),
        );
        let adjacent = neighbours
            .iter()
            .position(|finding| finding.id == id)
            .and_then(|row| {
                row.checked_sub(1)
                    .and_then(|previous| neighbours.get(previous))
                    .or_else(|| neighbours.get(row + 1))
                    .map(|finding| finding.id)
            });
        if !self.commit_finding_edits(cx) {
            return;
        }
        self.findings.ui.undo = Some(FindingsUndo::Finding {
            finding: self.findings.store.findings[index].clone(),
            index,
        });
        self.findings.store.remove(id);
        if self.findings.selected == Some(id) {
            self.end_evidence_draft(cx);
            self.findings.ui.evidence_name = None;
            self.findings.selected = adjacent;
            self.findings.editor = None;
            self.findings.ui.index = 0;
            self.findings.tab = FindingsTab::Details;
            self.findings.ui.expanded_code.clear();
            self.restore_focus = Some(self.findings.ui.list_focus.clone());
        }
        self.deleted("Finding deleted", crate::app::Undo::Finding, cx);
        self.save_findings_with_feedback(cx);
        cx.notify();
    }
    pub(in crate::app) fn undo_finding_change(&mut self, cx: &mut Context<Self>) {
        if !self.commit_finding_edits(cx) {
            return;
        }
        let Some(change) = self.findings.ui.undo.take() else {
            return;
        };
        let restored = match change {
            FindingsUndo::Finding { finding, index } => {
                let id = finding.id;
                if self.findings.store.get(id).is_some() {
                    self.report_failure("This finding already exists; it was not replaced", cx);
                    return;
                }
                self.findings.store.next_id = self.findings.store.next_id.max(id + 1);
                self.findings
                    .store
                    .findings
                    .insert(index.min(self.findings.store.len()), finding);
                self.findings.ui.index = 0;
                id
            }
            FindingsUndo::Evidence {
                finding_id,
                evidence,
                index,
            } => {
                let Some(finding) = self.findings.store.get_mut(finding_id) else {
                    self.report_failure(
                        "The finding no longer exists; its evidence was not restored",
                        cx,
                    );
                    return;
                };
                let index = if let Some(existing) = finding
                    .evidence
                    .iter()
                    .position(|held| held.hash == evidence.hash)
                {
                    existing
                } else {
                    let index = index.min(finding.evidence.len());
                    finding.evidence.insert(index, evidence);
                    finding.record(
                        crate::finding::YOU,
                        "Evidence restored",
                        crate::logger::now_ms(),
                    );
                    index
                };
                self.findings.ui.index = index;
                finding_id
            }
        };
        self.findings.selected = Some(restored);
        self.findings.editor = None;
        self.save_findings_with_feedback(cx);
        self.ensure_evidence_pane(cx);
        cx.notify();
    }
    pub fn set_finding_severity(&mut self, id: u64, severity: Severity, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.findings.ui.new_draft
            && draft.id == id
        {
            draft.severity = severity;
            cx.notify();
            return;
        }
        if let Some(mut finding) = self.findings.store.get(id).cloned()
            && finding.set_severity(severity, crate::finding::YOU, crate::logger::now_ms())
        {
            let _ = self.store_finding(finding, cx);
            cx.notify();
        }
    }

    pub fn set_finding_status(&mut self, id: u64, status: Status, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.findings.ui.new_draft
            && draft.id == id
        {
            draft.status = status;
            cx.notify();
            return;
        }
        if let Some(mut finding) = self.findings.store.get(id).cloned()
            && finding.set_status(status, crate::finding::YOU, crate::logger::now_ms())
        {
            let _ = self.store_finding(finding, cx);
            cx.notify();
        }
    }

    pub fn export_findings_report(&mut self, cx: &mut Context<Self>) {
        if !self.commit_finding_edits(cx) {
            return;
        }
        let title = match &self.current_project {
            crate::project::ActiveProject::Disk(meta) => format!("{} — findings", meta.name),
            crate::project::ActiveProject::Temporary => "Recon findings".to_string(),
        };
        // The catalogue is shared by every project; a project's report holds only its own findings.
        let owner = self.current_project.id().unwrap_or("temporary");
        let findings: Vec<_> = self
            .findings
            .store
            .findings
            .iter()
            .filter(|finding| crate::app::findings_view::finding_project_id(finding) == owner)
            .cloned()
            .collect();
        let report = crate::finding::markdown_report(
            &findings,
            &title,
            &self.findings.store.redactions,
            &crate::logger::local_clock(crate::logger::now_ms()),
        );
        if let Some(dir) = self.current_project.dir() {
            let path = dir.join("findings-report.md");
            match crate::paths::write_atomically(&path, &report) {
                Ok(()) => self.wrote_file(
                    rust_i18n::t!(
                        "ui.feedback.report_written",
                        p0 = path.display().to_string()
                    )
                    .to_string(),
                    path,
                    cx,
                ),
                Err(error) => self.report_failure(
                    rust_i18n::t!("ui.feedback.report_write_error", error = error.to_string())
                        .to_string(),
                    cx,
                ),
            }
        } else {
            // A temporary project has no folder: hand the report over on the clipboard.
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(report.clone()));
            self.notify_user(
                "Report copied to the clipboard. Open a project to save it to disk",
                cx,
            );
        }
        self.findings.report = Some(report.into());
        cx.notify();
    }
}
