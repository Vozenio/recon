use super::mcp_tools::{ToolTestRun, execute_tool_test};
use super::*;
use crate::local_tool::{LocalTool, ProjectTool};
impl Workspace {
    pub(super) fn edit_local_tool(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        if !self.guard_tool_navigation(super::tool_draft::ToolNavigation::Edit(name.clone()), cx) {
            return;
        }
        self.load_local_tool(name, cx);
    }
    pub(super) fn load_local_tool(&mut self, name: Option<String>, cx: &mut Context<Self>) {
        if self.mcp.tools_ui.selected != name {
            self.mcp
                .tools_ui
                .test_arguments
                .update(cx, |editor, cx| editor.set_text("{}", cx));
            if self.mcp.tools_ui.test_run.is_none() {
                self.mcp
                    .tools_ui
                    .result
                    .update(cx, |editor, cx| editor.set_text("", cx));
            }
            self.mcp
                .tools_ui
                .result_search
                .update(cx, |editor, cx| editor.set_text("", cx));
        }
        self.mcp
            .tools_ui
            .form_scroll
            .set_offset(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(0.0)));
        let tool = name
            .as_ref()
            .and_then(|name| {
                self.settings
                    .mcp
                    .tools
                    .iter()
                    .find(|tool| &tool.name == name)
            })
            .cloned()
            .unwrap_or_default();
        let defaults = name
            .as_ref()
            .and_then(|name| {
                self.settings
                    .project_tools
                    .iter()
                    .find(|tool| &tool.name == name)
            })
            .map(|tool| serde_json::to_string_pretty(&tool.parameters).unwrap_or_default())
            .unwrap_or("{}".into());
        self.mcp.tools_ui.timeout.update(cx, |editor, cx| {
            editor.set_text(tool.timeout_secs.max(1).to_string(), cx)
        });
        if name.is_none() {
            self.mcp
                .tools_ui
                .timeout
                .update(cx, |editor, cx| editor.set_text("30", cx));
        }
        self.mcp.tools_ui.selected = name;
        self.mcp.tools_ui.editing = true;
        self.mcp.tools_ui.error = None;
        for (editor, text) in self.mcp.tools_ui.draft_fields().into_iter().zip([
            tool.name,
            tool.description,
            tool.when_to_use,
            tool.command,
            serde_json::to_string_pretty(&tool.parameters).unwrap_or_default(),
            defaults,
        ]) {
            editor.update(cx, |editor, cx| editor.set_text(text, cx));
        }
        self.mcp.tools_ui.detail_open = true;
        self.mcp.tools_ui.baseline = Some(self.tool_draft(cx));
        self.rebuild_parameter_forms(cx);
        self.restore_focus = Some(self.mcp.tools_ui.name.read(cx).focus_handle.clone());
        cx.notify();
    }
    pub(super) fn save_local_tool(&mut self, cx: &mut Context<Self>) {
        let form = &self.mcp.tools_ui;
        let read = |editor: &Entity<Editor>| editor.read(cx).text().to_string();
        let result = (|| {
            let tool = LocalTool {
                name: read(&form.name).trim().into(),
                description: read(&form.description),
                when_to_use: read(&form.conditions),
                command: read(&form.command),
                parameters: serde_json::from_str(&read(&form.parameters))
                    .map_err(|e| format!("Parameters: {e}"))?,
                timeout_secs: read(&form.timeout)
                    .trim()
                    .parse::<u32>()
                    .map_err(|_| "Timeout: enter a positive number of seconds")?,
            };
            tool.validate()?;
            if crate::mcp::tools::is_builtin(&tool.name) {
                return Err("This name is already used by a built-in tool".into());
            }
            if self
                .settings
                .has_other_tool(&tool.name, form.selected.as_deref())
            {
                return Err("A tool with this name already exists".into());
            }
            let defaults: std::collections::BTreeMap<String, String> = serde_json::from_str(&read(
                &form.defaults,
            ))
            .map_err(|e| {
                format!(
                    "Project parameters: {e}. Use string values, including numbers and booleans."
                )
            })?;
            tool.validate_defaults(&defaults)?;
            Ok::<_, String>((tool, defaults))
        })();
        match result {
            Err(error) => self.mcp.tools_ui.error = Some(error),
            Ok((tool, defaults)) => {
                let old = self.mcp.tools_ui.selected.clone();
                let mut settings = self.settings.clone();
                settings
                    .mcp
                    .tools
                    .retain(|other| Some(&other.name) != old.as_ref());
                let enabled = old
                    .as_ref()
                    .and_then(|name| {
                        settings
                            .project_tools
                            .iter()
                            .find(|tool| &tool.name == name)
                    })
                    .is_some_and(|tool| tool.enabled);
                settings
                    .project_tools
                    .retain(|other| Some(&other.name) != old.as_ref() && other.name != tool.name);
                settings.replace_local_tool(
                    tool.clone(),
                    ProjectTool {
                        name: tool.name.clone(),
                        enabled,
                        parameters: defaults,
                        approved_command: Some(tool.command.clone()),
                    },
                );
                if let Err(error) = self.store_tool_settings(settings) {
                    self.mcp.tools_ui.error = Some(error);
                } else {
                    self.mcp.tools_ui.selected = Some(tool.name);
                    self.mcp.tools_ui.editing = false;
                    self.restore_focus = Some(self.mcp.tools_ui.detail_focus.clone());
                    self.mcp.tools_ui.error = None;
                    self.remove_tool_draft();
                    self.notify_user(
                        if enabled {
                            "Tool saved · enabled in this project"
                        } else {
                            "Tool saved · disabled in this project"
                        },
                        cx,
                    );
                }
            }
        }
        cx.notify();
    }
    pub(super) fn store_tool_settings(&mut self, settings: Settings) -> Result<(), String> {
        self.persist_tools(&settings)?;
        self.settings = settings;
        self.sync_tool_catalog();
        Ok(())
    }
    pub(super) fn persist_tools(&self, settings: &crate::settings::Settings) -> Result<(), String> {
        // Restore the global configuration if the project write fails, keeping both in sync.
        crate::settings::save(settings).map_err(|error| {
            rust_i18n::t!("ui.feedback.save_tool_error", error = (error).to_string()).to_string()
        })?;
        if let Some(directory) = self.current_project.dir()
            && let Err(error) = settings.extract_project().save(&directory)
        {
            let rollback = crate::settings::save(&self.settings);
            let detail = rollback
                .err()
                .map(|error| {
                    rust_i18n::t!("ui.feedback.restore_tools_error", error = error.to_string())
                        .to_string()
                })
                .unwrap_or_default();
            return Err(rust_i18n::t!(
                "ui.feedback.save_project_tools_error",
                error = error.to_string(),
                p0 = detail
            )
            .to_string());
        }
        Ok(())
    }
    pub(super) fn toggle_project_tool(
        &mut self,
        name: &str,
        enabled: bool,
        custom: bool,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings.clone();
        settings.set_tool_enabled(name, enabled, custom);
        if let Err(error) = self.store_tool_settings(settings) {
            self.report_failure(error, cx);
        }
        cx.notify();
    }
    pub(super) fn apply_builtin_tool_set(
        &mut self,
        preset: crate::mcp::tools::BuiltinToolSet,
        cx: &mut Context<Self>,
    ) {
        let mut settings = self.settings.clone();
        preset.apply(&mut settings.disabled_tools);
        if let Err(error) = self.store_tool_settings(settings) {
            self.report_failure(error, cx);
        }
        self.restore_focus = Some(self.mcp.tools_ui.list_focus.clone());
        cx.notify();
    }
    pub(super) fn test_local_tool(&mut self, cx: &mut Context<Self>) {
        if self.mcp.tools_ui.running {
            return;
        }
        let name = self.mcp.tools_ui.selected.clone().unwrap_or_default();
        let catalog = self.tool_catalog();
        let Some((tool, project)) = catalog.local(&name) else {
            self.mcp.tools_ui.error =
                Some("Save and enable this tool in the project before testing".into());
            cx.notify();
            return;
        };
        let arguments = serde_json::from_str(self.mcp.tools_ui.test_arguments.read(cx).text())
            .map_err(|error| error.to_string())
            .and_then(|value| tool.arguments(&value, &project.parameters));
        let arguments = match arguments {
            Ok(arguments) => arguments,
            Err(error) => {
                self.mcp.tools_ui.error = Some(error);
                cx.notify();
                return;
            }
        };
        let tool = tool.clone();
        let directory = self.current_project.dir();
        let (cancel, stopped) = tokio::sync::oneshot::channel();
        self.mcp.tools_ui.test_run = Some(ToolTestRun {
            name,
            project: self.current_project.name().to_string(),
            epoch: self.project_epoch,
            started: std::time::Instant::now(),
            elapsed: None,
            failed: false,
            stopping: false,
            cancelled: false,
            cancel: Some(cancel),
        });
        self.mcp.tools_ui.running = true;
        self.mcp.tools_ui.error = None;
        self.mcp
            .tools_ui
            .result
            .update(cx, |editor, cx| editor.set_text("Running…", cx));
        let work = cx.background_spawn(async move {
            match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => {
                    runtime.block_on(execute_tool_test(tool, arguments, directory, stopped))
                }
                Err(error) => Err(error.to_string()),
            }
        });
        self.mcp.tools_ui.task = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.finish_tool_test(result, cx);
            })
            .ok();
        }));
        cx.notify();
    }
    pub(super) fn stop_tool_test(&mut self, cx: &mut Context<Self>) {
        if let Some(run) = &mut self.mcp.tools_ui.test_run
            && let Some(cancel) = run.cancel.take()
        {
            run.stopping = true;
            let _ = cancel.send(());
            cx.notify();
        }
    }
    pub(super) fn finish_tool_test(
        &mut self,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        self.mcp.tools_ui.running = false;
        self.mcp.tools_ui.task = None;
        if let Some(run) = &mut self.mcp.tools_ui.test_run {
            run.elapsed = Some(run.started.elapsed());
            run.cancelled = result.as_ref().is_err_and(|error| error == "Cancelled");
            run.failed = result.is_err() && !run.cancelled;
            run.stopping = false;
            run.cancel = None;
        }
        let text = result.as_ref().unwrap_or_else(|error| error).clone();
        let text = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|value| serde_json::to_string_pretty(&value).ok())
            .unwrap_or(text);
        self.mcp
            .tools_ui
            .result
            .update(cx, |editor, cx| editor.set_text(text, cx));
        self.mcp.tools_ui.error = None;
        self.refresh_tool_result_matches(cx);
        if let Some(run) = &self.mcp.tools_ui.test_run {
            let state = if run.cancelled {
                rust_i18n::t!("ui.tools.test_cancelled")
            } else if run.failed {
                rust_i18n::t!("ui.tools.test_failed")
            } else {
                rust_i18n::t!("ui.tools.test_completed")
            };
            self.log_event(
                if run.failed {
                    crate::events::Level::Error
                } else {
                    crate::events::Level::Info
                },
                rust_i18n::t!(
                    "ui.tools.test_summary",
                    name = &run.name,
                    project = &run.project,
                    state = state
                )
                .to_string(),
                cx,
            );
        }
        cx.notify();
    }
}
