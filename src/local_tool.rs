use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::Stdio;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct LocalTool {
    pub name: String,
    pub description: String,
    pub when_to_use: String,
    pub command: String,
    pub parameters: Vec<Parameter>,
    pub timeout_secs: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Parameter {
    pub name: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: ParameterType,
    #[serde(default)]
    pub required: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ParameterType {
    String,
    Integer,
    Boolean,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct ProjectTool {
    pub name: String,
    pub enabled: bool,
    pub parameters: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_command: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManageAction {
    List,
    Add,
    Update,
    Disable,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManageTool {
    pub action: ManageAction,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when_to_use: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parameters: Option<Vec<Parameter>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defaults: Option<BTreeMap<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offset: Option<usize>,
}

impl ManageTool {
    pub fn validate(&self) -> Result<(), String> {
        let definition = self.description.is_some()
            || self.when_to_use.is_some()
            || self.command.is_some()
            || self.parameters.is_some()
            || self.timeout_secs.is_some();
        let project = self.defaults.is_some() || self.enabled.is_some();
        if self.action == ManageAction::List {
            if definition || project {
                return Err("list takes only name, limit and offset".into());
            }
            if self.limit.is_some_and(|limit| !(1..=200).contains(&limit))
                || self.offset.is_some_and(|offset| offset > 1_000_000)
            {
                return Err("Use limit 1–200 and offset 0–1000000".into());
            }
            return Ok(());
        }
        if !self.name.as_deref().is_some_and(valid_name) {
            return Err("name is required; use letters, numbers, underscores or hyphens".into());
        }
        if self.limit.is_some() || self.offset.is_some() {
            return Err("limit and offset apply only to list".into());
        }
        match self.action {
            ManageAction::Add
                if self.description.is_none()
                    || self.when_to_use.is_none()
                    || self.command.is_none() =>
            {
                Err("add requires description, when_to_use and command".into())
            }
            ManageAction::Update if !definition && !project => {
                Err("update requires at least one field to change".into())
            }
            ManageAction::Disable if definition || project => {
                Err("disable takes only name and preserves its configuration".into())
            }
            _ => Ok(()),
        }
    }
}

pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}

impl LocalTool {
    /// Project defaults may omit arguments that the caller supplies at execution time.
    pub(crate) fn validate_defaults(
        &self,
        defaults: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let mut optional = self.clone();
        for parameter in &mut optional.parameters {
            parameter.required = false;
        }
        optional.arguments(&json!({}), defaults).map(|_| ())
    }

    pub fn validate(&self) -> Result<(), String> {
        if !valid_name(&self.name) {
            return Err("Use a tool name with letters, numbers, underscores or hyphens".into());
        }
        if self.description.trim().is_empty()
            || self.when_to_use.trim().is_empty()
            || self.command.trim().is_empty()
        {
            return Err("Enter a description, usage conditions and a command".into());
        }
        if self.timeout_secs == 0 {
            return Err("Timeout must be at least 1 second".into());
        }
        let mut names = HashSet::new();
        for parameter in &self.parameters {
            if !valid_name(&parameter.name)
                || !names.insert(&parameter.name)
                || parameter.description.trim().is_empty()
            {
                return Err("Each parameter needs a unique name, type and description".into());
            }
        }
        Ok(())
    }
    pub fn schema(&self, defaults: &BTreeMap<String, String>) -> Value {
        let mut properties = serde_json::Map::new();
        let mut required = Vec::new();
        for parameter in &self.parameters {
            let kind = match parameter.kind {
                ParameterType::String => "string",
                ParameterType::Integer => "integer",
                ParameterType::Boolean => "boolean",
            };
            properties.insert(
                parameter.name.clone(),
                json!({"type": kind, "description": parameter.description}),
            );
            if parameter.required && !defaults.contains_key(&parameter.name) {
                required.push(parameter.name.clone());
            }
        }
        json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
    }
    pub fn arguments(
        &self,
        supplied: &Value,
        defaults: &BTreeMap<String, String>,
    ) -> Result<Value, String> {
        self.validate()?;
        let supplied = supplied
            .as_object()
            .ok_or("Tool arguments must be an object")?;
        for name in supplied.keys().chain(defaults.keys()) {
            if !self.parameters.iter().any(|p| &p.name == name) {
                return Err(format!("Unknown parameter `{name}`"));
            }
        }
        let mut merged = serde_json::Map::new();
        for parameter in &self.parameters {
            let value = if let Some(value) = supplied.get(&parameter.name) {
                Some(value.clone())
            } else if let Some(value) = defaults.get(&parameter.name) {
                Some(match parameter.kind {
                    ParameterType::String => json!(value),
                    _ => serde_json::from_str(value)
                        .map_err(|_| format!("Invalid project value for `{}`", parameter.name))?,
                })
            } else {
                None
            };
            if let Some(value) = value {
                let valid = match parameter.kind {
                    ParameterType::String => value.is_string(),
                    ParameterType::Integer => value.is_i64() || value.is_u64(),
                    ParameterType::Boolean => value.is_boolean(),
                };
                if !valid {
                    return Err(format!("Wrong type for `{}`", parameter.name));
                }
                merged.insert(parameter.name.clone(), value);
            } else if parameter.required {
                return Err(format!("`{}` is required", parameter.name));
            }
        }
        Ok(Value::Object(merged))
    }
}

// A shell can spawn children; cancellation must also close their inherited output pipes.
#[cfg(unix)]
struct ProcessGroup(u32);
#[cfg(unix)]
impl Drop for ProcessGroup {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        // The command starts a fresh group with its own pid; never signal our app's group.
        unsafe {
            kill(-(self.0 as i32), 9);
        }
    }
}
#[cfg(windows)]
struct ProcessGroup(std::os::windows::io::OwnedHandle);
#[cfg(windows)]
impl ProcessGroup {
    fn attach(child: &tokio::process::Child) -> Result<Self, String> {
        use std::os::windows::io::{AsRawHandle, FromRawHandle};
        use windows_sys::Win32::System::JobObjects::*;
        // Closing the job also closes descendants and the pipes they inherited.
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let job = Self(unsafe { std::os::windows::io::OwnedHandle::from_raw_handle(raw) });
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let process = child.raw_handle().ok_or("Tool process has no handle")?;
        if unsafe {
            SetInformationJobObject(
                job.0.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                std::mem::size_of_val(&limits) as u32,
            )
        } == 0
            || unsafe { AssignProcessToJobObject(job.0.as_raw_handle(), process) } == 0
        {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(job)
    }
}
async fn read_output(
    mut reader: impl tokio::io::AsyncRead + Unpin,
) -> Result<(String, bool), String> {
    const LIMIT: usize = 256 * 1024;
    let mut bytes = Vec::new();
    let mut buffer = [0; 8192];
    let mut truncated = false;
    loop {
        let count = reader.read(&mut buffer).await.map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        let keep = count.min(LIMIT - bytes.len());
        bytes.extend_from_slice(&buffer[..keep]);
        truncated |= keep < count;
    }
    Ok((String::from_utf8_lossy(&bytes).into_owned(), truncated))
}

pub async fn execute(
    tool: LocalTool,
    arguments: Value,
    directory: Option<PathBuf>,
) -> Result<String, String> {
    tool.validate()?;
    #[cfg(unix)]
    let mut command = {
        let mut command = tokio::process::Command::new("/bin/sh");
        command.arg("-c").arg(&tool.command);
        command.as_std_mut().process_group(0);
        command
    };
    #[cfg(windows)]
    let mut command = {
        let mut command = tokio::process::Command::new("powershell.exe");
        command.args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!("[Console]::InputEncoding = [Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); {}", tool.command))
            .creation_flags(windows_sys::Win32::System::Threading::CREATE_NO_WINDOW);
        command
    };
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    if let Some(directory) = directory {
        command
            .current_dir(&directory)
            .env("RECON_PROJECT_DIR", directory);
    }
    let mut child = command
        .spawn()
        .map_err(|error| format!("Could not start tool: {error}"))?;
    #[cfg(unix)]
    let _group = ProcessGroup(child.id().ok_or("Tool process has no id")?);
    #[cfg(windows)]
    let _group = ProcessGroup::attach(&child)
        .map_err(|error| format!("Could not track tool process: {error}"))?;
    let mut stdin = child.stdin.take().ok_or("Tool has no input pipe")?;
    let stdout = child.stdout.take().ok_or("Tool has no output pipe")?;
    let stderr = child.stderr.take().ok_or("Tool has no error pipe")?;
    let run = async {
        let input = async {
            if let Err(error) = stdin.write_all(arguments.to_string().as_bytes()).await
                && error.kind() != std::io::ErrorKind::BrokenPipe
            {
                return Err(error.to_string());
            }
            if let Err(error) = stdin.shutdown().await
                && error.kind() != std::io::ErrorKind::BrokenPipe
            {
                return Err(error.to_string());
            }
            drop(stdin);
            Ok::<_, String>(())
        };
        let (_, stdout, stderr, status) =
            tokio::try_join!(input, read_output(stdout), read_output(stderr), async {
                child.wait().await.map_err(|e| e.to_string())
            })?;
        let result =
            json!({"exit_code": status.code(), "stdout": stdout.0, "stderr": stderr.0, "stdout_truncated": stdout.1, "stderr_truncated": stderr.1}).to_string();
        if status.success() {
            Ok(result)
        } else {
            Err(result)
        }
    };
    tokio::time::timeout(
        std::time::Duration::from_secs(u64::from(tool.timeout_secs)),
        run,
    )
    .await
    .map_err(|_| format!("Tool timed out after {} seconds", tool.timeout_secs))?
}
