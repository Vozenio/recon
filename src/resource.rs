//! Shared documents, values and opaque credential references.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::Path;

pub const FILE: &str = "resources.json";
const MAX_BYTES: u64 = 4 * 1024 * 1024;
pub(crate) const MAX_VALID_MINUTES: u64 = 525600;

pub(crate) fn valid_minutes(minutes: u64) -> bool {
    (1..=MAX_VALID_MINUTES).contains(&minutes)
}

/// Blank form values remove expiry; unlike the MCP sentinel, zero is not valid input.
pub(crate) fn parse_duration(text: &str) -> Result<Option<u64>, &'static str> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    text.trim()
        .parse()
        .ok()
        .filter(|minutes| valid_minutes(*minutes))
        .map(Some)
        .ok_or("Enter 1–525600 minutes or leave blank")
}

const PREFIX: &str = "{{recon:";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    Guide,
    #[default]
    Variable,
    Credential,
}
impl ResourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Guide => "Guides",
            Self::Variable => "Variables",
            Self::Credential => "Credentials",
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Resource {
    pub id: u64,
    pub name: String,
    pub kind: ResourceKind,
    pub description: String,
    pub value: String,
    pub expires_at: Option<u64>,
    pub valid_for_minutes: Option<u64>,
}
impl Resource {
    /// Updates the policy, renewing the deadline only when the caller requests it.
    pub(crate) fn set_validity(&mut self, minutes: Option<u64>, renew: bool, now: u64) {
        self.valid_for_minutes = minutes;
        if renew {
            self.expires_at = minutes.map(|minutes| now + minutes * 60);
        }
    }
    pub fn reference(&self) -> String {
        format!("{PREFIX}{}}}}}", self.name)
    }
    pub fn status(&self, now: u64) -> &'static str {
        if self.value.is_empty() {
            "needs_input"
        } else if self.expires_at.is_some_and(|at| now >= at) {
            "expired"
        } else {
            "available"
        }
    }
    pub fn summary(&self, now: u64) -> Value {
        json!({"name": self.name, "type": self.kind, "description": self.description,
            "status": self.status(now), "expires_at": self.expires_at,
            "reference": (self.kind != ResourceKind::Guide).then(|| self.reference())})
    }
    pub fn for_agent(&self, now: u64) -> Value {
        let mut result = self.summary(now);
        if self.kind != ResourceKind::Credential && self.status(now) == "available" {
            result["value"] = self.value.clone().into();
        }
        result
    }
}

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[non_exhaustive]
pub struct Resources {
    pub entries: Vec<Resource>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) imported_projects: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) legacy_bindings: Vec<ResourceBinding>,
}

/// Keep saved templates bound to their original value when old projects used the same name.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct ResourceBinding {
    pub project: String,
    pub name: String,
    pub id: u64,
    #[serde(default)]
    pub local_id: Option<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManageAction {
    Add,
    Update,
    Delete,
}

/// A patch never returns its supplied content or an existing credential value.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManageResource {
    pub action: ManageAction,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: Option<ResourceKind>,
    pub description: Option<String>,
    pub content: Option<String>,
    pub valid_for_minutes: Option<u64>,
}

impl ManageResource {
    pub fn validate(&self) -> Result<(), String> {
        validate_name(&self.name)?;
        let has_patch = self.kind.is_some()
            || self.description.is_some()
            || self.content.is_some()
            || self.valid_for_minutes.is_some();
        if self.action == ManageAction::Delete && has_patch {
            return Err("Delete accepts only action and name".into());
        }
        if self.action == ManageAction::Update && !has_patch {
            return Err("Provide at least one field to update".into());
        }
        if self
            .valid_for_minutes
            .is_some_and(|minutes| minutes != 0 && !valid_minutes(minutes))
        {
            return Err("Use 0–525600 minutes; 0 removes expiry".into());
        }
        Ok(())
    }
}

impl Resources {
    pub fn managed(&self, patch: &ManageResource, now: u64) -> Result<(Self, Resource), String> {
        patch.validate()?;
        let previous = self.get(&patch.name);
        let mut entry = match patch.action {
            ManageAction::Add if previous.is_some() => {
                return Err("A resource with this name already exists".into());
            }
            ManageAction::Add => Resource {
                name: patch.name.clone(),
                kind: patch.kind.unwrap_or(ResourceKind::Guide),
                ..Default::default()
            },
            ManageAction::Update | ManageAction::Delete => {
                previous.cloned().ok_or("No resource with this name")?
            }
        };
        let mut store = self.clone();
        if patch.action == ManageAction::Delete {
            store.entries.retain(|resource| resource.id != entry.id);
            return Ok((store, entry));
        }
        if entry.kind == ResourceKind::Credential
            && patch
                .kind
                .is_some_and(|kind| kind != ResourceKind::Credential)
            && patch.content.is_none()
        {
            return Err(
                "Provide replacement content when changing a credential to a readable type".into(),
            );
        }
        if let Some(kind) = patch.kind {
            entry.kind = kind;
        }
        if let Some(description) = &patch.description {
            entry.description = description.clone();
        }
        if let Some(content) = &patch.content {
            entry.value = content.clone();
        }
        if let Some(minutes) = patch.valid_for_minutes {
            entry.set_validity((minutes != 0).then_some(minutes), true, now);
        } else if patch.content.is_some() && previous.is_some_and(|old| old.value != entry.value) {
            entry.set_validity(entry.valid_for_minutes, true, now);
        }
        entry.id = store.upsert(entry.clone())?;
        Ok((store, entry))
    }
    pub fn load(directory: &Path) -> Result<Self, String> {
        let path = directory.join(FILE);
        match std::fs::metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(format!("Could not read resources: {error}")),
            Ok(meta) if meta.len() > MAX_BYTES => {
                return Err("Resources exceed 4 MB".into());
            }
            Ok(_) => {}
        }
        let text = crate::paths::read_bounded_checked(&path, MAX_BYTES)
            .map_err(|e| format!("Could not read resources: {e}"))?
            .ok_or("Resources disappeared while reading")?;
        let resources: Self = serde_json::from_str(&text).map_err(|_| {
            "Could not restore resources; the original file has been kept".to_owned()
        })?;
        let mut names = std::collections::HashSet::new();
        let mut ids = std::collections::HashSet::new();
        for entry in &resources.entries {
            validate_name(&entry.name)?;
            if entry.id == 0 || !ids.insert(entry.id) || !names.insert(&entry.name) {
                return Err("Resources contain duplicate names or invalid IDs; the original file has been kept".into());
            }
        }
        Ok(resources)
    }
    pub fn save(&self, directory: &Path) -> Result<(), String> {
        crate::paths::write_json_bounded(
            &directory.join(FILE),
            self,
            true,
            MAX_BYTES,
            "Resources exceed 4 MB; shorten their contents",
        )
        .map_err(|e| format!("Could not save resources: {e}"))
    }

    pub fn get(&self, name: &str) -> Option<&Resource> {
        self.entries.iter().find(|entry| entry.name == name)
    }
    pub(crate) fn get_for_project(&self, name: &str, project: &str) -> Option<&Resource> {
        match self
            .legacy_bindings
            .iter()
            .find(|binding| binding.project == project && binding.name == name)
        {
            Some(binding) => {
                if self.get(name).is_some_and(|entry| entry.id != binding.id) {
                    return None;
                }
                self.entries.iter().find(|entry| entry.id == binding.id)
            }
            None => self.get(name),
        }
    }
    pub fn upsert(&mut self, mut resource: Resource) -> Result<u64, String> {
        validate_name(&resource.name)?;
        if self
            .entries
            .iter()
            .any(|other| other.name == resource.name && other.id != resource.id)
        {
            return Err("A resource with this name already exists".into());
        }
        if resource.id == 0 {
            resource.id = self
                .entries
                .iter()
                .map(|entry| entry.id)
                .chain(self.legacy_bindings.iter().map(|binding| binding.id))
                .max()
                .unwrap_or(0)
                .checked_add(1)
                .ok_or("Resource IDs are exhausted")?;
        }
        let id = resource.id;
        match self.entries.iter_mut().find(|entry| entry.id == id) {
            Some(entry) => *entry = resource,
            None => self.entries.push(resource),
        }
        Ok(id)
    }
    pub fn list_for_agent(&self, query: &str, now: u64) -> Value {
        let query = query.to_lowercase();
        json!({"resources": self.entries.iter()
            .filter(|entry| format!("{} {} {}", entry.name, entry.description, entry.kind.label()).to_lowercase().contains(&query))
            .map(|entry| entry.summary(now)).collect::<Vec<_>>()})
    }
    pub(crate) fn resolve_for_project(
        &self,
        request: &str,
        now: u64,
        project: &str,
    ) -> Result<String, String> {
        if !request.contains(PREFIX) {
            return Ok(request.to_owned());
        }
        let (head, body) = crate::format::split_message(request);
        let body_start = request.len() - body.len();
        let content_type = crate::format::header_value(head, "content-type")
            .unwrap_or("")
            .to_ascii_lowercase();
        let json_body = content_type
            .split(';')
            .next()
            .is_some_and(|mime| mime.ends_with("/json") || mime.ends_with("+json"));
        let form_body = content_type.starts_with("application/x-www-form-urlencoded");
        let first_line_end = request.find('\n').unwrap_or(head.len());
        let mut cursor = 0;
        let mut output = String::new();
        while let Some(relative) = request[cursor..].find(PREFIX) {
            let start = cursor + relative;
            let name_start = start + PREFIX.len();
            let Some(end) = request[name_start..].find("}}").map(|end| name_start + end) else {
                return Err("Unclosed Recon resource reference".into());
            };
            let name = &request[name_start..end];
            validate_name(name)?;
            let missing = |reason: &str| {
                json!({"status":"needs_input", "resource":name, "message":reason}).to_string()
            };
            let resource = self.get_for_project(name, project).ok_or_else(|| missing("Add this resource in Recon Resources; use its exact shared name when a legacy name is ambiguous"))?;
            if resource.status(now) != "available" {
                return Err(missing(
                    "Update the missing or expired value in Recon Resources",
                ));
            }
            if resource.kind == ResourceKind::Guide {
                return Err(missing(
                    "Read guides with get_project_resource; only variables and credentials can be inserted into requests",
                ));
            }
            let value = if start >= body_start && json_body {
                if !inside_json_string(&request[body_start..start]) {
                    return Err(missing(
                        "Place JSON resource references inside quoted string values",
                    ));
                }
                let escaped = serde_json::to_string(&resource.value)
                    .map_err(|_| "Could not encode resource value")?;
                escaped[1..escaped.len() - 1].to_owned()
            } else if (start >= body_start && form_body) || start < first_line_end {
                crate::inspect::url_encode(&resource.value)
            } else {
                if start < body_start && resource.value.contains(['\r', '\n']) {
                    return Err(missing("Header resource values must be a single line"));
                }
                resource.value.clone()
            };
            output.push_str(&request[cursor..start]);
            output.push_str(&value);
            cursor = end + 2;
        }
        output.push_str(&request[cursor..]);
        Ok(crate::inspect::with_content_length(&output))
    }
}

pub fn validate_name(name: &str) -> Result<(), String> {
    if name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("Use letters, numbers, dots, underscores or hyphens for resource names".into());
    }
    Ok(())
}
fn inside_json_string(prefix: &str) -> bool {
    let mut quoted = false;
    let mut escaped = false;
    for byte in prefix.bytes() {
        if escaped {
            escaped = false;
        } else if byte == b'\\' && quoted {
            escaped = true;
        } else if byte == b'"' {
            quoted = !quoted;
        }
    }
    quoted
}
