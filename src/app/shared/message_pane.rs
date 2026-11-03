//! Read-only Kit editor adapter with HTTP annotations and theme-resolved range marks.
//!
//! Text is stored byte for byte: `text()` returns exactly what `set_text` was given.
//! Big messages (over [`LARGE_TEXT`]) are built on the frame after the first one, and their
//! colouring is computed off the UI thread, so showing one never blocks the first paint.
use crate::format::{LineKind, Token, classify_lines, highlight_line};
use crate::theme::Theme;
use gpui_kit::component::input::{
    Editor, EditorState, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle, RopeExt,
    TextDecoration, TextDecorationCollection,
};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, HighlightStyle, Hsla, Rgba, Window, canvas, div, point, px,
};
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

/// Messages above this size are built after the first frame instead of inside `set_text`.
pub(super) const LARGE_TEXT: usize = 1024 * 1024;
/// Upper bound on coloured spans, so a pathological body cannot swamp the editor.
const MAX_SPANS: usize = 200_000;
/// Frames to wait for the first layout before giving up on a pending `reveal`.
const REVEAL_ATTEMPTS: u8 = 8;

/// What a background range means. The colour is resolved from the `Theme` when it is applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Mark {
    Added,
    Removed,
}

type Spans = Vec<(Range<usize>, Token)>;

#[derive(Default)]
struct Shared {
    /// Bumped by every `set_text`; late work for an older text is dropped.
    generation: u64,
    /// The exact text while a large build is still waiting for its frame.
    pending: Option<String>,
    spans: Spans,
    marks: Vec<(Range<usize>, Mark)>,
    reveal: Option<(usize, u8)>,
    theme_key: Option<[Rgba; 6]>,
    /// A `drive` callback is already scheduled.
    scheduled: bool,
}

struct Inner {
    state: Entity<EditorState>,
    colouring: TextDecorationCollection,
    backgrounds: RangeDecorationCollection,
    shared: RefCell<Shared>,
}

#[derive(Clone)]
pub(super) struct MessagePane {
    inner: Rc<Inner>,
}

impl MessagePane {
    pub(super) fn new(window: &mut Window, cx: &mut App) -> Self {
        let state = cx.new(|cx| {
            EditorState::new(window, cx)
                .context_menu(false)
                .soft_wrap(false)
                .line_number(true)
                .folding(false)
                .indent_guides(false)
                .searchable(false)
        });
        let (colouring, backgrounds) = state.update(cx, |state, cx| {
            (
                state.create_decorations_collection(Vec::new(), cx),
                state.create_range_decorations_collection(Vec::new(), cx),
            )
        });
        Self {
            inner: Rc::new(Inner {
                state,
                colouring,
                backgrounds,
                shared: RefCell::new(Shared::default()),
            }),
        }
    }

    /// Replace the content. Colouring and marks of the old text are dropped first.
    pub(super) fn set_text(&self, text: &str, window: &mut Window, cx: &mut App) {
        let inner = &self.inner;
        let generation = {
            let mut shared = inner.shared.borrow_mut();
            shared.generation += 1;
            shared.spans.clear();
            shared.marks.clear();
            shared.pending = None;
            shared.reveal = None;
            shared.generation
        };
        inner.colouring.clear(cx);
        inner.backgrounds.clear(cx);
        if text.len() > LARGE_TEXT {
            inner.shared.borrow_mut().pending = Some(text.to_string());
            inner.set_value("", window, cx);
            window.refresh();
        } else {
            inner.set_value(text, window, cx);
            let spans = compute_spans(text);
            inner.finish_build(generation, spans, cx);
        }
    }

    /// Replace every background mark. Overlapping marks paint in the order given.
    pub(super) fn set_marks(&self, marks: Vec<(Range<usize>, Mark)>, cx: &mut App) {
        self.inner.shared.borrow_mut().marks = marks;
        self.inner.apply_colouring(cx);
        self.inner.apply_marks(cx);
    }

    /// Update syntax after a user edit without replacing the editor value or selection.
    pub(super) fn refresh_syntax(&self, text: &str, cx: &mut App) {
        let mut shared = self.inner.shared.borrow_mut();
        shared.generation += 1;
        shared.spans = if text.len() <= LARGE_TEXT {
            compute_spans(text)
        } else {
            Vec::new()
        };
        drop(shared);
        self.inner.apply_colouring(cx);
    }

    /// Scroll so the line holding `offset` is at the top. The selection is not touched.
    /// Before the first layout the request is kept and applied once the pane has a line height.
    pub(super) fn reveal(&self, offset: usize, cx: &mut App) {
        self.inner.shared.borrow_mut().reveal = Some((offset, REVEAL_ATTEMPTS));
        self.inner.apply_reveal(cx);
    }

    /// The pane as an element. Re-resolves theme colours when the theme changed.
    pub(super) fn element(&self, cx: &mut App) -> AnyElement {
        self.editable_element(false, cx)
    }
    pub(super) fn editable_element(&self, editable: bool, cx: &mut App) -> AnyElement {
        let key = theme_key(cx.global::<Theme>());
        let changed = self.inner.shared.borrow().theme_key != Some(key);
        if changed {
            self.inner.apply_colouring(cx);
            self.inner.apply_marks(cx);
        }
        let inner = self.inner.clone();
        div()
            .size_full()
            .relative()
            .child(
                Editor::new(&self.inner.state)
                    .readonly(!editable)
                    .appearance(false)
                    .bordered(false)
                    .size_full(),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| Inner::drive(&inner, window, cx),
                )
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }

    pub(in crate::app) fn state(&self) -> &Entity<EditorState> {
        &self.inner.state
    }

    pub(super) fn is_building(&self) -> bool {
        self.inner.shared.borrow().pending.is_some()
    }
}

impl Inner {
    fn set_value(&self, text: &str, window: &mut Window, cx: &mut App) {
        let value = gpui_kit::SharedString::from(text.to_string());
        self.state
            .update(cx, |state, cx| state.set_value(value, window, cx));
    }

    /// Store the colouring for `generation` and put it on screen, unless the text moved on.
    fn finish_build(&self, generation: u64, spans: Spans, cx: &mut App) {
        {
            let mut shared = self.shared.borrow_mut();
            if shared.generation != generation {
                return;
            }
            shared.spans = spans;
        }
        self.apply_colouring(cx);
        self.apply_marks(cx);
    }

    fn apply_colouring(&self, cx: &mut App) {
        let theme = *cx.global::<Theme>();
        let decorations = {
            let mut shared = self.shared.borrow_mut();
            shared.theme_key = Some(theme_key(&theme));
            let marks = merged_mark_ranges(shared.marks.iter().map(|(range, _)| range.clone()));
            let mut decorations = Vec::with_capacity(shared.spans.len());
            for (range, token) in &shared.spans {
                append_marked_token_decorations(
                    range.clone(),
                    *token,
                    &marks,
                    &theme,
                    &mut decorations,
                );
            }
            decorations
        };
        self.colouring.set(decorations, cx);
    }

    fn apply_marks(&self, cx: &mut App) {
        let theme = *cx.global::<Theme>();
        let decorations = {
            let mut shared = self.shared.borrow_mut();
            shared.theme_key = Some(theme_key(&theme));
            shared
                .marks
                .iter()
                .map(|(range, mark)| {
                    RangeDecoration::new(range.clone())
                        .with_style(RangeDecorationStyle::Fill)
                        .with_color(mark_colour(*mark, &theme))
                })
                .collect::<Vec<_>>()
        };
        self.backgrounds.set(decorations, cx);
    }

    /// Returns whether the request is settled (applied, or nothing to do).
    fn apply_reveal(&self, cx: &mut App) -> bool {
        let Some((offset, _)) = self.shared.borrow().reveal else {
            return true;
        };
        let Some(line_height) = self.state.read(cx).line_height() else {
            return false;
        };
        if self.shared.borrow().pending.is_some() {
            return false;
        }
        let row = self
            .state
            .read(cx)
            .text()
            .offset_to_point(offset.min(self.state.read(cx).text().len()))
            .row;
        let y = -(row as f32 * f32::from(line_height));
        self.state.update(cx, |state, cx| {
            state.set_scroll_offset(point(px(0.0), px(y)), cx)
        });
        self.shared.borrow_mut().reveal = None;
        true
    }

    /// Runs on every paint of the pane, after the editor itself. It never edits during the paint:
    /// anything outstanding (a deferred build, a reveal waiting for layout) runs right after the frame.
    fn drive(this: &Rc<Self>, window: &mut Window, cx: &mut App) {
        {
            let shared = this.shared.borrow();
            if shared.scheduled || (shared.pending.is_none() && shared.reveal.is_none()) {
                return;
            }
        }
        this.shared.borrow_mut().scheduled = true;
        let this = this.clone();
        window.defer(cx, move |window, cx| {
            this.shared.borrow_mut().scheduled = false;
            this.step(window, cx);
        });
        window.refresh();
    }

    fn step(self: &Rc<Self>, window: &mut Window, cx: &mut App) {
        let pending = {
            let mut shared = self.shared.borrow_mut();
            shared.pending.take().map(|text| (text, shared.generation))
        };
        if let Some((text, generation)) = pending {
            self.set_value(&text, window, cx);
            let inner = self.clone();
            let task = cx.background_spawn(async move { compute_spans(&text) });
            cx.spawn(async move |cx| {
                let spans = task.await;
                cx.update(|cx| inner.finish_build(generation, spans, cx));
            })
            .detach();
        }
        if !self.apply_reveal(cx) {
            let give_up = {
                let mut shared = self.shared.borrow_mut();
                match &mut shared.reveal {
                    Some((_, attempts)) if *attempts > 0 => {
                        *attempts -= 1;
                        false
                    }
                    _ => true,
                }
            };
            if give_up {
                self.shared.borrow_mut().reveal = None;
            }
        }
        window.refresh();
    }
}

fn theme_key(theme: &Theme) -> [Rgba; 6] {
    [
        theme.diff_added(),
        theme.diff_removed(),
        theme.marker_fill(),
        theme.label,
        theme.syntax_key,
        theme.syntax_string,
    ]
}

fn mark_colour(mark: Mark, theme: &Theme) -> Hsla {
    let colour = match mark {
        Mark::Added => theme.diff_added(),
        Mark::Removed => theme.diff_removed(),
    };
    colour.into()
}

/// Tokens that look like plain text are not decorated at all.
pub(crate) fn token_style(token: Token, theme: &Theme) -> HighlightStyle {
    let (colour, weight) = match token {
        Token::Method => (theme.syntax_keyword, Some(FontWeight::SEMIBOLD)),
        Token::Version | Token::Punctuation => (theme.tertiary, None),
        Token::HeaderName | Token::JsonKey => (theme.syntax_key, None),
        Token::JsonString => (theme.syntax_string, None),
        Token::JsonNumber => (theme.syntax_number, None),
        Token::JsonLiteral => (theme.syntax_literal, None),
        _ => (theme.label, None),
    };
    HighlightStyle {
        color: Some(colour.into()),
        font_weight: weight,
        ..Default::default()
    }
}

/// Sorted, disjoint ranges let a large message resolve marks without a scan per token.
pub(crate) fn merged_mark_ranges(
    ranges: impl IntoIterator<Item = Range<usize>>,
) -> Vec<Range<usize>> {
    let mut ranges: Vec<_> = ranges
        .into_iter()
        .filter(|range| !range.is_empty())
        .collect();
    ranges.sort_unstable_by_key(|range| (range.start, range.end));
    let mut merged: Vec<Range<usize>> = Vec::with_capacity(ranges.len());
    for range in ranges {
        if let Some(last) = merged.last_mut().filter(|last| last.end >= range.start) {
            last.end = last.end.max(range.end);
        } else {
            merged.push(range);
        }
    }
    merged
}

/// Split syntax spans at mark boundaries instead of relying on overlapping decoration priority.
pub(crate) fn append_marked_token_decorations(
    range: Range<usize>,
    token: Token,
    marks: &[Range<usize>],
    theme: &Theme,
    decorations: &mut Vec<TextDecoration>,
) {
    let mut cursor = range.start;
    let first = marks.partition_point(|mark| mark.end <= range.start);
    for mark in &marks[first..] {
        if mark.start >= range.end {
            break;
        }
        let start = mark.start.max(cursor);
        let end = mark.end.min(range.end);
        if cursor < start {
            decorations.push(TextDecoration::new(
                cursor..start,
                token_style(token, theme),
            ));
        }
        let mut style = token_style(token, theme);
        style.color = Some(theme.marked_foreground().into());
        decorations.push(TextDecoration::new(start..end, style));
        cursor = end;
    }
    if cursor < range.end {
        decorations.push(TextDecoration::new(
            cursor..range.end,
            token_style(token, theme),
        ));
    }
}

fn is_plain(token: Token) -> bool {
    matches!(
        token,
        Token::Target
            | Token::HeaderValue
            | Token::StatusOk
            | Token::StatusRedirect
            | Token::StatusClientError
            | Token::StatusServerError
    )
}

/// Coloured spans for a whole message, in byte offsets of `text`. Pure, so it can run anywhere.
/// Lines are cut at `\n` only; a `\r` stays inside its line, as the bytes require.
fn compute_spans(text: &str) -> Spans {
    let kinds = classify_lines(text);
    let mut out = Vec::new();
    let mut start = 0usize;
    for (line, kind) in text.split('\n').zip(kinds) {
        if kind != LineKind::Blank {
            for (range, token) in highlight_line(line, kind) {
                if is_plain(token) || range.is_empty() || range.end > line.len() {
                    continue;
                }
                out.push((start + range.start..start + range.end, token));
            }
        }
        if out.len() >= MAX_SPANS {
            out.truncate(MAX_SPANS);
            break;
        }
        start += line.len() + 1;
    }
    out
}
