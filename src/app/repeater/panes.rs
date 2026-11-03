use super::message_area::{MessageCard, header_row, header_title, view_tabs};
use super::message_host::Host;
use super::*;
use crate::assets::Icon;
use crate::net::parse_request;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Hint as _, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    Animation, AnimationExt, Context, IntoElement, SharedString, Window, div, prelude::*, px,
};
impl Workspace {
    fn render_find_bar(
        &self,
        pane: Pane,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab = self.active_tab();
        let target = match pane {
            Pane::Request => tab.request_surface(),
            Pane::Response => tab.response.clone(),
        };
        let bar = FindBar {
            query: tab.find.query.clone(),
            current: target.read(cx).active_match,
            total: tab.find.count,
            case_sensitive: tab.find.case_sensitive,
            whole_word: tab.find.whole_word,
        };
        self.find_bar(bar, theme, typography, window, cx)
    }
    pub(super) fn find_bar(
        &self,
        bar: FindBar,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = *theme;
        let FindBar {
            query,
            current,
            total,
            case_sensitive,
            whole_word,
        } = bar;
        let focused = query.read(cx).focus_handle.is_focused(window);
        let counter = match current {
            Some(index) if total > 0 => format!("{} of {total}", index + 1),
            _ => "No results".to_string(),
        };
        div()
            .h(px(ui::BAND_HEIGHT))
            .flex_none()
            .px(px(ui::BAND_INSET))
            .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .bg(theme.toolbar())
            .border_b_1()
            .border_color(theme.hairline())
            .child(ui::icon(Icon::Search, ui::ICON_MEDIUM, theme.tertiary))
            .child(ui::field(focused, &theme).flex_1().min_w_0().child(query))
            .child(
                ui::toggle_chip("find-case", "Aa", case_sensitive, &theme, typography, cx)
                    .named("Match case", None)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_find_case(&ToggleFindCase, window, cx)
                    })),
            )
            .child(
                ui::toggle_chip("find-word", "W", whole_word, &theme, typography, cx)
                    .named("Whole words only", None)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_find_word(&ToggleFindWord, window, cx)
                    })),
            )
            .child(
                div()
                    .min_w(px(62.0))
                    .text_size(typography.small)
                    .text_color(if total == 0 {
                        theme.tertiary
                    } else {
                        theme.secondary
                    })
                    .child(counter),
            )
            .child(
                ui::icon_button("find-previous", Icon::ArrowUp, false, &theme)
                    .named("Previous match", Some("⌘⇧G"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.find_previous(&FindPrevious, window, cx)
                    })),
            )
            .child(
                ui::icon_button("find-next", Icon::ArrowDown, false, &theme)
                    .named("Next match", Some("⌘G"))
                    .on_click(
                        cx.listener(|this, _, window, cx| this.find_next(&FindNext, window, cx)),
                    ),
            )
            .child(
                ui::icon_button("find-close", Icon::Close, false, &theme)
                    .named("Close find", None)
                    .on_click(cx.listener(|this, _, window, cx| {
                        match this.history_on_screen() {
                            Some(which) => this.close_host_find(Host::History(which), window, cx),
                            None if this.mcp_http_on_screen() => {
                                this.close_host_find(Host::Mcp, window, cx)
                            }
                            None if this.evidence_on_screen() => {
                                this.close_host_find(Host::Evidence, window, cx)
                            }
                            None if this.intercept_on_screen() => this.close_held_find(window, cx),
                            None => this.close_find(window, cx),
                        };
                    })),
            )
    }
    fn render_view_switch(
        &self,
        pane: Pane,
        current: ResponseView,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let name = match pane {
            Pane::Request => "request-view",
            Pane::Response => "response-view",
        };
        view_tabs(
            name,
            current,
            |part| format!("{name}-{part}").into(),
            theme,
            cx,
            cx.listener(move |this, index: &usize, window, cx| {
                let view = ResponseView::ALL[*index].0;
                match pane {
                    Pane::Request => this.set_request_view(view, window, cx),
                    Pane::Response => this.set_view(view, cx),
                }
                let editor = this.message_editor(super::message_area::Place::Repeater, pane);
                cx.focus_view(&editor, window);
            }),
        )
    }
    fn request_problem(
        problem: String,
        theme: &Theme,
        typography: &Typography,
    ) -> gpui_kit::AnyElement {
        let shown = problem.lines().next().unwrap_or_default().to_string();
        div()
            .id("request-error")
            .debug_selector(|| "request-error".into())
            .min_w_0()
            .flex()
            .items_center()
            .gap(ui::space().xs)
            .text_size(typography.small)
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(theme.danger)
            .aria_label(SharedString::from(problem.clone()))
            .hint(ui::Tooltip::owned(problem.into()))
            .child(ui::status_dot(theme.danger, theme))
            .child(div().min_w_0().truncate().child(shown))
            .into_any_element()
    }
    fn pane_body(pane: Pane, body: impl IntoElement, cx: &mut Context<Self>) -> gpui_kit::Div {
        div().size_full().child(body).on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_context_menu(event.position, MenuTarget::Pane(pane), cx);
            }),
        )
    }
    /// Wrap and find for one pane, as every other message card offers them.
    fn pane_tools(
        &self,
        pane: Pane,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let tab = self.active_tab();
        let wrapped = match pane {
            Pane::Request => tab.request.read(cx).wrap,
            Pane::Response => tab.response.read(cx).wrap,
        };
        let finding = tab.find.open && tab.find.pane == pane;
        let (wrap_id, find_id, wrap_key, find_label) = match pane {
            Pane::Request => ("wrap-request", "find-request", "⌥⌘R", "Find in request"),
            Pane::Response => ("wrap-response", "find-response", "⌥⇧⌘R", "Find in response"),
        };
        vec![
            ui::toggle_button(wrap_id, Icon::Wrap, wrapped, theme)
                .debug_selector(move || wrap_id.into())
                .named(
                    if wrapped {
                        "Stop wrapping long lines"
                    } else {
                        "Wrap long lines"
                    },
                    Some(wrap_key),
                )
                .on_click(cx.listener(move |this, _, window, cx| match pane {
                    Pane::Request => this.toggle_request_wrap(&ToggleRequestWrap, window, cx),
                    Pane::Response => this.toggle_response_wrap(&ToggleResponseWrap, window, cx),
                }))
                .into_any_element(),
            ui::toggle_button(find_id, Icon::Search, finding, theme)
                .debug_selector(move || find_id.into())
                .named(if finding { "Close find" } else { find_label }, Some("⌘F"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if finding {
                        this.close_find(window, cx);
                    } else {
                        this.open_repeater_find(pane, window, cx);
                    }
                }))
                .into_any_element(),
        ]
    }
    pub(super) fn request_card(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MessageCard {
        let theme = *theme;
        let tab = self.active_tab();
        let surface = tab.request_surface();
        let show_find = tab.find.open && tab.find.pane == Pane::Request;
        let raw = tab.request.read(cx).text();
        let problem = if raw.trim().is_empty() || raw.trim() == super::BLANK_REQUEST.trim() {
            None
        } else {
            parse_request(raw).err()
        };
        let views = self.render_view_switch(Pane::Request, tab.request_view, &theme, cx);
        let tools = self.pane_tools(Pane::Request, &theme, cx);
        let mut card = MessageCard::new(views, tools, Self::pane_body(Pane::Request, surface, cx));
        card.status = problem.map(|problem| Self::request_problem(problem, &theme, typography));
        card.find = show_find.then(|| {
            self.render_find_bar(Pane::Request, &theme, typography, window, cx)
                .into_any_element()
        });
        card
    }
    pub(super) fn response_card(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MessageCard {
        let theme = *theme;
        let tab = self.active_tab();
        let response = tab.response.clone();
        let awaiting = tab.awaiting_response();
        let empty = tab.raw_response.is_empty();
        let show_find = tab.find.open && tab.find.pane == Pane::Response;
        let raw = tab.request.read(cx).text().to_owned();
        let problem = if raw.trim().is_empty() || raw.trim() == super::BLANK_REQUEST.trim() {
            None
        } else {
            parse_request(&raw).err()
        };
        let dropped = empty && tab.response_dropped;
        let waited = tab.send_started.map(|started| started.elapsed());
        let waiting: SharedString = match waited {
            Some(waited) => format!(
                "{} · {} s",
                crate::i18n::text("Waiting for response"),
                waited.as_secs()
            )
            .into(),
            None => crate::i18n::text("Waiting for response").into(),
        };
        let body = if awaiting {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .gap(ui::space().sm)
                .child({
                    let dot = ui::status_dot(theme.accent, &theme);
                    if cx.reduce_motion() {
                        dot.into_any_element()
                    } else {
                        dot.with_animation(
                            "sending-pulse",
                            Animation::new(std::time::Duration::from_millis(900)).repeat(),
                            |dot, delta| dot.opacity(0.3 + 0.7 * (1.0 - (delta * 2.0 - 1.0).abs())),
                        )
                        .into_any_element()
                    }
                })
                .child(
                    div()
                        .id("response-waiting")
                        .test_support()
                        .debug_selector(|| "response-waiting".into())
                        .aria_label(waiting.clone())
                        .font_family(typography.ui.clone())
                        .text_color(theme.secondary)
                        .font_features(ui::tabular_figures())
                        .child(waiting),
                )
                .into_any_element()
        } else if dropped {
            ui::empty_state(
                "Response not restored",
                "It was too large to keep between launches.",
                Icon::Clock,
                &theme,
                typography,
            )
            .child(
                ButtonStyle::Bordered
                    .button("resend", "Resend", Some(Icon::Send), problem.is_none(), cx)
                    .hinted("Send this request again", Some("⌘↵"))
                    .on_click(cx.listener(|this, _, window, cx| this.send(&Send, window, cx))),
            )
            .into_any_element()
        } else if empty {
            match &problem {
                Some(_) => ui::empty_state(
                    "No response",
                    "Fix the Request error, then send again.",
                    Icon::Send,
                    &theme,
                    typography,
                ),
                None => ui::empty_state(
                    "No response yet",
                    if raw.trim().is_empty() || raw.trim() == super::BLANK_REQUEST.trim() {
                        "Enter a target host and request to get started."
                    } else {
                        if cfg!(target_os = "macos") {
                            "Press ⌘↵ to send this request."
                        } else {
                            "Press Ctrl+Enter to send this request."
                        }
                    },
                    Icon::Send,
                    &theme,
                    typography,
                ),
            }
            .into_any_element()
        } else if let Some(empty) =
            super::message_host::empty_body(tab.view, &tab.raw_response, &theme, typography)
        {
            empty
                .id("response-empty-body")
                .test_support()
                .track_focus(&response.read(cx).focus_handle)
                .debug_selector(|| "response-empty-body".into())
                .into_any_element()
        } else {
            div().size_full().child(response).into_any_element()
        };
        let views = self.render_view_switch(Pane::Response, tab.view, &theme, cx);
        let tools = self.pane_tools(Pane::Response, &theme, cx);
        let mut card = MessageCard::new(views, tools, Self::pane_body(Pane::Response, body, cx));
        if !awaiting && !empty {
            let sent = tab.history.get(tab.cursor);
            let stale = sent.is_some_and(|exchange| {
                exchange.request != raw
                    || exchange
                        .target
                        .as_ref()
                        .is_some_and(|target| *target != tab.target)
            });
            if stale || sent.is_none() {
                let sent_request = sent.map(|exchange| exchange.request.clone());
                let sent_target = sent.and_then(|exchange| exchange.target.clone());
                let notice = div()
                    .debug_selector(|| "response-sent-notice".into())
                    .w_full()
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui::space().sm)
                    .px(ui::space().sm)
                    .py(ui::space().xs)
                    .border_b_1()
                    .border_color(theme.hairline())
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    // The same amber as the tab's unsent mark: one state, one colour.
                    .when(stale, |row| {
                        row.bg(theme.warning_fill())
                            .text_color(theme.label)
                            .child(ui::status_dot(theme.warning, &theme))
                    })
                    .child(div().min_w_0().flex_1().child(crate::i18n::text(if stale {
                        "Request changed · response is from the previous send"
                    } else {
                        "Restored response · sent request is unavailable"
                    })))
                    .when(stale, |row| {
                        row.child(
                            ButtonStyle::Bordered
                                .small_button(
                                    "stale-resend",
                                    "Resend",
                                    Some(Icon::Send),
                                    problem.is_none(),
                                    cx,
                                )
                                .debug_selector(|| "stale-resend".into())
                                .hinted("Send this request again", Some("⌘↵"))
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.send(&Send, window, cx)),
                                ),
                        )
                    })
                    .when_some(sent_request, |row, request| {
                        row.child(
                            ButtonStyle::Bordered
                                .small_button(
                                    "view-sent-request",
                                    "Open sent request",
                                    None,
                                    true,
                                    cx,
                                )
                                .debug_selector(|| "view-sent-request".into())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let editor = this.new_tab_with(&request, cx);
                                    this.active_tab_mut().target =
                                        sent_target.clone().unwrap_or_default();
                                    cx.focus_view(&editor, window);
                                })),
                        )
                    });
                // The card's body slot is a plain block, so the column takes its full height
                // and the response gets whatever the notice leaves.
                card.body = div()
                    .size_full()
                    .flex()
                    .flex_col()
                    .child(notice)
                    .child(
                        div()
                            .debug_selector(|| "response-sent-body".into())
                            .flex_1()
                            .min_h_0()
                            .child(card.body),
                    )
                    .into_any_element();
            }
        }
        card.find = show_find.then(|| {
            self.render_find_bar(Pane::Response, &theme, typography, window, cx)
                .into_any_element()
        });
        card
    }
    pub(super) fn pane_header(&self, title: &'static str, theme: &Theme) -> gpui_kit::Div {
        header_row(title).child(header_title(title, theme))
    }
}
pub(super) struct FindBar {
    pub(super) query: gpui_kit::Entity<crate::editor::Editor>,
    pub(super) current: Option<usize>,
    pub(super) total: usize,
    pub(super) case_sensitive: bool,
    pub(super) whole_word: bool,
}
