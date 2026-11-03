use super::*;

/// Extend a Kit 0.7.3 custom menu renderer over the row's padding and check column.
/// Equal negative margins and padding preserve the text spine and menu's own hit handling.
pub fn popup_menu_content(
    id: impl Into<ElementId>,
    enabled: bool,
    check_column: bool,
    window: &Window,
) -> Stateful<Div> {
    let leading = space().sm
        + if check_column {
            window.rem_size()
        } else {
            px(0.0)
        };
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h(px(MENU_ITEM_HEIGHT))
        .ml(-leading)
        .pl(leading)
        .mr(-space().sm)
        .pr(space().sm)
        .cursor(action_cursor(enabled))
}

pub fn popup_menu_label(
    label: &'static str,
    enabled: bool,
) -> gpui_kit::component::menu::PopupMenuItem {
    gpui_kit::component::menu::PopupMenuItem::element(move |window, cx| {
        let theme = cx.global::<Theme>();
        let typography = cx.global::<Typography>();
        popup_menu_content(label, enabled, false, window)
            .flex()
            .items_center()
            .font_family(typography.ui.clone())
            .text_size(typography.ui_size)
            .text_color(if enabled { theme.label } else { theme.disabled })
            .child(crate::i18n::text(label))
    })
    .disabled(!enabled)
}

pub fn copy_menu(
    mut menu: gpui_kit::component::menu::PopupMenu,
    selected: String,
    source: SharedString,
) -> gpui_kit::component::menu::PopupMenu {
    for (label, text) in [("Copy", SharedString::from(selected)), ("Copy all", source)] {
        let enabled = !text.is_empty();
        menu = menu.item(popup_menu_label(label, enabled).on_click(move |_, _, cx| {
            if enabled {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text.to_string()));
            }
        }));
    }
    menu
}

pub fn input_menu(
    mut menu: gpui_kit::component::menu::PopupMenu,
    focus: gpui_kit::FocusHandle,
    capabilities: gpui_kit::base::input::InputContextMenuCapabilities,
) -> gpui_kit::component::menu::PopupMenu {
    use gpui_kit::base::input::{Copy, Cut, Paste, SelectAll};
    let actions: [(&str, bool, Box<dyn gpui_kit::Action>); 4] = [
        (
            "Cut",
            capabilities.is_editable() && capabilities.is_copyable(),
            Box::new(Cut),
        ),
        ("Copy", capabilities.is_copyable(), Box::new(Copy)),
        ("Paste", capabilities.is_editable(), Box::new(Paste)),
        (
            "Select all",
            !capabilities.is_disabled(),
            Box::new(SelectAll),
        ),
    ];
    for (label, enabled, action) in actions {
        let focus = focus.clone();
        menu = menu.item(
            popup_menu_label(label, enabled).on_click(move |_, window, cx| {
                if enabled {
                    focus.dispatch_action(action.as_ref(), window, cx);
                }
            }),
        );
    }
    menu
}

pub fn menu_card(theme: &Theme, typography: &Typography) -> Div {
    div()
        .w(px(MENU_WIDTH))
        .py(space().xs)
        .flex()
        .flex_col()
        .rounded(theme.radius_surface)
        .bg(theme.menu_surface())
        .shadow(vec![
            shadow(theme.menu_edge(), 0.0, 0.0, 0.5),
            shadow(theme.shadow(0.22, 0.55), 12.0, 32.0, 0.0),
            shadow(theme.shadow(0.08, 0.3), 2.0, 6.0, 0.0),
        ])
        .text_size(typography.ui_size)
        .text_color(theme.label)
}
pub fn menu_separator(theme: &Theme) -> Div {
    div()
        .flex_none()
        .my(space().xs)
        .mx(space().md)
        .h(px(1.0))
        .bg(theme.hairline())
}
pub struct MenuRow {
    pub label: SharedString,
    pub shortcut: Option<SharedString>,
    pub enabled: bool,
    pub highlighted: bool,
    pub mono: bool,
    pub danger: bool,
}
/// Extras a menu row can carry beyond [`MenuRow`]: byte ranges of the label to
/// set in semibold (a search match) and a small tertiary note before the shortcut.
#[derive(Default)]
pub struct MenuExtra {
    pub marks: Vec<std::ops::Range<usize>>,
    pub note: Option<SharedString>,
    /// A small colour dot between the check column and the label.
    pub dot: Option<Rgba>,
}
pub fn menu_item(
    id: impl Into<ElementId>,
    row: MenuRow,
    theme: &Theme,
    typography: &Typography,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    menu_item_with(id, row, MenuExtra::default(), theme, typography)
}
pub fn menu_item_with(
    id: impl Into<ElementId>,
    row: MenuRow,
    extra: MenuExtra,
    theme: &Theme,
    typography: &Typography,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let theme = *theme;
    let MenuExtra { marks, note, dot } = extra;
    let MenuRow {
        label,
        shortcut,
        enabled,
        highlighted,
        mono,
        danger,
    } = row;
    let id = id.into();
    let text = if !enabled {
        theme.disabled
    } else if danger {
        theme.danger
    } else {
        theme.label
    };
    let accessibility_label = label.clone();
    // ListItem places children in a block container; compose our columns first.
    let content = div()
        .flex()
        .w_full()
        .min_w_0()
        .items_center()
        .gap(space().sm)
        .when_some(dot, |item, colour| {
            item.child(
                div()
                    .debug_selector(|| "menu-dot".into())
                    .flex_none()
                    .size(px(8.0))
                    .rounded(theme.radius_full())
                    .bg(colour),
            )
        })
        .child(
            div()
                .debug_selector(|| "menu-row-label".into())
                .flex_1()
                .min_w_0()
                .truncate()
                .when(mono, |label| {
                    label
                        .font_family(typography.mono.clone())
                        .text_size(typography.compact)
                })
                .child(if marks.is_empty() {
                    label.into_any_element()
                } else {
                    let semibold = gpui_kit::HighlightStyle {
                        font_weight: Some(FontWeight::SEMIBOLD),
                        ..Default::default()
                    };
                    gpui_kit::StyledText::new(label)
                        .with_highlights(marks.into_iter().map(|range| (range, semibold)))
                        .into_any_element()
                }),
        )
        .when_some(note, |item, note| {
            item.child(
                div()
                    .debug_selector(|| "menu-row-note".into())
                    .flex_none()
                    .pl(space().sm)
                    .text_size(typography.small)
                    .text_color(if enabled {
                        theme.tertiary
                    } else {
                        theme.disabled
                    })
                    .child(note),
            )
        })
        .when_some(shortcut, |item, shortcut| {
            item.child(
                div()
                    .debug_selector(|| "menu-row-shortcut".into())
                    .flex_none()
                    .ml_auto()
                    .pl(space().md)
                    .flex()
                    .gap(px(SHORTCUT_TRACKING))
                    .text_size(typography.small)
                    .font_features(tabular_figures())
                    .text_color(if !enabled {
                        theme.disabled
                    } else if highlighted {
                        theme.secondary
                    } else {
                        theme.tertiary
                    })
                    .children(tracked(&crate::platform::shortcut(&shortcut))),
            )
        });
    let row = gpui_kit::component::list::ListItem::new((id.clone(), "kit-row"))
        .accessibility_label(accessibility_label)
        .selected(highlighted)
        .disabled(!enabled)
        .size_full()
        .py_0()
        .px(space().sm)
        .text_size(typography.ui_size)
        .line_height(gpui_kit::relative(1.5))
        .text_color(text)
        .rounded(theme.radius_compact)
        .cursor(action_cursor(enabled))
        .child(content);
    div()
        .id(id)
        .test_support()
        .flex_none()
        .mx(space().xs)
        .h(px(MENU_ITEM_HEIGHT))
        .child(row)
}
pub const SHORTCUT_TRACKING: f32 = 0.5;
pub fn tracked(text: &str) -> Vec<SharedString> {
    text.chars()
        .map(|glyph| SharedString::from(glyph.to_string()))
        .collect()
}
pub fn menu_heading(label: impl Into<SharedString>, theme: &Theme, typography: &Typography) -> Div {
    div()
        .debug_selector(|| "menu-heading".into())
        .flex_none()
        .px(space().md)
        .py(space().xs)
        .text_size(typography.small)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.tertiary)
        .child(label.into())
}
pub const EDGE_FADE: f32 = 28.0;
