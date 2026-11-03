use super::*;

impl ServerHandler for Tools {
    async fn initialize(
        &self,
        request: rmcp::model::InitializeRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<rmcp::model::InitializeResult, ErrorData> {
        if let Ok(mut client) = self.client.lock() {
            *client = request.client_info.name.to_string();
        }
        let mut changes = self.bridge.watch_catalog();
        let mut resources = self.bridge.watch_resources();
        let resource_peer = context.peer.clone();
        tokio::spawn(async move {
            loop {
                if resource_peer.is_transport_closed() {
                    break;
                }
                match tokio::time::timeout(std::time::Duration::from_secs(30), resources.changed())
                    .await
                {
                    Ok(Ok(())) => {
                        if resource_peer.notify_resource_list_changed().await.is_err() {
                            break;
                        }
                    }
                    Ok(Err(_)) => break,
                    Err(_) => continue,
                }
            }
        });
        let peer = context.peer;
        tokio::spawn(async move {
            loop {
                if peer.is_transport_closed() {
                    break;
                }
                match tokio::time::timeout(std::time::Duration::from_secs(30), changes.changed())
                    .await
                {
                    Ok(Ok(())) => {
                        if peer.notify_tool_list_changed().await.is_err() {
                            break;
                        }
                    }
                    Ok(Err(_)) => break,
                    Err(_) => continue,
                }
            }
        });
        Ok(self.get_info())
    }
    fn get_info(&self) -> ServerConfig {
        let mut config = ServerConfig::default();
        config.capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_tool_list_changed()
            .enable_resources()
            .enable_resources_list_changed()
            .enable_prompts()
            .build();
        config.server_info = Implementation::new("recon", env!("CARGO_PKG_VERSION"));
        config.instructions = Some(
            "Recon is an HTTP repeater. Everything it sends appears in its Logger, \
             where the user can see it and take any request over by hand. Start with \
             the reference the user pasted. For recon://projects/.../context/... call get_agent_context(reference=URI, part=summary). For recon://projects/.../findings/... including evidence references, call get_finding(reference=URI, part=summary); read description for the report or request/response for evidence. Use these tools even if the client does not expose a resource interface; resources/read on the URI is an alternative when supported. Do not enumerate unrelated context when a reference is supplied. The default read is a small summary; select part=request, response, notes or resources as needed and follow next_offset/next_uri for complete bytes. part=full is a bounded preview, not necessarily the whole snapshot. Without a reference, use list_agent_context or resources/list to find shared snapshots. Detailed guidance is at recon://guides/context. A reference rejects the wrong open project and never selects a replacement after deletion. Check response_relation before treating a response as evidence for a draft. Read linked_resources via get_project_resource for project guidance; credentials remain opaque. Custom tools describe their usage conditions. Use manage_tool to list registrations (including disabled tools), add shell tools, update configuration or disable tools in this project. Management does not execute commands. Lists page with `limit` and `offset`; while `next_offset` is not \
             null there is more. The same project data is also readable as resources \
             (recon://status, recon://findings, …), and prompts offer ready-made workflows."
                .into(),
        );
        if let Some(instructions) = &mut config.instructions {
            instructions.push_str(" When filing findings or replacing report descriptions, follow the complete Markdown template in add_finding/update_finding's description argument or recon://guides/findings: title, Severity/Affected Component/CWE metadata, and numbered Summary, Root Cause, Reproduction, Evidence, Impact and Remediation sections. Keep unknown or unverified facts explicit; do not invent evidence.");
            instructions.push_str(" Tools have separate typed schemas and side-effect annotations. If this client supports native tool search, discover the relevant Recon tools on demand and invoke them directly. Tool availability is configured per project in MCP > Tools; recon://guides/tools explains the built-in tool sets. A tool set changes availability, not execution permissions.");
            instructions.push_str(&format!(
                " Current host: {}. Custom tool shell: {}. Write commands for this shell; JSON arguments arrive on stdin and RECON_PROJECT_DIR identifies the working project directory.",
                std::env::consts::OS, crate::platform::SHELL,
            ));
        }
        config
    }
    async fn list_tools(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let catalog = self.bridge.catalog();
        let mut tools: Vec<Tool> = SPECS
            .iter()
            .filter(|spec| !catalog.disabled.iter().any(|name| name == spec.name))
            .map(describe)
            .collect();
        for configured in &catalog.tools {
            if let Some((tool, project)) = catalog.local(&configured.name) {
                let description = format!(
                    "{}\nWhen to use: {}\nRuns a registered local command with JSON arguments on stdin. Returns exit_code, stdout and stderr. Project parameters are already supplied where configured.",
                    tool.description, tool.when_to_use
                );
                tools.push(
                    Tool::new(
                        tool.name.clone(),
                        description,
                        Arc::new(
                            tool.schema(&project.parameters)
                                .as_object()
                                .cloned()
                                .unwrap_or_default(),
                        ),
                    )
                    .with_annotations(
                        ToolAnnotations::new()
                            .read_only(false)
                            .destructive(true)
                            .open_world(true)
                            .idempotent(false),
                    ),
                );
            }
        }
        tools.sort_by(|left, right| left.name.cmp(&right.name));
        // Catalogs and reads depend on the open project. Never cache across edits,
        // project switches or authorization contexts; newer MCP requires these hints.
        Ok(ListToolsResult::with_all_items(tools)
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private))
    }
    async fn list_resources(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, ErrorData> {
        let mut resources: Vec<_> = RESOURCES
            .iter()
            .map(|(uri, name, description)| {
                Resource::new(*uri, *name)
                    .with_description(*description)
                    .with_mime_type("application/json")
            })
            .collect();
        resources.extend(self.bridge.context_resources().into_iter().map(|(uri, label)| {
            Resource::new(uri, label).with_description("User-shared HTTP snapshot summary; contains byte sizes, response relationship, linked resource metadata and URIs for reading individual parts.").with_mime_type("application/json")
        }));
        Ok(ListResourcesResult::with_all_items(resources)
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private))
    }
    async fn list_resource_templates(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, ErrorData> {
        Ok(ListResourceTemplatesResult::with_all_items(
            RESOURCE_TEMPLATES
                .iter()
                .map(|(uri, name, description)| {
                    ResourceTemplate::new(*uri, *name)
                        .with_description(*description)
                        .with_mime_type("application/json")
                })
                .collect(),
        )
        .with_ttl_ms(0)
        .with_cache_scope(CacheScope::Private))
    }
    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, ErrorData> {
        let uri = request.uri;
        let epoch = self.bridge.catalog().epoch;
        let scoped = Self {
            bridge: self.bridge.for_project(epoch),
            client: self.client.clone(),
        };
        let id = NEXT_CALL.fetch_add(1, Ordering::Relaxed);
        let started = std::time::Instant::now();
        let arguments = serde_json::to_string_pretty(&json!({ "uri": uri })).unwrap_or_default();
        self.bridge
            .note_activity(crate::mcp::bridge::ActivityRecord {
                id,
                epoch: Some(epoch),
                arguments: arguments.clone(),
                client: self.client_name(),
                tool: "resources/read".into(),
                target: uri.clone(),
                result: "Running".into(),
                ..Default::default()
            });
        let answered = tokio::select! {
            biased;
            _ = context.ct.cancelled() => Err("MCP resource read cancelled".into()),
            result = scoped.read(&uri) => result,
        };
        let answered = bounded_answer(answered, true, "resources/read");
        self.bridge
            .note_activity(crate::mcp::bridge::ActivityRecord {
                client: self.client_name(),
                tool: "resources/read".to_string(),
                id,
                epoch: Some(epoch),
                arguments,
                output: Some(answered.as_ref().unwrap_or_else(|error| error).clone()),
                failed: answered.is_err(),
                elapsed: Some(started.elapsed().as_millis() as u64),
                target: uri.clone(),
                result: match &answered {
                    Ok(_) => "ok".to_string(),
                    Err(error) => short(&ToolFailure::from_error(error, true).message),
                },
                exchange_id: None,
            });
        match answered {
            Ok(text) => Ok(ReadResourceResult::new(vec![
                ResourceContents::text(text, uri).with_mime_type("application/json"),
            ])
            .with_ttl_ms(0)
            .with_cache_scope(CacheScope::Private)
            .into()),
            Err(encoded) => {
                let mut failure = ToolFailure::from_error(&encoded, true);
                let error = &failure.message;
                if error.starts_with("No resource at")
                    || error.starts_with("No finding with id")
                    || error.starts_with("No exchange with id")
                    || error.starts_with("No shared context")
                {
                    failure.code = "not_found".into();
                    failure.retryable = false;
                    Err(ErrorData::resource_not_found(
                        failure.message.clone(),
                        Some(failure.value()),
                    ))
                } else if failure.code == "invalid_arguments"
                    || error.starts_with("Invalid")
                    || error.starts_with("Project mismatch:")
                {
                    failure.code = "invalid_reference".into();
                    failure.retryable = false;
                    Err(ErrorData::invalid_params(
                        failure.message.clone(),
                        Some(failure.value()),
                    ))
                } else {
                    Err(ErrorData::internal_error(
                        failure.message.clone(),
                        Some(failure.value()),
                    ))
                }
            }
        }
    }
    async fn list_prompts(
        &self,
        _: Option<PaginatedRequestParams>,
        _: RequestContext<RoleServer>,
    ) -> Result<ListPromptsResult, ErrorData> {
        Ok(
            ListPromptsResult::with_all_items(PROMPTS.iter().map(prompt_of).collect())
                .with_ttl_ms(0)
                .with_cache_scope(CacheScope::Private),
        )
    }
    async fn get_prompt(
        &self,
        request: GetPromptRequestParams,
        _: RequestContext<RoleServer>,
    ) -> Result<GetPromptResponse, ErrorData> {
        let arguments = request
            .arguments
            .map(Value::Object)
            .unwrap_or_else(|| json!({}));
        let text = prompt_text(&request.name, &arguments)
            .map_err(|error| ErrorData::invalid_params(error, None))?;
        Ok(
            GetPromptResult::new(vec![PromptMessage::new_text(Role::User, text)])
                .with_description(
                    PROMPTS
                        .iter()
                        .find(|prompt| prompt.name == request.name)
                        .map(|prompt| prompt.description)
                        .unwrap_or_default(),
                )
                .into(),
        )
    }
    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let arguments = request
            .arguments
            .map(Value::Object)
            .unwrap_or_else(|| json!({}));
        let name = request.name.as_ref();
        let catalog = self.bridge.catalog();
        if !SPECS.iter().any(|spec| spec.name == name)
            && !catalog.tools.iter().any(|tool| tool.name == name)
        {
            return Err(ErrorData::invalid_params(
                format!("Unknown tool: {name}"),
                None,
            ));
        }
        let epoch = Some(catalog.epoch);
        let scoped = Self {
            bridge: self.bridge.for_project(catalog.epoch),
            client: self.client.clone(),
        };
        let this = &scoped;
        let id = NEXT_CALL.fetch_add(1, Ordering::Relaxed);
        let started = std::time::Instant::now();
        let input = serde_json::to_string_pretty(&arguments).unwrap_or_default();
        this.bridge
            .note_activity(crate::mcp::bridge::ActivityRecord {
                id,
                epoch,
                arguments: input.clone(),
                client: this.client_name(),
                tool: name.into(),
                target: summarize_arguments(name, &arguments),
                result: "Running".into(),
                ..Default::default()
            });
        let checked = match SPECS.iter().find(|spec| spec.name == name) {
            Some(spec) => check(spec, &arguments).map_err(|error| {
                ToolFailure::new("invalid_arguments", error, Some(false), false, None).encode()
            }),
            None => Ok(arguments.clone()),
        };
        let arguments = checked.clone().unwrap_or(arguments);
        let answered = tokio::select! {
            biased;
            _ = context.ct.cancelled() => Err(ToolFailure::new("cancelled", "MCP call cancelled; completed actions are retained. Check Recon before retrying a write or send.", None, false, None).encode()),
            result = async { if catalog.disabled.iter().any(|tool| tool == name) {
            Err(ToolFailure::new("tool_disabled", format!("Tool `{name}` is disabled in this project"), Some(false), false, None).encode())
        } else if catalog.local(name).is_some() {
            match this
                .bridge
                .prepare_local_tool(
                    name.into(),
                    arguments.clone(),
                    this.client_name(),
                    catalog.epoch,
                )
                .await
            {
                Ok((tool, parameters, directory)) => {
                    crate::local_tool::execute(tool, parameters, directory).await
                }
                Err(error) => Err(error),
            }
        } else {
            match checked {
                Err(error) => Err(error),
                Ok(_) => match name {
                    "manage_project_resource" => match serde_json::from_value::<
                        crate::resource::ManageResource,
                    >(arguments.clone())
                    {
                        Ok(request) => {
                            this.bridge
                                .manage_project_resource(request, this.client_name(), catalog.epoch)
                                .await
                        }
                        Err(_) => Err("Invalid project resource configuration".into()),
                    },
                    "manage_tool" => match serde_json::from_value::<crate::local_tool::ManageTool>(
                        arguments.clone(),
                    ) {
                        Ok(request) => {
                            this.bridge
                                .manage_tool(request, this.client_name(), catalog.epoch)
                                .await
                        }
                        Err(error) => Err(format!("Invalid tool configuration: {error}")),
                    },
                    "list_agent_context" => this.bridge.agent_context(None).await,
                    "get_agent_context" => this.get_context(&arguments).await,
                    "list_project_resources" => {
                        this.bridge
                            .project_resources(
                                None,
                                arguments
                                    .get("query")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                                    .into(),
                                catalog.epoch,
                            )
                            .await
                    }
                    "get_project_resource" => this.project_resource(&arguments, catalog.epoch).await,
                    "send_request" => this.send(&arguments).await,
                    "get_history" => this.history(&arguments).await,
                    "get_exchange" => this.exchange(&arguments).await,
                    "new_repeater_tab" => this.new_tab(&arguments).await,
                    "list_repeater_tabs" => this.list_tabs(&arguments).await,
                    "get_repeater_tab" => this.get_tab(&arguments).await,
                    "get_scope" => this.get_scope().await,
                    "set_scope" => this.set_scope(&arguments).await,
                    "send_requests" => this.send_batch(&arguments).await,
                    "get_site_map" => this.site_map(&arguments).await,
                    "list_intercepted" => this.list_intercepted(&arguments).await,
                    "resolve_intercepted" => this.resolve_intercepted(&arguments).await,
                    "set_intercept" => this.set_intercept(&arguments).await,
                    "websocket_send" => this.websocket_send(&arguments).await,
                    "list_findings" => this.list_findings(&arguments).await,
                    "get_finding" => this.get_finding(&arguments).await,
                    "add_finding" => this.add_finding(&arguments).await,
                    "update_finding" => this.update_finding(&arguments).await,
                    "passive_scan" => this.passive_scan(&arguments).await,
                    "oob_mint" => this.oob_mint(&arguments).await,
                    "oob_check" => this.oob_check(&arguments).await,
                    "import_har" => this.import_har(&arguments).await,
                    "get_status" => this.status().await,
                    "list_projects" => this.list_projects(&arguments).await,
                    "create_project" => this.create_project(&arguments).await,
                    "switch_project" => this.switch_project(&arguments).await,
                    other => Self::run(other, &arguments),
                },
            }
        } } => result,
        };
        let readonly = SPECS
            .iter()
            .find(|spec| spec.name == name)
            .is_some_and(|spec| spec.hints.read_only);
        let answered = bounded_answer(answered, readonly, name);
        let (result, exchange_id) = summarize_result(name, &answered);
        this.bridge
            .note_activity(crate::mcp::bridge::ActivityRecord {
                client: this.client_name(),
                tool: name.to_string(),
                id,
                epoch,
                arguments: input,
                output: Some(answered.as_ref().unwrap_or_else(|error| error).clone()),
                failed: activity_failed(name, &answered),
                elapsed: Some(started.elapsed().as_millis() as u64),
                target: summarize_arguments(name, &arguments),
                result,
                exchange_id,
            });
        let failed = activity_failed(name, &answered);
        let text = answered.unwrap_or_else(|error| error);
        let mut result = match serde_json::from_str::<Value>(&text) {
            Ok(value) if value.is_object() => CallToolResult::structured(value),
            _ => CallToolResult::success(vec![ContentBlock::text(text)]),
        };
        result.is_error = Some(failed);
        Ok(result.into())
    }
}
