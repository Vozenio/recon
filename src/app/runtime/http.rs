use super::*;

pub(crate) fn redirected_request(raw: &str, target: &str, status: u16) -> Option<String> {
    let url = http_client::Url::parse(target).ok()?;
    let mut path = url.path().to_string();
    if let Some(query) = url.query() {
        path.push('?');
        path.push_str(query);
    }
    let (method, body) = if matches!(status, 301..=303) {
        ("GET", "")
    } else {
        let first = raw.lines().next().unwrap_or("");
        let method = first.split_whitespace().next().unwrap_or("GET");
        (
            match method {
                "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE" | "OPTIONS" => method,
                _ => "GET",
            },
            split_message(raw).1,
        )
    };
    let mut next = inspect::set_request_line(raw, method, &path);
    if let Some(host) = url.host_str() {
        let authority = match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_string(),
        };
        next = inspect::set_header(&next, "Host", &authority);
    }
    if body.is_empty() {
        let (head, _) = split_message(&next);
        next = inspect::remove_header(head, "content-type");
    }
    Some(inspect::with_content_length(&next))
}
pub(crate) fn resolve_redirect(base: &str, location: &str) -> Option<String> {
    let location = location.trim();
    if location.is_empty() {
        return None;
    }
    http_client::Url::parse(base)
        .ok()?
        .join(location)
        .ok()
        .map(|url| url.to_string())
}
pub(crate) fn status_of(raw: &str) -> Option<u16> {
    let first = raw.lines().next()?;
    if !first.starts_with("HTTP/") {
        return None;
    }
    first.split_whitespace().nth(1)?.parse().ok()
}
pub(crate) fn reason_of(raw: &str) -> Option<&str> {
    let first = raw.lines().next()?;
    if !first.starts_with("HTTP/") {
        return None;
    }
    let mut parts = first.splitn(3, ' ');
    parts.next()?;
    parts.next()?;
    parts.next().map(str::trim).filter(|rest| !rest.is_empty())
}
