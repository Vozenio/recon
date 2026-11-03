use super::tables::{self, Column, Row};
use super::*;
use crate::theme::{Theme, Typography};
use crate::ui;
use gpui_kit::{Context, div, prelude::*, px};

const SOCKET_COLUMNS: [Column; 5] = [
    Column::new("id", "#", Some(48.0)).numeric(),
    Column::new("url", "URL", None),
    Column::new("state", "State", Some(72.0)),
    Column::new("messages", "Messages", Some(84.0)).numeric(),
    Column::new("time", "Opened", Some(84.0)),
];
const FRAME_COLUMNS: [Column; 8] = [
    Column::new("direction", "Direction", Some(100.0)),
    Column::new("index", "#", Some(48.0)).numeric(),
    // The value is a short #id; the short header keeps the URL column room in narrow windows.
    Column::new("connection", "Connection", Some(92.0)).numeric(),
    Column::new("url", "URL", None),
    Column::new("type", "Type", Some(64.0)),
    Column::new("length", "Length", Some(72.0)).numeric(),
    Column::new("time", "Time", Some(84.0)),
    Column::new("data", "Data", None).mono(),
];

/// The Messages table for the log and filter named by `key`.
pub(super) struct FrameRows {
    key: (
        usize,
        usize,
        usize,
        String,
        (gpui_kit::Rgba, gpui_kit::Rgba),
    ),
    rows: std::rc::Rc<Vec<Row>>,
    pairs: std::rc::Rc<Vec<(u64, usize)>>,
    total: usize,
}
impl Workspace {
    pub(super) fn render_sockets(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        use super::message_area::{header_row, header_title, views_row};
        use crate::ui::Named as _;
        use gpui_kit::component::{resizable_panel, v_resizable};
        let theme = *theme;
        let query = self
            .proxy
            .socket_search
            .read(cx)
            .text()
            .trim()
            .to_lowercase();
        let focused = self
            .proxy
            .socket_search
            .read(cx)
            .focus_handle
            .is_focused(window);
        let selected = self
            .proxy
            .socket_selected
            .filter(|id| self.proxy.sockets.get(*id).is_some());
        let key = (
            self.proxy
                .sockets
                .iter()
                .map(|socket| socket.frames.len())
                .sum::<usize>(),
            self.proxy.sockets.len(),
            self.proxy
                .sockets
                .iter()
                .map(|socket| socket.dropped)
                .sum::<usize>(),
            query.clone(),
            (theme.accent, theme.success),
        );
        if self
            .proxy
            .socket_frames
            .borrow()
            .as_ref()
            .is_none_or(|cached| cached.key != key)
        {
            let mut frames: Vec<_> = self
                .proxy
                .sockets
                .iter()
                .flat_map(|socket| socket.frames.iter().map(move |frame| (socket, frame)))
                .collect();
            frames.sort_by_key(|(socket, frame)| (frame.at, socket.id, frame.index));
            let total = frames.len();
            let pairs: Vec<_> = frames
                .iter()
                .map(|(socket, frame)| (socket.id, frame.index))
                .collect();
            let rows: Vec<Row> = frames
                .into_iter()
                .enumerate()
                .filter(|&(_id, (socket, frame))| socket_frame_matches(socket, frame, &query))
                .map(|(id, (socket, frame))| Row {
                    id: id as u64,
                    cells: vec![
                        crate::i18n::text(frame.direction()).into(),
                        (frame.index + 1).to_string().into(),
                        format!("#{}", socket.id).into(),
                        socket.url.clone().into(),
                        frame.opcode.label().into(),
                        format_count(frame.length).into(),
                        crate::logger::local_clock(frame.at).into(),
                        frame.preview().into(),
                    ],
                    accent: Some(if frame.from_client {
                        theme.accent
                    } else {
                        theme.success
                    }),
                    menu: None,
                })
                .collect();
            *self.proxy.socket_frames.borrow_mut() = Some(FrameRows {
                key,
                rows: std::rc::Rc::new(rows),
                pairs: std::rc::Rc::new(pairs),
                total,
            });
        }
        let dropped: usize = self.proxy.sockets.iter().map(|socket| socket.dropped).sum();
        let (frame_rows, pairs, total) = {
            let cached = self.proxy.socket_frames.borrow();
            let cached = cached.as_ref().expect("filled above");
            (cached.rows.clone(), cached.pairs.clone(), cached.total)
        };
        let selected_row = pairs
            .iter()
            .position(|(socket, frame)| {
                selected == Some(*socket) && self.proxy.socket_frame_selected == Some(*frame)
            })
            .map(|index| index as u64);
        let socket_rows: Vec<Row> = self
            .proxy
            .sockets
            .iter()
            .rev()
            .filter(|socket| {
                query.is_empty()
                    || socket.url.to_lowercase().contains(&query)
                    || format!("#{}", socket.id) == query
                    || socket.state().to_lowercase().contains(&query)
            })
            .map(|socket| Row {
                id: socket.id,
                cells: vec![
                    socket.id.to_string().into(),
                    socket.url.clone().into(),
                    socket.state().into(),
                    format_count(socket.next_index).into(),
                    crate::logger::local_clock(socket.opened_at).into(),
                ],
                accent: None,
                menu: Some(super::MenuTarget::RequestRow(super::RowRef::Socket(
                    socket.id,
                ))),
            })
            .collect();
        let count = if self.proxy.socket_connections {
            socket_rows.len()
        } else {
            frame_rows.len()
        };
        let total = if self.proxy.socket_connections {
            self.proxy.sockets.iter().count()
        } else {
            total
        };
        let toolbar = div()
            .debug_selector(|| "socket-filter-bar".into())
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .px(px(ui::BAND_INSET))
            .py(ui::space().sm)
            .child(
                ui::segmented_track(&theme).children(
                    [(false, "Messages"), (true, "Connection history")]
                        .into_iter()
                        .map(|(connections, label)| {
                            ui::segment(
                                if connections {
                                    "socket-show-connections"
                                } else {
                                    "socket-show-messages"
                                },
                                label,
                                self.proxy.socket_connections == connections,
                                &theme,
                                typography,
                                cx,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.proxy.socket_connections = connections;
                                    cx.notify();
                                },
                            ))
                        }),
                ),
            )
            .child(
                ui::soft_field(focused, &theme)
                    .rounded(theme.radius_full())
                    .id("socket-filter-field")
                    .debug_selector(|| "socket-filter-field".into())
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .child(self.proxy.socket_search.clone()),
                    )
                    .when(!query.is_empty(), |field| {
                        field.child(
                            ui::micro_button("socket-filter-clear", Icon::Close, &theme)
                                .named("Clear filter", None)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.proxy
                                        .socket_search
                                        .update(cx, |editor, cx| editor.set_text("", cx));
                                })),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(if count == total {
                        items(total)
                    } else {
                        format!("{count} / {total}")
                    }),
            )
            .child(
                ui::icon_button("clear-sockets", Icon::Trash, false, &theme)
                    .named("Clear", None)
                    .on_click(cx.listener(|this, _, _, cx| this.clear_sockets(cx))),
            );
        let entries: std::rc::Rc<Vec<(u64, Option<usize>)>> =
            std::rc::Rc::new(if self.proxy.socket_connections {
                socket_rows.iter().map(|row| (row.id, None)).collect()
            } else {
                frame_rows
                    .iter()
                    .filter_map(|row| {
                        pairs
                            .get(row.id as usize)
                            .map(|(id, index)| (*id, Some(*index)))
                    })
                    .collect()
            });
        let navigation = window
            .use_keyed_state(
                if self.proxy.socket_connections {
                    "socket-connections-navigation"
                } else {
                    "socket-messages-navigation"
                },
                cx,
                tables::TableNavigation::new,
            )
            .read(cx)
            .clone();
        let pairs = std::rc::Rc::new(pairs);
        let mut columns = FRAME_COLUMNS.to_vec();
        let room = f32::from(window.viewport_size().width) - self.sidebar_width(window);
        if room < 1000.0 {
            columns.pop();
        }
        let table = if self.proxy.socket_connections {
            tables::table_with_navigation(
                "socket",
                &SOCKET_COLUMNS,
                socket_rows,
                selected,
                |this, id, cx| this.select_socket(id, cx),
                &theme,
                typography,
                cx,
                Some(navigation.clone()),
            )
        } else {
            tables::table_with_navigation(
                "socket-frame",
                &columns,
                frame_rows,
                selected_row,
                move |this, id, cx| {
                    if let Some(&(socket, index)) = pairs.get(id as usize) {
                        this.proxy.socket_selected = Some(socket);
                        this.select_socket_frame(index, cx);
                    }
                },
                &theme,
                typography,
                cx,
                Some(navigation.clone()),
            )
        }
        .on_action({
            let entries = entries.clone();
            let navigation = navigation.clone();
            cx.listener(move |this, _: &ListUp, window, cx| {
                this.move_socket_selection(&entries, -1, &navigation, window, cx)
            })
        })
        .on_action({
            let entries = entries.clone();
            let navigation = navigation.clone();
            cx.listener(move |this, _: &ListDown, window, cx| {
                this.move_socket_selection(&entries, 1, &navigation, window, cx)
            })
        })
        .on_action({
            let entries = entries.clone();
            let navigation = navigation.clone();
            cx.listener(move |this, _: &ListFirst, window, cx| {
                this.move_socket_selection(&entries, isize::MIN, &navigation, window, cx)
            })
        })
        .on_action({
            let entries = entries.clone();
            let navigation = navigation.clone();
            cx.listener(move |this, _: &ListLast, window, cx| {
                this.move_socket_selection(&entries, isize::MAX, &navigation, window, cx)
            })
        })
        .on_action({
            let entries = entries.clone();
            let navigation = navigation.clone();
            cx.listener(move |this, _: &ListPageUp, window, cx| {
                let rows = (f32::from(navigation.scroll.bounds().size.height)
                    / ui::TABLE_ROW_HEIGHT)
                    .floor()
                    .max(1.0) as isize;
                this.move_socket_selection(&entries, -rows, &navigation, window, cx);
            })
        })
        .on_action({
            let entries = entries.clone();
            let navigation = navigation.clone();
            cx.listener(move |this, _: &ListPageDown, window, cx| {
                let rows = (f32::from(navigation.scroll.bounds().size.height)
                    / ui::TABLE_ROW_HEIGHT)
                    .floor()
                    .max(1.0) as isize;
                this.move_socket_selection(&entries, rows, &navigation, window, cx);
            })
        })
        .on_action({
            let entries = entries.clone();
            let navigation = navigation.clone();
            cx.listener(move |this, _: &ListMenu, _, cx| {
                if this.proxy.socket_connections
                    && let Some(id) = this
                        .proxy
                        .socket_selected
                        .filter(|id| entries.iter().any(|(socket, _)| socket == id))
                {
                    this.open_context_menu(
                        navigation.scroll.bounds().bottom_left(),
                        MenuTarget::RequestRow(RowRef::Socket(id)),
                        cx,
                    );
                }
            })
        })
        .on_action(cx.listener(move |this, _: &ListOpen, window, cx| {
            this.move_socket_selection(&entries, 0, &navigation, window, cx);
            if let Some(viewer) = &this.proxy.socket_viewer {
                window.focus(&viewer.read(cx).focus_handle.clone(), cx);
            }
        }));
        let list = ui::work_panel(&theme).debug_selector(|| "socket-history-list".into())
            .size_full().flex().flex_col()
            .when(count > 0, |card| card.child(table.flex_1()))
            .when(count == 0, |card| card.child(ui::empty_state(
                if self.proxy.sockets.is_empty() { "No WebSockets yet" } else { "No messages" },
                if query.is_empty() { "Connections upgraded through the proxy appear here with every message sent each way." }
                else { "No matching items" }, Icon::Exchange, &theme, typography)))
            .when(dropped > 0 && !self.proxy.socket_connections, |card| card.child(div().px(ui::space().sm)
                .text_size(typography.small).text_color(theme.tertiary)
                .child(rust_i18n::t!("ui.label.socket_omitted", p0 = format_count(dropped)).to_string())));
        let detail = ui::work_panel(&theme)
            .debug_selector(|| "socket-detail".into())
            .size_full()
            .flex()
            .flex_col()
            .child(
                header_row("socket-detail")
                    .child(header_title(
                        if self.proxy.socket_handshake {
                            "Handshake"
                        } else {
                            "Message"
                        },
                        &theme,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(
                                selected
                                    .and_then(|id| self.proxy.sockets.get(id))
                                    .map(|socket| format!("#{} · {}", socket.id, socket.url))
                                    .unwrap_or_default(),
                            ),
                    )
                    // An icon action like the HTTP detail's, named in its tooltip.
                    .child(if self.replayable_frame().is_some() {
                        ui::icon_button("replay-socket-frame", Icon::Send, false, &theme)
                            .named("Replay", None)
                            .debug_selector(|| "replay-socket-frame".into())
                            .on_click(cx.listener(|this, _, _, cx| this.replay_socket_frame(cx)))
                    } else {
                        ui::icon_button_disabled(
                            "replay-socket-frame",
                            Icon::Send,
                            "Replay",
                            &theme,
                        )
                        .debug_selector(|| "replay-socket-frame".into())
                    })
                    .child(
                        ui::icon_button("socket-detail-close", Icon::Close, false, &theme)
                            .named("Close", None)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.proxy.socket_detail_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(views_row(
                "socket-detail",
                ui::segment_tabs(
                    "socket-detail-tabs",
                    if self.proxy.socket_handshake {
                        2
                    } else if self.proxy.socket_pretty {
                        0
                    } else {
                        1
                    },
                    ui::TabScale::View,
                    &theme,
                    typography,
                )
                .tab("Pretty", "socket-pretty-tab")
                .tab("Raw", "socket-message-tab")
                .tab("Handshake", "socket-handshake-tab")
                .on_select(cx.listener(|this, index: &usize, _, cx| {
                    this.proxy.socket_handshake = *index == 2;
                    this.proxy.socket_pretty = *index == 0;
                    this.refresh_socket_viewer(cx);
                    cx.notify();
                })),
                [ui::micro_button("socket-toggle-wrap", Icon::Wrap, &theme)
                    .named("Wrap lines", None)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(editor) = &this.proxy.socket_viewer {
                            editor.update(cx, |editor, cx| editor.set_wrap(!editor.wrap, cx));
                        }
                    }))
                    .into_any_element()],
                &theme,
            ))
            .child(
                div()
                    .id("socket-viewer")
                    .flex_1()
                    .min_h_0()
                    .children(self.proxy.socket_viewer.clone()),
            );
        let detail_height = Self::split_size(
            &self.proxy.socket_split,
            1,
            self.settings.window.socket_detail_height,
            320.0,
            cx,
        )
        .clamp(120.0, 4000.0);
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(toolbar)
            .child(
                div().flex_1().min_h_0().p(px(ui::BAND_INSET)).child(
                    v_resizable("socket-rows-and-message")
                        .with_state(&self.proxy.socket_split)
                        .with_handle_appearance(ui::message_split_handle(&theme))
                        .child(
                            resizable_panel()
                                .size_range(px(120.0)..px(4000.0))
                                .pb(px(ui::BAND_INSET / 2.0))
                                .child(list),
                        )
                        .child(
                            resizable_panel()
                                .size(px(detail_height))
                                .size_range(px(120.0)..px(4000.0))
                                .visible(selected.is_some() && self.proxy.socket_detail_open)
                                .pt(px(ui::BAND_INSET / 2.0))
                                .child(detail),
                        ),
                ),
            )
            .into_any_element()
    }
    pub(super) fn socket_opened(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.proxy.socket_viewer.is_none() {
            self.proxy.socket_viewer = Some(cx.new(|cx| Editor::read_only(String::new(), cx)));
        }
        if self
            .proxy
            .socket_selected
            .is_none_or(|selected| self.proxy.sockets.get(selected).is_none())
        {
            self.select_socket(id, cx);
        }
    }
    pub(super) fn socket_detail_text(&self) -> String {
        let Some(socket) = self
            .proxy
            .socket_selected
            .and_then(|id| self.proxy.sockets.get(id))
        else {
            return String::new();
        };
        if !self.proxy.socket_handshake && self.proxy.socket_frame_selected.is_none() {
            return String::new();
        }
        match self
            .proxy
            .socket_frame_selected
            .filter(|_| !self.proxy.socket_handshake)
            .and_then(|index| socket.frames.iter().find(|frame| frame.index == index))
        {
            Some(frame) => {
                let mut text =
                    if self.proxy.socket_pretty && frame.opcode == crate::websocket::Opcode::Text {
                        serde_json::from_slice::<serde_json::Value>(&frame.payload)
                            .ok()
                            .and_then(|value| serde_json::to_string_pretty(&value).ok())
                            .unwrap_or_else(|| frame.shown())
                    } else {
                        frame.shown()
                    };
                if frame.truncated {
                    text.push_str(
                        rust_i18n::t!(
                            "ui.label.not_saved_count",
                            p0 = (format_count(frame.payload.len())).to_string(),
                            p1 = (format_count(frame.length)).to_string()
                        )
                        .as_ref(),
                    );
                }
                text
            }
            None => {
                let mut text = socket.request.trim_end().to_string();
                text.push_str("\n\n");
                text.push_str(socket.response.trim_end());
                if !socket.close_reason.is_empty() {
                    text.push_str(&format!("\n\n[{}]", socket.close_reason));
                }
                text
            }
        }
    }
    fn refresh_socket_viewer(&mut self, cx: &mut Context<Self>) {
        let text = self.socket_detail_text();
        if let Some(viewer) = &self.proxy.socket_viewer {
            viewer.update(cx, |viewer, cx| viewer.set_text(text, cx));
        }
    }
    fn move_socket_selection(
        &mut self,
        entries: &[(u64, Option<usize>)],
        delta: isize,
        navigation: &tables::TableNavigation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if entries.is_empty() {
            return;
        }
        let selected = self.proxy.socket_selected.map(|id| {
            (
                id,
                if self.proxy.socket_connections {
                    None
                } else {
                    self.proxy.socket_frame_selected
                },
            )
        });
        let Some(next) = super::list_navigation::next_selection(
            entries.iter().position(|entry| Some(*entry) == selected),
            entries.len(),
            delta,
        ) else {
            return;
        };
        let (id, frame) = entries[next];
        match frame {
            Some(index) => {
                self.proxy.socket_selected = Some(id);
                self.select_socket_frame(index, cx);
            }
            None => self.select_socket(id, cx),
        }
        navigation
            .scroll
            .scroll_to_item(next, gpui_kit::ScrollStrategy::Nearest);
        window.focus(&navigation.focus, cx);
    }
    pub fn select_socket(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.proxy.sockets.get(id).is_none() {
            return;
        }
        self.proxy.socket_selected = Some(id);
        self.proxy.socket_frame_selected = None;
        self.proxy.socket_handshake = true;
        self.proxy.socket_detail_open = true;
        self.refresh_socket_viewer(cx);
        cx.notify();
    }
    pub fn select_socket_frame(&mut self, index: usize, cx: &mut Context<Self>) {
        if self
            .proxy
            .socket_selected
            .and_then(|id| self.proxy.sockets.get(id))
            .is_none_or(|socket| !socket.frames.iter().any(|frame| frame.index == index))
        {
            return;
        }
        self.proxy.socket_frame_selected = Some(index);
        self.proxy.socket_handshake = false;
        self.proxy.socket_detail_open = true;
        self.refresh_socket_viewer(cx);
        cx.notify();
    }
    fn replayable_frame(&self) -> Option<(&crate::socket_log::Socket, &crate::socket_log::Frame)> {
        let socket = self.proxy.sockets.get(self.proxy.socket_selected?)?;
        let index = self.proxy.socket_frame_selected?;
        let frame = socket.frames.iter().find(|frame| frame.index == index)?;
        (frame.from_client
            && !frame.truncated
            && matches!(
                frame.opcode,
                crate::websocket::Opcode::Text | crate::websocket::Opcode::Binary
            ))
        .then_some((socket, frame))
    }
    pub fn replay_socket_frame(&mut self, cx: &mut Context<Self>) {
        let Some((socket, frame)) = self.replayable_frame() else {
            return;
        };
        let replay = crate::websocket_client::Replay {
            url: socket.url.clone(),
            headers: crate::websocket_client::carried_headers(&socket.request),
            messages: vec![(frame.opcode, frame.payload.clone())],
            listen: std::time::Duration::from_secs(3),
            verify_tls: self.settings.sending.verify_tls,
            proxy: self.upstream_proxy(),
        };
        let url = socket.url.clone();
        let host = socket.host.clone();
        let tls = socket.tls;
        let id = self.proxy.next_replay_socket;
        self.proxy.next_replay_socket += 1;
        let task = crate::net::background().spawn(crate::websocket_client::replay(replay));
        cx.spawn(async move |this, cx| {
            let outcome = task
                .await
                .unwrap_or_else(|error| Err(format!("the replay stopped: {error}")));
            let _ = this.update(&mut *cx, |this, cx| {
                this.record_socket_replay(id, url, host, tls, outcome, cx);
            });
        })
        .detach();
    }
    pub(super) fn record_socket_replay(
        &mut self,
        id: u64,
        url: String,
        host: String,
        tls: bool,
        outcome: Result<crate::websocket_client::Transcript, String>,
        cx: &mut Context<Self>,
    ) {
        let at = crate::logger::now_ms();
        match outcome {
            Ok(transcript) => {
                self.proxy.sockets.open(
                    id,
                    url,
                    host,
                    transcript.request,
                    transcript.response,
                    tls,
                    at,
                );
                for (sent, message) in transcript.messages {
                    let real_len = message.payload.len();
                    self.proxy.sockets.message(id, sent, message, real_len, at);
                }
                self.proxy.sockets.close(id, transcript.ended, at);
            }
            Err(error) => {
                self.proxy
                    .sockets
                    .open(id, url, host, String::new(), String::new(), tls, at);
                self.proxy.sockets.close(id, error, at);
            }
        }
        // A replay may finish after the user has moved to another message or tool.
        // Recording its transcript must not replace that newer selection.
        cx.notify();
    }
    pub fn clear_sockets(&mut self, cx: &mut Context<Self>) {
        if !self.proxy.sockets.is_empty() {
            self.bulk_confirm = Some(BulkAction::ClearSockets);
            cx.notify();
        }
    }
    pub(super) fn forget_sockets(&mut self, cx: &mut Context<Self>) {
        self.proxy.sockets.clear();
        self.proxy.socket_selected = None;
        self.proxy.socket_frame_selected = None;
        self.refresh_socket_viewer(cx);
        cx.notify();
    }
}

fn socket_frame_matches(
    socket: &crate::socket_log::Socket,
    frame: &crate::socket_log::Frame,
    query: &str,
) -> bool {
    if let Some(id) = query.strip_prefix('#') {
        return id.parse::<u64>().ok() == Some(socket.id);
    }
    query.is_empty()
        || socket.url.to_lowercase().contains(query)
        || frame.direction().to_lowercase().contains(query)
        || frame.opcode.label().to_lowercase().contains(query)
        || String::from_utf8_lossy(&frame.payload)
            .to_lowercase()
            .contains(query)
}
