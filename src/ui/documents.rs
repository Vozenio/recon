use super::*;

pub fn document_body(typography: &Typography) -> Div {
    div()
        .w_full()
        .min_w_0()
        .font_family(typography.ui.clone())
        .text_size(typography.ui_size)
        .line_height(typography.ui_size * 1.7)
}
/// Render untrusted Markdown without fetching images. Callers own link confirmation.
pub fn document_markdown(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> gpui_kit::base::TextView {
    gpui_kit::base::TextView::markdown(id, text)
        .style(markdown_style(theme, typography, cx))
        .code_block_actions(|_, _, _| div())
        .selectable(true)
        .image_source(|_| {
            gpui_kit::ImageSource::Image(std::sync::Arc::new(gpui_kit::Image::from_bytes(
                gpui_kit::ImageFormat::Svg,
                b"<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1\" height=\"1\"/>".to_vec(),
            )))
        })
}
/// Shared document typography for Findings and Resources.
pub fn markdown_heading_scale(level: u8, ui_size: f32) -> f32 {
    ui_size
        * match level {
            1 => 2.0,
            2 => 1.5,
            3 => 1.25,
            4 => 1.125,
            _ => 1.0,
        }
}

pub fn markdown_style(
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> gpui_kit::base::TextViewStyle {
    use gpui_kit::base::TextViewStyle;
    // Code belongs to the document's scroll flow. Long samples use a disclosure,
    // so reading an expanded sample never requires a second vertical scrollbar.
    let code_block = gpui_kit::StyleRefinement::default()
        .px(space().md)
        .py(space().sm)
        .bg(theme.soft_fill())
        .rounded(theme.radius_card)
        .border_0()
        .text_size((typography.ui_size * 0.95).max(typography.small))
        .line_height(typography.ui_size * 0.95 * 1.55);
    let mut table = gpui_kit::StyleRefinement::default().rounded(theme.radius_card);
    table.overflow.x = Some(gpui_kit::Overflow::Scroll);
    let ui_size = f32::from(typography.ui_size);
    TextViewStyle::from_theme(&gpui_kit::base::Theme::global(cx))
        .with_foreground(theme.label.into())
        .with_muted_foreground(theme.secondary.into())
        .with_link(theme.accent.into())
        .with_border(theme.hairline().into())
        .with_code_background(theme.code_fill().into())
        .with_paragraph_gap(gpui_kit::rems(0.625))
        .with_inline_code(gpui_kit::HighlightStyle {
            background_color: Some(theme.code_fill().into()),
            ..Default::default()
        })
        .with_inline_code_style(
            gpui_kit::StyleRefinement::default()
                .font_family(typography.mono.clone())
                .text_size((typography.ui_size * 0.95).max(typography.small))
                .px(space().xxs * 0.5)
                .py(px(0.0))
                .border_0()
                .rounded(theme.radius_micro * 0.5),
        )
        .with_list_style(gpui_kit::StyleRefinement::default().text_color(theme.label))
        .with_blockquote_style(
            gpui_kit::StyleRefinement::default()
                .text_color(theme.secondary)
                .bg(theme.soft_fill())
                .rounded(theme.radius_compact)
                .border_color(theme.separator)
                .pl(space().lg)
                .pr(space().md)
                .py(space().sm),
        )
        .with_heading(move |level| {
            gpui_kit::StyleRefinement::default()
                // Sections breathe above their heading and sit close to what they introduce.
                .mt(if level <= 1 { px(0.0) } else { px(4.0) })
                .mb(px(2.0))
                .pb(px(0.0))
                .text_size(px(markdown_heading_scale(level, ui_size)))
                .line_height(px(markdown_heading_scale(level, ui_size) * 1.35))
        })
        .with_code_block(code_block)
        .with_table(table)
        .with_table_head(
            gpui_kit::StyleRefinement::default()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .bg(theme.soft_fill()),
        )
        .with_table_cell(
            gpui_kit::StyleRefinement::default()
                .px(space().sm)
                .py(space().xs),
        )
}
