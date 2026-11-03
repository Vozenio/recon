use super::*;

impl Tools {
    pub(super) async fn list_intercepted(&self, arguments: &Value) -> Result<String, String> {
        let held = self.bridge.list_held().await?;
        let rows: Vec<Value> = held
            .iter()
            .map(|info| {
                json!({
                    "id": info.id,
                    "direction": info.direction,
                    "host": info.host,
                    "message": crate::mcp::truncate(&info.message),
                })
            })
            .collect();
        Ok(paged("held", rows, arguments).to_string())
    }
    pub(super) async fn resolve_intercepted(&self, arguments: &Value) -> Result<String, String> {
        let id = number(arguments, "id")?;
        let action = arg(arguments, "action")?.trim().to_ascii_lowercase();
        let action = match action.as_str() {
            "drop" => crate::mcp::bridge::HeldAction::Drop,
            "forward" => crate::mcp::bridge::HeldAction::Forward(
                arguments
                    .get("request")
                    .and_then(Value::as_str)
                    .map(str::to_string),
            ),
            other => {
                return Err(format!(
                    "`action` must be \"forward\" or \"drop\", not `{other}`"
                ));
            }
        };
        let message = self.bridge.resolve_held(id, action).await?;
        Ok(json!({ "ok": message }).to_string())
    }
    pub(super) async fn set_intercept(&self, arguments: &Value) -> Result<String, String> {
        let enabled = arguments
            .get("enabled")
            .and_then(Value::as_bool)
            .ok_or_else(|| "`enabled` is required".to_string())?;
        let requests = arguments
            .get("requests")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let responses = arguments
            .get("responses")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let hosts = match arguments.get("hosts") {
            None | Some(Value::Null) => None,
            Some(Value::Array(_)) => Some(string_list(arguments, "hosts")?),
            Some(_) => return Err("`hosts` must be an array of strings".to_string()),
        };
        let rules = self
            .bridge
            .set_intercept(enabled, requests, responses, hosts)
            .await?;
        Ok(json!({
            "enabled": rules.enabled,
            "requests": rules.requests,
            "responses": rules.responses,
            "hosts": rules.hosts,
        })
        .to_string())
    }
    pub(super) async fn websocket_send(&self, arguments: &Value) -> Result<String, String> {
        let url = arg(arguments, "url")?.to_string();
        let messages = match arguments.get("messages") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(_)) => string_list(arguments, "messages")?,
            Some(_) => return Err("`messages` must be an array of strings".to_string()),
        };
        let messages = messages
            .into_iter()
            .map(|text| (crate::websocket::Opcode::Text, text.into_bytes()))
            .collect();
        let transcript = self
            .bridge
            .websocket(url, messages, self.client_name())
            .await?;
        let rows: Vec<Value> = transcript
            .messages
            .iter()
            .map(|(sent, message)| {
                json!({
                    "from": if *sent { "client" } else { "server" },
                    "type": message.opcode.label(),
                    "text": crate::mcp::truncate(&message.text()),
                })
            })
            .collect();
        Ok(json!({
            "response": transcript.response.lines().next().unwrap_or_default(),
            "messages": rows,
            "ended": transcript.ended,
        })
        .to_string())
    }
}
