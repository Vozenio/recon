use super::*;

impl Workspace {
    pub(super) fn render_finding_detail(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let finding = self
            .selected_finding()
            .cloned()
            .expect("a finding is selected");
        let id = finding.id;
        let editors = self.findings.editor.as_ref().expect("editors exist");
        let title_focused = editors.title.read(cx).focus_handle.is_focused(window);
        let title = div()
            .id("finding-title")
            .debug_selector(|| "finding-title-field".into())
            .flex_1()
            .min_w_0()
            .h(px(ControlSize::Medium.height()))
            // The editor brings its own sm of padding; the box steps left by that plus its border
            // so the title's text starts on the same line as the Status label and tabs below.
            .pr(ui::space().sm)
            .ml(px(-(ui::space().sm.to_f64() as f32 + 1.0)))
            .mr(ui::space().sm)
            .flex()
            .items_center()
            .rounded(theme.radius_compact)
            .border_1()
            .border_color(if title_focused {
                theme.accent.into()
            } else {
                gpui_kit::transparent_black()
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(editors.title.clone()),
            );
        let head = header_row("finding")
            .pr(px(ui::BAND_INSET - ui::ICON_OPTICAL))
            .child(title)
            .children(self.document_save_status(
                crate::app::document_view::DocumentKind::Finding,
                theme,
                typography,
                cx,
            ))
            .when(self.findings.tab == FindingsTab::Details, |head| {
                head.child(self.document_view_button(
                    crate::app::document_view::DocumentKind::Finding,
                    &editors.document,
                    theme,
                    cx,
                ))
            })
            .child(
                ui::icon_button("finding-delete", Icon::Trash, false, theme)
                    .named("Delete finding", None)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if this.findings.ui.new_draft.is_some() {
                            this.discard_finding_edits(cx);
                            this.finish_finding_close(window, cx);
                        } else {
                            this.ask_delete_finding(id, cx);
                        }
                    })),
            )
            .when(self.findings.ui.new_draft.is_none(), |head| {
                let target = MenuTarget::Finding(id);
                head.child(self.more_menu_button("finding-more", target, theme, cx))
            })
            .child(
                ui::icon_button("findings-back", Icon::Close, false, theme)
                    .named("Close", Some("⎋"))
                    .debug_selector(|| "findings-back".into())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.close_finding_detail(window, cx)),
                    ),
            );
        let tab = self.findings.tab;
        let tabs = ui::segment_tabs(
            "finding-tabs",
            FindingsTab::ALL
                .iter()
                .position(|candidate| *candidate == tab)
                .unwrap_or_default(),
            ui::TabScale::Section,
            theme,
            typography,
        )
        .selector("finding-tabs")
        .tab("Details", "finding-tab-details")
        .tab(
            if finding.evidence.is_empty() {
                crate::i18n::text("Evidence")
            } else {
                rust_i18n::t!(
                    "ui.label.evidence_count",
                    p0 = (finding.evidence.len()).to_string()
                )
                .to_string()
            },
            "finding-tab-evidence",
        )
        .tab(
            rust_i18n::t!(
                "ui.label.history_count",
                p0 = (finding.history.len()).to_string()
            )
            .to_string(),
            "finding-tab-history",
        )
        .on_select(cx.listener(|this, index: &usize, _, cx| {
            this.findings.tab = FindingsTab::ALL[*index];
            cx.notify();
        }));
        let tools = if tab == FindingsTab::Details {
            self.finding_property_controls(&finding, theme, window, cx)
        } else {
            Vec::new()
        };
        let body = match tab {
            FindingsTab::Details => self.details_tab(typography, window, cx),
            FindingsTab::Evidence => {
                self.render_evidence_tab(&finding, theme, typography, window, cx)
            }
            FindingsTab::History => self.history_tab(&finding, theme, typography, cx),
        };
        ui::work_panel(theme)
            .id("finding-detail-page")
            .track_focus(&self.findings.ui.detail_focus)
            .key_context("ReconFindings")
            .debug_selector(|| "finding-detail".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(head)
            .child(views_row("finding", tabs, tools, theme))
            .child(body)
    }

    /// Status and Severity as compact controls for the tab row.
    fn finding_property_controls(
        &self,
        finding: &Finding,
        theme: &Theme,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> Vec<gpui_kit::AnyElement> {
        let status = &self.findings.ui.status;
        let severity = &self.findings.ui.severity;
        if status.read(cx).selected_value() != Some(&finding.status) {
            status.update(cx, |state, cx| {
                state.set_selected_index(Some(IndexPath::new(finding.status as usize)), window, cx)
            });
        }
        if severity.read(cx).selected_value() != Some(&finding.severity) {
            severity.update(cx, |state, cx| {
                state.set_selected_index(
                    Some(IndexPath::new(
                        Severity::ALL.len() - 1 - finding.severity as usize,
                    )),
                    window,
                    cx,
                )
            });
        }
        let height = px(ui::TAB_CARD_HEIGHT);
        macro_rules! field {
            ($selector:expr, $select:expr) => {
                div().debug_selector(|| $selector.into()).child(
                    $select
                        .bg(theme.control_fill())
                        .border_0()
                        .rounded(theme.radius_full())
                        .small()
                        .min_w(px(DROPDOWN_MIN_WIDTH))
                        .h(height)
                        .cursor(crate::ui::action_cursor(true)),
                )
            };
        }
        vec![
            field!(
                "finding-status-field",
                Select::new(status).accessibility_label(crate::i18n::text("Status"))
            )
            .into_any_element(),
            field!(
                "finding-severity-field",
                Select::new(severity).accessibility_label(crate::i18n::text("Severity"))
            )
            .into_any_element(),
        ]
    }

    fn details_tab(
        &self,
        typography: &Typography,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let editors = self.findings.editor.as_ref().expect("editors exist");
        let description_field = div()
            .id("finding-description-field")
            .test_support()
            .debug_selector(|| "finding-description-field".into())
            .size_full()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .child(
                div()
                    .debug_selector(|| "finding-description-preview-body".into())
                    .flex_1()
                    .min_h_0()
                    .child(editors.document.clone()),
            );
        let short = self.findings_panel_room(window, cx).4 < 300.0;
        div()
            .id("finding-details")
            .debug_selector(|| "finding-details".into())
            .flex_1()
            .min_h_0()
            .p(px(PANE_PAD))
            .flex()
            .flex_col()
            .when(short, |body| {
                body.overflow_y_scroll()
                    .track_scroll(&self.findings.ui.detail_scroll)
            })
            .gap(px(PANE_PAD))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .when(short, |field| {
                        field.flex_none().h(typography.ui_size * 14.0)
                    })
                    .child(description_field),
            )
            .into_any_element()
    }

    fn history_tab(
        &self,
        finding: &Finding,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        const COLUMNS: [Column; 3] = [
            Column::new("time", "Time", Some(128.0)),
            Column::new("by", "By", Some(128.0)),
            Column::new("what", "Change", None),
        ];
        let rows: Vec<Row> = activity(finding)
            .into_iter()
            .enumerate()
            .map(|(index, change)| Row {
                id: index as u64,
                cells: vec![
                    when(change.at).into(),
                    if change.by.is_empty() {
                        crate::finding::YOU.into()
                    } else {
                        SharedString::from(change.by.clone())
                    },
                    SharedString::from(change.what.clone()),
                ],
                accent: None,
                menu: None,
            })
            .collect();
        div()
            .debug_selector(|| "finding-history".into())
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                tables::table(
                    "finding-history",
                    &COLUMNS,
                    rows,
                    None,
                    |_, _, _| {},
                    theme,
                    typography,
                    cx,
                    &self.findings.ui.history_scroll,
                )
                .flex_1(),
            )
            .into_any_element()
    }
}

/// A timestamp as people read it: `HH:MM` today, `8 Oct 13:24` earlier (see `logger::stamp`).
fn when(at: u64) -> String {
    crate::logger::stamp(at, crate::logger::now_ms())
}
