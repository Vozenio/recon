use super::*;

impl Tools {
    pub(super) async fn send(&self, arguments: &Value) -> Result<String, String> {
        let request = arg(arguments, "request")?.to_string();
        let sent = match self
            .bridge
            .send(request, target(arguments), self.client_name())
            .await
        {
            Ok(sent) => sent,
            Err(error) => return Err(error),
        };
        if !sent.error.is_empty() {
            return Err(ToolFailure::new(
                "send_failed",
                format!("id {}: {}", sent.id, sent.error),
                None,
                false,
                Some(sent.id),
            )
            .encode());
        }
        Ok(sent_json(&sent).to_string())
    }
    pub(super) async fn history(&self, arguments: &Value) -> Result<String, String> {
        let filter = arguments
            .get("filter")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let count = arguments.get("count").and_then(Value::as_u64).unwrap_or(50) as usize;
        let offset = arguments.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
        let query = crate::query::Query::parse(&filter)
            .map_err(|error| format!("`filter` is not a valid query: {error}"))?;
        // One row more than asked for says whether another page exists.
        let mut rows = self.bridge.history(count + 1, offset, query).await?;
        let more = rows.len() > count;
        rows.truncate(count);
        let rows: Vec<Value> = rows
            .iter()
            .map(|row| {
                json!({
                    "id": row.id,
                    "tool": row.tool.label(),
                    "client": row.client,
                    "method": row.method,
                    "host": row.host,
                    "target": row.target,
                    "status": row.status,
                    "failed": row.failed,
                    "bytes": row.bytes,
                    "millis": row.millis,
                })
            })
            .collect();
        let next = more.then_some(offset + rows.len());
        Ok(json!({ "exchanges": rows, "offset": offset, "next_offset": next }).to_string())
    }
    pub(super) async fn exchange(&self, arguments: &Value) -> Result<String, String> {
        let id = number(arguments, "id")?;
        let (request, response) = self.bridge.exchange(id).await?.ok_or_else(|| {
            ToolFailure::new(
                "not_found",
                format!("No exchange with id {id}"),
                Some(false),
                false,
                Some(id),
            )
            .encode()
        })?;
        Ok(crate::mcp::read::http(id, &request, &response, arguments)
            .map_err(invalid_read)?
            .to_string())
    }
    pub(super) async fn new_tab(&self, arguments: &Value) -> Result<String, String> {
        let request = arg(arguments, "request")?.to_string();
        let send = arguments
            .get("send")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let created = self
            .bridge
            .new_repeater_tab(request, send, target(arguments), self.client_name())
            .await?;
        let mut out = json!({ "number": created.id });
        if let Some(sent) = created.sent {
            if !sent.error.is_empty() {
                return Err(ToolFailure::new(
                    "send_failed",
                    format!(
                        "Tab {} opened, but the send failed — id {}: {}",
                        created.id, sent.id, sent.error
                    ),
                    None,
                    false,
                    Some(sent.id),
                )
                .encode());
            }
            out["sent"] = sent_json(&sent);
        }
        Ok(out.to_string())
    }
    pub(super) async fn list_tabs(&self, arguments: &Value) -> Result<String, String> {
        let tabs = self.bridge.list_tabs().await?;
        let rows: Vec<Value> = tabs
            .iter()
            .map(|tab| {
                json!({
                    "number": tab.id,
                    "name": tab.name,
                    "request_line": tab.request_line,
                    "host": tab.host,
                })
            })
            .collect();
        Ok(paged("tabs", rows, arguments).to_string())
    }
    pub(super) async fn get_tab(&self, arguments: &Value) -> Result<String, String> {
        let id = number(arguments, "number")? as usize;
        let detail = self.bridge.get_tab(id).await?.ok_or_else(|| {
            ToolFailure::new(
                "not_found",
                format!("No Repeater tab numbered {id}"),
                Some(false),
                false,
                None,
            )
            .encode()
        })?;
        let mut value = crate::mcp::read::fields(json!({"number":detail.id,"name":detail.name,"request":detail.request,"response":detail.response,"status":detail.status}), &["request","response"], arguments).map_err(invalid_read)?;
        value["response_relation"] = "previous_send_or_unknown".into();
        Ok(value.to_string())
    }
    pub(super) async fn send_batch(&self, arguments: &Value) -> Result<String, String> {
        let requests = string_list(arguments, "requests")?;
        if requests.is_empty() {
            return Err("`requests` must not be empty".to_string());
        }
        let results = self
            .bridge
            .send_requests(requests, target(arguments), self.client_name())
            .await?;
        let rows: Vec<Value> = results
            .iter()
            .map(|result| match result {
                Ok(sent) if sent.error.is_empty() => json!({
                    "id": sent.id,
                    "status": sent.status,
                    "body_bytes": sent.bytes,
                    "millis": sent.millis,
                }),
                Ok(sent) => {
                    let mut value =
                        ToolFailure::new("send_failed", &sent.error, None, false, Some(sent.id))
                            .value();
                    value["id"] = sent.id.into();
                    value["error"] = sent.error.clone().into();
                    value
                }
                Err(error) => {
                    let failure = ToolFailure::from_error(error, false);
                    let mut value = failure.clone().value();
                    value["error"] = failure.message.into();
                    value
                }
            })
            .collect();
        let failed = rows.iter().filter(|row| row.get("error").is_some()).count();
        Ok(
            json!({ "results": rows, "completed": rows.len() - failed, "failed": failed })
                .to_string(),
        )
    }
    pub(super) async fn import_har(&self, arguments: &Value) -> Result<String, String> {
        let text = arg(arguments, "har")?.to_string();
        let added = self.bridge.import_har(text).await?;
        Ok(json!({ "imported": added }).to_string())
    }
    pub(super) async fn status(&self) -> Result<String, String> {
        let s = self.bridge.status().await?;
        Ok(json!({
            "project": s.project,
            "project_id": s.project_id,
            "scope": s.scope,
            "proxy_listening": s.proxy_listening,
            "proxy": s.proxy,
            "history": s.history,
            "findings": s.findings,
            "canaries": s.canaries,
            "pending_approvals": s.pending_approvals,
        })
        .to_string())
    }
}
