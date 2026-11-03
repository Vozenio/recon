//! Reclaim external messages only after every retained index has been read.
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::io::{self, BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::SystemTime;

static WRITES: Mutex<Option<HashMap<PathBuf, u64>>> = Mutex::new(None);
const MAX_INDEX_BYTES: u64 = 32 * 1024 * 1024;

fn writes() -> MutexGuard<'static, Option<HashMap<PathBuf, u64>>> {
    WRITES
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn directory_key(directory: &Path) -> PathBuf {
    std::path::absolute(directory).unwrap_or_else(|_| directory.to_path_buf())
}

/// Hold through publication of the index, not just writing its external message.
pub(crate) fn message_write(directory: &Path) -> impl Drop {
    let mut guard = writes();
    let generation = guard
        .get_or_insert_with(HashMap::new)
        .entry(directory_key(directory))
        .or_default();
    *generation = generation.wrapping_add(1);
    guard
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Source {
    path: PathBuf,
    bytes: u64,
    modified: SystemTime,
}

fn sources(directory: &Path) -> io::Result<Vec<Source>> {
    let mut sources = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name == "session.json"
            || name.starts_with("session.json.")
            || name == "history.jsonl"
            || name.starts_with("history.jsonl.")
            || name.starts_with("history-archive-")
        {
            if !entry.file_type()?.is_file() {
                return Err(io::Error::other("Saved indexes must be regular files"));
            }
            let metadata = entry.metadata()?;
            sources.push(Source {
                path: entry.path(),
                bytes: metadata.len(),
                modified: metadata.modified()?,
            });
        }
    }
    sources.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(sources)
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct References {
    request_file: Option<String>,
    response_file: Option<String>,
    sent_request_file: Option<String>,
    context_file: Option<String>,
    history: Vec<References>,
}

impl References {
    fn retain(self, retained: &mut HashSet<String>) -> io::Result<()> {
        for key in [
            self.request_file,
            self.response_file,
            self.sent_request_file,
            self.context_file,
        ]
        .into_iter()
        .flatten()
        {
            if !message_key(&key) {
                return Err(io::Error::other("Invalid saved message reference"));
            }
            retained.insert(key);
        }
        for exchange in self.history {
            exchange.retain(retained)?;
        }
        Ok(())
    }
}

fn message_key(name: &str) -> bool {
    name.len() == 64 && name.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn references(source: &Source, retained: &mut HashSet<String>) -> io::Result<()> {
    let name = source.path.file_name().unwrap().to_string_lossy();
    if name.starts_with("session.json") {
        #[derive(Deserialize)]
        struct Session {
            version: u32,
            tabs: Vec<References>,
        }
        if source.bytes > MAX_INDEX_BYTES {
            return Err(io::Error::other("Saved session exceeds the index limit"));
        }
        let session: Session = serde_json::from_reader(std::io::BufReader::new(
            std::fs::File::open(&source.path)?.take(MAX_INDEX_BYTES + 1),
        ))?;
        if session.version != crate::session::Session::default().version {
            return Err(io::Error::other("Unrecognized saved session version"));
        }
        for tab in session.tabs {
            tab.retain(retained)?;
        }
        return Ok(());
    }
    let mut reader: Box<dyn BufRead> = if name.ends_with(".jsonl.gz") {
        Box::new(crate::logger::store::open_archive(&source.path)?)
    } else {
        Box::new(std::io::BufReader::new(std::fs::File::open(&source.path)?))
    };
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader
            .by_ref()
            .take(MAX_INDEX_BYTES + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            return Ok(());
        }
        if line.len() as u64 > MAX_INDEX_BYTES {
            return Err(io::Error::other(
                "Saved history row exceeds the index limit",
            ));
        }
        if !line.iter().all(u8::is_ascii_whitespace) {
            serde_json::from_slice::<References>(&line)?.retain(retained)?;
        }
    }
}

/// Called by background history maintenance. A damaged recovery file prevents
/// collection; a concurrent save or rotation makes the scan obsolete.
pub(crate) fn collect_messages(directory: &Path) -> io::Result<usize> {
    collect_after_scan(directory, || {})
}

fn collect_after_scan(directory: &Path, after_scan: impl FnOnce()) -> io::Result<usize> {
    let messages = directory.join("messages");
    match std::fs::symlink_metadata(&messages) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
        Ok(metadata) if !metadata.file_type().is_dir() => {
            return Err(io::Error::other("Saved messages must be a directory"));
        }
        Ok(_) => {}
    }
    let key = directory_key(directory);
    let (generation, indexes, candidates) = {
        let guard = writes();
        let _history = crate::logger::store::lock();
        let generation = guard.as_ref().and_then(|map| map.get(&key)).copied();
        let indexes = sources(directory)?;
        let mut candidates = Vec::new();
        for entry in std::fs::read_dir(&messages)? {
            let entry = entry?;
            if entry.file_type()?.is_file() && message_key(&entry.file_name().to_string_lossy()) {
                candidates.push(entry.path());
            }
        }
        (generation, indexes, candidates)
    };
    let mut retained = HashSet::new();
    for source in &indexes {
        references(source, &mut retained)?;
    }
    after_scan();
    let guard = writes();
    let _history = crate::logger::store::lock();
    if guard.as_ref().and_then(|map| map.get(&key)).copied() != generation
        || sources(directory)? != indexes
    {
        return Ok(0);
    }
    let mut removed = 0;
    for path in candidates {
        if !retained.contains(path.file_name().unwrap().to_str().unwrap()) {
            std::fs::remove_file(path)?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn message(directory: &Path, text: &str) -> String {
        let _writer = message_write(directory);
        crate::paths::store_message(directory, text).unwrap()
    }

    fn session(directory: &Path, file: &str, keys: &[&str]) {
        let _writer = message_write(directory);
        crate::paths::write_atomically(
            &directory.join(file),
            &serde_json::json!({
                "version": crate::session::Session::default().version,
                "tabs": keys.iter().map(|key| serde_json::json!({"request_file":key})).collect::<Vec<_>>()
            }).to_string(),
        ).unwrap();
    }

    #[test]
    fn collection_keeps_session_history_archives_and_recovery_references() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        let keys: Vec<_> = (0..5)
            .map(|i| message(dir, &format!("message {i}")))
            .collect();
        session(dir, "session.json", &[&keys[0]]);
        session(dir, "session.json.recovery-1", &[&keys[1]]);
        std::fs::write(
            dir.join("history.jsonl"),
            serde_json::json!({"response_file": keys[2]}).to_string(),
        )
        .unwrap();
        let mut archive = flate2::write::GzEncoder::new(
            std::fs::File::create(dir.join("history-archive-1.jsonl.gz")).unwrap(),
            flate2::Compression::fast(),
        );
        writeln!(archive, "{}", serde_json::json!({"request_file": keys[3]})).unwrap();
        archive.finish().unwrap();
        std::fs::write(dir.join("messages/README"), "keep unknown files").unwrap();
        assert_eq!(collect_messages(dir).unwrap(), 1);
        for key in &keys[..4] {
            assert!(crate::paths::load_message(dir, key).is_ok());
        }
        assert!(!dir.join("messages").join(&keys[4]).exists());
        assert!(dir.join("messages/README").exists());
        assert_eq!(collect_messages(dir).unwrap(), 0);
    }

    #[test]
    fn collection_keeps_nested_repeater_history_and_rejects_invalid_nested_references() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        let request = message(dir, "GET /retained HTTP/1.1\r\nHost: example.test\r\n\r\n");
        let response = message(dir, "HTTP/1.1 200 OK\r\n\r\nretained history");
        let context = message(
            dir,
            "GET /template?token={{recon:credential:test}} HTTP/1.1\r\nHost: example.test\r\n\r\n",
        );
        let unused = message(dir, "unreferenced");
        let session = serde_json::json!({
            "version": crate::session::Session::default().version,
            "tabs": [{"history": [{"request_file": request, "response_file": response, "context_file": context}]}]
        });
        crate::paths::write_atomically(&dir.join("session.json"), &session.to_string()).unwrap();
        assert_eq!(collect_messages(dir).unwrap(), 1);
        assert!(crate::paths::load_message(dir, &request).is_ok());
        assert!(crate::paths::load_message(dir, &response).is_ok());
        assert!(crate::paths::load_message(dir, &context).is_ok());
        assert!(!dir.join("messages").join(unused).exists());
        let protected = message(dir, "must not collect with damaged nested history");
        let mut damaged = session;
        damaged["tabs"][0]["history"][0]["request_file"] = "invalid".into();
        crate::paths::write_atomically(&dir.join("session.json"), &damaged.to_string()).unwrap();
        assert!(collect_messages(dir).is_err());
        assert!(crate::paths::load_message(dir, &protected).is_ok());
    }

    #[test]
    fn unreadable_or_future_indexes_prevent_any_collection() {
        for (file, text) in [
            ("session.json.recovery-1", "damaged"),
            ("session.json", r#"{"version":999,"tabs":[]}"#),
            ("history.jsonl", "{unfinished"),
            ("history-archive-1.jsonl.gz", "damaged gzip"),
            ("history.jsonl", r#"{"response_file":"invalid"}"#),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let dir = directory.path();
            let key = message(dir, "unreferenced until the index is recovered");
            std::fs::write(dir.join(file), text).unwrap();
            assert!(collect_messages(dir).is_err(), "{file}: {text}");
            assert!(crate::paths::load_message(dir, &key).is_ok());
        }
    }

    #[test]
    fn a_session_published_during_the_scan_invalidates_collection() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        let key = message(dir, "newly referenced");
        session(dir, "session.json", &[]);
        assert_eq!(
            collect_after_scan(dir, || session(dir, "session.json", &[&key])).unwrap(),
            0
        );
        assert!(crate::paths::load_message(dir, &key).is_ok());
        assert_eq!(collect_messages(dir).unwrap(), 0);
    }

    #[test]
    fn a_history_rotation_during_the_scan_invalidates_collection() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        let key = message(dir, "unreferenced");
        let history = dir.join("history.jsonl");
        std::fs::write(&history, "{}\n{}\n").unwrap();
        let limits = crate::logger::store::Limits {
            max_lines: 1,
            max_bytes: u64::MAX,
            keep: 1,
        };
        assert_eq!(
            collect_after_scan(dir, || {
                assert!(crate::logger::store::rotate(&history, limits).unwrap());
            })
            .unwrap(),
            0
        );
        assert!(crate::paths::load_message(dir, &key).is_ok());
        assert_eq!(collect_messages(dir).unwrap(), 1);
    }

    #[test]
    fn shorter_saved_messages_become_collectable_after_the_index_is_replaced() {
        let directory = tempfile::tempdir().unwrap();
        let dir = directory.path();
        let mut saved = crate::session::Session {
            tabs: vec![crate::session::SavedTab {
                response: "x".repeat(crate::session::MAX_PERSISTED_RESPONSE + 1),
                ..Default::default()
            }],
            ..Default::default()
        };
        crate::session::save_in(dir, &saved).unwrap();
        assert_eq!(collect_messages(dir).unwrap(), 0);
        saved.tabs[0].response.clear();
        crate::session::save_in(dir, &saved).unwrap();
        assert_eq!(collect_messages(dir).unwrap(), 1);
        assert!(
            crate::session::load_from_checked(dir)
                .unwrap()
                .unwrap()
                .tabs[0]
                .response
                .is_empty()
        );
    }

    #[cfg(unix)]
    #[test]
    fn collection_does_not_follow_a_messages_directory_symlink() {
        let directory = tempfile::tempdir().unwrap();
        let external = tempfile::tempdir().unwrap();
        let key = message(external.path(), "keep external files");
        std::os::unix::fs::symlink(
            external.path().join("messages"),
            directory.path().join("messages"),
        )
        .unwrap();
        assert!(collect_messages(directory.path()).is_err());
        assert!(crate::paths::load_message(external.path(), &key).is_ok());
    }
}
