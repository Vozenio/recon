use serde::{Deserialize, Serialize};
use std::path::PathBuf;
const INDEX_FILE: &str = "projects/index.json";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectMeta {
    pub id: String,
    pub name: String,
    pub created: u64,
    pub last_opened: u64,
    pub archived: bool,
}
impl ProjectMeta {
    pub fn dir(&self) -> Option<PathBuf> {
        Some(crate::paths::projects_root()?.join(&self.id))
    }
    /// Reserves a new directory without replacing unindexed project data.
    pub fn create_dir(&self) -> std::io::Result<PathBuf> {
        let dir = self
            .dir()
            .ok_or_else(|| std::io::Error::other("Could not locate the project directory"))?;
        if let Some(parent) = dir.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::create_dir(&dir).map_err(|error| std::io::Error::new(error.kind(), format!("Could not create {}: {error}. If this folder already exists, choose another project name or recover its files first", dir.display())))?;
        Ok(dir)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectIndex {
    pub current: Option<String>,
    pub projects: Vec<ProjectMeta>,
}
impl ProjectIndex {
    pub fn get(&self, id: &str) -> Option<&ProjectMeta> {
        self.projects.iter().find(|meta| meta.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut ProjectMeta> {
        self.projects.iter_mut().find(|meta| meta.id == id)
    }
    pub fn contains(&self, id: &str) -> bool {
        self.projects.iter().any(|meta| meta.id == id)
    }
    pub fn upsert(&mut self, meta: ProjectMeta) {
        match self.get_mut(&meta.id) {
            Some(existing) => *existing = meta,
            None => self.projects.push(meta),
        }
        self.sort();
    }
    pub fn remove(&mut self, id: &str) {
        self.projects.retain(|meta| meta.id != id);
        if self.current.as_deref() == Some(id) {
            self.current = None;
        }
    }
    fn sort(&mut self) {
        self.projects
            .sort_by(|a, b| b.last_opened.cmp(&a.last_opened).then(a.name.cmp(&b.name)));
    }
    pub fn fresh_id(&self, name: &str) -> String {
        let base = slugify(name);
        if !self.contains(&base) {
            return base;
        }
        for n in 2.. {
            let candidate = format!("{base}-{n}");
            if !self.contains(&candidate) {
                return candidate;
            }
        }
        unreachable!("the integer range is unbounded")
    }
}
pub fn slugify(name: &str) -> String {
    let mut slug = String::new();
    let mut pending_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !slug.is_empty() {
                slug.push('-');
            }
            pending_dash = false;
            slug.extend(ch.to_lowercase());
        } else {
            pending_dash = true;
        }
    }
    if slug.is_empty() {
        return "project".to_string();
    }
    slug
}
pub fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
#[derive(Clone, Debug, Default)]
pub enum ActiveProject {
    Disk(ProjectMeta),
    #[default]
    Temporary,
}
impl ActiveProject {
    pub fn dir(&self) -> Option<PathBuf> {
        match self {
            ActiveProject::Disk(meta) => meta.dir(),
            ActiveProject::Temporary => None,
        }
    }
    pub fn is_temporary(&self) -> bool {
        matches!(self, ActiveProject::Temporary)
    }
    pub fn name(&self) -> String {
        match self {
            ActiveProject::Disk(meta) => meta.name.clone(),
            ActiveProject::Temporary => "Temporary".to_string(),
        }
    }
    pub fn id(&self) -> Option<&str> {
        match self {
            ActiveProject::Disk(meta) => Some(&meta.id),
            ActiveProject::Temporary => None,
        }
    }
}
fn has_legacy_data() -> bool {
    crate::settings::path().is_some_and(|path| path.exists())
        || crate::session::path().is_some_and(|path| path.exists())
}
pub fn boot(settings: &crate::settings::Settings) -> ActiveProject {
    migrate_projects_out_of_documents();
    let Ok(mut index) = load_index_checked() else {
        return ActiveProject::Temporary;
    };
    let pick = index
        .current
        .clone()
        .filter(|id| index.contains(id))
        .or_else(|| index.projects.first().map(|meta| meta.id.clone()));
    if let Some(id) = pick {
        if let Some(dir) = index.get(&id).and_then(ProjectMeta::dir) {
            let _ = std::fs::create_dir_all(&dir);
        }
        if let Some(meta) = index.get_mut(&id) {
            meta.last_opened = now();
        }
        index.current = Some(id.clone());
        let _ = save_index(&index);
        return ActiveProject::Disk(index.get(&id).cloned().unwrap_or_default());
    }
    if has_legacy_data() {
        let id = index.fresh_id("Default");
        let meta = ProjectMeta {
            id: id.clone(),
            name: "Default".to_string(),
            created: now(),
            last_opened: now(),
            archived: false,
        };
        let Some(dir) = meta.dir() else {
            return ActiveProject::Temporary;
        };
        let migrated: std::io::Result<()> = (|| {
            std::fs::create_dir_all(&dir)?;
            settings.extract_project().save(&dir)?;
            // Carry the immutable messages over before publishing any indexes that reference them.
            if let Some(source) = crate::paths::state_dir() {
                let messages = source.join("messages");
                if messages.try_exists()? {
                    copy_dir(&messages, &dir.join("messages"))?;
                }
            }
            if let Some(src) = crate::session::path() {
                copy_workspace_index(&src, &crate::session::path_in(&dir))?;
            }
            if let Some(src) = crate::paths::state_dir().map(|d| d.join(HISTORY_FILE)) {
                copy_workspace_index(&src, &dir.join(HISTORY_FILE))?;
            }
            if let Some(source) = crate::paths::state_dir() {
                for file in [crate::resource::FILE, "resource-draft.json"] {
                    copy_workspace_index(&source.join(file), &dir.join(file))?;
                }
            }
            Ok(())
        })();
        if migrated.is_err() {
            // The global workspace is still complete and can be opened in Temporary mode.
            return ActiveProject::Temporary;
        }
        index.upsert(meta.clone());
        index.current = Some(id);
        if save_index(&index).is_err() {
            return ActiveProject::Temporary;
        }
        return ActiveProject::Disk(meta);
    }
    ActiveProject::Temporary
}
fn migrate_projects_out_of_documents() {
    let (Some(old), Some(new)) = (
        crate::paths::documents_projects_root(),
        crate::paths::projects_root(),
    ) else {
        return;
    };
    migrate_project_dirs(&old, &new);
}
fn migrate_project_dirs(old: &std::path::Path, new: &std::path::Path) {
    if old == new || !old.exists() {
        return;
    }
    let Ok(entries) = std::fs::read_dir(old) else {
        return;
    };
    let _ = std::fs::create_dir_all(new);
    let mut moved_any = false;
    for entry in entries.flatten() {
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let dest = new.join(entry.file_name());
        if dest.exists() {
            // A collision can contain different work, or a previous partial copy.
            // Keep both directories rather than treating the destination as a full backup.
            continue;
        }
        if std::fs::rename(entry.path(), &dest).is_ok() {
            moved_any = true;
        } else if copy_dir(&entry.path(), &dest).is_ok() {
            let _ = std::fs::remove_dir_all(entry.path());
            moved_any = true;
        }
    }
    if moved_any {
        let _ = std::fs::remove_dir(old);
    }
}
pub const HISTORY_FILE: &str = "history.jsonl";
fn copy_workspace_index(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let mut source = match std::fs::File::open(from) {
        Ok(source) => source,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    // A failed, unpublished migration can be retried after Temporary work has changed.
    // Replace its previous index atomically rather than keeping a stale partial copy.
    let parent = to.parent().unwrap_or(std::path::Path::new("."));
    let mut copied = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut source, &mut copied)?;
    copied.as_file().sync_all()?;
    copied.persist(to).map_err(|error| error.error)?;
    Ok(())
}
pub fn copy_dir(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    let _messages = crate::paths::message_write(from);
    copy_dir_contents(from, to)
}
fn copy_dir_contents(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            copy_dir_contents(&entry.path(), &to.join(entry.file_name()))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to.join(entry.file_name()))?;
        }
    }
    Ok(())
}
pub fn reveal_in_file_manager(dir: &std::path::Path) {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(dir).spawn();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer.exe")
            .arg(dir)
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    let _ = dir;
}
pub fn index_path() -> Option<PathBuf> {
    Some(crate::paths::state_dir()?.join(INDEX_FILE))
}
pub fn load_index() -> ProjectIndex {
    load_index_checked().unwrap_or_default()
}
pub fn load_index_checked() -> std::io::Result<ProjectIndex> {
    let Some(path) = index_path() else {
        return Ok(ProjectIndex::default());
    };
    match crate::paths::read_bounded_checked(&path, MAX_BYTES)? {
        Some(text) => serde_json::from_str(&text).map_err(|error| std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("Could not read {}: {error}. Restore or move this file before retrying; project folders have been kept", path.display()),
        )),
        None => Ok(ProjectIndex::default()),
    }
}
pub fn save_index(index: &ProjectIndex) -> std::io::Result<()> {
    // An empty fallback must never replace an unreadable project index.
    load_index_checked()?;
    let path = index_path().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no state directory; is $HOME set?",
        )
    })?;
    let text = serde_json::to_string_pretty(index).map_err(std::io::Error::other)?;
    crate::paths::write_atomically(&path, &text)
}
pub const TOP_HOSTS: usize = 3;
const FINDINGS_FILE: &str = "findings.json";
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProjectStats {
    pub requests: usize,
    pub hosts: usize,
    pub top_hosts: Vec<(String, usize)>,
    pub findings: usize,
    /// Finding counts indexed by `Severity as usize` (Info first).
    pub severities: [usize; 5],
}
#[derive(Debug, Default)]
pub struct HostTally {
    requests: usize,
    hosts: std::collections::HashMap<String, usize>,
}
impl HostTally {
    pub fn add(&mut self, host: &str) {
        self.requests += 1;
        if host.is_empty() {
            return;
        }
        match self.hosts.get_mut(host) {
            Some(count) => *count += 1,
            None => {
                self.hosts.insert(host.to_string(), 1);
            }
        }
    }
    pub fn merge(&mut self, other: HostTally) {
        self.requests += other.requests;
        for (host, count) in other.hosts {
            *self.hosts.entry(host).or_insert(0) += count;
        }
    }
    pub fn into_stats(self, findings: &crate::finding::Findings) -> ProjectStats {
        let hosts = self.hosts.len();
        let mut top_hosts: Vec<(String, usize)> = self.hosts.into_iter().collect();
        top_hosts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        top_hosts.truncate(TOP_HOSTS);
        let mut severities = [0usize; 5];
        for finding in &findings.findings {
            severities[finding.severity as usize] += 1;
        }
        ProjectStats {
            requests: self.requests,
            hosts,
            top_hosts,
            findings: findings.len(),
            severities,
        }
    }
}
/// Reads `history.jsonl` line by line, never holding more than one record; unparsable lines are skipped.
pub fn tally_history(reader: impl std::io::BufRead) -> HostTally {
    #[derive(Deserialize)]
    struct Record {
        #[serde(default)]
        host: String,
    }
    let mut reader = reader;
    let mut tally = HostTally::default();
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if line.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        if let Ok(record) = serde_json::from_slice::<Record>(&line) {
            tally.add(&record.host);
        }
    }
    tally
}
impl ProjectStats {
    /// Reads a project directory from disk; meant for a background thread.
    pub fn load(dir: &std::path::Path, catalog: Option<&std::path::Path>) -> Self {
        let main = dir.join(HISTORY_FILE);
        let mut tally = std::fs::File::open(&main)
            .map(|file| tally_history(std::io::BufReader::with_capacity(64 * 1024, file)))
            .unwrap_or_default();
        for (_, archive) in crate::logger::store::archives(&main) {
            if let Ok(reader) = crate::logger::store::open_archive(&archive) {
                tally.merge(tally_history(reader));
            }
        }
        let id = dir
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let shared = catalog.and_then(|root| crate::finding::Findings::load(root).ok());
        match shared {
            Some(store) if store.imported_projects.iter().any(|project| project == id) => tally
                .into_stats(&Default::default())
                .with_project_findings(&store, id),
            // Read-only: the stats thread must not migrate or rewrite a project's own file.
            _ => tally.into_stats(&crate::finding::Findings::read_legacy(dir).unwrap_or_default()),
        }
    }
    pub fn with_project_findings(
        mut self,
        findings: &crate::finding::Findings,
        project: &str,
    ) -> Self {
        self.findings = 0;
        self.severities = [0; 5];
        for finding in &findings.findings {
            if finding
                .project
                .as_ref()
                .is_none_or(|owner| owner.id == project)
            {
                self.findings += 1;
                self.severities[finding.severity as usize] += 1;
            }
        }
        self
    }
    /// The same numbers from data already in memory (the open project).
    pub fn live<'a>(
        hosts: impl Iterator<Item = &'a str>,
        findings: &crate::finding::Findings,
    ) -> Self {
        let mut tally = HostTally::default();
        for host in hosts {
            tally.add(host);
        }
        tally.into_stats(findings)
    }
}
/// Modification time (nanoseconds) and size; `None` when the file is missing.
pub type FileStamp = Option<(u128, u64)>;
/// What a cached [`ProjectStats`] was computed from; equal keys mean nothing needs re-reading.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StatsKey {
    history: FileStamp,
    findings: FileStamp,
    shared_findings: FileStamp,
}
impl StatsKey {
    pub fn of(dir: &std::path::Path, catalog: Option<&std::path::Path>) -> Self {
        let stamp = |name: &str| -> FileStamp {
            let meta = std::fs::metadata(dir.join(name)).ok()?;
            let nanos = meta
                .modified()
                .ok()?
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_nanos();
            Some((nanos, meta.len()))
        };
        Self {
            history: stamp(HISTORY_FILE),
            findings: stamp(FINDINGS_FILE),
            shared_findings: catalog.and_then(|root| {
                let meta = std::fs::metadata(root.join(FINDINGS_FILE)).ok()?;
                Some((
                    meta.modified()
                        .ok()?
                        .duration_since(std::time::UNIX_EPOCH)
                        .ok()?
                        .as_nanos(),
                    meta.len(),
                ))
            }),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_project_copy_reports_a_file_write_failure() {
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        std::fs::write(from.path().join("session.json"), "source bytes").unwrap();
        std::fs::create_dir(to.path().join("session.json")).unwrap();
        assert!(copy_dir(from.path(), to.path()).is_err());
        assert_eq!(
            std::fs::read_to_string(from.path().join("session.json")).unwrap(),
            "source bytes"
        );
    }
    #[test]
    fn a_project_copy_restores_large_session_and_history_messages() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let request = format!("POST /draft HTTP/1.1\r\n\r\n{}", "d".repeat(300_000));
        let sent_request = format!("POST /sent HTTP/1.1\r\n\r\n{}", "s".repeat(300_000));
        let response = format!("HTTP/1.1 200 OK\r\n\r\n{}", "r".repeat(300_000));
        let mut session = crate::session::Session {
            tabs: vec![crate::session::SavedTab {
                request,
                sent_request: Some(sent_request.clone()),
                response: response.clone(),
                ..Default::default()
            }],
            ..Default::default()
        };
        session.sanitize();
        crate::session::save_in(source.path(), &session).unwrap();
        crate::logger::Log::append(
            &source.path().join(HISTORY_FILE),
            &crate::logger::Entry {
                id: 17,
                request: sent_request.clone(),
                response: response.clone(),
                ..Default::default()
            },
        )
        .unwrap();
        copy_dir(source.path(), destination.path()).unwrap();
        // A duplicate remains independent after its original project is removed.
        std::fs::remove_dir_all(source.path()).unwrap();
        assert_eq!(
            crate::session::load_from_checked(destination.path()).unwrap(),
            Some(session)
        );
        let restored = crate::logger::Log::load(&destination.path().join(HISTORY_FILE), 2000);
        let entry = restored.get(17).unwrap();
        assert_eq!(entry.request, sent_request);
        assert_eq!(entry.response, response);
        assert!(entry.error.is_empty());
        assert_eq!(
            std::fs::read_dir(destination.path().join("messages"))
                .unwrap()
                .count(),
            3
        );
    }
    #[cfg(unix)]
    #[test]
    fn a_project_copy_recurses_through_real_directories_without_following_symlinks() {
        let source = tempfile::tempdir().unwrap();
        let destination = tempfile::tempdir().unwrap();
        let unrelated = tempfile::tempdir().unwrap();
        let nested = source.path().join("first/second");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::write(nested.join("saved.txt"), "saved").unwrap();
        std::fs::write(unrelated.path().join("external.txt"), "external").unwrap();
        std::os::unix::fs::symlink(unrelated.path(), source.path().join("linked-directory"))
            .unwrap();
        std::os::unix::fs::symlink(
            unrelated.path().join("external.txt"),
            nested.join("linked-file"),
        )
        .unwrap();
        copy_dir(source.path(), destination.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(destination.path().join("first/second/saved.txt")).unwrap(),
            "saved"
        );
        assert!(!destination.path().join("linked-directory").exists());
        assert!(!destination.path().join("first/second/linked-file").exists());
    }
    #[test]
    fn a_damaged_project_index_is_reported_and_never_replaced_by_an_empty_index() {
        let _env = crate::paths::tests::env_lock();
        let path = index_path().unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "{unfinished").unwrap();
        assert!(load_index_checked().is_err());
        assert!(boot(&crate::settings::Settings::default()).is_temporary());
        assert!(save_index(&ProjectIndex::default()).is_err());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "{unfinished");
        std::fs::remove_file(path).unwrap();
    }
    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("recon-stats-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    fn record(host: &str) -> String {
        format!("{{\"id\":1,\"host\":\"{host}\",\"request\":\"GET / HTTP/1.1\"}}\n")
    }
    #[test]
    fn history_stats_count_requests_hosts_and_rank_the_busiest() {
        let mut text = String::new();
        for host in [
            "a.com", "b.com", "a.com", "c.com", "a.com", "b.com", "d.com",
        ] {
            text.push_str(&record(host));
        }
        let stats = tally_history(text.as_bytes()).into_stats(&Default::default());
        assert_eq!(stats.requests, 7);
        assert_eq!(stats.hosts, 4);
        assert_eq!(
            stats.top_hosts,
            vec![
                ("a.com".into(), 3),
                ("b.com".into(), 2),
                ("c.com".into(), 1)
            ],
            "ties break alphabetically and the list stops at three"
        );
    }
    #[test]
    fn bad_and_blank_lines_are_skipped() {
        let text = format!(
            "{}not json\n\n   \n[1,2]\n{{\"host\":\n{}{{\"id\":9}}\n",
            record("a.com"),
            record("a.com")
        );
        let stats = tally_history(text.as_bytes()).into_stats(&Default::default());
        assert_eq!(stats.requests, 3, "two good records and one without a host");
        assert_eq!(stats.hosts, 1);
        assert_eq!(stats.top_hosts, vec![("a.com".into(), 2)]);
    }
    #[test]
    fn an_empty_or_missing_history_is_all_zeros() {
        let empty = tally_history(&b""[..]).into_stats(&Default::default());
        assert_eq!(empty, ProjectStats::default());
        let dir = scratch("missing");
        assert_eq!(ProjectStats::load(&dir, None), ProjectStats::default());
        std::fs::write(dir.join(HISTORY_FILE), "").unwrap();
        assert_eq!(ProjectStats::load(&dir, None), ProjectStats::default());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn a_large_history_streams_through_a_tiny_buffer() {
        let mut text = String::new();
        for n in 0..20_000 {
            text.push_str(&record(if n % 4 == 0 { "hot.com" } else { "cold.com" }));
        }
        let reader = std::io::BufReader::with_capacity(16, text.as_bytes());
        let stats = tally_history(reader).into_stats(&Default::default());
        assert_eq!(stats.requests, 20_000);
        assert_eq!(
            stats.top_hosts,
            vec![("cold.com".into(), 15_000), ("hot.com".into(), 5_000)]
        );
    }
    #[test]
    fn findings_are_counted_by_severity_from_disk() {
        use crate::finding::{Finding, Findings, Severity};
        let dir = scratch("findings");
        let mut findings = Findings::default();
        for severity in [Severity::High, Severity::Medium, Severity::Medium] {
            findings.add(
                Finding {
                    severity,
                    ..Finding::default()
                },
                1,
            );
        }
        findings.save(&dir).unwrap();
        std::fs::write(dir.join(HISTORY_FILE), record("a.com")).unwrap();
        let stats = ProjectStats::load(&dir, None);
        assert_eq!(stats.findings, 3);
        assert_eq!(stats.severities, [0, 0, 2, 1, 0]);
        assert_eq!(stats.requests, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn archived_rows_count_towards_the_requests() {
        use std::io::Write;
        let dir = scratch("archived");
        std::fs::write(dir.join(HISTORY_FILE), record("a.com")).unwrap();
        let file = std::fs::File::create(dir.join("history-archive-1.jsonl.gz")).unwrap();
        let mut gz = flate2::write::GzEncoder::new(file, flate2::Compression::fast());
        gz.write_all(format!("{}{}", record("a.com"), record("b.com")).as_bytes())
            .unwrap();
        gz.finish().unwrap();
        let stats = ProjectStats::load(&dir, None);
        assert_eq!(stats.requests, 3);
        assert_eq!(stats.hosts, 2);
        assert_eq!(stats.top_hosts[0], ("a.com".into(), 2));
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn live_stats_match_the_disk_numbers() {
        let hosts = ["a.com", "b.com", "a.com"];
        let live = ProjectStats::live(hosts.into_iter(), &Default::default());
        assert_eq!(live.requests, 3);
        assert_eq!(live.top_hosts[0], ("a.com".into(), 2));
    }
    #[test]
    fn the_stats_key_changes_with_either_file_and_not_otherwise() {
        let dir = scratch("key");
        let none = StatsKey::of(&dir, None);
        assert_eq!(none, StatsKey::default(), "missing files are a stable key");
        std::fs::write(dir.join(HISTORY_FILE), record("a.com")).unwrap();
        let one = StatsKey::of(&dir, None);
        assert_ne!(one, none);
        assert_eq!(
            StatsKey::of(&dir, None),
            one,
            "untouched files keep the key"
        );
        std::fs::write(
            dir.join(HISTORY_FILE),
            format!("{}{}", record("a.com"), record("b.com")),
        )
        .unwrap();
        assert_ne!(StatsKey::of(&dir, None), one);
        let before = StatsKey::of(&dir, None);
        std::fs::write(dir.join(FINDINGS_FILE), "{}").unwrap();
        assert_ne!(StatsKey::of(&dir, None), before);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn slugify_makes_a_filesystem_safe_id() {
        assert_eq!(slugify("custody.example.com"), "custody-example-com");
        assert_eq!(slugify("SSRF hunt · staging"), "ssrf-hunt-staging");
        assert_eq!(slugify("  api  fuzz  "), "api-fuzz");
        assert_eq!(slugify("///"), "project");
        assert_eq!(slugify(""), "project");
    }
    #[test]
    fn fresh_id_dedupes_against_existing_projects() {
        let mut index = ProjectIndex::default();
        assert_eq!(index.fresh_id("Target"), "target");
        index.upsert(ProjectMeta {
            id: "target".into(),
            name: "Target".into(),
            ..ProjectMeta::default()
        });
        assert_eq!(index.fresh_id("Target"), "target-2");
        index.upsert(ProjectMeta {
            id: "target-2".into(),
            name: "Target".into(),
            ..ProjectMeta::default()
        });
        assert_eq!(index.fresh_id("Target"), "target-3");
    }
    #[test]
    fn upsert_sorts_most_recent_first_and_replaces_in_place() {
        let mut index = ProjectIndex::default();
        index.upsert(ProjectMeta {
            id: "a".into(),
            name: "A".into(),
            last_opened: 10,
            ..ProjectMeta::default()
        });
        index.upsert(ProjectMeta {
            id: "b".into(),
            name: "B".into(),
            last_opened: 20,
            ..ProjectMeta::default()
        });
        assert_eq!(index.projects[0].id, "b", "newest first");
        index.upsert(ProjectMeta {
            id: "a".into(),
            name: "A".into(),
            last_opened: 30,
            ..ProjectMeta::default()
        });
        assert_eq!(index.projects.len(), 2);
        assert_eq!(index.projects[0].id, "a");
    }
    struct SandboxHome {
        _lock: std::sync::MutexGuard<'static, ()>,
        home: Option<std::ffi::OsString>,
        config: Option<std::ffi::OsString>,
        state: Option<std::ffi::OsString>,
        projects: Option<std::ffi::OsString>,
    }
    impl Drop for SandboxHome {
        fn drop(&mut self) {
            let restore = |name: &str, value: &Option<std::ffi::OsString>| unsafe {
                match value {
                    Some(value) => std::env::set_var(name, value),
                    None => std::env::remove_var(name),
                }
            };
            restore("HOME", &self.home);
            restore("XDG_CONFIG_HOME", &self.config);
            restore("XDG_STATE_HOME", &self.state);
            restore("RECON_PROJECTS_HOME", &self.projects);
        }
    }
    fn sandbox_home(tag: &str) -> SandboxHome {
        let saved = SandboxHome {
            _lock: crate::paths::tests::env_lock(),
            home: std::env::var_os("HOME"),
            config: std::env::var_os("XDG_CONFIG_HOME"),
            state: std::env::var_os("XDG_STATE_HOME"),
            projects: std::env::var_os("RECON_PROJECTS_HOME"),
        };
        let home =
            std::env::temp_dir().join(format!("recon-boot-{}-{}-{tag}", std::process::id(), now()));
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::remove_var("XDG_CONFIG_HOME");
            std::env::remove_var("XDG_STATE_HOME");
            std::env::remove_var("RECON_PROJECTS_HOME");
        }
        saved
    }
    fn isolated_boot_paths(tag: &str) -> (SandboxHome, tempfile::TempDir) {
        let guard = sandbox_home(tag);
        let scratch = tempfile::tempdir().unwrap();
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", scratch.path().join("config"));
            std::env::set_var("XDG_STATE_HOME", scratch.path().join("state"));
            std::env::set_var("RECON_PROJECTS_HOME", scratch.path().join("projects"));
        }
        (guard, scratch)
    }
    #[test]
    fn boot_migrates_large_temporary_messages_with_their_session_and_history() {
        let (_guard, _scratch) = isolated_boot_paths("large-messages");
        let request = format!("POST /draft HTTP/1.1\r\n\r\n{}", "d".repeat(300_000));
        let sent_request = format!("POST /sent HTTP/1.1\r\n\r\n{}", "s".repeat(300_000));
        let response = format!("HTTP/1.1 200 OK\r\n\r\n{}", "r".repeat(300_000));
        let mut session = crate::session::Session {
            tabs: vec![crate::session::SavedTab {
                request: request.clone(),
                sent_request: Some(sent_request.clone()),
                response: response.clone(),
                status: Some(200),
                ..Default::default()
            }],
            ..Default::default()
        };
        session.sanitize();
        crate::session::save(&session).unwrap();
        let source = crate::paths::state_dir().unwrap();
        crate::logger::Log::append(
            &source.join(HISTORY_FILE),
            &crate::logger::Entry {
                id: 17,
                request: sent_request.clone(),
                response: response.clone(),
                status: Some(200),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::read_dir(source.join("messages")).unwrap().count(),
            3
        );
        let active = boot(&crate::settings::Settings::default());
        assert_eq!(active.id(), Some("default"));
        let directory = active.dir().unwrap();
        assert_eq!(
            crate::session::load_from_checked(&directory).unwrap(),
            Some(session)
        );
        let restored = crate::logger::Log::load(&directory.join(HISTORY_FILE), 2000);
        let entry = restored.get(17).unwrap();
        assert_eq!(entry.request, sent_request);
        assert_eq!(entry.response, response);
        assert!(entry.error.is_empty());
        assert_eq!(
            std::fs::read_dir(directory.join("messages"))
                .unwrap()
                .count(),
            3
        );
        assert!(crate::session::load_checked().unwrap().is_some());
    }
    #[test]
    fn boot_keeps_the_temporary_workspace_when_message_migration_fails() {
        let (_guard, _scratch) = isolated_boot_paths("message-failure");
        let mut session = crate::session::Session {
            tabs: vec![crate::session::SavedTab {
                response: "r".repeat(300_000),
                ..Default::default()
            }],
            ..Default::default()
        };
        session.sanitize();
        crate::session::save(&session).unwrap();
        let destination = crate::paths::projects_root().unwrap().join("default");
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::write(destination.join("messages"), "blocked destination").unwrap();
        assert!(boot(&crate::settings::Settings::default()).is_temporary());
        assert!(load_index_checked().unwrap().projects.is_empty());
        assert_eq!(crate::session::load_checked().unwrap(), Some(session));
        assert!(!destination.join("session.json").exists());
    }
    #[test]
    fn boot_retries_a_partial_migration_with_the_latest_temporary_session() {
        let (_guard, _scratch) = isolated_boot_paths("migration-retry");
        let mut first = crate::session::Session {
            tabs: vec![crate::session::SavedTab {
                request: "GET /first HTTP/1.1\r\n\r\n".into(),
                response: "first".repeat(60_000),
                ..Default::default()
            }],
            ..Default::default()
        };
        first.sanitize();
        crate::session::save(&first).unwrap();
        let source = crate::paths::state_dir().unwrap();
        std::fs::write(source.join(HISTORY_FILE), "temporary history\n").unwrap();
        let destination = crate::paths::projects_root().unwrap().join("default");
        std::fs::create_dir_all(destination.join(HISTORY_FILE)).unwrap();
        assert!(boot(&crate::settings::Settings::default()).is_temporary());
        assert!(load_index_checked().unwrap().projects.is_empty());
        assert_eq!(
            crate::session::load_from_checked(&destination).unwrap(),
            Some(first.clone())
        );

        let mut latest = first;
        latest.tabs[0].request = "GET /latest HTTP/1.1\r\n\r\n".into();
        latest.tabs[0].response = "latest".repeat(60_000);
        crate::session::save(&latest).unwrap();
        std::fs::remove_dir(destination.join(HISTORY_FILE)).unwrap();
        let active = boot(&crate::settings::Settings::default());
        assert_eq!(active.id(), Some("default"));
        assert_eq!(
            crate::session::load_from_checked(&destination).unwrap(),
            Some(latest.clone())
        );
        assert_eq!(
            std::fs::read_to_string(destination.join(HISTORY_FILE)).unwrap(),
            "temporary history\n"
        );

        let mut later_global = latest.clone();
        later_global.tabs[0].request = "GET /unrelated HTTP/1.1\r\n\r\n".into();
        crate::session::save(&later_global).unwrap();
        assert_eq!(
            boot(&crate::settings::Settings::default()).id(),
            Some("default")
        );
        assert_eq!(
            crate::session::load_from_checked(&destination).unwrap(),
            Some(latest)
        );
        assert_eq!(crate::session::load_checked().unwrap(), Some(later_global));
    }
    #[test]
    fn a_returning_user_is_migrated_into_a_default_project() {
        let _guard = sandbox_home("migrate");
        let config = crate::settings::path().unwrap();
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, "[scope]\nhosts = [\"example.com\"]\n").unwrap();
        let session_path = crate::session::path().unwrap();
        std::fs::create_dir_all(session_path.parent().unwrap()).unwrap();
        std::fs::write(&session_path, "{\"version\":2,\"tabs\":[],\"active\":0}").unwrap();
        let history_path = crate::paths::state_dir().unwrap().join(HISTORY_FILE);
        std::fs::write(&history_path, "old-history\n").unwrap();
        let settings = crate::settings::load();
        assert_eq!(settings.scope.hosts, vec!["example.com".to_string()]);
        let active = boot(&settings);
        let ActiveProject::Disk(meta) = &active else {
            panic!("a returning user should land on a disk project");
        };
        assert_eq!(meta.name, "Default");
        let dir = active.dir().unwrap();
        let file = crate::settings::ProjectFile::load(&dir);
        assert_eq!(file.scope.hosts, vec!["example.com".to_string()]);
        assert!(crate::session::path_in(&dir).is_file(), "tabs carried over");
        assert_eq!(
            std::fs::read_to_string(dir.join(HISTORY_FILE)).unwrap(),
            "old-history\n",
            "history carried over"
        );
        let index = load_index();
        assert_eq!(index.current.as_deref(), Some("default"));
        assert_eq!(index.projects.len(), 1);
        let again = boot(&settings);
        assert_eq!(again.id(), Some("default"));
        assert_eq!(load_index().projects.len(), 1);
    }
    #[test]
    fn a_fresh_machine_starts_with_a_temporary_session() {
        let _guard = sandbox_home("fresh");
        let active = boot(&crate::settings::Settings::default());
        assert!(active.is_temporary(), "no prior data means no disk project");
        assert!(load_index().projects.is_empty());
    }
    #[test]
    fn migration_moves_available_projects_and_keeps_both_sides_of_a_collision() {
        let base = tempfile::tempdir().unwrap();
        let old = base.path().join("Documents/Recon");
        let new = base.path().join("AppSupport/Recon/projects");
        std::fs::create_dir_all(old.join("alpha")).unwrap();
        std::fs::write(old.join("alpha").join("project.toml"), "name='Alpha'").unwrap();
        std::fs::create_dir_all(old.join("beta")).unwrap();
        std::fs::write(old.join("beta").join("session.json"), "original work").unwrap();
        std::fs::create_dir_all(new.join("beta")).unwrap();
        std::fs::write(new.join("beta").join("keep"), "existing").unwrap();

        migrate_project_dirs(&old, &new);

        assert!(
            new.join("alpha").join("project.toml").exists(),
            "alpha moved"
        );
        assert_eq!(
            std::fs::read_to_string(new.join("beta").join("keep")).unwrap(),
            "existing",
            "the destination beta was left untouched"
        );
        assert_eq!(
            std::fs::read_to_string(old.join("beta").join("session.json")).unwrap(),
            "original work",
            "a same-name destination does not prove the original was fully migrated"
        );
        migrate_project_dirs(&old, &new);
        assert!(old.join("beta").join("session.json").exists());
        assert!(!new.join("beta").join("session.json").exists());
    }
    #[test]
    fn remove_clears_current_when_it_matches() {
        let mut index = ProjectIndex {
            current: Some("a".into()),
            projects: vec![ProjectMeta {
                id: "a".into(),
                name: "A".into(),
                ..ProjectMeta::default()
            }],
        };
        index.remove("a");
        assert!(index.projects.is_empty());
        assert_eq!(index.current, None);
    }
}
