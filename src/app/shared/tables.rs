use super::*;
use crate::theme::{Theme, Typography};
use crate::ui::{self, Hint as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{Context, SharedString, div, prelude::*, px};

#[derive(Clone)]
pub(super) struct TableNavigation {
    pub(super) focus: gpui_kit::FocusHandle,
    pub(super) scroll: gpui_kit::component::VirtualListScrollHandle,
    headers: Vec<gpui_kit::FocusHandle>,
    _focus_subscriptions: std::rc::Rc<[Subscription]>,
}
pub(super) struct TargetNavigation {
    pub(super) detail: super::sitemap_view::TargetDetail,
    pub(super) hosts: TableNavigation,
    pub(super) endpoints: TableNavigation,
}
impl TableNavigation {
    pub(super) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        let subscriptions = [
            cx.on_focus_in(&focus, window, |_, window, _| window.refresh()),
            cx.on_focus_out(&focus, window, |_, _, window, _| window.refresh()),
            cx.observe_window_activation(window, |_, window, _| window.refresh()),
        ];
        Self {
            focus: focus.tab_stop(true),
            scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            headers: Vec::new(),
            _focus_subscriptions: subscriptions.into(),
        }
    }
}
impl TargetNavigation {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let detail = super::sitemap_view::TargetDetail::new(cx);
        let table = |headers| TableNavigation {
            focus: cx.focus_handle(),
            scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            headers: (0..headers).map(|_| cx.focus_handle()).collect(),
            _focus_subscriptions: Default::default(),
        };
        Self {
            detail,
            hosts: table(0),
            endpoints: table(5),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Column {
    pub key: &'static str,
    pub name: &'static str,
    pub width: Option<f32>,
    pub numeric: bool,
    pub mono: bool,
}
impl Column {
    pub const fn new(key: &'static str, name: &'static str, width: Option<f32>) -> Self {
        Self {
            key,
            name,
            width,
            numeric: false,
            mono: false,
        }
    }
    pub const fn numeric(mut self) -> Self {
        self.numeric = true;
        self
    }
    pub const fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}
/// Rows a table can take: owned, or already shared, so a table that is rebuilt on every repaint
/// from rows that rarely change need not copy them.
pub(super) trait IntoRows {
    fn into_rows(self) -> std::rc::Rc<Vec<Row>>;
}
impl IntoRows for Vec<Row> {
    fn into_rows(self) -> std::rc::Rc<Vec<Row>> {
        std::rc::Rc::new(self)
    }
}
impl IntoRows for std::rc::Rc<Vec<Row>> {
    fn into_rows(self) -> std::rc::Rc<Vec<Row>> {
        self
    }
}
#[derive(Clone)]
pub(super) struct Row {
    pub id: u64,
    pub cells: Vec<SharedString>,
    pub accent: Option<gpui_kit::Rgba>,
    /// The context menu a right-click opens, after picking the row.
    pub menu: Option<super::MenuTarget>,
}
#[allow(clippy::too_many_arguments)]
pub(super) fn table(
    name: &'static str,
    columns: &[Column],
    rows: impl IntoRows,
    selected: Option<u64>,
    pick: impl Fn(&mut Workspace, u64, &mut Context<Workspace>) + Clone + 'static,
    theme: &Theme,
    typography: &Typography,
    cx: &mut Context<Workspace>,
    scroll: &gpui_kit::component::VirtualListScrollHandle,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let head = ui::table_head(theme, typography).children(columns.iter().map(|column| {
        ui::table_cell(column.width, column.numeric).child(
            div()
                .min_w_0()
                .truncate()
                .child(crate::i18n::text(column.name)),
        )
    }));
    assemble(
        name,
        columns,
        rows,
        selected,
        pick,
        theme,
        typography,
        cx,
        head,
        None,
        Some(scroll.clone()),
    )
}
#[allow(clippy::too_many_arguments)]
pub(super) fn table_with_navigation(
    name: &'static str,
    columns: &[Column],
    rows: impl IntoRows,
    selected: Option<u64>,
    pick: impl Fn(&mut Workspace, u64, &mut Context<Workspace>) + Clone + 'static,
    theme: &Theme,
    typography: &Typography,
    cx: &mut Context<Workspace>,
    navigation: Option<TableNavigation>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let head = ui::table_head(theme, typography).children(columns.iter().map(|column| {
        ui::table_cell(column.width, column.numeric).child(
            div()
                .min_w_0()
                .truncate()
                .child(crate::i18n::text(column.name)),
        )
    }));
    assemble(
        name, columns, rows, selected, pick, theme, typography, cx, head, navigation, None,
    )
}
/// Keep the existing dense virtual table, while Kit owns header activation and
/// the caller owns row selection, focus and scrolling.
#[allow(clippy::too_many_arguments)]
pub(super) fn navigable_table(
    name: &'static str,
    columns: &[Column],
    rows: impl IntoRows,
    selected: Option<u64>,
    navigation: &TableNavigation,
    sort: Option<(usize, bool)>,
    on_sort: impl Fn(&mut Workspace, usize, &mut Context<Workspace>) + Clone + 'static,
    pick: impl Fn(&mut Workspace, u64, &mut Context<Workspace>) + Clone + 'static,
    theme: &Theme,
    typography: &Typography,
    cx: &mut Context<Workspace>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let head = ui::table_head(theme, typography).children(columns.iter().enumerate().map(
        |(index, column)| {
            let cell = ui::table_cell(column.width, column.numeric);
            let label = crate::i18n::text(column.name);
            if let Some((active, ascending)) = sort {
                let arrow = if index == active {
                    if ascending { " ↑" } else { " ↓" }
                } else {
                    ""
                };
                let on_sort = on_sort.clone();
                let theme = *theme;
                cell.child(
                    gpui_kit::base::Button::new(SharedString::from(format!(
                        "{name}-sort-head-{index}"
                    )))
                    .debug_selector(move || format!("{name}-sort-head-{index}"))
                    .track_focus(&navigation.headers[index])
                    .accessibility_label(label.clone())
                    .size_full()
                    .min_w_0()
                    .line_height(gpui_kit::relative(1.5))
                    .border_1()
                    .border_color(gpui_kit::transparent_black())
                    .focus_visible(move |style| style.border_color(theme.focus_ring()))
                    .cursor(crate::ui::action_cursor(true))
                    .hover(move |style| style.bg(theme.control_hover))
                    .when(column.numeric, |button| button.justify_end())
                    .when(!column.numeric, |button| button.justify_start())
                    .on_click(cx.listener(move |this, _, _, cx| on_sort(this, index, cx)))
                    .child(
                        div()
                            .debug_selector(move || format!("{name}-sort-label-{index}"))
                            .min_w_0()
                            .truncate()
                            .child(format!("{label}{arrow}")),
                    ),
                )
            } else {
                cell.child(div().min_w_0().truncate().child(label))
            }
        },
    ));
    assemble(
        name,
        columns,
        rows,
        selected,
        pick,
        theme,
        typography,
        cx,
        head,
        Some(navigation.clone()),
        None,
    )
}
#[allow(clippy::too_many_arguments)]
fn assemble(
    name: &'static str,
    columns: &[Column],
    rows: impl IntoRows,
    selected: Option<u64>,
    pick: impl Fn(&mut Workspace, u64, &mut Context<Workspace>) + Clone + 'static,
    theme: &Theme,
    typography: &Typography,
    cx: &mut Context<Workspace>,
    head: gpui_kit::Div,
    navigation: Option<TableNavigation>,
    scroll: Option<gpui_kit::component::VirtualListScrollHandle>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    let theme = *theme;
    let typography = typography.clone();
    let columns: Vec<Column> = columns.to_vec();
    let rows = rows.into_rows();
    let sizes = std::rc::Rc::new(vec![
        gpui_kit::size(px(0.0), px(ui::TABLE_ROW_HEIGHT));
        rows.len()
    ]);
    let row_focus = navigation
        .as_ref()
        .map(|navigation| navigation.focus.clone());
    // Only the visible range is built; every row has the fixed table row height.
    let body = gpui_kit::component::v_virtual_list(
        cx.entity(),
        SharedString::from(format!("{name}-rows")),
        sizes,
        move |_, range, window, cx| {
            range
                .filter_map(|index| rows.get(index).map(|row| (index, row)))
                .map(|(index, row)| {
                    table_row(
                        name,
                        &columns,
                        index,
                        row,
                        selected,
                        &pick,
                        &theme,
                        &typography,
                        cx,
                        row_focus.clone(),
                        window,
                    )
                })
                .collect::<Vec<_>>()
        },
    )
    .track_scroll(
        &navigation
            .as_ref()
            .map(|navigation| navigation.scroll.clone())
            .or(scroll)
            .unwrap_or_else(gpui_kit::component::VirtualListScrollHandle::new),
    );
    let body = if let Some(navigation) = navigation {
        let focus = navigation.focus.clone();
        ui::focusable_list(SharedString::from(format!("{name}-body")), &focus, &theme)
            .test_support()
            .track_focus(&focus)
            .debug_selector(move || format!("{name}-body"))
            .aria_label(crate::i18n::text(match name {
                "site" => "Hosts",
                "socket" => "Connection history",
                "socket-frame" => "Messages",
                _ => "Endpoints",
            }))
            .key_context("ReconList ReconTable")
            .flex_1()
            .min_h_0()
            .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
                window.focus(&focus, cx)
            })
            .child(body)
            .into_any_element()
    } else {
        div().flex_1().min_h_0().child(body).into_any_element()
    };
    div()
        .id(SharedString::from(format!("{name}-table")))
        .debug_selector(move || format!("{name}-table"))
        .flex()
        .flex_col()
        .min_h_0()
        // Rows sit inside the card like the list rows of Resources and Findings, so a selected
        // row never reaches the card's border.
        .px(px(ui::BAND_INSET))
        .child(head)
        .child(body)
}
#[allow(clippy::too_many_arguments)]
fn table_row(
    name: &'static str,
    columns: &[Column],
    index: usize,
    row: &Row,
    selected: Option<u64>,
    pick: &(impl Fn(&mut Workspace, u64, &mut Context<Workspace>) + Clone + 'static),
    theme: &Theme,
    typography: &Typography,
    cx: &mut Context<Workspace>,
    focus: Option<gpui_kit::FocusHandle>,
    window: &Window,
) -> gpui_kit::AnyElement {
    let id = row.id;
    let pick = pick.clone();
    ui::collection_table_row(
        div()
            .id(SharedString::from(format!("{name}-row-{id}")))
            .test_support()
            .debug_selector(move || format!("{name}-row-{index}")),
        selected == Some(id),
        focus.as_ref(),
        window,
        cx,
        theme,
    )
    .w_full()
    .on_click({
        let pick = pick.clone();
        let focus = focus.clone();
        cx.listener(move |this, _, window, cx| {
            if let Some(focus) = &focus {
                window.focus(focus, cx);
            }
            pick(this, id, cx);
        })
    })
    .when_some(row.menu, |element, menu| {
        element.on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, window, cx| {
                cx.stop_propagation();
                if let Some(focus) = &focus {
                    window.focus(focus, cx);
                }
                pick(this, id, cx);
                this.open_context_menu(event.position, menu, cx);
            }),
        )
    })
    .children(
        columns
            .iter()
            .zip(row.cells.iter())
            .enumerate()
            .map(|(at, (column, text))| {
                let color = match (at, row.accent) {
                    (0, Some(accent)) => accent,
                    _ => theme.label,
                };
                ui::table_cell(column.width, column.numeric)
                    .text_size(typography.small)
                    .text_color(color)
                    .map(|cell| {
                        if column.mono {
                            cell.font_family(typography.mono.clone())
                        } else {
                            cell.font_family(typography.ui.clone())
                                .font_features(ui::tabular_figures())
                        }
                    })
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "{name}-cell-{id}-{}",
                                column.key
                            )))
                            .min_w_0()
                            .truncate()
                            .when(column.width.is_none() && !text.is_empty(), |cell| {
                                cell.hint(ui::Tooltip::owned(text.clone()))
                            })
                            .child(text.clone()),
                    )
            }),
    )
    .into_any_element()
}
pub(super) fn titled(title: &'static str, theme: &Theme) -> gpui_kit::Div {
    super::message_area::header_row(title)
        .child(super::message_area::header_title(title, theme))
        .child(div().flex_1().min_w(px(4.0)))
}
