use std::borrow::Cow;
use std::ops::Range;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Granularity {
    Words,
    Bytes,
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Diff {
    pub removed: Vec<Range<usize>>,
    pub added: Vec<Range<usize>>,
}
pub fn diff(left: &str, right: &str, grain: Granularity) -> Diff {
    diff_into(left, right, grain, None)
}

fn diff_into(
    left: &str,
    right: &str,
    grain: Granularity,
    mut stops: Option<&mut Vec<Difference>>,
) -> Diff {
    let left_lines = line_ranges(left);
    let right_lines = line_ranges(right);
    let left_text: Vec<&str> = left_lines.iter().map(|r| &left[r.clone()]).collect();
    let right_text: Vec<&str> = right_lines.iter().map(|r| &right[r.clone()]).collect();
    let mut removed = Vec::new();
    let mut added = Vec::new();
    // Similar already coalesces adjacent insertions/deletions into Replace operations.
    for op in changes(&left_text, &right_text) {
        let (old, new) = (op.old_range(), op.new_range());
        let removed_start = removed.len();
        let added_start = added.len();
        let paired = old.len().min(new.len());
        for offset in 0..paired {
            refine(
                left,
                &left_lines[old.start + offset],
                right,
                &right_lines[new.start + offset],
                grain,
                &mut removed,
                &mut added,
            );
        }
        removed.extend_from_slice(&left_lines[old.start + paired..old.end]);
        added.extend_from_slice(&right_lines[new.start + paired..new.end]);
        if let Some(stops) = &mut stops {
            let left = removed[removed_start..]
                .iter()
                .find(|r| !r.is_empty())
                .map(|r| r.start);
            let right = added[added_start..]
                .iter()
                .find(|r| !r.is_empty())
                .map(|r| r.start);
            if left.is_some() || right.is_some() {
                stops.push(Difference {
                    left,
                    right,
                    left_line: None,
                    right_line: None,
                });
            }
        }
    }
    Diff {
        removed: merge(removed),
        added: merge(added),
    }
}
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (index, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            ranges.push(start..index + 1);
            start = index + 1;
        }
    }
    ranges.push(start..text.len());
    ranges
}
fn changes<T: Eq + std::hash::Hash + Ord>(
    a: &[T],
    b: &[T],
) -> impl Iterator<Item = similar::DiffOp> {
    // The diff runs on every keystroke on the UI thread; past the deadline `similar` returns a
    // coarser but valid result instead of continuing quadratically.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(150);
    similar::capture_diff_slices_deadline(similar::Algorithm::Myers, a, b, Some(deadline))
        .into_iter()
        .filter(|op| op.tag() != similar::DiffTag::Equal)
}
fn refine(
    left: &str,
    left_line: &Range<usize>,
    right: &str,
    right_line: &Range<usize>,
    grain: Granularity,
    removed: &mut Vec<Range<usize>>,
    added: &mut Vec<Range<usize>>,
) {
    let left_slice = &left[left_line.clone()];
    let right_slice = &right[right_line.clone()];
    let left_tokens = tokens(left_slice, grain);
    let right_tokens = tokens(right_slice, grain);
    let left_words: Vec<&str> = left_tokens.iter().map(|r| &left_slice[r.clone()]).collect();
    let right_words: Vec<&str> = right_tokens
        .iter()
        .map(|r| &right_slice[r.clone()])
        .collect();
    for op in changes(&left_words, &right_words) {
        for (indices, tokens, start, spans) in [
            (op.old_range(), &left_tokens, left_line.start, &mut *removed),
            (op.new_range(), &right_tokens, right_line.start, &mut *added),
        ] {
            spans.extend(indices.map(|index| {
                let span = &tokens[index];
                start + span.start..start + span.end
            }));
        }
    }
}
fn tokens(line: &str, grain: Granularity) -> Vec<Range<usize>> {
    match grain {
        Granularity::Bytes => line
            .char_indices()
            .map(|(index, ch)| index..index + ch.len_utf8())
            .collect(),
        Granularity::Words => {
            let mut out = Vec::new();
            let mut chars = line.char_indices().peekable();
            while let Some((start, ch)) = chars.next() {
                let word = is_word(ch);
                let mut end = start + ch.len_utf8();
                while let Some(&(index, next)) = chars.peek() {
                    if is_word(next) == word {
                        end = index + next.len_utf8();
                        chars.next();
                    } else {
                        break;
                    }
                }
                out.push(start..end);
            }
            out
        }
    }
}
fn is_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}
fn merge(mut ranges: Vec<Range<usize>>) -> Vec<Range<usize>> {
    ranges.retain(|range| range.start < range.end);
    ranges.sort_by_key(|range| range.start);
    let mut out: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match out.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => out.push(range),
        }
    }
    out
}
/// Explicit comparison-only exclusions. JSON paths use RFC 6901 JSON Pointer syntax.
/// No rule is enabled implicitly, and parsing is transactional at the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IgnoreRule {
    Header(String),
    JsonPointer(Vec<String>),
}

impl IgnoreRule {
    pub fn parse(source: &str) -> Result<Self, &'static str> {
        if let Some(name) = source.strip_prefix("header:") {
            let name = name.trim();
            if !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            {
                return Ok(Self::Header(name.to_ascii_lowercase()));
            }
            return Err("Use header: followed by a valid HTTP header name.");
        }
        if let Some(pointer) = source.strip_prefix("json:") {
            if !pointer.starts_with('/') {
                return Err("Use json:/path with an RFC 6901 JSON Pointer.");
            }
            let mut path = Vec::new();
            for part in pointer[1..].split('/') {
                let mut decoded = String::new();
                let mut chars = part.chars();
                while let Some(ch) = chars.next() {
                    decoded.push(if ch == '~' {
                        match chars.next() {
                            Some('0') => '~',
                            Some('1') => '/',
                            _ => return Err("JSON Pointer escapes must be ~0 or ~1."),
                        }
                    } else {
                        ch
                    });
                }
                path.push(decoded);
            }
            return Ok(Self::JsonPointer(path));
        }
        Err("Use header:Date or json:/meta/request_id.")
    }
}

#[derive(Clone, Debug)]
struct SourceSegment {
    compared: Range<usize>,
    raw: Range<usize>,
}

struct Projection<'a> {
    text: Cow<'a, str>,
    segments: Vec<SourceSegment>,
    ignored: Vec<Range<usize>>,
    json_error: bool,
}

/// A navigation stop contains original byte offsets; missing sides are insertions/deletions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    pub left: Option<usize>,
    pub right: Option<usize>,
    pub left_line: Option<usize>,
    pub right_line: Option<usize>,
}

#[derive(Default)]
pub struct Comparison {
    pub changes: Diff,
    pub differences: Vec<Difference>,
    pub ignored_left: Vec<Range<usize>>,
    pub ignored_right: Vec<Range<usize>>,
    /// JSON rules cannot apply to malformed/non-JSON input. Headers still apply.
    pub json_error: bool,
}

/// Compare a projection, then map every painted span back to unchanged original UTF-8 bytes.
/// Excluded bytes are never rewritten in the source or presented as original equality.
pub fn compare(left: &str, right: &str, grain: Granularity, rules: &[IgnoreRule]) -> Comparison {
    let left_view = project(left, rules);
    let right_view = project(right, rules);
    let mut stops = Vec::new();
    let compared = diff_into(&left_view.text, &right_view.text, grain, Some(&mut stops));
    let map = |ranges: &[Range<usize>], view: &Projection| {
        let mut mapped = Vec::new();
        for range in ranges {
            for segment in &view.segments {
                let start = range.start.max(segment.compared.start);
                let end = range.end.min(segment.compared.end);
                if start < end {
                    let raw_start = segment.raw.start + start - segment.compared.start;
                    mapped.push(raw_start..raw_start + end - start);
                }
            }
        }
        merge(mapped)
    };
    let changes = Diff {
        removed: map(&compared.removed, &left_view),
        added: map(&compared.added, &right_view),
    };
    let map_offset = |offset: Option<usize>, view: &Projection| {
        offset.and_then(|offset| {
            view.segments.iter().find_map(|segment| {
                if segment.compared.contains(&offset) {
                    Some(segment.raw.start + offset - segment.compared.start)
                } else if segment.compared.start > offset {
                    Some(segment.raw.start)
                } else {
                    None
                }
            })
        })
    };
    let left_lines = line_ranges(left);
    let right_lines = line_ranges(right);
    let differences = stops
        .into_iter()
        .filter_map(|stop| {
            let left = map_offset(stop.left, &left_view);
            let right = map_offset(stop.right, &right_view);
            let left_line =
                left.map(|offset| left_lines.partition_point(|line| line.start <= offset));
            let right_line =
                right.map(|offset| right_lines.partition_point(|line| line.start <= offset));
            (left.is_some() || right.is_some()).then_some(Difference {
                left,
                right,
                left_line,
                right_line,
            })
        })
        .collect();
    Comparison {
        changes,
        differences,
        json_error: left_view.json_error || right_view.json_error,
        ignored_left: left_view.ignored,
        ignored_right: right_view.ignored,
    }
}

fn project<'a>(raw: &'a str, rules: &[IgnoreRule]) -> Projection<'a> {
    let mut ignored = Vec::new();
    let mut body_start = 0;
    let is_http = raw.starts_with("HTTP/")
        || raw
            .lines()
            .next()
            .is_some_and(|line| line.contains(" HTTP/"));
    if is_http {
        let mut offset = 0;
        let mut previous_ignored = false;
        for (index, line) in raw.split_inclusive('\n').enumerate() {
            let content = line.trim_end_matches(['\r', '\n']);
            if content.is_empty() {
                body_start = offset + line.len();
                break;
            }
            let matched = index > 0
                && (if content.starts_with([' ', '\t']) {
                    previous_ignored
                } else {
                    content.split_once(':').is_some_and(|(name, _)| {
                        rules.iter().any(|rule| matches!(rule, IgnoreRule::Header(header) if name.eq_ignore_ascii_case(header)))
                    })
                });
            if matched {
                ignored.push(offset..offset + line.len());
            }
            previous_ignored = matched;
            offset += line.len();
            body_start = offset;
        }
    }
    let has_json_rules = rules
        .iter()
        .any(|r| matches!(r, IgnoreRule::JsonPointer(_)));
    let body = &raw[body_start..];
    let json_error = has_json_rules && serde_json::from_str::<serde_json::Value>(body).is_err();
    if has_json_rules && !json_error {
        let mut scanner = JsonSpans {
            text: body,
            offset: 0,
            path: Vec::new(),
            rules,
            spans: Vec::new(),
        };
        scanner.value();
        ignored.extend(
            scanner
                .spans
                .into_iter()
                .map(|r| body_start + r.start..body_start + r.end),
        );
    }
    let ignored = merge(ignored);
    if ignored.is_empty() {
        return Projection {
            text: Cow::Borrowed(raw),
            segments: vec![SourceSegment {
                compared: 0..raw.len(),
                raw: 0..raw.len(),
            }],
            ignored,
            json_error,
        };
    }
    let mut text = String::with_capacity(raw.len());
    let mut segments = Vec::new();
    let mut start = 0;
    for excluded in &ignored {
        if start < excluded.start {
            let compared_start = text.len();
            text.push_str(&raw[start..excluded.start]);
            segments.push(SourceSegment {
                compared: compared_start..text.len(),
                raw: start..excluded.start,
            });
        }
        // A non-empty sentinel preserves JSON value boundaries; header lines disappear entirely.
        if excluded.start >= body_start && has_json_rules {
            text.push_str("\"<ignored>\"");
        }
        start = excluded.end;
    }
    if start < raw.len() {
        let compared_start = text.len();
        text.push_str(&raw[start..]);
        segments.push(SourceSegment {
            compared: compared_start..text.len(),
            raw: start..raw.len(),
        });
    }
    Projection {
        text: Cow::Owned(text),
        segments,
        ignored,
        json_error,
    }
}

/// Scans only JSON already validated by serde_json, retaining exact source value spans.
struct JsonSpans<'a> {
    text: &'a str,
    offset: usize,
    path: Vec<String>,
    rules: &'a [IgnoreRule],
    spans: Vec<Range<usize>>,
}

impl JsonSpans<'_> {
    fn whitespace(&mut self) {
        while self
            .text
            .as_bytes()
            .get(self.offset)
            .is_some_and(u8::is_ascii_whitespace)
        {
            self.offset += 1;
        }
    }
    fn string(&mut self) -> Range<usize> {
        let start = self.offset;
        self.offset += 1;
        while let Some(&byte) = self.text.as_bytes().get(self.offset) {
            self.offset += 1;
            match byte {
                b'\\' => self.offset += 1,
                b'"' => break,
                _ => {}
            }
        }
        start..self.offset
    }
    fn value(&mut self) {
        self.whitespace();
        let start = self.offset;
        match self.text.as_bytes().get(self.offset) {
            Some(b'"') => {
                self.string();
            }
            Some(b'{') => {
                self.offset += 1;
                self.whitespace();
                while self.text.as_bytes().get(self.offset) != Some(&b'}') {
                    let key = self.string();
                    let key = serde_json::from_str::<String>(&self.text[key])
                        .expect("validated JSON key");
                    self.whitespace();
                    self.offset += 1; // colon
                    self.path.push(key);
                    self.value();
                    self.path.pop();
                    self.whitespace();
                    if self.text.as_bytes().get(self.offset) != Some(&b',') {
                        break;
                    }
                    self.offset += 1;
                    self.whitespace();
                }
                self.offset += 1;
            }
            Some(b'[') => {
                self.offset += 1;
                self.whitespace();
                let mut index = 0;
                while self.text.as_bytes().get(self.offset) != Some(&b']') {
                    self.path.push(index.to_string());
                    self.value();
                    self.path.pop();
                    index += 1;
                    self.whitespace();
                    if self.text.as_bytes().get(self.offset) != Some(&b',') {
                        break;
                    }
                    self.offset += 1;
                }
                self.offset += 1;
            }
            _ => {
                while self
                    .text
                    .as_bytes()
                    .get(self.offset)
                    .is_some_and(|b| !b.is_ascii_whitespace() && !b",]}".contains(b))
                {
                    self.offset += 1;
                }
            }
        }
        if self
            .rules
            .iter()
            .any(|rule| matches!(rule, IgnoreRule::JsonPointer(path) if *path == self.path))
        {
            self.spans.push(start..self.offset);
        }
    }
}

#[derive(Clone, Debug)]
pub struct ContextBlock {
    pub range: Range<usize>,
    pub first_line: usize,
    pub lines: usize,
    pub hidden: bool,
}

/// A reversible context view: all blocks partition the raw bytes, including CRLF and final LF.
pub fn context_blocks(raw: &str, marks: &[Range<usize>], radius: usize) -> Vec<ContextBlock> {
    let lines = line_ranges(raw);
    let mut windows = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if marks
            .iter()
            .any(|mark| mark.start < line.end && mark.end > line.start)
        {
            windows.push(index.saturating_sub(radius)..(index + radius + 1).min(lines.len()));
        }
    }
    let windows = merge(windows);
    let mut blocks = Vec::new();
    let mut first = 0;
    let mut append = |range: Range<usize>, hidden| {
        if !range.is_empty() {
            blocks.push(ContextBlock {
                range: lines[range.start].start..lines[range.end - 1].end,
                first_line: range.start + 1,
                lines: range.len(),
                hidden,
            });
        }
    };
    for window in windows {
        append(first..window.start, true);
        append(window.clone(), false);
        first = window.end;
    }
    append(first..lines.len(), true);
    blocks
}
