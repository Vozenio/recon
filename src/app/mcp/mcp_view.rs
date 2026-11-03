use super::*;
use crate::assets::Icon;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, ControlSize, Hint as _, Named as _};
use gpui_kit::{Context, FocusHandle, IntoElement, SharedString, Window, div, prelude::*, px};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum McpPage {
    #[default]
    Activity = 0,
    Tools = 1,
    Context = 2,
    Settings = 3,
}
impl McpPage {
    /// The pages offered as tabs; Context stays reachable only from a saved position.
    pub(super) const ALL: [Self; 3] = [Self::Activity, Self::Tools, Self::Settings];
    pub(super) fn from_saved(value: u8) -> Self {
        match value {
            1 => Self::Tools,
            2 => Self::Context,
            3 => Self::Settings,
            _ => Self::Activity,
        }
    }
    fn label(self) -> String {
        rust_i18n::t!(match self {
            Self::Activity => "ui.mcp.activity",
            Self::Context => "ui.mcp.context",
            Self::Tools => "ui.mcp.tools",
            Self::Settings => "ui.mcp.settings",
        })
        .to_string()
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum McpSetupPage {
    #[default]
    Connection,
    Permissions,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ClientFormat {
    Json,
    ClaudeCode,
    Prompt,
}
impl ClientFormat {
    pub const ALL: [(Self, &'static str); 3] = [
        (Self::Json, "JSON"),
        (Self::ClaudeCode, "Claude Code"),
        (Self::Prompt, "Prompt"),
    ];
    pub fn snippet(self, endpoint: &str, token: &str) -> String {
        match self {
            Self::Json => format!(
                "{{\n  \"mcpServers\": {{\n    \"recon\": {{\n      \"type\": \"http\",\n      \
                 \"url\": \"{endpoint}\",\n      \"headers\": {{ \"Authorization\": \"Bearer \
                 {token}\" }}\n    }}\n  }}\n}}"
            ),
            Self::ClaudeCode => format!(
                "claude mcp add --transport http recon {endpoint} \
                 --header \"Authorization: Bearer {token}\""
            ),
            Self::Prompt => format!(
                "Add a streamable-http MCP server named \"recon\" at {endpoint} with the header \
                 \"Authorization: Bearer {token}\", then list its tools."
            ),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct McpCall {
    pub id: u64,
    pub arguments: String,
    pub output: Option<String>,
    pub failed: bool,
    pub elapsed: Option<u64>,
    pub at: u64,
    pub client: String,
    pub tool: SharedString,
    pub target: SharedString,
    pub result: SharedString,
    pub exchange_id: Option<u64>,
}

#[derive(Default)]
pub struct McpActivity {
    calls: VecDeque<McpCall>,
}
impl McpActivity {
    pub const CAP: usize = 200;
    pub fn record(&mut self, call: McpCall) {
        if call.id != 0
            && let Some(existing) = self
                .calls
                .iter_mut()
                .find(|existing| existing.id == call.id)
        {
            let at = existing.at;
            *existing = call;
            existing.at = at;
        } else {
            self.calls.push_front(call);
        }
        while self.calls.len() > Self::CAP
            || (self.calls.len() > 1
                && self
                    .calls
                    .iter()
                    .map(|call| call.arguments.len() + call.output.as_ref().map_or(0, String::len))
                    .sum::<usize>()
                    > 64 * 1024 * 1024)
        {
            self.calls.pop_back();
        }
    }
    pub(super) fn remove(&mut self, id: u64) {
        self.calls.retain(|call| call.id != id);
    }
    pub fn clear(&mut self) {
        self.calls.clear();
    }
    pub fn calls(&self) -> impl ExactSizeIterator<Item = &McpCall> {
        self.calls.iter()
    }
    pub fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }
}

pub(super) struct McpPanel {
    pub(super) context: Vec<crate::agent_context::Packet>,
    pub(super) deleted_context: Option<list_navigation::DeletedContext>,
    pub(super) server: Option<crate::mcp::server::Server>,
    pub(super) bridge: Option<crate::mcp::bridge::Bridge>,
    pub(super) task: Option<Task<()>>,
    pub(super) error: Option<SharedString>,
    pub(super) activity: McpActivity,
    pub(super) selected_call: Option<u64>,
    pub(super) detail_left: Entity<Editor>,
    pub(super) detail_right: Entity<Editor>,
    pub(super) http: bool,
    pub(super) activity_json: bool,
    pub(super) raw_request: String,
    pub(super) raw_response: String,
    pub(super) request_view: ResponseView,
    pub(super) response_view: ResponseView,
    pub(super) http_find: super::search::FindState,
    pub(super) message: super::message_area::MessageState,
    pub(super) columns: Entity<gpui_kit::component::ResizableState>,
    pub(super) rows: Entity<gpui_kit::component::ResizableState>,
    pub(super) columns_hold: super::message_area::SplitHold,
    pub(super) rows_hold: super::message_area::SplitHold,
    pub(super) http_room: std::rc::Rc<std::cell::Cell<Option<gpui_kit::Size<gpui_kit::Pixels>>>>,
    pub(super) client_format: ClientFormat,
    pub(super) port_taken: bool,
    pub(super) confirm_regenerate_token: bool,
    pub(super) setup_page: McpSetupPage,
    pub(super) batch_limit: Entity<Editor>,
    pub(super) rate_limit: Entity<Editor>,
    pub(super) limits_error: Option<String>,
    pub(super) page: McpPage,
    pub(super) selected_context: Option<u64>,
    pub(super) context_note_id: Option<u64>,
    pub(super) context_note: Entity<Editor>,
    pub(super) context_detail_open: bool,
    pub(super) activity_detail_open: bool,
    pub(super) note_open: bool,
    pub(super) context_resources_open: bool,
    pub(super) note_error: Option<String>,
    pub(super) detail_find_open: bool,
    pub(super) detail_tab: usize,
    pub(super) activity_search: Entity<Editor>,
    pub(super) activity_tool: Entity<Editor>,
    pub(super) failed_only: bool,
    pub(super) detail_search: Entity<Editor>,
    pub(super) activity_scroll: gpui_kit::ScrollHandle,
    pub(super) context_scroll: gpui_kit::ScrollHandle,
    pub(super) context_split: Entity<gpui_kit::component::ResizableState>,
    pub(super) activity_split: Entity<gpui_kit::component::ResizableState>,
    pub(super) activity_focus: FocusHandle,
    pub(super) context_focus: FocusHandle,
    pub(super) watches: Vec<Subscription>,
    pub(super) tools_ui: super::mcp_tools::ToolsUi,
}
impl McpPanel {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let mut this = Self {
            context: Vec::new(),
            deleted_context: None,
            server: None,
            bridge: None,
            task: None,
            error: None,
            activity: McpActivity::default(),
            selected_call: None,
            detail_left: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            detail_right: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            http: false,
            activity_json: false,
            raw_request: String::new(),
            raw_response: String::new(),
            request_view: ResponseView::Raw,
            response_view: ResponseView::Raw,
            http_find: super::search::FindState::new(cx),
            message: Default::default(),
            columns: cx.new(|_| gpui_kit::component::ResizableState::default()),
            rows: cx.new(|_| gpui_kit::component::ResizableState::default()),
            columns_hold: Default::default(),
            rows_hold: Default::default(),
            http_room: Default::default(),
            client_format: ClientFormat::Json,
            port_taken: false,
            confirm_regenerate_token: false,
            setup_page: McpSetupPage::default(),
            batch_limit: cx.new(|cx| Editor::single_line(cx).ui_font(true).value("0", cx)),
            rate_limit: cx.new(|cx| Editor::single_line(cx).ui_font(true).value("0", cx)),
            limits_error: None,
            page: McpPage::default(),
            selected_context: None,
            context_note_id: None,
            context_note: cx.new(|cx| Editor::prose("", cx).ui_font(true)),
            context_detail_open: false,
            activity_detail_open: false,
            note_open: false,
            context_resources_open: false,
            note_error: None,
            detail_find_open: false,
            detail_tab: 1,
            activity_search: cx.new(|cx| {
                Editor::single_line(cx)
                    .placeholder("Search arguments or results")
                    .ui_font(true)
            }),
            activity_tool: cx.new(|cx| {
                Editor::single_line(cx)
                    .placeholder("Filter tool name")
                    // Same face as the search beside it, so the two fields read as one row.
                    .ui_font(true)
            }),
            failed_only: false,
            detail_search: cx.new(|cx| {
                Editor::single_line(cx)
                    .placeholder("Find in call or packet")
                    .ui_font(true)
            }),
            activity_scroll: gpui_kit::ScrollHandle::new(),
            context_scroll: gpui_kit::ScrollHandle::new(),
            context_split: cx.new(|_| gpui_kit::component::ResizableState::default()),
            activity_split: cx.new(|_| gpui_kit::component::ResizableState::default()),
            activity_focus: cx.focus_handle(),
            context_focus: cx.focus_handle(),
            watches: Vec::new(),
            tools_ui: super::mcp_tools::ToolsUi::new(cx),
        };
        for editor in [&this.activity_search, &this.activity_tool] {
            this.watches
                .push(cx.observe(editor, |_, _, cx| cx.notify()));
        }
        this.watches
            .push(cx.observe(&this.http_find.query, |this, _, cx| {
                this.refresh_host_matches(super::message_host::Host::Mcp, cx)
            }));
        this.watches
            .push(cx.observe(&this.context_note, |_, _, cx| {
                cx.notify();
            }));
        this.watches
            .push(cx.observe(&this.detail_search, |this, _, cx| {
                if !this.mcp.http {
                    this.refresh_mcp_matches(cx)
                }
            }));
        this.watches.push(Workspace::remember_split(
            &this.context_split,
            0,
            1.0,
            |window| &mut window.context_list_width,
            cx,
        ));
        this.watches.push(Workspace::remember_split(
            &this.activity_split,
            0,
            1.0,
            |window| &mut window.mcp_activity_list_height,
            cx,
        ));
        this
    }
}

pub(super) fn relative(delta_ms: u64) -> String {
    let seconds = delta_ms / 1000;
    if seconds < 60 {
        crate::i18n::text("just now")
    } else if seconds < 3600 {
        rust_i18n::t!("ui.label.recent_minutes", p0 = (seconds / 60).to_string()).to_string()
    } else if seconds < 86_400 {
        rust_i18n::t!("ui.label.recent_hours", p0 = (seconds / 3600).to_string()).to_string()
    } else {
        rust_i18n::t!("ui.label.recent_days", p0 = (seconds / 86_400).to_string()).to_string()
    }
}

pub(super) fn mask_token(token: &str) -> String {
    if token.is_empty() {
        return "<token>".to_string();
    }
    let count = token.chars().count();
    let tail: String = token.chars().skip(count.saturating_sub(4)).collect();
    format!("…{tail}")
}

pub(super) fn card_head(theme: &Theme) -> gpui_kit::Div {
    div()
        .h(px(ui::CARD_TITLE_HEIGHT))
        .flex_none()
        .px(px(ui::BAND_INSET))
        .flex()
        .items_center()
        .gap(ui::space().sm)
        .border_b_1()
        .border_color(theme.hairline())
}

pub(super) fn head_title(title: impl AsRef<str>, theme: &Theme) -> gpui_kit::Div {
    div()
        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
        .text_color(theme.label)
        .child(crate::i18n::text(title))
}

pub(super) fn head_count(
    text: impl Into<SharedString>,
    theme: &Theme,
    typography: &Typography,
) -> gpui_kit::Div {
    div()
        .text_size(typography.small)
        .text_color(theme.tertiary)
        .child(crate::i18n::text(Into::<SharedString>::into(text)))
}

impl Workspace {
    pub(super) fn close_mcp_activity_detail(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.mcp.activity_detail_open = false;
        self.mcp.detail_find_open = false;
        self.close_host_find(super::message_host::Host::Mcp, window, cx);
        self.restore_focus = None;
        window.focus(&self.mcp.activity_focus, cx);
        cx.notify();
    }
    pub(super) fn record_mcp_call(
        &mut self,
        record: crate::mcp::bridge::ActivityRecord,
        cx: &mut Context<Self>,
    ) {
        let mut record = record;
        if record.id == 0 {
            record.id = self
                .mcp
                .activity
                .calls()
                .map(|call| call.id)
                .max()
                .unwrap_or(0)
                + 1;
        }
        if record
            .epoch
            .is_some_and(|epoch| epoch != self.project_epoch)
        {
            return;
        }
        self.mcp.activity.record(McpCall {
            at: crate::logger::now_ms(),
            id: record.id,
            arguments: record.arguments,
            output: record.output,
            failed: record.failed,
            elapsed: record.elapsed,
            client: record.client,
            tool: record.tool.into(),
            target: record.target.into(),
            result: record.result.into(),
            exchange_id: record.exchange_id,
        });
        if !self
            .mcp
            .activity
            .calls()
            .any(|call| Some(call.id) == self.mcp.selected_call)
        {
            self.mcp.selected_call = self.mcp.activity.calls().next().map(|call| call.id);
        }
        if self.mcp.page == McpPage::Activity {
            self.sync_mcp_detail(cx);
        }
        cx.notify();
    }
    pub(super) fn sync_mcp_detail(&mut self, cx: &mut Context<Self>) {
        self.mcp.http = false;
        let Some(call) = self
            .mcp
            .activity
            .calls()
            .find(|call| Some(call.id) == self.mcp.selected_call)
        else {
            return;
        };
        let input = serde_json::from_str::<serde_json::Value>(&call.arguments).unwrap_or_default();
        let output = call.output.as_deref().unwrap_or("Waiting for tool result…");
        let result = serde_json::from_str::<serde_json::Value>(output).ok();
        let content = result.as_ref().and_then(|value| value["content"].as_str());
        let part = result.as_ref().and_then(|value| value["part"].as_str());
        let request = input["request"]
            .as_str()
            .or_else(|| result.as_ref().and_then(|value| value["request"].as_str()))
            .or_else(|| (part == Some("request")).then_some(content).flatten());
        let response = result
            .as_ref()
            .and_then(|value| value["response"].as_str())
            .or_else(|| (part == Some("response")).then_some(content).flatten())
            .or_else(|| {
                part.is_none()
                    .then(|| {
                        call.exchange_id
                            .and_then(|id| self.log.get(id))
                            .map(|entry| entry.response.as_str())
                    })
                    .flatten()
            });
        let http = !self.mcp.activity_json
            && ((content.is_some() && matches!(part, Some("request" | "response")))
                || request.is_some_and(crate::inspect::is_http_message)
                || response.is_some_and(crate::inspect::is_http_message));
        let request = if http {
            request.unwrap_or("")
        } else {
            &call.arguments
        };
        let left = request.to_string();
        let right = response
            .filter(|_| http)
            .map(str::to_string)
            .unwrap_or_else(|| {
                result
                    .as_ref()
                    .and_then(|value| serde_json::to_string_pretty(value).ok())
                    .unwrap_or_else(|| output.to_string())
            });
        let right = if http && response.is_none() && matches!(part, Some("request" | "response")) {
            String::new()
        } else {
            right
        };
        let (left, right) = if http {
            self.mcp.http = true;
            self.mcp.detail_find_open = false;
            self.mcp.raw_request = left;
            self.mcp.raw_response = right;
            if self.mcp.raw_request.is_empty() && !self.mcp.raw_response.is_empty() {
                self.mcp.message.side = Pane::Response;
            }
            (
                super::message_host::Host::Mcp.render_view(
                    self.mcp.request_view,
                    Pane::Request,
                    &self.mcp.raw_request,
                ),
                super::message_host::Host::Mcp.render_view(
                    self.mcp.response_view,
                    Pane::Response,
                    &self.mcp.raw_response,
                ),
            )
        } else {
            (left, right)
        };
        self.mcp.detail_left.update(cx, |editor, cx| {
            if editor.text() != left {
                editor.set_text(left, cx);
            }
        });
        self.mcp.detail_right.update(cx, |editor, cx| {
            if editor.text() != right {
                editor.set_text(right, cx);
            }
        });
        if self.mcp.http {
            self.refresh_host_matches(super::message_host::Host::Mcp, cx);
        } else {
            self.refresh_mcp_matches(cx);
        }
    }
    /// Esc closes an open MCP popover; the app-wide Esc binding outranks the popover's own.
    pub(super) fn close_mcp_popovers(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.mcp.context_resources_open {
            return false;
        }
        self.mcp.context_resources_open = false;
        cx.notify();
        true
    }
    pub(super) fn render_mcp(
        &self,
        theme: &Theme,
        typography: &Typography,
        trigger: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let mut pages = ui::segmented_track(&theme);
        for page in McpPage::ALL {
            let index = page as usize;
            pages = pages.child(
                ui::segment(
                    ("mcp-page", index),
                    page.label(),
                    self.mcp.page == page,
                    &theme,
                    typography,
                    cx,
                )
                .debug_selector(move || format!("mcp-page-{index}"))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_mcp_page(page, cx))),
            );
        }
        let (listening, _) = self.mcp_status();
        let status = if self.mcp.error.is_some() {
            "ui.mcp.service_error"
        } else if listening {
            "ui.mcp.listening"
        } else if self.settings.mcp.enabled {
            "ui.mcp.not_listening"
        } else {
            "ui.mcp.stopped"
        };
        let compact_controls =
            self.mcp_content_width(window) < 800.0 * self.settings.appearance.text_size / 13.0;
        let status_label = rust_i18n::t!(status).to_string();
        let enable =
            if compact_controls {
                div()
                    .debug_selector(|| "mcp-enable".into())
                    .hint(ui::Tooltip::owned(status_label.clone().into()))
                    .child(
                        ui::switch(
                            "mcp-enable",
                            self.settings.mcp.enabled,
                            status_label,
                            &theme,
                        )
                        .on_click(cx.listener(
                            |this, enabled: &bool, _, cx| this.set_mcp_enabled(*enabled, cx),
                        )),
                    )
                    .into_any_element()
            } else {
                ui::labelled_switch(
                    "mcp-enable",
                    status_label,
                    self.settings.mcp.enabled,
                    true,
                    &theme,
                    typography,
                    cx.listener(|this, enabled: &bool, _, cx| this.set_mcp_enabled(*enabled, cx)),
                )
                .debug_selector(|| "mcp-enable".into())
                .into_any_element()
            };
        let controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(ui::space().sm)
            .child(enable)
            .when(self.mcp.page != McpPage::Settings, |bar| {
                bar.child(
                    ButtonStyle::Bordered
                        .button(
                            "mcp-open-connection",
                            rust_i18n::t!("ui.mcp.connect_agent").to_string(),
                            None,
                            true,
                            cx,
                        )
                        .debug_selector(|| "mcp-connection-toggle".into())
                        .on_click(cx.listener(|this, _, _, cx| this.open_mcp_connection(cx))),
                )
            });
        let body = match self.mcp.page {
            McpPage::Activity => {
                self.render_mcp_activity(self.settings.mcp.enabled, &theme, typography, window, cx)
            }
            McpPage::Context => self.render_agent_context(&theme, typography, window, cx),
            McpPage::Tools => self.render_tool_management(&theme, typography, window, cx),
            McpPage::Settings => self.render_mcp_settings(&theme, typography, trigger, window, cx),
        };
        self.hoist_top_bar(
            ui::action_bar(&theme)
                .debug_selector(|| "mcp-connection".into())
                .child(div().flex_none().child(pages))
                .child(ui::toolbar_spacer())
                .child(controls),
        );
        ui::page()
            .debug_selector(|| "mcp-page".into())
            .child(
                div()
                    .debug_selector(|| "mcp-content".into())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .gap(ui::space().md)
                    // The tools split brings its own inset, so it sits like the other lists.
                    .p(
                        if (self.mcp.page == McpPage::Tools
                            || (self.mcp.page == McpPage::Context && self.mcp.context_detail_open))
                            && !ui::master_detail_compact(
                                self.mcp_content_width(window),
                                typography,
                            )
                        {
                            px(0.0)
                        } else {
                            ui::space().md
                        },
                    )
                    // On Setup a taken port is already named, with its fix, beside the port
                    // field; the toolbar keeps the global state. Elsewhere this banner says it.
                    .children(
                        self.mcp
                            .error
                            .as_ref()
                            .filter(|_| {
                                !(self.mcp.page == McpPage::Settings && self.mcp.port_taken)
                            })
                            .map(|error| {
                                div()
                                    .debug_selector(|| "mcp-service-error".into())
                                    .text_size(typography.small)
                                    .text_color(theme.danger)
                                    .child(error.clone())
                            }),
                    )
                    .child(body)
                    .children(self.render_page_approvals(&theme, typography, window, cx)),
            )
            .into_any_element()
    }
    pub(super) fn open_mcp_connection(&mut self, cx: &mut Context<Self>) {
        self.choose_mcp_page(McpPage::Settings, cx);
        if self.mcp.page == McpPage::Settings {
            self.mcp.setup_page = McpSetupPage::Connection;
            cx.notify();
        }
    }
    pub(super) fn mcp_content_width(&self, window: &Window) -> f32 {
        let sidebar = self.sidebar_width(window);
        f32::from(window.viewport_size().width) - sidebar - ui::space().md.to_f64() as f32 * 2.0
    }
    pub(super) fn choose_mcp_page(&mut self, page: McpPage, cx: &mut Context<Self>) {
        if page != self.mcp.page
            && !self.guard_tool_navigation(super::tool_draft::ToolNavigation::Page(page), cx)
        {
            return;
        }
        if !self.save_context_note(cx) {
            return;
        }
        self.mcp.page = page;
        self.mcp.context_resources_open = false;
        if page == McpPage::Context {
            self.open_context_page(cx);
            self.mcp.context_detail_open = false;
        } else if page == McpPage::Activity {
            self.sync_mcp_detail(cx);
        }
        cx.notify();
    }
    /// Pending agent approvals float above every other tool, so a request waiting on you is
    /// never hidden behind the page you happen to be on.
    pub(super) fn render_approval_overlay(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if self.tool == super::MCP {
            return None;
        }
        let list = self.render_mcp_approvals(theme, typography, window, cx)?;
        let count = self.agent.pending.len();
        Some(
            div()
                .absolute()
                .right(ui::space().md)
                .bottom(px(self.status_bar_height()) + ui::space().md)
                .w(px(420.0))
                .max_w(px(f32::from(window.viewport_size().width) - 32.0))
                .child(
                    ui::menu_card(theme, typography)
                        .debug_selector(|| "approval-overlay".into())
                        .w_full()
                        .p(ui::space().md)
                        .gap(ui::space().sm)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(ui::space().sm)
                                .child(
                                    div()
                                        .flex_1()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .text_color(theme.label)
                                        .child(
                                            rust_i18n::t!(
                                                "ui.mcp.approvals_waiting",
                                                count = count.to_string()
                                            )
                                            .to_string(),
                                        ),
                                )
                                .child(
                                    ui::link_button(
                                        "approval-overlay-open",
                                        "Open MCP",
                                        theme,
                                        typography,
                                        cx,
                                    )
                                    .on_click(cx.listener(
                                        |this, _, _, cx| this.select_tool(super::MCP, cx),
                                    )),
                                ),
                        )
                        .child(list),
                )
                .into_any_element(),
        )
    }
    pub(super) fn render_mcp_approvals(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        if self.agent.pending.is_empty() {
            return None;
        }
        let theme = *theme;
        let mut list = div()
            .id("mcp-approval-list")
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .max_h(px(f32::from(window.viewport_size().height) * 0.6))
            .overflow_y_scroll();
        for approval in &self.agent.pending {
            let id = approval.id;
            let detail = if let Some(preview) = &approval.preview {
                ui::editor_field(preview, window, &theme, cx)
                    .h(preview_height(preview, 8, cx))
                    .into_any_element()
            } else {
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(approval.detail.clone())
                    .into_any_element()
            };
            list = list.child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(ui::space().sm)
                    .p(ui::space().sm)
                    .border_1()
                    .border_color(theme.hairline())
                    .rounded(theme.radius_compact)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(ui::space().sm)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(typography.small)
                                    .text_color(theme.label)
                                    .child(format!(
                                        "{} · {}",
                                        approval.client,
                                        crate::i18n::text(approval.capability.label())
                                    )),
                            )
                            .child(
                                ButtonStyle::Bordered
                                    .small_button(
                                        SharedString::from(format!("reject-{id}")),
                                        "Reject",
                                        None,
                                        true,
                                        cx,
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.resolve_approval(id, false, cx);
                                        window.focus(&this.focus_handle, cx);
                                    })),
                            )
                            .child(
                                ButtonStyle::Filled
                                    .small_button(
                                        SharedString::from(format!("approve-{id}")),
                                        "Allow",
                                        None,
                                        true,
                                        cx,
                                    )
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.resolve_approval(id, true, cx);
                                        window.focus(&this.focus_handle, cx);
                                    })),
                            ),
                    )
                    .children(approval.summary.iter().map(|line| {
                        div()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(line.clone())
                    }))
                    .children(approval.command_preview.as_ref().map(|preview| {
                        ui::editor_field(preview, window, &theme, cx)
                            .h(preview_height(preview, 4, cx))
                    }))
                    .when(
                        !approval.summary.is_empty() && approval.preview.is_some(),
                        |row| {
                            row.child(
                                div().flex().child(
                                    ui::toggle(
                                        SharedString::from(format!("approval-details-{id}")),
                                        "Full JSON",
                                        Some(if approval.details_open {
                                            Icon::ChevronUp
                                        } else {
                                            Icon::ChevronDown
                                        }),
                                        approval.details_open,
                                        ControlSize::Medium,
                                        &theme,
                                        typography,
                                        cx,
                                    )
                                    .debug_selector(move || format!("approval-details-{id}"))
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            if let Some(approval) = this
                                                .agent
                                                .pending
                                                .iter_mut()
                                                .find(|approval| approval.id == id)
                                            {
                                                approval.details_open = !approval.details_open;
                                                if !approval.details_open {
                                                    window.focus(&this.focus_handle, cx);
                                                }
                                            }
                                            cx.notify();
                                        },
                                    )),
                                ),
                            )
                        },
                    )
                    .when(approval.details_open, |row| row.child(detail)),
            );
        }
        Some(list.into_any_element())
    }
    /// On the MCP page the approvals float over its content on the same popup surface as the
    /// overlay other tools show, inset from the content's edges rather than over its cards.
    fn render_page_approvals(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let list = self.render_mcp_approvals(theme, typography, window, cx)?;
        Some(
            // The content pads md around its panel; one more md keeps the card inside that
            // panel's corner rather than sitting on its border.
            div()
                .absolute()
                .bottom(ui::space().md * 2.0)
                .right(ui::space().md * 2.0)
                .w(px(self.mcp_content_width(window).min(520.0)))
                .child(
                    ui::menu_card(theme, typography)
                        .debug_selector(|| "mcp-approvals".into())
                        .w_full()
                        .p(ui::space().md)
                        .gap(ui::space().sm)
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(ui::space().sm)
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(theme.label)
                                .child(crate::i18n::text("Awaiting approval"))
                                .child(
                                    div()
                                        .font_weight(gpui_kit::FontWeight::NORMAL)
                                        .text_size(typography.small)
                                        .text_color(theme.secondary)
                                        .child(self.pending_approvals().to_string()),
                                ),
                        )
                        .child(list),
                )
                .into_any_element(),
        )
    }
    fn render_mcp_activity(
        &self,
        enabled: bool,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let matched = self
            .mcp
            .activity
            .calls()
            .filter(|call| self.mcp_call_matches(call, cx))
            .count();
        let mut rows = ui::focusable_list("mcp-activity-scroll", &self.mcp.activity_focus, &theme)
            .debug_selector(|| "mcp-activity-scroll".into())
            .track_scroll(&self.mcp.activity_scroll)
            .key_context("ReconList")
            .on_action(cx.listener(|this, _: &ListUp, window, cx| {
                this.move_list_selection(list_navigation::ListKind::Activity, -1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDown, window, cx| {
                this.move_list_selection(list_navigation::ListKind::Activity, 1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListOpen, window, cx| {
                this.open_list_selection(list_navigation::ListKind::Activity, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDelete, window, cx| {
                this.delete_list_selection(list_navigation::ListKind::Activity, window, cx)
            }))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        let room = self.mcp_content_width(window);
        let scale = f32::from(typography.ui_size) / 13.0;
        let tool_width = (room * 0.28)
            .clamp(142.0 * scale, 280.0 * scale)
            .min((room - 84.0 - 92.0 - ui::BAND_INSET * 2.0 - 240.0).max(100.0));
        for (index, call) in self
            .mcp
            .activity
            .calls()
            .enumerate()
            .filter(|(_, call)| self.mcp_call_matches(call, cx))
        {
            let id = call.id;
            let selected = self.mcp.selected_call == Some(id);
            let row = ui::collection_table_row(
                div().id(("mcp-row", id)).w_full().px(px(ui::BAND_INSET)),
                selected,
                Some(&self.mcp.activity_focus),
                window,
                cx,
                &theme,
            )
            .text_size(typography.small)
            .child(
                ui::table_cell(Some(84.0), false)
                    .id(("mcp-activity-time-cell", id))
                    .debug_selector(move || format!("mcp-activity-time-cell-{index}"))
                    .font_family(typography.ui.clone())
                    .text_color(theme.secondary)
                    .child(
                        div()
                            .id(("mcp-activity-time", id))
                            .debug_selector(move || format!("mcp-activity-time-{index}"))
                            .whitespace_nowrap()
                            .text_size(typography.small)
                            .child(crate::logger::local_clock(call.at)),
                    ),
            )
            .child(
                ui::table_cell(Some(tool_width), false)
                    .debug_selector(move || format!("mcp-activity-tool-cell-{index}"))
                    .font_family(typography.ui.clone())
                    .child(
                        div()
                            .debug_selector(move || format!("mcp-activity-tool-{index}"))
                            .child(ui::TruncatedLabel::new(
                                ("mcp-tool-label", id),
                                call.tool.clone(),
                            )),
                    ),
            )
            .child(
                ui::table_cell(None, false)
                    .debug_selector(move || format!("mcp-activity-arguments-{index}"))
                    .font_family(typography.ui.clone())
                    .text_color(theme.secondary)
                    .child(ui::TruncatedLabel::new(
                        ("mcp-target-label", id),
                        call.target.clone(),
                    )),
            )
            .child(
                ui::table_cell(Some(92.0), false)
                    .text_color(if call.failed {
                        theme.danger
                    } else {
                        theme.secondary
                    })
                    .child(ui::TruncatedLabel::new(
                        ("mcp-result-label", id),
                        call.result.clone(),
                    )),
            );
            rows = rows.child(
                ui::collection_table_row_button(
                    ("mcp-call", id),
                    row,
                    self.mcp.selected_call == Some(id),
                    &self.mcp.activity_focus,
                    window,
                    cx,
                    &theme,
                )
                .debug_selector(move || format!("mcp-activity-{index}"))
                .accessibility_label(format!("{}: {}", call.tool, call.result))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.mcp.activity_detail_open = true;
                    if this.mcp.selected_call != Some(id) {
                        this.mcp.detail_tab = 1;
                    }
                    this.mcp.selected_call = Some(id);
                    this.mcp.activity_json = false;
                    this.mcp.message.side = Pane::Request;
                    this.sync_mcp_detail(cx);
                    if this.mcp_content_width(window) < 900.0 {
                        this.restore_focus = Some(if this.mcp.http || this.mcp.detail_tab == 0 {
                            this.mcp.detail_left.read(cx).focus_handle.clone()
                        } else {
                            this.mcp.detail_right.read(cx).focus_handle.clone()
                        });
                    } else {
                        window.focus(&this.mcp.activity_focus, cx);
                    }
                    cx.notify();
                })),
            );
        }
        let compact = self.mcp_content_width(window) < 900.0;
        let selected = self
            .mcp
            .activity
            .calls()
            .find(|call| Some(call.id) == self.mcp.selected_call)
            .filter(|_| self.mcp.activity_detail_open);
        let mut card =
            ui::card(&theme)
                .flex_1()
                .min_h_0()
                .when(!compact || selected.is_none(), |card| {
                    // The page switch above already says Activity; the card heads with its count.
                    card.child(card_head(&theme).child(head_count(
                        super::result_count(matched, self.mcp.activity.calls().len()),
                        &theme,
                        typography,
                    )))
                });
        if self.mcp.activity.is_empty() {
            // With the server off, the next step is right where the eye lands.
            return card
                .child(
                    ui::empty_state(
                        if enabled {
                            "No calls yet"
                        } else {
                            "Server is off"
                        },
                        "Tool calls and their results appear here.",
                        Icon::Plug,
                        &theme,
                        typography,
                    )
                    // The same filled next step, spaced the same, as Intercept's empty board.
                    .when(!enabled, |empty| {
                        empty.child(
                            div().mt(ui::space().sm).child(
                                ButtonStyle::Filled
                                    .button("mcp-empty-start", "Start server", None, true, cx)
                                    .debug_selector(|| "mcp-empty-start".into())
                                    .on_click(
                                        cx.listener(|this, _, _, cx| {
                                            this.set_mcp_enabled(true, cx)
                                        }),
                                    ),
                            ),
                        )
                    }),
                )
                .into_any_element();
        }
        let list = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .child(
                ui::table_head(&theme, typography)
                    .px(px(ui::BAND_INSET))
                    .child(ui::table_cell(Some(84.0), false).child(crate::i18n::text("Time")))
                    .child(ui::table_cell(Some(tool_width), false).child(crate::i18n::text("Tool")))
                    .child(ui::table_cell(None, false).child(crate::i18n::text("Arguments")))
                    .child(ui::table_cell(Some(92.0), false).child(crate::i18n::text("Result"))),
            )
            .child(if matched == 0 {
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .debug_selector(|| "mcp-activity-no-matches".into())
                    .child(ui::empty_state(
                        rust_i18n::t!("ui.mcp.no_matches"),
                        rust_i18n::t!("ui.mcp.no_matches_detail"),
                        Icon::Search,
                        &theme,
                        typography,
                    ))
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .justify_center()
                            .pb(ui::space().sm)
                            .child(
                                ButtonStyle::Bordered
                                    .button("mcp-clear-filters", "Clear filters", None, true, cx)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.mcp.failed_only = false;
                                        this.mcp
                                            .activity_tool
                                            .update(cx, |editor, cx| editor.set_text("", cx));
                                        this.mcp
                                            .activity_search
                                            .update(cx, |editor, cx| editor.set_text("", cx));
                                        window.focus(&this.mcp.activity_focus, cx);
                                        cx.notify();
                                    })),
                            ),
                    )
                    .into_any_element()
            } else {
                rows.into_any_element()
            });
        if !compact || selected.is_none() {
            card = card.child(self.render_mcp_activity_filters(&theme, typography, window, cx));
        }
        if let Some(call) = selected {
            let http = self.mcp.http;
            let detail = div()
                .size_full()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .when(!compact, |header| header.border_t_1())
                        .border_color(theme.hairline())
                        .child(
                            card_head(&theme)
                                .debug_selector(|| "mcp-activity-detail".into())
                                .child(
                                    head_title(call.tool.clone(), &theme)
                                        .font_family(typography.ui.clone())
                                        .flex_none(),
                                )
                                .child(
                                    head_count(
                                        format!(
                                            "{}{}",
                                            call.client,
                                            call.elapsed
                                                .map(|ms| format!(" · {ms} ms"))
                                                .unwrap_or_default()
                                        ),
                                        &theme,
                                        typography,
                                    )
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                                )
                                .when(http || self.mcp.activity_json, |header| {
                                    header.child(
                                        ui::toggle(
                                            "mcp-activity-json",
                                            "JSON",
                                            None,
                                            self.mcp.activity_json,
                                            ControlSize::Medium,
                                            &theme,
                                            typography,
                                            cx,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.mcp.activity_json = !this.mcp.activity_json;
                                                this.sync_mcp_detail(cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                })
                                .when(!compact, |header| {
                                    header.child(
                                        ui::icon_button(
                                            "mcp-activity-reset-layout",
                                            Icon::Undo,
                                            false,
                                            &theme,
                                        )
                                        .hint(ui::Tooltip::owned(
                                            rust_i18n::t!("ui.layout.reset").to_string().into(),
                                        ))
                                        .accessibility_label(
                                            rust_i18n::t!("ui.layout.reset").to_string(),
                                        )
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.mcp.activity_split.update(cx, |state, cx| {
                                                    state.resize_panel(0, px(192.0), window, cx)
                                                });
                                                this.settings.window.mcp_activity_list_height =
                                                    Some(192.0);
                                                this.schedule_save(cx);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    ui::icon_button(
                                        "mcp-activity-close",
                                        Icon::Close,
                                        false,
                                        &theme,
                                    )
                                    .debug_selector(|| "mcp-activity-close".into())
                                    .named("Close", Some("⎋"))
                                    .on_click(cx.listener(
                                        |this, _, window, cx| {
                                            this.close_mcp_activity_detail(window, cx)
                                        },
                                    )),
                                ),
                        ),
                )
                .children(self.mcp_activity_result_note(call, &theme, typography))
                .child(self.render_mcp_messages(
                    if http {
                        ["Request", "Response"]
                    } else {
                        ["Arguments", "Result"]
                    },
                    compact,
                    &theme,
                    typography,
                    window,
                    cx,
                ));
            card = card.child(if compact {
                detail.into_any_element()
            } else {
                use gpui_kit::component::{resizable_panel, v_resizable};
                v_resizable("mcp-activity-split")
                    .with_state(&self.mcp.activity_split)
                    .with_handle_appearance(ui::split_handle(&theme))
                    .child(
                        resizable_panel()
                            .size(px(self
                                .settings
                                .window
                                .mcp_activity_list_height
                                .unwrap_or(192.0)))
                            .size_range(px(96.0)..px(4000.0))
                            .child(list),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(160.0)..px(4000.0))
                            .child(detail),
                    )
                    .into_any_element()
            });
        } else {
            card = card.child(list);
        }
        card.into_any_element()
    }
}
/// The red note beside the port box, only for a port that cannot be bound.
pub(super) fn port_notice(error: Option<&SharedString>, port_taken: bool) -> Option<SharedString> {
    match (error, port_taken) {
        (Some(error), true) => Some(
            rust_i18n::t!("ui.label.try_another", error = (error).to_string())
                .to_string()
                .into(),
        ),
        _ => None,
    }
}
/// A preview box sized in whole lines: short text shows complete, and a longer one stops at
/// `max_lines` on a line boundary instead of cutting a line in half.
fn preview_height(
    preview: &gpui_kit::Entity<crate::editor::Editor>,
    max_lines: usize,
    cx: &gpui_kit::App,
) -> gpui_kit::Pixels {
    let editor = preview.read(cx);
    let lines = editor.text().lines().count().clamp(1, max_lines);
    editor.line_height * lines as f32 + px(12.0)
}
