//! Page and card scaffolding: the status bar, cards, master/detail splits, toolbars and the
//! titlebar. Spacing constants live in the parent module.
use super::*;

pub fn status_bar(theme: &Theme, typography: &Typography) -> Div {
    div()
        .h(px(STATUS_HEIGHT))
        .flex_none()
        .w_full()
        .px(px(BAND_INSET))
        .flex()
        .items_center()
        .gap(space().sm)
        .overflow_hidden()
        .whitespace_nowrap()
        // The shell owns the lane surface and its single top boundary.
        .text_size(typography.small)
        .text_color(theme.secondary)
}
pub fn card(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(theme.radius_card)
        .bg(theme.elevated)
        .border_1()
        .border_color(theme.panel_edge())
}
/// A permanent workspace region shares its edges with the window and adjacent panes.
pub fn work_panel(theme: &Theme) -> Div {
    div()
        .h_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(theme.radius_surface)
        .border_1()
        .border_color(theme.hairline())
        .bg(theme.elevated)
}
/// A page and its adjacent regions meet without an outer frame or inset.
pub fn page_card(_theme: &Theme, content: impl IntoElement) -> Div {
    div().size_full().min_w_0().min_h_0().child(content)
}
/// Kept for callers that name the message-pane divider; the look is the shared one.
pub fn message_split_handle(theme: &Theme) -> gpui_kit::base::ResizeHandleRenderer {
    split_handle(theme)
}
/// Shared geometry for name lists and their inspectors, including enlarged UI text.
pub fn master_detail_compact(width: f32, typography: &Typography) -> bool {
    width < 800.0 * f32::from(typography.ui_size) / 13.0
}
pub fn master_list_bounds(width: f32, typography: &Typography) -> (f32, f32) {
    let scale = f32::from(typography.ui_size) / 13.0;
    let minimum = 220.0 * scale;
    (
        minimum,
        (width - 400.0 * scale - BAND_INSET * 2.0).max(minimum),
    )
}

/// Composes the shared collection/detail divider. The feature retains its size and navigation.
#[allow(clippy::too_many_arguments)]
pub(crate) fn master_detail_split(
    id: impl Into<ElementId>,
    state: &gpui_kit::Entity<gpui_kit::component::ResizableState>,
    preferred: f32,
    bounds: (f32, f32),
    list: impl IntoElement,
    detail: impl IntoElement,
    theme: &Theme,
) -> gpui_kit::component::ResizablePanelGroup {
    let (minimum, maximum) = bounds;
    gpui_kit::component::h_resizable(id)
        .with_state(state)
        .with_handle_appearance(message_split_handle(theme))
        .child(
            gpui_kit::component::resizable_panel()
                .size(px(preferred.clamp(minimum, maximum)))
                .size_range(px(minimum)..px(maximum))
                .child(
                    div()
                        .size_full()
                        .pl(px(BAND_INSET))
                        .py(px(BAND_INSET))
                        .pr(px(BAND_INSET / 2.0))
                        // A card handed in grows to the panel's height instead of its own content.
                        .child(div().size_full().flex().items_stretch().child(list)),
                ),
        )
        .child(
            gpui_kit::component::resizable_panel().min_w_0().child(
                div()
                    .size_full()
                    .pr(px(BAND_INSET))
                    .py(px(BAND_INSET))
                    .pl(px(BAND_INSET / 2.0))
                    .child(div().size_full().flex().items_stretch().child(detail)),
            ),
        )
}
pub fn name_row_height(typography: &Typography) -> f32 {
    (f32::from(typography.ui_size) * 1.5 + 16.0).ceil()
}
pub fn panel_header(typography: &Typography) -> Div {
    div()
        .flex_none()
        .min_h(px(
            CARD_TITLE_HEIGHT.max(f32::from(typography.ui_size) * 1.5 + 12.0)
        ))
        .px(px(BAND_INSET))
        .py(space().xs)
        .flex()
        .items_center()
        .gap(space().sm)
}
/// Every tool page hands its actions to the shell and fills the remaining work surface.
pub fn page() -> Div {
    div().flex_1().min_h_0().flex().flex_col()
}
/// A page's first row: its tool navigation and page commands. The page hands it to the window
/// toolbar (`Workspace::hoist_top_bar`), directly above its content; it wraps when the
/// window narrows.
pub fn action_bar(_theme: &Theme) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .flex_wrap()
        .items_center()
        .gap(space().sm)
}
/// Empty toolbar space that drags the window. Drag lives only on empty leaves like this:
/// a drag handler on a row would also fire under every control the row holds.
pub fn toolbar_spacer() -> Div {
    div()
        .flex_1()
        .self_stretch()
        .min_w(space().md)
        .map(window_drag)
}
/// A tool's actions follow the titlebar, sharing the content's full width.
pub fn tool_bar(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .min_w_0()
        .flex_none()
        .min_h(px(BAR_HEIGHT))
        .px(px(BAND_INSET))
        .py(space().xxs)
        .gap(space().sm)
        .bg(theme.elevated)
        .border_b_1()
        .border_color(theme.hairline())
}
/// Shared titlebar geometry; native controls and window dragging retain platform behavior.
pub fn window_titlebar(theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .w_full()
        .flex_none()
        .h(px(TITLEBAR_HEIGHT))
        .bg(theme.navigation_surface())
        .border_b_1()
        .border_color(theme.hairline())
}
