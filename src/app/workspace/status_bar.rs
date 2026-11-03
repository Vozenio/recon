//! The window's status row: the notice or the response in view, and the Proxy and MCP state.
use super::message_area::Place;
use super::*;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Hint as _};
use gpui_kit::component::button::Button;
use gpui_kit::{Context, IntoElement, SharedString, div, prelude::*, px};

impl Workspace {
    /// The status line of the response currently on screen, for the status bar.
    pub(super) fn visible_response_facts(&self) -> Option<SharedString> {
        let place = if self.tool == REPEATER {
            Place::Repeater
        } else if let Some(which) = self.history_on_screen() {
            Place::History(which)
        } else if self.evidence_on_screen() {
            Place::Evidence
        } else if self.mcp_http_on_screen() {
            Place::Mcp
        } else if self.tool == Tool::Target && self.target_tables.detail.selected.is_some() {
            Place::Target
        } else {
            return None;
        };
        self.response_summary(place)
    }
    pub(super) fn response_summary(&self, place: Place) -> Option<SharedString> {
        if place == Place::Repeater {
            let tab = self.active_tab();
            if tab.running() || tab.raw_response.is_empty() {
                return None;
            }
            return Some(
                response_facts(
                    tab.status?,
                    reason_of(&tab.raw_response).unwrap_or(""),
                    &tab.meta,
                    &tab.notes,
                )
                .into(),
            );
        }
        let entry = match place {
            Place::History(which) => self.log.get(self.history(which).selected?),
            Place::Target => self.log.get(self.target_tables.detail.selected?),
            _ => None,
        };
        if let Some(entry) = entry {
            if entry.failed() || entry.response_dropped || entry.response.is_empty() {
                return None;
            }
            let meta = format!(
                "{} · {}",
                format_bytes(entry.bytes),
                format_millis(entry.millis as u128)
            );
            return Some(
                response_facts(
                    entry.status?,
                    reason_of(&entry.response).unwrap_or(""),
                    &meta,
                    &entry.notes,
                )
                .into(),
            );
        }
        // Saved evidence and MCP bodies carry no measured duration; never manufacture one.
        let raw = match place {
            Place::Evidence => &self.shown_evidence()?.response,
            Place::Mcp => &self.mcp.raw_response,
            _ => return None,
        };
        let status = status_of(raw)?;
        Some(
            response_facts(
                status,
                reason_of(raw).unwrap_or(""),
                &format_bytes(raw.len()),
                "",
            )
            .into(),
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub(super) fn status_pill(
        &self,
        id: &'static str,
        label: SharedString,
        colour: gpui_kit::Rgba,
        spoken: SharedString,
        tooltip: SharedString,
        section: SettingsSection,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Button {
        let typography = cx.global::<Typography>().clone();
        ui::status_pill(id, label, colour, spoken, tooltip, theme, &typography, cx)
            .debug_selector(move || id.into())
            .on_click(cx.listener(move |this, _, _, cx| this.show_settings(section, cx)))
    }
    pub(super) fn render_mcp_indicator(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let typography = cx.global::<Typography>().clone();
        // A server that failed to start is reported like a failed proxy: a red pill that opens
        // the page explaining it, rather than no pill at all.
        if self.mcp.server.is_none() {
            let error = self.mcp.error.as_ref()?;
            return Some(
                ui::status_pill(
                    "mcp-indicator",
                    "MCP",
                    theme.danger,
                    error.clone(),
                    SharedString::from(crate::i18n::text(
                        "The MCP server could not start — click to open MCP",
                    )),
                    theme,
                    &typography,
                    cx,
                )
                .debug_selector(|| "mcp-indicator".into())
                .on_click(cx.listener(|this, _, _, cx| this.select_tool(MCP, cx))),
            );
        }
        let waiting = self.pending_approvals();
        Some(
            ui::status_pill(
                "mcp-indicator",
                if waiting == 0 {
                    SharedString::from("MCP")
                } else {
                    SharedString::from(format!("MCP · {waiting}"))
                },
                if waiting == 0 {
                    theme.success
                } else {
                    theme.warning
                },
                "MCP server listening; an agent can drive the tools".into(),
                "An agent can drive the tools from this machine — click to open MCP".into(),
                theme,
                &typography,
                cx,
            )
            .debug_selector(|| "mcp-indicator".into())
            .on_click(cx.listener(|this, _, _, cx| this.select_tool(MCP, cx))),
        )
    }
    pub(super) fn render_proxy_indicator(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Option<Button> {
        let (listening, status) = self.proxy_status();
        if !listening && self.proxy.proxy_error.is_none() {
            return None;
        }
        let colour = if listening {
            theme.success
        } else {
            theme.danger
        };
        let held = self.held_count();
        let spoken: SharedString = match (listening, held) {
            (true, 0) => rust_i18n::t!("ui.hint.proxy_running", status = (status).to_string())
                .to_string()
                .into(),
            (true, held) => rust_i18n::t!(
                "ui.hint.proxy_holding",
                status = (status).to_string(),
                p0 = (items(held)).to_string()
            )
            .to_string()
            .into(),
            (false, _) => rust_i18n::t!("ui.hint.proxy_error", status = (status).to_string())
                .to_string()
                .into(),
        };
        Some(
            self.status_pill(
                "proxy-indicator",
                proxy_pill_label(held),
                colour,
                spoken.clone(),
                rust_i18n::t!("ui.hint.settings_link", spoken = (spoken).to_string())
                    .to_string()
                    .into(),
                SettingsSection::Proxy,
                theme,
                cx,
            ),
        )
    }
    /// A fixed global status lane keeps notices and service state clear of pane results.
    pub(super) fn status_bar_height(&self) -> f32 {
        ui::STATUS_CARD_HEIGHT
    }
    pub(super) fn render_status_bar(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let proxy = self.render_proxy_indicator(theme, cx);
        let mcp = self.render_mcp_indicator(theme, cx);
        let notice = self.visible_notice();
        let save_error = self.save_error.borrow().clone();
        // With nothing to announce, the bar shows the status of the response in view.
        let facts = if save_error.is_none() && notice.is_none() {
            self.visible_response_facts()
        } else {
            None
        };
        let message: SharedString = save_error.clone().unwrap_or_else(|| {
            notice
                .map(|notice| crate::i18n::text(&notice.message).into())
                .or_else(|| facts.clone())
                .unwrap_or_default()
        });
        let failed = save_error.is_some()
            || matches!(
                notice.map(|notice| notice.severity),
                Some(Severity::Failure)
            );
        let row = ui::status_bar(theme, typography)
            .debug_selector(|| "status-bar".into())
            .child(
                div()
                    .id("status-message")
                    .debug_selector(|| "status-message".into())
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(ui::space().xs)
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .text_color(if failed {
                        theme.danger
                    } else if facts.is_some() {
                        theme.secondary
                    } else {
                        theme.label
                    })
                    .aria_label(message.clone())
                    .when(!message.is_empty(), |row| {
                        row.hint(ui::Tooltip::owned(message.clone()))
                    })
                    .when(failed, |row| row.child(ui::status_dot(theme.danger, theme)))
                    .child({
                        let text = div()
                            .min_w_0()
                            .truncate()
                            .child(message.lines().next().unwrap_or_default().to_owned());
                        // A new notice fades in rather than replacing the old text in one frame.
                        if notice.is_some() {
                            ui::fade_in(
                                text,
                                ("status-notice", self.notice_serial as usize),
                                160,
                                cx.reduce_motion(),
                            )
                        } else {
                            text.into_any_element()
                        }
                    })
                    .when_some(
                        notice
                            .and_then(|notice| notice.open)
                            .filter(|_| save_error.is_none()),
                        |row, destination| {
                            row.child(
                                ui::link_button("notice-open", "Open", theme, typography, cx)
                                    .debug_selector(|| "notice-open".into())
                                    .flex_none()
                                    .hint(ui::Tooltip::owned(SharedString::from(
                                        rust_i18n::t!(
                                            "ui.action.open_tool",
                                            tool = crate::i18n::text(destination.label())
                                        )
                                        .to_string(),
                                    )))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_delivery(window, cx);
                                    })),
                            )
                        },
                    )
                    .when_some(
                        notice
                            .and_then(|notice| notice.reveal.clone())
                            .filter(|_| save_error.is_none()),
                        |row, path| {
                            row.child(
                                ui::link_button(
                                    "notice-reveal",
                                    if cfg!(target_os = "macos") {
                                        "Show in Finder"
                                    } else {
                                        "Show in folder"
                                    },
                                    theme,
                                    typography,
                                    cx,
                                )
                                .debug_selector(|| "notice-reveal".into())
                                .flex_none()
                                .on_click(move |_, _, cx| cx.reveal_path(&path)),
                            )
                        },
                    )
                    .when(
                        notice.is_some_and(|notice| notice.undo.is_some()) && save_error.is_none(),
                        |row| {
                            row.child(
                                ui::link_button("notice-undo", "Undo", theme, typography, cx)
                                    .debug_selector(|| "notice-undo".into())
                                    .flex_none()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.undo_notice(window, cx);
                                    })),
                            )
                        },
                    ),
            )
            .when(save_error.is_some(), |bar| {
                bar.child(
                    ButtonStyle::Bordered
                        .small_button("retry-workspace-save", "Retry save", None, true, cx)
                        .debug_selector(|| "retry-workspace-save".into())
                        .on_click(cx.listener(|this, _, _, cx| this.save_workspace(cx))),
                )
                .child(
                    ButtonStyle::Bordered
                        .small_button("workspace-save-details", "Details", None, true, cx)
                        .debug_selector(|| "workspace-save-details".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            use gpui_kit::component::WindowExt as _;
                            let error = this.save_error.borrow().clone().unwrap_or_default();
                            let theme = *cx.global::<Theme>();
                            let view = cx.entity().downgrade();
                            // The full message as plain text on the dialog's own inset, sized to
                            // what it says, with the two things to do next.
                            window.open_dialog(cx, move |dialog, _, cx| {
                                let retry = view.clone();
                                dialog
                                    .overlay(false)
                                    .title(crate::i18n::text("Workspace not saved"))
                                    .child(
                                        div()
                                            .debug_selector(|| "workspace-save-error-text".into())
                                            .max_h(gpui_kit::rems(16.0))
                                            .overflow_hidden()
                                            .text_color(theme.label)
                                            .child(error.clone()),
                                    )
                                    .footer(
                                        div()
                                            .flex()
                                            .justify_end()
                                            .gap(ui::space().sm)
                                            .child(
                                                ButtonStyle::Bordered
                                                    .button(
                                                        "workspace-save-details-close",
                                                        crate::i18n::text("Close"),
                                                        None,
                                                        true,
                                                        cx,
                                                    )
                                                    .on_click(|_, window, cx| {
                                                        window.close_dialog(cx)
                                                    }),
                                            )
                                            .child(
                                                ButtonStyle::Filled
                                                    .button(
                                                        "workspace-save-details-retry",
                                                        crate::i18n::text("Retry save"),
                                                        None,
                                                        true,
                                                        cx,
                                                    )
                                                    .on_click(move |_, window, cx| {
                                                        window.close_dialog(cx);
                                                        retry
                                                            .update(cx, |this, cx| {
                                                                this.save_workspace(cx)
                                                            })
                                                            .ok();
                                                    }),
                                            ),
                                    )
                            });
                        })),
                )
            })
            .child(div().flex_1().min_w(ui::space().md))
            .children(self.filter_complaint(cx).map(|complaint| {
                div()
                    .id("filter-complaint")
                    .debug_selector(|| "filter-complaint".into())
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(ui::space().xs)
                    .mr(ui::space().md)
                    .text_color(theme.secondary)
                    .aria_label(complaint.clone())
                    .hint(ui::Tooltip::owned(complaint.clone()))
                    .child(ui::status_dot(theme.warning, theme))
                    .child(div().min_w_0().truncate().child(complaint))
            }))
            .children(proxy)
            .children(mcp);
        // The status lane is the foot of the page card.
        div()
            .debug_selector(|| "status-card".into())
            .flex_none()
            .h(px(ui::STATUS_CARD_HEIGHT))
            .flex()
            .items_center()
            .bg(theme.elevated)
            // The card's own corners, so the foot's square fill stays inside its curve.
            .rounded_b(theme.radius_surface - px(1.0))
            .border_t_1()
            .border_color(theme.hairline())
            .child(row)
            .into_any_element()
    }
}
pub(super) fn response_facts(status: u16, reason: &str, meta: &str, notes: &str) -> String {
    let code = if reason.is_empty() {
        status.to_string()
    } else {
        format!("{status} {reason}")
    };
    [code.as_str(), meta, notes]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(super) fn proxy_pill_label(held: usize) -> SharedString {
    if held == 0 {
        "Proxy".into()
    } else {
        rust_i18n::t!("ui.label.proxy_held", p0 = (format_count(held)).to_string())
            .to_string()
            .into()
    }
}
