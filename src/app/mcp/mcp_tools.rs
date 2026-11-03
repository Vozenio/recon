use super::*;
use crate::local_tool::LocalTool;

pub(super) struct ToolTestRun {
    pub(super) name: String,
    pub(super) project: String,
    pub(super) epoch: u64,
    pub(super) started: std::time::Instant,
    pub(super) elapsed: Option<std::time::Duration>,
    pub(super) failed: bool,
    pub(super) stopping: bool,
    pub(super) cancelled: bool,
    pub(super) cancel: Option<tokio::sync::oneshot::Sender<()>>,
}

pub(super) async fn execute_tool_test(
    tool: LocalTool,
    arguments: serde_json::Value,
    directory: Option<std::path::PathBuf>,
    mut stopped: tokio::sync::oneshot::Receiver<()>,
) -> Result<String, String> {
    tokio::select! {
        biased;
        _ = &mut stopped => Err("Cancelled".into()),
        result = crate::local_tool::execute(tool, arguments, directory) => result,
    }
}

pub(super) struct ToolsUi {
    pub(super) selected: Option<String>,
    pub(super) editing: bool,
    pub(super) name: Entity<Editor>,
    pub(super) description: Entity<Editor>,
    pub(super) conditions: Entity<Editor>,
    pub(super) command: Entity<Editor>,
    pub(super) timeout: Entity<Editor>,
    pub(super) parameters: Entity<Editor>,
    pub(super) defaults: Entity<Editor>,
    pub(super) test_arguments: Entity<Editor>,
    pub(super) result: Entity<Editor>,
    pub(super) result_search: Entity<Editor>,
    pub(super) form_scroll: gpui_kit::ScrollHandle,
    pub(super) list_scroll: gpui_kit::ScrollHandle,
    pub(super) error: Option<String>,
    pub(super) draft_error: Option<String>,
    pub(super) draft_task: Option<Task<()>>,
    pub(super) running: bool,
    pub(super) task: Option<Task<()>>,
    pub(super) test_run: Option<ToolTestRun>,
    pub(super) forms: super::tool_parameters::ParameterForms,
    pub(super) baseline: Option<super::tool_draft::ToolDraft>,
    pub(super) confirmation: Option<super::tool_draft::ToolConfirmation>,
    pub(super) detail_open: bool,
    pub(super) schema_open: bool,
    pub(super) split: Entity<gpui_kit::component::ResizableState>,
    pub(super) detail_focus: FocusHandle,
    pub(super) list_focus: FocusHandle,
    pub(super) search: Entity<Editor>,
    pub(super) category: u8,
    pub(super) enabled_only: bool,
    pub(super) watches: Vec<gpui_kit::Subscription>,
}
impl ToolsUi {
    /// This order is the persisted ToolDraft.fields order, including invalid JSON buffers.
    pub(super) fn draft_fields(&self) -> [&Entity<Editor>; 6] {
        [
            &self.name,
            &self.description,
            &self.conditions,
            &self.command,
            &self.parameters,
            &self.defaults,
        ]
    }
    #[cfg(feature = "snapshot")]
    pub(super) fn prepare_test_snapshot(
        &mut self,
        error: Option<&str>,
        cx: &mut Context<Workspace>,
    ) {
        self.editing = false;
        self.error = error.map(str::to_owned);
        self.result.update(cx, |editor, cx| editor.set_text("", cx));
    }
    pub(super) fn reset_project(&mut self, cx: &mut Context<Workspace>) {
        self.draft_task = None;
        self.draft_error = None;
        self.forms = Default::default();
        self.baseline = None;
        self.confirmation = None;
        self.detail_open = false;
        self.schema_open = false;
        self.selected = None;
        self.editing = false;
        self.error = None;
        if self.test_run.is_none() {
            self.result.update(cx, |editor, cx| editor.set_text("", cx));
        }
    }
    pub(super) fn new(cx: &mut Context<Workspace>) -> Self {
        let mut this = Self {
            forms: Default::default(),
            baseline: None,
            confirmation: None,
            detail_open: false,
            schema_open: false,
            split: cx.new(|_| gpui_kit::component::ResizableState::default()),
            detail_focus: cx.focus_handle(),
            list_focus: cx.focus_handle(),
            search: cx.new(|cx| {
                Editor::single_line(cx)
                    .ui_font(true)
                    .placeholder("Search tools")
            }),
            category: 0,
            enabled_only: false,
            watches: Vec::new(),
            selected: None,
            editing: false,
            name: cx.new(Editor::single_line),
            description: cx.new(|cx| Editor::single_line(cx).ui_font(true)),
            conditions: cx.new(|cx| Editor::single_line(cx).ui_font(true)),
            command: cx.new(|cx| Editor::new("", cx)),
            timeout: cx.new(|cx| Editor::single_line(cx).ui_font(true).value("30", cx)),
            parameters: cx.new(|cx| Editor::new("[]", cx)),
            defaults: cx.new(|cx| Editor::new("{}", cx)),
            test_arguments: cx.new(|cx| Editor::new("{}", cx)),
            result: cx.new(|cx| Editor::read_only("", cx).context_menu(false)),
            result_search: cx.new(|cx| {
                Editor::single_line(cx)
                    .ui_font(true)
                    .placeholder("Find in output")
            }),
            form_scroll: gpui_kit::ScrollHandle::new(),
            list_scroll: gpui_kit::ScrollHandle::new(),
            draft_error: None,
            draft_task: None,
            error: None,
            running: false,
            task: None,
            test_run: None,
        };
        this.watches = this
            .draft_fields()
            .into_iter()
            .chain([&this.timeout])
            .map(|editor| {
                cx.observe(editor, |this, _, cx| {
                    this.schedule_tool_draft(cx);
                    cx.notify();
                })
            })
            .collect();
        this.watches.push(cx.observe(&this.search, |this, _, cx| {
            this.close_filtered_tool_detail(cx);
            cx.notify();
        }));
        this.watches
            .push(cx.observe(&this.result_search, |this, _, cx| {
                this.refresh_tool_result_matches(cx)
            }));
        this.watches.push(Workspace::remember_split(
            &this.split,
            0,
            1.0,
            |window| &mut window.tools_list_width,
            cx,
        ));
        this
    }
}
impl Workspace {
    /// A search that hides the inspected tool also closes its detail, so the pane never shows a
    /// tool the list no longer has. An open editor keeps its draft.
    fn close_filtered_tool_detail(&mut self, cx: &mut Context<Self>) {
        let form = &self.mcp.tools_ui;
        if form.editing || !form.detail_open {
            return;
        }
        let Some(name) = form.selected.clone() else {
            return;
        };
        let query = form.search.read(cx).text().to_lowercase();
        let shown = if let Some(tool) = self
            .settings
            .mcp
            .tools
            .iter()
            .find(|tool| tool.name == name)
        {
            format!("{} {} {}", tool.name, tool.description, tool.when_to_use)
                .to_lowercase()
                .contains(&query)
        } else {
            crate::mcp::tools::builtin_tools()
                .iter()
                .find(|tool| tool.name == name.as_str())
                .is_some_and(|tool| {
                    format!(
                        "{} {}",
                        tool.name,
                        tool.description.as_deref().unwrap_or("")
                    )
                    .to_lowercase()
                    .contains(&query)
                })
        };
        if !shown {
            self.mcp.tools_ui.detail_open = false;
        }
    }
}
