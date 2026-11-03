#[path = "comparer_controls.rs"]
mod controls;
use super::logger_view::Which;
use super::message_pane::{Mark, MessagePane};
use super::{COMPARER, Icon, Workspace, format_bytes};
use crate::diff::{self, Granularity};
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle};
use gpui_kit::{Context, Div, IntoElement, SharedString, Window, div, prelude::*, px};
use std::collections::BTreeSet;
use std::ops::Range;
struct ComparisonRule {
    id: u64,
    source: String,
    enabled: bool,
    rule: diff::IgnoreRule,
}
pub(super) struct CompareItem {
    pub(super) id: u64,
    pub(super) origin: SharedString,
    pub(super) title: SharedString,
    pub(super) length: SharedString,
    pub(super) raw: String,
    original: Option<String>,
    pub(super) editing: bool,
    watch: Option<gpui_kit::Subscription>,
    last_scroll: gpui_kit::Pixels,
    suppress_scroll_sync: bool,
    /// Built on first render, when a window is at hand.
    pub(super) pane: Option<MessagePane>,
    pub(super) marks: Vec<(Range<usize>, Mark)>,
    context: Vec<diff::ContextBlock>,
    expanded: BTreeSet<usize>,
    context_scroll: gpui_kit::ScrollHandle,
}
impl CompareItem {
    pub(super) fn is_edited(&self) -> bool {
        self.original.as_ref().is_some_and(|raw| *raw != self.raw)
    }
}
pub(super) struct RemovedComparison {
    id: u64,
    baseline_slot: Option<usize>,
    index: usize,
    raw: String,
    origin: SharedString,
    original: Option<String>,
    slot: Option<usize>,
}
pub(super) struct Comparer {
    /// A removed item: where it was, its text and source, and the side it held.
    pub(super) deleted: Option<RemovedComparison>,
    pub(super) items: Vec<CompareItem>,
    next_id: u64,
    pub(super) selected: Vec<usize>,
    pub(super) cursor: Option<usize>,
    pub(super) list_focus: gpui_kit::FocusHandle,
    pub(super) scroll: gpui_kit::ScrollHandle,
    pub(super) granularity: Granularity,
    pub(super) baseline: Option<(u64, usize)>,
    candidate: Option<u64>,
    pub(super) differences: Vec<diff::Difference>,
    pub(super) difference: Option<usize>,
    pub(super) differences_only: bool,
    rules: Vec<ComparisonRule>,
    next_rule_id: u64,
    rules_enabled: bool,
    rules_open: bool,
    rule_field: gpui_kit::Entity<crate::editor::Editor>,
    editing_rule: Option<u64>,
    pub(super) rule_error: Option<&'static str>,
    ignored: (usize, usize),
    json_rule_error: bool,
    pub(super) split: gpui_kit::Entity<gpui_kit::component::ResizableState>,
    _resized: gpui_kit::Subscription,
}
impl Comparer {
    pub(super) fn scroll_to(&self, index: usize) {
        self.scroll.scroll_to_item(index);
    }
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let split = cx.new(|_| gpui_kit::component::ResizableState::default());
        let resized = Workspace::remember_split(
            &split,
            0,
            1.0,
            |window| &mut window.comparer_list_height,
            cx,
        );
        Self {
            deleted: None,
            items: Vec::new(),
            next_id: 1,
            selected: Vec::new(),
            cursor: None,
            list_focus: cx.focus_handle().tab_stop(true),
            scroll: gpui_kit::ScrollHandle::new(),
            granularity: Granularity::Words,
            baseline: None,
            candidate: None,
            differences: Vec::new(),
            difference: None,
            differences_only: false,
            rules: Vec::new(),
            next_rule_id: 1,
            rules_enabled: false,
            rules_open: false,
            rule_field: cx.new(|cx| {
                crate::editor::Editor::single_line(cx)
                    .placeholder("header:Date or json:/meta/request_id")
            }),
            editing_rule: None,
            rule_error: None,
            ignored: (0, 0),
            json_rule_error: false,
            split,
            _resized: resized,
        }
    }
}
fn compare_title(raw: &str) -> String {
    let first = raw.lines().next().unwrap_or("");
    if first.starts_with("HTTP/") {
        let mut parts = first.splitn(3, ' ');
        let _version = parts.next();
        let code = parts.next().unwrap_or("");
        let reason = parts.next().unwrap_or("").trim();
        if reason.is_empty() {
            code.to_string()
        } else {
            format!("{code} {reason}")
        }
    } else {
        let mut parts = first.split_whitespace();
        let method = parts.next().unwrap_or("");
        let target = parts.next().unwrap_or("");
        let path = target.split('?').next().unwrap_or(target);
        format!("{method} {path}").trim().to_string()
    }
}
impl Workspace {
    pub(super) fn load_into_comparer(
        &mut self,
        raw: String,
        origin: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let origin = origin.into();
        let index = self.comparer.items.len();
        let id = self.comparer.next_id;
        self.comparer.next_id += 1;
        self.comparer.items.push(CompareItem {
            id,
            origin: origin.clone(),
            title: compare_title(&raw).into(),
            length: format_bytes(raw.len()).into(),
            raw,
            original: None,
            editing: false,
            watch: None,
            last_scroll: px(0.0),
            suppress_scroll_sync: false,
            pane: None,
            marks: Vec::new(),
            context: Vec::new(),
            expanded: BTreeSet::new(),
            context_scroll: gpui_kit::ScrollHandle::new(),
        });
        if self.comparer.selected.len() < 2 {
            self.comparer.selected.push(index);
        }
        self.comparer.cursor.get_or_insert(index);
        self.recompute_diff(cx);
        self.delivered(
            COMPARER,
            rust_i18n::t!("ui.feedback.comparer_added", origin = (origin).to_string()).to_string(),
            cx,
        );
        cx.notify();
    }
    pub(super) fn request_to_comparer(&mut self, cx: &mut Context<Self>) {
        let raw = self.active_tab().request.read(cx).text().to_string();
        let origin = rust_i18n::t!(
            "ui.label.test_tab",
            p0 = (self.tab_label(self.repeater.active, cx)).to_string()
        )
        .to_string();
        self.load_into_comparer(raw, origin, cx);
    }
    pub(super) fn response_to_comparer(&mut self, cx: &mut Context<Self>) {
        if self.active_tab().raw_response.is_empty() {
            return;
        }
        let raw = self.active_tab().raw_response.clone();
        let origin = rust_i18n::t!(
            "ui.label.test_tab",
            p0 = (self.tab_label(self.repeater.active, cx)).to_string()
        )
        .to_string();
        self.load_into_comparer(raw, origin, cx);
    }
    pub(super) fn row_to_comparer(&mut self, which: Which, cx: &mut Context<Self>) {
        let Some(id) = self.menu_row(which, cx) else {
            return;
        };
        let Some(entry) = self.log.get(id) else {
            return;
        };
        let raw = if entry.response.is_empty() {
            entry.request.clone()
        } else {
            entry.response.clone()
        };
        let name = match which {
            Which::Proxy => "Proxy",
            Which::Logger => "Logger",
        };
        self.load_into_comparer(raw, format!("{name} · #{id}"), cx);
    }
    pub(super) fn comparison_message(
        &self,
        target: super::MenuTarget,
        cx: &gpui_kit::App,
    ) -> Option<(String, String)> {
        use super::message_host::Host;
        use super::{MenuTarget, Pane};
        match target {
            MenuTarget::Pane(pane) => Some((
                match pane {
                    Pane::Request => self.active_tab().request.read(cx).text().to_owned(),
                    Pane::Response => self.active_tab().raw_response.clone(),
                },
                format!("Repeater · {}", self.tab_label(self.repeater.active, cx)),
            )),
            target => {
                let (host, pane, source) = match target {
                    MenuTarget::HistoryPane(which, pane) => (
                        Host::History(which),
                        pane,
                        format!(
                            "{} · #{}",
                            if which == Which::Proxy {
                                "Proxy"
                            } else {
                                "Logger"
                            },
                            self.history(which).selected?
                        ),
                    ),
                    MenuTarget::Evidence(pane) => {
                        (Host::Evidence, pane, self.shown_evidence()?.label.clone())
                    }
                    MenuTarget::TargetMessage(pane) => (Host::Target, pane, "Target".into()),
                    MenuTarget::McpMessage(pane) => (Host::Mcp, pane, "MCP".into()),
                    _ => return None,
                };
                Some((self.host_raw(host, pane)?, source))
            }
        }
    }
    pub(super) fn compare_message_slot(
        &mut self,
        target: super::MenuTarget,
        slot: usize,
        cx: &mut Context<Self>,
    ) {
        let Some((raw, source)) = self
            .comparison_message(target, cx)
            .filter(|(raw, _)| !raw.is_empty())
        else {
            return;
        };
        self.load_into_comparer(raw, source, cx);
        self.set_compare_slot(self.comparer.items.len() - 1, slot, cx);
    }
    pub(super) fn history_compare_slot(
        &mut self,
        which: Which,
        slot: usize,
        cx: &mut Context<Self>,
    ) {
        self.history_menu_row = self.history(which).selected;
        let before = self.comparer.items.len();
        self.row_to_comparer(which, cx);
        self.history_menu_row = None;
        if self.comparer.items.len() > before {
            self.set_compare_slot(before, slot, cx);
        }
    }
    pub(super) fn toggle_compare_row(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.comparer.items.len() {
            return;
        }
        self.comparer.cursor = Some(index);
        if let Some((id, slot)) = self.comparer.baseline {
            if self.comparer.items[index].id == id {
                return;
            }
            self.set_compare_slot(index, 1 - slot, cx);
            return;
        }
        let selected = &mut self.comparer.selected;
        if let Some(pos) = selected.iter().position(|item| *item == index) {
            selected.remove(pos);
        } else {
            if selected.len() == 2 {
                selected.remove(0);
            }
            selected.push(index);
            // Selecting an item picks a pair; the older item stays on the left unless sides were set.
            selected.sort_unstable();
        }
        self.recompute_diff(cx);
        cx.notify();
    }
    pub(super) fn move_compare_cursor(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(next) = super::list_navigation::next_selection(
            self.comparer.cursor,
            self.comparer.items.len(),
            delta,
        ) else {
            return;
        };
        self.comparer.cursor = Some(next);
        self.comparer.scroll.scroll_to_item(next);
        window.focus(&self.comparer.list_focus, cx);
        cx.notify();
    }
    pub(super) fn toggle_compare_cursor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = self
            .comparer
            .cursor
            .filter(|index| *index < self.comparer.items.len())
            .or_else(|| (!self.comparer.items.is_empty()).then_some(0))
        {
            self.toggle_compare_row(index, cx);
            window.focus(&self.comparer.list_focus, cx);
        }
    }
    pub(super) fn set_compare_granularity(&mut self, grain: Granularity, cx: &mut Context<Self>) {
        if self.comparer.granularity == grain {
            return;
        }
        self.comparer.granularity = grain;
        self.recompute_diff(cx);
        cx.notify();
    }
    pub(super) fn clear_comparer(&mut self, cx: &mut Context<Self>) {
        if !self.comparer.items.is_empty() {
            self.bulk_confirm = Some(super::BulkAction::ClearComparer);
            cx.notify();
        }
    }
    pub(super) fn forget_comparer_items(&mut self, cx: &mut Context<Self>) {
        self.comparer.items.clear();
        self.comparer.selected.clear();
        self.comparer.cursor = None;
        self.comparer.baseline = None;
        self.comparer.candidate = None;
        self.comparer.deleted = None;
        self.recompute_diff(cx);
        cx.notify();
    }
    pub(super) fn compared_pair(&self) -> Option<(usize, usize)> {
        // `selected` is (left, right): the first slot is the base the second is diffed against.
        if let Some((id, slot)) = self.comparer.baseline {
            let baseline = self.comparer.items.iter().position(|item| item.id == id)?;
            let candidate = self.comparer.candidate?;
            let other = self
                .comparer
                .items
                .iter()
                .position(|item| item.id == candidate && item.id != id)?;
            return Some(if slot == 0 {
                (baseline, other)
            } else {
                (other, baseline)
            });
        }
        match self.comparer.selected.as_slice() {
            [left, right]
                if *left < self.comparer.items.len() && *right < self.comparer.items.len() =>
            {
                Some((*left, *right))
            }
            _ => None,
        }
    }
    /// Give every loaded item its pane. Needs a window, so it runs from the render path.
    pub(super) fn ensure_comparer_panes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for item in &mut self.comparer.items {
            if item.pane.is_none() {
                let pane = MessagePane::new(window, cx);
                // Compared text has no Recon menu; keep Kit’s selection and copy menu.
                pane.state()
                    .update(cx, |state, _| state.set_context_menu_enabled(true));
                pane.set_text(&item.raw, window, cx);
                pane.set_marks(item.marks.clone(), cx);
                let id = item.id;
                item.watch = Some(cx.observe(pane.state(), move |this, state, cx| {
                    let Some(index) = this.comparer.items.iter().position(|item| item.id == id)
                    else {
                        return;
                    };
                    let offset = state.read(cx).scroll_offset();
                    let item = &mut this.comparer.items[index];
                    let text = item.editing.then(|| state.read(cx).value().to_string());
                    let changed = text.as_ref().is_some_and(|text| item.raw != *text);
                    if changed {
                        item.original.get_or_insert_with(|| item.raw.clone());
                        item.raw = text.unwrap();
                        item.title = compare_title(&item.raw).into();
                        item.length = format_bytes(item.raw.len()).into();
                        if let Some(pane) = &item.pane {
                            pane.refresh_syntax(&item.raw, cx);
                        }
                    }
                    let moved = item.last_scroll != offset.y;
                    let synchronize = moved && !std::mem::take(&mut item.suppress_scroll_sync);
                    item.last_scroll = offset.y;
                    if synchronize
                        && this.tool == COMPARER
                        && let Some((left, right)) = this.compared_pair()
                    {
                        let other = if index == left {
                            Some(right)
                        } else if index == right {
                            Some(left)
                        } else {
                            None
                        };
                        if let Some(other) = other
                            && let Some(pane) = &this.comparer.items[other].pane
                        {
                            let mut peer_offset = pane.state().read(cx).scroll_offset();
                            if peer_offset.y != offset.y {
                                peer_offset.y = offset.y;
                                pane.state().update(cx, |state, cx| {
                                    state.set_scroll_offset(peer_offset, cx)
                                });
                            }
                        }
                    }
                    if changed {
                        this.recompute_diff(cx);
                        cx.notify();
                    }
                }));
                item.pane = Some(pane);
            }
        }
    }
    pub(super) fn recompute_diff(&mut self, cx: &mut Context<Self>) {
        for item in &mut self.comparer.items {
            item.marks.clear();
            item.context.clear();
            item.expanded.clear();
        }
        self.comparer.differences.clear();
        self.comparer.difference = None;
        self.comparer.ignored = (0, 0);
        self.comparer.json_rule_error = false;
        if let Some((left, right)) = self.compared_pair() {
            let rules: Vec<_> = self
                .comparer
                .rules
                .iter()
                .filter(|rule| self.comparer.rules_enabled && rule.enabled)
                .map(|rule| rule.rule.clone())
                .collect();
            let computed = diff::compare(
                &self.comparer.items[left].raw,
                &self.comparer.items[right].raw,
                self.comparer.granularity,
                &rules,
            );
            self.comparer.ignored = (computed.ignored_left.len(), computed.ignored_right.len());
            self.comparer.json_rule_error = computed.json_error;
            self.comparer.differences = computed.differences;
            self.comparer.difference = (!self.comparer.differences.is_empty()).then_some(0);
            self.comparer.items[left].marks = computed
                .changes
                .removed
                .into_iter()
                .map(|r| (r, Mark::Removed))
                .collect();
            self.comparer.items[right].marks = computed
                .changes
                .added
                .into_iter()
                .map(|r| (r, Mark::Added))
                .collect();
        }
        for item in &mut self.comparer.items {
            let ranges: Vec<_> = item.marks.iter().map(|(r, _)| r.clone()).collect();
            item.context = diff::context_blocks(&item.raw, &ranges, 3);
            if let Some(pane) = &item.pane {
                pane.set_marks(item.marks.clone(), cx);
            }
        }
    }
    /// Put an item on the left (`slot` 0) or right (`slot` 1) side of the comparison.
    pub(super) fn set_compare_slot(&mut self, index: usize, slot: usize, cx: &mut Context<Self>) {
        if index >= self.comparer.items.len() {
            return;
        }
        if let Some((id, fixed_slot)) = self.comparer.baseline {
            if slot == fixed_slot {
                // Replacing the pinned side is an explicit baseline change.
                self.comparer.baseline = Some((self.comparer.items[index].id, slot));
            } else if let Some(baseline) = self.comparer.items.iter().position(|item| item.id == id)
            {
                if baseline == index {
                    return;
                }
                self.comparer.selected = if slot == 0 {
                    vec![index, baseline]
                } else {
                    vec![baseline, index]
                };
                self.comparer.candidate = Some(self.comparer.items[index].id);
                self.recompute_diff(cx);
                cx.notify();
                return;
            }
        }
        let other = self
            .comparer
            .selected
            .get(if slot == 0 { 1 } else { 0 })
            .copied()
            .filter(|item| *item != index)
            .or_else(|| {
                self.comparer
                    .selected
                    .iter()
                    .copied()
                    .find(|item| *item != index)
            })
            .or_else(|| (0..self.comparer.items.len()).find(|item| *item != index));
        self.comparer.selected = match (other, slot) {
            (Some(other), 0) => vec![index, other],
            (Some(other), _) => vec![other, index],
            (None, _) => vec![index],
        };
        self.recompute_diff(cx);
        cx.notify();
    }
    pub(super) fn swap_compare_sides(&mut self, cx: &mut Context<Self>) {
        if self.comparer.selected.len() == 2 {
            self.comparer.selected.swap(0, 1);
            if let Some((_, slot)) = &mut self.comparer.baseline {
                *slot = 1 - *slot;
            }
            self.recompute_diff(cx);
            cx.notify();
        }
    }
    pub(super) fn remove_compare_item(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.comparer.items.len() {
            return;
        }
        let item = self.comparer.items.remove(index);
        self.comparer.cursor = self.comparer.cursor.and_then(|cursor| {
            if self.comparer.items.is_empty() {
                None
            } else if cursor > index {
                Some(cursor - 1)
            } else {
                Some(cursor.min(self.comparer.items.len() - 1))
            }
        });
        let slot = self
            .comparer
            .selected
            .iter()
            .position(|kept| *kept == index);
        self.comparer.deleted = Some(RemovedComparison {
            id: item.id,
            baseline_slot: self
                .comparer
                .baseline
                .filter(|(id, _)| *id == item.id)
                .map(|(_, slot)| slot),
            index,
            raw: item.raw,
            origin: item.origin,
            original: item.original,
            slot,
        });
        if self.comparer.baseline.is_some_and(|(id, _)| id == item.id) {
            self.comparer.baseline = None;
        }
        self.comparer.selected = self
            .comparer
            .selected
            .iter()
            .filter(|kept| **kept != index)
            .map(|kept| if *kept > index { kept - 1 } else { *kept })
            .collect();
        self.recompute_diff(cx);
        self.deleted("Comparer item removed", super::Undo::Comparer, cx);
        cx.notify();
    }
    pub(super) fn restore_compare_item(&mut self, cx: &mut Context<Self>) {
        let Some(RemovedComparison {
            index,
            id,
            baseline_slot,
            raw,
            origin,
            original,
            slot,
        }) = self.comparer.deleted.take()
        else {
            return;
        };
        let index = index.min(self.comparer.items.len());
        self.comparer.cursor = self
            .comparer
            .cursor
            .map(|cursor| if cursor >= index { cursor + 1 } else { cursor })
            .or(Some(index));
        self.comparer.items.insert(
            index,
            CompareItem {
                id,
                origin,
                title: compare_title(&raw).into(),
                length: format_bytes(raw.len()).into(),
                raw,
                original,
                editing: false,
                watch: None,
                last_scroll: px(0.0),
                suppress_scroll_sync: false,
                pane: None,
                marks: Vec::new(),
                context: Vec::new(),
                expanded: BTreeSet::new(),
                context_scroll: gpui_kit::ScrollHandle::new(),
            },
        );
        self.comparer.selected = self
            .comparer
            .selected
            .iter()
            .map(|kept| if *kept >= index { kept + 1 } else { *kept })
            .collect();
        if let Some(slot) = slot {
            let selected = &mut self.comparer.selected;
            selected.insert(slot.min(selected.len()), index);
            selected.truncate(2);
        }
        if self.comparer.baseline.is_none() {
            self.comparer.baseline = baseline_slot.map(|slot| (id, slot));
        }
        self.recompute_diff(cx);
        cx.notify();
    }
    pub(super) fn toggle_compare_baseline(&mut self, cx: &mut Context<Self>) {
        if self.comparer.baseline.is_some() {
            self.comparer.baseline = None;
            self.comparer.candidate = None;
        } else if let Some((left, right)) = self.compared_pair() {
            self.comparer.baseline = Some((self.comparer.items[left].id, 0));
            self.comparer.candidate = Some(self.comparer.items[right].id);
        }
        cx.notify();
    }

    pub(super) fn navigate_compare_difference(&mut self, delta: isize, cx: &mut Context<Self>) {
        let count = self.comparer.differences.len();
        if count == 0 {
            return;
        }
        let next = (self
            .comparer
            .difference
            .unwrap_or(if delta < 0 { 0 } else { count - 1 }) as isize
            + delta)
            .rem_euclid(count as isize) as usize;
        self.jump_compare_difference(next, cx);
    }

    pub(super) fn jump_compare_difference(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(stop) = self.comparer.differences.get(index) else {
            return;
        };
        let Some((left, right)) = self.compared_pair() else {
            return;
        };
        self.comparer.difference = Some(index);
        for (item_ix, offset) in [(left, stop.left), (right, stop.right)] {
            let item = &mut self.comparer.items[item_ix];
            if let Some(offset) = offset {
                if self.comparer.differences_only {
                    if let Some(block) = item
                        .context
                        .iter()
                        .position(|block| block.range.contains(&offset))
                    {
                        item.context_scroll.scroll_to_item(block);
                    }
                } else if let Some(pane) = &item.pane {
                    item.suppress_scroll_sync = true;
                    pane.reveal(offset, cx);
                }
            }
        }
        cx.notify();
    }

    pub(super) fn toggle_compare_differences(&mut self, cx: &mut Context<Self>) {
        self.comparer.differences_only = !self.comparer.differences_only;
        if let Some(index) = self.comparer.difference {
            self.jump_compare_difference(index, cx);
        }
        cx.notify();
    }

    pub(super) fn apply_compare_rule(&mut self, source: &str, cx: &mut Context<Self>) {
        let rule = match diff::IgnoreRule::parse(source.trim()) {
            Ok(rule) => rule,
            Err(error) => {
                self.comparer.rule_error = Some(error);
                cx.notify();
                return;
            }
        };
        if let Some(existing) = self
            .comparer
            .rules
            .iter_mut()
            .find(|rule| Some(rule.id) == self.comparer.editing_rule)
        {
            existing.source = source.trim().to_owned();
            existing.rule = rule;
        } else {
            let id = self.comparer.next_rule_id;
            self.comparer.next_rule_id += 1;
            self.comparer.rules.push(ComparisonRule {
                id,
                source: source.trim().to_owned(),
                enabled: true,
                rule,
            });
        }
        self.comparer.rules_enabled = true;
        self.comparer.editing_rule = None;
        self.comparer.rule_error = None;
        self.comparer
            .rule_field
            .update(cx, |field, cx| field.set_text("", cx));
        self.recompute_diff(cx);
        cx.notify();
    }

    pub(super) fn set_compare_rules_enabled(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.comparer.rules_enabled = enabled;
        self.recompute_diff(cx);
        cx.notify();
    }

    pub(super) fn toggle_compare_rule(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(rule) = self.comparer.rules.iter_mut().find(|rule| rule.id == id) {
            rule.enabled = !rule.enabled;
            self.recompute_diff(cx);
            cx.notify();
        }
    }

    pub(super) fn edit_compare_rule(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(rule) = self.comparer.rules.iter().find(|rule| rule.id == id) {
            self.comparer
                .rule_field
                .update(cx, |field, cx| field.set_text(&rule.source, cx));
            self.comparer.editing_rule = Some(id);
            self.comparer.rule_error = None;
            self.comparer.rules_open = true;
            cx.notify();
        }
    }

    pub(super) fn remove_compare_rule(&mut self, id: u64, cx: &mut Context<Self>) {
        self.comparer.rules.retain(|rule| rule.id != id);
        if self.comparer.editing_rule == Some(id) {
            self.comparer.editing_rule = None;
            self.comparer.rule_error = None;
            self.comparer
                .rule_field
                .update(cx, |field, cx| field.set_text("", cx));
        }
        self.recompute_diff(cx);
        cx.notify();
    }

    fn compare_command_available(&self, window: &Window, cx: &gpui_kit::App) -> bool {
        self.tool == COMPARER
            && !self
                .comparer
                .rule_field
                .read(cx)
                .focus_handle
                .is_focused(window)
    }

    pub(super) fn compare_previous_difference_action(
        &mut self,
        _: &super::ComparePreviousDifference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_command_available(window, cx) {
            self.navigate_compare_difference(-1, cx);
        }
    }

    pub(super) fn compare_next_difference_action(
        &mut self,
        _: &super::CompareNextDifference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_command_available(window, cx) {
            self.navigate_compare_difference(1, cx);
        }
    }

    pub(super) fn compare_toggle_differences_action(
        &mut self,
        _: &super::CompareToggleDifferences,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_command_available(window, cx) && self.compared_pair().is_some() {
            self.toggle_compare_differences(cx);
        }
    }

    pub(super) fn compare_toggle_baseline_action(
        &mut self,
        _: &super::CompareToggleBaseline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_command_available(window, cx)
            && (self.compared_pair().is_some() || self.comparer.baseline.is_some())
        {
            self.toggle_compare_baseline(cx);
        }
    }

    pub(super) fn compare_toggle_rules_action(
        &mut self,
        _: &super::CompareToggleRules,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.compare_command_available(window, cx) {
            self.comparer.rules_open = !self.comparer.rules_open;
            cx.notify();
        }
    }

    pub(super) fn edit_comparison(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(item) = self.comparer.items.get_mut(index) else {
            return;
        };
        if item.pane.as_ref().is_some_and(|pane| pane.is_building()) {
            return;
        }
        item.editing = !item.editing;
        if item.editing {
            self.comparer.differences_only = false;
        }
        if item.editing
            && let Some(pane) = &item.pane
        {
            use gpui_kit::Focusable;
            self.restore_focus = Some(pane.state().read(cx).focus_handle(cx));
        }
        cx.notify();
    }
    pub(super) fn paste_comparison(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .filter(|t| !t.is_empty())
        {
            self.load_into_comparer(text, crate::i18n::text("Clipboard"), cx);
            self.set_compare_slot(self.comparer.items.len() - 1, 1, cx);
        }
    }
    pub(super) fn comparer_row_entries(&self, index: usize) -> Vec<Option<super::MenuEntry>> {
        use super::{MenuCommand, MenuEntry};
        let mut entries = vec![
            Some(MenuEntry::new(
                "Copy raw",
                "",
                MenuCommand::ComparerCopy(index),
            )),
            Some(MenuEntry::new(
                if self.comparer.items[index].editing {
                    "Finish editing"
                } else {
                    "Edit content"
                },
                "",
                MenuCommand::ComparerEdit(index),
            )),
            None,
            Some(MenuEntry::new(
                "Compare as left",
                "",
                MenuCommand::ComparerSlot(index, 0),
            )),
            Some(MenuEntry::new(
                "Compare as right",
                "",
                MenuCommand::ComparerSlot(index, 1),
            )),
        ];
        if self.comparer.selected.len() == 2 {
            entries.push(Some(MenuEntry::new(
                "Swap sides",
                "",
                MenuCommand::ComparerSwap,
            )));
        }
        entries.push(None);
        entries.push(Some(MenuEntry::new(
            "Remove",
            "",
            MenuCommand::ComparerRemove(index),
        )));
        entries
    }
}
