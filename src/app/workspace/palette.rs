use super::*;
use crate::theme::{Theme, Typography};
use crate::ui::{self, Hint as _};
use gpui_kit::{Action, IntoElement, Menu, MenuItem, ScrollHandle, Size, div, point, px};
use std::ops::Range;

const PALETTE_WIDTH: f32 = 560.0;
const PALETTE_MIN_WIDTH: f32 = 360.0;
const PALETTE_TOP_FRACTION: f32 = 0.18;
const PALETTE_LIST_FRACTION: f32 = 0.6;
const PALETTE_EDGE: f32 = 32.0;
const RECENT_LIMIT: usize = 5;
const RECENT: &str = "Recent";
const PLACEHOLDER: &str = "Type a command or search…";
const TITLE_PATH_CHARS: usize = 32;

#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = repeater, no_json)]
pub struct SelectTool(pub Tool);

/// Show a Repeater tab and the Repeater with it, from any tool.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = repeater, no_json)]
pub struct OpenTab(pub usize);

/// Arrow moves wrap; page moves and Home/End stop at the list's ends.
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = repeater, no_json)]
pub struct MovePalette(pub isize);

pub(super) struct PaletteItem {
    pub(super) label: SharedString,
    pub(super) keywords: Vec<SharedString>,
    pub(super) action: Box<dyn Action>,
    pub(super) shortcut: Option<SharedString>,
    /// Full text for a tooltip when the label is shortened.
    pub(super) tip: Option<SharedString>,
    /// The Repeater tab that is on screen.
    pub(super) current: bool,
}
impl Clone for PaletteItem {
    fn clone(&self) -> Self {
        Self {
            label: self.label.clone(),
            keywords: self.keywords.clone(),
            action: self.action.boxed_clone(),
            shortcut: self.shortcut.clone(),
            tip: self.tip.clone(),
            current: self.current,
        }
    }
}
#[derive(Clone)]
pub(super) struct PaletteGroup {
    pub(super) label: SharedString,
    pub(super) items: Vec<PaletteItem>,
}
pub(super) struct PaletteContext {
    pub(super) tool: Tool,
    pub(super) held: bool,
    pub(super) has_closed_tab: bool,
    pub(super) active_tab: usize,
    pub(super) tabs: Vec<PaletteTab>,
}
/// One Repeater tab as the palette lists it.
pub(super) struct PaletteTab {
    pub(super) number: SharedString,
    pub(super) title: SharedString,
    pub(super) full: SharedString,
}
fn middle_elide(text: &str, limit: usize) -> String {
    let count = text.chars().count();
    if count <= limit {
        return text.to_string();
    }
    let head = limit * 2 / 5;
    let tail = limit - head - 1;
    let start: String = text.chars().take(head).collect();
    let end: String = text.chars().skip(count - tail).collect();
    format!("{start}…{end}")
}
/// A tab's palette entry: its name, or `<number> · METHOD path · host` with the
/// path shortened in the middle; the full text goes in the tooltip.
pub(super) fn tab_entry(
    index: usize,
    name: Option<&str>,
    request: &str,
    host: Option<&str>,
) -> PaletteTab {
    let number = (index + 1).to_string();
    let mut parts = request.lines().next().unwrap_or("").split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let target = parts.next().unwrap_or("/");
    let path = target.split('?').next().unwrap_or(target);
    let line = |path: &str| match host {
        Some(host) => format!("{number} · {method} {path} · {host}"),
        None => format!("{number} · {method} {path}"),
    };
    let full = line(path);
    match name {
        Some(name) => PaletteTab {
            number: number.clone().into(),
            title: name.to_string().into(),
            full: format!("{name} — {full}").into(),
        },
        None => PaletteTab {
            number: number.clone().into(),
            title: line(&middle_elide(path, TITLE_PATH_CHARS)).into(),
            full: full.into(),
        },
    }
}
/// Byte ranges of `label` that any word of `query` matches, case-insensitively.
pub(super) fn match_ranges(label: &str, query: &str) -> Vec<Range<usize>> {
    let lower = label.to_lowercase();
    if lower.len() != label.len() {
        return Vec::new();
    }
    let mut found: Vec<Range<usize>> = Vec::new();
    for term in query.split_whitespace() {
        let term = term.to_lowercase();
        for (at, _) in lower.match_indices(&term) {
            let range = at..at + term.len();
            if label.is_char_boundary(range.start) && label.is_char_boundary(range.end) {
                found.push(range);
            }
        }
    }
    found.sort_by_key(|range| range.start);
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in found {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}
pub(super) struct Palette {
    pub(super) open: bool,
    pub(super) field: Entity<Editor>,
    pub(super) groups: Vec<PaletteGroup>,
    pub(super) selected: usize,
    pub(super) applied: String,
    /// Commands run from the palette this session, most recent first.
    recent: Vec<PaletteItem>,
    return_focus: Option<FocusHandle>,
    scroll: ScrollHandle,
    _watch: Subscription,
}
impl Palette {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("PaletteField")
                .ui_font(true)
        });
        let watch = cx.observe(&field, |this, field, cx| {
            let text = field.read(cx).text().to_string();
            if text != this.palette.applied {
                this.palette.applied = text;
                this.palette.selected = 0;
                this.palette.scroll.scroll_to_item(0);
                cx.notify();
            }
        });
        Self {
            open: false,
            field,
            groups: Vec::new(),
            selected: 0,
            applied: String::new(),
            recent: Vec::new(),
            return_focus: None,
            scroll: ScrollHandle::new(),
            _watch: watch,
        }
    }
}
fn item(
    label: impl Into<SharedString>,
    keywords: impl IntoIterator<Item = SharedString>,
    action: Box<dyn Action>,
) -> PaletteItem {
    PaletteItem {
        label: crate::i18n::text(Into::<SharedString>::into(label)).into(),
        keywords: keywords.into_iter().collect(),
        action,
        shortcut: None,
        tip: None,
        current: false,
    }
}
macro_rules! is_one_of {
    ($action:expr; $($kind:ty),+ $(,)?) => {{
        let any = $action.as_any();
        false $(|| any.is::<$kind>())+
    }};
}
/// Whether a menu command means something on the current tool. Commands that
/// would do nothing here are left out instead of shown disabled.
fn applies(context: &PaletteContext, action: &dyn Action) -> bool {
    if is_one_of!(action;
        TogglePalette, crate::Quit, crate::Hide, crate::HideOthers, CloseSettings,
        OpenProxy, OpenLogger, SelectTool, OpenMcp, OpenProjects, OpenFindings)
    {
        return false;
    }
    let tool = context.tool;
    if is_one_of!(action; NewResource) {
        return tool == Tool::Resources;
    }
    if is_one_of!(action; NewFinding) {
        return tool == Tool::Findings;
    }
    if is_one_of!(action;
        Send, Cancel, FormatRequest, MinifyRequest, AddHeader, ChangeMethod, EditTarget,
        FollowRedirect, ToggleFollowRedirects, CopyAsCurl, PasteFromCurl, CopyResponseBody,
        SaveResponse, HistoryBack, HistoryForward, CloseTab, RenameTab, NextTab, PreviousTab,
        UrlEncodeSelection, UrlDecodeSelection, Base64EncodeSelection, Base64DecodeSelection,
        HtmlEncodeSelection, HtmlDecodeSelection, CaptureRepeaterEvidence)
    {
        return tool == REPEATER;
    }
    if is_one_of!(action;
        ComparePreviousDifference, CompareNextDifference, CompareToggleDifferences,
        CompareToggleBaseline, CompareToggleRules)
    {
        return tool == COMPARER;
    }
    if is_one_of!(action;
        Find, FindNext, FindPrevious, ToggleFindCase, ToggleFindWord, ToggleRequestWrap,
        ToggleResponseWrap, ToggleLayout, LayoutSideBySide, LayoutStacked, LayoutTabs, ResetSplit)
    {
        return matches!(tool, REPEATER | PROXY | LOGGER);
    }
    if is_one_of!(action; ForwardHeld, DropHeld) {
        return tool == PROXY && context.held;
    }
    if is_one_of!(action; ClearProxyHistory) {
        return tool == PROXY;
    }
    if is_one_of!(action; ClearLog) {
        return tool == LOGGER;
    }
    if is_one_of!(action; SendToRepeater) {
        return matches!(tool, PROXY | LOGGER);
    }
    if is_one_of!(action; ReopenTab) {
        return context.has_closed_tab;
    }
    true
}
/// The palette's command list. Menu commands come from the same `Menu` data
/// the menu bar is built from, so the two cannot drift; tool jumps and open
/// Repeater tabs are added here.
pub(super) fn groups(context: &PaletteContext, menus: &[Menu]) -> Vec<PaletteGroup> {
    let mut groups = Vec::new();
    let jumps: Vec<PaletteItem> = Tool::ALL
        .into_iter()
        .filter(|tool| *tool != context.tool)
        .map(|tool| {
            let action: Box<dyn Action> = match tool {
                Tool::Proxy => Box::new(OpenProxy),
                Tool::Logger => Box::new(OpenLogger),
                _ => Box::new(SelectTool(tool)),
            };
            item(
                rust_i18n::t!("ui.label.go_to_page", p0 = crate::i18n::text(tool.label()))
                    .to_string(),
                [tool.label().into(), "tool".into(), "open".into()],
                action,
            )
        })
        .collect();
    groups.push(PaletteGroup {
        label: crate::i18n::text("Go to").into(),
        items: jumps,
    });
    let tabs: Vec<PaletteItem> = context
        .tabs
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let mut entry = item(
                tab.title.clone(),
                [tab.number.clone(), "tab".into(), "repeater".into()],
                Box::new(OpenTab(index)),
            );
            entry.tip = Some(tab.full.clone());
            entry.current = index == context.active_tab;
            entry
        })
        .collect();
    groups.push(PaletteGroup {
        label: crate::i18n::text("Repeater tabs").into(),
        items: tabs,
    });
    let mut seen: Vec<Box<dyn Action>> = Vec::new();
    // Working menus first; the app menu and Help close the list.
    const ORDER: [&str; 9] = [
        "Request", "Convert", "Proxy", "View", "File", "Edit", "Window", "Recon", "Help",
    ];
    let mut ordered: Vec<&Menu> = menus.iter().collect();
    ordered.sort_by_key(|menu| {
        ORDER
            .iter()
            .position(|name| *name == menu.name.as_ref())
            .unwrap_or(ORDER.len())
    });
    for menu in ordered {
        let mut items = Vec::new();
        for entry in &menu.items {
            let MenuItem::Action {
                name,
                action,
                os_action,
                ..
            } = entry
            else {
                continue;
            };
            if os_action.is_some()
                || !applies(context, action.as_ref())
                || seen.iter().any(|kept| kept.partial_eq(action.as_ref()))
            {
                continue;
            }
            seen.push(action.boxed_clone());
            items.push(item(
                name.clone(),
                [menu.name.clone()],
                action.boxed_clone(),
            ));
        }
        groups.push(PaletteGroup {
            label: menu.name.clone(),
            items,
        });
    }
    groups.retain(|group| !group.items.is_empty());
    groups
}
/// Keep the items whose label, keywords or group contain every word of `query`.
pub(super) fn filter(groups: &[PaletteGroup], query: &str) -> Vec<PaletteGroup> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    groups
        .iter()
        .filter_map(|group| {
            let items: Vec<PaletteItem> = group
                .items
                .iter()
                .filter(|item| {
                    let haystack = std::iter::once(item.label.as_ref())
                        .chain(item.keywords.iter().map(AsRef::as_ref))
                        .chain(std::iter::once(group.label.as_ref()))
                        .collect::<Vec<&str>>()
                        .join(" ")
                        .to_lowercase();
                    terms.iter().all(|term| haystack.contains(term))
                })
                .cloned()
                .collect();
            (!items.is_empty()).then(|| PaletteGroup {
                label: group.label.clone(),
                items,
            })
        })
        .collect()
}
fn key_glyph(key: &str) -> String {
    let (mac, other) = match key {
        "enter" => ("↵", "Enter"),
        "backspace" => ("⌫", "Backspace"),
        "escape" => ("⎋", "Esc"),
        "tab" => ("⇥", "Tab"),
        "delete" => ("⌦", "Delete"),
        "up" => ("↑", "↑"),
        "down" => ("↓", "↓"),
        "left" => ("←", "←"),
        "right" => ("→", "→"),
        "space" => ("Space", "Space"),
        "pageup" => ("Page Up", "Page Up"),
        "pagedown" => ("Page Down", "Page Down"),
        "home" => ("Home", "Home"),
        "end" => ("End", "End"),
        other => return other.to_uppercase(),
    };
    if cfg!(target_os = "macos") {
        mac
    } else {
        other
    }
    .into()
}
pub(super) fn keys_label(binding: &gpui_kit::KeyBinding) -> SharedString {
    let mut text = String::new();
    for (at, stroke) in binding.keystrokes().iter().enumerate() {
        if at > 0 {
            text.push(' ');
        }
        let modifiers = stroke.modifiers();
        for (held, mac, other) in [
            (modifiers.control, "⌃", "Ctrl+"),
            (modifiers.alt, "⌥", "Alt+"),
            (modifiers.shift, "⇧", "Shift+"),
            (
                modifiers.platform,
                "⌘",
                if cfg!(windows) { "Win+" } else { "Super+" },
            ),
        ] {
            if held {
                text.push_str(if cfg!(target_os = "macos") {
                    mac
                } else {
                    other
                });
            }
        }
        text.push_str(&key_glyph(stroke.key()));
    }
    text.into()
}
fn shortcut_label(window: &Window, action: &dyn Action) -> Option<SharedString> {
    let tab = action.as_any().downcast_ref::<OpenTab>();
    let binding = match tab {
        Some(tab) => window.highest_precedence_binding_for_action(&SelectTab(tab.0))?,
        None => window.highest_precedence_binding_for_action(action)?,
    };
    (!binding.keystrokes().is_empty()).then(|| keys_label(&binding))
}
/// The list child to scroll to for the `selected` command: the row itself, or
/// its group heading when it is the group's first row, so the heading stays in view.
fn selected_child(groups: &[PaletteGroup], selected: usize) -> usize {
    let mut child = 0;
    let mut remaining = selected;
    for group in groups {
        child += 1;
        if remaining < group.items.len() {
            return if remaining == 0 {
                child - 1
            } else {
                child + remaining
            };
        }
        remaining -= group.items.len();
        child += group.items.len();
    }
    0
}
impl Workspace {
    /// What the list shows: the matches, or with an empty query the recent
    /// commands first and then everything.
    pub(super) fn visible_palette(&self) -> Vec<PaletteGroup> {
        let mut visible = filter(&self.palette.groups, &self.palette.applied);
        if self.palette.applied.trim().is_empty() {
            let recent: Vec<PaletteItem> = self
                .palette
                .recent
                .iter()
                .filter_map(|ran| {
                    self.palette
                        .groups
                        .iter()
                        .flat_map(|group| group.items.iter())
                        .find(|item| item.action.partial_eq(ran.action.as_ref()))
                        .cloned()
                })
                .collect();
            if !recent.is_empty() {
                visible.insert(
                    0,
                    PaletteGroup {
                        label: crate::i18n::text(RECENT).into(),
                        items: recent,
                    },
                );
            }
        }
        visible
    }
    /// (shown, all) command counts; the Recent copies are not counted twice.
    pub(super) fn palette_counts(&self) -> (usize, usize) {
        let count = |groups: &[PaletteGroup]| {
            groups
                .iter()
                .filter(|group| group.label.as_ref() != RECENT)
                .map(|group| group.items.len())
                .sum::<usize>()
        };
        (count(&self.visible_palette()), count(&self.palette.groups))
    }
    pub fn toggle_palette(
        &mut self,
        _: &TogglePalette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.palette.open {
            self.close_palette(window, cx);
        } else {
            self.open_palette(window, cx);
        }
    }
    pub fn select_tool_action(
        &mut self,
        action: &SelectTool,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_tool(action.0, cx);
    }
    pub fn open_tab_action(
        &mut self,
        action: &OpenTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if action.0 < self.repeater.tabs.len() {
            self.select_tab(action.0, window, cx);
            self.select_tool(REPEATER, cx);
        }
    }
    /// Every command that applies on the current tool, in list order.
    fn palette_groups(&self, cx: &App) -> Vec<PaletteGroup> {
        let tabs = (0..self.repeater.tabs.len())
            .map(|index| {
                let tab = &self.repeater.tabs[index];
                let target = self.effective_target(tab, cx);
                let host = target
                    .as_ref()
                    .filter(|target| target.is_set())
                    .map(|target| target.host.to_string());
                tab_entry(
                    index,
                    tab.name.as_deref(),
                    tab.request.read(cx).text(),
                    host.as_deref(),
                )
            })
            .collect();
        let context = PaletteContext {
            tool: self.tool,
            held: self.held_count() > 0,
            has_closed_tab: !self.repeater.closed.is_empty(),
            active_tab: self.repeater.active,
            tabs,
        };
        groups(&context, &crate::app_menus(self.menu_state(cx)))
    }
    /// Show the palette with `query` typed, without a window to read key
    /// bindings from or to move focus in (the snapshot harness).
    #[cfg(feature = "snapshot")]
    pub(super) fn show_palette(&mut self, query: &str, ran: &[&str], cx: &mut Context<Self>) {
        let groups = self.palette_groups(cx);
        let palette = &mut self.palette;
        palette.recent = ran
            .iter()
            .filter_map(|label| {
                groups
                    .iter()
                    .flat_map(|group| group.items.iter())
                    .find(|item| item.label.as_ref() == *label)
                    .cloned()
            })
            .collect();
        palette.groups = groups;
        palette.selected = 0;
        palette.applied = query.to_string();
        palette.open = true;
        palette.scroll.set_offset(point(px(0.0), px(0.0)));
        palette
            .field
            .update(cx, |field, cx| field.set_text(query, cx));
        cx.notify();
    }
    pub(super) fn open_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_context_menu(cx);
        let mut groups = self.palette_groups(cx);
        for group in &mut groups {
            for item in &mut group.items {
                item.shortcut = shortcut_label(window, item.action.as_ref());
            }
        }
        let palette = &mut self.palette;
        palette.groups = groups;
        palette.selected = 0;
        palette.applied = String::new();
        palette.return_focus = window.focused(cx);
        palette.open = true;
        palette.scroll.set_offset(point(px(0.0), px(0.0)));
        palette.scroll.scroll_to_item(0);
        palette.field.update(cx, |field, cx| field.set_text("", cx));
        let focus = palette.field.read(cx).focus_handle.clone();
        self.restore_focus = None;
        window.focus(&focus, cx);
        cx.notify();
    }
    pub(super) fn close_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.palette.open {
            return;
        }
        self.palette.open = false;
        let focus = self
            .palette
            .return_focus
            .take()
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&focus, cx);
        cx.notify();
    }
    fn run_palette_action(
        &mut self,
        item: PaletteItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let recent = &mut self.palette.recent;
        recent.retain(|ran| !ran.action.partial_eq(item.action.as_ref()));
        recent.insert(0, item.clone());
        recent.truncate(RECENT_LIMIT);
        self.close_palette(window, cx);
        window.dispatch_action(item.action, cx);
    }
    pub fn move_palette(&mut self, action: &MovePalette, _: &mut Window, cx: &mut Context<Self>) {
        let visible = self.visible_palette();
        let len: usize = visible.iter().map(|group| group.items.len()).sum();
        let Some(next) =
            super::list_navigation::next_selection(Some(self.palette.selected), len, action.0)
        else {
            return;
        };
        self.palette.selected = if matches!(action.0, -1 | 1) {
            (self.palette.selected as isize + action.0).rem_euclid(len as isize) as usize
        } else {
            next
        };
        self.palette
            .scroll
            .scroll_to_item(selected_child(&visible, self.palette.selected));
        cx.notify();
    }
    pub fn palette_confirm(
        &mut self,
        _: &ConfirmDialog,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let picked = self
            .visible_palette()
            .into_iter()
            .flat_map(|group| group.items)
            .nth(self.palette.selected);
        if let Some(picked) = picked {
            self.run_palette_action(picked, window, cx);
        }
    }
    pub fn palette_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        self.close_palette(window, cx);
    }
    pub(super) fn render_palette(
        &self,
        theme: &Theme,
        typography: &Typography,
        viewport: Size<gpui_kit::Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let (window_width, window_height) = (f32::from(viewport.width), f32::from(viewport.height));
        let width = PALETTE_WIDTH
            .min(window_width - PALETTE_EDGE)
            .max(PALETTE_MIN_WIDTH);
        let visible = self.visible_palette();
        let query = self.palette.applied.clone();
        let mut list = div()
            .id("palette-list")
            .debug_selector(|| "palette-list".into())
            .role(gpui_kit::Role::Menu)
            .max_h(px(window_height * PALETTE_LIST_FRACTION))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .track_scroll(&self.palette.scroll);
        let mut index = 0;
        for group in &visible {
            list = list.child(
                ui::menu_heading(group.label.clone(), &theme, typography)
                    .pt(ui::space().md)
                    .pb(ui::space().xs),
            );
            for entry in &group.items {
                let at = index;
                index += 1;
                let ran = entry.clone();
                let marks = match_ranges(&entry.label, &query);
                let row = ui::menu_item_with(
                    ("palette-item", at),
                    ui::MenuRow {
                        label: entry.label.clone(),
                        shortcut: entry.shortcut.clone(),
                        enabled: true,
                        highlighted: at == self.palette.selected,
                        mono: false,
                        danger: false,
                    },
                    ui::MenuExtra {
                        marks,
                        note: entry.current.then(|| crate::i18n::text("current").into()),
                        ..Default::default()
                    },
                    &theme,
                    typography,
                )
                .debug_selector(move || format!("palette-item-{at}"))
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.run_palette_action(ran.clone(), window, cx);
                    }),
                );
                list = list.child(match entry.tip.clone() {
                    Some(tip) => row.hint(ui::Tooltip::owned(tip)).into_any_element(),
                    None => row.into_any_element(),
                });
            }
        }
        if visible.is_empty() {
            list = list.child(
                div()
                    .debug_selector(|| "palette-empty".into())
                    .h(px(ui::MENU_ITEM_HEIGHT * 3.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_color(theme.tertiary)
                    .child(crate::i18n::text("No matching commands")),
            );
        }
        let (shown, all) = self.palette_counts();
        let count = if query.trim().is_empty() {
            rust_i18n::t!("ui.label.command_count", all = (all).to_string()).to_string()
        } else {
            rust_i18n::t!(
                "ui.label.command_matches",
                shown = (shown).to_string(),
                all = (all).to_string()
            )
            .to_string()
        };
        let field_empty = self.palette.field.read(cx).text().is_empty();
        let footer = div()
            .debug_selector(|| "palette-footer".into())
            .flex_none()
            .h(px(ui::MENU_ITEM_HEIGHT))
            .px(ui::space().md)
            .mt(ui::space().xs)
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(theme.hairline())
            .text_size(typography.small)
            .text_color(theme.tertiary)
            .child(
                div()
                    .flex()
                    .gap(ui::space().md)
                    .child(crate::i18n::text("↑↓ Move"))
                    .child(crate::i18n::text("↵ Run"))
                    .child(crate::i18n::text("esc Close")),
            )
            .child(div().debug_selector(|| "palette-count".into()).child(count));
        let panel = ui::menu_card(&theme, typography)
            .id("palette")
            .debug_selector(|| "palette".into())
            .w(px(width))
            .key_context("Palette")
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation()
            })
            .on_action(cx.listener(Self::move_palette))
            .on_action(cx.listener(Self::palette_confirm))
            .on_action(cx.listener(Self::palette_dismiss))
            .child(
                div()
                    .flex_none()
                    .h(px(ui::ControlSize::Medium.height()))
                    .px(ui::space().md)
                    .flex()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(ui::icon(Icon::Search, ui::ICON_SMALL, theme.secondary))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .items_center()
                            .child(self.palette.field.clone())
                            .when(field_empty, |slot| {
                                slot.child(
                                    div()
                                        .debug_selector(|| "palette-placeholder".into())
                                        .absolute()
                                        .left_0()
                                        .text_color(theme.tertiary)
                                        .child(crate::i18n::text(PLACEHOLDER)),
                                )
                            }),
                    ),
            )
            .child(ui::menu_separator(&theme))
            .child(list)
            .child(footer);
        gpui_kit::deferred(
            div()
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(theme.shadow(0.08, 0.2))
                .flex()
                .items_start()
                .justify_center()
                .pt(px(window_height * PALETTE_TOP_FRACTION))
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
                )
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(|this, _, window, cx| this.close_palette(window, cx)),
                )
                .child(panel),
        )
        .with_priority(2)
    }
}
