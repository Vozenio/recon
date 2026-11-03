//! The Keyboard Shortcuts overlay: every binding grouped by menu, read from the live keymap.
//!
//! Menu commands come from the same `Menu` data the menu bar and the command palette use, and
//! their keys are looked up in the keymap, so the list cannot drift from the real bindings.
//! Bindings that are not menu commands (Editor movement, tab numbers, Esc) are added from the
//! keymap itself, grouped by the context they are bound in.
use super::palette::keys_label;
use super::*;
use crate::theme::{Theme, Typography};
use crate::ui;
use gpui_kit::{Action, IntoElement, KeyBinding, Menu, MenuItem, ScrollHandle, div, px};

const PANEL_WIDTH: f32 = 520.0;
const PANEL_TOP: f32 = 96.0;
const LIST_HEIGHT: f32 = 380.0;
/// Where the documentation link points. Placeholder until the repository address is settled.
pub(super) const DOCUMENTATION_URL: &str = "https://github.com/Vozenio/recon#readme";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct ShortcutEntry {
    pub(super) name: SharedString,
    pub(super) keys: SharedString,
}
#[derive(Clone, Debug, PartialEq)]
pub(super) struct ShortcutGroup {
    pub(super) label: SharedString,
    pub(super) entries: Vec<ShortcutEntry>,
}
pub(super) struct Shortcuts {
    pub(super) open: bool,
    pub(super) field: Entity<Editor>,
    pub(super) groups: Vec<ShortcutGroup>,
    applied: String,
    return_focus: Option<FocusHandle>,
    scroll: ScrollHandle,
    _watch: Subscription,
}
impl Shortcuts {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("ShortcutsField")
                .placeholder("Filter shortcuts")
                // The same face as the command palette's search.
                .ui_font(true)
        });
        let watch = cx.observe(&field, |this, field, cx| {
            let text = field.read(cx).text().to_string();
            if text != this.shortcuts.applied {
                this.shortcuts.applied = text;
                this.shortcuts.scroll.scroll_to_item(0);
                cx.notify();
            }
        });
        Self {
            open: false,
            field,
            groups: Vec::new(),
            applied: String::new(),
            return_focus: None,
            scroll: ScrollHandle::new(),
            _watch: watch,
        }
    }
}
fn humanize(name: &str) -> String {
    let name = name.rsplit("::").next().unwrap_or(name);
    let mut text = String::new();
    for (at, ch) in name.chars().enumerate() {
        if at > 0 && ch.is_uppercase() {
            text.push(' ');
        }
        text.push(ch);
    }
    text
}
fn push(groups: &mut Vec<ShortcutGroup>, label: &str, name: String, keys: SharedString) {
    if name.is_empty() || keys.is_empty() {
        return;
    }
    let at = match groups.iter().position(|group| group.label == label) {
        Some(at) => at,
        None => {
            groups.push(ShortcutGroup {
                label: label.to_string().into(),
                entries: Vec::new(),
            });
            groups.len() - 1
        }
    };
    let entry = ShortcutEntry {
        name: name.into(),
        keys,
    };
    if !groups[at].entries.contains(&entry) {
        groups[at].entries.push(entry);
    }
}
/// The shortcut list: menu commands first (in menu order, one entry per command), then the
/// bindings no menu mentions. Later bindings win over earlier ones, as they do when typing.
pub(super) fn groups(menus: &[Menu], bindings: &[KeyBinding]) -> Vec<ShortcutGroup> {
    let mut groups = Vec::new();
    let mut listed: Vec<Box<dyn Action>> = Vec::new();
    for menu in menus {
        for entry in &menu.items {
            let MenuItem::Action { name, action, .. } = entry else {
                continue;
            };
            if listed.iter().any(|seen| seen.partial_eq(action.as_ref())) {
                continue;
            }
            listed.push(action.boxed_clone());
            let keys = bindings
                .iter()
                .rev()
                .find(|binding| binding.action().partial_eq(action.as_ref()))
                .map(keys_label);
            if let Some(keys) = keys {
                push(&mut groups, &menu.name, name.to_string(), keys);
            }
        }
    }
    for binding in bindings {
        let action = binding.action();
        if listed.iter().any(|seen| seen.partial_eq(action)) {
            continue;
        }
        let name = action.name();
        let keys = keys_label(binding);
        let editor_context = binding
            .predicate()
            .is_some_and(|predicate| matches!(predicate.to_string().as_str(), "Editor" | "Input"));
        if let Some(tab) = action.as_any().downcast_ref::<SelectTab>() {
            push(
                &mut groups,
                "Navigation",
                rust_i18n::t!("ui.label.history_tab_open", p0 = (tab.0 + 1).to_string())
                    .to_string(),
                keys,
            );
        } else if editor_context && (name.starts_with("editor::") || name.starts_with("input::")) {
            push(&mut groups, "Editor", humanize(name), keys);
        } else if binding.predicate().is_none() && name.starts_with("repeater::") {
            push(&mut groups, "General", humanize(name), keys);
        }
    }
    groups
}
/// Keep the entries whose name or keys contain every word of `query`.
pub(super) fn filter(groups: &[ShortcutGroup], query: &str) -> Vec<ShortcutGroup> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    groups
        .iter()
        .filter_map(|group| {
            let entries: Vec<ShortcutEntry> = group
                .entries
                .iter()
                .filter(|entry| {
                    let haystack = format!("{} {}", entry.name, group.label).to_lowercase();
                    terms.iter().all(|term| haystack.contains(term))
                })
                .cloned()
                .collect();
            (!entries.is_empty()).then(|| ShortcutGroup {
                label: group.label.clone(),
                entries,
            })
        })
        .collect()
}
impl Workspace {
    pub(super) fn visible_shortcuts(&self) -> Vec<ShortcutGroup> {
        filter(&self.shortcuts.groups, &self.shortcuts.applied)
    }
    pub(super) fn fill_shortcuts(&mut self, cx: &mut Context<Self>) {
        let menus = crate::app_menus(self.menu_state(cx));
        let bindings: Vec<KeyBinding> = cx.key_bindings().borrow().bindings().cloned().collect();
        let shortcuts = &mut self.shortcuts;
        shortcuts.groups = groups(&menus, &bindings);
        shortcuts.applied = String::new();
        shortcuts.open = true;
        shortcuts.scroll.scroll_to_item(0);
        shortcuts
            .field
            .update(cx, |field, cx| field.set_text("", cx));
    }
    pub fn show_shortcuts(
        &mut self,
        _: &ShowShortcuts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shortcuts.open {
            self.close_shortcuts(window, cx);
            return;
        }
        self.close_context_menu(cx);
        if self.palette.open {
            self.close_palette(window, cx);
        }
        self.shortcuts.return_focus = window.focused(cx);
        self.fill_shortcuts(cx);
        let focus = self.shortcuts.field.read(cx).focus_handle.clone();
        self.restore_focus = None;
        window.focus(&focus, cx);
        cx.notify();
    }
    pub(super) fn close_shortcuts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.shortcuts.open {
            return;
        }
        self.shortcuts.open = false;
        let focus = self
            .shortcuts
            .return_focus
            .take()
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&focus, cx);
        cx.notify();
    }
    pub fn shortcuts_dismiss(&mut self, _: &Dismiss, window: &mut Window, cx: &mut Context<Self>) {
        self.close_shortcuts(window, cx);
    }
    pub fn shortcuts_close_tab(
        &mut self,
        _: &CloseTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_shortcuts(window, cx);
    }
    pub fn open_documentation(
        &mut self,
        _: &OpenDocumentation,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.open_url(DOCUMENTATION_URL);
    }
    pub(super) fn render_shortcuts(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = *theme;
        let visible = self.visible_shortcuts();
        let mut list = div()
            .id("shortcuts-list")
            .debug_selector(|| "shortcuts-list".into())
            .max_h(px(LIST_HEIGHT))
            .flex()
            .flex_col()
            // Room under the last row so it never sits on the card's edge.
            .pb(ui::space().xs)
            .overflow_y_scroll()
            .track_scroll(&self.shortcuts.scroll);
        for group in &visible {
            list = list.child(ui::menu_heading(group.label.clone(), &theme, typography));
            for entry in &group.entries {
                list = list.child(
                    div()
                        .h(px(ui::MENU_ITEM_HEIGHT))
                        .px(ui::space().md)
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(ui::space().md)
                        .text_color(theme.label)
                        .child(entry.name.clone())
                        .child(
                            div()
                                .flex_none()
                                .text_color(theme.secondary)
                                .child(entry.keys.clone()),
                        ),
                );
            }
        }
        if visible.is_empty() {
            list = list.child(
                div()
                    .h(px(ui::MENU_ITEM_HEIGHT))
                    .px(ui::space().md)
                    .flex()
                    .items_center()
                    .text_color(theme.tertiary)
                    .child(crate::i18n::text("No matching shortcuts")),
            );
        }
        let panel = ui::menu_card(&theme, typography)
            .id("shortcuts")
            .debug_selector(|| "shortcuts".into())
            .w(px(PANEL_WIDTH))
            .key_context("Shortcuts")
            .on_mouse_down(gpui_kit::MouseButton::Left, |_, _, cx| {
                cx.stop_propagation()
            })
            .on_action(cx.listener(Self::shortcuts_dismiss))
            .on_action(cx.listener(Self::shortcuts_close_tab))
            .child(
                div()
                    .flex_none()
                    .px(ui::space().xs)
                    .pb(ui::space().xs)
                    .child(
                        ui::field(true, &theme)
                            .w_full()
                            .gap(ui::space().xs)
                            .child(ui::icon(Icon::Search, ui::ICON_SMALL, theme.secondary))
                            .child(self.shortcuts.field.clone()),
                    ),
            )
            .child(ui::menu_separator(&theme))
            .child(list);
        gpui_kit::deferred(
            div()
                .occlude()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .flex()
                .items_start()
                .justify_center()
                .pt(px(PANEL_TOP))
                .on_mouse_down(
                    gpui_kit::MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.close_shortcuts(window, cx)),
                )
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(|this, _, window, cx| this.close_shortcuts(window, cx)),
                )
                .child(panel),
        )
        .with_priority(2)
    }
}
