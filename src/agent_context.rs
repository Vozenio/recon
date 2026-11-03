use crate::codec::utf8_prefix as preview;
use serde::{Deserialize, Serialize};
use std::path::Path;

const FILE: &str = "agent-context.json";
const MAX_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_PACKETS: usize = 100;
pub const DEFAULT_READ_BYTES: usize = 16 * 1024;
pub const MAX_READ_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadPart {
    #[default]
    Summary,
    Request,
    Response,
    Notes,
    Resources,
    Full,
}
impl ReadPart {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "summary" => Ok(Self::Summary),
            "request" => Ok(Self::Request),
            "response" => Ok(Self::Response),
            "notes" => Ok(Self::Notes),
            "resources" => Ok(Self::Resources),
            "full" => Ok(Self::Full),
            _ => Err(
                "Unknown context part; use summary, request, response, notes, resources or full"
                    .into(),
            ),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Summary => "summary",
            Self::Request => "request",
            Self::Response => "response",
            Self::Notes => "notes",
            Self::Resources => "resources",
            Self::Full => "full",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContextRead {
    pub part: ReadPart,
    pub offset: usize,
    pub limit: usize,
}
impl Default for ContextRead {
    fn default() -> Self {
        Self {
            part: ReadPart::Summary,
            offset: 0,
            limit: DEFAULT_READ_BYTES,
        }
    }
}
impl ContextRead {
    pub fn validate(self) -> Result<(), String> {
        if !(4..=MAX_READ_BYTES).contains(&self.limit) {
            return Err(format!(
                "Context limit must be 4–{MAX_READ_BYTES} UTF-8 bytes"
            ));
        }
        if self.offset != 0
            && matches!(
                self.part,
                ReadPart::Summary | ReadPart::Resources | ReadPart::Full
            )
        {
            return Err("offset is only supported for request, response or notes; use the returned next_uri".into());
        }
        Ok(())
    }
}

/// Shared UTF-8 byte cursor for MCP document and HTTP reads. Never alters stored text.
pub fn text_page(text: &str, offset: usize, limit: usize) -> Result<serde_json::Value, String> {
    if !(4..=MAX_READ_BYTES).contains(&limit) {
        return Err(format!("limit must be 4–{MAX_READ_BYTES} UTF-8 bytes"));
    }
    if offset > text.len() || !text.is_char_boundary(offset) {
        return Err(
            "Invalid text offset; use the next_offset returned by the previous read".into(),
        );
    }
    let content = preview(&text[offset..], limit);
    let end = offset + content.len();
    let next = (end < text.len()).then_some(end);
    Ok(
        serde_json::json!({"content":content, "encoding":"utf-8", "offset":offset, "total_bytes":text.len(), "next_offset":next, "truncated":next.is_some()}),
    )
}

/// Resource suffixes and cursors use the same read contract as get_agent_context.
pub fn parse_read_reference(uri: &str) -> Result<(String, ContextRead), String> {
    let (path, query) = uri.split_once('?').unwrap_or((uri, ""));
    let mut read = ContextRead::default();
    let root = if parse_reference(path).is_ok() {
        path
    } else {
        let (root, part) = path.rsplit_once('/').ok_or("Invalid context reference")?;
        parse_reference(root)?;
        read.part = ReadPart::parse(part)?;
        root
    };
    let cursor = parse_cursor(query).map_err(|error| match error {
        CursorError::Malformed => "Context cursor must use offset=N or limit=N".to_owned(),
        CursorError::UnknownOrRepeated(key) => format!("Unknown or repeated context cursor: {key}"),
        CursorError::Number("offset") => "Invalid context offset".to_owned(),
        CursorError::Number(_) => "Invalid context limit".to_owned(),
    })?;
    if let Some(offset) = cursor.offset {
        read.offset = usize::try_from(offset).map_err(|_| "Invalid context offset")?;
    }
    if let Some(limit) = cursor.limit {
        read.limit = usize::try_from(limit).map_err(|_| "Invalid context limit")?;
    }
    read.validate()?;
    Ok((root.into(), read))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResponseRelation {
    #[default]
    Unknown,
    SameExchange,
    PreviousSend,
    Absent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RequestState {
    #[default]
    Unknown,
    Draft,
    Recorded,
    Held,
    Evidence,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Packet {
    pub id: u64,
    #[serde(default)]
    pub reference_id: String,
    pub captured_at: u64,
    pub source: String,
    pub label: String,
    pub target: crate::net::Target,
    pub request: String,
    pub response: String,
    pub note: String,
    #[serde(default)]
    pub response_relation: ResponseRelation,
    #[serde(default)]
    pub request_state: RequestState,
    #[serde(default)]
    pub exchange_id: Option<u64>,
    #[serde(default)]
    pub linked_resources: Vec<String>,
}
impl Packet {
    pub fn ensure_reference(&mut self) -> Result<(), String> {
        if self.reference_id.is_empty() {
            let mut bytes = [0; 16];
            if !crate::net::try_fill_random(&mut bytes) {
                return Err("Could not create an Agent context reference".into());
            }
            self.reference_id = crate::codec::hex_encode(&bytes);
        }
        Ok(())
    }
    pub fn uri(&self, project: &str) -> String {
        let project =
            percent_encoding::utf8_percent_encode(project, percent_encoding::NON_ALPHANUMERIC);
        format!("recon://projects/{project}/context/{}", self.reference_id)
    }
    pub fn markdown(&self) -> String {
        // Use a longer fence than any backtick run in the captured bytes.
        let longest = self
            .request
            .split(|c| c != '`')
            .chain(self.response.split(|c| c != '`'))
            .chain(self.note.split(|c| c != '`'))
            .map(str::len)
            .max()
            .unwrap_or(0);
        let fence = "`".repeat(longest.max(2) + 1);
        format!(
            "# {}\n\nSource: {}\nTarget: {}\nCaptured: {}\nRequest state: {}\nResponse relationship: {}\nLinked Resources: {}\n\n{}\n\n## Request\n\n{fence}http\n{}\n{fence}\n\n## Response\n\n{fence}http\n{}\n{fence}\n",
            self.label,
            self.source,
            self.target.address(),
            self.captured_at,
            serde_json::to_value(self.request_state)
                .unwrap()
                .as_str()
                .unwrap(),
            serde_json::to_value(self.response_relation)
                .unwrap()
                .as_str()
                .unwrap(),
            self.linked_resources.join(", "),
            self.note,
            self.request,
            self.response
        )
    }
    pub fn summary(&self) -> serde_json::Value {
        serde_json::json!({"id":self.id, "reference_id":self.reference_id, "label":preview(&self.label, 512), "source":self.source, "target":self.target, "captured_at":self.captured_at, "note":preview(&self.note, 512), "note_truncated":self.note.len()>512, "request_state":self.request_state, "response_relation":self.response_relation, "exchange_id":self.exchange_id, "linked_resources":self.linked_resources, "sizes":{"request":self.request.len(), "response":self.response.len(), "notes":self.note.len()}})
    }
    pub fn read(&self, project: &str, read: ContextRead) -> Result<serde_json::Value, String> {
        read.validate()?;
        let uri = self.uri(project);
        let mut value = self.summary();
        value["uri"] = uri.clone().into();
        value["part"] = read.part.name().into();
        value["parts"] = serde_json::json!({"request":format!("{uri}/request"), "response":format!("{uri}/response"), "notes":format!("{uri}/notes"), "resources":format!("{uri}/resources")});
        if !matches!(read.part, ReadPart::Summary | ReadPart::Full) {
            value.as_object_mut().unwrap().remove("note");
            value.as_object_mut().unwrap().remove("note_truncated");
        }
        let chunk =
            |text: &str, part: ReadPart, offset: usize| -> Result<serde_json::Value, String> {
                let mut page = text_page(text, offset, read.limit)?;
                page["next_uri"] = page["next_offset"]
                    .as_u64()
                    .map(|next| format!("{uri}/{}?offset={next}&limit={}", part.name(), read.limit))
                    .into();
                Ok(page)
            };
        match read.part {
            ReadPart::Summary | ReadPart::Resources => {}
            ReadPart::Request | ReadPart::Response | ReadPart::Notes => {
                let text = match read.part {
                    ReadPart::Request => &self.request,
                    ReadPart::Response => &self.response,
                    _ => &self.note,
                };
                let page = chunk(text, read.part, read.offset)?;
                value
                    .as_object_mut()
                    .unwrap()
                    .extend(page.as_object().unwrap().clone());
            }
            ReadPart::Full => {
                let mut complete = true;
                for (text, key, part) in [
                    (&self.request, "request", ReadPart::Request),
                    (&self.response, "response", ReadPart::Response),
                    (&self.note, "note", ReadPart::Notes),
                ] {
                    let mut page = chunk(text, part, 0)?;
                    value[key] = page.as_object_mut().unwrap().remove("content").unwrap();
                    complete &= page["next_offset"].is_null();
                    value["pagination"][part.name()] = page;
                }
                value["complete"] = complete.into();
                value["note_truncated"] = value["pagination"]["notes"]["truncated"].clone();
            }
        }
        Ok(value)
    }
}

/// Project and opaque snapshot identity must both match; numeric ids are legacy shortcuts.
pub fn parse_reference(uri: &str) -> Result<(String, String), String> {
    let parts: Vec<_> = uri
        .strip_prefix("recon://projects/")
        .ok_or("Invalid context reference")?
        .split('/')
        .collect();
    if parts.len() != 3
        || parts[1] != "context"
        || parts[2].len() != 32
        || !parts[2].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err("Invalid context reference".into());
    }
    let project = percent_encoding::percent_decode_str(parts[0])
        .decode_utf8()
        .map_err(|_| "Invalid context project")?
        .into_owned();
    if project.is_empty() {
        return Err("Invalid context project".into());
    }
    Ok((project, parts[2].to_owned()))
}
pub fn load(directory: &Path) -> Result<Vec<Packet>, String> {
    let path = directory.join(FILE);
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text =
        crate::paths::read_bounded(&path, MAX_BYTES).ok_or("Could not read Agent context")?;
    let mut packets: Vec<Packet> = serde_json::from_str(&text)
        .map_err(|error| format!("Could not restore Agent context: {error}"))?;
    if packets.iter().any(|packet| packet.reference_id.is_empty()) {
        for packet in &mut packets {
            packet.ensure_reference()?;
        }
        save(directory, &packets)?;
    }
    Ok(packets)
}
pub fn save(directory: &Path, packets: &[Packet]) -> Result<(), String> {
    crate::paths::write_json_bounded(
        &directory.join(FILE),
        packets,
        false,
        MAX_BYTES,
        "Agent context exceeds 16 MB; remove an item first",
    )
    .map_err(|e| format!("Could not save Agent context: {e}"))
}

#[derive(Default)]
pub(crate) struct ReadCursor {
    pub(crate) offset: Option<u64>,
    pub(crate) limit: Option<u64>,
}
#[derive(Debug)]
pub(crate) enum CursorError {
    Malformed,
    UnknownOrRepeated(String),
    Number(&'static str),
}

/// Parse the shared byte cursor grammar; owners validate parts and limit ranges.
pub(crate) fn parse_cursor(query: &str) -> Result<ReadCursor, CursorError> {
    let mut cursor = ReadCursor::default();
    for pair in query.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').ok_or(CursorError::Malformed)?;
        let (slot, name) = match key {
            "offset" => (&mut cursor.offset, "offset"),
            "limit" => (&mut cursor.limit, "limit"),
            _ => return Err(CursorError::UnknownOrRepeated(key.into())),
        };
        if slot.is_some() {
            return Err(CursorError::UnknownOrRepeated(key.into()));
        }
        *slot = Some(value.parse().map_err(|_| CursorError::Number(name))?);
    }
    Ok(cursor)
}
