use super::mcp_view::{
    ClientFormat, card_head, head_count, head_title, mask_token, port_notice, relative,
};
use super::*;
use crate::ui::{self, ButtonStyle, ControlSize, Named as _};
use gpui_kit::{IntoElement, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_mcp_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        trigger: &FocusHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let mut tabs = ui::segmented_track(theme);
        for (page, key, selector) in [
            (
                McpSetupPage::Connection,
                "ui.mcp.connection",
                "mcp-settings-connection",
            ),
            (
                McpSetupPage::Permissions,
                "ui.mcp.permissions",
                "mcp-settings-permissions",
            ),
        ] {
            tabs = tabs.child(
                ui::segment(
                    selector,
                    rust_i18n::t!(key).to_string(),
                    self.mcp.setup_page == page,
                    theme,
                    typography,
                    cx,
                )
                .debug_selector(move || selector.into())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.mcp.setup_page = page;
                    cx.notify();
                })),
            );
        }
        let body = match self.mcp.setup_page {
            McpSetupPage::Connection => div()
                .flex()
                .flex_col()
                .gap(ui::space().md)
                .child(self.render_mcp_connection_settings(theme, typography, trigger, window, cx))
                .child(self.render_mcp_agents(theme, typography))
                .into_any_element(),
            McpSetupPage::Permissions => self.render_mcp_guardrails(theme, typography, window, cx),
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(ui::space().md)
            .child(div().flex_none().flex().child(tabs))
            .child(
                div()
                    .id("mcp-settings-scroll")
                    .debug_selector(|| "mcp-controls".into())
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_y_scroll()
                    .child(div().w_full().min_w_0().child(body)),
            )
            .into_any_element()
    }
    fn render_mcp_connection_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        trigger: &FocusHandle,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let token = self.settings.mcp.token.clone();
        let has_token = !token.is_empty();
        let endpoint = format!("http://127.0.0.1:{}/mcp", self.settings.mcp.port);
        let value = |id: &'static str, text: String| {
            div()
                .id(id)
                .debug_selector(move || id.into())
                .flex_1()
                .min_w_0()
                .h(px(ControlSize::Medium.height()))
                // An action inside the box is the small control, inset like the filter clear
                // buttons, so it never touches the box's edges.
                .pl(ui::space().sm)
                .pr(ui::space().xs)
                .flex()
                .items_center()
                .gap(ui::space().sm)
                .rounded(theme.radius_compact)
                .bg(theme.track)
                .font_family(typography.mono.clone())
                .text_size(typography.mono_size)
                .child(div().flex_1().min_w_0().truncate().child(text))
        };
        let label = |key: &'static str| {
            div()
                .w(gpui_kit::rems(7.0))
                .flex_none()
                .text_color(theme.secondary)
                .child(rust_i18n::t!(key).to_string())
        };
        let row = || div().flex().items_center().gap(ui::space().sm);
        let copy_endpoint = endpoint.clone();
        let endpoint_row = row().child(label("ui.mcp.endpoint")).child(
            value("mcp-endpoint", endpoint).child(
                ui::micro_button("mcp-copy-endpoint", Icon::Copy, theme)
                    .named("Copy the endpoint", None)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                            copy_endpoint.clone(),
                        ));
                        this.notify_user("Endpoint copied", cx);
                    })),
            ),
        );
        let copy_token = token.clone();
        let token_row = row()
            .child(label("ui.mcp.token"))
            .child(
                value(
                    "mcp-token",
                    if has_token {
                        mask_token(&token)
                    } else {
                        rust_i18n::t!("ui.mcp.no_token").to_string()
                    },
                )
                .when(has_token, |value| {
                    value.child(
                        ui::micro_button("mcp-copy-token", Icon::Copy, theme)
                            .named("Copy the token", None)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    copy_token.clone(),
                                ));
                                this.notify_user("Token copied", cx);
                            })),
                    )
                }),
            )
            .child(
                ButtonStyle::Bordered
                    .button("mcp-regenerate", "Rotate", None, has_token, cx)
                    .hinted(
                        "Replace the token; every configured client must update",
                        None,
                    )
                    .debug_selector(|| "mcp-regenerate".into())
                    .on_click(cx.listener(|this, _, _, cx| this.confirm_regenerate_mcp_token(cx))),
            );
        let port = &self.settings_form.mcp_port_field;
        let port_row = row()
            .child(label("ui.mcp.port"))
            .child(
                ui::checked_field(
                    port.read(cx).focus_handle.is_focused(window),
                    self.mcp.port_taken,
                    theme,
                )
                .debug_selector(|| "mcp-port-field".into())
                .w(gpui_kit::rems(6.0))
                .child(port.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(rust_i18n::t!("ui.mcp.loopback").to_string()),
            );
        ui::card(theme)
            .flex_none()
            .child(
                card_head(theme).child(head_title(&rust_i18n::t!("ui.mcp.connect_agent"), theme)),
            )
            .child(
                div()
                    .id("mcp-bar")
                    .debug_selector(|| "mcp-bar".into())
                    .track_focus(trigger)
                    .tab_group()
                    .flex()
                    .flex_col()
                    .gap(ui::space().md)
                    .p(ui::space().md)
                    .child(port_row)
                    .children(
                        port_notice(self.mcp.error.as_ref(), self.mcp.port_taken).map(|error| {
                            div()
                                .debug_selector(|| "mcp-port-error".into())
                                .text_size(typography.small)
                                .text_color(theme.danger)
                                .child(error)
                        }),
                    )
                    .child(endpoint_row)
                    .child(token_row),
            )
            .child(self.render_mcp_client_setup(theme, typography, cx))
            .into_any_element()
    }
    fn render_mcp_client_setup(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let endpoint = format!("http://127.0.0.1:{}/mcp", self.settings.mcp.port);
        let token = &self.settings.mcp.token;
        let has_token = !token.is_empty();
        let display = self
            .mcp
            .client_format
            .snippet(&endpoint, &mask_token(token));
        let copy = self.mcp.client_format.snippet(&endpoint, token);
        let mut formats = ui::segmented_track(theme).debug_selector(|| "mcp-format".into());
        for (index, (format, label)) in ClientFormat::ALL.into_iter().enumerate() {
            formats = formats.child(
                ui::segment(
                    ("mcp-format", index),
                    label,
                    self.mcp.client_format == format,
                    theme,
                    typography,
                    cx,
                )
                .debug_selector(move || format!("mcp-format-{index}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.mcp.client_format = format;
                    cx.notify();
                })),
            );
        }
        div()
            .debug_selector(|| "mcp-client-content".into())
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .border_t_1()
            .border_color(theme.hairline())
            .p(ui::space().md)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(div().flex_none().child(formats))
                    .child(div().flex_1())
                    .child(
                        ButtonStyle::Bordered
                            .button(
                                "mcp-copy-snippet",
                                rust_i18n::t!("ui.mcp.copy_configuration").to_string(),
                                Some(Icon::Copy),
                                has_token,
                                cx,
                            )
                            .debug_selector(|| "mcp-copy-snippet".into())
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(
                                    copy.clone(),
                                ));
                                this.notify_user(
                                    rust_i18n::t!("ui.mcp.configuration_copied").to_string(),
                                    cx,
                                );
                            })),
                    ),
            )
            .child(
                ui::code_block(theme, typography)
                    .id("mcp-snippet")
                    .debug_selector(|| "mcp-snippet".into())
                    .max_h(gpui_kit::rems(16.0))
                    .overflow_y_scroll()
                    .text_size(typography.small)
                    .child(display),
            )
            .child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(
                        rust_i18n::t!(if has_token {
                            "ui.mcp.configuration_help"
                        } else {
                            "ui.mcp.enable_for_token"
                        })
                        .to_string(),
                    ),
            )
            .into_any_element()
    }

    fn render_mcp_guardrails(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let rails = self.guardrails();
        let stance_row = |capability: crate::guard::Capability,
                          current: crate::guard::Stance,
                          cx: &mut Context<Self>| {
            let mut track = ui::segmented_track(&theme);
            for (stance, label) in crate::guard::Stance::ALL {
                let id = format!("guard-{}-{label}", capability.label());
                track = track.child(
                    ui::segment(
                        SharedString::from(id.clone()),
                        label,
                        stance == current,
                        &theme,
                        typography,
                        cx,
                    )
                    .debug_selector(move || id.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_guardrail_stance(capability, stance, cx)
                    })),
                );
            }
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(ui::space().xs)
                .child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .flex_1()
                        .min_w_0()
                        .child(crate::i18n::text(capability.label())),
                )
                .child(track)
        };
        let scope_on = rails.enforce_scope;
        let limits = rust_i18n::t!(
            "ui.label.batch_usage",
            p0 = (self.agent_rate_last_minute()).to_string()
        )
        .to_string();
        let mut limit_fields = div().flex().flex_col().gap(ui::space().sm);
        for (label, selector, editor) in [
            ("Batch limit", "guard-batch-limit", &self.mcp.batch_limit),
            (
                "Requests / minute",
                "guard-rate-limit",
                &self.mcp.rate_limit,
            ),
        ] {
            limit_fields = limit_fields.child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .flex_1()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(crate::i18n::text(label)),
                    )
                    .child(
                        ui::checked_field(
                            editor.read(cx).focus_handle.is_focused(window),
                            self.mcp.limits_error.is_some(),
                            &theme,
                        )
                        .w(gpui_kit::rems(5.0))
                        .debug_selector(move || selector.into())
                        .child(editor.clone()),
                    ),
            );
        }
        limit_fields = limit_fields.child(
            div()
                .flex()
                .items_center()
                .gap(ui::space().sm)
                .child(
                    ButtonStyle::Bordered
                        .button("guard-save-limits", "Apply limits", None, true, cx)
                        .debug_selector(|| "guard-save-limits".into())
                        .on_click(cx.listener(|this, _, _, cx| this.apply_agent_limits(cx))),
                )
                .children(self.mcp.limits_error.as_ref().map(|error| {
                    div()
                        .text_size(typography.small)
                        .text_color(theme.danger)
                        .child(error.clone())
                })),
        );
        ui::card(&theme)
            .flex_none()
            .child(
                card_head(&theme)
                    .child(head_title("Guardrails", &theme))
                    .child(head_count(self.current_project.name(), &theme, typography)),
            )
            .child(
                div()
                    .p(px(ui::BAND_INSET))
                    .flex()
                    .flex_col()
                    .gap(ui::space().sm)
                    .child(stance_row(
                        crate::guard::Capability::SendRequest,
                        rails.send,
                        cx,
                    ))
                    .child(stance_row(
                        crate::guard::Capability::Modify,
                        rails.modify,
                        cx,
                    ))
                    .child(stance_row(
                        crate::guard::Capability::Control,
                        rails.control,
                        cx,
                    ))
                    .child(stance_row(
                        crate::guard::Capability::LocalTool,
                        rails.local_tools,
                        cx,
                    ))
                    .child(stance_row(
                        crate::guard::Capability::ManageTools,
                        rails.manage_tools,
                        cx,
                    ))
                    // The same row as the stances above: secondary label left, control right.
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(ui::space().xs)
                            .child(
                                div()
                                    .text_size(typography.small)
                                    .text_color(theme.secondary)
                                    .child(crate::i18n::text("Require in-scope targets")),
                            )
                            .child(
                                div()
                                    .id("guard-enforce-scope")
                                    .debug_selector(|| "guard-enforce-scope".into())
                                    .child(
                                        ui::switch(
                                            "guard-enforce-scope-switch",
                                            scope_on,
                                            crate::i18n::text("Require in-scope targets"),
                                            &theme,
                                        )
                                        .on_click(
                                            cx.listener(move |this, wanted: &bool, _, cx| {
                                                this.set_enforce_scope(*wanted, cx)
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(limit_fields)
                    .child(
                        div()
                            .text_size(typography.small)
                            .text_color(theme.tertiary)
                            .child(limits),
                    ),
            )
            .into_any_element()
    }
    fn render_mcp_agents(&self, theme: &Theme, typography: &Typography) -> gpui_kit::AnyElement {
        let theme = *theme;
        let now = crate::logger::now_ms();
        let mut agents: Vec<(String, usize, u64)> = Vec::new();
        for call in self.mcp.activity.calls() {
            if let Some(agent) = agents.iter_mut().find(|agent| agent.0 == call.client) {
                agent.1 += 1;
            } else {
                agents.push((call.client.clone(), 1, call.at));
            }
        }
        let head = card_head(&theme)
            .child(head_title(&rust_i18n::t!("ui.mcp.recent_clients"), &theme))
            .child(head_count(agents.len().to_string(), &theme, typography));
        let body = if agents.is_empty() {
            div()
                .p(px(ui::BAND_INSET))
                .text_size(typography.small)
                .text_color(theme.tertiary)
                .child(rust_i18n::t!("ui.mcp.no_client_calls").to_string())
                .into_any_element()
        } else {
            let mut list = div().flex().flex_col();
            for (index, (name, count, last)) in agents.into_iter().enumerate() {
                let meta = rust_i18n::t!(
                    "ui.mcp.client_last_call",
                    count = count,
                    time = relative(now.saturating_sub(last))
                )
                .to_string();
                list = list.child(
                    div()
                        .min_h(px(ui::CARD_TITLE_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(ui::space().sm)
                        .px(px(ui::BAND_INSET))
                        .text_size(typography.small)
                        .when(index > 0, |row| {
                            row.border_t_1().border_color(theme.hairline())
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(gpui_kit::FontWeight::MEDIUM)
                                .text_color(theme.label)
                                .child(name),
                        )
                        .child(div().flex_none().text_color(theme.secondary).child(meta)),
                );
            }
            list.into_any_element()
        };
        ui::card(&theme)
            .flex_none()
            .child(head)
            .child(body)
            .into_any_element()
    }
}
