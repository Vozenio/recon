use super::message_area::{
    CARD_MIN_WIDTH, MIN_CARD_HEIGHT, MessageArea, MessageState, Place, Split, SplitHold,
    divider_limits, drawn_layout,
};
use super::message_host::Host;
use super::search::FindState;
use super::tables::{self, Column, Row};
use super::{Icon, LOGGER, Pane, ResponseView, Which, Workspace};
use crate::editor::Editor;
use crate::ui::{ButtonStyle, Named as _};
use gpui_kit::component::{ResizableState, h_resizable, resizable_panel, v_resizable};
use gpui_kit::{AnyElement, Entity, Subscription, Window};

/// Exchange id, log revision, request view and response view that the detail editors show.
type ShownKey = (u64, u64, &'static str, &'static str);
pub(super) struct TargetDetail {
    pub(super) request: Entity<Editor>,
    pub(super) response: Entity<Editor>,
    pub(super) request_view: ResponseView,
    pub(super) response_view: ResponseView,
    pub(super) find: FindState,
    pub(super) message: MessageState,
    pub(super) selected: Option<u64>,
    pub(super) host_search: Entity<Editor>,
    hosts: Entity<ResizableState>,
    list: Entity<ResizableState>,
    columns: Entity<ResizableState>,
    rows: Entity<ResizableState>,
    columns_hold: SplitHold,
    rows_hold: SplitHold,
    room: std::rc::Rc<std::cell::Cell<Option<(f32, f32)>>>,
    /// What the detail editors currently show, with the ids of the exchanges that share its endpoint.
    shown: std::cell::RefCell<(Option<ShownKey>, Vec<u64>)>,
    _subscriptions: Vec<Subscription>,
}
impl TargetDetail {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let find = FindState::new(cx);
        let typing = cx.observe(&find.query, |this, _, cx| {
            this.refresh_host_matches(Host::Target, cx)
        });
        let hosts = cx.new(|_| ResizableState::default());
        let list = cx.new(|_| ResizableState::default());
        let remember_hosts =
            Workspace::remember_split(&hosts, 0, 120.0, |window| &mut window.target_host_width, cx);
        let remember_list = Workspace::remember_split(
            &list,
            0,
            96.0,
            |window| &mut window.target_endpoint_height,
            cx,
        );
        Self {
            request: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            response: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            request_view: ResponseView::Raw,
            response_view: ResponseView::Pretty,
            find,
            message: MessageState::default(),
            selected: None,
            host_search: cx.new(|cx| {
                Editor::single_line(cx)
                    .ui_font(true)
                    .placeholder("Search hosts")
            }),
            hosts,
            list,
            columns: cx.new(|_| ResizableState::default()),
            rows: cx.new(|_| ResizableState::default()),
            columns_hold: SplitHold::default(),
            rows_hold: SplitHold::default(),
            room: Default::default(),
            shown: Default::default(),
            _subscriptions: vec![typing, remember_hosts, remember_list],
        }
    }
    pub(super) fn clear(&mut self, cx: &mut Context<Workspace>) {
        self.selected = None;
        self.find.open = false;
        self.find.key = None;
        self.room.set(None);
        for editor in [&self.request, &self.response] {
            editor.update(cx, |editor, cx| editor.set_text("", cx));
        }
    }
}

use crate::theme::{Theme, Typography};
use crate::ui::{self};
use gpui_kit::{Context, div, prelude::*, px};

#[derive(Clone, Copy)]
enum TargetPart {
    Hosts,
    Endpoints,
}
#[derive(Clone, Copy)]
enum TableMove {
    By(isize),
    Page(isize),
    First,
    Last,
}

const SITE_COLUMNS: [Column; 2] = [
    Column::new("origin", "Host", None),
    Column::new("endpoints", "Endpoints", Some(84.0)).numeric(),
];
const ENDPOINT_COLUMNS: [Column; 5] = [
    Column::new("method", "Method", Some(72.0)),
    Column::new("path", "Path", None),
    Column::new("status", "Status", Some(64.0)).numeric(),
    Column::new("type", "Type", Some(72.0)),
    Column::new("length", "Length", Some(80.0)).numeric(),
];

fn endpoint_columns(room: f32, ui_size: gpui_kit::Pixels) -> Vec<Column> {
    let scale = f32::from(ui_size) / 13.0;
    let mut columns = ENDPOINT_COLUMNS.to_vec();
    // Method and Path identify the endpoint. Keep enough room to distinguish
    // paths before retaining the trailing metadata, which remains in detail.
    while columns.len() > 2 {
        let fixed: f32 = columns.iter().filter_map(|column| column.width).sum();
        if room >= (fixed + 180.0) * scale {
            break;
        }
        columns.pop();
    }
    for column in &mut columns {
        column.width = column.width.map(|width| width * scale);
    }
    columns
}

fn flatten(node: &crate::sitemap::Node, out: &mut Vec<crate::sitemap::Endpoint>) {
    out.extend(node.endpoints.iter().cloned());
    for child in &node.children {
        flatten(child, out);
    }
}

impl Workspace {
    fn sites(&self) -> std::rc::Rc<Vec<crate::sitemap::Site>> {
        let revision = self.log.revision();
        if let Some((cached, sites)) = &*self.proxy.site_cache.borrow()
            && *cached == revision
        {
            return sites.clone();
        }
        let visits: Vec<crate::sitemap::Visit> = self
            .log
            .entries()
            .filter(|entry| !entry.host.is_empty())
            .map(|entry| {
                let target = crate::net::Target::from_url(&format!(
                    "{}{}",
                    if entry.tls { "https://" } else { "http://" },
                    entry.host
                ));
                crate::sitemap::Visit {
                    host: entry.host.clone(),
                    port: target.port,
                    tls: entry.tls,
                    method: &entry.method,
                    path: &entry.target,
                    status: entry.status,
                    bytes: entry.bytes,
                    content_type: &entry.content_type,
                }
            })
            .collect();
        let sites = std::rc::Rc::new(crate::sitemap::build(visits));
        *self.proxy.site_cache.borrow_mut() = Some((revision, sites.clone()));
        sites
    }
    pub(super) fn render_target(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let mut tabs = ui::segmented_track(theme);
        for (index, label) in ["Site map", "Scope"].into_iter().enumerate() {
            tabs = tabs.child(
                ui::segment(
                    ("target-view", index),
                    label,
                    self.target_scope_open == (index == 1),
                    theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.target_scope_open = index == 1;
                    cx.notify();
                })),
            );
        }
        let body = if self.target_scope_open {
            // The settings group is a white card like every other on the page's plane, so it keeps
            // the page's own inset instead of stepping out to the window edge.
            div()
                .id("project-scope-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(
                    div()
                        .w_full()
                        .max_w(px(760.0))
                        .mx_auto()
                        .p(ui::space().lg)
                        .child(self.render_scope_settings(theme, typography, window, cx)),
                )
                .into_any_element()
        } else {
            self.render_sitemap(theme, typography, window, cx)
        };
        self.hoist_top_bar(
            ui::action_bar(theme)
                .debug_selector(|| "page-navigation".into())
                .child(tabs)
                .child(ui::toolbar_spacer()),
        );
        ui::page()
            .debug_selector(|| "target".into())
            .child(div().flex().flex_col().flex_1().min_h_0().child(body))
            .into_any_element()
    }
    pub(super) fn render_sitemap(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let all_sites = self.sites();
        let query = self
            .target_tables
            .detail
            .host_search
            .read(cx)
            .text()
            .trim()
            .to_lowercase();
        let sites: Vec<&crate::sitemap::Site> = all_sites
            .iter()
            .filter(|site| query.is_empty() || site.host.to_lowercase().contains(&query))
            .collect();
        let any_traffic = !sites.is_empty() || !query.is_empty();
        if !any_traffic {
            return ui::work_panel(&theme)
                .flex_1()
                .min_h_0()
                .child(ui::empty_state(
                    "No traffic yet",
                    "Send requests or run the proxy, and the hosts and paths seen appear here.",
                    Icon::Globe,
                    &theme,
                    typography,
                ))
                .into_any_element();
        }
        let selected = self
            .proxy
            .sitemap_selected
            .clone()
            .filter(|origin| sites.iter().any(|s| &s.origin == origin))
            .or_else(|| sites.first().map(|s| s.origin.clone()));
        let rows: Vec<Row> = sites
            .iter()
            .map(|site| Row {
                id: fxhash(&site.origin),
                cells: vec![site.host.clone().into(), site.endpoints.to_string().into()],
                accent: None,
                menu: Some(super::MenuTarget::TargetHost),
            })
            .collect();
        let selected_id = selected.as_deref().map(fxhash);
        let site = selected
            .as_ref()
            .and_then(|origin| sites.iter().find(|s| &s.origin == origin));
        let host = site.map(|s| s.host.clone()).unwrap_or_default();
        let origins: Vec<String> = sites.iter().map(|s| s.origin.clone()).collect();
        let site_columns: Vec<Column> = SITE_COLUMNS
            .iter()
            .cloned()
            .map(|mut column| {
                column.width = column
                    .width
                    .map(|width| width * f32::from(typography.ui_size) / 13.0);
                column
            })
            .collect();
        let list = ui::work_panel(&theme)
            .flex_none()
            .min_w_0()
            .size_full()
            .child(tables::titled("Hosts", &theme))
            .child(
                div()
                    .flex_none()
                    .px(px(ui::BAND_INSET))
                    .pb(ui::space().sm)
                    .child(
                        ui::collection_search(
                            self.target_tables
                                .detail
                                .host_search
                                .read(cx)
                                .focus_handle
                                .is_focused(window),
                            self.target_tables.detail.host_search.clone(),
                            &theme,
                        )
                        .debug_selector(|| "target-host-search".into()),
                    ),
            )
            .child(
                tables::navigable_table(
                    "site",
                    &site_columns,
                    rows,
                    selected_id,
                    &self.target_tables.hosts,
                    None,
                    |_, _, _| {},
                    move |this, id, cx| {
                        if let Some(origin) = origins.iter().find(|o| fxhash(o) == id) {
                            this.proxy.sitemap_selected = Some(origin.clone());
                            this.proxy.sitemap_endpoint_selected = None;
                            this.target_tables.detail.clear(cx);
                            this.target_tables
                                .endpoints
                                .scroll
                                .set_offset(gpui_kit::Point::default());
                            cx.notify();
                        }
                    },
                    &theme,
                    typography,
                    cx,
                )
                .flex_1()
                .map(|table| target_keys(table, TargetPart::Hosts, cx)),
            );
        let mut flat = Vec::new();
        if let Some(site) = site {
            flatten(&site.root, &mut flat);
        }
        let (sort_col, sort_asc) = self.proxy.sitemap_sort;
        sort_endpoints(&mut flat, sort_col, sort_asc);
        let endpoint_selected = self.proxy.sitemap_endpoint_selected;
        let lookup: Vec<(u64, String, String)> = flat
            .iter()
            .map(|endpoint| {
                (
                    fxhash(&format!("{} {}", endpoint.method, endpoint.path)),
                    endpoint.method.clone(),
                    endpoint.path.clone(),
                )
            })
            .collect();
        let endpoint_rows: Vec<Row> = flat
            .iter()
            .zip(&lookup)
            .map(|(endpoint, (id, _, _))| Row {
                id: *id,
                cells: vec![
                    endpoint.method.clone().into(),
                    endpoint.path.clone().into(),
                    endpoint
                        .status
                        .map(|code| code.to_string())
                        .unwrap_or_else(|| "—".into())
                        .into(),
                    super::logger_view::short_type(&endpoint.content_type)
                        .unwrap_or_default()
                        .into(),
                    if endpoint.bytes > 0 {
                        super::format_bytes(endpoint.bytes).into()
                    } else {
                        "—".into()
                    },
                ],
                accent: None,
                menu: Some(super::MenuTarget::RequestRow(super::RowRef::Target)),
            })
            .collect();
        let click_host = host.clone();
        let scale = f32::from(typography.ui_size) / 13.0;
        let host_width = Self::split_size(
            &self.target_tables.detail.hosts,
            0,
            self.settings.window.target_host_width,
            240.0,
            cx,
        )
        .clamp(180.0 * scale, 500.0 * scale);
        let workspace_room = self.workspace_width(window);
        let compact = workspace_room < 700.0 * scale;
        let endpoint_room = if compact {
            workspace_room
        } else {
            workspace_room - host_width - 2.0
        };
        let endpoint_columns = endpoint_columns(endpoint_room, typography.ui_size);
        let detail = ui::work_panel(&theme)
            .flex_1()
            .min_w_0()
            .h_full()
            .child(tables::titled("Endpoints", &theme))
            .child(
                tables::navigable_table(
                    "endpoint",
                    &endpoint_columns,
                    endpoint_rows,
                    endpoint_selected,
                    &self.target_tables.endpoints,
                    Some(self.proxy.sitemap_sort),
                    |this, index, cx| this.sort_target_column(index, cx),
                    move |this, id, cx| {
                        if let Some((_, method, path)) =
                            lookup.iter().find(|(candidate, _, _)| *candidate == id)
                        {
                            this.proxy.sitemap_endpoint_selected = Some(id);
                            this.open_sitemap_endpoint(&click_host, method, path, cx);
                        }
                    },
                    &theme,
                    typography,
                    cx,
                )
                .flex_1()
                .map(|table| target_keys(table, TargetPart::Endpoints, cx)),
            );
        let endpoint_height = Self::split_size(
            &self.target_tables.detail.list,
            0,
            self.settings.window.target_endpoint_height,
            224.0,
            cx,
        )
        .clamp(120.0 * scale, 1200.0);
        let right = if self.target_tables.detail.selected.is_some() {
            let endpoint_detail = self.render_target_detail(&theme, typography, window, cx);
            v_resizable("target-endpoint-split")
                .with_state(&self.target_tables.detail.list)
                .with_handle_appearance(ui::message_split_handle(&theme))
                .child(
                    resizable_panel()
                        .size(px(endpoint_height))
                        .size_range(px(120.0 * scale)..px(1200.0))
                        .pb(px(ui::BAND_INSET / 2.0))
                        .child(detail),
                )
                .child(
                    resizable_panel()
                        .size_range(px(180.0 * scale)..px(2000.0))
                        .pt(px(ui::BAND_INSET / 2.0))
                        .child(endpoint_detail),
                )
                .into_any_element()
        } else {
            detail.into_any_element()
        };
        if compact {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h_40()
                        .flex_none()
                        .border_b_1()
                        .border_color(theme.hairline())
                        .child(list),
                )
                .child(div().flex_1().min_h_0().child(right))
                .into_any_element();
        }
        div()
            .flex_1()
            .min_h_0()
            .p(px(ui::BAND_INSET))
            .child(
                h_resizable("target-host-split")
                    .with_state(&self.target_tables.detail.hosts)
                    .with_handle_appearance(ui::message_split_handle(&theme))
                    .child(
                        resizable_panel()
                            .size(px(host_width))
                            .size_range(px(180.0 * scale)..px(500.0 * scale))
                            .child(div().size_full().pr(px(ui::BAND_INSET / 2.0)).child(list)),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(252.0 * scale)..px(3000.0))
                            .child(div().size_full().pl(px(ui::BAND_INSET / 2.0)).child(right)),
                    ),
            )
            .into_any_element()
    }
    pub(super) fn open_sitemap_endpoint(
        &mut self,
        host: &str,
        method: &str,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        let sites = self.sites();
        let site = self
            .proxy
            .sitemap_selected
            .as_ref()
            .and_then(|origin| sites.iter().find(|site| &site.origin == origin))
            .or_else(|| sites.first());
        let tls = site.map(|site| site.secure);
        let id = self
            .log
            .entries()
            .filter(|entry| {
                entry.host == host
                    && tls.is_none_or(|tls| entry.tls == tls)
                    && entry.method == method
                    && crate::sitemap::path_only(&entry.target) == path
            })
            .map(|entry| entry.id)
            .max();
        if let Some(id) = id {
            self.proxy.sitemap_endpoint_selected = Some(fxhash(&format!("{method} {path}")));
            self.select_target_exchange(id, cx);
        }
    }
    pub(super) fn select_target_exchange(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(entry) = self.log.get(id) else {
            return;
        };
        let (request, response) = (entry.request.clone(), entry.response.clone());
        let detail = &mut self.target_tables.detail;
        detail.selected = Some(id);
        detail.request.update(cx, |editor, cx| {
            editor.set_text(detail.request_view.render(&request), cx)
        });
        detail.response.update(cx, |editor, cx| {
            editor.set_text(detail.response_view.render(&response), cx)
        });
        detail.find.key = None;
        self.refresh_host_matches(Host::Target, cx);
        cx.notify();
    }
    pub(super) fn target_to_logger(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self
            .target_tables
            .detail
            .selected
            .filter(|id| self.log.get(*id).is_some())
        {
            self.select_tool(LOGGER, cx);
            self.select_history_row(Which::Logger, id, cx);
        }
    }
    pub(super) fn target_to_repeater(&mut self, cx: &mut Context<Self>) {
        if let Some(request) = self
            .target_tables
            .detail
            .selected
            .and_then(|id| self.log.get(id))
            .map(|entry| entry.request.clone())
        {
            self.new_tab_with(&request, cx);
            self.delivered(super::REPEATER, "Sent to Repeater", cx);
        }
    }
    fn render_target_detail(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(entry) = self
            .target_tables
            .detail
            .selected
            .and_then(|id| self.log.get(id))
        else {
            return ui::empty_state(
                "Exchange unavailable",
                "Select an endpoint to view its recorded requests.",
                Icon::Exchange,
                theme,
                typography,
            )
            .into_any_element();
        };
        let id = entry.id;
        // Formatting both messages and finding the sibling exchanges is costly, so it is redone
        // only when the exchange, the log or a view mode changes.
        let key = (
            id,
            // Row ids and revisions restart in every project, so the epoch joins the key.
            self.log.revision() ^ self.project_epoch.rotate_left(32),
            self.target_tables.detail.request_view.name(),
            self.target_tables.detail.response_view.name(),
        );
        if self.target_tables.detail.shown.borrow().0 != Some(key) {
            let request = self
                .target_tables
                .detail
                .request_view
                .render(&entry.request);
            let response = self
                .target_tables
                .detail
                .response_view
                .render(&entry.response);
            for (editor, text) in [
                (&self.target_tables.detail.request, request),
                (&self.target_tables.detail.response, response),
            ] {
                if editor.read(cx).text() != text {
                    editor.update(cx, |editor, cx| editor.set_text(text, cx));
                }
            }
            let siblings: Vec<u64> = self
                .log
                .entries()
                .filter(|candidate| {
                    candidate.host == entry.host
                        && candidate.tls == entry.tls
                        && candidate.method == entry.method
                        && crate::sitemap::path_only(&candidate.target)
                            == crate::sitemap::path_only(&entry.target)
                })
                .map(|entry| entry.id)
                .collect();
            *self.target_tables.detail.shown.borrow_mut() = (Some(key), siblings);
        }
        let title = format!(
            "{} {}",
            entry.method,
            crate::sitemap::path_only(&entry.target)
        );
        let at = crate::logger::stamp(entry.at, crate::logger::now_ms());
        let status = entry
            .status
            .map(|status| status.to_string())
            .unwrap_or_else(|| "—".into());
        let ids = self.target_tables.detail.shown.borrow().1.clone();
        let index = ids
            .iter()
            .position(|candidate| *candidate == id)
            .unwrap_or(0);
        let previous = index
            .checked_sub(1)
            .and_then(|index| ids.get(index))
            .copied();
        let next = ids.get(index + 1).copied();
        let (width, height) = self
            .target_tables
            .detail
            .room
            .get()
            .unwrap_or((400.0, 260.0));
        let drawn = drawn_layout(self.settings.window.layout, width, height);
        self.settle_message_area(Place::Target, drawn, window, cx);
        let request = self.target_card(Pane::Request, theme, typography, window, cx);
        let response = self.target_card(Pane::Response, theme, typography, window, cx);
        let (clow, chigh) = divider_limits(width, CARD_MIN_WIDTH, CARD_MIN_WIDTH);
        let (rlow, rhigh) = divider_limits(height, MIN_CARD_HEIGHT, MIN_CARD_HEIGHT);
        let area = MessageArea {
            width,
            place: Place::Target,
            request,
            response,
            columns: Split {
                state: self.target_tables.detail.columns.clone(),
                size: width / 2.0,
                range: clow..chigh,
                rest_min: CARD_MIN_WIDTH,
            },
            rows: Split {
                state: self.target_tables.detail.rows.clone(),
                size: height / 2.0,
                range: rlow..rhigh,
                rest_min: MIN_CARD_HEIGHT,
            },
        };
        self.target_tables.detail.columns_hold.keep(
            &self.target_tables.detail.columns,
            width / 2.0,
            width,
            window,
            cx,
        );
        self.target_tables.detail.rows_hold.keep(
            &self.target_tables.detail.rows,
            height / 2.0,
            height,
            window,
            cx,
        );
        let room = self.target_tables.detail.room.clone();
        let owner = cx.entity().downgrade();
        div()
            .debug_selector(|| "target-endpoint-detail".into())
            .size_full()
            .min_h_0()
            .min_w_0()
            .flex()
            .flex_col()
            .child(
                // One row names the exchange, says which one of the endpoint's it is and holds
                // the actions, instead of a title row over a separate pager row.
                div()
                    .min_h(px(ui::BAND_HEIGHT))
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_x(ui::space().sm)
                    .px(px(ui::BAND_INSET))
                    .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .items_center()
                            .gap(ui::space().sm)
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(typography.small)
                                    .text_color(theme.tertiary)
                                    .font_features(ui::tabular_figures())
                                    .child(format!("#{id} · {at} · {status}")),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(ui::space().xxs)
                            .child(if let Some(target) = previous {
                                ui::icon_button(
                                    "target-exchange-previous",
                                    Icon::ChevronLeft,
                                    false,
                                    theme,
                                )
                                .named("Previous exchange", None)
                                .debug_selector(|| "target-exchange-previous".into())
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.select_target_exchange(target, cx);
                                    },
                                ))
                            } else {
                                ui::icon_button_disabled(
                                    "target-exchange-previous",
                                    Icon::ChevronLeft,
                                    "No previous exchange",
                                    theme,
                                )
                            })
                            .child(
                                div()
                                    .min_w(px(36.0))
                                    .flex()
                                    .justify_center()
                                    .text_size(typography.small)
                                    .text_color(theme.secondary)
                                    .font_features(ui::tabular_figures())
                                    .child(format!("{} / {}", index + 1, ids.len())),
                            )
                            .child(if let Some(target) = next {
                                ui::icon_button(
                                    "target-exchange-next",
                                    Icon::ChevronRight,
                                    false,
                                    theme,
                                )
                                .named("Next exchange", None)
                                .debug_selector(|| "target-exchange-next".into())
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.select_target_exchange(target, cx);
                                    },
                                ))
                            } else {
                                ui::icon_button_disabled(
                                    "target-exchange-next",
                                    Icon::ChevronRight,
                                    "No next exchange",
                                    theme,
                                )
                            }),
                    )
                    .child(
                        ButtonStyle::Ghost
                            .small_button("target-view-logger", "View in Logger", None, true, cx)
                            .debug_selector(|| "target-view-logger".into())
                            .on_click(cx.listener(|this, _, _, cx| this.target_to_logger(cx))),
                    )
                    .child(
                        ui::icon_button("target-detail-close", Icon::Close, false, theme)
                            .named("Close details", None)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.target_tables.detail.clear(cx);
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .relative()
                    .child(self.render_message_area(area, theme, typography, cx))
                    .child(
                        gpui_kit::canvas(
                            |bounds, _, _| bounds,
                            move |bounds, _, _, cx| {
                                let size =
                                    (f32::from(bounds.size.width), f32::from(bounds.size.height));
                                if room.get() != Some(size) {
                                    room.set(Some(size));
                                    owner.update(cx, |_, cx| cx.notify()).ok();
                                }
                            },
                        )
                        .absolute()
                        .size_full(),
                    ),
            )
            .into_any_element()
    }
    fn target_card(
        &self,
        pane: Pane,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> super::message_area::MessageCard {
        let body = div()
            .size_full()
            .child(self.host_editor(Host::Target, pane))
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_context_menu(
                        event.position,
                        super::MenuTarget::TargetMessage(pane),
                        cx,
                    );
                }),
            )
            .into_any_element();
        let mut card =
            self.message_pane_card(Host::Target, pane, body, theme, typography, window, cx);
        if pane == Pane::Request {
            card.actions.push(
                ui::icon_button("target-to-repeater", Icon::Repeat, false, theme)
                    .debug_selector(|| "target-to-repeater".into())
                    .named("Send to Repeater", None)
                    .on_click(cx.listener(|this, _, _, cx| this.target_to_repeater(cx)))
                    .into_any_element(),
            );
        }
        card
    }

    fn target_endpoints(&self) -> (String, Vec<crate::sitemap::Endpoint>) {
        let sites = self.sites();
        let site = self
            .proxy
            .sitemap_selected
            .as_ref()
            .and_then(|origin| sites.iter().find(|site| &site.origin == origin))
            .or_else(|| sites.first());
        let mut endpoints = Vec::new();
        if let Some(site) = site {
            flatten(&site.root, &mut endpoints);
        }
        let (column, ascending) = self.proxy.sitemap_sort;
        sort_endpoints(&mut endpoints, column, ascending);
        (
            site.map(|site| site.host.clone()).unwrap_or_default(),
            endpoints,
        )
    }

    pub(super) fn target_endpoint_exists(&self, id: u64) -> bool {
        self.target_endpoints()
            .1
            .iter()
            .any(|endpoint| endpoint_id(endpoint) == id)
    }

    fn move_target_selection(
        &mut self,
        part: TargetPart,
        movement: TableMove,
        cx: &mut Context<Self>,
    ) {
        let (ids, selected) = match part {
            TargetPart::Hosts => {
                let sites = self.sites();
                let ids: Vec<_> = sites.iter().map(|site| fxhash(&site.origin)).collect();
                let selected = self
                    .proxy
                    .sitemap_selected
                    .as_deref()
                    .map(fxhash)
                    .filter(|selected| ids.contains(selected))
                    .or_else(|| ids.first().copied());
                (ids, selected)
            }
            TargetPart::Endpoints => (
                self.target_endpoints().1.iter().map(endpoint_id).collect(),
                self.proxy.sitemap_endpoint_selected,
            ),
        };
        if ids.is_empty() {
            return;
        }
        let current = selected.and_then(|id| ids.iter().position(|candidate| *candidate == id));
        let movement = match movement {
            TableMove::Page(direction) => {
                let scroll = match part {
                    TargetPart::Hosts => &self.target_tables.hosts.scroll,
                    TargetPart::Endpoints => &self.target_tables.endpoints.scroll,
                };
                let rows = (f32::from(scroll.bounds().size.height) / ui::TABLE_ROW_HEIGHT)
                    .floor()
                    .max(1.0) as isize;
                TableMove::By(direction * rows)
            }
            other => other,
        };
        let delta = match movement {
            TableMove::First => isize::MIN,
            TableMove::Last => isize::MAX,
            TableMove::By(delta) => delta,
            TableMove::Page(_) => unreachable!(),
        };
        let Some(index) = super::list_navigation::next_selection(current, ids.len(), delta) else {
            return;
        };
        match part {
            TargetPart::Hosts => {
                if let Some(site) = self
                    .sites()
                    .iter()
                    .find(|site| fxhash(&site.origin) == ids[index])
                {
                    self.proxy.sitemap_selected = Some(site.origin.clone());
                    self.proxy.sitemap_endpoint_selected = None;
                    self.target_tables.detail.clear(cx);
                    self.target_tables
                        .endpoints
                        .scroll
                        .set_offset(gpui_kit::Point::default());
                }
                self.target_tables
                    .hosts
                    .scroll
                    .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
            }
            TargetPart::Endpoints => {
                self.proxy.sitemap_endpoint_selected = Some(ids[index]);
                let (host, endpoints) = self.target_endpoints();
                if let Some(endpoint) = endpoints
                    .iter()
                    .find(|endpoint| endpoint_id(endpoint) == ids[index])
                {
                    self.open_sitemap_endpoint(&host, &endpoint.method, &endpoint.path, cx);
                }
                self.target_tables
                    .endpoints
                    .scroll
                    .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
            }
        }
        cx.notify();
    }

    fn open_target_selection(
        &mut self,
        part: TargetPart,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        match part {
            TargetPart::Hosts => {
                if self.proxy.sitemap_endpoint_selected.is_none() {
                    self.move_target_selection(TargetPart::Endpoints, TableMove::First, cx);
                }
                window.focus(&self.target_tables.endpoints.focus, cx);
            }
            TargetPart::Endpoints => {
                let (host, endpoints) = self.target_endpoints();
                let selected = self.proxy.sitemap_endpoint_selected;
                if let Some(endpoint) = endpoints
                    .iter()
                    .find(|endpoint| Some(endpoint_id(endpoint)) == selected)
                    .or_else(|| endpoints.first())
                {
                    self.proxy.sitemap_endpoint_selected = Some(endpoint_id(endpoint));
                    self.open_sitemap_endpoint(&host, &endpoint.method, &endpoint.path, cx);
                }
            }
        }
        cx.notify();
    }

    fn sort_target_column(&mut self, index: usize, cx: &mut Context<Self>) {
        let (column, ascending) = self.proxy.sitemap_sort;
        self.proxy.sitemap_sort = (index, column != index || !ascending);
        if let Some(id) = self.proxy.sitemap_endpoint_selected
            && let Some(index) = self
                .target_endpoints()
                .1
                .iter()
                .position(|endpoint| endpoint_id(endpoint) == id)
        {
            self.target_tables
                .endpoints
                .scroll
                .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
        }
        cx.notify();
    }
}

fn endpoint_id(endpoint: &crate::sitemap::Endpoint) -> u64 {
    fxhash(&format!("{} {}", endpoint.method, endpoint.path))
}

fn target_keys(
    table: gpui_kit::Stateful<gpui_kit::Div>,
    part: TargetPart,
    cx: &mut Context<Workspace>,
) -> gpui_kit::Stateful<gpui_kit::Div> {
    table
        .on_action(cx.listener(move |this, _: &super::ListUp, _, cx| {
            this.move_target_selection(part, TableMove::By(-1), cx)
        }))
        .on_action(cx.listener(move |this, _: &super::ListDown, _, cx| {
            this.move_target_selection(part, TableMove::By(1), cx)
        }))
        .on_action(cx.listener(move |this, _: &super::ListFirst, _, cx| {
            this.move_target_selection(part, TableMove::First, cx)
        }))
        .on_action(cx.listener(move |this, _: &super::ListLast, _, cx| {
            this.move_target_selection(part, TableMove::Last, cx)
        }))
        .on_action(cx.listener(move |this, _: &super::ListPageUp, _, cx| {
            this.move_target_selection(part, TableMove::Page(-1), cx)
        }))
        .on_action(cx.listener(move |this, _: &super::ListPageDown, _, cx| {
            this.move_target_selection(part, TableMove::Page(1), cx)
        }))
        .on_action(cx.listener(move |this, _: &super::ListOpen, window, cx| {
            this.open_target_selection(part, window, cx)
        }))
        .on_key_down(
            cx.listener(move |this, event: &gpui_kit::KeyDownEvent, window, cx| {
                if event.keystroke.modifiers.modified() {
                    return;
                }
                let focus = match (part, event.keystroke.key.as_str()) {
                    (TargetPart::Hosts, "right") => &this.target_tables.endpoints.focus,
                    (TargetPart::Endpoints, "left") => &this.target_tables.hosts.focus,
                    _ => return,
                };
                window.focus(focus, cx);
                cx.stop_propagation();
            }),
        )
}

fn sort_endpoints(flat: &mut [crate::sitemap::Endpoint], col: usize, ascending: bool) {
    flat.sort_by(|a, b| {
        let ord = match col {
            0 => a.method.cmp(&b.method),
            2 => a.status.cmp(&b.status),
            3 => a.content_type.cmp(&b.content_type),
            4 => a.bytes.cmp(&b.bytes),
            _ => a.path.cmp(&b.path).then(a.method.cmp(&b.method)),
        };
        if ascending { ord } else { ord.reverse() }
    });
}
fn fxhash(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}
impl Workspace {
    /// The host of the site picked in the Target host list.
    pub(super) fn selected_target_host(&self) -> Option<String> {
        let sites = self.sites();
        self.proxy
            .sitemap_selected
            .as_ref()
            .and_then(|origin| sites.iter().find(|site| &site.origin == origin))
            .or_else(|| sites.first())
            .map(|site| site.host.clone())
    }
    pub(super) fn target_host_entries(&self) -> Vec<Option<super::MenuEntry>> {
        use super::{MenuCommand, MenuEntry};
        vec![
            Some(MenuEntry::new(
                "Add host to scope",
                "",
                MenuCommand::TargetHostToScope,
            )),
            Some(MenuEntry::new("Copy host", "", MenuCommand::TargetHostCopy)),
        ]
    }
    pub(super) fn run_target_host_command(
        &mut self,
        command: super::MenuCommand,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.selected_target_host() else {
            return;
        };
        match command {
            super::MenuCommand::TargetHostToScope => self.add_host_to_scope(&host, cx),
            super::MenuCommand::TargetHostCopy => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(host));
                self.notify_user("Copied host", cx);
            }
            _ => {}
        }
    }
}
