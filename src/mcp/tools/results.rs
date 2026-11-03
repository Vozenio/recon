use super::*;

pub(super) fn invalid_read(message: String) -> String {
    ToolFailure::new("invalid_arguments", message, Some(false), false, None).encode()
}
pub(super) fn bounded_answer(
    answered: Result<String, String>,
    readonly: bool,
    name: &str,
) -> Result<String, String> {
    match answered {
        Ok(text) if text.len() > crate::mcp::read::MAX_RESULT_BYTES => {
            let exchange_id = matches!(name, "send_request" | "new_repeater_tab" | "get_exchange")
                .then(|| {
                    serde_json::from_str::<Value>(&text).ok().and_then(|value| {
                        value
                            .get("id")
                            .or_else(|| value.get("sent").and_then(|sent| sent.get("id")))
                            .and_then(Value::as_u64)
                    })
                })
                .flatten();
            Err(ToolFailure::new("result_too_large", "The operation finished but its result exceeds the MCP output limit. For reads use summary or a smaller part/limit/count. Do not repeat a write or send; inspect its recorded result in Recon.", Some(true), false, exchange_id).encode())
        }
        Ok(text) => Ok(text),
        Err(error) => {
            let mut failure = ToolFailure::from_error(&error, readonly);
            if failure.message.len() > 4096 {
                let end = crate::codec::utf8_prefix(&failure.message, 4096).len();
                failure.message.truncate(end);
                failure.message.push_str("… [error detail truncated]");
            }
            let mut encoded = failure.clone().encode();
            if encoded.len() > crate::mcp::read::MAX_RESULT_BYTES {
                failure.details.clear();
                failure
                    .details
                    .insert("details_truncated".into(), true.into());
                failure.code = failure.code.chars().take(128).collect();
                encoded = failure.encode();
            }
            Err(encoded)
        }
    }
}
pub(super) fn short(text: &str) -> String {
    let text = text.replace('\n', " ");
    let trimmed = text.trim();
    if trimmed.chars().count() <= 48 {
        return trimmed.to_string();
    }
    format!("{}…", trimmed.chars().take(47).collect::<String>())
}
pub(super) fn summarize_arguments(name: &str, arguments: &Value) -> String {
    let summary = summarize_target(name, arguments);
    if summary.is_empty() {
        return short(&arguments.to_string());
    }
    summary
}
pub(super) fn summarize_target(name: &str, arguments: &Value) -> String {
    let request_summary = || {
        arguments
            .get("request")
            .and_then(Value::as_str)
            .map(|raw| {
                let line = raw.lines().next().unwrap_or_default();
                let mut parts = line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let host = crate::format::header_value(raw, "host").unwrap_or_default();
                if host.is_empty() {
                    format!("{method} {path}")
                } else {
                    format!("{method} {host}{path}")
                }
            })
            .unwrap_or_default()
    };
    match name {
        "manage_tool" => format!(
            "{}{}",
            arguments
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or_default(),
            arguments
                .get("name")
                .and_then(Value::as_str)
                .map(|name| format!(" · {name}"))
                .unwrap_or_default()
        ),
        "send_request" | "new_repeater_tab" | "inspect_request" | "to_curl" => request_summary(),
        "send_requests" => arguments
            .get("requests")
            .and_then(Value::as_array)
            .map(|requests| format!("{} requests", requests.len()))
            .unwrap_or_default(),
        "get_history" => {
            let filter = arguments
                .get("filter")
                .and_then(Value::as_str)
                .unwrap_or("");
            if filter.trim().is_empty() {
                "all".to_string()
            } else {
                short(filter)
            }
        }
        "get_exchange" => arguments
            .get("id")
            .map(|id| format!("#{id}"))
            .unwrap_or_default(),
        "get_repeater_tab" => arguments
            .get("number")
            .map(|number| format!("tab {number}"))
            .unwrap_or_default(),
        "set_scope" => arguments
            .get("hosts")
            .and_then(Value::as_array)
            .map(|hosts| {
                short(
                    &hosts
                        .iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(", "),
                )
            })
            .unwrap_or_default(),
        "get_scope" | "list_repeater_tabs" => String::new(),
        "compare" => "two messages".to_string(),
        _ => arguments
            .get("text")
            .or_else(|| arguments.get("message"))
            .and_then(Value::as_str)
            .map(short)
            .unwrap_or_default(),
    }
}
pub(super) fn activity_failed(name: &str, answered: &Result<String, String>) -> bool {
    answered.is_err()
        || (name == "send_requests"
            && answered.as_ref().is_ok_and(|text| {
                serde_json::from_str::<Value>(text)
                    .ok()
                    .is_some_and(|value| {
                        value
                            .get("results")
                            .and_then(Value::as_array)
                            .is_some_and(|rows| rows.iter().any(|row| row.get("error").is_some()))
                    })
            }))
}
pub(super) fn summarize_result(
    name: &str,
    answered: &Result<String, String>,
) -> (String, Option<u64>) {
    let text = match answered {
        Err(error) => {
            let failure = ToolFailure::from_error(error, false);
            return (short(&failure.message), failure.exchange_id);
        }
        Ok(text) => text,
    };
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    let count = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_array)
            .map(|rows| rows.len())
            .unwrap_or(0)
    };
    match name {
        "send_request" => {
            let id = value.get("id").and_then(Value::as_u64);
            let status = value.get("status").and_then(Value::as_u64);
            (
                status
                    .map(|status| status.to_string())
                    .unwrap_or_else(|| "sent".to_string()),
                id,
            )
        }
        "new_repeater_tab" => {
            let tab = value.get("number").and_then(Value::as_u64);
            let id = value
                .get("sent")
                .and_then(|sent| sent.get("id"))
                .and_then(Value::as_u64);
            (
                tab.map(|tab| format!("tab {tab}"))
                    .unwrap_or_else(|| "opened".to_string()),
                id,
            )
        }
        "send_requests" => {
            let failed = value
                .get("results")
                .and_then(Value::as_array)
                .map_or(0, |rows| {
                    rows.iter().filter(|row| row.get("error").is_some()).count()
                });
            let completed = count("results") - failed;
            (
                if failed > 0 {
                    format!("{completed} completed · {failed} failed")
                } else {
                    format!("{completed} completed")
                },
                None,
            )
        }
        "manage_tool" => (
            value
                .get("action")
                .and_then(Value::as_str)
                .filter(|action| *action != "list")
                .map(|action| {
                    match action {
                        "add" => "Added",
                        "update" => "Updated",
                        "disable" => "Disabled",
                        _ => "Done",
                    }
                    .to_string()
                })
                .unwrap_or_else(|| format!("{} items", count("tools"))),
            None,
        ),
        "get_history" => (format!("{} rows", count("exchanges")), None),
        "list_repeater_tabs" => (format!("{} tabs", count("tabs")), None),
        "compare" => {
            let identical = value
                .get("identical")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            (
                (if identical { "identical" } else { "diff" }).to_string(),
                None,
            )
        }
        _ => ("ok".to_string(), None),
    }
}
pub(super) fn sent_json(sent: &crate::mcp::bridge::Sent) -> Value {
    let head = crate::agent_context::text_page(&sent.head, 0, crate::mcp::bridge::MAX_TOOL_BODY)
        .expect("valid read limit");
    json!({
        "id": sent.id,
        "status": sent.status,
        "head": head["content"],
        "head_truncated": head["truncated"],
        "head_bytes": head["total_bytes"],
        "exchange_uri": format!("recon://exchanges/{}", sent.id),
        "body": sent.body,
        "body_truncated": sent.truncated,
        "body_bytes": sent.bytes,
        "millis": sent.millis,
    })
}
/// One page of a list: the rows under `key` plus `total`, `offset` and `next_offset` (null on
/// the last page), so an agent never has to guess whether it has seen everything.
pub(super) fn paged(key: &str, rows: Vec<Value>, arguments: &Value) -> Value {
    let offset = arguments.get("offset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let limit = arguments.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
    let total = rows.len();
    let items: Vec<Value> = rows.into_iter().skip(offset).take(limit).collect();
    let end = offset + items.len();
    json!({
        key: items,
        "total": total,
        "offset": offset,
        "next_offset": (end < total).then_some(end),
    })
}
