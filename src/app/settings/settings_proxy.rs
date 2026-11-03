//! Settings for the proxy listener: the root certificate, interception, scope and match and
//! replace.
use super::view::{setting_row, setting_row_with, settings_group};
use super::*;
use crate::assets::Icon;
use crate::theme::{Theme, Typography};
use crate::ui::switch;
use crate::ui::{self, ButtonStyle, Hint as _, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::{Context, FocusHandle, IntoElement, Window, div, prelude::*, px};

impl Workspace {
    pub(super) fn render_reset_proxy_confirmation(
        &self,
        theme: &Theme,
        typography: &Typography,
        panel: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.render_confirmation(
            self.proxy.confirm_reset_proxy,
            super::confirm::ConfirmSpec {
                key_context: "ResetProxy",
                title: "Reset proxy settings?".into(),
                detail: rust_i18n::t!(
                    "ui.hint.reset_proxy_port",
                    port = crate::proxy::DEFAULT_PORT.to_string()
                )
                .into(),
                cancel_id: "confirm-reset-proxy-cancel",
                cancel_label: "Cancel".into(),
                confirm_id: "confirm-reset-proxy",
                confirm_label: "Reset".into(),
                confirm_icon: None,
                destructive: true,
                extra_action: None,
                subject: None,
            },
            theme,
            typography,
            panel,
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.proxy.confirm_reset_proxy = false;
                cx.notify();
            }),
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.proxy.confirm_reset_proxy = false;
                this.reset_proxy(cx);
            }),
            cx,
        )
    }
    pub(super) fn render_regenerate_root_confirmation(
        &self,
        theme: &Theme,
        typography: &Typography,
        panel: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        self.render_confirmation(
            self.proxy.confirm_regenerate_root,
            super::confirm::ConfirmSpec {
                key_context: "RegenerateRoot",
                title: "Regenerate the root certificate?".into(),
                detail: "The current root and its key are replaced. Every browser that \
                    trusted the old one must trust the new one, and pages served through \
                    the proxy break until they do."
                    .into(),
                cancel_id: "confirm-regenerate-root-cancel",
                cancel_label: "Cancel".into(),
                confirm_id: "confirm-regenerate-root",
                confirm_label: "Regenerate".into(),
                confirm_icon: None,
                destructive: true,
                extra_action: None,
                subject: None,
            },
            theme,
            typography,
            panel,
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.proxy.confirm_regenerate_root = false;
                cx.notify();
            }),
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.proxy.confirm_regenerate_root = false;
                this.regenerate_root_certificate(cx);
            }),
            cx,
        )
    }
    pub(super) fn render_proxy_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        trigger: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let port = self.settings.proxy.port;
        let root = self.root_certificate();
        let reach = if self.settings.proxy.allow_lan {
            "Any device on your network can reach it (0.0.0.0)."
        } else {
            "Only this machine can reach it (127.0.0.1)."
        };
        let port_focused = self
            .settings_form
            .proxy_port_field
            .read(cx)
            .focus_handle
            .is_focused(window);
        let port_field = ui::card_checked_field(port_focused, self.proxy.proxy_port_taken, &theme)
            .debug_selector(|| "proxy-port-field".into())
            .w(px(96.0))
            .child(self.settings_form.proxy_port_field.clone());
        let root_detail = match &root {
            Some(root) => div()
                .id("root-fingerprint")
                .hint(ui::Tooltip::owned(
                    format!("SHA-256 {}", root.fingerprint).into(),
                ))
                .child(
                    rust_i18n::t!(
                        "ui.label.certificate_expiry",
                        p0 = (root.expires).to_string(),
                        p1 = (short_fingerprint(&root.fingerprint)).to_string()
                    )
                    .to_string(),
                )
                .into_any_element(),
            None => div()
                .child(crate::i18n::text(
                    "Created the first time the proxy starts.",
                ))
                .into_any_element(),
        };
        let root_buttons = div()
            .flex()
            .gap(ui::space().sm)
            .child(
                ButtonStyle::Bordered
                    .button(
                        "show-root",
                        crate::platform::file_manager_label(),
                        None,
                        root.is_some(),
                        cx,
                    )
                    .hinted("Reveal the folder that holds the root and its key", None)
                    .debug_selector(|| "show-root".into())
                    .when(root.is_some(), |button| {
                        button.on_click(
                            cx.listener(|this, _, _, cx| this.show_root_certificate_dir(cx)),
                        )
                    }),
            )
            .child(
                ButtonStyle::Bordered
                    .button("save-root", "Save", None, root.is_some(), cx)
                    .hinted("Write the root certificate to a file", Some("⇧⌘S"))
                    .when(root.is_some(), |button| {
                        button.on_click(cx.listener(|this, _, window, cx| {
                            this.save_root_certificate(&SaveRootCertificate, window, cx)
                        }))
                    }),
            );
        div()
            .flex()
            .flex_col()
            .gap(ui::space().lg)
            .child(
                settings_group(
                    "Listening",
                    None,
                )
                    .child(setting_row(
                        "Enable listening",
                        reach,
                        None,
                        switch(
                            "proxy-enabled",
                            self.settings.proxy.enabled,
                            crate::i18n::text("Enable listening"),
                            &theme,
                        )
                        .on_click(cx.listener(|this, wanted: &bool, _, cx| {
                            this.set_proxy_enabled(*wanted, cx);
                        }))
                        .into_any_element(),
                        cx,
                    ))
                    .child(setting_row(
                        "Port",
                        rust_i18n::t!("ui.hint.browser_proxy_address", port = (port).to_string()).to_string(),
                        None,
                        port_field.into_any_element(),
                        cx,
                    )),
            )
            .child(
                settings_group(
                    "Root certificate",
                    None,
                )
                    .child(setting_row(
                        "Recon root",
                        root_detail,
                        None,
                        root_buttons.into_any_element(),
                        cx,
                    ))
                    .child(setting_row(
                        "Regenerate root",
                        crate::i18n::text("Replaces the root and its key. Re-trust the new one; the old \
                         certificate stops working."),
                        None,
                        div()
                            .track_focus(trigger)
                            .child(
                                ButtonStyle::Bordered.button("regenerate-root", "Regenerate", None, root.is_some(), cx)
                                .hinted("Replace the root certificate and its key", None)
                                .debug_selector(|| "regenerate-root".into())
                                .when(root.is_some(), |button| {
                                    button.on_click(cx.listener(|this, _, _, cx| {
                                        this.confirm_regenerate_root_certificate(cx)
                                    }))
                                }),
                            )
                            .into_any_element(),
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_x(ui::space().xs)
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            // A bare text run cannot shrink in a wrapping row; give it a box that
                            // can, so a narrow window wraps the sentence instead of cutting it.
                            .child(
                                div()
                                    .min_w_0()
                                    .max_w_full()
                                    .child(crate::i18n::text("Browsers trust HTTPS through the proxy only after you trust this root.")),
                            )
                            .child(self.render_trust_help(&theme, typography, cx)),
                    ),
            )
            .into_any_element()
    }
    pub(super) fn render_trust_help(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let typography = typography.clone();
        let trigger = ui::link_button("trust-help", "How to trust it", &theme, &typography, cx)
            .hinted(
                if cfg!(target_os = "macos") {
                    "The three steps that make macOS trust the root"
                } else if cfg!(windows) {
                    "The three steps that make Windows trust the root"
                } else {
                    "How to import the root into a Linux browser or system trust store"
                },
                None,
            )
            .debug_selector(|| "trust-help".into());
        Popover::new("trust-help-popover")
            .rounded(theme.radius_surface)
            .anchor(gpui_kit::Anchor::BottomLeft)
            .arrow(true)
            .w(px(TRUST_HELP_WIDTH))
            .offset(px(TRUST_HELP_DROP))
            .trigger(trigger)
            .content(move |_, window, cx| {
                let scroll = window
                    .use_keyed_state("trust-help-scroll", cx, |_, _| {
                        gpui_kit::ScrollHandle::default()
                    })
                    .read(cx)
                    .clone();
                div()
                    .id("trust-help-content")
                    .test_support()
                    .debug_selector(|| "trust-help-content".into())
                    .w_full()
                    .flex()
                    .flex_col()
                    .max_h(super::logger_view::help_viewport_height(window))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .vertical_scrollbar(&scroll)
                    .child(trust_help(&theme, &typography))
            })
    }
    pub(super) fn render_intercept_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let mut default_state = ui::segmented_track(&theme);
        for (index, (candidate, label)) in InterceptDefault::ALL.into_iter().enumerate() {
            default_state = default_state.child(
                ui::segment(
                    ("intercept-default", index),
                    label,
                    candidate == self.settings.proxy.intercept.default_state,
                    &theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_intercept_default_state(candidate, cx);
                })),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(ui::space().lg)
            .child(
                settings_group(
                    "What is held",
                    Some(
                        "The Intercept switch on the Proxy page turns holding on and off; \
                         these rules decide what is held. WebSocket messages are recorded but not held.",
                    ),
                )
                .child(setting_row_with(
                    "Hold HTTP requests",
                    None,
                    None,
                    switch(
                        "intercept-requests",
                        self.settings.proxy.intercept.requests,
                        crate::i18n::text("Hold HTTP requests"),
                        &theme,
                    )
                    .on_click(cx.listener(|this, wanted: &bool, _, cx| {
                        this.set_intercept_requests(*wanted, cx);
                    }))
                    .into_any_element(),
                    cx,
                ))
                .child(setting_row_with(
                    "Hold HTTP responses",
                    None,
                    None,
                    switch(
                        "intercept-responses",
                        self.settings.proxy.intercept.responses,
                        crate::i18n::text("Hold HTTP responses"),
                        &theme,
                    )
                    .on_click(cx.listener(|this, wanted: &bool, _, cx| {
                        this.set_intercept_responses(*wanted, cx);
                    }))
                    .into_any_element(),
                    cx,
                ))
                .child(setting_row(
                    "In global scope",
                    crate::i18n::text("Only hold traffic whose host matches the project Scope list."),
                    None,
                    switch(
                        "intercept-in-scope-only",
                        self.settings.proxy.intercept.in_scope_only,
                        crate::i18n::text("Limit Intercept to project Scope"),
                        &theme,
                    )
                    .on_click(cx.listener(|this, wanted: &bool, _, cx| {
                        this.set_intercept_in_scope_only(*wanted, cx);
                    }))
                    .into_any_element(),
                    cx,
                ))
                .child(self.render_host_list(
                    "Hosts",
                    "Empty holds every host; example.com also covers its subdomains.",
                    &self.settings.proxy.intercept.hosts,
                    HostList::Intercept,
                    &theme,
                    typography,
                    window,
                    cx,
                )),
            )
            .child(
                settings_group(
                    "On launch",
                    None,
                ).child(setting_row_with(
    "Intercept starts",
    None,
    None,
    default_state.into_any_element(),
    cx,
)),
            )
            .into_any_element()
    }
    pub(super) fn render_scope_settings(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        div()
            .flex()
            .flex_col()
            .gap(ui::space().lg)
            .child(
                settings_group("In scope", None).child(self.render_host_list(
                    "Hosts",
                    "example.com also covers its subdomains. Empty means everything is in scope.",
                    &self.settings.scope.hosts,
                    HostList::Scope,
                    &theme,
                    typography,
                    window,
                    cx,
                )),
            )
            .into_any_element()
    }
    pub(in crate::app) fn render_match_replace(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let inset = ui::space().md;
        let head = div()
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .px(inset)
            .py(ui::space().sm)
            .child(
                ButtonStyle::Bordered
                    .button("add-rule", "Add rule", Some(Icon::Plus), true, cx)
                    .debug_selector(|| "add-rule".into())
                    .on_click(cx.listener(|this, _, _, cx| this.add_rule(cx))),
            );
        const ON_WIDTH: f32 = 40.0;
        const WHERE_WIDTH: f32 = 112.0;
        const REMOVE_WIDTH: f32 = 28.0;
        // The same white card as every other settings group.
        let mut card = div()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded(theme.radius_card)
            .bg(theme.elevated)
            .border_1()
            .border_color(theme.hairline())
            .child(head);
        if !self.settings.proxy.rules.is_empty() {
            card = card.child(
                ui::table_head(&theme, typography)
                    .px(inset)
                    .child(ui::table_cell(Some(ON_WIDTH), false).child(crate::i18n::text("On")))
                    .child(
                        ui::table_cell(Some(WHERE_WIDTH), false).child(crate::i18n::text("Where")),
                    )
                    .child(ui::table_cell(None, false).child(crate::i18n::text("Match")))
                    .child(ui::table_cell(None, false).child(crate::i18n::text("Replace")))
                    .child(ui::table_cell(Some(REMOVE_WIDTH), false)),
            );
        }
        for (index, rule) in self.settings.proxy.rules.iter().enumerate() {
            let Some(row) = self.settings_form.rule_rows.get(index) else {
                continue;
            };
            let find_focused = row.find.read(cx).focus_handle.is_focused(window);
            let replace_focused = row.replace.read(cx).focus_handle.is_focused(window);
            let was_regex = rule.regex;
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .px(inset)
                    .py(ui::space().xs)
                    .border_t_1()
                    .border_color(theme.hairline())
                    .child(
                        ui::table_cell(Some(ON_WIDTH), false).child(
                            ui::switch(
                                ("rule-on", index),
                                rule.enabled,
                                crate::i18n::text("Enable this rule"),
                                &theme,
                            )
                            .on_click(cx.listener(
                                move |this, wanted: &bool, _, cx| {
                                    this.toggle_rule(index, *wanted, cx)
                                },
                            )),
                        ),
                    )
                    .child(
                        ui::table_cell(Some(WHERE_WIDTH), false).child(
                            ButtonStyle::Bordered
                                .small_button(
                                    ("rule-where", index),
                                    rule.part.label(),
                                    None,
                                    true,
                                    cx,
                                )
                                .hinted("Cycle where this rule applies", None)
                                .debug_selector(move || format!("rule-where-{index}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.cycle_rule_part(index, cx)
                                })),
                        ),
                    )
                    .child(
                        ui::table_cell(None, false)
                            .gap(ui::space().xs)
                            .child(
                                ui::toggle_chip(
                                    ("rule-regex", index),
                                    ".*",
                                    rule.regex,
                                    &theme,
                                    typography,
                                    cx,
                                )
                                .named("Treat the match as a regular expression", None)
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.toggle_rule_regex(index, !was_regex, cx)
                                    },
                                )),
                            )
                            .child(
                                ui::card_field(find_focused, &theme)
                                    .flex_1()
                                    .debug_selector(move || format!("rule-find-{index}"))
                                    .font_family(typography.mono.clone())
                                    .child(row.find.clone()),
                            ),
                    )
                    .child(
                        ui::table_cell(None, false).child(
                            ui::card_field(replace_focused, &theme)
                                .flex_1()
                                .debug_selector(move || format!("rule-replace-{index}"))
                                .font_family(typography.mono.clone())
                                .child(row.replace.clone()),
                        ),
                    )
                    .child(
                        ui::table_cell(Some(REMOVE_WIDTH), false).child(
                            ui::micro_button(("rule-remove", index), Icon::Close, &theme)
                                .named("Remove this rule", None)
                                .debug_selector(move || format!("rule-remove-{index}"))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.remove_rule(index, cx)),
                                ),
                        ),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(ui::space().xs)
            .child(
                div()
                    .px(inset)
                    .text_size(typography.small)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.tertiary)
                    .child(crate::i18n::text("Match & replace")),
            )
            .child(card)
            .into_any_element()
    }
}
const TRUST_HELP_WIDTH: f32 = 300.0;
const TRUST_HELP_DROP: f32 = 8.0;
fn trust_help(theme: &Theme, typography: &Typography) -> gpui_kit::Div {
    let theme = *theme;
    let small = typography.small;
    let step = move |number: &'static str, text: &'static str| {
        div()
            .flex()
            .gap(ui::space().sm)
            .text_size(small)
            .text_color(theme.label)
            .child(
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.tertiary)
                    .child(number),
            )
            .child(div().flex_1().min_w_0().child(crate::i18n::text(text)))
    };
    div()
        .w_full()
        .relative()
        .flex()
        .flex_col()
        .flex_none()
        .gap(ui::space().sm)
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(theme.label)
                .child(crate::i18n::text(if cfg!(target_os = "macos") {
                    "Trust the root on macOS"
                } else if cfg!(windows) {
                    "Trust the root on Windows"
                } else {
                    "Trust the root on Linux"
                })),
        )
        .child(step(
            "1.",
            if cfg!(target_os = "macos") {
                "Save it, then open the file. Keychain Access adds it to your login keychain."
            } else if cfg!(windows) {
                "Open the saved certificate and choose Install Certificate."
            } else {
                "Save the root certificate. Choose the trust store used by your browser or HTTP client."
            },
        ))
        .child(step(
            "2.",
            if cfg!(target_os = "macos") {
                "Find it in Keychain Access under Certificates and open it."
            } else if cfg!(windows) {
                "Choose Current User, then place it in Trusted Root Certification Authorities."
            } else {
                "In Firefox, open Settings → Privacy & Security → Certificates → View Certificates → Authorities, and import it for identifying websites."
            },
        ))
        .child(step(
            "3.",
            if cfg!(target_os = "macos") {
                "Open Trust and set “When using this certificate” to “Always Trust”."
            } else if cfg!(windows) {
                "Finish the wizard and restart the browser. Firefox may need a separate import."
            } else {
                "For other clients, follow their certificate settings or your distribution's trust-store instructions. Restart the client after importing."
            },
        ))
        .child(
            div()
                .pt(ui::space().sm)
                .border_t_1()
                .border_color(theme.hairline())
                .text_size(small)
                .text_color(theme.tertiary)
                .child(crate::i18n::text(
                    "Trusting this root means trusting anything it signs. Its key stays on \
                     this machine; Save writes the certificate only.",
                )),
        )
}
pub(super) fn short_fingerprint(fingerprint: &str) -> String {
    let bytes: Vec<&str> = fingerprint.split(':').collect();
    if bytes.len() <= 5 {
        return fingerprint.to_string();
    }
    format!(
        "{}…{}",
        bytes[..3].join(":"),
        bytes[bytes.len() - 2..].join(":")
    )
}
