use std::path::PathBuf;

#[path = "paths/messages.rs"]
mod messages;
pub(crate) use messages::{collect_messages, message_write};

/// Large HTTP messages live beside their index, keyed by immutable content.
/// Writers hold `message_write` until the referencing index has been published.
pub(crate) fn store_message(directory: &std::path::Path, text: &str) -> std::io::Result<String> {
    let key = crate::content_hash::sha256_hex(&[text.as_bytes()]);
    let path = directory.join("messages").join(&key);
    match std::fs::read_to_string(&path) {
        Ok(existing) if existing == text => return Ok(key),
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    write_atomically(&path, text)?;
    Ok(key)
}

pub(crate) fn load_message(directory: &std::path::Path, key: &str) -> std::io::Result<String> {
    if key.len() != 64 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "Invalid saved message reference",
        ));
    }
    let path = directory.join("messages").join(key);
    let text = std::fs::read_to_string(&path)?;
    if crate::content_hash::sha256_hex(&[text.as_bytes()]) != key {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "{} is damaged; the original file has been kept",
                path.display()
            ),
        ));
    }
    Ok(text)
}
// Debug builds must coexist with the installed app, including saved listeners and certificates.
pub const DEVELOPMENT: bool = cfg!(debug_assertions);
pub const CONFIG_NAMESPACE: &str = if DEVELOPMENT { "recon-dev" } else { "recon" };
pub const APP_NAME: &str = if DEVELOPMENT { "Recon Dev" } else { "Recon" };
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return windows_base("APPDATA");
    #[cfg(not(windows))]
    base("XDG_CONFIG_HOME", ".config")
}
pub fn state_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    return windows_base("LOCALAPPDATA");
    #[cfg(not(windows))]
    base("XDG_STATE_HOME", ".local/state")
}
pub fn projects_root() -> Option<PathBuf> {
    if let Some(value) = std::env::var_os("RECON_PROJECTS_HOME") {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            return Some(sandboxed(path));
        }
    }
    Some(sandboxed(app_support()?.join("projects")))
}
pub fn documents_projects_root() -> Option<PathBuf> {
    if has_storage_override() {
        return None;
    }
    Some(sandboxed(home_dir()?.join("Documents").join(APP_NAME)))
}
fn app_support() -> Option<PathBuf> {
    #[cfg(windows)]
    return Some(windows_app_data("LOCALAPPDATA")?.join(APP_NAME));
    #[cfg(not(windows))]
    Some(
        home_dir()?
            .join("Library/Application Support")
            .join(APP_NAME),
    )
}
pub fn legacy_dir() -> Option<PathBuf> {
    if has_storage_override() {
        return None;
    }
    Some(sandboxed(app_support()?))
}
// An explicitly selected profile must never import or remove the user's default data.
fn has_storage_override() -> bool {
    ["XDG_CONFIG_HOME", "XDG_STATE_HOME", "RECON_PROJECTS_HOME"]
        .iter()
        .any(|name| std::env::var_os(name).is_some_and(|value| PathBuf::from(value).is_absolute()))
}
#[cfg(not(windows))]
fn base(variable: &str, fallback: &str) -> Option<PathBuf> {
    if let Some(value) = std::env::var_os(variable) {
        let path = PathBuf::from(value);
        if path.is_absolute() {
            return Some(sandboxed(path.join(CONFIG_NAMESPACE)));
        }
    }
    Some(sandboxed(home_dir()?.join(fallback).join(CONFIG_NAMESPACE)))
}
pub fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME")?;
    if home.is_empty() {
        return None;
    }
    Some(PathBuf::from(home))
}
#[cfg(windows)]
fn windows_app_data(variable: &str) -> Option<PathBuf> {
    std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            Some(home_dir()?.join("AppData").join(if variable == "APPDATA" {
                "Roaming"
            } else {
                "Local"
            }))
        })
}
#[cfg(windows)]
fn windows_base(variable: &str) -> Option<PathBuf> {
    let override_name = if variable == "APPDATA" {
        "XDG_CONFIG_HOME"
    } else {
        "XDG_STATE_HOME"
    };
    if let Some(path) = std::env::var_os(override_name)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
    {
        return Some(sandboxed(path.join(CONFIG_NAMESPACE)));
    }
    Some(sandboxed(
        windows_app_data(variable)?.join(CONFIG_NAMESPACE),
    ))
}
#[cfg(not(test))]
fn sandboxed(path: PathBuf) -> PathBuf {
    path
}
#[cfg(test)]
fn sandboxed(path: PathBuf) -> PathBuf {
    let scratch = std::env::temp_dir();
    if path.starts_with(&scratch) || path.starts_with("/tmp") || path.starts_with("/private/tmp") {
        return path;
    }
    // Key the sandbox on the running thread as well as the process: libtest gives
    // each test its own thread, so this keeps parallel tests from sharing a
    // projects index or config dir and racing each other's writes.
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::process::id().hash(&mut hasher);
    std::thread::current().id().hash(&mut hasher);
    let token = hasher.finish();
    let relative: PathBuf = path
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect();
    scratch
        .join(format!("recon-test-sandbox-{token:x}"))
        .join(relative)
}
pub fn write_atomically(path: &std::path::Path, contents: &str) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path.parent().unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    file.write_all(contents.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

/// Stage serialization beside the destination, applying limits to UTF-8 bytes.
pub(crate) fn write_json_bounded<T: serde::Serialize + ?Sized>(
    path: &std::path::Path,
    value: &T,
    pretty: bool,
    limit: u64,
    too_large: &str,
) -> Result<(), String> {
    write_json_bounded_io(path, value, pretty, limit, too_large).map_err(|error| error.to_string())
}

pub(crate) fn write_json_bounded_io<T: serde::Serialize + ?Sized>(
    path: &std::path::Path,
    value: &T,
    pretty: bool,
    limit: u64,
    too_large: &str,
) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path.parent().unwrap_or(std::path::Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    let mut writer = LimitedWriter {
        inner: std::io::BufWriter::new(&mut file),
        remaining: limit,
        exceeded: false,
    };
    let result = if pretty {
        serde_json::to_writer_pretty(&mut writer, value)
    } else {
        serde_json::to_writer(&mut writer, value)
    };
    if writer.exceeded {
        return Err(std::io::Error::other(too_large));
    }
    result.map_err(std::io::Error::other)?;
    writer.flush()?;
    drop(writer);
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

struct LimitedWriter<W> {
    inner: W,
    remaining: u64,
    exceeded: bool,
}

impl<W: std::io::Write> std::io::Write for LimitedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            self.exceeded = true;
            return Err(std::io::Error::other("JSON byte limit exceeded"));
        }
        let written = self.inner.write(bytes)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
pub fn read_bounded(path: &std::path::Path, limit: u64) -> Option<String> {
    read_bounded_checked(path, limit).ok().flatten()
}
pub fn read_bounded_checked(path: &std::path::Path, limit: u64) -> std::io::Result<Option<String>> {
    use std::io::Read;
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if file.metadata()?.len() > limit {
        return Err(std::io::Error::other(format!(
            "{} exceeds the {} MB read limit",
            path.display(),
            limit / (1024 * 1024)
        )));
    }
    let mut text = String::new();
    file.take(limit.saturating_add(1))
        .read_to_string(&mut text)?;
    if text.len() as u64 > limit {
        return Err(std::io::Error::other(format!(
            "{} exceeds the read limit",
            path.display()
        )));
    }
    Ok(Some(text))
}
#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn bounded_json_preserves_the_previous_file_on_size_or_serialization_errors() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("draft.json");
        // Quotes plus two three-byte UTF-8 characters fit exactly in eight bytes.
        write_json_bounded(&path, "草稿", false, 8, "too large").unwrap();
        let original = std::fs::read(&path).unwrap();
        assert_eq!(original, "\"草稿\"".as_bytes());
        assert_eq!(
            write_json_bounded(&path, "草稿", false, 7, "too large").unwrap_err(),
            "too large"
        );
        assert_eq!(std::fs::read(&path).unwrap(), original);

        let invalid_keys = std::collections::BTreeMap::from([(vec![1, 2], "value")]);
        assert!(write_json_bounded(&path, &invalid_keys, true, 1024, "too large").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }

    #[test]
    fn bounded_json_stops_serializing_when_the_byte_limit_is_reached() {
        struct Repeated(std::cell::Cell<usize>);
        impl serde::Serialize for Repeated {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                use serde::ser::SerializeSeq;
                let mut sequence = serializer.serialize_seq(Some(100_000))?;
                for _ in 0..100_000 {
                    self.0.set(self.0.get() + 1);
                    sequence.serialize_element("草稿")?;
                }
                sequence.end()
            }
        }
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("bounded.json");
        let value = Repeated(std::cell::Cell::new(0));
        assert_eq!(
            write_json_bounded(&path, &value, true, 32, "too large").unwrap_err(),
            "too large"
        );
        assert!(
            value.0.get() < 5,
            "serialization stops before visiting the remaining values"
        );
        assert!(!path.exists());
        assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
        let value = serde_json::json!({"text": "草稿", "list": [1, 2]});
        let expected = serde_json::to_vec_pretty(&value).unwrap();
        write_json_bounded(&path, &value, true, expected.len() as u64, "too large").unwrap();
        assert_eq!(std::fs::read(path).unwrap(), expected);
    }

    pub(crate) fn env_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
    #[cfg(not(windows))]
    struct Env {
        home: Option<std::ffi::OsString>,
        config: Option<std::ffi::OsString>,
        state: Option<std::ffi::OsString>,
        projects: Option<std::ffi::OsString>,
    }
    #[cfg(not(windows))]
    impl Env {
        fn capture() -> Self {
            Self {
                home: std::env::var_os("HOME"),
                config: std::env::var_os("XDG_CONFIG_HOME"),
                state: std::env::var_os("XDG_STATE_HOME"),
                projects: std::env::var_os("RECON_PROJECTS_HOME"),
            }
        }
        fn restore(self) {
            for (name, value) in [
                ("HOME", self.home),
                ("XDG_CONFIG_HOME", self.config),
                ("XDG_STATE_HOME", self.state),
                ("RECON_PROJECTS_HOME", self.projects),
            ] {
                match value {
                    Some(value) => unsafe { std::env::set_var(name, value) },
                    None => unsafe { std::env::remove_var(name) },
                }
            }
        }
    }
    #[test]
    #[cfg(not(windows))]
    fn explicit_storage_profiles_do_not_migrate_default_user_folders() {
        let _guard = env_lock();
        let saved = Env::capture();
        let variables = ["XDG_CONFIG_HOME", "XDG_STATE_HOME", "RECON_PROJECTS_HOME"];
        for selected in variables {
            for name in variables {
                unsafe { std::env::remove_var(name) };
            }
            unsafe { std::env::set_var(selected, "/tmp/recon-isolated-profile") };
            assert!(
                legacy_dir().is_none(),
                "{selected} must isolate old sessions"
            );
            assert!(
                documents_projects_root().is_none(),
                "{selected} must isolate old projects"
            );
            unsafe { std::env::set_var(selected, "relative/ignored") };
            assert!(!has_storage_override(), "relative overrides are ignored");
        }
        saved.restore();
    }
    #[test]
    #[cfg(not(windows))]
    fn tests_never_resolve_into_the_real_home() {
        let _guard = env_lock();
        let saved = Env::capture();
        unsafe {
            std::env::set_var("HOME", "/Users/someone");
            std::env::remove_var("XDG_CONFIG_HOME");
            std::env::set_var("XDG_STATE_HOME", "/Users/someone/state");
        }
        for dir in [config_dir().unwrap(), state_dir().unwrap()] {
            assert!(
                dir.starts_with(std::env::temp_dir()),
                "a test build must not touch a real config: {dir:?}"
            );
        }
        saved.restore();
    }
    #[test]
    #[cfg(not(windows))]
    fn paths_follow_xdg_and_fall_back_to_home() {
        let _guard = env_lock();
        let saved = Env::capture();
        unsafe {
            std::env::set_var("HOME", "/tmp/recon-home");
            std::env::remove_var("XDG_CONFIG_HOME");
            std::env::remove_var("XDG_STATE_HOME");
        }
        assert_eq!(
            config_dir().unwrap(),
            PathBuf::from("/tmp/recon-home/.config").join(CONFIG_NAMESPACE)
        );
        assert_eq!(
            state_dir().unwrap(),
            PathBuf::from("/tmp/recon-home/.local/state").join(CONFIG_NAMESPACE)
        );
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", "/tmp/xdg-config");
            std::env::set_var("XDG_STATE_HOME", "/tmp/xdg-state");
        }
        assert_eq!(
            config_dir().unwrap(),
            PathBuf::from("/tmp/xdg-config").join(CONFIG_NAMESPACE)
        );
        assert_eq!(
            state_dir().unwrap(),
            PathBuf::from("/tmp/xdg-state").join(CONFIG_NAMESPACE)
        );
        unsafe { std::env::set_var("XDG_CONFIG_HOME", "not/absolute") };
        assert_eq!(
            config_dir().unwrap(),
            PathBuf::from("/tmp/recon-home/.config").join(CONFIG_NAMESPACE)
        );
        unsafe {
            std::env::remove_var("HOME");
            std::env::remove_var("XDG_CONFIG_HOME");
            std::env::remove_var("XDG_STATE_HOME");
        }
        assert!(config_dir().is_none());
        assert!(state_dir().is_none());
        assert!(legacy_dir().is_none());
        unsafe { std::env::set_var("HOME", "") };
        assert!(state_dir().is_none(), "an empty HOME is not a home");
        saved.restore();
    }
    #[test]
    #[cfg(not(windows))]
    fn development_roots_do_not_read_or_migrate_installed_app_data() {
        let _guard = env_lock();
        let saved = Env::capture();
        unsafe {
            std::env::set_var("HOME", "/tmp/recon-channel-home");
            std::env::remove_var("XDG_CONFIG_HOME");
            std::env::remove_var("XDG_STATE_HOME");
        }
        let support =
            PathBuf::from("/tmp/recon-channel-home/Library/Application Support").join(APP_NAME);
        assert_eq!(legacy_dir().unwrap(), support);
        assert_eq!(
            documents_projects_root().unwrap(),
            PathBuf::from("/tmp/recon-channel-home/Documents").join(APP_NAME)
        );
        assert_eq!(
            config_dir().unwrap(),
            PathBuf::from("/tmp/recon-channel-home/.config").join(CONFIG_NAMESPACE)
        );
        assert_eq!(
            state_dir().unwrap(),
            PathBuf::from("/tmp/recon-channel-home/.local/state").join(CONFIG_NAMESPACE)
        );
        if DEVELOPMENT {
            assert_ne!(APP_NAME, "Recon");
            assert_ne!(CONFIG_NAMESPACE, "recon");
        }
        saved.restore();
    }
    #[test]
    #[cfg(windows)]
    fn windows_roots_use_the_user_profile_and_keep_development_isolated() {
        let _guard = env_lock();
        let names = [
            "USERPROFILE",
            "HOME",
            "APPDATA",
            "LOCALAPPDATA",
            "RECON_PROJECTS_HOME",
        ];
        let saved: Vec<_> = names
            .iter()
            .map(|name| (*name, std::env::var_os(name)))
            .collect();
        let scratch = tempfile::tempdir().unwrap();
        let root = scratch.path();
        unsafe {
            std::env::remove_var("HOME");
            std::env::remove_var("RECON_PROJECTS_HOME");
            std::env::set_var("USERPROFILE", root);
            std::env::set_var("APPDATA", root.join("Roaming"));
            std::env::set_var("LOCALAPPDATA", root.join("Local"));
        }
        assert_eq!(home_dir().unwrap(), root);
        assert_eq!(
            config_dir().unwrap(),
            root.join("Roaming").join(CONFIG_NAMESPACE)
        );
        assert_eq!(
            state_dir().unwrap(),
            root.join("Local").join(CONFIG_NAMESPACE)
        );
        assert_eq!(
            projects_root().unwrap(),
            root.join("Local").join(APP_NAME).join("projects")
        );
        unsafe { std::env::remove_var("APPDATA") };
        assert_eq!(
            config_dir().unwrap(),
            root.join("AppData/Roaming").join(CONFIG_NAMESPACE)
        );
        unsafe { std::env::set_var("APPDATA", "relative") };
        assert_eq!(
            config_dir().unwrap(),
            root.join("AppData/Roaming").join(CONFIG_NAMESPACE)
        );
        for (name, value) in saved {
            unsafe {
                match value {
                    Some(value) => std::env::set_var(name, value),
                    None => std::env::remove_var(name),
                }
            }
        }
        if DEVELOPMENT {
            assert_ne!(CONFIG_NAMESPACE, "recon");
        }
    }
    #[test]
    fn atomic_write_leaves_no_temporary_behind() {
        let dir = std::env::temp_dir().join(format!("recon-atomic-{}", std::process::id()));
        let file = dir.join("thing.json");
        write_atomically(&file, "first").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "first");
        write_atomically(&file, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "second");
        assert!(!dir.join("thing.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn oversized_files_are_refused_rather_than_read() {
        let dir = std::env::temp_dir().join(format!("recon-bounded-{}", std::process::id()));
        let file = dir.join("big.json");
        write_atomically(&file, &"x".repeat(2048)).unwrap();
        assert!(read_bounded(&file, 1024).is_none());
        assert_eq!(read_bounded(&file, 4096).unwrap().len(), 2048);
        assert!(read_bounded(&dir.join("absent"), 4096).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
