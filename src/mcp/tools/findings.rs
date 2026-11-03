use super::*;

impl Tools {
    pub(super) async fn list_findings(&self, arguments: &Value) -> Result<String, String> {
        let findings = self.bridge.list_findings().await?;
        let rows: Vec<Value> = findings
            .iter()
            .map(|finding| {
                json!({
                    "id": finding.id,
                    "title": finding.title,
                    "project_id": finding.project_id,
                    "project": finding.project,
                    "reference": finding.reference,
                    "severity": finding.severity,
                    "status": finding.status,
                    "evidence": finding.evidence,
                })
            })
            .collect();
        Ok(paged("findings", rows, arguments).to_string())
    }
    pub(super) async fn get_finding(&self, arguments: &Value) -> Result<String, String> {
        let reference = arguments.get("reference").and_then(Value::as_str);
        let (id, evidence) = match reference {
            Some(uri) => {
                let target = crate::finding::FindingReference::parse(uri).map_err(invalid_read)?;
                (target.id, target.evidence.is_some())
            }
            None => (number(arguments, "id")?, false),
        };
        let detail = self
            .bridge
            .read_finding(id, reference.map(str::to_owned))
            .await?;
        if reference.is_some() && arguments.get("id").is_some() {
            let supplied = number(arguments, "id")?;
            let saved_id = detail
                .get(if evidence { "finding_id" } else { "id" })
                .and_then(Value::as_u64);
            if supplied != id && saved_id != Some(supplied) {
                return Err(invalid_read(
                    "id does not match the finding reference".into(),
                ));
            }
        }
        let names = if evidence {
            &["request", "response"][..]
        } else {
            &["description"][..]
        };
        Ok(
            crate::mcp::read::referenced_fields(detail, names, arguments)
                .map_err(invalid_read)?
                .to_string(),
        )
    }
    pub(super) async fn update_finding(&self, arguments: &Value) -> Result<String, String> {
        let id = number(arguments, "id")?;
        let text = |name: &str| {
            arguments
                .get(name)
                .and_then(Value::as_str)
                .map(str::to_string)
        };
        let patch = crate::mcp::bridge::FindingPatch {
            title: text("title"),
            severity: text("severity"),
            description: text("description"),
            reproduction: text("reproduction"),
            exchange_id: arguments.get("exchange_id").and_then(Value::as_u64),
            evidence: evidence_inputs(arguments)?,
            status: text("status"),
        };
        let finding = self
            .bridge
            .update_finding(id, patch, self.client_name())
            .await?;
        let finding = crate::mcp::read::referenced_fields(
            json!(finding),
            &["description"],
            &json!({"part":"full"}),
        )
        .map_err(invalid_read)?;
        Ok(json!({ "id": id, "updated": true, "finding": finding }).to_string())
    }
    pub(super) async fn add_finding(&self, arguments: &Value) -> Result<String, String> {
        let title = arg(arguments, "title")?.to_string();
        let severity = arguments
            .get("severity")
            .and_then(Value::as_str)
            .unwrap_or("medium")
            .to_string();
        let description = arguments
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let exchange_id = arguments.get("exchange_id").and_then(Value::as_u64);
        let id = self
            .bridge
            .add_finding(
                title,
                severity,
                description,
                exchange_id,
                evidence_inputs(arguments)?,
                self.client_name(),
            )
            .await?;
        Ok(json!({ "id": id, "status": "open" }).to_string())
    }
}
