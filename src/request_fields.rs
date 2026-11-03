//! Snapshot-bound HTTP field edits. Raw text is authoritative; no document is reserialized.
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Query,
    Header,
    Cookie,
    Json,
    Form,
}
impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Query => "Query parameter",
            Self::Header => "Header",
            Self::Cookie => "Cookie",
            Self::Json => "JSON",
            Self::Form => "Form",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Query,
    Form,
    Header,
    Cookie,
    JsonString,
    JsonLiteral,
}
#[derive(Clone, Debug)]
pub(crate) struct Field {
    kind: Kind,
    name: String,
    value: Range<usize>,
    removal: Option<Range<usize>>,
    encoding: Encoding,
    bare: bool,
    editable: bool,
}
impl Field {
    pub(crate) fn kind(&self) -> Kind {
        self.kind
    }
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
    pub(crate) fn range(&self) -> Range<usize> {
        self.value.clone()
    }
    pub(crate) fn is_editable(&self) -> bool {
        self.editable
    }
    pub(crate) fn is_disablable(&self) -> bool {
        self.editable && self.removal.is_some()
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Stale,
    Readonly,
    InvalidEncoding,
    InvalidHeader,
    InvalidCookie,
    InvalidJson,
    InvalidRange,
    ExistingMarkers,
}
impl Error {
    pub(crate) fn message(self) -> &'static str {
        match self {
            Self::Stale => "Raw request changed. Refresh the Inspector before applying.",
            Self::Readonly => "This field is readonly. Edit the Raw request instead.",
            Self::InvalidEncoding => {
                "Invalid percent encoding or UTF-8. Edit the raw value instead."
            }
            Self::InvalidHeader => {
                "Header values cannot contain line breaks or control characters."
            }
            Self::InvalidCookie => {
                "Cookie values must use valid cookie octets without separators or line breaks."
            }
            Self::InvalidJson => {
                "Enter a valid JSON value. Strings require JSON quotes in raw mode."
            }
            Self::InvalidRange => "The field range is no longer valid. Refresh the Inspector.",
            Self::ExistingMarkers => {
                "Raw request already contains Intruder markers. Edit the Intruder template directly."
            }
        }
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Patch {
    snapshot: Arc<str>,
    range: Range<usize>,
    replacement: String,
}
impl Patch {
    pub(crate) fn range(&self) -> Range<usize> {
        self.range.clone()
    }
    pub(crate) fn replacement(&self) -> &str {
        &self.replacement
    }
    pub(crate) fn validate(&self, current: &str) -> Result<(), Error> {
        if current != self.snapshot.as_ref() {
            return Err(Error::Stale);
        }
        if self.range.start > self.range.end || current.get(self.range.clone()).is_none() {
            return Err(Error::InvalidRange);
        }
        Ok(())
    }
    pub(crate) fn apply(&self, current: &str) -> Result<String, Error> {
        self.validate(current)?;
        let mut next =
            String::with_capacity(current.len() - self.range.len() + self.replacement.len());
        next.push_str(&current[..self.range.start]);
        next.push_str(&self.replacement);
        next.push_str(&current[self.range.end..]);
        Ok(next)
    }
}
/// Restoration is a compare-and-swap against the exact post-disable document, never a search by name.
#[derive(Clone, Debug)]
pub(crate) struct DisabledField {
    name: String,
    restore: Patch,
}
impl DisabledField {
    pub(crate) fn name(&self) -> &str {
        &self.name
    }
    pub(crate) fn restore(&self, current: &str) -> Result<Patch, Error> {
        self.restore.validate(current)?;
        Ok(self.restore.clone())
    }
}
#[derive(Clone, Debug)]
pub(crate) struct RequestFields {
    raw: Arc<str>,
    fields: Vec<Field>,
    body_notice: Option<&'static str>,
}
impl RequestFields {
    pub(crate) fn parse(raw: impl Into<Arc<str>>) -> Self {
        let raw = raw.into();
        let mut result = Self {
            raw,
            fields: Vec::new(),
            body_notice: None,
        };
        result.parse_http();
        result
    }
    pub(crate) fn raw(&self) -> &str {
        &self.raw
    }
    pub(crate) fn fields(&self) -> &[Field] {
        &self.fields
    }
    pub(crate) fn body_notice(&self) -> Option<&'static str> {
        self.body_notice
    }
    pub(crate) fn original(&self, ix: usize) -> Result<&str, Error> {
        self.raw
            .get(self.field(ix)?.value.clone())
            .ok_or(Error::InvalidRange)
    }
    fn field(&self, ix: usize) -> Result<&Field, Error> {
        self.fields.get(ix).ok_or(Error::InvalidRange)
    }
    pub(crate) fn decoded(&self, ix: usize) -> Result<String, Error> {
        let field = self.field(ix)?;
        let raw = self.original(ix)?;
        match field.encoding {
            Encoding::Query => decode_component(raw, false),
            Encoding::Form => decode_component(raw, true),
            Encoding::JsonString => {
                serde_json::from_str::<String>(raw).map_err(|_| Error::InvalidJson)
            }
            _ => Ok(raw.to_string()),
        }
    }
    pub(crate) fn preview(&self, ix: usize, input: &str, decoded: bool) -> Result<String, Error> {
        let field = self.field(ix)?;
        if !field.editable {
            return Err(Error::Readonly);
        }
        // Applying an unchanged value must not normalize percent escapes, JSON escapes,
        // or turn a bare parameter into an explicit empty assignment.
        let unchanged = (decoded && self.decoded(ix).is_ok_and(|original| original == input))
            || (!decoded && self.original(ix)? == input);
        let encoded = match (field.encoding, decoded) {
            (Encoding::Query | Encoding::Form, true) => {
                encode_component(input, field.encoding == Encoding::Form)
            }
            (Encoding::JsonString, true) => {
                serde_json::to_string(input).map_err(|_| Error::InvalidJson)?
            }
            _ => input.to_string(),
        };
        match field.encoding {
            Encoding::Header if !valid_header_value(&encoded) => return Err(Error::InvalidHeader),
            Encoding::Cookie if !valid_cookie_value(&encoded) => return Err(Error::InvalidCookie),
            Encoding::Query | Encoding::Form => {
                if !decoded {
                    decode_component(&encoded, field.encoding == Encoding::Form)?;
                    if encoded.bytes().any(|b| {
                        b <= b' '
                            || b == 0x7f
                            || b == b'&'
                            || (field.encoding == Encoding::Query && b == b'#')
                    }) {
                        return Err(Error::InvalidEncoding);
                    }
                }
            }
            Encoding::JsonString | Encoding::JsonLiteral => {
                validate_json(&encoded)?;
            }
            _ => {}
        }
        if unchanged {
            return Ok(self.original(ix)?.to_string());
        }
        Ok(if field.bare {
            format!("={encoded}")
        } else {
            encoded
        })
    }
    pub(crate) fn edit(&self, ix: usize, input: &str, decoded: bool) -> Result<Patch, Error> {
        Ok(Patch {
            snapshot: self.raw.clone(),
            range: self.field(ix)?.value.clone(),
            replacement: self.preview(ix, input, decoded)?,
        })
    }
    pub(crate) fn disable(
        &self,
        ix: usize,
        current: &str,
    ) -> Result<(Patch, DisabledField), Error> {
        let field = self.field(ix)?;
        if !field.editable {
            return Err(Error::Readonly);
        }
        let range = field.removal.clone().ok_or(Error::Readonly)?;
        let patch = Patch {
            snapshot: self.raw.clone(),
            range: range.clone(),
            replacement: String::new(),
        };
        let next = patch.apply(current)?;
        let restore = Patch {
            snapshot: Arc::from(next),
            range: range.start..range.start,
            replacement: self.raw[range].to_string(),
        };
        Ok((
            patch,
            DisabledField {
                name: field.name.clone(),
                restore,
            },
        ))
    }
    /// Mark only a cloned request for Intruder; the Repeater source is never changed.
    pub(crate) fn marked_request(&self, ix: usize, current: &str) -> Result<String, Error> {
        let field = self.field(ix)?;
        if !field.editable {
            return Err(Error::Readonly);
        }
        if current.contains('§') {
            return Err(Error::ExistingMarkers);
        }
        Patch {
            snapshot: self.raw.clone(),
            range: field.value.clone(),
            replacement: format!(
                "{}§{}§",
                if field.bare { "=" } else { "" },
                self.original(ix)?
            ),
        }
        .apply(current)
    }
    fn parse_http(&mut self) {
        let raw = self.raw.clone();
        let Some(first_end) = raw.find('\n') else {
            self.body_notice = Some("Incomplete HTTP request. Inspector is readonly.");
            return;
        };
        let first = raw[..first_end].trim_end_matches('\r');
        let Some(space) = first.find(' ') else {
            return;
        };
        if let Some(end) = first[space + 1..].find(' ') {
            let target_start = space + 1;
            let target_end = target_start + end;
            if let Some(q) = raw[target_start..target_end].find('?') {
                let start = target_start + q + 1;
                let end = raw[start..target_end]
                    .find('#')
                    .map_or(target_end, |p| start + p);
                self.parameters(start..end, Kind::Query, b'&');
            }
        }
        let mut cursor = first_end + 1;
        let mut content_types = Vec::new();
        let mut encoded_body = false;
        let mut body_start = None;
        while cursor < raw.len() {
            let end = raw[cursor..]
                .find('\n')
                .map_or(raw.len(), |n| cursor + n + 1);
            let line_end = if raw.as_bytes().get(end.wrapping_sub(1)) == Some(&b'\n') {
                end - 1
            } else {
                end
            };
            let text_end = if raw.as_bytes().get(line_end.wrapping_sub(1)) == Some(&b'\r') {
                line_end - 1
            } else {
                line_end
            };
            if cursor == text_end {
                body_start = Some(end);
                break;
            }
            let line = &raw[cursor..text_end];
            if let Some(colon) = line.find(':') {
                let name = &line[..colon];
                let valid_name = !name.is_empty() && name.bytes().all(token_octet);
                let start = cursor + colon + 1;
                let leading = raw[start..text_end].len()
                    - raw[start..text_end].trim_start_matches([' ', '\t']).len();
                let value_start = start + leading;
                let value_end = value_start
                    + raw[value_start..text_end]
                        .trim_end_matches([' ', '\t'])
                        .len();
                let folded = raw
                    .as_bytes()
                    .get(end)
                    .is_some_and(|b| *b == b' ' || *b == b'\t');
                let editable =
                    valid_name && !folded && valid_header_value(&raw[value_start..value_end]);
                self.fields.push(Field {
                    kind: Kind::Header,
                    name: name.to_string(),
                    value: value_start..value_end,
                    removal: Some(cursor..end),
                    encoding: Encoding::Header,
                    bare: false,
                    editable,
                });
                if name.eq_ignore_ascii_case("content-type") {
                    content_types.push(
                        raw[value_start..value_end]
                            .split(';')
                            .next()
                            .unwrap_or("")
                            .trim()
                            .to_ascii_lowercase(),
                    );
                }
                if name.eq_ignore_ascii_case("content-type") && !editable {
                    encoded_body = true;
                }
                if name.eq_ignore_ascii_case("transfer-encoding")
                    || (name.eq_ignore_ascii_case("content-encoding")
                        && !raw[value_start..value_end].eq_ignore_ascii_case("identity"))
                {
                    encoded_body = true;
                }
                if editable && name.eq_ignore_ascii_case("cookie") {
                    self.parameters(value_start..value_end, Kind::Cookie, b';');
                }
            }
            cursor = end;
        }
        let Some(start) = body_start else {
            self.body_notice = Some("Incomplete HTTP request. Inspector is readonly.");
            for field in &mut self.fields {
                field.editable = false;
            }
            return;
        };
        if start == raw.len() {
            return;
        }
        if encoded_body || content_types.len() != 1 {
            self.body_notice = Some("Unknown or encoded body. Edit the Raw request instead.");
            return;
        }
        match content_types[0].as_str() {
            "application/x-www-form-urlencoded" => {
                self.parameters(start..raw.len(), Kind::Form, b'&')
            }
            mime if mime == "application/json" || mime.ends_with("+json") => {
                let old_len = self.fields.len();
                let mut parser = JsonParser {
                    raw: &raw,
                    cursor: start,
                    fields: &mut self.fields,
                };
                if parser
                    .value("$".to_string(), 0)
                    .and_then(|_| {
                        parser.whitespace();
                        if parser.cursor == raw.len() {
                            Ok(())
                        } else {
                            Err(Error::InvalidJson)
                        }
                    })
                    .is_err()
                {
                    self.fields.truncate(old_len);
                    self.body_notice = Some("Invalid JSON body. Edit the Raw request instead.");
                }
            }
            _ => self.body_notice = Some("Unknown or encoded body. Edit the Raw request instead."),
        }
    }
    fn parameters(&mut self, range: Range<usize>, kind: Kind, separator: u8) {
        let raw = self.raw.clone();
        let segments: Vec<_> = raw[range.clone()]
            .split(separator as char)
            .scan(range.start, |offset, part| {
                let start = *offset;
                *offset += part.len() + 1;
                Some(start..start + part.len())
            })
            .collect();
        for (ix, segment) in segments.iter().enumerate() {
            if segment.is_empty() {
                continue;
            }
            let text = &raw[segment.clone()];
            let leading = if kind == Kind::Cookie {
                text.len() - text.trim_start_matches([' ', '\t']).len()
            } else {
                0
            };
            let start = segment.start + leading;
            let end = if kind == Kind::Cookie {
                start + raw[start..segment.end].trim_end_matches([' ', '\t']).len()
            } else {
                segment.end
            };
            let equal = raw[start..end].find('=').map(|n| start + n);
            let name_end = equal.unwrap_or(end);
            let value = equal.map_or(end, |p| p + 1)..end;
            let name_raw = &raw[start..name_end];
            let name = if kind == Kind::Cookie {
                name_raw.to_string()
            } else {
                decode_component(name_raw, kind == Kind::Form)
                    .unwrap_or_else(|_| name_raw.to_string())
            };
            let editable = if kind == Kind::Cookie {
                equal.is_some()
                    && !name_raw.is_empty()
                    && name_raw.bytes().all(token_octet)
                    && valid_cookie_value(&raw[value.clone()])
            } else {
                true
            };
            let removal = if segments.len() == 1 {
                range.clone()
            } else if ix + 1 < segments.len() {
                segment.start..segment.end + 1
            } else {
                segment.start - 1..segment.end
            };
            self.fields.push(Field {
                kind,
                name,
                value,
                removal: Some(removal),
                encoding: match kind {
                    Kind::Query => Encoding::Query,
                    Kind::Form => Encoding::Form,
                    _ => Encoding::Cookie,
                },
                bare: equal.is_none(),
                editable,
            });
        }
    }
}
fn token_octet(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}
fn valid_header_value(value: &str) -> bool {
    value
        .bytes()
        .all(|b| b == b'\t' || (b >= b' ' && b != 0x7f))
}
fn valid_cookie_value(value: &str) -> bool {
    let value = if value.starts_with('"') && value.ends_with('"') && value.len() >= 2 {
        &value[1..value.len() - 1]
    } else {
        value
    };
    value.bytes().all(|b| {
        b == 0x21
            || (0x23..=0x2b).contains(&b)
            || (0x2d..=0x3a).contains(&b)
            || (0x3c..=0x5b).contains(&b)
            || (0x5d..=0x7e).contains(&b)
    })
}
fn decode_component(raw: &str, plus: bool) -> Result<String, Error> {
    let mut bytes = Vec::with_capacity(raw.len());
    let mut ix = 0;
    while ix < raw.len() {
        let b = raw.as_bytes()[ix];
        if b == b'%' {
            let pair = raw
                .as_bytes()
                .get(ix + 1..ix + 3)
                .ok_or(Error::InvalidEncoding)?;
            let high = (pair[0] as char)
                .to_digit(16)
                .ok_or(Error::InvalidEncoding)?;
            let low = (pair[1] as char)
                .to_digit(16)
                .ok_or(Error::InvalidEncoding)?;
            bytes.push((high * 16 + low) as u8);
            ix += 3;
        } else {
            bytes.push(if plus && b == b'+' { b' ' } else { b });
            ix += 1;
        }
    }
    String::from_utf8(bytes).map_err(|_| Error::InvalidEncoding)
}
fn encode_component(value: &str, plus: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut encoded = String::with_capacity(value.len());
    for b in value.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            encoded.push(b as char);
        } else if plus && b == b' ' {
            encoded.push('+');
        } else {
            encoded.push('%');
            encoded.push(HEX[(b >> 4) as usize] as char);
            encoded.push(HEX[(b & 15) as usize] as char);
        }
    }
    encoded
}
fn validate_json(raw: &str) -> Result<(), Error> {
    // RawValue validates syntax without converting numbers, collapsing duplicate keys, or serializing.
    serde_json::from_str::<&serde_json::value::RawValue>(raw)
        .map(|_| ())
        .map_err(|_| Error::InvalidJson)
}
struct JsonParser<'a> {
    raw: &'a str,
    cursor: usize,
    fields: &'a mut Vec<Field>,
}
impl JsonParser<'_> {
    fn whitespace(&mut self) {
        while self
            .raw
            .as_bytes()
            .get(self.cursor)
            .is_some_and(|b| b" \t\r\n".contains(b))
        {
            self.cursor += 1;
        }
    }
    fn string(&mut self) -> Result<Range<usize>, Error> {
        let start = self.cursor;
        if self.raw.as_bytes().get(start) != Some(&b'"') {
            return Err(Error::InvalidJson);
        }
        self.cursor += 1;
        while let Some(&b) = self.raw.as_bytes().get(self.cursor) {
            self.cursor += 1;
            if b == b'\\' {
                self.cursor += 1;
            } else if b == b'"' {
                let range = start..self.cursor;
                serde_json::from_str::<String>(&self.raw[range.clone()])
                    .map_err(|_| Error::InvalidJson)?;
                return Ok(range);
            }
        }
        Err(Error::InvalidJson)
    }
    fn value(&mut self, name: String, depth: usize) -> Result<Option<usize>, Error> {
        if depth > 128 {
            return Err(Error::InvalidJson);
        }
        self.whitespace();
        let start = self.cursor;
        let b = *self.raw.as_bytes().get(start).ok_or(Error::InvalidJson)?;
        if b == b'{' || b == b'[' {
            self.cursor += 1;
            self.whitespace();
            let close = if b == b'{' { b'}' } else { b']' };
            if self.raw.as_bytes().get(self.cursor) == Some(&close) {
                self.cursor += 1;
            } else {
                let mut previous_comma = None;
                let mut item_ix = 0;
                loop {
                    self.whitespace();
                    let member_start = self.cursor;
                    let child_name = if b == b'{' {
                        let key = self.string()?;
                        let key: String =
                            serde_json::from_str(&self.raw[key]).map_err(|_| Error::InvalidJson)?;
                        self.whitespace();
                        if self.raw.as_bytes().get(self.cursor) != Some(&b':') {
                            return Err(Error::InvalidJson);
                        }
                        self.cursor += 1;
                        format!(
                            "{name}[{}]",
                            serde_json::to_string(&key).map_err(|_| Error::InvalidJson)?
                        )
                    } else {
                        format!("{name}[{item_ix}]")
                    };
                    let leaf = self.value(child_name, depth + 1)?;
                    let member_end = self.cursor;
                    self.whitespace();
                    let next = *self
                        .raw
                        .as_bytes()
                        .get(self.cursor)
                        .ok_or(Error::InvalidJson)?;
                    if next != b',' && next != close {
                        return Err(Error::InvalidJson);
                    }
                    if let Some(ix) = leaf {
                        self.fields[ix].removal = Some(if next == b',' {
                            member_start..self.cursor + 1
                        } else if let Some(comma) = previous_comma {
                            comma..member_end
                        } else {
                            member_start..member_end
                        });
                    }
                    if next == close {
                        self.cursor += 1;
                        return Ok(None);
                    }
                    previous_comma = Some(self.cursor);
                    self.cursor += 1;
                    item_ix += 1;
                }
            }
        } else if b == b'"' {
            self.string()?;
        } else {
            while self
                .raw
                .as_bytes()
                .get(self.cursor)
                .is_some_and(|b| !b" \t\r\n,]}".contains(b))
            {
                self.cursor += 1;
            }
            validate_json(&self.raw[start..self.cursor])?;
        }
        let ix = self.fields.len();
        self.fields.push(Field {
            kind: Kind::Json,
            name,
            value: start..self.cursor,
            removal: None,
            encoding: if b == b'"' {
                Encoding::JsonString
            } else {
                Encoding::JsonLiteral
            },
            bare: false,
            editable: true,
        });
        Ok(Some(ix))
    }
}
