use super::*;
use crate::local_tool::{LocalTool, ProjectTool};
use crate::mcp::bridge::ToolCatalog;
impl Workspace {
    pub(super) fn agent_tool_configs(
        &self,
        request: &crate::local_tool::ManageTool,
    ) -> Result<String, String> {
        request.validate()?;
        let catalog = self.tool_catalog();
        let mut configs = Vec::new();
        for tool in crate::mcp::tools::builtin_tools() {
            configs.push(serde_json::json!({
                "name": tool.name, "kind": "built-in", "description": tool.description,
                "enabled": !catalog.disabled.iter().any(|name| name.as_str() == tool.name.as_ref()),
                "input_schema": tool.input_schema, "configuration_scope": "current_project"
            }));
        }
        for tool in &catalog.tools {
            let project = catalog
                .project
                .iter()
                .find(|project| project.name == tool.name);
            let defaults: serde_json::Map<String, serde_json::Value> = project
                .into_iter()
                .flat_map(|project| &project.parameters)
                .map(|(name, value)| {
                    let kind = tool
                        .parameters
                        .iter()
                        .find(|parameter| &parameter.name == name)
                        .map(|parameter| parameter.kind);
                    let typed = if matches!(
                        kind,
                        Some(
                            crate::local_tool::ParameterType::Integer
                                | crate::local_tool::ParameterType::Boolean
                        )
                    ) {
                        serde_json::from_str(value).unwrap_or_else(|_| serde_json::json!(value))
                    } else {
                        serde_json::json!(value)
                    };
                    (name.clone(), typed)
                })
                .collect();
            configs.push(serde_json::json!({
                "name": tool.name, "kind": "shell", "description": tool.description,
                "when_to_use": tool.when_to_use, "command": tool.command,
                "parameters": tool.parameters, "timeout_secs": tool.timeout_secs,
                "enabled": project.is_some_and(|project| project.enabled),
                "command_approved": project.is_some_and(|project| project.approved_command.as_deref() == Some(tool.command.as_str())),
                "defaults": defaults,
                "definition_scope": "global", "configuration_scope": "current_project"
            }));
        }
        if let Some(name) = &request.name {
            let filter = name.to_lowercase();
            configs.retain(|tool| {
                tool["name"].as_str().is_some_and(|candidate| {
                    if request.action == crate::local_tool::ManageAction::List {
                        candidate.to_lowercase().contains(&filter)
                    } else {
                        candidate == name
                    }
                })
            });
        }
        let total = configs.len();
        let offset = request.offset.unwrap_or(0);
        let items: Vec<_> = configs
            .into_iter()
            .skip(offset)
            .take(request.limit.unwrap_or(50))
            .collect();
        let next = offset + items.len();
        Ok(
            serde_json::json!({"tools": items, "total": total, "offset": offset,
            "next_offset": (next < total).then_some(next), "project": self.current_project.name()})
            .to_string(),
        )
    }

    pub(super) fn prepare_tool_management(
        &self,
        request: &crate::local_tool::ManageTool,
        cx: &App,
    ) -> Result<crate::settings::Settings, String> {
        use crate::local_tool::ManageAction;
        request.validate()?;
        let name = request.name.as_deref().ok_or("name is required")?;
        let form = &self.mcp.tools_ui;
        if self.tool_draft_changed(cx)
            && (form.selected.as_deref() == Some(name) || form.name.read(cx).text() == name)
        {
            return Err(
                "This tool has unsaved edits in Recon; save or discard the draft before retrying"
                    .into(),
            );
        }
        let builtin = crate::mcp::tools::is_builtin(name);
        let mut settings = self.settings.clone();
        if builtin {
            if request.action == ManageAction::Add {
                return Err("A built-in tool already uses this name".into());
            }
            if request.description.is_some()
                || request.when_to_use.is_some()
                || request.command.is_some()
                || request.parameters.is_some()
                || request.timeout_secs.is_some()
                || request.defaults.is_some()
            {
                return Err("Built-in tools support enabled/disable only; their definitions cannot be edited".into());
            }
            let enabled =
                request.action != ManageAction::Disable && request.enabled.unwrap_or(true);
            settings.set_tool_enabled(name, enabled, false);
            return Ok(settings);
        }
        let existing = settings.mcp.tools.iter().position(|tool| tool.name == name);
        match request.action {
            ManageAction::Add if existing.is_some() => {
                return Err("This tool already exists; use update".into());
            }
            ManageAction::Update | ManageAction::Disable if existing.is_none() => {
                return Err(
                    "No tool has this name; use list to find tools or add to register one".into(),
                );
            }
            _ => {}
        }
        let mut tool = existing
            .map(|index| settings.mcp.tools[index].clone())
            .unwrap_or_else(|| LocalTool {
                name: name.into(),
                timeout_secs: 30,
                ..Default::default()
            });
        if let Some(value) = &request.description {
            tool.description = value.clone();
        }
        if let Some(value) = &request.when_to_use {
            tool.when_to_use = value.clone();
        }
        if let Some(value) = &request.command {
            tool.command = value.clone();
        }
        if let Some(value) = &request.parameters {
            tool.parameters = value.clone();
        }
        if let Some(value) = request.timeout_secs {
            tool.timeout_secs = value;
        }
        if request.action != ManageAction::Disable {
            tool.validate()?;
        }
        let mut project = settings
            .project_tools
            .iter()
            .find(|tool| tool.name == name)
            .cloned()
            .unwrap_or_else(|| ProjectTool {
                name: name.into(),
                ..Default::default()
            });
        if let Some(defaults) = &request.defaults {
            for (name, value) in defaults {
                let parameter = tool
                    .parameters
                    .iter()
                    .find(|parameter| &parameter.name == name)
                    .ok_or_else(|| {
                        rust_i18n::t!("ui.feedback.default_unknown", name = (name).to_string())
                            .to_string()
                    })?;
                let valid = match parameter.kind {
                    crate::local_tool::ParameterType::String => value.is_string(),
                    crate::local_tool::ParameterType::Integer => value.is_i64() || value.is_u64(),
                    crate::local_tool::ParameterType::Boolean => value.is_boolean(),
                };
                if !valid {
                    return Err(rust_i18n::t!(
                        "ui.feedback.default_type",
                        name = (name).to_string()
                    )
                    .to_string());
                }
            }
            project.parameters = defaults
                .iter()
                .map(|(name, value)| {
                    (
                        name.clone(),
                        value
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| value.to_string()),
                    )
                })
                .collect();
        }
        if request.action != ManageAction::Disable {
            tool.validate_defaults(&project.parameters)?;
        }
        project.enabled = match request.action {
            ManageAction::Disable => false,
            ManageAction::Add => request.enabled.unwrap_or(false),
            _ => request.enabled.unwrap_or(project.enabled),
        };
        settings.replace_local_tool(tool, project);
        Ok(settings)
    }

    pub(super) fn summarize_tool_management(
        &mut self,
        request: &crate::local_tool::ManageTool,
        cx: &mut Context<Self>,
    ) {
        let Some(approval) = self.agent.pending.last_mut() else {
            return;
        };
        let name = request.name.as_deref().unwrap_or_default();
        let current = self
            .settings
            .mcp
            .tools
            .iter()
            .find(|tool| tool.name == name);
        let global = request.description.is_some()
            || request.when_to_use.is_some()
            || request.command.is_some()
            || request.parameters.is_some()
            || request.timeout_secs.is_some();
        let mut changed = Vec::new();
        for (present, field) in [
            (request.description.is_some(), "description"),
            (request.when_to_use.is_some(), "usage"),
            (request.command.is_some(), "command"),
            (request.parameters.is_some(), "parameters"),
            (request.timeout_secs.is_some(), "timeout"),
            (request.defaults.is_some(), "defaults"),
            (request.enabled.is_some(), "availability"),
        ] {
            if present {
                changed.push(crate::i18n::text(field));
            }
        }
        approval.summary = vec![
            rust_i18n::t!(
                "ui.label.change_tool",
                p0 = crate::i18n::text(if request.action == crate::local_tool::ManageAction::Add {
                    "Register"
                } else {
                    "Update"
                }),
                name = (name).to_string()
            )
            .to_string(),
            rust_i18n::t!(
                "ui.label.changes_summary",
                p0 = (changed.join(", ")).to_string()
            )
            .to_string(),
            rust_i18n::t!(
                "ui.label.scope_summary",
                p0 = crate::i18n::text(if global {
                    "all projects (definition)"
                } else {
                    "this project"
                }),
                p1 = if self.current_project.is_temporary() {
                    rust_i18n::t!("ui.label.temporary").to_string()
                } else {
                    self.current_project.name().to_string()
                },
                p2 = crate::i18n::text(
                    if request.enabled.unwrap_or_else(|| self
                        .settings
                        .project_tools
                        .iter()
                        .any(|tool| tool.name == name && tool.enabled))
                    {
                        "enable & approve runs"
                    } else {
                        "disabled"
                    }
                )
            )
            .to_string(),
        ];
        approval.command_preview = request.command.as_ref().map(|command| {
            cx.new(|cx| {
                let before = current.map_or("(new tool)", |tool| tool.command.as_str());
                let mut editor = Editor::read_only(
                    rust_i18n::t!(
                        "ui.label.tool_diff",
                        before = crate::i18n::text(before),
                        command = (command).to_string()
                    )
                    .to_string(),
                    cx,
                );
                editor.wrap = true;
                editor
            })
        });
        approval.details_open = false;
    }

    pub(super) fn apply_tool_management(
        &mut self,
        request: &crate::local_tool::ManageTool,
        baseline: &ToolCatalog,
        approved_command: bool,
        client: &str,
        cx: &mut Context<Self>,
    ) -> Result<String, String> {
        if !self
            .tool_catalog()
            .same_target(baseline, request.name.as_deref().unwrap_or_default())
        {
            return Err("Project or tool configuration changed while awaiting approval; list tools and retry".into());
        }
        let mut settings = self.prepare_tool_management(request, cx)?;
        let name = request.name.as_deref().unwrap_or_default();
        if request.command.is_some() && approved_command {
            let command = settings
                .mcp
                .tools
                .iter()
                .find(|tool| tool.name == name)
                .map(|tool| tool.command.clone());
            if let Some(project) = settings
                .project_tools
                .iter_mut()
                .find(|tool| tool.name == name && tool.enabled)
            {
                project.approved_command = command;
            }
        }
        self.store_tool_settings(settings)?;
        if self.mcp.tools_ui.editing && self.mcp.tools_ui.selected == request.name {
            self.load_local_tool(request.name.clone(), cx);
        }
        self.log_event(
            crate::events::Level::Info,
            format!(
                "{client} · manage_tool {:?} · {}",
                request.action,
                request.name.as_deref().unwrap_or_default()
            ),
            cx,
        );
        cx.notify();
        let mut response: serde_json::Value =
            serde_json::from_str(&self.agent_tool_configs(request)?).map_err(|e| e.to_string())?;
        response["action"] = serde_json::to_value(request.action).map_err(|e| e.to_string())?;
        Ok(response.to_string())
    }
    pub(super) fn tool_catalog(&self) -> ToolCatalog {
        ToolCatalog {
            tools: self.settings.mcp.tools.clone(),
            project: self.settings.project_tools.clone(),
            disabled: self.settings.disabled_tools.clone(),
            epoch: self.project_epoch,
        }
    }
    pub(super) fn sync_tool_catalog(&self) {
        if let Some(bridge) = &self.mcp.bridge {
            bridge.set_catalog(self.tool_catalog());
        }
    }
}
