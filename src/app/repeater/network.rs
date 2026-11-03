use super::*;
pub(super) use crate::net::content_length_applied;
impl Workspace {
    pub fn redirect_target(&self, _cx: &App) -> Option<String> {
        let tab = self.active_tab();
        let status = tab.status?;
        if !(300..400).contains(&status) {
            return None;
        }
        let location = header_value(&tab.raw_response, "location")?;
        let exchange = tab.history.get(tab.cursor)?;
        let base = crate::net::prepare_request(
            exchange.request.clone(),
            &exchange.target.clone().unwrap_or_default(),
            false,
        )
        .ok()?
        .parsed
        .url;
        resolve_redirect(&base, location)
    }
    pub fn follow_redirect(
        &mut self,
        _: &FollowRedirect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tool != REPEATER {
            return;
        }
        let Some(target) = self.redirect_target(cx) else {
            self.report_failure("This response is not a redirect", cx);
            return;
        };
        if self.active_tab().running()
            || self.repeater_configuration_has_focus(window, cx)
            || self.request_inspector_has_focus(window, cx)
        {
            self.send(&Send, window, cx);
            return;
        }
        let status = self.active_tab().status.unwrap_or(302);
        let request = self.active_tab().request.clone();
        let exchange = &self.active_tab().history[self.active_tab().cursor];
        let rewritten = exchange.request.clone();
        let connection_target = crate::net::Target::from_url(&target);
        let Some(next) = redirected_request(&rewritten, &target, status) else {
            self.report_failure("Could not follow this redirect", cx);
            return;
        };
        self.flush_request_part(cx);
        self.park_draft(cx);
        self.active_tab_mut().target = connection_target;
        request.update(cx, |editor, cx| {
            editor.replace_keeping_caret(next, cx);
        });
        self.send(&Send, window, cx);
    }
    pub fn cancel(&mut self, _: &Cancel, _: &mut Window, cx: &mut Context<Self>) {
        if self.cancel_tab_send(self.repeater.active, cx) {
            self.notify_user("Cancelled", cx);
        }
    }
    pub(super) fn cancel_tab_send(&mut self, index: usize, cx: &mut Context<Self>) -> bool {
        let Some(tab) = self.repeater.tabs.get_mut(index) else {
            return false;
        };
        if tab.task.take().is_some() {
            let logged = tab.send_log.take();
            tab.send_started = None;
            if tab
                .history
                .last()
                .is_some_and(|entry| entry.response.is_empty())
            {
                let was_pending = tab.cursor + 1 == tab.history.len();
                tab.history.pop();
                if was_pending {
                    let previous = tab.history.last();
                    tab.raw_response = previous
                        .map(|entry| entry.response.clone())
                        .unwrap_or_default();
                    tab.status = previous.and_then(|entry| entry.status);
                    tab.meta = previous
                        .map(|entry| entry.meta.clone())
                        .unwrap_or_default()
                        .into();
                    tab.notes = previous
                        .map(|entry| entry.notes.clone())
                        .unwrap_or_default()
                        .into();
                    tab.response_dropped = false;
                    let shown = tab.view.render(&tab.raw_response);
                    tab.response
                        .update(cx, |editor, cx| editor.set_text(shown, cx));
                    tab.find.key = None;
                }
                tab.cursor = tab.cursor.min(tab.history.len().saturating_sub(1));
            }
            if index == self.repeater.active {
                self.refresh_matches(cx);
            }
            if let Some((id, started)) = logged {
                self.complete_log_entry(
                    id,
                    None,
                    String::new(),
                    0,
                    started.elapsed().as_millis() as u64,
                    "Cancelled".into(),
                    String::new(),
                    cx,
                );
            }
            cx.notify();
            return true;
        }
        false
    }
    pub fn send(&mut self, _: &Send, window: &mut Window, cx: &mut Context<Self>) {
        if self.tool != REPEATER {
            return;
        }
        if self.repeater_configuration_has_focus(window, cx)
            || self.request_inspector_has_focus(window, cx)
        {
            self.report_failure("Finish editing this field before sending the request", cx);
            return;
        }
        self.flush_request_part(cx);
        if self.active_tab().running() {
            self.report_failure("Already sending", cx);
            return;
        }
        let index = self.repeater.active;
        let tab_id = self.repeater.tabs[index].id;
        if self
            .transient
            .as_ref()
            .is_some_and(|notice| notice.tool == REPEATER && notice.tab == tab_id)
        {
            self.clear_notice(cx);
        }
        let request_editor = self.repeater.tabs[index].request.clone();
        let normalized = content_length_applied(
            self.settings.sending.update_content_length,
            request_editor.read(cx).text(),
        );
        if normalized != request_editor.read(cx).text() {
            request_editor.update(cx, |editor, cx| {
                editor.replace_keeping_caret(normalized.clone(), cx);
            });
        }
        let template = normalized.clone();
        let raw = match self.resolve_resource_request(&normalized) {
            Ok(raw) => raw,
            Err(error) => {
                self.report_failure(error, cx);
                return;
            }
        };
        if raw.trim().is_empty() || raw.trim() == super::BLANK_REQUEST.trim() {
            self.report_failure("Enter a target host before sending", cx);
            return;
        }
        let prepared =
            match crate::net::prepare_request(raw, &self.repeater.tabs[index].target, false) {
                Ok(prepared) => prepared,
                Err(crate::net::PreparationError::Request(error)) => {
                    return self.fail(
                        index,
                        rust_i18n::t!("ui.extra.request_error", error = error).to_string(),
                        cx,
                    );
                }
                Err(crate::net::PreparationError::Target(error)) => {
                    return self.fail(
                        index,
                        rust_i18n::t!("ui.extra.target_error", error = error).to_string(),
                        cx,
                    );
                }
            };
        let crate::net::PreparedRequest { raw, parsed } = prepared;
        let selection = self.repeater.tabs[index].identity.clone();
        let (raw, profile) = match self.repeater.profiles.prepare(
            &selection,
            &raw,
            &parsed.url,
            crate::project::now(),
        ) {
            Ok(prepared) => prepared,
            Err(error) => {
                self.report_failure(error, cx);
                return;
            }
        };
        let identity_source = self.identity_description(&selection);
        let sent_profile = profile.clone();
        let project_epoch = self.project_epoch;
        let logged = self.record_sent(
            crate::logger::Tool::Repeater,
            String::new(),
            &raw,
            &parsed.url,
            parsed.method.as_str(),
            cx,
        );
        if template.contains("{{recon:")
            && let Some(id) = logged
        {
            self.log
                .complete(id, |entry| entry.request_template = Some(template.clone()));
        }
        if logged.is_none() {
            self.report_failure(
                "Sending, but not recording: the capture filter in Settings ▸ Logger declined this request, so no Logger row will appear.",
                cx,
            );
        }
        let url = parsed.url.clone();
        let verify_tls = self.settings.sending.verify_tls;
        let timeout = self.send_timeout();
        let proxy = self.upstream_proxy();
        let request_raw = raw.clone();
        let tab = &mut self.repeater.tabs[index];
        let started = std::time::Instant::now();
        tab.send_started = Some(started);
        tab.send_log = logged.map(|id| (id, started));
        let follow = tab.follow_redirects;
        workbench::bound_history(tab);
        tab.history.push(Exchange {
            target: Some(tab.target.clone()),
            request: raw,
            response: String::new(),
            status: None,
            meta: String::new(),
            notes: String::new(),
            context: Some(crate::identity::RequestContext {
                source: template,
                selection,
            }),
        });
        tab.cursor = tab.history.len() - 1;
        tab.raw_response.clear();
        tab.status = None;
        tab.meta = "".into();
        tab.notes = "".into();
        let response_editor = tab.response.clone();
        response_editor.update(cx, |editor, cx| editor.set_text("", cx));
        self.forget_find_results(index, cx);
        let client = cx.http_client();
        self.repeater.tabs[index].task = Some(cx.spawn(async move |this, cx| {
            let request = super::send::perform_with_identity(
                super::send::SendSpec {
                    client,
                    raw: request_raw,
                    url,
                    verify_tls,
                    timeout,
                    proxy,
                    follow,
                },
                profile,
            );
            futures::pin_mut!(request);
            // The send owns its clock, including when capture is disabled. Cancelling or
            // closing the tab drops both futures; reduced motion still receives time updates.
            let (result, received_profile) = loop {
                let tick = cx
                    .background_executor()
                    .timer(std::time::Duration::from_secs(1));
                futures::pin_mut!(tick);
                match futures::future::select(request.as_mut(), tick).await {
                    futures::future::Either::Left((result, _)) => break result,
                    futures::future::Either::Right(_) => {
                        if this
                            .update(&mut *cx, |this, cx| {
                                if this.tool == REPEATER
                                    && this.active_tab().id == tab_id
                                    && this.active_tab().awaiting_response()
                                {
                                    cx.notify();
                                }
                            })
                            .is_err()
                        {
                            return;
                        }
                    }
                }
            };
            let outcome = super::send::log_result(&result);
            let (raw_response, meta, mut notes) = match result {
                Ok((text, bytes, millis, hops, notes)) => {
                    let mut meta = format!("{} · {}", format_bytes(bytes), format_millis(millis));
                    if hops > 0 {
                        meta.push_str(&format!(
                            " · {hops} redirect{}",
                            if hops == 1 { "" } else { "s" }
                        ));
                    }
                    (text, meta, notes.join(" · "))
                }
                Err(error) => (
                    format!("Network error\n\n{error}"),
                    "Failed".to_string(),
                    String::new(),
                ),
            };
            if !notes.is_empty() {
                notes.push_str(" · ");
            }
            notes.push_str(&identity_source);
            this.update(&mut *cx, |this, cx| {
                if this.project_epoch != project_epoch {
                    return;
                }
                if let (Some(sent), Some(received)) = (&sent_profile, received_profile) {
                    this.repeater.profiles.merge_received(sent, received);
                }
                if let Some(id) = logged {
                    let (status, text, bytes, millis, error, notes) = outcome;
                    this.complete_log_entry(id, status, text, bytes, millis, error, notes, cx);
                }
                let Some(position) = this.repeater.tabs.iter().position(|tab| tab.id == tab_id)
                else {
                    return;
                };
                let in_front = this.tool == REPEATER && position == this.repeater.active;
                let tab = &mut this.repeater.tabs[position];
                tab.task = None;
                tab.send_log = None;
                tab.send_started = None;
                tab.finished_unseen = !in_front;
                let status = status_of(&raw_response);
                let newest = tab.history.len().saturating_sub(1);
                if let Some(entry) = tab.history.last_mut() {
                    entry.response = raw_response.clone();
                    entry.status = status;
                    entry.meta = meta.clone();
                    entry.notes = notes.clone();
                }
                if tab.cursor == newest {
                    tab.status = status;
                    tab.meta = meta.into();
                    tab.notes = notes.into();
                    tab.raw_response = raw_response.clone();
                    tab.response_dropped = false;
                    let view = tab.view;
                    let editor = tab.response.clone();
                    editor.update(cx, |editor, cx| {
                        editor.set_text(view.render(&raw_response), cx)
                    });
                    let tab = &mut this.repeater.tabs[position];
                    tab.find.key = None;
                    if position == this.repeater.active {
                        this.refresh_matches(cx);
                    }
                }
                this.schedule_save(cx);
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }
    fn fail(&mut self, index: usize, message: String, cx: &mut Context<Self>) {
        let reason = match message.split_once("\n\n") {
            Some((kind, detail)) if !detail.trim().is_empty() => {
                format!("{kind}: {}", detail.trim())
            }
            _ => message.clone(),
        };
        let tab = &mut self.repeater.tabs[index];
        tab.raw_response = String::new();
        tab.status = None;
        tab.meta = "".into();
        tab.notes = "".into();
        let response = tab.response.clone();
        response.update(cx, |editor, cx| editor.set_text("", cx));
        self.forget_find_results(index, cx);
        self.report_failure(
            rust_i18n::t!("ui.feedback.not_sent_reason", reason = (reason).to_string()).to_string(),
            cx,
        );
        cx.notify();
    }
}
