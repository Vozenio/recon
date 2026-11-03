use super::*;
use crate::mcp::failure::ToolFailure;

impl Workspace {
    pub(super) fn agent_get_finding(
        &self,
        id: u64,
    ) -> Result<crate::mcp::bridge::FindingDetail, String> {
        self.findings_ready()?;
        let finding = self
            .findings
            .store
            .get(id)
            .ok_or_else(|| format!("No finding with id {id}"))?;
        let target = finding.reference();
        let project = target.project.as_str();
        Ok(crate::mcp::bridge::FindingDetail {
            uri: target.uri(),
            project_id: project.into(),
            project: self.finding_project_name(finding),
            id: finding.id,
            title: finding.title.clone(),
            severity: finding.severity.label().to_string(),
            status: finding.status.label().to_string(),
            description: finding.description.clone(),
            evidence: finding
                .evidence
                .iter()
                .map(|item| crate::mcp::bridge::EvidenceInfo {
                    reference: crate::finding::FindingReference { evidence: Some(item.reference_id()), ..target.clone() }.uri(),
                    hash: item.hash.clone(),
                    sizes: serde_json::json!({"request":item.request.len(), "response":item.response.len()}),
                    label: item.label.clone(),
                    host: item.host.clone(),
                    at: item.at,
                    intact: item.intact(),
                    source: item.source.clone(),
                    kind: item.shown_kind().label().to_lowercase(),
                    path: item.path.clone(),
                    lines: item.lines.clone(),
                    language: item.language.clone(),
                })
                .collect(),
            created: finding.created,
            updated: finding.updated,
        })
    }
    pub(super) fn agent_read_finding(
        &self,
        id: u64,
        reference: Option<&str>,
    ) -> Result<serde_json::Value, String> {
        use crate::finding::FindingReference;
        let project = self.current_project.id().unwrap_or("temporary");
        let mut target = match reference {
            Some(uri) => FindingReference::parse(uri)?,
            None => FindingReference {
                project: project.into(),
                id,
                evidence: None,
            },
        };
        self.findings_ready()?;
        let finding = (if reference.is_some() {
            self.findings.store.findings.iter().find(|finding| {
                let held = finding.reference();
                held.project == target.project && held.id == target.id
            })
        } else {
            self.findings.store.get(id)
        })
        .ok_or_else(|| {
            ToolFailure::new(
                "finding_not_found",
                format!("No finding at {}; it may have been deleted", target.uri()),
                Some(false),
                false,
                None,
            )
            .encode()
        })?;
        if reference.is_none() {
            target = finding.reference();
        }
        let root = FindingReference {
            evidence: None,
            ..target.clone()
        }
        .uri();
        let mut value = if let Some(hash) = &target.evidence {
            let evidence = finding.evidence.iter().find(|item| &item.reference_id() == hash).ok_or_else(|| {
                ToolFailure::new("evidence_not_found", "This evidence was removed; read the finding summary for its current evidence references", Some(false), false, None).encode()
            })?;
            serde_json::json!({"finding_id":finding.id, "finding_uri":root, "label":evidence.label, "host":evidence.host, "at":evidence.at, "hash":evidence.hash, "intact":evidence.intact(), "source":evidence.source, "kind":evidence.shown_kind().label().to_lowercase(), "path":evidence.path, "lines":evidence.lines, "language":evidence.language, "request":evidence.request, "response":evidence.response})
        } else {
            serde_json::to_value(self.agent_get_finding(finding.id)?)
                .map_err(|error| error.to_string())?
        };
        value["uri"] = target.uri().into();
        value["project_id"] = finding.reference().project.into();
        value["project"] = self.finding_project_name(finding).into();
        value["updated"] = finding.updated.into();
        Ok(value)
    }
    pub(super) fn agent_update_finding(
        &mut self,
        id: u64,
        patch: crate::mcp::bridge::FindingPatch,
        client: &str,
        cx: &mut Context<Self>,
    ) -> Result<crate::mcp::bridge::FindingDetail, String> {
        self.findings_ready()?;
        let original = self
            .findings
            .store
            .get(id)
            .cloned()
            .ok_or_else(|| format!("No finding with id {id}"))?;
        let severity = patch
            .severity
            .as_deref()
            .map(crate::finding::Severity::parse)
            .transpose()?;
        let status = patch
            .status
            .as_deref()
            .map(crate::finding::Status::parse)
            .transpose()?;
        let title = match patch.title {
            Some(title) if title.trim().is_empty() => {
                return Err("A finding needs a title".to_string());
            }
            other => other,
        };
        let mut evidence: Vec<_> = patch
            .evidence
            .into_iter()
            .map(|input| input.capture(client, crate::logger::now_ms()))
            .collect::<Result<_, _>>()?;
        let recorded = match patch.exchange_id {
            Some(exchange_id) => Some(
                self.log
                    .get(exchange_id)
                    .map(|entry| {
                        crate::finding::Evidence::capture(
                            format!("{} {}", entry.method, self.hide_credentials(&entry.target)),
                            entry.host.clone(),
                            // Agents read evidence back, so keep credential references unresolved.
                            entry.agent_request().to_string(),
                            entry.response.clone(),
                            crate::logger::now_ms(),
                        )
                    })
                    .ok_or_else(|| "No exchange with that id to attach as evidence".to_string())?,
            ),
            None => None,
        };
        evidence.extend(recorded);
        let mut edited = original.clone();
        let finding = &mut edited;
        let now = crate::logger::now_ms();
        if let Some(title) = title {
            finding.set_title(title, client, now);
        }
        if let Some(severity) = severity {
            finding.set_severity(severity, client, now);
        }
        if let Some(status) = status {
            finding.set_status(status, client, now);
        }
        let mut description = patch
            .description
            .unwrap_or_else(|| finding.description.clone());
        if let Some(reproduction) = patch.reproduction {
            description = crate::finding::set_reproduction_section(&description, &reproduction);
        }
        finding.set_description(description, client, now);
        for evidence in evidence {
            finding.attach_evidence(evidence, client, now);
        }
        self.check_finding_editor_update(&original, &edited, cx)?;
        self.store_finding(edited, cx)?;
        self.sync_finding_editors(&original, cx);
        self.pulse_tool(super::FINDINGS, cx);
        cx.notify();
        self.agent_get_finding(id)
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn agent_add_finding(
        &mut self,
        title: String,
        severity: String,
        description: String,
        exchange_id: Option<u64>,
        submitted: Vec<crate::finding::EvidenceInput>,
        client: &str,
        cx: &mut Context<Self>,
    ) -> Result<u64, String> {
        self.findings_ready()?;
        if title.trim().is_empty() {
            return Err("A finding needs a title".into());
        }
        let severity = crate::finding::Severity::parse(&severity)?;
        let mut evidence = exchange_id
            .and_then(|id| self.log.get(id))
            .map(|entry| {
                vec![crate::finding::Evidence::capture(
                    format!("{} {}", entry.method, self.hide_credentials(&entry.target)),
                    entry.host.clone(),
                    // Agents read evidence back, so keep credential references unresolved.
                    entry.agent_request().to_string(),
                    entry.response.clone(),
                    crate::logger::now_ms(),
                )]
            })
            .unwrap_or_default();
        if exchange_id.is_some() && evidence.is_empty() {
            return Err("No exchange with that id to attach as evidence".to_string());
        }
        for input in submitted {
            let item = input.capture(client, crate::logger::now_ms())?;
            if !evidence.iter().any(|held| held.hash == item.hash) {
                evidence.push(item);
            }
        }
        let id = self.findings.store.add(
            crate::finding::Finding {
                project: Some(self.current_finding_project()),
                title,
                severity,
                status: crate::finding::Status::Open,
                description,
                evidence,
                author: client.to_string(),
                ..Default::default()
            },
            crate::logger::now_ms(),
        );
        if let Err(error) = self.save_findings() {
            self.findings.store.remove(id);
            self.report_failure(error.clone(), cx);
            return Err(error);
        }
        self.pulse_tool(super::FINDINGS, cx);
        cx.notify();
        Ok(id)
    }
}
