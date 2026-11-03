use super::confirm::ConfirmSpec;
use super::*;
use crate::ui::ButtonStyle;
use gpui_kit::{IntoElement, prelude::*};
use serde::{Deserialize, Serialize};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ToolDraft {
    selected: Option<String>,
    fields: [String; 6],
    #[serde(default)]
    timeout: Option<String>,
    baseline: Option<Box<ToolDraft>>,
}

#[derive(Clone)]
pub(super) enum ToolNavigation {
    Edit(Option<String>),
    Inspect(String),
    Page(McpPage),
    Tool(Tool),
    NewRepeaterTab,
    Back,
    Close,
}
pub(super) enum ToolConfirmation {
    Unsaved(ToolNavigation),
    Delete(String),
}
impl Workspace {
    pub(super) fn schedule_tool_draft(&mut self, cx: &mut Context<Self>) {
        let epoch = self.project_epoch;
        self.mcp.tools_ui.draft_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(400))
                .await;
            let _ = this.update(cx, |this, cx| {
                if epoch != this.project_epoch {
                    return;
                }
                this.mcp.tools_ui.draft_error = this.persist_tool_draft(cx).err();
                cx.notify();
            });
        }));
    }

    pub(super) fn tool_draft(&self, cx: &App) -> ToolDraft {
        let form = &self.mcp.tools_ui;
        ToolDraft {
            selected: form.selected.clone(),
            timeout: Some(form.timeout.read(cx).text().to_owned()),
            fields: form
                .draft_fields()
                .map(|field| field.read(cx).text().to_owned()),
            baseline: None,
        }
    }
    pub(super) fn tool_draft_changed(&self, cx: &App) -> bool {
        self.mcp.tools_ui.editing
            && self.mcp.tools_ui.baseline.as_ref() != Some(&self.tool_draft(cx))
    }
    fn tool_draft_path(&self) -> Option<std::path::PathBuf> {
        self.current_project
            .dir()
            .or_else(crate::paths::state_dir)
            .map(|dir| dir.join("local-tool-draft.json"))
    }
    pub(super) fn persist_tool_draft(&self, cx: &App) -> Result<(), String> {
        if !self.tool_draft_changed(cx) {
            if self.mcp.tools_ui.editing {
                self.remove_tool_draft();
            }
            return Ok(());
        }
        let Some(path) = self.tool_draft_path() else {
            return Err("Could not locate the tool draft directory".into());
        };
        self.persist_tool_draft_in(&path, cx)
    }
    pub(super) fn persist_tool_draft_in(
        &self,
        path: &std::path::Path,
        cx: &App,
    ) -> Result<(), String> {
        let mut draft = self.tool_draft(cx);
        draft.baseline = self.mcp.tools_ui.baseline.clone().map(Box::new);
        crate::paths::write_json_bounded(
            path,
            &draft,
            false,
            4 * 1024 * 1024,
            "Tool draft exceeds 4 MB; shorten the command or parameter values to keep recovery available",
        ).map_err(|e| {
            rust_i18n::t!("ui.feedback.tool_draft_save_error", e = e).to_string()
        })
    }

    pub(super) fn remove_tool_draft(&self) {
        if let Some(path) = self.tool_draft_path() {
            let _ = std::fs::remove_file(path);
        }
    }
    pub(super) fn restore_tool_draft(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.tool_draft_path() else {
            return;
        };
        if !path.exists() {
            return;
        }
        let result = crate::paths::read_bounded(&path, 4 * 1024 * 1024)
            .ok_or_else(|| "Could not read tool draft".to_owned())
            .and_then(|text| {
                serde_json::from_str::<ToolDraft>(&text).map_err(|e| {
                    rust_i18n::t!("ui.feedback.tool_draft_restore_error", e = (e).to_string())
                        .to_string()
                })
            });
        let draft = match result {
            Ok(draft) => draft,
            Err(error) => {
                self.report_failure(error, cx);
                return;
            }
        };
        let timeout = draft.timeout.unwrap_or_else(|| {
            self.settings
                .mcp
                .tools
                .iter()
                .find(|tool| Some(&tool.name) == draft.selected.as_ref())
                .map_or(30, |tool| tool.timeout_secs)
                .to_string()
        });
        let form = &mut self.mcp.tools_ui;
        form.timeout
            .update(cx, |editor, cx| editor.set_text(timeout, cx));
        form.selected = draft.selected;
        form.baseline = draft.baseline.map(|baseline| *baseline);
        form.editing = true;
        form.detail_open = true;
        for (editor, text) in form.draft_fields().into_iter().zip(draft.fields) {
            editor.update(cx, |editor, cx| editor.set_text(text, cx));
        }
        if !self.rebuild_parameter_forms(cx) {
            self.mcp.tools_ui.forms = super::tool_parameters::ParameterForms::advanced();
        }
        self.notify_user("Tool draft restored · MCP → Tools", cx);
    }
    pub(super) fn guard_tool_navigation(
        &mut self,
        next: ToolNavigation,
        cx: &mut Context<Self>,
    ) -> bool {
        // Finish the current decision before accepting another destination.
        // Resolution takes the confirmation before applying saved navigation.
        if self.mcp.tools_ui.confirmation.is_some() {
            return false;
        }
        if matches!(
            next,
            ToolNavigation::Tool(_) | ToolNavigation::Page(_) | ToolNavigation::NewRepeaterTab
        ) && (self.tool != MCP || self.mcp.page != McpPage::Tools)
        {
            return true;
        }
        if !self.tool_draft_changed(cx) {
            return true;
        }
        if let Err(error) = self.persist_tool_draft(cx) {
            self.mcp.tools_ui.error = Some(error);
        }
        self.mcp.tools_ui.confirmation = Some(ToolConfirmation::Unsaved(next));
        cx.notify();
        false
    }
    pub(super) fn open_local_tool(&mut self, name: String, cx: &mut Context<Self>) {
        if self.guard_tool_navigation(ToolNavigation::Inspect(name.clone()), cx) {
            self.apply_tool_navigation(ToolNavigation::Inspect(name), cx);
        }
    }
    pub(super) fn request_tool_back(&mut self, cx: &mut Context<Self>) {
        if self.guard_tool_navigation(ToolNavigation::Back, cx) {
            self.apply_tool_navigation(ToolNavigation::Back, cx);
        }
    }
    pub(super) fn request_tool_close(&mut self, cx: &mut Context<Self>) {
        if self.guard_tool_navigation(ToolNavigation::Close, cx) {
            self.apply_tool_navigation(ToolNavigation::Close, cx);
        }
    }
    fn apply_tool_navigation(&mut self, next: ToolNavigation, cx: &mut Context<Self>) {
        match next {
            ToolNavigation::Edit(name) => self.load_local_tool(name, cx),
            ToolNavigation::Inspect(name) => {
                self.mcp.tools_ui.schema_open = false;
                if crate::mcp::tools::builtin_tools()
                    .iter()
                    .any(|tool| tool.name.as_ref() == name)
                {
                    self.mcp.tools_ui.selected = Some(name);
                    self.mcp.tools_ui.editing = false;
                    self.mcp.tools_ui.detail_open = true;
                    self.mcp.tools_ui.schema_open = false;
                    self.mcp.tools_ui.error = None;
                    self.mcp
                        .tools_ui
                        .form_scroll
                        .set_offset(gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(0.0)));
                } else {
                    self.load_local_tool(Some(name), cx);
                    self.mcp.tools_ui.editing = false;
                }
                self.restore_focus = Some(self.mcp.tools_ui.detail_focus.clone());
            }
            ToolNavigation::Page(page) => self.choose_mcp_page(page, cx),
            ToolNavigation::Tool(tool) => self.select_tool(tool, cx),
            ToolNavigation::NewRepeaterTab => {
                self.create_repeater_tab(cx);
            }
            ToolNavigation::Back | ToolNavigation::Close => {
                if matches!(next, ToolNavigation::Close) {
                    self.mcp.tools_ui.selected = None;
                }
                self.mcp.tools_ui.editing = false;
                self.mcp.tools_ui.detail_open = false;
                self.restore_focus = Some(self.mcp.tools_ui.search.read(cx).focus_handle.clone());
                cx.notify();
            }
        }
    }
    pub(super) fn resolve_tool_changes(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(ToolConfirmation::Unsaved(next)) = self.mcp.tools_ui.confirmation.take() else {
            return;
        };
        if save {
            self.save_local_tool(cx);
            if self.mcp.tools_ui.editing {
                self.mcp.tools_ui.confirmation = Some(ToolConfirmation::Unsaved(next));
                return;
            }
        } else {
            self.mcp.tools_ui.editing = false;
            self.mcp.tools_ui.error = None;
            self.remove_tool_draft();
        }
        self.apply_tool_navigation(next, cx);
    }
    pub(super) fn delete_local_tool(&mut self, name: &str, cx: &mut Context<Self>) {
        let mut settings = self.settings.clone();
        settings.mcp.tools.retain(|tool| tool.name != name);
        settings.project_tools.retain(|tool| tool.name != name);
        match self.store_tool_settings(settings) {
            Ok(()) => {
                self.mcp.tools_ui.selected = None;
                self.mcp.tools_ui.detail_open = false;
                self.mcp.tools_ui.confirmation = None;
                self.restore_focus = Some(self.mcp.tools_ui.search.read(cx).focus_handle.clone());
                self.notify_user("Tool deleted from the global registry", cx);
            }
            Err(error) => {
                self.mcp.tools_ui.error = Some(error.clone());
                self.report_failure(error, cx);
            }
        }
        cx.notify();
    }
    pub(super) fn render_tool_confirmation(
        &self,
        theme: &Theme,
        typography: &Typography,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui_kit::AnyElement> {
        let state = Self::confirmation_focus_state("tool-confirmation-focus", window, cx);
        let (panel, _) = Self::confirmation_handles(&state, cx);
        self.step_confirmation_focus(self.mcp.tools_ui.confirmation.is_some(), &state, window, cx);
        let confirmation = self.mcp.tools_ui.confirmation.as_ref()?;
        let unsaved = matches!(confirmation, ToolConfirmation::Unsaved(_));
        let detail = match confirmation {
            ToolConfirmation::Unsaved(_) => self.mcp.tools_ui.error.clone().unwrap_or_else(|| {
                "Save your tool changes before continuing, or discard this draft.".into()
            }),
            ToolConfirmation::Delete(name) => rust_i18n::t!(
                "ui.hint.delete_global_tool",
                name = (name).to_string(),
                p0 = (self
                    .mcp
                    .tools_ui
                    .error
                    .as_ref()
                    .map(|error| format!("\n{error}"))
                    .unwrap_or_default())
                .to_string()
            )
            .to_string(),
        };
        let extra_action = unsaved.then(|| {
            ButtonStyle::Danger
                .button("tool-draft-discard", "Discard", None, true, cx)
                .debug_selector(|| "tool-draft-discard".into())
                .on_click(cx.listener(|this, _, _, cx| this.resolve_tool_changes(false, cx)))
                .into_any_element()
        });
        self.render_confirmation(
            true,
            ConfirmSpec {
                key_context: "ToolConfirmation",
                title: if unsaved {
                    "Save tool changes?"
                } else {
                    "Delete tool globally?"
                }
                .into(),
                detail: detail.into(),
                cancel_id: "tool-confirm-cancel",
                cancel_label: "Cancel".into(),
                confirm_id: "tool-confirm-accept",
                confirm_label: if unsaved { "Save" } else { "Delete" }.into(),
                confirm_icon: None,
                destructive: !unsaved,
                extra_action,
                subject: None,
            },
            theme,
            typography,
            &panel,
            std::rc::Rc::new(|this, _, cx| {
                this.mcp.tools_ui.confirmation = None;
                cx.notify();
            }),
            std::rc::Rc::new(|this, _, cx| {
                if let Some(ToolConfirmation::Delete(name)) = &this.mcp.tools_ui.confirmation {
                    let name = name.clone();
                    this.delete_local_tool(&name, cx);
                } else {
                    this.resolve_tool_changes(true, cx);
                }
            }),
            cx,
        )
        .map(IntoElement::into_any_element)
    }
}
