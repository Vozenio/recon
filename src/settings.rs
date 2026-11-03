use serde::{Deserialize, Serialize, Serializer};
use std::path::PathBuf;
fn rounded<S: Serializer>(value: &f32, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_f64((f64::from(*value) * 1000.0).round() / 1000.0)
}
fn rounded_option<S: Serializer>(value: &Option<f32>, serializer: S) -> Result<S::Ok, S::Error> {
    match value {
        Some(value) => rounded(value, serializer),
        None => serializer.serialize_none(),
    }
}
const FILE_NAME: &str = "config.toml";
const MAX_BYTES: u64 = 1024 * 1024;
const HEADER: &str = "\
# Recon settings. Edit freely — unknown keys are ignored and missing ones fall back
# to the defaults, so deleting this file restores everything.
";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}
impl Appearance {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::System, "System"),
        (Self::Light, "Light"),
        (Self::Dark, "Dark"),
    ];
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    #[default]
    Columns,
    Rows,
    Tabs,
}
impl Layout {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Columns, "Side by side"),
        (Self::Rows, "Stacked"),
        (Self::Tabs, "Tabs"),
    ];
    pub fn next(self) -> Self {
        match self {
            Self::Columns => Self::Rows,
            Self::Rows => Self::Tabs,
            Self::Tabs => Self::Columns,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct AppearanceSettings {
    pub scheme: Appearance,
    pub language: crate::i18n::Language,
    pub translucent: bool,
    #[serde(serialize_with = "rounded")]
    pub text_size: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Editor {
    pub font: String,
    #[serde(serialize_with = "rounded")]
    pub font_size: f32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
#[derive(Default)]
pub struct NewTab {
    pub follow_redirects: bool,
    pub wrap: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Window {
    pub layout: Layout,
    /// The Repeater request pane's width in the side-by-side layout; unset means "half the
    /// room", which follows the window until the divider is dragged.
    #[serde(
        serialize_with = "rounded_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub request_size: Option<f32>,
    /// The Repeater request pane's height when stacked; unset means "half the room".
    #[serde(
        serialize_with = "rounded_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub request_height: Option<f32>,
    /// The Logger and Proxy panes remember their own split; unset means "half the room".
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_request_size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_request_height: Option<f32>,
    /// How tall the request and response area under the Logger and Proxy tables is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history_detail_height: Option<f32>,
    /// Preferred Findings list width; temporarily clamped to fit the current window.
    #[serde(
        serialize_with = "rounded_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub findings_list_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub projects_list_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources_list_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context_list_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools_list_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comparer_list_height: Option<f32>,
    /// Preferred MCP Activity table height while call details are expanded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mcp_activity_list_height: Option<f32>,
    /// Target's host list width and endpoint table height.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_host_width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_endpoint_height: Option<f32>,
    /// WebSockets frame viewer height under the connection list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub socket_detail_height: Option<f32>,
    /// Decoder input pane width; unset means half the room.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decoder_input_width: Option<f32>,
    /// Findings list height when the list sits above its detail in a narrow window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub findings_list_height: Option<f32>,
    /// Set once the saved split sizes count half of the gap between the cards. Files from
    /// before that counted the whole gap on the second card and are shifted when loaded.
    #[serde(default)]
    pub gap_shared: bool,
    pub sidebar: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<f32>,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Sending {
    pub verify_tls: bool,
    pub upstream_proxy: String,
    pub timeout_secs: u32,
    pub update_content_length: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Intruder {
    pub concurrency: u32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Mcp {
    pub enabled: bool,
    pub capture_hosts: Vec<String>,
    pub capture_classes: Vec<u8>,
    pub capture_query: String,
    pub port: u16,
    pub token: String,
    pub guardrails: crate::guard::Guardrails,
    pub tools: Vec<crate::local_tool::LocalTool>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InterceptDefault {
    AlwaysOff,
    AlwaysOn,
    #[default]
    RestoreLast,
}
impl InterceptDefault {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::AlwaysOff, "Off"),
        (Self::AlwaysOn, "On"),
        (Self::RestoreLast, "As last left"),
    ];
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Intercept {
    pub enabled: bool,
    pub requests: bool,
    pub responses: bool,
    pub hosts: Vec<String>,
    pub in_scope_only: bool,
    pub default_state: InterceptDefault,
}
impl Default for Intercept {
    fn default() -> Self {
        Self {
            enabled: false,
            requests: true,
            responses: false,
            hosts: Vec::new(),
            in_scope_only: false,
            default_state: InterceptDefault::default(),
        }
    }
}
impl Intercept {
    pub fn rules(&self, scope: &Scope) -> crate::proxy::server::Rules {
        crate::proxy::server::Rules {
            enabled: self.enabled,
            requests: self.requests,
            responses: self.responses,
            hosts: self.hosts.clone(),
            in_scope_only: self.in_scope_only,
            scope_hosts: scope.hosts.clone(),
        }
    }
    pub fn apply_default_state(&mut self) {
        match self.default_state {
            InterceptDefault::AlwaysOff => self.enabled = false,
            InterceptDefault::AlwaysOn => self.enabled = true,
            InterceptDefault::RestoreLast => {}
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RulePart {
    #[default]
    RequestHeader,
    RequestBody,
    ResponseHeader,
    ResponseBody,
}
impl RulePart {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::RequestHeader, "Req header"),
        (Self::RequestBody, "Req body"),
        (Self::ResponseHeader, "Resp header"),
        (Self::ResponseBody, "Resp body"),
    ];
    pub fn label(self) -> &'static str {
        Self::ALL
            .into_iter()
            .find(|(candidate, _)| *candidate == self)
            .map(|(_, label)| label)
            .unwrap_or("Req header")
    }
    pub fn next(self) -> Self {
        match self {
            Self::RequestHeader => Self::RequestBody,
            Self::RequestBody => Self::ResponseHeader,
            Self::ResponseHeader => Self::ResponseBody,
            Self::ResponseBody => Self::RequestHeader,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Rule {
    pub enabled: bool,
    pub part: RulePart,
    #[serde(rename = "match")]
    pub find: String,
    pub replace: String,
    pub regex: bool,
    pub hosts: Vec<String>,
}
impl Default for Rule {
    fn default() -> Self {
        Self {
            enabled: true,
            part: RulePart::default(),
            find: String::new(),
            replace: String::new(),
            regex: false,
            hosts: Vec::new(),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Proxy {
    pub enabled: bool,
    pub port: u16,
    pub allow_lan: bool,
    pub passthrough: Vec<String>,
    pub rules: Vec<Rule>,
    pub intercept: Intercept,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Scope {
    pub hosts: Vec<String>,
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ProjectFile {
    pub tools: Vec<crate::local_tool::ProjectTool>,
    pub disabled_tools: Vec<String>,
    pub scope: Scope,
    pub rules: Vec<Rule>,
    pub intercept: Intercept,
}
const PROJECT_FILE: &str = "project.toml";
const PROJECT_HEADER: &str = "\
# Recon project data — scope, match & replace, and intercept for this project.
# Global app preferences live in the shared config, not here.
";
impl ProjectFile {
    pub fn sanitize(&mut self) {
        self.scope.hosts = clean_hosts(&self.scope.hosts);
        self.intercept.hosts = clean_hosts(&self.intercept.hosts);
        for rule in &mut self.rules {
            rule.hosts = clean_hosts(&rule.hosts);
        }
        self.rules.retain(|rule| !rule.find.is_empty());
    }
    pub fn to_toml(&self) -> String {
        let mut sane = self.clone();
        sane.sanitize();
        let rendered = toml::to_string_pretty(&sane).unwrap_or_default();
        format!("{PROJECT_HEADER}\n{rendered}")
    }
    pub fn from_toml(input: &str) -> Self {
        let mut file: Self = toml::from_str(input).unwrap_or_default();
        file.sanitize();
        file.intercept.apply_default_state();
        file
    }
    pub fn path(dir: &std::path::Path) -> PathBuf {
        dir.join(PROJECT_FILE)
    }
    pub fn load(dir: &std::path::Path) -> Self {
        let path = Self::path(dir);
        match crate::paths::read_bounded(&path, MAX_BYTES) {
            Some(text) => {
                keep_unreadable_copy::<Self>(&path, &text);
                Self::from_toml(&text)
            }
            None => Self::default(),
        }
    }
    pub fn load_checked(dir: &std::path::Path) -> std::io::Result<Self> {
        let Some(text) = crate::paths::read_bounded_checked(&Self::path(dir), MAX_BYTES)? else {
            return Ok(Self::default());
        };
        let mut file: Self = toml::from_str(&text).map_err(|error| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Could not read project configuration: {error}"),
            )
        })?;
        file.sanitize();
        file.intercept.apply_default_state();
        Ok(file)
    }
    pub fn save(&self, dir: &std::path::Path) -> std::io::Result<()> {
        crate::paths::write_atomically(&Self::path(dir), &self.to_toml())
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Columns {
    /// Column keys in display order for the Logger table; empty means default.
    pub logger: Vec<String>,
    /// Column keys in display order for the Proxy history table.
    pub proxy: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
#[derive(Default)]
pub struct Settings {
    pub appearance: AppearanceSettings,
    pub editor: Editor,
    pub window: Window,
    #[serde(rename = "new-tab")]
    pub new_tab: NewTab,
    pub sending: Sending,
    pub intruder: Intruder,
    pub mcp: Mcp,
    pub proxy: Proxy,
    pub scope: Scope,
    pub columns: Columns,
    #[serde(skip)]
    pub project_tools: Vec<crate::local_tool::ProjectTool>,
    #[serde(skip)]
    pub disabled_tools: Vec<String>,
}
impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            scheme: Appearance::System,
            language: crate::i18n::Language::default(),
            translucent: false,
            text_size: 13.0,
        }
    }
}
impl Default for Editor {
    fn default() -> Self {
        Self {
            font: String::new(),
            font_size: 12.0,
        }
    }
}
impl Default for Sending {
    fn default() -> Self {
        Self {
            verify_tls: true,
            upstream_proxy: String::new(),
            timeout_secs: DEFAULT_TIMEOUT_SECS,
            update_content_length: true,
        }
    }
}
impl Default for Intruder {
    fn default() -> Self {
        Self {
            concurrency: DEFAULT_CONCURRENCY,
        }
    }
}
impl Default for Mcp {
    fn default() -> Self {
        Self {
            enabled: false,
            capture_hosts: Vec::new(),
            capture_classes: Vec::new(),
            capture_query: String::new(),
            port: crate::mcp::DEFAULT_PORT,
            token: String::new(),
            guardrails: crate::guard::Guardrails::default(),
            tools: Vec::new(),
        }
    }
}
impl Default for Proxy {
    fn default() -> Self {
        Self {
            enabled: false,
            port: crate::proxy::DEFAULT_PORT,
            allow_lan: false,
            passthrough: Vec::new(),
            rules: Vec::new(),
            intercept: Intercept::default(),
        }
    }
}
impl Default for Window {
    fn default() -> Self {
        Self {
            layout: Layout::Columns,
            request_size: None,
            request_height: None,
            history_request_size: None,
            history_request_height: None,
            history_detail_height: None,
            findings_list_width: None,
            projects_list_width: None,
            resources_list_width: None,
            context_list_width: None,
            tools_list_width: None,
            comparer_list_height: None,
            mcp_activity_list_height: None,
            target_host_width: None,
            target_endpoint_height: None,
            socket_detail_height: None,
            decoder_input_width: None,
            findings_list_height: None,
            gap_shared: true,
            sidebar: true,
            sidebar_width: None,
        }
    }
}
const MIN_SIZE: f32 = 9.0;
const MAX_SIZE: f32 = 24.0;
pub const MESSAGE_SIZES: std::ops::RangeInclusive<f32> = MIN_SIZE..=MAX_SIZE;
pub const TEXT_SIZES: std::ops::RangeInclusive<f32> = 11.0..=16.0;
/// The navigation sidebar always shows its labels, so it never narrows below this width.
pub const SIDEBAR_MIN_WIDTH: f32 = 160.0;
pub const TIMEOUT_SECS: std::ops::RangeInclusive<u32> = 1..=600;
pub const DEFAULT_TIMEOUT_SECS: u32 = 60;
pub const CONCURRENCY: std::ops::RangeInclusive<u32> = 1..=64;
pub const DEFAULT_CONCURRENCY: u32 = 4;
/// Older versions wrote their default split to disk; those values mean "never dragged".
const LEGACY_REQUEST_SIZE: f32 = 620.0;
const LEGACY_REQUEST_HEIGHT: f32 = 280.0;
const MIN_PANE: f32 = 180.0;
const MIN_PANE_HEIGHT: f32 = 120.0;
const MAX_PANE: f32 = 4000.0;
impl Settings {
    pub fn sanitize(&mut self) {
        let clamp = |value: f32, range: std::ops::RangeInclusive<f32>, fallback: f32| {
            if value.is_finite() {
                value.clamp(*range.start(), *range.end())
            } else {
                fallback
            }
        };
        self.appearance.text_size = clamp(self.appearance.text_size, TEXT_SIZES, 13.0);
        self.editor.font_size = clamp(self.editor.font_size, MESSAGE_SIZES, 12.0);
        self.window.sidebar_width = self
            .window
            .sidebar_width
            .filter(|width| width.is_finite())
            // A width saved by the removed icon rail falls back to the default.
            .filter(|width| *width >= SIDEBAR_MIN_WIDTH)
            .map(|width| width.min(360.0));
        let window = &mut self.window;
        // Legacy defaults mean the divider was never dragged; remove them before clamping.
        window.request_size = window
            .request_size
            .filter(|size| *size != LEGACY_REQUEST_SIZE);
        window.request_height = window
            .request_height
            .filter(|size| *size != LEGACY_REQUEST_HEIGHT);
        for (size, minimum) in [
            (&mut window.request_size, MIN_PANE),
            (&mut window.request_height, MIN_PANE_HEIGHT),
            (&mut window.history_request_size, MIN_PANE),
            (&mut window.history_request_height, MIN_PANE_HEIGHT),
            (&mut window.history_detail_height, MIN_PANE_HEIGHT),
            (&mut window.comparer_list_height, 96.0),
            (&mut window.mcp_activity_list_height, 96.0),
            (&mut window.target_host_width, 96.0),
            (&mut window.target_endpoint_height, 96.0),
            (&mut window.socket_detail_height, 96.0),
            (&mut window.decoder_input_width, 96.0),
            (&mut window.findings_list_height, 96.0),
            (&mut window.findings_list_width, MIN_PANE),
            (&mut window.projects_list_width, MIN_PANE),
            (&mut window.resources_list_width, MIN_PANE),
            (&mut window.context_list_width, MIN_PANE),
            (&mut window.tools_list_width, MIN_PANE),
        ] {
            *size = size
                .filter(|size| size.is_finite())
                .map(|size| size.clamp(minimum, MAX_PANE));
        }
        if !self.window.gap_shared {
            // The divider used to be drawn at the first card's edge and is now in the middle of
            // the gap: keep every saved card the width it was.
            let half = crate::ui::BAND_INSET / 2.0;
            let window = &mut self.window;
            for first in [
                &mut window.request_size,
                &mut window.request_height,
                &mut window.history_request_size,
                &mut window.history_request_height,
            ] {
                *first = first.map(|size| size + half);
            }
            window.history_detail_height = window.history_detail_height.map(|size| size - half);
            window.gap_shared = true;
        }
        self.editor.font = self.editor.font.trim().to_string();
        self.sending.upstream_proxy = self.sending.upstream_proxy.trim().to_string();
        self.sending.timeout_secs = self
            .sending
            .timeout_secs
            .clamp(*TIMEOUT_SECS.start(), *TIMEOUT_SECS.end());
        self.intruder.concurrency = self
            .intruder
            .concurrency
            .clamp(*CONCURRENCY.start(), *CONCURRENCY.end());
        self.mcp.token = self.mcp.token.trim().to_string();
        if self.mcp.port < 1024 {
            self.mcp.port = Mcp::default().port;
        }
        if self.proxy.port < 1024 {
            self.proxy.port = Proxy::default().port;
        }
        self.proxy.intercept.hosts = clean_hosts(&self.proxy.intercept.hosts);
        self.proxy.passthrough = clean_hosts(&self.proxy.passthrough);
        self.scope.hosts = clean_hosts(&self.scope.hosts);
        for rule in &mut self.proxy.rules {
            rule.hosts = clean_hosts(&rule.hosts);
        }
        self.proxy.rules.retain(|rule| !rule.find.is_empty());
    }
    pub fn fresh_token() -> String {
        let mut bytes = [0u8; 16];
        if getrandom::getrandom(&mut bytes).is_err() {
            return String::new();
        }
        crate::codec::hex_encode(&bytes)
    }
    pub fn to_toml(&self) -> String {
        self.to_toml_over("")
    }
    pub fn to_toml_over(&self, existing: &str) -> String {
        let mut sane = self.clone();
        sane.sanitize();
        let rendered = toml::to_string_pretty(&sane).unwrap_or_default();
        let Ok(mut document) = existing.parse::<toml_edit::DocumentMut>() else {
            return format!("{HEADER}\n{rendered}");
        };
        if document.as_table().is_empty() {
            return format!("{HEADER}\n{rendered}");
        }
        let Ok(fresh) = rendered.parse::<toml_edit::DocumentMut>() else {
            return format!("{HEADER}\n{rendered}");
        };
        merge(document.as_table_mut(), fresh.as_table());
        document.to_string()
    }
    pub fn from_toml(input: &str) -> Self {
        let mut settings: Self = toml::from_str(input).unwrap_or_default();
        settings.sanitize();
        settings
    }
    pub fn extract_project(&self) -> ProjectFile {
        ProjectFile {
            tools: self.project_tools.clone(),
            disabled_tools: self.disabled_tools.clone(),
            scope: self.scope.clone(),
            rules: self.proxy.rules.clone(),
            intercept: self.proxy.intercept.clone(),
        }
    }
    pub fn apply_project(&mut self, project: ProjectFile) {
        self.project_tools = project.tools;
        self.disabled_tools = project.disabled_tools;
        self.scope = project.scope;
        self.proxy.rules = project.rules;
        self.proxy.intercept = project.intercept;
        self.proxy.intercept.apply_default_state();
    }
}
fn strip_project_sections(text: &str) -> String {
    let Ok(mut document) = text.parse::<toml_edit::DocumentMut>() else {
        return text.to_string();
    };
    document.as_table_mut().remove("scope");
    if let Some(proxy) = document
        .get_mut("proxy")
        .and_then(toml_edit::Item::as_table_mut)
    {
        proxy.remove("rules");
        proxy.remove("intercept");
    }
    document.to_string()
}
pub(crate) fn parse_host_input(input: &str) -> Vec<String> {
    input
        .split(|character: char| {
            character.is_whitespace() || matches!(character, ',' | ';' | '，' | '；')
        })
        .filter(|host| !host.is_empty())
        .map(str::to_lowercase)
        .collect()
}
pub(crate) fn clean_hosts(hosts: &[String]) -> Vec<String> {
    hosts
        .iter()
        .map(|host| host.trim().to_string())
        .filter(|host| !host.is_empty())
        .collect()
}
pub fn path() -> Option<PathBuf> {
    Some(crate::paths::config_dir()?.join(FILE_NAME))
}
pub fn load() -> Settings {
    let Some(path) = path() else {
        return Settings::default();
    };
    let mut settings = match crate::paths::read_bounded(&path, MAX_BYTES) {
        Some(text) => {
            keep_unreadable_copy::<Settings>(&path, &text);
            Settings::from_toml(&text)
        }
        None => Settings::default(),
    };
    settings.proxy.intercept.apply_default_state();
    settings
}
/// A file that does not parse is replaced by defaults on the next save; keep what the user wrote
/// beside it so a typo or a downgrade does not silently erase their configuration.
fn keep_unreadable_copy<T: serde::de::DeserializeOwned>(path: &std::path::Path, text: &str) {
    if toml::from_str::<T>(text).is_ok() {
        return;
    }
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(".unreadable");
    let _ = std::fs::write(path.with_file_name(name), text);
}
fn merge(into: &mut toml_edit::Table, fresh: &toml_edit::Table) {
    for (key, value) in fresh.iter() {
        match (value, into.get_mut(key)) {
            (toml_edit::Item::Table(fresh_table), Some(toml_edit::Item::Table(existing))) => {
                merge(existing, fresh_table);
            }
            (value, Some(existing)) => {
                let decor = existing.as_value().map(|value| value.decor().clone());
                *existing = value.clone();
                if let (Some(decor), Some(value)) = (decor, existing.as_value_mut()) {
                    *value.decor_mut() = decor;
                }
            }
            (value, None) => {
                into.insert(key, value.clone());
            }
        }
    }
}
pub fn save(settings: &Settings) -> std::io::Result<()> {
    let path = path().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no config directory; is $HOME set?",
        )
    })?;
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let global = strip_project_sections(&settings.to_toml_over(&existing));
    crate::paths::write_atomically(&path, &global)
}
impl Settings {
    pub(crate) fn set_tool_enabled(&mut self, name: &str, enabled: bool, custom: bool) {
        if custom {
            if let Some(tool) = self.project_tools.iter_mut().find(|tool| tool.name == name) {
                tool.enabled = enabled;
            } else {
                self.project_tools.push(crate::local_tool::ProjectTool {
                    name: name.into(),
                    enabled,
                    ..Default::default()
                });
            }
        } else {
            self.disabled_tools.retain(|tool| tool != name);
            if !enabled {
                self.disabled_tools.push(name.into());
            }
        }
    }

    /// Commits a definition and the caller's explicit project approval/defaults together.
    pub(crate) fn replace_local_tool(
        &mut self,
        tool: crate::local_tool::LocalTool,
        project: crate::local_tool::ProjectTool,
    ) {
        debug_assert_eq!(tool.name, project.name);
        if let Some(existing) = self
            .mcp
            .tools
            .iter_mut()
            .find(|existing| existing.name == tool.name)
        {
            *existing = tool;
        } else {
            self.mcp.tools.push(tool);
        }
        self.project_tools
            .retain(|existing| existing.name != project.name);
        self.project_tools.push(project);
    }

    pub(crate) fn has_other_tool(&self, name: &str, previous: Option<&str>) -> bool {
        self.mcp
            .tools
            .iter()
            .any(|tool| tool.name == name && Some(tool.name.as_str()) != previous)
    }
}
