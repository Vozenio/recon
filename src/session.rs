use serde::{Deserialize, Serialize};
use std::path::PathBuf;
const FILE_NAME: &str = "session.json";
const MAX_BYTES: u64 = 32 * 1024 * 1024;
const VERSION: u32 = 3;
pub const MAX_PERSISTED_RESPONSE: usize = 256 * 1024;
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryPosition {
    pub query: String,
    pub in_scope_only: bool,
    pub selected: Option<u64>,
    pub request_view: String,
    pub response_view: String,
    pub scroll: [f32; 2],
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkPosition {
    pub repeater: RepeaterPosition,
    pub shared_catalog: bool,
    pub projects: ProjectsPosition,
    pub resources: ResourcesPosition,
    pub histories: Vec<HistoryPosition>,
    pub findings_query: String,
    pub findings_filter: String,
    pub findings_severities: Vec<crate::finding::Severity>,
    pub findings_project: Option<String>,
    pub finding: Option<u64>,
    pub findings_tab: String,
    pub evidence: Option<String>,
    pub findings_scroll: [f32; 2],
    pub findings_detail: bool,
    pub context: Option<u64>,
    pub context_scroll: [f32; 2],
    pub context_detail: bool,
    pub context_note_open: bool,
    pub mcp_page: u8,
    pub target_host: Option<String>,
    pub target_endpoint: Option<u64>,
    pub target_sort: Option<(usize, bool)>,
    pub target_host_scroll: [f32; 2],
    pub target_endpoint_scroll: [f32; 2],
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectsPosition {
    pub query: String,
    pub selected: Option<String>,
    pub show_archived: bool,
    pub scroll: [f32; 2],
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ResourcesPosition {
    pub query: String,
    pub selected: Option<u64>,
    pub type_filter: String,
    pub state_filter: String,
    pub detail_open: bool,
    pub scroll: [f32; 2],
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RepeaterPosition {
    pub groups: Vec<RequestGroup>,
    pub profiles: crate::identity::Profiles,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RequestGroup {
    pub id: u64,
    pub name: String,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedExchange {
    pub target: Option<crate::net::Target>,
    pub request: String,
    pub response: String,
    pub request_file: Option<String>,
    pub response_file: Option<String>,
    pub status: Option<u16>,
    pub meta: String,
    pub notes: String,
    pub context: Option<crate::identity::RequestContext>,
    pub context_file: Option<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedTab {
    pub id: usize,
    pub request: String,
    pub response: String,
    pub sent_request: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub request_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sent_request_file: Option<String>,
    pub status: Option<u16>,
    pub meta: String,
    pub notes: String,
    pub view: String,
    pub request_view: String,
    pub follow_redirects: bool,
    pub wrap: bool,
    pub name: String,
    pub colour: String,
    pub response_dropped: bool,
    pub target: crate::net::Target,
    pub group: Option<u64>,
    pub identity: crate::identity::Selection,
    pub history: Vec<SavedExchange>,
    pub cursor: usize,
    pub draft: Option<(usize, String)>,
    pub draft_target: Option<crate::net::Target>,
    pub history_open: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub version: u32,
    pub tabs: Vec<SavedTab>,
    pub active: usize,
    pub page: String,
    pub position: WorkPosition,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            version: VERSION,
            tabs: Vec::new(),
            active: 0,
            page: "dashboard".into(),
            position: WorkPosition::default(),
        }
    }
}
const PAGES: [&str; 12] = [
    "dashboard",
    "repeater",
    "proxy",
    "target",
    "intruder",
    "comparer",
    "decoder",
    "logger",
    "findings",
    "mcp",
    "resources",
    "projects",
];
const VIEWS: [&str; 4] = ["pretty", "raw", "headers", "body"];
const COLOURS: [&str; 8] = [
    "red", "orange", "yellow", "green", "cyan", "blue", "purple", "grey",
];
impl Session {
    pub fn sanitize(&mut self) {
        self.version = VERSION;
        self.page = normalise(&self.page, &PAGES, "dashboard");
        for tab in &mut self.tabs {
            tab.view = normalise(&tab.view, &VIEWS, "pretty");
            tab.request_view = normalise(&tab.request_view, &VIEWS, "pretty");
            tab.colour = normalise(&tab.colour, &COLOURS, "");
            tab.status = tab.status.filter(|code| (100..=599).contains(code));
            tab.cursor = tab.cursor.min(tab.history.len().saturating_sub(1));
            tab.draft = tab.draft.take().filter(|(ix, _)| *ix < tab.history.len());
        }
        self.active = if self.tabs.is_empty() {
            0
        } else {
            self.active.min(self.tabs.len() - 1)
        };
    }
    pub fn to_json(&self) -> String {
        let mut sane = self.clone();
        sane.sanitize();
        serde_json::to_string(&sane).unwrap_or_else(|_| "{}".to_string())
    }
    pub fn from_json(input: &str) -> Option<Self> {
        let value: serde_json::Value = serde_json::from_str(input).ok()?;
        if !value.is_object() {
            return None;
        }
        let version = value.get("version").and_then(serde_json::Value::as_u64);
        if version.is_some_and(|version| version != 2 && version != u64::from(VERSION)) {
            return None;
        }
        let mut session: Self = serde_json::from_value(value).ok()?;
        session.sanitize();
        Some(session)
    }
}
fn normalise(value: &str, allowed: &[&str], fallback: &str) -> String {
    let lowered = value.trim().to_ascii_lowercase();
    if allowed.contains(&lowered.as_str()) {
        lowered
    } else {
        fallback.to_string()
    }
}
pub fn path() -> Option<PathBuf> {
    Some(crate::paths::state_dir()?.join(FILE_NAME))
}
pub fn path_in(dir: &std::path::Path) -> PathBuf {
    dir.join(FILE_NAME)
}
pub fn load_checked() -> std::io::Result<Option<Session>> {
    match path() {
        Some(path) => load_path_checked(&path),
        None => Ok(None),
    }
}
pub fn load_from_checked(dir: &std::path::Path) -> std::io::Result<Option<Session>> {
    load_path_checked(&path_in(dir))
}
fn load_path_checked(path: &std::path::Path) -> std::io::Result<Option<Session>> {
    let Some(text) = crate::paths::read_bounded_checked(path, MAX_BYTES)? else {
        return Ok(None);
    };
    let mut session = Session::from_json(&text).ok_or_else(|| std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("{} is damaged or uses an unsupported session version; the original file has been kept", path.display()),
    ))?;
    let directory = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    for tab in &mut session.tabs {
        if let Some(key) = tab.request_file.take() {
            tab.request = crate::paths::load_message(directory, &key)?;
        }
        if let Some(key) = tab.response_file.take() {
            tab.response = crate::paths::load_message(directory, &key)?;
        }
        if let Some(key) = tab.sent_request_file.take() {
            tab.sent_request = Some(crate::paths::load_message(directory, &key)?);
        }
        for exchange in &mut tab.history {
            if let Some(key) = exchange.request_file.take() {
                exchange.request = crate::paths::load_message(directory, &key)?;
            }
            if let Some(key) = exchange.response_file.take() {
                exchange.response = crate::paths::load_message(directory, &key)?;
            }
            if let Some(key) = exchange.context_file.take()
                && let Some(context) = &mut exchange.context
            {
                context.source = crate::paths::load_message(directory, &key)?;
            }
        }
    }
    Ok(Some(session))
}
pub fn save(session: &Session) -> std::io::Result<()> {
    let path = path().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no state directory; is $HOME set?",
        )
    })?;
    save_to(&path, session)
}
pub fn save_in(dir: &std::path::Path, session: &Session) -> std::io::Result<()> {
    save_to(&path_in(dir), session)
}
fn save_to(path: &std::path::Path, session: &Session) -> std::io::Result<()> {
    let directory = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let _messages = crate::paths::message_write(directory);
    let mut stored = session.clone();
    stored.sanitize();
    for tab in &mut stored.tabs {
        // A loaded session contains full text; its previous disk references must
        // not replace a newer short or empty message when it is saved again.
        tab.request_file = None;
        tab.response_file = None;
        tab.sent_request_file = None;
        for exchange in &mut tab.history {
            exchange.request_file = None;
            exchange.response_file = None;
            exchange.context_file = None;
            if let Some(context) = &mut exchange.context
                && context.source.len() > MAX_PERSISTED_RESPONSE
            {
                exchange.context_file =
                    Some(crate::paths::store_message(directory, &context.source)?);
                context.source.clear();
            }
            if exchange.request.len() > MAX_PERSISTED_RESPONSE {
                exchange.request_file =
                    Some(crate::paths::store_message(directory, &exchange.request)?);
                exchange.request.clear();
            }
            if exchange.response.len() > MAX_PERSISTED_RESPONSE {
                exchange.response_file =
                    Some(crate::paths::store_message(directory, &exchange.response)?);
                exchange.response.clear();
            }
        }
        if tab.request.len() > MAX_PERSISTED_RESPONSE {
            tab.request_file = Some(crate::paths::store_message(directory, &tab.request)?);
            tab.request.clear();
        }
        if tab.response.len() > MAX_PERSISTED_RESPONSE {
            tab.response_file = Some(crate::paths::store_message(directory, &tab.response)?);
            tab.response.clear();
        }
        if let Some(request) = &mut tab.sent_request
            && request.len() > MAX_PERSISTED_RESPONSE
        {
            tab.sent_request_file = Some(crate::paths::store_message(directory, request)?);
            tab.sent_request = None;
        }
    }
    let text = stored.to_json();
    if text.len() as u64 > MAX_BYTES {
        return Err(std::io::Error::other(
            "Workspace index exceeds 32 MiB; close some tabs and retry. Existing saved data has been kept.",
        ));
    }
    if load_path_checked(path).is_err() {
        // Atomic replacement leaves this hard link holding the original bytes.
        let mut preserved = false;
        for number in 1..=1000 {
            let backup = path.with_file_name(format!("{FILE_NAME}.recovery-{number}"));
            match std::fs::hard_link(path, &backup) {
                Ok(()) => {
                    preserved = true;
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        if !preserved {
            return Err(std::io::Error::other(
                "Could not preserve the original session; move old session.json.recovery files before retrying",
            ));
        }
    }
    crate::paths::write_atomically(path, &text)
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Legacy {
    tabs: Vec<SavedTab>,
    active: usize,
    sidebar_open: bool,
    split: f32,
    stacked: bool,
    appearance: String,
    follow_redirects_default: bool,
    wrap_default: bool,
    translucent: bool,
    ui_font_size: f32,
    mono_font: String,
    mono_font_size: f32,
}
pub fn migrate_legacy() -> Option<(crate::settings::Settings, Session)> {
    let legacy = crate::paths::legacy_dir()?.join(FILE_NAME);
    let text = crate::paths::read_bounded(&legacy, MAX_BYTES)?;
    let old: Legacy = serde_json::from_str(&text).ok()?;
    let mut settings = crate::settings::Settings::default();
    settings.appearance.scheme = match old.appearance.as_str() {
        "light" => crate::settings::Appearance::Light,
        "dark" => crate::settings::Appearance::Dark,
        _ => crate::settings::Appearance::System,
    };
    settings.appearance.translucent = old.translucent;
    if old.ui_font_size > 0.0 {
        settings.appearance.text_size = old.ui_font_size;
    }
    settings.editor.font = old.mono_font;
    if old.mono_font_size > 0.0 {
        settings.editor.font_size = old.mono_font_size;
    }
    settings.window.layout = if old.stacked {
        crate::settings::Layout::Rows
    } else {
        crate::settings::Layout::Columns
    };
    settings.window.sidebar = old.sidebar_open;
    settings.new_tab.follow_redirects = old.follow_redirects_default;
    settings.new_tab.wrap = old.wrap_default;
    settings.sanitize();
    let mut session = Session {
        version: VERSION,
        tabs: old.tabs,
        active: old.active,
        ..Session::default()
    };
    session.sanitize();
    if crate::settings::save(&settings).is_err() || save(&session).is_err() {
        return None;
    }
    let _ = std::fs::remove_file(&legacy);
    Some((settings, session))
}
#[cfg(test)]
mod tests {
    #[test]
    fn a_tab_saved_with_the_removed_baseline_fields_still_loads() {
        let tab: super::SavedTab = serde_json::from_str(
            r#"{"history":[{"request":"GET / HTTP/1.1"}],"baseline":0,"compare_open":true,"history_open":true}"#,
        )
        .unwrap();
        assert_eq!(tab.history.len(), 1);
        assert!(tab.history_open);
    }
    #[test]
    fn history_targets_round_trip_and_old_sessions_default_to_unknown() {
        let legacy: super::SavedTab = serde_json::from_str(
            r#"{"history":[{"request":"GET / HTTP/1.1"}],"draft":[0,"unsent"]}"#,
        )
        .unwrap();
        assert!(legacy.history[0].target.is_none());
        assert!(legacy.draft_target.is_none());
        let target = crate::net::Target {
            host: "saved.example.test".into(),
            port: 8443,
            tls: true,
        };
        let mut saved = legacy;
        saved.history[0].target = Some(target.clone());
        saved.draft_target = Some(target);
        let restored: super::SavedTab =
            serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(restored, saved);
    }

    use super::*;
    #[test]
    fn page_restoration_is_backward_compatible_and_ignores_hidden_pages() {
        assert_eq!(
            Session::from_json(r#"{"version":2,"tabs":[]}"#)
                .unwrap()
                .page,
            "dashboard"
        );
        for page in PAGES {
            let session = Session {
                page: page.into(),
                ..Default::default()
            };
            assert_eq!(Session::from_json(&session.to_json()).unwrap().page, page);
        }
        for page in ["removed-page", ""] {
            let session = Session {
                page: page.into(),
                ..Default::default()
            };
            assert_eq!(
                Session::from_json(&session.to_json()).unwrap().page,
                "dashboard"
            );
        }
        let session = Session::from_json(r#"{"page":"  MCP  "}"#).unwrap();
        assert_eq!(session.page, "mcp");
    }
    #[test]
    fn damaged_and_future_sessions_keep_original_bytes_before_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(dir.path());
        assert!(load_from_checked(dir.path()).unwrap().is_none());
        for (number, original) in ["{unfinished", r#"{"version":999,"tabs":[]}"#]
            .into_iter()
            .enumerate()
        {
            std::fs::write(&path, original).unwrap();
            assert!(load_from_checked(dir.path()).is_err());
            save_in(dir.path(), &Session::default()).unwrap();
            assert!(load_from_checked(dir.path()).unwrap().is_some());
            assert_eq!(
                std::fs::read_to_string(
                    dir.path()
                        .join(format!("session.json.recovery-{}", number + 1))
                )
                .unwrap(),
                original
            );
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("session.json.recovery-1")).unwrap(),
            "{unfinished"
        );
    }
    #[test]
    fn an_unreadable_session_is_not_replaced_when_preservation_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = path_in(dir.path());
        std::fs::create_dir(&path).unwrap();
        assert!(load_from_checked(dir.path()).is_err());
        assert!(save_in(dir.path(), &Session::default()).is_err());
        assert!(path.is_dir());
    }
    fn tab(request: &str) -> SavedTab {
        SavedTab {
            request: request.into(),
            view: "pretty".into(),
            request_view: "pretty".into(),
            ..SavedTab::default()
        }
    }
    #[test]
    fn a_round_trip_survives_awkward_text() {
        let session = Session {
            version: VERSION,
            tabs: vec![
                tab("GET /a?q=\"x\"&p=1 HTTP/2\r\nHost: ex\t.com\r\n\\literal\\\n中文 🚀 café\n"),
                SavedTab {
                    id: 7,
                    target: crate::net::Target {
                        host: "staging.internal".into(),
                        port: 8443,
                        tls: true,
                    },
                    request: "POST /b".into(),
                    response: "HTTP/2 500 Oops\n\nbody".into(),
                    status: Some(500),
                    meta: "4 B · 1 ms".into(),
                    notes: "Decoded from br".into(),
                    view: "raw".into(),
                    request_view: "headers".into(),
                    follow_redirects: true,
                    wrap: true,
                    name: "login flow".into(),
                    colour: "orange".into(),
                    response_dropped: false,
                    ..SavedTab::default()
                },
            ],
            active: 1,
            page: "repeater".into(),
            ..Session::default()
        };
        assert_eq!(Session::from_json(&session.to_json()).unwrap(), session);
    }
    #[test]
    fn missing_fields_take_their_defaults() {
        let session = Session::from_json(r#"{"version":2,"tabs":[{}]}"#).unwrap();
        let tab = &session.tabs[0];
        assert_eq!(tab.request, "");
        assert_eq!(tab.view, "pretty");
        assert_eq!(tab.request_view, "pretty");
        assert_eq!(tab.colour, "");
        assert_eq!(tab.status, None);
        assert!(!tab.wrap && !tab.follow_redirects && !tab.response_dropped);
        assert_eq!(session.active, 0);
    }
    #[test]
    fn unknown_keys_are_ignored_so_a_newer_file_still_opens() {
        let session = Session::from_json(
            r#"{"version":2,"active":0,"tabs":[{"request":"GET /","future":42}],"extra":true}"#,
        )
        .unwrap();
        assert_eq!(session.tabs[0].request, "GET /");
    }
    #[test]
    fn another_version_is_refused_rather_than_half_read() {
        assert!(Session::from_json(r#"{"version":99,"tabs":[]}"#).is_none());
        assert!(Session::from_json(r#"{"version":1,"tabs":[]}"#).is_none());
        assert!(Session::from_json(r#"{"tabs":[]}"#).is_some());
    }
    #[test]
    fn malformed_input_yields_nothing() {
        for broken in [
            "",
            "{",
            "[]",
            "null",
            r#"{"version":2,"tabs":"not an array"}"#,
            r#"{"version":2,"tabs":[{"status":"200"}]}"#,
        ] {
            assert!(Session::from_json(broken).is_none(), "{broken:?}");
        }
    }
    #[test]
    fn values_out_of_range_are_brought_back_in() {
        let session = Session::from_json(
            r#"{"version":2,"active":97,"tabs":[
                 {"view":"HEADERS","colour":"Chartreuse","status":42},
                 {"view":"nonsense","colour":"CYAN","status":204}
               ]}"#,
        )
        .unwrap();
        assert_eq!(session.active, 1, "active is clamped into the tab list");
        assert_eq!(session.tabs[0].view, "headers", "case is normalised");
        assert_eq!(session.tabs[0].colour, "", "an unknown colour is no colour");
        assert_eq!(session.tabs[0].status, None, "42 is not a status code");
        assert_eq!(session.tabs[1].view, "pretty");
        assert_eq!(session.tabs[1].colour, "cyan");
        assert_eq!(session.tabs[1].status, Some(204));
    }
    #[test]
    fn large_messages_survive_in_a_small_index_with_the_sent_request() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session {
            tabs: vec![SavedTab {
                request: format!(
                    "POST /draft HTTP/1.1\r\n\r\n{}",
                    "中".repeat(MAX_PERSISTED_RESPONSE)
                ),
                sent_request: Some(format!(
                    "POST /sent HTTP/1.1\r\n\r\n{}",
                    "a".repeat(MAX_PERSISTED_RESPONSE + 1)
                )),
                response: format!(
                    "HTTP/1.1 200 OK\r\n\r\n{}",
                    "b".repeat(MAX_PERSISTED_RESPONSE + 1)
                ),
                status: Some(200),
                ..SavedTab::default()
            }],
            ..Session::default()
        };
        save_in(dir.path(), &session).unwrap();
        assert!(std::fs::metadata(path_in(dir.path())).unwrap().len() < 4096);
        let restored = load_from_checked(dir.path()).unwrap().unwrap();
        assert_eq!(restored.tabs[0].request, session.tabs[0].request);
        assert_eq!(restored.tabs[0].sent_request, session.tabs[0].sent_request);
        assert_eq!(restored.tabs[0].response, session.tabs[0].response);
        assert!(!restored.tabs[0].response_dropped);
        assert_eq!(
            std::fs::read_dir(dir.path().join("messages"))
                .unwrap()
                .count(),
            3
        );
        save_in(dir.path(), &session).unwrap();
        assert_eq!(
            std::fs::read_dir(dir.path().join("messages"))
                .unwrap()
                .count(),
            3
        );
    }
    #[test]
    fn shorter_or_cleared_messages_replace_previous_external_references() {
        let dir = tempfile::tempdir().unwrap();
        let large = "x".repeat(MAX_PERSISTED_RESPONSE + 1);
        let session = Session {
            tabs: vec![SavedTab {
                request: large.clone(),
                response: large.clone(),
                sent_request: Some(large),
                ..Default::default()
            }],
            ..Default::default()
        };
        save_in(dir.path(), &session).unwrap();
        let mut restored = load_from_checked(dir.path()).unwrap().unwrap();
        restored.tabs[0].request = "GET /edited HTTP/1.1\r\n\r\n".into();
        restored.tabs[0].response.clear();
        restored.tabs[0].sent_request = None;
        save_in(dir.path(), &restored).unwrap();
        let latest = load_from_checked(dir.path()).unwrap().unwrap();
        assert_eq!(latest.tabs[0].request, restored.tabs[0].request);
        assert!(latest.tabs[0].response.is_empty());
        assert!(latest.tabs[0].sent_request.is_none());
    }
    #[test]
    fn repeater_history_baseline_drafts_and_identity_round_trip_without_cross_project_profiles() {
        let a = tempfile::tempdir().unwrap();
        let b = tempfile::tempdir().unwrap();
        let mut session = Session::default();
        let profile = session
            .position
            .repeater
            .profiles
            .create("Admin", "https://a.test")
            .unwrap();
        session
            .position
            .repeater
            .profiles
            .get_mut(profile)
            .unwrap()
            .set_credentials("sid=one", "Bearer admin", Some(4000000000))
            .unwrap();
        session.position.repeater.groups.push(RequestGroup {
            id: 7,
            name: "Authorization".into(),
        });
        let source = "s".repeat(MAX_PERSISTED_RESPONSE + 1);
        let response = "r".repeat(MAX_PERSISTED_RESPONSE + 1);
        session.page = "intruder".into();
        session.tabs.push(SavedTab {
            request: "GET /draft HTTP/1.1\nHost: a.test\n\n".into(),
            group: Some(7),
            identity: crate::identity::Selection::Profile(profile),
            history: vec![SavedExchange {
                request: "GET /sent HTTP/1.1\nHost: a.test\nAuthorization: Bearer admin\n\n".into(),
                response: response.clone(),
                context: Some(crate::identity::RequestContext {
                    source: source.clone(),
                    selection: crate::identity::Selection::Profile(profile),
                }),
                ..Default::default()
            }],
            draft: Some((0, "unsent edit".into())),
            history_open: true,
            ..Default::default()
        });
        session.sanitize();
        save_in(a.path(), &session).unwrap();
        let index = std::fs::read_to_string(path_in(a.path())).unwrap();
        assert!(!index.contains(&response));
        assert!(!index.contains(&source));
        assert!(index.contains("context_file"));
        let restored = load_from_checked(a.path()).unwrap().unwrap();
        assert_eq!(restored, session);
        save_in(b.path(), &Session::default()).unwrap();
        assert!(
            load_from_checked(b.path())
                .unwrap()
                .unwrap()
                .position
                .repeater
                .profiles
                .entries()
                .is_empty()
        );
        assert_eq!(
            restored.tabs[0].request,
            "GET /draft HTTP/1.1\nHost: a.test\n\n"
        );
        assert!(restored.tabs[0].history[0].request.contains("Bearer admin"));
        assert_eq!(
            restored.tabs[0].history[0].context.as_ref().unwrap().source,
            source
        );
    }

    #[test]
    fn old_session_defaults_to_manual_identity_and_preserves_intruder_navigation() {
        let old = Session::from_json(r#"{"version":2,"page":"intruder","tabs":[{"request":"GET / HTTP/1.1\nHost: a.test\n\n"}]}"#).unwrap();
        assert_eq!(old.page, "intruder");
        assert_eq!(old.tabs[0].identity, crate::identity::Selection::Manual);
        assert!(old.tabs[0].history.is_empty());
        assert!(old.position.repeater.profiles.entries().is_empty());
    }

    #[test]
    fn an_unreadable_new_index_is_rejected_before_replacing_the_saved_session() {
        let dir = tempfile::tempdir().unwrap();
        save_in(dir.path(), &Session::default()).unwrap();
        let original = std::fs::read(path_in(dir.path())).unwrap();
        let oversized = Session {
            tabs: vec![SavedTab {
                notes: "x".repeat(MAX_BYTES as usize),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(save_in(dir.path(), &oversized).is_err());
        assert_eq!(std::fs::read(path_in(dir.path())).unwrap(), original);
        assert!(load_from_checked(dir.path()).unwrap().is_some());
    }
    #[test]
    fn damaged_external_messages_are_reported_without_replacing_the_index() {
        let dir = tempfile::tempdir().unwrap();
        let session = Session {
            tabs: vec![SavedTab {
                response: "x".repeat(MAX_PERSISTED_RESPONSE + 1),
                ..Default::default()
            }],
            ..Default::default()
        };
        save_in(dir.path(), &session).unwrap();
        let original = std::fs::read(path_in(dir.path())).unwrap();
        let message = std::fs::read_dir(dir.path().join("messages"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        std::fs::write(message, "damaged").unwrap();
        assert!(load_from_checked(dir.path()).is_err());
        assert_eq!(std::fs::read(path_in(dir.path())).unwrap(), original);
    }
    #[test]
    fn saving_and_loading_goes_through_a_real_file() {
        let _guard = crate::paths::tests::env_lock();
        let home = std::env::temp_dir().join(format!("recon-session-{}", std::process::id()));
        let previous = std::env::var_os("XDG_STATE_HOME");
        unsafe { std::env::set_var("XDG_STATE_HOME", &home) };
        let session = Session {
            version: VERSION,
            tabs: vec![tab("GET / HTTP/2\nHost: \"x\"\t\\ 中文 🚀\n")],
            active: 0,
            ..Session::default()
        };
        save(&session).expect("write");
        let written = path().expect("a path");
        assert!(
            written.ends_with(
                std::path::Path::new(crate::paths::CONFIG_NAMESPACE).join("session.json")
            ),
            "{written:?}"
        );
        assert_eq!(load_checked().unwrap().unwrap(), session);
        std::fs::write(&written, "{{{").unwrap();
        assert!(
            load_checked().is_err(),
            "a broken file is reported, not half-restored"
        );
        match previous {
            Some(value) => unsafe { std::env::set_var("XDG_STATE_HOME", value) },
            None => unsafe { std::env::remove_var("XDG_STATE_HOME") },
        }
        let _ = std::fs::remove_dir_all(&home);
    }
    #[test]
    fn a_pre_xdg_file_is_split_in_two_and_then_removed() {
        let _guard = crate::paths::tests::env_lock();
        let home = std::env::temp_dir().join(format!("recon-migrate-{}", std::process::id()));
        let saved = (
            std::env::var_os("HOME"),
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("XDG_STATE_HOME"),
        );
        unsafe {
            std::env::set_var("HOME", &home);
            std::env::remove_var("XDG_CONFIG_HOME");
            std::env::remove_var("XDG_STATE_HOME");
        }
        let legacy = crate::paths::legacy_dir().unwrap().join(FILE_NAME);
        std::fs::create_dir_all(legacy.parent().unwrap()).unwrap();
        std::fs::write(
            &legacy,
            r#"{"version":1,"active":1,"sidebar_open":false,"inspector_open":true,
                "split":0.7,"stacked":true,"appearance":"dark",
                "follow_redirects_default":true,"wrap_default":true,"translucent":true,
                "ui_font_size":14.0,"mono_font":"Menlo","mono_font_size":16.0,
                "tabs":[{"request":"GET /a HTTP/2\n","colour":"green","name":"first"},
                        {"request":"GET /b HTTP/2\n","view":"raw"}]}"#,
        )
        .unwrap();
        let (settings, session) = migrate_legacy().expect("migration runs");
        assert_eq!(
            settings.appearance.scheme,
            crate::settings::Appearance::Dark
        );
        assert!(settings.appearance.translucent);
        assert_eq!(settings.appearance.text_size, 14.0);
        assert_eq!(settings.editor.font, "Menlo");
        assert_eq!(settings.editor.font_size, 16.0);
        assert_eq!(settings.window.layout, crate::settings::Layout::Rows);
        assert_eq!(
            settings.window.request_size, None,
            "the old fraction has no pixel equivalent, so it is not carried over"
        );
        assert!(!settings.window.sidebar);
        assert!(settings.new_tab.follow_redirects && settings.new_tab.wrap);
        assert_eq!(session.tabs.len(), 2);
        assert_eq!(session.active, 1);
        assert_eq!(session.tabs[0].colour, "green");
        assert_eq!(session.tabs[0].name, "first");
        assert_eq!(session.tabs[1].view, "raw");
        assert!(crate::settings::path().unwrap().exists());
        assert!(path().unwrap().exists());
        assert!(!legacy.exists());
        assert!(migrate_legacy().is_none());
        assert_eq!(crate::settings::load(), settings);
        assert_eq!(load_checked().unwrap().unwrap(), session);
        unsafe {
            match saved.0 {
                Some(value) => std::env::set_var("HOME", value),
                None => std::env::remove_var("HOME"),
            }
            if let Some(value) = saved.1 {
                std::env::set_var("XDG_CONFIG_HOME", value);
            }
            if let Some(value) = saved.2 {
                std::env::set_var("XDG_STATE_HOME", value);
            }
        }
        let _ = std::fs::remove_dir_all(&home);
    }
}
