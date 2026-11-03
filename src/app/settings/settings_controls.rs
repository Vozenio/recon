use super::*;
use crate::ui;
use gpui_kit::{IntoElement, div, px};
pub(super) const CONTROL_LANE: f32 = 200.0;
pub(super) fn settings_group(
    title: &'static str,
    description: Option<&'static str>,
) -> SettingsGroup {
    SettingsGroup {
        title,
        description,
        rows: Vec::new(),
    }
}
#[derive(IntoElement)]
pub(super) struct SettingsGroup {
    title: &'static str,
    description: Option<&'static str>,
    rows: Vec<gpui_kit::AnyElement>,
}
impl ParentElement for SettingsGroup {
    fn extend(&mut self, elements: impl IntoIterator<Item = gpui_kit::AnyElement>) {
        self.rows.extend(elements);
    }
}
impl RenderOnce for SettingsGroup {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let typography = cx.global::<Typography>();
        let inset = ui::space().md;
        let mut card = div()
            .min_w_0()
            .flex()
            .flex_col()
            // A soft fill with no outline; the page stays white around it.
            .rounded(theme.radius_card)
            .bg(theme.soft_fill());
        for (index, row) in self.rows.into_iter().enumerate() {
            if index > 0 {
                // A quiet rule, inset from both edges of the card.
                card = card.child(div().mx(inset).h(px(1.0)).bg(crate::theme::mix(
                    theme.soft_fill(),
                    theme.label,
                    0.09,
                )));
            }
            card = card.child(
                div()
                    .px(inset)
                    .py(ui::space().md + ui::space().xxs)
                    .child(row),
            );
        }
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .child(
                div()
                    .px(inset)
                    .text_size(typography.ui_size)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.label)
                    .child(crate::i18n::text(self.title)),
            )
            .child(card)
            .when_some(self.description, |group, description| {
                group.child(
                    div()
                        .px(inset)
                        .text_size(typography.small)
                        .text_color(theme.tertiary)
                        .child(crate::i18n::text(description)),
                )
            })
    }
}
pub(super) fn setting_row(
    title: &'static str,
    detail: impl IntoElement,
    problem: Option<SharedString>,
    control: gpui_kit::AnyElement,
    cx: &App,
) -> gpui_kit::Div {
    setting_row_with(title, Some(detail.into_any_element()), problem, control, cx)
}
pub(super) fn setting_row_with(
    title: &'static str,
    detail: Option<gpui_kit::AnyElement>,
    problem: Option<SharedString>,
    control: gpui_kit::AnyElement,
    cx: &App,
) -> gpui_kit::Div {
    let theme = cx.global::<Theme>();
    let typography = cx.global::<Typography>();
    let line = px(ui::ControlSize::Medium.height());
    div()
        .flex()
        .items_center()
        .gap(ui::space().lg)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .min_h(line)
                        .flex()
                        .items_center()
                        .font_weight(gpui_kit::FontWeight::MEDIUM)
                        .text_color(theme.label)
                        .child(crate::i18n::text(title)),
                )
                .when_some(detail, |column, detail| {
                    column.child(
                        div()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(detail),
                    )
                })
                .when_some(problem, |column, problem| {
                    column.child(
                        div()
                            .pt(ui::space().xxs)
                            .text_size(typography.small)
                            .text_color(theme.danger)
                            .child(problem),
                    )
                }),
        )
        .child(
            div()
                .flex_none()
                .min_h(line)
                .flex()
                .items_center()
                .justify_end()
                .child(control),
        )
}
pub(super) fn font_preview(typography: &Typography, theme: &Theme) -> gpui_kit::Div {
    // A light well inside the white settings card, not a heavy grey slab.
    ui::code_block(theme, typography)
        .bg(theme.elevated)
        .border_1()
        .border_color(theme.hairline())
        .text_size(typography.mono_size)
        .line_height(typography.line_height)
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .gap(ui::space().xs)
                .child(
                    div()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(theme.syntax_keyword)
                        .child("POST"),
                )
                .child(div().text_color(theme.label).child("/api/v1?id=0"))
                .child(div().text_color(theme.tertiary).child("HTTP/2")),
        )
        .child(
            div()
                .flex()
                .gap(ui::space().xs)
                .child(div().text_color(theme.syntax_key).child("{\"ok\":"))
                .child(div().text_color(theme.syntax_literal).child("true,"))
                .child(div().text_color(theme.syntax_key).child("\"n\":"))
                .child(div().text_color(theme.syntax_number).child("1234}")),
        )
}
