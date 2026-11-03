//! Snapshot setup for the mcp steps.
use super::*;

/// Prepares `step` when it belongs here; returns whether it did.
pub(super) fn prepare(this: &mut Workspace, step: &str, cx: &mut Context<Workspace>) -> bool {
    match step {
        "mcp-tools-hover" => super::prepare(this, "mcp-tools-list", cx),
        "mcp-tools-review" | "mcp-tool-sets" => {
            super::prepare(this, "mcp-tools-list", cx);
            let preset = if step == "mcp-tools-review" {
                crate::mcp::tools::BuiltinToolSet::Review
            } else {
                crate::mcp::tools::BuiltinToolSet::All
            };
            preset.apply(&mut this.settings.disabled_tools);
        }
        "mcp-context-undo" => {
            super::prepare(this, "mcp-context", cx);
            if let Some(id) = this.mcp.selected_context {
                this.remove_context_packet(id, cx);
            }
        }
        "mcp-tool-test-running" => {
            super::prepare(this, "mcp-tool-test", cx);
            this.mcp.tools_ui.running = true;
            this.mcp.tools_ui.error = None;
            this.mcp.tools_ui.test_run = Some(super::mcp_tools::ToolTestRun {
                name: "2fa_sandbox".into(),
                project: "Previous project / 上个项目".into(),
                epoch: this.project_epoch.wrapping_add(1),
                started: std::time::Instant::now(),
                elapsed: None,
                failed: false,
                stopping: false,
                cancelled: false,
                cancel: None,
            });
        }
        "mcp-exchange-content" => {
            this.select_tool(MCP, cx);
            this.mcp.page = McpPage::Activity;
            this.mcp.activity_json = false;
            let response = "HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\n\r\n{\"status\":\"pending\",\"message\":\"Waiting for review\"}";
            this.record_mcp_call(crate::mcp::bridge::ActivityRecord {
                id: 502, client: "claude-code".into(), tool: "get_exchange".into(), target: "#81848 · response".into(),
                arguments: serde_json::json!({"id":81848,"part":"response"}).to_string(),
                output: Some(serde_json::json!({"id":81848,"part":"response","content":response,"offset":0,"total_bytes":response.len()+300,"next_offset":response.len()}).to_string()),
                result: "ok".into(), elapsed: Some(2), ..Default::default()
            }, cx);
            this.mcp.selected_call = Some(502);
            this.sync_mcp_detail(cx);
            this.mcp.activity_detail_open = true;
        }
        "mcp-http-detail" => {
            this.select_tool(MCP, cx);
            this.mcp.page = McpPage::Activity;
            this.record_mcp_call(crate::mcp::bridge::ActivityRecord {
                id: 501,
                client: "claude-code".into(),
                tool: "send_request".into(),
                target: "POST /login · sandbox.example.com".into(),
                arguments: serde_json::json!({"request":"POST /login HTTP/1.1\r\nHost: sandbox.example.com\r\nContent-Type: application/json\r\n\r\n{\"account\":\"sandbox\"}"}).to_string(),
                output: Some(serde_json::json!({"response":"HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\n\r\n{\"challenge\":\"2fa\",\"message\":\"Complete the sandbox challenge\"}"}).to_string()),
                result: "401 · 83 ms".into(),
                elapsed: Some(83),
                ..Default::default()
            }, cx);
            this.mcp.selected_call = Some(501);
            this.sync_mcp_detail(cx);
            this.mcp.activity_detail_open = true;
        }
        "mcp-detail" | "mcp-detail-focus" | "mcp-detail-list" => {
            this.select_tool(MCP, cx);
            this.mcp.page = McpPage::Activity;
            this.record_mcp_call(crate::mcp::bridge::ActivityRecord { id: 500, client: "claude-code".into(), tool: "get_history".into(), arguments: r#"{"filter":"resp.code gte 400","count":50}"#.into(), output: Some(r#"{"exchanges":[{"id":12,"method":"POST","host":"sandbox.example.com","target":"/login","status":401,"millis":83}],"next_offset":null}"#.into()), result: "1 item".into(), target: "resp.code gte 400".into(), elapsed: Some(7), ..Default::default() }, cx);
            this.mcp.selected_call = Some(500);
            this.sync_mcp_detail(cx);
            this.mcp.activity_detail_open = step == "mcp-detail";
        }
        "mcp-tool-approval" => {
            this.select_tool(MCP, cx);
            this.mcp.page = McpPage::Activity;
            this.settings.mcp.guardrails.manage_tools = crate::guard::Stance::Ask;
            let _ = this.agent_gate(
                crate::guard::Capability::ManageTools,
                "manage_tool Add · sandbox_2fa\nShell definition applies globally; enabled/defaults apply only to this project\nProposed changes: {\n  \"action\": \"add\",\n  \"name\": \"sandbox_2fa\",\n  \"command\": \"python3 /path/to/sandbox_2fa.py\",\n  \"when_to_use\": \"When sandbox login asks for 2FA\"\n}",
                "claude-code",
                Vec::new(),
                0,
                cx,
            );
            let request = serde_json::from_value(serde_json::json!({"action":"add","name":"sandbox_2fa","description":"Sandbox login","when_to_use":"When sandbox login asks for 2FA","command":"python3 /path/to/sandbox_2fa.py","enabled":true})).unwrap();
            this.summarize_tool_management(&request, cx);
        }
        "mcp-controls" => {
            this.select_tool(MCP, cx);
            this.choose_mcp_page(McpPage::Settings, cx);
            this.mcp.setup_page = McpSetupPage::Permissions;
        }
        "mcp-builtin-tool" => {
            this.select_tool(MCP, cx);
            this.mcp.page = McpPage::Tools;
            this.mcp
                .tools_ui
                .search
                .update(cx, |editor, cx| editor.set_text("get_exchange", cx));
            this.open_local_tool("get_exchange".into(), cx);
        }
        "mcp-tools"
        | "mcp-tool-inspect"
        | "mcp-tool-new"
        | "mcp-tools-list"
        | "mcp-tool-parameters"
        | "mcp-tool-unsaved"
        | "mcp-tool-delete"
        | "mcp-tool-test"
        | "mcp-tool-disabled" => {
            this.select_tool(MCP, cx);
            this.mcp.page = McpPage::Tools;
            this.settings
                .mcp
                .tools
                .retain(|tool| tool.name != "2fa_sandbox");
            this.settings.mcp.tools.push(crate::local_tool::LocalTool { name: "2fa_sandbox".into(), description: "Complete sandbox two-factor login".into(), when_to_use: "When sandbox login returns a second-factor challenge".into(), command: "python3 /path/to/sandbox_login.py".into(), timeout_secs: 30, parameters: serde_json::from_str(r#"[{"name":"account","type":"string","description":"Sandbox account","required":true}]"#).unwrap() });
            this.edit_local_tool(Some("2fa_sandbox".into()), cx);
            if step == "mcp-tool-inspect" {
                this.open_local_tool("2fa_sandbox".into(), cx);
            } else if step == "mcp-tool-new" {
                this.edit_local_tool(None, cx);
            } else if step == "mcp-tools-list" {
                this.mcp
                    .tools_ui
                    .search
                    .update(cx, |editor, cx| editor.set_text("", cx));
                this.mcp.tools_ui.editing = false;
                this.mcp.tools_ui.detail_open = false;
            } else if step == "mcp-tool-parameters" {
                this.mcp.tools_ui.form_scroll.scroll_to_bottom();
            } else if step == "mcp-tool-unsaved" {
                this.mcp.tools_ui.description.update(cx, |editor, cx| {
                    editor.set_text("Edited sandbox login description", cx)
                });
                this.choose_mcp_page(McpPage::Activity, cx);
            } else if step == "mcp-tool-delete" {
                this.mcp.tools_ui.editing = false;
                this.mcp.tools_ui.confirmation = Some(super::tool_draft::ToolConfirmation::Delete(
                    "2fa_sandbox".into(),
                ));
            } else if step != "mcp-tools" {
                this.settings
                    .project_tools
                    .retain(|tool| tool.name != "2fa_sandbox");
                this.settings
                    .project_tools
                    .push(crate::local_tool::ProjectTool {
                        name: "2fa_sandbox".into(),
                        enabled: step == "mcp-tool-test",
                        ..Default::default()
                    });
                this.mcp.tools_ui.prepare_test_snapshot(
                    (step == "mcp-tool-test").then_some("Missing required parameter: account"),
                    cx,
                );
            }
        }
        "mcp-context" | "mcp-context-focus" | "mcp-context-list" => {
            this.mcp.context_note_id = None;
            this.mcp.context.clear();
            this.new_tab_with("POST /login HTTP/1.1\nHost: sandbox.example.com\nContent-Type: application/json\n\n{\"account\":\"tester\"}", cx);
            this.active_tab_mut().raw_response = "HTTP/1.1 401 Unauthorized\nContent-Type: application/json\n\n{\"challenge\":\"2fa\"}".into();
            this.select_tool(MCP, cx);
            this.mcp.page = McpPage::Context;
            this.request_agent_context(cx);
            this.open_context_page(cx);
            this.mcp.context_detail_open = step == "mcp-context";
        }
        "mcp-send-approval" => {
            this.select_tool(Tool::Mcp, cx);
            this.settings.mcp.guardrails.send = crate::guard::Stance::Ask;
            let _gate = this.gate_agent_send(
                &["GET /check HTTP/1.1\r\nHost: api.example.com\r\n\r\n".into()],
                &crate::net::Target::default(),
                "Local QA",
                cx,
            );
        }
        "mcp" | "mcp-client" => {
            this.settings.mcp.token = "mcp-demo-token-8f3a".into();
            this.set_mcp_enabled(true, cx);
            for record in [
                ("claude-code", "get_exchange", "#8877", "ok", None),
                ("claude-code", "to_curl", "from tab 4", "ok", None),
                (
                    "codex",
                    "send_requests",
                    "3 requests → collect.example.com",
                    "3 sent",
                    None,
                ),
                (
                    "claude-code",
                    "new_repeater_tab",
                    "GET api.custody.example.com/web/v2/account",
                    "tab 6",
                    None,
                ),
                ("codex", "compare", "#8885 ↔ #8887", "diff", None),
                (
                    "claude-code",
                    "get_history",
                    "source.tool eq proxy AND resp.code gte 400",
                    "18 rows",
                    None,
                ),
                (
                    "claude-code",
                    "send_request",
                    "POST api.custody.example.com/web/v2/developers/callbacks/test_connection",
                    "201",
                    Some(8231u64),
                ),
            ] {
                let (client, tool, target, result, exchange_id) = record;
                this.record_mcp_call(
                    crate::mcp::bridge::ActivityRecord {
                        client: client.to_string(),
                        tool: tool.to_string(),
                        target: target.to_string(),
                        result: result.to_string(),
                        exchange_id,
                        ..Default::default()
                    },
                    cx,
                );
            }
            this.select_tool(MCP, cx);
            this.choose_mcp_page(McpPage::Activity, cx);
            this.mcp.activity_detail_open = false;
            if step == "mcp-client" {
                // Open the connection setup page after preparing the activity view.
                cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    this.update(cx, |this, cx| {
                        this.open_mcp_connection(cx);
                        cx.notify();
                    })
                    .ok();
                })
                .detach();
            }
        }
        _ => return false,
    }
    true
}
