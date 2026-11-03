//! The history table: its rows, columns, sorting and cell rendering, shared by the Logger and the
//! Proxy's HTTP history.
use super::logger_view::{ColumnSpec, Which};
use super::message_area::MessageState;
use super::message_host::Host;
use super::search::FindState;
use super::{ResponseView, Workspace};
use super::{format_count, items};
use crate::assets::Icon;
use crate::editor::Editor;
use crate::logger::{Summary, local_clock};
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Hint as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::component::table::{
    Column, ColumnSort, TableDelegate, TableEvent, TableSelection, TableState,
};
use gpui_kit::{
    App, Context, Div, Entity, FocusHandle, IntoElement, ParentElement, SharedString, Stateful,
    Styled, Subscription, Window, div, prelude::*, px,
};

/// Track an index (a stored sort column) across a `from → to` column move so it
/// keeps pointing at the same logical column after the reorder.
pub(super) fn remap_moved_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < to && index > from && index <= to {
        index - 1
    } else if to < from && index >= to && index < from {
        index + 1
    } else {
        index
    }
}
pub(super) fn fixed_columns(columns: &[ColumnSpec]) -> f32 {
    let named: f32 = columns
        .iter()
        .filter(|(key, _, _)| *key != "target")
        .map(|(_, _, width)| *width)
        .sum();
    named + 8.0 * columns.len() as f32
}
pub(super) fn path_default(columns: &[ColumnSpec]) -> f32 {
    columns
        .iter()
        .find(|(key, _, _)| *key == "target")
        .map(|(_, _, width)| *width)
        .unwrap_or(PATH_MIN)
}
pub(super) const PATH_MIN: f32 = 180.0;
/// The filter bar's note beside the item count when several rows are selected.
pub(super) fn selected_words(rows: usize) -> String {
    rust_i18n::t!(
        "ui.label.selected_count",
        p0 = (format_count(rows)).to_string()
    )
    .to_string()
}
pub(super) fn clear_confirmation_words(total: usize, shown: usize) -> (SharedString, SharedString) {
    let question =
        rust_i18n::t!("ui.label.clear_count", p0 = (items(total)).to_string()).to_string();
    let hidden = total.saturating_sub(shown);
    let detail = if hidden == 0 {
        "They are removed from the log file as well. This cannot be undone.".to_string()
    } else {
        rust_i18n::t!(
            "ui.hint.one_log_stands_behind",
            p0 = (items(hidden)).to_string()
        )
        .to_string()
    };
    (question.into(), detail.into())
}
pub(super) fn clear_history_words(total: usize, shown: usize) -> (SharedString, SharedString) {
    let question =
        rust_i18n::t!("ui.label.clear_count", p0 = (items(total)).to_string()).to_string();
    let hidden = total.saturating_sub(shown);
    let also = if hidden == 0 {
        String::new()
    } else {
        rust_i18n::t!("ui.label.clear_hidden", p0 = (items(hidden)).to_string()).to_string()
    };
    let detail = rust_i18n::t!(
        "ui.hint.everything_the_proxy_recorded",
        also = (also).to_string()
    )
    .to_string();
    (question.into(), detail.into())
}
pub struct LogTable {
    which: Which,
    pub(super) rows: Vec<Summary>,
    sort: Option<(usize, ColumnSort)>,
    pub(super) filters: HistoryFilters,
    owner: Option<gpui_kit::WeakEntity<Workspace>>,
    pub(super) path_width: f32,
    order: Vec<ColumnSpec>,
    resized: Vec<Option<f32>>,
    pub(super) reading: Option<(std::ops::Range<usize>, u64)>,
    /// Ids with focus-aware selection, including the kit's single row; a snapshot of `History::marked`.
    pub(super) marked: std::rc::Rc<std::collections::BTreeSet<u64>>,
    /// Modifiers of the click that is about to reach `TableEvent::SelectRow`, if a click caused it.
    click_mods: Option<gpui_kit::Modifiers>,
    selection_focus: Option<FocusHandle>,
}
#[derive(Clone, Copy, Default)]
pub(super) struct HistoryFilters {
    pub(super) query: bool,
    pub(super) scope: bool,
}
impl LogTable {
    fn new(which: Which) -> Self {
        Self {
            which,
            rows: Vec::new(),
            sort: None,
            filters: HistoryFilters::default(),
            owner: None,
            path_width: path_default(which.columns()),
            order: which.columns().to_vec(),
            resized: vec![None; which.columns().len()],
            reading: None,
            marked: Default::default(),
            click_mods: None,
            selection_focus: None,
        }
    }
    /// `marked` without the ids no row shows any more (deleted, or filtered out).
    pub(super) fn surviving(
        &self,
        marked: &std::rc::Rc<std::collections::BTreeSet<u64>>,
    ) -> std::rc::Rc<std::collections::BTreeSet<u64>> {
        if marked.is_empty() {
            return marked.clone();
        }
        let shown: std::collections::HashSet<u64> = self.ids().collect();
        if marked.iter().all(|id| shown.contains(id)) {
            return marked.clone();
        }
        std::rc::Rc::new(
            marked
                .iter()
                .copied()
                .filter(|id| shown.contains(id))
                .collect(),
        )
    }
    pub(super) fn ids(&self) -> impl Iterator<Item = u64> + '_ {
        self.rows.iter().map(|row| row.id)
    }
    pub(super) fn columns(&self) -> &[ColumnSpec] {
        &self.order
    }
    pub(super) fn order_keys(&self) -> Vec<String> {
        self.order
            .iter()
            .map(|(key, _, _)| key.to_string())
            .collect()
    }
    /// Reorder columns to match saved keys; unknown keys are ignored and any
    /// columns the saved order omits (e.g. added in a later version) keep their
    /// default position at the end.
    pub(super) fn apply_order(&mut self, keys: &[String]) {
        if keys.is_empty() {
            return;
        }
        let default = self.which.columns();
        let mut order: Vec<ColumnSpec> = Vec::with_capacity(default.len());
        for key in keys {
            if let Some(column) = default.iter().find(|(candidate, _, _)| candidate == key)
                && !order.iter().any(|(candidate, _, _)| candidate == key)
            {
                order.push(*column);
            }
        }
        for column in default {
            if !order.iter().any(|(candidate, _, _)| *candidate == column.0) {
                order.push(*column);
            }
        }
        self.order = order;
        self.resized = vec![None; self.order.len()];
    }
    pub fn row_id(&self, index: usize) -> Option<u64> {
        self.rows.get(index).map(|row| row.id)
    }
    pub fn index_of(&self, id: u64) -> Option<usize> {
        self.rows.iter().position(|row| row.id == id)
    }
    pub fn len(&self) -> usize {
        self.rows.len()
    }
    pub(super) fn sort(&self) -> (usize, ColumnSort) {
        self.sort.unwrap_or((0, ColumnSort::Descending))
    }
    fn widest_id(&self) -> u64 {
        self.rows.iter().map(|row| row.id).max().unwrap_or(0)
    }
    pub(super) fn reorder(&mut self) {
        let (col_ix, direction) = self.sort();
        match self.columns()[col_ix].0 {
            "status" => self.rows.sort_by_key(|row| row.status.unwrap_or(0)),
            "duration" => self.rows.sort_by_key(|row| row.millis),
            "size" => self.rows.sort_by_key(|row| row.bytes),
            "time" => self.rows.sort_by_key(|row| row.at),
            "method" => self.rows.sort_by(|a, b| a.method.cmp(&b.method)),
            "host" => self.rows.sort_by(|a, b| a.host.cmp(&b.host)),
            "target" => self.rows.sort_by(|a, b| a.target.cmp(&b.target)),
            "mime" => self
                .rows
                .sort_by(|a, b| a.content_type.cmp(&b.content_type)),
            "tool" => self
                .rows
                .sort_by(|a, b| (a.tool.label(), &a.client).cmp(&(b.tool.label(), &b.client))),
            _ => self.rows.sort_by_key(|row| row.id),
        }
        if direction == ColumnSort::Descending {
            self.rows.reverse();
        }
    }
}
pub(super) const FILTER_ERROR_DELAY: std::time::Duration = std::time::Duration::from_millis(600);
pub struct History {
    pub(super) filter: Entity<Editor>,
    pub(super) filter_error: Option<crate::query::ParseError>,
    pub(super) error_visible: bool,
    pub(super) in_scope_only: bool,
    pub(super) pick: usize,
    pub(super) active_expression: String,
    pub(super) active_scope: bool,
    pub(super) review: super::logger_view::review::Store,
    pub(super) error_task: Option<gpui_kit::Task<()>>,
    pub(super) table: Entity<TableState<LogTable>>,
    pub(super) selected: Option<u64>,
    /// Every selected row by request id, in no display order; `selected` is the last one clicked.
    pub(super) marked: std::rc::Rc<std::collections::BTreeSet<u64>>,
    /// Where a Shift range starts.
    pub(super) anchor: Option<u64>,
    /// The rows a row menu acts on, fixed when it opened; empty means just the menu row.
    pub(super) menu_ids: Vec<u64>,
    /// A selection supplied by the owner, whose event echo must not act as a new click.
    pub(super) echo: Option<TableSelection>,
    pub(super) request: Entity<Editor>,
    pub(super) response: Entity<Editor>,
    pub(super) request_view: ResponseView,
    pub(super) response_view: ResponseView,
    pub(super) find: FindState,
    pub(super) resize: Entity<gpui_kit::component::ResizableState>,
    pub(super) stack: Entity<gpui_kit::component::ResizableState>,
    pub(super) split: Entity<gpui_kit::component::ResizableState>,
    pub(super) message: MessageState,
    _subscriptions: Vec<Subscription>,
}
impl History {
    pub(super) fn new(which: Which, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let filter = cx.new(|cx| {
            let mut field = Editor::single_line(cx);
            field.context = "LogFilter";
            field.placeholder = Some(which.placeholder().into());
            field.placeholder_ui_font = true;
            field
        });
        let owner = cx.entity().downgrade();
        let table = cx.new(|cx| {
            let mut delegate = LogTable::new(which);
            delegate.owner = Some(owner);
            TableState::new(delegate, window, cx)
        });
        use gpui_kit::Focusable as _;
        let focus = table.read(cx).focus_handle(cx);
        table.update(cx, |state, _| {
            state.delegate_mut().selection_focus = Some(focus.clone())
        });
        let focus_in = cx.on_focus_in(&focus, window, |_, window, _| window.refresh());
        let focus_out = cx.on_focus_out(&focus, window, |_, _, window, _| window.refresh());
        let activation = cx.observe_window_activation(window, |_, window, _| window.refresh());
        let selection = cx.subscribe(
            &table,
            move |this, table, event: &TableEvent, cx| match event {
                TableEvent::SelectRow(row_ix) => {
                    if this.history(which).echo == Some(TableSelection::Row(*row_ix)) {
                        this.history_mut(which).echo = None;
                        return;
                    }
                    if let Some(id) = table.read(cx).delegate().row_id(*row_ix) {
                        let click =
                            table.update(cx, |state, _| state.delegate_mut().click_mods.take());
                        this.history_row_chosen(which, id, click, cx);
                    }
                }
                TableEvent::ClearSelection => {
                    if this.history(which).echo == Some(TableSelection::None) {
                        this.history_mut(which).echo = None;
                    } else {
                        this.history_selection_cleared(which, cx);
                    }
                }
                TableEvent::ColumnWidthsChanged(widths) => {
                    table.update(cx, |state, _| {
                        let resized = &mut state.delegate_mut().resized;
                        for (slot, width) in resized.iter_mut().zip(widths) {
                            *slot = Some(f32::from(*width));
                        }
                    });
                }
                TableEvent::RightClickedRow(Some(row_ix)) => {
                    if let Some(id) = table.read(cx).delegate().row_id(*row_ix) {
                        this.history_menu_row = Some(id);
                        this.history_row_right_clicked(which, id, cx);
                    }
                }
                TableEvent::MoveColumn(_, _) => {
                    this.persist_column_order(which, cx);
                }
                _ => {}
            },
        );
        let typing = cx.observe(&filter, move |this, _, cx| {
            this.history_mut(which).pick = 0;
            this.refresh_history(which, cx)
        });
        let request = cx.new(|cx| Editor::read_only("", cx).context_menu(false));
        let resize = cx.new(|_| gpui_kit::component::ResizableState::default());
        let stack = cx.new(|_| gpui_kit::component::ResizableState::default());
        let widths = cx.subscribe(
            &resize,
            |this, state, _: &gpui_kit::component::ResizablePanelEvent, cx| {
                this.remember_history_size(&state, super::view::HistorySplit::Width, cx);
            },
        );
        let heights = cx.subscribe(
            &stack,
            |this, state, _: &gpui_kit::component::ResizablePanelEvent, cx| {
                this.remember_history_size(&state, super::view::HistorySplit::Stack, cx);
            },
        );
        let split = cx.new(|_| gpui_kit::component::ResizableState::default());
        let details = cx.subscribe(
            &split,
            |this, state, _: &gpui_kit::component::ResizablePanelEvent, cx| {
                this.remember_history_size(&state, super::view::HistorySplit::Detail, cx);
            },
        );
        let find = FindState::new(cx);
        let finding = cx.observe(&find.query, move |this, _, cx| {
            this.refresh_host_matches(Host::History(which), cx)
        });
        Self {
            filter,
            filter_error: None,
            error_visible: false,
            in_scope_only: false,
            pick: 0,
            active_expression: String::new(),
            active_scope: false,
            review: Default::default(),
            error_task: None,
            table,
            selected: None,
            marked: Default::default(),
            anchor: None,
            menu_ids: Vec::new(),
            echo: None,
            request,
            response: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            request_view: ResponseView::Pretty,
            response_view: ResponseView::Pretty,
            find,
            resize,
            stack,
            split,
            message: MessageState::default(),
            _subscriptions: vec![
                selection, typing, finding, widths, heights, details, focus_in, focus_out,
                activation,
            ],
        }
    }
}
/// How long a new request's row flashes.
pub(super) const NEW_ROW_FLASH_MS: u64 = 700;
impl TableDelegate for LogTable {
    fn columns_count(&self, _: &App) -> usize {
        self.columns().len()
    }
    fn move_column(
        &mut self,
        from: usize,
        to: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        if from == to || from >= self.order.len() || to >= self.order.len() {
            return;
        }
        let column = self.order.remove(from);
        self.order.insert(to, column);
        if from < self.resized.len() {
            let width = self.resized.remove(from);
            self.resized.insert(to.min(self.resized.len()), width);
        }
        if let Some((sorted, direction)) = self.sort {
            self.sort = Some((remap_moved_index(sorted, from, to), direction));
        }
        cx.notify();
    }
    fn render_th(
        &mut self,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let key = self.columns()[col_ix].0;
        let selector = self.which.id(&format!("head-{key}"));
        // Hovering a title draws the edges of its column, where the kit pads each header cell by
        // `HEADER_CELL_PAD`; the text inside truncates by itself, so the lines are not clipped.
        let edge = move || {
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .w(px(1.0))
                .bg(theme.hairline())
        };
        div()
            .id(("column-head", col_ix))
            .test_support()
            .debug_selector(move || selector.to_string())
            .group("column-head")
            .relative()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .when(cell_look(key).numeric, |head| head.justify_end())
            .min_w_0()
            .child(
                edge()
                    .right(px(-HEADER_CELL_PAD))
                    .invisible()
                    .group_hover("column-head", |line| line.visible()),
            )
            .when(col_ix > 0, |head| {
                head.child(
                    edge()
                        .left(px(-HEADER_CELL_PAD))
                        .invisible()
                        .group_hover("column-head", |line| line.visible()),
                )
            })
            .cursor(crate::ui::action_cursor(true))
            .text_size(typography.small)
            .font_weight(gpui_kit::FontWeight::MEDIUM)
            .text_color(if self.sort().0 == col_ix {
                theme.label
            } else {
                theme.secondary
            })
            .gap(ui::space().xxs)
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .child(crate::i18n::text(self.columns()[col_ix].1)),
            )
            .children(match self.sort() {
                (sorted, ColumnSort::Ascending) if sorted == col_ix => {
                    Some(ui::icon(Icon::ArrowUp, ui::ICON_SMALL, theme.label))
                }
                (sorted, ColumnSort::Descending) if sorted == col_ix => {
                    Some(ui::icon(Icon::ArrowDown, ui::ICON_SMALL, theme.label))
                }
                _ => None,
            })
            .on_click(cx.listener(move |state, _, window, cx| {
                let next = next_sort(state.delegate().sort(), col_ix);
                state.delegate_mut().perform_sort(col_ix, next, window, cx);
                state.refresh(cx);
            }))
    }
    fn rows_count(&self, _: &App) -> usize {
        self.rows.len()
    }
    fn column(&self, col_ix: usize, _: &App) -> Column {
        let (key, name, width) = self.columns()[col_ix];
        let default = match key {
            "target" => self.path_width,
            "id" => id_width(self.widest_id()).max(width),
            _ => width,
        };
        let width = self
            .resized
            .get(col_ix)
            .copied()
            .flatten()
            .unwrap_or(default);
        Column::new(key, name)
            .width(px(width))
            .resizable(true)
            .map(|column| {
                if cell_look(key).numeric {
                    column.text_right()
                } else {
                    column
                }
            })
    }
    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) {
        self.sort = match sort {
            ColumnSort::Default => None,
            other => Some((col_ix, other)),
        };
        if self.sort == Some((0, ColumnSort::Descending)) {
            self.sort = None;
        }
        self.reorder();
        let owner = self.owner.clone();
        let which = self.which;
        cx.defer(move |cx| {
            if let Some(owner) = owner {
                owner
                    .update(cx, |this, cx| this.sync_history_selection(which, false, cx))
                    .ok();
            }
        });
    }
    fn render_tr(
        &mut self,
        row_ix: usize,
        window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let id = self.rows.get(row_ix).map(|row| row.id).unwrap_or_default();
        let fill = cx.global::<Theme>().collection_selection(
            self.selection_focus
                .as_ref()
                .is_some_and(|focus| focus.contains_focused(window, cx)),
            window.is_window_active(),
        );
        // Painted as a child so the kit's own hover background cannot replace it.
        let marked = self.marked.contains(&id);
        // A request that has just come in flashes once, so new traffic is easy to spot. Rows that
        // scroll into view later are older than the flash and do not.
        let fresh = !cx.reduce_motion()
            && self.rows.get(row_ix).is_some_and(|row| {
                crate::logger::now_ms().saturating_sub(row.at) < NEW_ROW_FLASH_MS
            });
        let accent = cx.global::<Theme>().accent;
        div()
            .id((self.which.id("row"), id as usize))
            .on_click(cx.listener(|state, event: &gpui_kit::ClickEvent, _, _| {
                state.delegate_mut().click_mods = Some(event.modifiers());
            }))
            .when(marked, |row| {
                row.relative().child(div().absolute().inset_0().bg(fill))
            })
            .when(fresh, |row| {
                row.relative().child(ui::flash_overlay(
                    accent,
                    ("new-row-flash", id as usize),
                    NEW_ROW_FLASH_MS,
                    0.16,
                ))
            })
    }
    fn render_empty(
        &mut self,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let theme = cx.global::<Theme>();
        let typography = &cx.global::<Typography>().clone();
        let (title, detail, glyph) = match (self.filters.query, self.filters.scope) {
            (true, true) => (
                "No records match these filters",
                "Clear the query and turn off In scope to see every record.",
                Icon::Search,
            ),
            (false, true) => (
                "No traffic in Scope",
                "Turn off In scope to see the other records.",
                Icon::Crosshair,
            ),
            (true, false) => (
                "No row matches the filter",
                "Emptying the filter shows every exchange again.",
                Icon::Search,
            ),
            (false, false) => {
                let (title, detail) = self.which.nothing_yet();
                (title, detail, self.which.empty_glyph())
            }
        };
        let owner = self.owner.clone();
        let which = self.which;
        ui::empty_state(title, detail, glyph, theme, typography).when(
            self.filters.query || self.filters.scope,
            |empty| {
                empty.child(
                    ButtonStyle::Bordered
                        .button(
                            which.id("reset-filters"),
                            if self.filters.query {
                                "Clear filters"
                            } else {
                                "Show all records"
                            },
                            None,
                            owner.is_some(),
                            cx,
                        )
                        .debug_selector(move || which.id("reset-filters").to_string())
                        .on_click(move |_, window, cx| {
                            if let Some(owner) = &owner {
                                owner
                                    .update(cx, |this, cx| {
                                        this.reset_history_filters(which, window, cx)
                                    })
                                    .ok();
                            }
                        }),
                )
            },
        )
    }
    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let theme = *cx.global::<Theme>();
        let typography = cx.global::<Typography>().clone();
        let Some(row) = self.rows.get(row_ix) else {
            return div();
        };
        let key = self.columns()[col_ix].0;
        let (text, colour) = cell_content(key, row, &theme);
        let hint = cell_hint(key, row, &text);
        let look = cell_look(key);
        div()
            .size_full()
            .flex()
            .items_center()
            .min_w_0()
            .when(look.numeric, |cell| cell.justify_end())
            // The same size as every other table's cells (WebSockets, Target, Intruder): a table is
            // read across many columns, so it sets its text a size below a list's.
            .text_size(typography.small)
            .text_color(colour)
            .map(|cell| {
                if look.mono {
                    cell.font_family(typography.mono.clone())
                } else {
                    cell.font_family(typography.ui.clone())
                        .font_features(ui::tabular_figures())
                }
            })
            .when(look.tooltip && !hint.is_empty(), |cell| {
                cell.hint(ui::Tooltip::owned(hint))
            })
            .child(div().min_w_0().truncate().child(text))
    }
}
pub(super) fn cell_content(
    key: &str,
    row: &Summary,
    theme: &Theme,
) -> (SharedString, gpui_kit::Rgba) {
    match key {
        "id" => (row.id.to_string().into(), theme.label),
        "time" => (local_clock(row.at).into(), theme.label),
        "tool" => (
            if row.client.is_empty() {
                row.tool.label().into()
            } else {
                format!("{} · {}", row.tool.label(), row.client).into()
            },
            theme.label,
        ),
        "method" => (row.method.clone().into(), theme.label),
        "mime" => match short_type(&row.content_type) {
            Some(short) => (short.into(), theme.label),
            None if row.status.is_some() => (NO_VALUE.into(), theme.tertiary),
            None => (SharedString::default(), theme.label),
        },
        "host" => (row.host.clone().into(), theme.label),
        "target" => (row.target.clone().into(), theme.label),
        "status" if row.cancelled => (crate::i18n::text("Cancelled").into(), theme.label),
        "status" => match (row.failed, row.status) {
            (true, _) => (crate::i18n::text("Failed").into(), theme.label),
            (false, Some(status)) => (status.to_string().into(), theme.label),
            (false, None) => (crate::i18n::text("Sending").into(), theme.tertiary),
        },
        "size" => (
            if row.status.is_some() {
                super::format_bytes(row.bytes).into()
            } else {
                SharedString::default()
            },
            theme.label,
        ),
        "duration" => (
            if row.status.is_some() || row.failed {
                super::format_millis(row.millis as u128).into()
            } else {
                SharedString::default()
            },
            theme.label,
        ),
        _ => (SharedString::default(), theme.label),
    }
}
pub(super) const NO_VALUE: &str = "—";
pub(super) fn cell_hint(key: &str, row: &Summary, text: &SharedString) -> SharedString {
    match key {
        "mime" => row.content_type.clone().into(),
        _ => text.clone(),
    }
}
pub(super) fn short_type(content_type: &str) -> Option<String> {
    let mime = content_type.split(';').next()?.trim().to_ascii_lowercase();
    let (kind, sub) = mime.split_once('/')?;
    let sub = sub.rsplit('+').next().unwrap_or(sub);
    let short = match (kind, sub) {
        (_, "json") => "json",
        (_, "xml") => "xml",
        (_, "html") | (_, "xhtml") => "html",
        (_, "javascript") | (_, "ecmascript") | (_, "x-javascript") => "js",
        ("text", "css") => "css",
        ("text", "plain") => "text",
        ("image", _) => "image",
        ("font", _) => "font",
        ("video", _) => "video",
        ("audio", _) => "audio",
        (_, "x-www-form-urlencoded") | (_, "form-data") => "form",
        (_, "wasm") => "wasm",
        (_, "octet-stream") => "binary",
        _ => sub,
    };
    (!short.is_empty()).then(|| short.to_string())
}
pub(super) fn id_width(widest: u64) -> f32 {
    let digits = widest.max(1).to_string().len() as f32;
    digits * ID_DIGIT_WIDTH + ui::TABLE_CELL_INSET * 2.0 + ID_ARROW_ROOM
}
/// The kit's horizontal padding of a header cell at the table's custom row height.
const HEADER_CELL_PAD: f32 = 8.0;
pub(super) const ID_DIGIT_WIDTH: f32 = 7.0;
pub(super) const ID_ARROW_ROOM: f32 = 14.0;
pub(super) fn next_sort((sorted, direction): (usize, ColumnSort), col_ix: usize) -> ColumnSort {
    match direction {
        _ if sorted != col_ix => ColumnSort::Ascending,
        ColumnSort::Ascending => ColumnSort::Descending,
        _ if col_ix == 0 => ColumnSort::Ascending,
        _ => ColumnSort::Default,
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct CellLook {
    pub(super) numeric: bool,
    pub(super) mono: bool,
    pub(super) tooltip: bool,
}
pub(super) fn cell_look(key: &str) -> CellLook {
    CellLook {
        numeric: matches!(key, "id" | "status" | "duration" | "size"),
        mono: false,
        tooltip: matches!(key, "host" | "target" | "tool" | "mime"),
    }
}
pub(super) fn error_span(source: &str, at: usize) -> Option<std::ops::Range<usize>> {
    let trimmed = source.trim_end().len();
    let at = at.min(source.len());
    let span = if at >= trimmed {
        let start = source[..trimmed]
            .rfind(char::is_whitespace)
            .map(|index| index + 1)
            .unwrap_or(0);
        start..trimmed
    } else {
        let end = source[at..]
            .find(char::is_whitespace)
            .map(|index| at + index)
            .unwrap_or(source.len());
        at..end
    };
    (span.start < span.end).then_some(span)
}
