use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::Path;
pub mod store;
pub const DEFAULT_LIMIT: usize = 2000;
pub const MAX_PERSISTED_RESPONSE: usize = 256 * 1024;
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    #[default]
    Repeater,
    Intruder,
    Mcp,
    Proxy,
}
impl Tool {
    pub fn label(self) -> &'static str {
        match self {
            Tool::Repeater => "Repeater",
            Tool::Intruder => "Intruder",
            Tool::Mcp => "MCP",
            Tool::Proxy => "Proxy",
        }
    }
    pub fn rank(self) -> u8 {
        match self {
            Tool::Intruder => 0,
            Tool::Proxy => 1,
            Tool::Repeater | Tool::Mcp => 2,
        }
    }
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub id: u64,
    pub at: u64,
    pub tool: Tool,
    pub client: String,
    pub method: String,
    pub host: String,
    pub target: String,
    pub status: Option<u16>,
    pub request: String,
    pub response: String,
    /// Original reference-bearing request, returned through MCP instead of resolved credentials.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_file: Option<String>,
    pub bytes: usize,
    pub millis: u64,
    pub error: String,
    pub response_dropped: bool,
    pub content_type: String,
    pub edited: bool,
    pub tls: bool,
    pub notes: String,
}
impl Entry {
    pub fn agent_request(&self) -> &str {
        self.request_template.as_deref().unwrap_or(&self.request)
    }
    pub fn failed(&self) -> bool {
        !self.error.is_empty()
    }
    pub fn class(&self) -> Option<u8> {
        self.status.map(|status| (status / 100) as u8)
    }
    pub(crate) fn persisted(&self) -> Self {
        self.clone()
    }
    fn persisted_in(&self, directory: &Path) -> std::io::Result<Self> {
        let mut stored = self.clone();
        if !stored.request.is_empty() {
            stored.request_file = None;
        }
        if !stored.response.is_empty() {
            stored.response_file = None;
        }
        if stored.request.len() > MAX_PERSISTED_RESPONSE {
            stored.request_file = Some(crate::paths::store_message(directory, &stored.request)?);
            stored.request.clear();
        }
        if stored.response.len() > MAX_PERSISTED_RESPONSE {
            stored.response_file = Some(crate::paths::store_message(directory, &stored.response)?);
            stored.response.clear();
        }
        Ok(stored)
    }
    fn restore_messages(&mut self, directory: &Path) {
        for (key, text) in [
            (&self.request_file, &mut self.request),
            (&self.response_file, &mut self.response),
        ] {
            if let Some(key) = key {
                match crate::paths::load_message(directory, key) {
                    Ok(restored) => *text = restored,
                    Err(error) => {
                        self.notes = format!("{}\nSaved message unavailable: {error}", self.notes)
                            .trim()
                            .to_owned();
                        if self.error.is_empty() {
                            self.error = format!("Saved message unavailable: {error}");
                        }
                    }
                }
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub id: u64,
    pub at: u64,
    pub tool: Tool,
    pub client: String,
    pub method: String,
    pub host: String,
    pub target: String,
    pub status: Option<u16>,
    pub bytes: usize,
    pub millis: u64,
    pub failed: bool,
    pub cancelled: bool,
    pub content_type: String,
    pub edited: bool,
    pub tls: bool,
}
impl Entry {
    pub fn summary(&self) -> Summary {
        Summary {
            id: self.id,
            at: self.at,
            tool: self.tool,
            client: self.client.clone(),
            method: self.method.clone(),
            host: self.host.clone(),
            target: self.target.clone(),
            status: self.status,
            bytes: self.bytes,
            millis: self.millis,
            failed: self.failed(),
            cancelled: self.error == "Cancelled",
            content_type: self.content_type.clone(),
            edited: self.edited,
            tls: self.tls,
        }
    }
}
pub fn content_type_of(response: &str) -> String {
    crate::format::header_value(response, "content-type")
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default()
}
#[derive(Clone, Debug, Default)]
pub struct Capture {
    pub hosts: Vec<String>,
    pub classes: Vec<u8>,
    pub query: crate::query::Query,
    pub scope: Vec<String>,
}
impl Capture {
    pub fn everything() -> Self {
        Self::default()
    }
    pub fn wants(&self, entry: &Entry) -> bool {
        if !self.host_wanted(&entry.host) {
            return false;
        }
        if !self.query.matches_in(entry, &self.scope) {
            return false;
        }
        if entry.failed() {
            return true;
        }
        self.classes.is_empty()
            || entry
                .class()
                .is_some_and(|class| self.classes.contains(&class))
    }
    fn host_wanted(&self, host: &str) -> bool {
        if self.hosts.is_empty() {
            return true;
        }
        let host = host.to_lowercase();
        self.hosts.iter().any(|wanted| {
            let wanted = wanted.trim().to_lowercase();
            !wanted.is_empty() && (host == wanted || host.ends_with(&format!(".{wanted}")))
        })
    }
}
#[derive(Clone)]
pub struct Log {
    entries: VecDeque<Entry>,
    next_id: u64,
    /// Bumped on every change to the entries, so views can cache what they derive from them.
    revision: u64,
    limit: usize,
    pub capture: Capture,
    pub dropped: u64,
    /// Rows removed on purpose since the file was last rewritten. The file holds more rows than
    /// memory does, so a rewrite keeps every row that is neither in memory nor listed here.
    removed: std::cell::RefCell<Removed>,
}
#[derive(Clone, Default)]
struct Removed {
    ids: std::collections::HashSet<u64>,
    tools: Vec<Tool>,
    all: bool,
}
impl Default for Log {
    fn default() -> Self {
        Self::new(DEFAULT_LIMIT)
    }
}
impl Log {
    pub fn new(limit: usize) -> Self {
        Self {
            entries: VecDeque::new(),
            next_id: 1,
            revision: 0,
            limit: limit.max(1),
            capture: Capture::everything(),
            dropped: 0,
            removed: Default::default(),
        }
    }
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter()
    }
    pub fn len(&self) -> usize {
        self.entries.len()
    }
    pub fn revision(&self) -> u64 {
        self.revision
    }
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
    pub fn get(&self, id: u64) -> Option<&Entry> {
        // Ids only ever grow along the log, so the newest rows are found without a scan.
        let at = self.entries.partition_point(|entry| entry.id < id);
        match self.entries.get(at) {
            Some(entry) if entry.id == id => Some(entry),
            _ => self.entries.iter().find(|entry| entry.id == id),
        }
    }
    pub fn record(&mut self, mut entry: Entry) -> Option<u64> {
        if !self.capture.wants(&entry) {
            return None;
        }
        while self.entries.len() >= self.limit {
            let Some(at) = self.evictable(entry.tool) else {
                self.dropped += 1;
                return None;
            };
            self.entries.remove(at);
            self.revision += 1;
        }
        entry.id = self.next_id;
        self.next_id += 1;
        let id = entry.id;
        self.entries.push_back(entry);
        self.revision += 1;
        Some(id)
    }
    fn evictable(&self, incoming: Tool) -> Option<usize> {
        (0..=incoming.rank()).find_map(|rank| {
            self.entries
                .iter()
                .position(|entry| entry.tool.rank() == rank)
        })
    }
    pub fn complete(&mut self, id: u64, finish: impl FnOnce(&mut Entry)) -> bool {
        let at = self.entries.partition_point(|entry| entry.id < id);
        let at = match self.entries.get(at) {
            Some(entry) if entry.id == id => Some(at),
            _ => self.entries.iter().position(|entry| entry.id == id),
        };
        match at.and_then(|at| self.entries.get_mut(at)) {
            Some(entry) => {
                finish(entry);
                entry.content_type = content_type_of(&entry.response);
                self.revision += 1;
                true
            }
            None => false,
        }
    }
    /// Empties the log, on disk too: the next rewrite drops older rows and archives as well.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.removed.borrow_mut().all = true;
        self.revision += 1;
    }
    /// Removes one tool's rows everywhere, including older rows that only the file still holds.
    pub fn purge_tool(&mut self, tool: Tool) {
        self.entries.retain(|entry| entry.tool != tool);
        self.removed.borrow_mut().tools.push(tool);
        self.revision += 1;
    }
    /// True once a rewrite is due to a clear, so archives go too.
    pub fn cleared(&self) -> bool {
        self.removed.borrow().all
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&Entry) -> bool) {
        let mut gone = Vec::new();
        self.entries.retain(|entry| {
            let kept = keep(entry);
            if !kept {
                gone.push(entry.id);
            }
            kept
        });
        self.removed.borrow_mut().ids.extend(gone);
        self.revision += 1;
    }
    /// Put a removed entry back where its id belongs. Returns false when the id is taken or
    /// the log is already full, so an undo never evicts newer traffic.
    pub fn restore(&mut self, entry: Entry) -> bool {
        if self.entries.len() >= self.limit || self.get(entry.id).is_some() {
            return false;
        }
        self.removed.borrow_mut().ids.remove(&entry.id);
        let at = self.entries.partition_point(|held| held.id < entry.id);
        self.entries.insert(at, entry);
        self.revision += 1;
        true
    }
    pub fn append(path: &Path, entry: &Entry) -> std::io::Result<()> {
        use std::io::Write;
        let _messages =
            crate::paths::message_write(path.parent().unwrap_or_else(|| Path::new(".")));
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let line = match serde_json::to_string(
            &entry.persisted_in(path.parent().unwrap_or_else(|| Path::new(".")))?,
        ) {
            Ok(line) => line,
            Err(error) => return Err(std::io::Error::other(error)),
        };
        let _guard = store::lock();
        let mut file = private_append(path)?;
        let length = file.metadata()?.len();
        if let Err(error) = writeln!(file, "{line}") {
            // A retry must not leave a partial JSON line before the next entry.
            file.set_len(length)?;
            return Err(error);
        }
        Ok(())
    }
    /// A durable batch append either commits every entry or restores the original length.
    pub fn append_batch(path: &Path, entries: &[Entry]) -> std::io::Result<()> {
        use std::io::Write;
        let directory = path.parent().unwrap_or_else(|| Path::new("."));
        let _messages = crate::paths::message_write(directory);
        std::fs::create_dir_all(directory)?;
        let mut text = Vec::new();
        for entry in entries {
            serde_json::to_writer(&mut text, &entry.persisted_in(directory)?)?;
            text.push(b'\n');
        }
        let _guard = store::lock();
        let mut file = private_append(path)?;
        let length = file.metadata()?.len();
        if let Err(error) = file.write_all(&text).and_then(|_| file.sync_all()) {
            file.set_len(length)?;
            file.sync_all()?;
            return Err(error);
        }
        store::rewritten(path);
        Ok(())
    }
    /// Reads only the newest `limit` rows from the end of the file; older rows stay on disk.
    pub fn load(path: &Path, limit: usize) -> Self {
        let mut log = Self::new(limit);
        let mut entries: Vec<Entry> = store::tail(path, log.limit, |line| {
            serde_json::from_slice::<Entry>(line).ok()
        });
        for entry in &mut entries {
            entry.restore_messages(path.parent().unwrap_or_else(|| Path::new(".")));
        }
        trim(&mut entries, log.limit);
        log.next_id = entries.iter().map(|entry| entry.id).max().unwrap_or(0) + 1;
        log.entries = entries.into();
        log
    }
    /// Rewrites the file from memory. `load` reads only the newest rows, so rows that are not in
    /// memory stay in the file unless they were removed on purpose (a delete, a clear).
    pub fn compact(&self, path: &Path, pending: &[Entry]) -> std::io::Result<()> {
        let _messages =
            crate::paths::message_write(path.parent().unwrap_or_else(|| Path::new(".")));
        let mut text = String::new();
        let mut entries: Vec<_> = self.entries.iter().chain(pending).collect();
        entries.sort_by_key(|entry| entry.id);
        entries.dedup_by_key(|entry| entry.id);
        let removed = self.removed.borrow();
        if !removed.all {
            #[derive(serde::Deserialize)]
            struct Row {
                id: u64,
                #[serde(default)]
                tool: Tool,
            }
            let held: std::collections::HashSet<u64> = entries.iter().map(|e| e.id).collect();
            if let Ok(file) = std::fs::File::open(path) {
                use std::io::BufRead;
                for line in std::io::BufReader::new(file).lines().map_while(Result::ok) {
                    if serde_json::from_str::<Row>(&line).is_ok_and(|row| {
                        !held.contains(&row.id)
                            && !removed.ids.contains(&row.id)
                            && !removed.tools.contains(&row.tool)
                    }) {
                        text.push_str(&line);
                        text.push('\n');
                    }
                }
            }
        }
        drop(removed);
        for entry in entries {
            match serde_json::to_string(
                &entry.persisted_in(path.parent().unwrap_or_else(|| Path::new(".")))?,
            ) {
                Ok(line) => {
                    text.push_str(&line);
                    text.push('\n');
                }
                Err(error) => return Err(std::io::Error::other(error)),
            }
        }
        let _guard = store::lock();
        crate::paths::write_atomically(path, &text)?;
        store::rewritten(path);
        *self.removed.borrow_mut() = Removed::default();
        Ok(())
    }
}
/// History holds the requests as they were sent, credentials included, so the file is owner-only.
fn private_append(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}
fn trim(entries: &mut Vec<Entry>, limit: usize) {
    let excess = entries.len().saturating_sub(limit);
    if excess == 0 {
        return;
    }
    let mut budgets = [0usize; 3];
    let mut left = excess;
    for (rank, budget) in budgets.iter_mut().enumerate() {
        let count = entries
            .iter()
            .filter(|entry| entry.tool.rank() as usize == rank)
            .count();
        *budget = left.min(count);
        left -= *budget;
    }
    entries.retain(|entry| {
        let budget = &mut budgets[entry.tool.rank() as usize];
        if *budget == 0 {
            return true;
        }
        *budget -= 1;
        false
    });
}
pub fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_millis() as u64)
        .unwrap_or_default()
}
pub fn local_clock(at: u64) -> String {
    clock_against(at, now_ms())
}
fn clock_against(at: u64, today: u64) -> String {
    let zone = jiff::tz::TimeZone::system();
    let Ok(stamp) = jiff::Timestamp::from_millisecond(at as i64) else {
        return "--:--:--".to_string();
    };
    let local = stamp.to_zoned(zone.clone());
    let time = format!(
        "{:02}:{:02}:{:02}",
        local.hour(),
        local.minute(),
        local.second()
    );
    let now = jiff::Timestamp::from_millisecond(today as i64)
        .map(|stamp| stamp.to_zoned(zone))
        .ok();
    match now {
        Some(now) if now.date() == local.date() => time,
        _ => format!("{} {} {time}", local.day(), month_name(local.month())),
    }
}
/// A compact local time for people: `HH:MM` today, `8 Oct 13:24` earlier this year, `8 Oct 2025 13:24` in another year.
pub fn stamp(at: u64, now: u64) -> String {
    stamp_in(at, now, &jiff::tz::TimeZone::system())
}
/// `stamp`, except that yesterday reads as "yesterday" (for list rows that have no room for a date).
pub fn stamp_relative(at: u64, now: u64) -> String {
    let zone = jiff::tz::TimeZone::system();
    match (zoned_in(at, &zone), zoned_in(now, &zone)) {
        (Some(then), Some(today)) if today.date().yesterday().ok() == Some(then.date()) => {
            "yesterday".to_string()
        }
        _ => stamp_in(at, now, &zone),
    }
}
fn zoned_in(ms: u64, zone: &jiff::tz::TimeZone) -> Option<jiff::Zoned> {
    jiff::Timestamp::from_millisecond(ms as i64)
        .ok()
        .map(|stamp| stamp.to_zoned(zone.clone()))
}
fn stamp_in(at: u64, now: u64, zone: &jiff::tz::TimeZone) -> String {
    let Some(local) = zoned_in(at, zone) else {
        return "--:--".to_string();
    };
    let time = format!("{:02}:{:02}", local.hour(), local.minute());
    match zoned_in(now, zone) {
        Some(today) if today.date() == local.date() => time,
        Some(today) if today.year() == local.year() => {
            format!("{} {} {time}", local.day(), month_name(local.month()))
        }
        _ => format!(
            "{} {} {} {time}",
            local.day(),
            month_name(local.month()),
            local.year()
        ),
    }
}
fn month_name(month: i8) -> &'static str {
    const NAMES: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    NAMES
        .get((month as usize).saturating_sub(1))
        .copied()
        .unwrap_or("???")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_rows(path: &Path, ids: std::ops::RangeInclusive<u64>) {
        for id in ids {
            Log::append(
                path,
                &Entry {
                    id,
                    ..Default::default()
                },
            )
            .unwrap();
        }
    }

    #[test]
    fn a_delete_keeps_every_row_it_did_not_name_and_a_clear_drops_them_all() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        write_rows(&path, 1..=10);
        let mut log = Log::load(&path, 3);
        // Memory holds 8, 9, 10; deleting 8 must not bring it back nor lose 1..=7.
        log.retain(|entry| entry.id != 8);
        log.compact(&path, &[]).unwrap();
        let ids = |limit| -> Vec<u64> {
            Log::load(&path, limit)
                .entries()
                .map(|entry| entry.id)
                .collect()
        };
        assert_eq!(ids(100), vec![1, 2, 3, 4, 5, 6, 7, 9, 10]);
        // Rows that memory evicted stay on disk through a later delete.
        let mut log = Log::load(&path, 2);
        log.retain(|entry| entry.id != 10);
        log.compact(&path, &[]).unwrap();
        assert_eq!(ids(100), vec![1, 2, 3, 4, 5, 6, 7, 9]);
        log.clear();
        log.compact(&path, &[]).unwrap();
        assert!(ids(100).is_empty());
    }

    #[test]
    fn purging_one_tool_removes_its_older_rows_but_not_other_tools() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("history.jsonl");
        for (id, tool) in [(1, Tool::Proxy), (2, Tool::Repeater), (3, Tool::Repeater)] {
            Log::append(
                &path,
                &Entry {
                    id,
                    tool,
                    ..Default::default()
                },
            )
            .unwrap();
        }
        let mut log = Log::load(&path, 1);
        log.purge_tool(Tool::Repeater);
        log.compact(&path, &[]).unwrap();
        let ids: Vec<u64> = Log::load(&path, 100).entries().map(|e| e.id).collect();
        assert_eq!(ids, vec![1]);
    }
}
