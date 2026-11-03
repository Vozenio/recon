//! Shared UI facade; feature code keeps using `crate::ui` across internal layout changes.
mod collections;
mod controls;
mod documents;
mod layout;
mod menus;
mod motion;

pub use collections::*;
pub use controls::*;
pub use documents::*;
pub use layout::*;
pub use menus::*;
pub use motion::*;

use crate::assets::Icon;
use crate::theme::{Theme, Typography, mix};
use gpui_kit::component::Disableable as _;
use gpui_kit::component::Icon as KitIcon;
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants as _};
use gpui_kit::component::{Selectable as _, Sizable as _, Size};
use gpui_kit::{
    AnimationExt as _, ElementId, Pixels, Stateful, TestSupportExt as _, transparent_black,
};
use gpui_kit::{
    AnyView, App, Div, FontWeight, Rgba, SharedString, Svg, Window, div, prelude::*, px, svg,
};

/// Action controls keep the arrow, enabled or not; links, text and resize handles own their
/// cursors.
pub const ACTION_CURSOR: gpui_kit::CursorStyle = gpui_kit::CursorStyle::Arrow;

pub const fn action_cursor(enabled: bool) -> gpui_kit::CursorStyle {
    if enabled {
        ACTION_CURSOR
    } else {
        gpui_kit::CursorStyle::Arrow
    }
}

pub trait Hint: InteractiveElement + Sized {
    fn hint(mut self, build: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.interactivity().tooltip(build);
        self
    }
}
impl<E: InteractiveElement + Sized> Hint for E {}
pub trait Named: Sized {
    fn named(self, label: &'static str, key: Option<&'static str>) -> Self;
    fn hinted(self, label: &'static str, key: Option<&'static str>) -> Self;
}
impl Named for Button {
    fn named(self, label: &'static str, key: Option<&'static str>) -> Self {
        self.accessibility_label(crate::i18n::text(label))
            .hinted(label, key)
    }
    fn hinted(self, label: &'static str, key: Option<&'static str>) -> Self {
        match key {
            Some(key) => self.hint(Tooltip::with_key(label, key)),
            None => self.hint(Tooltip::text(label)),
        }
    }
}
pub fn space() -> gpui_kit::component::SpacingTokens {
    gpui_kit::component::SpacingTokens::default()
}
pub struct Tooltip;
impl Tooltip {
    pub fn owned(label: SharedString) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(crate::i18n::text(&label)).build(window, cx)
        }
    }
    pub fn text(label: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        Self::owned(label.into())
    }
    pub fn with_key(
        label: &'static str,
        shortcut: &'static str,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::element(move |_, cx| {
                let typography = cx.global::<Typography>();
                div()
                    .flex()
                    .items_center()
                    .gap(space().sm)
                    .text_size(typography.small)
                    .child(crate::i18n::text(label))
                    .child(
                        div()
                            .text_color(cx.global::<Theme>().secondary)
                            .child(crate::platform::shortcut(shortcut)),
                    )
            })
            .build(window, cx)
        }
    }
}
pub const TITLEBAR_HEIGHT: f32 = 38.0;
// Native macOS window controls are 14pt high; keep their center on the titlebar axis.
pub const MACOS_WINDOW_CONTROL_X: f32 = 16.0;
pub const MACOS_WINDOW_CONTROL_Y: f32 = (TITLEBAR_HEIGHT - 14.0) / 2.0;
pub const MACOS_TITLEBAR_LEADING: f32 = 88.0;
/// A non-Repeater tool's titlebar and one tool action row.
pub const TOP_ROW_HEIGHT: f32 = TITLEBAR_HEIGHT + BAR_HEIGHT;
pub const REPEATER_ROW_HEIGHT: f32 = 40.0;
pub const REPEATER_TOP_HEIGHT: f32 = TITLEBAR_HEIGHT + TAB_HEIGHT + REPEATER_ROW_HEIGHT + 1.0;
pub const APPLICATION_MENU_HEIGHT: f32 = if cfg!(windows) { 30.0 } else { 0.0 };
/// A band inside a panel that holds one row of Medium controls or a short label line.
pub const BAR_HEIGHT: f32 = 36.0;
pub const BAND_HEIGHT: f32 = 38.0;
pub const MESSAGE_HEADER_HEIGHT: f32 = 36.0;
pub const CARD_TITLE_HEIGHT: f32 = 28.0;
pub const CARD_VIEWS_HEIGHT: f32 = 28.0;
/// Reading-mode tabs sit apart and mark the current one with an accent line on the row's edge.
pub const UNDERLINE_TAB_GAP: f32 = 2.0;
pub const UNDERLINE_WEIGHT: f32 = 2.0;
pub const STATUS_HEIGHT: f32 = 24.0;
/// A fixed global status lane with a hairline top boundary.
pub const STATUS_CARD_HEIGHT: f32 = STATUS_HEIGHT + 4.0;
pub const PILL_HEIGHT: f32 = 18.0;
pub const TAB_HEIGHT: f32 = 38.0;
pub const SEND_MIN_WIDTH: f32 = 76.0;
pub const TABLE_ROW_HEIGHT: f32 = 24.0;
/// Hand-built table headers match Kit's DataTable ones: a row's height and the same separator.
pub const TABLE_HEAD_HEIGHT: f32 = TABLE_ROW_HEIGHT;
pub const SIDEBAR_ITEM_HEIGHT: f32 = 32.0;
pub const BAND_INSET: f32 = 12.0;
pub const ICON_OPTICAL: f32 = 6.0;
pub const ICON_SMALL: f32 = 11.0;
pub const TILE_SIZE: f32 = 22.0;
pub const TILE_RADIUS: f32 = 6.0;
pub const ICON_MEDIUM: f32 = 13.0;
pub const ICON_LARGE: f32 = 18.0;
pub fn status_dot(colour: Rgba, theme: &Theme) -> Div {
    div()
        .size(px(7.0))
        .flex_none()
        .rounded(theme.radius_full())
        .bg(colour)
}
pub fn status_badge(
    label: impl Into<SharedString>,
    colour: Rgba,
    theme: &Theme,
    typography: &Typography,
) -> Div {
    div()
        .h(px(PILL_HEIGHT))
        .px(space().sm)
        .flex_none()
        .flex()
        .items_center()
        .gap(space().xs)
        .rounded(theme.radius_full())
        .bg(theme.status_pill_fill(colour, 0.14))
        .text_size(typography.small)
        .font_weight(FontWeight::MEDIUM)
        .text_color(theme.status_pill_foreground(colour))
        .child(status_dot(colour, theme))
        .child(label.into())
}
pub fn segmented_track(theme: &Theme) -> Div {
    div()
        .h(px(ControlSize::Medium.height()))
        .p(px(2.0))
        .flex()
        .flex_none()
        .items_center()
        .rounded(theme.radius_full())
        .bg(theme.track)
}
pub fn filter_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    open: bool,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    filter_button_untranslated(
        id,
        crate::i18n::text(label.into()).into(),
        open,
        theme,
        typography,
        cx,
    )
}
/// A [`filter_button`] naming a data value, such as the project a list is narrowed to.
pub fn filter_button_untranslated(
    id: impl Into<ElementId>,
    label: SharedString,
    open: bool,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    button_untranslated(
        id,
        label,
        None,
        ButtonStyle::Bordered,
        ControlSize::Medium,
        true,
        theme,
        typography,
        cx,
    )
    .child(icon(Icon::ChevronDown, ICON_SMALL, theme.secondary))
    .when(open, |button| button.bg(theme.control_active))
}
pub fn collection_search(focused: bool, input: impl IntoElement, theme: &Theme) -> Div {
    // A soft pill with a ring only while it has the keyboard.
    div()
        .flex()
        .items_center()
        .min_w_0()
        .h(px(ControlSize::Medium.height()))
        .px(space().sm)
        .gap(space().xs)
        .rounded(theme.radius_full())
        .bg(theme.soft_fill())
        .border_1()
        .border_color(if focused {
            theme.focus_ring()
        } else {
            Rgba {
                a: 0.0,
                ..theme.focus_ring()
            }
        })
        .child(icon(Icon::Search, ICON_SMALL, theme.tertiary))
        .child(div().flex_1().min_w_0().h_full().child(input))
}
/// The filter row under a list's head: the filters, and how many items they leave.
pub fn collection_filters(_theme: &Theme) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .flex_wrap()
        .min_w_0()
        .gap(space().sm)
        .px(px(BAND_INSET))
        .pb(px(BAND_INSET))
}
/// The filled "New" button every collection page puts beside its search; `selector` names it for
/// the snapshot harness.
pub fn collection_new_button(
    id: &'static str,
    selector: &'static str,
    enabled: bool,
    cx: &App,
) -> Button {
    ButtonStyle::Filled
        .button(id, crate::i18n::text("New"), Some(Icon::Plus), enabled, cx)
        .debug_selector(move || selector.into())
}
/// The head of a list: its search beside its one primary action.
pub fn collection_header(search: impl IntoElement, action: impl IntoElement) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(space().sm)
        .px(px(BAND_INSET))
        .pt(px(BAND_INSET))
        .pb(space().sm)
        .child(div().flex_1().min_w_0().child(search))
        .child(action)
}
pub fn collection_summary(
    label: impl Into<SharedString>,
    theme: &Theme,
    typography: &Typography,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .text_size(typography.small)
        .text_color(theme.secondary)
        .child(label.into())
}
pub fn segment(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    segment_tinted(id, label, selected, None, theme, typography, cx)
}
/// A [`segment`] whose label takes `tint` while it is selected (a severity colour).
pub fn segment_tinted(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    tint: Option<Rgba>,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    let raised = theme.segment_raised();
    let foreground = match tint {
        Some(tint) if selected => tint,
        _ => theme.label,
    };
    text_label(Button::new(id), label.into(), typography.ui_size)
        .custom(
            ButtonCustomVariant::new(cx)
                .color(transparent_black())
                .foreground(foreground.into())
                .hover(if selected { raised } else { theme.track }.into())
                .active(
                    if selected {
                        raised
                    } else {
                        theme.control_hover
                    }
                    .into(),
                ),
        )
        .selected(selected)
        .toggled(selected)
        .cursor(action_cursor(true))
        .when(selected, |button| button.shadow(raised_shadow(theme)))
        .with_size(ControlSize::Small.kit())
        .h_full()
        .px(space().sm + space().xxs)
        .rounded(theme.radius_full())
        .text_size(typography.ui_size)
        .font_family(typography.ui.clone())
        .font_weight(FontWeight::MEDIUM)
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TabScale {
    Title,
    View,
    /// Underlined tabs for the sections of a page (a finding's Details, Evidence, History).
    Section,
}
type SelectHandler = std::rc::Rc<dyn Fn(&usize, &mut Window, &mut App)>;
#[derive(IntoElement)]
pub struct SegmentTabs {
    id: ElementId,
    tabs: Vec<(SharedString, SharedString)>,
    selected: usize,
    scale: TabScale,
    selector: Option<SharedString>,
    theme: Theme,
    typography: Typography,
    on_select: Option<SelectHandler>,
}
impl SegmentTabs {
    pub fn tab(
        mut self,
        label: impl Into<SharedString>,
        selector: impl Into<SharedString>,
    ) -> Self {
        self.tabs.push((label.into(), selector.into()));
        self
    }
    pub fn selector(mut self, selector: impl Into<SharedString>) -> Self {
        self.selector = Some(selector.into());
        self
    }
    pub fn on_select(mut self, handler: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(std::rc::Rc::new(handler));
        self
    }
}
pub fn segment_tabs(
    id: impl Into<ElementId>,
    selected: usize,
    scale: TabScale,
    theme: &Theme,
    typography: &Typography,
) -> SegmentTabs {
    SegmentTabs {
        id: id.into(),
        tabs: Vec::new(),
        selected,
        scale,
        selector: None,
        theme: *theme,
        typography: typography.clone(),
        on_select: None,
    }
}
fn neighbour(key: &str, current: usize, count: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    match key {
        "left" => Some(if current == 0 { last } else { current - 1 }),
        "right" => Some(if current >= last { 0 } else { current + 1 }),
        "home" => Some(0),
        "end" => Some(last),
        _ => None,
    }
}
impl RenderOnce for SegmentTabs {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::base::{Button as BaseButton, Tabs};
        let theme = self.theme;
        let count = self.tabs.len();
        let selected = self.selected.min(count.saturating_sub(1));
        let handles: Vec<gpui_kit::FocusHandle> = (0..count)
            .map(|index| {
                window
                    .use_keyed_state((self.id.clone(), format!("focus-{index}")), cx, |_, cx| {
                        cx.focus_handle()
                    })
                    .read(cx)
                    .clone()
            })
            .collect();
        let (size, weight) = match self.scale {
            TabScale::Title => (self.typography.ui_size, FontWeight::NORMAL),
            TabScale::View => (self.typography.small, FontWeight::MEDIUM),
            TabScale::Section => (self.typography.ui_size, FontWeight::MEDIUM),
        };
        let on_select = self.on_select.clone();
        let keyed = handles.clone();
        // Tool navigation keeps a track; in-pane reading modes are underlined tabs.
        let reading_mode = self.scale != TabScale::Title;
        let mut list = Tabs::new(self.id.clone())
            .flex()
            .flex_none()
            .items_stretch();
        list = if reading_mode {
            list.self_stretch()
                .gap(px(UNDERLINE_TAB_GAP))
                .mx(space().sm)
        } else {
            list.h(px(TAB_CARD_HEIGHT + 4.0))
                .p(px(2.0))
                .rounded(theme.radius_full())
                .bg(theme.track)
        };
        list = list
            .text_size(size)
            .font_family(self.typography.ui.clone())
            .font_weight(weight)
            .on_key_down(move |event, window, cx| {
                let keystroke = &event.keystroke;
                if keystroke.modifiers.modified() {
                    return;
                }
                let Some(target) = neighbour(keystroke.key.as_str(), selected, count) else {
                    return;
                };
                cx.stop_propagation();
                if let Some(on_select) = &on_select
                    && target != selected
                {
                    on_select(&target, window, cx);
                }
                window.focus(&keyed[target], cx);
            });
        if let Some(selector) = self.selector.clone() {
            list = list.debug_selector(move || selector.to_string());
        }
        for (index, (label, selector)) in self.tabs.into_iter().enumerate() {
            let on = index == selected;
            let on_select = self.on_select.clone();
            list = list.child(
                BaseButton::new((self.id.clone(), label.clone()))
                    .track_focus(&handles[index])
                    .tab_stop(on)
                    .role(gpui_kit::Role::Tab)
                    .accessibility_label(crate::i18n::text(&label))
                    .aria_selected(on)
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(count)
                    .debug_selector(move || selector.to_string())
                    .flex()
                    .items_center()
                    .flex_none()
                    .h_full()
                    .relative()
                    .when(!reading_mode, |tab| {
                        tab.px(space().sm + space().xxs)
                            .rounded(theme.radius_full())
                    })
                    .cursor(action_cursor(true))
                    .text_color(if on { theme.label } else { theme.secondary })
                    .when(on && !reading_mode, |tab| {
                        tab.bg(theme.segment_raised()).shadow(raised_shadow(&theme))
                    })
                    .when(reading_mode, |tab| {
                        let (hover, pressed) = (theme.sidebar_hover(), theme.sidebar_pressed());
                        // The whole tab answers the pointer; the line only marks the current one.
                        tab.px(space().sm)
                            .rounded_t(theme.radius_compact)
                            .hover(move |style| style.bg(hover).text_color(theme.label))
                            .active(move |style| style.bg(pressed))
                    })
                    .when(!on && !reading_mode, |tab| {
                        tab.hover(|style| style.text_color(theme.label))
                    })
                    .on_mouse_down(gpui_kit::MouseButton::Left, |_, window, _| {
                        window.prevent_default()
                    })
                    .child(crate::i18n::text(label))
                    .when(on && reading_mode, |tab| {
                        tab.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom_0()
                                .h(px(UNDERLINE_WEIGHT))
                                .bg(theme.accent),
                        )
                    })
                    .when_some(on_select, |tab, on_select| {
                        tab.on_click(move |_, window, cx| on_select(&index, window, cx))
                    }),
            );
        }
        list
    }
}
pub fn raised_shadow(theme: &Theme) -> Vec<gpui_kit::BoxShadow> {
    vec![
        gpui_kit::BoxShadow {
            inset: false,
            color: theme.hairline().into(),
            offset: gpui_kit::point(px(0.0), px(0.0)),
            blur_radius: px(0.0),
            spread_radius: px(0.5),
        },
        gpui_kit::BoxShadow {
            inset: false,
            color: tint_shadow(theme).into(),
            offset: gpui_kit::point(px(0.0), px(1.0)),
            blur_radius: px(2.0),
            spread_radius: px(0.0),
        },
    ]
}
/// Reserve the longer translated action so Send ↔ Cancel never resizes the target.
pub fn send_action_width(theme: &Theme, typography: &Typography, window: &Window) -> Pixels {
    let mut font = gpui_kit::font(typography.ui.clone());
    font.weight = FontWeight::MEDIUM;
    let label_width = ["Send", "Cancel"]
        .map(|label| {
            let text = crate::i18n::text(label);
            let run = gpui_kit::TextRun {
                len: text.len(),
                font: font.clone(),
                color: theme.label.into(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(text.into(), typography.ui_size, &[run], None)
                .width
        })
        .into_iter()
        .fold(px(0.0), Pixels::max);
    // Kit places a 1rem icon and 0.5rem gap in its own content wrapper.
    px(SEND_MIN_WIDTH).max(
        label_width.ceil()
            + px(ControlSize::Medium.padding() * 2.0 + 2.0)
            + window.rem_size() * 1.5,
    )
}
/// Below this the strip scrolls instead of squeezing names and their trailing controls.
pub const TAB_MIN_WIDTH: f32 = 72.0;
pub const TAB_CARD_HEIGHT: f32 = 26.0;
pub const TAB_MAX_WIDTH: f32 = 168.0;
/// Fixed trailing lanes keep the close button and request-status mark clear of the name.
pub const TAB_CLOSE_LANE: f32 = 24.0;
pub const TAB_MARK_LANE: f32 = 18.0;
pub const TAB_LABEL_INSET: f32 = 10.0;
pub fn request_tab(
    element: Stateful<Div>,
    active: bool,
    colour: Option<Rgba>,
    theme: &Theme,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let theme = *theme;
    // The strip is one track; the current tab is a raised pill on it and the others sit flat.
    let tint = |colour: Rgba, current: bool| theme.tab_tint(colour, current);
    let fill = match (active, colour) {
        (true, None) => theme.elevated,
        (_, Some(colour)) => tint(colour, active),
        (false, None) => Rgba {
            a: 0.0,
            ..theme.track
        },
    };
    element
        .role(gpui_kit::Role::Tab)
        .test_support()
        .relative()
        .h(px(TAB_CARD_HEIGHT))
        .self_center()
        .min_w(px(TAB_MIN_WIDTH))
        .max_w(px(TAB_MAX_WIDTH))
        .flex_none()
        .pl(px(TAB_LABEL_INSET))
        .pr(px(TAB_CLOSE_LANE + TAB_MARK_LANE + 4.0))
        .flex()
        .items_center()
        .justify_start()
        .gap(space().xs)
        .rounded(theme.radius_full())
        .bg(fill)
        .cursor(action_cursor(true))
        .aria_selected(active)
        .text_color(if active { theme.label } else { theme.secondary })
        .when(active, |tab| tab.shadow(raised_shadow(&theme)))
        .when(!active, |tab| {
            tab.hover(move |style| style.text_color(theme.label).bg(theme.control_hover))
        })
}
pub fn spinner(
    id: impl Into<ElementId>,
    reduce_motion: bool,
    theme: &Theme,
) -> gpui_kit::AnyElement {
    div()
        .id(id)
        .flex_none()
        .child(
            gpui_kit::component::spinner::Spinner::new()
                .icon(KitIcon::empty().path(Icon::Spinner.path()))
                .with_size(px(ICON_SMALL))
                .color(theme.accent.into()),
        )
        .when(reduce_motion, |spinner| {
            spinner.aria_label(crate::i18n::text("Running"))
        })
        .into_any_element()
}
fn tint_shadow(theme: &Theme) -> Rgba {
    theme.shadow(0.14, 0.4)
}
pub fn selectable_button(button: Button, selected: bool, theme: &Theme, cx: &App) -> Button {
    button
        .custom(
            ButtonCustomVariant::new(cx)
                .color(transparent_black())
                .foreground(
                    if selected {
                        theme.label
                    } else {
                        theme.secondary
                    }
                    .into(),
                )
                .hover(theme.selection_hover().into())
                .active(
                    if selected {
                        theme.selection_fill()
                    } else {
                        theme.selection_active()
                    }
                    .into(),
                ),
        )
        .selected(selected)
        .toggled(selected)
        .cursor(action_cursor(true))
}
pub fn sidebar_panel(
    id: impl Into<ElementId>,
    width: Pixels,
    surface: Rgba,
    header: impl IntoElement,
    theme: &Theme,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h_full()
        .w(width)
        .flex()
        .flex_col()
        .overflow_hidden()
        .bg(surface)
        .text_color(theme.secondary)
        .child(
            div()
                .flex_none()
                .pt(space().xs)
                .px(space().sm)
                .child(header),
        )
}
pub fn sidebar_footer(theme: &Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .mt_auto()
        .flex_none()
        .px(space().sm)
        .py(space().sm)
        .child(
            div()
                .debug_selector(|| "sidebar-footer-divider".into())
                .flex_none()
                .h(px(1.0))
                .mb(space().sm)
                .bg(theme.hairline()),
        )
}
#[allow(clippy::too_many_arguments)]
pub fn sidebar_item(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    glyph: Icon,
    tile: crate::theme::Tile,
    selected: bool,
    focus: &gpui_kit::FocusHandle,
    window: &Window,
    cx: &App,
    theme: &Theme,
    typography: &Typography,
) -> gpui_kit::base::Button {
    let label = label.into();
    let fill = theme.sidebar_selection(
        focus.contains_focused(window, cx),
        window.is_window_active(),
    );
    let (hover, pressed) = (theme.sidebar_hover(), theme.sidebar_pressed());
    gpui_kit::base::Button::new(id)
        .cursor(action_cursor(true))
        .aria_selected(selected)
        .when(selected, |row| row.bg(fill).font_weight(FontWeight::MEDIUM))
        // Register both states every frame, as collection rows do, so a stale hover never lingers.
        .hover(move |style| style.bg(if selected { fill } else { hover }))
        .active(move |style| style.bg(if selected { fill } else { pressed }))
        .role(gpui_kit::Role::TreeItem)
        .justify_start()
        .accessibility_label(label.clone())
        .h(px(SIDEBAR_ITEM_HEIGHT))
        .w_full()
        .px(space().sm)
        .gap(space().sm)
        .rounded(theme.radius_card)
        .font_family(typography.ui.clone())
        .text_size(typography.ui_size)
        // Base Button's tight line box would clip descenders in the truncated label.
        .line_height(gpui_kit::relative(1.5))
        .text_color(if theme.dark {
            theme.label
        } else {
            gpui_kit::rgb(0x000000)
        })
        .border_1()
        .border_color(transparent_black())
        .focus_visible({
            let ring = theme.focus_ring();
            move |style| style.border_color(ring)
        })
        .child(icon_tile(glyph, tile).when(!window.is_window_active(), |tile| tile.opacity(0.6)))
        .child(
            div()
                .debug_selector({
                    let label = label.clone();
                    move || format!("sidebar-label-{label}")
                })
                .min_w_0()
                .truncate()
                .child(label),
        )
}
/// A hairline between sidebar groups.
pub fn sidebar_divider(selector: &'static str, theme: &Theme) -> Div {
    div()
        .debug_selector(move || selector.into())
        .flex_none()
        .mx(space().sm)
        .h(px(1.0))
        .my(space().sm)
        .bg(theme.hairline())
}
pub fn sidebar_pulse(id: usize, reduce_motion: bool, theme: &Theme) -> gpui_kit::AnyElement {
    let flash = div()
        .debug_selector(|| "sidebar-delivery-pulse".into())
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .rounded(theme.radius_micro)
        .bg(theme.accent);
    if reduce_motion {
        return flash.opacity(0.28).into_any_element();
    }
    flash
        .with_animation(
            ("sidebar-pulse", id),
            gpui_kit::Animation::new(std::time::Duration::from_millis(750)),
            |flash, delta| flash.opacity(0.34 * (1.0 - delta)),
        )
        .into_any_element()
}
/// A small rounded square in a vivid colour with a white glyph, like the system's settings icons.
pub fn icon_tile(glyph: Icon, tile: crate::theme::Tile) -> Div {
    let (top, bottom) = tile.fill();
    div()
        .flex_none()
        .size(px(TILE_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(TILE_RADIUS))
        .bg(gpui_kit::linear_gradient(
            180.0,
            gpui_kit::linear_color_stop(top, 0.0),
            gpui_kit::linear_color_stop(bottom, 1.0),
        ))
        .child(icon(glyph, ICON_MEDIUM, gpui_kit::rgb(0xffffff)))
}
/// A project's mark: its first letter on a tile whose colour follows the name, so each project
/// keeps the same colour everywhere it appears.
pub fn project_mark(name: &str, typography: &Typography) -> Div {
    use crate::theme::Tile;
    const PALETTE: [Tile; 8] = [
        Tile::Blue,
        Tile::Green,
        Tile::Orange,
        Tile::Purple,
        Tile::Teal,
        Tile::Pink,
        Tile::Indigo,
        Tile::Red,
    ];
    let letter = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map(|c| c.to_uppercase().collect::<String>())
        .unwrap_or_else(|| "·".into());
    let hash = name.bytes().fold(0xcbf29ce484222325u64, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x100000001b3)
    });
    text_tile(
        letter,
        PALETTE[(hash % PALETTE.len() as u64) as usize],
        typography,
    )
}
/// A tile carrying a short text mark, such as a severity letter.
pub fn text_tile(
    label: impl Into<SharedString>,
    tile: crate::theme::Tile,
    typography: &Typography,
) -> Div {
    let (top, bottom) = tile.fill();
    div()
        .flex_none()
        .size(px(TILE_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(TILE_RADIUS))
        .bg(gpui_kit::linear_gradient(
            180.0,
            gpui_kit::linear_color_stop(top, 0.0),
            gpui_kit::linear_color_stop(bottom, 1.0),
        ))
        .text_size(typography.small)
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(gpui_kit::rgb(0xffffff))
        .child(label.into())
}
pub fn pane_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    glyph: Icon,
    tile: crate::theme::Tile,
    selected: bool,
    theme: &Theme,
    typography: &Typography,
) -> gpui_kit::base::Button {
    let label: SharedString = crate::i18n::text(label.into()).into();
    gpui_kit::base::Button::new(id)
        .tab_stop(selected)
        .role(gpui_kit::Role::Tab)
        .aria_selected(selected)
        .accessibility_label(label.clone())
        .w_full()
        .h(px(SIDEBAR_ITEM_HEIGHT))
        .px(space().sm)
        .flex()
        .items_center()
        .justify_start()
        .gap(space().sm)
        .rounded(theme.radius_card)
        .cursor(action_cursor(true))
        .text_size(typography.ui_size)
        .border_1()
        .border_color(transparent_black())
        .focus_visible({
            let ring = theme.focus_ring();
            move |style| style.border_color(ring)
        })
        .font_family(typography.ui.clone())
        .text_color(if selected {
            theme.label
        } else {
            theme.secondary
        })
        // The same tints as the main sidebar's rows, so both windows select alike.
        .when(selected, |pane| {
            pane.bg(theme.sidebar_selection(false, true))
                .font_weight(FontWeight::MEDIUM)
        })
        .when(!selected, |pane| {
            let (hover, pressed) = (theme.sidebar_hover(), theme.sidebar_pressed());
            pane.hover(move |style| style.bg(hover))
                .active(move |style| style.bg(pressed))
        })
        .child(icon_tile(glyph, tile))
        .child(label)
}
pub fn code_block(theme: &Theme, typography: &Typography) -> Div {
    div()
        .flex_none()
        .p(space().sm)
        .rounded(theme.radius_compact)
        .bg(theme.track)
        .font_family(typography.mono.clone())
}
/// A continuous hairline; Base owns the wider pointer target and resize behavior.
pub fn split_handle(_theme: &Theme) -> gpui_kit::base::ResizeHandleRenderer {
    // Panels are separated by their own edges and gaps; the handle draws nothing and the
    // resize cursor is its only feedback.
    std::rc::Rc::new(move |handle, _, _| {
        Some(
            match handle.axis() {
                gpui_kit::Axis::Horizontal => div().flex_none().w(px(1.0)).h_full(),
                gpui_kit::Axis::Vertical => div().flex_none().h(px(1.0)).w_full(),
            }
            .debug_selector(|| "message-divider-grip".into())
            .into_any_element(),
        )
    })
}
/// An input on a soft fill with no outline, ringed only while it has the keyboard.
pub fn soft_field(focused: bool, theme: &Theme) -> Div {
    div()
        .flex()
        .items_center()
        .min_h(px(ControlSize::Medium.height()))
        .px(space().sm)
        .rounded(theme.radius_compact)
        .bg(theme.soft_fill())
        .border_1()
        .border_color(if focused {
            theme.focus_ring()
        } else {
            Rgba {
                a: 0.0,
                ..theme.focus_ring()
            }
        })
}
/// A text field on a page: a soft grey fill with no resting outline, like the lists' search
/// pills; focus adds the accent edge.
pub fn field(focused: bool, theme: &Theme) -> Div {
    checked_field(focused, false, theme)
}
/// Frame an application editor while keeping its own focus and input behavior.
pub fn editor_field(
    editor: &gpui_kit::Entity<crate::editor::Editor>,
    window: &Window,
    theme: &Theme,
    cx: &App,
) -> Div {
    field(editor.read(cx).focus_handle.is_focused(window), theme).child(editor.clone())
}
/// A list filter: an editor on a soft pill.
pub fn editor_pill(
    editor: &gpui_kit::Entity<crate::editor::Editor>,
    window: &Window,
    theme: &Theme,
    cx: &App,
) -> Div {
    soft_field(editor.read(cx).focus_handle.is_focused(window), theme)
        .rounded(theme.radius_full())
        .child(editor.clone())
}
/// Frame an unbordered Kit input without adding its horizontal padding twice.
pub fn input_frame(focused: bool, invalid: bool, input_size: Size, theme: &Theme) -> Div {
    let padding = (Size::Medium.input_px() - input_size.input_px()).max(px(0.0));
    // A soft fill with no outline; the ring appears only on focus, the danger edge on error.
    let ring = if invalid {
        theme.danger
    } else if focused {
        theme.focus_ring()
    } else {
        Rgba {
            a: 0.0,
            ..theme.focus_ring()
        }
    };
    checked_field(focused, invalid, theme)
        .px(padding)
        .bg(theme.soft_fill())
        .border_color(ring)
}
/// The shared field frame: soft fill, no resting outline, the accent edge on focus and the
/// danger edge on error.
pub fn checked_field(focused: bool, invalid: bool, theme: &Theme) -> Div {
    div()
        .h(px(ControlSize::Medium.height()))
        .px(space().sm)
        .flex()
        .items_center()
        .rounded(theme.radius_compact)
        .bg(theme.soft_fill())
        .border_1()
        .border_color(if invalid {
            theme.danger
        } else if focused {
            theme.accent
        } else {
            Rgba {
                a: 0.0,
                ..theme.accent
            }
        })
}
/// A field on a settings card: white against the card's grey, with no resting outline.
pub fn card_field(focused: bool, theme: &Theme) -> Div {
    card_checked_field(focused, false, theme)
}
pub fn card_checked_field(focused: bool, invalid: bool, theme: &Theme) -> Div {
    checked_field(focused, invalid, theme).bg(theme.elevated)
}
pub fn pressable<E: gpui_kit::StatefulInteractiveElement + Styled + IntoElement>(
    element: E,
    enabled: bool,
    theme: &Theme,
) -> E {
    let theme = *theme;
    element
        .cursor(action_cursor(enabled))
        .hover(move |style| {
            if enabled {
                style.bg(theme.control_hover)
            } else {
                style
            }
        })
        .active(move |style| {
            if enabled {
                style.bg(theme.control_active)
            } else {
                style
            }
        })
}
pub fn removable_chip(
    label: impl Into<SharedString>,
    theme: &Theme,
    typography: &Typography,
) -> Div {
    div()
        .h(px(ControlSize::Medium.height()))
        .pl(space().sm)
        .pr(space().xxs)
        .flex()
        .items_center()
        .gap(space().xs)
        .rounded(ControlSize::Medium.radius(theme))
        .bg(theme.track)
        .font_family(typography.ui.clone())
        .text_size(typography.small)
        .text_color(theme.label)
        .child(label.into())
}
#[allow(clippy::too_many_arguments)]
pub fn status_pill(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    colour: Rgba,
    spoken: SharedString,
    tooltip: SharedString,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    // The state is the coloured dot; the pill itself stays quiet until the pointer is on it.
    Button::new(id)
        .cursor(action_cursor(true))
        .custom(
            ButtonCustomVariant::new(cx)
                .color(transparent_black())
                .foreground(theme.secondary.into())
                .hover(theme.soft_fill().into())
                .active(theme.control_fill().into()),
        )
        .with_size(ControlSize::Small.kit())
        .h(px(PILL_HEIGHT + 4.0))
        .px(space().sm)
        .gap(space().xs)
        .flex_none()
        .rounded(theme.radius_full())
        .text_size(typography.small)
        .font_weight(FontWeight::MEDIUM)
        .accessibility_label(spoken)
        .hint(Tooltip::owned(tooltip))
        .child(status_dot(colour, theme))
        .child(label.into())
}
pub const MENU_WIDTH: f32 = 232.0;
/// GPUI Kit draws every popup-menu row at 26 px; app-built rows match it so menus stay even.
pub const MENU_ITEM_HEIGHT: f32 = 26.0;
pub const MENU_LEAD: f32 = 14.0;
fn shadow(colour: Rgba, y: f32, blur: f32, spread: f32) -> gpui_kit::BoxShadow {
    gpui_kit::BoxShadow {
        inset: false,
        color: colour.into(),
        offset: gpui_kit::point(px(0.0), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
    }
}
pub fn anchor_probe(
    record: impl FnOnce(gpui_kit::Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    gpui_kit::canvas(record, |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}
pub fn edge_fade(leading: bool, surface: Rgba) -> Div {
    let clear = Rgba { a: 0.0, ..surface };
    let (from, to) = if leading {
        (surface, clear)
    } else {
        (clear, surface)
    };
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .w(px(EDGE_FADE))
        .map(|fade| {
            if leading {
                fade.left_0()
            } else {
                fade.right_0()
            }
        })
        .bg(gpui_kit::linear_gradient(
            90.0,
            gpui_kit::linear_color_stop(from, 0.0),
            gpui_kit::linear_color_stop(to, 1.0),
        ))
}
pub fn tabular_figures() -> gpui_kit::FontFeatures {
    gpui_kit::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}
pub const SWITCH_WIDTH: f32 = 38.0;
pub const SWITCH_HEIGHT: f32 = 22.0;
const SWITCH_INSET: f32 = 2.0;
type SwitchHandler = std::rc::Rc<dyn Fn(&bool, &mut Window, &mut App)>;
pub fn divider(theme: &Theme) -> Div {
    div()
        .w(px(1.0))
        .h(space().lg)
        .flex_none()
        .mx(space().xxs)
        .bg(theme.separator)
}
pub fn empty_state(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    glyph: Icon,
    theme: &Theme,
    typography: &Typography,
) -> Div {
    state_message(title, detail, glyph, theme, typography, None)
}
pub fn error_state(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    glyph: Icon,
    theme: &Theme,
    typography: &Typography,
) -> Div {
    state_message(title, detail, glyph, theme, typography, Some(theme.danger))
}
fn state_message(
    title: impl Into<SharedString>,
    detail: impl Into<SharedString>,
    glyph: Icon,
    theme: &Theme,
    typography: &Typography,
    colour: Option<Rgba>,
) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(space().xs)
        .child(
            div()
                .size(px(40.0))
                .mb(space().sm)
                .rounded(theme.radius_surface)
                .bg(colour.map_or(theme.track, |colour| mix(theme.elevated, colour, 0.1)))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(glyph, ICON_LARGE, colour.unwrap_or(theme.tertiary))),
        )
        .child(
            div()
                .text_color(if colour.is_some() {
                    theme.label
                } else {
                    theme.secondary
                })
                .font_weight(FontWeight::MEDIUM)
                .child(crate::i18n::text(Into::<SharedString>::into(title))),
        )
        .child(
            div()
                .max_w(px(320.0))
                .text_center()
                .text_size(typography.small)
                .text_color(theme.tertiary)
                .child(crate::i18n::text(Into::<SharedString>::into(detail))),
        )
}
pub fn window_drag<E: InteractiveElement>(element: E) -> E {
    element.on_mouse_down(gpui_kit::MouseButton::Left, |event, window, _| {
        if cfg!(target_os = "macos") && event.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}
