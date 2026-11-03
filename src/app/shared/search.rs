use super::*;
use gpui_kit::Focusable as _;

#[derive(Clone, PartialEq, Eq, Debug)]
pub(super) struct FindKey {
    query: String,
    version: u64,
    pane: Pane,
    case_sensitive: bool,
    whole_word: bool,
}

pub(super) struct FindState {
    pub(super) query: Entity<Editor>,
    pub(super) open: bool,
    pub(super) pane: Pane,
    pub(super) case_sensitive: bool,
    pub(super) whole_word: bool,
    pub(super) count: usize,
    pub(super) key: Option<FindKey>,
}

impl FindState {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let query = cx.new(|cx| Editor::single_line(cx).placeholder("Find in pane"));
        Self {
            query,
            open: false,
            pane: Pane::Response,
            case_sensitive: false,
            whole_word: false,
            count: 0,
            key: None,
        }
    }

    pub(super) fn open(&mut self, window: &mut Window, cx: &mut App) {
        self.open = true;
        self.query.update(cx, |editor, cx| {
            editor.select_all(&editor::SelectAll, window, cx)
        });
        self.query.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn close(
        &mut self,
        target: &Entity<Editor>,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        if !self.open {
            return false;
        }
        self.open = false;
        self.key = None;
        self.count = 0;
        replace_matches(target, Vec::new(), false, cx);
        target.focus_handle(cx).focus(window, cx);
        true
    }

    pub(super) fn retarget(&mut self, pane: Pane, previous: &Entity<Editor>, cx: &mut App) -> bool {
        if self.pane == pane {
            return false;
        }
        replace_matches(previous, Vec::new(), false, cx);
        self.pane = pane;
        self.key = None;
        true
    }

    pub(super) fn toggle_option(&mut self, whole_word: bool) {
        let option = if whole_word {
            &mut self.whole_word
        } else {
            &mut self.case_sensitive
        };
        *option = !*option;
    }

    /// Updates editor highlights; the owner notifies when its displayed count changes.
    pub(super) fn refresh(&mut self, target: &Entity<Editor>, cx: &mut App) -> bool {
        let key = self.open.then(|| FindKey {
            query: self.query.read(cx).text().to_string(),
            version: target.read(cx).version(),
            pane: self.pane,
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
        });
        if self.key == key {
            return false;
        }
        let query_changed =
            self.key.as_ref().map(|key| &key.query) != key.as_ref().map(|key| &key.query);
        let matches = match &key {
            Some(key) => find_all(
                target.read(cx).text(),
                &key.query,
                key.case_sensitive,
                key.whole_word,
            ),
            None => Vec::new(),
        };
        if target.read(cx).matches != matches {
            replace_matches(target, matches, query_changed, cx);
        }
        let count = target.read(cx).matches.len();
        self.key = key;
        let changed = self.count != count;
        self.count = count;
        changed
    }

    pub(super) fn step(&self, target: &Entity<Editor>, delta: isize, cx: &mut App) {
        if !self.open {
            return;
        }
        step_matches(target, delta, cx);
    }
}

pub(crate) fn find_all(
    haystack: &str,
    needle: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> Vec<Range<usize>> {
    // Unicode case folding can match characters with different UTF-8 lengths.
    if needle.is_empty() || (case_sensitive && needle.len() > haystack.len()) {
        return Vec::new();
    }
    let pattern = regex::escape(needle);
    let Ok(regex) = regex::RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .build()
    else {
        return Vec::new();
    };
    regex
        .find_iter(haystack)
        .map(|found| found.range())
        .filter(|found| !whole_word || is_whole_word(haystack, found.start, found.end))
        .collect()
}
pub(crate) fn is_whole_word(text: &str, start: usize, end: usize) -> bool {
    let word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let before = text[..start].chars().next_back().is_none_or(|ch| !word(ch));
    let after = text[end..].chars().next().is_none_or(|ch| !word(ch));
    before && after
}

pub(super) fn replace_matches(
    target: &Entity<Editor>,
    matches: Vec<Range<usize>>,
    reveal_first: bool,
    cx: &mut App,
) {
    target.update(cx, |editor, cx| {
        editor.active_match = (!matches.is_empty()).then_some(0);
        if reveal_first && let Some(first) = matches.first() {
            editor.reveal(first.start, cx);
        }
        editor.matches = matches;
        cx.notify();
    });
}

pub(super) fn step_matches(target: &Entity<Editor>, delta: isize, cx: &mut App) {
    target.update(cx, |editor, cx| {
        let count = editor.matches.len();
        if count == 0 {
            return;
        }
        let current = editor.active_match.unwrap_or(0) as i128;
        let next = (current + delta as i128).rem_euclid(count as i128) as usize;
        editor.active_match = Some(next);
        editor.reveal(editor.matches[next].start, cx);
        cx.notify();
    });
}
