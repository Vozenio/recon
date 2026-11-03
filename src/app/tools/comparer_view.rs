//! The Comparer page: the item table, the two diff cards and the legend.
use super::{Icon, Workspace, items};
use crate::diff::Granularity;
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Hint as _};
use gpui_kit::{
    AnyElement, Context, Div, IntoElement, SharedString, TestSupportExt as _, Window, div,
    prelude::*, px,
};

impl Workspace {
    pub(super) fn render_comparer_granularity(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let grain = self.comparer.granularity;
        ui::segmented_track(theme)
            .debug_selector(|| "comparer-granularity".into())
            .child(
                ui::segment(
                    "comparer-words",
                    "Words",
                    grain == Granularity::Words,
                    theme,
                    typography,
                    cx,
                )
                .debug_selector(|| "comparer-words".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_compare_granularity(Granularity::Words, cx)
                })),
            )
            .child(
                ui::segment(
                    "comparer-bytes",
                    "Bytes",
                    grain == Granularity::Bytes,
                    theme,
                    typography,
                    cx,
                )
                .debug_selector(|| "comparer-bytes".into())
                .on_click(cx.listener(|this, _, _, cx| {
                    this.set_compare_granularity(Granularity::Bytes, cx)
                })),
            )
    }
    pub(super) fn render_comparer(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *theme;
        let body = div()
            .debug_selector(|| "comparer".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col();
        let count = self.comparer.items.len();
        let toolbar = ui::action_bar(&theme)
            .debug_selector(|| "comparer-actions".into())
            .child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(if count == 0 || self.comparer.selected.len() == 2 {
                        items(count)
                    } else {
                        rust_i18n::t!("ui.label.compare_selection", p0 = items(count)).to_string()
                    }),
            )
            .child(
                ButtonStyle::Ghost
                    .small_button("comparer-paste", "Paste text", Some(Icon::Plus), true, cx)
                    .debug_selector(|| "comparer-paste".into())
                    .on_click(cx.listener(|this, _, _, cx| this.paste_comparison(cx))),
            )
            .child(ui::toolbar_spacer())
            .child(self.render_comparer_granularity(&theme, typography, cx))
            .child(
                ButtonStyle::Danger
                    .button("comparer-clear", "Clear", Some(Icon::Trash), count > 0, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.clear_comparer(cx))),
            );
        // The top bar stays the same with nothing loaded, so the page does not change shape
        // when the first item arrives.
        if count == 0 {
            self.hoist_top_bar(toolbar);
            return body
                .child(ui::empty_state(
                    "Nothing to compare",
                    "Right-click a request or response and choose Send to Comparer.",
                    Icon::Diff,
                    &theme,
                    typography,
                ))
                .into_any_element();
        }
        let diff_region = match self.compared_pair() {
            None if self.comparer.selected.len() == 1 => self
                .compare_card(self.comparer.selected[0], false, &theme, typography, cx)
                .into_any_element(),
            Some(pair) => self.render_compare_cards(pair, &theme, typography, cx),
            None => ui::empty_state(
                "Pick two items to compare",
                "Select exactly two rows above to line them up.",
                Icon::Diff,
                &theme,
                typography,
            )
            .into_any_element(),
        };
        let height = f32::from(window.viewport_size().height);
        let minimum = 96.0 * f32::from(typography.ui_size) / 13.0;
        let maximum = (height - 320.0).max(minimum);
        let preferred = Workspace::split_size(
            &self.comparer.split,
            0,
            self.settings.window.comparer_list_height,
            200.0,
            cx,
        );
        let body = body
            .child(self.render_comparison_controls(&theme, typography, window, cx))
            .child(
                gpui_kit::component::v_resizable("comparer-split")
                    .with_state(&self.comparer.split)
                    .with_handle_appearance(ui::message_split_handle(&theme))
                    .child(
                        gpui_kit::component::resizable_panel()
                            .size(px(preferred.clamp(minimum, maximum)))
                            .size_range(px(minimum)..px(maximum))
                            .pb(px(ui::BAND_INSET / 2.0))
                            .child(self.render_comparer_table(&theme, typography, window, cx)),
                    )
                    .child(
                        gpui_kit::component::resizable_panel()
                            .min_h_0()
                            .pt(px(ui::BAND_INSET / 2.0))
                            .child(diff_region),
                    ),
            );
        self.hoist_top_bar(toolbar);
        ui::page()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .p(px(ui::BAND_INSET))
                    .child(body),
            )
            .into_any_element()
    }
    pub(super) fn render_comparer_table(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let cell = |width: Option<f32>, numeric: bool, text: SharedString, mono: bool| {
            ui::table_cell(width, numeric).child(
                div()
                    .min_w_0()
                    .truncate()
                    .when(mono, |el| el.font_family(typography.mono.clone()))
                    .child(text.clone())
                    .hint(ui::Tooltip::owned(text)),
            )
        };
        let head = ui::table_head(&theme, typography)
            .child(cell(Some(ID_WIDTH), true, "#".into(), false))
            .child(cell(
                Some(ORIGIN_WIDTH),
                false,
                crate::i18n::text("Origin").into(),
                false,
            ))
            .child(cell(
                Some(LENGTH_WIDTH),
                true,
                crate::i18n::text("Length").into(),
                false,
            ))
            .child(cell(
                Some(SIDE_WIDTH),
                false,
                crate::i18n::text("Side").into(),
                false,
            ))
            .child(cell(None, false, crate::i18n::text("Title").into(), false));
        let mut rows = ui::focusable_list("comparer-rows", &self.comparer.list_focus, &theme)
            .test_support()
            .track_focus(&self.comparer.list_focus)
            .debug_selector(|| "comparer-rows".into())
            .aria_label(crate::i18n::text("Comparer"))
            .key_context("ReconList ReconComparer ReconTable")
            .track_scroll(&self.comparer.scroll)
            .on_action(cx.listener(|this, _: &super::ListUp, window, cx| {
                this.move_compare_cursor(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::ListDown, window, cx| {
                this.move_compare_cursor(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::ListOpen, window, cx| {
                this.toggle_compare_cursor(window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::ListFirst, window, cx| {
                this.move_compare_cursor(isize::MIN, window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::ListLast, window, cx| {
                this.move_compare_cursor(isize::MAX, window, cx)
            }))
            .on_action(cx.listener(|this, _: &super::ListPageUp, window, cx| {
                let rows = (f32::from(this.comparer.scroll.bounds().size.height)
                    / ui::TABLE_ROW_HEIGHT)
                    .floor()
                    .max(1.0) as isize;
                this.move_compare_cursor(-rows, window, cx);
            }))
            .on_action(cx.listener(|this, _: &super::ListPageDown, window, cx| {
                let rows = (f32::from(this.comparer.scroll.bounds().size.height)
                    / ui::TABLE_ROW_HEIGHT)
                    .floor()
                    .max(1.0) as isize;
                this.move_compare_cursor(rows, window, cx);
            }))
            .on_action(cx.listener(|this, _: &super::ListMenu, _window, cx| {
                if let Some(index) = this
                    .comparer
                    .cursor
                    .filter(|index| *index < this.comparer.items.len())
                {
                    let bounds = this
                        .comparer
                        .scroll
                        .bounds_for_item(index)
                        .unwrap_or_else(|| this.comparer.scroll.bounds());
                    this.open_context_menu(
                        bounds.bottom_left(),
                        super::MenuTarget::RequestRow(super::RowRef::Comparer(index)),
                        cx,
                    );
                }
            }))
            .on_action(cx.listener(|this, _: &super::ListToggle, window, cx| {
                this.toggle_compare_cursor(window, cx)
            }))
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .overflow_y_scroll();
        for (index, item) in self.comparer.items.iter().enumerate() {
            let selected = self.comparer.selected.contains(&index);
            rows = rows.child(
                ui::collection_table_row(
                    div()
                        .id(("comparer-row", index))
                        .test_support()
                        .aria_selected(selected)
                        .debug_selector(move || format!("comparer-row-{index}")),
                    selected,
                    Some(&self.comparer.list_focus),
                    window,
                    cx,
                    &theme,
                )
                .border_l_2()
                .border_color(
                    if self.comparer.cursor == Some(index)
                        && self.comparer.list_focus.is_focused(window)
                    {
                        theme.focus_ring()
                    } else {
                        gpui_kit::transparent_black().into()
                    },
                )
                .child(cell(
                    Some(ID_WIDTH),
                    true,
                    (index + 1).to_string().into(),
                    false,
                ))
                .child(cell(Some(ORIGIN_WIDTH), false, item.origin.clone(), false))
                .child(cell(Some(LENGTH_WIDTH), true, item.length.clone(), false))
                .child(cell(
                    Some(SIDE_WIDTH),
                    false,
                    match self
                        .comparer
                        .selected
                        .iter()
                        .position(|kept| *kept == index)
                    {
                        Some(0) => crate::i18n::text("Left").into(),
                        Some(_) => crate::i18n::text("Right").into(),
                        None => SharedString::default(),
                    },
                    false,
                ))
                .child(cell(None, false, item.title.clone(), false))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.toggle_compare_row(index, cx);
                    window.focus(&this.comparer.list_focus, cx);
                }))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.comparer.cursor = Some(index);
                        window.focus(&this.comparer.list_focus, cx);
                        this.open_context_menu(
                            event.position,
                            super::MenuTarget::RequestRow(super::RowRef::Comparer(index)),
                            cx,
                        );
                    }),
                ),
            );
        }
        ui::work_panel(&theme)
            .debug_selector(|| "comparer-table".into())
            .size_full()
            .min_h_0()
            // Each row sits inside the list's 1 px focus border and carries a 2 px cursor bar on
            // its left, so the header steps in by the same 3 px (and 1 px on the right) to keep
            // every column title over its cells.
            .child(
                head.pl(px(ui::BAND_INSET - ui::TABLE_CELL_INSET + 3.0))
                    .pr(px(ui::BAND_INSET - ui::TABLE_CELL_INSET + 1.0)),
            )
            .child(
                rows.px(px(ui::BAND_INSET - ui::TABLE_CELL_INSET))
                    .text_size(typography.small),
            )
    }
    pub(super) fn render_compare_cards(
        &self,
        pair: (usize, usize),
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (left, right) = pair;
        div()
            .size_full()
            .flex()
            .child(self.compare_card(left, false, theme, typography, cx))
            .child(div().w(ui::space().sm).h_full().flex_none())
            .child(self.compare_card(right, true, theme, typography, cx))
            .into_any_element()
    }
    pub(super) fn compare_card(
        &self,
        index: usize,
        legend: bool,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *theme;
        let item = &self.comparer.items[index];
        let side = crate::i18n::text(if legend { "Right" } else { "Left" });
        let kind = if item.raw.starts_with("HTTP/") {
            "Response"
        } else if crate::inspect::is_http_message(&item.raw) {
            "Request"
        } else {
            "Text"
        };
        let title = format!("{side} · {}", item.title);
        let source = if item.is_edited() {
            format!(
                "{kind} · {} · {}",
                rust_i18n::t!("ui.comparer.edited"),
                item.origin
            )
        } else {
            format!("{kind} · {}", item.origin)
        };
        let header = ui::panel_header(typography)
            .border_b_1()
            .border_color(theme.hairline())
            .min_h(ui::space().xxl + ui::space().lg)
            .child(
                div()
                    .debug_selector(move || format!("comparer-title-{index}"))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .text_color(theme.label)
                    .child(
                        div()
                            .truncate()
                            .child(title.clone())
                            .hint(ui::Tooltip::owned(title.into())),
                    )
                    .child(
                        div()
                            .debug_selector(move || format!("comparer-origin-{index}"))
                            .truncate()
                            .text_color(theme.secondary)
                            .text_size(typography.small)
                            .child(source.clone())
                            .hint(ui::Tooltip::owned(source.into())),
                    ),
            )
            .when(legend, |header| {
                header.child(
                    if self.comparer.items[self.comparer.selected[0]].raw == item.raw {
                        div()
                            .text_color(theme.secondary)
                            .child(rust_i18n::t!("ui.comparer.identical").to_string())
                    } else {
                        diff_legend(&theme, typography)
                    },
                )
            })
            .child(self.message_menu_button(
                format!("comparer-menu-{}", item.id).into(),
                super::MenuTarget::RequestRow(super::RowRef::Comparer(index)),
                &theme,
                cx,
            ));
        ui::work_panel(&theme)
            .debug_selector(move || format!("comparer-card-{index}"))
            .flex_1()
            .min_w_0()
            .h_full()
            .child(header)
            .child(div().flex_1().min_h_0().map(|body| {
                if self.comparer.differences_only && !item.editing {
                    body.child(self.render_comparison_context(index, &theme, typography, cx))
                } else {
                    body.children(item.pane.as_ref().map(|pane| {
                        if item.editing {
                            pane.editable_element(true, cx)
                        } else {
                            pane.element(cx)
                        }
                    }))
                }
            }))
    }
}
fn diff_legend(theme: &Theme, typography: &Typography) -> Div {
    let swatch = |colour: gpui_kit::Rgba, label: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(ui::space().xxs)
            .child(div().size(px(10.0)).rounded(theme.radius_micro).bg(colour))
            .child(crate::i18n::text(label))
    };
    div()
        .debug_selector(|| "comparer-legend".into())
        .flex_none()
        .flex()
        .items_center()
        .gap(ui::space().sm)
        .text_size(typography.small)
        .text_color(theme.secondary)
        .child(swatch(theme.diff_added(), "added"))
        .child(swatch(theme.diff_removed(), "removed"))
}
const ID_WIDTH: f32 = 44.0;
const ORIGIN_WIDTH: f32 = 200.0;
const LENGTH_WIDTH: f32 = 72.0;
const SIDE_WIDTH: f32 = 56.0;
