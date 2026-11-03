//! One handler per MCP command. `serve_mcp` only routes: each handler reads or updates the
//! workspace and answers through the command's reply channel.
use super::*;

impl Workspace {
    pub(super) async fn on_manage_project_resource(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ManageProjectResource {
            request,
            client,
            epoch,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let prepared = this
            .update(&mut *cx, |this, cx| {
                this.check_resource_management(&request, epoch, cx)?;
                let baseline = this.resources.store.clone();
                let action = match request.action {
                    crate::resource::ManageAction::Add => "Add",
                    crate::resource::ManageAction::Update => "Update",
                    crate::resource::ManageAction::Delete => "Delete",
                };
                // Approval describes the operation without copying supplied credentials.
                let detail = format!("{action} shared resource {} · all projects", request.name);
                let gate = this.agent_gate(
                    crate::guard::Capability::Modify,
                    &detail,
                    &client,
                    Vec::new(),
                    0,
                    cx,
                );
                Ok::<_, String>((baseline, gate))
            })
            .unwrap_or_else(|_| Err("Recon is closing".into()));
        let result = match prepared {
            Err(error) => Err(error),
            Ok((baseline, gate)) => match Self::await_gate(this, cx, gate, &mut reply).await {
                Some(error) => Err(error),
                None => this
                    .update(&mut *cx, |this, cx| {
                        this.apply_resource_management(&request, epoch, &baseline, cx)
                    })
                    .unwrap_or_else(|_| Err("Recon is closing".into())),
            },
        };
        let _ = reply.send(result);
    }
    pub(super) async fn on_project_resources(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ProjectResources {
            name,
            query,
            epoch,
            reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let result = this
            .read_with(&*cx, |this, _| {
                if epoch != this.project_epoch {
                    return Err("Project changed before resources could be read".into());
                }
                if let Some(error) = &this.resources.load_error {
                    return Err(error.clone());
                }
                let now = crate::project::now();
                let mut value = match name {
                    Some(name) => this
                        .resources
                        .store
                        .get_for_project(&name, this.current_project.id().unwrap_or("temporary"))
                        .ok_or_else(|| format!("No shared resource named {name}"))?
                        .for_agent(now),
                    None => this.resources.store.list_for_agent(&query, now),
                };
                value["scope"] = "global".into();
                Ok(value.to_string())
            })
            .unwrap_or_else(|_| Err("Recon is closing".into()));
        let _ = reply.send(result);
    }
    pub(super) async fn on_manage_tool(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ManageTool {
            request,
            client,
            epoch,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let prepared = this
            .update(&mut *cx, |this, cx| {
                if this.project_epoch != epoch {
                    return Err("Project changed before tool management could start".to_string());
                }
                request.validate()?;
                if request.action == crate::local_tool::ManageAction::List {
                    return Ok(None);
                }
                this.prepare_tool_management(&request, cx)?;
                let baseline = this.tool_catalog();
                let scope = if request.description.is_some()
                    || request.when_to_use.is_some()
                    || request.command.is_some()
                    || request.parameters.is_some()
                    || request.timeout_secs.is_some()
                {
                    "Shell definition applies globally; enabled/defaults apply only to this project"
                } else {
                    "Current project only"
                };
                let detail = format!(
                    "manage_tool {:?} · {}\n{scope}\nProposed changes: {}",
                    request.action,
                    request.name.as_deref().unwrap_or_default(),
                    serde_json::to_string_pretty(&request).unwrap_or_default(),
                );
                let command_changed = request.command.as_ref().is_some_and(|command| {
                    this.settings
                        .mcp
                        .tools
                        .iter()
                        .find(|tool| Some(&tool.name) == request.name.as_ref())
                        .is_none_or(|tool| &tool.command != command)
                });
                let gate = if this.settings.mcp.guardrails.manage_tools == crate::guard::Stance::Ask
                    && !command_changed
                    && request.enabled != Some(true)
                {
                    super::agent::Gate::Allow
                } else {
                    this.agent_gate(
                        crate::guard::Capability::ManageTools,
                        &detail,
                        &client,
                        Vec::new(),
                        0,
                        cx,
                    )
                };
                if matches!(gate, super::agent::Gate::Ask(_)) {
                    this.summarize_tool_management(&request, cx);
                }
                let approved_command = matches!(gate, super::agent::Gate::Ask(_));
                Ok(Some((baseline, gate, approved_command)))
            })
            .unwrap_or_else(|_| Err("Recon is closing".into()));
        let result = match prepared {
            Err(error) => Err(error),
            Ok(None) => this
                .read_with(&*cx, |this, _| this.agent_tool_configs(&request))
                .unwrap_or_else(|_| Err("Recon is closing".into())),
            Ok(Some((baseline, gate, approved_command))) => {
                match Self::await_gate(this, cx, gate, &mut reply).await {
                    Some(error) => Err(error),
                    None => this
                        .update(&mut *cx, |this, cx| {
                            this.apply_tool_management(
                                &request,
                                &baseline,
                                approved_command,
                                &client,
                                cx,
                            )
                        })
                        .unwrap_or_else(|_| Err("Recon is closing".into())),
                }
            }
        };
        let _ = reply.send(result);
    }
    pub(super) async fn on_send(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::Send {
            request,
            target,
            client,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let gate = this.update(&mut *cx, |this, cx| {
            this.gate_agent_send(std::slice::from_ref(&request), &target, &client, cx)
        });
        let Ok(gate) = gate else {
            return;
        };
        if let Some(error) = Self::await_gate(this, cx, gate, &mut reply).await {
            let _ = reply.send(Err(error));
            return;
        }
        let started = this.update(&mut *cx, |this, cx| {
            this.begin_agent_send(&request, &target, &client, cx)
        });
        let Ok(started) = started else {
            return;
        };
        let answer = match started {
            Err(error) => Err(error),
            Ok(shot) => {
                let (id, epoch, outcome) = shot.run().await;
                this.update(&mut *cx, |this, cx| {
                    this.finish_agent_send(id, epoch, outcome, cx)
                })
                .unwrap_or_else(|_| Err("Recon is closing".into()))
            }
        };
        let _ = reply.send(answer);
    }
    pub(super) async fn on_history(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::History {
            count,
            offset,
            query,
            reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let rows = this
            .read_with(&*cx, |this, _| {
                let scope = this.settings.scope.hosts.clone();
                // Filters see the request an agent can read, so a saved credential
                // cannot be guessed through them; paging starts from the newest row.
                let mut rows = this
                    .log
                    .entries()
                    .rev()
                    .filter(|entry| match &entry.request_template {
                        Some(template) => {
                            let mut visible = (*entry).clone();
                            visible.request = template.clone();
                            visible.target = this.hide_credentials(&visible.target);
                            visible.host = this.hide_credentials(&visible.host);
                            query.matches_in(&visible, &scope)
                        }
                        None => query.matches_in(entry, &scope),
                    })
                    .skip(offset)
                    .take(count)
                    .map(|entry| {
                        let mut summary = entry.summary();
                        if entry.request_template.is_some() {
                            summary.host = this.hide_credentials(&summary.host);
                            summary.target = this.hide_credentials(&summary.target);
                        }
                        summary
                    })
                    .collect::<Vec<_>>();
                rows.reverse();
                rows
            })
            .unwrap_or_default();
        let _ = reply.send(rows);
    }
    pub(super) async fn on_exchange(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::Exchange { id, reply } = command else {
            unreachable!("dispatched by variant")
        };

        let found = this
            .read_with(&*cx, |this, _| {
                this.log
                    .get(id)
                    .map(|entry| (entry.agent_request().to_owned(), entry.response.clone()))
            })
            .unwrap_or_default();
        let _ = reply.send(found);
    }
    pub(super) async fn on_new_repeater_tab(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::NewRepeaterTab {
            request,
            send,
            target,
            client,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        if send {
            let gate = this.update(&mut *cx, |this, cx| {
                this.gate_agent_send(std::slice::from_ref(&request), &target, &client, cx)
            });
            let Ok(gate) = gate else {
                return;
            };
            if let Some(error) = Self::await_gate(this, cx, gate, &mut reply).await {
                let _ = reply.send(Err(error));
                return;
            }
        }
        if !send {
            let gate = this.update(&mut *cx, |this, cx| {
                this.agent_gate(
                    crate::guard::Capability::Modify,
                    "new_repeater_tab",
                    &client,
                    Vec::new(),
                    0,
                    cx,
                )
            });
            let gate = match gate {
                Ok(gate) => gate,
                Err(_) => {
                    let _ = reply.send(Err("Recon is closing".into()));
                    return;
                }
            };
            if let Some(error) = Self::await_gate(this, cx, gate, &mut reply).await {
                let _ = reply.send(Err(error));
                return;
            }
        }
        let prepared = this.update(&mut *cx, |this, cx| {
            if send {
                this.agent_target_host(&request, &target)?;
            }
            let id = this.new_agent_tab(&request, &target, cx)?;
            let started = send.then(|| this.begin_agent_send(&request, &target, &client, cx));
            Ok::<_, String>((id, started))
        });
        let (id, started) = match prepared {
            Ok(Ok(prepared)) => prepared,
            Ok(Err(error)) => {
                let _ = reply.send(Err(error));
                return;
            }
            Err(_) => {
                let _ = reply.send(Err("Recon is closing".into()));
                return;
            }
        };
        let answer = match started {
            None => Ok(crate::mcp::bridge::TabCreated { id, sent: None }),
            Some(Err(error)) => Err(format!(
                "Tab {id} was saved, but its request was not sent: {error}"
            )),
            Some(Ok(shot)) => {
                let (send_id, epoch, outcome) = shot.run().await;
                this.update(&mut *cx, |this, cx| {
                    this.finish_agent_tab_send(
                        super::mcp_send::TabSend {
                            tab_id: id,
                            send_id,
                            epoch,
                        },
                        &request,
                        &target,
                        outcome,
                        cx,
                    )
                })
                .unwrap_or_else(|_| Err("Recon is closing".into()))
                .map(|sent| crate::mcp::bridge::TabCreated {
                    id,
                    sent: Some(sent),
                })
            }
        };
        let _ = reply.send(answer);
    }
    pub(super) async fn on_list_tabs(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ListTabs { reply } = command else {
            unreachable!("dispatched by variant")
        };

        let tabs = this
            .read_with(&*cx, |this, cx| this.agent_tab_list(cx))
            .unwrap_or_default();
        let _ = reply.send(tabs);
    }
    pub(super) async fn on_get_tab(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::GetTab { id, reply } = command else {
            unreachable!("dispatched by variant")
        };

        let detail = this
            .read_with(&*cx, |this, cx| this.agent_tab_detail(id, cx))
            .ok()
            .flatten();
        let _ = reply.send(detail);
    }
    pub(super) async fn on_get_scope(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::GetScope { reply } = command else {
            unreachable!("dispatched by variant")
        };

        let hosts = this
            .read_with(&*cx, |this, _| this.settings.scope.hosts.clone())
            .unwrap_or_default();
        let _ = reply.send(hosts);
    }
    pub(super) async fn on_set_scope(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::SetScope { hosts, mut reply } = command else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
            this,
            &mut *cx,
            &mut reply,
            crate::guard::Capability::Modify,
            "set_scope",
            "agent",
            &format!("Scope becomes: {}", hosts.join(", ")),
        )
        .await
        {
            Some(reason) => Err(reason),
            None => this
                .update(&mut *cx, |this, cx| this.set_agent_scope(hosts, cx))
                .unwrap_or_else(|_| Err("Recon is closing".into())),
        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_send_requests(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::SendRequests {
            requests,
            target,
            client,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let answer =
            Self::agent_send_batch(this, &mut *cx, requests, target, client, &mut reply).await;
        let _ = reply.send(answer);
    }
    pub(super) async fn on_site_map(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::SiteMap { host, reply } = command else {
            unreachable!("dispatched by variant")
        };

        let text = this
            .read_with(&*cx, |this, _| this.agent_site_map(host.as_deref()))
            .unwrap_or_default();
        let _ = reply.send(text);
    }
    pub(super) async fn on_list_held(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ListHeld { reply } = command else {
            unreachable!("dispatched by variant")
        };

        let held = this
            .update(&mut *cx, |this, cx| this.agent_list_held(cx))
            .unwrap_or_default();
        let _ = reply.send(held);
    }
    pub(super) async fn on_resolve_held(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ResolveHeld {
            id,
            action,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
            this,
            &mut *cx,
            &mut reply,
            crate::guard::Capability::Control,
            "resolve_held",
            "agent",
            &match &action {
                crate::mcp::bridge::HeldAction::Forward(Some(text)) => {
                    format!("Held request #{id} is forwarded as edited:\n{text}")
                }
                crate::mcp::bridge::HeldAction::Forward(None) => {
                    format!("Held request #{id} is forwarded unchanged")
                }
                crate::mcp::bridge::HeldAction::Drop => format!("Held request #{id} is dropped"),
            },
        )
        .await
        {
            Some(reason) => Err(reason),
            None => Self::agent_resolve_held(this, &mut *cx, id, action).await,
        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_set_intercept(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::SetIntercept {
            enabled,
            requests,
            responses,
            hosts,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
                            this,
                            &mut *cx,
                            &mut reply,
                            crate::guard::Capability::Control,
                            "set_intercept",
"agent",
&format!("Intercept enabled: {enabled:?}, requests: {requests:?}, responses: {responses:?}, hosts: {hosts:?}"),
)
                        .await
                        {
                            Some(reason) => Err(reason),
                            None => this
                                .update(&mut *cx, |this, cx| {
                                    this.agent_set_intercept(
                                        enabled, requests, responses, hosts, cx,
                                    )
                                })
                                .unwrap_or_else(|_| Err("Recon is closing".into())),
                        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_list_findings(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ListFindings { reply } = command else {
            unreachable!("dispatched by variant")
        };

        let list = this
            .read_with(&*cx, |this, _| {
                this.findings
                    .store
                    .findings
                    .iter()
                    .map(|finding| crate::mcp::bridge::FindingInfo {
                        id: finding.id,
                        title: finding.title.clone(),
                        project_id: finding.reference().project,
                        project: this.finding_project_name(finding),
                        reference: finding.reference().uri(),
                        severity: finding.severity.label().to_string(),
                        status: finding.status.label().to_string(),
                        evidence: finding.evidence.len(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let _ = reply.send(list);
    }
    pub(super) async fn on_read_finding(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ReadFinding {
            id,
            reference,
            reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let detail = this
            .read_with(&*cx, |this, _| {
                this.agent_read_finding(id, reference.as_deref())
            })
            .unwrap_or_else(|_| Err("Recon is closing".into()));
        let _ = reply.send(detail);
    }
    pub(super) async fn on_update_finding(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::UpdateFinding {
            id,
            patch,
            client,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
            this,
            &mut *cx,
            &mut reply,
            crate::guard::Capability::Modify,
            "update_finding",
            &client,
            &format!("Finding #{id}"),
        )
        .await
        {
            Some(reason) => Err(reason),
            None => this
                .update(&mut *cx, |this, cx| {
                    this.agent_update_finding(id, patch, &client, cx)
                })
                .unwrap_or_else(|_| Err("Recon is closing".into())),
        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_add_finding(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::AddFinding {
            title,
            severity,
            description,
            exchange_id,
            evidence,
            client,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
            this,
            &mut *cx,
            &mut reply,
            crate::guard::Capability::Modify,
            "add_finding",
            &client,
            &format!("New finding: {title} ({severity})"),
        )
        .await
        {
            Some(reason) => Err(reason),
            None => this
                .update(&mut *cx, |this, cx| {
                    this.agent_add_finding(
                        title,
                        severity,
                        description,
                        exchange_id,
                        evidence,
                        &client,
                        cx,
                    )
                })
                .unwrap_or_else(|_| Err("Recon is closing".into())),
        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_import_har(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ImportHar { text, mut reply } = command else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
            this,
            &mut *cx,
            &mut reply,
            crate::guard::Capability::Modify,
            "import_har",
            "agent",
            &format!("HAR file of {} bytes", text.len()),
        )
        .await
        {
            Some(reason) => Err(reason),
            None => this
                .update(&mut *cx, |this, cx| this.import_har_text(&text, cx))
                .unwrap_or_else(|_| Err("Recon is closing".into())),
        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_mint_canary(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::MintCanary { note, mut reply } = command else {
            unreachable!("dispatched by variant")
        };

        if let Some(error) = Self::gate_agent_action(
            this,
            &mut *cx,
            &mut reply,
            crate::guard::Capability::Modify,
            "oob_mint",
            "agent",
            "",
        )
        .await
        {
            let _ = reply.send(Err(error));
            return;
        }
        let outcome = this
            .update(&mut *cx, |this, cx| this.mint_canary(note, cx))
            .unwrap_or_else(|_| Err("Recon is closing".to_string()));
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_check_canary(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::CheckCanary { token, reply } = command else {
            unreachable!("dispatched by variant")
        };

        let hits = this
            .read_with(&*cx, |this, _| {
                this.canaries.get(&token).map(|canary| {
                    canary
                        .hits
                        .iter()
                        .map(|hit| crate::mcp::bridge::CanaryHit {
                            exchange_id: hit.exchange_id,
                            host: hit.host.clone(),
                            place: hit.place.clone(),
                        })
                        .collect()
                })
            })
            .unwrap_or(None);
        let _ = reply.send(hits);
    }
    pub(super) async fn on_passive_scan(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::PassiveScan { host, reply } = command else {
            unreachable!("dispatched by variant")
        };

        let notes = this
            .read_with(&*cx, |this, _| this.run_passive_scan(host.as_deref()))
            .unwrap_or_default();
        let _ = reply.send(notes);
    }
    pub(super) async fn on_web_socket(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::WebSocket {
            url,
            messages,
            client,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let outcome =
            Self::agent_websocket(this, &mut *cx, url, messages, client, &mut reply).await;
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_status(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::Status { reply } = command else {
            unreachable!("dispatched by variant")
        };

        if let Ok(info) = this.read_with(&*cx, |this, _| this.agent_status()) {
            let _ = reply.send(info);
        }
    }
    pub(super) async fn on_list_projects(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::ListProjects { reply } = command else {
            unreachable!("dispatched by variant")
        };

        let list = this
            .read_with(&*cx, |this, _| this.agent_list_projects())
            .unwrap_or_else(|_| Err("Recon is closing".into()));
        let _ = reply.send(list);
    }
    pub(super) async fn on_create_project(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::CreateProject { name, mut reply } = command else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
            this,
            &mut *cx,
            &mut reply,
            crate::guard::Capability::Control,
            "create_project",
            "agent",
            &format!("New project: {name}"),
        )
        .await
        {
            Some(reason) => Err(reason),
            None => this
                .update(&mut *cx, |this, cx| {
                    this.create_project(&name, cx)
                        .map(|meta| crate::mcp::bridge::ProjectSummary {
                            id: meta.id,
                            name: meta.name,
                            current: true,
                            archived: meta.archived,
                        })
                })
                .unwrap_or_else(|_| Err("Recon is closing".to_string())),
        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_switch_project(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::SwitchProject { id, mut reply } = command else {
            unreachable!("dispatched by variant")
        };

        let outcome = match Self::gate_agent_action(
                            this,
                            &mut *cx,
                            &mut reply,
                            crate::guard::Capability::Control,
                            "switch_project",
"agent",
&format!("Switch to project {id}"),
)
                        .await
                        {
                            Some(reason) => Err(reason),
                            None => this
                                .update(&mut *cx, |this, cx| {
                                    match crate::project::load_index_checked().map_err(|error| format!("Could not read project index: {error}"))?.get(&id).cloned() {
                                        Some(meta) => {
                                            Self::validate_mcp_project(&meta)?;
                                            let summary = crate::mcp::bridge::ProjectSummary {
                                                id: meta.id.clone(),
                                                name: meta.name.clone(),
                                                current: true,
                                                archived: meta.archived,
                                            };
                                            if this.open_project(meta, cx) {
                                                Ok(summary)
                                            } else {
                                                Err("Project was not switched; check the save or restore error in Recon and retry".into())
                                            }
                                        }
                                        None => Err(format!(
                                            "no_such_project: no project has id `{id}`. Call list_projects for valid ids."
                                        )),
                                    }
                                })
                                .unwrap_or_else(|_| Err("Recon is closing".to_string())),
                        };
        let _ = reply.send(outcome);
    }
    pub(super) async fn on_agent_context(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::AgentContext { id, read, reply } = command else {
            unreachable!("dispatched by variant")
        };

        let result = this.read_with(&*cx, |this, _| {
                            match id {
                                Some(id) => this.mcp.context.iter().find(|packet| packet.id == id).ok_or_else(|| format!("No shared context with id {id}; it may have been removed")).and_then(|packet| this.read_context_for_agent(packet, read).map(|value| value.to_string())),
                                None => Ok(serde_json::json!({"contexts": this.mcp.context.iter().map(|packet| this.context_for_agent(packet, false)).collect::<Vec<_>>(), "project": this.current_project.name(), "project_id": this.current_project.id().unwrap_or("temporary")}).to_string()),
                            }
                        }).unwrap_or_else(|_| Err("Recon is closing".into()));
        let _ = reply.send(result);
    }
    pub(super) async fn on_shared_context(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::SharedContext {
            reference,
            read,
            reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let result = this.read_with(&*cx, |this, _| {
                            let (project, reference_id) = crate::agent_context::parse_reference(&reference)?;
                            if project != this.current_project.id().unwrap_or("temporary") {
                                return Err("Project mismatch: open the referenced project before reading this snapshot".into());
                            }
                            this.mcp.context.iter().find(|packet| packet.reference_id == reference_id).ok_or_else(|| format!("No shared context at {reference}; it may have been removed")).and_then(|packet| this.read_context_for_agent(packet, read).map(|value| value.to_string()))
                        }).unwrap_or_else(|_| Err("Recon is closing".into()));
        let _ = reply.send(result);
    }
    pub(super) async fn on_prepare_local_tool(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::PrepareLocalTool {
            name,
            arguments,
            client,
            epoch,
            mut reply,
        } = command
        else {
            unreachable!("dispatched by variant")
        };

        let prepared = this
            .update(&mut *cx, |this, cx| {
                if epoch != this.project_epoch {
                    return Err("Project changed before the tool could run".to_string());
                }
                let catalog = this.tool_catalog();
                let (tool, project) = catalog
                    .local(&name)
                    .ok_or("Tool is not enabled in this project")?;
                let parameters = tool.arguments(&arguments, &project.parameters)?;
                let detail = format!("{name}\nCommand: {}\nArguments: {parameters}", tool.command);
                let gate = if this.settings.mcp.guardrails.local_tools == crate::guard::Stance::Ask
                    && project.approved_command.as_deref() == Some(&tool.command)
                {
                    super::agent::Gate::Allow
                } else {
                    this.agent_gate(
                        crate::guard::Capability::LocalTool,
                        &detail,
                        &client,
                        Vec::new(),
                        1,
                        cx,
                    )
                };
                let approved_command = matches!(gate, super::agent::Gate::Ask(_));
                Ok((catalog, gate, approved_command))
            })
            .unwrap_or_else(|_| Err("Recon is closing".into()));
        let (baseline, gate, approved_command) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => {
                let _ = reply.send(Err(error));
                return;
            }
        };
        if let Some(error) = Self::await_gate(this, cx, gate, &mut reply).await {
            let _ = reply.send(Err(error));
            return;
        }
        let result = this.update(&mut *cx, |this, cx| {
                            if epoch != this.project_epoch { return Err("Project changed before the tool could run".into()); }
                            let catalog = this.tool_catalog();
                            if !catalog.same_target(&baseline, &name) { return Err("Tool configuration changed while awaiting execution approval; retry to review the updated command".into()); }
                            let (tool, project) = catalog.local(&name).ok_or("Tool is not enabled in this project")?;
                            let parameters = tool.arguments(&arguments, &project.parameters)?;
                            let tool = tool.clone();
                            if approved_command && project.approved_command.as_deref() != Some(&tool.command) {
                                let mut settings = this.settings.clone();
                                let project = settings.project_tools.iter_mut().find(|tool| tool.name == name).ok_or("Tool configuration disappeared")?;
                                project.approved_command = Some(tool.command.clone());
                                this.store_tool_settings(settings)?;
                                this.schedule_save(cx);
                            }
                            Ok((tool, parameters, this.current_project.dir()))
                        }).unwrap_or_else(|_| Err("Recon is closing".into()));
        let _ = reply.send(result);
    }
    pub(super) async fn on_activity(
        this: &gpui_kit::WeakEntity<Self>,
        cx: &mut gpui_kit::AsyncApp,
        command: McpCommand,
    ) {
        let McpCommand::Activity { record } = command else {
            unreachable!("dispatched by variant")
        };

        this.update(&mut *cx, |this, cx| this.record_mcp_call(record, cx))
            .ok();
    }
}
