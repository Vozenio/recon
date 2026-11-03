use super::*;
use crate::ui::{self, ButtonStyle, Hint as _, Named as _};
use gpui_kit::{IntoElement, TestSupportExt as _, div, px};
impl Workspace {
    #[allow(clippy::too_many_arguments)]
    fn managed_tool_row(
        &self,
        name: &str,
        enabled: bool,
        local: bool,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::Stateful<gpui_kit::Div> {
        let selected =
            self.mcp.tools_ui.selected.as_deref() == Some(name) && self.mcp.tools_ui.detail_open;
        let inspect = name.to_owned();
        let inspect_selector = inspect.clone();
        let toggle = name.to_owned();
        let toggle_selector = toggle.clone();
        let fill = theme.collection_selection(
            self.mcp.tools_ui.list_focus.contains_focused(window, cx),
            window.is_window_active(),
        );
        let hover = theme.row_hover();
        // One surface for the whole row, name and switch alike: the selection or hover fill is
        // painted once here, and the name inside is plain.
        div()
            .id(SharedString::from(format!("tool-row-{name}")))
            .flex_none()
            .flex()
            .items_center()
            .gap(ui::space().sm)
            .mx(ui::space().sm)
            .rounded(theme.radius_compact)
            .when(selected, |row| row.bg(fill))
            .when(!selected, |row| row.hover(move |style| style.bg(hover)))
            .child(
                div()
                    .id(SharedString::from(format!("tool-inspect-{name}")))
                    .test_support()
                    .flex()
                    .items_center()
                    .flex_1()
                    .min_w_0()
                    .h(px(ui::name_row_height(typography)))
                    .px(ui::space().sm)
                    .text_size(typography.ui_size)
                    .line_height(typography.ui_size * 1.5)
                    .cursor(ui::action_cursor(true))
                    .aria_label(name.to_owned())
                    .debug_selector(move || format!("tool-inspect-{inspect_selector}"))
                    .child(ui::TruncatedLabel::new(
                        SharedString::from(format!("tool-name-{name}")),
                        name.to_owned(),
                    ))
                    .on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.open_local_tool(inspect.clone(), cx)
                        }),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("tool-toggle-{name}")))
                    .test_support()
                    .debug_selector(move || format!("tool-enable-{toggle_selector}"))
                    .flex_none()
                    .pr(ui::space().sm)
                    .child(
                        ui::switch(
                            SharedString::from(format!("tool-enable-{name}")),
                            enabled,
                            name.to_owned(),
                            theme,
                        )
                        .on_click(cx.listener(
                            move |this, wanted: &bool, _, cx| {
                                this.toggle_project_tool(&toggle, *wanted, local, cx)
                            },
                        )),
                    ),
            )
    }

    pub(super) fn render_tool_management(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        use gpui_kit::component::scroll::ScrollableElement as _;
        let theme = *theme;
        let form = &self.mcp.tools_ui;
        let width = self.mcp_content_width(window);
        let compact = ui::master_detail_compact(width, typography);
        let query = form.search.read(cx).text().to_lowercase();
        let mut list = div()
            .id("managed-tools-list")
            .track_focus(&form.list_focus)
            .track_scroll(&form.list_scroll)
            .vertical_scrollbar(&form.list_scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_0()
            // Rows add sm of their own, so they and the labels land on the header's inset.
            .py(ui::space().sm)
            .px(px(ui::BAND_INSET) - ui::space().sm);
        let shell_shown = |tool: &crate::local_tool::LocalTool| {
            let enabled = self
                .settings
                .project_tools
                .iter()
                .find(|configured| configured.name == tool.name)
                .is_some_and(|configured| configured.enabled);
            form.category != 1
                && !(form.enabled_only && !enabled)
                && format!("{} {} {}", tool.name, tool.description, tool.when_to_use)
                    .to_lowercase()
                    .contains(&query)
        };
        let builtin_shown = crate::mcp::tools::builtin_tools()
            .iter()
            .filter(|tool| {
                let name = tool.name.to_string();
                let enabled = !self.settings.disabled_tools.contains(&name);
                let description = tool.description.as_deref().unwrap_or("");
                form.category != 2
                    && !(form.enabled_only && !enabled)
                    && format!("{name} {description}")
                        .to_lowercase()
                        .contains(&query)
            })
            .count();
        // A group heading appears only over rows that are shown, and counts what is shown.
        if self.settings.mcp.tools.iter().any(shell_shown) {
            list = list.child(
                div()
                    .px(ui::space().sm)
                    .text_color(theme.secondary)
                    .text_size(typography.small)
                    .child(crate::i18n::text("Shell tools")),
            );
        }
        if let Some(run) = &form.test_run {
            list = list.child(
                div().flex().child(
                    ButtonStyle::Bordered
                        .small_button(
                            "local-tool-view-test",
                            rust_i18n::t!("ui.tools.view_test").to_string(),
                            None,
                            !form.editing,
                            cx,
                        )
                        .debug_selector(|| "local-tool-view-test".into())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.mcp.tools_ui.editing = false;
                            this.mcp.tools_ui.detail_open = true;
                            cx.notify();
                        })),
                ),
            );
            if form.running {
                list = list.child(
                    div()
                        .text_size(typography.small)
                        .text_color(theme.secondary)
                        .child(
                            rust_i18n::t!(
                                "ui.tools.test_summary",
                                name = &run.name,
                                project = &run.project,
                                state = rust_i18n::t!("ui.tools.test_running")
                            )
                            .to_string(),
                        ),
                );
            }
        }
        for tool in &self.settings.mcp.tools {
            let name = tool.name.clone();
            let enabled = self
                .settings
                .project_tools
                .iter()
                .find(|configured| configured.name == name)
                .is_some_and(|configured| configured.enabled);
            if form.category == 1
                || (form.enabled_only && !enabled)
                || !format!("{} {} {}", tool.name, tool.description, tool.when_to_use)
                    .to_lowercase()
                    .contains(&query)
            {
                continue;
            }
            list = list
                .child(self.managed_tool_row(&name, enabled, true, &theme, typography, window, cx));
        }
        if builtin_shown > 0 {
            list = list.child(
                div()
                    .mt(ui::space().md)
                    .px(ui::space().sm)
                    .text_size(typography.small)
                    .text_color(theme.secondary)
                    .child(
                        rust_i18n::t!("ui.mcp.builtin_summary", count = builtin_shown).to_string(),
                    ),
            );
        }
        for tool in crate::mcp::tools::builtin_tools() {
            let name = tool.name.to_string();
            let enabled = !self.settings.disabled_tools.contains(&name);
            let description = tool.description.as_deref().unwrap_or("");
            if form.category == 2
                || (form.enabled_only && !enabled)
                || !format!("{name} {description}")
                    .to_lowercase()
                    .contains(&query)
            {
                continue;
            }
            list = list.child(
                self.managed_tool_row(&name, enabled, false, &theme, typography, window, cx),
            );
        }
        // The same head as Resources and Findings: the search and the list's one command.
        let controls = ui::collection_header(
            ui::collection_search(
                form.search.read(cx).focus_handle.is_focused(window),
                form.search.clone(),
                &theme,
            )
            .debug_selector(|| "tools-search".into()),
            ui::collection_new_button("local-tool-add", "local-tool-add", !form.running, cx)
                .hint(ui::Tooltip::text("Add shell tool"))
                .on_click(cx.listener(|this, _, _, cx| this.edit_local_tool(None, cx))),
        );
        let mut categories = ui::segmented_track(&theme);
        for (index, label) in ["All", "Built-in", "Shell"].into_iter().enumerate() {
            categories = categories.child(
                ui::segment(
                    ("tool-category", index),
                    label,
                    form.category == index as u8,
                    &theme,
                    typography,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.mcp.tools_ui.category = index as u8;
                    cx.notify();
                })),
            );
        }
        let filters = ui::collection_filters(&theme)
            .child(categories)
            .child({
                let target = MenuTarget::ToolSets;
                let label = crate::mcp::tools::BuiltinToolSet::ALL
                    .into_iter()
                    .find(|preset| preset.is_active(&self.settings.disabled_tools))
                    .map_or("Custom tool set", |preset| preset.label());
                self.anchored_menu_button(
                    ui::filter_button(
                        "tools-preset",
                        label,
                        self.menu_is_open(target),
                        &theme,
                        typography,
                        cx,
                    )
                    .debug_selector(|| "tools-preset".into()),
                    target,
                    cx,
                )
            })
            .child({
                let target = MenuTarget::ToolFilters;
                self.anchored_menu_button(
                    ui::filter_button(
                        "tools-filter",
                        if form.enabled_only {
                            "Enabled only"
                        } else {
                            "Filter"
                        },
                        self.menu_is_open(target),
                        &theme,
                        typography,
                        cx,
                    )
                    .debug_selector(|| "tools-filter".into()),
                    target,
                    cx,
                )
            });
        let left = ui::card(&theme)
            .flex_1()
            .min_w_0()
            .min_h_0()
            .debug_selector(|| "managed-tools-card".into())
            .child(controls)
            .child(filters)
            .child(list);
        let mut right = div()
            .id("local-tool-form")
            .track_scroll(&form.form_scroll)
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(ui::space().sm)
            .p(ui::space().md);
        let mut footer = None;
        if let Some(run) = &form.test_run {
            let state = if run.stopping {
                rust_i18n::t!("ui.tools.test_stopping")
            } else if form.running {
                rust_i18n::t!("ui.tools.test_running")
            } else if run.cancelled {
                rust_i18n::t!("ui.tools.test_cancelled")
            } else if run.failed {
                rust_i18n::t!("ui.tools.test_failed")
            } else {
                rust_i18n::t!("ui.tools.test_completed")
            };
            right = right.child(
                div()
                    .debug_selector(|| "local-tool-run-status".into())
                    .flex_none()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui::space().sm)
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .text_color(if run.failed {
                                theme.danger
                            } else {
                                theme.secondary
                            })
                            .child(
                                rust_i18n::t!(
                                    "ui.tools.test_summary",
                                    name = &run.name,
                                    project = &run.project,
                                    state = state
                                )
                                .to_string(),
                            )
                            .when_some(run.elapsed, |view, elapsed| {
                                view.child(format!(" · {}", format_millis(elapsed.as_millis())))
                            })
                            .when(run.epoch != self.project_epoch, |view| {
                                view.child(format!(
                                    " · {}",
                                    rust_i18n::t!("ui.tools.previous_project")
                                ))
                            }),
                    )
                    .when(form.running, |view| {
                        view.child(
                            ButtonStyle::Bordered
                                .button(
                                    "local-tool-stop-test",
                                    rust_i18n::t!("ui.tools.stop_test").to_string(),
                                    None,
                                    !run.stopping,
                                    cx,
                                )
                                .debug_selector(|| "local-tool-stop-test".into())
                                .on_click(cx.listener(|this, _, _, cx| this.stop_tool_test(cx))),
                        )
                    }),
            );
        }
        if form.editing {
            right = right.child(div().flex_none().text_size(typography.small).text_color(theme.secondary).child(crate::i18n::text("Registration and command apply globally. Default values apply only to this project.")));
            let field = |label: &'static str,
                         selector: &'static str,
                         editor: &Entity<Editor>,
                         tall: bool| {
                gpui_kit::component::form::field()
                    .label(crate::i18n::text(label))
                    .child(
                        ui::editor_field(editor, window, &theme, cx)
                            .flex_none()
                            .debug_selector(move || selector.into())
                            // The code editor paints its own white gutter, so its well is white too.
                            .when(tall, |field| {
                                field
                                    .h(gpui_kit::rems(6.0))
                                    .bg(theme.elevated)
                                    .border_color(theme.separator)
                            }),
                    )
            };
            let form_fields = gpui_kit::component::form::v_form()
                .child(field("Name", "local-tool-name", &form.name, false))
                .child(field(
                    "Description",
                    "local-tool-description",
                    &form.description,
                    false,
                ))
                .child(field(
                    "When to use",
                    "local-tool-conditions",
                    &form.conditions,
                    false,
                ))
                .child(field(
                    "Shell command",
                    "local-tool-command",
                    &form.command,
                    true,
                ))
                .child(field(
                    "Timeout (seconds)",
                    "local-tool-timeout",
                    &form.timeout,
                    false,
                ));
            right = right.child(form_fields)
                .child(div().flex_none().text_size(typography.small).text_color(theme.tertiary).child(crate::i18n::text(if cfg!(windows) { "PowerShell · JSON input on stdin" } else { "/bin/sh · JSON input on stdin" })))
                .child(div().flex_none().text_size(typography.small).text_color(theme.tertiary).child(crate::i18n::text("JSON arguments arrive on stdin. Runs in the project directory. Saving approves this command for this project; large output is truncated with a marker.")))
                .child(self.render_parameter_schema(&theme, typography, window, cx))
                .child(self.render_parameter_values(false, &theme, typography, window, cx))
;
            footer = Some(
                div()
                    .debug_selector(|| "local-tool-edit-actions".into())
                    .flex_none()
                    .p(ui::space().lg)
                    .border_t_1()
                    .border_color(theme.hairline())
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(ui::space().sm)
                    .children(form.error.as_ref().map(|error| {
                        div()
                            .id("local-tool-save-error")
                            .w_full()
                            .max_h(gpui_kit::rems(6.0))
                            .overflow_y_scroll()
                            .text_color(theme.danger)
                            .child(crate::i18n::text(error))
                    }))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(typography.small)
                            .text_color(if form.draft_error.is_some() {
                                theme.danger
                            } else {
                                theme.secondary
                            })
                            .child(crate::i18n::text(form.draft_error.clone().unwrap_or_else(
                                || {
                                    if self.tool_draft_changed(cx) {
                                        "Unsaved changes · draft kept for recovery".into()
                                    } else if form.selected.is_none() {
                                        rust_i18n::t!("ui.feedback.new_tool_hint").to_string()
                                    } else {
                                        String::new()
                                    }
                                },
                            ))),
                    )
                    .child(
                        div()
                            .flex_none()
                            .flex()
                            .items_center()
                            .gap(ui::space().sm)
                            .child(
                                ButtonStyle::Bordered
                                    .button("local-tool-cancel", "Cancel", None, true, cx)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.request_tool_close(cx);
                                    })),
                            )
                            .child(
                                ButtonStyle::Filled
                                    .button(
                                        "local-tool-save",
                                        "Save",
                                        None,
                                        self.tool_draft_changed(cx),
                                        cx,
                                    )
                                    .debug_selector(|| "local-tool-save".into())
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.save_local_tool(cx)),
                                    ),
                            ),
                    ),
            );
        } else if let Some(tool) = crate::mcp::tools::builtin_tools()
            .into_iter()
            .find(|tool| Some(tool.name.as_ref()) == form.selected.as_deref())
        {
            right = right
                .child(
                    div()
                        .debug_selector(|| "builtin-tool-description".into())
                        .flex_none()
                        .line_height(typography.ui_size * 1.5)
                        .child(tool.description.as_deref().unwrap_or("").to_string()),
                )
                .child(
                    div()
                        .flex_none()
                        .mt(ui::space().md)
                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                        .child(crate::i18n::text("Parameters")),
                );
            let schema = tool.input_schema.as_ref();
            if let Some(parameters) = schema
                .get("properties")
                .and_then(serde_json::Value::as_object)
            {
                for (name, parameter) in parameters {
                    let required = schema
                        .get("required")
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|names| {
                            names.iter().any(|value| value.as_str() == Some(name))
                        });
                    let kind = parameter
                        .get("type")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or("value");
                    right = right.child(
                        div()
                            .flex_none()
                            .flex()
                            .flex_col()
                            .gap(ui::space().xs)
                            .py(ui::space().sm)
                            .border_b_1()
                            .border_color(theme.hairline())
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(ui::space().sm)
                                    .child(div().child(name.clone()))
                                    .child(
                                        div()
                                            .text_size(typography.small)
                                            .text_color(theme.secondary)
                                            .child(kind.to_string()),
                                    )
                                    .when(required, |row| {
                                        row.child(
                                            div()
                                                .text_size(typography.small)
                                                .text_color(theme.secondary)
                                                .child(
                                                    rust_i18n::t!("ui.tools.required_parameter")
                                                        .to_string(),
                                                ),
                                        )
                                    }),
                            )
                            .when_some(
                                parameter
                                    .get("description")
                                    .and_then(serde_json::Value::as_str),
                                |row, description| {
                                    row.child(
                                        div()
                                            .text_color(theme.secondary)
                                            .child(description.to_string()),
                                    )
                                },
                            )
                            .when_some(
                                parameter.get("enum").and_then(serde_json::Value::as_array),
                                |row, values| {
                                    row.child(
                                        div()
                                            .font_family(typography.mono.clone())
                                            .text_size(typography.small)
                                            .text_color(theme.secondary)
                                            .child(
                                                values
                                                    .iter()
                                                    .map(|value| {
                                                        value
                                                            .as_str()
                                                            .map(str::to_owned)
                                                            .unwrap_or_else(|| value.to_string())
                                                    })
                                                    .collect::<Vec<_>>()
                                                    .join(" · "),
                                            ),
                                    )
                                },
                            ),
                    );
                }
            }
            right = right
                .child(
                    div().flex_none().flex().items_center().child(
                        ButtonStyle::Ghost
                            .button(
                                "builtin-tool-schema",
                                rust_i18n::t!("ui.tools.input_schema").to_string(),
                                Some(if form.schema_open {
                                    Icon::ChevronDown
                                } else {
                                    Icon::ChevronRight
                                }),
                                true,
                                cx,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mcp.tools_ui.schema_open = !this.mcp.tools_ui.schema_open;
                                cx.notify();
                            })),
                    ),
                )
                .when(form.schema_open, |body| {
                    body.child(ui::code_block(&theme, typography).flex_none().child(
                        serde_json::to_string_pretty(&tool.input_schema).unwrap_or_default(),
                    ))
                });
        } else if let Some(tool) = form.selected.as_ref().and_then(|name| {
            self.settings
                .mcp
                .tools
                .iter()
                .find(|tool| &tool.name == name)
        }) {
            let name = tool.name.clone();
            let available = self.tool_catalog().local(&name).is_some();
            right = right
                .child(div().flex_none().child(tool.description.clone()))
                .child(
                    div().flex_none().text_color(theme.secondary).child(
                        rust_i18n::t!("ui.label.tool_when", p0 = (tool.when_to_use).to_string())
                            .to_string(),
                    ),
                )
                .child(
                    div().flex_none().flex().child(
                        ButtonStyle::Ghost
                            .button(
                                "local-tool-configuration",
                                rust_i18n::t!("ui.tools.configuration").to_string(),
                                Some(if form.schema_open {
                                    Icon::ChevronDown
                                } else {
                                    Icon::ChevronRight
                                }),
                                true,
                                cx,
                            )
                            .debug_selector(|| "local-tool-configuration".into())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.mcp.tools_ui.schema_open = !this.mcp.tools_ui.schema_open;
                                cx.notify();
                            })),
                    ),
                )
                .when(form.schema_open, |body| {
                    body.child(
                        ui::code_block(&theme, typography)
                            .debug_selector(|| "local-tool-command".into())
                            .flex_none()
                            .child(tool.command.clone()),
                    )
                })
                .child(self.render_parameter_values(true, &theme, typography, window, cx));
            right = right.child(
                div()
                    .debug_selector(|| "local-tool-actions".into())
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap(ui::space().sm)
                    .when(!available, |actions| {
                        actions.child(
                            div()
                                .debug_selector(|| "local-tool-enable-hint".into())
                                .text_size(typography.small)
                                .text_color(theme.secondary)
                                .child(crate::i18n::text(
                                    "Enable this tool in the project list before running a test.",
                                )),
                        )
                    })
                    .children(form.error.as_ref().map(|error| {
                        div()
                            .id("local-tool-feedback")
                            .debug_selector(|| "local-tool-test-error".into())
                            .max_h(gpui_kit::rems(6.0))
                            .overflow_y_scroll()
                            .text_color(theme.danger)
                            .child(crate::i18n::text(error))
                    }))
                    .child(
                        div().flex().items_center().child(
                            ButtonStyle::Bordered
                                .button(
                                    "local-tool-test",
                                    if form.running { "Running" } else { "Run test" },
                                    None,
                                    !form.running && available,
                                    cx,
                                )
                                .debug_selector(|| "local-tool-test".into())
                                .on_click(cx.listener(|this, _, _, cx| this.test_local_tool(cx))),
                        ),
                    ),
            );
        } else if form.test_run.is_none() {
            right = right.child(ui::empty_state(
                "Add a local tool",
                "Register a command once, then enable it and supply parameters for each project.",
                Icon::Braces,
                &theme,
                typography,
            ));
        }
        if !form.editing
            && self
                .settings
                .mcp
                .tools
                .iter()
                .any(|tool| Some(&tool.name) == form.selected.as_ref())
            && !form.result.read(cx).text().is_empty()
        {
            right = right.child(self.render_tool_result(&theme, typography, window, cx));
        }
        let detail = if form.detail_open {
            Some(
                ui::card(&theme)
                    .debug_selector(|| "local-tool-detail".into())
                    .track_focus(&form.detail_focus)
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .when(form.editing || form.selected.is_some(), |card| {
                        card.child(
                            ui::panel_header(typography)
                                .debug_selector(|| "local-tool-header".into())
                                .border_b_1()
                                .border_color(theme.hairline())
                                .when(compact, |header| {
                                    header.child(
                                        ui::icon_button(
                                            "tools-back",
                                            Icon::ChevronLeft,
                                            false,
                                            &theme,
                                        )
                                        .named("Back to tools", None)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.request_tool_back(cx)
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_ellipsis()
                                        .font_weight(gpui_kit::FontWeight::SEMIBOLD)
                                        .child(if form.editing {
                                            if form.selected.is_some() {
                                                rust_i18n::t!("ui.title.edit_tool").to_string()
                                            } else {
                                                crate::i18n::text("Add shell tool")
                                            }
                                        } else {
                                            form.selected.clone().unwrap_or_default()
                                        }),
                                )
                                // A built-in tool's definition is fixed; what can change is whether
                                // this project offers it, so that switch sits in its header.
                                .when_some(
                                    form.selected.clone().filter(|name| {
                                        !form.editing && crate::mcp::tools::is_builtin(name)
                                    }),
                                    |header, name| {
                                        let enabled = !self.settings.disabled_tools.contains(&name);
                                        header.child(
                                            div()
                                                .id("builtin-tool-enable")
                                                .debug_selector(|| "builtin-tool-enable".into())
                                                .flex_none()
                                                .child(
                                                    ui::switch(
                                                        "builtin-tool-enable-switch",
                                                        enabled,
                                                        name.clone(),
                                                        &theme,
                                                    )
                                                    .on_click(cx.listener(
                                                        move |this, wanted: &bool, _, cx| {
                                                            this.toggle_project_tool(
                                                                &name, *wanted, false, cx,
                                                            )
                                                        },
                                                    )),
                                                ),
                                        )
                                    },
                                )
                                .when(!form.editing, |header| {
                                    let Some((index, tool)) =
                                        self.settings.mcp.tools.iter().enumerate().find(
                                            |(_, tool)| Some(&tool.name) == form.selected.as_ref(),
                                        )
                                    else {
                                        return header;
                                    };
                                    let name = tool.name.clone();
                                    let target = MenuTarget::LocalTool(index);
                                    header
                                        .child(
                                            ButtonStyle::Bordered
                                                .button(
                                                    "local-tool-edit",
                                                    "Edit",
                                                    None,
                                                    !form.running,
                                                    cx,
                                                )
                                                .debug_selector(|| "local-tool-edit".into())
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    if !this.mcp.tools_ui.running {
                                                        this.edit_local_tool(
                                                            Some(name.clone()),
                                                            cx,
                                                        );
                                                    }
                                                })),
                                        )
                                        .child(self.more_menu_button(
                                            "local-tool-more",
                                            target,
                                            &theme,
                                            cx,
                                        ))
                                })
                                .child(
                                    ui::icon_button("local-tool-close", Icon::Close, false, &theme)
                                        .named("Close", Some("⎋"))
                                        .flex_none()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.request_tool_close(cx)
                                        })),
                                ),
                        )
                    })
                    // The scrollbar sits on a still layer over the scrolling form, so it stays
                    // in place and visible instead of travelling with the content.
                    .child({
                        use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .child(right)
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .debug_selector(|| "local-tool-scrollbar".into())
                                    .child(
                                        Scrollbar::vertical(&form.form_scroll)
                                            .mode(ScrollbarMode::Always),
                                    ),
                            )
                    })
                    .children(footer),
            )
        } else {
            None
        };
        let page = div().flex_1().min_h_0().min_w_0().flex().items_stretch();
        match detail {
            Some(detail) if !compact => {
                let (minimum, maximum) = ui::master_list_bounds(width, typography);
                let preferred = Workspace::split_size(
                    &form.split,
                    0,
                    self.settings.window.tools_list_width,
                    300.0,
                    cx,
                );
                page.child(ui::master_detail_split(
                    "tools-split",
                    &form.split,
                    preferred,
                    (minimum, maximum),
                    left,
                    detail,
                    &theme,
                ))
                .into_any_element()
            }
            Some(detail) => page.child(detail).into_any_element(),
            None => page.child(left).into_any_element(),
        }
    }
}
