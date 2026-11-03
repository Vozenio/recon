use super::*;

impl Workspace {
    pub(super) fn render_resource_detail(
        &mut self,
        compact: bool,
        detail: bool,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let (name_error, duration_error) = self.resource_field_errors(cx);
        let show_name_error =
            self.resources.validation_shown || !self.resources.name.read(cx).text().is_empty();
        let selected = self
            .resources
            .selected
            .filter(|_| detail)
            .and_then(|id| self.resources.store.entries.iter().find(|r| r.id == id))
            .cloned();
        let mut right = ui::work_panel(theme)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .debug_selector(|| "resource-detail".into());
        let title = if self.resources.editing {
            Self::resource_form_title(self.resources.kind, self.resources.selected.is_some())
        } else {
            selected
                .as_ref()
                .map(|r| r.name.clone())
                .unwrap_or_else(|| crate::i18n::text("Shared across projects"))
        };
        let mut header = ui::panel_header(typography)
            .when(compact && detail, |header| {
                header.child(
                    ui::icon_button("resources-back", Icon::ChevronLeft, false, theme)
                        .named("Back to resources", None)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.navigate_resource(ResourceNavigation::Close, window, cx)
                        })),
                )
            })
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_ellipsis()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .debug_selector(|| "resource-detail-title".into())
                    .child(title),
            );
        if !self.resources.editing
            && let Some(resource) = &selected
        {
            let id = resource.id;
            let target = MenuTarget::Resource(id);
            header = header
                .child(
                    ButtonStyle::Bordered
                        .button(
                            "resource-edit",
                            if resource.status(crate::project::now()) == "needs_input" {
                                crate::i18n::text("Fill in")
                            } else if resource.kind == ResourceKind::Guide {
                                rust_i18n::t!("ui.action.edit_info").into_owned()
                            } else {
                                crate::i18n::text("Edit")
                            },
                            None,
                            true,
                            cx,
                        )
                        .debug_selector(|| "resource-edit".into())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate_resource(ResourceNavigation::Edit(id), window, cx)
                        })),
                )
                .child(self.more_menu_button("resource-more", target, theme, cx));
        }
        if (self.resources.editing && self.resources.kind == ResourceKind::Guide)
            || (!self.resources.editing
                && selected
                    .as_ref()
                    .is_some_and(|resource| resource.kind == ResourceKind::Guide))
        {
            header = header.child(self.document_view_button(
                crate::app::document_view::DocumentKind::Resource,
                &self.resources.document,
                theme,
                cx,
            ));
        }
        if detail {
            header = header.child(
                ui::icon_button("resource-close", Icon::Close, false, theme)
                    .debug_selector(|| "resource-close".into())
                    .named("Close", Some("⎋"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.navigate_resource(ResourceNavigation::Close, window, cx)
                    })),
            );
        }
        right = right.child(header);
        let guide = if self.resources.editing {
            self.resources.kind == ResourceKind::Guide
        } else {
            selected
                .as_ref()
                .is_some_and(|r| r.kind == ResourceKind::Guide)
        };
        // Metadata and document own separate scroll positions. Expanding record
        // information must not push the actual instructions out of the window.
        let row_height = f32::from(typography.ui_size) * 1.5;
        let chrome = ui::TOP_ROW_HEIGHT
            + ui::APPLICATION_MENU_HEIGHT
            + self.status_bar_height()
            + 2.0 * f32::from(ui::space().md)
            + 3.0 * (ControlSize::Medium.height() + 2.0 * PANE_PAD);
        let document_minimum =
            row_height * 4.0 + 18.0 + ControlSize::Medium.height() + 2.0 * PANE_PAD;
        let metadata_cap =
            (f32::from(window.viewport_size().height) - chrome - document_minimum).max(0.0);
        let mut document: Option<AnyElement> = None;
        let mut content = div()
            .id("resource-detail-scroll")
            .debug_selector(|| "resource-detail-scroll".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .when(!guide, |el| {
                el.overflow_y_scroll()
                    .track_scroll(&self.resources.scroll)
                    .child(
                        gpui_kit::component::scroll::Scrollbar::vertical(&self.resources.scroll)
                            .id("resource-detail-scrollbar"),
                    )
            });
        let editing_hidden = self.resource_changed(cx)
            && self
                .resources
                .selected
                .is_some_and(|id| !self.visible_resource_ids(cx).contains(&id));
        let mut body = div()
            .flex()
            .flex_col()
            .w_full()
            .min_w_0()
            .flex_none()
            .gap(ui::space().sm)
            .p(px(PANE_PAD))
            .when(!guide, |body| body.max_w(gpui_kit::rems(44.0)))
            .when(editing_hidden, |body| body.child(
                div().text_size(typography.small).text_color(theme.warning)
                    .child(crate::i18n::text("This draft is outside the current filters. Save or cancel to continue browsing."))
                    .debug_selector(|| "resource-filtered-draft".into())
            ));
        if self.resources.editing {
            body = body
                .child(
                    gpui_kit::component::form::field()
                        .label(crate::i18n::text("Name"))
                        .child(
                            ui::input_frame(
                                self.resources.name.read(cx).focus_handle.is_focused(window),
                                show_name_error && name_error.is_some(),
                                gpui_kit::component::Size::Small,
                                theme,
                            )
                            .debug_selector(|| "resource-name".into())
                            .child(self.resources.name.clone()),
                        )
                        .when_some(
                            name_error.clone().filter(|_| show_name_error),
                            |el, error| {
                                el.child(
                                    div()
                                        .debug_selector(|| "resource-name-error".into())
                                        .text_size(typography.small)
                                        .text_color(theme.danger)
                                        .child(crate::i18n::text(error)),
                                )
                            },
                        ),
                )
                .child(
                    gpui_kit::component::form::field()
                        .label(crate::i18n::text("Usage"))
                        .child(
                            ui::input_frame(
                                self.resources
                                    .description
                                    .read(cx)
                                    .focus_handle
                                    .is_focused(window),
                                false,
                                gpui_kit::component::Size::Medium,
                                theme,
                            )
                            // Three text rows plus Kit Textarea padding and the field border.
                            .h(px(((row_height * 3.0 + 18.0) / 4.0).ceil() * 4.0))
                            .debug_selector(|| "resource-description".into())
                            .child(self.resources.description.clone()),
                        ),
                );
            if self.resources.kind == ResourceKind::Credential {
                let masked = self
                    .resources
                    .credential
                    .read(cx)
                    .presentation()
                    .is_masked();
                // The same eye as the detail view, at the small size an action inside a field uses.
                let visibility = ui::micro_button(
                    "resource-secret-visibility",
                    if masked { Icon::Eye } else { Icon::EyeOff },
                    theme,
                )
                .debug_selector(|| "resource-secret-visibility".into())
                .accessibility_label(crate::i18n::text(if masked {
                    "Show secret"
                } else {
                    "Hide secret"
                }))
                .hinted("Show or hide secret", None)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.resources.credential.update(cx, |state, cx| {
                        state.toggle_masked(window, cx);
                    });
                }));
                body = body.child(
                    gpui_kit::component::form::field()
                        .label(rust_i18n::t!("ui.resources.secret_value").to_string())
                        .child(
                            div()
                                .id("resource-credential-menu")
                                .w_full()
                                .child(
                                    // Kit's own input draws a shorter box; frame it like the Name
                                    // field so every field in this form is one control tall.
                                    ui::input_frame(
                                        self.resources
                                            .credential
                                            .read(cx)
                                            .focus_handle(cx)
                                            .is_focused(window),
                                        false,
                                        gpui_kit::component::Size::Small,
                                        theme,
                                    )
                                    .debug_selector(|| "resource-credential-field".into())
                                    .child(
                                        Input::new(&self.resources.credential)
                                            .id("resource-credential")
                                            .appearance(false)
                                            .small()
                                            .suffix(visibility),
                                    ),
                                )
                                .context_menu({
                                    let credential = self.resources.credential.clone();
                                    move |menu, _, cx| {
                                        let input = credential.read(cx);
                                        ui::input_menu(
                                            menu,
                                            input.focus_handle(cx),
                                            input.context_menu_capabilities(),
                                        )
                                    }
                                }),
                        ),
                );
            } else if self.resources.kind == ResourceKind::Guide {
                let header = div()
                    .flex()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(div().flex_1().child(crate::i18n::text("Content")))
                    .children(self.document_save_status(
                        crate::app::document_view::DocumentKind::Resource,
                        theme,
                        typography,
                        cx,
                    ));
                let surface = div()
                    .flex_1()
                    .min_h_0()
                    .child(self.resources.document.clone())
                    .into_any_element();
                document = Some(
                    div()
                        .debug_selector(|| "resource-document".into())
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_h_0()
                        .min_w_0()
                        .gap(ui::space().xxs)
                        .p(px(PANE_PAD))
                        .child(
                            header
                                .text_size(typography.small)
                                .text_color(theme.secondary),
                        )
                        .child(surface)
                        .into_any_element(),
                );
            } else {
                body = body.child(
                    gpui_kit::component::form::field()
                        .label(crate::i18n::text("Value"))
                        .child(
                            ui::input_frame(
                                self.resources
                                    .content
                                    .read(cx)
                                    .focus_handle
                                    .is_focused(window),
                                false,
                                gpui_kit::component::Size::Medium,
                                theme,
                            )
                            .h(gpui_kit::rems(7.0))
                            .debug_selector(|| "resource-content".into())
                            .child(self.resources.content.clone()),
                        ),
                );
            }
            body = body
                .child(
                    gpui_kit::component::form::field()
                        .label(crate::i18n::text("Validity"))
                        .child(
                            div()
                                .debug_selector(|| "resource-expiry".into())
                                .w(gpui_kit::rems(16.0))
                                .child(
                                    Select::new(&self.resources.expiry)
                                        .bg(theme.soft_fill())
                                        .border_0()
                                        .w_full()
                                        .h(px(ControlSize::Medium.height()))
                                        .cursor(crate::ui::action_cursor(true)),
                                ),
                        ),
                )
                .when(
                    self.resources.expiry.read(cx).selected_value()
                        == Some(&ResourceChoice::Custom),
                    |body| {
                        body.child(
                            gpui_kit::component::form::field()
                                .label(crate::i18n::text("Valid for (minutes)"))
                                .child(
                                    ui::input_frame(
                                        self.resources
                                            .duration
                                            .read(cx)
                                            .focus_handle
                                            .is_focused(window),
                                        duration_error.is_some(),
                                        gpui_kit::component::Size::Small,
                                        theme,
                                    )
                                    .debug_selector(|| "resource-duration".into())
                                    .child(self.resources.duration.clone()),
                                )
                                .when_some(duration_error.clone(), |el, error| {
                                    el.child(
                                        div()
                                            .debug_selector(|| "resource-duration-error".into())
                                            .text_size(typography.small)
                                            .text_color(theme.danger)
                                            .child(crate::i18n::text(error)),
                                    )
                                }),
                        )
                    },
                );
        } else if let Some(resource) = &selected {
            let (symbol, tile) = resource_symbol(resource.kind);
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(ui::space().sm)
                        .text_color(theme.secondary)
                        .text_size(typography.small)
                        .child(ui::icon_tile(symbol, tile))
                        .child(div().child(crate::i18n::text(resource.kind.label())))
                        .when(
                            resource.status(crate::project::now()) != "available",
                            |row| {
                                row.child(div().text_color(theme.warning).child(crate::i18n::text(
                                    if resource.status(crate::project::now()) == "expired" {
                                        "Expired"
                                    } else {
                                        "Needs input"
                                    },
                                )))
                            },
                        ),
                )
                .when(!resource.description.is_empty(), |body| {
                    body.child(
                        div()
                            .text_color(theme.secondary)
                            .child(resource.description.clone()),
                    )
                });
            let id = resource.id;
            match resource.kind {
                ResourceKind::Guide => {
                    document = Some(
                        div()
                            .debug_selector(|| "resource-document".into())
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .p(px(PANE_PAD))
                            .children(self.document_save_status(
                                crate::app::document_view::DocumentKind::Resource,
                                theme,
                                typography,
                                cx,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .child(self.resources.document.clone()),
                            )
                            .into_any_element(),
                    );
                }
                ResourceKind::Variable | ResourceKind::Credential => {
                    let credential = resource.kind == ResourceKind::Credential;
                    let revealed = self.resources.revealed_secret == Some(id);
                    let label = if credential {
                        rust_i18n::t!("ui.resources.secret_value").to_string()
                    } else {
                        crate::i18n::text("Value")
                    };
                    body = body
                        .child(
                            div()
                                .text_size(typography.small)
                                .text_color(theme.secondary)
                                .child(label),
                        )
                        .child(
                            // Icon actions sit on the value's first line: the text box is one
                            // control tall and centres a single line, so a one-line value, its
                            // eye and its copy share a centre line; a longer value grows down.
                            div()
                                .flex()
                                .items_start()
                                .min_w_0()
                                .w_full()
                                .gap(ui::space().xxs)
                                .pl(ui::space().md)
                                .pr(ui::space().xs)
                                .py(ui::space().xs)
                                .rounded(theme.radius_compact)
                                .bg(theme.code_fill())
                                .border_1()
                                .border_color(theme.hairline())
                                .child(if credential {
                                    let text = if resource.value.is_empty() {
                                        crate::i18n::text("Needs input")
                                    } else if revealed {
                                        resource.value.clone()
                                    } else {
                                        "••••••••••••••••".to_string()
                                    };
                                    div()
                                        .id("resource-secret-detail-value")
                                        .test_support()
                                        .aria_label(text.clone())
                                        .flex_1()
                                        .min_w_0()
                                        .min_h(px(ControlSize::Medium.height()))
                                        .flex()
                                        .items_center()
                                        .font_family(typography.mono.clone())
                                        .child(text)
                                        .into_any_element()
                                } else {
                                    div()
                                        .debug_selector(|| "resource-detail-value".into())
                                        .flex_1()
                                        .min_w_0()
                                        .min_h(px(ControlSize::Medium.height()))
                                        .flex()
                                        .items_center()
                                        .font_family(typography.mono.clone())
                                        .child(resource.value.clone())
                                        .into_any_element()
                                })
                                .when(credential, |row| {
                                    row.child(
                                        ui::icon_button(
                                            "resource-secret-detail-visibility",
                                            if revealed { Icon::EyeOff } else { Icon::Eye },
                                            false,
                                            theme,
                                        )
                                        .debug_selector(|| {
                                            "resource-secret-detail-visibility".into()
                                        })
                                        // The hint stays put while it is open, so it names
                                        // both states; the spoken name follows the state.
                                        .accessibility_label(crate::i18n::text(if revealed {
                                            "Hide secret"
                                        } else {
                                            "Show secret"
                                        }))
                                        .hinted("Show or hide secret", None)
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.resources.revealed_secret =
                                                    if this.resources.revealed_secret == Some(id) {
                                                        None
                                                    } else {
                                                        Some(id)
                                                    };
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    ui::icon_button(
                                        "resource-copy-value",
                                        Icon::Copy,
                                        false,
                                        theme,
                                    )
                                    .named(
                                        if credential {
                                            "Copy secret value"
                                        } else {
                                            "Copy value"
                                        },
                                        None,
                                    )
                                    .debug_selector(|| "resource-copy-value".into())
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.run_resource_command(
                                                MenuCommand::ResourceCopyContent(id),
                                                window,
                                                cx,
                                            )
                                        },
                                    )),
                                ),
                        );
                    let reference = resource.reference();
                    body = body.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(ui::space().sm)
                            .child(
                                ButtonStyle::Bordered
                                    .button(
                                        "resource-copy-reference",
                                        "Copy reference",
                                        Some(Icon::Copy),
                                        true,
                                        cx,
                                    )
                                    .hint(ui::Tooltip::owned(reference.into()))
                                    .debug_selector(|| "resource-copy-reference".into())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.run_resource_command(
                                            MenuCommand::ResourceCopyReference(id),
                                            window,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                ButtonStyle::Bordered
                                    .button("resource-copy-agent", "Copy for Agent", None, true, cx)
                                    .debug_selector(|| "resource-copy-agent".into())
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.run_resource_command(
                                            MenuCommand::ResourceCopyForAgent(id),
                                            window,
                                            cx,
                                        )
                                    })),
                            ),
                    );
                }
            }
            if let Some(expires_at) = resource
                .expires_at
                .and_then(|t| i64::try_from(t).ok())
                .and_then(|t| jiff::Timestamp::from_second(t).ok())
            {
                let time = expires_at
                    .to_zoned(jiff::tz::TimeZone::system())
                    .strftime("%Y-%m-%d %H:%M %Z")
                    .to_string();
                body = body.child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child(format!("{}: {time}", crate::i18n::text("Expires"))),
                );
            }
        } else {
            body = body.child(crate::i18n::text(
                "Reuse guides, variables and credentials across projects. Agents discover them through MCP.",
            ));
        }
        if guide && self.resources.editing {
            let open = self.resources.info_open
                || (self.resources.validation_shown
                    && (name_error.is_some() || duration_error.is_some()));
            let properties = div()
                .flex_none()
                .min_w_0()
                .border_b_1()
                .border_color(theme.hairline())
                .child(
                    Collapsible::new()
                        .open(open)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(ui::space().sm)
                                .p(px(PANE_PAD))
                                .child(
                                    ButtonStyle::Ghost
                                        .button(
                                            "resource-info",
                                            "Record info",
                                            Some(if open {
                                                Icon::ChevronDown
                                            } else {
                                                Icon::ChevronRight
                                            }),
                                            true,
                                            cx,
                                        )
                                        .debug_selector(|| "resource-info".into())
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.resources.info_open = !this.resources.info_open;
                                            cx.notify();
                                        })),
                                )
                                .when(!open, |row| {
                                    row.child(
                                        div()
                                            .debug_selector(|| "resource-info-summary".into())
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(typography.small)
                                            .text_color(theme.secondary)
                                            .child(self.resources.name.read(cx).text().to_owned()),
                                    )
                                }),
                        )
                        .content(
                            div()
                                .id("resource-metadata-scroll")
                                .debug_selector(|| "resource-metadata-scroll".into())
                                .flex()
                                .flex_col()
                                .max_h(px(metadata_cap))
                                .overflow_y_scroll()
                                .track_scroll(&self.resources.form_scroll)
                                .child(
                                    gpui_kit::component::scroll::Scrollbar::vertical(
                                        &self.resources.form_scroll,
                                    )
                                    .id("resource-metadata-scrollbar"),
                                )
                                .child(body.pt(px(0.0))),
                        ),
                );
            content = content.child(properties);
        } else {
            content = content
                .child(body.when(guide, |el| el.border_b_1().border_color(theme.hairline())));
        }
        content = content.children(document);
        right = right.child(content);
        let mut footer = div()
            .debug_selector(|| "resource-edit-actions".into())
            .flex_none()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .p(ui::space().md)
            .border_t_1()
            .border_color(theme.hairline());
        if let Some(error) = &self.resources.error {
            footer = footer.child(div().text_color(theme.danger).child(error.clone()));
        }
        let mut actions = div().flex().flex_wrap().items_center().gap(ui::space().sm);
        if self.resources.editing {
            actions = actions.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .when(self.resource_changed(cx), |el| {
                        el.child(crate::i18n::text("Unsaved changes"))
                    }),
            );
            actions = actions.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        ButtonStyle::Bordered
                            .button(
                                "resource-edit-cancel",
                                if guide { "Close" } else { "Cancel" },
                                None,
                                true,
                                cx,
                            )
                            .debug_selector(|| "resource-edit-cancel".into())
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.navigate_resource(ResourceNavigation::Close, window, cx)
                            })),
                    )
                    .child(
                        ButtonStyle::Filled
                            .button(
                                "resource-save",
                                crate::i18n::text("Save"),
                                None,
                                self.resource_changed(cx) && self.resources.load_error.is_none(),
                                cx,
                            )
                            .debug_selector(|| "resource-save".into())
                            .named("Save", Some("⌘S"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.save_resource(cx);
                            })),
                    ),
            );
        }
        footer = footer.child(actions);
        if self.resources.editing || self.resources.error.is_some() {
            right = right.child(footer);
        }
        if selected.is_none() && !self.resources.editing {
            right = ui::work_panel(theme)
                .flex_1()
                .min_w_0()
                .min_h_0()
                .debug_selector(|| "resource-detail".into())
                .child(ui::empty_state(
                    "Select a resource",
                    "View its content, edit it or copy instructions for an Agent",
                    Icon::Book,
                    theme,
                    typography,
                ));
        }
        right
    }
}
