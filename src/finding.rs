use crate::content_hash::sha256_hex;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Low,
    #[default]
    Medium,
    High,
    Critical,
}
impl Severity {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "info" => Ok(Self::Info),
            "low" => Ok(Self::Low),
            "medium" | "" => Ok(Self::Medium),
            "high" => Ok(Self::High),
            "critical" => Ok(Self::Critical),
            other => Err(format!("unknown severity `{other}`")),
        }
    }

    pub const ALL: [Self; 5] = [
        Self::Info,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::Critical,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Info => "Info",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Critical => "Critical",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    #[default]
    #[serde(alias = "proposed")]
    Open,
    Confirmed,
    Remediated,
    FalsePositive,
}
impl Status {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "open" => Ok(Self::Open),
            "confirmed" => Ok(Self::Confirmed),
            "remediated" | "fixed" => Ok(Self::Remediated),
            "false-positive" | "false_positive" | "false positive" => Ok(Self::FalsePositive),
            other => Err(format!("unknown status `{other}`")),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Open => "Open",
            Self::Confirmed => "Confirmed",
            Self::Remediated => "Remediated",
            Self::FalsePositive => "False positive",
        }
    }
}

/// What a piece of evidence is, which decides how it is shown: an HTTP exchange keeps its
/// request and response cards; anything else is one body, drawn as code when it names a file,
/// lines or a language and as wrapped text otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvidenceKind {
    #[default]
    Http,
    /// Saved as `code` by an earlier build; still read.
    #[serde(alias = "code")]
    Text,
}
impl EvidenceKind {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_ascii_lowercase().as_str() {
            "http" => Ok(Self::Http),
            "text" | "code" => Ok(Self::Text),
            other => Err(format!("`kind` must be http or text, not `{other}`")),
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Http => "HTTP",
            Self::Text => "Text",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Evidence {
    pub label: String,
    pub host: String,
    pub request: String,
    pub response: String,
    pub at: u64,
    pub hash: String,
    /// Absent in files written before kinds existed, which read as HTTP.
    #[serde(skip_serializing_if = "is_http")]
    pub kind: EvidenceKind,
    /// Text evidence from source: where the lines live, as a path and a line range such as `22-44`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    /// Explicit provenance for submitted evidence; older captures leave this unset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

fn is_http(kind: &EvidenceKind) -> bool {
    *kind == EvidenceKind::Http
}

/// Evidence submitted without creating or sending a Logger exchange.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceInput {
    pub label: String,
    #[serde(default)]
    pub host: String,
    #[serde(default)]
    pub request: String,
    #[serde(default)]
    pub response: String,
    /// `http` (default), `code` or `text`.
    #[serde(default)]
    pub kind: Option<String>,
    /// The body of code or text evidence; HTTP evidence uses `request` and `response`.
    #[serde(default)]
    pub content: String,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub lines: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
}
impl EvidenceInput {
    fn kind(&self) -> Result<EvidenceKind, String> {
        self.kind
            .as_deref()
            .map_or(Ok(EvidenceKind::Http), EvidenceKind::parse)
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.label.trim().is_empty() {
            return Err("Evidence needs a non-empty label".into());
        }
        match self.kind()? {
            EvidenceKind::Http => {
                if self.request.is_empty() && self.response.is_empty() {
                    return Err("HTTP evidence needs request or response content".into());
                }
                if !self.content.is_empty() {
                    return Err("HTTP evidence takes request and response, not content".into());
                }
            }
            EvidenceKind::Text => {
                if self.content.is_empty() {
                    return Err("Text evidence needs content".into());
                }
                if !self.request.is_empty() || !self.response.is_empty() {
                    return Err("Text evidence takes content, not request or response".into());
                }
            }
        }
        Ok(())
    }
    pub fn capture(self, client: &str, at: u64) -> Result<Evidence, String> {
        self.validate()?;
        let kind = self.kind()?;
        let mut evidence = match kind {
            EvidenceKind::Http => {
                Evidence::capture(self.label, self.host, self.request, self.response, at)
            }
            _ => Evidence::capture(self.label, self.host, String::new(), self.content, at),
        };
        evidence.kind = kind;
        if kind == EvidenceKind::Text {
            evidence.path = self.path.filter(|path| !path.trim().is_empty());
            evidence.lines = self.lines.filter(|lines| !lines.trim().is_empty());
            evidence.language = self.language.filter(|language| !language.trim().is_empty());
        }
        evidence.source = Some(format!("MCP · {client}"));
        Ok(evidence)
    }
}

/// A saved finding, or one of its captured HTTP records, in a specific project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FindingReference {
    pub project: String,
    pub id: u64,
    pub evidence: Option<String>,
}
impl FindingReference {
    pub fn uri(&self) -> String {
        let project = percent_encoding::utf8_percent_encode(
            &self.project,
            percent_encoding::NON_ALPHANUMERIC,
        );
        let root = format!("recon://projects/{project}/findings/{}", self.id);
        match &self.evidence {
            Some(hash) => format!("{root}/evidence/{hash}"),
            None => root,
        }
    }
    pub fn parse(uri: &str) -> Result<Self, String> {
        let parts: Vec<_> = uri
            .strip_prefix("recon://projects/")
            .ok_or("Invalid finding reference")?
            .split('/')
            .collect();
        if !matches!(parts.len(), 3 | 5) || parts[1] != "findings" {
            return Err("Invalid finding reference".into());
        }
        let project = percent_encoding::percent_decode_str(parts[0])
            .decode_utf8()
            .map_err(|_| "Invalid finding project")?
            .into_owned();
        let id = parts[2].parse().map_err(|_| "Invalid finding id")?;
        if project.is_empty() || id == 0 {
            return Err("Invalid finding reference".into());
        }
        let evidence = if parts.len() == 5 {
            if parts[3] != "evidence"
                || parts[4].len() != 64
                || !parts[4].bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err("Invalid finding evidence reference".into());
            }
            Some(parts[4].to_ascii_lowercase())
        } else {
            None
        };
        Ok(Self {
            project,
            id,
            evidence,
        })
    }
}
impl Evidence {
    pub fn capture(
        label: String,
        host: String,
        request: String,
        response: String,
        at: u64,
    ) -> Self {
        let hash = sha256_hex(&[request.as_bytes(), response.as_bytes()]);
        Self {
            label,
            host,
            request,
            response,
            at,
            hash,
            kind: EvidenceKind::Http,
            path: None,
            lines: None,
            language: None,
            source: None,
        }
    }
    /// How this evidence is shown. Older files carry no kind, so a capture with no request whose
    /// response is not an HTTP message reads as text.
    pub fn shown_kind(&self) -> EvidenceKind {
        match self.kind {
            EvidenceKind::Http
                if self.request.is_empty()
                    && !self.response.is_empty()
                    && !crate::inspect::is_http_message(&self.response) =>
            {
                EvidenceKind::Text
            }
            kind => kind,
        }
    }
    /// Text that names where it came from reads as code: monospaced, numbered lines.
    pub fn is_code(&self) -> bool {
        self.shown_kind() == EvidenceKind::Text
            && (self.path.is_some() || self.lines.is_some() || self.language.is_some())
    }
    pub fn intact(&self) -> bool {
        self.hash == sha256_hex(&[self.request.as_bytes(), self.response.as_bytes()])
    }
    pub fn reference_id(&self) -> String {
        sha256_hex(&[self.request.as_bytes(), self.response.as_bytes()])
    }
}

/// One line of a finding's history: who changed what, and when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Change {
    pub at: u64,
    pub by: String,
    pub what: String,
}

/// Who a finding or a change belongs to when the person at the keyboard made it.
pub const YOU: &str = "You";
/// The author given to findings that the passive scan files.
pub const PASSIVE_SCAN: &str = "Passive scan";
const MIGRATION_AUTHOR: &str = "Recon";
const HISTORY_CAP: usize = 200;
/// Typing into a field logs one line, not one per pause: the same author making the same
/// kind of change inside this window moves the last line's time instead of adding another.
const COALESCE_MS: u64 = 5 * 60 * 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Finding {
    pub id: u64,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<FindingProject>,
    pub severity: Severity,
    pub status: Status,
    /// Markdown; reproduction steps live under a `## Reproduction` heading.
    pub description: String,
    /// Only read from files written before it merged into `description`; never written.
    #[serde(skip_serializing)]
    pub reproduction: String,
    pub evidence: Vec<Evidence>,
    pub created: u64,
    pub updated: u64,
    /// Who filed it: a person ("You"), an agent's client name or the passive scan.
    pub author: String,
    pub history: Vec<Change>,
}
/// Project identity survives project switches, renames and deletion of the project folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct FindingProject {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_id: Option<u64>,
}
impl Finding {
    pub fn reference(&self) -> FindingReference {
        FindingReference {
            project: self
                .project
                .as_ref()
                .map(|p| p.id.as_str())
                .unwrap_or("temporary")
                .into(),
            id: self
                .project
                .as_ref()
                .and_then(|p| p.local_id)
                .unwrap_or(self.id),
            evidence: None,
        }
    }
}
/// `description` with a `## Reproduction` section holding `text` added at the end.
fn append_reproduction(description: &str, text: &str) -> String {
    let text = text.trim();
    let body = description.trim_end();
    if body.is_empty() {
        format!("{REPRODUCTION_HEADING}\n\n{text}")
    } else {
        format!("{body}\n\n{REPRODUCTION_HEADING}\n\n{text}")
    }
}
const REPRODUCTION_HEADING: &str = "## Reproduction";
/// Puts `text` under the description's `## Reproduction` heading: replaces that section (up to the
/// next `## ` heading or the end) when there is one, otherwise appends it.
pub fn set_reproduction_section(description: &str, text: &str) -> String {
    let mut offset = 0;
    let mut start = None;
    let mut end = description.len();
    let mut fenced = false;
    for line in description.split_inclusive('\n') {
        let trimmed = line.trim_end();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
        } else if !fenced {
            if start.is_none() && trimmed.starts_with(REPRODUCTION_HEADING) {
                start = Some(offset);
            } else if start.is_some() && trimmed.starts_with("## ") {
                end = offset;
                break;
            }
        }
        offset += line.len();
    }
    let Some(start) = start else {
        return append_reproduction(description, text);
    };
    let before = &description[..start];
    let after = &description[end..];
    let mut out = format!("{before}{REPRODUCTION_HEADING}\n\n{}", text.trim());
    if after.is_empty() {
        return out;
    }
    out.push_str("\n\n");
    out.push_str(after);
    out
}
impl Finding {
    pub(crate) fn set_title(&mut self, title: String, by: &str, now: u64) -> bool {
        if self.title == title {
            return false;
        }
        self.title = title;
        self.record(by, "Title edited", now);
        true
    }

    pub(crate) fn set_description(&mut self, description: String, by: &str, now: u64) -> bool {
        if self.description == description {
            return false;
        }
        self.description = description;
        self.record(by, "Description edited", now);
        true
    }

    pub(crate) fn set_severity(&mut self, severity: Severity, by: &str, now: u64) -> bool {
        if self.severity == severity {
            return false;
        }
        let what = format!("Severity {} → {}", self.severity.label(), severity.label());
        self.severity = severity;
        self.record(by, what, now);
        true
    }

    pub(crate) fn set_status(&mut self, status: Status, by: &str, now: u64) -> bool {
        if self.status == status {
            return false;
        }
        let what = match status {
            Status::Confirmed => "Confirmed".to_string(),
            other => format!("Status {} → {}", self.status.label(), other.label()),
        };
        self.status = status;
        self.record(by, what, now);
        true
    }

    pub(crate) fn attach_evidence(&mut self, evidence: Evidence, by: &str, now: u64) -> bool {
        if self.evidence.iter().any(|held| held.hash == evidence.hash) {
            return false;
        }
        self.evidence.push(evidence);
        self.record(by, "Evidence attached", now);
        true
    }

    /// Moves a legacy `reproduction` into the description under a `## Reproduction` heading and
    /// notes it in the history. Returns whether anything changed; a second call changes nothing.
    pub fn merge_reproduction(&mut self, now: u64) -> bool {
        let reproduction = std::mem::take(&mut self.reproduction);
        let reproduction = reproduction.trim();
        if reproduction.is_empty() {
            return false;
        }
        self.description = append_reproduction(&self.description, reproduction);
        self.history.push(Change {
            at: now,
            by: MIGRATION_AUTHOR.to_string(),
            what: "Reproduction merged into the description".to_string(),
        });
        if self.history.len() > HISTORY_CAP {
            self.history.remove(0);
        }
        true
    }
    /// Notes a change in the history and stamps `updated`.
    pub fn record(&mut self, by: &str, what: impl Into<String>, now: u64) {
        let by = if by.is_empty() { YOU } else { by };
        let what = what.into();
        self.updated = now;
        if let Some(last) = self.history.last_mut()
            && last.by == by
            && last.what == what
            && now.saturating_sub(last.at) < COALESCE_MS
        {
            last.at = now;
            return;
        }
        self.history.push(Change {
            at: now,
            by: by.to_string(),
            what,
        });
        if self.history.len() > HISTORY_CAP {
            self.history.remove(0);
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Findings {
    pub findings: Vec<Finding>,
    pub next_id: u64,
    pub redactions: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) imported_projects: Vec<String>,
}
impl Findings {
    const FILE: &'static str = "findings.json";
    pub fn is_empty(&self) -> bool {
        self.findings.is_empty()
    }
    pub fn len(&self) -> usize {
        self.findings.len()
    }
    pub fn get(&self, id: u64) -> Option<&Finding> {
        self.findings.iter().find(|finding| finding.id == id)
    }
    pub fn get_mut(&mut self, id: u64) -> Option<&mut Finding> {
        self.findings.iter_mut().find(|finding| finding.id == id)
    }
    pub fn add(&mut self, mut finding: Finding, now: u64) -> u64 {
        self.next_id = self.next_id.max(1);
        finding.id = self.next_id;
        self.next_id += 1;
        finding.created = now;
        finding.updated = now;
        if finding.author.is_empty() {
            finding.author = YOU.to_string();
        }
        if finding.history.is_empty() {
            let by = finding.author.clone();
            finding.history.push(Change {
                at: now,
                by,
                what: "Filed".to_string(),
            });
        }
        let id = finding.id;
        self.findings.push(finding);
        id
    }
    pub fn remove(&mut self, id: u64) {
        self.findings.retain(|finding| finding.id != id);
    }
    pub fn load(dir: &std::path::Path) -> Result<Self, String> {
        Self::load_with_migration(dir, true)
    }
    pub(crate) fn read_legacy(dir: &std::path::Path) -> Result<Self, String> {
        Self::load_with_migration(dir, false)
    }
    fn load_with_migration(dir: &std::path::Path, persist: bool) -> Result<Self, String> {
        let path = dir.join(Self::FILE);
        let mut findings: Self = match std::fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).map_err(|error| {
                format!(
                    "Could not restore Findings: {error}. The original file has been kept: {}",
                    path.display()
                )
            })?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                return Err(format!(
                    "Could not read Findings: {error}. The original file has been kept: {}",
                    path.display()
                ));
            }
        };
        let mut ids = std::collections::HashSet::new();
        if findings
            .findings
            .iter()
            .any(|finding| finding.id == 0 || !ids.insert(finding.id))
        {
            return Err(
                "Findings contain duplicate or invalid IDs; the original file has been kept".into(),
            );
        }
        let now = crate::logger::now_ms();
        let mut migrated = false;
        for finding in &mut findings.findings {
            migrated |= finding.merge_reproduction(now);
        }
        if migrated && persist {
            // Written straight back so the merge happens once and the old key is gone from disk.
            findings
                .save(dir)
                .map_err(|error| format!("Could not save migrated Findings: {error}"))?;
        }
        let highest = findings.findings.iter().map(|f| f.id).max().unwrap_or(0);
        findings.next_id = findings
            .next_id
            .max(highest.checked_add(1).ok_or("Finding IDs are exhausted")?)
            .max(1);
        Ok(findings)
    }
    pub fn save(&self, dir: &std::path::Path) -> std::io::Result<()> {
        let path = dir.join(Self::FILE);
        // Never replace an unreadable original with a new, apparently empty collection.
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                serde_json::from_str::<Self>(&text).map_err(|error| {
                    std::io::Error::new(std::io::ErrorKind::InvalidData, format!("Findings could not be saved because the original file is damaged: {error}. The original file has been kept: {}", path.display()))
                })?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::paths::write_atomically(&path, &text)
    }
}

pub const DEFAULT_REDACTIONS: [&str; 6] = [
    "authorization",
    "cookie",
    "set-cookie",
    "x-api-key",
    "token",
    "password",
];

pub fn redact(message: &str, extra: &[String]) -> String {
    let mut names: Vec<String> = DEFAULT_REDACTIONS.iter().map(|n| n.to_string()).collect();
    names.extend(extra.iter().map(|n| n.trim().to_ascii_lowercase()));
    names.retain(|name| !name.is_empty());
    let mut out = String::with_capacity(message.len());
    for (index, line) in message.split('\n').enumerate() {
        if index > 0 {
            out.push('\n');
        }
        out.push_str(&redact_line(line, &names, index == 0));
    }
    out
}
fn redact_line(line: &str, names: &[String], is_request_line: bool) -> String {
    let (content, cr) = match line.strip_suffix('\r') {
        Some(rest) => (rest, "\r"),
        None => (line, ""),
    };
    if !is_request_line
        && let Some((name, value)) = content.split_once(':')
        && !value.is_empty()
        && name
            .trim()
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && sensitive(names, name)
    {
        return format!("{name}: [redacted]{cr}");
    }
    format!(
        "{}{cr}",
        redact_json_strings(&redact_params(content, names), names)
    )
}
/// A name is sensitive when it is listed, or when it carries one of the built-in words, so
/// `Proxy-Authorization`, `X-Auth-Token` and `access_token` are covered along with the exact names.
fn sensitive(names: &[String], name: &str) -> bool {
    let name = name.trim().to_ascii_lowercase();
    if name.is_empty() {
        return false;
    }
    names.iter().any(|n| n == &name)
        || [
            "authorization",
            "token",
            "password",
            "passwd",
            "secret",
            "api-key",
            "api_key",
            "apikey",
            "cookie",
        ]
        .iter()
        .any(|word| name.contains(word))
}
/// `"password": "hunter2"` in a JSON body has no `=` for `redact_params` to find.
fn redact_json_strings(text: &str, names: &[String]) -> String {
    static PAIR: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#""([^"\\]*)"(\s*:\s*)"(?:[^"\\]|\\.)*""#).unwrap()
    });
    if !text.contains('"') {
        return text.to_string();
    }
    PAIR.replace_all(text, |caps: &regex::Captures| {
        if sensitive(names, &caps[1]) {
            format!("\"{}\"{}\"[redacted]\"", &caps[1], &caps[2])
        } else {
            caps[0].to_string()
        }
    })
    .into_owned()
}
fn redact_params(text: &str, names: &[String]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut token = String::new();
    let flush = |token: &mut String, out: &mut String| {
        if let Some((name, _)) = token.split_once('=') {
            let bare = name.rsplit(['?', '&', ' ']).next().unwrap_or(name);
            if sensitive(names, bare) {
                let prefix = &name[..name.len() - bare.len()];
                out.push_str(prefix);
                out.push_str(bare);
                out.push_str("=[redacted]");
                token.clear();
                return;
            }
        }
        out.push_str(token);
        token.clear();
    };
    for ch in text.chars() {
        if ch == '&' || ch == '?' || ch == ' ' {
            flush(&mut token, &mut out);
            out.push(ch);
        } else {
            token.push(ch);
        }
    }
    flush(&mut token, &mut out);
    out
}

/// A code fence longer than any backtick run at the start of a line (indented or not) in `body`,
/// so the text cannot close its own block.
fn fence_for(body: &str) -> String {
    let longest = body
        .lines()
        .map(|line| {
            line.trim_start_matches(' ')
                .chars()
                .take_while(|c| *c == '`')
                .count()
        })
        .max()
        .unwrap_or(0);
    "`".repeat(longest.max(2) + 1)
}
pub fn markdown_report(
    findings: &[Finding],
    title: &str,
    redactions: &[String],
    at_label: &str,
) -> String {
    let mut out = format!("# {title}\n\n_Generated {at_label}_\n\n");
    let mut ordered: Vec<&Finding> = findings.iter().collect();
    ordered.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.id.cmp(&b.id)));
    out.push_str("## Summary\n\n");
    if ordered.is_empty() {
        out.push_str("No findings recorded.\n\n");
    } else {
        out.push_str("| # | Severity | Status | Title |\n|---|---|---|---|\n");
        for finding in &ordered {
            out.push_str(&format!(
                "| {} | {} | {} | {} |\n",
                finding.id,
                finding.severity.label(),
                finding.status.label(),
                escape_cell(&finding.title)
            ));
        }
        out.push('\n');
    }
    for finding in &ordered {
        out.push_str(&format!(
            "## {}. {} ({})\n\n",
            finding.id,
            heading(&finding.title),
            finding.severity.label()
        ));
        out.push_str(&format!("**Status:** {}\n\n", finding.status.label()));
        if !finding.description.trim().is_empty() {
            out.push_str(&format!("{}\n\n", finding.description.trim()));
        }
        for evidence in &finding.evidence {
            out.push_str(&format!("### Evidence — {}\n\n", heading(&evidence.label)));
            out.push_str(&format!(
                "- SHA-256: `{}`{}\n\n",
                evidence.hash,
                if evidence.intact() {
                    ""
                } else {
                    " (evidence altered since capture)"
                }
            ));
            match evidence.shown_kind() {
                EvidenceKind::Http => {
                    if !evidence.request.trim().is_empty() {
                        let body = redact(&evidence.request, redactions);
                        let fence = fence_for(&body);
                        out.push_str(&format!(
                            "Request:\n\n{fence}http\n{}\n{fence}\n\n",
                            body.trim_end()
                        ));
                    }
                    if !evidence.response.trim().is_empty() {
                        let body = redact(&evidence.response, redactions);
                        let fence = fence_for(&body);
                        out.push_str(&format!(
                            "Response:\n\n{fence}http\n{}\n{fence}\n\n",
                            body.trim_end()
                        ));
                    }
                }
                EvidenceKind::Text if evidence.is_code() => {
                    let place = match (&evidence.path, &evidence.lines) {
                        (Some(path), Some(lines)) => Some(format!("{path}:{lines}")),
                        (Some(path), None) => Some(path.clone()),
                        (None, Some(lines)) => Some(format!("lines {lines}")),
                        (None, None) => None,
                    };
                    if let Some(place) = place {
                        out.push_str(&format!("Source: `{place}`\n\n"));
                    }
                    let body = redact(&evidence.response, redactions);
                    let fence = fence_for(&body);
                    out.push_str(&format!(
                        "{fence}{}\n{}\n{fence}\n\n",
                        evidence.language.as_deref().unwrap_or(""),
                        body.trim_end()
                    ));
                }
                EvidenceKind::Text => {
                    for line in redact(&evidence.response, redactions).trim_end().lines() {
                        out.push_str(&format!("> {line}\n"));
                    }
                    out.push('\n');
                }
            }
        }
    }
    out
}
fn heading(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        "Untitled".to_string()
    } else {
        text.to_string()
    }
}
fn escape_cell(text: &str) -> String {
    text.replace('|', "\\|").replace('\n', " ")
}

#[cfg(test)]
#[path = "finding/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "finding/history_tests.rs"]
mod history_tests;

#[cfg(test)]
#[path = "finding/reproduction_tests.rs"]
mod reproduction_tests;
