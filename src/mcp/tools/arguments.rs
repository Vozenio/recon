use super::*;

pub(super) fn evidence_inputs(
    arguments: &Value,
) -> Result<Vec<crate::finding::EvidenceInput>, String> {
    let evidence: Vec<crate::finding::EvidenceInput> = arguments
        .get("evidence")
        .map(|value| serde_json::from_value(value.clone()))
        .transpose()
        .map_err(|error| format!("Invalid evidence: {error}"))?
        .unwrap_or_default();
    for item in &evidence {
        item.validate()?;
    }
    Ok(evidence)
}
pub(super) fn context_read(arguments: &Value) -> Result<crate::agent_context::ContextRead, String> {
    use crate::agent_context::{ContextRead, ReadPart};
    let mut read = ContextRead::default();
    if let Some(part) = arguments.get("part").and_then(Value::as_str) {
        read.part = ReadPart::parse(part)?;
    }
    if arguments
        .get("offset")
        .is_some_and(|value| !value.is_null())
    {
        read.offset = usize::try_from(number(arguments, "offset")?)
            .map_err(|_| "Context offset is too large")?;
    }
    if arguments.get("limit").is_some_and(|value| !value.is_null()) {
        read.limit = usize::try_from(number(arguments, "limit")?)
            .map_err(|_| "Context limit is too large")?;
    }
    read.validate()?;
    Ok(read)
}
pub(super) fn arg<'a>(arguments: &'a Value, name: &str) -> Result<&'a str, String> {
    match arguments.get(name) {
        Some(Value::String(text)) => Ok(text),
        Some(_) => Err(format!("`{name}` must be a string")),
        None => Err(format!("`{name}` is required")),
    }
}
pub(super) fn number(arguments: &Value, name: &str) -> Result<u64, String> {
    match arguments.get(name) {
        Some(Value::Number(value)) => value
            .as_u64()
            .ok_or_else(|| format!("`{name}` must be a whole number")),
        Some(Value::String(text)) => text
            .parse()
            .map_err(|_| format!("`{name}` must be a number")),
        Some(_) => Err(format!("`{name}` must be a number")),
        None => Err(format!("`{name}` is required")),
    }
}
pub(super) fn string_list(arguments: &Value, name: &str) -> Result<Vec<String>, String> {
    match arguments.get(name) {
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| match item {
                Value::String(text) => Ok(text.clone()),
                _ => Err(format!("`{name}` must be a list of strings")),
            })
            .collect(),
        Some(_) => Err(format!("`{name}` must be a list of strings")),
        None => Err(format!("`{name}` is required")),
    }
}
pub(super) fn target(arguments: &Value) -> crate::net::Target {
    crate::net::Target {
        host: arguments
            .get("host")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        port: arguments.get("port").and_then(Value::as_u64).unwrap_or(0) as u16,
        tls: arguments
            .get("tls")
            .and_then(Value::as_bool)
            .unwrap_or(true),
    }
}
