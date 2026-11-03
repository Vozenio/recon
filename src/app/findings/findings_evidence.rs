use super::message_area::{
    MIN_CARD_HEIGHT, MessageArea, MessageState, Place, REQUEST_MIN_WIDTH, RESPONSE_MIN_WIDTH,
    Split, SplitHold, divider_limits, header_row,
};
use super::message_host::Host;
use super::search::FindState;
use super::{
    MenuCommand, MenuEntry, MenuTarget, PANE_PAD, Pane, ResponseView, TextField, Workspace,
};
use crate::editor::Editor;
use crate::finding::{Evidence, EvidenceKind, Finding};
use crate::theme::{Theme, Typography};
use crate::ui::{self, Hint as _, Named as _};
use gpui_kit::component::ResizableState;
use gpui_kit::{
    AnyElement, Context, Entity, IntoElement, Subscription, TestSupportExt as _, Window, div,
    prelude::*, px,
};

/// Which capture the pane holds, so it is refilled only when that changes.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Loaded {
    finding: u64,
    index: usize,
    hash: String,
    request_len: usize,
}

/// The editors, view choice, find state and layout of the evidence cards.
pub(crate) struct EvidencePane {
    pub(super) request: Entity<Editor>,
    pub(super) response: Entity<Editor>,
    /// Text evidence reads in the interface font and wraps, so it has its own prose editor.
    pub(super) text: Entity<Editor>,
    pub(super) request_view: ResponseView,
    pub(super) response_view: ResponseView,
    pub(super) find: FindState,
    pub(super) message: MessageState,
    columns: Entity<ResizableState>,
    rows: Entity<ResizableState>,
    columns_hold: SplitHold,
    rows_hold: SplitHold,
    pub(super) loaded: Option<Loaded>,
    pub(super) info_open: bool,
    _subscriptions: Vec<Subscription>,
}
impl EvidencePane {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let find = FindState::new(cx);
        let typing = cx.observe(&find.query, |this, _, cx| {
            this.refresh_host_matches(Host::Evidence, cx)
        });
        Self {
            request: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            response: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            text: cx.new(|cx| {
                let mut editor = Editor::prose("", cx);
                editor.editable = false;
                editor.ui_font = true;
                editor
            }),
            request_view: ResponseView::Pretty,
            response_view: ResponseView::Pretty,
            find,
            message: MessageState::default(),
            columns: cx.new(|_| ResizableState::default()),
            rows: cx.new(|_| ResizableState::default()),
            columns_hold: SplitHold::default(),
            rows_hold: SplitHold::default(),
            loaded: None,
            info_open: false,
            _subscriptions: vec![typing],
        }
    }
}

const STRIP_LABEL_CHARS: usize = 28;
const EVIDENCE_INFO_HEIGHT: f32 = 132.0;
/// Page chrome above the evidence cards: title row, tab row, evidence strip, footer line.
const DETAIL_CHROME: f32 = ui::CARD_TITLE_HEIGHT
    + ui::CARD_VIEWS_HEIGHT
    + ui::BAND_HEIGHT
    + ui::STATUS_HEIGHT
    + PANE_PAD * 2.0;

impl Workspace {
    /// The capture the Evidence tab is showing.
    pub(super) fn shown_evidence(&self) -> Option<&Evidence> {
        self.findings
            .store
            .get(self.findings.selected?)?
            .evidence
            .get(self.findings.ui.index)
    }
    pub(super) fn evidence_on_screen(&self) -> bool {
        self.tool == super::FINDINGS
            && self.findings.ui.detail_open
            && self.findings.tab == super::findings_view::FindingsTab::Evidence
            && self.shown_evidence().is_some()
    }
    /// Keeps the pane's editors showing the selected capture.
    pub(super) fn ensure_evidence_pane(&mut self, cx: &mut Context<Self>) {
        if self.findings.ui.evidence_draft.is_some() {
            return;
        }
        let count = self
            .findings
            .selected
            .and_then(|id| self.findings.store.get(id))
            .map_or(0, |finding| finding.evidence.len());
        self.findings.ui.index = self.findings.ui.index.min(count.saturating_sub(1));
        let key = self.findings.selected.and_then(|finding| {
            self.shown_evidence().map(|item| Loaded {
                finding,
                index: self.findings.ui.index,
                hash: item.reference_id(),
                request_len: item.request.len(),
            })
        });
        if self.findings.ui.pane.loaded == key {
            return;
        }
        let pane = &self.findings.ui.pane;
        let (request, response) = (pane.request.clone(), pane.response.clone());
        let (request_text, response_text) = match self.shown_evidence() {
            Some(item) => (
                Host::Evidence.render_view(pane.request_view, Pane::Request, &item.request),
                Host::Evidence.render_view(pane.response_view, Pane::Response, &item.response),
            ),
            None => (String::new(), String::new()),
        };
        self.findings.ui.pane.loaded = key;
        self.findings.ui.pane.message.side = if request_text.is_empty() && !response_text.is_empty()
        {
            Pane::Response
        } else {
            Pane::Request
        };
        let text = self.findings.ui.pane.text.clone();
        let prose = match self.shown_evidence() {
            Some(item) if item.shown_kind() == EvidenceKind::Text => item.response.clone(),
            _ => String::new(),
        };
        text.update(cx, |editor, cx| editor.set_text(prose, cx));
        request.update(cx, |editor, cx| editor.set_text(request_text, cx));
        response.update(cx, |editor, cx| editor.set_text(response_text, cx));
        self.refresh_host_matches(Host::Evidence, cx);
    }
    pub fn select_finding_evidence(&mut self, index: usize, cx: &mut Context<Self>) {
        self.findings.ui.evidence_name = None;
        if self.findings.ui.index == index {
            return;
        }
        self.findings.ui.index = index;
        self.findings.ui.pane.info_open = false;
        self.ensure_evidence_pane(cx);
        cx.notify();
    }
    pub fn remove_finding_evidence(&mut self, id: u64, index: usize, cx: &mut Context<Self>) {
        if let Some(finding) = self.findings.store.get_mut(id)
            && index < finding.evidence.len()
        {
            let evidence = finding.evidence.remove(index);
            self.findings.ui.undo = Some(super::findings_view::FindingsUndo::Evidence {
                finding_id: id,
                evidence,
                index,
            });
            finding.record(
                crate::finding::YOU,
                "Evidence removed",
                crate::logger::now_ms(),
            );
            self.deleted("Evidence removed", super::Undo::Finding, cx);
            self.save_findings_with_feedback(cx);
            self.ensure_evidence_pane(cx);
            cx.notify();
        }
    }
    pub(super) fn evidence_menu_entries(&self, pane: Pane) -> Vec<Option<MenuEntry>> {
        let target = MenuTarget::Evidence(pane);
        let copy = Some(MenuCommand::Edit(
            super::EditOp::Copy,
            TextField::Evidence(pane),
        ));
        match pane {
            Pane::Request => self.message_menu_entries(
                target,
                [
                    copy,
                    None,
                    Some(MenuCommand::EvidenceToRepeater),
                    Some(MenuCommand::EvidenceToIntruder),
                    Some(MenuCommand::ToDecoder(target)),
                    None,
                    Some(MenuCommand::EvidenceAsCurl),
                    Some(MenuCommand::EvidenceUrl),
                    None,
                    Some(MenuCommand::EvidenceRename),
                ],
            ),
            Pane::Response => self.message_menu_entries(
                target,
                [
                    copy,
                    None,
                    Some(MenuCommand::EvidenceToComparer),
                    Some(MenuCommand::ToDecoder(target)),
                    None,
                    Some(MenuCommand::EvidenceUrl),
                    None,
                    Some(MenuCommand::EvidenceRename),
                ],
            ),
        }
    }
    pub(super) fn start_evidence_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(label) = self.shown_evidence().map(|item| item.label.clone()) else {
            return;
        };
        let field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("EvidenceName")
                .ui_font(true)
                .value(label, cx)
        });
        field.update(cx, |editor, cx| {
            editor.select_all(&crate::editor::SelectAll, window, cx)
        });
        self.restore_focus = Some(field.read(cx).focus_handle.clone());
        self.findings.ui.evidence_name = Some(field);
        cx.notify();
    }
    pub fn commit_evidence_name(
        &mut self,
        _: &super::CommitEvidenceName,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(field) = self.findings.ui.evidence_name.take() else {
            return;
        };
        let typed = field.read(cx).text().trim().to_string();
        let index = self.findings.ui.index;
        if let Some(finding) = self
            .findings
            .selected
            .and_then(|id| self.findings.store.get_mut(id))
            && let Some(item) = finding.evidence.get_mut(index)
            && !typed.is_empty()
            && item.label != typed
        {
            item.label = typed;
            finding.record(
                crate::finding::YOU,
                "Evidence renamed",
                crate::logger::now_ms(),
            );
            self.save_findings_with_feedback(cx);
        }
        cx.notify();
    }
    pub fn cancel_evidence_name(
        &mut self,
        _: &super::CancelEvidenceName,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.findings.ui.evidence_name.take().is_some() {
            cx.notify();
        }
    }
    pub(super) fn evidence_to_repeater(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.shown_evidence() else {
            return;
        };
        if !crate::inspect::is_http_message(&item.request) {
            return;
        }
        let (request, label) = (item.request.clone(), item.label.clone());
        self.new_tab_with(&request, cx);
        self.delivered(super::REPEATER, format!("Sent to Repeater · {label}"), cx);
    }
    pub(super) fn evidence_to_intruder(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.shown_evidence() else {
            return;
        };
        if !crate::inspect::is_http_message(&item.request) {
            return;
        }
        let request = item.request.clone();
        self.load_into_intruder(request, "Findings · evidence", cx);
    }
    pub(super) fn evidence_to_comparer(&mut self, cx: &mut Context<Self>) {
        let Some(item) = self.shown_evidence() else {
            return;
        };
        let raw = if item.response.is_empty() {
            item.request.clone()
        } else {
            item.response.clone()
        };
        self.load_into_comparer(raw, "Findings · evidence", cx);
    }
    pub(super) fn copy_evidence_as_curl(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.shown_evidence().map(|item| item.request.clone()) else {
            return;
        };
        self.copy_request_as_curl(&request, cx);
    }
    pub(super) fn copy_evidence_url(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.shown_evidence().map(|item| item.request.clone()) else {
            return;
        };
        match super::parse_request(&request) {
            Ok(parsed) => {
                cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(parsed.url));
                self.notify_user("Copied URL", cx);
            }
            Err(error) => self.report_failure(format!("Copy URL failed: {error}"), cx),
        }
    }
    /// The request and response cards of an exchange, with their layout and the room they get.
    /// `extra_chrome` is page height the caller spends around them.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn evidence_message_area(
        &self,
        request_body: AnyElement,
        response_body: AnyElement,
        extra_chrome: f32,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (width, height) = self.evidence_room(window, cx);
        let height = height - extra_chrome;
        let (request_floor, request_ceiling) =
            divider_limits(width, REQUEST_MIN_WIDTH, RESPONSE_MIN_WIDTH);
        let (rows_floor, rows_ceiling) = divider_limits(height, MIN_CARD_HEIGHT, MIN_CARD_HEIGHT);
        let pane = &self.findings.ui.pane;
        let even_width = (width / 2.0).clamp(request_floor, request_ceiling);
        let even_height = (height / 2.0).clamp(rows_floor, rows_ceiling);
        pane.columns_hold
            .keep(&pane.columns, even_width, width, window, cx);
        pane.rows_hold
            .keep(&pane.rows, even_height, height, window, cx);
        // While an exchange is being written its cards keep their wrap and find tools but not
        // the view tabs, which would redraw the saved capture over the typing.
        let drafting = self.findings.ui.evidence_draft.is_some();
        let mut request = self.message_pane_card(
            Host::Evidence,
            Pane::Request,
            request_body,
            theme,
            typography,
            window,
            cx,
        );
        let mut response = self.message_pane_card(
            Host::Evidence,
            Pane::Response,
            response_body,
            theme,
            typography,
            window,
            cx,
        );
        if drafting {
            request.views = div().into_any_element();
            response.views = div().into_any_element();
        }
        let area = MessageArea {
            width,
            place: Place::Evidence,
            request,
            response,
            columns: Split {
                state: pane.columns.clone(),
                size: even_width,
                range: request_floor..request_ceiling,
                rest_min: RESPONSE_MIN_WIDTH,
            },
            rows: Split {
                state: pane.rows.clone(),
                size: even_height,
                range: rows_floor..rows_ceiling,
                rest_min: MIN_CARD_HEIGHT,
            },
        };
        self.render_message_area(area, theme, typography, cx)
    }
    fn evidence_room(&self, window: &Window, cx: &gpui_kit::App) -> (f32, f32) {
        let (_, _, _, width, height) = self.findings_panel_room(window, cx);
        (
            width,
            height
                - DETAIL_CHROME
                - if self.findings.ui.pane.info_open {
                    EVIDENCE_INFO_HEIGHT
                } else {
                    0.0
                },
        )
    }
    /// What the layout settles on for the evidence cards (the Repeater's and the
    /// Logger's own downgrade rule), for [`Self::settle_message_area`].
    pub(super) fn evidence_layout(
        &self,
        window: &Window,
        cx: &gpui_kit::App,
    ) -> crate::settings::Layout {
        let (width, height) = self.evidence_room(window, cx);
        super::message_area::drawn_layout(self.settings.window.layout, width, height)
    }
    pub(super) fn render_evidence_tab(
        &self,
        finding: &Finding,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *theme;
        let id = finding.id;
        let index = self.findings.ui.index;
        if self.findings.ui.evidence_draft.is_some() {
            return self.render_evidence_form(&theme, typography, window, cx);
        }
        let Some(item) = finding.evidence.get(index) else {
            return div()
                .debug_selector(|| "finding-evidence-empty".into())
                .flex_1()
                .min_h_0()
                .child(
                    ui::empty_state(
                        "No evidence",
                        rust_i18n::t!("ui.evidence.add_hint"),
                        crate::assets::Icon::Flag,
                        &theme,
                        typography,
                    )
                    .child(
                        ui::ButtonStyle::Bordered
                            .button(
                                "finding-evidence-add-empty",
                                "Add evidence",
                                Some(crate::assets::Icon::Plus),
                                true,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.start_evidence_draft(window, cx)
                            })),
                    ),
                )
                .into_any_element();
        };
        let mut track = ui::segmented_track(&theme);
        for (at, other) in finding.evidence.iter().enumerate() {
            track = track.child(
                ui::segment(
                    ("finding-evidence", at),
                    strip_label(at, &other.label),
                    at == index,
                    &theme,
                    typography,
                    cx,
                )
                .hint(ui::Tooltip::owned(other.label.clone().into()))
                .on_click(cx.listener(move |this, _, _, cx| this.select_finding_evidence(at, cx))),
            );
        }
        let strip = div()
            .h(px(ui::BAND_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .pl(px(ui::BAND_INSET))
            .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
            .map(|strip| match &self.findings.ui.evidence_name {
                Some(field) => strip.child(
                    ui::field(field.read(cx).focus_handle.is_focused(window), &theme)
                        .debug_selector(|| "finding-evidence-name".into())
                        // Kit's own Escape binding wins inside the field, so catch it first.
                        .capture_key_down(cx.listener(
                            |this, event: &gpui_kit::KeyDownEvent, window, cx| {
                                if event.keystroke.key == "escape" {
                                    cx.stop_propagation();
                                    this.cancel_evidence_name(
                                        &super::CancelEvidenceName,
                                        window,
                                        cx,
                                    );
                                }
                            },
                        ))
                        .flex_1()
                        .min_w_0()
                        .h(px(ui::ControlSize::Medium.height()))
                        .child(field.clone()),
                ),
                None => strip.child(
                    div()
                        .id("finding-evidence-strip")
                        .debug_selector(|| "finding-evidence-strip".into())
                        .flex_1()
                        .min_w_0()
                        .overflow_x_scroll()
                        .child(div().flex().flex_none().child(track)),
                ),
            })
            .child(
                ui::icon_button(
                    "finding-evidence-add",
                    crate::assets::Icon::Plus,
                    false,
                    &theme,
                )
                .named("Add evidence", None)
                .on_click(cx.listener(|this, _, window, cx| this.start_evidence_draft(window, cx))),
            )
            .child(
                ui::toggle_button(
                    "finding-evidence-info",
                    crate::assets::Icon::Info,
                    self.findings.ui.pane.info_open,
                    &theme,
                )
                .debug_selector(|| "finding-evidence-info".into())
                .named("Evidence details", None)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.findings.ui.pane.info_open = !this.findings.ui.pane.info_open;
                    cx.notify();
                })),
            )
            .child(
                ui::icon_button(
                    "finding-evidence-rename",
                    crate::assets::Icon::Pencil,
                    false,
                    &theme,
                )
                .named("Rename evidence", None)
                .on_click(
                    cx.listener(|this, _, window, cx| this.start_evidence_rename(window, cx)),
                ),
            )
            .child(
                ui::icon_button(
                    ("finding-evidence-remove", index),
                    crate::assets::Icon::Trash,
                    false,
                    &theme,
                )
                .named("Remove evidence", None)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.remove_finding_evidence(id, index, cx)),
                ),
            );
        let content = |pane: Pane| {
            let raw = if pane == Pane::Request {
                &item.request
            } else {
                &item.response
            };
            if raw.is_empty() {
                div()
                    .debug_selector(move || {
                        if pane == Pane::Request {
                            "evidence-request-empty".into()
                        } else {
                            "evidence-response-empty".into()
                        }
                    })
                    .size_full()
                    .child(ui::empty_state(
                        rust_i18n::t!(if pane == Pane::Request {
                            "ui.evidence.no_request"
                        } else {
                            "ui.evidence.no_response"
                        }),
                        rust_i18n::t!("ui.evidence.missing_part"),
                        crate::assets::Icon::Exchange,
                        &theme,
                        typography,
                    ))
                    .into_any_element()
            } else {
                self.host_editor(Host::Evidence, pane).into_any_element()
            }
        };
        let body = |pane: Pane, content: AnyElement, cx: &mut Context<Self>| {
            div()
                .id(TextField::Evidence(pane).selector())
                .test_support()
                .size_full()
                .debug_selector(move || TextField::Evidence(pane).selector().into())
                .child(content)
                .on_mouse_down(
                    gpui_kit::MouseButton::Right,
                    cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.open_context_menu(event.position, MenuTarget::Evidence(pane), cx);
                    }),
                )
                .into_any_element()
        };
        let kind = item.shown_kind();
        let main: AnyElement = if kind == EvidenceKind::Http {
            let request_body = body(Pane::Request, content(Pane::Request), cx);
            let response_body = body(Pane::Response, content(Pane::Response), cx);
            self.evidence_message_area(
                request_body,
                response_body,
                0.0,
                &theme,
                typography,
                window,
                cx,
            )
        } else {
            let code = item.is_code();
            let detail = match (&item.path, &item.lines) {
                (Some(path), Some(lines)) => format!("{path}:{lines}"),
                (Some(path), None) => path.clone(),
                (None, Some(lines)) => format!("lines {lines}"),
                (None, None) => item.language.clone().unwrap_or_default(),
            };
            let title = "Text";
            let (tools, find, text_body) = if code {
                let card = self.message_pane_card(
                    Host::Evidence,
                    Pane::Response,
                    div().into_any_element(),
                    &theme,
                    typography,
                    window,
                    cx,
                );
                (
                    card.tools,
                    card.find,
                    body(Pane::Response, content(Pane::Response), cx),
                )
            } else {
                (
                    Vec::new(),
                    None,
                    div()
                        .size_full()
                        .px(ui::space().xs)
                        .child(self.findings.ui.pane.text.clone())
                        .into_any_element(),
                )
            };
            let header = header_row("evidence")
                .child(
                    div()
                        .flex_none()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(theme.label)
                        .child(crate::i18n::text(title)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(theme.secondary)
                        .child(gpui_kit::SharedString::from(detail)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(ui::space().xs)
                        .children(tools),
                )
                .h(px(ui::MESSAGE_HEADER_HEIGHT))
                .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
                .border_b_1()
                .border_color(theme.hairline());
            div()
                .debug_selector(|| "finding-evidence-single".into())
                .size_full()
                .p(px(PANE_PAD))
                .child(
                    ui::work_panel(&theme)
                        .size_full()
                        .child(header)
                        .children(find)
                        .child(div().flex_1().min_h_0().child(text_body)),
                )
                .into_any_element()
        };
        let intact = item.intact();
        let source = item
            .source
            .clone()
            .unwrap_or_else(|| rust_i18n::t!("ui.evidence.recorded").to_string());
        // The strip above already names the evidence and its details sit behind the info
        // button; this row only appears when the saved content no longer matches its hash.
        let footer = (!intact).then(|| {
            div()
                .debug_selector(|| "finding-evidence-changed".into())
                .h(px(ui::STATUS_HEIGHT))
                .flex_none()
                .flex()
                .items_center()
                .gap(ui::space().xs)
                .px(px(PANE_PAD))
                .border_t_1()
                .border_color(theme.hairline())
                .text_size(typography.small)
                .text_color(theme.danger)
                .child(ui::status_dot(theme.danger, &theme))
                .child(rust_i18n::t!("ui.evidence.changed").to_string())
        });
        let info = self.findings.ui.pane.info_open.then(|| {
            let mut info = div()
                .id("finding-evidence-metadata")
                .debug_selector(|| "finding-evidence-metadata".into())
                .h(px(EVIDENCE_INFO_HEIGHT))
                .flex_none()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(ui::space().xs)
                .px(px(PANE_PAD))
                .py(ui::space().sm)
                .border_t_1()
                .border_color(theme.hairline())
                .text_size(typography.small);
            for (key, value) in [
                ("ui.evidence.source", source),
                (
                    "ui.evidence.saved_at",
                    jiff::Timestamp::from_millisecond(item.at as i64)
                        .map(|stamp| {
                            stamp
                                .to_zoned(jiff::tz::TimeZone::system())
                                .strftime("%Y-%m-%d %H:%M:%S %:z")
                                .to_string()
                        })
                        .unwrap_or_else(|_| item.at.to_string()),
                ),
                ("ui.evidence.hash", item.hash.clone()),
                (
                    "ui.evidence.integrity",
                    rust_i18n::t!("ui.evidence.integrity_hint").to_string(),
                ),
            ] {
                info = info.child(
                    div()
                        .flex()
                        .gap(ui::space().sm)
                        .child(
                            div()
                                .w(px(84.0))
                                .flex_none()
                                .text_color(theme.secondary)
                                .child(rust_i18n::t!(key).to_string()),
                        )
                        .child(
                            div()
                                .id(gpui_kit::SharedString::from(format!("evidence-info-{key}")))
                                .flex_1()
                                .min_w_0()
                                .text_color(theme.label)
                                .when(key == "ui.evidence.hash", |value| {
                                    value.font_family(typography.mono.clone()).truncate()
                                })
                                .hint(ui::Tooltip::owned(value.clone().into()))
                                .child(value),
                        ),
                );
            }
            info
        });
        div()
            .debug_selector(|| "finding-evidence".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(strip)
            .child(div().flex_1().min_h_0().child(main))
            .children(footer)
            .children(info)
            .into_any_element()
    }
}

/// The strip tab for capture `at`: `#<n> METHOD <last path segment or host>`, middle-elided to
/// [`STRIP_LABEL_CHARS`]; the full label rides in the tooltip.
pub(crate) fn strip_label(at: usize, label: &str) -> String {
    let (method, target) = label.split_once(' ').unwrap_or(("", label));
    let target = target.trim();
    let without_scheme = target.split_once("://").map_or(target, |(_, rest)| rest);
    let (host, path) = without_scheme
        .split_once('/')
        .map_or((without_scheme, ""), |(host, path)| (host, path));
    let path = path.split(['?', '#']).next().unwrap_or("");
    let tail = path
        .rsplit('/')
        .find(|part| !part.is_empty())
        .unwrap_or(host);
    let head = if method.is_empty() {
        format!("#{}", at + 1)
    } else {
        format!("#{} {method}", at + 1)
    };
    elide_middle(&format!("{head} {tail}"), STRIP_LABEL_CHARS)
}

fn elide_middle(text: &str, chars: usize) -> String {
    let all: Vec<char> = text.chars().collect();
    if all.len() <= chars {
        return text.to_string();
    }
    let keep = chars.saturating_sub(1);
    let front = keep.div_ceil(2);
    let back = keep - front;
    let head: String = all[..front].iter().collect();
    let tail: String = all[all.len() - back..].iter().collect();
    format!("{head}…{tail}")
}
