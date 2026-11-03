use super::*;
use crate::assets::Icon;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Hint as _, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::{Context, IntoElement, SharedString, Window, div, prelude::*, px};
pub(super) const HELD_QUEUE_HEIGHT: f32 = 150.0;
pub(super) const HELD_COLUMNS: [(&str, &str, Option<f32>); 6] = [
    ("time", "Time", Some(84.0)),
    ("direction", "Direction", Some(100.0)),
    ("method", "Method", Some(80.0)),
    ("target", "URL", None),
    ("status", "Status", Some(64.0)),
    ("size", "Length", Some(80.0)),
];
impl Workspace {
    pub(super) fn render_proxy(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        self.hoist_top_bar(
            ui::action_bar(&theme)
                .debug_selector(|| "page-navigation".into())
                .child(self.render_proxy_boards(&theme, typography, cx))
                .child(ui::toolbar_spacer()),
        );
        ui::page()
            .when(self.listen_banner_visible(), |page| {
                page.child(self.render_listen_banner(&theme, typography, cx))
            })
            .child(match self.proxy.proxy_body {
                ProxyBody::History => div()
                    .debug_selector(|| "proxy-history".into())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.render_history(Which::Proxy, &theme, typography, window, cx))
                    .into_any_element(),
                ProxyBody::Sockets => div()
                    .debug_selector(|| "proxy-sockets".into())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(self.render_sockets(&theme, typography, window, cx))
                    .into_any_element(),
                ProxyBody::Intercept => div()
                    .debug_selector(|| "proxy-intercept".into())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        self.render_intercept_bar(&theme, typography, cx)
                            .flex_none()
                            .px(px(ui::BAND_INSET))
                            .py(ui::space().xs)
                            .border_b_1()
                            .border_color(theme.hairline()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .p(px(PANE_PAD))
                            .flex()
                            .flex_col()
                            .gap(px(PANE_PAD))
                            .map(|board| {
                                if self.proxy.held.is_empty() {
                                    board.child(self.render_intercept_empty(&theme, typography, cx))
                                } else {
                                    board
                                        .child(self.render_held_queue(&theme, typography, cx))
                                        .children(
                                            self.render_held_message(
                                                &theme, typography, window, cx,
                                            ),
                                        )
                                }
                            }),
                    )
                    .into_any_element(),
                ProxyBody::Rules => div()
                    .id("proxy-rules")
                    .debug_selector(|| "proxy-rules".into())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(px(PANE_PAD))
                    .child(self.render_match_replace(&theme, typography, window, cx))
                    .into_any_element(),
            })
            .into_any_element()
    }
    pub(super) fn render_proxy_boards(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let held = self.held_count();
        let selected = ProxyBody::ALL
            .iter()
            .position(|(candidate, _)| *candidate == self.proxy.proxy_body)
            .unwrap_or_default();
        let mut tabs = ui::segment_tabs(
            "proxy-body",
            selected,
            ui::TabScale::Title,
            theme,
            typography,
        )
        .selector("proxy-boards")
        .on_select(cx.listener(|this, index: &usize, _, cx| {
            let candidate = ProxyBody::ALL[*index].0;
            this.proxy.proxy_body = candidate;
            if candidate == ProxyBody::Intercept {
                this.focus_held(cx);
            }
            cx.notify();
        }));
        for (candidate, label) in ProxyBody::ALL {
            let selector = match candidate {
                ProxyBody::History => "proxy-body-history",
                ProxyBody::Sockets => "proxy-body-sockets",
                ProxyBody::Intercept => "proxy-body-intercept",
                ProxyBody::Rules => "proxy-body-rules",
            };
            let label: SharedString = match candidate {
                ProxyBody::Intercept if held > 0 => {
                    format!("{label} · {}", format_count(held)).into()
                }
                _ => label.into(),
            };
            tabs = tabs.tab(label, selector);
        }
        tabs
    }
    fn render_intercept_switch(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let enabled = self.intercept_rules().enabled;
        ui::labelled_switch(
            "intercept-toggle",
            crate::i18n::text("Intercept"),
            enabled,
            true,
            theme,
            typography,
            cx.listener(|this, _: &bool, window, cx| {
                this.toggle_intercept(&ToggleIntercept, window, cx)
            }),
        )
        .hint(ui::Tooltip::with_key(
            if enabled {
                "Stop holding traffic that matches the rules in Settings"
            } else {
                "Hold traffic that matches the rules in Settings"
            },
            "⌃⌘I",
        ))
        .debug_selector(|| "intercept-toggle".into())
    }
    fn render_intercept_bar(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = *theme;
        let queued = self.held_count();
        let enabled = queued > 0;
        let batch = queued > 1;
        let open = |target: MenuTarget| {
            self.context_menu
                .as_ref()
                .is_some_and(|menu| menu.target == target)
        };
        let forward = ButtonStyle::Filled
            .button("forward-held", "Forward", Some(Icon::Send), enabled, cx)
            .debug_selector(|| "forward-held".into())
            .when(enabled, |button| {
                button.hinted("Send this on as it now reads", Some("⇧⌘↵"))
            })
            .on_click(
                cx.listener(|this, _, window, cx| this.forward_held(&ForwardHeld, window, cx)),
            );
        let drop = ButtonStyle::Bordered
            .button("drop-held", "Drop", None, enabled, cx)
            .debug_selector(|| "drop-held".into())
            .when(enabled, |button| {
                button.hinted("Close the connection without answering it", Some("⇧⌘⌫"))
            })
            .on_click(cx.listener(|this, _, window, cx| this.drop_held(&DropHeld, window, cx)));
        let chevron = |id: &'static str,
                       style: ButtonStyle,
                       target: MenuTarget,
                       hint,
                       cx: &mut Context<Self>| {
            batch.then(|| {
                ui::split_chevron(id, style, &theme, cx)
                    .debug_selector(move || id.into())
                    .when(!open(target), |chevron| chevron.hinted(hint, None))
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_anchored_menu(event.position, target, cx);
                        }),
                    )
            })
        };
        let forward_batch = chevron(
            "forward-batch",
            ButtonStyle::Filled,
            MenuTarget::ForwardBatch,
            "Forward all",
            cx,
        );
        let drop_batch = chevron(
            "drop-batch",
            ButtonStyle::Bordered,
            MenuTarget::DropBatch,
            "Drop all",
            cx,
        );
        let destination: SharedString = self
            .held_message()
            .map(|entry| entry.label().into())
            .unwrap_or_default();
        // The Intercept board's controls continue the Proxy's top bar after its board switch,
        // rather than adding a second band under it.
        div()
            .debug_selector(|| "intercept-bar".into())
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .child(self.render_intercept_switch(&theme, typography, cx))
            .child(ui::divider(&theme))
            .child(
                ui::split_button(forward, forward_batch)
                    .debug_selector(|| "forward-split".into())
                    .relative()
                    .child(ui::anchor_probe(self.menu_anchor(MenuTarget::ForwardBatch))),
            )
            .child(
                ui::split_button(drop, drop_batch)
                    .debug_selector(|| "drop-split".into())
                    .relative()
                    .child(ui::anchor_probe(self.menu_anchor(MenuTarget::DropBatch))),
            )
            .child(ui::toolbar_spacer())
            .child(
                div()
                    .id("held-destination")
                    .debug_selector(|| "held-destination".into())
                    .min_w_0()
                    .truncate()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .when(!destination.is_empty(), |text| {
                        text.hint(ui::Tooltip::owned(destination.clone()))
                    })
                    .child(destination),
            )
    }
    fn render_listen_banner(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        // A rounded card inset like the cards below it, not a band across the content.
        let banner = div()
            .debug_selector(|| "listen-banner".into())
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .overflow_hidden()
            .rounded(theme.radius_card)
            .border_1()
            .border_color(theme.hairline())
            .bg(theme.info_fill())
            .child(
                gpui_kit::component::alert::Alert::info(
                    "listen-alert",
                    listen_banner_text(self.settings.proxy.port),
                )
                .banner()
                .small()
                .flex_1()
                .min_w_0()
                .py(ui::space().xs)
                // The rounded banner owns the fill; a square one here would show at its corners.
                .bg(gpui_kit::transparent_black())
                .rounded(theme.radius_full())
                .text_color(theme.label)
                .border_0()
                .font_family(typography.ui.clone())
                .text_size(typography.small),
            )
            .child(
                ButtonStyle::Bordered
                    .small_button("listen-enable", "Enable", None, true, cx)
                    .debug_selector(|| "listen-enable".into())
                    .hinted("Start the proxy listener", Some("⌃⌘P"))
                    .on_click(cx.listener(|this, _, _, cx| this.enable_listening(cx))),
            )
            .child(
                ui::micro_button("listen-dismiss", Icon::Close, theme)
                    .debug_selector(|| "listen-dismiss".into())
                    .named("Dismiss", None)
                    .on_click(cx.listener(|this, _, _, cx| this.dismiss_listen_banner(cx))),
            )
            .pr(ui::space().sm);
        div()
            .flex_none()
            .px(px(PANE_PAD))
            .pt(px(PANE_PAD))
            .child(banner)
    }
    fn render_intercept_empty(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let rules = self.intercept_rules();
        let (title, detail) = intercept_empty_words(rules.enabled, rules.requests, rules.responses);
        let next = if !rules.enabled {
            Some(
                ButtonStyle::Filled
                    .button("intercept-turn-on", "Turn on", None, true, cx)
                    .debug_selector(|| "intercept-turn-on".into())
                    .hinted(
                        "Hold traffic that matches the rules in Settings",
                        Some("⌃⌘I"),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.toggle_intercept(&ToggleIntercept, window, cx)
                    })),
            )
        } else if !rules.requests && !rules.responses {
            Some(
                ButtonStyle::Bordered
                    .button(
                        "open-intercept-settings",
                        "Open Intercept settings",
                        None,
                        true,
                        cx,
                    )
                    .debug_selector(|| "open-intercept-settings".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_settings(SettingsSection::Intercept, cx)
                    })),
            )
        } else {
            None
        };
        ui::card(theme).flex_1().min_h_0().child(
            ui::empty_state(title, detail, Icon::Stop, theme, typography)
                .when_some(next, |state, next| {
                    state.child(div().mt(ui::space().sm).child(next))
                }),
        )
    }
    fn render_held_queue(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = *theme;
        let selected = self.held_message().map(|entry| entry.id);
        let head = ui::table_head(&theme, typography).children(HELD_COLUMNS.iter().map(
            |(key, name, width)| {
                ui::table_cell(*width, logger_view::cell_look(key).numeric)
                    .child(div().min_w_0().truncate().child(*name))
            },
        ));
        let rows = self.proxy.held.iter().enumerate().map(|(index, entry)| {
            let id = entry.id;
            let row = &entry.row;
            ui::table_row(
                div()
                    .id(("held-row", id as usize))
                    .test_support()
                    .debug_selector(move || format!("held-row-{index}")),
                selected == Some(id),
                &theme,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select_held(id, cx)))
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.select_held(id, cx);
                    this.open_context_menu(event.position, MenuTarget::Held, cx);
                }),
            )
            .children(HELD_COLUMNS.iter().map(|(key, _, width)| {
                let look = logger_view::cell_look(key);
                let text: SharedString = match *key {
                    "time" => row.time.clone(),
                    "direction" => direction_label(entry.direction).into(),
                    "method" => row.method.clone(),
                    "target" => row.url.clone(),
                    "status" => row.status.clone(),
                    _ => row.length.clone(),
                };
                ui::table_cell(*width, look.numeric)
                    .text_size(typography.small)
                    .text_color(theme.label)
                    .map(|cell| {
                        if look.mono {
                            cell.font_family(typography.mono.clone())
                        } else {
                            cell.font_family(typography.ui.clone())
                                .font_features(ui::tabular_figures())
                        }
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!("held-cell-{id}-{key}")))
                            .min_w_0()
                            .truncate()
                            .when(look.tooltip && !text.is_empty(), |cell| {
                                cell.hint(ui::Tooltip::owned(text.clone()))
                            })
                            .child(text),
                    )
            }))
        });
        ui::card(&theme)
            .debug_selector(|| "held-queue".into())
            .flex_none()
            .h(px(HELD_QUEUE_HEIGHT))
            .child(head)
            .child(
                div()
                    .id("held-queue-rows")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .children(rows),
            )
    }
    fn render_held_message(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::Div> {
        let theme = *theme;
        let held = self.held_message()?;
        let id = held.id;
        let surface = held.surface();
        let current = held.view;
        let edited = held.edited(cx);
        let wrapped = surface.read(cx).wrap;
        let finding = self.proxy.held_find.open;
        let mut views = ui::segment_tabs(
            "held-view",
            ResponseView::ALL
                .iter()
                .position(|(view, _)| *view == current)
                .unwrap_or_default(),
            ui::TabScale::View,
            &theme,
            typography,
        )
        .selector("held-views")
        .on_select(cx.listener(|this, index: &usize, window, cx| {
            this.set_held_view(ResponseView::ALL[*index].0, window, cx)
        }));
        for (index, (_, label)) in ResponseView::ALL.into_iter().enumerate() {
            views = views.tab(label, format!("held-view-{index}"));
        }
        let header = self
            .pane_header(held.title(), &theme)
            .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
            .when(edited, |header| {
                header.child(
                    div()
                        .debug_selector(|| "held-edited".into())
                        .flex_none()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(theme.warning)
                        .child(crate::i18n::text("Edited")),
                )
            })
            .child(div().flex_1().min_w(ui::space().xs));
        let tools = vec![
            ui::toggle_button("wrap-held", Icon::Wrap, wrapped, &theme)
                .debug_selector(|| "wrap-held".into())
                .named(
                    if wrapped {
                        "Stop wrapping long lines"
                    } else {
                        "Wrap long lines"
                    },
                    Some("⌥⌘R"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_held_wrap(cx)))
                .into_any_element(),
            ui::toggle_button("find-held", Icon::Search, finding, &theme)
                .debug_selector(|| "find-held".into())
                .named(
                    if finding {
                        "Close find"
                    } else {
                        "Find in message"
                    },
                    Some("⌘F"),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    if finding {
                        this.close_held_find(window, cx);
                    } else {
                        this.open_held_find(window, cx);
                    }
                }))
                .into_any_element(),
        ];
        let views = super::message_area::views_row(held.title(), views, tools, &theme);
        let find_bar = finding.then(|| {
            let bar = super::panes::FindBar {
                query: self.proxy.held_find.query.clone(),
                current: surface.read(cx).active_match,
                total: self.proxy.held_find.count,
                case_sensitive: self.proxy.held_find.case_sensitive,
                whole_word: self.proxy.held_find.whole_word,
            };
            self.find_bar(bar, &theme, typography, window, cx)
        });
        Some(
            ui::card(&theme)
                .debug_selector(|| "held-pane".into())
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(header)
                .child(views)
                .children(find_bar)
                .child(
                    div()
                        .id(("held-message", id))
                        .flex_1()
                        .min_h_0()
                        .child(surface),
                ),
        )
    }
}
pub(super) fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::Request => "→ Request",
        Direction::Response => "← Response",
    }
}
pub(super) fn listen_banner_text(port: u16) -> String {
    rust_i18n::t!("ui.feedback.proxy_address", port = (port).to_string()).to_string()
}
pub(super) fn intercept_empty_words(
    enabled: bool,
    requests: bool,
    responses: bool,
) -> (&'static str, &'static str) {
    if !enabled {
        (
            "Intercept is off",
            "Turn Intercept on to hold traffic here before it is sent.",
        )
    } else if !requests && !responses {
        (
            "Nothing is set to be held",
            "Turn on Hold requests or Hold responses in Settings › Intercept.",
        )
    } else {
        ("Waiting for traffic", "Send something through the browser.")
    }
}
pub(super) fn held_row(arrival: &HeldArrival, now: u64) -> HeldRow {
    let request = match arrival.direction {
        Direction::Request => arrival.raw.as_str(),
        Direction::Response => arrival.request.as_str(),
    };
    let mut line = request
        .lines()
        .next()
        .unwrap_or_default()
        .split_whitespace();
    let method = line.next().unwrap_or_default().to_string();
    let target = line.next().unwrap_or("/");
    let absolute = ["http://", "https://"]
        .into_iter()
        .find_map(|scheme| target.strip_prefix(scheme).map(|rest| (scheme, rest)));
    let (scheme, authority, path) = match absolute {
        Some((scheme, rest)) => {
            let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
            (
                scheme.trim_end_matches("://"),
                rest[..split].to_string(),
                rest[split..].to_string(),
            )
        }
        None => (
            if arrival.secure { "https" } else { "http" },
            arrival.host.clone(),
            if method.eq_ignore_ascii_case("CONNECT") {
                String::new()
            } else {
                target.to_string()
            },
        ),
    };
    let default_port = if scheme == "https" { 443 } else { 80 };
    let (bare, port) = split_port(&authority);
    let port = port.unwrap_or(default_port);
    let shown = if port == default_port {
        bare.to_string()
    } else {
        format!("{bare}:{port}")
    };
    let (status, length) = match arrival.direction {
        Direction::Request => (String::new(), String::new()),
        Direction::Response => (
            status_of(&arrival.raw)
                .map(|code| code.to_string())
                .unwrap_or_default(),
            format_bytes(split_message(&arrival.raw).1.len()),
        ),
    };
    HeldRow {
        time: crate::logger::local_clock(now).into(),
        method: method.into(),
        url: format!("{scheme}://{shown}{path}").into(),
        status: status.into(),
        length: length.into(),
        destination: format!("{scheme}://{bare}:{port}").into(),
    }
}
fn split_port(authority: &str) -> (&str, Option<u16>) {
    match authority.rsplit_once(':') {
        Some((host, port)) if !host.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => {
            (host, port.parse().ok())
        }
        _ => (authority, None),
    }
}
