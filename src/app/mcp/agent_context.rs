use super::*;
use crate::agent_context::{Packet, RequestState, ResponseRelation};
use crate::ui::{self, Hint as _, Named as _};
use gpui_kit::{IntoElement, div, prelude::*, px};

impl Workspace {
    fn agent_reference_text(&self, packets: &[Packet]) -> String {
        let project = self.current_project.id().unwrap_or("temporary");
        let mut text = rust_i18n::t!(
            "ui.context.clipboard_intro",
            project = self.current_project.name()
        )
        .to_string();
        for packet in packets {
            let summary = packet.summary();
            let label = summary["label"]
                .as_str()
                .unwrap_or("HTTP snapshot")
                .lines()
                .next()
                .unwrap_or("HTTP snapshot");
            let label = label.split_once('?').map_or(label, |(path, _)| path);
            let relation = rust_i18n::t!(match packet.response_relation {
                ResponseRelation::Absent => "ui.context.response_absent",
                ResponseRelation::SameExchange => "ui.context.response_same_exchange",
                ResponseRelation::PreviousSend => "ui.context.response_previous_send",
                ResponseRelation::Unknown => "ui.context.response_unknown",
            });
            let reference = packet.uri(project);
            let arguments = serde_json::json!({ "reference": reference, "part": "summary" });
            text.push_str(&format!(
                "\n\n{reference}\n{label}\n{relation}\nget_agent_context\n{arguments}"
            ));
        }
        text.push_str(&format!(
            "\n\n{}",
            rust_i18n::t!("ui.context.clipboard_read")
        ));
        if self.current_project.is_temporary() {
            text.push_str(&format!(
                "\n\n{}",
                rust_i18n::t!("ui.context.temporary_reference")
            ));
        }
        text
    }
    fn context_resource_picker(
        &self,
        id: u64,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::{checkbox::Checkbox, popover::Popover};
        let owner = cx.entity().downgrade();
        let open_owner = owner.clone();
        let theme = *theme;
        let typography = typography.clone();
        let count = self
            .mcp
            .context
            .iter()
            .find(|packet| packet.id == id)
            .map_or(0, |packet| packet.linked_resources.len());
        Popover::new(("context-resource-popover", id))
            .open(self.mcp.context_resources_open)
            .on_open_change(move |open, _, cx| {
                _ = open_owner.update(cx, |this, cx| {
                    this.mcp.context_resources_open = *open;
                    cx.notify();
                });
            })
            .trigger(
                ui::ButtonStyle::Bordered
                    .button(
                        "context-link-resources",
                        if count == 0 {
                            rust_i18n::t!("ui.context.link_resources_empty").to_string()
                        } else {
                            rust_i18n::t!("ui.context.link_resources", count = count).to_string()
                        },
                        Some(Icon::ChevronDown),
                        true,
                        cx,
                    )
                    .debug_selector(|| "context-link-resources".into()),
            )
            .content(move |_, _, cx| {
                let Some(view) = owner.upgrade() else {
                    return div().into_any_element();
                };
                let this = view.read(cx);
                let selected = this
                    .mcp
                    .context
                    .iter()
                    .find(|packet| packet.id == id)
                    .map(|packet| packet.linked_resources.clone())
                    .unwrap_or_default();
                let mut names: Vec<_> = this
                    .resources
                    .store
                    .entries
                    .iter()
                    .map(|resource| resource.name.clone())
                    .collect();
                names.extend(
                    selected
                        .iter()
                        .filter(|name| {
                            this.resources
                                .store
                                .get_for_project(
                                    name,
                                    this.current_project.id().unwrap_or("temporary"),
                                )
                                .is_none()
                        })
                        .cloned(),
                );
                let mut panel = div()
                    .id("context-resource-options")
                    .debug_selector(|| "context-resource-options".into())
                    .flex()
                    .flex_col()
                    .gap(ui::space().sm)
                    .min_w(gpui_kit::rems(14.0))
                    .max_h(gpui_kit::rems(20.0))
                    .overflow_y_scroll()
                    .text_size(typography.ui_size)
                    .text_color(theme.label);
                if let Some(error) = &this.resources.load_error {
                    return panel
                        .child(div().text_color(theme.danger).child(error.clone()))
                        .into_any_element();
                }
                if names.is_empty() {
                    panel = panel.child(rust_i18n::t!("ui.context.resources_empty").to_string());
                }
                for name in names {
                    let missing = this
                        .resources
                        .store
                        .get_for_project(&name, this.current_project.id().unwrap_or("temporary"))
                        .is_none();
                    let label = if missing {
                        rust_i18n::t!("ui.context.resource_missing", name = name.clone())
                            .to_string()
                    } else {
                        name.clone()
                    };
                    let change_owner = owner.clone();
                    let debug_name = name.clone();
                    panel = panel.child(
                        Checkbox::new(gpui_kit::ElementId::Name(
                            format!("context-resource-{id}-{name}").into(),
                        ))
                        .debug_selector(move || format!("context-resource-{debug_name}"))
                        .label(label)
                        .checked(selected.contains(&name))
                        .cursor(crate::ui::action_cursor(true))
                        .on_click(move |checked, _, cx| {
                            _ = change_owner.update(cx, |this, cx| {
                                this.link_context_resource(id, &name, *checked, cx)
                            });
                        }),
                    );
                }
                panel.into_any_element()
            })
    }
    pub(super) fn copy_context_reference(
        &mut self,
        id: u64,
        instruction: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.save_context_note(cx) {
            return;
        }
        // Ensure references also exist on older in-memory snapshots before copying.
        if self
            .mcp
            .context
            .iter()
            .any(|packet| packet.reference_id.is_empty())
            && !self.store_agent_context(self.mcp.context.clone(), cx)
        {
            return;
        }
        if let Some(packet) = self.mcp.context.iter().find(|packet| packet.id == id) {
            let project = self.current_project.id().unwrap_or("temporary");
            let text = if instruction {
                self.agent_reference_text(std::slice::from_ref(packet))
            } else {
                packet.uri(project)
            };
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            self.notify_user(
                rust_i18n::t!(if instruction {
                    "ui.context.copy_ready"
                } else {
                    "ui.context.copied"
                })
                .to_string(),
                cx,
            );
        }
    }
    pub(super) fn share_with_agent(&mut self, target: MenuTarget, cx: &mut Context<Self>) {
        let before = self.mcp.context.len();
        match target {
            MenuTarget::History(which) | MenuTarget::HistoryPane(which, _) => {
                self.row_agent_context(which, cx)
            }
            MenuTarget::Pane(_) => self.request_agent_context(cx),
            MenuTarget::Held => self.held_agent_context(cx),
            MenuTarget::Evidence(_) => self.evidence_agent_context(cx),
            _ => return,
        }
        if self.mcp.context.len() > before {
            let text = self.agent_reference_text(&self.mcp.context[before..]);
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
            self.notify_user(rust_i18n::t!("ui.context.shared").to_string(), cx);
        }
    }
    pub(super) fn link_context_resource(
        &mut self,
        id: u64,
        name: &str,
        linked: bool,
        cx: &mut Context<Self>,
    ) {
        if !self.save_context_note(cx) {
            return;
        }
        let mut packets = self.mcp.context.clone();
        let Some(packet) = packets.iter_mut().find(|packet| packet.id == id) else {
            return;
        };
        packet.linked_resources.retain(|value| value != name);
        if linked {
            packet.linked_resources.push(name.into());
        }
        self.store_agent_context(packets, cx);
    }
    pub(super) fn publish_context_resources(&self) {
        if let Some(bridge) = &self.mcp.bridge {
            let project = self.current_project.id().unwrap_or("temporary");
            bridge.set_context_resources(
                self.mcp
                    .context
                    .iter()
                    .map(|packet| (packet.uri(project), packet.label.clone()))
                    .collect(),
            );
        }
    }
    pub(super) fn context_for_agent(&self, packet: &Packet, full: bool) -> serde_json::Value {
        let project = self.current_project.id().unwrap_or("temporary");
        let mut value = if full {
            serde_json::to_value(packet).expect("Packet is serializable")
        } else {
            packet
                .read(project, Default::default())
                .expect("default summary read is valid")
        };
        value["uri"] = packet.uri(project).into();
        value["project_id"] = project.into();
        value["project"] = self.current_project.name().into();
        // Resource summaries never include credential values. Guides are read separately.
        value["linked_resources"] = packet
            .linked_resources
            .iter()
            .map(|name| {
                if self.resources.load_error.is_some() {
                    return serde_json::json!({"name":name,"status":"unavailable"});
                }
                self.resources
                    .store
                    .get_for_project(name, self.current_project.id().unwrap_or("temporary"))
                    .map(|resource| resource.summary(crate::project::now()))
                    .unwrap_or_else(|| serde_json::json!({"name":name,"status":"missing"}))
            })
            .collect::<Vec<_>>()
            .into();
        value
    }
    pub(super) fn read_context_for_agent(
        &self,
        packet: &Packet,
        read: crate::agent_context::ContextRead,
    ) -> Result<serde_json::Value, String> {
        let project = self.current_project.id().unwrap_or("temporary");
        let mut value = packet.read(project, read)?;
        let metadata = self.context_for_agent(packet, false);
        for key in ["project", "project_id", "linked_resources"] {
            value[key] = metadata[key].clone();
        }
        Ok(value)
    }
    pub(super) fn restore_agent_context(&mut self, cx: &mut Context<Self>) {
        self.mcp.context = Vec::new();
        self.mcp.deleted_context = None;
        if let Some(directory) = self.current_project.dir() {
            match crate::agent_context::load(&directory) {
                Ok(packets) => self.mcp.context = packets,
                Err(error) => self.report_failure(error, cx),
            }
        }
        self.mcp.selected_context = None;
        self.mcp.context_note_id = None;
        self.mcp.context_detail_open = false;
        self.mcp.context_resources_open = false;
        self.mcp.note_error = None;
        self.publish_context_resources();
    }
    pub(super) fn store_agent_context(
        &mut self,
        mut packets: Vec<Packet>,
        cx: &mut Context<Self>,
    ) -> bool {
        if packets.len() > crate::agent_context::MAX_PACKETS {
            self.report_failure(
                "Agent context holds at most 100 snapshots; remove an item first",
                cx,
            );
            return false;
        }
        for packet in &mut packets {
            if let Err(error) = packet.ensure_reference() {
                self.report_failure(error, cx);
                return false;
            }
        }
        if let Some(directory) = self.current_project.dir()
            && let Err(error) = crate::agent_context::save(&directory, &packets)
        {
            self.mcp.note_error = Some(error.clone());
            self.report_failure(error, cx);
            return false;
        }
        self.mcp.note_error = None;
        self.mcp.context = packets;
        self.publish_context_resources();
        cx.notify();
        true
    }
    fn share_packets(&mut self, mut packets: Vec<Packet>, cx: &mut Context<Self>) {
        if packets.is_empty() {
            return;
        }
        if !self.save_context_note(cx) {
            return;
        }
        let first = self
            .mcp
            .context
            .iter()
            .map(|packet| packet.id)
            .max()
            .unwrap_or(0)
            + 1;
        for (packet, id) in packets.iter_mut().zip(first..) {
            packet.id = id;
            packet.reference_id.clear();
        }
        let selected = packets.last().map(|packet| packet.id);
        let mut merged = self.mcp.context.clone();
        merged.extend(packets);
        if self.store_agent_context(merged, cx) {
            if let Some(id) = selected {
                self.choose_context(id, cx);
            }
            self.notify_user("Added to Agent context · MCP → Context", cx);
        }
    }
    pub(super) fn row_agent_context(&mut self, which: Which, cx: &mut Context<Self>) {
        let packets = self
            .menu_targets(which)
            .iter()
            .filter_map(|id| self.log.get(*id))
            .map(|entry| {
                let target = crate::net::Target::from_url(&format!(
                    "{}{}",
                    if entry.tls { "https://" } else { "http://" },
                    entry.host
                ));
                Packet {
                    source: rust_i18n::t!(
                        "ui.label.context_exchange",
                        p0 = (entry.tool.label()).to_string(),
                        p1 = (entry.id).to_string()
                    )
                    .to_string(),
                    label: format!("{} {}", entry.method, entry.target),
                    target,
                    request: entry.agent_request().to_string(),
                    response: entry.response.clone(),
                    captured_at: crate::logger::now_ms(),
                    exchange_id: Some(entry.id),
                    request_state: RequestState::Recorded,
                    response_relation: if entry.response.is_empty() {
                        ResponseRelation::Absent
                    } else {
                        ResponseRelation::SameExchange
                    },
                    ..Default::default()
                }
            })
            .collect();
        self.share_packets(packets, cx);
    }
    pub(super) fn request_agent_context(&mut self, cx: &mut Context<Self>) {
        let tab = self.active_tab();
        let packet = Packet {
            source: rust_i18n::t!("ui.label.context_draft", p0 = tab.id.to_string()).to_string(),
            label: derive_tab_label(tab.request.read(cx).text()),
            target: self.effective_target(tab, cx).unwrap_or_default(),
            request: tab.request.read(cx).text().into(),
            response: tab.raw_response.clone(),
            captured_at: crate::logger::now_ms(),
            response_relation: if tab.raw_response.is_empty() {
                ResponseRelation::Absent
            } else {
                ResponseRelation::PreviousSend
            },
            request_state: RequestState::Draft,
            ..Default::default()
        };
        self.share_packets(vec![packet], cx);
    }
    pub(super) fn held_agent_context(&mut self, cx: &mut Context<Self>) {
        self.flush_held_part(cx);
        let Some(held) = self.held_message() else {
            return;
        };
        let (request, response) = match held.direction {
            Direction::Request => (held.editor.read(cx).text().into(), String::new()),
            Direction::Response => (held.request.clone(), held.editor.read(cx).text().into()),
        };
        let packet = Packet {
            source: "Proxy intercept · held message".into(),
            label: derive_tab_label(&request),
            target: crate::net::parse_request(&request)
                .map(|parsed| crate::net::Target::from_url(&parsed.url))
                .unwrap_or_default(),
            request,
            response,
            captured_at: crate::logger::now_ms(),
            response_relation: if held.direction == Direction::Request {
                ResponseRelation::Absent
            } else {
                ResponseRelation::SameExchange
            },
            request_state: RequestState::Held,
            ..Default::default()
        };
        self.share_packets(vec![packet], cx);
    }
    pub(super) fn evidence_agent_context(&mut self, cx: &mut Context<Self>) {
        let Some(evidence) = self.shown_evidence() else {
            return;
        };
        let packet = Packet {
            source: "Finding evidence".into(),
            label: evidence.label.clone(),
            target: crate::net::parse_request(&evidence.request)
                .map(|parsed| crate::net::Target::from_url(&parsed.url))
                .unwrap_or_default(),
            request: evidence.request.clone(),
            response: evidence.response.clone(),
            captured_at: crate::logger::now_ms(),
            response_relation: if evidence.response.is_empty() {
                ResponseRelation::Absent
            } else {
                ResponseRelation::Unknown
            },
            request_state: RequestState::Evidence,
            ..Default::default()
        };
        self.share_packets(vec![packet], cx);
    }
    pub(super) fn context_note_changed(&self, cx: &App) -> bool {
        self.mcp
            .context_note_id
            .and_then(|id| self.mcp.context.iter().find(|packet| packet.id == id))
            .is_some_and(|packet| packet.note != self.mcp.context_note.read(cx).text())
    }
    pub(super) fn context_with_pending_note(&self, cx: &App) -> Vec<Packet> {
        let mut packets = self.mcp.context.clone();
        if let Some(id) = self.mcp.context_note_id
            && let Some(packet) = packets.iter_mut().find(|packet| packet.id == id)
        {
            packet.note = self.mcp.context_note.read(cx).text().to_string();
        }
        packets
    }
    pub(super) fn save_context_note(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.context_note_changed(cx) {
            return true;
        }
        let saved = self.store_agent_context(self.context_with_pending_note(cx), cx);
        if saved {
            self.notify_user("Saved note", cx);
        }
        saved
    }
    pub(super) fn close_mcp_context_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.save_context_note(cx) {
            return;
        }
        self.mcp.context_detail_open = false;
        self.mcp.context_resources_open = false;
        self.mcp.detail_find_open = false;
        self.close_host_find(super::message_host::Host::Mcp, window, cx);
        self.restore_focus = None;
        window.focus(&self.mcp.context_focus, cx);
        cx.notify();
    }
    pub(super) fn choose_context(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.save_context_note(cx) {
            return;
        }
        let Some(packet) = self.mcp.context.iter().find(|packet| packet.id == id) else {
            return;
        };
        self.mcp.context_detail_open = true;
        self.mcp.context_resources_open = false;
        self.mcp.selected_context = Some(id);
        self.mcp.context_note_id = Some(id);
        let note = packet.note.clone();
        self.mcp.context_note.update(cx, |editor, cx| {
            if editor.text() != note {
                editor.set_text(note, cx);
            }
        });
        if self.mcp.page == McpPage::Context {
            let request = packet.request.clone();
            let response = packet.response.clone();
            self.mcp.http = true;
            self.mcp.detail_find_open = false;
            self.mcp.raw_request = request.clone();
            self.mcp.raw_response = response.clone();
            let request = self.mcp.request_view.render(&request);
            let response = super::message_host::Host::Mcp.render_view(
                self.mcp.response_view,
                Pane::Response,
                &response,
            );
            self.mcp.detail_left.update(cx, |editor, cx| {
                if editor.text() != request {
                    editor.set_text(request, cx);
                }
            });
            self.mcp.detail_right.update(cx, |editor, cx| {
                if editor.text() != response {
                    editor.set_text(response, cx);
                }
            });
        }
        self.refresh_host_matches(super::message_host::Host::Mcp, cx);
        cx.notify();
    }
    pub(super) fn render_agent_context(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let theme = *theme;
        let width = self.mcp_content_width(window);
        let compact = ui::master_detail_compact(width, typography);
        let show_detail = self.mcp.context_detail_open;
        let mut list = ui::focusable_list("agent-context-list", &self.mcp.context_focus, &theme)
            .track_scroll(&self.mcp.context_scroll)
            .key_context("ReconList")
            .on_action(cx.listener(|this, _: &ListUp, window, cx| {
                this.move_list_selection(list_navigation::ListKind::Context, -1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDown, window, cx| {
                this.move_list_selection(list_navigation::ListKind::Context, 1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListOpen, window, cx| {
                this.open_list_selection(list_navigation::ListKind::Context, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDelete, window, cx| {
                this.delete_list_selection(list_navigation::ListKind::Context, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListUndoDelete, window, cx| {
                this.undo_context_delete(window, cx);
            }))
            .flex_1()
            .min_h_0()
            .px(px(ui::BAND_INSET))
            .overflow_y_scroll()
            .flex()
            .flex_col();
        let id_width = (self
            .mcp
            .context
            .iter()
            .map(|p| p.id)
            .max()
            .unwrap_or(0)
            .to_string()
            .len()
            + 1) as f32
            * f32::from(typography.ui_size)
            * 0.65
            + 16.0;
        for packet in &self.mcp.context {
            let id = packet.id;
            let row = ui::collection_table_row(
                div().id(("context-row", id)).w_full().px(ui::space().sm),
                self.mcp.selected_context == Some(id),
                Some(&self.mcp.context_focus),
                window,
                cx,
                &theme,
            )
            .text_size(typography.small);
            let row = row
                .h(px(ui::name_row_height(typography)))
                .text_size(typography.ui_size)
                .child(
                    ui::table_cell(Some(id_width.max(48.0)), true)
                        .text_color(theme.secondary)
                        .child(format!("#{id}")),
                )
                .child(
                    ui::table_cell(None, false)
                        .font_family(typography.ui.clone())
                        .child(div().truncate().child(packet.label.clone())),
                )
                .when(
                    !show_detail && width >= 1000.0 * f32::from(typography.ui_size) / 13.0,
                    |row| {
                        row.child(
                            ui::table_cell(Some(104.0), false)
                                .text_color(theme.secondary)
                                .child(crate::logger::stamp(
                                    packet.captured_at,
                                    crate::logger::now_ms(),
                                )),
                        )
                    },
                );
            list = list.child(
                ui::collection_table_row_button(
                    ("context-packet", id),
                    row,
                    self.mcp.selected_context == Some(id),
                    &self.mcp.context_focus,
                    window,
                    cx,
                    &theme,
                )
                .debug_selector(move || format!("context-packet-{id}"))
                .accessibility_label(format!("#{id} · {}", packet.label))
                .hint(ui::Tooltip::owned(packet.label.clone().into()))
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_context_menu(event.position, MenuTarget::AgentContext(id), cx);
                    }),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.choose_context(id, cx);
                    if this.mcp.context_detail_open && compact {
                        this.restore_focus =
                            Some(this.mcp.detail_left.read(cx).focus_handle.clone());
                    }
                })),
            );
        }
        let mut card = ui::card(&theme)
            .debug_selector(|| "context-master".into())
            .flex_1()
            .min_h_0()
            .when(self.can_undo_context_delete(), |card| {
                card.child(
                    div().flex().p(ui::space().sm).child(
                        ui::ButtonStyle::Bordered
                            .small_button("context-undo-delete", "Undo delete", None, true, cx)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.undo_context_delete(window, cx);
                            })),
                    ),
                )
            })
            .when(!compact || !show_detail, |card| {
                card.child(
                    div()
                        .p(ui::space().md)
                        .text_color(theme.secondary)
                        .child(items(self.mcp.context.len())),
                )
            });
        if self.mcp.context.is_empty() {
            return card
                .child(ui::empty_state(
                    "No shared context",
                    rust_i18n::t!("ui.context.empty_hint").to_string(),
                    Icon::Exchange,
                    &theme,
                    typography,
                ))
                .into_any_element();
        }
        card = card.when(!compact || !show_detail, |card| {
            card.child(div().flex_1().min_h_0().flex().flex_col().child(list))
        });
        if let Some(packet) = self
            .mcp
            .selected_context
            .and_then(|id| self.mcp.context.iter().find(|packet| packet.id == id))
            .filter(|_| show_detail)
        {
            let id = packet.id;
            let master = card;
            card = ui::card(&theme)
                .debug_selector(|| "context-detail".into())
                .flex_1()
                .min_w_0()
                .min_h_0();
            let relation = rust_i18n::t!(match packet.response_relation {
                ResponseRelation::Absent => "ui.context.response_absent",
                ResponseRelation::SameExchange => "ui.context.response_same_exchange",
                ResponseRelation::PreviousSend => "ui.context.response_previous_send",
                ResponseRelation::Unknown => "ui.context.response_unknown",
            })
            .to_string();
            let capture = rust_i18n::t!(
                "ui.label.context_capture",
                p0 = packet.source.to_string(),
                p1 = crate::logger::stamp(packet.captured_at, crate::logger::now_ms()).to_string()
            );
            let summary = format!("{capture} · {relation}");
            card = card.child(
                div()
                    .debug_selector(|| "context-packet-header".into())
                    .flex()
                    .flex_none()
                    .h(gpui_kit::px(ui::CARD_TITLE_HEIGHT))
                    .items_center()
                    .gap(ui::space().sm)
                    .px(gpui_kit::px(ui::BAND_INSET))
                    .border_b_1()
                    .border_color(theme.hairline())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .hint(ui::Tooltip::owned(summary.clone().into()))
                            .child(summary),
                    )
                    .on_mouse_down(
                        gpui_kit::MouseButton::Right,
                        cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            this.open_context_menu(
                                event.position,
                                MenuTarget::AgentContext(id),
                                cx,
                            );
                        }),
                    )
                    .child(
                        // The provenance strip is a compact header; its action is the small
                        // control so it keeps an inset above and below like the × beside it.
                        ui::ButtonStyle::Danger
                            .small_button("context-remove", "Remove", None, true, cx)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.remove_context_packet(id, cx);
                            })),
                    )
                    .child(
                        ui::icon_button("context-close", Icon::Close, false, &theme)
                            .debug_selector(|| "context-close".into())
                            .named("Close", Some("⎋"))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.close_mcp_context_detail(window, cx);
                            })),
                    ),
            );
            let dirty = self.context_note_changed(cx);
            card = card.child(
                div()
                    .flex_none()
                    .p(ui::space().sm)
                    .flex()
                    .flex_col()
                    .gap(ui::space().xs)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(ui::space().sm)
                            .child(
                                ui::ButtonStyle::Bordered
                                    .button(
                                        "context-copy-instruction",
                                        rust_i18n::t!("ui.context.copy_instruction").to_string(),
                                        None,
                                        true,
                                        cx,
                                    )
                                    .debug_selector(|| "context-copy-instruction".into())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.copy_context_reference(id, true, cx);
                                    })),
                            )
                            .child(self.context_resource_picker(id, &theme, typography, cx))
                            .child(
                                ui::toggle(
                                    "context-note-toggle",
                                    if self.mcp.context_note.read(cx).text().trim().is_empty()
                                        && !self.mcp.note_open
                                    {
                                        "Add instructions"
                                    } else {
                                        "Instructions"
                                    },
                                    Some(if self.mcp.note_open {
                                        Icon::ChevronUp
                                    } else {
                                        Icon::ChevronDown
                                    }),
                                    self.mcp.note_open,
                                    ui::ControlSize::Medium,
                                    &theme,
                                    typography,
                                    cx,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.mcp.note_open = !this.mcp.note_open;
                                        cx.notify();
                                    },
                                )),
                            )
                            .when(dirty || self.mcp.note_error.is_some(), |row| {
                                row.child(
                                    div()
                                        .flex_1()
                                        .text_size(typography.small)
                                        .text_color(if self.mcp.note_error.is_some() {
                                            theme.danger
                                        } else {
                                            theme.secondary
                                        })
                                        .child(crate::i18n::text(
                                            if self.mcp.note_error.is_some() {
                                                "Save failed"
                                            } else {
                                                "Unsaved changes"
                                            },
                                        )),
                                )
                            })
                            .when(
                                self.mcp.note_open || dirty || self.mcp.note_error.is_some(),
                                |row| {
                                    row.child(
                                        ui::ButtonStyle::Bordered
                                            .button(
                                                "context-save-note",
                                                "Save note",
                                                None,
                                                dirty,
                                                cx,
                                            )
                                            .debug_selector(|| "context-save-note".into())
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.save_context_note(cx);
                                            })),
                                    )
                                },
                            ),
                    )
                    .when(
                        !self.mcp.note_open
                            && !self.mcp.context_note.read(cx).text().trim().is_empty(),
                        |notes| {
                            notes.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(typography.small)
                                    .text_color(theme.secondary)
                                    .child(
                                        self.mcp
                                            .context_note
                                            .read(cx)
                                            .text()
                                            .lines()
                                            .find(|line| !line.trim().is_empty())
                                            .map(str::to_owned)
                                            .unwrap_or_else(|| {
                                                rust_i18n::t!("ui.context.instructions_hint")
                                                    .to_string()
                                            }),
                                    ),
                            )
                        },
                    )
                    .when(self.mcp.note_open, |notes| {
                        notes.child(
                            ui::editor_field(&self.mcp.context_note, window, &theme, cx)
                                .h(gpui_kit::rems(4.0)),
                        )
                    })
                    .children(self.mcp.note_error.as_ref().map(|error| {
                        div()
                            .text_size(typography.small)
                            .text_color(theme.danger)
                            .child(error.clone())
                    })),
            );
            card = card.child(self.render_mcp_messages(
                ["Request", "Response"],
                compact,
                &theme,
                typography,
                window,
                cx,
            ));
            if !compact {
                let (minimum, maximum) = ui::master_list_bounds(width, typography);
                let preferred = Workspace::split_size(
                    &self.mcp.context_split,
                    0,
                    self.settings.window.context_list_width,
                    300.0,
                    cx,
                );
                return ui::master_detail_split(
                    "context-split",
                    &self.mcp.context_split,
                    preferred,
                    (minimum, maximum),
                    master,
                    card,
                    &theme,
                )
                .into_any_element();
            }
        }
        card.into_any_element()
    }
    pub(super) fn open_context_page(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self
            .mcp
            .selected_context
            .or_else(|| self.mcp.context.first().map(|packet| packet.id))
        {
            self.choose_context(id, cx);
        }
    }
}
