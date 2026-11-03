//! Shared catalogs import legacy project files without changing or deleting their sources.
use crate::{
    finding::{FindingProject, Findings},
    project::{self, ActiveProject},
    resource::{ResourceBinding, Resources},
};
use std::path::{Path, PathBuf};

pub(crate) fn directory() -> Option<PathBuf> {
    crate::paths::state_dir().map(|dir| dir.join("shared"))
}

pub(crate) struct Source {
    pub id: String,
    pub name: String,
    pub dir: PathBuf,
}

pub(crate) fn sources(current: &ActiveProject) -> Result<Vec<Source>, String> {
    let mut index = project::load_index_checked().map_err(|error| error.to_string())?;
    if let ActiveProject::Disk(meta) = current {
        index.upsert(meta.clone());
    }
    let mut sources: Vec<_> = index
        .projects
        .into_iter()
        .filter_map(|meta| {
            Some(Source {
                dir: meta.dir()?,
                id: meta.id,
                name: meta.name,
            })
        })
        .collect();
    sources.sort_by(|a, b| a.id.cmp(&b.id));
    if let Some(dir) = crate::paths::state_dir() {
        sources.push(Source {
            id: "temporary".into(),
            name: "Temporary".into(),
            dir,
        });
    }
    Ok(sources)
}

pub(crate) fn load_resources(dir: &Path, sources: &[Source]) -> Result<Resources, String> {
    let mut store = Resources::load(dir)?;
    let pending: Vec<_> = sources
        .iter()
        .filter(|source| !store.imported_projects.contains(&source.id))
        .map(|source| {
            Resources::load(&source.dir)
                .map(|legacy| (source, legacy))
                .map_err(|error| format!("{}: {error}", source.name))
        })
        .collect::<Result<_, _>>()?;
    // Resolve all names before importing guides so their embedded references keep their meaning.
    for guides in [false, true] {
        for (source, legacy) in &pending {
            for mut entry in legacy
                .entries
                .iter()
                .filter(|entry| (entry.kind == crate::resource::ResourceKind::Guide) == guides)
                .cloned()
            {
                let local_id = entry.id;
                let name = entry.name.clone();
                let candidates: Vec<_> = store
                    .legacy_bindings
                    .iter()
                    .filter(|binding| binding.name == name)
                    .map(|binding| binding.id)
                    .collect();
                let same = store
                    .entries
                    .iter()
                    .find(|other| {
                        entry.kind != crate::resource::ResourceKind::Guide
                            && (other.name == name || candidates.contains(&other.id))
                            && other.kind == entry.kind
                            && other.value == entry.value
                            && other.description == entry.description
                            && other.expires_at == entry.expires_at
                            && other.valid_for_minutes == entry.valid_for_minutes
                    })
                    .map(|other| other.id);
                let id = if let Some(id) = same {
                    id
                } else {
                    if let Some(existing) = store.get(&name).cloned()
                        && let Some(binding) = store
                            .legacy_bindings
                            .iter()
                            .find(|binding| binding.id == existing.id)
                    {
                        let qualified = qualified_name(&store, &name, &binding.project);
                        store
                            .entries
                            .iter_mut()
                            .find(|other| other.id == existing.id)
                            .unwrap()
                            .name = qualified;
                    }
                    if store.get(&name).is_some() || !candidates.is_empty() {
                        entry.name = qualified_name(&store, &name, &source.id);
                    }
                    entry.id = 0;
                    store.upsert(entry)?
                };
                store.legacy_bindings.push(ResourceBinding {
                    project: source.id.clone(),
                    name,
                    id,
                    local_id: Some(local_id),
                });
            }
        }
    }
    let changed = !pending.is_empty();
    if changed {
        for (source, _) in pending {
            store.imported_projects.push(source.id.clone());
        }
        let guide_updates: Vec<_> = store
            .entries
            .iter()
            .filter(|entry| entry.kind == crate::resource::ResourceKind::Guide)
            .filter_map(|entry| {
                let owner = store
                    .legacy_bindings
                    .iter()
                    .find(|binding| binding.id == entry.id)?;
                let value = rewrite_guide_references(&store, &owner.project, &entry.value);
                Some((entry.id, value))
            })
            .collect();
        for (id, value) in guide_updates {
            store
                .entries
                .iter_mut()
                .find(|entry| entry.id == id)
                .unwrap()
                .value = value;
        }
    }
    // Data and migration markers publish together. A failure never publishes a partial import.
    if changed {
        store.save(dir)?;
    }
    Ok(store)
}

fn rewrite_guide_references(store: &Resources, project: &str, text: &str) -> String {
    let mut output = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{recon:") {
        let Some(end) = rest[start..].find("}}") else {
            break;
        };
        let name = &rest[start + 8..start + end];
        output.push_str(&rest[..start]);
        let entry = store
            .legacy_bindings
            .iter()
            .find(|binding| binding.project == project && binding.name == name)
            .and_then(|binding| store.entries.iter().find(|entry| entry.id == binding.id));
        if let Some(entry) = entry {
            output.push_str(&entry.reference());
        } else {
            output.push_str(&rest[start..start + end + 2]);
        }
        rest = &rest[start + end + 2..];
    }
    output.push_str(rest);
    output
}

fn qualified_name(store: &Resources, name: &str, project: &str) -> String {
    let hash = crate::content_hash::sha256_hex(&[project.as_bytes()]);
    let label = if crate::resource::validate_name(project).is_ok() && project.len() <= 48 {
        project
    } else {
        &hash[..8]
    };
    for n in 0u64.. {
        let suffix = if n == 0 {
            format!(".{label}")
        } else {
            format!(".{label}.{n}")
        };
        let prefix = &name[..name.len().min(128 - suffix.len())];
        let candidate = format!("{prefix}{suffix}");
        if store.get(&candidate).is_none() {
            return candidate;
        }
    }
    unreachable!()
}

pub(crate) fn load_findings(dir: &Path, sources: &[Source]) -> Result<Findings, String> {
    let mut store = Findings::load(dir)?;
    let mut changed = false;
    for source in sources {
        if store.imported_projects.contains(&source.id) {
            continue;
        }
        let legacy = Findings::read_legacy(&source.dir)
            .map_err(|error| format!("{}: {error}", source.name))?;
        store.next_id = store.next_id.max(legacy.next_id);
        for mut finding in legacy.findings {
            let local_id = finding.id;
            finding.id = store.next_id.max(1);
            store.next_id = finding
                .id
                .checked_add(1)
                .ok_or("Finding IDs are exhausted")?;
            finding.project = Some(FindingProject {
                id: source.id.clone(),
                name: source.name.clone(),
                local_id: Some(local_id),
            });
            store.findings.push(finding);
        }
        for redaction in legacy.redactions {
            if !store.redactions.contains(&redaction) {
                store.redactions.push(redaction);
            }
        }
        store.imported_projects.push(source.id.clone());
        changed = true;
    }
    if changed {
        store.save(dir).map_err(|error| error.to_string())?;
    }
    Ok(store)
}
