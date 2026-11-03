use super::mcp_view::McpCall;
use super::*;
use crate::ui::{self, ButtonStyle, ControlSize, Named as _};
use gpui_kit::{IntoElement, div, prelude::*, px};

impl Workspace {
    pub(super) fn mcp_activity_result_note(
        &self,
        call: &McpCall,
        theme: &Theme,
        typography: &Typography,
    ) -> Option<gpui_kit::Div> {
        let value: serde_json::Value = serde_json::from_str(call.output.as_deref()?).ok()?;
        let note = if call.failed {
            let message = value["message"]
                .as_str()
                .or_else(|| value["error"].as_str())?;
            let recovery = if value["action_completed"] == true {
                rust_i18n::t!("ui.mcp.completed_no_resend").to_string()
            } else {
                String::new()
            };
            format!(
                "{}{}{}",
                message,
                if recovery.is_empty() { "" } else { " · " },
                recovery
            )
        } else if call.tool.as_ref() == "get_exchange"
            && value["content"].is_string()
            && value["total_bytes"].is_number()
        {
            rust_i18n::t!(
                "ui.mcp.content_range",
                id = value["id"]
                    .as_u64()
                    .map(|id| id.to_string())
                    .unwrap_or_else(|| "—".into()),
                part = value["part"].as_str().unwrap_or("content"),
                offset = value["offset"].as_u64().unwrap_or(0).to_string(),
                end = (value["offset"].as_u64().unwrap_or(0)
                    + value["content"].as_str().unwrap_or_default().len() as u64)
                    .to_string(),
                total = value["total_bytes"].to_string(),
                remaining = if value["next_offset"].is_number() {
                    rust_i18n::t!("ui.mcp.more_content").to_string()
                } else {
                    String::new()
                },
            )
            .to_string()
        } else {
            return None;
        };
        Some(
            div()
                .debug_selector(|| "mcp-result-note".into())
                .flex_none()
                .px(ui::space().sm)
                .py(ui::space().xs)
                .text_size(typography.small)
                .text_color(if call.failed {
                    theme.danger
                } else {
                    theme.secondary
                })
                .child(note),
        )
    }
    pub(super) fn toggle_mcp_detail_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mcp.detail_find_open = !self.mcp.detail_find_open;
        if self.mcp.detail_find_open {
            cx.focus_view(&self.mcp.detail_search, window);
        } else {
            self.restore_focus = None;
            let editor = if self.mcp.detail_tab == 0 {
                &self.mcp.detail_left
            } else {
                &self.mcp.detail_right
            };
            window.focus(&editor.read(cx).focus_handle.clone(), cx);
        }
        cx.notify();
    }
    pub(super) fn refresh_tool_result_matches(&mut self, cx: &mut Context<Self>) {
        let form = &self.mcp.tools_ui;
        let query = form.result_search.read(cx).text();
        let matches = if query.is_empty() {
            Vec::new()
        } else {
            find_all(form.result.read(cx).text(), query, false, false)
        };
        super::search::replace_matches(&form.result, matches, true, cx);
        cx.notify();
    }
    pub(super) fn render_tool_result(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let form = &self.mcp.tools_ui;
        let result = form.result.clone();
        let wrap = result.clone();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .flex_1()
                            .text_color(theme.secondary)
                            .child(crate::i18n::text("Result")),
                    )
                    .child(
                        ui::toggle_button(
                            "tool-result-wrap",
                            crate::assets::Icon::Wrap,
                            result.read(cx).wrap,
                            &theme,
                        )
                        .named("Wrap long lines", None)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            wrap.update(cx, |editor, cx| editor.set_wrap(!editor.wrap, cx))
                        })),
                    ),
            )
            .child(ui::editor_field(&form.result_search, window, &theme, cx))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .flex_1()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(
                                rust_i18n::t!(
                                    "ui.label.matches_total",
                                    p0 = (form.result.read(cx).matches.len()).to_string()
                                )
                                .to_string(),
                            ),
                    )
                    .child(
                        ButtonStyle::Ghost
                            .button(
                                "tool-result-next",
                                "Next",
                                None,
                                !form.result.read(cx).matches.is_empty(),
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mcp.tools_ui.result.update(cx, |editor, cx| {
                                    if !editor.matches.is_empty() {
                                        let next = (editor.active_match.unwrap_or(0) + 1)
                                            % editor.matches.len();
                                        editor.active_match = Some(next);
                                        editor.reveal(editor.matches[next].start, cx);
                                    }
                                })
                            })),
                    ),
            )
            .child(
                ui::editor_field(&form.result, window, &theme, cx)
                    .debug_selector(|| "tool-result-content".into())
                    .h(gpui_kit::rems(10.0))
                    .on_mouse_down(
                        gpui_kit::MouseButton::Right,
                        cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_context_menu(event.position, MenuTarget::ToolResult, cx);
                        }),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn mcp_call_matches(&self, call: &McpCall, cx: &App) -> bool {
        let tool = self.mcp.activity_tool.read(cx).text().to_lowercase();
        let query = self.mcp.activity_search.read(cx).text().to_lowercase();
        (!self.mcp.failed_only || call.failed)
            && call.tool.to_lowercase().contains(&tool)
            && (query.is_empty()
                || [
                    &*call.tool,
                    &call.arguments,
                    call.output.as_deref().unwrap_or(""),
                    &*call.result,
                ]
                .iter()
                .any(|text| text.to_lowercase().contains(&query)))
    }
    pub(super) fn render_mcp_activity_filters(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .gap(ui::space().sm)
            .p(ui::space().sm)
            .child(
                ui::editor_pill(&self.mcp.activity_tool, window, theme, cx).w(gpui_kit::rems(10.0)),
            )
            .child(
                ui::editor_pill(&self.mcp.activity_search, window, theme, cx)
                    .flex_1()
                    .min_w(gpui_kit::rems(10.0)),
            )
            .child(
                ui::toggle(
                    "mcp-errors-only",
                    "Errors only",
                    None,
                    self.mcp.failed_only,
                    ControlSize::Medium,
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.mcp.failed_only = !this.mcp.failed_only;
                    cx.notify();
                })),
            )
            .into_any_element()
    }
    pub(super) fn refresh_mcp_matches(&mut self, cx: &mut Context<Self>) {
        let query = self.mcp.detail_search.read(cx).text().to_string();
        for editor in [&self.mcp.detail_left, &self.mcp.detail_right] {
            let matches = if query.is_empty() {
                Vec::new()
            } else {
                find_all(editor.read(cx).text(), &query, false, false)
            };
            if editor.read(cx).matches == matches {
                continue;
            }
            super::search::replace_matches(editor, matches, true, cx);
        }
        cx.notify();
    }
    pub(super) fn step_mcp_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        let editor = if self.mcp.detail_tab == 0 {
            &self.mcp.detail_left
        } else {
            &self.mcp.detail_right
        };
        super::search::step_matches(editor, delta, cx);
    }
    pub(super) fn mcp_http_on_screen(&self) -> bool {
        self.tool == MCP
            && matches!(self.mcp.page, McpPage::Activity | McpPage::Context)
            && match self.mcp.page {
                McpPage::Activity => self.mcp.activity_detail_open,
                McpPage::Context => self.mcp.context_detail_open,
                _ => false,
            }
            && self.mcp.http
    }
    pub(super) fn mcp_http_layout(&self, window: &Window) -> crate::settings::Layout {
        let (width, height) = self.mcp_http_room(window);
        super::message_area::drawn_layout(self.settings.window.layout, width, height)
    }
    fn mcp_http_room(&self, window: &Window) -> (f32, f32) {
        self.mcp
            .http_room
            .get()
            .map(|room| (f32::from(room.width), f32::from(room.height)))
            .unwrap_or((
                self.mcp_content_width(window) - ui::space().sm.to_f64() as f32 * 2.0,
                0.0,
            ))
    }
    fn render_mcp_http(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        use super::message_area::{
            MIN_CARD_HEIGHT, MessageArea, Place, REQUEST_MIN_WIDTH, RESPONSE_MIN_WIDTH, Split,
            divider_limits,
        };
        use super::message_host::Host;
        let card = |pane: Pane, window: &mut Window, cx: &mut Context<Self>| {
            let selector = if pane == Pane::Request {
                "mcp-call-arguments"
            } else {
                "mcp-call-result"
            };
            self.message_pane_card(
                Host::Mcp,
                pane,
                div()
                    .debug_selector(move || selector.into())
                    .size_full()
                    .child(
                        if (if pane == Pane::Request {
                            &self.mcp.raw_request
                        } else {
                            &self.mcp.raw_response
                        })
                        .is_empty()
                        {
                            ui::empty_state(
                                rust_i18n::t!(if pane == Pane::Request {
                                    "ui.evidence.no_request"
                                } else {
                                    "ui.evidence.no_response"
                                }),
                                rust_i18n::t!("ui.mcp.part_not_returned"),
                                Icon::Exchange,
                                theme,
                                typography,
                            )
                            .into_any_element()
                        } else {
                            self.host_editor(Host::Mcp, pane).into_any_element()
                        },
                    )
                    .on_mouse_down(
                        gpui_kit::MouseButton::Right,
                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_context_menu(
                                event.position,
                                MenuTarget::McpMessage(pane),
                                cx,
                            );
                        }),
                    )
                    .into_any_element(),
                theme,
                typography,
                window,
                cx,
            )
        };
        let (width, height) = self.mcp_http_room(window);
        let (floor, ceiling) = divider_limits(width, REQUEST_MIN_WIDTH, RESPONSE_MIN_WIDTH);
        let (top, bottom) = divider_limits(height, MIN_CARD_HEIGHT, MIN_CARD_HEIGHT);
        let column_size = (width / 2.0).clamp(floor, ceiling);
        let row_size = (height / 2.0).clamp(top, bottom);
        self.mcp
            .columns_hold
            .keep(&self.mcp.columns, column_size, width, window, cx);
        self.mcp
            .rows_hold
            .keep(&self.mcp.rows, row_size, height, window, cx);
        let area = MessageArea {
            width,
            place: Place::Mcp,
            request: card(Pane::Request, window, cx),
            response: card(Pane::Response, window, cx),
            columns: Split {
                state: self.mcp.columns.clone(),
                size: column_size,
                range: floor..ceiling,
                rest_min: RESPONSE_MIN_WIDTH,
            },
            rows: Split {
                state: self.mcp.rows.clone(),
                size: row_size,
                range: top..bottom,
                rest_min: MIN_CARD_HEIGHT,
            },
        };
        let room = self.mcp.http_room.clone();
        div()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .relative()
                    .size_full()
                    .child(self.render_message_area(area, theme, typography, cx))
                    .child(ui::anchor_probe(move |bounds, window, _| {
                        if room.get() != Some(bounds.size) {
                            room.set(Some(bounds.size));
                            window.refresh();
                        }
                    })),
            )
            .into_any_element()
    }
    pub(super) fn render_mcp_messages(
        &self,
        titles: [&'static str; 2],
        _compact: bool,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        if titles == ["Request", "Response"] {
            return self.render_mcp_http(theme, typography, window, cx);
        }
        // Tool output is a document; tabs give each part the full inspector width.
        let theme = *theme;
        let tabs = ui::segment_tabs(
            "mcp-message-tabs",
            self.mcp.detail_tab,
            ui::TabScale::View,
            &theme,
            typography,
        )
        .tab(titles[0], "mcp-message-tab-0")
        .tab(titles[1], "mcp-message-tab-1")
        .on_select(cx.listener(|this, index: &usize, _, cx| {
            this.mcp.detail_tab = *index;
            let editor = if *index == 0 {
                &this.mcp.detail_left
            } else {
                &this.mcp.detail_right
            };
            this.restore_focus = Some(editor.read(cx).focus_handle.clone());
            cx.notify();
        }));
        let selected_editor = if self.mcp.detail_tab == 0 {
            &self.mcp.detail_left
        } else {
            &self.mcp.detail_right
        };
        let count = selected_editor.read(cx).matches.len();
        let wrap_editor = selected_editor.clone();
        let toolbar = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .h(px(ui::BAND_HEIGHT))
            .px(ui::space().sm)
            .border_b_1()
            .border_color(theme.hairline())
            .child(tabs)
            .child(div().flex_1())
            .child(
                ui::icon_button(
                    "mcp-detail-find",
                    crate::assets::Icon::Search,
                    self.mcp.detail_find_open,
                    &theme,
                )
                .named("Find", Some("⌘F"))
                .on_click(
                    cx.listener(|this, _, window, cx| this.toggle_mcp_detail_find(window, cx)),
                ),
            )
            .child(
                ui::toggle_button(
                    "mcp-compact-wrap",
                    crate::assets::Icon::Wrap,
                    selected_editor.read(cx).wrap,
                    &theme,
                )
                .named("Wrap long lines", None)
                .on_click(cx.listener(move |_, _, _, cx| {
                    wrap_editor.update(cx, |editor, cx| editor.set_wrap(!editor.wrap, cx))
                })),
            );
        let search = self.mcp.detail_find_open.then(|| {
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(ui::space().sm)
                .px(ui::space().sm)
                .pb(ui::space().sm)
                .child(
                    ui::editor_field(&self.mcp.detail_search, window, &theme, cx)
                        .flex_1()
                        .min_w(gpui_kit::rems(8.0)),
                )
                .child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child(
                            rust_i18n::t!("ui.label.matches_count", count = (count).to_string())
                                .to_string(),
                        ),
                )
                .child(
                    ButtonStyle::Ghost
                        .button("mcp-find-prev", "Previous", None, count > 0, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.step_mcp_match(-1, cx))),
                )
                .child(
                    ButtonStyle::Ghost
                        .button("mcp-find-next", "Next", None, count > 0, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.step_mcp_match(1, cx))),
                )
        });
        let pane = if self.mcp.detail_tab == 0 {
            Pane::Request
        } else {
            Pane::Response
        };
        let selector = if pane == Pane::Request {
            "mcp-call-arguments"
        } else {
            "mcp-call-result"
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(search)
            .child(
                div()
                    .debug_selector(move || selector.into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(selected_editor.clone())
                    .on_mouse_down(
                        gpui_kit::MouseButton::Right,
                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_context_menu(
                                event.position,
                                MenuTarget::McpMessage(pane),
                                cx,
                            );
                        }),
                    ),
            )
            .into_any_element()
    }
}
