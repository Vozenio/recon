use super::*;

pub fn table_head(theme: &Theme, typography: &Typography) -> Div {
    div()
        .h(px(TABLE_HEAD_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
        .border_b_1()
        .border_color(theme.separator)
        .text_size(typography.small)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.secondary)
}
pub fn table_row<E: gpui_kit::StatefulInteractiveElement + Styled + IntoElement>(
    element: E,
    selected: bool,
    theme: &Theme,
) -> E {
    row_interaction(element, selected, theme)
        .h(px(TABLE_ROW_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
}

/// Shared pointer and selection feedback, independent of a row's size or contents.
pub fn row_interaction<E: gpui_kit::StatefulInteractiveElement + Styled + IntoElement>(
    element: E,
    selected: bool,
    theme: &Theme,
) -> E {
    row_selection(
        element,
        selected,
        theme.collection_selection(false, true),
        theme,
    )
}

fn row_selection<E: gpui_kit::StatefulInteractiveElement + Styled + IntoElement>(
    element: E,
    selected: bool,
    fill: Rgba,
    theme: &Theme,
) -> E {
    let theme = *theme;
    element
        .cursor(action_cursor(true))
        .rounded(theme.radius_compact)
        .aria_selected(selected)
        .when(selected, |row| row.bg(fill))
        // Register both states every frame: an absent registration can leave an
        // old hover refinement behind when the same keyed row becomes selected.
        .hover(move |style| style.bg(if selected { fill } else { theme.row_hover() }))
        .active(move |style| {
            style.bg(if selected {
                fill
            } else {
                theme.selection_active()
            })
        })
}
/// Use the collection's real focus scope, including focusable row descendants.
pub fn collection_row<E: gpui_kit::StatefulInteractiveElement + Styled + IntoElement>(
    element: E,
    selected: bool,
    focus: &gpui_kit::FocusHandle,
    window: &Window,
    cx: &App,
    theme: &Theme,
) -> E {
    // One quiet grey for every list, whether or not it has the keyboard.
    let _ = (focus, window, cx);
    row_selection(
        element,
        selected,
        theme.collection_selection(false, true),
        theme,
    )
}

pub fn collection_table_row<E: gpui_kit::StatefulInteractiveElement + Styled + IntoElement>(
    element: E,
    selected: bool,
    focus: Option<&gpui_kit::FocusHandle>,
    window: &Window,
    cx: &App,
    theme: &Theme,
) -> E {
    let row = match focus {
        Some(focus) => collection_row(element, selected, focus, window, cx, theme),
        None => row_interaction(element, selected, theme),
    };
    row.h(px(TABLE_ROW_HEIGHT))
        .flex_none()
        .flex()
        .items_center()
}

pub fn collection_table_row_button(
    id: impl Into<ElementId>,
    row: impl IntoElement,
    selected: bool,
    focus: &gpui_kit::FocusHandle,
    window: &Window,
    cx: &App,
    theme: &Theme,
) -> gpui_kit::base::Button {
    let ring = theme.focus_ring();
    collection_row(
        gpui_kit::base::Button::new(id),
        selected,
        focus,
        window,
        cx,
        theme,
    )
    .w_full()
    .line_height(gpui_kit::relative(1.5))
    .border_1()
    .border_color(transparent_black())
    .focus_visible(move |style| style.border_color(ring))
    .child(row)
}
pub fn focusable_list(
    id: impl Into<ElementId>,
    focus: &gpui_kit::FocusHandle,
    theme: &Theme,
) -> Stateful<Div> {
    let ring = theme.collection_focus_ring();
    let focus = focus.clone().tab_stop(true);
    div()
        .id(id)
        .track_focus(&focus)
        .border_1()
        .rounded_b(theme.radius_card)
        .border_color(transparent_black())
        .focus_visible(move |style| style.border_color(ring))
}
/// Traverse the rendered focus order until reaching this modal again. The number
/// of background controls is unbounded, so stop on a repeated handle, not a count.
pub(crate) fn cycle_focus_within(
    panel: &gpui_kit::FocusHandle,
    forward: bool,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    let mut visited = Vec::new();
    loop {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if panel.contains_focused(window, cx) {
            return;
        }
        let focused = window.focused(cx);
        if focused.is_none() || visited.contains(&focused) {
            // No child is a Tab stop; retain focus on the live modal itself.
            window.focus(panel, cx);
            return;
        }
        visited.push(focused);
    }
}
pub const TABLE_CELL_INSET: f32 = 8.0;
pub fn table_row_button(
    id: impl Into<ElementId>,
    row: impl IntoElement,
    selected: bool,
    theme: &Theme,
) -> gpui_kit::base::Button {
    let ring = theme.focus_ring();
    row_interaction(gpui_kit::base::Button::new(id), selected, theme)
        .w_full()
        .line_height(gpui_kit::relative(1.5))
        .border_1()
        .border_color(transparent_black())
        .focus_visible(move |style| style.border_color(ring))
        .child(row)
}

/// A collection name exposes its full text only when the rendered label is clipped.
#[derive(IntoElement)]
pub struct TruncatedLabel {
    id: ElementId,
    text: SharedString,
}
impl TruncatedLabel {
    pub fn new(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            text: text.into(),
        }
    }
}
impl RenderOnce for TruncatedLabel {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let measured = window.use_keyed_state((self.id.clone(), "width"), cx, |_, _| px(0.0));
        let available = *measured.read(cx);
        let style = window.text_style();
        let width = window
            .text_system()
            .shape_line(
                self.text.clone(),
                style.font_size.to_pixels(window.rem_size()),
                &[style.to_run(self.text.len())],
                None,
            )
            .width();
        div()
            .id(self.id)
            .relative()
            .flex_1()
            .min_w_0()
            .truncate()
            .line_height(gpui_kit::relative(1.5))
            .when(available > px(0.0) && width > available, |label| {
                label.hint(Tooltip::owned(self.text.clone()))
            })
            .child(self.text)
            .child(anchor_probe(move |bounds, window, cx| {
                if *measured.read(cx) != bounds.size.width {
                    measured.update(cx, |width, _| *width = bounds.size.width);
                    window.refresh();
                }
            }))
    }
}
pub fn table_cell(width: Option<f32>, numeric: bool) -> Div {
    table_cell_element(div(), width, numeric)
}
/// Apply the shared column geometry to Kit semantic table cells and headers.
pub fn table_cell_element<E: Styled + FluentBuilder>(
    element: E,
    width: Option<f32>,
    numeric: bool,
) -> E {
    element
        .h_full()
        .line_height(gpui_kit::relative(1.5))
        .px(px(TABLE_CELL_INSET))
        .flex()
        .items_center()
        .min_w_0()
        .overflow_hidden()
        .map(|cell| match width {
            Some(width) => cell.w(px(width)).flex_none(),
            None => cell.flex_1(),
        })
        .when(numeric, |cell| {
            cell.justify_end().font_features(tabular_figures())
        })
}
