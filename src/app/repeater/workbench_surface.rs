use super::*;
use crate::assets::Icon;

impl Workspace {
    pub(in crate::app) fn render_repeater_workbench(
        &self,
        message: impl IntoElement,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let tab = self.active_tab();
        let fields = &self.repeater.workbench;
        let mut page = div().size_full().min_h_0().flex().flex_col();
        if fields.groups_open || fields.profiles_open {
            let mut config = div()
                .id("repeater-configuration")
                .max_h_64()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(ui::space().sm)
                .p(ui::space().sm)
                .border_b_1()
                .border_color(theme.hairline());
            if fields.groups_open {
                let mut groups = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui::space().xs)
                    .child(
                        ui::field(
                            fields.group_name.read(cx).focus_handle.is_focused(window),
                            theme,
                        )
                        .w_48()
                        .child(fields.group_name.clone()),
                    )
                    .child(
                        ButtonStyle::Bordered
                            .button("new-request-group", "Create group", None, true, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.create_request_group(cx))),
                    )
                    .child(
                        ButtonStyle::Bordered
                            .button("ungroup-request", "Ungroup", None, tab.group.is_some(), cx)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab_mut().group = None;
                                this.schedule_save(cx);
                                cx.notify();
                            })),
                    );
                for group in &self.repeater.groups {
                    let id = group.id;
                    groups = groups.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(ui::space().xs)
                            .child(
                                ui::data_choice(
                                    ("request-group", id),
                                    group.name.clone(),
                                    tab.group == Some(id),
                                    theme,
                                    typography,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.active_tab_mut().group = Some(id);
                                        this.schedule_save(cx);
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                ui::icon_button(("rename-group", id), Icon::Pencil, false, theme)
                                    .named("Rename group", None)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.rename_request_group(id, cx)
                                    })),
                            )
                            .child(
                                ui::icon_button(("remove-group", id), Icon::Close, false, theme)
                                    .named("Remove group", None)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.remove_request_group(id, cx)
                                    })),
                            ),
                    );
                }
                config = config.child(groups);
                let mut requests = div().flex().flex_wrap().gap(ui::space().xs);
                for (ix, item) in self
                    .repeater
                    .tabs
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| item.group == tab.group)
                {
                    requests = requests.child(
                        ButtonStyle::Bordered
                            .button(
                                ("group-request", item.request.entity_id()),
                                derive_tab_label(item.request.read(cx).text()),
                                None,
                                true,
                                cx,
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select_tab(ix, window, cx)
                            })),
                    );
                }
                config = config.child(requests);
            }
            if fields.profiles_open {
                let mut profiles = div().flex().flex_wrap().items_center().gap(ui::space().xs);
                for (label, selection) in [
                    (
                        "Manual · original headers",
                        crate::identity::Selection::Manual,
                    ),
                    (
                        "Anonymous · credentials removed",
                        crate::identity::Selection::Anonymous,
                    ),
                ] {
                    let selected = tab.identity == selection;
                    profiles = profiles.child(
                        ui::toggle_chip(label, label, selected, theme, typography, cx).on_click(
                            cx.listener(move |this, _, _, cx| {
                                this.active_tab_mut().identity = selection.clone();
                                this.schedule_save(cx);
                                cx.notify();
                            }),
                        ),
                    );
                }
                for profile in self.repeater.profiles.entries() {
                    let id = profile.id();
                    profiles = profiles.child(
                        ui::data_choice(
                            ("session-profile", id),
                            profile.name().to_string(),
                            tab.identity == crate::identity::Selection::Profile(id),
                            theme,
                            typography,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if this.profile_configuration_dirty(cx) {
                                this.report_failure(
                                    "Save or discard session profile changes first",
                                    cx,
                                );
                                return;
                            }
                            this.active_tab_mut().identity =
                                crate::identity::Selection::Profile(id);
                            this.edit_session_profile(Some(id), cx);
                            this.schedule_save(cx);
                            cx.notify();
                        })),
                    );
                }
                config = config.child(profiles).child(div().text_size(typography.small).text_color(theme.secondary).child("Cookie and Authorization values are saved in this project. Profiles remain unverified."));
                let mut inputs = div().flex().flex_wrap().gap(ui::space().sm);
                for (label, field) in [
                    ("Name", &fields.profile_name),
                    ("Cookie", &fields.profile_cookie),
                    ("Authorization", &fields.profile_token),
                    ("Expiry", &fields.profile_expiry),
                ] {
                    inputs = inputs.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(ui::space().xs)
                            .w_48()
                            .child(crate::i18n::text(label))
                            .child(
                                ui::field(field.read(cx).focus_handle.is_focused(window), theme)
                                    .child(field.clone()),
                            ),
                    );
                }
                if let Some(id) = fields.editing_profile
                    && let Some(profile) = self.repeater.profiles.get(id)
                {
                    config = config.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(ui::space().sm)
                            .child(format!(
                                "{} · {}",
                                profile.origin(),
                                profile.cookie_count(crate::project::now())
                            ))
                            .child(
                                ButtonStyle::Bordered
                                    .button(
                                        "clear-profile-cookies",
                                        "Clear cookies",
                                        None,
                                        true,
                                        cx,
                                    )
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if this.profile_configuration_dirty(cx) {
                                            this.report_failure(
                                                "Save or discard session profile changes first",
                                                cx,
                                            );
                                            return;
                                        }
                                        if let Some(profile) = this.repeater.profiles.get_mut(id) {
                                            profile.clear_cookies();
                                        }
                                        this.repeater.workbench.loaded_profile_fields = None;
                                        this.edit_session_profile(Some(id), cx);
                                        this.schedule_save(cx);
                                        cx.notify();
                                    })),
                            ),
                    );
                }
                config = config.child(inputs).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(ui::space().xs)
                        .child(
                            ButtonStyle::Bordered
                                .button("save-session-profile", "Save profile", None, true, cx)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.save_session_profile(cx)),
                                ),
                        )
                        .child(
                            ButtonStyle::Bordered
                                .button("new-session-profile", "New profile", None, true, cx)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.edit_session_profile(None, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            ButtonStyle::Bordered
                                .button(
                                    "discard-session-profile",
                                    "Discard changes",
                                    None,
                                    true,
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let id = this.repeater.workbench.editing_profile;
                                    this.repeater.workbench.loaded_profile_fields = None;
                                    this.edit_session_profile(id, cx);
                                    cx.notify();
                                })),
                        )
                        .child(
                            ButtonStyle::Danger
                                .button(
                                    "delete-session-profile",
                                    "Delete profile",
                                    None,
                                    fields.editing_profile.is_some(),
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(id) = this.repeater.workbench.editing_profile {
                                        this.repeater.profiles.remove(id);
                                        this.repeater.workbench.loaded_profile_fields = None;
                                        this.edit_session_profile(None, cx);
                                        this.schedule_save(cx);
                                        cx.notify();
                                    }
                                })),
                        ),
                );
            }
            page = page.child(config);
        }
        let compact =
            self.workspace_width(window) < 900.0 * self.settings.appearance.text_size / 13.0;
        let mut body = div()
            .flex()
            .items_stretch()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .when(compact, |body| body.flex_col());
        if tab.history_open {
            // A card like every other pane, one page inset from the window's edge; the message
            // cards beside it bring their own inset, which is the gap between the two.
            let mut history = ui::card(theme)
                .id("repeater-send-history")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(ui::space().xs)
                .p(ui::space().sm);
            for (ix, exchange) in tab.history.iter().enumerate() {
                let label = format!(
                    "{} · {} · {} B",
                    ix + 1,
                    exchange
                        .status
                        .map(|code| code.to_string())
                        .unwrap_or_else(|| "—".into()),
                    exchange.response.len()
                );
                history = history.child(
                    ui::data_choice(
                        ("send-history", ix),
                        label,
                        tab.cursor == ix,
                        theme,
                        typography,
                        cx,
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_repeater_exchange(ix, cx)),
                    ),
                );
            }
            body = body.child(
                div()
                    .flex_none()
                    .py(gpui_kit::px(ui::BAND_INSET))
                    .when(!compact, |rail| {
                        rail.w(gpui_kit::px(192.0 + ui::BAND_INSET))
                            .pl(gpui_kit::px(ui::BAND_INSET))
                    })
                    .when(compact, |rail| {
                        rail.w_full()
                            .h(gpui_kit::px(96.0 + 2.0 * ui::BAND_INSET))
                            .px(gpui_kit::px(ui::BAND_INSET))
                    })
                    .child(history),
            );
        }
        let room = fields.room.clone();
        let owner = cx.entity().downgrade();
        let probe = ui::anchor_probe(move |bounds, _, cx| {
            let size = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            if room.replace(Some(size)) != Some(size) {
                cx.defer(move |cx| {
                    let _ = owner.update(cx, |this, cx| {
                        if this.settings.window.request_size.is_none() {
                            this.columns_hold.reset();
                        }
                        if this.settings.window.request_height.is_none() {
                            this.rows_hold.reset();
                        }
                        cx.notify();
                    });
                });
            }
        });
        let main = div().flex_1().min_w_0().min_h_0().flex().flex_col().child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .child(message)
                .child(probe),
        );
        body = body.child(main);
        if self.request_inspector_is_open() {
            body = body.child(self.render_request_inspector(theme, typography, window, cx));
        }
        page.child(body)
    }
}
