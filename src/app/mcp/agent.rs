use super::Workspace;
use crate::guard::{
    self, Capability, Context as GuardContext, Rate, Request as GuardRequest, Ruling,
};
use gpui_kit::{AppContext, Context, Entity};
use tokio::sync::oneshot;

pub(super) struct Approval {
    pub(super) id: u64,
    pub(super) client: String,
    pub(super) capability: Capability,
    pub(super) detail: String,
    pub(super) preview: Option<Entity<crate::editor::Editor>>,
    pub(super) summary: Vec<String>,
    pub(super) command_preview: Option<Entity<crate::editor::Editor>>,
    pub(super) details_open: bool,
    pub(super) count: usize,
    pub(super) reply: Option<oneshot::Sender<bool>>,
}

#[derive(Default)]
pub(crate) struct AgentGuard {
    pub(super) rate: Rate,
    pub(super) pending: Vec<Approval>,
    pub(super) next_id: u64,
}

pub(super) enum Gate {
    Allow,
    Deny(String),
    Ask(oneshot::Receiver<bool>),
}

impl Workspace {
    pub(super) fn agent_gate(
        &mut self,
        capability: Capability,
        tool: &str,
        client: &str,
        hosts: Vec<String>,
        count: usize,
        cx: &mut Context<Self>,
    ) -> Gate {
        let now = crate::logger::now_ms();
        let rails = &self.settings.mcp.guardrails;
        let request = GuardRequest {
            capability,
            tool,
            hosts,
            count,
        };
        let context = GuardContext {
            scope: &self.settings.scope.hosts,
            now,
        };
        match guard::rule(rails, &request, &context, &self.agent.rate) {
            Ruling::Allow => {
                if capability == Capability::SendRequest {
                    self.agent.rate.record(count, now);
                }
                Gate::Allow
            }
            // A denial can quote a host taken from a substituted request.
            Ruling::Deny(reason) => Gate::Deny(self.hide_credentials(&reason)),
            Ruling::Ask(detail) => {
                let (reply, answer) = oneshot::channel();
                let preview = detail.contains('\n').then(|| {
                    cx.new(|cx| {
                        let mut editor = crate::editor::Editor::read_only(detail.clone(), cx);
                        editor.wrap = true;
                        editor
                    })
                });
                let id = self.agent.next_id;
                self.agent.next_id += 1;
                self.agent.pending.push(Approval {
                    id,
                    client: client.to_string(),
                    capability,
                    detail,
                    preview,
                    summary: Vec::new(),
                    command_preview: None,
                    details_open: true,
                    count,
                    reply: Some(reply),
                });
                self.pulse_tool(super::MCP, cx);
                cx.notify();
                Gate::Ask(answer)
            }
        }
    }
    /// Adds what the agent asked for to the approval it just raised, so the person sees what they
    /// are approving and not only the tool's name.
    pub(super) fn describe_last_approval(&mut self, note: &str, cx: &mut Context<Self>) {
        if note.is_empty() {
            return;
        }
        let Some(approval) = self.agent.pending.last_mut() else {
            return;
        };
        approval.detail.push('\n');
        approval.detail.push_str(note);
        let text = approval.detail.clone();
        approval.preview = Some(cx.new(|cx| {
            let mut editor = crate::editor::Editor::read_only(text, cx);
            editor.wrap = true;
            editor
        }));
    }
    pub(super) fn resolve_approval(&mut self, id: u64, allow: bool, cx: &mut Context<Self>) {
        if let Some(index) = self.agent.pending.iter().position(|a| a.id == id) {
            let mut approval = self.agent.pending.remove(index);
            let capability = approval.capability.label();
            if allow && approval.capability == Capability::SendRequest {
                self.agent
                    .rate
                    .record(approval.count, crate::logger::now_ms());
            }
            if let Some(reply) = approval.reply.take() {
                let _ = reply.send(allow);
            }
            self.log_event(
                crate::events::Level::Info,
                rust_i18n::t!(
                    "ui.label.approval_source",
                    p0 = (if allow { "granted" } else { "denied" }).to_string(),
                    capability = (capability).to_string()
                )
                .to_string(),
                cx,
            );
            cx.notify();
        }
    }
    pub(super) fn clear_approvals(&mut self, cx: &mut Context<Self>) {
        for mut approval in std::mem::take(&mut self.agent.pending) {
            if let Some(reply) = approval.reply.take() {
                let _ = reply.send(false);
            }
        }
        cx.notify();
    }
    pub(super) fn pending_approvals(&self) -> usize {
        self.agent.pending.len()
    }
    pub(super) fn agent_rate_last_minute(&self) -> usize {
        self.agent.rate.in_last_minute(crate::logger::now_ms())
    }
    pub fn set_guardrail_stance(
        &mut self,
        capability: Capability,
        stance: guard::Stance,
        cx: &mut Context<Self>,
    ) {
        let rails = &mut self.settings.mcp.guardrails;
        let slot = match capability {
            Capability::SendRequest => &mut rails.send,
            Capability::Modify => &mut rails.modify,
            Capability::Control => &mut rails.control,
            Capability::LocalTool => &mut rails.local_tools,
            Capability::ManageTools => &mut rails.manage_tools,
        };
        if *slot != stance {
            *slot = stance;
            if stance != guard::Stance::Ask {
                let released: Vec<u64> = self
                    .agent
                    .pending
                    .iter()
                    .filter(|a| a.capability == capability)
                    .map(|a| a.id)
                    .collect();
                for id in released {
                    self.resolve_approval(id, stance == guard::Stance::Allow, cx);
                }
            }
            self.schedule_save(cx);
            cx.notify();
        }
    }
    pub(super) fn sync_agent_limits(&mut self, cx: &mut Context<Self>) {
        let rails = &self.settings.mcp.guardrails;
        self.mcp.batch_limit.update(cx, |editor, cx| {
            editor.set_text(rails.max_batch.to_string(), cx)
        });
        self.mcp.rate_limit.update(cx, |editor, cx| {
            editor.set_text(rails.rate_per_minute.to_string(), cx)
        });
        self.mcp.limits_error = None;
    }
    pub(super) fn apply_agent_limits(&mut self, cx: &mut Context<Self>) {
        let batch = self.mcp.batch_limit.read(cx).text().trim().parse::<usize>();
        let rate = self.mcp.rate_limit.read(cx).text().trim().parse::<usize>();
        if let (Ok(batch), Ok(rate)) = (batch, rate) {
            self.settings.mcp.guardrails.max_batch = batch;
            self.settings.mcp.guardrails.rate_per_minute = rate;
            self.mcp.limits_error = None;
            self.schedule_save(cx);
            self.notify_user("Agent limits saved", cx);
        } else {
            self.mcp.limits_error = Some("Enter whole numbers; 0 turns the limit off".into());
        }
        cx.notify();
    }
    pub fn set_enforce_scope(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.settings.mcp.guardrails.enforce_scope != on {
            self.settings.mcp.guardrails.enforce_scope = on;
            self.schedule_save(cx);
            cx.notify();
        }
    }
    pub(super) fn guardrails(&self) -> &guard::Guardrails {
        &self.settings.mcp.guardrails
    }
}
