use crate::format::split_message as split;
use serde_json::{Value, json};

pub struct Exchange<'a> {
    pub started_at: u64,
    pub time_ms: u64,
    pub url: &'a str,
    pub request: &'a str,
    pub response: &'a str,
}

pub fn export<'a>(exchanges: impl IntoIterator<Item = Exchange<'a>>) -> String {
    let entries: Vec<Value> = exchanges.into_iter().map(entry).collect();
    let doc = json!({
        "log": {
            "version": "1.2",
            "creator": { "name": "Recon", "version": env!("CARGO_PKG_VERSION") },
            "entries": entries,
        }
    });
    serde_json::to_string_pretty(&doc).unwrap_or_else(|_| "{}".to_string())
}

fn entry(exchange: Exchange) -> Value {
    let (req_head, req_body) = split(exchange.request);
    let (resp_head, resp_body) = split(exchange.response);
    let (method, target, http_version) = request_line(req_head);
    let (status, status_text, resp_version) = status_line(resp_head);
    json!({
        "startedDateTime": iso8601(exchange.started_at),
        "time": exchange.time_ms,
        "request": {
            "method": method,
            "url": absolute_url(exchange.url, &target),
            "httpVersion": http_version,
            "headers": headers(req_head),
            "queryString": query_string(&target),
            "cookies": [],
            "headersSize": -1,
            "bodySize": req_body.len(),
            "postData": post_data(req_head, req_body),
        },
        "response": {
            "status": status,
            "statusText": status_text,
            "httpVersion": resp_version,
            "headers": headers(resp_head),
            "cookies": [],
            "content": {
                "size": resp_body.len(),
                "mimeType": header(resp_head, "content-type").unwrap_or_default(),
                "text": resp_body,
            },
            "redirectURL": header(resp_head, "location").unwrap_or_default(),
            "headersSize": -1,
            "bodySize": resp_body.len(),
        },
        "cache": {},
        "timings": { "send": 0, "wait": exchange.time_ms, "receive": 0 },
    })
}

#[derive(Debug, PartialEq)]
pub struct Imported {
    pub url: String,
    pub request: String,
    pub response: String,
    pub started_at: u64,
    pub time_ms: u64,
}

const MAX_IMPORT_ENTRIES: usize = 50_000;

pub fn import(text: &str) -> Result<Vec<Imported>, String> {
    let doc: Value =
        serde_json::from_str(text).map_err(|error| format!("not valid JSON: {error}"))?;
    let entries = doc
        .get("log")
        .and_then(|log| log.get("entries"))
        .and_then(Value::as_array)
        .ok_or_else(|| "this is not a HAR file (no log.entries)".to_string())?;
    let mut out = Vec::new();
    for entry in entries.iter().take(MAX_IMPORT_ENTRIES) {
        let Some(request) = entry.get("request") else {
            continue;
        };
        let url = request
            .get("url")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        out.push(Imported {
            request: raw_request(request, &url),
            response: raw_response(entry.get("response")),
            started_at: parse_iso8601(entry.get("startedDateTime").and_then(Value::as_str)),
            time_ms: entry.get("time").and_then(Value::as_f64).unwrap_or(0.0) as u64,
            url,
        });
    }
    Ok(out)
}

fn raw_request(request: &Value, url: &str) -> String {
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET");
    let version = request
        .get("httpVersion")
        .and_then(Value::as_str)
        .filter(|v| v.starts_with("HTTP"))
        .unwrap_or("HTTP/1.1");
    let target = path_and_query(url);
    let mut out = format!("{method} {target} {version}\r\n");
    let mut has_host = false;
    for (name, value) in json_headers(request) {
        if name.eq_ignore_ascii_case("host") {
            has_host = true;
        }
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    if !has_host && let Some(host) = host_of(url) {
        out.insert_str(
            out.find("\r\n").map(|at| at + 2).unwrap_or(0),
            &format!("Host: {host}\r\n"),
        );
    }
    out.push_str("\r\n");
    if let Some(body) = request
        .get("postData")
        .and_then(|data| data.get("text"))
        .and_then(Value::as_str)
    {
        out.push_str(body);
    }
    out
}
fn raw_response(response: Option<&Value>) -> String {
    let Some(response) = response else {
        return String::new();
    };
    let status = response.get("status").and_then(Value::as_u64).unwrap_or(0);
    if status == 0 {
        return String::new();
    }
    let text = response
        .get("statusText")
        .and_then(Value::as_str)
        .unwrap_or("");
    let version = response
        .get("httpVersion")
        .and_then(Value::as_str)
        .filter(|v| v.starts_with("HTTP"))
        .unwrap_or("HTTP/1.1");
    let content = response.get("content");
    let mut body = content
        .and_then(|content| content.get("text"))
        .and_then(Value::as_str)
        .map(str::to_string);
    if content
        .and_then(|content| content.get("encoding"))
        .and_then(Value::as_str)
        == Some("base64")
        && let Some(decoded) = body.as_deref().and_then(|text| {
            use base64::Engine as _;
            base64::engine::general_purpose::STANDARD.decode(text).ok()
        })
        && let Ok(text) = String::from_utf8(decoded)
    {
        body = Some(text);
    }
    let mut out = format!("{version} {status} {text}\r\n");
    for (name, value) in json_headers(response) {
        // HAR stores the body already decoded, so its encoding and length no longer apply.
        if body.is_some()
            && (name.eq_ignore_ascii_case("content-encoding")
                || name.eq_ignore_ascii_case("transfer-encoding")
                || name.eq_ignore_ascii_case("content-length"))
        {
            continue;
        }
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = &body {
        out.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    out.push_str("\r\n");
    if let Some(body) = body {
        out.push_str(&body);
    }
    out
}
fn json_headers(container: &Value) -> Vec<(String, String)> {
    container
        .get("headers")
        .and_then(Value::as_array)
        .map(|headers| {
            headers
                .iter()
                .filter_map(|header| {
                    let name = header.get("name").and_then(Value::as_str)?;
                    let value = header.get("value").and_then(Value::as_str).unwrap_or("");
                    (!name.starts_with(':')).then(|| (name.to_string(), value.to_string()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn request_line(head: &str) -> (String, String, String) {
    let line = head.lines().next().unwrap_or_default();
    let mut parts = line.split_whitespace();
    (
        parts.next().unwrap_or("GET").to_string(),
        parts.next().unwrap_or("/").to_string(),
        parts.next().unwrap_or("HTTP/1.1").to_string(),
    )
}
fn status_line(head: &str) -> (u16, String, String) {
    let line = head.lines().next().unwrap_or_default();
    let mut parts = line.splitn(3, ' ');
    let version = parts.next().unwrap_or("HTTP/1.1").to_string();
    let status = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let text = parts.next().unwrap_or("").to_string();
    (status, text, version)
}
fn headers(head: &str) -> Value {
    let list: Vec<Value> = crate::format::header_fields(head)
        .map(|(name, value)| json!({ "name": name, "value": value }))
        .collect();
    Value::Array(list)
}
fn header(head: &str, name: &str) -> Option<String> {
    crate::format::header_fields(head)
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.to_string())
}
fn query_string(target: &str) -> Value {
    let Some((_, query)) = target.split_once('?') else {
        return Value::Array(vec![]);
    };
    let list: Vec<Value> = query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            json!({ "name": name, "value": value })
        })
        .collect();
    Value::Array(list)
}
fn post_data(head: &str, body: &str) -> Value {
    if body.is_empty() {
        return Value::Null;
    }
    json!({
        "mimeType": header(head, "content-type").unwrap_or_default(),
        "text": body,
    })
}
fn absolute_url(url: &str, target: &str) -> String {
    if target.starts_with("http://") || target.starts_with("https://") {
        target.to_string()
    } else if !url.is_empty() {
        url.to_string()
    } else {
        target.to_string()
    }
}
fn path_and_query(url: &str) -> String {
    match url.split_once("://") {
        Some((_, rest)) => rest
            .find('/')
            .map(|at| rest[at..].to_string())
            .unwrap_or_else(|| "/".to_string()),
        None => {
            if url.starts_with('/') {
                url.to_string()
            } else {
                "/".to_string()
            }
        }
    }
}
fn host_of(url: &str) -> Option<String> {
    url.split_once("://")
        .map(|(_, rest)| rest.split('/').next().unwrap_or(rest).to_string())
        .filter(|host| !host.is_empty())
}
fn iso8601(millis: u64) -> String {
    jiff::Timestamp::from_millisecond(millis as i64)
        .map(|stamp| stamp.to_string())
        .unwrap_or_else(|_| "1970-01-01T00:00:00Z".to_string())
}
fn parse_iso8601(text: Option<&str>) -> u64 {
    text.and_then(|text| text.parse::<jiff::Timestamp>().ok())
        .map(|stamp| stamp.as_millisecond().max(0) as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_decoded_har_body_drops_the_encoding_and_length_it_no_longer_has() {
        let har = r#"{"log":{"entries":[{"startedDateTime":"2026-01-01T00:00:00Z","time":5,
            "request":{"method":"GET","url":"https://a.test/x","headers":[]},
            "response":{"status":200,"statusText":"OK","httpVersion":"HTTP/1.1",
              "headers":[{"name":"Content-Encoding","value":"gzip"},{"name":"Content-Length","value":"20"}],
              "content":{"text":"aGVsbG8=","encoding":"base64"}}}]}}"#;
        let imported = import(har).unwrap();
        let response = &imported[0].response;
        assert!(
            !response.to_lowercase().contains("content-encoding"),
            "{response}"
        );
        assert!(response.contains("Content-Length: 5\r\n"), "{response}");
        assert!(response.ends_with("\r\n\r\nhello"), "{response}");
    }
}

#[cfg(test)]
mod scale_tests {
    use super::*;

    #[test]
    fn a_large_har_imports_in_bounded_time() {
        let entry = r#"{"startedDateTime":"2026-01-01T00:00:00Z","time":5,"request":{"method":"GET","url":"https://a.test/x?i=N","headers":[{"name":"Accept","value":"*/*"}]},"response":{"status":200,"statusText":"OK","httpVersion":"HTTP/1.1","headers":[],"content":{"text":"hello world hello world"}}}"#;
        let entries = vec![entry; 20_000].join(",");
        let har = format!(r#"{{"log":{{"entries":[{entries}]}}}}"#);
        let started = std::time::Instant::now();
        let imported = import(&har).unwrap();
        assert_eq!(imported.len(), 20_000);
        assert!(
            started.elapsed() < std::time::Duration::from_secs(10),
            "{:?}",
            started.elapsed()
        );
    }
}
