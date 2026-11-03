use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

const MAX_BYTES: usize = 2 * 1024 * 1024;
const MAX_NOTES: usize = 20_000;
const MAX_PRESETS: usize = 64;
pub(in crate::app) const MAX_NOTE: usize = 512;
pub(in crate::app) const MAX_NAME: usize = 80;
const MAX_QUERY: usize = 16 * 1024;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::app) struct QuickFilter {
    pub hide_static: bool,
    pub json: bool,
    pub parameters: bool,
    pub host: String,
    /// Zero means all status codes; otherwise a status-code class (2–5).
    pub status: u8,
    pub marked: bool,
    pub has_note: bool,
}
impl QuickFilter {}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::app) struct Filter {
    pub source: String,
    pub quick: QuickFilter,
    pub in_scope: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in crate::app) struct Preset {
    pub name: String,
    pub filter: Filter,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::app) struct Annotation {
    pub identity: String,
    pub marked: bool,
    pub note: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::app) struct Review {
    pub version: u8,
    pub views: [Filter; 2],
    pub presets: Vec<Preset>,
    pub annotations: BTreeMap<u64, Annotation>,
}
impl Default for Review {
    fn default() -> Self {
        Self {
            version: 1,
            views: Default::default(),
            presets: Vec::new(),
            annotations: BTreeMap::new(),
        }
    }
}
impl Review {
    fn validate(&self) -> io::Result<()> {
        let filter_ok = |filter: &Filter| {
            filter.source.len() <= MAX_QUERY
                && filter.quick.host.len() <= 1024
                && (filter.quick.status == 0 || (2..=5).contains(&filter.quick.status))
                && crate::query::Query::parse(&filter.source).is_ok()
        };
        let mut names = std::collections::BTreeSet::new();
        if self.version != 1
            || self.presets.len() > MAX_PRESETS
            || self.annotations.len() > MAX_NOTES
            || !self.views.iter().all(filter_ok)
            || !self.presets.iter().all(|preset| {
                !preset.name.trim().is_empty()
                    && preset.name.len() <= MAX_NAME
                    && names.insert(&preset.name)
                    && filter_ok(&preset.filter)
            })
            || !self
                .annotations
                .values()
                .all(|note| note.note.len() <= MAX_NOTE && note.identity.len() == 64)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                crate::i18n::text("Traffic review data is invalid or exceeds its storage limits"),
            ));
        }
        Ok(())
    }
}

#[derive(Default)]
pub(in crate::app) struct Store {
    pub project: Option<String>,
    pub initialized: bool,
    pub data: std::rc::Rc<Review>,
    pub error: Option<String>,
    path: Option<PathBuf>,
    previous: Option<Vec<u8>>,
    blocked: bool,
}
fn read_bounded(path: &Path) -> io::Result<Option<Vec<u8>>> {
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take((MAX_BYTES + 1) as u64).read_to_end(&mut bytes)?;
    if bytes.len() > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            crate::i18n::text("Traffic review file exceeds 2 MiB; the original file was kept"),
        ));
    }
    Ok(Some(bytes))
}
impl Store {
    pub fn load(project: Option<String>, directory: Option<PathBuf>) -> Self {
        let mut store = Self {
            project,
            initialized: true,
            path: directory.map(|dir| dir.join("traffic-review.json")),
            ..Default::default()
        };
        if let Some(path) = &store.path {
            let loaded = (|| {
                let bytes = read_bounded(path)?;
                if let Some(bytes) = bytes {
                    let data: Review = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
                    data.validate()?;
                    store.data = std::rc::Rc::new(data);
                    store.previous = Some(bytes);
                }
                Ok::<_, io::Error>(())
            })();
            if let Err(error) = loaded {
                store.blocked = true;
                store.error = Some(
                    rust_i18n::t!("ui.traffic_review.load_failed", error = error.to_string())
                        .to_string(),
                );
            }
        }
        store
    }
    /// Publish only after validation and atomic write. Failed saves keep the last committed state.
    pub fn commit(&mut self, data: Review) -> bool {
        let result = (|| {
            if self.blocked {
                return Err(io::Error::other(crate::i18n::text(
                    "Traffic review storage is locked after a load error; the original file was kept",
                )));
            }
            data.validate()?;
            let bytes = serde_json::to_vec_pretty(&data).map_err(io::Error::other)?;
            if bytes.len() > MAX_BYTES {
                return Err(io::Error::other(crate::i18n::text(
                    "Traffic review exceeds 2 MiB",
                )));
            }
            if let Some(path) = &self.path {
                if read_bounded(path)? != self.previous {
                    self.blocked = true;
                    return Err(io::Error::other(crate::i18n::text(
                        "Traffic review changed on disk; reload it before saving",
                    )));
                }
                let text = std::str::from_utf8(&bytes).map_err(io::Error::other)?;
                crate::paths::write_atomically(path, text)?;
                self.previous = Some(bytes);
            }
            Ok::<_, io::Error>(())
        })();
        match result {
            Ok(()) => {
                self.data = std::rc::Rc::new(data);
                self.error = None;
                true
            }
            Err(error) => {
                self.error = Some(
                    rust_i18n::t!("ui.traffic_review.save_failed", error = error.to_string())
                        .to_string(),
                );
                false
            }
        }
    }
    pub fn export_to(&self, directory: &Path) -> io::Result<()> {
        if self.blocked {
            return Err(io::Error::other(crate::i18n::text(
                "Traffic review storage must be repaired before copying this project",
            )));
        }
        self.data.validate()?;
        let path = directory.join("traffic-review.json");
        if path.try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                crate::i18n::text("The destination already contains traffic review data"),
            ));
        }
        let text = serde_json::to_string_pretty(self.data.as_ref()).map_err(io::Error::other)?;
        if text.len() > MAX_BYTES {
            return Err(io::Error::other(crate::i18n::text(
                "Traffic review exceeds 2 MiB",
            )));
        }
        crate::paths::write_atomically(&path, &text)
    }
    pub fn writable(&self) -> bool {
        !self.blocked
    }
}
