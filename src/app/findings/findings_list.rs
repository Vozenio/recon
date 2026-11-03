use super::*;

impl Workspace {
    pub(in crate::app) fn finding_status_filter_labels(&self, cx: &App) -> Vec<String> {
        let query = self.findings.ui.search.read(cx).text();
        Filter::ALL
            .into_iter()
            .map(|option| {
                format!(
                    "{} {}",
                    crate::i18n::finding_status(option.label()),
                    grouped_with_severities(
                        &self.findings.store.findings,
                        option,
                        query,
                        &self.findings.ui.severities,
                        self.findings.ui.project.as_deref(),
                    )
                    .iter()
                    .map(|(_, members)| members.len())
                    .sum::<usize>()
                )
            })
            .collect()
    }
    pub(in crate::app) fn set_finding_status_filter(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some(option) = Filter::ALL.get(index) {
            self.findings.ui.filter = *option;
            self.schedule_save(cx);
            cx.notify();
        }
    }
    /// "All projects" followed by the open project and every project that owns a finding, by name.
    pub(in crate::app) fn finding_project_choices(&self) -> Vec<(Option<String>, String)> {
        let mut projects: Vec<(Option<String>, String)> = Vec::new();
        for finding in &self.findings.store.findings {
            let id = finding_project_id(finding);
            if !projects
                .iter()
                .any(|(known, _)| known.as_deref() == Some(id))
            {
                projects.push((Some(id.to_owned()), self.finding_project_name(finding)));
            }
        }
        // The open project is always offered, even before it owns a finding.
        let current = self.current_finding_project();
        if !projects
            .iter()
            .any(|(id, _)| id.as_deref() == Some(current.id.as_str()))
        {
            projects.push((Some(current.id), current.name));
        }
        if let Some(chosen) = &self.findings.ui.project
            && !projects.iter().any(|(id, _)| id.as_ref() == Some(chosen))
        {
            projects.push((Some(chosen.clone()), chosen.clone()));
        }
        projects.sort_by_key(|(_, name)| name.to_lowercase());
        projects.insert(0, (None, crate::i18n::text("All projects")));
        projects
    }
    pub(in crate::app) fn set_finding_project_filter(
        &mut self,
        index: usize,
        cx: &mut Context<Self>,
    ) {
        if let Some((project, _)) = self.finding_project_choices().into_iter().nth(index) {
            self.findings.ui.project = project;
            self.schedule_save(cx);
            cx.notify();
        }
    }
    pub(in crate::app) fn finding_project_filter_index(&self) -> usize {
        self.finding_project_choices()
            .iter()
            .position(|(id, _)| *id == self.findings.ui.project)
            .unwrap_or(0)
    }
    fn findings_project_filter(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let target = MenuTarget::FindingsProjects;
        let label = self
            .finding_project_choices()
            .into_iter()
            .nth(self.finding_project_filter_index())
            .map(|(_, name)| name)
            .unwrap_or_default();
        ui::filter_button_untranslated(
            "findings-project",
            label.into(),
            self.menu_is_open(target),
            theme,
            typography,
            cx,
        )
        .debug_selector(|| "findings-project".into())
        .max_w(gpui_kit::rems(14.0))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.open_anchored_menu(gpui_kit::point(px(0.0), px(0.0)), target, cx);
        }))
    }
    fn finding_severity_filter_label(&self) -> String {
        let chosen = &self.findings.ui.severities;
        if chosen.is_empty() || chosen.len() == Severity::ALL.len() {
            crate::i18n::text("All severities")
        } else if chosen.len() > 2 {
            rust_i18n::t!("ui.findings.severity_count", count = chosen.len()).to_string()
        } else {
            format!(
                "{}: {}",
                crate::i18n::text("Severity"),
                Severity::ALL
                    .into_iter()
                    .rev()
                    .filter(|severity| chosen.contains(severity))
                    .map(|severity| crate::i18n::text(severity.label()))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    }
    fn severity_filter(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        use gpui_kit::component::{checkbox::Checkbox, popover::Popover};
        let label = self.finding_severity_filter_label();
        let owner = cx.entity().downgrade();
        let open_owner = owner.clone();
        let theme = *theme;
        let typography = typography.clone();
        Popover::new("findings-severity-popover")
            .open(self.findings.ui.severity_filter_open)
            .on_open_change(move |open, _, cx| {
                _ = open_owner.update(cx, |this, cx| {
                    this.findings.ui.severity_filter_open = *open;
                    cx.notify();
                });
            })
            .trigger(
                ui::filter_button(
                    "findings-severity-filter",
                    label,
                    self.findings.ui.severity_filter_open,
                    &theme,
                    &typography,
                    cx,
                )
                .debug_selector(|| "findings-severity-filter".into()),
            )
            .content(move |_, _, cx| {
                let selected = owner
                    .upgrade()
                    .map(|view| view.read(cx).findings.ui.severities.clone())
                    .unwrap_or_default();
                let mut panel = div()
                    .debug_selector(|| "findings-severity-options".into())
                    .flex()
                    .flex_col()
                    .gap(ui::space().sm)
                    .min_w(gpui_kit::rems(12.0));
                for severity in Severity::ALL.into_iter().rev() {
                    let change_owner = owner.clone();
                    panel = panel.child(
                        Checkbox::new(("findings-severity-option", severity as usize))
                            .debug_selector(move || {
                                format!("findings-severity-option-{}", severity as usize)
                            })
                            .label(crate::i18n::text(severity.label()))
                            .checked(selected.contains(&severity))
                            .cursor(crate::ui::action_cursor(true))
                            .on_click(move |checked, _, cx| {
                                _ = change_owner.update(cx, |this, cx| {
                                    this.findings
                                        .ui
                                        .severities
                                        .retain(|value| *value != severity);
                                    if *checked {
                                        this.findings.ui.severities.push(severity);
                                    }
                                    this.schedule_save(cx);
                                    cx.notify();
                                });
                            }),
                    );
                }
                let clear_owner = owner.clone();
                panel.child(
                    ButtonStyle::Ghost
                        .button(
                            "findings-severity-clear",
                            "Clear filter",
                            None,
                            !selected.is_empty(),
                            cx,
                        )
                        .on_click(move |_, _, cx| {
                            _ = clear_owner.update(cx, |this, cx| {
                                this.findings.ui.severities.clear();
                                this.schedule_save(cx);
                                cx.notify();
                            });
                        }),
                )
            })
    }

    pub(super) fn render_findings_master(
        &self,
        theme: &Theme,
        typography: &Typography,
        width: f32,
        window: &mut gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Div {
        let selected = self.findings.selected;
        let count = self.findings.store.len();
        let filter = self.findings.ui.filter;
        let query = self.findings.ui.search.read(cx).text().to_string();
        let max_id = self
            .findings
            .store
            .findings
            .iter()
            .map(|finding| finding.id)
            .max()
            .unwrap_or(0);
        let id_width = f32::from(finding_text_width(
            &format!("#{max_id}"),
            &typography.ui,
            typography.small,
            theme,
            window,
        )) + ui::TABLE_CELL_INSET * 2.0;
        let columns = findings_columns(width, typography, id_width.max(44.0), filter);
        let visible: Vec<u64> = visible_findings(
            &self.findings.store.findings,
            filter,
            &query,
            &self.findings.ui.severities,
            self.findings.ui.project.as_deref(),
        )
        .into_iter()
        .map(|finding| finding.id)
        .collect();
        let search_focused = self
            .findings
            .ui
            .search
            .read(cx)
            .focus_handle
            .is_focused(window);
        let actions_target = MenuTarget::FindingsActions;
        let search = ui::collection_search(search_focused, self.findings.ui.search.clone(), theme)
            .debug_selector(|| "findings-search".into())
            .hint(ui::Tooltip::text("Filter title, host, text"));
        let header = ui::collection_header(
            search,
            div()
                .flex()
                .items_center()
                .gap(ui::space().xs)
                .child(self.more_menu_button("findings-actions", actions_target, theme, cx))
                .child(
                    ui::collection_new_button(
                        "new-finding",
                        "findings-new",
                        self.findings.ui.restore_error.is_none(),
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.new_finding(cx))),
                ),
        );
        let count_label = crate::app::result_count(visible.len(), count);
        let status_labels = self.finding_status_filter_labels(cx);
        let statuses = {
            let target = MenuTarget::FindingsStatuses;
            self.anchored_menu_button(
                ui::filter_button(
                    "findings-status-menu",
                    status_labels[filter as usize].clone(),
                    self.menu_is_open(target),
                    theme,
                    typography,
                    cx,
                )
                .debug_selector(|| "findings-status-menu".into()),
                target,
                cx,
            )
            .flex_none()
            .into_any_element()
        };
        let filters = ui::collection_filters(theme)
            .debug_selector(|| "findings-filters".into())
            .child(statuses)
            .child(self.severity_filter(theme, typography, cx))
            .child(
                div()
                    .relative()
                    .flex_none()
                    .child(self.findings_project_filter(theme, typography, cx))
                    .child(ui::anchor_probe(
                        self.menu_anchor(MenuTarget::FindingsProjects),
                    )),
            )
            .child(div().flex_1().min_w(ui::space().xs))
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "findings-result-count".into())
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(count_label),
            );
        let head = gpui_kit::base::TableHeader::new("findings-table-head")
            // Match the list focus border so every column shares exact leading/trailing edges.
            .border_l_1()
            .border_r_1()
            .border_color(gpui_kit::transparent_black())
            .flex_none()
            .child(
                gpui_kit::base::TableRow::new("findings-table-head-row", 1)
                    .h(px(ui::TABLE_HEAD_HEIGHT))
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(theme.hairline())
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                    .children(columns.iter().enumerate().map(|(index, column)| {
                        ui::table_cell_element(
                            gpui_kit::base::TableHead::new(
                                SharedString::from(format!("findings-head-{}", column.key)),
                                index + 1,
                            ),
                            column.width,
                            column.numeric,
                        )
                        .debug_selector(move || format!("findings-head-{}", column.key))
                        .aria_label(crate::i18n::text(column.name))
                        .child(if column.key == "severity" {
                            div()
                                .id("findings-severity-heading")
                                .flex()
                                .items_center()
                                .hint(ui::Tooltip::owned(crate::i18n::text("Severity").into()))
                                .child(ui::icon(
                                    Icon::Bolt,
                                    f32::from(typography.small),
                                    theme.secondary,
                                ))
                                .into_any_element()
                        } else {
                            div()
                                .min_w_0()
                                .truncate()
                                .child(crate::i18n::text(column.name))
                                .into_any_element()
                        })
                    })),
            );
        let mut list = ui::focusable_list("findings-list", &self.findings.ui.list_focus, theme)
            .test_support()
            .debug_selector(|| "findings-list".into())
            .key_context("ReconList")
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    if this.findings.ui.undo.is_some() {
                        cx.stop_propagation();
                        this.open_context_menu(event.position, MenuTarget::FindingsList, cx);
                    }
                }),
            )
            .on_action(cx.listener(|this, _: &ListUp, window, cx| {
                this.move_list_selection(list_navigation::ListKind::Findings, -1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDown, window, cx| {
                this.move_list_selection(list_navigation::ListKind::Findings, 1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListOpen, window, cx| {
                this.open_list_selection(list_navigation::ListKind::Findings, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDelete, window, cx| {
                this.delete_list_selection(list_navigation::ListKind::Findings, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListUndoDelete, _, cx| {
                this.undo_finding_change(cx);
            }))
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col();
        if self.findings.ui.restore_error.is_some() {
            list = list.child(
                ui::empty_state(
                    "Findings unavailable",
                    "The original file has been kept. Check the save error for details.",
                    Icon::Flag,
                    theme,
                    typography,
                )
                .child(
                    ButtonStyle::Bordered
                        .small_button("reload-findings", "Reload", None, true, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.restore_findings(cx))),
                ),
            );
        } else if self.findings.store.is_empty() {
            list = list.child(ui::empty_state(
                "No findings yet",
                "Capture evidence from the Logger, or run a passive scan.",
                Icon::Flag,
                theme,
                typography,
            ));
        } else {
            if visible.is_empty() {
                // The same recovery as Proxy and Logger: a search empty state with a
                // bordered button that clears every filter.
                list = list.child(
                    ui::empty_state(
                        "No findings match",
                        "Clear the search and filters to see every finding.",
                        Icon::Search,
                        theme,
                        typography,
                    )
                    .debug_selector(|| "findings-no-match".into())
                    .child(
                        ButtonStyle::Bordered
                            .button("findings-clear-filter", "Clear filters", None, true, cx)
                            .on_click(cx.listener(|this, _, _, cx| this.clear_findings_filter(cx))),
                    ),
                );
            } else {
                let height = findings_row_height(typography);
                let sizes = std::rc::Rc::new(vec![gpui_kit::size(px(0.0), height); visible.len()]);
                let ids = std::rc::Rc::new(visible.clone());
                let columns = columns.clone();
                let typography = typography.clone();
                let theme = *theme;
                let width = width - 4.0 - ui::BAND_INSET * 2.0;
                let body = gpui_kit::component::v_virtual_list(
                    cx.entity(),
                    "findings-table-rows",
                    sizes,
                    move |this, range, window, cx| {
                        range
                            .filter_map(|index| ids.get(index).copied().map(|id| (index, id)))
                            .filter_map(|(index, id)| {
                                this.findings.store.get(id).map(|finding| {
                                    this.finding_row(
                                        finding,
                                        index,
                                        selected,
                                        &columns,
                                        width,
                                        &theme,
                                        &typography,
                                        window,
                                        cx,
                                    )
                                })
                            })
                            .collect::<Vec<_>>()
                    },
                )
                .track_scroll(&self.findings.ui.table_scroll);
                list = list.child(
                    gpui_kit::base::TableBody::new("findings-table-body")
                        .flex_1()
                        .min_h_0()
                        .child(body),
                );
            }
        }
        ui::work_panel(theme)
            .flex_1()
            .min_w_0()
            .debug_selector(|| "findings-master".into())
            .child(header)
            .child(filters)
            .child(
                gpui_kit::base::Table::new("findings-table")
                    .debug_selector(|| "findings-table".into())
                    .accessibility_label(crate::i18n::text("Findings"))
                    .row_count(visible.len() + 1)
                    .column_count(columns.len())
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    // The same inset as the Resources rows, so a selected row sits inside the card.
                    .px(px(ui::BAND_INSET))
                    // Column headings label rows; with no findings there is nothing to label.
                    .when(!self.findings.store.is_empty(), |table| table.child(head))
                    .child(list),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn finding_row(
        &self,
        finding: &Finding,
        index: usize,
        selected: Option<u64>,
        columns: &[Column],
        width: f32,
        theme: &Theme,
        typography: &Typography,
        window: &gpui_kit::Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let id = finding.id;
        let theme = *theme;
        let severity_label = crate::i18n::text(finding.severity.label());
        let severity_marker = severity_label
            .chars()
            .next()
            .map(|character| character.to_string())
            .unwrap_or_else(|| "?".to_string());
        let title_width = width
            - columns
                .iter()
                .filter_map(|column| column.width)
                .sum::<f32>()
            - ui::TABLE_CELL_INSET * 2.0;
        ui::collection_table_row(
            gpui_kit::base::TableRow::new(("finding-row", id as usize), index + 2),
            selected == Some(id),
            Some(&self.findings.ui.list_focus),
            window,
            cx,
            &theme,
        )
        .h(findings_row_height(typography))
        .w_full()
        .text_size(typography.ui_size)
        .text_color(theme.label)
        .on_click(cx.listener(move |this, _, window, cx| {
            this.select_finding(id, cx);
            this.open_list_selection(list_navigation::ListKind::Findings, window, cx);
            if !this.findings_panel_room(window, cx).0 {
                window.focus(&this.findings.ui.list_focus, cx);
            }
        }))
        .on_mouse_down(
            gpui_kit::MouseButton::Right,
            cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if this.findings.selected != Some(id) {
                    this.select_finding(id, cx);
                }
                this.open_context_menu(event.position, MenuTarget::Finding(id), cx);
            }),
        )
        .children(columns.iter().enumerate().map(|(index, column)| {
            let cell = ui::table_cell_element(
                gpui_kit::base::TableCell::new(
                    (
                        SharedString::from(format!("finding-cell-{}", column.key)),
                        id as usize,
                    ),
                    index + 1,
                ),
                column.width,
                column.numeric,
            );
            match column.key {
                "severity" => {
                    let compact = column.width.is_some_and(|width| width < 48.0);
                    cell.aria_label(crate::i18n::text(finding.severity.label()))
                        .child(
                            div()
                                .id(("finding-severity-label", id as usize))
                                .debug_selector(move || format!("finding-severity-label-{id}"))
                                .flex()
                                .items_center()
                                .hint(ui::Tooltip::owned(severity_label.clone().into()))
                                .gap(ui::space().sm)
                                .child(ui::text_tile(
                                    severity_marker.clone(),
                                    severity_tile(finding.severity),
                                    typography,
                                ))
                                .when(!compact, |cell| {
                                    cell.child(
                                        div()
                                            .text_size(typography.small)
                                            .text_color(theme.secondary)
                                            .child(severity_label.clone()),
                                    )
                                }),
                        )
                        .into_any_element()
                }
                "id" => cell
                    .debug_selector(move || format!("finding-row-id-{id}"))
                    .font_family(typography.ui.clone())
                    .font_features(ui::tabular_figures())
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .justify_end()
                    .child(format!("#{id}"))
                    .into_any_element(),
                "title" => cell
                    .child(
                        div()
                            .id(("finding-title-text", id as usize))
                            .debug_selector(move || format!("finding-row-title-{id}"))
                            .min_w_0()
                            .w_full()
                            .truncate()
                            .when(
                                finding_text_width(
                                    &finding.title,
                                    &typography.ui,
                                    typography.ui_size,
                                    &theme,
                                    window,
                                ) > px(title_width),
                                |text| text.hint(ui::Tooltip::owned(finding.title.clone().into())),
                            )
                            .child(finding.title.clone()),
                    )
                    .into_any_element(),
                "status" => cell
                    .text_size(typography.small)
                    .text_color(if finding.status == Status::Remediated {
                        theme.success
                    } else {
                        theme.secondary
                    })
                    .child(crate::i18n::finding_status(short_status(finding.status)))
                    .into_any_element(),
                "host" => cell
                    .child(match row_line(finding, crate::logger::now_ms()) {
                        RowLine::Host(host) => div()
                            .debug_selector(move || format!("finding-row-host-{id}"))
                            .min_w_0()
                            .truncate()
                            .font_family(typography.ui.clone())
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(host),
                        RowLine::Meta(_) => div().text_color(theme.tertiary).child("—"),
                    })
                    .into_any_element(),
                "updated" => cell
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .font_features(ui::tabular_figures())
                    .child(crate::logger::stamp_relative(
                        finding.updated,
                        crate::logger::now_ms(),
                    ))
                    .into_any_element(),
                _ => cell.into_any_element(),
            }
        }))
        .into_any_element()
    }
}

fn severity_tile(severity: Severity) -> crate::theme::Tile {
    use crate::theme::Tile;
    match severity {
        Severity::Critical => Tile::Red,
        Severity::High => Tile::Orange,
        Severity::Medium => Tile::Yellow,
        Severity::Low => Tile::Blue,
        Severity::Info => Tile::Gray,
    }
}
