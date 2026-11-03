use super::*;
use crate::ui::Named as _;
impl Workspace {
    pub(in crate::app) fn render_comparison_context(
        &self,
        index: usize,
        _theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let item = &self.comparer.items[index];
        let mut body = div()
            .id(("comparison-context", item.id))
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col();
        for block in &item.context {
            if block.hidden {
                let offset = block.range.start;
                body = body.child(
                    ButtonStyle::Ghost
                        .button(
                            ("expand-comparison-context", block.first_line),
                            format!(
                                "{} {}",
                                block.lines,
                                crate::i18n::text("unchanged lines · Expand")
                            ),
                            None,
                            true,
                            cx,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.comparer.differences_only = false;
                            if let Some(pane) = this.comparer.items[index].pane.as_ref() {
                                pane.reveal(offset, cx);
                            }
                            cx.notify();
                        })),
                );
            } else {
                body = body.child(
                    div()
                        .p(ui::space().sm)
                        .font_family(typography.mono.clone())
                        .text_size(typography.mono_size)
                        .child(item.raw[block.range.clone()].to_string()),
                );
            }
        }
        body
    }
    pub(in crate::app) fn render_comparison_controls(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let comparison = &self.comparer;
        let mut row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(ui::space().xs)
            .px(px(ui::BAND_INSET))
            .py(ui::space().sm)
            .child(
                ButtonStyle::Ghost
                    .small_button(
                        "previous-difference",
                        "Previous difference",
                        Some(Icon::ArrowUp),
                        !comparison.differences.is_empty(),
                        cx,
                    )
                    .on_click(
                        cx.listener(|this, _, _, cx| this.navigate_compare_difference(-1, cx)),
                    ),
            )
            .child(
                ButtonStyle::Ghost
                    .small_button(
                        "next-difference",
                        "Next difference",
                        Some(Icon::ArrowDown),
                        !comparison.differences.is_empty(),
                        cx,
                    )
                    .on_click(
                        cx.listener(|this, _, _, cx| this.navigate_compare_difference(1, cx)),
                    ),
            )
            .child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(format!(
                        "{} / {}",
                        comparison.difference.map(|ix| ix + 1).unwrap_or(0),
                        comparison.differences.len()
                    )),
            )
            .child(
                ui::toggle_chip(
                    "only-differences",
                    "Only differences",
                    comparison.differences_only,
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_compare_differences(cx))),
            )
            .child(
                ui::toggle_chip(
                    "pin-comparison",
                    "Pin baseline",
                    comparison.baseline.is_some(),
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.toggle_compare_baseline(cx))),
            )
            .child(
                ui::toggle_chip(
                    "comparison-rules",
                    "Ignore rules",
                    comparison.rules_open,
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.comparer.rules_open = !this.comparer.rules_open;
                    cx.notify();
                })),
            );
        if comparison.rules_enabled && !comparison.rules.is_empty() {
            row = row.child(format!(
                "{} / {}",
                comparison.ignored.0, comparison.ignored.1
            ));
        }
        let mut controls = div()
            .flex_none()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(theme.hairline())
            .child(row);
        if comparison.rules_open {
            let mut rules = div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(ui::space().xs)
                .px(px(ui::BAND_INSET))
                .py(ui::space().sm)
                .child(
                    ui::toggle_chip(
                        "enable-ignore-rules",
                        "Enable rules",
                        comparison.rules_enabled,
                        theme,
                        typography,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.set_compare_rules_enabled(!this.comparer.rules_enabled, cx)
                    })),
                )
                .child(
                    ui::field(
                        comparison
                            .rule_field
                            .read(cx)
                            .focus_handle
                            .is_focused(window),
                        theme,
                    )
                    .w_64()
                    .child(comparison.rule_field.clone()),
                )
                .child(
                    ButtonStyle::Bordered
                        .button("apply-ignore-rule", "Apply rule", None, true, cx)
                        .on_click(cx.listener(|this, _, _, cx| {
                            let source = this.comparer.rule_field.read(cx).text().to_string();
                            this.apply_compare_rule(&source, cx);
                        })),
                )
                .child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child("header:Date · json:/meta/request_id"),
                );
            for rule in &comparison.rules {
                let id = rule.id;
                rules = rules.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(ui::space().xs)
                        .child(
                            ui::data_choice(
                                ("ignore-rule", id),
                                rule.source.clone(),
                                rule.enabled,
                                theme,
                                typography,
                                cx,
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.toggle_compare_rule(id, cx)),
                            ),
                        )
                        .child(
                            ui::icon_button(("edit-ignore-rule", id), Icon::Pencil, false, theme)
                                .named("Edit rule", None)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.edit_compare_rule(id, cx)
                                })),
                        )
                        .child(
                            ui::icon_button(("remove-ignore-rule", id), Icon::Close, false, theme)
                                .named("Remove rule", None)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.remove_compare_rule(id, cx)
                                })),
                        ),
                );
            }
            controls = controls.child(rules);
        }
        if let Some(error) = comparison.rule_error {
            controls = controls.child(
                div()
                    .text_color(theme.danger)
                    .child(crate::i18n::text(error)),
            );
        }
        if comparison.json_rule_error {
            controls = controls.child(div().text_color(theme.warning).child(crate::i18n::text(
                "JSON rules could not be applied; original content is shown.",
            )));
        }
        controls
    }
}
