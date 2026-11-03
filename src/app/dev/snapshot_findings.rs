//! Snapshot setup for the findings steps.
use super::*;

/// Prepares `step` when it belongs here; returns whether it did.
pub(super) fn prepare(this: &mut Workspace, step: &str, cx: &mut Context<Workspace>) -> bool {
    match step {
        "findings-undo" => {
            super::prepare(this, "findings-evidence", cx);
            if let Some(id) = this.findings.selected {
                this.remove_finding_evidence(id, this.findings.ui.index, cx);
            }
        }
        "findings-compact" | "findings-compact-open" => {
            use crate::finding::{Finding, Severity, Status};
            this.findings.store = crate::finding::Findings::default();
            for (n, severity) in [
                Severity::Critical,
                Severity::High,
                Severity::Medium,
                Severity::Low,
                Severity::Info,
            ]
            .into_iter()
            .enumerate()
            {
                this.findings.store.add(Finding { title: ["跨组织权限校验缺失，管理员接口可访问其他组织数据", "请求签名未绑定目标组织，需进一步验证访问范围", "并发操作缺少事务隔离与额度校验", "响应暴露内部路径及服务版本信息", "边界检查已完成，保留审计与复测记录"][n].into(),
                    severity, status: if n % 2 == 0 { Status::Open } else { Status::Confirmed },
                    description: "## 结论\n\n这是用于检查列表排版的示例记录。\n\n## 复核建议\n\n- 对比不同身份的响应\n- 保留请求和响应作为证据".into(), ..Default::default() }, crate::logger::now_ms());
                this.findings.store.findings.last_mut().unwrap().id = [4, 42, 128, 1024, 123456][n];
            }
            this.findings.selected = Some(if step == "findings-compact-open" {
                4
            } else {
                42
            });
            this.findings.editor = None;
            this.findings.ui.detail_open = true;
            this.findings.ui.filter = if step == "findings-compact-open" {
                super::findings_view::Filter::Open
            } else {
                super::findings_view::Filter::All
            };
            this.findings
                .ui
                .search
                .update(cx, |editor, cx| editor.set_text("", cx));
            this.select_tool(FINDINGS, cx);
        }
        "findings-empty" => {
            this.findings.store = crate::finding::Findings::default();
            this.select_tool(Tool::Findings, cx);
        }
        "findings" => this.select_tool(FINDINGS, cx),
        "findings-caret-title" | "findings-caret-description" | "findings-description-menu" => {
            let id = this.findings.store.add(crate::finding::Finding {
                title: "中文混排 Recon 名称：光标定位".into(),
                description: "中文说明：在这里输入，检查光标是否紧贴文字。中英文混排 Recon、标点和换行都应保持一致。".repeat(5),
                ..Default::default()
            }, crate::logger::now_ms());
            this.findings.selected = Some(id);
            this.findings.editor = None;
            this.findings.ui.detail_open = true;
            this.findings.tab = FindingsTab::Details;
            this.select_tool(FINDINGS, cx);
            this.ensure_editors(cx);
            let editors = this.findings.editor.as_ref().unwrap();
            editors
                .title
                .update(cx, |editor, cx| editor.move_to("中文混排 Recon ".len(), cx));
            editors.description.update(cx, |editor, cx| editor.move_to("中文说明：在这里输入，检查光标是否紧贴文字。中英文混排 Recon、标点和换行都应保持一致。中文说明：在这里输入，检查光标".len(), cx));
            if step == "findings-description-menu" {
                editors.description.update(cx, |editor, cx| {
                    editor.select_range(0.."中文说明：在这里输入".len(), cx);
                });
                this.open_context_menu(
                    gpui_kit::point(gpui_kit::px(780.0), gpui_kit::px(300.0)),
                    MenuTarget::Text(TextField::Description),
                    cx,
                );
            }
        }
        "findings-markdown-rich" | "findings-markdown-dense" | "findings-markdown-dense-edit" => {
            let dense = step != "findings-markdown-rich";
            let description = if dense {
                "**根因：** `ProjectReviewService.update`（`workspace/projects/reviews/views/project_review.py:22–44`）与 `check_project_state` 的调用顺序需要统一，检查结果应与界面中显示的项目状态一致。\n\n**独立复核记录（2026-10-09）：** 全仓检查 `check_project_state` 的使用位置，覆盖 `workspace/projects/views/{create,update,archive,restore}.py`、`workspace/reviews/views/{submit,approve,close}.py` 和 `workspace/history/views/project_history.py`。长路径、中英文混排与行内代码应保持清晰，完整内容可以选择并复制。\n\n**执行记录：** 项目处于 `STATE_REVIEWING` 时，操作记录通过 `save_project_history` 写入，再由 `project_history_worker` 更新摘要。代码名称是上下文的一部分，不应因排版被删改。\n\n**来源：** 本条记录来自独立代码复核，与项目中的其他记录分别展示。详细说明包含实现位置、复核范围和后续检查事项。\n\n**与项目基线的关系：** `project-guidelines.md` 中的说明与当前实现保持对应，长段落采用适合阅读的行宽。\n\n**修复建议：** 统一状态检查入口，并保留每次变更的执行记录。\n\n**状态：** 待复核。详情：[查看记录](https://example.invalid/reviews/42)。\n\n### 技术分析\n\nThe shared authentication flow identifies the caller and limits requests to the current organization. Review each management handler for an explicit role check before it calls the project manager. Organization scoping and operation permissions have separate responsibilities; both checks must remain visible in the implementation and its audit trail.\n\n### Evidence\n\n- `workspace/projects/reviews/views/project_review.py:22–44` reads `request.user.org_id` before calling `ProjectReviewService.update`.\n- `workspace/projects/reviews/authorization/project_permissions.py:18–39` defines the role checks used by management operations.\n- `workspace/organization/repositories/project-screening/applications/reviews/views/authorization/project_management_activity_handler.py:106–142` records each update.\n\n### 检查清单\n\n- 项目名称和状态使用同一份数据\n- 更新与归档记录可以完整追溯\n  - 中英文说明均可阅读\n  - 长路径和代码名称不会遮挡正文\n\n> 这是一段引用说明，用于区分补充信息与主要结论。\n\n```http\nGET /api/project/reviews HTTP/1.1\nHost: api.example.invalid\nAccept: application/json\n```\n\n| 检查项 | 结果 | 说明 |\n| --- | --- | --- |\n| 项目状态 | 待复核 | 等待人工检查 |\n| 修改记录 | 完整 | 保留原始内容 |"
            } else {
                "## Summary\n\nThe list endpoint returns **every user** in the workspace without an `Authorization` header, so an unauthenticated caller can enumerate accounts. See [the advisory](https://example.invalid/advisory).\n\n> Reported by claude-code on a staging build. Not yet confirmed in production.\n\n### Impact\n\n- Email addresses and roles of all users are exposed\n- No rate limit was observed on the endpoint\n  - 30 requests in 2 seconds all returned `200`\n\n### Steps\n\n1. Send the request below with no token\n2. Observe a JSON array of 30 rows\n\n```http\nGET /api/project/reports HTTP/1.1\nHost: api.example.com\nAccept: application/json\n```\n\n| Field | Exposed | Notes |\n| --- | --- | --- |\n| email | yes | plain text |\n| role | yes | admin, member |\n\n---\n\nFixed in `v1.4.2`. 修复后需要重新验证。"
            };
            let id = this.findings.store.add(
                crate::finding::Finding {
                    title: if dense {
                        "项目状态与修改记录的复核说明"
                    } else {
                        "Users endpoint exposes the full list"
                    }
                    .into(),
                    severity: crate::finding::Severity::High,
                    description: description.into(),
                    ..Default::default()
                },
                crate::logger::now_ms(),
            );
            this.findings.selected = Some(id);
            this.findings.ui.detail_open = true;
            this.findings.tab = FindingsTab::Details;
            this.select_tool(FINDINGS, cx);
        }
        "findings-identical-code" => {
            let code = (1..=25)
                .map(|line| format!("record_{line} = checked_value({line})"))
                .collect::<Vec<_>>()
                .join("\n");
            let id = this.findings.store.add(
                crate::finding::Finding {
                    title: "Independent code disclosures".into(),
                    description: format!(
                        "### First evidence excerpt\n\n```python\n{code}\n```\n\n### Identical excerpt from another location\n\n```python\n{code}\n```"
                    ),
                    ..Default::default()
                },
                crate::logger::now_ms(),
            );
            this.findings.selected = Some(id);
            this.findings.ui.detail_open = true;
            this.findings.tab = FindingsTab::Details;
            this.select_tool(FINDINGS, cx);
        }
        "findings-markdown-code"
        | "findings-markdown-code-expanded"
        | "findings-report-template" => {
            let template = step == "findings-report-template";
            let description = if template {
                include_str!("../../mcp/tools/finding-template.md")
                    .replace("[漏洞标题]", "组织管理接口缺少角色授权")
                    .replace("Critical / High / Medium / Low", "High")
                    .replace("[接口 / 函数 / 文件路径]", "`/api/v1/policies/`")
                    .replace("CWE-XXX", "CWE-862")
                    .replace("[简述漏洞是什么、触发条件及可能造成的安全影响。]", "普通成员通过会话认证后，可以调用组织策略管理接口。测试环境已复现；生产环境尚未验证。")
                    .replace("[说明漏洞产生的原因，指出缺失或错误的安全控制。]", "处理器校验了组织归属，但在修改策略前没有校验管理员角色。")
                    .replace("path/to/file.go:100", "apps/policies/views.py:28")
                    .replace("[前置条件]", "使用测试组织的普通成员账号登录。")
                    .replace("[触发步骤]", "提交仅修改测试策略名称的请求。")
                    .replace("[实际结果]", "观察到返回成功，且策略名称已更新。")
                    .replace("[关键请求或输入]", "普通成员会话；完整请求见已保存证据。")
                    .replace("[实际响应或执行结果]", "测试策略更新成功。")
                    .replace("[代码位置、日志或截图]", "`apps/policies/views.py:28–44`，未找到角色校验。")
                    .replace("[描述已验证的影响，以及可能产生的进一步风险。]", "已验证同组织内的普通成员可以修改测试策略。其他策略操作及跨组织影响尚未验证。")
                    .replace("[针对根因给出具体修复方案及验证要求。]", "在策略管理入口统一校验角色。增加普通成员拒绝、管理员允许和跨组织拒绝的回归用例，并重新执行上述复现步骤。")
            } else {
                let long = (1..=32)
                    .map(|n| format!("record_{n} = policy_manager.checked_value({n})"))
                    .collect::<Vec<_>>()
                    .join("\n");
                format!(
                    "### 代码位置\n\n**路由声明** · `apps/auth/urls.py:10`\n\n```python\npath(\"webhooks/organization/authorization\", OrgTokenApprovalApi.as_view()),\n```\n\n**未认证的处理器** · `app_libs/auth/views/callback.py:12–22`\n\n```python\nauthentication_classes: List = []\n\n@params_check([\"org_id\", \"approval_result\"])\n@extend_schema(exclude=True)\ndef post(self, request, *args, **kwargs):\n    data = request.query_data\n    org_id = check_param(\"org_id\", data, None, str)\n    approval_result = check_param(\"approval_result\", data, None, int)\n    manager = OrgTokenManager()\n    manager.on_org_token_approval(org_id, approval_result)\n    return response.ok()\n```\n\n**补充记录** · `apps/policies/manager.py:44–75`\n\n```python\n{long}\n```\n\n**影响：** 测试环境已复现。生产环境尚未验证。"
                )
            };
            let id = this.findings.store.add(
                crate::finding::Finding {
                    title: if template {
                        "组织管理接口缺少角色授权"
                    } else {
                        "组织授权回调缺少认证"
                    }
                    .into(),
                    severity: crate::finding::Severity::High,
                    description,
                    ..Default::default()
                },
                crate::logger::now_ms(),
            );
            this.findings.selected = Some(id);
            this.findings.ui.detail_open = true;
            this.findings.tab = FindingsTab::Details;
            this.select_tool(FINDINGS, cx);
        }
        "findings-markdown" => {
            let id = this.findings.store.add(
                crate::finding::Finding {
                    title: "Users endpoint exposes the full list".into(),
                    severity: crate::finding::Severity::High,
                    status: crate::finding::Status::Open,
                    description: {
                        let long: String = (1..=40)
                            .map(|n| format!("{{\"id\": {n}, \"email\": \"user{n}@example.com\"}}"))
                            .collect::<Vec<_>>()
                            .join("\n");
                        format!("{}\n\nA long response body:\n\n```json\n{long}\n```", "The list endpoint returns **every user** without an `Authorization` header.\n\n- the response includes `email` and `role`\n- no rate limit was observed\n\n```\nGET /api/project/reports HTTP/1.1\nHost: api.demo.example.com\n```\n\n![tracking](https://example.invalid/pixel.png) [docs](https://example.invalid)")
                    },
                    ..Default::default()
                },
                crate::logger::now_ms(),
            );
            this.findings.selected = Some(id);
            this.findings.ui.detail_open = true;
            this.findings.tab = FindingsTab::Details;
            this.select_tool(FINDINGS, cx);
        }
        "findings-list"
        | "findings-status-menu"
        | "findings-actions"
        | "findings-severity-filter"
        | "findings-unsaved"
        | "findings-review"
        | "findings-menu"
        | "findings-dropdown"
        | "findings-evidence"
        | "findings-submitted-evidence"
        | "findings-evidence-info"
        | "findings-evidence-code"
        | "findings-evidence-text"
        | "findings-evidence-form"
        | "findings-evidence-form-text"
        | "findings-history"
        | "findings-delete" => {
            // The status menu only exists once the status chips no longer fit: narrow the list
            // for that step so it has a menu to open.
            this.settings.window.findings_list_width =
                (step == "findings-status-menu").then_some(240.0);
            use crate::finding::{Evidence, Finding, PASSIVE_SCAN, Severity, Status};
            this.findings.store = crate::finding::Findings::default();
            let now = crate::logger::now_ms();
            let minute = 60_000;
            let request = "GET /api/project/reports HTTP/1.1\nHost: api.demo.example.com\nAccept: application/json";
            let response = "HTTP/1.1 200 OK\nContent-Type: application/json\nContent-Length: 4182\n\n[{\"id\": 1}]";
            let evidence = |label: &str, host: &str, at: u64| {
                Evidence::capture(
                    label.into(),
                    host.into(),
                    request.into(),
                    response.into(),
                    at,
                )
            };
            let seeds = [
                (
                    "Users endpoint exposes the full list",
                    Severity::High,
                    Status::Open,
                    "claude-code",
                    vec![evidence(
                        "GET api.demo.example.com/api/project/reports",
                        "api.demo.example.com",
                        now - 40 * minute,
                    )],
                ),
                (
                    "Report id is enumerable",
                    Severity::Medium,
                    Status::Open,
                    "claude-code",
                    vec![evidence(
                        "GET api.demo.example.com/api/v1/reports/{id}",
                        "api.demo.example.com",
                        now - 38 * minute,
                    )],
                ),
                (
                    "Missing Content-Security-Policy",
                    Severity::Info,
                    Status::Open,
                    PASSIVE_SCAN,
                    Vec::new(),
                ),
                (
                    "SSRF through the webhook test endpoint",
                    Severity::Critical,
                    Status::Confirmed,
                    "You",
                    {
                        let mut changed = evidence(
                            "POST … test_connection (loopback)",
                            "api.custody.example.com",
                            now - 50 * minute,
                        );
                        changed.response.push_str(" tampered");
                        vec![
                            evidence(
                                "POST api.custody.example.com/web/v2/developers/callbacks/test_connection",
                                "api.custody.example.com",
                                now - 52 * minute,
                            ),
                            changed,
                        ]
                    },
                ),
                (
                    "Open redirect on /login?next",
                    Severity::Medium,
                    Status::Open,
                    "claude-code",
                    Vec::new(),
                ),
                (
                    "登录接口在密码错误次数超过阈值之后仍然继续返回详细的错误信息并且泄露了内部服务的名称和版本号以及部署环境",
                    Severity::Low,
                    Status::Open,
                    "You",
                    vec![evidence(
                        "POST api.demo.example.com/v1/login",
                        "api.demo.example.com",
                        now - 20 * minute,
                    )],
                ),
                (
                    "Server version disclosed",
                    Severity::Low,
                    Status::Remediated,
                    PASSIVE_SCAN,
                    Vec::new(),
                ),
                (
                    "Verbose error on /debug",
                    Severity::Low,
                    Status::FalsePositive,
                    "You",
                    Vec::new(),
                ),
            ];
            let mut selected = None;
            let mut tampered = None;
            for (ordinal, (title, severity, status, author, evidence)) in
                seeds.into_iter().enumerate()
            {
                let by_agent = author == "claude-code";
                let id = this.findings.store.add(
                    Finding {
                        project: Some(crate::finding::FindingProject { id: if ordinal % 2 == 0 { "sandbox-audit" } else { "api-staging" }.into(), name: if ordinal % 2 == 0 { "Sandbox audit" } else { "API staging" }.into(), local_id: None }),
                        title: title.into(),
                        severity,
                        status,
                        author: author.into(),
                        description: "The list endpoint returns every user in the workspace without an Authorization header. The response includes email and role.\n\n## Reproduction\n\n1. GET /api/project/reports with no token\n2. Observe 200 and a JSON array of 30 rows".into(),
                        evidence,
                        ..Default::default()
                    },
                    now - 45 * minute,
                );
                if let Some(finding) = this.findings.store.get_mut(id) {
                    if title.starts_with("Open redirect") {
                        let yesterday = now - 26 * 60 * minute;
                        finding.created = yesterday;
                        finding.updated = yesterday;
                        for change in &mut finding.history {
                            change.at = yesterday;
                        }
                    }
                    if status == Status::Confirmed {
                        finding.record("You", "Confirmed", now - 30 * minute);
                        finding.record("codex", "Description edited", now - 5 * minute);
                    }
                    if by_agent && selected.is_none() {
                        finding.record("claude-code", "Severity Medium → High", now - 20 * minute);
                        finding.record("claude-code", "Description edited", now - 8 * minute);
                    }
                }
                if by_agent && selected.is_none() {
                    selected = Some(id);
                }
                if title.starts_with("SSRF") {
                    tampered = Some(id);
                }
            }
            this.findings.ui.index = usize::from(step == "findings-evidence");
            this.findings.ui.evidence_draft = None;
            (this.findings.selected, this.findings.tab) = match step {
                "findings-evidence" => (tampered, FindingsTab::Evidence),
                "findings-submitted-evidence"
                | "findings-evidence-info"
                | "findings-evidence-code"
                | "findings-evidence-text"
                | "findings-evidence-form"
                | "findings-evidence-form-text" => (selected, FindingsTab::Evidence),
                "findings-history" => (selected, FindingsTab::History),
                _ => (selected, FindingsTab::Details),
            };
            this.findings.editor = None;
            this.select_tool(FINDINGS, cx);
            if matches!(
                step,
                "findings-submitted-evidence"
                    | "findings-evidence-info"
                    | "findings-evidence-code"
                    | "findings-evidence-text"
            ) {
                let mut item = Evidence::capture("External reproduction log".into(), "api.demo.example.com".into(), String::new(),
                    "2026-10-13 10:32:14  start reproduction\n2026-10-13 10:32:14  user A: access allowed\n2026-10-13 10:32:15  user B: access denied\n\nResult: access is scoped to the current user.".into(), now);
                item.source = Some("MCP · claude-code".into());
                if step == "findings-evidence-code" {
                    item.kind = crate::finding::EvidenceKind::Text;
                    item.response = "@params_check([\"org_id\", \"approval_result\"])\ndef post(self, request, *args, **kwargs):\n    org_id = check_param(\"org_id\", data, None, str)\n    manager.on_org_token_approval(org_id, approval_result)\n    return response.ok()".into();
                    item.path = Some("apps/auth/views/callback.py".into());
                    item.lines = Some("12-22".into());
                    item.language = Some("python".into());
                } else if step == "findings-evidence-text" {
                    item.kind = crate::finding::EvidenceKind::Text;
                    item.response = "频道「异常邮件调用跟进处理」：用户提币需要 guard 审核，已确认可以用 2FA 代替。\nhttps://example.slack.com/archives/C0000000000/p1793630400".into();
                }
                if let Some(id) = selected {
                    this.findings.store.get_mut(id).unwrap().evidence = vec![item];
                    this.findings.ui.index = 0;
                    this.ensure_evidence_pane(cx);
                }
                this.findings.ui.pane.info_open = step == "findings-evidence-info";
            }
            if let Some(kind) = match step {
                "findings-evidence-form" => Some(crate::finding::EvidenceKind::Http),
                "findings-evidence-form-text" => Some(crate::finding::EvidenceKind::Text),
                _ => None,
            } {
                this.begin_evidence_draft(kind, cx);
            }
            if step == "findings-menu"
                && let Some(id) = this.findings.selected
            {
                this.open_context_menu(
                    gpui_kit::point(gpui_kit::px(330.0), gpui_kit::px(210.0)),
                    MenuTarget::Finding(id),
                    cx,
                );
            }
            this.findings.ui.detail_open = !matches!(
                step,
                "findings-list" | "findings-severity-filter" | "findings-menu"
            );
            this.findings.ui.severity_filter_open = step == "findings-severity-filter";
            this.findings.ui.severities = if step == "findings-severity-filter" {
                vec![Severity::High, Severity::Critical]
            } else {
                vec![]
            };
            if step == "findings-unsaved" {
                this.ensure_editors(cx);
                this.findings
                    .editor
                    .as_ref()
                    .unwrap()
                    .description
                    .update(cx, |editor, cx| {
                        editor.set_text("## Reproduction\n\nUnsaved investigation notes.", cx)
                    });
            }
            if step == "findings-delete"
                && let Some(id) = this.findings.selected
            {
                this.ask_delete_finding(id, cx);
            }
        }
        "comparer-single" | "evidence-preview" | "findings-response-only" => {
            this.forget_comparer_items(cx);
            this.load_into_comparer(
                "HTTP/1.1 204 No Content\r\nX-Trace: first\r\nX-Trace: second\r\n\r\n".into(),
                "Proxy · #2204",
                cx,
            );
            this.select_tool(COMPARER, cx);
            if step != "comparer-single" {
                this.run_row_action(RowRef::Comparer(0), RowAction::Finding, cx);
                if step == "findings-response-only" {
                    this.take_context_menu(cx);
                    this.attach_pending_evidence(None, cx);
                    if let Some(DeliveryTarget::Finding(id, hash)) = this
                        .visible_notice()
                        .and_then(|notice| notice.destination.clone())
                    {
                        this.select_tool(FINDINGS, cx);
                        this.open_delivered_evidence(id, &hash, cx);
                    }
                }
            }
        }
        _ => return false,
    }
    true
}
