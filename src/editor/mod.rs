//! Recon's text adapter: Kit owns editing, IME, selection, scrolling and history.
mod kit;
use gpui_kit::{
    App, Bounds, ClipboardItem, Context, FocusHandle, Focusable, IntoElement, Pixels, Point,
    SharedString, Size, Window, actions, div, point, prelude::*, px, size,
};
use std::ops::Range;
actions!(editor, [Copy, Cut, Paste, SelectAll, ContinueList]);
#[derive(Clone, PartialEq, Debug, gpui_kit::Action)]
#[action(namespace = editor, no_json)]
pub struct OpenContextMenu {
    pub editor: gpui_kit::Entity<Editor>,
    pub position: Point<Pixels>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EditorMode {
    Code,
    SingleLine,
    /// Several lines of writing: no line numbers and no HTTP coloring.
    Prose,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Highlight {
    Marker,
}
pub struct Editor {
    pub focus_handle: FocusHandle,
    kit: Option<kit::State>,
    kit_attaching: bool,
    kit_watches: Vec<gpui_kit::Subscription>,
    kit_version: u64,
    kit_reset: bool,
    kit_wrap: bool,
    kit_line_numbers: bool,
    kit_annotations: Option<(u64, [gpui_kit::Rgba; 9])>,
    pub number_range: Option<(f64, f64)>,
    text: String,
    /// Keep Kit’s edit menu unless the enclosing surface supplies its own menu.
    pub default_context_menu: bool,
    pub(crate) menu_selection: bool,
    pub editable: bool,
    pub mode: EditorMode,
    pub wrap: bool,
    /// The gutter of line numbers in a code editor; plain text turns it off.
    pub line_numbers: bool,
    pub auto_grow: bool,
    pub placeholder: Option<SharedString>,
    pub context: &'static str,
    pub ui_font: bool,
    /// Instructional placeholders may use the UI font while entered syntax stays monospace.
    pub placeholder_ui_font: bool,
    pub bold: bool,
    selection: Range<usize>,
    selection_reversed: bool,
    pub scroll: Point<Pixels>,
    pub viewport: Size<Pixels>,
    pub line_height: Pixels,
    pub bounds: Option<Bounds<Pixels>>,
    pub matches: Vec<Range<usize>>,
    pub squiggles: Vec<Range<usize>>,
    pub highlights: Vec<(Range<usize>, Highlight)>,
    pub active_match: Option<usize>,
    version: u64,
    pending_reveal: Option<usize>,
    view_positions: std::collections::BTreeMap<&'static str, Point<Pixels>>,
    pending_scroll: Option<Point<Pixels>>,
    pub hold_wrap: bool,
}
impl Editor {
    pub fn new(text: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let text = text.into();
        Self {
            focus_handle: cx.focus_handle(),
            kit: None,
            kit_attaching: false,
            kit_watches: Vec::new(),
            kit_version: 0,
            kit_reset: false,
            kit_wrap: false,
            kit_line_numbers: true,
            line_numbers: true,
            kit_annotations: None,
            number_range: None,
            text,
            default_context_menu: true,
            menu_selection: false,
            editable: true,
            mode: EditorMode::Code,
            wrap: false,
            auto_grow: false,
            placeholder: None,
            context: "Editor",
            ui_font: false,
            placeholder_ui_font: false,
            bold: false,
            selection: 0..0,
            selection_reversed: false,
            scroll: point(px(0.0), px(0.0)),
            viewport: size(px(0.0), px(0.0)),
            line_height: px(18.0),
            bounds: None,
            matches: Vec::new(),
            squiggles: Vec::new(),
            highlights: Vec::new(),
            active_match: None,
            version: 0,
            pending_reveal: None,
            view_positions: Default::default(),
            pending_scroll: None,
            hold_wrap: false,
        }
    }
    pub fn read_only(text: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let mut editor = Self::new(text, cx);
        editor.editable = false;
        editor
    }
    pub fn prose(text: impl Into<String>, cx: &mut Context<Self>) -> Self {
        let mut editor = Self::new(text, cx);
        editor.mode = EditorMode::Prose;
        editor.wrap = true;
        editor
    }
    pub fn single_line(cx: &mut Context<Self>) -> Self {
        let mut editor = Self::new("", cx);
        editor.mode = EditorMode::SingleLine;
        editor.ui_font = true;
        editor.context = "Field";
        editor
    }
    pub fn context(mut self, context: &'static str) -> Self {
        self.context = context;
        self
    }
    pub fn ui_font(mut self, enabled: bool) -> Self {
        self.ui_font = enabled;
        self
    }
    pub fn placeholder(mut self, placeholder: impl Into<SharedString>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }
    pub fn value(mut self, text: impl Into<String>, cx: &mut Context<Self>) -> Self {
        self.set_text(text, cx);
        self
    }
    pub fn context_menu(mut self, enabled: bool) -> Self {
        self.default_context_menu = enabled;
        self
    }
    pub(crate) fn retain_menu_selection(&mut self, retained: bool, cx: &mut Context<Self>) {
        self.menu_selection = retained;
        cx.notify();
    }
    pub fn text(&self) -> &str {
        &self.text
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    pub fn selection(&self) -> Range<usize> {
        self.selection.clone()
    }
    pub fn selected_text(&self) -> &str {
        &self.text[self.selection.clone()]
    }
    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.view_positions.clear();
        self.pending_scroll = None;
        self.kit_reset = true;
        self.text = text.into();
        self.version += 1;
        self.selection = 0..0;
        self.selection_reversed = false;
        self.scroll = point(px(0.0), px(0.0));
        self.matches.clear();
        self.active_match = None;
        cx.notify();
    }
    /// Display transformations retain their own reading positions; replacing the source resets them.
    pub(crate) fn remember_view_position(&mut self, view: &'static str) {
        self.view_positions.insert(view, self.scroll);
    }
    pub(crate) fn set_view_text(
        &mut self,
        previous: Option<&'static str>,
        view: &'static str,
        text: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        if let Some(previous) = previous {
            self.remember_view_position(previous);
        }
        let positions = std::mem::take(&mut self.view_positions);
        self.set_text(text, cx);
        self.pending_scroll = positions.get(view).copied();
        self.view_positions = positions;
    }
    pub fn replace_keeping_caret(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.text = text.into();
        self.version += 1;
        let cursor = self.cursor().min(self.text.len());
        let cursor = self.floor_boundary(cursor);
        self.selection = cursor..cursor;
        self.selection_reversed = false;
        cx.notify();
    }
    pub fn cursor(&self) -> usize {
        if self.selection_reversed {
            self.selection.start
        } else {
            self.selection.end
        }
    }
    fn floor_boundary(&self, mut offset: usize) -> usize {
        offset = offset.min(self.text.len());
        while offset > 0 && !self.text.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }
    pub fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        let offset = self.floor_boundary(offset);
        self.select_range(offset..offset, cx);
    }
    pub fn select_range(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        let start = self.floor_boundary(range.start);
        let end = self.floor_boundary(range.end);
        self.selection = start.min(end)..start.max(end);
        self.selection_reversed = false;
        if self.kit_version == self.version
            && let Some(state) = &self.kit
        {
            state.select_range(self.selection.clone(), cx);
        }
        cx.notify();
    }
    pub fn replace_range(&mut self, range: Range<usize>, text: &str, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let start = self.floor_boundary(range.start);
        let end = self.floor_boundary(range.end).max(start);
        if start == end && text.is_empty() {
            return;
        }
        self.text.replace_range(start..end, text);
        self.version += 1;
        self.selection = start + text.len()..start + text.len();
        self.selection_reversed = false;
        cx.notify();
    }
    pub fn reveal(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.pending_reveal = Some(self.floor_boundary(offset));
        cx.notify();
    }
    pub fn select_all(&mut self, _: &SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_range(0..self.text.len(), cx);
    }
    pub fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if self.selection.is_empty() {
            return;
        }
        let text = self.selected_text().to_string();
        cx.write_to_clipboard(ClipboardItem::new_string(text));
    }
    pub fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        self.copy(&Copy, window, cx);
        if !self.selection.is_empty() {
            self.replace_range(self.selection.clone(), "", cx);
        }
    }
    pub fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            return;
        };
        let text = if self.mode == EditorMode::SingleLine {
            text.replace(['\n', '\r'], " ")
        } else {
            text
        };
        self.replace_range(self.selection.clone(), &text, cx);
    }
    pub fn set_line_numbers(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.line_numbers = shown;
        cx.notify();
    }
    pub fn set_wrap(&mut self, wrap: bool, cx: &mut Context<Self>) {
        self.wrap = wrap;
        cx.notify();
    }
}
impl Focusable for Editor {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
impl gpui_kit::Render for Editor {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.render_kit(window, cx)
    }
}
impl Editor {
    /// Enter in a Markdown field: continue the list the caret is in, or end it on an empty item.
    pub fn continue_list(&mut self, _: &ContinueList, _: &mut Window, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let selection = self.selection.clone();
        let mut text = self.text.clone();
        text.replace_range(selection.clone(), "");
        let (text, cursor) = continue_markdown_list(&text, selection.start).unwrap_or_else(|| {
            let mut plain = text;
            plain.insert(selection.start, '\n');
            (plain, selection.start + 1)
        });
        self.text = text;
        self.version += 1;
        self.selection = cursor..cursor;
        self.selection_reversed = false;
        self.pending_reveal = Some(cursor);
        cx.emit(gpui_kit::component::input::InputEvent::Change);
        cx.notify();
    }
}
/// One Markdown list line, split into its parts.
struct ListLine<'a> {
    indent: &'a str,
    marker: Marker,
    /// The text after the marker (and the checkbox of a task item).
    content: &'a str,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Marker {
    Bullet(char),
    Task(char),
    Ordered(u64, char),
    Quote,
}
fn parse_list_line(line: &str) -> Option<ListLine<'_>> {
    let indent_len = line.len() - line.trim_start_matches([' ', '\t']).len();
    let (indent, rest) = line.split_at(indent_len);
    if let Some(content) = rest
        .strip_prefix("> ")
        .or_else(|| (rest == ">").then_some(""))
    {
        return Some(ListLine {
            indent,
            marker: Marker::Quote,
            content,
        });
    }
    let mut chars = rest.chars();
    let first = chars.next()?;
    if matches!(first, '-' | '*' | '+') {
        let after = rest[1..].strip_prefix(' ')?;
        for checkbox in ["[ ] ", "[x] ", "[X] "] {
            if let Some(content) = after.strip_prefix(checkbox) {
                return Some(ListLine {
                    indent,
                    marker: Marker::Task(first),
                    content,
                });
            }
        }
        return Some(ListLine {
            indent,
            marker: Marker::Bullet(first),
            content: after,
        });
    }
    let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    // CommonMark caps ordered markers at nine digits.
    if digits == 0 || digits > 9 {
        return None;
    }
    let number = rest[..digits].parse().ok()?;
    let delimiter = rest[digits..]
        .chars()
        .next()
        .filter(|c| matches!(c, '.' | ')'))?;
    let content = rest[digits + 1..].strip_prefix(' ')?;
    Some(ListLine {
        indent,
        marker: Marker::Ordered(number, delimiter),
        content,
    })
}
fn marker_text(marker: Marker) -> String {
    match marker {
        Marker::Bullet(bullet) => format!("{bullet} "),
        Marker::Task(bullet) => format!("{bullet} [ ] "),
        Marker::Ordered(number, delimiter) => format!("{number}{delimiter} "),
        Marker::Quote => "> ".into(),
    }
}
/// What Enter does at `cursor` inside a list, quote or task item, the way GitHub, VS Code and
/// Obsidian behave: the next line gets the same indent and the next marker (numbers count up,
/// a new task starts unchecked); Enter on an item with no text ends the list instead; ordered
/// items after the new one are renumbered so the source stays readable. `None` outside a list.
pub fn continue_markdown_list(text: &str, cursor: usize) -> Option<(String, usize)> {
    let start = text[..cursor].rfind('\n').map_or(0, |at| at + 1);
    let end = text[cursor..]
        .find('\n')
        .map_or(text.len(), |at| cursor + at);
    let line = &text[start..end];
    let item = parse_list_line(line)?;
    let prefix_len = line.len() - item.content.len();
    if cursor < start + prefix_len {
        return None;
    }
    if item.content.trim().is_empty() {
        // An empty item ends the list: drop its marker and stay on that (now blank) line.
        let mut ended = String::with_capacity(text.len());
        ended.push_str(&text[..start]);
        ended.push_str(&text[end..]);
        return Some((ended, start));
    }
    let next = match item.marker {
        Marker::Ordered(number, delimiter) => Marker::Ordered(number + 1, delimiter),
        other => other,
    };
    let insert = format!("\n{}{}", item.indent, marker_text(next));
    let mut continued = String::with_capacity(text.len() + insert.len());
    continued.push_str(&text[..cursor]);
    continued.push_str(&insert);
    let caret = continued.len();
    continued.push_str(&text[cursor..]);
    if let Marker::Ordered(number, delimiter) = next {
        continued = renumber_after(&continued, caret, item.indent, number, delimiter);
    }
    Some((continued, caret))
}
/// Renumber the ordered items that follow the line holding `caret`, at the same indent, so
/// inserting "3." before an old "3." turns the rest into 4., 5., …; stops where the list does.
fn renumber_after(text: &str, caret: usize, indent: &str, number: u64, delimiter: char) -> String {
    let Some(next_line) = text[caret..].find('\n').map(|at| caret + at + 1) else {
        return text.to_string();
    };
    let mut out = String::with_capacity(text.len() + 4);
    out.push_str(&text[..next_line]);
    let mut expected = number + 1;
    let mut listing = true;
    for line in text[next_line..].split_inclusive('\n') {
        if listing {
            let body = line.trim_end_matches('\n');
            match parse_list_line(body) {
                Some(item)
                    if item.indent == indent
                        && matches!(item.marker, Marker::Ordered(_, d) if d == delimiter) =>
                {
                    out.push_str(indent);
                    out.push_str(&marker_text(Marker::Ordered(expected, delimiter)));
                    out.push_str(item.content);
                    out.push_str(&line[body.len()..]);
                    expected += 1;
                    continue;
                }
                // Deeper items and their wrapped text belong to the current item.
                Some(item) if item.indent.len() > indent.len() => {}
                _ if !body.trim().is_empty()
                    && body.len() - body.trim_start().len() > indent.len() => {}
                _ => listing = false,
            }
        }
        out.push_str(line);
    }
    out
}
