use super::*;
use crate::assets::Icon;
use crate::project::{ProjectMeta, ProjectStats, StatsKey};
use crate::theme::{Theme, Typography, mix};
use crate::ui::{self, ButtonStyle, Hint as _, Named as _};
use gpui_kit::TestSupportExt as _;
use gpui_kit::{
    AnyElement, Context, Div, Entity, FontWeight, IntoElement, SharedString, Subscription, Window,
    div, prelude::*, px,
};
const LIST_WIDTH: f32 = 300.0;
const PROP_LABEL_WIDTH: f32 = 112.0;
const PROP_HEIGHT: f32 = 32.0;
/// Cached numbers for one project; `key` says which file state they describe.
#[derive(Default)]
pub(super) struct StatsSlot {
    pub(super) key: Option<StatsKey>,
    pub(super) stats: Option<ProjectStats>,
    pub(super) pending: bool,
    /// How many times the files were actually re-read.
    pub(super) computed: usize,
}
pub(super) struct ProjectsPanel {
    pub(super) list: Vec<ProjectMeta>,
    pub(super) selected: Option<String>,
    pub(super) renaming: Option<String>,
    pub(super) creating: bool,
    pub(super) detail_open: bool,
    pub(super) confirm_delete: Option<String>,
    pub(super) show_archived: bool,
    pub(super) stats: std::collections::HashMap<String, StatsSlot>,
    pub(super) filter: Entity<Editor>,
    pub(super) name_field: Entity<Editor>,
    pub(super) scroll: gpui_kit::ScrollHandle,
    pub(super) focus: gpui_kit::FocusHandle,
    split: Entity<gpui_kit::component::ResizableState>,
    _subs: Vec<Subscription>,
}
impl ProjectsPanel {
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let filter = cx.new(|cx| {
            Editor::single_line(cx)
                .context("ProjectFilter")
                .ui_font(true)
                .placeholder("Filter projects")
        });
        let name_field = cx.new(|cx| {
            Editor::single_line(cx)
                .context("ProjectName")
                .ui_font(true)
                .placeholder("Project name")
        });
        let refilter = cx.observe(&filter, |this, _, cx| {
            this.schedule_save(cx);
            cx.notify();
        });
        let split = cx.new(|_| gpui_kit::component::ResizableState::default());
        let resized =
            Workspace::remember_split(&split, 0, 1.0, |window| &mut window.projects_list_width, cx);
        Self {
            list: Vec::new(),
            selected: None,
            renaming: None,
            creating: false,
            detail_open: false,
            confirm_delete: None,
            show_archived: false,
            stats: Default::default(),
            filter,
            name_field,
            scroll: Default::default(),
            focus: cx.focus_handle().tab_stop(true),
            split,
            _subs: vec![refilter, resized],
        }
    }
}
impl Workspace {
    fn move_project_selection(
        &mut self,
        delta: isize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let visible = self.visible_projects(cx);
        let current = self
            .selected_project(cx)
            .and_then(|selected| visible.iter().position(|p| p.id == selected.id));
        let Some(next) = super::list_navigation::next_selection(current, visible.len(), delta)
        else {
            return;
        };
        self.projects.selected = Some(visible[next].id.clone());
        self.projects
            .scroll
            .scroll_to_item(next * 2 + usize::from(self.current_project.is_temporary()));
        window.focus(&self.projects.focus, cx);
        self.refresh_project_stats(cx);
        self.schedule_save(cx);
        cx.notify();
    }
    pub(super) fn refresh_projects(&mut self) {
        let mut index = crate::project::load_index();
        index.projects.sort_by(|a, b| {
            a.archived
                .cmp(&b.archived)
                .then(b.last_opened.cmp(&a.last_opened))
                .then(a.name.cmp(&b.name))
        });
        self.projects.list = index.projects;
    }
    pub(super) fn new_project_from_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.projects.creating = true;
        self.projects.renaming = None;
        self.projects.confirm_delete = None;
        let base = self.unique_default_name("New project");
        self.prime_name_field(&base, window, cx);
        cx.notify();
    }
    pub(super) fn begin_project_rename(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .projects
            .list
            .iter()
            .find(|meta| meta.id == id)
            .map(|meta| meta.name.clone())
            .unwrap_or_default();
        self.projects.creating = false;
        self.projects.selected = Some(id.to_string());
        self.projects.renaming = Some(id.to_string());
        self.prime_name_field(&name, window, cx);
        cx.notify();
    }
    fn prime_name_field(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let field = self.projects.name_field.clone();
        let text = text.to_string();
        field.update(cx, |editor, cx| {
            editor.set_text(text, cx);
            editor.select_all(&editor::SelectAll, window, cx);
        });
        self.restore_focus = Some(field.read(cx).focus_handle.clone());
    }
    pub(super) fn commit_project_rename_action(
        &mut self,
        _: &CommitProjectRename,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.commit_project_rename(cx);
    }
    pub(super) fn cancel_project_rename_action(
        &mut self,
        _: &CancelProjectRename,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_project_rename(cx);
    }
    pub(super) fn cancel_project_rename(&mut self, cx: &mut Context<Self>) {
        self.projects.creating = false;
        self.projects.renaming = None;
        cx.notify();
    }
    pub(super) fn commit_project_rename(&mut self, cx: &mut Context<Self>) {
        let name = self.projects.name_field.read(cx).text().trim().to_string();
        if self.projects.creating {
            if !name.is_empty() {
                if self.create_project(&name, cx).is_ok() {
                    self.projects.creating = false;
                    self.refresh_projects();
                }
            } else {
                self.projects.creating = false;
            }
            cx.notify();
            return;
        }
        let Some(id) = self.projects.renaming.take() else {
            return;
        };
        if !name.is_empty() {
            self.rename_project(&id, &name, cx);
        }
        self.refresh_projects();
        cx.notify();
    }
    pub(super) fn save_temporary_from_ui(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let base = self.unique_default_name("Untitled project");
        if let Some(meta) = self.save_temporary_as(&base, cx) {
            self.refresh_projects();
            self.begin_project_rename(&meta.id, window, cx);
        }
    }
    fn unique_default_name(&self, base: &str) -> String {
        let taken: std::collections::HashSet<&str> =
            self.projects.list.iter().map(|m| m.name.as_str()).collect();
        if !taken.contains(base) {
            return base.to_string();
        }
        let mut n = 2;
        loop {
            let candidate = format!("{base} {n}");
            if !taken.contains(candidate.as_str()) {
                return candidate;
            }
            n += 1;
        }
    }
    pub(super) fn toggle_show_archived(&mut self, cx: &mut Context<Self>) {
        self.projects.show_archived = !self.projects.show_archived;
        self.schedule_save(cx);
        cx.notify();
    }
    pub(super) fn visible_projects(&self, cx: &App) -> Vec<ProjectMeta> {
        let needle = self.projects.filter.read(cx).text().trim().to_lowercase();
        self.projects
            .list
            .iter()
            .filter(|meta| self.projects.show_archived || !meta.archived)
            .filter(|meta| needle.is_empty() || meta.name.to_lowercase().contains(&needle))
            .cloned()
            .collect()
    }
    /// The project the detail card shows: the clicked one if still listed, else the open one, else the first.
    pub(super) fn selected_project(&self, cx: &App) -> Option<ProjectMeta> {
        let visible = self.visible_projects(cx);
        let pick = |id: Option<&str>| visible.iter().find(|meta| Some(meta.id.as_str()) == id);
        pick(self.projects.selected.as_deref())
            .or_else(|| pick(self.current_project.id()))
            .or_else(|| visible.first())
            .cloned()
    }
    /// Re-reads the stats of every closed project whose files changed, off the UI thread.
    pub(super) fn refresh_project_stats(&mut self, cx: &mut Context<Self>) {
        let current = self.current_project.id().map(str::to_string);
        let listed: std::collections::HashSet<&str> =
            self.projects.list.iter().map(|m| m.id.as_str()).collect();
        self.projects
            .stats
            .retain(|id, _| listed.contains(id.as_str()));
        let selected = self.projects.selected.clone();
        let mut order: Vec<&ProjectMeta> = self
            .projects
            .list
            .iter()
            .filter(|meta| current.as_deref() != Some(meta.id.as_str()))
            .collect();
        order.sort_by_key(|meta| selected.as_deref() != Some(meta.id.as_str()));
        let jobs: Vec<(String, std::path::PathBuf, Option<StatsKey>)> = order
            .into_iter()
            .filter_map(|meta| {
                let slot = self.projects.stats.get(&meta.id);
                if slot.is_some_and(|slot| slot.pending) {
                    return None;
                }
                Some((meta.id.clone(), meta.dir()?, slot.and_then(|slot| slot.key)))
            })
            .collect();
        for (id, dir, known) in jobs {
            self.projects.stats.entry(id.clone()).or_default().pending = true;
            let catalog = crate::shared_library::directory();
            let task = cx.background_spawn(async move {
                let key = StatsKey::of(&dir, catalog.as_deref());
                if known == Some(key) {
                    return (key, None);
                }
                (key, Some(ProjectStats::load(&dir, catalog.as_deref())))
            });
            cx.spawn(async move |this, cx| {
                let (key, stats) = task.await;
                this.update(cx, |this, cx| {
                    let Some(slot) = this.projects.stats.get_mut(&id) else {
                        return;
                    };
                    slot.pending = false;
                    if let Some(stats) = stats {
                        slot.key = Some(key);
                        slot.stats = Some(stats);
                        slot.computed += 1;
                        cx.notify();
                    }
                })
                .ok();
            })
            .detach();
        }
    }
    fn live_stats(&self) -> Option<ProjectStats> {
        self.current_project.id()?;
        Some(
            ProjectStats::live(
                self.log.entries().map(|entry| entry.host.as_str()),
                &Default::default(),
            )
            .with_project_findings(&self.findings.store, self.current_project.id()?),
        )
    }
    pub(super) fn render_projects(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let visible = self.visible_projects(cx);
        let compact = ui::master_detail_compact(self.mcp_content_width(window), typography);
        let selected = self.selected_project(cx);
        let live = self.live_stats();
        let filter_focused = self
            .projects
            .filter
            .read(cx)
            .focus_handle
            .is_focused(window);
        let archived = self.projects.list.iter().filter(|m| m.archived).count();
        let mut items: Vec<AnyElement> = Vec::new();
        if self.projects.creating {
            items.push(
                self.render_new_row(theme, typography, cx)
                    .into_any_element(),
            );
        }
        if self.current_project.is_temporary() {
            items.push(
                self.render_temporary_row(theme, typography, cx)
                    .into_any_element(),
            );
        }
        for meta in &visible {
            let stats = self.stats_of(&meta.id, &live);
            let is_selected = selected.as_ref().is_some_and(|s| s.id == meta.id);
            items.push(
                self.render_project_row(meta, stats, is_selected, theme, typography, window, cx)
                    .into_any_element(),
            );
        }
        let first = items.is_empty();
        let mut rows = div()
            .id("projects-list")
            .debug_selector(|| "projects-list".into())
            .key_context("ReconList")
            .track_focus(&self.projects.focus)
            .track_scroll(&self.projects.scroll)
            .on_action(cx.listener(|this, _: &ListUp, window, cx| {
                this.move_project_selection(-1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListDown, window, cx| {
                this.move_project_selection(1, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ListOpen, window, cx| {
                if let Some(meta) = this.selected_project(cx) {
                    this.open_project_by_id(&meta.id, window, cx);
                }
            }))
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            // Inside the card, like the other lists, so a selected row clears its border.
            .px(px(ui::BAND_INSET))
            .overflow_y_scroll();
        for (index, item) in items.into_iter().enumerate() {
            if index > 0 {
                rows = rows.child(div().h(px(1.0)).flex_none().bg(theme.hairline()));
            }
            rows = rows.child(item);
        }
        if first {
            rows = rows.child(
                div()
                    .p(ui::space().md)
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(crate::i18n::text(if self.projects.list.is_empty() {
                        "No projects yet"
                    } else {
                        "No projects match"
                    })),
            );
        }
        let toggle_label = if self.projects.show_archived {
            "Hide"
        } else {
            "Show"
        };
        let left = ui::card(theme)
            .id("projects-card")
            .size_full()
            .min_w_0()
            // The same head as Findings and Resources: search beside New, then the count.
            .child(ui::collection_header(
                ui::collection_search(filter_focused, self.projects.filter.clone(), theme),
                ui::collection_new_button("new-project", "new-project", true, cx).on_click(
                    cx.listener(|this, _, window, cx| this.new_project_from_ui(window, cx)),
                ),
            ))
            .child(
                ui::collection_filters(theme).child(div().flex_1()).child(
                    // The unsaved session is a row in the list, so it counts as one.
                    ui::collection_summary(
                        super::items(
                            visible.len() + usize::from(self.current_project.is_temporary()),
                        ),
                        theme,
                        typography,
                    )
                    .flex_none(),
                ),
            )
            .child(div().h(px(1.0)).flex_none().bg(theme.hairline()))
            .child(rows)
            .child(div().h(px(1.0)).flex_none().bg(theme.hairline()))
            .child(
                div()
                    .id("projects-archived")
                    .test_support()
                    .flex()
                    .items_center()
                    .flex_none()
                    .h(px(ui::BAR_HEIGHT))
                    .px(ui::space().md)
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(
                        div().flex_1().child(
                            rust_i18n::t!(
                                "ui.label.archived_count",
                                archived = (archived).to_string()
                            )
                            .to_string(),
                        ),
                    )
                    .when(archived > 0, |row| {
                        row.child(
                            ui::link_button(
                                "projects-archived-toggle",
                                toggle_label,
                                theme,
                                typography,
                                cx,
                            )
                            .debug_selector(|| "projects-archived-toggle".into())
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_show_archived(cx))),
                        )
                    }),
            );
        let right = match selected {
            Some(meta) => self
                .render_project_detail(
                    &meta,
                    self.stats_of(&meta.id, &live),
                    compact,
                    theme,
                    typography,
                    cx,
                )
                .into_any_element(),
            None => ui::card(theme)
                .id("project-detail")
                .flex_1()
                .child(ui::empty_state(
                    "Select a project",
                    "Open it, or see what it holds.",
                    Icon::Folder,
                    theme,
                    typography,
                ))
                .into_any_element(),
        };
        let width = self.mcp_content_width(window);
        let (minimum, maximum) = ui::master_list_bounds(width, typography);
        let preferred = Workspace::split_size(
            &self.projects.split,
            0,
            self.settings.window.projects_list_width,
            LIST_WIDTH,
            cx,
        );
        // The split brings its own inset; a single card takes the page's.
        let page = div()
            .size_full()
            .p(px(if compact { super::PANE_PAD } else { 0.0 }));
        if compact {
            let detail_open = !self.projects.creating
                && (self.projects.detail_open
                    || self.projects.renaming.is_some()
                    || self.projects.confirm_delete.is_some());
            return page
                .child(if detail_open {
                    right
                } else {
                    left.into_any_element()
                })
                .into_any_element();
        }
        page.child(ui::master_detail_split(
            "projects-split",
            &self.projects.split,
            preferred,
            (minimum, maximum),
            left,
            right,
            theme,
        ))
        .into_any_element()
    }
    fn stats_of<'a>(
        &'a self,
        id: &str,
        live: &'a Option<ProjectStats>,
    ) -> Option<&'a ProjectStats> {
        if self.current_project.id() == Some(id) {
            return live.as_ref();
        }
        self.projects.stats.get(id)?.stats.as_ref()
    }
    fn render_project_detail(
        &self,
        meta: &ProjectMeta,
        stats: Option<&ProjectStats>,
        compact: bool,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = meta.id.clone();
        let is_current = self.current_project.id() == Some(id.as_str());
        let renaming = self.projects.renaming.as_deref() == Some(id.as_str());
        let confirming = self.projects.confirm_delete.as_deref() == Some(id.as_str());
        let list_index = self.projects.list.iter().position(|m| m.id == id);
        let number = |value: Option<usize>| value.map_or("—".to_string(), format_count);
        let title: AnyElement = if renaming {
            div()
                .flex()
                .items_center()
                .gap(ui::space().xs)
                .child(
                    ui::field(true, theme)
                        .flex_1()
                        .min_w_0()
                        .h(px(ui::ControlSize::Medium.height()))
                        .child(self.projects.name_field.clone()),
                )
                .child(
                    ui::icon_button("project-rename-cancel", Icon::Close, false, theme)
                        .named("Cancel", Some("⎋"))
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_project_rename(cx))),
                )
                .child(
                    ui::icon_button("project-rename-commit", Icon::Check, false, theme)
                        .named("Save name", Some("⏎"))
                        .on_click(cx.listener(|this, _, _, cx| this.commit_project_rename(cx))),
                )
                .into_any_element()
        } else {
            div()
                .flex()
                .items_center()
                .gap(ui::space().sm)
                .child(
                    div()
                        .debug_selector(|| "project-title".into())
                        .min_w_0()
                        .truncate()
                        .text_size(typography.ui_size)
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.label)
                        .child(meta.name.clone()),
                )
                .when(is_current, |row| {
                    row.child(
                        current_chip(theme, typography).debug_selector(|| "project-current".into()),
                    )
                })
                .when(!is_current, |row| {
                    row.child(
                        div()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(crate::i18n::text("Preview")),
                    )
                })
                .into_any_element()
        };
        let actions: AnyElement = if confirming {
            div()
                .flex()
                .items_center()
                .gap(ui::space().sm)
                .child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child(crate::i18n::text("Delete this project?")),
                )
                .child(
                    ButtonStyle::Bordered
                        .button("project-delete-cancel", "Cancel", None, true, cx)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel_delete_project(cx))),
                )
                .child(
                    ButtonStyle::Destructive
                        .button(
                            "project-delete-confirm",
                            "Delete",
                            Some(Icon::Trash),
                            true,
                            cx,
                        )
                        .debug_selector(|| "project-delete-confirm".into())
                        .on_click(cx.listener(|this, _, _, cx| this.confirm_delete_project(cx))),
                )
                .into_any_element()
        } else if renaming {
            div().into_any_element()
        } else {
            let open_id = id.clone();
            let target = list_index.map(MenuTarget::Project);
            div()
                .flex()
                .items_center()
                .flex_none()
                .gap(ui::space().sm)
                .when(!is_current, |row| {
                    row.child(
                        ButtonStyle::Filled
                            .button("project-open", "Open", None, true, cx)
                            .debug_selector(|| "project-open".into())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_project_by_id(&open_id, window, cx)
                            })),
                    )
                })
                .when_some(target, |row, target| {
                    row.child(self.more_menu_button("project-more", target, theme, cx))
                })
                .into_any_element()
        };
        let findings: AnyElement = match stats {
            None => "—".into_any_element(),
            Some(stats) => {
                let mut row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui::space().md)
                    .child(format_count(stats.findings));
                for severity in crate::finding::Severity::ALL.into_iter().rev() {
                    let count = stats.severities[severity as usize];
                    if count == 0 {
                        continue;
                    }
                    row = row.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(ui::space().xs)
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(ui::status_dot(severity_colour(severity, theme), theme))
                            .child(format!("{count} {}", severity.label())),
                    );
                }
                row.into_any_element()
            }
        };
        let properties = [
            (
                "Requests",
                number(stats.map(|s| s.requests)).into_any_element(),
            ),
            (
                "Host count",
                number(stats.map(|s| s.hosts)).into_any_element(),
            ),
            ("Findings", findings),
            ("Created", date_label(meta.created).into_any_element()),
        ];
        let last = properties.len() - 1;
        let mut props = div().flex().flex_col().flex_none();
        for (index, (label, value)) in properties.into_iter().enumerate() {
            props = props.child(
                div()
                    .id(SharedString::from(format!(
                        "project-prop-{}",
                        label.to_lowercase()
                    )))
                    .test_support()
                    .flex()
                    .items_center()
                    .flex_none()
                    .min_h(px(PROP_HEIGHT))
                    .py(ui::space().xs)
                    .when(index < last, |row| {
                        row.border_b_1().border_color(theme.hairline())
                    })
                    .child(
                        div()
                            .w(px(PROP_LABEL_WIDTH))
                            .flex_none()
                            .text_color(theme.secondary)
                            .child(crate::i18n::text(label)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(theme.label)
                            .child(value),
                    ),
            );
        }
        let mut hosts = div().flex().flex_col().flex_none();
        match stats {
            Some(stats) if !stats.top_hosts.is_empty() => {
                let last = stats.top_hosts.len() - 1;
                for (index, (host, count)) in stats.top_hosts.iter().enumerate() {
                    hosts = hosts.child(
                        div()
                            .id(("project-host", index))
                            .test_support()
                            .flex()
                            .items_center()
                            .gap(ui::space().md)
                            .flex_none()
                            .h(px(PROP_HEIGHT))
                            .when(index < last, |row| {
                                row.border_b_1().border_color(theme.hairline())
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(typography.ui.clone())
                                    .text_size(typography.compact)
                                    .child(host.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_color(theme.secondary)
                                    .child(format_count(*count)),
                            ),
                    );
                }
            }
            other => {
                hosts = hosts.child(
                    div()
                        .h(px(PROP_HEIGHT))
                        .flex()
                        .items_center()
                        .text_size(typography.small)
                        .text_color(theme.tertiary)
                        .child(crate::i18n::text(if other.is_some() {
                            "No traffic recorded yet"
                        } else {
                            "—"
                        })),
                );
            }
        }
        let dir = meta.dir();
        let reveal_dir = dir.clone();
        ui::card(theme)
            .id("project-detail")
            .test_support()
            .flex_1()
            .min_w_0()
            .child(
                ui::panel_header(typography)
                    .when(compact, |header| {
                        header.child(
                            ui::icon_button("projects-back", Icon::ChevronLeft, false, theme)
                                .debug_selector(|| "projects-back".into())
                                .named("Back to projects", None)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.projects.detail_open = false;
                                    this.projects.renaming = None;
                                    this.projects.confirm_delete = None;
                                    window.focus(&this.projects.focus, cx);
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(ui::space().xs)
                            .child(title)
                            .child(
                                div()
                                    .debug_selector(|| "project-subtitle".into())
                                    .text_size(typography.small)
                                    .text_color(theme.secondary)
                                    .child(last_opened_label(meta.last_opened, is_current)),
                            ),
                    )
                    .child(actions),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .px(ui::space().md)
                    .gap(ui::space().md)
                    .child(props)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .h(px(ui::TABLE_ROW_HEIGHT))
                                    .text_size(typography.small)
                                    .text_color(theme.secondary)
                                    .child(
                                        div()
                                            .flex_1()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(crate::i18n::text("Top hosts")),
                                    )
                                    .child(crate::i18n::text("Requests")),
                            )
                            .child(hosts),
                    ),
            )
            .child(div().h(px(1.0)).flex_none().bg(theme.hairline()))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui::space().md)
                    .flex_none()
                    .h(px(ui::BAR_HEIGHT))
                    .px(ui::space().md)
                    .child(
                        ButtonStyle::Ghost
                            .button(
                                "project-reveal",
                                crate::platform::file_manager_label(),
                                Some(Icon::Folder),
                                dir.is_some(),
                                cx,
                            )
                            .debug_selector(|| "project-reveal".into())
                            .hint(ui::Tooltip::owned(
                                dir.as_ref()
                                    .map(|dir| tilde(dir))
                                    .unwrap_or_default()
                                    .into(),
                            ))
                            .on_click(move |_, _, _| {
                                if let Some(dir) = &reveal_dir {
                                    crate::project::reveal_in_file_manager(dir);
                                }
                            }),
                    ),
            )
    }
    fn render_temporary_row(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(ui::space().md)
            .h(px((f32::from(typography.ui_size)
                + f32::from(typography.small))
                * 1.5
                + 12.0))
            .flex_none()
            .px(ui::space().md)
            .child(ui::icon_tile(Icon::Folder, crate::theme::Tile::Gray))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_color(theme.label)
                            .child(crate::i18n::text("Temporary session")),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(crate::i18n::text("Unsaved — not written to a project yet")),
                    ),
            )
            .child(
                ButtonStyle::Bordered
                    .button("save-temporary", "Save", None, true, cx)
                    .named("Save as project", None)
                    .debug_selector(|| "save-temporary".into())
                    .on_click(
                        cx.listener(|this, _, window, cx| this.save_temporary_from_ui(window, cx)),
                    ),
            )
    }
    fn render_new_row(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap(ui::space().sm)
            .h(px((f32::from(typography.ui_size)
                + f32::from(typography.small))
                * 1.5
                + 12.0))
            .flex_none()
            .px(ui::space().md)
            .child(ui::icon_tile(Icon::Plus, crate::theme::Tile::Gray))
            .child(
                div().flex_1().min_w_0().child(
                    ui::field(true, theme)
                        .w_full()
                        .h(px(ui::ControlSize::Medium.height()))
                        .child(self.projects.name_field.clone()),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_none()
                    .child(
                        ui::icon_button("project-new-cancel", Icon::Close, false, theme)
                            .named("Cancel", Some("⎋"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_project_rename(cx))),
                    )
                    .child(
                        ui::icon_button("project-new-commit", Icon::Check, false, theme)
                            .named("Create project", Some("⏎"))
                            .on_click(cx.listener(|this, _, _, cx| this.commit_project_rename(cx))),
                    ),
            )
    }
    #[allow(clippy::too_many_arguments)]
    fn render_project_row(
        &self,
        meta: &ProjectMeta,
        stats: Option<&ProjectStats>,
        is_selected: bool,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = meta.id.clone();
        let is_current = self.current_project.id() == Some(id.as_str());
        let select_id = id.clone();
        let menu_id = id.clone();
        let when = if is_current {
            crate::i18n::text("Now")
        } else {
            day_label(meta.last_opened, project_now())
        };
        let sub = match stats {
            Some(stats) if is_current => requests_label(stats.requests),
            Some(stats) => format!("{when} · {}", requests_label(stats.requests)),
            None => when,
        };
        let row = div()
            .id(SharedString::from(format!("project-row-{id}")))
            .test_support()
            .flex()
            .flex_row()
            .items_center()
            .gap(ui::space().md)
            .h(px((f32::from(typography.ui_size)
                + f32::from(typography.small))
                * 1.5
                + 12.0))
            .flex_none()
            .px(ui::space().md)
            .on_mouse_down(
                gpui_kit::MouseButton::Right,
                cx.listener(move |this, event: &gpui_kit::MouseDownEvent, _, cx| {
                    let Some(index) = this
                        .projects
                        .list
                        .iter()
                        .position(|meta| meta.id == menu_id)
                    else {
                        return;
                    };
                    cx.stop_propagation();
                    this.projects.creating = false;
                    this.projects.renaming = None;
                    this.projects.confirm_delete = None;
                    this.projects.selected = Some(menu_id.clone());
                    this.open_context_menu(event.position, MenuTarget::Project(index), cx);
                }),
            )
            .on_click(
                cx.listener(move |this, click: &gpui_kit::ClickEvent, window, cx| {
                    this.projects.creating = false;
                    this.projects.renaming = None;
                    this.projects.confirm_delete = None;
                    if click.click_count() >= 2 {
                        this.open_project_by_id(&select_id, window, cx);
                    } else {
                        this.projects.selected = Some(select_id.clone());
                        this.projects.detail_open = true;
                        window.focus(&this.projects.focus, cx);
                        this.schedule_save(cx);
                        cx.notify();
                    }
                }),
            );
        let row = ui::collection_row(row, is_selected, &self.projects.focus, window, cx, theme);
        row.child(ui::project_mark(&meta.name, typography)).child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(ui::space().sm)
                        .min_w_0()
                        .text_color(theme.label)
                        .child(div().min_w_0().truncate().child(meta.name.clone()))
                        .when(is_current, |name| {
                            name.child(current_chip(theme, typography))
                        }),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(typography.small)
                        .text_color(if meta.archived {
                            theme.tertiary
                        } else {
                            theme.secondary
                        })
                        .child(crate::i18n::text(if meta.archived {
                            rust_i18n::t!("ui.label.project_archived", sub = (sub).to_string())
                                .to_string()
                        } else {
                            sub
                        })),
                ),
        )
    }
}
fn current_chip(theme: &Theme, typography: &Typography) -> Div {
    div()
        .flex_none()
        .px(ui::space().xs)
        .rounded(theme.radius_micro)
        .bg(mix(theme.elevated, theme.accent, 0.14))
        .text_size(typography.small)
        .text_color(theme.accent)
        .child(crate::i18n::text("Current"))
}
/// One severity palette everywhere: High is red, Critical keeps its own colour.
fn severity_colour(severity: crate::finding::Severity, theme: &Theme) -> gpui_kit::Rgba {
    super::presentation::severity_colour(severity, theme)
}
fn project_now() -> u64 {
    crate::project::now()
}
fn requests_label(count: usize) -> String {
    match count {
        1 => "1 request".to_string(),
        n => {
            rust_i18n::t!("ui.label.request_count", p0 = (format_count(n)).to_string()).to_string()
        }
    }
}
fn zoned(secs: u64) -> Option<jiff::Zoned> {
    let stamp = jiff::Timestamp::from_second(i64::try_from(secs).ok()?).ok()?;
    Some(stamp.to_zoned(jiff::tz::TimeZone::system()))
}
/// "Today 11:24", "Yesterday", "4 Oct" or "4 Oct 2025", relative to `now`.
fn day_label_against(secs: u64, now: u64) -> String {
    if secs == 0 {
        return "Never opened".to_string();
    }
    let (Some(at), Some(today)) = (zoned(secs), zoned(now)) else {
        return "—".to_string();
    };
    if at.date() == today.date() {
        return at.strftime("Today %H:%M").to_string();
    }
    if today.date().yesterday().is_ok_and(|day| day == at.date()) {
        return "Yesterday".to_string();
    }
    if at.year() == today.year() {
        return at.strftime("%-d %b").to_string();
    }
    at.strftime("%-d %b %Y").to_string()
}
fn day_label(secs: u64, now: u64) -> String {
    let label = day_label_against(secs, now);
    if let Some(time) = label.strip_prefix("Today ") {
        format!("{} {time}", crate::i18n::text("Today"))
    } else {
        crate::i18n::text(label)
    }
}
fn last_opened_label(secs: u64, is_current: bool) -> String {
    if is_current {
        return crate::i18n::text("Last opened now");
    }
    if secs == 0 {
        return crate::i18n::text("Never opened");
    }
    rust_i18n::t!(
        "ui.label.last_opened",
        lowered = day_label(secs, project_now())
    )
    .to_string()
}
fn date_label(secs: u64) -> String {
    match zoned(secs) {
        Some(at) if secs > 0 => at.strftime("%-d %b %Y").to_string(),
        _ => "—".to_string(),
    }
}
fn tilde(dir: &std::path::Path) -> String {
    if let Some(home) = crate::paths::home_dir()
        && let Ok(rest) = dir.strip_prefix(home)
    {
        return format!("~/{}", rest.display());
    }
    dir.display().to_string()
}
