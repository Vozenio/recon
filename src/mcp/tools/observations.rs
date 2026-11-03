use super::*;

impl Tools {
    pub(super) async fn oob_mint(&self, arguments: &Value) -> Result<String, String> {
        let note = arguments
            .get("note")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let token = self.bridge.mint_canary(note).await?;
        Ok(json!({ "token": token }).to_string())
    }
    pub(super) async fn oob_check(&self, arguments: &Value) -> Result<String, String> {
        let token = arg(arguments, "token")?.to_string();
        match self.bridge.check_canary(token).await? {
            None => Err("No canary with that token".to_string()),
            Some(hits) => {
                let rows: Vec<Value> = hits
                    .iter()
                    .map(|hit| {
                        json!({
                            "exchange_id": hit.exchange_id,
                            "host": hit.host,
                            "place": hit.place,
                        })
                    })
                    .collect();
                Ok(json!({ "fired": !rows.is_empty(), "hits": rows }).to_string())
            }
        }
    }
    pub(super) async fn passive_scan(&self, arguments: &Value) -> Result<String, String> {
        let host = arguments
            .get("host")
            .and_then(Value::as_str)
            .filter(|h| !h.trim().is_empty())
            .map(|h| h.trim().to_string());
        let notes = self.bridge.passive_scan(host).await?;
        let rows: Vec<Value> = notes
            .iter()
            .map(|note| {
                json!({
                    "rule": note.rule,
                    "title": note.title,
                    "severity": note.severity.label(),
                    "detail": note.detail,
                })
            })
            .collect();
        Ok(paged("notes", rows, arguments).to_string())
    }
}
