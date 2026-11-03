/// Fields of an HTTP head in source order; malformed lines are ignored.
pub(crate) fn header_fields(head: &str) -> impl Iterator<Item = (&str, &str)> {
    head.lines().skip(1).filter_map(parse_header_field)
}

use std::ops::Range;
pub fn split_message(raw: &str) -> (&str, &str) {
    match separator(raw) {
        Some((at, len)) => (&raw[..at], &raw[at + len..]),
        None => (raw, ""),
    }
}
pub(crate) fn separator(raw: &str) -> Option<(usize, usize)> {
    // The editor types a bare `\n`, so a CRLF message can end its head with `\n\r\n` too.
    [("\r\n\r\n", 4), ("\n\r\n", 3), ("\n\n", 2)]
        .into_iter()
        .filter_map(|(pattern, len)| raw.find(pattern).map(|at| (at, len)))
        .min_by_key(|(at, _)| *at)
}
pub fn replace_head(raw: &str, head: &str) -> String {
    match separator(raw) {
        Some((at, _)) => format!("{head}{}", &raw[at..]),
        None => head.to_string(),
    }
}
pub fn replace_body(raw: &str, body: &str) -> String {
    match separator(raw) {
        Some((at, len)) => format!("{}{body}", &raw[..at + len]),
        None if body.is_empty() => raw.to_string(),
        None => {
            let eol = if raw.contains("\r\n") { "\r\n" } else { "\n" };
            let head = raw.strip_suffix(eol).unwrap_or(raw);
            format!("{head}{eol}{eol}{body}")
        }
    }
}
pub fn header_value<'a>(raw: &'a str, name: &str) -> Option<&'a str> {
    let (head, _) = split_message(raw);
    let mut lines = head.split('\n');
    let first = lines.next()?;
    if first_line_kind(strip_cr(first)) == LineKind::Body
        && let Some(v) = match_header(first, name)
    {
        return Some(v);
    }
    for line in lines {
        if let Some(v) = match_header(line, name) {
            return Some(v);
        }
    }
    None
}
pub(crate) fn parse_header_field(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once(':')?;
    Some((name.trim(), value.trim()))
}
fn match_header<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (key, value) = parse_header_field(line)?;
    key.eq_ignore_ascii_case(name.trim()).then_some(value)
}

/// RFC 9113 §8.2.3: join split Cookie fields before leaving an HTTP/2 context.
/// Callers choose the conversion boundary; captured messages remain unchanged.
pub fn join_request_cookies(raw: &str) -> String {
    let (head, _) = split_message(raw);
    let cookies: Vec<_> = head
        .lines()
        .skip(1)
        .filter_map(|line| match_header(line, "cookie"))
        .collect();
    if cookies.len() < 2 {
        return raw.to_string();
    }
    let eol = if head.contains("\r\n") { "\r\n" } else { "\n" };
    let joined = cookies.join("; ");
    let mut written = false;
    let mut lines = Vec::new();
    for (index, line) in head.lines().enumerate() {
        if index > 0 && match_header(line, "cookie").is_some() {
            if !written {
                let name = line.split_once(':').unwrap().0;
                lines.push(format!("{name}: {joined}"));
                written = true;
            }
        } else {
            lines.push(line.to_string());
        }
    }
    let mut head_out = lines.join(eol);
    if head.ends_with('\n') {
        head_out.push_str(eol);
    }
    replace_head(raw, &head_out)
}
fn strip_cr(line: &str) -> &str {
    line.strip_suffix('\r').unwrap_or(line)
}
const MAX_DEPTH: usize = 256;
// Validate without a Value map or numeric conversion: duplicate keys and number literals
// belong to the message. Serde owns JSON grammar, string decoding and string escaping.
fn format_json(input: &str, pretty: bool) -> Option<String> {
    let raw: &serde_json::value::RawValue = serde_json::from_str(input).ok()?;
    let mut rest = raw.get();
    let mut out = String::with_capacity(input.len());
    let mut depth = 0;
    let mut previous = 0;
    while !rest.is_empty() {
        rest = rest.trim_start_matches([' ', '\n', '\r', '\t']);
        let Some(byte) = rest.bytes().next() else {
            break;
        };
        if !matches!(byte, b']' | b'}' | b',' | b':') && depth > MAX_DEPTH {
            return None;
        }
        match byte {
            b'[' | b'{' => {
                out.push(byte as char);
                depth += 1;
                if pretty && !rest[1..].trim_start().starts_with([']', '}']) {
                    out.push('\n');
                    push_indent(&mut out, depth);
                }
            }
            b']' | b'}' => {
                depth -= 1;
                if pretty && !matches!(previous, b'[' | b'{') {
                    out.push('\n');
                    push_indent(&mut out, depth);
                }
                out.push(byte as char);
            }
            b',' => {
                out.push(',');
                if pretty {
                    out.push('\n');
                    push_indent(&mut out, depth);
                }
            }
            b':' => out.push_str(if pretty { ": " } else { ":" }),
            b'"' => {
                let mut strings = serde_json::Deserializer::from_str(rest).into_iter::<String>();
                let value = strings.next()?.ok()?;
                out.push_str(&serde_json::to_string(&value).ok()?);
                rest = &rest[strings.byte_offset()..];
                previous = byte;
                continue;
            }
            _ => {
                let end = rest
                    .find([' ', '\n', '\r', '\t', ',', ']', '}'])
                    .unwrap_or(rest.len());
                out.push_str(&rest[..end]);
                rest = &rest[end..];
                previous = byte;
                continue;
            }
        }
        previous = byte;
        rest = &rest[1..];
    }
    Some(out)
}
fn push_indent(out: &mut String, level: usize) {
    for _ in 0..level {
        out.push_str("  ");
    }
}
pub fn pretty_json(input: &str) -> Option<String> {
    format_json(input, true)
}
pub fn minify_json(input: &str) -> Option<String> {
    format_json(input, false)
}
const INLINE_TEXT_LIMIT: usize = 80;
#[derive(Debug)]
enum Node<'a> {
    Open(&'a str, &'a str),
    Close(&'a str, &'a str),
    Leaf(&'a str),
    Other(&'a str),
    Text(&'a str),
}
fn is_raw_text_element(name: &str) -> bool {
    name.eq_ignore_ascii_case("script") || name.eq_ignore_ascii_case("style")
}
fn raw_text_span(s: &str, start: usize, name: &str) -> (usize, usize) {
    let mut k = start;
    while let Some(rel) = s[k..].find('<') {
        let lt = k + rel;
        if s[lt + 1..].starts_with('/') && tag_name(&s[lt..], 2).eq_ignore_ascii_case(name) {
            let close_end = s[lt..].find('>').map(|g| lt + g + 1).unwrap_or(s.len());
            return (lt, close_end);
        }
        k = lt + 1;
    }
    (s.len(), s.len())
}
fn is_void_element(name: &str) -> bool {
    const VOID: [&str; 14] = [
        "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param",
        "source", "track", "wbr",
    ];
    VOID.iter().any(|v| name.eq_ignore_ascii_case(v))
}
fn is_name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b':' | b'.') || c >= 0x80
}
fn tag_name(raw: &str, skip: usize) -> &str {
    let b = raw.as_bytes();
    let mut end = skip;
    while end < b.len() && is_name_byte(b[end]) {
        end += 1;
    }
    &raw[skip.min(raw.len())..end]
}
fn tokenize_markup(s: &str) -> Option<Vec<Node<'_>>> {
    let b = s.as_bytes();
    let mut out: Vec<Node<'_>> = Vec::new();
    let mut i = 0usize;
    let mut tags = 0usize;
    while i < b.len() {
        if b[i] != b'<' {
            let next = s[i..].find('<').map(|p| i + p).unwrap_or(b.len());
            let text = &s[i..next];
            if !text.trim().is_empty() {
                out.push(Node::Text(text));
            }
            i = next;
            continue;
        }
        let rest = &s[i..];
        if let Some(after) = rest.strip_prefix("<!--") {
            let end = i + "<!--".len() + after.find("-->")? + "-->".len();
            out.push(Node::Other(&s[i..end]));
            i = end;
        } else if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let end = i + "<![CDATA[".len() + after.find("]]>")? + "]]>".len();
            out.push(Node::Other(&s[i..end]));
            i = end;
        } else if let Some(after) = rest.strip_prefix("<?") {
            let end = match after.find("?>") {
                Some(p) => i + "<?".len() + p + "?>".len(),
                None => i + "<?".len() + after.find('>')? + 1,
            };
            out.push(Node::Other(&s[i..end]));
            i = end;
        } else if let Some(after) = rest.strip_prefix("<!") {
            let end = i + "<!".len() + after.find('>')? + 1;
            out.push(Node::Other(&s[i..end]));
            i = end;
        } else {
            let mut j = i + 1;
            let mut quote = 0u8;
            while j < b.len() {
                let c = b[j];
                if quote != 0 {
                    if c == quote {
                        quote = 0;
                    }
                } else if c == b'"' || c == b'\'' {
                    quote = c;
                } else if c == b'>' {
                    break;
                }
                j += 1;
            }
            if j >= b.len() {
                return None;
            }
            let raw = &s[i..j + 1];
            tags += 1;
            i = j + 1;
            if raw.starts_with("</") {
                let name = tag_name(raw, 2);
                out.push(Node::Close(raw, name));
            } else {
                let name = tag_name(raw, 1);
                if raw.ends_with("/>") || is_void_element(name) {
                    out.push(Node::Leaf(raw));
                } else if is_raw_text_element(name) {
                    out.push(Node::Open(raw, name));
                    let (inner_end, next) = raw_text_span(s, i, name);
                    let inner = &s[i..inner_end];
                    if !inner.trim().is_empty() {
                        out.push(Node::Text(inner));
                    }
                    if inner_end < b.len() {
                        out.push(Node::Close(&s[inner_end..next], name));
                    }
                    i = next;
                } else {
                    out.push(Node::Open(raw, name));
                }
            }
        }
    }
    if tags == 0 { None } else { Some(out) }
}
fn push_line(out: &mut String, level: usize, text: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    push_indent(out, level);
    out.push_str(text);
}
pub fn pretty_xml(input: &str) -> Option<String> {
    let s = input.trim();
    if !s.starts_with('<') {
        return None;
    }
    let nodes = tokenize_markup(s)?;
    let mut out = String::with_capacity(s.len() + s.len() / 4);
    let mut level = 0usize;
    let mut k = 0usize;
    while k < nodes.len() {
        // Unclosed tags (`<p>` repeated) nest one level deeper each time; an indented copy of a
        // pathological body would be many times its size, so leave such a body as it is.
        if level > 512 || out.len() > s.len().saturating_mul(4) + 65_536 {
            return None;
        }
        match &nodes[k] {
            Node::Open(raw, name) => {
                if let Some(Node::Close(craw, cname)) = nodes.get(k + 1)
                    && cname.eq_ignore_ascii_case(name)
                {
                    let mut line = String::with_capacity(raw.len() + craw.len());
                    line.push_str(raw);
                    line.push_str(craw);
                    push_line(&mut out, level, &line);
                    k += 2;
                    continue;
                }
                if let (Some(Node::Text(t)), Some(Node::Close(craw, cname))) =
                    (nodes.get(k + 1), nodes.get(k + 2))
                {
                    let text = t.trim();
                    if cname.eq_ignore_ascii_case(name)
                        && text.len() <= INLINE_TEXT_LIMIT
                        && !text.contains('\n')
                    {
                        let mut line = String::with_capacity(raw.len() + text.len() + craw.len());
                        line.push_str(raw);
                        line.push_str(text);
                        line.push_str(craw);
                        push_line(&mut out, level, &line);
                        k += 3;
                        continue;
                    }
                }
                push_line(&mut out, level, raw);
                level += 1;
                k += 1;
            }
            Node::Close(raw, _) => {
                level = level.saturating_sub(1);
                push_line(&mut out, level, raw);
                k += 1;
            }
            Node::Leaf(raw) | Node::Other(raw) => {
                push_line(&mut out, level, raw);
                k += 1;
            }
            Node::Text(t) => {
                for line in t.trim().lines() {
                    let line = line.trim();
                    if !line.is_empty() {
                        push_line(&mut out, level, line);
                    }
                }
                k += 1;
            }
        }
    }
    Some(out)
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum BodyKind {
    Json,
    Markup,
    Unknown,
}
fn kind_from_content_type(content_type: Option<&str>) -> BodyKind {
    let Some(ct) = content_type else {
        return BodyKind::Unknown;
    };
    let main = ct.split(';').next().unwrap_or("").trim();
    let mut lower = String::with_capacity(main.len());
    for c in main.chars() {
        lower.push(c.to_ascii_lowercase());
    }
    if lower.contains("json") {
        BodyKind::Json
    } else if lower.contains("xml") || lower.contains("html") {
        BodyKind::Markup
    } else {
        BodyKind::Unknown
    }
}
fn sniff_body(body: &str) -> BodyKind {
    match body.trim_start().as_bytes().first() {
        Some(b'{') | Some(b'[') => BodyKind::Json,
        Some(b'<') => BodyKind::Markup,
        _ => BodyKind::Unknown,
    }
}
pub fn pretty_body(body: &str, content_type: Option<&str>) -> Option<String> {
    let hinted = kind_from_content_type(content_type);
    let sniffed = sniff_body(body);
    let mut result = match hinted {
        BodyKind::Json => pretty_json(body),
        BodyKind::Markup => pretty_xml(body),
        BodyKind::Unknown => None,
    };
    if result.is_none() && sniffed != hinted {
        result = match sniffed {
            BodyKind::Json => pretty_json(body),
            BodyKind::Markup => pretty_xml(body),
            BodyKind::Unknown => None,
        };
    }
    match result {
        Some(text) if text != body => Some(text),
        _ => None,
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LineKind {
    RequestLine,
    StatusLine,
    Header,
    Blank,
    Body,
}
fn is_method_token(tok: &str) -> bool {
    !tok.is_empty()
        && tok
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c == b'-' || c == b'_')
}
fn first_line_kind(line: &str) -> LineKind {
    if line.starts_with("HTTP/") {
        return LineKind::StatusLine;
    }
    let mut parts = line.split_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return LineKind::Body;
    };
    if parts.next().is_some() {
        return LineKind::Body;
    }
    if is_method_token(method) && !target.is_empty() && version.starts_with("HTTP/") {
        LineKind::RequestLine
    } else {
        LineKind::Body
    }
}
pub fn classify_lines(text: &str) -> Vec<LineKind> {
    let mut out = Vec::new();
    let mut in_body = false;
    for (i, raw_line) in text.split('\n').enumerate() {
        let line = strip_cr(raw_line);
        if in_body {
            out.push(LineKind::Body);
            continue;
        }
        if i == 0 {
            if line.is_empty() {
                in_body = true;
                out.push(LineKind::Blank);
                continue;
            }
            let kind = first_line_kind(line);
            if kind == LineKind::Body {
                in_body = true;
            }
            out.push(kind);
            continue;
        }
        if line.is_empty() {
            in_body = true;
            out.push(LineKind::Blank);
        } else {
            out.push(LineKind::Header);
        }
    }
    out
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Token {
    Method,
    Target,
    Version,
    StatusOk,
    StatusRedirect,
    StatusClientError,
    StatusServerError,
    HeaderName,
    HeaderValue,
    Punctuation,
    JsonKey,
    JsonString,
    JsonNumber,
    JsonLiteral,
}
fn is_space(c: u8) -> bool {
    c == b' ' || c == b'\t'
}
fn is_word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'$') || c >= 0x80
}
fn scan_number(b: &[u8], start: usize) -> Option<usize> {
    static NUMBER: std::sync::LazyLock<regex::bytes::Regex> = std::sync::LazyLock::new(|| {
        regex::bytes::Regex::new(r"^-?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?")
            .expect("number token pattern")
    });
    let end = start + NUMBER.find(&b[start..])?.end();
    (end == b.len() || !is_word_byte(b[end])).then_some(end)
}
fn scan_string(b: &[u8], start: usize) -> usize {
    let mut i = start + 1;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 2,
            b'"' => return i + 1,
            _ => i += 1,
        }
    }
    b.len()
}
fn word_at(b: &[u8], i: usize, word: &[u8]) -> bool {
    if b.len() - i < word.len() || &b[i..i + word.len()] != word {
        return false;
    }
    let after = i + word.len();
    if i > 0 && is_word_byte(b[i - 1]) {
        return false;
    }
    after >= b.len() || !is_word_byte(b[after])
}
fn highlight_request_line(line: &str, out: &mut Vec<(Range<usize>, Token)>) {
    let mut offset = 0;
    for (part, token) in line
        .split([' ', '\t'])
        .filter(|part| !part.is_empty())
        .zip([Token::Method, Token::Target, Token::Version])
    {
        let start = offset + line[offset..].find(part).unwrap();
        offset = start + part.len();
        out.push((start..offset, token));
    }
}
fn highlight_status_line(line: &str, out: &mut Vec<(Range<usize>, Token)>) {
    let rest = line.trim_start_matches([' ', '\t']);
    let version = rest.split([' ', '\t']).next().unwrap_or_default();
    let start = line.len() - rest.len();
    if !version.is_empty() {
        out.push((start..start + version.len(), Token::Version));
    }
    let status = rest[version.len()..].trim_start_matches([' ', '\t']);
    let b = status.as_bytes();
    if b.len() < 3 || !b[..3].iter().all(u8::is_ascii_digit) {
        return;
    }
    if b.len() > 3 && is_word_byte(b[3]) {
        return;
    }
    let token = match b[0] {
        b'2' => Token::StatusOk,
        b'3' => Token::StatusRedirect,
        b'4' => Token::StatusClientError,
        b'5' => Token::StatusServerError,
        _ => Token::StatusOk,
    };
    let start = line.len() - status.len();
    let end = start + status.trim_end_matches([' ', '\t', '\r']).len();
    out.push((start..end, token));
}
fn highlight_header(line: &str, out: &mut Vec<(Range<usize>, Token)>) {
    let Some((name, value)) = line.split_once(':') else {
        return;
    };
    let colon = name.len();
    let start = colon - name.trim_start_matches([' ', '\t']).len();
    let end = name.trim_end_matches([' ', '\t']).len();
    if end > start {
        out.push((start..end, Token::HeaderName));
    }
    out.push((colon..colon + 1, Token::Punctuation));
    let start = line.len() - value.trim_start_matches([' ', '\t']).len();
    let end = line.trim_end_matches([' ', '\t', '\r']).len();
    if end > start {
        out.push((start..end, Token::HeaderValue));
    }
}
fn highlight_body(line: &str, out: &mut Vec<(Range<usize>, Token)>) {
    let b = line.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        let c = b[i];
        match c {
            b'"' => {
                let end = scan_string(b, i);
                let mut j = end;
                while j < b.len() && is_space(b[j]) {
                    j += 1;
                }
                let token = if j < b.len() && b[j] == b':' {
                    Token::JsonKey
                } else {
                    Token::JsonString
                };
                out.push((i..end, token));
                i = end;
            }
            b'{' | b'}' | b'[' | b']' | b',' | b':' => {
                out.push((i..i + 1, Token::Punctuation));
                i += 1;
            }
            b'-' | b'0'..=b'9' => {
                let fresh = i == 0 || !is_word_byte(b[i - 1]);
                if fresh && let Some(end) = scan_number(b, i) {
                    out.push((i..end, Token::JsonNumber));
                    i = end;
                    continue;
                }
                i += 1;
            }
            b't' | b'f' | b'n' => {
                let word: &[u8] = match c {
                    b't' => b"true",
                    b'f' => b"false",
                    _ => b"null",
                };
                if word_at(b, i, word) {
                    out.push((i..i + word.len(), Token::JsonLiteral));
                    i += word.len();
                } else {
                    i += 1;
                }
            }
            _ => i += 1,
        }
    }
}
pub fn highlight_line(line: &str, kind: LineKind) -> Vec<(Range<usize>, Token)> {
    let mut out = Vec::new();
    match kind {
        LineKind::Blank => {}
        LineKind::RequestLine => highlight_request_line(line, &mut out),
        LineKind::StatusLine => highlight_status_line(line, &mut out),
        LineKind::Header => highlight_header(line, &mut out),
        LineKind::Body => highlight_body(line, &mut out),
    }
    out
}
#[cfg(test)]
#[path = "format/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "format/pathological_tests.rs"]
mod pathological_tests;
