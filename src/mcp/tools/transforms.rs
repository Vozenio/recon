use super::*;

pub(super) fn encode_text(format: &str, text: &str) -> Result<String, String> {
    match format {
        "url" => Ok(inspect::url_encode(text)),
        "base64" => Ok(inspect::base64_encode(text.as_bytes())),
        "html" => Ok(inspect::html_encode(text)),
        other => Err(format!(
            "`format` must be url, base64 or html, not `{other}`"
        )),
    }
}
pub(super) fn decode_text(format: &str, text: &str) -> Result<String, String> {
    match format {
        "url" => inspect::url_decode(text).ok_or_else(|| "Not valid percent-encoding".to_string()),
        "base64" => {
            let bytes =
                inspect::base64_decode(text).ok_or_else(|| "Not valid Base64".to_string())?;
            String::from_utf8(bytes)
                .map_err(|_| "Decoded to bytes that are not valid UTF-8".to_string())
        }
        "html" => Ok(inspect::html_decode(text)),
        other => Err(format!(
            "`format` must be url, base64 or html, not `{other}`"
        )),
    }
}
pub(super) fn format_message(raw: &str) -> String {
    let (head, body) = format::split_message(raw);
    let content_type = format::header_value(raw, "content-type");
    match format::pretty_body(body, content_type) {
        Some(pretty) => format!("{head}\n\n{pretty}"),
        None => raw.to_string(),
    }
}
pub(super) fn inspect_request(raw: &str) -> String {
    let inspection = inspect::inspect(raw);
    let rows = |rows: &[inspect::Param]| -> Vec<Value> {
        rows.iter()
            .map(|row| json!({ "name": row.name, "value": row.value }))
            .collect()
    };
    let (method, target) = inspect::request_line(raw).unwrap_or_default();
    json!({
        "method": method,
        "target": target,
        "query": rows(&inspection.query),
        "cookies": rows(&inspection.cookies),
        "body": rows(&inspection.body_params),
        "headers": rows(&inspection.headers),
    })
    .to_string()
}
pub(super) fn compare(arguments: &Value) -> Result<String, String> {
    let left = arg(arguments, "left")?;
    let right = arg(arguments, "right")?;
    let grain = match arguments
        .get("granularity")
        .and_then(Value::as_str)
        .unwrap_or("words")
    {
        "words" => diff::Granularity::Words,
        "bytes" => diff::Granularity::Bytes,
        other => {
            return Err(format!(
                "`granularity` must be \"words\" or \"bytes\", not {other:?}"
            ));
        }
    };
    let difference = diff::diff(left, right, grain);
    let removed: Vec<&str> = difference
        .removed
        .iter()
        .map(|range| &left[range.clone()])
        .collect();
    let added: Vec<&str> = difference
        .added
        .iter()
        .map(|range| &right[range.clone()])
        .collect();
    Ok(json!({
        "granularity": if matches!(grain, diff::Granularity::Bytes) { "bytes" } else { "words" },
        "identical": difference.removed.is_empty() && difference.added.is_empty(),
        "removed": removed,
        "added": added,
        "left_annotated": annotate(left, &difference.removed, "[-", "-]"),
        "right_annotated": annotate(right, &difference.added, "{+", "+}"),
    })
    .to_string())
}
pub(super) fn annotate(
    text: &str,
    ranges: &[std::ops::Range<usize>],
    open: &str,
    close: &str,
) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pos = 0;
    for range in ranges {
        out.push_str(&text[pos..range.start]);
        out.push_str(open);
        out.push_str(&text[range.clone()]);
        out.push_str(close);
        pos = range.end;
    }
    out.push_str(&text[pos..]);
    out
}
impl Tools {
    pub fn run(name: &str, arguments: &Value) -> Result<String, String> {
        match name {
            "encode_text" => encode_text(arg(arguments, "format")?, arg(arguments, "text")?),
            "decode_text" => decode_text(arg(arguments, "format")?, arg(arguments, "text")?),
            "format_message" => Ok(format_message(arg(arguments, "message")?)),
            "inspect_request" => Ok(inspect_request(arg(arguments, "request")?)),
            "to_curl" => inspect::to_curl(arg(arguments, "request")?),
            "compare" => compare(arguments),
            other => Err(format!("No tool named `{other}`")),
        }
    }
}
