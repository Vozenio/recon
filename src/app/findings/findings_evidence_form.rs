//! Adding evidence by hand. The form is the evidence page itself, writable: a name and one more
//! field above the same cards a saved piece of evidence is read in.
use super::message_area::header_row;
use super::message_host::Host;
use super::{Pane, Workspace};
use crate::editor::Editor;
use crate::finding::{Evidence, EvidenceKind};
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Named as _};
use gpui_kit::{AnyElement, Context, Entity, IntoElement, Window, div, prelude::*, px};

const KINDS: [EvidenceKind; 2] = [EvidenceKind::Http, EvidenceKind::Text];
/// Page height around the cards: the name row and the button row.
const FORM_CHROME: f32 = 112.0;

/// What is being written. HTTP uses both cards of the evidence pane, text uses the response
/// card as its one body, so switching kind keeps what was typed.
pub(crate) struct EvidenceDraft {
    kind: EvidenceKind,
    name: Entity<Editor>,
    request: Entity<Editor>,
    response: Entity<Editor>,
}
impl EvidenceDraft {
    fn new(request: Entity<Editor>, response: Entity<Editor>, cx: &mut Context<Workspace>) -> Self {
        let line = |placeholder: &'static str, cx: &mut Context<Workspace>| {
            cx.new(|cx| {
                let mut editor = Editor::single_line(cx);
                editor.context = "EvidenceField";
                editor.placeholder = Some(placeholder.into());
                editor
            })
        };
        Self {
            kind: EvidenceKind::Http,
            name: line("Name", cx),
            request,
            response,
        }
    }
    fn body(&self, cx: &gpui_kit::App) -> (String, String) {
        let read = |editor: &Entity<Editor>| editor.read(cx).text().to_string();
        match self.kind {
            EvidenceKind::Http => (read(&self.request), read(&self.response)),
            EvidenceKind::Text => (String::new(), read(&self.response)),
        }
    }
    fn ready(&self, cx: &gpui_kit::App) -> bool {
        let (request, response) = self.body(cx);
        !self.name.read(cx).text().trim().is_empty()
            && !(request.trim().is_empty() && response.trim().is_empty())
    }
}

impl Workspace {
    pub(super) fn start_evidence_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.can_change_findings(cx) {
            return;
        }
        self.begin_evidence_draft(EvidenceKind::Http, cx);
        if let Some(draft) = &self.findings.ui.evidence_draft {
            window.focus(&draft.name.read(cx).focus_handle.clone(), cx);
        }
    }
    pub(in crate::app) fn begin_evidence_draft(
        &mut self,
        kind: EvidenceKind,
        cx: &mut Context<Self>,
    ) {
        let pane = &self.findings.ui.pane;
        let (request, response) = (pane.request.clone(), pane.response.clone());
        for editor in [&request, &response] {
            editor.update(cx, |editor, cx| {
                editor.editable = true;
                editor.set_text("", cx);
            });
        }
        let mut draft = EvidenceDraft::new(request, response, cx);
        draft.kind = kind;
        self.findings.ui.evidence_draft = Some(draft);
        self.apply_draft_wrap(cx);
        cx.notify();
    }
    /// Text wraps as it is typed; an exchange keeps its lines as they are.
    fn apply_draft_wrap(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = &self.findings.ui.evidence_draft else {
            return;
        };
        let wrap = draft.kind == EvidenceKind::Text;
        draft.response.update(cx, |editor, cx| {
            editor.set_wrap(wrap, cx);
            // Typed text has no lines to number; an exchange does.
            editor.set_line_numbers(!wrap, cx);
        });
    }
    pub(super) fn cancel_evidence_draft(&mut self, cx: &mut Context<Self>) {
        self.end_evidence_draft(cx);
    }
    /// Closes the form and hands the cards back to the saved evidence, read-only again.
    pub(in crate::app) fn end_evidence_draft(&mut self, cx: &mut Context<Self>) {
        let Some(draft) = self.findings.ui.evidence_draft.take() else {
            return;
        };
        for editor in [&draft.request, &draft.response] {
            editor.update(cx, |editor, cx| {
                editor.editable = false;
                editor.line_numbers = true;
                editor.set_text("", cx);
            });
        }
        self.findings.ui.pane.loaded = None;
        self.ensure_evidence_pane(cx);
        cx.notify();
    }
    fn choose_evidence_kind(&mut self, kind: EvidenceKind, cx: &mut Context<Self>) {
        if let Some(draft) = &mut self.findings.ui.evidence_draft {
            draft.kind = kind;
        }
        self.apply_draft_wrap(cx);
        cx.notify();
    }
    /// Whether the form holds anything typed, so leaving it would lose work.
    pub(in crate::app) fn evidence_draft_has_content(&self, cx: &gpui_kit::App) -> bool {
        self.findings
            .ui
            .evidence_draft
            .as_ref()
            .is_some_and(|draft| {
                let (request, response) = draft.body(cx);
                !draft.name.read(cx).text().trim().is_empty()
                    || !request.trim().is_empty()
                    || !response.trim().is_empty()
            })
    }
    fn commit_evidence_draft(&mut self, cx: &mut Context<Self>) {
        // A finding that is still a draft is saved first; evidence needs a stored finding.
        if self.findings.ui.new_draft.is_some() && !self.commit_finding_edits(cx) {
            return;
        }
        let Some(draft) = &self.findings.ui.evidence_draft else {
            return;
        };
        if !draft.ready(cx) {
            return;
        }
        let read = |editor: &Entity<Editor>| editor.read(cx).text().trim().to_string();
        let (request, response) = draft.body(cx);
        let now = crate::logger::now_ms();
        let mut evidence = Evidence::capture(
            read(&draft.name),
            // The host comes from the request itself.
            if draft.kind == EvidenceKind::Http {
                crate::format::header_value(&request, "host")
                    .map(|host| host.trim().to_string())
                    .unwrap_or_default()
            } else {
                String::new()
            },
            request,
            response,
            now,
        );
        evidence.kind = draft.kind;
        let Some(finding) = self
            .findings
            .selected
            .and_then(|id| self.findings.store.get_mut(id))
        else {
            return;
        };
        if !finding.attach_evidence(evidence, crate::finding::YOU, now) {
            self.report_failure("This evidence is already attached", cx);
            return;
        }
        self.findings.ui.index = finding.evidence.len() - 1;
        self.findings.ui.pane.info_open = false;
        self.end_evidence_draft(cx);
        self.save_findings_with_feedback(cx);
        cx.notify();
    }

    pub(super) fn render_evidence_form(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = *theme;
        let Some(draft) = &self.findings.ui.evidence_draft else {
            return div().into_any_element();
        };
        let kind = draft.kind;
        let field = |label: &'static str, editor: &Entity<Editor>, window: &Window| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(ui::space().xxs)
                .child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child(crate::i18n::text(label)),
                )
                .child(
                    ui::field(editor.read(cx).focus_handle.is_focused(window), &theme)
                        .w_full()
                        .child(editor.clone()),
                )
        };
        let mut tabs = ui::segment_tabs(
            "evidence-kind",
            KINDS.iter().position(|k| *k == kind).unwrap_or(0),
            ui::TabScale::Title,
            &theme,
            typography,
        )
        .selector("evidence-kind");
        for candidate in KINDS {
            tabs = tabs.tab(
                candidate.label(),
                format!("evidence-kind-{}", candidate.label()),
            );
        }
        let tabs =
            tabs.on_select(cx.listener(|this, index: &usize, _, cx| {
                this.choose_evidence_kind(KINDS[*index], cx)
            }));
        let fields = div()
            .flex_none()
            .flex()
            .gap(ui::space().sm)
            .px(px(ui::BAND_INSET))
            .pt(ui::space().xs)
            .child(field("Name", &draft.name, window));
        let editor_body =
            |editor: &Entity<Editor>| div().size_full().child(editor.clone()).into_any_element();
        let cards = if kind == EvidenceKind::Http {
            self.evidence_message_area(
                editor_body(&draft.request),
                editor_body(&draft.response),
                FORM_CHROME,
                &theme,
                typography,
                window,
                cx,
            )
        } else {
            // One card, the one a saved text is read in, with the same wrap and find tools.
            let card = self.message_pane_card(
                Host::Evidence,
                Pane::Response,
                div().into_any_element(),
                &theme,
                typography,
                window,
                cx,
            );
            let header = header_row("evidence")
                .child(
                    div()
                        .flex_none()
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .text_color(theme.label)
                        .child(crate::i18n::text("Text")),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(ui::space().xs)
                        .children(card.tools),
                )
                .h(px(ui::MESSAGE_HEADER_HEIGHT))
                .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
                .border_b_1()
                .border_color(theme.hairline());
            div()
                .size_full()
                .p(px(ui::BAND_INSET))
                .child(
                    ui::work_panel(&theme)
                        .size_full()
                        .child(header)
                        .children(card.find)
                        .child(div().flex_1().min_h_0().child(editor_body(&draft.response))),
                )
                .into_any_element()
        };
        let footer = div()
            .flex_none()
            .flex()
            .items_center()
            .justify_end()
            .gap(ui::space().sm)
            .px(px(ui::BAND_INSET))
            .pb(px(ui::BAND_INSET))
            .child(
                ButtonStyle::Bordered
                    .button("evidence-draft-cancel", "Cancel", None, true, cx)
                    .on_click(cx.listener(|this, _, _, cx| this.cancel_evidence_draft(cx))),
            )
            .child(
                ButtonStyle::Filled
                    .button(
                        "evidence-draft-add",
                        "Add evidence",
                        None,
                        draft.ready(cx),
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.commit_evidence_draft(cx))),
            );
        div()
            .debug_selector(|| "finding-evidence-form".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                header_row("evidence-form")
                    .h(px(ui::BAND_HEIGHT))
                    .child(div().flex_none().child(tabs))
                    .child(div().flex_1())
                    .child(
                        ui::icon_button(
                            "evidence-draft-close",
                            crate::assets::Icon::Close,
                            false,
                            &theme,
                        )
                        .named("Cancel", None)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_evidence_draft(cx))),
                    ),
            )
            .child(fields)
            .child(div().flex_1().min_h_0().child(cards))
            .child(footer)
            .into_any_element()
    }
}
