//! Reading a request's destination and refusing the ones the proxy must not forward: its own
//! address, malformed heads and keep-alive handling.
use super::*;

pub(super) fn dissect(
    raw: &str,
    secure: Option<&str>,
) -> Result<crate::net::ParsedRequest, String> {
    let (head, _) = split_message(raw);
    let target = head
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .to_string();
    let absolute = target.starts_with("http://") || target.starts_with("https://");
    let owned;
    let raw = match (header_value(raw, "host"), secure) {
        (None, Some(host)) if !absolute => {
            owned = with_host(raw, host);
            owned.as_str()
        }
        _ => raw,
    };
    let mut parsed = parse_request(raw)?;
    if !absolute && secure.is_none() {
        parsed.url = parsed.url.replacen("https://", "http://", 1);
    }
    Ok(parsed)
}
pub(super) fn with_host(raw: &str, host: &str) -> String {
    match raw.split_once('\n') {
        Some((line, rest)) => format!("{line}\nHost: {host}\n{rest}"),
        None => format!("{raw}\r\nHost: {host}\r\n\r\n"),
    }
}
pub(super) fn request_line(head: &[u8]) -> (String, String) {
    let text = String::from_utf8_lossy(head);
    let line = text.lines().next().unwrap_or_default();
    let mut parts = line.split_whitespace();
    (
        parts.next().unwrap_or_default().to_string(),
        parts.next().unwrap_or_default().to_string(),
    )
}
pub(super) fn authority_of(head: &str, secure: Option<&str>) -> String {
    if let Some(host) = secure {
        return host.to_string();
    }
    let (line, _) = split_message(head);
    let target = line.split_whitespace().nth(1).unwrap_or_default();
    if let Some(rest) = target
        .strip_prefix("http://")
        .or_else(|| target.strip_prefix("https://"))
    {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
        if !authority.is_empty() {
            return authority.to_string();
        }
    }
    header_value(head, "host").unwrap_or_default().to_string()
}
pub(super) fn points_at_us(authority: &str, port: u16) -> bool {
    let (host, named) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().ok()),
        None => (authority, None),
    };
    let host = host.trim_matches(['[', ']']).to_ascii_lowercase();
    let host = host.strip_prefix("::ffff:").unwrap_or(&host);
    let loopback = matches!(host, "localhost" | "::1" | "0.0.0.0") || host.starts_with("127.");
    loopback && named == Some(port)
}
pub(super) fn loopback_reason(authority: &str) -> String {
    format!(
        "`{authority}` is this proxy's own address. Forwarding to it would be a loop; \
         send the request to the host you meant instead."
    )
}
pub(super) fn loopback_refusal() -> String {
    let body = "This is Recon's proxy port, not an origin server.";
    format!(
        "HTTP/1.1 421 Misdirected Request\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}
pub(super) fn gateway_refusal(reason: &str) -> String {
    format!(
        "HTTP/1.1 502 Bad Gateway\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{reason}",
        reason.len()
    )
}
pub(super) fn refusal(status: u16, reason: &str) -> Answer {
    let name = match status {
        400 => "Bad Request",
        413 => "Content Too Large",
        421 => "Misdirected Request",
        _ => "Bad Gateway",
    };
    let head = format!(
        "HTTP/1.1 {status} {name}\r\nContent-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n",
        reason.len()
    );
    let text = format!("{head}{reason}");
    Answer {
        wire_bytes: text.clone().into_bytes(),
        log: text,
        notes: Vec::new(),
        status: Some(status),
        bytes: reason.len(),
        error: reason.to_string(),
        tail: None,
        close: true,
    }
}
pub(super) fn connection_tokens(raw: &str) -> Vec<String> {
    header_value(raw, "connection")
        .into_iter()
        .chain(header_value(raw, "proxy-connection"))
        .flat_map(|value| value.split(','))
        .map(|token| token.trim().to_ascii_lowercase())
        .filter(|token| !token.is_empty() && token != "close" && token != "keep-alive")
        .collect()
}
pub(super) fn keeps_alive(head: &str) -> bool {
    let connection = header_value(head, "connection")
        .or_else(|| header_value(head, "proxy-connection"))
        .unwrap_or_default()
        .to_ascii_lowercase();
    if connection.split(',').any(|token| token.trim() == "close") {
        return false;
    }
    let (line, _) = split_message(head);
    let version = line.split_whitespace().nth(2).unwrap_or("HTTP/1.1");
    if version.eq_ignore_ascii_case("HTTP/1.0") {
        return connection
            .split(',')
            .any(|token| token.trim() == "keep-alive");
    }
    true
}
