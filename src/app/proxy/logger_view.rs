#[path = "traffic_review.rs"]
pub(super) mod review;
#[path = "traffic_controls.rs"]
mod traffic_controls;
use super::message_area::{
    MIN_CARD_HEIGHT, MessageArea, MessageCard, Place, REQUEST_MIN_WIDTH, RESPONSE_MIN_WIDTH, Split,
    divider_limits,
};
use super::message_host::Host;
use super::{MenuTarget, Pane, Workspace};
use super::{format_count, items};
use crate::assets::Icon;
use crate::editor::Editor;
use crate::logger::{Summary, Tool};
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, ControlSize, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::base::SelectableText;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::table::{ColumnSort, DataTable};
use gpui_kit::component::{Sizable as _, Size, resizable_panel, v_resizable};
use gpui_kit::{
    App, Context, Div, Entity, FocusHandle, IntoElement, ParentElement, SharedString, Stateful,
    Styled, Window, div, prelude::*, px,
};
pub(super) type ColumnSpec = (&'static str, &'static str, f32);
pub(super) use super::log_table::*;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Which {
    Logger,
    Proxy,
}
impl Which {
    pub const ALL: [Which; 2] = [Which::Logger, Which::Proxy];
    pub fn scope(self) -> Option<Tool> {
        match self {
            Which::Logger => None,
            Which::Proxy => Some(Tool::Proxy),
        }
    }
    pub(super) fn columns(self) -> &'static [ColumnSpec] {
        match self {
            Which::Logger => &[
                ("id", "#", 44.0),
                ("method", "Method", 70.0),
                ("status", "Status", 84.0),
                ("tool", "Tool", 108.0),
                ("host", "Host", 190.0),
                ("target", "Path", 380.0),
                ("time", "Time", 112.0),
                ("duration", "Duration", 70.0),
                ("size", "Size", 66.0),
            ],
            Which::Proxy => &[
                ("id", "#", 44.0),
                ("method", "Method", 70.0),
                ("status", "Status", 84.0),
                ("host", "Host", 190.0),
                ("target", "Path", 380.0),
                ("time", "Time", 112.0),
                ("duration", "Duration", 70.0),
                ("size", "Size", 66.0),
                ("mime", "Type", 60.0),
            ],
        }
    }
    pub(super) fn id(self, name: &str) -> SharedString {
        match self {
            Which::Logger => format!("log-{name}"),
            Which::Proxy => format!("proxy-history-{name}"),
        }
        .into()
    }
    pub(super) fn nothing_yet(self) -> (&'static str, &'static str) {
        match self {
            Which::Logger => (
                "Nothing sent yet",
                "Every request this app sends lands here, whoever sent it.",
            ),
            Which::Proxy => (
                "Nothing has come through the proxy yet",
                "Point a browser at the listener and what it loads lands here.",
            ),
        }
    }
    pub(super) fn empty_glyph(self) -> Icon {
        match self {
            Which::Logger => Icon::Log,
            Which::Proxy => Icon::Route,
        }
    }
    pub(super) fn placeholder(self) -> &'static str {
        "Filter requests"
    }
}
impl Workspace {
    pub(super) fn reset_history_filters(
        &mut self,
        which: Which,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.history_mut(which).in_scope_only = false;
        let filter = self.history(which).filter.clone();
        if filter.read(cx).text().is_empty() {
            self.refresh_history(which, cx);
        } else {
            filter.update(cx, |editor, cx| editor.set_text("", cx));
        }
        cx.focus_view(&filter, window);
        cx.notify();
    }

    pub fn export_har(&mut self, cx: &mut Context<Self>) {
        let owned: Vec<(u64, u64, String, String, String)> = self
            .log
            .entries()
            .map(|entry| {
                let scheme = if entry.tls { "https" } else { "http" };
                let url = if entry.target.starts_with("http") {
                    entry.target.clone()
                } else {
                    format!("{scheme}://{}{}", entry.host, entry.target)
                };
                (
                    entry.at,
                    entry.millis,
                    url,
                    entry.request.clone(),
                    entry.response.clone(),
                )
            })
            .collect();
        let text = crate::har::export(owned.iter().map(|(at, millis, url, req, resp)| {
            crate::har::Exchange {
                started_at: *at,
                time_ms: *millis,
                url,
                request: req,
                response: resp,
            }
        }));
        let dir = self
            .current_project
            .dir()
            .or_else(crate::paths::state_dir)
            .unwrap_or_else(std::env::temp_dir);
        let path = dir.join("recon-history.har");
        match crate::paths::write_atomically(&path, &text) {
            Ok(()) => self.notify_user(
                rust_i18n::t!("ui.extra.har_exported", p0 = (path.display()).to_string())
                    .to_string(),
                cx,
            ),
            Err(error) => self.report_failure(
                rust_i18n::t!("ui.extra.har_save_error", error = (error).to_string()).to_string(),
                cx,
            ),
        }
    }
    pub fn confirm_clear_log(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.log.is_empty() {
            return;
        }
        self.confirm_clear = true;
        cx.notify();
    }
    fn render_clear_confirmation(
        &self,
        which: Which,
        theme: &Theme,
        typography: &Typography,
        panel: &FocusHandle,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement> {
        let total = self.scoped_len(which);
        let shown = self.history(which).table.read(cx).delegate().len();
        let (question, detail) = match which {
            Which::Logger => clear_confirmation_words(total, shown),
            Which::Proxy => clear_history_words(total, shown),
        };
        self.render_confirmation(
            self.confirm_clear,
            super::confirm::ConfirmSpec {
                key_context: "ClearLog",
                title: question,
                detail,
                cancel_id: "confirm-cancel",
                cancel_label: "Cancel".into(),
                confirm_id: "confirm-clear",
                confirm_label: "Clear".into(),
                confirm_icon: Some(Icon::Trash),
                destructive: true,
                extra_action: None,
                subject: None,
            },
            theme,
            typography,
            panel,
            std::rc::Rc::new(|this: &mut Self, _, cx| {
                this.confirm_clear = false;
                cx.notify();
            }),
            std::rc::Rc::new(move |this: &mut Self, _, cx| {
                this.confirm_clear = false;
                this.clear_history(which, cx);
            }),
            cx,
        )
    }
    fn point_filter_at(
        &self,
        which: Which,
        span: Option<std::ops::Range<usize>>,
        cx: &mut Context<Self>,
    ) {
        let wanted: Vec<std::ops::Range<usize>> = span.into_iter().collect();
        let editor = self.history(which).filter.clone();
        if editor.read(cx).squiggles == wanted {
            return;
        }
        editor.update(cx, |editor, cx| {
            editor.squiggles = wanted;
            cx.notify();
        });
    }
    fn hide_filter_error(&mut self, which: Which, cx: &mut Context<Self>) {
        self.history_mut(which).error_visible = false;
        self.point_filter_at(which, None, cx);
        cx.notify();
    }
    pub(super) fn filter_completions(
        &self,
        which: Which,
        cx: &App,
    ) -> (std::ops::Range<usize>, Vec<&'static str>) {
        let editor = self.history(which).filter.read(cx);
        let (range, mut found) = crate::query::completions(editor.text(), editor.cursor());
        found.truncate(8);
        (range, found)
    }
    fn completing_history(&self, window: &Window, cx: &App) -> Option<Which> {
        Which::ALL.into_iter().find(|which| {
            self.history(*which)
                .filter
                .read(cx)
                .focus_handle
                .is_focused(window)
                && !self.filter_completions(*which, cx).1.is_empty()
        })
    }
    fn accept_completion_in(&mut self, which: Which, cx: &mut Context<Self>) {
        let (range, found) = self.filter_completions(which, cx);
        let pick = self.history(which).pick.min(found.len().saturating_sub(1));
        if let Some(word) = found.get(pick) {
            self.complete_filter_with(which, range, word, cx);
        }
    }
    pub(super) fn complete_filter_with(
        &mut self,
        which: Which,
        range: std::ops::Range<usize>,
        word: &str,
        cx: &mut Context<Self>,
    ) {
        let field = self.history(which).filter.clone();
        field.update(cx, |editor, cx| {
            let mut text = editor.text().to_string();
            let insert = format!("{word} ");
            text.replace_range(range.clone(), &insert);
            editor.set_text(text, cx);
            editor.move_to(range.start + insert.len(), cx);
        });
        self.history_mut(which).pick = 0;
        cx.notify();
    }
    pub fn next_completion(
        &mut self,
        _: &super::NextCompletion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.completing_history(window, cx) {
            Some(which) => {
                let count = self.filter_completions(which, cx).1.len();
                let view = self.history_mut(which);
                view.pick = (view.pick + 1) % count;
                cx.notify();
            }
            None => cx.propagate(),
        }
    }
    pub fn previous_completion(
        &mut self,
        _: &super::PreviousCompletion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.completing_history(window, cx) {
            Some(which) => {
                let count = self.filter_completions(which, cx).1.len();
                let view = self.history_mut(which);
                view.pick = (view.pick + count - 1) % count;
                cx.notify();
            }
            None => cx.propagate(),
        }
    }
    pub fn accept_completion(
        &mut self,
        _: &super::AcceptCompletion,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.completing_history(window, cx) {
            Some(which) => {
                self.accept_completion_in(which, cx);
                let field = self.history(which).filter.clone();
                field.update(cx, |editor, cx| editor.flush_to_native(window, cx));
            }
            None => cx.propagate(),
        }
    }
    pub(super) fn reveal_filter_error(&mut self, which: Which, cx: &mut Context<Self>) {
        let source = self.history(which).filter.read(cx).text().to_string();
        let Some(at) = self
            .history(which)
            .filter_error
            .as_ref()
            .map(|error| error.at)
        else {
            return;
        };
        let view = self.history_mut(which);
        view.error_visible = true;
        view.error_task = None;
        self.point_filter_at(which, error_span(&source, at), cx);
        cx.notify();
    }
    pub fn check_filter(
        &mut self,
        _: &super::CheckFilter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(which) = self.completing_history(window, cx) {
            self.accept_completion_in(which, cx);
            return;
        }
        for which in Which::ALL {
            if self
                .history(which)
                .filter
                .read(cx)
                .focus_handle
                .is_focused(window)
            {
                self.reveal_filter_error(which, cx);
            }
        }
    }
    pub fn refresh_history(&mut self, which: Which, cx: &mut Context<Self>) {
        self.ensure_traffic_review(cx);
        let source = self.history(which).filter.read(cx).text().to_string();
        // Parse the free input first so diagnostics retain editor-relative offsets.
        let query = match crate::query::Query::parse(&source) {
            Ok(query) => {
                let view = self.history_mut(which);
                view.filter_error = None;
                view.error_visible = false;
                view.error_task = None;
                view.active_expression = source.clone();
                view.active_scope = view.in_scope_only;
                self.point_filter_at(which, None, cx);
                Some(query)
            }
            Err(error) => {
                let changed = self.history(which).filter_error.as_ref() != Some(&error);
                if changed {
                    self.history_mut(which).filter_error = Some(error);
                    self.hide_filter_error(which, cx);
                    let task = cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(FILTER_ERROR_DELAY).await;
                        this.update(&mut *cx, |this, cx| this.reveal_filter_error(which, cx))
                            .ok();
                    });
                    self.history_mut(which).error_task = Some(task);
                }
                None
            }
        };
        if query.is_some() {
            self.remember_traffic_filter(which, &source, cx);
        }
        let scope = which.scope();
        let scope_hosts = &self.settings.scope.hosts;
        let in_scope_only = self.history(which).in_scope_only;
        let rows: Option<Vec<Summary>> = query.as_ref().map(|query| {
            self.log
                .entries()
                .filter(|entry| scope.is_none_or(|tool| entry.tool == tool))
                .filter(|entry| !in_scope_only || crate::scope::in_scope(scope_hosts, &entry.host))
                .filter(|entry| query.matches_in(entry, scope_hosts))
                .map(|entry| entry.summary())
                .collect()
        });
        let filters = query.as_ref().map(|query| HistoryFilters {
            query: !query.is_everything(),
            scope: in_scope_only,
        });
        let view = self.history(which);
        let selected = view.selected;
        let table = view.table.clone();
        let mut kept = view.marked.clone();
        table.update(cx, |state, cx| {
            let before = state.delegate().len();
            let seen = state.visible_range().rows().clone();
            let anchor = match &state.delegate().reading {
                Some((range, id)) if *range == seen => Some(*id),
                _ => state.delegate().row_id(seen.start),
            };
            let delegate = state.delegate_mut();
            if let (Some(rows), Some(filters)) = (rows, filters) {
                delegate.rows = rows;
                delegate.filters = filters;
                delegate.reorder();
                kept = delegate.surviving(&kept);
            }
            state.delegate_mut().marked = kept.clone();
            state.refresh(cx);
            let count = state.delegate().len();
            let (column, direction) = state.delegate().sort();
            let by_arrival = matches!(state.delegate().columns()[column].0, "id" | "time");
            let newest_first = by_arrival && direction == ColumnSort::Descending;
            let at_newest = seen.is_empty()
                || if newest_first {
                    seen.start == 0
                } else {
                    seen.end >= before
                };
            state.delegate_mut().reading = None;
            if at_newest && count > 0 && by_arrival {
                state.scroll_to_row(if newest_first { 0 } else { count - 1 }, cx);
            } else if let Some(id) = anchor.or(selected)
                && let Some(index) = state.delegate().index_of(id)
            {
                state.delegate_mut().reading = Some((seen, id));
                state
                    .vertical_scroll_handle
                    .scroll_to_item_strict(index, gpui_kit::ScrollStrategy::Top);
            }
        });
        self.history_mut(which).marked = kept;
        self.sync_history_selection(which, false, cx);
        cx.notify();
    }
    fn path_column_width(&self, which: Which, window: &Window) -> f32 {
        let sidebar = self.sidebar_width(window);
        let room = f32::from(window.viewport_size().width) - sidebar;
        (room - fixed_columns(which.columns())).max(PATH_MIN)
    }
    pub fn render_history(
        &self,
        which: Which,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let view = self.history(which);
        let path = self.path_column_width(which, window);
        if view.table.read(cx).delegate().path_width != path {
            view.table.update(cx, |state, cx| {
                state.delegate_mut().path_width = path;
                state.refresh(cx);
            });
        }
        let focus = Self::confirmation_focus_state(which.id("clear-focus"), window, cx);
        let (panel, trigger) = Self::confirmation_handles(&focus, cx);
        self.step_confirmation_focus(self.confirm_clear, &focus, window, cx);
        let open = view.selected.and_then(|id| self.log.get(id)).is_some();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .map(|page| {
                let filter =
                    self.render_history_filter_bar(which, &theme, typography, &trigger, window, cx);
                if which == Which::Logger {
                    self.hoist_top_bar(filter.flex_1().min_w_0());
                    page
                } else {
                    // The Proxy's tabs are its top bar; the filter is the first row of the page.
                    page.child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(px(ui::BAND_INSET))
                            .py(ui::space().xs)
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(filter.flex_1().min_w(typography.ui_size * 16.0)),
                    )
                }
            })
            .child(
                div().flex_1().min_h_0().p(px(ui::BAND_INSET)).child(
                    v_resizable(which.id("rows-and-message"))
                        .with_state(&view.split)
                        .with_handle_appearance(ui::message_split_handle(&theme))
                        .child(
                            resizable_panel()
                                .size_range(px(120.0)..px(4000.0))
                                .pb(px(ui::BAND_INSET / 2.0))
                                .child(
                                    ui::work_panel(&theme)
                                        .debug_selector(move || which.id("table-card").to_string())
                                        .key_context("HistoryTable")
                                        .on_action(cx.listener(
                                            move |this, _: &super::HistoryCompareA, _, cx| {
                                                this.history_compare_slot(which, 0, cx);
                                            },
                                        ))
                                        .on_action(cx.listener(
                                            move |this, _: &super::HistoryCompareB, _, cx| {
                                                this.history_compare_slot(which, 1, cx);
                                            },
                                        ))
                                        .size_full()
                                        .flex()
                                        .flex_col()
                                        // Capture, not bubble: the kit table's own context-menu
                                        // trigger stops a right press before it bubbles out, while
                                        // its row still reports which row was pressed.
                                        .capture_any_mouse_down(cx.listener(
                                            move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                                                if event.button != gpui_kit::MouseButton::Right {
                                                    return;
                                                }
                                                this.history_mut(which).menu_ids.clear();
                                                // The kit's (empty) table menu is built in a
                                                // deferred step queued after this one; open ours
                                                // a step later so it is built last and keeps focus.
                                                let position = event.position;
                                                let owner = cx.entity().downgrade();
                                                cx.defer(move |cx| {
                                                    owner
                                                        .update(cx, |this, cx| {
                                                            this.open_context_menu(
                                                                position,
                                                                MenuTarget::History(which),
                                                                cx,
                                                            )
                                                        })
                                                        .ok();
                                                });
                                            },
                                        ))
                                        // Before anything is recorded the column headings label
                                        // nothing, so the card holds only the empty state.
                                        .map(|card| {
                                            if self.scoped_len(which) == 0 {
                                                let (title, detail) = which.nothing_yet();
                                                card.child(
                                                    ui::empty_state(
                                                        title,
                                                        detail,
                                                        which.empty_glyph(),
                                                        &theme,
                                                        typography,
                                                    )
                                                    .debug_selector(move || {
                                                        which.id("empty").to_string()
                                                    }),
                                                )
                                            } else {
                                                // Inset like the other lists, so a selected row stays
                                                // inside the card.
                                                card.child(
                                                    div()
                                                        .flex_1()
                                                        .min_h_0()
                                                        .px(px(ui::BAND_INSET))
                                                        .child(
                                                            DataTable::new(&view.table)
                                                                .with_size(Size::Size(px(
                                                                    ui::TABLE_ROW_HEIGHT,
                                                                )))
                                                                .stripe(false)
                                                                .bordered(false),
                                                        ),
                                                )
                                            }
                                        }),
                                ),
                        )
                        .child(
                            resizable_panel()
                                .pt(px(ui::BAND_INSET / 2.0))
                                .size(px(self
                                    .settings
                                    .window
                                    .history_detail_height
                                    .unwrap_or(DETAIL_HEIGHT)))
                                .size_range(px(120.0)..px(4000.0))
                                .visible(open)
                                .child(
                                    self.render_history_message(
                                        which, &theme, typography, window, cx,
                                    ),
                                ),
                        ),
                ),
            )
            .children(self.render_clear_confirmation(which, &theme, typography, &panel, cx))
            .into_any_element()
    }
    pub(super) fn scoped_len(&self, which: Which) -> usize {
        match which.scope() {
            None => self.log.len(),
            Some(tool) => self
                .log
                .entries()
                .filter(|entry| entry.tool == tool)
                .count(),
        }
    }
    fn render_history_filter_bar(
        &self,
        which: Which,
        theme: &Theme,
        typography: &Typography,
        trigger: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = *theme;
        let view = self.history(which);
        let focused = view.filter.read(cx).focus_handle.is_focused(window);
        let typed = !view.filter.read(cx).text().is_empty();
        let scoped = view.in_scope_only;
        let shown = view.table.read(cx).delegate().len();
        let total = self.scoped_len(which);
        let anything = !self.log.is_empty();
        let room = f32::from(window.viewport_size().width) - self.sidebar_width(window);
        let compact = room < f32::from(typography.ui_size) * 48.0;
        let count: SharedString = if shown == total {
            items(total).into()
        } else {
            rust_i18n::t!(
                "ui.extra.filter_position",
                p0 = (format_count(shown)).to_string(),
                p1 = (format_count(total)).to_string()
            )
            .to_string()
            .into()
        };
        let picked = view.marked.len();
        let (completion_range, completions) = if focused {
            self.filter_completions(which, cx)
        } else {
            (0..0, Vec::new())
        };
        let completion_list = (!completions.is_empty()).then(|| {
            let pick = view.pick.min(completions.len() - 1);
            let mut list = ui::menu_card(&theme, typography)
                .w(px(220.0))
                .debug_selector(move || which.id("filter-completions").to_string());
            for (index, word) in completions.iter().copied().enumerate() {
                let range = completion_range.clone();
                list = list.child(
                    ui::menu_item(
                        (which.id("filter-completion"), index),
                        ui::MenuRow {
                            label: word.into(),
                            shortcut: None,
                            enabled: true,
                            highlighted: index == pick,
                            mono: true,
                            danger: false,
                        },
                        &theme,
                        typography,
                    )
                    .on_mouse_down(
                        gpui_kit::MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.complete_filter_with(which, range.clone(), word, cx);
                        }),
                    ),
                );
            }
            list
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(ui::space().xs)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        ui::soft_field(focused, &theme)
                            .rounded(theme.radius_full())
                            .id(which.id("filter-field"))
                            .test_support()
                            .debug_selector(move || which.id("filter-field").to_string())
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .gap(ui::space().xs)
                            .when_some(completion_list, |field, list| {
                                field.child(gpui_kit::deferred(
                                    div()
                                        .absolute()
                                        .top(px(ui::ControlSize::Medium.height() + 4.0))
                                        .left_0()
                                        .child(list),
                                ))
                            })
                            .child(div().flex_1().min_w_0().h_full().child(view.filter.clone()))
                            .when(typed, |field| {
                                field.child(
                                    ui::micro_button(which.id("filter-clear"), Icon::Close, &theme)
                                        .named("Clear filter", Some("⎋"))
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            let field = this.history(which).filter.clone();
                                            field.update(cx, |editor, cx| editor.set_text("", cx));
                                            cx.focus_view(&field, window);
                                        })),
                                )
                            })
                            .child(self.render_httpql_help(which, &theme, typography)),
                    )
                    .child(
                        div()
                            .flex_none()
                            .min_w(px(62.0))
                            .flex()
                            .gap(ui::space().xs)
                            .whitespace_nowrap()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(count)
                            .when(picked > 1, |counts| {
                                counts.child(
                                    div()
                                        .id(which.id("selected-count"))
                                        .test_support()
                                        .text_color(theme.tertiary)
                                        .child(selected_words(picked)),
                                )
                            }),
                    )
                    .child(
                        if compact {
                            ui::toggle_button(
                                which.id("scope-only"),
                                Icon::Crosshair,
                                scoped,
                                &theme,
                            )
                        } else {
                            ui::toggle(
                                which.id("scope-only"),
                                "In scope",
                                Some(Icon::Crosshair),
                                scoped,
                                ControlSize::Medium,
                                &theme,
                                typography,
                                cx,
                            )
                        }
                        .named("Show only in-scope traffic", None)
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.toggle_in_scope_only(which, cx)),
                        ),
                    )
                    .when(compact && which == Which::Logger, |row| {
                        let target = MenuTarget::HistoryActions(which);
                        let focus = trigger.clone().tab_stop(true);
                        row.child(
                            div()
                                .relative()
                                .child(
                                    ui::icon_button(
                                        which.id("actions"),
                                        Icon::Ellipsis,
                                        self.menu_is_open(target),
                                        &theme,
                                    )
                                    .track_focus(&focus)
                                    .debug_selector(move || which.id("actions").to_string())
                                    .named("More actions", None)
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            window.focus(&focus, cx);
                                            this.open_anchored_menu(
                                                gpui_kit::point(px(0.0), px(0.0)),
                                                target,
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(ui::anchor_probe(self.menu_anchor(target))),
                        )
                    })
                    .when(!compact && which == Which::Logger, |row| {
                        row.child(ui::divider(&theme))
                    })
                    .when(!compact && which == Which::Logger, |row| {
                        row.child(
                            ButtonStyle::Ghost
                                .button(
                                    which.id("export-har"),
                                    "Export HAR",
                                    Some(Icon::ArrowUp),
                                    anything,
                                    cx,
                                )
                                .when(anything, |button| {
                                    button
                                        .on_click(cx.listener(|this, _, _, cx| this.export_har(cx)))
                                }),
                        )
                    })
                    .when(!compact && which == Which::Logger, |row| {
                        row.child(
                            div().flex_none().track_focus(trigger).tab_group().child(
                                ButtonStyle::GhostDanger
                                    .button(
                                        which.id("clear"),
                                        "Clear",
                                        Some(Icon::Trash),
                                        anything,
                                        cx,
                                    )
                                    .when(anything, |button| {
                                        button.on_click(cx.listener(|this, _, window, cx| {
                                            this.confirm_clear_log(window, cx)
                                        }))
                                    }),
                            ),
                        )
                    }),
            )
    }
    fn render_httpql_help(
        &self,
        which: Which,
        theme: &Theme,
        typography: &Typography,
    ) -> impl IntoElement {
        let theme = *theme;
        let typography = typography.clone();
        let trigger = ui::micro_button(which.id("filter-help"), Icon::Help, &theme)
            .named("HTTPQL fields and operators", None);
        Popover::new(which.id("filter-help-popover"))
            .rounded(theme.radius_surface)
            .anchor(gpui_kit::Anchor::TopRight)
            .w(px(460.0))
            .offset(px(4.0))
            .trigger(trigger)
            .content(move |_, window, cx| httpql_help_scroll(&theme, &typography, window, cx))
    }
    pub(super) fn history_message_room(
        &self,
        which: Which,
        window: &Window,
        cx: &App,
    ) -> (f32, f32) {
        let sidebar = self.sidebar_width(window);
        let width = f32::from(window.viewport_size().width) - sidebar;
        let detail = self
            .history(which)
            .split
            .read(cx)
            .sizes()
            .get(1)
            .map(|size| f32::from(*size))
            .unwrap_or(DETAIL_HEIGHT);
        (width, detail)
    }
    #[allow(clippy::too_many_arguments)]
    fn history_card(
        &self,
        which: Which,
        pane: Pane,
        body: gpui_kit::AnyElement,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> MessageCard {
        let theme = *theme;
        let mut card = self.message_pane_card(
            Host::History(which),
            pane,
            body,
            &theme,
            typography,
            window,
            cx,
        );
        if pane == Pane::Response {
            card.close = Some(
                ui::icon_button(which.id("close-row"), Icon::Close, false, &theme)
                    .debug_selector(move || which.id("close-row").to_string())
                    .named("Close this exchange", None)
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.deselect_history_row(which, cx)),
                    )
                    .into_any_element(),
            );
        }
        card
    }
    fn render_history_message(
        &self,
        which: Which,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let view = self.history(which);
        let Some(entry) = view.selected.and_then(|id| self.log.get(id)) else {
            return ui::empty_state(
                "This exchange has gone",
                "The log window rolled past it while it was open.",
                Icon::Close,
                &theme,
                typography,
            )
            .into_any_element();
        };
        let dropped = entry.response_dropped;
        let error = entry.error.clone();
        let response_body = if error == "Cancelled" {
            ui::empty_state(
                "Request cancelled",
                "Stopped before a response arrived.",
                Icon::Stop,
                &theme,
                typography,
            )
            .into_any_element()
        } else if !error.is_empty() {
            ui::error_state(
                "Request failed",
                SharedString::from(error),
                Icon::Close,
                &theme,
                typography,
            )
            .into_any_element()
        } else if dropped {
            ui::empty_state(
                "Response not restored",
                "It was too large to keep between launches. Send this to the \
                 Repeater to get one.",
                Icon::Clock,
                &theme,
                typography,
            )
            .into_any_element()
        } else if entry.response.is_empty() {
            ui::empty_state(
                "No response yet",
                "No response has been recorded for this request.",
                Icon::Clock,
                &theme,
                typography,
            )
            .debug_selector(move || which.id("no-response").to_string())
            .into_any_element()
        } else {
            view.response.clone().into_any_element()
        };
        let (width, height) = self.history_message_room(which, window, cx);
        let (request_floor, request_ceiling) =
            divider_limits(width, REQUEST_MIN_WIDTH, RESPONSE_MIN_WIDTH);
        let (rows_floor, rows_ceiling) = divider_limits(height, MIN_CARD_HEIGHT, MIN_CARD_HEIGHT);
        let request_body = self
            .history_pane_body(which, Pane::Request, view.request.clone(), cx)
            .into_any_element();
        let response_body = self
            .history_pane_body(which, Pane::Response, response_body, cx)
            .into_any_element();
        let area = MessageArea {
            width,
            place: Place::History(which),
            request: self.history_card(
                which,
                Pane::Request,
                request_body,
                &theme,
                typography,
                window,
                cx,
            ),
            response: self.history_card(
                which,
                Pane::Response,
                response_body,
                &theme,
                typography,
                window,
                cx,
            ),
            columns: Split {
                state: view.resize.clone(),
                size: self
                    .settings
                    .window
                    .history_request_size
                    .unwrap_or_else(|| self.log_request_width(window))
                    .clamp(request_floor, request_ceiling),
                range: request_floor..request_ceiling,
                rest_min: RESPONSE_MIN_WIDTH,
            },
            rows: Split {
                state: view.stack.clone(),
                size: self
                    .settings
                    .window
                    .history_request_height
                    .unwrap_or(height / 2.0)
                    .clamp(rows_floor, rows_ceiling),
                range: rows_floor..rows_ceiling,
                rest_min: MIN_CARD_HEIGHT,
            },
        };
        self.render_message_area(area, &theme, typography, cx)
            .into_any_element()
    }
    fn history_pane_body(
        &self,
        which: Which,
        pane: Pane,
        body: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .debug_selector(move || {
                which
                    .id(if pane == Pane::Request {
                        "request-body"
                    } else {
                        "response-body"
                    })
                    .to_string()
            })
            .size_full()
            .child(body)
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let selected = this.history(which).selected;
                    this.history_mut(which).menu_ids.clear();
                    this.open_context_menu(
                        event.position,
                        MenuTarget::HistoryPane(which, pane),
                        cx,
                    );
                    this.history_menu_row = selected;
                }),
            )
    }
    /// The filter's parse problem for the history on screen, once its delay has passed. The
    /// status bar shows it, so the filter row never changes height as the query is typed.
    pub(super) fn filter_complaint(&self, cx: &App) -> Option<SharedString> {
        let view = self.history(self.history_on_screen()?);
        let error = view.filter_error.as_ref().filter(|_| view.error_visible)?;
        let source = view.filter.read(cx).text().to_string();
        let column = source[..error.at.min(source.len())].chars().count() + 1;
        Some(
            rust_i18n::t!(
                "ui.extra.column_value",
                column = column.to_string(),
                p0 = error.message.to_string()
            )
            .to_string()
            .into(),
        )
    }
    pub(super) fn history_on_screen(&self) -> Option<Which> {
        match self.current_history()? {
            Which::Proxy if self.proxy.proxy_body != super::ProxyBody::History => None,
            which => Some(which),
        }
    }
    pub(super) fn history_editor(&self, which: Which, pane: Pane) -> Entity<Editor> {
        let view = self.history(which);
        match pane {
            Pane::Request => view.request.clone(),
            Pane::Response => view.response.clone(),
        }
    }
}
const DETAIL_HEIGHT: f32 = 360.0;
pub(super) fn help_viewport_height(window: &Window) -> gpui_kit::Pixels {
    // Kit's Popup positioner reserves 8px at each window edge, and Popover
    // applies p_3 (0.75rem) on each surface edge. Bound the inner viewport
    // before positioning so the complete padded surface can fit that margin.
    // Its ring extends 1px outside the surface; Positioner rounds its final
    // offset, which can shift painted bounds by another 0.5px on each edge.
    (window.viewport_size().height - px((8.0 + 1.0 + 0.5) * 2.0) - window.rem_size() * 1.5)
        .max(px(0.0))
}

pub(super) fn httpql_help_scroll(
    theme: &Theme,
    typography: &Typography,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::base::ObservedElement<Stateful<Div>> {
    let scroll = window
        .use_keyed_state("httpql-help-scroll", cx, |_, _| {
            gpui_kit::ScrollHandle::default()
        })
        .read(cx)
        .clone();
    div()
        .id("httpql-help-viewport")
        .test_support()
        .debug_selector(|| "httpql-help-viewport".into())
        .w_full()
        .flex()
        .flex_col()
        .max_h(help_viewport_height(window))
        .overflow_y_scroll()
        .track_scroll(&scroll)
        .vertical_scrollbar(&scroll)
        .child(httpql_help(theme, typography))
}

pub(super) fn httpql_help(theme: &Theme, typography: &Typography) -> Div {
    let theme = *theme;
    let mono = typography.mono.clone();
    let small = typography.small;
    // Keep cross-block copies in reading order, including headings and prose.
    let heading = move |id: &'static str, order: u64, text: &'static str| {
        div()
            .text_size(small)
            .font_weight(gpui_kit::FontWeight::SEMIBOLD)
            .text_color(theme.secondary)
            .child(SelectableText::new(id, crate::i18n::text(text)).document_order(order))
    };
    let code = {
        let mono = mono.clone();
        move |id: &'static str, order: u64, text: &'static str| {
            div()
                .id(id)
                .test_support()
                .font_family(mono.clone())
                .text_size(small)
                .text_color(theme.label)
                .child(SelectableText::new(id, crate::i18n::text(text)).document_order(order))
        }
    };
    let note = move |id: &'static str, order: u64, text: &'static str| {
        div()
            .id(id)
            .test_support()
            .text_size(small)
            .text_color(theme.tertiary)
            .child(SelectableText::new(id, crate::i18n::text(text)).document_order(order))
    };
    div()
        .w_full()
        .flex_none()
        .flex()
        .flex_col()
        .gap(ui::space().sm)
        .child(
            div()
                .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                .text_color(theme.label)
                .child(SelectableText::new("httpql-title", "HTTPQL")),
        )
        .child(heading("httpql-examples-heading", 1, "Examples"))
        .child(code(
            "httpql-example-grouping",
            2,
            "req.method eq \"POST\" AND (resp.code gte 400 OR req.body cont \"admin\")",
        ))
        .child(code(
            "httpql-example-header",
            3,
            "req.header[\"Authorization\"] cont Bearer AND source.tool eq mcp",
        ))
        .child(code(
            "httpql-example-response",
            4,
            "resp.roundtrip gt 2000 OR resp.failed eq true",
        ))
        .child(heading("httpql-fields-heading", 5, "Fields"))
        .child(code(
            "httpql-request-fields",
            6,
            "req.method  req.host  req.path  req.query  req.ext  req.len  \
             req.body  req.raw  req.header  req.header[\"name\"]  req.created_at",
        ))
        .child(code(
            "httpql-response-fields",
            7,
            "resp.code  resp.len  resp.body  resp.raw  resp.header  \
             resp.header[\"name\"]  resp.roundtrip  resp.failed  resp.error",
        ))
        .child(code(
            "httpql-source-fields",
            8,
            "source.tool  source.client  row.id",
        ))
        .child(heading("httpql-operators-heading", 9, "Operators"))
        .child(code(
            "httpql-operators",
            10,
            "eq  ne  cont  ncont  like  nlike  regex  nregex  gt  gte  lt  lte",
        ))
        .child(note(
            "httpql-combining-note",
            11,
            "Combine with AND and OR — AND binds tighter — and group with \
             parentheses. Both of Caido's spellings parse: req.method eq POST and \
             req.method.eq:\"POST\".",
        ))
        .child(note(
            "httpql-search-note",
            12,
            "A bare string with no field is still the substring search this box \
             has always done.",
        ))
}
