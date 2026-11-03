use super::*;
use crate::assets::Icon;
use crate::theme::{Theme, Typography};
use crate::ui::{self, Named as _};

use gpui_kit::{Context, IntoElement, SharedString, Window, div, prelude::*, px};
pub(super) fn strip_fades(offset: f32, max_offset: f32) -> (bool, bool) {
    if max_offset <= 0.0 {
        return (false, false);
    }
    let scrolled = -offset;
    (scrolled > 0.5, scrolled < max_offset - 0.5)
}
pub(super) const TARGET_MIN_WIDTH: f32 = 160.0;
/// The page card starts this far from the window's top edge; its first row is centred on the
/// window controls' axis.
const CARD_INSET: f32 = 4.0;
const TITLE_ROW: f32 = ui::TITLEBAR_HEIGHT - 2.0 * CARD_INSET;
/// Visible tools and their shortcut order. MCP and Settings live in the footer;
/// Projects is reached through the project switcher.
const SIDEBAR_TOOLS: [Tool; 9] = [
    Tool::Dashboard,
    Tool::Proxy,
    Tool::Target,
    Tool::Logger,
    Tool::Repeater,
    Tool::Comparer,
    Tool::Decoder,
    Tool::Findings,
    Tool::Resources,
];
const SIDEBAR_NAVIGATION: [Tool; 11] = [
    Tool::Dashboard,
    Tool::Proxy,
    Tool::Repeater,
    Tool::Target,
    Tool::Intruder,
    Tool::Comparer,
    Tool::Decoder,
    Tool::Logger,
    Tool::Findings,
    Tool::Resources,
    Tool::Mcp,
];
/// Where a hairline separates the navigation: capture and send, analysis, records.
const SIDEBAR_GROUP_STARTS: [Tool; 2] = [Tool::Comparer, Tool::Findings];
/// Keep the established ⌘1–⌘9 bindings independent of navigation order.
pub fn tool_slots() -> Vec<Tool> {
    SIDEBAR_TOOLS.to_vec()
}
struct SidebarScroll {
    handle: gpui_kit::ScrollHandle,
    tool: Option<Tool>,
}
impl Tool {
    fn tile(self) -> crate::theme::Tile {
        use crate::theme::Tile;
        match self {
            Self::Dashboard | Self::Mcp => Tile::Indigo,
            Self::Proxy | Self::Resources => Tile::Green,
            Self::Repeater | Self::Projects => Tile::Blue,
            Self::Target => Tile::Teal,
            Self::Intruder => Tile::Orange,
            Self::Comparer => Tile::Purple,
            Self::Decoder => Tile::Pink,
            Self::Findings => Tile::Red,
            Self::Logger | Self::Settings => Tile::Gray,
        }
    }
}
impl Workspace {
    pub(super) fn workspace_width(&self, window: &Window) -> f32 {
        f32::from(window.viewport_size().width) - self.sidebar_width(window)
    }
    /// The full content width available to a tool page.
    pub(super) fn page_width(&self, window: &Window) -> f32 {
        self.workspace_width(window)
    }

    pub(super) fn render_sidebar(
        &self,
        surface: gpui_kit::Rgba,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let current = self.tool;
        let reduce_motion = cx.reduce_motion();
        let pulse = self.sidebar_pulse;
        let typography = cx.global::<Typography>().clone();
        let scroll_state = window.use_keyed_state("sidebar-scroll", cx, |_, _| SidebarScroll {
            handle: Default::default(),
            tool: None,
        });
        let scroll = scroll_state.read(cx).handle.clone();
        if scroll_state.read(cx).tool != Some(current) {
            if let Some(index) = SIDEBAR_NAVIGATION.iter().position(|tool| *tool == current) {
                // Group dividers are children of the scrolling column too.
                let dividers = SIDEBAR_NAVIGATION[..=index]
                    .iter()
                    .filter(|tool| SIDEBAR_GROUP_STARTS.contains(tool))
                    .count();
                scroll.scroll_to_item(index + dividers);
            }
            scroll_state.update(cx, |state, _| state.tool = Some(current));
        }
        let mut items: Vec<(Tool, gpui_kit::AnyElement)> = Vec::new();
        // Settings is a window of its own, opened with ⌘, from the app menu or the command
        // palette as in other macOS apps; the sidebar lists only places in this window.
        for (index, tool) in Tool::ALL.into_iter().enumerate() {
            if tool == Tool::Projects {
                continue;
            }
            let id = gpui_kit::ElementId::from(("tool", index));
            let item = ui::sidebar_item(
                id,
                crate::i18n::text(tool.label()),
                tool.icon(),
                tool.tile(),
                tool == current,
                &self.sidebar_focus,
                window,
                cx,
                &theme,
                &typography,
            )
            .on_click(cx.listener(move |this, _, window, cx| {
                this.select_tool(tool, cx);
                if this.sidebar_is_compact(window) {
                    this.compact_sidebar_open = false;
                }
                if this.tool == tool {
                    this.pulse_tool(tool, cx);
                }
            }));
            let item_selector = format!("sidebar-tool-{}", tool.label());
            let item = div()
                .debug_selector(move || item_selector.clone())
                .relative()
                .child(item)
                .when_some(
                    pulse
                        .filter(|(pulsed, _)| *pulsed == tool)
                        .map(|(_, id)| id),
                    |item, id| item.child(ui::sidebar_pulse(id, reduce_motion, &theme)),
                );
            items.push((tool, item.into_any_element()));
        }
        let mut take = |tool: Tool| {
            items
                .iter()
                .position(|(candidate, _)| *candidate == tool)
                .map(|at| items.remove(at).1)
        };
        let mut navigation = div()
            .id("sidebar-navigation")
            .debug_selector(|| "sidebar-navigation".into())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .px(ui::space().sm)
            .pt(ui::space().xs)
            .gap(ui::space().xxs)
            .overflow_y_scroll()
            .track_scroll(&scroll);
        for tool in SIDEBAR_NAVIGATION {
            if SIDEBAR_GROUP_STARTS.contains(&tool) {
                navigation = navigation.child(ui::sidebar_divider("sidebar-group-divider", &theme));
            }
            if let Some(item) = take(tool) {
                navigation = navigation.child(item);
            }
        }
        let gap = ui::space().sm;
        // The window controls sit on the window surface above the navigation, with the toggle
        // beside them where the page card's title row keeps it when the sidebar is hidden.
        // The row sits inside the sidebar's insets; lifting it puts the toggle on the titlebar's
        // centre line, where it stays when the sidebar is hidden and level with the window
        // controls.
        let lift =
            px(CARD_INSET) + ui::space().xs + px(TITLE_ROW / 2.0) - px(ui::TITLEBAR_HEIGHT / 2.0);
        let header = div()
            .relative()
            .top(-lift)
            .flex()
            .items_center()
            .h(px(TITLE_ROW))
            .child(
                div()
                    .flex_none()
                    .h_full()
                    .w(self.sidebar_toggle_left() - gap - ui::space().sm)
                    .map(ui::window_drag),
            )
            .child(self.sidebar_toggle(&theme, window, cx))
            .child(div().flex_1().h_full().map(ui::window_drag));
        let card = ui::sidebar_panel(
            "tools",
            px(self.sidebar_panel_width(window)),
            gpui_kit::Rgba { a: 0.0, ..surface },
            header,
            &theme,
        )
        .debug_selector(|| "sidebar-card".into())
        .w_full()
        .track_focus(&self.sidebar_focus)
        .child(navigation)
        .child(
            // Settings is always in sight as an ordinary row at the foot; it opens its own window.
            // The project owns the whole window, so it sits below it like an account.
            ui::sidebar_footer(&theme).child(
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(ui::space().xxs)
                    .child(
                        div().debug_selector(|| "open-settings".into()).child(
                            ui::sidebar_item(
                                "open-settings",
                                crate::i18n::text(Tool::Settings.label()),
                                Tool::Settings.icon(),
                                Tool::Settings.tile(),
                                false,
                                &self.sidebar_focus,
                                window,
                                cx,
                                &theme,
                                &typography,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.open_settings(&OpenSettings, window, cx);
                                    if this.sidebar_is_compact(window) {
                                        this.compact_sidebar_open = false;
                                    }
                                },
                            )),
                        ),
                    )
                    .child(self.render_project_switcher(&theme, &typography, cx)),
            ),
        );
        div()
            .size_full()
            .pl(gap)
            .pr(gap / 2.0)
            .pt(px(CARD_INSET))
            .pb(gap)
            .child(card)
    }
    /// The project switcher at the foot of the sidebar: the current project's name with a ⌃
    /// that opens a menu of recent projects, New project and Manage projects.
    pub(super) fn render_project_switcher(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let open = self
            .context_menu
            .as_ref()
            .is_some_and(|menu| menu.target == MenuTarget::ProjectSwitcher);
        div()
            .id("current-project-switch")
            .debug_selector(|| "current-project-switch".into())
            .w_full()
            .h(px(ui::SIDEBAR_ITEM_HEIGHT))
            .min_w_0()
            .px(ui::space().sm)
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .rounded(theme.radius_micro)
            .cursor(crate::ui::action_cursor(true))
            .text_size(typography.ui_size)
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(if !theme.dark {
                // design-lint: allow — the design guidelines mandate pure black for light-mode nav names.
                gpui_kit::rgb(0x000000)
            } else {
                theme.label
            })
            // The same tints as the sidebar rows above it.
            .when(open, |row| row.bg(theme.sidebar_selection(false, true)))
            .when(!open, |row| {
                let (hover, pressed) = (theme.sidebar_hover(), theme.sidebar_pressed());
                row.hover(move |style| style.bg(hover))
                    .active(move |style| style.bg(pressed))
            })
            .aria_label("Switch project")
            .aria_expanded(open)
            .child(ui::project_mark(&self.current_project.name(), typography))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(SharedString::from(self.current_project.name())),
            )
            .child(ui::icon(Icon::ChevronUp, ui::ICON_SMALL, theme.secondary))
            .child(ui::anchor_probe(
                self.menu_anchor(MenuTarget::ProjectSwitcher),
            ))
            .on_mouse_down(
                gpui_kit::MouseButton::Left,
                cx.listener(|this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.refresh_projects();
                    this.open_anchored_menu(event.position, MenuTarget::ProjectSwitcher, cx);
                }),
            )
    }
    pub(super) fn sidebar_is_compact(&self, window: &Window) -> bool {
        let scale = self.settings.appearance.text_size / 13.0;
        f32::from(window.viewport_size().width) < 700.0 * scale
    }
    fn sidebar_panel_width(&self, window: &Window) -> f32 {
        let minimum = crate::settings::SIDEBAR_MIN_WIDTH;
        let maximum = (f32::from(window.viewport_size().width) - 400.0).clamp(minimum, 360.0);
        self.settings
            .window
            .sidebar_width
            .unwrap_or(SIDEBAR_WIDTH)
            .clamp(minimum, maximum)
    }
    /// A narrow window hides the sidebar until the toggle opens it; wider windows follow the setting.
    pub(super) fn sidebar_is_visible(&self, window: &Window) -> bool {
        if self.sidebar_is_compact(window) {
            self.compact_sidebar_open
        } else {
            self.settings.window.sidebar
        }
    }
    pub(super) fn sidebar_width(&self, window: &Window) -> f32 {
        if !self.sidebar_is_visible(window) {
            return 0.0;
        }
        self.sidebar_panel_width(window)
    }
    /// Window controls stay above the navigation and the tool's own toolbar.
    pub(super) fn render_workspace_content(
        &self,
        content: gpui_kit::Div,
        surface: gpui_kit::Rgba,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let top_bar = self.top_bar.borrow_mut().take();
        let content = div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .when_some(top_bar, |column, bar| {
                column.child(
                    ui::tool_bar(theme)
                        // The card behind is already white; a square fill here would poke out of
                        // the card's rounded corners.
                        .bg(gpui_kit::transparent_black())
                        .debug_selector(|| "top-bar".into())
                        .when(self.tool == REPEATER, |bar| bar.p_0())
                        .child(bar),
                )
            })
            .child(content);
        // The page is one big card on the window surface; the sidebar sits on the surface beside
        // it, and with the sidebar hidden the card's title row carries the window controls.
        let visible = self.sidebar_is_visible(window);
        let gap = ui::space().sm;
        let theme_copy = *theme;
        let titled = |bar: gpui_kit::AnyElement, content: gpui_kit::Div, left: gpui_kit::Pixels| {
            // The project's name sits in the window's title strip with the window controls, so
            // the card below starts directly with the page's own first row.
            div()
                .size_full()
                .min_w_0()
                .flex()
                .flex_col()
                .child(bar)
                .child(
                    div().flex_1().min_h_0().pr(gap).pb(gap).pl(left).child(
                        div()
                            .size_full()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .rounded(theme_copy.radius_surface)
                            .border_1()
                            .border_color(theme_copy.hairline())
                            .bg(theme_copy.elevated)
                            .child(div().flex_1().min_h_0().min_w_0().child(content)),
                    ),
                )
        };
        if !visible {
            let bar = self
                .render_titlebar(theme, window, cx, true)
                .into_any_element();
            return div()
                .size_full()
                .bg(surface)
                .child(titled(bar, content, gap))
                .into_any_element();
        }
        let bar = self
            .render_titlebar(theme, window, cx, false)
            .into_any_element();
        let page = titled(bar, content, gap / 2.0);
        let body = if self.sidebar_is_compact(window) {
            div()
                .debug_selector(|| "compact-workspace".into())
                .size_full()
                .flex()
                .child(
                    div()
                        .w(px(self.sidebar_panel_width(window)))
                        .h_full()
                        .flex_none()
                        .child(self.render_sidebar(surface, theme, window, cx)),
                )
                .child(div().flex_1().min_w_0().h_full().child(page))
                .into_any_element()
        } else {
            let viewport_width = window.viewport_size().width;
            let previous_width = self.sidebar_split.read(cx).container_size();
            // Retained splits normally scale with the container; navigation keeps its saved width.
            if self.rebuild_sidebar_split.replace(false)
                || (previous_width != px(0.0) && (previous_width - viewport_width).abs() > px(1.0))
            {
                self.sidebar_split.update(cx, |state, _| state.clear());
            }
            let maximum = (f32::from(viewport_width) - 400.0)
                .clamp(crate::settings::SIDEBAR_MIN_WIDTH, 360.0);
            gpui_kit::component::h_resizable("workspace-sidebar-split")
                .with_state(&self.sidebar_split)
                .with_handle_appearance(ui::message_split_handle(theme))
                .child(
                    gpui_kit::component::resizable_panel()
                        .flex_none()
                        .size(px(self.sidebar_width(window)))
                        .size_range(px(crate::settings::SIDEBAR_MIN_WIDTH)..px(maximum))
                        .child(self.render_sidebar(surface, theme, window, cx)),
                )
                .child(gpui_kit::component::resizable_panel().min_w_0().child(page))
                .into_any_element()
        };
        div().size_full().bg(surface).child(body).into_any_element()
    }
    fn titlebar_leading(&self) -> f32 {
        if cfg!(target_os = "macos") {
            ui::MACOS_TITLEBAR_LEADING
        } else {
            ui::BAND_INSET
        }
    }
    /// Where the sidebar toggle's box starts, from the window's left edge.
    fn sidebar_toggle_left(&self) -> gpui_kit::Pixels {
        px(self.titlebar_leading().max(16.0))
    }
    /// The sidebar toggle keeps one window position in every navigation state.
    fn sidebar_toggle(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::component::button::Button {
        ui::icon_button("toggle-sidebar", Icon::Sidebar, false, theme)
            .named(
                if self.sidebar_is_visible(window) {
                    "Hide sidebar"
                } else {
                    "Show sidebar"
                },
                Some("⌃⌘S"),
            )
            .on_click(
                cx.listener(|this, _, window, cx| this.toggle_sidebar(&ToggleSidebar, window, cx)),
            )
    }
    /// Hand the page's top-level navigation or first row of actions to the window toolbar.
    pub(super) fn hoist_top_bar(&self, bar: impl IntoElement) {
        *self.top_bar.borrow_mut() = Some(bar.into_any_element());
    }
    /// One stable title bar owns window dragging and the navigation toggle.
    pub(super) fn render_titlebar(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
        controls: bool,
    ) -> impl IntoElement {
        let typography = cx.global::<Typography>().clone();
        ui::window_titlebar(theme)
            .bg(gpui_kit::transparent_black())
            .border_b_0()
            .id("workspace-titlebar")
            .debug_selector(|| "first-row".into())
            .when(controls, |bar| {
                bar.child(
                    div()
                        .flex_none()
                        .h_full()
                        .w(self.sidebar_toggle_left())
                        .debug_selector(|| "window-controls-drag-region".into())
                        .map(ui::window_drag),
                )
                .child(self.sidebar_toggle(theme, window, cx))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .px(ui::space().sm)
                    .text_center()
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_size(typography.ui_size)
                    .debug_selector(|| "titlebar-title-drag-region".into())
                    .child(self.current_project.name().to_string())
                    .map(ui::window_drag),
            )
    }
}
