use crate::format::split_message;
use crate::logger::{Entry, Tool};
use regex::Regex;
const SEARCH_WINDOW: usize = 64 * 1024;
#[derive(Debug, Clone)]
pub struct Query {
    root: Option<Node>,
}
#[derive(Debug, Clone)]
enum Node {
    Or(Vec<Node>),
    And(Vec<Node>),
    Constraint(Field, Test),
    Text(String),
}
#[derive(Debug, Clone, PartialEq)]
enum Field {
    Method,
    Host,
    Path,
    QueryString,
    Ext,
    RequestLength,
    RequestBody,
    RequestRaw,
    RequestHeaders,
    RequestHeader(String),
    CreatedAt,
    Code,
    ResponseLength,
    ResponseBody,
    ResponseRaw,
    ResponseHeaders,
    ResponseHeader(String),
    Roundtrip,
    Mime,
    Failed,
    Error,
    SourceTool,
    SourceClient,
    SourceEdited,
    InScope,
    RowId,
}
#[derive(Clone, Copy)]
struct Match<'a> {
    entry: &'a Entry,
    scope: &'a [String],
}
#[derive(Debug, Clone)]
enum Test {
    Text(TextOp, String),
    Pattern(bool, Regex),
    Number(NumberOp, i64),
    Truth(bool),
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum TextOp {
    Eq,
    Ne,
    Cont,
    NCont,
    Like,
    NLike,
}
#[derive(Debug, Clone, Copy, PartialEq)]
enum NumberOp {
    Eq,
    Ne,
    Gt,
    Gte,
    Lt,
    Lte,
}
#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub message: String,
    pub at: usize,
}
impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}
impl Default for Query {
    fn default() -> Self {
        Self::everything()
    }
}
impl Query {
    pub fn everything() -> Self {
        Self { root: None }
    }
    pub fn is_everything(&self) -> bool {
        self.root.is_none()
    }
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        let mut parser = Parser {
            source,
            at: 0,
            depth: 0,
        };
        parser.skip_space();
        if parser.done() {
            return Ok(Self::everything());
        }
        let root = parser.parse_or()?;
        parser.skip_space();
        if !parser.done() {
            return Err(parser.error("unexpected text after the query"));
        }
        Ok(Self { root: Some(root) })
    }
    pub fn matches_in(&self, entry: &Entry, scope: &[String]) -> bool {
        let ctx = Match { entry, scope };
        match &self.root {
            None => true,
            Some(node) => node.matches(&ctx),
        }
    }
}
impl Node {
    fn matches(&self, ctx: &Match) -> bool {
        match self {
            Node::Or(nodes) => nodes.iter().any(|node| node.matches(ctx)),
            Node::And(nodes) => nodes.iter().all(|node| node.matches(ctx)),
            Node::Constraint(field, test) => test.matches(field, ctx),
            Node::Text(needle) => text_matches(ctx.entry, needle),
        }
    }
}
impl Test {
    fn matches(&self, field: &Field, ctx: &Match) -> bool {
        let entry = ctx.entry;
        match self {
            Test::Number(op, wanted) => match field.number(entry) {
                None => false,
                Some(actual) => match op {
                    NumberOp::Eq => actual == *wanted,
                    NumberOp::Ne => actual != *wanted,
                    NumberOp::Gt => actual > *wanted,
                    NumberOp::Gte => actual >= *wanted,
                    NumberOp::Lt => actual < *wanted,
                    NumberOp::Lte => actual <= *wanted,
                },
            },
            Test::Truth(wanted) => field.truth(ctx) == *wanted,
            Test::Text(op, wanted) => {
                let Some(hit) = field.with_text(entry, &mut |text| match op {
                    TextOp::Eq | TextOp::Ne => text == wanted,
                    TextOp::Cont | TextOp::NCont => contains_fold(text, wanted),
                    TextOp::Like | TextOp::NLike => like(text, wanted),
                }) else {
                    return false;
                };
                match op {
                    TextOp::Ne | TextOp::NCont | TextOp::NLike => !hit,
                    _ => hit,
                }
            }
            Test::Pattern(negated, pattern) => {
                match field.with_text(entry, &mut |text| pattern.is_match(text)) {
                    None => false,
                    Some(hit) => hit != *negated,
                }
            }
        }
    }
}
impl Field {
    fn with_text(&self, entry: &Entry, test: &mut dyn FnMut(&str) -> bool) -> Option<bool> {
        match self {
            Field::Method => Some(test(&entry.method)),
            Field::Host => Some(test(&entry.host)),
            Field::Path => Some(test(path_of(&entry.target))),
            Field::QueryString => Some(test(query_of(&entry.target))),
            Field::Ext => Some(test(extension_of(path_of(&entry.target)))),
            Field::Error => Some(test(&entry.error)),
            Field::SourceTool => Some(test(match entry.tool {
                Tool::Repeater => "repeater",
                Tool::Intruder => "intruder",
                Tool::Mcp => "mcp",
                Tool::Proxy => "proxy",
            })),
            Field::SourceClient => Some(test(&entry.client)),
            Field::Mime => Some(test(&entry.content_type)),
            Field::RequestRaw => Some(test(window(&entry.request))),
            Field::ResponseRaw => Some(test(window(&entry.response))),
            Field::RequestHeaders => Some(test(window(split_message(&entry.request).0))),
            Field::ResponseHeaders => Some(test(window(split_message(&entry.response).0))),
            Field::RequestBody => Some(test(window(split_message(&entry.request).1))),
            Field::ResponseBody => Some(test(window(split_message(&entry.response).1))),
            Field::RequestHeader(name) => headers(&entry.request, name, test),
            Field::ResponseHeader(name) => headers(&entry.response, name, test),
            _ => match self.number(entry) {
                Some(number) => Some(test(&number.to_string())),
                None => Some(test("")),
            },
        }
    }
    fn number(&self, entry: &Entry) -> Option<i64> {
        match self {
            Field::Code => entry.status.map(i64::from),
            Field::RequestLength => Some(entry.request.len() as i64),
            Field::ResponseLength => Some(entry.bytes as i64),
            Field::Roundtrip => Some(entry.millis as i64),
            Field::CreatedAt => Some(entry.at as i64),
            Field::RowId => Some(entry.id as i64),
            _ => None,
        }
    }
    fn truth(&self, ctx: &Match) -> bool {
        match self {
            Field::Failed => ctx.entry.failed(),
            Field::SourceEdited => ctx.entry.edited,
            Field::InScope => crate::scope::in_scope(ctx.scope, &ctx.entry.host),
            _ => false,
        }
    }
}
fn text_matches(entry: &Entry, needle: &str) -> bool {
    let short = [
        entry.method.as_str(),
        entry.host.as_str(),
        entry.target.as_str(),
        entry.client.as_str(),
        entry.error.as_str(),
    ];
    if short.iter().any(|field| contains_fold(field, needle)) {
        return true;
    }
    if let Some(status) = entry.status
        && status.to_string().contains(needle)
    {
        return true;
    }
    contains_fold(window(&entry.request), needle) || contains_fold(window(&entry.response), needle)
}
fn headers(raw: &str, name: &str, test: &mut dyn FnMut(&str) -> bool) -> Option<bool> {
    let (head, _) = split_message(raw);
    let mut present = false;
    for (candidate, value) in crate::format::header_fields(head) {
        if candidate.eq_ignore_ascii_case(name) {
            present = true;
            if test(value) {
                return Some(true);
            }
        }
    }
    present.then_some(false)
}
fn window(text: &str) -> &str {
    crate::codec::utf8_prefix(text, SEARCH_WINDOW)
}
fn path_of(target: &str) -> &str {
    match target.split_once('?') {
        Some((path, _)) => path,
        None => target,
    }
}
fn query_of(target: &str) -> &str {
    match target.split_once('?') {
        Some((_, query)) => query,
        None => "",
    }
}
fn extension_of(path: &str) -> &str {
    let last = path.rsplit('/').next().unwrap_or("");
    match last.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => ext,
        _ => "",
    }
}
fn contains_fold(haystack: &str, needle: &str) -> bool {
    needle.is_empty()
        || haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}
fn like(text: &str, pattern: &str) -> bool {
    let text: Vec<char> = text.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    let (mut t, mut p) = (0usize, 0usize);
    let (mut star, mut resume) = (None, 0usize);
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '_' || eq_fold(pattern[p], text[t])) {
            t += 1;
            p += 1;
        } else if p < pattern.len() && pattern[p] == '%' {
            star = Some(p);
            resume = t;
            p += 1;
        } else if let Some(star) = star {
            p = star + 1;
            resume += 1;
            t = resume;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '%' {
        p += 1;
    }
    p == pattern.len()
}
fn eq_fold(left: char, right: char) -> bool {
    left == right || left.to_lowercase().eq(right.to_lowercase())
}
struct Parser<'a> {
    source: &'a str,
    at: usize,
    depth: usize,
}
const MAX_DEPTH: usize = 32;
impl<'a> Parser<'a> {
    fn done(&self) -> bool {
        self.at >= self.source.len()
    }
    fn rest(&self) -> &'a str {
        &self.source[self.at..]
    }
    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }
    fn skip_space(&mut self) {
        while let Some(character) = self.peek() {
            if character.is_whitespace() {
                self.at += character.len_utf8();
            } else {
                break;
            }
        }
    }
    fn error(&self, message: impl Into<String>) -> ParseError {
        ParseError {
            message: message.into(),
            at: self.at,
        }
    }
    fn parse_or(&mut self) -> Result<Node, ParseError> {
        let mut branches = vec![self.parse_and()?];
        loop {
            let save = self.at;
            self.skip_space();
            if self.take_keyword("OR") {
                branches.push(self.parse_and()?);
            } else {
                self.at = save;
                break;
            }
        }
        Ok(if branches.len() == 1 {
            branches.pop().expect("just checked")
        } else {
            Node::Or(branches)
        })
    }
    fn parse_and(&mut self) -> Result<Node, ParseError> {
        let mut terms = vec![self.parse_primary()?];
        loop {
            let save = self.at;
            self.skip_space();
            if self.take_keyword("AND") {
                terms.push(self.parse_primary()?);
            } else {
                self.at = save;
                break;
            }
        }
        Ok(if terms.len() == 1 {
            terms.pop().expect("just checked")
        } else {
            Node::And(terms)
        })
    }
    fn take_keyword(&mut self, keyword: &str) -> bool {
        let rest = self.rest();
        if !rest
            .get(..keyword.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(keyword))
        {
            return false;
        }
        match rest[keyword.len()..].chars().next() {
            None => {
                self.at += keyword.len();
                true
            }
            Some(next) if next.is_whitespace() || next == '(' => {
                self.at += keyword.len();
                true
            }
            Some(_) => false,
        }
    }
    fn parse_primary(&mut self) -> Result<Node, ParseError> {
        self.skip_space();
        if self.done() {
            return Err(self.error("the query ends where a term should be"));
        }
        if self.peek() == Some('(') {
            if self.depth >= MAX_DEPTH {
                return Err(self.error("too many nested parentheses"));
            }
            self.at += 1;
            self.depth += 1;
            let inner = self.parse_or()?;
            self.depth -= 1;
            self.skip_space();
            if self.peek() != Some(')') {
                return Err(self.error("this group is never closed"));
            }
            self.at += 1;
            return Ok(inner);
        }
        let start = self.at;
        let atom = self.take_atom();
        if atom.is_empty() {
            return Err(self.error("this is not something that can be matched"));
        }
        if let Some((head, value)) = split_at_colon(&atom)
            && let Some((path, operator)) = head.rsplit_once('.')
            && is_namespace(path)
        {
            let field = parse_field(path, start)?;
            let test = build_test(&field, operator, &unquote(&value), start)?;
            return Ok(Node::Constraint(field, test));
        }
        if is_namespace(&atom) || atom.eq_ignore_ascii_case("in_scope") {
            let field = match parse_field(&atom, start) {
                Ok(field) => field,
                Err(_) if !atom.contains('.') => return Ok(Node::Text(unquote(&atom))),
                Err(error) => return Err(error),
            };
            self.skip_space();
            let operator_at = self.at;
            let operator = self.take_atom();
            if matches!(field, Field::InScope)
                && (operator.is_empty()
                    || operator.eq_ignore_ascii_case("and")
                    || operator.eq_ignore_ascii_case("or"))
            {
                self.at = operator_at;
                return Ok(Node::Constraint(field, Test::Truth(true)));
            }
            if operator.is_empty() {
                self.at = operator_at;
                return Err(self.error(format!("`{atom}` needs an operator after it")));
            }
            self.skip_space();
            let value_at = self.at;
            let value = self.take_atom();
            if value.is_empty() {
                self.at = value_at;
                return Err(self.error(format!("`{operator}` needs a value after it")));
            }
            let test = build_test(&field, &operator, &unquote(&value), operator_at)?;
            return Ok(Node::Constraint(field, test));
        }
        Ok(Node::Text(unquote(&atom)))
    }
    fn take_atom(&mut self) -> String {
        let mut atom = String::new();
        while let Some(character) = self.peek() {
            match character {
                character if character.is_whitespace() => break,
                ')' => break,
                '"' => {
                    self.at += 1;
                    atom.push('"');
                    while let Some(inner) = self.peek() {
                        self.at += inner.len_utf8();
                        atom.push(inner);
                        if inner == '\\' {
                            if let Some(escaped) = self.peek() {
                                self.at += escaped.len_utf8();
                                atom.push(escaped);
                            }
                        } else if inner == '"' {
                            break;
                        }
                    }
                }
                '[' => {
                    while let Some(inner) = self.peek() {
                        self.at += inner.len_utf8();
                        atom.push(inner);
                        if inner == ']' {
                            break;
                        }
                    }
                }
                _ => {
                    self.at += character.len_utf8();
                    atom.push(character);
                }
            }
        }
        atom
    }
}
fn split_at_colon(atom: &str) -> Option<(String, String)> {
    let mut quoted = false;
    let mut bracketed = false;
    let mut previous = '\0';
    for (offset, character) in atom.char_indices() {
        match character {
            '"' if previous != '\\' => quoted = !quoted,
            '[' if !quoted => bracketed = true,
            ']' if !quoted => bracketed = false,
            ':' if !quoted && !bracketed => {
                return Some((atom[..offset].to_string(), atom[offset + 1..].to_string()));
            }
            _ => {}
        }
        previous = character;
    }
    None
}
fn is_namespace(path: &str) -> bool {
    matches!(
        path.split(['.', '[']).next(),
        Some("req" | "resp" | "source" | "row")
    )
}
fn parse_field(path: &str, at: usize) -> Result<Field, ParseError> {
    let unknown = |name: &str| ParseError {
        message: format!("there is no field called `{name}`"),
        at,
    };
    if let Some((head, rest)) = path.split_once('[') {
        let Some(name) = rest.strip_suffix(']') else {
            return Err(ParseError {
                message: "this header name is never closed".into(),
                at,
            });
        };
        let name = unquote(name);
        return match head {
            "req.header" => Ok(Field::RequestHeader(name)),
            "resp.header" => Ok(Field::ResponseHeader(name)),
            other => Err(unknown(other)),
        };
    }
    match path {
        "req.method" => Ok(Field::Method),
        "req.host" => Ok(Field::Host),
        "req.path" => Ok(Field::Path),
        "req.query" => Ok(Field::QueryString),
        "req.ext" => Ok(Field::Ext),
        "req.len" => Ok(Field::RequestLength),
        "req.body" => Ok(Field::RequestBody),
        "req.raw" => Ok(Field::RequestRaw),
        "req.header" => Ok(Field::RequestHeaders),
        "req.created_at" => Ok(Field::CreatedAt),
        "resp.code" => Ok(Field::Code),
        "resp.len" => Ok(Field::ResponseLength),
        "resp.body" => Ok(Field::ResponseBody),
        "resp.raw" => Ok(Field::ResponseRaw),
        "resp.header" => Ok(Field::ResponseHeaders),
        "resp.roundtrip" => Ok(Field::Roundtrip),
        "resp.mime" => Ok(Field::Mime),
        "resp.failed" => Ok(Field::Failed),
        "resp.error" => Ok(Field::Error),
        "source.tool" => Ok(Field::SourceTool),
        "source.client" => Ok(Field::SourceClient),
        "source.edited" => Ok(Field::SourceEdited),
        "req.in_scope" | "in_scope" => Ok(Field::InScope),
        "row.id" => Ok(Field::RowId),
        other => Err(unknown(other)),
    }
}
fn is_numeric(field: &Field) -> bool {
    matches!(
        field,
        Field::Code
            | Field::RequestLength
            | Field::ResponseLength
            | Field::Roundtrip
            | Field::CreatedAt
            | Field::RowId
    )
}
fn build_test(field: &Field, operator: &str, value: &str, at: usize) -> Result<Test, ParseError> {
    let bad = |message: String| ParseError { message, at };
    let operator = operator.to_ascii_lowercase();
    if matches!(field, Field::Failed | Field::SourceEdited | Field::InScope) {
        let truth = match value.to_ascii_lowercase().as_str() {
            "true" => true,
            "false" => false,
            other => {
                return Err(bad(format!("`{other}` is not true or false")));
            }
        };
        return match operator.as_str() {
            "eq" => Ok(Test::Truth(truth)),
            "ne" => Ok(Test::Truth(!truth)),
            other => Err(bad(format!(
                "`{other}` does not apply to a yes-or-no field"
            ))),
        };
    }
    if let Some(op) = match operator.as_str() {
        "eq" => Some(NumberOp::Eq),
        "ne" => Some(NumberOp::Ne),
        "gt" => Some(NumberOp::Gt),
        "gte" => Some(NumberOp::Gte),
        "lt" => Some(NumberOp::Lt),
        "lte" => Some(NumberOp::Lte),
        _ => None,
    } && is_numeric(field)
    {
        let number = if matches!(field, Field::CreatedAt) {
            parse_time(value).ok_or_else(|| {
                bad(format!(
                    "`{value}` is not a time; write one like 2024-06-24T17:03:48Z"
                ))
            })?
        } else {
            value
                .parse::<i64>()
                .map_err(|_| bad(format!("`{value}` is not a number")))?
        };
        return Ok(Test::Number(op, number));
    }
    match operator.as_str() {
        "eq" => Ok(Test::Text(TextOp::Eq, value.to_string())),
        "ne" => Ok(Test::Text(TextOp::Ne, value.to_string())),
        "cont" => Ok(Test::Text(TextOp::Cont, value.to_string())),
        "ncont" => Ok(Test::Text(TextOp::NCont, value.to_string())),
        "like" => Ok(Test::Text(TextOp::Like, value.to_string())),
        "nlike" => Ok(Test::Text(TextOp::NLike, value.to_string())),
        "regex" | "nregex" => {
            let pattern = Regex::new(value)
                .map_err(|error| bad(format!("this is not a regular expression: {error}")))?;
            Ok(Test::Pattern(operator == "nregex", pattern))
        }
        "gt" | "gte" | "lt" | "lte" => Err(bad(format!(
            "`{operator}` compares numbers, and this field holds text"
        ))),
        other => Err(bad(format!("there is no operator called `{other}`"))),
    }
}
fn parse_time(value: &str) -> Option<i64> {
    if let Ok(stamp) = value.parse::<jiff::Timestamp>() {
        return Some(stamp.as_millisecond());
    }
    if let Ok(stamp) = jiff::fmt::rfc2822::parse(value) {
        return Some(stamp.timestamp().as_millisecond());
    }
    let civil = value
        .parse::<jiff::civil::DateTime>()
        .or_else(|_| value.parse::<jiff::civil::Date>().map(|date| date.into()))
        .ok()?;
    civil
        .to_zoned(jiff::tz::TimeZone::system())
        .ok()
        .map(|zoned| zoned.timestamp().as_millisecond())
}
fn unquote(value: &str) -> String {
    let Some(inner) = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    else {
        return value.to_string();
    };
    let mut out = String::with_capacity(inner.len());
    let mut characters = inner.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            match characters.next() {
                Some(escaped @ ('"' | '\\')) => out.push(escaped),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(character);
        }
    }
    out
}
pub const FIELDS: &[&str] = &[
    "req.method",
    "req.host",
    "req.path",
    "req.query",
    "req.ext",
    "req.len",
    "req.body",
    "req.raw",
    "req.header",
    "req.created_at",
    "resp.code",
    "resp.len",
    "resp.body",
    "resp.raw",
    "resp.header",
    "resp.roundtrip",
    "resp.mime",
    "resp.failed",
    "resp.error",
    "source.tool",
    "source.client",
    "source.edited",
    "req.in_scope",
    "in_scope",
    "row.id",
];
pub const OPERATORS: &[&str] = &[
    "eq", "ne", "cont", "ncont", "like", "nlike", "regex", "nregex", "gt", "gte", "lt", "lte",
];
pub fn completions(source: &str, caret: usize) -> (std::ops::Range<usize>, Vec<&'static str>) {
    let caret = caret.min(source.len());
    let before = &source[..caret];
    let start = before
        .rfind(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .map(|at| at + 1)
        .unwrap_or(0);
    let token = &before[start..];
    let previous = before[..start]
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')')
        .rfind(|word| !word.is_empty())
        .unwrap_or("");
    let previous_field = previous.split('[').next().unwrap_or("");
    let pool: &[&str] = if FIELDS.contains(&previous_field) {
        OPERATORS
    } else if OPERATORS.contains(&previous) {
        &[]
    } else {
        FIELDS
    };
    if pool == FIELDS && token.is_empty() {
        return (start..caret, Vec::new());
    }
    let lower = token.to_lowercase();
    let found = pool
        .iter()
        .copied()
        .filter(|name| name.starts_with(&lower) && *name != lower)
        .collect();
    (start..caret, found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cjk_term_after_a_space_parses_without_slicing_inside_a_character() {
        // Whether these are valid queries is beside the point: they must not panic.
        let _ = Query::parse("a 中文");
        let _ = Query::parse("中文 OR 登录");
        let _ = Query::parse("code eq 200 中文");
    }
}
