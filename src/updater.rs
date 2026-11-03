//! Release downloads and installation run independently of project HTTP traffic.
use futures::StreamExt;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

type Result<T> = std::result::Result<T, String>;
const RELEASE_URL: &str = "https://api.github.com/repos/Vozenio/recon/releases/latest";
const MAX_DOWNLOAD: u64 = 150 * 1024 * 1024;
const MAX_EXPANDED: u64 = 512 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct Release {
    pub(crate) tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Clone, Debug, Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    digest: Option<String>,
}

#[derive(Clone, Copy)]
pub(crate) enum Platform {
    Mac,
    Windows,
}
impl Platform {
    pub(crate) fn current() -> Result<Self> {
        if cfg!(target_os = "macos") {
            Ok(Self::Mac)
        } else if cfg!(all(windows, target_arch = "x86_64")) {
            Ok(Self::Windows)
        } else {
            Err("Automatic updates are not available on this platform.".into())
        }
    }
    fn asset_name(self, version: &str) -> String {
        match self {
            Self::Mac => format!("Recon-{version}-macos.zip"),
            Self::Windows => format!("Recon-{version}-windows-x64.zip"),
        }
    }
    fn alias(self) -> &'static str {
        match self {
            Self::Mac => "Recon-macos.zip",
            Self::Windows => "Recon-windows-x64.zip",
        }
    }
}

fn version(tag: &str) -> Result<semver::Version> {
    semver::Version::parse(tag.strip_prefix('v').unwrap_or(tag))
        .map_err(|_| "The release version is invalid.".into())
}
impl Release {
    pub(crate) fn package_size(&self) -> u64 {
        Platform::current()
            .and_then(|platform| self.asset(platform))
            .map_or(0, |asset| asset.size)
    }
    pub(crate) fn newer_than(&self, current: &str) -> Result<bool> {
        let latest = version(&self.tag_name)?;
        Ok(!self.draft
            && !self.prerelease
            && latest.pre.is_empty()
            && latest.cmp_precedence(&version(current)?).is_gt())
    }
    fn asset(&self, platform: Platform) -> Result<&Asset> {
        let version = version(&self.tag_name)?.to_string();
        self.assets
            .iter()
            .find(|a| a.name == platform.asset_name(&version))
            .or_else(|| self.assets.iter().find(|a| a.name == platform.alias()))
            .ok_or_else(|| "This release has no update package for your platform.".into())
    }
}

fn client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(concat!("recon-updater/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(600))
        .https_only(true)
        .build()
        .map_err(|e| e.to_string())
}
pub(crate) async fn latest() -> Result<Release> {
    let response = client()?
        .get(RELEASE_URL)
        .header("Accept", "application/vnd.github+json")
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let bytes = bounded_bytes(response, 2 * 1024 * 1024).await?;
    serde_json::from_slice(&bytes).map_err(|_| "GitHub returned an unreadable release.".into())
}
async fn bounded_bytes(response: reqwest::Response, limit: usize) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    let mut stream = response.bytes_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| e.to_string())?;
        if body.len().saturating_add(chunk.len()) > limit {
            return Err("The update response is too large.".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}
fn release_asset_url(url: &str) -> Result<&str> {
    let parsed =
        reqwest::Url::parse(url).map_err(|_| "Invalid update download URL.".to_string())?;
    if parsed.scheme() != "https"
        || parsed.host_str() != Some("github.com")
        || !parsed
            .path()
            .starts_with("/Vozenio/recon/releases/download/")
        || parsed.port().is_some()
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return Err("The update download is not from Recon's GitHub releases.".into());
    }
    Ok(url)
}
fn digest_value(digest: &str) -> Result<String> {
    let digest = digest.strip_prefix("sha256:").unwrap_or(digest);
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("The update checksum is invalid.".into());
    }
    Ok(digest.to_ascii_lowercase())
}
fn checksum_entry(text: &str, name: &str) -> Result<String> {
    let matches = text
        .lines()
        .filter_map(|line| {
            let (hash, file) = line.split_once(char::is_whitespace)?;
            (file.trim().trim_start_matches('*') == name).then_some(hash)
        })
        .collect::<Vec<_>>();
    if matches.len() != 1 {
        return Err("The release is missing an unambiguous package checksum.".into());
    }
    digest_value(matches[0])
}
async fn expected_digest(
    client: &reqwest::Client,
    release: &Release,
    asset: &Asset,
) -> Result<String> {
    if let Some(digest) = &asset.digest {
        return digest_value(digest);
    }
    let sums = release
        .assets
        .iter()
        .find(|a| a.name == "SHA256SUMS.txt")
        .or_else(|| {
            release.assets.iter().find(|a| {
                a.name
                    == if asset.name.contains("windows") {
                        "SHA256SUMS-windows.txt"
                    } else {
                        "SHA256SUMS-macos.txt"
                    }
            })
        })
        .ok_or_else(|| {
            "The release has no package checksum. Try again after it is published.".to_string()
        })?;
    let response = client
        .get(release_asset_url(&sums.browser_download_url)?)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    let bytes = bounded_bytes(response, 64 * 1024).await?;
    checksum_entry(
        std::str::from_utf8(&bytes).map_err(|_| "Invalid checksum file.".to_string())?,
        &asset.name,
    )
}

pub(crate) struct Prepared {
    _directory: tempfile::TempDir,
    source: PathBuf,
    tag: String,
    platform: Platform,
}
pub(crate) enum DownloadEvent {
    Progress(u64, u64),
    Verifying,
    Finished(Result<Prepared>),
}
pub(crate) async fn download(
    release: Release,
    sender: futures::channel::mpsc::UnboundedSender<DownloadEvent>,
) {
    let result = download_inner(&release, &sender).await;
    let _ = sender.unbounded_send(DownloadEvent::Finished(result));
}
async fn download_inner(
    release: &Release,
    sender: &futures::channel::mpsc::UnboundedSender<DownloadEvent>,
) -> Result<Prepared> {
    let platform = Platform::current()?;
    let asset = release.asset(platform)?;
    if asset.size == 0 || asset.size > MAX_DOWNLOAD {
        return Err("The update package size is invalid.".into());
    }
    let client = client()?;
    let digest = expected_digest(&client, release, asset).await?;
    let directory = tempfile::Builder::new()
        .prefix("recon-download-")
        .tempdir()
        .map_err(|e| e.to_string())?;
    let archive = directory.path().join("update.zip");
    let mut file = fs::File::create(&archive).map_err(|e| e.to_string())?;
    let response = client
        .get(release_asset_url(&asset.browser_download_url)?)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .error_for_status()
        .map_err(|e| e.to_string())?;
    receive_package(
        response.bytes_stream(),
        &mut file,
        asset.size,
        &digest,
        sender,
    )
    .await?;
    drop(file);
    let _ = sender.unbounded_send(DownloadEvent::Verifying);
    let extracted = directory.path().join("extracted");
    extract_zip(&archive, &extracted)?;
    let source = match platform {
        Platform::Mac => extracted.join("Recon.app"),
        Platform::Windows => extracted,
    };
    validate_package(&source, platform, &release.tag_name)?;
    Ok(Prepared {
        _directory: directory,
        source,
        tag: release.tag_name.clone(),
        platform,
    })
}

async fn receive_package(
    mut stream: impl futures::Stream<Item = reqwest::Result<bytes::Bytes>> + Unpin,
    file: &mut fs::File,
    expected_size: u64,
    digest: &str,
    sender: &futures::channel::mpsc::UnboundedSender<DownloadEvent>,
) -> Result<()> {
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut received = 0;
    let mut last_progress = std::time::Instant::now();
    while let Some(chunk) = stream.next().await {
        if sender.is_closed() {
            return Err("Update download cancelled.".into());
        }
        let chunk = chunk.map_err(|e| e.to_string())?;
        received += chunk.len() as u64;
        if received > expected_size {
            return Err("The package is larger than its published size.".into());
        }
        file.write_all(&chunk).map_err(|e| e.to_string())?;
        hash.update(&chunk);
        if last_progress.elapsed() >= Duration::from_millis(100) {
            let _ = sender.unbounded_send(DownloadEvent::Progress(received, expected_size));
            last_progress = std::time::Instant::now();
        }
    }
    if received != expected_size {
        return Err("The update download is incomplete.".into());
    }
    let actual = crate::codec::hex_encode(hash.finish().as_ref());
    if actual != digest {
        return Err("The update checksum does not match. Download it again.".into());
    }
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(())
}

fn extract_zip(archive: &Path, destination: &Path) -> Result<()> {
    fs::create_dir(destination).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(fs::File::open(archive).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if zip.len() > 10_000 {
        return Err("The update archive contains too many files.".into());
    }
    let mut total = 0u64;
    for ix in 0..zip.len() {
        let mut entry = zip.by_index(ix).map_err(|e| e.to_string())?;
        let path = entry
            .enclosed_name()
            .ok_or_else(|| "Invalid path in update archive.".to_string())?;
        if entry.name().map_err(|e| e.to_string())?.contains('\\')
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err("Links and ambiguous paths are not supported in update archives.".into());
        }
        total = total
            .checked_add(entry.size())
            .ok_or("The update archive is too large.")?;
        if total > MAX_EXPANDED {
            return Err("The expanded update package is too large.".into());
        }
        let target = destination.join(path);
        if entry.is_dir() {
            fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        fs::create_dir_all(target.parent().ok_or("Invalid update path.")?)
            .map_err(|e| e.to_string())?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&target)
            .map_err(|e| e.to_string())?;
        let size = entry.size();
        let copied = std::io::copy(&mut (&mut entry).take(size + 1), &mut file)
            .map_err(|e| e.to_string())?;
        if copied != size {
            return Err("An update archive entry is incomplete.".into());
        }
        #[cfg(unix)]
        if let Some(mode) = entry.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&target, fs::Permissions::from_mode(mode & 0o777))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

fn validate_package(source: &Path, platform: Platform, tag: &str) -> Result<()> {
    match platform {
        Platform::Mac => {
            #[cfg(target_os = "macos")]
            {
                for (key, expected) in [
                    ("CFBundleIdentifier", "com.recon.app".to_string()),
                    ("CFBundleExecutable", "recon".to_string()),
                    ("CFBundleShortVersionString", version(tag)?.to_string()),
                ] {
                    let output = Command::new("/usr/libexec/PlistBuddy")
                        .args(["-c", &format!("Print :{key}")])
                        .arg(source.join("Contents/Info.plist"))
                        .output()
                        .map_err(|e| e.to_string())?;
                    if !output.status.success()
                        || String::from_utf8_lossy(&output.stdout).trim() != expected
                    {
                        return Err("The downloaded app does not match the release.".into());
                    }
                }
                let output = Command::new("/usr/bin/codesign")
                    .args(["--verify", "--deep", "--strict"])
                    .arg(source)
                    .output()
                    .map_err(|e| e.to_string())?;
                if !output.status.success() {
                    return Err("The downloaded app's signature is invalid.".into());
                }
                let binary = source.join("Contents/MacOS/recon");
                let output = Command::new("/usr/bin/lipo")
                    .arg("-verify_arch")
                    .arg(std::env::consts::ARCH.replace("aarch64", "arm64"))
                    .arg(binary)
                    .output()
                    .map_err(|e| e.to_string())?;
                if !output.status.success() {
                    return Err("This update does not support your Mac's processor.".into());
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                let _ = (source, tag);
                return Err("Cannot install a macOS app on this platform.".into());
            }
        }
        Platform::Windows => {
            let exe = source.join("recon.exe");
            let mut file = fs::File::open(exe)
                .map_err(|_| "The update package has no recon.exe.".to_string())?;
            let mut magic = [0; 2];
            file.read_exact(&mut magic).map_err(|e| e.to_string())?;
            if magic != *b"MZ" {
                return Err("The downloaded Windows application is invalid.".into());
            }
        }
    }
    Ok(())
}

pub(crate) fn installed_location() -> Result<PathBuf> {
    if cfg!(debug_assertions) {
        return Err(
            "Development builds cannot replace an installed app. Use a packaged release.".into(),
        );
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    #[cfg(target_os = "macos")]
    {
        let bundle = exe
            .parent()
            .and_then(Path::parent)
            .and_then(Path::parent)
            .ok_or("Recon is not running from an app bundle.")?;
        if bundle
            .extension()
            .is_none_or(|extension| extension != "app")
        {
            return Err("Move Recon.app to Applications before updating.".into());
        }
        bundle.canonicalize().map_err(|e| e.to_string())
    }
    #[cfg(windows)]
    {
        return exe
            .parent()
            .ok_or_else(|| "Recon's installation folder is missing.".to_owned())
            .and_then(|p| p.canonicalize().map_err(|e| e.to_string()));
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = exe;
        Err("Automatic updates are not available on this platform.".into())
    }
}

#[derive(Serialize, Deserialize)]
struct InstallPlan {
    target: PathBuf,
    incoming: PathBuf,
    backup: PathBuf,
    parent_pid: u32,
    tag: String,
    mac: bool,
    result: PathBuf,
    confirmation: PathBuf,
}
pub(crate) struct Installer {
    directory: tempfile::TempDir,
    helper: PathBuf,
    plan: PathBuf,
}
impl Prepared {
    pub(crate) fn prepare_install(&self, target: &Path) -> Result<Installer> {
        let parent = target
            .parent()
            .ok_or("The installation folder is missing.")?;
        let directory = tempfile::Builder::new().prefix(".recon-update-").tempdir_in(parent)
            .map_err(|_| "Recon's installation folder is read-only. Move the app to a writable folder and try again.".to_string())?;
        let incoming = directory.path().join("incoming");
        copy_tree(&self.source, &incoming)?;
        if matches!(self.platform, Platform::Windows) {
            // Keep installer ownership/uninstall metadata when updating an installed ZIP payload.
            for entry in fs::read_dir(target).map_err(|e| e.to_string())? {
                let entry = entry.map_err(|e| e.to_string())?;
                if entry.file_name().to_string_lossy().starts_with("unins")
                    && entry.file_type().map_err(|e| e.to_string())?.is_file()
                {
                    fs::copy(entry.path(), incoming.join(entry.file_name()))
                        .map_err(|e| e.to_string())?;
                }
            }
        }
        validate_package(&incoming, self.platform, &self.tag)?;
        let helper = directory.path().join(if cfg!(windows) {
            "recon-update-helper.exe"
        } else {
            "recon-update-helper"
        });
        fs::copy(std::env::current_exe().map_err(|e| e.to_string())?, &helper)
            .map_err(|e| e.to_string())?;
        #[cfg(windows)]
        for entry in fs::read_dir(target).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            if entry
                .path()
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("dll"))
            {
                fs::copy(entry.path(), directory.path().join(entry.file_name()))
                    .map_err(|e| e.to_string())?;
            }
        }
        let result = result_path()?;
        fs::create_dir_all(result.parent().ok_or("No update status folder.")?)
            .map_err(|e| e.to_string())?;
        let plan = InstallPlan {
            target: target.to_path_buf(),
            incoming,
            backup: directory.path().join("previous"),
            parent_pid: std::process::id(),
            tag: self.tag.clone(),
            mac: matches!(self.platform, Platform::Mac),
            result,
            confirmation: directory.path().join("started.json"),
        };
        let path = directory.path().join("install.json");
        fs::write(&path, serde_json::to_vec(&plan).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        Ok(Installer {
            directory,
            helper,
            plan: path,
        })
    }
}
fn copy_tree(source: &Path, destination: &Path) -> Result<()> {
    fs::create_dir(destination).map_err(|e| e.to_string())?;
    for entry in fs::read_dir(source).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_symlink() {
            return Err("An update package contains a symbolic link.".into());
        }
        if kind.is_dir() {
            copy_tree(&entry.path(), &destination.join(entry.file_name()))?;
        } else if kind.is_file() {
            fs::copy(entry.path(), destination.join(entry.file_name()))
                .map_err(|e| e.to_string())?;
        } else {
            return Err("An update package contains an unsupported file.".into());
        }
    }
    Ok(())
}
impl Installer {
    pub(crate) fn launch(self) -> Result<()> {
        let mut command = Command::new(&self.helper);
        command
            .arg("--recon-install-update")
            .arg(&self.plan)
            // Windows refuses to rename a folder that a running process uses as its working
            // folder, so the helper that swaps the install must not inherit the app's.
            .current_dir(self.directory.path())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let child = command.spawn().map_err(|e| e.to_string())?;
        let _ = fs::write(
            self.directory.path().join("helper.pid"),
            child.id().to_string(),
        );
        if let Ok(pending) = pending_path() {
            let _ = fs::write(pending, self.plan.to_string_lossy().as_bytes());
        }
        let _ = self.directory.keep();
        Ok(())
    }
}
fn result_path() -> Result<PathBuf> {
    crate::paths::state_dir()
        .map(|p| p.join("update-result.txt"))
        .ok_or_else(|| "No update status folder is available.".into())
}
fn pending_path() -> Result<PathBuf> {
    Ok(result_path()?.with_file_name("update-pending.txt"))
}

#[derive(Serialize, Deserialize)]
struct StartupConfirmation {
    version: String,
    pid: u32,
}

/// Called only after the main window, session and project restoration finish.
pub(crate) fn confirm_startup() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(std::ffi::OsStr::new("--recon-update-startup")) {
        return;
    }
    let Some(path) = args.next() else {
        return;
    };
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let Ok(plan) = serde_json::from_slice::<InstallPlan>(&bytes) else {
        return;
    };
    if version(&plan.tag).ok().as_ref() != version(env!("CARGO_PKG_VERSION")).ok().as_ref() {
        return;
    }
    if !running_from(&plan.target, plan.mac) {
        return;
    }
    let confirmation = StartupConfirmation {
        version: env!("CARGO_PKG_VERSION").into(),
        pid: std::process::id(),
    };
    if let Ok(bytes) = serde_json::to_vec(&confirmation) {
        let temporary = plan.confirmation.with_extension("tmp");
        if fs::write(&temporary, bytes).is_ok() {
            let _ = fs::rename(temporary, &plan.confirmation);
        }
    }
}

fn running_from(target: &Path, mac: bool) -> bool {
    let executable = if mac {
        target.join("Contents/MacOS/recon")
    } else {
        target.join("recon.exe")
    };
    match (
        std::env::current_exe()
            .ok()
            .and_then(|p| fs::canonicalize(p).ok()),
        fs::canonicalize(executable).ok(),
    ) {
        (Some(running), Some(expected)) => running == expected,
        _ => false,
    }
}

/// A helper interrupted between renames leaves a journal and its old app intact.
/// Restart recovery through a helper so Windows never renames a running executable.
pub(crate) fn recover_interrupted() -> Option<i32> {
    if std::env::args_os().nth(1).is_some() {
        return None;
    }
    let pending = pending_path().ok()?;
    let path = PathBuf::from(fs::read_to_string(&pending).ok()?);
    let directory = path.parent()?;
    let mut plan: InstallPlan = serde_json::from_slice(&fs::read(&path).ok()?).ok()?;
    if !running_from(&plan.target, plan.mac) && !running_from(&plan.backup, plan.mac) {
        return None;
    }
    let helper_pid = fs::read_to_string(directory.join("helper.pid"))
        .ok()
        .and_then(|s| s.parse().ok());
    if helper_pid.is_some_and(process_alive) || process_alive(plan.parent_pid) {
        return None;
    }
    if directory.join("confirmed").exists() || !plan.backup.exists() {
        if cleanup_install(directory) {
            let _ = fs::remove_file(pending);
        }
        return None;
    }
    plan.parent_pid = std::process::id();
    fs::write(&path, serde_json::to_vec(&plan).ok()?).ok()?;
    let helper = directory.join(if cfg!(windows) {
        "recon-update-helper.exe"
    } else {
        "recon-update-helper"
    });
    match Command::new(helper)
        .arg("--recon-recover-update")
        .current_dir(directory)
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(_) => Some(0),
        Err(error) => {
            let _ = fs::write(
                &plan.result,
                format!(
                    "An interrupted update needs recovery from {}: {error}",
                    plan.backup.display()
                ),
            );
            None
        }
    }
}

fn process_alive(pid: u32) -> bool {
    #[cfg(unix)]
    {
        Command::new("/bin/kill")
            .args(["-0", &pid.to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::{CloseHandle, WAIT_TIMEOUT},
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return false;
            }
            let alive = WaitForSingleObject(handle, 0) == WAIT_TIMEOUT;
            CloseHandle(handle);
            alive
        }
    }
}
pub(crate) fn previous_failure() -> Option<String> {
    let path = result_path().ok()?;
    let text = fs::read_to_string(&path).ok()?;
    let _ = fs::remove_file(path);
    (!text.is_empty()).then_some(text)
}

/// Runs before GPUI initialization so the helper never opens listeners or project files.
pub(crate) fn run_helper() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    let kind = args.next()?;
    let recovery = kind == "--recon-recover-update";
    if kind != "--recon-install-update" && !recovery {
        return None;
    }
    let Some(path) = args.next() else {
        return Some(1);
    };
    let path = PathBuf::from(path);
    let result = (|| {
        let plan: InstallPlan =
            serde_json::from_slice(&fs::read(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        let exited = wait_for_parent(plan.parent_pid);
        let result = match exited {
            Ok(()) => {
                let result = if recovery {
                    restore_interrupted(&plan)
                } else {
                    install(&plan, &path)
                };
                if (result.is_err() || recovery) && plan.target.exists() {
                    // Publish the error before reopening so About can show it immediately.
                    if let Err(error) = &result {
                        let _ = fs::write(&plan.result, error);
                    }
                    let _ = relaunch(&plan.target, plan.mac);
                }
                result
            }
            Err(error) => Err(error),
        };
        if let Err(error) = &result {
            let _ = fs::write(&plan.result, error);
        }
        // Never delete a backup when restoration itself failed.
        if result.is_ok() || !plan.backup.exists() {
            if result.is_ok()
                && let Some(directory) = path.parent()
            {
                let _ = fs::write(directory.join("confirmed"), b"complete");
            }
            if let Some(directory) = path.parent() {
                cleanup_install(directory);
            }
            // A Windows helper keeps its own exe/DLL open. Keep the journal
            // until the next launch can finish removing that directory.
            if !path.parent().is_some_and(Path::exists)
                && let Ok(pending) = pending_path()
            {
                let _ = fs::remove_file(pending);
            }
        }
        result
    })();
    Some(if result.is_ok() { 0 } else { 1 })
}
fn cleanup_install(directory: &Path) -> bool {
    let Ok(entries) = fs::read_dir(directory) else {
        return !directory.exists();
    };
    // Keep the journal readable if Windows still holds the helper exe or DLLs.
    for entry in entries {
        let Ok(entry) = entry else {
            return false;
        };
        if entry.file_name() == "install.json"
            || entry.file_name() == "helper.pid"
            || entry.file_name() == "confirmed"
        {
            continue;
        }
        let result = if entry.path().is_dir() {
            fs::remove_dir_all(entry.path())
        } else {
            fs::remove_file(entry.path())
        };
        if result.is_err() {
            return false;
        }
    }
    for name in ["helper.pid", "confirmed", "install.json"] {
        let _ = fs::remove_file(directory.join(name));
    }
    fs::remove_dir(directory).is_ok()
}
fn wait_for_parent(pid: u32) -> Result<()> {
    #[cfg(unix)]
    {
        let started = std::time::Instant::now();
        loop {
            let alive = Command::new("/bin/kill")
                .args(["-0", &pid.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .map_err(|e| e.to_string())?
                .success();
            if !alive {
                return Ok(());
            }
            if started.elapsed() > Duration::from_secs(120) {
                return Err("Recon did not exit; its files were not replaced.".into());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::{
            Foundation::{CloseHandle, ERROR_INVALID_PARAMETER, GetLastError, WAIT_OBJECT_0},
            System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
        };
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if handle.is_null() {
                return if GetLastError() == ERROR_INVALID_PARAMETER {
                    Ok(())
                } else {
                    Err("Could not wait for Recon to exit.".into())
                };
            }
            let result = WaitForSingleObject(handle, 120_000);
            CloseHandle(handle);
            if result != WAIT_OBJECT_0 {
                return Err("Recon did not exit; its files were not replaced.".into());
            }
        }
        Ok(())
    }
}
fn restore_interrupted(plan: &InstallPlan) -> Result<()> {
    if !plan.backup.exists() {
        return Err("The previous app is unavailable.".into());
    }
    if plan.target.exists() {
        let failed = plan.backup.with_file_name("failed");
        fs::rename(&plan.target, failed)
            .map_err(|e| format!("Could not move the interrupted update: {e}"))?;
    }
    fs::rename(&plan.backup, &plan.target).map_err(|e| {
        format!(
            "Could not restore the previous app from {}: {e}",
            plan.backup.display()
        )
    })?;
    let _ = fs::write(
        &plan.result,
        "An interrupted update was rolled back. The previous version is running.",
    );
    Ok(())
}

fn install(plan: &InstallPlan, path: &Path) -> Result<()> {
    validate_package(
        &plan.incoming,
        if plan.mac {
            Platform::Mac
        } else {
            Platform::Windows
        },
        &plan.tag,
    )?;
    replace_with_rollback(&plan.target, &plan.incoming, &plan.backup, || {
        let executable = if plan.mac {
            plan.target.join("Contents/MacOS/recon")
        } else {
            plan.target.join("recon.exe")
        };
        let mut child = Command::new(executable)
            .arg("--recon-update-startup")
            .arg(path)
            .current_dir(plan.target.parent().unwrap_or(&plan.target))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
        let result = wait_for_startup(
            &plan.confirmation,
            &plan.tag,
            child.id(),
            Duration::from_secs(60),
            || {
                child
                    .try_wait()
                    .map(|status| status.is_some())
                    .map_err(|e| e.to_string())
            },
        )
        .and_then(|()| {
            wait_for_stability(Duration::from_secs(3), || {
                child
                    .try_wait()
                    .map(|status| status.is_some())
                    .map_err(|e| e.to_string())
            })
        });
        if result.is_err() {
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    })?;
    #[cfg(windows)]
    sync_installed_version(plan);
    let _ = fs::remove_file(&plan.result);
    Ok(())
}

fn wait_for_startup(
    path: &Path,
    tag: &str,
    pid: u32,
    timeout: Duration,
    mut exited: impl FnMut() -> Result<bool>,
) -> Result<()> {
    let started = std::time::Instant::now();
    loop {
        if exited()? {
            return Err("The new app exited before startup completed.".into());
        }
        if let Ok(bytes) = fs::read(path)
            && let Ok(confirmation) = serde_json::from_slice::<StartupConfirmation>(&bytes)
            && confirmation.pid == pid
            && version(&confirmation.version)? == version(tag)?
        {
            return Ok(());
        }
        if started.elapsed() >= timeout {
            return Err("The new app did not confirm startup in time.".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
fn wait_for_stability(duration: Duration, mut exited: impl FnMut() -> Result<bool>) -> Result<()> {
    let started = std::time::Instant::now();
    loop {
        if exited()? {
            return Err("The new app exited immediately after startup.".into());
        }
        if started.elapsed() >= duration {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn sync_installed_version(plan: &InstallPlan) {
    if !plan.target.join("unins000.exe").exists() {
        return;
    }
    let key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{D3CB32E9-A3C9-4718-9710-B8C76084AA75}_is1";
    let Ok(output) = Command::new("reg.exe")
        .args(["query", key, "/v", "InstallLocation"])
        .output()
    else {
        return;
    };
    let location = String::from_utf8_lossy(&output.stdout);
    if !registered_installation_matches(&location, &plan.target.to_string_lossy()) {
        return;
    }
    let Ok(version) = version(&plan.tag) else {
        return;
    };
    let _ = Command::new("reg.exe")
        .args([
            "add",
            key,
            "/v",
            "DisplayVersion",
            "/t",
            "REG_SZ",
            "/d",
            &version.to_string(),
            "/f",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

#[cfg(windows)]
fn registered_installation_matches(output: &str, target: &str) -> bool {
    fn normalized(path: &str) -> String {
        let path = path.trim().replace('/', "\\").to_lowercase();
        let path = if let Some(network) = path.strip_prefix(r"\\?\unc\") {
            format!(r"\\{network}")
        } else {
            path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
        };
        path.trim_end_matches('\\').to_owned()
    }
    output.lines().any(|line| {
        let Some((name, path)) = line.split_once("REG_SZ") else {
            return false;
        };
        name.trim() == "InstallLocation" && normalized(path) == normalized(target)
    })
}
fn replace_with_rollback(
    target: &Path,
    incoming: &Path,
    backup: &Path,
    activate: impl FnOnce() -> Result<()>,
) -> Result<()> {
    fs::rename(target, backup).map_err(|e| format!("Could not keep the previous app: {e}"))?;
    if let Err(error) = fs::rename(incoming, target) {
        fs::rename(backup, target).map_err(|restore| {
            format!(
                "Installation failed: {error}; restore the previous app from {}: {restore}",
                backup.display()
            )
        })?;
        return Err(format!(
            "Could not install the update; the previous app was restored: {error}"
        ));
    }
    if let Err(error) = activate() {
        fs::rename(target, incoming).map_err(|e| {
            format!(
                "Could not move the failed update: {e}; the previous app is at {}",
                backup.display()
            )
        })?;
        fs::rename(backup, target).map_err(|e| {
            format!(
                "Could not restore the previous app from {}: {e}",
                backup.display()
            )
        })?;
        return Err(format!(
            "Could not restart the update; the previous app was restored: {error}"
        ));
    }
    Ok(())
}
fn relaunch(target: &Path, mac: bool) -> Result<()> {
    if mac {
        let status = Command::new("/usr/bin/open")
            .args(["-n", "-a"])
            .arg(target)
            .status()
            .map_err(|e| e.to_string())?;
        if !status.success() {
            return Err("macOS could not open the updated app.".into());
        }
    } else {
        Command::new(target.join("recon.exe"))
            .current_dir(target.parent().unwrap_or(target))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}
