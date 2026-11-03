use super::view::{CONTROL_LANE, font_preview, setting_row, setting_row_with, settings_group};
use super::*;
use crate::assets::Icon;
use crate::theme::{Theme, Typography};
use crate::ui::switch;
use crate::ui::{self, ControlSize};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{Context, FocusHandle, IntoElement, SharedString, Window, div, prelude::*, px};
impl Workspace {
    pub(super) fn render_settings(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let section = self.settings_section;
        let handles: Vec<FocusHandle> = (0..SettingsSection::ALL.len())
            .map(|index| {
                window
                    .use_keyed_state(("settings-section-focus", index), cx, |_, cx| {
                        cx.focus_handle()
                    })
                    .read(cx)
                    .clone()
            })
            .collect();
        let keyed = handles.clone();
        let query = self.settings_form.search_field.read(cx).text().to_string();
        let visible: Vec<usize> = SettingsSection::ALL
            .iter()
            .enumerate()
            .filter(|(_, (candidate, _, _))| candidate.matches(&query))
            .map(|(index, _)| index)
            .collect();
        let navigable = visible.clone();
        let mut panes = div()
            .id("settings-navigation")
            .debug_selector(|| "settings-navigation".into())
            .role(gpui_kit::Role::TabList)
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(ui::space().xs)
            .px(ui::space().md)
            .py(ui::space().sm)
            .overflow_y_scroll()
            .on_key_down(
                cx.listener(move |this, event: &gpui_kit::KeyDownEvent, window, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    let Some(index) = keyed.iter().position(|handle| handle.is_focused(window))
                    else {
                        return;
                    };
                    let Some(at) = navigable.iter().position(|shown| *shown == index) else {
                        return;
                    };
                    let count = navigable.len();
                    let next = match event.keystroke.key.as_str() {
                        "down" | "right" => navigable[(at + 1) % count],
                        "up" | "left" => navigable[(at + count - 1) % count],
                        "home" => navigable[0],
                        "end" => navigable[count - 1],
                        _ => return,
                    };
                    cx.stop_propagation();
                    this.choose_settings_section(SettingsSection::ALL[next].0, cx);
                    window.focus(&keyed[next], cx);
                }),
            );
        for (index, (candidate, label, glyph)) in SettingsSection::ALL.into_iter().enumerate() {
            if !candidate.matches(&query) {
                continue;
            }
            panes = panes.child(
                ui::pane_button(
                    ("settings-section", index),
                    label,
                    glyph,
                    candidate.tile(),
                    candidate == section,
                    &theme,
                    &typography,
                )
                .aria_position_in_set(index + 1)
                .aria_size_of_set(SettingsSection::ALL.len())
                .track_focus(&handles[index])
                .debug_selector(move || format!("settings-section-{index}"))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.choose_settings_section(candidate, cx)),
                ),
            );
        }
        let reset_focus = Self::confirmation_focus_state("reset-proxy-focus", window, cx);
        let (reset_panel, _) = Self::confirmation_handles(&reset_focus, cx);
        self.step_confirmation_focus(self.proxy.confirm_reset_proxy, &reset_focus, window, cx);
        let regen_focus = Self::confirmation_focus_state("regenerate-root-focus", window, cx);
        let (regen_panel, regen_trigger) = Self::confirmation_handles(&regen_focus, cx);
        self.step_confirmation_focus(self.proxy.confirm_regenerate_root, &regen_focus, window, cx);
        let body = match section {
            SettingsSection::Appearance => {
                self.render_appearance_settings(&theme, &typography, window, cx)
            }
            SettingsSection::Editor => self.render_editor_settings(&theme, &typography, window, cx),
            SettingsSection::Network => {
                self.render_network_settings(&theme, &typography, window, cx)
            }
            SettingsSection::Proxy => {
                self.render_proxy_settings(&theme, &typography, &regen_trigger, window, cx)
            }
            SettingsSection::Intercept => {
                self.render_intercept_settings(&theme, &typography, window, cx)
            }
            SettingsSection::Logger => self.render_logger_settings(&theme, &typography, window, cx),
        };
        let pristine = self.section_is_default(section, cx);
        let (note, colour, failed) =
            self.settings_note(section, self.settings_section_label(), pristine, &theme);
        // Form status remains fixed while the selected settings section scrolls.
        let footer = div()
            .id("settings-footer")
            .debug_selector(|| "settings-footer".into())
            .flex_none()
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .pl(px(ui::BAND_INSET))
            .pr(ui::space().xs)
            .py(ui::space().xs)
            .bg(theme.elevated)
            .border_t_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .debug_selector(|| "settings-status".into())
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(typography.small)
                    .text_color(colour)
                    .when(failed, |note| {
                        note.font_weight(gpui_kit::FontWeight::MEDIUM)
                    })
                    .child(crate::i18n::text(note)),
            );
        div()
            .id("settings-page")
            .debug_selector(|| "settings-page".into())
            .flex_1()
            .min_h_0()
            .min_w_0()
            .flex()
            .bg(theme.elevated)
            .on_action(cx.listener(Self::next_font_suggestion))
            .on_action(cx.listener(Self::previous_font_suggestion))
            .on_action(cx.listener(Self::accept_font_suggestion))
            .on_action(cx.listener(Self::commit_timeout))
            .on_action(cx.listener(Self::increase_timeout))
            .on_action(cx.listener(Self::decrease_timeout))
            .on_action(cx.listener(Self::commit_upstream_proxy))
            .on_action(cx.listener(Self::commit_proxy_port_field))
            .on_action(cx.listener(Self::commit_size))
            .on_action(cx.listener(Self::increase_size))
            .on_action(cx.listener(Self::decrease_size))
            .on_action(cx.listener(Self::add_host))
            .on_action(cx.listener(Self::check_filter))
            .on_action(cx.listener(Self::next_completion))
            .on_action(cx.listener(Self::previous_completion))
            .on_action(cx.listener(Self::accept_completion))
            .child(
                div()
                    .id("settings-sidebar")
                    .debug_selector(|| "settings-sidebar".into())
                    .w(px(if f32::from(window.viewport_size().width) < 700.0 {
                        156.0
                    } else {
                        180.0
                    }))
                    .flex_none()
                    .min_h_0()
                    .flex()
                    .bg(theme.elevated)
                    .border_r_1()
                    .border_color(theme.hairline())
                    .flex_col()
                    .child(
                        div()
                            .flex_none()
                            .px(ui::space().md)
                            .pt(ui::space().sm)
                            .child({
                                let focused = self
                                    .settings_form
                                    .search_field
                                    .read(cx)
                                    .focus_handle
                                    .is_focused(window);
                                // A soft pill, with a ring only while it has the keyboard.
                                div()
                                    .debug_selector(|| "settings-search".into())
                                    .flex()
                                    .items_center()
                                    .gap(ui::space().xs)
                                    .h(px(ui::ControlSize::Medium.height()))
                                    .px(ui::space().sm)
                                    .rounded(theme.radius_full())
                                    .bg(theme.soft_fill())
                                    .border_1()
                                    .border_color(if focused {
                                        theme.focus_ring()
                                    } else {
                                        gpui_kit::Rgba {
                                            a: 0.0,
                                            ..theme.focus_ring()
                                        }
                                    })
                                    .child(ui::icon(Icon::Search, ui::ICON_SMALL, theme.tertiary))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .child(self.settings_form.search_field.clone()),
                                    )
                            }),
                    )
                    .child(panes),
            )
            .child(
                div()
                    .id("settings-detail")
                    .debug_selector(|| "settings-detail".into())
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        // The title shares the content column, so it stays over the group headings.
                        div().flex_none().w_full().child(
                            div()
                                .w_full()
                                .max_w(px(760.0))
                                .mx_auto()
                                .px(ui::space().lg + ui::space().md)
                                .pt(ui::space().xs)
                                .pb(ui::space().md)
                                .text_size(typography.ui_size * 1.35)
                                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                .text_color(theme.label)
                                .debug_selector(|| "settings-page-title".into())
                                .child(crate::i18n::text(self.settings_section_label())),
                        ),
                    )
                    .child(
                        div()
                            .id("settings-body")
                            .debug_selector(|| "settings-body".into())
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .debug_selector(|| "settings-content".into())
                                    .w_full()
                                    .max_w(px(760.0))
                                    .mx_auto()
                                    .px(ui::space().lg)
                                    .pt(ui::space().md)
                                    .pb(ui::space().lg)
                                    .flex()
                                    .flex_col()
                                    .gap(ui::space().lg)
                                    .child(body),
                            ),
                    )
                    .when(failed, |page| page.child(footer)),
            )
            .children(self.render_reset_proxy_confirmation(&theme, &typography, &reset_panel, cx))
            .children(self.render_regenerate_root_confirmation(
                &theme,
                &typography,
                &regen_panel,
                cx,
            ))
            .into_any_element()
    }
    pub(super) fn render_regenerate_confirmation(
        &self,
        theme: &Theme,
        typography: &Typography,
        panel: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.render_confirmation(
            self.mcp.confirm_regenerate_token,
            super::confirm::ConfirmSpec {
                key_context: "RegenerateToken",
                title: "Rotate the bearer token?".into(),
                detail: "Every MCP client using the current token loses access \
                    immediately and needs the new one to reconnect."
                    .into(),
                cancel_id: "confirm-regenerate-cancel",
                cancel_label: "Cancel".into(),
                confirm_id: "confirm-regenerate",
                confirm_label: "Rotate".into(),
                confirm_icon: None,
                destructive: false,
                extra_action: None,
                subject: None,
            },
            theme,
            typography,
            panel,
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.mcp.confirm_regenerate_token = false;
                cx.notify();
            }),
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.mcp.confirm_regenerate_token = false;
                this.regenerate_mcp_token(cx);
            }),
            cx,
        )
    }
    fn render_appearance_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let settings = self.settings.clone();
        let mut appearance = ui::segmented_track(&theme);
        for (index, (candidate, label)) in Appearance::ALL.into_iter().enumerate() {
            appearance = appearance.child(
                ui::segment(
                    ("appearance", index),
                    label,
                    candidate == settings.appearance.scheme,
                    &theme,
                    typography,
                    cx,
                )
                .debug_selector(move || format!("appearance-{index}"))
                .on_click(cx.listener(move |this, _, _, cx| this.set_appearance(candidate, cx))),
            );
        }
        let mut languages = ui::segmented_track(&theme);
        for (index, (language, label)) in crate::i18n::Language::ALL.into_iter().enumerate() {
            languages = languages.child(
                ui::segment(
                    ("language", index),
                    label,
                    language == settings.appearance.language,
                    &theme,
                    typography,
                    cx,
                )
                .debug_selector(move || format!("language-{index}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.appearance.language = language;
                    language.apply();
                    this.refresh_menus(cx);
                    this.schedule_save(cx);
                    cx.refresh_windows();
                    cx.notify();
                })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(ui::space().lg)
            .child(
                settings_group("Interface", None)
                    .child(setting_row_with(
                        "Language",
                        None,
                        None,
                        languages.into_any_element(),
                        cx,
                    ))
                    .child(setting_row_with(
                        "Colour scheme",
                        None,
                        None,
                        appearance.into_any_element(),
                        cx,
                    )),
            )
            .child(
                settings_group("Window", None).child(setting_row_with(
                    "Show desktop through window",
                    None,
                    None,
                    switch(
                        "translucent",
                        settings.appearance.translucent,
                        crate::i18n::text("Show desktop through window"),
                        &theme,
                    )
                    .on_click(cx.listener(|this, wanted: &bool, window, cx| {
                        this.set_translucent(*wanted, window, cx);
                    }))
                    .into_any_element(),
                    cx,
                )),
            )
            .child(settings_group("Interface text", None).child(setting_row(
                "Size",
                size_hint(SizeField::Text, "Labels, tabs and toolbars", None),
                None,
                self.render_size_control(SizeField::Text, &theme, typography, window, cx),
                cx,
            )))
            .into_any_element()
    }
    fn render_editor_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let settings = self.settings.clone();
        let typed = settings.editor.font.trim();
        let status = cx.global::<crate::theme::FontCatalog>().lookup(typed).1;
        let note = match status {
            _ if typed.is_empty() => None,
            crate::theme::FontStatus::Monospaced => None,
            crate::theme::FontStatus::Proportional => Some(
                rust_i18n::t!(
                    "ui.hint.font_proportional",
                    typed = (typed).to_string(),
                    p0 = (typography.mono).to_string()
                )
                .to_string(),
            ),
            crate::theme::FontStatus::Missing => Some(
                rust_i18n::t!(
                    "ui.hint.font_missing",
                    typed = (typed).to_string(),
                    p0 = (typography.mono).to_string()
                )
                .to_string(),
            ),
        };
        let family_focused = self
            .settings_form
            .font_field
            .read(cx)
            .focus_handle
            .is_focused(window);
        let suggestions = if family_focused {
            self.font_suggestions(cx)
        } else {
            Vec::new()
        };
        let pick = self
            .settings_form
            .font_pick
            .min(suggestions.len().saturating_sub(1));
        let mut list = ui::menu_card(&theme, typography)
            .w(px(CONTROL_LANE))
            .debug_selector(|| "font-suggestions".into());
        for (index, name) in suggestions.iter().enumerate() {
            let chosen = name.clone();
            list = list.child(
                ui::menu_item(
                    ("font-suggestion", index),
                    ui::MenuRow {
                        label: name.clone(),
                        shortcut: None,
                        enabled: true,
                        highlighted: index == pick,
                        mono: false,
                        danger: false,
                    },
                    &theme,
                    typography,
                )
                .font_family(name.clone())
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.choose_font_suggestion(chosen.clone(), cx);
                    }),
                ),
            );
        }
        let family = div()
            .relative()
            .flex_none()
            .child(
                ui::card_field(family_focused, &theme)
                    .w(px(CONTROL_LANE))
                    .child(self.settings_form.font_field.clone()),
            )
            .when(!suggestions.is_empty(), |anchor| {
                anchor.child(gpui_kit::deferred(
                    div()
                        .absolute()
                        .top(px(ui::ControlSize::Medium.height() + 4.0))
                        .right_0()
                        .child(list),
                ))
            });
        div()
            .flex()
            .flex_col()
            .gap(ui::space().lg)
            .child(
                settings_group("Message font", None)
                    .child(setting_row_with(
                        "Family",
                        None,
                        note.map(SharedString::from),
                        family.into_any_element(),
                        cx,
                    ))
                    .child(setting_row(
                        "Size",
                        size_hint(
                            SizeField::Message,
                            "Both code panes",
                            Some(f32::from(typography.line_height)),
                        ),
                        None,
                        self.render_size_control(
                            SizeField::Message,
                            &theme,
                            typography,
                            window,
                            cx,
                        ),
                        cx,
                    ))
                    .child(font_preview(typography, &theme)),
            )
            .child(self.render_new_tab_settings(&theme, cx))
            .into_any_element()
    }
    fn render_network_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let settings = self.settings.clone();
        let upstream_focused = self
            .settings_form
            .upstream_proxy_field
            .read(cx)
            .focus_handle
            .is_focused(window);
        let upstream = ui::card_field(upstream_focused, &theme)
            .id("upstream-proxy-field")
            .test_support()
            .debug_selector(|| "upstream-proxy-field".into())
            .w(px(CONTROL_LANE))
            .font_family(typography.mono.clone())
            .child(self.settings_form.upstream_proxy_field.clone());
        div()
            .flex()
            .flex_col()
            .gap(ui::space().lg)
            .child(
                settings_group("Sending", None)
                    // Only the risky state says anything.
                    .child(setting_row_with(
                        "Verify TLS certificates",
                        (!settings.sending.verify_tls).then(|| {
                            crate::i18n::text(
                                "Off lets self-signed and expired certificates through. \
                                 Only for targets you trust.",
                            )
                            .into_any_element()
                        }),
                        None,
                        switch(
                            "verify-tls",
                            settings.sending.verify_tls,
                            crate::i18n::text("Verify TLS certificates"),
                            &theme,
                        )
                        .on_click(cx.listener(|this, wanted: &bool, _, cx| {
                            this.set_verify_tls(*wanted, cx);
                        }))
                        .into_any_element(),
                        cx,
                    ))
                    .child(setting_row(
                        "Upstream proxy",
                        crate::i18n::text(
                            "Send everything through another proxy. Blank connects directly.",
                        ),
                        None,
                        upstream.into_any_element(),
                        cx,
                    ))
                    .child(setting_row(
                        "Timeout",
                        crate::i18n::text(
                            "How long to wait for a response, in seconds, before giving up.",
                        ),
                        None,
                        self.render_timeout_control(&theme, typography, window, cx),
                        cx,
                    ))
                    .child(setting_row_with(
                        "Update Content-Length",
                        (!settings.sending.update_content_length).then(|| {
                            crate::i18n::text(
                                "Off sends the Content-Length you typed, even when it does \
                                 not match the body.",
                            )
                            .into_any_element()
                        }),
                        None,
                        switch(
                            "update-content-length",
                            settings.sending.update_content_length,
                            crate::i18n::text("Update Content-Length"),
                            &theme,
                        )
                        .on_click(cx.listener(|this, wanted: &bool, _, cx| {
                            this.set_update_content_length(*wanted, cx);
                        }))
                        .into_any_element(),
                        cx,
                    )),
            )
            .child(
                settings_group("Proxy listener", None)
                    .child(setting_row(
                        "Allow LAN devices",
                        crate::i18n::text(if settings.proxy.allow_lan {
                            "Other devices on your network can use the proxy (0.0.0.0)."
                        } else {
                            "Other devices on your network can use the proxy. Off keeps \
                             it to this machine (127.0.0.1)."
                        }),
                        None,
                        switch(
                            "allow-lan",
                            settings.proxy.allow_lan,
                            crate::i18n::text("Allow LAN devices"),
                            &theme,
                        )
                        .on_click(cx.listener(|this, wanted: &bool, _, cx| {
                            this.set_allow_lan(*wanted, cx);
                        }))
                        .into_any_element(),
                        cx,
                    ))
                    .child(self.render_host_list(
                        "TLS pass-through",
                        "These hosts are forwarded encrypted, never decrypted — for \
                         pinned apps that reject the root.",
                        &settings.proxy.passthrough,
                        HostList::Passthrough,
                        &theme,
                        typography,
                        window,
                        cx,
                    )),
            )
            .into_any_element()
    }
    fn render_new_tab_settings(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = *theme;
        let settings = self.settings.clone();
        settings_group(
            "New tabs",
            None,
        )
            .child(setting_row(
                "Follow redirects",
                crate::i18n::text(
                    "Up to ten hops, rewriting 301/302/303 to a bodyless GET. Open tabs keep their own setting.",
                ),
                None,
                switch(
                    "default-redirects",
                    settings.new_tab.follow_redirects,
                    crate::i18n::text("Follow redirects"),
                    &theme,
                )
                .on_click(cx.listener(|this, _: &bool, window, cx| {
                    this.toggle_default_redirects(&ToggleDefaultRedirects, window, cx)
                }))
                .into_any_element(),
                cx,
            ))
    }
    pub(super) fn settings_note(
        &self,
        section: SettingsSection,
        label: &str,
        pristine: bool,
        theme: &Theme,
    ) -> (SharedString, gpui_kit::Rgba, bool) {
        if let Some((severity, message)) = self.settings_notice() {
            return match severity {
                Severity::Failure => (message.clone(), theme.danger, true),
                Severity::Info => (message.clone(), theme.secondary, false),
            };
        }
        let failure = match section {
            SettingsSection::Proxy | SettingsSection::Network => {
                self.proxy.proxy_error.as_ref().map(|error| {
                    (
                        error,
                        self.proxy.proxy_port_taken,
                        "The proxy did not start",
                    )
                })
            }
            _ => None,
        };
        if let Some((error, port_taken, what)) = failure {
            let message = if port_taken {
                rust_i18n::t!("ui.feedback.try_port", error = (error).to_string()).to_string()
            } else {
                rust_i18n::t!(
                    "ui.extra.settings_failure",
                    what = (what).to_string(),
                    error = (error).to_string()
                )
                .to_string()
            };
            return (message.into(), theme.danger, true);
        }
        let label = crate::i18n::text(label);
        let message = if pristine {
            rust_i18n::t!("ui.label.settings_default", label = (label).to_string()).to_string()
        } else {
            rust_i18n::t!("ui.label.settings_reset", label = (label).to_string()).to_string()
        };
        (message.into(), theme.tertiary, false)
    }
}
fn size_hint(which: SizeField, what: &str, line_height: Option<f32>) -> String {
    let range = which.range();
    let span = rust_i18n::t!(
        "ui.hint.size_range",
        what = crate::i18n::text(what),
        min = format!("{:.0}", range.start()),
        max = format!("{:.0}", range.end())
    )
    .to_string();
    match line_height {
        Some(line) => rust_i18n::t!(
            "ui.hint.line_range",
            span = span,
            line = format!("{line:.0}")
        )
        .to_string(),
        None => format!("{span}."),
    }
}
impl Workspace {
    fn render_size_control(
        &self,
        which: SizeField,
        theme: &Theme,
        _: &Typography,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        div()
            .flex()
            .items_center()
            .gap(ui::space().xs)
            .child(
                div()
                    .id(SharedString::from(format!("{}-field", which.id())))
                    .test_support()
                    .debug_selector(move || format!("{}-field", which.id()))
                    .w(px(SIZE_FIELD_WIDTH))
                    .h(px(ControlSize::Medium.height()))
                    .rounded(theme.radius_compact)
                    .bg(theme.elevated)
                    .font_features(ui::tabular_figures())
                    .child(self.size_field(which).clone()),
            )
            .into_any_element()
    }
    fn render_timeout_control(
        &self,
        theme: &Theme,
        _: &Typography,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        div()
            .flex()
            .items_center()
            .gap(ui::space().xs)
            .child(
                div()
                    .id("timeout-field")
                    .test_support()
                    .debug_selector(|| "timeout-field".into())
                    .w(px(SIZE_FIELD_WIDTH))
                    .h(px(ControlSize::Medium.height()))
                    .rounded(theme.radius_compact)
                    .bg(theme.elevated)
                    .font_features(ui::tabular_figures())
                    .child(self.settings_form.timeout_field.clone()),
            )
            .into_any_element()
    }
}
const SIZE_FIELD_WIDTH: f32 = 96.0;
