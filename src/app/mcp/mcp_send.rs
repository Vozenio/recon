//! Requests an agent sends through MCP: Repeater tabs it opens, batches it fires and how their
//! results are recorded.
use super::*;
use crate::mcp::failure::ToolFailure;

/// Which send in which tab, and in which project, a result belongs to.
pub(super) struct TabSend {
    pub tab_id: usize,
    pub send_id: u64,
    pub epoch: u64,
}
impl Workspace {
    pub(super) async fn agent_send_batch<T>(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        requests: Vec<String>,
        target: crate::net::Target,
        client: String,
        reply: &mut tokio::sync::oneshot::Sender<T>,
    ) -> Result<Vec<Result<crate::mcp::bridge::Sent, String>>, String> {
        use futures::stream::{FuturesUnordered, StreamExt};
        let gate = this
            .update(&mut *cx, |this, cx| {
                this.gate_agent_send(&requests, &target, &client, cx)
            })
            .map_err(|_| "Recon is closing".to_string())?;
        if let Some(error) = Self::await_gate(this, cx, gate, reply).await {
            return Err(error);
        }
        let prepared = this
            .update(&mut *cx, |this, cx| {
                let concurrency = (this.settings.intruder.concurrency as usize).max(1);
                let prepared: Vec<_> = requests
                    .iter()
                    .map(|request| this.begin_agent_send(request, &target, &client, cx))
                    .collect();
                (prepared, concurrency)
            })
            .map_err(|_| "Recon is closing".to_string())?;
        let (prepared, concurrency) = prepared;
        let mut results: Vec<Option<Result<crate::mcp::bridge::Sent, String>>> =
            (0..prepared.len()).map(|_| None).collect();
        let mut work = Vec::new();
        for (index, started) in prepared.into_iter().enumerate() {
            match started {
                Ok(shot) => work.push((index, shot)),
                Err(error) => results[index] = Some(Err(error)),
            }
        }
        let mut pending = work.into_iter();
        let mut inflight = FuturesUnordered::new();
        for _ in 0..concurrency {
            if let Some(shot) = pending.next() {
                inflight.push(run_batch_shot(shot));
            }
        }
        while let Some((index, id, epoch, outcome)) = inflight.next().await {
            let sent = this
                .update(&mut *cx, |this, cx| {
                    this.finish_agent_send(id, epoch, outcome, cx)
                })
                .unwrap_or_else(|_| Err("Recon is closing".into()));
            results[index] = Some(sent);
            let same_project = this
                .read_with(&*cx, |this, _| this.project_epoch == epoch)
                .unwrap_or(false);
            if same_project && !reply.is_closed() {
                if let Some(shot) = pending.next() {
                    inflight.push(run_batch_shot(shot));
                }
            } else {
                for (index, shot) in pending.by_ref() {
                    let error: String = if same_project {
                        "MCP call cancelled; the queued request was not sent".into()
                    } else {
                        "Project changed; the queued request was not sent".into()
                    };
                    if same_project {
                        // Reserved rows must not stay in a permanent running state.
                        this.update(&mut *cx, |this, cx| {
                            this.finish_agent_send(shot.id, shot.epoch, Err(error.clone()), cx)
                        })
                        .ok();
                    }
                    results[index] = Some(Err(error));
                }
            }
        }
        Ok(results
            .into_iter()
            .map(|slot| slot.unwrap_or_else(|| Err("Recon is closing".into())))
            .collect())
    }
    pub(super) fn new_agent_tab(
        &mut self,
        request: &str,
        target: &crate::net::Target,
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        let active = self.repeater.active;
        self.new_tab_with(request, cx);
        let tab = self.active_tab_mut();
        let id = tab.id;
        tab.target = target.clone();
        self.repeater.active = active;
        if let Err(error) = self.save_agent_tabs(cx) {
            self.repeater.tabs.retain(|tab| tab.id != id);
            cx.notify();
            return Err(error);
        }
        Ok(id)
    }
    pub(super) fn save_agent_tabs(&mut self, cx: &mut Context<Self>) -> Result<(), String> {
        let session = self.session(cx);
        let saved = match self.current_project.dir() {
            Some(directory) => crate::session::save_in(&directory, &session),
            None => crate::session::save(&session),
        };
        saved.map_err(|error| {
            let error = format!("Could not save Repeater tabs: {error}");
            self.report_failure(error.clone(), cx);
            error
        })
    }
    #[allow(clippy::type_complexity)]
    pub(super) fn finish_agent_tab_send(
        &mut self,
        key: TabSend,
        request: &str,
        target: &crate::net::Target,
        outcome: super::SendResult,
        cx: &mut Context<Self>,
    ) -> Result<crate::mcp::bridge::Sent, String> {
        let TabSend {
            tab_id,
            send_id,
            epoch,
        } = key;
        let response = outcome
            .as_ref()
            .map(|outcome| outcome.0.clone())
            .unwrap_or_default();
        let status = status_of(&response);
        let meta = outcome
            .as_ref()
            .map(|(_, bytes, millis, _, _)| format!("{bytes} · {millis} ms"))
            .unwrap_or_default();
        let notes = outcome.as_ref().err().cloned().unwrap_or_default();
        let completed = outcome.as_ref().ok().map(|_| true);
        let sent = self.finish_agent_send(send_id, epoch, outcome, cx);
        if epoch != self.project_epoch {
            return sent;
        }
        let Some(tab) = self.repeater.tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return Err(ToolFailure::new(
                "tab_closed",
                format!("Request id {send_id} finished, but tab {tab_id} was closed"),
                completed,
                false,
                Some(send_id),
            )
            .encode());
        };
        tab.raw_response = response.clone();
        tab.status = status;
        tab.meta = meta.into();
        tab.notes = notes.into();
        tab.response_dropped = false;
        tab.history.push(Exchange {
            target: Some(target.clone()),
            request: request.into(),
            response: response.clone(),
            status,
            meta: tab.meta.to_string(),
            notes: tab.notes.to_string(),
            context: None,
        });
        tab.cursor = tab.history.len() - 1;
        tab.find.key = None;
        let rendered = tab.view.render(&response);
        tab.response
            .update(cx, |editor, cx| editor.set_text(rendered, cx));
        self.save_agent_tabs(cx).map_err(|error| {
            ToolFailure::new(
                "persistence_failed",
                format!(
                    "Request id {send_id} finished; {error}. Do not resend; retry saving in Recon."
                ),
                completed,
                false,
                Some(send_id),
            )
            .encode()
        })?;
        cx.notify();
        sent
    }
    pub(super) fn begin_agent_send(
        &mut self,
        request: &str,
        target: &crate::net::Target,
        client: &str,
        cx: &mut Context<Self>,
    ) -> Result<AgentSend, String> {
        let not_sent = |message: String| {
            let mut failure = ToolFailure::from_error(&message, false);
            if failure.code == "operation_failed" {
                failure.code = "request_not_sent".into();
            }
            failure.action_completed = Some(false);
            failure.retryable = false;
            failure.encode()
        };
        let resolved = self
            .resolve_resource_request(request)
            .map_err(|error| not_sent(self.hide_credentials(&error)))?;
        let crate::net::PreparedRequest {
            raw: normalized,
            parsed,
        } = crate::net::prepare_request(
            resolved,
            target,
            self.settings.sending.update_content_length,
        )
        .map_err(|error| not_sent(self.hide_credentials(&error.to_string())))?;
        let verify_tls = self.settings.sending.verify_tls;
        let timeout = self.send_timeout();
        let proxy = self.upstream_proxy();
        let method = parsed.method.as_str().to_string();
        let url = parsed.url.clone();
        let id = self
            .record_sent(
                crate::logger::Tool::Mcp,
                client.to_string(),
                &normalized,
                &url,
                &method,
                cx,
            )
            .ok_or_else(|| {
                not_sent("The capture filter declined this request, so it was not sent".to_string())
            })?;
        if request.contains("{{recon:") {
            self.log.complete(id, |entry| {
                entry.request_template = Some(request.to_owned())
            });
        }
        Ok(AgentSend {
            id,
            epoch: self.project_epoch,
            raw: normalized,
            url,
            verify_tls,
            timeout,
            proxy,
            http: cx.http_client(),
        })
    }
    pub(super) fn finish_agent_send(
        &mut self,
        id: u64,
        epoch: u64,
        outcome: super::SendResult,
        cx: &mut Context<Self>,
    ) -> Result<crate::mcp::bridge::Sent, String> {
        let completed = outcome.as_ref().ok().map(|_| true);
        if epoch != self.project_epoch {
            // The old project has already been saved and detached. Its row id may
            // now identify another request, so never complete it in the new log.
            return Err(ToolFailure::new("project_changed", "Project changed while the request was running; its result was not added to the current project", completed, false, Some(id)).encode());
        }
        if self.log.get(id).is_none() {
            return Err(ToolFailure::new("exchange_removed", format!(
                "Request id {id} has already finished, but its history row was removed. Do not resend the request."
            ), completed, false, Some(id)).encode());
        }
        let (status, text, bytes, millis, error, notes) = super::send::log_result(&outcome);
        self.complete_log_entry(
            id,
            status,
            text.clone(),
            bytes,
            millis,
            error.clone(),
            notes,
            cx,
        );
        if let Err(error) = self.flush_log().and_then(|_| {
            self.active_log_path()
                .ok_or_else(|| std::io::Error::other("Could not locate the history directory"))
                .and_then(|path| {
                    std::fs::OpenOptions::new()
                        .write(true)
                        .open(path)?
                        .sync_all()
                })
        }) {
            let error = format!(
                "Request id {id} has already finished, but its history could not be saved: {error}. Retry saving in Recon; do not resend the request."
            );
            self.report_failure(error.clone(), cx);
            return Err(
                ToolFailure::new("persistence_failed", error, completed, false, Some(id)).encode(),
            );
        }
        let (head, body) = crate::format::split_message(&text);
        let cap = crate::mcp::bridge::MAX_TOOL_BODY;
        let end = crate::codec::utf8_prefix(body, cap).len();
        Ok(crate::mcp::bridge::Sent {
            id,
            status,
            head: head.to_string(),
            body: body[..end].to_string(),
            truncated: body.len() > end,
            bytes,
            millis,
            error,
        })
    }
}
pub(super) struct AgentSend {
    id: u64,
    epoch: u64,
    raw: String,
    url: String,
    verify_tls: bool,
    timeout: std::time::Duration,
    proxy: Option<crate::wire::Proxy>,
    http: std::sync::Arc<dyn http_client::HttpClient>,
}
impl AgentSend {
    pub(super) async fn run(self) -> (u64, u64, super::SendResult) {
        let outcome = perform(
            self.http,
            self.raw,
            self.url,
            self.verify_tls,
            self.timeout,
            self.proxy,
            false,
        )
        .await;
        (self.id, self.epoch, outcome)
    }
}
pub(super) async fn run_batch_shot(
    (index, shot): (usize, AgentSend),
) -> (usize, u64, u64, super::SendResult) {
    let (id, epoch, outcome) = shot.run().await;
    (index, id, epoch, outcome)
}
