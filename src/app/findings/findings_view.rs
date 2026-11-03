#[path = "findings_detail.rs"]
mod detail;
#[path = "findings_list.rs"]
mod list;
use super::presentation::{severity_colour, short_status};
#[path = "findings_edit.rs"]
mod editing;

use super::findings_evidence::EvidencePane;
use super::logger_view::Which;
use super::message_area::{header_row, views_row};
use super::tables::{self, Column, Row};
use super::{FINDINGS, Icon, MenuCommand, MenuEntry, MenuTarget, PANE_PAD, Workspace};
use super::{ListDelete, ListDown, ListOpen, ListUndoDelete, ListUp, list_navigation};
use crate::editor::Editor;
use crate::finding::{Evidence, Finding, Severity, Status};
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, ControlSize, Hint as _, Named};
use gpui_kit::{
    App, Context, Entity, SharedString, Subscription, TestSupportExt as _, div, prelude::*, px,
};
use serde::{Deserialize, Serialize};

#[cfg(feature = "snapshot")]
use gpui_kit::Focusable as _;
use gpui_kit::component::select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState};
use gpui_kit::component::{IndexPath, Sizable as _};

impl SelectItem for Status {
    type Value = Self;
    fn title(&self) -> SharedString {
        crate::i18n::finding_status(short_status(*self)).into()
    }
    fn value(&self) -> &Self {
        self
    }
    fn render(&self, _: &mut gpui_kit::Window, _: &mut App) -> impl gpui_kit::IntoElement {
        let index = *self as usize;
        div()
            .debug_selector(move || format!("finding-status-option-{index}"))
            .child(self.title())
    }
}
impl SelectItem for Severity {
    type Value = Self;
    fn title(&self) -> SharedString {
        crate::i18n::text(self.label()).into()
    }
    fn value(&self) -> &Self {
        self
    }
    fn render(&self, _: &mut gpui_kit::Window, cx: &mut App) -> impl gpui_kit::IntoElement {
        let theme = cx.global::<Theme>();
        let index = *self as usize;
        div()
            .debug_selector(move || format!("finding-severity-option-{index}"))
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .child(
                ui::status_dot(severity_colour(*self, theme), theme)
                    .debug_selector(|| "menu-dot".into()),
            )
            .child(self.title())
    }
}

fn findings_row_height(typography: &Typography) -> gpui_kit::Pixels {
    px(ui::name_row_height(typography))
}
fn findings_columns(
    width: f32,
    typography: &Typography,
    id_width: f32,
    filter: Filter,
) -> Vec<Column> {
    let scale = f32::from(typography.ui_size) / 13.0;
    let severity_width = if width < 520.0 * scale {
        32.0 * scale
    } else {
        96.0 * scale
    };
    let mut columns = vec![
        Column::new("severity", "Severity", Some(severity_width)),
        Column::new("id", "ID", Some(id_width)).numeric(),
        Column::new("title", "Title", None),
    ];
    if filter == Filter::All {
        columns.push(Column::new(
            "status",
            "Status",
            Some(if width < 520.0 * scale {
                84.0 * scale
            } else {
                104.0 * scale
            }),
        ));
    }
    columns
}
fn finding_text_width(
    text: &str,
    family: &SharedString,
    size: gpui_kit::Pixels,
    theme: &Theme,
    window: &gpui_kit::Window,
) -> gpui_kit::Pixels {
    let run = gpui_kit::TextRun {
        len: text.len(),
        font: gpui_kit::font(family.clone()),
        color: theme.label.into(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    window
        .text_system()
        .shape_line(text.to_owned().into(), size, &[run], None)
        .width
}

/// The tabs of the detail card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum FindingsTab {
    #[default]
    Details,
    Evidence,
    History,
}
impl FindingsTab {
    const ALL: [Self; 3] = [Self::Details, Self::Evidence, Self::History];
}

pub(crate) struct Editors {
    pub(super) id: u64,
    pub(super) title: Entity<Editor>,
    pub(super) description: Entity<Editor>,
    pub(super) document: Entity<super::markdown_document::MarkdownDocument>,
    _watches: Vec<Subscription>,
}

const FINDING_PICKER_RECENT: usize = 8;
pub(super) enum FindingsUndo {
    Finding {
        finding: Finding,
        index: usize,
    },
    Evidence {
        finding_id: u64,
        evidence: Evidence,
        index: usize,
    },
}

impl Workspace {
    pub(super) fn findings_content_height(&self, window: &gpui_kit::Window) -> f32 {
        f32::from(window.viewport_size().height)
            - ui::TOP_ROW_HEIGHT
            - ui::APPLICATION_MENU_HEIGHT
            - self.status_bar_height()
    }
    fn findings_stack_limits(&self, window: &gpui_kit::Window, cx: &App) -> (f32, f32, f32) {
        let typography = cx.global::<Typography>();
        let scale = f32::from(typography.ui_size) / 13.0;
        // Header, the search and filter rows, table heading and three full rows, so the empty
        // state still fits.
        let minimum = ui::CARD_TITLE_HEIGHT
            + 130.0 * scale
            + ui::TABLE_HEAD_HEIGHT
            + f32::from(findings_row_height(typography)) * 3.0;
        let height = self.findings_content_height(window);
        let detail_minimum = 160.0;
        let minimum = minimum.min((height - detail_minimum).max(0.0));
        (
            minimum,
            (height - detail_minimum).max(minimum),
            detail_minimum,
        )
    }
    /// (stacked, list width, list height, detail width, detail height).
    pub(super) fn findings_panel_room(
        &self,
        window: &gpui_kit::Window,
        cx: &App,
    ) -> (bool, f32, f32, f32, f32) {
        let width = self.page_width(window);
        let height = self.findings_content_height(window);
        let scale = f32::from(cx.global::<Typography>().ui_size) / 13.0;
        let stacked = width < 920.0 * scale;
        if stacked {
            if self.findings_detail_only(window, cx) {
                return (true, width, 0.0, width, height);
            }
            let (minimum, maximum, _) = self.findings_stack_limits(window, cx);
            let list_height = self
                .findings
                .ui
                .split_rows
                .read(cx)
                .sizes()
                .first()
                .copied()
                .map(f32::from)
                .or(self.settings.window.findings_list_height)
                .unwrap_or(height * 0.35)
                .clamp(minimum, maximum);
            // The detail card sits half a page inset below the list and keeps a 1 px edge.
            let inset = 0.0;
            (
                true,
                width,
                list_height,
                width,
                height - list_height - inset,
            )
        } else {
            let list_size = self
                .findings
                .ui
                .split_columns
                .read(cx)
                .sizes()
                .first()
                .copied()
                .map(f32::from)
                .or(self.settings.window.findings_list_width)
                .unwrap_or(420.0 * scale)
                .clamp(320.0 * scale, width - 560.0 * scale);
            let inset = 0.0;
            (false, list_size, height, width - list_size - inset, height)
        }
    }

    pub(super) fn findings_detail_only(&self, window: &gpui_kit::Window, cx: &App) -> bool {
        let scale = f32::from(cx.global::<Typography>().ui_size) / 13.0;
        let (list_minimum, _, _) = self.findings_stack_limits(window, cx);
        self.page_width(window) < 920.0 * scale
            && self.findings_content_height(window) < list_minimum + 320.0 * scale
    }

    pub(super) fn render_findings(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        self.ensure_editors(cx);
        self.ensure_evidence_pane(cx);
        let theme = *theme;
        let width = self.page_width(window);
        let height = if self.findings.ui.detail_open {
            self.findings_panel_room(window, cx).2
        } else {
            self.findings_content_height(window)
        };
        let room = (width, height);
        if self.findings.ui.last_list_room != Some(room) {
            self.findings.ui.last_list_room = Some(room);
            let ids = visible_findings(
                &self.findings.store.findings,
                self.findings.ui.filter,
                self.findings.ui.search.read(cx).text(),
                &self.findings.ui.severities,
                self.findings.ui.project.as_deref(),
            );
            if self.findings.ui.detail_open
                && !self.findings_detail_only(window, cx)
                && let Some(index) = ids
                    .iter()
                    .position(|f| Some(f.id) == self.findings.selected)
            {
                self.findings
                    .ui
                    .table_scroll
                    .scroll_to_item(index, gpui_kit::ScrollStrategy::Nearest);
            }
        }
        let body = if self.findings.ui.detail_open {
            use gpui_kit::component::{h_resizable, resizable_panel, v_resizable};
            let (stacked, list_width, list_height, _, _) = self.findings_panel_room(window, cx);
            let master = ui::page_card(
                &theme,
                self.render_findings_master(&theme, typography, list_width, window, cx),
            );
            let detail = if self.selected_finding().is_some() {
                self.render_finding_detail(&theme, typography, window, cx)
                    .into_any_element()
            } else {
                ui::work_panel(&theme)
                    .id("finding-empty-detail")
                    .debug_selector(|| "finding-empty-detail".into())
                    .size_full()
                    .min_h_0()
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .justify_end()
                            .p(ui::space().sm)
                            .child(
                                ui::icon_button("finding-empty-close", Icon::Close, false, &theme)
                                    .named("Close", Some("⎋"))
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.finish_finding_close(window, cx)
                                    })),
                            ),
                    )
                    .child(ui::empty_state(
                        "No findings match",
                        "Select a finding",
                        Icon::Search,
                        &theme,
                        typography,
                    ))
                    .into_any_element()
            };
            let detail = ui::page_card(&theme, detail);
            // Half a page inset on each side of a split keeps the cards one inset apart.
            let gap = px(PANE_PAD / 2.0);
            if self.findings_detail_only(window, cx) {
                div()
                    .id("findings-detail-only")
                    .debug_selector(|| "findings-detail-only".into())
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(div().flex_1().min_h_0().child(detail))
                    .into_any_element()
            } else if stacked {
                let (minimum, maximum, detail_minimum) = self.findings_stack_limits(window, cx);
                v_resizable("findings-stacked")
                    .with_state(&self.findings.ui.split_rows)
                    .with_handle_appearance(ui::message_split_handle(&theme))
                    .child(
                        resizable_panel()
                            .size(px(list_height))
                            .size_range(px(minimum)..px(maximum))
                            .pb(gap)
                            .child(master),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(detail_minimum)..px(f32::MAX))
                            .pt(gap)
                            .child(detail),
                    )
                    .into_any_element()
            } else {
                let scale = f32::from(typography.ui_size) / 13.0;
                h_resizable("findings-split")
                    .with_state(&self.findings.ui.split_columns)
                    .with_handle_appearance(ui::message_split_handle(&theme))
                    .child(
                        resizable_panel()
                            .size(px(list_width))
                            .size_range(px(320.0 * scale)..px(width - 560.0 * scale))
                            .pr(gap)
                            .child(master),
                    )
                    .child(
                        resizable_panel()
                            .size_range(px(560.0 * scale)..px(f32::MAX))
                            .pl(gap)
                            .child(detail),
                    )
                    .into_any_element()
            }
        } else {
            ui::page_card(
                &theme,
                self.render_findings_master(&theme, typography, width, window, cx),
            )
            .into_any_element()
        };
        div()
            .id("findings-page")
            .key_context("ReconFindings")
            .on_action(
                cx.listener(|this, _: &gpui_kit::base::input::Undo, window, cx| {
                    if (this.findings.ui.list_focus.is_focused(window)
                        || this.findings.ui.detail_focus.is_focused(window))
                        && this.documents.confirm_link.is_none()
                    {
                        this.undo_finding_change(cx);
                    } else {
                        cx.propagate();
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &ListUndoDelete, _, cx| {
                if this.documents.confirm_link.is_none() {
                    this.undo_finding_change(cx);
                }
            }))
            .debug_selector(|| "findings".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_row()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .p(px(PANE_PAD))
                    .child(body),
            )
            .into_any_element()
    }
    pub(super) fn close_finding_detail(
        &mut self,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) {
        if self.evidence_draft_has_content(cx) {
            self.report_failure("Add or cancel the evidence you are writing first", cx);
            return;
        }
        if !self.save_document(super::document_view::DocumentKind::Finding, cx) {
            return;
        }
        self.end_evidence_draft(cx);
        self.discard_finding_edits(cx);
        self.finish_finding_close(window, cx);
    }
    fn discard_finding_edits(&mut self, cx: &mut Context<Self>) {
        if self.findings.ui.new_draft.take().is_some() {
            self.findings.ui.detail_open = false;
            self.findings.selected = self
                .findings
                .ui
                .previous_selection
                .take()
                .filter(|id| self.findings.store.get(*id).is_some());
        }
        self.findings.editor = None;
        cx.notify();
    }
    fn finish_finding_close(&mut self, window: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        self.findings.ui.detail_open = false;
        if let Some(offset) = self.findings.ui.closed_list_offset.take() {
            self.findings.ui.list_scroll.set_offset(offset);
        }
        window.focus(&self.findings.ui.list_focus, cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub fn ask_delete_finding(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.findings.store.get(id).is_some() {
            self.delete_finding(id, cx);
        }
    }
    pub fn copy_finding_id(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.findings.store.get(id).is_none() {
            return;
        }
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(format!("#{id}")));
        self.notify_user(rust_i18n::t!("ui.finding.copied_id").to_string(), cx);
    }
    pub fn copy_finding_title(&mut self, id: u64, cx: &mut Context<Self>) {
        let Some(title) = self
            .findings
            .store
            .get(id)
            .map(|finding| finding.title.clone())
        else {
            return;
        };
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(title));
        self.notify_user("Copied title", cx);
    }
    pub(super) fn copy_finding_for_agent(&mut self, id: u64, cx: &mut Context<Self>) {
        if self
            .findings
            .editor
            .as_ref()
            .is_some_and(|editor| editor.id == id)
            && (self.finding_text_dirty(cx) || self.findings.ui.new_draft.is_some())
        {
            self.report_failure(
                rust_i18n::t!("ui.findings.share_save_first").to_string(),
                cx,
            );
            return;
        }
        if let Err(error) = self.retry_findings_save() {
            self.report_failure(error, cx);
            return;
        }
        let Some(finding) = self.findings.store.get(id) else {
            return;
        };
        let reference = finding.reference().uri();
        let title = finding
            .title
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(240)
            .collect::<String>();
        let mut text = rust_i18n::t!(
            "ui.findings.share_instruction",
            project = self.finding_project_name(finding),
            title = title,
            reference = reference,
            arguments =
                serde_json::json!({ "reference": reference, "part": "summary" }).to_string()
        )
        .to_string();
        if finding.reference().project == "temporary" {
            text.push_str(&format!(
                "\n\n{}",
                rust_i18n::t!("ui.context.temporary_reference")
            ));
        }
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(text));
        self.notify_user(rust_i18n::t!("ui.context.copied").to_string(), cx);
    }
    pub fn copy_finding_markdown(&mut self, id: u64, cx: &mut Context<Self>) {
        if !self.commit_finding_edits(cx) {
            return;
        }
        let Some(finding) = self.findings.store.get(id).cloned() else {
            return;
        };
        let report = crate::finding::markdown_report(
            std::slice::from_ref(&finding),
            &finding.title,
            &self.findings.store.redactions,
            &crate::logger::local_clock(crate::logger::now_ms()),
        );
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string(report));
        self.notify_user("Copied as Markdown", cx);
    }
    pub(super) fn finding_menu_entries(&self, id: u64) -> Vec<Option<MenuEntry>> {
        let mut entries = Vec::new();
        entries.push(Some(MenuEntry::new(
            rust_i18n::t!("ui.context.share").to_string(),
            "",
            MenuCommand::FindingCopyForAgent(id),
        )));
        entries.push(Some(MenuEntry::new(
            rust_i18n::t!("ui.finding.copy_id").to_string(),
            "",
            MenuCommand::FindingCopyId(id),
        )));
        entries.push(Some(MenuEntry::new(
            "Copy title",
            "",
            MenuCommand::FindingCopyTitle(id),
        )));
        entries.push(Some(MenuEntry::new(
            "Copy as Markdown",
            "",
            MenuCommand::FindingCopyMarkdown(id),
        )));
        entries.push(None);
        entries.extend(Severity::ALL.into_iter().rev().map(|severity| {
            Some(MenuEntry::new(
                severity.label(),
                "",
                MenuCommand::FindingSeverity(id, severity),
            ))
        }));
        entries.push(None);
        entries.push(Some(MenuEntry::new(
            "Delete",
            "",
            MenuCommand::FindingDelete(id),
        )));
        if self.findings.ui.undo.is_some() {
            entries.push(None);
            entries.extend(self.findings_undo_menu_entries());
        }
        entries
    }
    pub(super) fn findings_undo_menu_entries(&self) -> Vec<Option<MenuEntry>> {
        if let Some(label) = self.findings_undo_label() {
            vec![Some(MenuEntry::new(
                label,
                "⌘Z",
                MenuCommand::FindingUndoDelete,
            ))]
        } else {
            Vec::new()
        }
    }
    pub(super) fn findings_undo_label(&self) -> Option<&'static str> {
        self.findings.ui.undo.as_ref().map(|undo| match undo {
            FindingsUndo::Finding { .. } => "Undo delete finding",
            FindingsUndo::Evidence { .. } => "Undo delete evidence",
        })
    }
}

/// The least width of a dropdown value box.
const DROPDOWN_MIN_WIDTH: f32 = 110.0;

/// The chips above the findings list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Filter {
    #[default]
    All,
    Open,
    Confirmed,
    Closed,
}
impl Filter {
    pub(crate) const ALL: [Self; 4] = [Self::All, Self::Open, Self::Confirmed, Self::Closed];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Open => "Open",
            Self::Confirmed => "Confirmed",
            Self::Closed => "Closed",
        }
    }
    fn admits(self, status: Status) -> bool {
        match self {
            Self::All => true,
            Self::Open => Group::of(status) == Group::Open,
            Self::Confirmed => Group::of(status) == Group::Confirmed,
            Self::Closed => Group::of(status) == Group::Closed,
        }
    }
}

/// Status categories used for filtering and result counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Group {
    Open,
    Confirmed,
    Closed,
}
impl Group {
    pub(crate) const ORDER: [Self; 3] = [Self::Open, Self::Confirmed, Self::Closed];
    pub(crate) fn of(status: Status) -> Self {
        match status {
            Status::Open => Self::Open,
            Status::Confirmed => Self::Confirmed,
            Status::Remediated | Status::FalsePositive => Self::Closed,
        }
    }
}

/// The browse table and its keyboard navigation use one severity-first result set.
pub(super) fn visible_findings<'a>(
    findings: &'a [Finding],
    filter: Filter,
    query: &str,
    severities: &[Severity],
    project: Option<&str>,
) -> Vec<&'a Finding> {
    let query = query.trim().to_lowercase();
    let mut rows: Vec<_> = findings
        .iter()
        .filter(|finding| {
            filter.admits(finding.status)
                && matches_lowered(finding, &query)
                && (severities.is_empty() || severities.contains(&finding.severity))
                && project.is_none_or(|project| finding_project_id(finding) == project)
        })
        .collect();
    rows.sort_by(|a, b| {
        b.severity
            .cmp(&a.severity)
            .then_with(|| b.updated.cmp(&a.updated))
            .then_with(|| a.id.cmp(&b.id))
    });
    rows
}

/// The project a finding belongs to, as its references name it.
pub(crate) fn finding_project_id(finding: &Finding) -> &str {
    finding
        .project
        .as_ref()
        .map(|project| project.id.as_str())
        .unwrap_or("temporary")
}

/// Whether a finding's title, host or description contains `query`, ignoring case.
pub(crate) fn matches_query(finding: &Finding, query: &str) -> bool {
    matches_lowered(finding, &query.trim().to_lowercase())
}
/// [`matches_query`] for a query that is already trimmed and lowercased, so a list lowers it once.
fn matches_lowered(finding: &Finding, query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    if let Some(id) = query.strip_prefix('#') {
        return !id.is_empty()
            && id.bytes().all(|byte| byte.is_ascii_digit())
            && id.parse::<u64>().ok() == Some(finding.id);
    }
    finding.project.as_ref().is_some_and(|project| {
        project.name.to_lowercase().contains(query) || project.id.to_lowercase().contains(query)
    }) || finding.title.to_lowercase().contains(query)
        || finding.description.to_lowercase().contains(query)
        || finding
            .evidence
            .iter()
            .any(|item| item.host.to_lowercase().contains(query))
}

pub(crate) fn grouped_with_severities<'a>(
    findings: &'a [Finding],
    filter: Filter,
    query: &str,
    severities: &[Severity],
    project: Option<&str>,
) -> Vec<(Group, Vec<&'a Finding>)> {
    Group::ORDER
        .into_iter()
        .filter_map(|group| {
            let mut members: Vec<&Finding> = findings
                .iter()
                .filter(|finding| {
                    Group::of(finding.status) == group
                        && filter.admits(finding.status)
                        && matches_query(finding, query)
                        && (severities.is_empty() || severities.contains(&finding.severity))
                        && project.is_none_or(|project| finding_project_id(finding) == project)
                })
                .collect();
            members.sort_by(|a, b| {
                (b.severity as usize)
                    .cmp(&(a.severity as usize))
                    .then(b.updated.cmp(&a.updated))
            });
            (!members.is_empty()).then_some((group, members))
        })
        .collect()
}

/// The history, newest first, as the History tab lists it.
pub(crate) fn activity(finding: &Finding) -> Vec<&crate::finding::Change> {
    finding.history.iter().rev().collect()
}

/// Everything the Findings page keeps besides the findings themselves.
pub(crate) struct FindingsUi {
    restore_error: Option<String>,
    save_error: std::cell::RefCell<Option<String>>,
    pub(super) undo: Option<FindingsUndo>,
    /// The name field while the shown evidence is being renamed.
    pub(super) evidence_name: Option<Entity<Editor>>,
    /// Evidence being written by hand; the Evidence tab shows its form while this is set.
    pub(super) evidence_draft: Option<super::findings_evidence_form::EvidenceDraft>,
    /// Long Markdown code blocks expanded in the current finding, keyed by content.
    pub(super) expanded_code: std::collections::BTreeSet<u64>,
    markdown_extensions: gpui_kit::base::text::MarkdownExtensions,
    pub(super) severities: Vec<Severity>,
    pub(super) severity_filter_open: bool,
    /// The project the list is narrowed to; `None` lists every project.
    pub(super) project: Option<String>,
    pub(super) new_draft: Option<Finding>,
    previous_selection: Option<u64>,
    pub(super) detail_open: bool,
    pub(super) list_focus: gpui_kit::FocusHandle,
    pub(super) detail_focus: gpui_kit::FocusHandle,
    pub(super) list_scroll: gpui_kit::ScrollHandle,
    pub(super) history_scroll: gpui_kit::component::VirtualListScrollHandle,
    pub(super) table_scroll: gpui_kit::component::VirtualListScrollHandle,
    last_list_room: Option<(f32, f32)>,
    pub(super) closed_list_offset: Option<gpui_kit::Point<gpui_kit::Pixels>>,
    detail_scroll: gpui_kit::ScrollHandle,
    pub(super) split_columns: Entity<gpui_kit::component::ResizableState>,
    split_rows: Entity<gpui_kit::component::ResizableState>,
    pub(super) filter: Filter,
    pub(super) search: Entity<Editor>,
    /// Which of the finding's captures the Evidence tab shows.
    pub(super) index: usize,
    pub(super) pane: EvidencePane,
    /// The Status and Severity dropdown boxes, so focus can come back to them when their menu closes.
    pub(super) status: Entity<SelectState<SearchableVec<Status>>>,
    pub(super) severity: Entity<SelectState<SearchableVec<Severity>>>,
    #[cfg(feature = "snapshot")]
    pub(super) severity_focus: gpui_kit::FocusHandle,
    _select_watches: Vec<Subscription>,
    _watch: Subscription,
}
impl FindingsUi {
    #[cfg(feature = "snapshot")]
    pub(super) fn prepare_restore_error_snapshot(&mut self, error: Option<&str>) {
        self.restore_error = error.map(str::to_owned);
        self.save_error.borrow_mut().take();
    }
    pub(super) fn new(window: &mut gpui_kit::Window, cx: &mut Context<Workspace>) -> Self {
        let search = cx.new(|cx| {
            Editor::single_line(cx)
                .ui_font(true)
                .placeholder("Search findings")
        });
        let watch = cx.observe(&search, |_, _, cx| cx.notify());
        let status = cx.new(|cx| {
            SelectState::new(
                SearchableVec::from(vec![
                    Status::Open,
                    Status::Confirmed,
                    Status::Remediated,
                    Status::FalsePositive,
                ]),
                None,
                window,
                cx,
            )
        });
        let severity = cx.new(|cx| {
            // Highest first, the same order as the row menu and the severity filter.
            SelectState::new(
                SearchableVec::from(Severity::ALL.into_iter().rev().collect::<Vec<_>>()),
                None,
                window,
                cx,
            )
        });
        #[cfg(feature = "snapshot")]
        let severity_focus = severity.read(cx).focus_handle(cx);
        let split_columns = cx.new(|_| gpui_kit::component::ResizableState::default());
        let split_rows = cx.new(|_| gpui_kit::component::ResizableState::default());
        let watches = vec![
            cx.subscribe(
                &split_columns,
                |this, state, _: &gpui_kit::component::ResizablePanelEvent, cx| {
                    let Some(size) = state.read(cx).sizes().first().copied().map(f32::from) else {
                        return;
                    };
                    if this
                        .settings
                        .window
                        .findings_list_width
                        .is_some_and(|stored| (stored - size).abs() < 0.5)
                    {
                        return;
                    }
                    this.settings.window.findings_list_width = Some(size);
                    this.schedule_save(cx);
                    cx.notify();
                },
            ),
            cx.observe(&split_columns, |_, _, cx| cx.notify()),
            cx.observe(&split_rows, |_, _, cx| cx.notify()),
            Workspace::remember_split(
                &split_rows,
                0,
                96.0,
                |window| &mut window.findings_list_height,
                cx,
            ),
            cx.subscribe(
                &status,
                |this, _, event: &SelectEvent<SearchableVec<Status>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event
                        && let Some(id) = this.findings.selected
                    {
                        this.set_finding_status(id, *value, cx);
                    }
                },
            ),
            cx.subscribe(
                &severity,
                |this, _, event: &SelectEvent<SearchableVec<Severity>>, cx| {
                    if let SelectEvent::Confirm(Some(value)) = event
                        && let Some(id) = this.findings.selected
                    {
                        this.set_finding_severity(id, *value, cx);
                    }
                },
            ),
        ];
        let list_scroll = gpui_kit::ScrollHandle::new();
        let table_scroll = list_scroll.clone().into();
        Self {
            restore_error: None,
            save_error: std::cell::RefCell::new(None),
            undo: None,
            evidence_name: None,
            evidence_draft: None,
            expanded_code: Default::default(),
            markdown_extensions: super::document_view::markdown_extensions(
                super::document_view::DocumentKind::Finding,
                cx.entity().downgrade(),
            ),
            severities: Vec::new(),
            severity_filter_open: false,
            project: None,
            new_draft: None,
            previous_selection: None,
            detail_open: false,
            list_focus: cx.focus_handle().tab_stop(true),
            detail_focus: cx.focus_handle(),
            list_scroll,
            table_scroll,
            history_scroll: gpui_kit::component::VirtualListScrollHandle::new(),
            last_list_room: None,
            closed_list_offset: None,
            detail_scroll: Default::default(),
            split_columns,
            split_rows,
            filter: Filter::All,
            search,
            index: 0,
            pane: EvidencePane::new(cx),
            status,
            severity,
            #[cfg(feature = "snapshot")]
            severity_focus,
            _select_watches: watches,
            _watch: watch,
        }
    }
}

/// The second line of a list row.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum RowLine {
    /// The first evidence host (drawn in mono).
    Host(String),
    /// The absence of a capture; authors and dates belong in record info.
    Meta(String),
}
pub(crate) fn row_line(finding: &Finding, _now: u64) -> RowLine {
    match finding
        .evidence
        .first()
        .map(|item| item.host.clone())
        .filter(|host| !host.is_empty())
    {
        Some(host) => RowLine::Host(host),
        None => RowLine::Meta(crate::i18n::text("No evidence")),
    }
}
