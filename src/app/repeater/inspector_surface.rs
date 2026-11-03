use super::*;
use crate::ui::{ButtonStyle, Named as _};
use gpui_kit::{IntoElement, div, prelude::*};

impl Workspace {
    pub(in crate::app) fn render_request_inspector(
        &self,
        theme: &crate::theme::Theme,
        typography: &crate::theme::Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let compact =
            self.workspace_width(window) < 900.0 * self.settings.appearance.text_size / 13.0;
        let mut panel = div()
            .w_72()
            .flex_none()
            .min_h_0()
            .border_l_1()
            .border_color(theme.hairline())
            .flex()
            .flex_col()
            .when(compact, |panel| {
                panel.w_full().h_96().border_l_0().border_t_1()
            });
        panel = panel.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(ui::space().xs)
                .p(ui::space().sm)
                .child(
                    div()
                        .text_size(typography.ui_size)
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(crate::i18n::text("Inspector")),
                )
                .child(
                    ButtonStyle::Ghost
                        .button("refresh-inspector", "Refresh fields", None, true, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.refresh_request_inspector(cx))),
                )
                .child(
                    ui::icon_button("close-inspector", crate::assets::Icon::Close, false, theme)
                        .named("Hide Inspector", None)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_request_inspector(window, cx)
                        })),
                ),
        );
        let Some(page) = self.request_inspector_page() else {
            return panel
                .child(crate::i18n::text("Refresh fields to inspect this request."))
                .into_any_element();
        };
        let row_theme = *theme;
        let row_typography = typography.clone();
        let document = page.document.clone();
        let selected = page.selected;
        let rows = gpui_kit::component::v_virtual_list(
            cx.entity(),
            "inspector-fields",
            page.row_sizes.clone(),
            move |_, range, _, cx| {
                range
                    .filter_map(|ix| {
                        let field = document.fields().get(ix)?;
                        let label = format!(
                            "{} · {}",
                            crate::i18n::text(field.kind().label()),
                            field.name()
                        );
                        Some(
                            ui::data_choice(
                                ("inspector-field", ix),
                                label,
                                selected == Some(ix),
                                &row_theme,
                                &row_typography,
                                cx,
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_request_inspector_field(ix, cx)
                            }))
                            .into_any_element(),
                        )
                    })
                    .collect()
            },
        )
        .track_scroll(&page.scroll)
        .flex_none()
        .h_32()
        .when(compact, |rows| rows.h_16());
        panel = panel.child(rows);
        let mut detail = div()
            .id("inspector-field-detail")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .p(ui::space().sm);
        let mut footer = None;
        if page.stale {
            detail = detail.child(div().text_color(theme.warning).child(crate::i18n::text(
                "Raw request changed. Refresh the Inspector before applying.",
            )));
        }
        for notice in [
            page.document.body_notice(),
            page.feedback,
            page.preview_error.map(|e| e.message()),
        ]
        .into_iter()
        .flatten()
        {
            detail = detail.child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(crate::i18n::text(notice)),
            );
        }
        if let Some(ix) = page.selected {
            let field = &page.document.fields()[ix];
            let range = field.range();
            detail = detail.child(format!("{} · {}..{}", field.name(), range.start, range.end));
            if let Some(disabled) = page.disabled.last() {
                detail = detail.child(format!(
                    "{}: {}",
                    crate::i18n::text("Last disabled field"),
                    disabled.name()
                ));
            }
            let mut actions = div().flex().flex_wrap().gap(ui::space().xs);
            for (id, label, action) in [
                ("apply-field", "Apply", 0),
                ("reset-field", "Reset field", 1),
                ("disable-field", "Disable field", 2),
                ("restore-field", "Restore last field", 3),
                ("mark-field", "Mark for Intruder", 4),
                ("copy-field", "Copy raw value", 5),
                ("copy-decoded-field", "Copy decoded value", 6),
            ] {
                actions =
                    actions.child(
                        (if action == 0 {
                            ButtonStyle::Filled
                        } else {
                            ButtonStyle::Ghost
                        })
                        .button(
                            id,
                            label,
                            None,
                            !page.stale
                                && match action {
                                    0 => field.is_editable(),
                                    2 => field.is_disablable(),
                                    3 => !page.disabled.is_empty(),
                                    _ => true,
                                }
                                || matches!(action, 1 | 5 | 6),
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| match action {
                            0 => this.apply_request_inspector_field(cx),
                            1 => this.reset_request_inspector_field(cx),
                            2 => this.disable_request_inspector_field(cx),
                            3 => this.restore_request_inspector_field(cx),
                            4 => this.mark_request_inspector_intruder(cx),
                            5 => this.copy_request_inspector_value(false, cx),
                            _ => this.copy_request_inspector_value(true, cx),
                        })),
                    );
            }
            detail =
                detail.child(
                    div()
                        .flex()
                        .gap(ui::space().xs)
                        .child(
                            ui::toggle_chip(
                                "field-raw-mode",
                                "Raw value",
                                !page.decoded_mode,
                                theme,
                                typography,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_request_inspector_mode(false, cx)
                            })),
                        )
                        .child(
                            ui::toggle_chip(
                                "field-decoded-mode",
                                "Decoded value",
                                page.decoded_mode,
                                theme,
                                typography,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.set_request_inspector_mode(true, cx)
                            })),
                        ),
                );
            footer = Some(actions);
            for (label, field) in [
                ("Raw value", &page.input),
                ("Encoding preview", &page.preview),
                ("Original raw value", &page.original_raw),
                ("Original decoded value", &page.original_decoded),
            ] {
                detail = detail.child(
                    div()
                        .flex_none()
                        .flex()
                        .flex_col()
                        .gap(ui::space().xs)
                        .child(crate::i18n::text(label))
                        .child(
                            ui::field(field.read(cx).focus_handle.is_focused(window), theme)
                                .h_16()
                                .child(field.clone()),
                        ),
                );
            }
        }
        if page.selected.is_none() && !page.disabled.is_empty() {
            detail = detail.child(
                ButtonStyle::Bordered
                    .button("restore-field", "Restore last field", None, !page.stale, cx)
                    .on_click(
                        cx.listener(|this, _, _, cx| this.restore_request_inspector_field(cx)),
                    ),
            );
        }
        panel
            .child(detail)
            .when_some(footer, |panel, actions| {
                panel.child(
                    div()
                        .flex_none()
                        .p(ui::space().sm)
                        .border_t_1()
                        .border_color(theme.hairline())
                        .child(actions),
                )
            })
            .id("request-inspector")
            .track_focus(&page.focus)
            .into_any_element()
    }
}
