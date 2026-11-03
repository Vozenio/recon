use gpui_kit::{
    App, Global, Hsla, Pixels, Rgba, SharedString, WindowAppearance, font, px, rgb, rgba,
};
#[derive(Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub window: Rgba,
    pub chrome: Rgba,
    pub elevated: Rgba,
    pub track: Rgba,
    pub separator: Rgba,
    pub label: Rgba,
    pub secondary: Rgba,
    pub tertiary: Rgba,
    pub disabled: Rgba,
    pub accent: Rgba,
    pub accent_hover: Rgba,
    pub accent_active: Rgba,
    pub on_accent: Rgba,
    pub selection: Rgba,
    pub control: Rgba,
    pub control_hover: Rgba,
    pub control_active: Rgba,
    pub line_highlight: Rgba,
    pub success: Rgba,
    pub risk_low: Rgba,
    pub warning: Rgba,
    pub danger: Rgba,
    pub critical: Rgba,
    pub danger_hover: Rgba,
    pub danger_active: Rgba,
    pub syntax_keyword: Rgba,
    pub syntax_key: Rgba,
    pub syntax_string: Rgba,
    pub syntax_number: Rgba,
    pub syntax_literal: Rgba,
    pub find_match: Rgba,
    pub find_active: Rgba,
    pub find_active_border: Rgba,
    pub radius: Pixels,
    pub radius_compact: Pixels,
    pub radius_micro: Pixels,
    pub radius_card: Pixels,
    pub radius_surface: Pixels,
}
impl Global for Theme {}
impl Theme {
    pub fn light() -> Self {
        Self {
            dark: false,
            window: rgb(0xffffff),
            chrome: rgb(0xdae6f2),
            elevated: rgb(0xffffff),
            track: rgba(0x0000001a),
            separator: rgba(0x00000062),
            label: rgba(0x000000d9),
            secondary: rgb(0x555b5f),
            tertiary: rgb(0x61676b),
            disabled: rgb(0xb0b0b5),
            accent: rgb(0x0088ff),
            accent_hover: rgb(0x0063c6),
            accent_active: rgb(0x00539f),
            on_accent: rgb(0xffffff),
            selection: rgba(0x0071e33d),
            control: rgb(0xffffff),
            control_hover: rgba(0x0000001c),
            control_active: rgba(0x00000030),
            line_highlight: rgba(0x00000008),
            success: rgb(0x1a7f37),
            risk_low: rgb(0x15747c),
            warning: rgb(0xb25000),
            danger: rgb(0xd70015),
            critical: rgb(0x7624b5),
            danger_hover: rgb(0xb80012),
            danger_active: rgb(0x99000f),
            syntax_keyword: rgb(0x9951c0),
            syntax_key: rgb(0x0877b0),
            syntax_string: rgb(0x168148),
            syntax_number: rgb(0xa65f08),
            syntax_literal: rgb(0x9951c0),
            find_match: rgba(0xffd60a66),
            find_active: rgba(0xff7b00e6),
            find_active_border: rgb(0x6b3600),
            radius: px(7.0),
            radius_compact: px(6.0),
            radius_micro: px(5.0),
            radius_card: px(12.0),
            radius_surface: px(14.0),
        }
    }
    pub fn dark() -> Self {
        Self {
            dark: true,
            window: rgb(0x1e1e1e),
            chrome: rgb(0x141517),
            elevated: rgb(0x1e1e1e),
            track: rgba(0xffffff1a),
            separator: rgba(0xffffff54),
            label: rgba(0xffffffd9),
            secondary: rgb(0xa6aba6),
            tertiary: rgb(0x8f948f),
            disabled: rgb(0x6c6c72),
            accent: rgb(0x0091ff),
            accent_hover: rgb(0x1f7fe0),
            accent_active: rgb(0x1a6bbd),
            on_accent: rgb(0xffffff),
            selection: rgba(0x2b94ff59),
            control: rgba(0xffffff14),
            control_hover: rgba(0xffffff24),
            control_active: rgba(0xffffff36),
            line_highlight: rgba(0xffffff09),
            success: rgb(0x79c795),
            risk_low: rgb(0x7dbdc3),
            warning: rgb(0xff9f0a),
            danger: rgb(0xff5f55),
            critical: rgb(0xd6a0ff),
            danger_hover: rgb(0xe04a42),
            danger_active: rgb(0xc23c35),
            syntax_keyword: rgb(0xd6a1eb),
            syntax_key: rgb(0x79c3ff),
            syntax_string: rgb(0x87d99d),
            syntax_number: rgb(0xf0c078),
            syntax_literal: rgb(0xd6a1eb),
            find_match: rgba(0xffd60a28),
            find_active: rgba(0xff9f0a80),
            find_active_border: rgb(0xffe28a),
            radius: px(7.0),
            radius_compact: px(6.0),
            radius_micro: px(5.0),
            radius_card: px(12.0),
            radius_surface: px(14.0),
        }
    }
    pub fn for_appearance(appearance: WindowAppearance) -> Self {
        match appearance {
            WindowAppearance::Dark | WindowAppearance::VibrantDark => Self::dark(),
            WindowAppearance::Light | WindowAppearance::VibrantLight => Self::light(),
        }
    }
    pub fn selection_fill(&self) -> Rgba {
        mix(
            self.elevated,
            self.accent,
            if self.dark { 0.20 } else { 0.14 },
        )
    }
    pub fn with_accent(mut self, colour: Rgba) -> Self {
        let ink = if self.dark {
            rgb(0xffffff)
        } else {
            rgb(0x000000)
        };
        self.accent = readable_colour(colour, self.elevated, ink);
        self.accent_hover = mix(self.accent, rgb(0x000000), 0.12);
        self.accent_active = mix(self.accent, rgb(0x000000), 0.24);
        self.selection = tint(self.accent, if self.dark { 0.35 } else { 0.24 });
        self
    }
    /// A retained selection stays visible when another region or window owns input.
    pub fn collection_selection(&self, focused: bool, window_active: bool) -> Rgba {
        if focused && window_active {
            self.selection_fill()
        } else {
            mix(
                self.elevated,
                self.label,
                if window_active {
                    if self.dark { 0.13 } else { 0.085 }
                } else {
                    0.055
                },
            )
        }
    }
    /// Quiet window chrome, distinct from opaque work surfaces.
    pub fn navigation_surface(&self) -> Rgba {
        if self.dark {
            rgb(0x252628)
        } else {
            rgb(0xf2f3f4)
        }
    }
    pub fn toolbar(&self) -> Rgba {
        if self.dark {
            rgb(0x292a2c)
        } else {
            rgb(0xf7f7f7)
        }
    }
    pub fn sidebar_hover(&self) -> Rgba {
        if self.dark {
            tint(rgb(0xffffff), 0.05)
        } else {
            tint(rgb(0x000000), 0.035)
        }
    }
    pub fn sidebar_pressed(&self) -> Rgba {
        if self.dark {
            tint(rgb(0xffffff), 0.09)
        } else {
            tint(rgb(0x000000), 0.07)
        }
    }
    pub fn sidebar_selection(&self, focused: bool, window_active: bool) -> Rgba {
        if focused && window_active {
            return self.selection_fill();
        }
        let ink = if self.dark {
            rgb(0xffffff)
        } else {
            rgb(0x000000)
        };
        tint(
            ink,
            match (window_active, self.dark) {
                (true, true) => 0.14,
                (true, false) => 0.10,
                (false, _) => 0.06,
            },
        )
    }
    pub fn filled_fill(&self) -> Rgba {
        readable_colour(self.accent, self.on_accent, rgb(0x000000))
    }
    pub fn filled_hover(&self) -> Rgba {
        mix(self.filled_fill(), rgb(0x000000), 0.08)
    }
    pub fn filled_active(&self) -> Rgba {
        mix(self.filled_fill(), rgb(0x000000), 0.16)
    }
    /// Marked text prioritizes its contents over the underlying syntax colour.
    pub fn marked_foreground(&self) -> Rgba {
        self.label
    }
    pub fn status_pill_foreground(&self, colour: Rgba) -> Rgba {
        mix(colour, self.label, if self.dark { 0.5 } else { 0.4 })
    }
    pub fn status_pill_fill(&self, colour: Rgba, amount: f32) -> Rgba {
        mix(self.elevated, colour, amount)
    }
    pub fn destructive_fill(&self) -> Rgba {
        if self.dark {
            rgb(0xd9342a)
        } else {
            self.danger
        }
    }
    pub fn destructive_hover(&self) -> Rgba {
        if self.dark {
            mix(self.destructive_fill(), rgb(0x000000), 0.12)
        } else {
            self.danger_hover
        }
    }
    pub fn destructive_active(&self) -> Rgba {
        if self.dark {
            mix(self.destructive_fill(), rgb(0x000000), 0.24)
        } else {
            self.danger_active
        }
    }
    /// A shallow neutral step separates document tabs from their address toolbar.
    /// A quiet fill that sets a grouped card or a secondary control apart without an outline.
    /// The resting fill of a secondary control; a step darker than [`Self::soft_fill`] so it still
    /// reads on a soft card.
    pub fn control_fill(&self) -> Rgba {
        mix(
            self.elevated,
            self.label,
            if self.dark { 0.13 } else { 0.08 },
        )
    }
    /// The fill a coloured tab takes, so the colour menu can show exactly what a tab will look like.
    /// The track's colour as it looks over the page: opaque, for fades that must end exactly on it.
    pub fn track_surface(&self) -> Rgba {
        mix(
            self.elevated,
            Rgba {
                a: 1.0,
                ..self.track
            },
            self.track.a,
        )
    }
    pub fn tab_tint(&self, colour: Rgba, current: bool) -> Rgba {
        mix(
            self.elevated,
            colour,
            match (self.dark, current) {
                (false, false) => 0.18,
                (false, true) => 0.34,
                (true, false) => 0.18,
                (true, true) => 0.36,
            },
        )
    }
    pub fn soft_fill(&self) -> Rgba {
        mix(
            self.elevated,
            self.label,
            if self.dark { 0.07 } else { 0.045 },
        )
    }
    pub fn target_surface(&self) -> Rgba {
        mix(
            self.elevated,
            self.label,
            if self.dark { 0.02 } else { 0.015 },
        )
    }
    /// The neutral plane the cards float on: a step darker than the cards in both themes, so a
    /// card reads as a card without leaning on its border alone.
    pub fn grouped(&self) -> Rgba {
        if self.dark {
            self.chrome
        } else {
            rgb(0xeff1f2)
        }
    }
    pub fn menu_surface(&self) -> Rgba {
        if self.dark {
            Rgba {
                a: 1.0,
                ..self.chrome
            }
        } else {
            self.elevated
        }
    }
    pub fn menu_edge(&self) -> Rgba {
        tint(self.label, if self.dark { 0.14 } else { 0.2 })
    }
    pub fn shadow(&self, light: f32, dark: f32) -> Rgba {
        tint(rgb(0x000000), if self.dark { dark } else { light })
    }
    pub fn hairline(&self) -> Rgba {
        if self.dark {
            tint(self.label, 26.0 / 255.0)
        } else {
            tint(rgb(0x000000), 26.0 / 255.0)
        }
    }
    pub fn panel_edge(&self) -> Rgba {
        tint(self.label, if self.dark { 0.17 } else { 0.14 })
    }
    pub fn segment_raised(&self) -> Rgba {
        if self.dark {
            self.control_active
        } else {
            self.elevated
        }
    }
    pub fn code_fill(&self) -> Rgba {
        mix(
            self.elevated,
            self.label,
            if self.dark { 0.06 } else { 0.035 },
        )
    }
    pub fn switch_track(&self) -> Rgba {
        if self.dark {
            tint(rgb(0xffffff), 0.16)
        } else {
            tint(rgb(0x000000), 0.12)
        }
    }
    pub fn switch_thumb(&self) -> Rgba {
        if self.dark { self.label } else { self.elevated }
    }
    pub fn info_fill(&self) -> Rgba {
        mix(
            self.elevated,
            self.accent,
            if self.dark { 0.14 } else { 0.09 },
        )
    }
    pub fn warning_fill(&self) -> Rgba {
        tint(self.warning, 0.12)
    }
    pub fn diff_added(&self) -> Rgba {
        mix(
            self.elevated,
            self.success,
            if self.dark { 0.26 } else { 0.24 },
        )
    }
    pub fn diff_removed(&self) -> Rgba {
        mix(
            self.elevated,
            self.danger,
            if self.dark { 0.26 } else { 0.24 },
        )
    }
    pub fn marker_fill(&self) -> Rgba {
        mix(
            self.elevated,
            self.warning,
            if self.dark { 0.30 } else { 0.28 },
        )
    }
    pub fn focus_ring(&self) -> Rgba {
        self.accent
    }
    pub fn collection_focus_ring(&self) -> Rgba {
        mix(self.elevated, self.label, 0.16)
    }
    pub fn selection_hover(&self) -> Rgba {
        self.row_hover()
    }
    pub fn row_hover(&self) -> Rgba {
        if self.dark {
            mix(self.elevated, rgb(0xffffff), 0.04)
        } else {
            mix(self.elevated, rgb(0x000000), 0.035)
        }
    }
    pub fn selection_active(&self) -> Rgba {
        mix(self.elevated, self.accent, 0.24)
    }
    pub fn radius_full(&self) -> Pixels {
        if self.radius <= px(0.0) {
            px(0.0)
        } else {
            px(9999.0)
        }
    }
}
/// The vivid fills of icon tiles, top and bottom of a gentle vertical gradient. They keep the
/// same hue in light and dark, like the system's settings icons.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tile {
    Blue,
    Green,
    Orange,
    Red,
    Purple,
    Gray,
    Yellow,
    Teal,
    Indigo,
    Pink,
}
impl Tile {
    pub fn fill(self) -> (Rgba, Rgba) {
        match self {
            Self::Blue => (rgb(0x4aa3ff), rgb(0x0a6cf0)),
            Self::Green => (rgb(0x5bd97a), rgb(0x1fa347)),
            Self::Orange => (rgb(0xffb340), rgb(0xf27a00)),
            Self::Red => (rgb(0xff7b72), rgb(0xe0281e)),
            Self::Purple => (rgb(0xd28cf5), rgb(0x9b3fd0)),
            Self::Gray => (rgb(0xa9a9b0), rgb(0x6b6b72)),
            Self::Yellow => (rgb(0xffd95a), rgb(0xe3a900)),
            Self::Teal => (rgb(0x5fd6e8), rgb(0x1696b8)),
            Self::Indigo => (rgb(0x8f8dff), rgb(0x4a47d6)),
            Self::Pink => (rgb(0xff8fb1), rgb(0xe03a73)),
        }
    }
}
pub fn tab_palette(dark: bool) -> [Rgba; 8] {
    if dark {
        [
            rgb(0xff9b95),
            rgb(0xff9f0a),
            rgb(0xffd60a),
            rgb(0x30d158),
            rgb(0x64d2ff),
            rgb(0x76baff),
            rgb(0xda9ff7),
            rgb(0xb7b7ba),
        ]
    } else {
        [
            rgb(0xaa000f),
            rgb(0xa32800),
            rgb(0x844a00),
            rgb(0x1a642b),
            rgb(0x005e88),
            rgb(0x0040dd),
            rgb(0x7b3c9b),
            rgb(0x59595e),
        ]
    }
}
pub fn tint(color: Rgba, alpha: f32) -> Rgba {
    Rgba { a: alpha, ..color }
}
pub fn mix(from: Rgba, to: Rgba, amount: f32) -> Rgba {
    Rgba {
        r: from.r + (to.r - from.r) * amount,
        g: from.g + (to.g - from.g) * amount,
        b: from.b + (to.b - from.b) * amount,
        a: 1.0,
    }
}
fn relative_luminance(colour: Rgba) -> f32 {
    let linear = |channel: f32| {
        if channel <= 0.04045 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(colour.r) + 0.7152 * linear(colour.g) + 0.0722 * linear(colour.b)
}
fn readable_colour(colour: Rgba, background: Rgba, ink: Rgba) -> Rgba {
    let background = relative_luminance(background);
    let legible = |colour| {
        let foreground = relative_luminance(colour);
        (foreground.max(background) + 0.05) / (foreground.min(background) + 0.05) >= 4.5
    };
    if legible(colour) {
        return colour;
    }
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let mid = (low + high) / 2.0;
        if legible(mix(colour, ink, mid)) {
            high = mid;
        } else {
            low = mid;
        }
    }
    mix(colour, ink, high)
}
#[derive(Clone)]
pub struct Typography {
    pub ui: SharedString,
    pub mono: SharedString,
    pub ui_size: Pixels,
    pub compact: Pixels,
    pub small: Pixels,
    pub mono_size: Pixels,
    pub line_height: Pixels,
}
impl Global for Typography {}
impl Typography {
    #[cfg(target_os = "macos")]
    pub const PREFERRED_MONO: [&'static str; 4] = ["SF Mono", "SFMono-Regular", "Menlo", "Monaco"];
    #[cfg(not(any(target_os = "macos", windows)))]
    pub const PREFERRED_MONO: [&'static str; 4] = [
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Noto Sans Mono",
        "monospace",
    ];
    #[cfg(windows)]
    pub const PREFERRED_MONO: [&'static str; 4] =
        ["Cascadia Mono", "Consolas", "Lucida Console", "Courier New"];
    pub fn new(mono: impl Into<SharedString>, mono_size: f32, ui_size: f32, cx: &App) -> Self {
        let mono = mono.into();
        let mono_size = px(mono_size);
        let _ = cx;
        Self {
            ui: if cfg!(windows) {
                "Segoe UI"
            } else if cfg!(target_os = "macos") {
                ".SystemUIFont"
            } else {
                "sans-serif"
            }
            .into(),
            mono,
            ui_size: px(ui_size),
            compact: px((ui_size - 1.0).max(11.0)),
            small: px((ui_size - 2.0).max(10.0)),
            mono_size,
            line_height: px((f32::from(mono_size) * 1.5).round()),
        }
    }
    pub fn detect(cx: &App) -> Self {
        Self::new(default_mono(cx), 12.0, 13.0, cx)
    }
}
pub fn default_mono(cx: &App) -> SharedString {
    let installed = cx.text_system().all_font_names();
    Typography::PREFERRED_MONO
        .into_iter()
        .find(|name| installed.iter().any(|candidate| candidate == name))
        .unwrap_or(if cfg!(windows) {
            "Consolas"
        } else if cfg!(target_os = "macos") {
            "Menlo"
        } else {
            "monospace"
        })
        .into()
}
#[derive(Clone)]
pub struct FontCatalog {
    pub monospace: Vec<SharedString>,
    pub installed: Vec<SharedString>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontStatus {
    Monospaced,
    Proportional,
    Missing,
}
impl Global for FontCatalog {}
impl FontCatalog {
    pub fn detect(cx: &App) -> Self {
        let system = cx.text_system();
        let probe = px(12.0);
        let mut installed: Vec<SharedString> = cx
            .text_system()
            .all_font_names()
            .into_iter()
            .filter(|name| !name.starts_with('.'))
            .map(SharedString::from)
            .collect();
        installed.sort();
        installed.dedup();
        let mut monospace: Vec<SharedString> = installed
            .iter()
            .filter(|name| {
                let id = system.resolve_font(&font((*name).clone()));
                let width = |ch| system.advance(id, probe, ch).ok().map(|size| size.width);
                match (width('i'), width('W'), width('0')) {
                    (Some(narrow), Some(wide), Some(digit)) => {
                        narrow == wide && wide == digit && narrow > px(0.0)
                    }
                    _ => false,
                }
            })
            .cloned()
            .collect();
        if monospace.is_empty() {
            monospace.push(default_mono(cx));
        }
        Self {
            monospace,
            installed,
        }
    }
    pub fn lookup(&self, wanted: &str) -> (Option<SharedString>, FontStatus) {
        let wanted = wanted.trim();
        if wanted.is_empty() {
            return (None, FontStatus::Missing);
        }
        let same = |name: &SharedString| name.eq_ignore_ascii_case(wanted);
        if let Some(found) = self.monospace.iter().find(|name| same(name)) {
            return (Some(found.clone()), FontStatus::Monospaced);
        }
        if let Some(found) = self.installed.iter().find(|name| same(name)) {
            return (Some(found.clone()), FontStatus::Proportional);
        }
        (None, FontStatus::Missing)
    }
    pub fn suggest(&self, typed: &str, limit: usize) -> Vec<SharedString> {
        let typed = typed.trim().to_lowercase();
        if typed.is_empty() {
            return Vec::new();
        }
        let exact = |name: &SharedString| name.to_lowercase() == typed;
        if self.monospace.iter().any(exact) {
            return Vec::new();
        }
        let starts: Vec<SharedString> = self
            .monospace
            .iter()
            .filter(|name| name.to_lowercase().starts_with(&typed))
            .cloned()
            .collect();
        let contains = self.monospace.iter().filter(|name| {
            let lower = name.to_lowercase();
            !lower.starts_with(&typed) && lower.contains(&typed)
        });
        starts
            .into_iter()
            .chain(contains.cloned())
            .take(limit)
            .collect()
    }
    pub fn resolve(&self, wanted: &str, cx: &App) -> SharedString {
        if let (Some(found), FontStatus::Monospaced) = self.lookup(wanted) {
            return found;
        }
        let preferred = default_mono(cx);
        self.monospace
            .iter()
            .find(|name| **name == preferred)
            .or_else(|| self.monospace.first())
            .cloned()
            .unwrap_or(preferred)
    }
}
pub fn apply_to_components(theme: &Theme, typography: &Typography, cx: &mut App) {
    use gpui_kit::component::{Theme as Kit, ThemeMode};
    let mode = if theme.dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Kit::update(cx, |kit| kit.mode = mode);
    Kit::update(cx, |kit| apply_to_component_theme(kit, theme, typography));
}

fn apply_to_component_theme(
    kit: &mut gpui_kit::component::Theme,
    theme: &Theme,
    typography: &Typography,
) {
    kit.radius = theme.radius_compact;
    kit.radius_lg = theme.radius_surface;
    kit.font_family = typography.ui.clone();
    kit.font_size = typography.ui_size;
    kit.mono_font_family = typography.mono.clone();
    kit.mono_font_size = typography.mono_size;
    kit.shadow = true;
    kit.focus_ring = false;
    let highlight = &mut std::sync::Arc::make_mut(&mut kit.highlight_theme).style;
    highlight.editor_background = Some(theme.elevated.into());
    highlight.editor_foreground = Some(theme.label.into());
    highlight.editor_active_line = Some(theme.line_highlight.into());
    let syntax = |colour: Rgba| {
        serde_json::from_value(serde_json::json!({"color": Hsla::from(colour)}))
            .expect("a theme colour is a valid syntax style")
    };
    highlight.syntax.keyword = Some(syntax(theme.syntax_keyword));
    highlight.syntax.property = Some(syntax(theme.syntax_key));
    highlight.syntax.string = Some(syntax(theme.syntax_string));
    highlight.syntax.string_escape = Some(syntax(theme.syntax_literal));
    highlight.syntax.number = Some(syntax(theme.syntax_number));
    highlight.syntax.boolean = Some(syntax(theme.syntax_literal));
    highlight.syntax.constant = Some(syntax(theme.syntax_literal));
    highlight.syntax.comment = Some(syntax(theme.secondary));
    let c = &mut kit.colors;
    let h = |colour: Rgba| Hsla::from(colour);
    c.background = h(theme.window);
    c.foreground = h(theme.label);
    c.border = h(theme.separator);
    c.input = h(theme.separator);
    c.ring = h(theme.focus_ring());
    c.caret = h(theme.accent);
    c.muted = h(theme.track);
    c.muted_foreground = h(theme.secondary);
    c.popover = h(theme.elevated);
    c.popover_foreground = h(theme.label);
    c.selection = h(theme.selection);
    c.accent = h(theme.control_hover);
    c.accent_foreground = h(theme.label);
    c.primary = h(theme.accent);
    c.primary_hover = h(theme.accent_hover);
    c.primary_active = h(theme.accent_active);
    c.primary_foreground = h(theme.on_accent);
    c.button = h(theme.control);
    c.button_foreground = h(theme.label);
    c.button_hover = h(theme.control_hover);
    c.button_active = h(theme.control_active);
    c.button_primary = h(theme.filled_fill());
    c.button_primary_foreground = h(theme.on_accent);
    c.button_primary_hover = h(theme.filled_hover());
    c.button_primary_active = h(theme.filled_active());
    c.button_secondary = h(theme.control);
    c.button_secondary_foreground = h(theme.label);
    c.button_secondary_hover = h(theme.control_hover);
    c.button_secondary_active = h(theme.control_active);
    c.button_danger = h(theme.destructive_fill());
    c.button_danger_foreground = h(theme.on_accent);
    c.button_danger_hover = h(theme.destructive_hover());
    c.button_danger_active = h(theme.destructive_active());
    c.button_success = h(theme.success);
    c.button_success_foreground = h(theme.on_accent);
    c.button_warning = h(theme.warning);
    c.button_warning_foreground = h(theme.on_accent);
    c.button_info = h(theme.accent);
    c.button_info_foreground = h(theme.on_accent);
    c.secondary = h(theme.control);
    c.secondary_hover = h(theme.control_hover);
    c.secondary_active = h(theme.control_active);
    c.secondary_foreground = h(theme.label);
    c.danger = h(theme.danger);
    c.danger_foreground = h(theme.on_accent);
    c.link = h(theme.accent);
    c.link_hover = h(theme.accent);
    c.link_active = h(theme.accent);
    c.drag_border = h(theme.accent);
    c.sidebar = h(theme.chrome);
    c.sidebar_foreground = h(theme.secondary);
    c.sidebar_border = h(theme.separator);
    c.sidebar_accent = h(theme.selection_fill());
    c.sidebar_accent_foreground = h(theme.label);
    c.sidebar_primary = h(theme.accent);
    c.sidebar_primary_foreground = h(theme.on_accent);
    c.table = h(theme.elevated);
    c.table_even = h(theme.elevated);
    c.table_head = h(theme.elevated);
    c.table_head_foreground = h(theme.tertiary);
    c.table_row_border = gpui_kit::transparent_black();
    c.table_hover = h(theme.row_hover());
    c.table_active = h(theme.collection_selection(false, true));
    c.table_active_border = h(theme.accent);
    c.table_foot = h(theme.chrome);
    c.table_foot_foreground = h(theme.tertiary);
    c.list_head = h(theme.chrome);
    c.list_even = h(theme.elevated);
    c.list_hover = h(theme.selection_hover());
    c.list_active = h(theme.collection_selection(false, true));
    c.list_active_border = h(theme.accent);
    c.switch = h(theme.switch_track());
    c.switch_thumb = h(theme.elevated);
    c.tab_bar = h(theme.chrome);
    c.tab_bar_segmented = h(theme.track);
    c.tab_active = h(theme.elevated);
    c.tab_active_foreground = h(theme.label);
    c.tab_foreground = h(theme.secondary);
    c.scrollbar = gpui_kit::transparent_black();
    c.scrollbar_thumb = h(tint(theme.label, 0.28));
    c.scrollbar_thumb_hover = h(tint(theme.label, 0.45));
    let colours = kit.colors;
    kit.tokens = gpui_kit::component::ThemeTokens::from(colours);
}
