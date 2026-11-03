use super::Workspace;
use super::findings_view::{Editors, FindingsTab, FindingsUi};
use crate::finding::{Evidence, Findings};
use gpui_kit::{Context, SharedString, Window};

/// Findings data and its retained editing/reading state share one workspace lifetime.
pub(super) struct FindingsPanel {
    pub(super) store: Findings,
    pub(super) selected: Option<u64>,
    pub(super) editor: Option<Editors>,
    pub(super) report: Option<SharedString>,
    pub(super) tab: FindingsTab,
    pub(super) ui: FindingsUi,
    /// Captures waiting for the picker, with the host used to name a new finding.
    pub(super) pending_evidence: Option<(Vec<Evidence>, String)>,
}

impl FindingsPanel {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        Self {
            store: Findings::default(),
            selected: None,
            editor: None,
            report: None,
            tab: FindingsTab::Details,
            ui: FindingsUi::new(window, cx),
            pending_evidence: None,
        }
    }
}

impl Workspace {
    /// Commit an edited record without losing the previous record when disk persistence fails.
    pub(super) fn store_finding(
        &mut self,
        edited: crate::finding::Finding,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        self.findings_ready()?;
        let id = edited.id;
        let original = self.findings.store.get(id).cloned();
        if let Some(finding) = self.findings.store.get_mut(id) {
            *finding = edited;
        } else {
            self.findings.store.findings.push(edited);
        }
        if let Err(error) = self.save_findings() {
            if let Some(original) = original {
                *self
                    .findings
                    .store
                    .get_mut(id)
                    .expect("record was just inserted") = original;
            } else {
                self.findings.store.remove(id);
            }
            self.report_failure(error.clone(), cx);
            return Err(error);
        }
        Ok(())
    }
}
