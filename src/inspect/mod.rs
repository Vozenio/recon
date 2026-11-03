use crate::format::parse_header_field as split_header_line;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub value: String,
}
impl Param {
    fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inspection {
    pub query: Vec<Param>,
    pub headers: Vec<Param>,
    pub cookies: Vec<Param>,
    pub body_params: Vec<Param>,
}
fn detect_eol(raw: &str) -> &'static str {
    if raw.contains("\r\n") { "\r\n" } else { "\n" }
}
fn split_head_body(raw: &str) -> (&str, Option<&str>) {
    let pick = crate::format::separator(raw);
    match pick {
        Some((i, n)) => (&raw[..i], Some(&raw[i + n..])),
        None => (raw, None),
    }
}
fn head_lines(head: &str) -> (Vec<&str>, bool) {
    if head.is_empty() {
        return (Vec::new(), false);
    }
    let mut lines: Vec<&str> = head
        .split('\n')
        .map(|l| l.strip_suffix('\r').unwrap_or(l))
        .collect();
    let mut trailing = false;
    if lines.len() > 1 && lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
        trailing = true;
    }
    (lines, trailing)
}
fn rebuild(lines: &[String], trailing: bool, body: Option<&str>, eol: &str) -> String {
    let mut out = lines.join(eol);
    if trailing {
        out.push_str(eol);
    }
    if let Some(b) = body {
        out.push_str(eol);
        out.push_str(eol);
        out.push_str(b);
    }
    out
}

fn header_name_of(line: &str) -> Option<&str> {
    split_header_line(line).map(|(n, _)| n)
}
fn request_target(request_line: &str) -> Option<&str> {
    request_line.split_whitespace().nth(1)
}
fn find_header<'a>(headers: &'a [Param], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case(name))
        .map(|p| p.value.as_str())
}
fn collect_headers(lines: &[&str]) -> Vec<Param> {
    let mut out = Vec::new();
    for line in lines.iter().skip(1) {
        if line.trim().is_empty() {
            continue;
        }
        if let Some((name, value)) = split_header_line(line) {
            if name.is_empty() {
                continue;
            }
            out.push(Param::new(name, value));
        }
    }
    out
}
fn content_type_base(value: &str) -> String {
    value
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}
fn decode_or_raw(s: &str) -> String {
    url_decode(s).unwrap_or_else(|| s.to_string())
}
fn parse_pairs(s: &str) -> Vec<Param> {
    let mut out = Vec::new();
    for pair in s.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = match pair.find('=') {
            Some(i) => (&pair[..i], &pair[i + 1..]),
            None => (pair, ""),
        };
        out.push(Param::new(decode_or_raw(name), decode_or_raw(value)));
    }
    out
}
fn parse_cookies(value: &str) -> Vec<Param> {
    let mut out = Vec::new();
    for part in value.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match part.find('=') {
            Some(i) => out.push(Param::new(part[..i].trim(), part[i + 1..].trim())),
            None => out.push(Param::new(part, "")),
        }
    }
    out
}
pub fn inspect(raw_request: &str) -> Inspection {
    let mut out = Inspection::default();
    let (head, body) = split_head_body(raw_request);
    let (lines, _) = head_lines(head);
    let Some(request_line) = lines.first() else {
        return out;
    };
    if let Some(target) = request_target(request_line)
        && let Some(q) = target.find('?')
    {
        out.query = parse_pairs(&target[q + 1..]);
    }
    out.headers = collect_headers(&lines);
    for cookie in out
        .headers
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case("cookie"))
    {
        out.cookies.extend(parse_cookies(&cookie.value));
    }
    let is_form = find_header(&out.headers, "content-type")
        .map(|v| content_type_base(v) == "application/x-www-form-urlencoded")
        .unwrap_or(false);
    if is_form && let Some(b) = body {
        out.body_params = parse_pairs(b);
    }
    out
}
fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}
pub fn to_curl(raw_request: &str) -> Result<String, String> {
    to_curl_with_target(raw_request, &crate::net::Target::default())
}

/// Export the connection destination independently of the original Host header.
pub fn to_curl_with_target(
    raw_request: &str,
    connection: &crate::net::Target,
) -> Result<String, String> {
    let normalized;
    let raw_request = if crate::wire::request_version(raw_request) == crate::wire::Version::Http2 {
        normalized = crate::format::join_request_cookies(raw_request);
        normalized.as_str()
    } else {
        raw_request
    };
    let (head, body) = split_head_body(raw_request);
    let (lines, _) = head_lines(head);
    let request_line = lines.first().map(|l| l.trim()).unwrap_or("");
    if request_line.is_empty() {
        return Err("empty request: no request line".to_string());
    }
    let mut tokens = request_line.split_whitespace();
    let method = tokens
        .next()
        .ok_or_else(|| "malformed request line: no method".to_string())?;
    let target = tokens
        .next()
        .ok_or_else(|| format!("malformed request line: `{request_line}` has no request target"))?;
    let headers = collect_headers(&lines);
    let lower = target.to_ascii_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        target.to_string()
    } else {
        match find_header(&headers, "host").map(str::trim) {
            Some(host) if !host.is_empty() => format!("https://{host}{target}"),
            _ => {
                return Err(format!(
                    "cannot build URL: request target `{target}` is relative and there is no Host header"
                ));
            }
        }
    };
    let url = if connection.is_set() {
        let mut parsed = crate::net::parse_request(raw_request)?;
        crate::net::retarget(&mut parsed, connection)?;
        parsed.url
    } else {
        url
    };
    let mut cmd = String::from("curl");
    // curl would otherwise expand `[]`/`{}` and normalise dot segments, sending a different request.
    if url.contains(['[', ']', '{', '}']) {
        cmd.push_str(" --globoff");
    }
    if url.contains("/./") || url.contains("/../") || url.ends_with("/..") || url.ends_with("/.") {
        cmd.push_str(" --path-as-is");
    }
    if !method.eq_ignore_ascii_case("GET") || body.is_some_and(|body| !body.is_empty()) {
        cmd.push_str(" -X ");
        if method
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            cmd.push_str(method);
        } else {
            cmd.push_str(&shell_quote(method));
        }
    }
    cmd.push(' ');
    cmd.push_str(&shell_quote(&url));
    for h in &headers {
        if h.name.eq_ignore_ascii_case("content-length")
            || (h.name.eq_ignore_ascii_case("host") && !connection.is_set())
        {
            continue;
        }
        cmd.push_str(" -H ");
        cmd.push_str(&shell_quote(&format!("{}: {}", h.name, h.value)));
    }
    if let Some(b) = body
        && !b.is_empty()
    {
        cmd.push_str(" --data-raw ");
        cmd.push_str(&shell_quote(b));
    }
    Ok(cmd)
}
fn shell_split(input: &str) -> Result<Vec<String>, String> {
    shell_words::split(input).map_err(|_| "the command has an unclosed quote".to_string())
}
pub fn from_curl(command: &str) -> Result<String, String> {
    let mut url: Option<String> = None;
    let mut method: Option<String> = None;
    let mut headers: Vec<(String, String)> = Vec::new();
    let mut data: Vec<String> = Vec::new();
    let mut as_query = false;
    let mut json_body: Option<String> = None;
    let mut user: Option<String> = None;
    let value_of = |token: &str,
                    long: &str,
                    shorts: &[char],
                    tokens: &mut std::iter::Peekable<std::slice::Iter<'_, String>>|
     -> Option<Option<String>> {
        if token == long || shorts.iter().any(|s| token == format!("-{s}")) {
            return Some(tokens.next().map(|s| s.as_str().to_string()));
        }
        if let Some(rest) = token.strip_prefix(&format!("{long}=")) {
            return Some(Some(rest.to_string()));
        }
        for s in shorts {
            if let Some(rest) = token.strip_prefix(&format!("-{s}"))
                && !rest.is_empty()
            {
                return Some(Some(rest.to_string()));
            }
        }
        None
    };
    let owned: Vec<String> = shell_split(command)?;
    let mut it = owned.iter().peekable();
    if it.peek().map(|s| s.as_str()) == Some("curl") {
        it.next();
    }
    while let Some(token) = it.next() {
        let token = token.as_str();
        if let Some(value) = value_of(token, "--request", &['X'], &mut it) {
            method = value;
        } else if let Some(value) = value_of(token, "--header", &['H'], &mut it) {
            if let Some(value) = value
                && let Some((name, val)) = value.split_once(':')
            {
                headers.push((name.trim().to_string(), val.trim().to_string()));
            }
        } else if let Some(value) = value_of(token, "--user-agent", &['A'], &mut it) {
            if let Some(value) = value {
                headers.push(("User-Agent".into(), value));
            }
        } else if let Some(value) = value_of(token, "--cookie", &['b'], &mut it) {
            if let Some(value) = value {
                headers.push(("Cookie".into(), value));
            }
        } else if let Some(value) = value_of(token, "--referer", &['e'], &mut it) {
            if let Some(value) = value {
                headers.push(("Referer".into(), value));
            }
        } else if let Some(value) = value_of(token, "--user", &['u'], &mut it) {
            user = value;
        } else if let Some(value) = value_of(token, "--url", &[], &mut it) {
            url = value;
        } else if token == "--json" {
            if let Some(value) = it.next() {
                json_body = Some(value.clone());
            }
        } else if let Some(value) = value_of(token, "--data-urlencode", &[], &mut it) {
            if let Some(value) = value {
                data.push(match value.split_once('=') {
                    Some((name, val)) => format!("{name}={}", url_encode(val)),
                    None => url_encode(&value),
                });
            }
        } else if let Some(value) = value_of(token, "--data", &['d'], &mut it)
            .or_else(|| value_of(token, "--data-raw", &[], &mut it))
            .or_else(|| value_of(token, "--data-binary", &[], &mut it))
            .or_else(|| value_of(token, "--data-ascii", &[], &mut it))
        {
            if let Some(value) = value {
                data.push(value);
            }
        } else if token == "--get" || token == "-G" {
            as_query = true;
        } else if token == "--head" || token == "-I" {
            method.get_or_insert_with(|| "HEAD".into());
        } else if let Some(rest) = token.strip_prefix("--") {
            if matches!(
                rest,
                "output" | "proxy" | "cacert" | "cert" | "key" | "connect-timeout" | "max-time"
            ) {
                it.next();
            }
        } else if token.starts_with('-') && token.len() >= 2 {
            if matches!(token, "-o" | "-x") {
                it.next();
            }
        } else if !token.is_empty() {
            url = Some(token.to_string());
        }
    }
    let url = url.ok_or_else(|| "no URL in the curl command".to_string())?;
    let with_scheme = if url.contains("://") {
        url.clone()
    } else {
        format!("https://{url}")
    };
    let uri = with_scheme
        .parse::<http_client::Uri>()
        .map_err(|_| format!("`{url}` is not a URL curl could fetch"))?;
    let authority = uri
        .authority()
        .map(|a| a.as_str().to_string())
        .ok_or_else(|| format!("`{url}` has no host"))?;
    let path = if uri.path().is_empty() {
        "/".to_string()
    } else {
        uri.path().to_string()
    };
    let mut query = uri.query().map(str::to_string);
    if as_query && !data.is_empty() {
        let joined = data.join("&");
        query = match query {
            Some(existing) if !existing.is_empty() => Some(format!("{existing}&{joined}")),
            _ => Some(joined),
        };
        data.clear();
    }
    let body = if let Some(json) = &json_body {
        Some(json.clone())
    } else if data.is_empty() {
        None
    } else {
        Some(data.join("&"))
    };
    let method = method.unwrap_or_else(|| {
        if body.is_some() {
            "POST".into()
        } else {
            "GET".into()
        }
    });
    let target = match &query {
        Some(query) => format!("{path}?{query}"),
        None => path,
    };
    let has = |name: &str| {
        headers
            .iter()
            .any(|(existing, _)| existing.eq_ignore_ascii_case(name))
    };
    let mut lines = vec![format!("{method} {target} HTTP/1.1")];
    if !has("host") {
        lines.push(format!("Host: {authority}"));
    }
    for (name, value) in &headers {
        lines.push(format!("{name}: {value}"));
    }
    if let Some(user) = &user
        && !has("authorization")
    {
        lines.push(format!(
            "Authorization: Basic {}",
            base64_encode(user.as_bytes())
        ));
    }
    if json_body.is_some() {
        if !has("content-type") {
            lines.push("Content-Type: application/json".into());
        }
        if !has("accept") {
            lines.push("Accept: application/json".into());
        }
    } else if body.is_some() && !has("content-type") {
        lines.push("Content-Type: application/x-www-form-urlencoded".into());
    }
    let head = lines.join("\n");
    Ok(match body {
        Some(body) => with_content_length(&format!("{head}\n\n{body}")),
        None => format!("{head}\n"),
    })
}
const UNRESERVED: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');
pub fn url_encode(input: &str) -> String {
    percent_encoding::utf8_percent_encode(input, UNRESERVED).to_string()
}
pub fn url_decode(input: &str) -> Option<String> {
    let bytes = input.as_bytes();
    let mut i = 0;
    while let Some(offset) = bytes[i..].iter().position(|&b| b == b'%') {
        let at = i + offset;
        let (Some(hi), Some(lo)) = (bytes.get(at + 1), bytes.get(at + 2)) else {
            return None;
        };
        if !hi.is_ascii_hexdigit() || !lo.is_ascii_hexdigit() {
            return None;
        }
        i = at + 3;
    }
    let plus_is_space = input.replace('+', " ");
    percent_encoding::percent_decode_str(&plus_is_space)
        .decode_utf8()
        .ok()
        .map(std::borrow::Cow::into_owned)
}
use base64::Engine as _;
pub fn base64_encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut normalized = String::with_capacity(input.len());
    let mut padding = 0usize;
    for ch in input.chars() {
        match ch {
            ' ' | '\t' | '\r' | '\n' => continue,
            '=' => {
                padding += 1;
                continue;
            }
            _ if padding > 0 => return None,
            '-' => normalized.push('+'),
            '_' => normalized.push('/'),
            other => normalized.push(other),
        }
    }
    if padding > 2 {
        return None;
    }
    let engine = base64::engine::GeneralPurpose::new(
        &base64::alphabet::STANDARD,
        base64::engine::general_purpose::NO_PAD,
    );
    engine.decode(&normalized).ok()
}
pub fn html_encode(input: &str) -> String {
    // Keep Recon's decimal apostrophe entity while delegating the other escapes.
    html_escape::encode_double_quoted_attribute(input).replace('\'', "&#39;")
}
pub fn html_decode(input: &str) -> String {
    html_escape::decode_html_entities(input).into_owned()
}
fn header_indices(lines: &[String], name: &str) -> Vec<usize> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(1) {
        if header_name_of(line)
            .map(|n| n.eq_ignore_ascii_case(name))
            .unwrap_or(false)
        {
            out.push(i);
        }
    }
    out
}
fn owned_head_lines(head: &str) -> (Vec<String>, bool) {
    let (lines, trailing) = head_lines(head);
    (lines.iter().map(|s| (*s).to_string()).collect(), trailing)
}
pub fn with_content_length(raw_request: &str) -> String {
    let eol = detect_eol(raw_request);
    let (head, body) = split_head_body(raw_request);
    let (mut lines, trailing) = owned_head_lines(head);
    // A chunked message is framed by its chunks; adding a length would send both.
    if !header_indices(&lines, "transfer-encoding").is_empty() {
        return raw_request.to_string();
    }
    let len = body.unwrap_or("").len();
    let found = header_indices(&lines, "content-length");
    if len == 0 {
        if !found.is_empty() {
            let mut kept = Vec::with_capacity(lines.len());
            for (i, line) in lines.into_iter().enumerate() {
                if !found.contains(&i) {
                    kept.push(line);
                }
            }
            lines = kept;
        }
    } else if let Some(&i) = found.first() {
        let name = header_name_of(&lines[i])
            .unwrap_or("Content-Length")
            .to_string();
        lines[i] = format!("{name}: {len}");
        for &j in found.iter().skip(1).rev() {
            lines.remove(j);
        }
    } else {
        lines.push(format!("Content-Length: {len}"));
    }
    rebuild(&lines, trailing, body, eol)
}
pub fn set_header(raw_request: &str, name: &str, value: &str) -> String {
    let eol = detect_eol(raw_request);
    let (head, body) = split_head_body(raw_request);
    let (mut lines, trailing) = owned_head_lines(head);
    let found = header_indices(&lines, name);
    match found.first() {
        Some(&i) => {
            let existing = header_name_of(&lines[i]).unwrap_or(name).to_string();
            lines[i] = format!("{existing}: {value}");
            for &j in found.iter().skip(1).rev() {
                lines.remove(j);
            }
        }
        None => lines.push(format!("{name}: {value}")),
    }
    rebuild(&lines, trailing, body, eol)
}
pub fn change_method(raw_request: &str) -> Result<String, String> {
    let eol = detect_eol(raw_request);
    let (head, body) = split_head_body(raw_request);
    let (mut lines, trailing) = owned_head_lines(head);
    let request_line = lines.first().cloned().ok_or("Request line is missing")?;
    let mut parts = request_line.split_whitespace();
    let method = parts.next().ok_or("Request line is missing a method")?;
    let target = parts.next().ok_or("Request line is missing a target")?;
    let version = parts.next().unwrap_or("HTTP/1.1");
    let is_form = header_value_of(&lines, "content-type")
        .map(content_type_is_form)
        .unwrap_or(false);
    let body_text = body.unwrap_or("");
    let preserves_body = !body_text.trim().is_empty() && !is_form;
    let to_post = method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD");
    let target = target.split('#').next().unwrap_or(target);
    let moves_query_to_body = to_post && !preserves_body;
    let moves_body_to_query = !to_post && !preserves_body && is_form;
    let (target, new_body) = if preserves_body {
        (target.to_string(), body_text.to_string())
    } else {
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let path = if path.is_empty() { "/" } else { path };
        if to_post {
            (path.to_string(), query.to_string())
        } else {
            let query = if query.is_empty() {
                body_text.to_string()
            } else {
                format!("{query}&{body_text}")
            };
            let target = if query.is_empty() {
                path.to_string()
            } else {
                format!("{path}?{query}")
            };
            (target, String::new())
        }
    };
    let method = if to_post { "POST" } else { "GET" };
    lines[0] = format!("{method} {target} {version}");
    if moves_query_to_body {
        match header_indices(&lines, "content-type").first() {
            Some(&at) => {
                let existing = header_name_of(&lines[at])
                    .unwrap_or("Content-Type")
                    .to_string();
                lines[at] = format!("{existing}: application/x-www-form-urlencoded");
            }
            None => lines.push("Content-Type: application/x-www-form-urlencoded".into()),
        }
    } else if moves_body_to_query {
        for at in header_indices(&lines, "content-type").into_iter().rev() {
            lines.remove(at);
        }
    }
    let body = if moves_query_to_body || body.is_some() {
        Some(new_body.as_str())
    } else {
        None
    };
    Ok(with_content_length(&rebuild(&lines, trailing, body, eol)))
}
fn header_value_of<'a>(lines: &'a [String], name: &str) -> Option<&'a str> {
    let at = *header_indices(lines, name).first()?;
    lines[at].split_once(':').map(|(_, value)| value.trim())
}
fn content_type_is_form(value: &str) -> bool {
    value
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .eq_ignore_ascii_case("application/x-www-form-urlencoded")
}
pub fn remove_header(raw_request: &str, name: &str) -> String {
    let eol = detect_eol(raw_request);
    let (head, body) = split_head_body(raw_request);
    let (lines, trailing) = owned_head_lines(head);
    let found = header_indices(&lines, name);
    if found.is_empty() {
        return raw_request.to_string();
    }
    let mut kept = Vec::with_capacity(lines.len());
    for (i, line) in lines.into_iter().enumerate() {
        if !found.contains(&i) {
            kept.push(line);
        }
    }
    rebuild(&kept, trailing, body, eol)
}
fn split_request_line(line: &str) -> Option<(&str, &str, &str)> {
    let line = line.trim();
    let (method, rest) = line.split_once(char::is_whitespace)?;
    let rest = rest.trim_start();
    if method.is_empty() || rest.is_empty() {
        return None;
    }
    match rest.split_once(char::is_whitespace) {
        Some((target, version)) => Some((method, target, version.trim())),
        None => Some((method, rest, "")),
    }
}
fn join_request_line(method: &str, target: &str, version: &str) -> String {
    if version.is_empty() {
        format!("{method} {target}")
    } else {
        format!("{method} {target} {version}")
    }
}
pub fn add_header(raw_request: &str, name: &str, value: &str) -> String {
    let eol = detect_eol(raw_request);
    let (head, body) = split_head_body(raw_request);
    let (mut lines, trailing) = owned_head_lines(head);
    if lines
        .first()
        .and_then(|line| split_request_line(line))
        .is_none()
    {
        return raw_request.to_string();
    }
    lines.push(format!("{name}: {value}"));
    rebuild(&lines, trailing, body, eol)
}
pub fn set_request_line(raw_request: &str, method: &str, target: &str) -> String {
    if method.is_empty() || method.chars().any(char::is_whitespace) {
        return raw_request.to_string();
    }
    let eol = detect_eol(raw_request);
    let (head, body) = split_head_body(raw_request);
    let (mut lines, trailing) = owned_head_lines(head);
    let Some(first) = lines.first().cloned() else {
        return raw_request.to_string();
    };
    let Some((_, _, version)) = split_request_line(&first) else {
        return raw_request.to_string();
    };
    let target = target.trim();
    let target = if target.is_empty() { "/" } else { target };
    lines[0] = join_request_line(method, target, version);
    rebuild(&lines, trailing, body, eol)
}
pub fn request_line(raw_request: &str) -> Option<(String, String)> {
    let (head, _) = split_head_body(raw_request);
    let (lines, _) = head_lines(head);
    let (method, target, _) = split_request_line(lines.first()?)?;
    Some((method.to_string(), target.to_string()))
}
/// Recognizes an HTTP start line for display only; never rewrites the message.
pub(crate) fn is_http_message(raw: &str) -> bool {
    let mut words = raw.lines().next().unwrap_or_default().split_whitespace();
    let Some(first) = words.next() else {
        return false;
    };
    let version = |word: &str| {
        matches!(
            word,
            "HTTP/1.0" | "HTTP/1.1" | "HTTP/2" | "HTTP/2.0" | "HTTP/3"
        )
    };
    if version(first) {
        return words.next().is_some_and(|status| {
            status.len() == 3 && status.bytes().all(|byte| byte.is_ascii_digit())
        });
    }
    first
        .bytes()
        .all(|byte| byte.is_ascii_uppercase() || byte == b'-')
        && words.next().is_some()
        && words.next().is_some_and(version)
        && words.next().is_none()
}
#[cfg(test)]
mod tests;
