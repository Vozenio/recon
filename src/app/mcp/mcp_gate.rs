//! Approval gating for agent actions: the guardrail ruling, the pending approval card and the
//! wait for the person's answer.
use super::*;
use crate::mcp::failure::ToolFailure;

impl Workspace {
    pub(super) async fn await_gate<T>(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        gate: super::agent::Gate,
        reply: &mut tokio::sync::oneshot::Sender<T>,
    ) -> Option<String> {
        if reply.is_closed() {
            return Some(
                ToolFailure::new(
                    "cancelled",
                    "MCP call was cancelled before execution",
                    Some(false),
                    false,
                    None,
                )
                .encode(),
            );
        }
        let epoch = match this.read_with(&*cx, |this, _| this.project_epoch) {
            Ok(epoch) => epoch,
            Err(_) => return Some("Recon is closing".into()),
        };
        let denied = match gate {
            super::agent::Gate::Allow => None,
            super::agent::Gate::Deny(reason) => Some(reason),
            super::agent::Gate::Ask(mut answer) => {
                let allowed = tokio::select! { result = &mut answer => Some(result), _ = reply.closed() => None };
                drop(answer);
                if reply.is_closed() {
                    this.update(cx, |this, cx| {
                        this.agent.pending.retain(|approval| {
                            approval
                                .reply
                                .as_ref()
                                .is_some_and(|answer| !answer.is_closed())
                        });
                        cx.notify();
                    })
                    .ok();
                    Some("MCP call was cancelled before approval".into())
                } else {
                    match allowed {
                        Some(Ok(true)) => None,
                        Some(Ok(false)) => Some("A person rejected this request in Recon.".into()),
                        Some(Err(_)) | None => Some("Recon is closing".into()),
                    }
                }
            }
        };
        if denied.is_some() {
            return denied.map(|message| {
                ToolFailure::new("permission_denied", message, Some(false), false, None).encode()
            });
        }
        match this.read_with(&*cx, |this, _| this.project_epoch == epoch) {
            Ok(true) => None,
            Ok(false) => Some(ToolFailure::new("project_changed", "Project changed while awaiting approval; open the intended project before retrying", Some(false), false, None).encode()),
            Err(_) => Some("Recon is closing".into()),
        }
    }
    pub(super) async fn gate_agent_action<T>(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        reply: &mut tokio::sync::oneshot::Sender<T>,
        capability: crate::guard::Capability,
        tool: &'static str,
        client: &str,
        note: &str,
    ) -> Option<String> {
        let gate = this.update(cx, |this, cx| {
            let gate = this.agent_gate(capability, tool, client, Vec::new(), 0, cx);
            if matches!(gate, super::agent::Gate::Ask(_)) {
                this.describe_last_approval(note, cx);
            }
            gate
        });
        match gate {
            Ok(gate) => Self::await_gate(this, cx, gate, reply).await,
            Err(_) => Some("Recon is closing".to_string()),
        }
    }
    pub(super) fn agent_target_host(
        &self,
        request: &str,
        target: &crate::net::Target,
    ) -> Result<String, String> {
        let resolved = self.resolve_resource_request(request)?;
        let prepared = crate::net::prepare_request(
            resolved,
            target,
            self.settings.sending.update_content_length,
        )
        .map_err(|error| error.to_string())?;
        let parsed = prepared.parsed;
        Ok(super::split_url(&parsed.url).0)
    }
    pub(super) fn gate_agent_send(
        &mut self,
        requests: &[String],
        target: &crate::net::Target,
        client: &str,
        cx: &mut Context<Self>,
    ) -> super::agent::Gate {
        let mut hosts = Vec::new();
        for request in requests {
            if let Ok(host) = self.agent_target_host(request, target)
                && !host.is_empty()
                && !hosts.contains(&host)
            {
                hosts.push(host);
            }
        }
        let tool = if requests.len() == 1 {
            "send_request"
        } else {
            "send_requests"
        };
        let gate = self.agent_gate(
            crate::guard::Capability::SendRequest,
            tool,
            client,
            hosts,
            requests.len().max(1),
            cx,
        );
        if matches!(gate, super::agent::Gate::Ask(_)) {
            let mut summary = vec![super::items(requests.len())];
            for request in requests.iter().take(5) {
                let prepared = self.resolve_resource_request(request).and_then(|raw| {
                    crate::net::prepare_request(
                        raw,
                        target,
                        self.settings.sending.update_content_length,
                    )
                    .map_err(|error| error.to_string())
                });
                let mut line = match prepared {
                    Ok(prepared) => format!("{} {}", prepared.parsed.method, prepared.parsed.url),
                    Err(_) => crate::i18n::text("Invalid request").to_string(),
                };
                // The approver should see which saved values go out with the request.
                let mut references: Vec<&str> = Vec::new();
                let mut rest = request.as_str();
                while let Some(at) = rest.find("{{recon:") {
                    let tail = &rest[at..];
                    let Some(end) = tail.find("}}") else { break };
                    let reference = &tail[..end + 2];
                    if !references.contains(&reference) {
                        references.push(reference);
                    }
                    rest = &tail[end + 2..];
                }
                if !references.is_empty() {
                    line.push_str(&format!(" · {}", references.join(", ")));
                }
                summary.push(line);
            }
            if let Some(approval) = self.agent.pending.last_mut() {
                approval.summary = summary;
            }
        }
        gate
    }
}
