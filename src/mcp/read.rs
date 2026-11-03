//! Bounded reads shared by live exchanges, Repeater tabs and project documents.
use crate::agent_context::{DEFAULT_READ_BYTES, MAX_READ_BYTES, text_page};
use serde_json::{Value, json};

pub const MAX_RESULT_BYTES: usize = 128 * 1024;

fn options(arguments: &Value) -> Result<(&str, usize, usize), String> {
    let part = arguments
        .get("part")
        .and_then(Value::as_str)
        .unwrap_or_else(|| {
            if arguments.get("max_bytes").is_some() {
                "full"
            } else {
                "summary"
            }
        });
    if arguments.get("max_bytes").is_some() && arguments.get("limit").is_some() {
        return Err("Use limit or the legacy max_bytes, not both".into());
    }
    let offset = arguments.get("offset").and_then(Value::as_u64).unwrap_or(0);
    let limit = arguments
        .get("limit")
        .or_else(|| arguments.get("max_bytes"))
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_READ_BYTES as u64);
    let offset = usize::try_from(offset).map_err(|_| "offset is too large")?;
    let limit = usize::try_from(limit).map_err(|_| "limit is too large")?;
    if !(4..=MAX_READ_BYTES).contains(&limit) {
        return Err(format!("limit must be 4–{MAX_READ_BYTES} UTF-8 bytes"));
    }
    if offset != 0 && matches!(part, "summary" | "full") {
        return Err("offset requires an individual text part; use its next_offset".into());
    }
    Ok((part, offset, limit))
}

pub fn http(id: u64, request: &str, response: &str, arguments: &Value) -> Result<Value, String> {
    let uri = format!("recon://exchanges/{id}");
    let value = json!({"id":id, "request":request, "response":response,
        "request_line":request.lines().next().unwrap_or_default().chars().take(512).collect::<String>(),
        "response_line":response.lines().next().unwrap_or_default().chars().take(512).collect::<String>()});
    let mut value = fields(value, &["request", "response"], arguments)?;
    value["uri"] = uri.clone().into();
    value["parts"] =
        json!({"request":format!("{uri}/request"), "response":format!("{uri}/response")});
    if let Some(next) = value["next_offset"].as_u64() {
        let (_, _, limit) = options(arguments)?;
        value["next_uri"] = format!(
            "{uri}/{}?offset={next}&limit={limit}",
            value["part"].as_str().unwrap()
        )
        .into();
    }
    if value["part"] == "full" {
        let (_, _, limit) = options(arguments)?;
        for part in ["request", "response"] {
            if let Some(next) = value["pagination"][part]["next_offset"].as_u64() {
                value["pagination"][part]["next_uri"] =
                    format!("{uri}/{part}?offset={next}&limit={limit}").into();
            }
        }
    }
    Ok(value)
}

pub fn fields(mut value: Value, names: &[&str], arguments: &Value) -> Result<Value, String> {
    let (part, offset, limit) = options(arguments)?;
    if !matches!(part, "summary" | "full") && !names.contains(&part) {
        return Err(format!(
            "part must be summary, full or {}",
            names.join(", ")
        ));
    }
    let mut texts = Vec::new();
    for name in names {
        if let Some(text) = value
            .as_object_mut()
            .and_then(|v| v.remove(*name))
            .and_then(|v| v.as_str().map(str::to_owned))
        {
            value["sizes"][*name] = text.len().into();
            texts.push((*name, text));
        }
    }
    value["part"] = part.into();
    if part == "full" {
        let mut complete = true;
        for (name, text) in texts {
            let mut page = text_page(&text, 0, limit)?;
            value[name] = page.as_object_mut().unwrap().remove("content").unwrap();
            complete &= page["next_offset"].is_null();
            value["pagination"][name] = page;
        }
        value["complete"] = complete.into();
    } else if part != "summary" {
        let text = texts
            .iter()
            .find(|(name, _)| *name == part)
            .map(|(_, text)| text.as_str())
            .unwrap_or_default();
        let page = text_page(text, offset, limit)?;
        value
            .as_object_mut()
            .ok_or("Read result must be an object")?
            .extend(page.as_object().unwrap().clone());
    }
    Ok(value)
}

pub fn referenced_fields(value: Value, names: &[&str], arguments: &Value) -> Result<Value, String> {
    let uri = value["uri"]
        .as_str()
        .ok_or("Missing document URI")?
        .to_owned();
    let mut value = fields(value, names, arguments)?;
    for name in names {
        value["parts"][*name] = format!("{uri}/{name}").into();
    }
    let (_, _, limit) = options(arguments)?;
    if let Some(next) = value["next_offset"].as_u64() {
        value["next_uri"] = format!(
            "{uri}/{}?offset={next}&limit={limit}",
            value["part"].as_str().unwrap()
        )
        .into();
    }
    if value["part"] == "full" {
        for name in names {
            if let Some(next) = value["pagination"][*name]["next_offset"].as_u64() {
                value["pagination"][*name]["next_uri"] =
                    format!("{uri}/{name}?offset={next}&limit={limit}").into();
            }
        }
    }
    Ok(value)
}

pub fn finding_uri(uri: &str) -> Result<Value, String> {
    use crate::finding::FindingReference;
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
    let (reference, part) = if FindingReference::parse(path).is_ok() {
        (path, "summary")
    } else {
        path.rsplit_once('/').ok_or("Invalid finding URI")?
    };
    let target = FindingReference::parse(reference)?;
    let allowed = if target.evidence.is_some() {
        &["summary", "request", "response", "full"][..]
    } else {
        &["summary", "description", "full"][..]
    };
    if !allowed.contains(&part) {
        return Err("Invalid finding part".into());
    }
    let mut arguments = json!({"reference":target.uri(), "part":part});
    insert_cursor(&mut arguments, query, "finding")?;
    options(&arguments)?;
    Ok(arguments)
}

pub fn exchange_uri(uri: &str) -> Result<Value, String> {
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
    let rest = path
        .strip_prefix("recon://exchanges/")
        .ok_or("Invalid exchange URI")?;
    let (id, part) = rest.split_once('/').unwrap_or((rest, "summary"));
    let mut arguments =
        json!({"id":id.parse::<u64>().map_err(|_| "Invalid exchange id")?, "part":part});
    insert_cursor(&mut arguments, query, "exchange")?;
    if !matches!(part, "summary" | "request" | "response" | "full") {
        return Err("Invalid exchange part".into());
    }
    options(&arguments)?;
    Ok(arguments)
}

fn insert_cursor(arguments: &mut Value, query: &str, kind: &str) -> Result<(), String> {
    use crate::agent_context::{CursorError, parse_cursor};
    let cursor = parse_cursor(query).map_err(|error| match error {
        CursorError::UnknownOrRepeated(_) => format!("Unknown or repeated {kind} cursor"),
        _ => format!("Invalid {kind} cursor"),
    })?;
    if let Some(offset) = cursor.offset {
        arguments["offset"] = offset.into();
    }
    if let Some(limit) = cursor.limit {
        arguments["limit"] = limit.into();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_resource_uri_cursors_reject_ambiguous_or_invalid_parameters() {
        for query in [
            "offset=1&offset=2",
            "limit=4&limit=8",
            "unknown=4",
            "offset=",
            "limit=-1",
            "offset=18446744073709551616",
            "limit",
        ] {
            assert!(
                exchange_uri(&format!("recon://exchanges/1/request?{query}")).is_err(),
                "{query}"
            );
            assert!(
                finding_uri(&format!(
                    "recon://projects/p/findings/1/description?{query}"
                ))
                .is_err(),
                "{query}"
            );
            assert!(
                crate::agent_context::parse_read_reference(&format!(
                    "recon://projects/p/context/0123456789abcdef0123456789abcdef/request?{query}"
                ))
                .is_err(),
                "{query}"
            );
        }
        let query = "offset=4&limit=8";
        let exchange = exchange_uri(&format!("recon://exchanges/1/request?{query}")).unwrap();
        let finding = finding_uri(&format!(
            "recon://projects/p/findings/1/description?{query}"
        ))
        .unwrap();
        let (_, context) = crate::agent_context::parse_read_reference(&format!(
            "recon://projects/p/context/0123456789abcdef0123456789abcdef/request?{query}"
        ))
        .unwrap();
        assert_eq!(
            (
                exchange["offset"].as_u64(),
                finding["offset"].as_u64(),
                context.offset
            ),
            (Some(4), Some(4), 4)
        );
        assert_eq!(
            (
                exchange["limit"].as_u64(),
                finding["limit"].as_u64(),
                context.limit
            ),
            (Some(8), Some(8), 8)
        );
    }
    #[test]
    fn large_exchanges_default_to_summary_and_pages_reassemble_exact_utf8_bytes() {
        let response = format!("HTTP/1.1 200 OK\r\n\r\n{}", "中文\0🙂".repeat(10000));
        let summary = http(12, "GET / HTTP/1.1\r\n\r\n", &response, &json!({})).unwrap();
        assert!(summary.get("response").is_none());
        assert_eq!(summary["sizes"]["response"], response.len());
        let mut offset = 0;
        let mut reconstructed = String::new();
        loop {
            let page = http(
                12,
                "",
                &response,
                &json!({"part":"response", "offset":offset, "limit":17}),
            )
            .unwrap();
            assert!(page["content"].as_str().unwrap().len() <= 17);
            reconstructed.push_str(page["content"].as_str().unwrap());
            match page["next_offset"].as_u64() {
                Some(next) => {
                    offset = next;
                    assert_eq!(
                        exchange_uri(page["next_uri"].as_str().unwrap()).unwrap()["offset"],
                        offset
                    );
                }
                None => break,
            }
        }
        assert_eq!(reconstructed, response);
    }
    #[test]
    fn bounded_full_reads_have_independent_cursors_and_validate_inputs() {
        let full = http(
            1,
            "a".repeat(20).as_str(),
            "中中中",
            &json!({"max_bytes":4}),
        )
        .unwrap();
        assert_eq!(full["request"], "aaaa");
        assert_eq!(full["response"], "中");
        assert_eq!(full["pagination"]["response"]["next_offset"], 3);
        assert_eq!(full["complete"], false);
        for args in [
            json!({"limit":MAX_READ_BYTES+1}),
            json!({"part":"full","offset":1}),
            json!({"limit":4,"max_bytes":4}),
            json!({"part":"response","offset":1}),
        ] {
            assert!(http(1, "", "中文", &args).is_err());
        }
        assert!(exchange_uri("recon://exchanges/1/response?offset=1&offset=2").is_err());
    }
}
