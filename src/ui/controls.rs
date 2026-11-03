use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Filled,
    Bordered,
    Ghost,
    GhostDanger,
    Danger,
    Destructive,
}
impl ButtonStyle {
    pub fn resting(self, enabled: bool) -> Self {
        match self {
            Self::Filled | Self::Danger | Self::Destructive if !enabled => Self::Bordered,
            other => other,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ControlSize {
    Medium,
    Small,
}
impl ControlSize {
    pub fn height(self) -> f32 {
        match self {
            Self::Medium => 28.0,
            Self::Small => 20.0,
        }
    }
    /// Buttons are pills.
    pub fn radius(self, theme: &Theme) -> Pixels {
        theme.radius_full()
    }
    pub fn padding(self) -> f32 {
        match self {
            Self::Medium => 8.0,
            Self::Small => 8.0,
        }
    }
    pub fn kit(self) -> Size {
        match self {
            Self::Medium => Size::Medium,
            Self::Small => Size::Small,
        }
    }
}
pub fn icon(icon: Icon, size: f32, color: Rgba) -> Svg {
    svg()
        .path(icon.path())
        .size(px(size))
        .flex_none()
        .text_color(color)
}
impl ButtonStyle {
    pub fn button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: Option<Icon>,
        enabled: bool,
        cx: &App,
    ) -> Button {
        self.sized_button(id, label, glyph, ControlSize::Medium, enabled, cx)
    }
    pub fn small_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: Option<Icon>,
        enabled: bool,
        cx: &App,
    ) -> Button {
        self.sized_button(id, label, glyph, ControlSize::Small, enabled, cx)
    }
    fn sized_button(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        glyph: Option<Icon>,
        size: ControlSize,
        enabled: bool,
        cx: &App,
    ) -> Button {
        button_untranslated(
            id,
            crate::i18n::text(label.into()).into(),
            glyph,
            self,
            size,
            enabled,
            cx.global::<Theme>(),
            cx.global::<Typography>(),
            cx,
        )
    }
}
/// A button whose label is data (a project or resource name), shown exactly as given.
#[allow(clippy::too_many_arguments)]
pub fn button_untranslated(
    id: impl Into<ElementId>,
    label: SharedString,
    glyph: Option<Icon>,
    style: ButtonStyle,
    size: ControlSize,
    enabled: bool,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    let theme = *theme;
    let label_size = match size {
        ControlSize::Medium => typography.ui_size,
        ControlSize::Small => typography.small,
    };
    plain_label(Button::new(id), label, label_size)
        .disabled(!enabled)
        .cursor(action_cursor(enabled))
        .map(|button| match style.resting(enabled) {
            ButtonStyle::Filled => button.primary(),
            ButtonStyle::Bordered => bordered(button, enabled, &theme, cx),
            ButtonStyle::Ghost | ButtonStyle::GhostDanger => button.custom(
                ButtonCustomVariant::new(cx)
                    .foreground(
                        if !enabled {
                            theme.disabled
                        } else if style == ButtonStyle::GhostDanger {
                            theme.danger
                        } else {
                            theme.label
                        }
                        .into(),
                    )
                    .hover(theme.control_hover.into())
                    .active(theme.control_active.into()),
            ),
            ButtonStyle::Danger => bordered(button, enabled, &theme, cx).custom(
                ButtonCustomVariant::new(cx)
                    .color(mix(theme.elevated, theme.danger, 0.08).into())
                    .foreground(theme.danger.into())
                    .hover(mix(theme.elevated, theme.danger, 0.12).into())
                    .active(mix(theme.elevated, theme.danger, 0.16).into()),
            ),
            ButtonStyle::Destructive => button.danger(),
        })
        .with_size(size.kit())
        .flex_none()
        .gap(space().xs)
        .rounded(size.radius(&theme))
        .h(px(size.height()))
        .px(px(size.padding()))
        .text_size(match size {
            ControlSize::Medium => typography.ui_size,
            ControlSize::Small => typography.small,
        })
        .font_family(typography.ui.clone())
        .font_weight(FontWeight::MEDIUM)
        .when_some(glyph, |button, glyph| {
            button.icon(KitIcon::empty().path(glyph.path()).size(px(match size {
                ControlSize::Medium => ICON_MEDIUM,
                ControlSize::Small => ICON_SMALL,
            })))
        })
}
pub fn text_label(button: Button, label: SharedString, size: Pixels) -> Button {
    plain_label(button, crate::i18n::text(&label).into(), size)
}
fn plain_label(button: Button, label: SharedString, size: Pixels) -> Button {
    button.accessibility_label(label.clone()).child(
        div()
            .min_w_0()
            .whitespace_nowrap()
            .text_ellipsis()
            .text_size(size)
            .child(label),
    )
}
pub fn link_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    text_label(Button::new(id), label.into(), typography.small)
        .cursor(action_cursor(true))
        .custom(
            ButtonCustomVariant::new(cx)
                .color(transparent_black())
                .foreground(theme.accent.into())
                .hover(transparent_black())
                .active(transparent_black()),
        )
        .with_size(Size::Small)
        .h(px(LINK_HEIGHT))
        .px(px(0.0))
        .text_size(typography.small)
        .font_family(typography.ui.clone())
        .font_weight(FontWeight::MEDIUM)
}
pub const LINK_HEIGHT: f32 = 16.0;
/// The secondary button: a soft fill with no outline.
fn bordered(button: Button, enabled: bool, theme: &Theme, cx: &App) -> Button {
    let rest = theme.control_fill();
    button
        .custom(
            ButtonCustomVariant::new(cx)
                .color(rest.into())
                .foreground(if enabled { theme.label } else { theme.disabled }.into())
                .hover(mix(rest, theme.label, 0.05).into())
                .active(mix(rest, theme.label, 0.10).into()),
        )
        .bg(rest)
        .when(!enabled, |button| button.text_color(theme.disabled))
}
pub fn split_chevron(
    id: impl Into<ElementId>,
    style: ButtonStyle,
    theme: &Theme,
    cx: &App,
) -> Button {
    let size = ControlSize::Medium;
    Button::new(id)
        .cursor(action_cursor(true))
        .map(|button| match style {
            ButtonStyle::Bordered => bordered(button, true, theme, cx),
            _ => button.primary(),
        })
        .with_size(size.kit())
        .h(px(size.height()))
        .w(px(SPLIT_CHEVRON_WIDTH))
        .rounded(size.radius(theme))
        .icon(
            KitIcon::empty()
                .path(Icon::ChevronDown.path())
                .size(px(ICON_SMALL)),
        )
}
pub fn split_button(primary: Button, menu: Option<Button>) -> Div {
    let seam = px(0.0);
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(1.0))
        .map(|group| match menu {
            Some(chevron) => group
                .child(primary.rounded_tr(seam).rounded_br(seam))
                .child(chevron.rounded_tl(seam).rounded_bl(seam)),
            None => group.child(primary),
        })
}
pub const SPLIT_CHEVRON_WIDTH: f32 = 26.0;
fn glyph_button(
    id: impl Into<ElementId>,
    glyph: Icon,
    size: ControlSize,
    tinted: Option<Rgba>,
    foreground: Rgba,
    theme: &Theme,
) -> Button {
    Button::new(id)
        .ghost()
        .cursor(action_cursor(true))
        .with_size(size.kit())
        .size(px(size.height()))
        .rounded(size.radius(theme))
        .when_some(tinted, |button, colour| button.bg(colour))
        .icon(
            KitIcon::empty()
                .path(glyph.path())
                .text_color(gpui_kit::Hsla::from(foreground)),
        )
}
pub fn toggle_button(id: impl Into<ElementId>, glyph: Icon, on: bool, theme: &Theme) -> Button {
    let theme = *theme;
    glyph_button(
        id,
        glyph,
        ControlSize::Medium,
        on.then(|| theme.selection_fill()),
        if on { theme.label } else { theme.secondary },
        &theme,
    )
    .toggled(on)
}
pub fn icon_button(id: impl Into<ElementId>, glyph: Icon, active: bool, theme: &Theme) -> Button {
    glyph_button(
        id,
        glyph,
        ControlSize::Medium,
        active.then(|| theme.selection_fill()),
        if active { theme.label } else { theme.secondary },
        theme,
    )
}
#[allow(clippy::too_many_arguments)]
pub fn toggle(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    glyph: Option<Icon>,
    on: bool,
    size: ControlSize,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    let label_size = match size {
        ControlSize::Medium => typography.ui_size,
        ControlSize::Small => typography.small,
    };
    selectable_button(
        text_label(Button::new(id), label.into(), label_size),
        on,
        theme,
        cx,
    )
    .with_size(ControlSize::Small.kit())
    .h(px(ControlSize::Medium.height()))
    .px(space().sm)
    .rounded(ControlSize::Medium.radius(theme))
    .text_size(match size {
        ControlSize::Medium => typography.ui_size,
        ControlSize::Small => typography.small,
    })
    .font_family(typography.ui.clone())
    .font_weight(FontWeight::MEDIUM)
    .when_some(glyph, |button, glyph| {
        button.icon(KitIcon::empty().path(glyph.path()))
    })
}
pub fn toggle_chip(
    id: impl Into<ElementId>,
    label: &'static str,
    on: bool,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    toggle(
        id,
        label,
        None,
        on,
        ControlSize::Small,
        theme,
        typography,
        cx,
    )
}
/// A compact value choice whose label comes from user data.
pub fn data_choice(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    theme: &Theme,
    typography: &Typography,
    cx: &App,
) -> Button {
    selectable_button(
        plain_label(Button::new(id), label.into(), typography.small),
        selected,
        theme,
        cx,
    )
    .with_size(ControlSize::Small.kit())
    .h(px(ControlSize::Medium.height()))
    .px(space().sm)
    .rounded(ControlSize::Medium.radius(theme))
    .text_size(typography.small)
    .font_family(typography.ui.clone())
    .font_weight(FontWeight::MEDIUM)
}
pub fn micro_button(id: impl Into<ElementId>, glyph: Icon, theme: &Theme) -> Button {
    glyph_button(id, glyph, ControlSize::Small, None, theme.secondary, theme)
}
pub fn icon_button_disabled(
    id: impl Into<ElementId>,
    glyph: Icon,
    label: &'static str,
    theme: &Theme,
) -> Button {
    glyph_button(id, glyph, ControlSize::Medium, None, theme.disabled, theme)
        .disabled(true)
        .named(label, None)
        .cursor(action_cursor(false))
}
pub fn reset_button(id: impl Into<ElementId>, glyph: Icon, theme: &Theme) -> Button {
    glyph_button(
        id,
        glyph,
        ControlSize::Small,
        Some(theme.warning_fill()),
        theme.warning,
        theme,
    )
}
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    style: gpui_kit::StyleRefinement,
    checked: bool,
    disabled: bool,
    label: SharedString,
    theme: Theme,
    on_click: Option<SwitchHandler>,
}
impl Switch {
    pub fn on_click(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(std::rc::Rc::new(handler));
        self
    }
}
impl gpui_kit::component::Disableable for Switch {
    fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}
impl Styled for Switch {
    fn style(&mut self) -> &mut gpui_kit::StyleRefinement {
        &mut self.style
    }
}
impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        use gpui_kit::base::{Switch as BaseSwitch, SwitchThumb, SwitchTrack};
        use gpui_kit::component::ActiveTheme as _;
        let theme = self.theme;
        let checked = self.checked;
        let thumb = SWITCH_HEIGHT - SWITCH_INSET * 2.0;
        let travel = SWITCH_WIDTH - thumb - SWITCH_INSET * 2.0;
        let fill = if checked {
            theme.accent
        } else {
            theme.switch_track()
        };
        let rest = if self.disabled {
            Rgba {
                a: fill.a * 0.5,
                ..fill
            }
        } else {
            fill
        };
        let thumb_x = gpui_kit::base::spring(
            (self.id.clone(), "thumb"),
            px(if checked { travel } else { 0.0 }),
            cx.theme().motion_tokens().spring_move,
            window,
            cx,
        );
        let on_click = self.on_click.clone();
        let mut outer = div();
        *outer.style() = self.style;
        outer.child(
            BaseSwitch::new(self.id.clone())
                .checked(checked)
                .disabled(self.disabled)
                .cursor(action_cursor(!self.disabled))
                .accessibility_label(self.label)
                .when_some(on_click, |this, on_click| {
                    this.on_change(move |next, _, window, cx| on_click(&next, window, cx))
                })
                .flex()
                .child(
                    SwitchTrack::new((self.id.clone(), "track"))
                        .checked(checked)
                        .disabled(self.disabled)
                        .debug_selector(|| "switch-track".into())
                        .w(px(SWITCH_WIDTH))
                        .h(px(SWITCH_HEIGHT))
                        .rounded(theme.radius_full())
                        .flex()
                        .items_center()
                        .px(px(SWITCH_INSET))
                        .bg(rest)
                        .child(
                            SwitchThumb::new(checked)
                                .size(px(thumb))
                                .rounded(theme.radius_full())
                                .left(thumb_x)
                                .bg(theme.switch_thumb())
                                .shadow(vec![gpui_kit::BoxShadow {
                                    inset: false,
                                    color: theme.shadow(0.3, 0.5).into(),
                                    offset: gpui_kit::point(px(0.0), px(1.0)),
                                    blur_radius: px(2.0),
                                    spread_radius: px(0.0),
                                }]),
                        ),
                ),
        )
    }
}
pub fn switch(
    id: impl Into<ElementId>,
    on: bool,
    label: impl Into<SharedString>,
    theme: &Theme,
) -> Switch {
    Switch {
        id: id.into(),
        style: gpui_kit::StyleRefinement::default(),
        checked: on,
        disabled: false,
        label: label.into(),
        theme: *theme,
        on_click: None,
    }
}
pub fn labelled_switch(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    on: bool,
    enabled: bool,
    theme: &Theme,
    typography: &Typography,
    toggle: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let id: ElementId = id.into();
    let label: SharedString = label.into();
    let toggle = std::rc::Rc::new(toggle);
    let from_label = toggle.clone();
    div()
        .id(id.clone())
        .test_support()
        .flex_none()
        .h(px(ControlSize::Medium.height()))
        .flex()
        .items_center()
        .gap(space().sm)
        .child(
            div()
                .id("switch-label")
                .test_support()
                .debug_selector(|| "labelled-switch-label".into())
                .text_size(typography.ui_size)
                .font_weight(FontWeight::MEDIUM)
                .text_color(if enabled { theme.label } else { theme.disabled })
                .cursor(action_cursor(enabled))
                .when(enabled, |text| {
                    text.on_click(move |_, window, cx| from_label(&!on, window, cx))
                })
                .child(label.clone()),
        )
        .child(
            switch((id, "switch"), on, label, theme)
                .disabled(!enabled)
                .on_click(move |next, window, cx| toggle(next, window, cx)),
        )
}
