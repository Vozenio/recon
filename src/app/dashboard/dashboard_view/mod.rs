use super::*;
use crate::events::Level;
use crate::finding::{Finding, Status};
use crate::theme::{Theme, Typography};
use crate::ui::{self, ButtonStyle, Hint as _};
use gpui_kit::component::{
    collapsible::Collapsible, progress::Progress, scroll::ScrollableElement as _,
};
use gpui_kit::{Context, Div, TestSupportExt as _, Window, div, prelude::*, px};

const PREVIEW_LIMIT: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RecentTarget {
    Request(u64),
    Mcp(u64),
}
struct RecentWork {
    at: u64,
    target: RecentTarget,
    title: String,
    detail: String,
}

impl Workspace {
    pub(super) fn log_event(
        &mut self,
        level: Level,
        message: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.events.record(level, message, crate::logger::now_ms());
        cx.notify();
    }

    fn pending_findings(&self) -> Vec<&Finding> {
        let mut findings: Vec<_> = self
            .findings
            .store
            .findings
            .iter()
            .filter(|finding| {
                finding.project.as_ref().is_none_or(|owner| {
                    owner.id == self.current_project.id().unwrap_or("temporary")
                })
            })
            .filter(|finding| matches!(finding.status, Status::Open | Status::Confirmed))
            .collect();
        findings.sort_by_key(|finding| {
            (
                std::cmp::Reverse(finding.severity),
                std::cmp::Reverse(finding.updated),
                finding.id,
            )
        });
        findings
    }

    fn recent_work(&self) -> Vec<RecentWork> {
        // Summaries only: never clone stored HTTP bodies to render the overview.
        let exchanges: std::collections::HashSet<_> = self
            .mcp
            .activity
            .calls()
            .filter_map(|call| call.exchange_id)
            .collect();
        let mut requests: Vec<_> = self
            .log
            .entries()
            .filter(|entry| entry.tool != crate::logger::Tool::Proxy)
            .filter(|entry| !exchanges.contains(&entry.id))
            .collect();
        requests.sort_by_key(|entry| std::cmp::Reverse(entry.at));
        let mut recent: Vec<_> = requests
            .into_iter()
            .take(PREVIEW_LIMIT)
            .map(|entry| RecentWork {
                at: entry.at,
                target: RecentTarget::Request(entry.id),
                title: format!("{} {}{}", entry.method, entry.host, entry.target),
                detail: if !entry.error.is_empty() {
                    format!("{} · {}", entry.tool.label(), crate::i18n::text("Error"))
                } else {
                    format!(
                        "{} · {}",
                        entry.tool.label(),
                        entry
                            .status
                            .map(|code| code.to_string())
                            .unwrap_or_else(|| crate::i18n::text("Pending"))
                    )
                },
            })
            .collect();
        recent.extend(
            self.mcp
                .activity
                .calls()
                .take(PREVIEW_LIMIT)
                .map(|call| RecentWork {
                    at: call.at,
                    target: RecentTarget::Mcp(call.id),
                    title: call.tool.to_string(),
                    detail: format!(
                        "MCP · {}",
                        if call.elapsed.is_none() {
                            rust_i18n::t!("ui.dashboard.running").to_string()
                        } else if call.failed {
                            crate::i18n::text("Error")
                        } else {
                            call.result.to_string()
                        }
                    ),
                }),
        );
        // Findings have their own list beside this one, so they are not repeated here.
        recent.sort_by_key(|item| std::cmp::Reverse(item.at));
        recent.truncate(PREVIEW_LIMIT);
        recent
    }

    fn open_dashboard_finding(&mut self, id: u64, cx: &mut Context<Self>) {
        self.select_tool(FINDINGS, cx);
        if self.tool != FINDINGS {
            return;
        }
        self.select_finding(id, cx);
        self.findings.ui.detail_open = true;
        self.findings.tab = findings_view::FindingsTab::Details;
        cx.notify();
    }

    fn open_recent_work(&mut self, target: RecentTarget, cx: &mut Context<Self>) {
        match target {
            RecentTarget::Request(id) => {
                self.select_tool(LOGGER, cx);
                if self.tool == LOGGER {
                    self.select_history_row(logger_view::Which::Logger, id, cx);
                }
            }
            RecentTarget::Mcp(id) => {
                self.select_tool(MCP, cx);
                if self.tool != MCP {
                    return;
                }
                self.mcp.page = McpPage::Activity;
                self.mcp.selected_call = Some(id);
                self.mcp.activity_detail_open = true;
                self.sync_mcp_detail(cx);
                cx.notify();
            }
        }
    }

    pub(super) fn render_dashboard(
        &mut self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        // One scroll owner; the bounded summaries stack before either column becomes cramped.
        let compact = self.mcp_content_width(window) < 960.0 * f32::from(typography.ui_size) / 13.0;
        let sections = div()
            .debug_selector(|| "dashboard-sections".into())
            .flex()
            .when(compact, |row| row.flex_col())
            .when(!compact, |row| row.flex_row().items_stretch())
            .child(
                self.render_pending_findings(theme, typography, cx)
                    .when(!compact, |section| {
                        section.flex_1().border_r_1().border_color(theme.hairline())
                    })
                    .when(compact, |section| {
                        section.border_b_1().border_color(theme.hairline())
                    }),
            )
            .child(
                self.render_recent_work(theme, typography, cx)
                    .when(!compact, |section| section.flex_1()),
            );
        let mut surface = ui::card(theme)
            .flex_none()
            .min_w_0()
            .child(self.render_project_overview(theme, typography, cx))
            .child(sections);
        if let Some(tasks) = self.render_dashboard_tasks(theme, typography, cx) {
            surface = surface.child(tasks.border_t_1().border_color(theme.hairline()));
        }
        if self.events.iter().next().is_some() {
            surface = surface.child(
                self.render_dashboard_events(theme, typography, cx)
                    .border_t_1()
                    .border_color(theme.hairline()),
            );
        }
        // The same page inset as every other tool, so the card edges match across pages.
        let content = div().p(gpui_kit::px(super::PANE_PAD)).child(surface);
        div()
            .id("dashboard-scroll")
            .debug_selector(|| "dashboard".into())
            .flex_1()
            .min_w_0()
            .min_h_0()
            .child(content)
            .overflow_y_scrollbar()
            .id("dashboard-scroll-region")
            .into_any_element()
    }

    fn render_project_overview(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Div {
        let hosts = self
            .log
            .entries()
            .map(|entry| &entry.host)
            .filter(|host| !host.is_empty())
            .collect::<std::collections::HashSet<_>>()
            .len();
        let scope = if self.settings.scope.hosts.is_empty() {
            rust_i18n::t!("ui.dashboard.scope_all").to_string()
        } else {
            rust_i18n::t!(
                "ui.dashboard.scope_count",
                count = self.settings.scope.hosts.len()
            )
            .to_string()
        };
        let proxy = listener_status(
            self.proxy.server.is_some(),
            self.proxy.proxy_error.is_some(),
        );
        let mcp = listener_status(self.mcp.server.is_some(), self.mcp.error.is_some());
        let pending = self.pending_findings();
        let mut by_severity = std::collections::BTreeMap::new();
        for finding in &pending {
            *by_severity.entry(finding.severity).or_insert(0usize) += 1;
        }
        let mix = by_severity
            .iter()
            .rev()
            .take(2)
            .map(|(severity, count)| format!("{count} {}", crate::i18n::text(severity.label())))
            .collect::<Vec<_>>()
            .join(" · ");
        let address = |port: u16| format!("127.0.0.1:{port}");
        // The numbers the project is judged by, each a way into the page that holds them.
        div()
            .debug_selector(|| "dashboard-project".into())
            .flex()
            .flex_wrap()
            .flex_none()
            .min_w_0()
            .p(ui::space().lg)
            .gap(ui::space().md)
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                stat_tile(
                    "dashboard-requests",
                    "Requests",
                    format_count(self.log.len()),
                    Some(if hosts == 1 {
                        rust_i18n::t!("ui.dashboard.host_one").to_string()
                    } else {
                        rust_i18n::t!("ui.dashboard.hosts_count", count = hosts).to_string()
                    }),
                    None,
                    theme,
                    typography,
                )
                .on_click(cx.listener(|this, _, _, cx| this.select_tool(LOGGER, cx))),
            )
            .child(
                stat_tile(
                    "dashboard-findings",
                    "Findings",
                    format_count(pending.len()),
                    Some(mix).filter(|mix| !mix.is_empty()),
                    None,
                    theme,
                    typography,
                )
                .on_click(cx.listener(|this, _, _, cx| this.select_tool(FINDINGS, cx))),
            )
            .child(
                stat_tile(
                    "dashboard-scope",
                    "Scope",
                    scope,
                    None,
                    None,
                    theme,
                    typography,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.select_tool(Tool::Target, cx);
                    if this.tool == Tool::Target {
                        this.target_scope_open = true;
                        cx.notify();
                    }
                })),
            )
            .child(
                stat_tile(
                    "dashboard-proxy",
                    "Proxy",
                    proxy,
                    Some(address(self.settings.proxy.port)),
                    Some(listener_dot(
                        self.proxy.server.is_some(),
                        self.proxy.proxy_error.is_some(),
                        theme,
                    )),
                    theme,
                    typography,
                )
                .on_click(cx.listener(|this, _, _, cx| this.select_tool(PROXY, cx))),
            )
            .child(
                stat_tile(
                    "dashboard-mcp",
                    "MCP",
                    mcp,
                    Some(address(self.settings.mcp.port)),
                    Some(listener_dot(
                        self.mcp.server.is_some(),
                        self.mcp.error.is_some(),
                        theme,
                    )),
                    theme,
                    typography,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.select_tool(MCP, cx);
                    if this.tool == MCP {
                        this.open_mcp_connection(cx);
                        cx.notify();
                    }
                })),
            )
    }

    fn render_pending_findings(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Div {
        let pending = self.pending_findings();
        let mut body = div()
            .flex()
            .flex_col()
            .gap(ui::space().xs)
            .p(ui::space().sm);
        if pending.is_empty() {
            body = body.child(quiet_empty(
                if !self.findings.store.findings.iter().any(|finding| {
                    finding.project.as_ref().is_none_or(|owner| {
                        owner.id == self.current_project.id().unwrap_or("temporary")
                    })
                }) {
                    "ui.dashboard.no_findings"
                } else {
                    "ui.dashboard.no_pending"
                },
                theme,
                typography,
            ));
        } else {
            for finding in pending.iter().take(PREVIEW_LIMIT) {
                let id = finding.id;
                let severity = crate::i18n::text(finding.severity.label());
                let status =
                    crate::i18n::finding_status(presentation::short_status(finding.status));
                let row = div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .w_full()
                    .h(gpui_kit::px(ui::name_row_height(typography)))
                    .px(ui::space().sm)
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .id(("dashboard-severity", id))
                            .flex_none()
                            .aria_label(severity.clone())
                            .hint(ui::Tooltip::owned(severity.clone().into()))
                            .child(ui::status_badge(
                                severity.clone(),
                                presentation::severity_colour(finding.severity, theme),
                                theme,
                                typography,
                            )),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(format!("#{id}")),
                    )
                    .child(
                        div()
                            .debug_selector(|| "dashboard-pending-title".into())
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(finding.title.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(status.clone()),
                    );
                body = body.child(
                    ui::table_row_button(("dashboard-finding", id), row, false, theme)
                        .debug_selector(move || format!("dashboard-finding-{id}"))
                        .accessibility_label(format!(
                            "#{id} · {} · {severity} · {status}",
                            finding.title
                        ))
                        .hint(ui::Tooltip::owned(finding.title.clone().into()))
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.open_dashboard_finding(id, cx)),
                        ),
                );
            }
        }
        section(
            rust_i18n::t!("ui.dashboard.pending_findings").to_string(),
            Some(pending.len()),
            theme,
            typography,
        )
        .debug_selector(|| "dashboard-pending".into())
        .child(body)
        .child(
            div()
                .px(ui::space().lg)
                .pb(ui::space().md)
                .flex()
                .justify_end()
                .child(
                    ui::pressable(
                        div()
                            .id("dashboard-all-findings")
                            .test_support()
                            .debug_selector(|| "dashboard-all-findings".into())
                            .h(px(ui::TAB_CARD_HEIGHT))
                            .px(ui::space().sm)
                            .flex()
                            .items_center()
                            .gap(ui::space().xxs)
                            .rounded(theme.radius_full())
                            .text_size(typography.small)
                            .text_color(theme.secondary)
                            .child(rust_i18n::t!("ui.dashboard.all_findings").to_string())
                            .child(ui::icon(
                                Icon::ChevronRight,
                                ui::ICON_SMALL,
                                theme.secondary,
                            )),
                        true,
                        theme,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.select_tool(FINDINGS, cx))),
                ),
        )
    }

    fn render_recent_work(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Div {
        let recent = self.recent_work();
        let mut body = div()
            .flex()
            .flex_col()
            .gap(ui::space().xs)
            .p(ui::space().sm);
        if recent.is_empty() {
            body = body
                .child(quiet_empty("ui.dashboard.no_recent", theme, typography))
                .child(
                    div()
                        .px(ui::space().sm)
                        .pb(ui::space().sm)
                        .flex()
                        .flex_wrap()
                        .gap(ui::space().sm)
                        .child(
                            ButtonStyle::Bordered
                                .button(
                                    "dashboard-open-repeater",
                                    rust_i18n::t!("ui.dashboard.open_repeater").to_string(),
                                    Some(Icon::Repeat),
                                    true,
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.select_tool(REPEATER, cx);
                                    if this.tool == REPEATER {
                                        cx.focus_view(&this.active_tab().request, window);
                                    }
                                })),
                        )
                        .child(
                            ButtonStyle::Bordered
                                .button(
                                    "dashboard-open-proxy",
                                    rust_i18n::t!("ui.dashboard.open_proxy").to_string(),
                                    None,
                                    true,
                                    cx,
                                )
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.select_tool(PROXY, cx)),
                                ),
                        )
                        .child(
                            ButtonStyle::Bordered
                                .button(
                                    "dashboard-connect-agent",
                                    rust_i18n::t!("ui.dashboard.connect_agent").to_string(),
                                    None,
                                    true,
                                    cx,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.select_tool(MCP, cx);
                                    if this.tool == MCP {
                                        this.open_mcp_connection(cx);
                                        cx.notify();
                                    }
                                })),
                        ),
                );
        } else {
            for item in recent {
                let target = item.target;
                let (kind, id) = match target {
                    RecentTarget::Request(id) => ("request", id),
                    RecentTarget::Mcp(id) => ("mcp", id),
                };
                body = body.child(
                    ui::table_row_button(
                        (
                            match target {
                                RecentTarget::Request(_) => "dashboard-recent-request",
                                RecentTarget::Mcp(_) => "dashboard-recent-mcp",
                            },
                            id,
                        ),
                        summary_row(&item.title, &item.detail, Some(item.at), theme, typography),
                        false,
                        theme,
                    )
                    .debug_selector(move || format!("dashboard-recent-{kind}-{id}"))
                    .accessibility_label(format!("{} · {}", item.title, item.detail))
                    .hint(ui::Tooltip::owned(item.title.into()))
                    .on_click(cx.listener(move |this, _, _, cx| this.open_recent_work(target, cx))),
                );
            }
        }
        section(
            rust_i18n::t!("ui.dashboard.recent_work").to_string(),
            None,
            theme,
            typography,
        )
        .debug_selector(|| "dashboard-recent".into())
        .child(body)
    }

    fn render_dashboard_tasks(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let mut body = div()
            .p(ui::space().md)
            .flex()
            .flex_col()
            .items_start()
            .gap(ui::space().sm);
        let mut count = 0;
        for (_, tab) in self
            .repeater
            .tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| tab.task.is_some())
        {
            count += 1;
            let id = tab.id;
            let label = tab
                .name
                .as_ref()
                .map(|name| name.to_string())
                .unwrap_or_else(|| format!("Repeater #{}", tab.id));
            body = body.child(
                ButtonStyle::Bordered
                    .button(("dashboard-running-tab", tab.id), label, None, true, cx)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.select_tool(REPEATER, cx);
                        if this.tool == REPEATER
                            && let Some(index) =
                                this.repeater.tabs.iter().position(|tab| tab.id == id)
                        {
                            this.select_tab(index, window, cx);
                        }
                    })),
            );
        }
        let running_calls = self
            .mcp
            .activity
            .calls()
            .filter(|call| call.elapsed.is_none())
            .count();
        if running_calls > 0 {
            count += running_calls;
            body = body.child(
                ButtonStyle::Bordered
                    .button(
                        "dashboard-running-mcp",
                        rust_i18n::t!("ui.dashboard.agent_running", count = running_calls)
                            .to_string(),
                        None,
                        true,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select_tool(MCP, cx);
                        if this.tool == MCP {
                            this.mcp.page = McpPage::Activity;
                            cx.notify();
                        }
                    })),
            );
        }
        if self.mcp.tools_ui.running {
            count += 1;
            body = body.child(
                ButtonStyle::Bordered
                    .button(
                        "dashboard-running-tool",
                        rust_i18n::t!("ui.dashboard.tool_running").to_string(),
                        None,
                        true,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.select_tool(MCP, cx);
                        if this.tool == MCP {
                            this.choose_mcp_page(McpPage::Tools, cx);
                            this.mcp.tools_ui.detail_open = true;
                            cx.notify();
                        }
                    })),
            );
        }
        if let Some(task) = self.intruder_task(cx) {
            count += 1;
            body = body
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(ui::space().sm)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(typography.ui_size)
                                .child(format!(
                                    "{} {} · {} / {} · {:.0} req/s",
                                    task.method, task.path, task.sent, task.total, task.rate
                                )),
                        )
                        .child(
                            ButtonStyle::Bordered
                                .button(
                                    "task-pause",
                                    if task.paused { "Resume" } else { "Pause" },
                                    Some(Icon::Pause),
                                    true,
                                    cx,
                                )
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.toggle_intruder_pause(cx)),
                                ),
                        )
                        .child(
                            ButtonStyle::Bordered
                                .button("task-stop", "Stop", None, true, cx)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.toggle_intruder_run(cx)),
                                ),
                        ),
                )
                .child(
                    Progress::new("dashboard-task-progress")
                        .value(if task.total > 0 {
                            task.sent as f32 / task.total as f32 * 100.0
                        } else {
                            0.0
                        })
                        .accessibility_label(rust_i18n::t!("ui.dashboard.running").to_string()),
                );
        }
        (count > 0).then(|| {
            section(
                rust_i18n::t!("ui.dashboard.running").to_string(),
                Some(count),
                theme,
                typography,
            )
            .debug_selector(|| "dashboard-running".into())
            .child(body)
        })
    }

    fn render_dashboard_events(
        &self,
        theme: &Theme,
        typography: &Typography,
        cx: &mut Context<Self>,
    ) -> Div {
        let errors = self
            .events
            .iter()
            .filter(|event| event.level == Level::Error)
            .count();
        let label = if errors > 0 {
            rust_i18n::t!("ui.dashboard.events_errors", count = errors).to_string()
        } else {
            crate::i18n::text("Event log")
        };
        let open = self.dashboard_events_open;
        let trigger = ButtonStyle::Ghost
            .button(
                "dashboard-events-toggle",
                label,
                Some(if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                }),
                true,
                cx,
            )
            .debug_selector(|| "dashboard-events-toggle".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.dashboard_events_open = !this.dashboard_events_open;
                cx.notify();
            }));
        let mut content = div()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .pt(ui::space().md);
        if open {
            let mut filters = ui::segmented_track(theme);
            for (label, level) in [
                ("All", None),
                ("Info", Some(Level::Info)),
                ("Warning", Some(Level::Warn)),
                ("Error", Some(Level::Error)),
            ] {
                filters = filters.child(
                    ui::segment(
                        SharedString::from(format!("event-filter-{label}")),
                        label,
                        self.events_filter == level,
                        theme,
                        typography,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.events_filter = level;
                        cx.notify();
                    })),
                );
            }
            content = content.child(div().flex().child(filters));
            for event in self
                .events
                .iter()
                .rev()
                .filter(|event| self.events_filter.is_none_or(|level| level == event.level))
            {
                let (label, color) = match event.level {
                    Level::Info => ("Info", theme.secondary),
                    Level::Warn => ("Warning", theme.warning),
                    Level::Error => ("Error", theme.danger),
                };
                content = content.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(ui::space().sm)
                        .py(ui::space().xs)
                        .text_size(typography.small)
                        .child(
                            div()
                                .flex_none()
                                .text_color(theme.secondary)
                                .child(crate::logger::local_clock(event.at)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(color)
                                .child(crate::i18n::text(label)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_color(theme.label)
                                .child(event.message.clone()),
                        ),
                );
            }
        }
        div().flex_none().min_w_0().p(ui::space().lg).child(
            Collapsible::new()
                .open(open)
                .child(div().flex().child(trigger))
                .content(content),
        )
    }
}

/// A project fact that is also the way to its page: a quiet label, its value and, for a
/// listener, a dot showing whether it is up.
fn stat_tile(
    id: &'static str,
    label: &'static str,
    value: String,
    detail: Option<String>,
    dot: Option<gpui_kit::Rgba>,
    theme: &Theme,
    typography: &Typography,
) -> gpui_kit::Stateful<Div> {
    ui::pressable(
        div()
            .id(id)
            .debug_selector(move || id.into())
            .flex_1()
            .min_w(px(150.0))
            .flex()
            .flex_col()
            .gap(ui::space().xxs)
            .px(ui::space().md)
            .py(ui::space().sm)
            .rounded(theme.radius_card)
            .bg(theme.soft_fill())
            .child(
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(crate::i18n::text(label)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(ui::space().xs)
                    .text_size(typography.ui_size * 1.5)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.label)
                    .children(dot.map(|colour| ui::status_dot(colour, theme)))
                    .child(value),
            )
            .child(
                div()
                    .h(typography.small * 1.3)
                    .truncate()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(detail.unwrap_or_default()),
            ),
        true,
        theme,
    )
}
fn listener_dot(running: bool, failed: bool, theme: &Theme) -> gpui_kit::Rgba {
    if failed {
        theme.danger
    } else if running {
        theme.success
    } else {
        theme.tertiary
    }
}
fn listener_status(running: bool, failed: bool) -> String {
    if failed {
        crate::i18n::text("Error")
    } else if running {
        rust_i18n::t!("ui.dashboard.enabled").to_string()
    } else {
        rust_i18n::t!("ui.dashboard.disabled").to_string()
    }
}
fn section(title: String, count: Option<usize>, theme: &Theme, typography: &Typography) -> Div {
    div().min_w_0().child(
        div()
            .px(ui::space().lg)
            .py(ui::space().md)
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .border_b_1()
            .border_color(theme.hairline())
            .child(
                div()
                    .text_size(typography.ui_size)
                    .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                    .text_color(theme.label)
                    .child(title),
            )
            .children(count.map(|count| {
                div()
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(format_count(count))
            })),
    )
}
fn quiet_empty(key: &'static str, theme: &Theme, typography: &Typography) -> Div {
    div()
        .p(ui::space().sm)
        .text_size(typography.ui_size)
        .text_color(theme.secondary)
        .child(rust_i18n::t!(key).to_string())
}
fn summary_row(
    title: &str,
    detail: &str,
    at: Option<u64>,
    theme: &Theme,
    typography: &Typography,
) -> Div {
    div()
        .w_full()
        .flex()
        .items_center()
        .gap(ui::space().md)
        .p(ui::space().sm)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(ui::space().xs)
                .child(
                    div()
                        .debug_selector(|| "dashboard-recent-title".into())
                        .line_clamp(2)
                        .text_size(typography.ui_size)
                        .text_color(theme.label)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .debug_selector(|| "dashboard-recent-detail".into())
                        .truncate()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child(detail.to_string()),
                ),
        )
        .children(at.map(|at| {
            div()
                .flex_none()
                .text_size(typography.small)
                .text_color(theme.secondary)
                .child(crate::logger::stamp(at, crate::logger::now_ms()))
        }))
}
