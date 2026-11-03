//! The Repeater's tab strip, target row and host picker.
use super::chrome::{TARGET_MIN_WIDTH, strip_fades};
use super::lifecycle::TabMark;
use super::view::{TabStrip, setting_row};
use super::*;
use crate::assets::Icon;
use crate::net::parse_request;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, ControlSize, Hint as _, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::toolbar::Toolbar;
use gpui_kit::{Context, IntoElement, SharedString, Window, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_request_tabs(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        // The tabs are Repeater's top level: they sit in the window toolbar's card, and each
        // tab's own target and Send row sits below them.
        let bar = div()
            .id("request-tabs")
            .h(px(ui::TAB_HEIGHT))
            .flex_1()
            .min_w_0()
            .flex()
            .items_end()
            .gap(ui::space().xs);
        let strip_state = window.use_keyed_state("tab-strip", cx, |_, _| TabStrip {
            scroll: gpui_kit::ScrollHandle::new(),
            shown: usize::MAX,
            filled: false,
            tabs: 0,
        });
        let scroll = strip_state.read(cx).scroll.clone();
        if strip_state.read(cx).shown != self.repeater.active {
            scroll.scroll_to_item(self.repeater.active);
            strip_state.update(cx, |strip, _| strip.shown = self.repeater.active);
            window.request_animation_frame();
        }
        let overflowing = scroll.max_offset().x > px(0.0);
        let tab_count = self.repeater.tabs.len();
        // Filling the bar frees the reserved drag space, which could make the tabs fit again
        // and flip the layout back; staying filled until a tab closes avoids that oscillation.
        let filled = strip_state.update(cx, |strip, _| {
            if tab_count < strip.tabs {
                strip.filled = false;
            }
            strip.tabs = tab_count;
            strip.filled |= overflowing;
            strip.filled
        });
        let (fade_start, fade_end) = strip_fades(
            f32::from(scroll.offset().x),
            f32::from(scroll.max_offset().x),
        );
        let mut strip = div()
            .id("tab-strip")
            .debug_selector(|| "tab-strip".into())
            .track_scroll(&scroll)
            .flex()
            .items_center()
            .gap(ui::space().xxs)
            .flex_1()
            .h_full()
            .min_w_0()
            .overflow_x_scroll();
        for (index, tab) in self.repeater.tabs.iter().enumerate() {
            let id = tab.id;
            let active = index == self.repeater.active;
            let closable = self.repeater.tabs.len() > 1;
            let busy = tab.running();
            let colour = tab.colour.map(|colour| colour.rgba(theme.dark));
            let renaming = self.is_renaming(index);
            let measured_width =
                window.use_keyed_state(("request-tab-width", id), cx, |_, _| px(ui::TAB_MIN_WIDTH));
            let rename_width = *measured_width.read(cx);
            let reduce_motion = cx.reduce_motion();
            let label = self.tab_label(index, cx);
            let description = self.tab_description(index, cx);
            let hovered = self.repeater.hovered_tab == Some(id);
            // Hairlines part resting neighbours only; a raised or hovered tab needs no edge.
            let divided = index > 0 && !active && !hovered && colour.is_none() && {
                let previous = &self.repeater.tabs[index - 1];
                index - 1 != self.repeater.active
                    && self.repeater.hovered_tab != Some(previous.id)
                    && previous.colour.is_none()
            };
            strip = strip.child(
                ui::request_tab(
                    div()
                        .id(("tab", id))
                        .debug_selector(move || format!("tab-{index}"))
                        .aria_label(description.clone())
                        .when(!renaming, |tab| {
                            tab.hint(ui::Tooltip::owned(description.clone()))
                        })
                        .relative(),
                    active,
                    colour,
                    &theme,
                )
                .text_size(typography.ui_size)
                .font_family(typography.ui.clone())
                .font_weight(gpui_kit::FontWeight::MEDIUM)
                .font_features(ui::tabular_figures())
                .when(renaming, |tab| {
                    // No close button or mark while naming, so the field takes their lanes.
                    tab.w(rename_width)
                        .px(px(ui::TAB_LABEL_INSET))
                        .border_1()
                        .border_color(theme.focus_ring())
                        .on_mouse_down_out(cx.listener(
                            |this, event: &gpui_kit::MouseDownEvent, _, _| {
                                if event.button == gpui_kit::MouseButton::Left {
                                    // Do not resize the renamed tab between the press and release
                                    // of a click aimed at its neighbour.
                                    this.repeater.rename_mouse_out = true;
                                }
                            },
                        ))
                        .on_mouse_up_out(
                            gpui_kit::MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                if this.repeater.rename_mouse_out {
                                    this.save_rename(cx);
                                }
                            }),
                        )
                        .on_mouse_up(
                            gpui_kit::MouseButton::Left,
                            cx.listener(|this, _, _, _| {
                                this.repeater.rename_mouse_out = false;
                            }),
                        )
                })
                .when(busy, |tab| {
                    tab.child(ui::spinner(("tab-spinner", id), reduce_motion, &theme))
                })
                .when(divided, |tab| {
                    tab.child(
                        div()
                            .absolute()
                            .left(-ui::space().xxs)
                            .top(px(7.0))
                            .bottom(px(7.0))
                            .w(px(1.0))
                            .bg(theme.hairline()),
                    )
                })
                .child(
                    div()
                        .debug_selector(move || format!("tab-label-{index}"))
                        .when(renaming, |label_el| label_el.flex_1())
                        .when(!renaming, |label_el| label_el.flex_initial())
                        .min_w_0()
                        .truncate()
                        .when(!renaming, |label_el| label_el.child(label))
                        .when(renaming, |label_el| {
                            label_el.h_full().child(
                                div()
                                    .id("tab-rename-field")
                                    .debug_selector(|| "tab-rename-field".into())
                                    .size_full()
                                    .child(self.repeater.rename_field.clone()),
                            )
                        }),
                )
                .when_some(self.tab_mark(index, cx), |tab, mark| {
                    let colour = match mark {
                        TabMark::Unsent => theme.warning,
                        TabMark::Finished => theme.accent,
                    };
                    tab.child(
                        div()
                            .absolute()
                            .right(px(ui::TAB_CLOSE_LANE))
                            .top_0()
                            .bottom_0()
                            .w(px(ui::TAB_MARK_LANE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                ui::status_dot(colour, &theme)
                                    .debug_selector(move || format!("tab-mark-{index}")),
                            ),
                    )
                })
                // The current tab keeps its close action visible; resting neighbours reserve it.
                .when(closable && !renaming, |tab| {
                    tab.child(
                        div()
                            .absolute()
                            .right(ui::space().xxs)
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .when(active || hovered, |lane| {
                                lane.child(
                                    ui::micro_button(("close-tab", id), Icon::Close, &theme)
                                        .named("Close tab", Some("⌘W"))
                                        .debug_selector(move || format!("close-tab-{index}"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            this.close_tab_at(index, window, cx);
                                        })),
                                )
                            }),
                    )
                })
                .child(ui::anchor_probe(move |bounds, window, cx| {
                    // Keep the tab's real width while its name is edited, including long labels.
                    let width = bounds.size.width + px(2.0); // The probe excludes the two 1px borders.
                    if !renaming && *measured_width.read(cx) != width {
                        measured_width.update(cx, |measured, _| *measured = width);
                        window.refresh();
                    }
                }))
                .on_hover(cx.listener(move |this, hovering: &bool, _, cx| {
                    let next = if *hovering {
                        Some(id)
                    } else if this.repeater.hovered_tab == Some(id) {
                        None
                    } else {
                        this.repeater.hovered_tab
                    };
                    if next != this.repeater.hovered_tab {
                        this.repeater.hovered_tab = next;
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_context_menu(event.position, MenuTarget::Tab(index), cx);
                    }),
                )
                .on_click(cx.listener(
                    move |this, event: &gpui_kit::ClickEvent, window, cx| {
                        if this.is_renaming(index) {
                            return;
                        }
                        if event.click_count() == 2 {
                            this.begin_rename(index, window, cx);
                        } else {
                            this.select_tab(index, window, cx);
                        }
                    },
                )),
            );
        }
        let count = self.repeater.tabs.len();
        let listing = self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.target == MenuTarget::AllTabs);
        let all_tabs = ui::pressable(
            div()
                .id("all-tabs")
                .test_support()
                .debug_selector(|| "all-tabs".into())
                .h(px(ui::TAB_CARD_HEIGHT))
                .flex_none()
                .px(ui::space().sm)
                .flex()
                .items_center()
                .gap(ui::space().xxs)
                .rounded(theme.radius_full())
                .text_size(typography.small)
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(if listing {
                    theme.label
                } else {
                    theme.secondary
                })
                .when(listing, |button| button.bg(theme.control_hover))
                .font_features(ui::tabular_figures())
                .aria_label("All tabs")
                .aria_expanded(listing)
                .when(!listing, |button| {
                    button.hint(ui::Tooltip::text("All tabs"))
                })
                .child(count.to_string())
                .child(ui::icon(
                    Icon::ChevronDown,
                    ui::ICON_SMALL,
                    if listing {
                        theme.label
                    } else {
                        theme.secondary
                    },
                ))
                .child(ui::anchor_probe(self.menu_anchor(MenuTarget::AllTabs))),
            true,
            &theme,
        )
        .on_mouse_down(
            gpui_kit::MouseButton::Left,
            cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                this.open_anchored_menu(event.position, MenuTarget::AllTabs, cx);
            }),
        );
        // The continuous strip belongs to the top card, without a segmented-control capsule.
        let strip = div()
            .debug_selector(|| "tab-strip-frame".into())
            .relative()
            .when(filled, |frame| frame.flex_1())
            .when(!filled, |frame| frame.flex_initial())
            .h(px(ui::TAB_CARD_HEIGHT + 4.0))
            .px(px(2.0))
            .rounded(theme.radius_full())
            .bg(theme.track)
            .overflow_hidden()
            .min_w_0()
            .flex()
            .items_center()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(strip)
                    .when(fade_start, |tabs| {
                        tabs.child(
                            ui::edge_fade(true, theme.track_surface())
                                .debug_selector(|| "tab-strip-fade-start".into()),
                        )
                    })
                    .when(fade_end, |tabs| {
                        tabs.child(
                            ui::edge_fade(false, theme.track_surface())
                                .debug_selector(|| "tab-strip-fade-end".into()),
                        )
                    }),
            )
            // The count button stays fixed at the track's right; the tabs scroll to its left.
            .when(filled, |frame| {
                frame.child(
                    all_tabs
                        .self_center()
                        .flex_none()
                        .ml(ui::space().xs)
                        .bg(theme.control_fill()),
                )
            });
        // Level with the track's centre, whatever height the bar gives its bottom-aligned row.
        let new_tab = div()
            .h(px(ui::TAB_CARD_HEIGHT + 4.0))
            .flex_none()
            .flex()
            .items_center()
            .child(
                ui::icon_button("new-tab", Icon::Plus, false, &theme)
                    .named("New tab", Some("⌘T"))
                    .on_click(cx.listener(|this, _, window, cx| this.new_tab(&NewTab, window, cx))),
            );
        bar.child(new_tab)
            .child(strip)
            // The remaining space stays available for window dragging until the tabs fill it.
            .when(!filled, |bar| {
                bar.child(
                    div()
                        .id("titlebar-drag-region")
                        .debug_selector(|| "titlebar-drag-region".into())
                        .flex_1()
                        .min_w(px(super::view::DRAG_REGION_MIN))
                        .h_full()
                        .map(ui::window_drag),
                )
            })
    }
    /// The current tab's history, target and Send directly below its tab strip.
    pub(super) fn render_toolbar(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let tab = self.active_tab();
        let running = tab.running();
        let parsed = parse_request(tab.request.read(cx).text());
        let can_back = tab.cursor > 0 && !tab.history.is_empty();
        let can_forward = !tab.history.is_empty() && tab.cursor + 1 < tab.history.len();
        let navigation = div()
            .debug_selector(|| "request-navigation".into())
            .flex_none()
            .flex()
            .items_center()
            .gap(ui::space().xxs)
            .child(if can_back {
                ui::icon_button("history-back", Icon::ChevronLeft, false, &theme)
                    .named("Previous request", Some("⌘["))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.history_back(&HistoryBack, window, cx)
                    }))
            } else {
                ui::icon_button_disabled(
                    "history-back",
                    Icon::ChevronLeft,
                    "No earlier request in this tab",
                    &theme,
                )
            })
            .child(if can_forward {
                ui::icon_button("history-forward", Icon::ChevronRight, false, &theme)
                    .named("Next request", Some("⌘]"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.history_forward(&HistoryForward, window, cx)
                    }))
            } else {
                ui::icon_button_disabled(
                    "history-forward",
                    Icon::ChevronRight,
                    "Already at the newest request in this tab",
                    &theme,
                )
            });
        Toolbar::new("repeater-toolbar")
            .flex_1()
            .min_w_0()
            .h(px(ui::ControlSize::Medium.height()))
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .content(if running {
                ButtonStyle::Bordered
                    .button("cancel", "Cancel", Some(Icon::Stop), true, cx)
                    .w(ui::send_action_width(&theme, typography, window))
                    .hinted("Stop this request", Some("⌘."))
                    .on_click(cx.listener(|this, _, window, cx| this.cancel(&Cancel, window, cx)))
            } else {
                ButtonStyle::Filled
                    .button("send", "Send", Some(Icon::Send), parsed.is_ok(), cx)
                    .w(ui::send_action_width(&theme, typography, window))
                    .hinted("Send this request", Some("⌘↵"))
                    .on_click(cx.listener(|this, _, window, cx| this.send(&Send, window, cx)))
            })
            .content(navigation)
            .content(self.render_target_field(&theme, typography, window, cx))
    }
    pub(super) fn render_target_field(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let tab = self.active_tab();
        let shown = self.effective_target(tab, cx);
        let overridden = self.target_overridden(tab, cx);
        let error = self.target_error(tab, cx);
        let shell = div()
            .id("target-anchor")
            .debug_selector(|| "target".into())
            .relative()
            .flex_1()
            .min_w(px(TARGET_MIN_WIDTH))
            .font_family(typography.ui.clone())
            .text_size(typography.ui_size);
        let lock = |colour| {
            div()
                .flex_none()
                .w(px(ui::ICON_SMALL))
                .flex()
                .justify_center()
                .child(ui::status_dot(colour, &theme))
        };
        if tab.target_editing {
            let focused = tab.target_field.read(cx).focus_handle.is_focused(window);
            let tls = crate::net::parse_target(tab.target_field.read(cx).text())
                .map(|target| !target.is_set() || target.tls)
                .unwrap_or(true);
            return shell
                .child(
                    ui::checked_field(focused, error.is_some(), &theme)
                        .debug_selector(|| "target-field".into())
                        .w_full()
                        .gap(ui::space().xs)
                        .child(lock(match (&error, tls) {
                            (Some(_), _) => theme.danger,
                            (None, true) => theme.success,
                            (None, false) => theme.tertiary,
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .child(tab.target_field.clone()),
                        ),
                )
                .when_some(error, |shell, error| {
                    shell.child(
                        gpui_kit::deferred(
                            gpui_kit::anchored()
                                .position_mode(gpui_kit::AnchoredPositionMode::Local)
                                .position(gpui_kit::point(
                                    px(2.0),
                                    px(ControlSize::Medium.height() + 4.0),
                                ))
                                .anchor(gpui_kit::Anchor::TopLeft)
                                .child(
                                    div()
                                        .debug_selector(|| "target-error".into())
                                        .whitespace_nowrap()
                                        .font_family(typography.ui.clone())
                                        .text_size(typography.small)
                                        .text_color(theme.danger)
                                        .child(error),
                                ),
                        )
                        .with_priority(2),
                    )
                })
                .into_any_element();
        }
        let enabled = shown.is_some();
        let text: SharedString = shown
            .as_ref()
            .map(|target| target.address().into())
            .unwrap_or_else(|| "—".into());
        let tls = shown.as_ref().is_none_or(|target| target.tls);
        let written_host = self
            .written_target(tab, cx)
            .map(|target| target.host)
            .unwrap_or_default();
        let hint: SharedString = match (enabled, overridden) {
            (false, _) => "No target until the request parses".into(),
            (true, true) => rust_i18n::t!(
                "ui.hint.target_override_host",
                written_host = (written_host).to_string()
            )
            .to_string()
            .into(),
            (true, false) => rust_i18n::t!("ui.hint.click_edit", text = (text).to_string())
                .to_string()
                .into(),
        };
        // Keep the idle address quieter than Send; editing supplies the stronger focus edge.
        let field = div()
            .id("target")
            .w_full()
            .h(px(ControlSize::Medium.height()))
            .pl(ui::space().sm)
            .pr(if overridden {
                ui::space().xxs
            } else {
                ui::space().sm
            })
            .flex()
            .items_center()
            .gap(ui::space().xs)
            .rounded(theme.radius_compact)
            .bg(theme.target_surface())
            .border_1()
            .border_color(theme.hairline())
            .aria_label(if overridden {
                "Target — sending somewhere other than the Host header"
            } else {
                "Target — click to edit"
            })
            .cursor(ui::action_cursor(enabled))
            .when(enabled, |field| {
                let edge = theme.tertiary;
                field.hover(move |style| style.border_color(edge))
            })
            .when(!enabled || overridden, |field| {
                field.hint(ui::Tooltip::owned(hint))
            })
            .child(lock(if !enabled {
                theme.disabled
            } else if tls {
                theme.success
            } else {
                theme.tertiary
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(if !enabled {
                        theme.tertiary
                    } else if overridden {
                        theme.warning
                    } else {
                        theme.label
                    })
                    .child(text),
            )
            .when(overridden, |field| {
                field.child(
                    ui::reset_button("target-reset", Icon::Undo, &theme)
                        .named("Send where the request says", None)
                        .debug_selector(|| "target-reset".into())
                        .on_click(cx.listener(|this, _, window, cx| {
                            cx.stop_propagation();
                            this.clear_target(window, cx)
                        })),
                )
            })
            .when(enabled, |field| {
                field.on_click(
                    cx.listener(|this, _, window, cx| this.edit_target(&EditTarget, window, cx)),
                )
            });
        shell.child(field).into_any_element()
    }
    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn render_host_list(
        &self,
        title: &'static str,
        detail: &'static str,
        hosts: &[String],
        which: HostList,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let theme = *theme;
        let mut list =
            div()
                .flex()
                .flex_wrap()
                .gap(ui::space().xs)
                .children(hosts.iter().enumerate().map(|(index, host)| {
                    let remove = match which {
                        HostList::Capture => "capture-host-remove",
                        HostList::Intercept => "intercept-host-remove",
                        HostList::Passthrough => "passthrough-host-remove",
                        HostList::Scope => "scope-host-remove",
                    };
                    ui::removable_chip(host.clone(), &theme, typography).child(
                        ui::micro_button((remove, index), Icon::Close, &theme)
                            .named("Remove this host", None)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_host(which, index, cx)
                            })),
                    )
                }));
        if hosts.is_empty() {
            list = list.child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.tertiary)
                    .child(crate::i18n::text(match which {
                        HostList::Passthrough => "No hosts bypass TLS decryption",
                        _ => "Every host",
                    })),
            );
        }
        let field = self.host_field(which);
        let focused = field.read(cx).focus_handle.is_focused(window);
        let selector = match which {
            HostList::Capture => "capture-host-field",
            HostList::Intercept => "intercept-host-field",
            HostList::Passthrough => "passthrough-host-field",
            HostList::Scope => "scope-host-field",
        };
        let add_id = match which {
            HostList::Capture => "capture-host-add",
            HostList::Intercept => "intercept-host-add",
            HostList::Passthrough => "passthrough-host-add",
            HostList::Scope => "scope-host-add",
        };
        let can_add = !crate::settings::parse_host_input(field.read(cx).text()).is_empty();
        div()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .child(setting_row(
                title,
                crate::i18n::text(detail),
                None,
                div().into_any_element(),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .gap(ui::space().sm)
                    .child(
                        // Every host list sits on a settings card, so its field is white like the
                        // card's others; a soft fill would vanish into the card.
                        ui::card_field(focused, &theme)
                            .id(selector)
                            .test_support()
                            .debug_selector(move || selector.into())
                            .flex_1()
                            .min_w_0()
                            .font_family(typography.ui.clone())
                            .child(field),
                    )
                    .child(
                        ButtonStyle::Bordered
                            .button(add_id, "Add", Some(Icon::Plus), can_add, cx)
                            .when(can_add, |button| {
                                button.on_click(cx.listener(move |this, _, _, cx| {
                                    this.add_hosts(which, cx);
                                }))
                            }),
                    ),
            )
            .child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(rust_i18n::t!("ui.hosts.input_hint").to_string()),
            )
            .child(list)
    }
}
