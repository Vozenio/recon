#[path = "runtime/http.rs"]
mod http;
#[path = "repeater/labels.rs"]
mod labels;
#[path = "runtime/lifecycle.rs"]
mod lifecycle;
#[path = "shared/presentation.rs"]
mod presentation;
#[path = "shared/search.rs"]
mod search;
#[path = "runtime/send.rs"]
mod send;
use http::*;
use labels::*;
pub(crate) use presentation::show_native_windows;
use presentation::{format_bytes, format_millis};
pub(super) use presentation::{format_count, items, result_count};
use search::*;
use send::*;
#[path = "workspace/about_window.rs"]
mod about_window;
#[path = "mcp/agent.rs"]
mod agent;
#[path = "mcp/agent_context.rs"]
mod agent_context;
#[path = "workspace/chrome.rs"]
mod chrome;
#[path = "tools/comparer.rs"]
mod comparer;
#[path = "tools/comparer_view.rs"]
mod comparer_view;
#[path = "workspace/confirm.rs"]
mod confirm;
#[path = "dashboard/dashboard_view/mod.rs"]
mod dashboard_view;
#[path = "tools/decoder_view.rs"]
mod decoder_view;
#[path = "shared/document_view.rs"]
mod document_view;
#[path = "findings/findings_agent.rs"]
mod findings_agent;
#[path = "findings/findings_evidence.rs"]
mod findings_evidence;
#[path = "findings/findings_evidence_form.rs"]
mod findings_evidence_form;
#[path = "findings/findings_state.rs"]
mod findings_state;
#[path = "findings/findings_view.rs"]
mod findings_view;
#[path = "workspace/interaction.rs"]
mod interaction;
#[path = "tools/intruder.rs"]
mod intruder;
#[path = "workspace/list_navigation.rs"]
mod list_navigation;
#[path = "proxy/log_table.rs"]
mod log_table;
#[path = "proxy/logger_view.rs"]
mod logger_view;
#[path = "shared/markdown_document.rs"]
mod markdown_document;
#[path = "mcp/mcp_commands.rs"]
mod mcp_commands;
#[path = "mcp/mcp_detail.rs"]
mod mcp_detail;
#[path = "mcp/mcp_gate.rs"]
mod mcp_gate;
#[path = "mcp/mcp_ops.rs"]
mod mcp_ops;
#[path = "mcp/mcp_send.rs"]
mod mcp_send;
#[path = "mcp/mcp_settings.rs"]
mod mcp_settings;
#[path = "mcp/mcp_tools.rs"]
mod mcp_tools;
#[path = "mcp/mcp_view.rs"]
mod mcp_view;
#[path = "workspace/request_bar.rs"]
mod request_bar;
#[path = "workspace/status_bar.rs"]
mod status_bar;
use mcp_view::{McpPage, McpSetupPage};
#[path = "proxy/history_commands.rs"]
mod history_commands;
#[path = "repeater/inspector.rs"]
mod inspector;
#[path = "runtime/listener.rs"]
mod listener;
#[path = "mcp/service.rs"]
mod mcp_service;
#[path = "shared/message_area.rs"]
mod message_area;
#[path = "shared/message_host.rs"]
mod message_host;
#[path = "shared/message_pane.rs"]
pub(crate) mod message_pane;
#[path = "workspace/multiselect.rs"]
mod multiselect;
#[path = "repeater/network.rs"]
mod network;
#[path = "settings/network_commands.rs"]
mod network_commands;
#[path = "workspace/palette.rs"]
mod palette;
#[path = "repeater/panes.rs"]
mod panes;
#[path = "projects/project_ops.rs"]
mod project_ops;
#[path = "projects/projects_view.rs"]
mod projects_view;
#[path = "proxy/service.rs"]
mod proxy_service;
#[path = "proxy/proxy_state.rs"]
mod proxy_state;
#[path = "proxy/proxy_view.rs"]
mod proxy_view;
#[path = "repeater/request_commands.rs"]
mod request_commands;
#[path = "resources/resources_view.rs"]
mod resources_view;
#[path = "settings/settings_form.rs"]
mod settings_form;
#[path = "settings/settings_logger.rs"]
mod settings_logger;
#[path = "settings/settings_proxy.rs"]
mod settings_proxy;
#[path = "settings/settings_view.rs"]
mod settings_view;
#[path = "settings/settings_window.rs"]
mod settings_window;
#[path = "workspace/shortcuts.rs"]
mod shortcuts;
#[path = "target/sitemap_view.rs"]
mod sitemap_view;
#[cfg(feature = "snapshot")]
#[path = "dev/snapshot.rs"]
pub mod snapshot;
#[path = "proxy/sockets_view.rs"]
mod sockets_view;
#[path = "shared/tables.rs"]
mod tables;
#[path = "repeater/tabs.rs"]
mod tabs;
#[path = "shared/text_commands.rs"]
mod text_commands;
#[path = "mcp/tool_draft.rs"]
mod tool_draft;
#[path = "mcp/tool_parameters.rs"]
mod tool_parameters;
#[path = "repeater/workbench.rs"]
mod workbench;
pub use chrome::tool_slots;
pub use palette::{MovePalette, SelectTool};
pub use tabs::SizeField;
#[path = "workspace/context_menu.rs"]
mod context_menu;
#[path = "workspace/menu_commands.rs"]
mod menu_commands;
#[path = "workspace/menu_entries.rs"]
mod menu_entries;
#[path = "settings/settings_controls.rs"]
mod settings_controls;
#[path = "mcp/tool_editor.rs"]
mod tool_editor;
#[path = "mcp/tool_management.rs"]
mod tool_management;
#[path = "mcp/tools_view.rs"]
mod tools_view;
#[path = "workspace/update.rs"]
mod update;
#[path = "workspace/view.rs"]
mod view;
#[path = "projects/work_position.rs"]
mod work_position;
use crate::assets::Icon;
use crate::editor::{self, Editor};
use crate::format::{self, header_value, split_message};
use crate::inspect;
use crate::mcp::bridge::Command as McpCommand;
use crate::net::{MAX_RESPONSE_BYTES, parse_request};
use crate::proxy::bridge::Command as ProxyCommand;
use crate::proxy::ca::CertificateAuthority;
use crate::proxy::{Decision, Direction};
use crate::samples::SAMPLE_REQUEST;
const BLANK_REQUEST: &str = "GET / HTTP/1.1\nHost: \n\n";
use crate::session::{SavedTab, Session};
use crate::settings::{Appearance, InterceptDefault, Layout, Settings};
use crate::theme::{Theme, Typography};
use futures::AsyncReadExt;
use gpui_kit::{
    App, Context, Entity, FocusHandle, SharedString, Subscription, Task, Window, actions,
    prelude::*,
};
use http_client::{AsyncBody, Request};
use logger_view::Which;
use std::{ops::Range, time::Instant};
actions!(
    repeater,
    [
        TogglePalette,
        Send,
        Cancel,
        NewTab,
        NewResource,
        NewFinding,
        CloseTab,
        CloseOtherTabs,
        NextTab,
        PreviousTab,
        ToggleSidebar,
        Find,
        FindNext,
        FindPrevious,
        Dismiss,
        ListUp,
        ListDown,
        ListOpen,
        ListToggle,
        ListMenu,
        MessageMenu,
        ListDelete,
        ListUndoDelete,
        ListFirst,
        ListLast,
        ListPageUp,
        ListPageDown,
        HistoryBack,
        HistoryForward,
        CopyAsCurl,
        PasteFromCurl,
        FormatRequest,
        SaveCurrent,
        UrlEncodeSelection,
        UrlDecodeSelection,
        Base64EncodeSelection,
        Base64DecodeSelection,
        ToggleRequestWrap,
        ToggleResponseWrap,
        ToggleFollowRedirects,
        AddHeader,
        MinifyRequest,
        ReopenTab,
        OpenSettings,
        CloseSettings,
        Minimize,
        Zoom,
        About,
        SendFeedback,
        ShowShortcuts,
        OpenDocumentation,
        ReleaseNotes,
        CheckForUpdates,
        SaveResponse,
        CopyResponseBody,
        ChangeMethod,
        HtmlEncodeSelection,
        HtmlDecodeSelection,
        ToggleLayout,
        LayoutSideBySide,
        LayoutStacked,
        LayoutTabs,
        ResetSplit,
        ToggleFindCase,
        ToggleFindWord,
        ToggleDefaultRedirects,
        ToggleDefaultWrap,
        ToggleTranslucent,
        FollowRedirect,
        RenameTab,
        CommitRename,
        CancelRename,
        CommitProjectRename,
        CancelProjectRename,
        AddHost,
        EditTarget,
        CommitTarget,
        CancelTarget,
        SendToRepeater,
        HistoryCompareA,
        HistoryCompareB,
        CaptureRepeaterEvidence,
        ComparePreviousDifference,
        CompareNextDifference,
        CompareToggleDifferences,
        CompareToggleBaseline,
        CompareToggleRules,
        OpenLogger,
        ClearLog,
        ClearProxyHistory,
        ExtendSelectionUp,
        ExtendSelectionDown,
        SelectAllRows,
        OpenProxy,
        ToggleProxy,
        ToggleIntercept,
        ForwardHeld,
        DropHeld,
        ForwardAllHeld,
        DropAllHeld,
        SaveRootCertificate,
        RegenerateMcpToken,
        ResetProxy,
        ConfirmDialog,
        CommitProxyPort,
        CommitMcpPort,
        CommitSize,
        IncreaseSize,
        DecreaseSize,
        CommitTimeout,
        IncreaseTimeout,
        DecreaseTimeout,
        CommitUpstreamProxy,
        NextFontSuggestion,
        CheckFilter,
        NextCompletion,
        PreviousCompletion,
        AcceptCompletion,
        PreviousFontSuggestion,
        AcceptFontSuggestion,
        OpenFindings,
        CommitEvidenceName,
        CancelEvidenceName,
        OpenProjects,
        OpenMcp,
        ExportHar,
        ExportFindingsReport,
    ]
);
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = repeater, no_json)]
pub struct SelectTab(pub usize);
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = repeater, no_json)]
pub struct SetTabColour(pub Option<TabColour>);
const MAX_REDIRECTS: usize = 10;
const PANE_PAD: f32 = crate::ui::BAND_INSET;
const SIDEBAR_WIDTH: f32 = 180.0;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HostList {
    Capture,
    Intercept,
    Passthrough,
    Scope,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsSection {
    Appearance,
    Editor,
    Network,
    Proxy,
    Intercept,
    Logger,
}
impl SettingsSection {
    pub const ALL: [(Self, &'static str, Icon); 6] = [
        (Self::Appearance, "Appearance", Icon::Palette),
        (Self::Editor, "Editor", Icon::Type),
        (Self::Network, "Network", Icon::Globe),
        (Self::Proxy, "Proxy", Icon::Route),
        (Self::Intercept, "Intercept", Icon::Hand),
        (Self::Logger, "Logger", Icon::Log),
    ];
    /// The names of the settings a section holds, so a search can find the section by them.
    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::Appearance => &[
                "Interface",
                "Language",
                "Colour scheme",
                "Theme",
                "Dark",
                "Light",
                "Window",
                "Show desktop through window",
                "Interface text",
                "Size",
                "New tabs",
                "Follow redirects",
            ],
            Self::Editor => &["Message font", "Family", "Size", "Font"],
            Self::Network => &[
                "Sending",
                "Verify TLS certificates",
                "Upstream proxy",
                "Timeout",
                "Update Content-Length",
                "Proxy listener",
                "Allow LAN devices",
                "TLS pass-through",
                "Scope",
                "In scope",
            ],
            Self::Proxy => &[
                "Listening",
                "Enable listening",
                "Port",
                "Root certificate",
                "Recon root",
                "Regenerate root",
                "Certificate",
            ],
            Self::Intercept => &[
                "What is held",
                "Hold HTTP requests",
                "Hold HTTP responses",
                "In global scope",
                "Hosts",
                "On launch",
                "Intercept starts",
            ],
            Self::Logger => &["What is recorded", "Hosts", "Statuses", "Query"],
        }
    }
    /// Whether the section's name or one of its settings contains the search text.
    pub fn matches(self, query: &str) -> bool {
        let query = query.trim().to_lowercase();
        if query.is_empty() {
            return true;
        }
        let label = Self::ALL
            .iter()
            .find(|(section, _, _)| *section == self)
            .map_or("", |(_, label, _)| label);
        std::iter::once(label)
            .chain(self.keywords().iter().copied())
            .any(|name| {
                name.to_lowercase().contains(&query)
                    || crate::i18n::text(name).to_lowercase().contains(&query)
            })
    }
    pub fn tile(self) -> crate::theme::Tile {
        use crate::theme::Tile;
        match self {
            Self::Appearance => Tile::Purple,
            Self::Editor => Tile::Orange,
            Self::Network => Tile::Blue,
            Self::Proxy => Tile::Green,
            Self::Intercept => Tile::Red,
            Self::Logger => Tile::Gray,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ProxyBody {
    History,
    Sockets,
    Intercept,
    Rules,
}
impl ProxyBody {
    pub const ALL: [(Self, &'static str); 4] = [
        (Self::Intercept, "Intercept"),
        (Self::History, "HTTP history"),
        (Self::Sockets, "WebSockets"),
        (Self::Rules, "Match and replace"),
    ];
}
#[derive(Default)]
pub(super) struct LastWritten {
    settings: Option<u64>,
    session: Option<u64>,
}
fn digest(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}
fn window_background(settings: &Settings) -> gpui_kit::WindowBackgroundAppearance {
    crate::platform::window_background(settings.appearance.translucent)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    Pane(Pane),
    Tab(usize),
    AllTabs,
    History(Which),
    HistoryActions(Which),
    HistoryPane(Which, Pane),
    Held,
    ForwardBatch,
    DropBatch,
    Project(usize),
    /// A row of the Findings list.
    Finding(u64),
    Resource(u64),
    ResourceFilters,
    ResourceTypes,
    ResourceNew,
    FindingsStatuses,
    FindingsProjects,
    FindingsActions,
    ToolFilters,
    ToolSets,
    LocalTool(usize),
    /// Commands for the Findings collection, including restoring the last deletion.
    FindingsList,
    /// A text box on a finding's Details tab.
    Text(TextField),
    /// The request or response card on a finding's Evidence tab.
    Evidence(Pane),
    McpMessage(Pane),
    TargetMessage(Pane),
    ToolResult,
    AgentContext(u64),
    /// The project switcher at the foot of the sidebar.
    ProjectSwitcher,
    /// A table row backed by an HTTP message outside the Proxy and Logger history.
    RequestRow(RowRef),
    /// "Add to Findings": a new finding or one of the recent ones.
    FindingPicker,
    /// A row of the Target host list.
    TargetHost,
    /// A result row of the Intruder.
    IntruderResult,
}
/// The row a shared request-row menu acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowRef {
    /// The Target endpoint whose latest exchange is open.
    Target,
    Socket(u64),
    Comparer(usize),
    /// The Decoder input or output text.
    Decoder(Pane),
}
/// What the shared request-row menu does with the row's message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    Repeater,
    Comparer,
    Decoder,
    Finding,
    Scope,
    Curl,
    Url,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextField {
    Input,
    /// Opened directly by tests and snapshots; in the app the focused editor takes `Input`.
    #[cfg(feature = "snapshot")]
    Description,
    Evidence(Pane),
    Decoder(Pane),
    Target(Pane),
}
impl TextField {
    pub(super) fn selector(self) -> &'static str {
        match self {
            Self::Input => "editor-surface",
            #[cfg(feature = "snapshot")]
            Self::Description => "finding-description-field",
            Self::Evidence(Pane::Request) => "finding-evidence-request-field",
            Self::Evidence(Pane::Response) => "finding-evidence-response-field",
            Self::Decoder(Pane::Request) => "decoder-input-field",
            Self::Decoder(Pane::Response) => "decoder-output-field",
            Self::Target(Pane::Request) => "target-request-field",
            Self::Target(Pane::Response) => "target-response-field",
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum EditOp {
    Cut,
    Copy,
    Paste,
    SelectAll,
}
type MenuAnchors =
    std::rc::Rc<std::cell::RefCell<Vec<(MenuTarget, gpui_kit::Bounds<gpui_kit::Pixels>)>>>;
#[derive(Clone)]
struct ContextMenu {
    window: gpui_kit::AnyWindowHandle,
    position: gpui_kit::Point<gpui_kit::Pixels>,
    target: MenuTarget,
    popup: Option<Entity<gpui_kit::component::menu::PopupMenu>>,
    focus: FocusHandle,
    return_focus: Option<FocusHandle>,
    anchor: gpui_kit::Anchor,
    editor: Option<Entity<Editor>>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabColour {
    Red,
    Orange,
    Yellow,
    Green,
    Cyan,
    Blue,
    Purple,
    Grey,
}
impl TabColour {
    pub const ALL: [(Self, &'static str); 8] = [
        (Self::Red, "Red"),
        (Self::Orange, "Orange"),
        (Self::Yellow, "Yellow"),
        (Self::Green, "Green"),
        (Self::Cyan, "Cyan"),
        (Self::Blue, "Blue"),
        (Self::Purple, "Purple"),
        (Self::Grey, "Grey"),
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Cyan => "cyan",
            Self::Blue => "blue",
            Self::Purple => "purple",
            Self::Grey => "grey",
        }
    }
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|(colour, _)| colour.name() == name)
            .map(|(colour, _)| colour)
    }
    pub fn rgba(self, dark: bool) -> gpui_kit::Rgba {
        crate::theme::tab_palette(dark)[self.index()]
    }
    fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|(colour, _)| *colour == self)
            .unwrap_or(0)
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    Dashboard,
    Repeater,
    Intruder,
    Proxy,
    Target,
    Comparer,
    Decoder,
    Logger,
    Findings,
    Mcp,
    Resources,
    Projects,
    Settings,
}
impl Tool {
    pub const ALL: [Tool; 12] = [
        Tool::Dashboard,
        Tool::Proxy,
        Tool::Repeater,
        Tool::Target,
        Tool::Comparer,
        Tool::Decoder,
        Tool::Logger,
        Tool::Findings,
        Tool::Mcp,
        Tool::Resources,
        Tool::Projects,
        Tool::Intruder,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Tool::Dashboard => "Dashboard",
            Tool::Repeater => "Repeater",
            Tool::Intruder => "Intruder",
            Tool::Proxy => "Proxy",
            Tool::Target => "Target",
            Tool::Comparer => "Comparer",
            Tool::Decoder => "Decoder",
            Tool::Logger => "Logger",
            Tool::Findings => "Findings",
            Tool::Mcp => "MCP",
            Tool::Resources => "Resources",
            Tool::Projects => "Projects",
            Tool::Settings => "Settings",
        }
    }
    pub fn icon(self) -> Icon {
        match self {
            Tool::Dashboard => Icon::Grid,
            Tool::Repeater => Icon::Repeat,
            Tool::Intruder => Icon::Bolt,
            Tool::Proxy => Icon::Route,
            Tool::Target => Icon::Globe,
            Tool::Comparer => Icon::Diff,
            Tool::Decoder => Icon::Braces,
            Tool::Logger => Icon::Log,
            Tool::Findings => Icon::Flag,
            Tool::Mcp => Icon::Plug,
            Tool::Resources => Icon::Book,
            Tool::Projects => Icon::Folder,
            Tool::Settings => Icon::Gear,
        }
    }
}
const DASHBOARD: Tool = Tool::Dashboard;
const REPEATER: Tool = Tool::Repeater;
const INTRUDER: Tool = Tool::Intruder;
const PROXY: Tool = Tool::Proxy;
#[cfg(feature = "snapshot")]
const TARGET: Tool = Tool::Target;
const COMPARER: Tool = Tool::Comparer;
const LOGGER: Tool = Tool::Logger;
const FINDINGS: Tool = Tool::Findings;
const MCP: Tool = Tool::Mcp;
const PROJECTS: Tool = Tool::Projects;
const FONT_SUGGESTIONS: usize = 8;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ResponseView {
    Pretty,
    Raw,
    Headers,
    Body,
}
impl ResponseView {
    fn name(self) -> &'static str {
        match self {
            Self::Pretty => "pretty",
            Self::Raw => "raw",
            Self::Headers => "headers",
            Self::Body => "body",
        }
    }
    fn from_name(name: &str) -> Self {
        match name {
            "raw" => Self::Raw,
            "headers" => Self::Headers,
            "body" => Self::Body,
            _ => Self::Pretty,
        }
    }
    const ALL: [(Self, &'static str); 4] = [
        (Self::Pretty, "Pretty"),
        (Self::Raw, "Raw"),
        (Self::Headers, "Headers"),
        (Self::Body, "Body"),
    ];
    fn render(self, raw: &str) -> String {
        let (head, body) = split_message(raw);
        match self {
            Self::Raw => raw.to_string(),
            Self::Headers => head.to_string(),
            Self::Body => body.to_string(),
            Self::Pretty => {
                let content_type = header_value(raw, "content-type");
                match format::pretty_body(body, content_type) {
                    Some(pretty) if !head.is_empty() => format!("{head}\n\n{pretty}"),
                    Some(pretty) => pretty,
                    None => raw.to_string(),
                }
            }
        }
    }
    fn apply(self, edited: &str, raw: &str) -> String {
        match self {
            Self::Raw => edited.to_string(),
            Self::Headers => format::replace_head(raw, edited),
            Self::Body => format::replace_body(raw, edited),
            Self::Pretty => {
                let shown = self.render(raw);
                if shown == raw {
                    return edited.to_string();
                }
                let (edited_head, edited_body) = split_message(edited);
                let separated = edited_head.len() < edited.len();
                if separated && edited_body == split_message(&shown).1 {
                    format::replace_head(raw, edited_head)
                } else {
                    edited.to_string()
                }
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Request,
    Response,
}
#[derive(Clone, Debug, Default)]
struct Exchange {
    target: Option<crate::net::Target>,
    request: String,
    response: String,
    status: Option<u16>,
    meta: String,
    notes: String,
    context: Option<crate::identity::RequestContext>,
}
pub struct Tab {
    id: usize,
    name: Option<SharedString>,
    colour: Option<TabColour>,
    group: Option<u64>,
    identity: crate::identity::Selection,
    history_open: bool,
    request: Entity<Editor>,
    request_view: ResponseView,
    request_part: Entity<Editor>,
    part_shown: String,
    raw_synced: String,
    response: Entity<Editor>,
    find: search::FindState,
    raw_response: String,
    response_dropped: bool,
    view: ResponseView,
    status: Option<u16>,
    meta: SharedString,
    notes: SharedString,
    task: Option<Task<()>>,
    send_log: Option<(u64, Instant)>,
    send_started: Option<Instant>,
    history: Vec<Exchange>,
    cursor: usize,
    draft: Option<(usize, String)>,
    draft_target: Option<crate::net::Target>,
    follow_redirects: bool,
    target: crate::net::Target,
    target_editing: bool,
    target_field: Entity<Editor>,
    target_blur: Option<Subscription>,
    /// A send that finished while another tab was in front; cleared once the tab is shown.
    finished_unseen: bool,
    _subscriptions: Vec<Subscription>,
}
impl Tab {
    fn new(request_text: &str, cx: &mut Context<Workspace>) -> Self {
        let request = cx.new(|cx| Editor::new(request_text, cx).context_menu(false));
        let part_shown = ResponseView::Pretty.render(request_text);
        let request_part = cx.new(|cx| Editor::new(part_shown.clone(), cx).context_menu(false));
        let response = cx.new(|cx| Editor::read_only("", cx).context_menu(false));
        let find = search::FindState::new(cx);
        let subscriptions = vec![
            cx.observe(&find.query, |this, _, cx| this.refresh_matches(cx)),
            cx.observe(&request, |this: &mut Workspace, request, cx| {
                this.sync_part_from_request(&request, cx);
                this.refresh_matches(cx);
                this.schedule_save(cx);
                cx.notify();
            }),
            cx.observe(&request_part, |this: &mut Workspace, part, cx| {
                this.sync_request_from_part(&part, cx);
                this.refresh_matches(cx);
                cx.notify();
            }),
        ];
        Self {
            id: 0,
            name: None,
            colour: None,
            group: None,
            identity: crate::identity::Selection::default(),
            history_open: false,
            request,
            request_view: ResponseView::Pretty,
            request_part,
            part_shown,
            raw_synced: request_text.to_string(),
            response,
            find,
            raw_response: String::new(),
            response_dropped: false,
            view: ResponseView::Pretty,
            status: None,
            meta: "".into(),
            notes: "".into(),
            task: None,
            send_log: None,
            send_started: None,
            history: Vec::new(),
            cursor: 0,
            draft: None,
            draft_target: None,
            follow_redirects: false,
            target: crate::net::Target::default(),
            target_editing: false,
            target_field: cx.new(|cx| {
                Editor::single_line(cx)
                    .context("TargetField")
                    .placeholder("https://example.com")
            }),
            target_blur: None,
            finished_unseen: false,
            _subscriptions: subscriptions,
        }
    }
    fn running(&self) -> bool {
        self.task.is_some()
    }
    pub(super) fn request_surface(&self) -> Entity<Editor> {
        if self.request_view == ResponseView::Raw {
            self.request.clone()
        } else {
            self.request_part.clone()
        }
    }
    fn show_request_as(&mut self, view: ResponseView, cx: &mut Context<Workspace>) {
        let previous = self.request_view;
        if previous != ResponseView::Raw {
            self.request_part.update(cx, |editor, _| {
                editor.remember_view_position(previous.name())
            });
        }
        self.request_view = view;
        if view == ResponseView::Raw {
            return;
        }
        let raw = self.request.read(cx).text().to_string();
        let shown = view.render(&raw);
        self.part_shown = shown.clone();
        self.raw_synced = raw;
        self.request_part.update(cx, |editor, cx| {
            editor.set_view_text(None, view.name(), shown, cx)
        });
    }
    fn request_editors(&self) -> [Entity<Editor>; 2] {
        [self.request.clone(), self.request_part.clone()]
    }
    pub(super) fn awaiting_response(&self) -> bool {
        self.running() && self.cursor + 1 >= self.history.len()
    }
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Severity {
    Info,
    Failure,
}
#[derive(Clone, Debug)]
pub struct Notice {
    pub severity: Severity,
    pub message: SharedString,
    pub tool: Tool,
    pub tab: usize,
    /// Where something was just sent. Such a notice follows the user to every tool and carries
    /// an Open link to the destination, since the send no longer switches tools.
    pub open: Option<Tool>,
    pub destination: Option<DeliveryTarget>,
    pub project_epoch: u64,
    /// A single deletion this notice can take back.
    pub undo: Option<Undo>,
    /// A file just written, which the notice offers to show in its folder.
    pub reveal: Option<std::path::PathBuf>,
}
/// A delivered object's identity, retained until its feedback expires or the project changes.
#[derive(Clone, Debug)]
pub enum DeliveryTarget {
    Repeater(usize),
    Finding(u64, String),
    Comparer(u64),
}
/// What the status bar's Undo link restores. Each kind keeps its payload in its own slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Undo {
    LogEntry,
    Finding,
    Resource,
    Context,
    Comparer,
}
/// A bulk, irreversible action waiting on the shared confirmation modal.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum BulkAction {
    DeleteRows(Which, Vec<u64>),
    DropAllHeld,
    ClearSockets,
    ClearComparer,
}
pub struct HeldArrival {
    pub direction: Direction,
    pub host: String,
    pub raw: String,
    pub request: String,
    pub secure: bool,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeldRow {
    pub time: SharedString,
    pub method: SharedString,
    pub url: SharedString,
    pub status: SharedString,
    pub length: SharedString,
    pub destination: SharedString,
}
pub struct Held {
    pub id: u64,
    pub direction: Direction,
    pub arrived: String,
    pub editor: Entity<Editor>,
    pub part: Entity<Editor>,
    pub view: ResponseView,
    part_shown: String,
    raw_synced: String,
    pub row: HeldRow,
    pub request: String,
    reply: Option<tokio::sync::oneshot::Sender<Decision>>,
    _subscriptions: Vec<Subscription>,
}
impl Held {
    fn answer(&mut self, decision: Decision) -> bool {
        match self.reply.take() {
            Some(reply) => reply.send(decision).is_ok(),
            None => false,
        }
    }
    pub fn edited(&self, cx: &App) -> bool {
        self.editor.read(cx).text() != self.arrived
    }
    pub fn surface(&self) -> Entity<Editor> {
        if self.view == ResponseView::Raw {
            self.editor.clone()
        } else {
            self.part.clone()
        }
    }
    pub fn title(&self) -> &'static str {
        match self.direction {
            Direction::Request => "Request",
            Direction::Response => "Response",
        }
    }
    pub fn label(&self) -> String {
        format!("{} to {}", self.title(), self.row.destination)
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.answer(Decision::Drop);
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootCertificate {
    pub pem: String,
    pub fingerprint: SharedString,
    pub expires: SharedString,
}
pub(super) struct RuleRow {
    pub(super) find: Entity<Editor>,
    pub(super) replace: Entity<Editor>,
    _subscriptions: Vec<Subscription>,
}
pub struct Workspace {
    #[cfg(windows)]
    menu_bar: Entity<gpui_kit::component::menu::AppMenuBar>,
    repeater: tabs::RepeaterPanel,
    tool: Tool,
    main_window: gpui_kit::AnyWindowHandle,
    target_scope_open: bool,
    settings_previous_tool: Option<Tool>,
    about_window: Option<gpui_kit::AnyWindowHandle>,
    settings_window: Option<gpui_kit::AnyWindowHandle>,
    update: update::UpdateState,
    settings: Settings,
    current_project: crate::project::ActiveProject,
    projects: projects_view::ProjectsPanel,
    resources: resources_view::ResourcesPanel,
    settings_section: SettingsSection,
    settings_form: settings_form::SettingsForm,
    _font_subscription: Subscription,
    log: crate::logger::Log,
    histories: [logger_view::History; Which::ALL.len()],
    log_unwritten: std::cell::RefCell<Vec<crate::logger::Entry>>,
    /// Set while a coalesced history refresh is waiting; traffic bursts share one refresh.
    history_refresh: Option<Task<()>>,
    history_dirty: bool,
    log_rewrite: std::cell::Cell<bool>,
    mcp: mcp_view::McpPanel,
    proxy: proxy_state::ProxyPanel,
    settings_notice: Option<(Severity, SharedString)>,
    settings_notice_task: Option<Task<()>>,
    system_appearance: gpui_kit::WindowAppearance,
    resize_state: Entity<gpui_kit::component::ResizableState>,
    sidebar_split: Entity<gpui_kit::component::ResizableState>,
    _sidebar_split_subscriptions: [Subscription; 2],
    /// A compact sidebar overlays the workspace and never changes the saved desktop preference.
    compact_sidebar_open: bool,
    /// Keep the Repeater's two dividers in the middle until the user drags them.
    columns_hold: message_area::SplitHold,
    rows_hold: message_area::SplitHold,
    _resize_subscription: Subscription,
    confirm_clear: bool,
    resize_settle: Option<Task<()>>,
    context_menu: Option<ContextMenu>,
    menu_subscription: Option<gpui_kit::Subscription>,
    palette: palette::Palette,
    shortcuts: shortcuts::Shortcuts,
    history_menu_row: Option<u64>,
    sidebar_pulse: Option<(Tool, usize)>,
    pulse_seq: usize,
    menu_anchors: MenuAnchors,
    comparer: comparer::Comparer,
    intruder: intruder::Intruder,
    pub(super) agent: agent::AgentGuard,
    deleted_entry: Option<crate::logger::Entry>,
    bulk_confirm: Option<BulkAction>,
    target_tables: tables::TargetNavigation,
    restored_position: Option<crate::session::WorkPosition>,
    save_error: std::cell::RefCell<Option<SharedString>>,
    project_epoch: u64,
    findings: findings_state::FindingsPanel,
    documents: document_view::DocumentState,
    pub(super) decoder: decoder_view::Decoder,
    pub(super) canaries: crate::oob::Canaries,
    pub(super) events: crate::events::EventLog,
    pub(super) events_filter: Option<crate::events::Level>,
    dashboard_events_open: bool,
    pending_menu_focus: Option<FocusHandle>,
    /// Where the last context menu opened, so a follow-up menu can open in its place.
    last_menu_position: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    restore_focus: Option<FocusHandle>,
    _capture_subscription: Subscription,
    _mcp_port_blur: Subscription,
    transient: Option<Notice>,
    /// Counts notices, so each new one fades in as its own element.
    notice_serial: u64,
    transient_task: Option<Task<()>>,
    focus_handle: FocusHandle,
    sidebar_focus: FocusHandle,
    native_undo_label: Option<&'static str>,
    /// The title last given to the main window, so it is only sent when it changes.
    shown_window_title: String,
    /// The page's top-level navigation or first row of actions, handed to the window toolbar
    /// while the page renders and taken back when the toolbar is drawn in the same frame.
    top_bar: std::cell::RefCell<Option<gpui_kit::AnyElement>>,
    /// Set when the sidebar's split must be rebuilt at a snapped width; done on the next render.
    rebuild_sidebar_split: std::cell::Cell<bool>,
    _collection_subscriptions: Vec<Subscription>,
}
/// New traffic refreshes the history tables at most this often.
const HISTORY_REFRESH_EVERY: std::time::Duration = std::time::Duration::from_millis(120);
const SAVE_INTERVAL: std::time::Duration = std::time::Duration::from_millis(1200);
const MAX_CLOSED: usize = 12;
const TRANSIENT_LIFETIME: std::time::Duration = std::time::Duration::from_secs(4);
#[derive(Clone)]
pub(super) struct MenuEntry {
    pub(super) label: SharedString,
    pub(super) shortcut: Option<SharedString>,
    pub(super) command: MenuCommand,
    pub(super) swatch: Option<TabColour>,
    pub(super) mono: bool,
}
impl MenuEntry {
    pub(super) fn new(
        label: impl Into<SharedString>,
        shortcut: &'static str,
        command: MenuCommand,
    ) -> Self {
        Self {
            label: crate::i18n::text(label.into()).into(),
            shortcut: (!shortcut.is_empty()).then(|| shortcut.into()),
            command,
            swatch: None,
            mono: false,
        }
    }

    /// An entry whose right-hand column is data (a tab's number), not a key binding.
    pub(super) fn numbered(mut self, number: usize) -> Self {
        self.shortcut = Some(number.to_string().into());
        self
    }

    pub(super) fn with_swatch(mut self, colour: TabColour) -> Self {
        self.swatch = Some(colour);
        self
    }
}
/// What the Intruder result menu does with the selected result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum IntruderAction {
    SendToRepeater,
    AddToFindings,
    CopyResponse,
    PinBaseline,
    CompareBaseline,
    ShowRequest,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum MenuCommand {
    /// An action on the selected Intruder result.
    Intruder(IntruderAction),
    Send,
    Format,
    Minify,
    CopyAsCurl,
    PasteFromCurl,
    AddHeader,
    ChangeMethod,
    FollowRedirect,
    RenameTab(usize),
    ColourTab(usize, Option<TabColour>),
    CloseOneTab(usize),
    CloseOtherTabs(usize),
    ShowTab(usize),
    CopySelection,
    CopyBody,
    SaveResponse,
    Show(ResponseView),
    Find(Pane),
    TargetFind(Pane),
    TargetToLogger,
    TargetToRepeater,
    ToggleWrap(Pane),
    ClearHistory(Which),
    ExportHistory,
    RowToRepeater(Which),
    RequestToComparer,
    ResponseToComparer,
    RowToComparer(Which),
    RowToFinding(Which),
    Row(RowRef, RowAction),
    /// Attach the evidence waiting on the Findings picker: `None` starts a new finding.
    AttachEvidence(Option<u64>),
    /// Put a Comparer item on the left (0) or right (1).
    ComparerSlot(usize, usize),
    CompareMessage(MenuTarget, usize),
    ComparerCopy(usize),
    ComparerEdit(usize),
    ComparerSwap,
    ComparerRemove(usize),
    FindingSeverity(u64, crate::finding::Severity),
    TargetHostToScope,
    TargetHostCopy,
    /// The active Repeater tab's exchange as Findings evidence.
    TabToFinding,
    EvidenceRename,
    RowToScope(Which),
    HeldForward,
    HeldDrop,
    HeldToRepeater,
    HeldToIntruder,
    HeldToComparer,
    HeldAsCurl,
    HeldUrl,
    RequestToRepeater,
    RequestToIntruder,
    RowToIntruder(Which),
    RowAsCurl(Which),
    RowUrl(Which),
    RowDelete(Which),
    ForwardAllHeld,
    DropAllHeld,
    ProjectOpen(usize),
    ProjectNew,
    ProjectManage,
    ProjectRename(usize),
    ProjectDuplicate(usize),
    ProjectArchive(usize),
    ProjectDelete(usize),
    ResourceEdit(u64),
    ResourceCopyName(u64),
    ResourceCopyContent(u64),
    ResourceCopyReference(u64),
    ResourceCopyForAgent(u64),
    ResourceFilterState(usize),
    ResourceFilterType(usize),
    ResourceNew(crate::resource::ResourceKind),
    FindingsFilterStatus(usize),
    FindingsFilterProject(usize),
    ScanFindings,
    ExportFindings,
    ToolsEnabledOnly,
    ToolsApplySet(crate::mcp::tools::BuiltinToolSet),
    ResourceDelete(u64),
    LocalToolToggle(usize),
    LocalToolDelete(usize),
    FindingCopyTitle(u64),
    FindingCopyId(u64),
    FindingCopyForAgent(u64),
    FindingCopyMarkdown(u64),
    FindingDelete(u64),
    FindingUndoDelete,
    Edit(EditOp, TextField),
    EvidenceToRepeater,
    EvidenceToIntruder,
    EvidenceToComparer,
    EvidenceAsCurl,
    EvidenceUrl,
    CopyMcpMessage(Pane),
    CopyToolResult,
    CopyAgentContext(u64),
    CopyContextReference(u64),
    CopyContextInstruction(u64),
    ShareWithAgent(MenuTarget),
    /// Put a message pane's selection, or the whole message, into the Decoder's input.
    ToDecoder(MenuTarget),
}
