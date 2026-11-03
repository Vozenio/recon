//! Multi-row selection for the Logger and Proxy history tables.
//!
//! The kit's `DataTable` keeps one selected row by index. The set of selected rows is kept here,
//! by request id, so sorting, filtering and new traffic never shift it. `History::selected` stays
//! the last row clicked (the detail cards show it) and the kit's own row follows it.
use super::logger_view::Which;
use super::*;
use crate::finding::Evidence;
use crate::net::parse_request;
use gpui_kit::Modifiers;
use gpui_kit::component::table::TableSelection;
use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::rc::Rc;

/// The `[a, b]` slice of `order` between two ids, whichever comes first; empty if either is missing.
fn between(order: &[u64], a: u64, b: u64) -> &[u64] {
    let (Some(a), Some(b)) = (
        order.iter().position(|id| *id == a),
        order.iter().position(|id| *id == b),
    ) else {
        return &[];
    };
    &order[a.min(b)..=a.max(b)]
}

/// The authority of an absolute URL, without scheme, path or port.
pub(super) fn url_host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    crate::proxy::server::host_of(authority)
}
/// "Send to Repeater (3)" for a menu over several rows, the plain label for one.
pub(super) fn counted(label: &str, rows: usize) -> String {
    let label = crate::i18n::text(label);
    if rows > 1 {
        format!("{label} ({rows})")
    } else {
        label.to_string()
    }
}

impl Workspace {
    fn history_order(&self, which: Which, cx: &App) -> Vec<u64> {
        self.history(which)
            .table
            .read(cx)
            .delegate()
            .ids()
            .collect()
    }
    pub(super) fn set_marks(
        &mut self,
        which: Which,
        marks: BTreeSet<u64>,
        anchor: Option<u64>,
        cx: &mut App,
    ) {
        let marks = Rc::new(marks);
        let view = self.history_mut(which);
        view.marked = marks.clone();
        view.anchor = anchor;
        view.table.update(cx, |state, cx| {
            state.delegate_mut().marked = marks;
            state.refresh(cx);
        });
    }
    /// Moves the kit's own selected row to `selected`, so keyboard moves start from the right row.
    fn follow_in_table(&mut self, which: Which, cx: &mut App) {
        self.sync_history_selection(which, true, cx);
    }
    /// Reconcile the component's row index with the request ID. Background changes
    /// preserve the viewport and any pending reading-position adjustment.
    pub(super) fn sync_history_selection(&mut self, which: Which, reveal: bool, cx: &mut App) {
        let table = self.history(which).table.clone();
        let selection = self
            .history(which)
            .selected
            .and_then(|id| table.read(cx).delegate().index_of(id))
            .map_or(TableSelection::None, TableSelection::Row);
        if table.read(cx).selection() == selection {
            return;
        }
        self.history_mut(which).echo = Some(selection);
        table.update(cx, |state, cx| {
            let pending_scroll = state
                .vertical_scroll_handle
                .0
                .borrow()
                .deferred_scroll_to_item;
            state.set_selection(selection, cx);
            if !reveal {
                state
                    .vertical_scroll_handle
                    .0
                    .borrow_mut()
                    .deferred_scroll_to_item = pending_scroll;
            }
        });
    }
    /// A click or key move landed on `id`; `click` carries the modifiers if a click did it.
    pub(super) fn history_row_chosen(
        &mut self,
        which: Which,
        id: u64,
        click: Option<Modifiers>,
        cx: &mut Context<Self>,
    ) {
        let mods = click.unwrap_or_default();
        let primary = if !cfg!(target_os = "macos") {
            mods.control
        } else {
            mods.platform
        };
        let order = self.history_order(which, cx);
        let view = self.history(which);
        let mut marks: BTreeSet<u64> = (*view.marked).clone();
        let mut anchor = view.anchor.filter(|anchor| order.contains(anchor));
        if mods.shift {
            let from = anchor.or(view.selected).unwrap_or(id);
            if !primary {
                marks.clear();
            }
            marks.extend(between(&order, from, id));
            anchor = Some(from);
        } else if primary {
            if !marks.remove(&id) {
                marks.insert(id);
            }
            anchor = Some(id);
        } else {
            marks.clear();
            marks.insert(id);
            anchor = Some(id);
        }
        let removed = primary && !mods.shift && !marks.contains(&id);
        let fallback = removed
            .then(|| {
                let at = order.iter().position(|row| *row == id).unwrap_or(0);
                order
                    .iter()
                    .enumerate()
                    .filter(|(_, row)| marks.contains(row))
                    .min_by_key(|(index, _)| index.abs_diff(at))
                    .map(|(_, row)| *row)
            })
            .flatten();
        self.set_marks(which, marks, anchor, cx);
        match (removed, fallback) {
            (false, _) => self.show_history_row(which, id, cx),
            (true, Some(next)) => {
                if self.history(which).selected == Some(id) {
                    self.show_history_row(which, next, cx);
                }
                self.follow_in_table(which, cx);
            }
            (true, None) => {
                if self.history(which).selected == Some(id) {
                    self.deselect_history_row(which, cx);
                    let table = self.history(which).table.clone();
                    table.update(cx, |state, cx| state.clear_selection(cx));
                }
            }
        }
        cx.notify();
    }
    /// Escape in the table: several selected rows shrink to the one the detail cards show.
    pub(super) fn history_selection_cleared(&mut self, which: Which, cx: &mut Context<Self>) {
        if self.history(which).marked.len() < 2 {
            return;
        }
        let selected = self.history(which).selected;
        self.set_marks(which, selected.into_iter().collect(), selected, cx);
        self.follow_in_table(which, cx);
        cx.notify();
    }
    /// Escape with the table focused and several rows selected: keep just the shown one.
    pub(super) fn collapse_history_selection(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(which) = self.history_on_screen() else {
            return false;
        };
        let view = self.history(which);
        let focus = gpui_kit::Focusable::focus_handle(view.table.read(cx), cx);
        if view.marked.len() < 2 || !focus.is_focused(window) {
            return false;
        }
        self.history_selection_cleared(which, cx);
        true
    }
    /// A right click picks the rows its menu acts on: the whole selection when the row is in it,
    /// otherwise just that row (which then becomes the selection, as in Finder).
    pub(super) fn history_row_right_clicked(
        &mut self,
        which: Which,
        id: u64,
        cx: &mut Context<Self>,
    ) {
        let view = self.history(which);
        if view.marked.len() < 2 {
            return;
        }
        if view.marked.contains(&id) {
            let marked = view.marked.clone();
            let ids: Vec<u64> = self
                .history_order(which, cx)
                .into_iter()
                .filter(|row| marked.contains(row))
                .collect();
            self.history_mut(which).menu_ids = ids;
        } else {
            self.set_marks(which, BTreeSet::from([id]), Some(id), cx);
            self.show_history_row(which, id, cx);
            self.follow_in_table(which, cx);
        }
        cx.notify();
    }
    pub fn select_all_rows(&mut self, _: &SelectAllRows, _: &mut Window, cx: &mut Context<Self>) {
        let Some(which) = self.history_on_screen() else {
            return;
        };
        let order = self.history_order(which, cx);
        let Some(first) = order.first().copied() else {
            return;
        };
        let selected = self.history(which).selected;
        self.set_marks(
            which,
            order.into_iter().collect(),
            selected.or(Some(first)),
            cx,
        );
        if selected.is_none() {
            self.show_history_row(which, first, cx);
            self.follow_in_table(which, cx);
        }
        cx.notify();
    }
    pub fn extend_selection_up(
        &mut self,
        _: &ExtendSelectionUp,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.extend_selection(-1, cx);
    }
    pub fn extend_selection_down(
        &mut self,
        _: &ExtendSelectionDown,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.extend_selection(1, cx);
    }
    fn extend_selection(&mut self, step: isize, cx: &mut Context<Self>) {
        let Some(which) = self.history_on_screen() else {
            return;
        };
        let order = self.history_order(which, cx);
        if order.is_empty() {
            return;
        }
        let view = self.history(which);
        let here = view
            .selected
            .and_then(|id| order.iter().position(|row| *row == id));
        let to = match here {
            Some(here) => here.saturating_add_signed(step).min(order.len() - 1),
            None => 0,
        };
        let id = order[to];
        let from = view
            .anchor
            .filter(|anchor| order.contains(anchor))
            .or(view.selected)
            .unwrap_or(id);
        let marks: BTreeSet<u64> = between(&order, from, id).iter().copied().collect();
        self.set_marks(which, marks, Some(from), cx);
        self.show_history_row(which, id, cx);
        self.follow_in_table(which, cx);
        cx.notify();
    }
    /// The rows the open row menu acts on, in display order; just the menu row for a plain menu.
    pub(super) fn menu_targets(&self, which: Which) -> Vec<u64> {
        let ids: Vec<u64> = self
            .history(which)
            .menu_ids
            .iter()
            .copied()
            .filter(|id| self.log.get(*id).is_some())
            .collect();
        if ids.len() > 1 {
            ids
        } else {
            self.history_menu_row.into_iter().collect()
        }
    }
    pub(super) fn menu_target_count(&self, which: Which) -> usize {
        self.history(which)
            .menu_ids
            .iter()
            .filter(|id| self.log.get(**id).is_some())
            .count()
            .max(1)
    }
    pub(super) fn menu_to_repeater(
        &mut self,
        which: Which,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ids = self.menu_targets(which);
        if ids.len() < 2 {
            if let Some(id) = self.menu_row(which, cx) {
                self.select_history_row(which, id, cx);
                self.send_to_repeater(&SendToRepeater, window, cx);
            }
            return;
        }
        let requests: Vec<String> = ids
            .iter()
            .filter_map(|id| self.log.get(*id))
            .map(|entry| entry.request.clone())
            .collect();
        for request in &requests {
            self.new_tab_with(request, cx);
        }
        let _ = window;
        self.delivered(
            REPEATER,
            rust_i18n::t!(
                "ui.feedback.requests_added",
                p0 = (requests.len()).to_string()
            )
            .to_string(),
            cx,
        );
    }
    pub(super) fn menu_to_intruder(&mut self, which: Which, cx: &mut Context<Self>) {
        let ids = self.menu_targets(which);
        if ids.len() > 1 {
            // The Intruder holds one request, so it takes the row the detail cards show.
            let shown = self.history(which).selected.filter(|id| ids.contains(id));
            self.history_menu_row = shown.or(ids.first().copied());
        }
        self.row_to_intruder(which, cx);
    }
    pub(super) fn menu_to_comparer(&mut self, which: Which, cx: &mut Context<Self>) {
        let ids = self.menu_targets(which);
        if ids.len() != 2 {
            if ids.len() < 2 {
                self.row_to_comparer(which, cx);
            }
            return;
        }
        let menu_row = self.history_menu_row;
        for id in &ids {
            self.history_menu_row = Some(*id);
            self.row_to_comparer(which, cx);
        }
        self.history_menu_row = menu_row;
        let last = self.comparer.items.len();
        self.set_compare_slot(last - 2, 0, cx);
        self.set_compare_slot(last - 1, 1, cx);
        self.recompute_diff(cx);
    }
    pub(super) fn menu_to_finding(&mut self, which: Which, cx: &mut Context<Self>) {
        let ids = self.menu_targets(which);
        if ids.len() < 2 {
            self.add_to_finding(which, cx);
            return;
        }
        let now = crate::logger::now_ms();
        let entries: Vec<_> = ids.iter().filter_map(|id| self.log.get(*id)).collect();
        let Some(host) = entries.first().map(|entry| entry.host.clone()) else {
            return;
        };
        let evidence: Vec<Evidence> = entries
            .iter()
            .map(|entry| {
                Evidence::capture(
                    format!("{} {}", entry.method, entry.target),
                    entry.host.clone(),
                    entry.request.clone(),
                    entry.response.clone(),
                    now,
                )
            })
            .collect();
        self.offer_finding_picker(evidence, host, cx);
    }
    pub(super) fn menu_copy_urls(&mut self, which: Which, cx: &mut Context<Self>) {
        let ids = self.menu_targets(which);
        if ids.len() < 2 {
            self.copy_menu_row_url(which, cx);
            return;
        }
        let lines: Vec<String> = ids
            .iter()
            .filter_map(|id| self.log.get(*id))
            .filter_map(|entry| parse_request(&entry.request).ok())
            .map(|parsed| parsed.url)
            .collect();
        self.copy_lines(lines, ids.len(), "URL", cx);
    }
    pub(super) fn menu_copy_curls(&mut self, which: Which, cx: &mut Context<Self>) {
        let ids = self.menu_targets(which);
        if ids.len() < 2 {
            self.copy_menu_row_as_curl(which, cx);
            return;
        }
        let lines: Vec<String> = ids
            .iter()
            .filter_map(|id| self.log.get(*id))
            .filter_map(|entry| inspect::to_curl(&entry.request).ok())
            .collect();
        self.copy_lines(lines, ids.len(), "curl", cx);
    }
    fn copy_lines(
        &mut self,
        lines: Vec<String>,
        wanted: usize,
        what: &str,
        cx: &mut Context<Self>,
    ) {
        if lines.is_empty() {
            self.report_failure(
                rust_i18n::t!("ui.feedback.copy_failed", what = (what).to_string()).to_string(),
                cx,
            );
            return;
        }
        let copied = lines.len();
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(lines.join("\n")));
        if copied < wanted {
            self.notify_user(
                rust_i18n::t!(
                    "ui.feedback.copy_partial",
                    copied = (copied).to_string(),
                    wanted = (wanted).to_string(),
                    what = (what).to_string()
                )
                .to_string(),
                cx,
            );
        } else {
            self.notify_user(
                rust_i18n::t!(
                    "ui.feedback.copy_lines",
                    copied = (copied).to_string(),
                    what = (what).to_string()
                )
                .to_string(),
                cx,
            );
        }
    }
    pub(super) fn menu_delete(&mut self, which: Which, cx: &mut Context<Self>) {
        let ids = self.menu_targets(which);
        if ids.len() < 2 {
            self.delete_menu_row(which, cx);
            return;
        }
        self.bulk_confirm = Some(BulkAction::DeleteRows(which, ids));
        cx.notify();
    }
    pub(super) fn delete_rows(&mut self, which: Which, ids: Vec<u64>, cx: &mut Context<Self>) {
        let order = self.history_order(which, cx);
        let gone: HashSet<u64> = ids.into_iter().collect();
        let positions = order
            .iter()
            .enumerate()
            .filter(|(_, id)| gone.contains(id))
            .map(|(index, _)| index);
        let (first, last) = positions.fold((usize::MAX, 0), |(a, b), at| (a.min(at), b.max(at)));
        let neighbour = order
            .iter()
            .skip(last + 1)
            .find(|id| !gone.contains(id))
            .or_else(|| order.iter().take(first).rev().find(|id| !gone.contains(id)))
            .copied();
        self.forget_entries(|entry| !gone.contains(&entry.id), cx);
        self.history_mut(which).menu_ids.clear();
        self.set_marks(which, BTreeSet::new(), None, cx);
        if let Some(next) = neighbour {
            self.set_marks(which, BTreeSet::from([next]), Some(next), cx);
            self.show_history_row(which, next, cx);
            self.follow_in_table(which, cx);
        }
        cx.notify();
    }
    /// The request, response and a source label behind a shared request row.
    pub(super) fn row_message<'a>(
        &'a self,
        row: RowRef,
        cx: &'a App,
    ) -> Option<(&'a str, &'a str, Cow<'a, str>)> {
        match row {
            RowRef::Target => {
                let entry = self.log.get(self.target_tables.detail.selected?)?;
                Some((
                    &entry.request,
                    &entry.response,
                    format!("Target · {} {}", entry.method, entry.target).into(),
                ))
            }
            RowRef::Socket(id) => {
                let socket = self.proxy.sockets.get(id)?;
                Some((
                    &socket.request,
                    &socket.response,
                    format!("WebSocket · #{id}").into(),
                ))
            }
            RowRef::Comparer(index) => {
                let item = self.comparer.items.get(index)?;
                let (request, response) = if item.raw.starts_with("HTTP/") {
                    ("", item.raw.as_str())
                } else {
                    (item.raw.as_str(), "")
                };
                Some((
                    request,
                    response,
                    if item.is_edited() {
                        format!("{} · {}", rust_i18n::t!("ui.comparer.edited"), item.origin).into()
                    } else {
                        Cow::Borrowed(item.origin.as_ref())
                    },
                ))
            }
            RowRef::Decoder(pane) => {
                let editor = match pane {
                    Pane::Request => &self.decoder.input,
                    Pane::Response => &self.decoder.output,
                };
                let text = editor.read(cx).text();
                let (request, response) =
                    if crate::inspect::is_http_message(text) && !text.starts_with("HTTP/") {
                        (text, "")
                    } else {
                        ("", text)
                    };
                let label = match pane {
                    Pane::Request => "Decoder · input",
                    Pane::Response => "Decoder · output",
                };
                Some((request, response, Cow::Borrowed(label)))
            }
        }
    }
    /// One menu for every table row that stands for an HTTP message, so Target endpoints,
    /// WebSocket connections and Comparer items offer the same commands as history rows.
    pub(super) fn request_row_entries(&self, row: RowRef, _cx: &App) -> Vec<Option<MenuEntry>> {
        if let RowRef::Decoder(_) = row {
            // Decoder text is not a captured exchange: only the sends make sense.
            return vec![
                Some(MenuEntry::new(
                    "Send to Repeater",
                    "",
                    MenuCommand::Row(row, RowAction::Repeater),
                )),
                Some(MenuEntry::new(
                    "Send to Comparer",
                    "",
                    MenuCommand::Row(row, RowAction::Comparer),
                )),
            ];
        }
        let command = |action| MenuCommand::Row(row, action);
        let mut entries = vec![
            Some(MenuEntry::new(
                "Send to Repeater",
                "",
                command(RowAction::Repeater),
            )),
            Some(MenuEntry::new(
                "Send to Comparer",
                "",
                command(RowAction::Comparer),
            )),
            Some(MenuEntry::new(
                "Send to Decoder",
                "",
                command(RowAction::Decoder),
            )),
            Some(MenuEntry::new(
                "Add to Findings",
                "",
                command(RowAction::Finding),
            )),
            Some(MenuEntry::new(
                "Add host to scope",
                "",
                command(RowAction::Scope),
            )),
            None,
            Some(MenuEntry::new("Copy as curl", "", command(RowAction::Curl))),
            Some(MenuEntry::new("Copy URL", "", command(RowAction::Url))),
        ];
        if let RowRef::Comparer(index) = row {
            entries.extend(self.comparer_row_entries(index));
        }
        entries
    }
    pub(super) fn request_row_enabled(&self, row: RowRef, action: RowAction, cx: &App) -> bool {
        let Some((request, response, _)) = self.row_message(row, cx) else {
            return false;
        };
        let is_request = crate::inspect::is_http_message(request);
        match action {
            RowAction::Repeater | RowAction::Curl | RowAction::Url | RowAction::Scope => is_request,
            RowAction::Finding => !request.is_empty() || !response.is_empty(),
            RowAction::Comparer | RowAction::Decoder => !request.is_empty() || !response.is_empty(),
        }
    }
    pub(super) fn run_row_action(
        &mut self,
        row: RowRef,
        action: RowAction,
        cx: &mut Context<Self>,
    ) {
        if !self.request_row_enabled(row, action, cx) {
            return;
        }
        let Some((request, response, label)) = self.row_message(row, cx) else {
            return;
        };
        match action {
            RowAction::Repeater => {
                let request = request.to_owned();
                self.new_tab_with(&request, cx);
                self.delivered(REPEATER, "Sent to Repeater", cx);
            }
            RowAction::Comparer => {
                let whole = if response.is_empty() {
                    request
                } else {
                    response
                }
                .to_owned();
                let label = label.into_owned();
                self.load_into_comparer(whole, label, cx);
            }
            RowAction::Decoder => {
                let whole = if response.is_empty() {
                    request
                } else {
                    response
                }
                .to_owned();
                self.load_into_decoder(whole, cx);
            }
            RowAction::Finding => {
                let host = parse_request(request)
                    .map(|parsed| url_host(&parsed.url).to_owned())
                    .unwrap_or_default();
                let source = label.into_owned();
                let mut evidence = Evidence::capture(
                    source.clone(),
                    host.clone(),
                    request.to_owned(),
                    response.to_owned(),
                    crate::logger::now_ms(),
                );
                evidence.source = Some(source);
                self.offer_finding_picker(vec![evidence], host, cx);
            }
            RowAction::Scope => {
                if let Ok(parsed) = parse_request(request) {
                    self.add_host_to_scope(url_host(&parsed.url), cx);
                }
            }
            RowAction::Curl => {
                let request = request.to_owned();
                self.copy_request_as_curl(&request, cx);
            }
            RowAction::Url => {
                if let Ok(parsed) = parse_request(request) {
                    cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(parsed.url));
                    self.notify_user("Copied URL", cx);
                }
            }
        }
    }
    /// The active Repeater tab's request and last response, as evidence for a finding.
    pub(super) fn tab_to_finding(&mut self, cx: &mut Context<Self>) {
        let tab = self.active_tab();
        // A visible response belongs to its sent request, never to the editable draft.
        let response = tab.raw_response.clone();
        let request = if response.is_empty() {
            tab.request.read(cx).text().to_string()
        } else {
            tab.history
                .get(tab.cursor)
                .filter(|sent| sent.response == response)
                .map(|sent| sent.request.clone())
                .unwrap_or_default()
        };
        let parsed = parse_request(&request).ok();
        let host = parsed
            .as_ref()
            .map(|p| url_host(&p.url).to_owned())
            .unwrap_or_default();
        let path = parsed
            .as_ref()
            .map(|p| p.url.as_str())
            .unwrap_or("")
            .split_once("://")
            .and_then(|(_, rest)| rest.find('/').map(|at| rest[at..].to_owned()))
            .unwrap_or_else(|| "/".into());
        let mut evidence = Evidence::capture(
            format!(
                "{} {path}",
                parsed
                    .as_ref()
                    .map(|p| p.method.as_str())
                    .unwrap_or("Response")
            ),
            host.clone(),
            request,
            response,
            crate::logger::now_ms(),
        );
        evidence.source = Some(format!(
            "Repeater · {}",
            self.tab_label(self.repeater.active, cx)
        ));
        self.offer_finding_picker(vec![evidence], host, cx);
    }
}
