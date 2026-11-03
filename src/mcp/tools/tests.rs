use super::*;

#[test]
fn builtin_tool_sets_keep_review_readonly_and_separate_reporting_from_sending() {
    for preset in [
        BuiltinToolSet::Review,
        BuiltinToolSet::Report,
        BuiltinToolSet::Validate,
    ] {
        let mut disabled = vec!["future_builtin".to_owned()];
        preset.apply(&mut disabled);
        assert!(preset.is_active(&disabled));
        assert!(disabled.contains(&"future_builtin".to_owned()));
        let available: Vec<_> = SPECS
            .iter()
            .filter(|spec| !disabled.iter().any(|name| name == spec.name))
            .collect();
        for name in [
            "get_agent_context",
            "get_exchange",
            "get_finding",
            "get_project_resource",
        ] {
            assert!(
                available.iter().any(|spec| spec.name == name),
                "{preset:?}: {name}"
            );
        }
        match preset {
            BuiltinToolSet::Review => {
                assert!(available.iter().all(|spec| spec.hints.read_only));
                assert!(available.iter().any(|spec| spec.name == "passive_scan"));
            }
            BuiltinToolSet::Report => {
                assert!(available.iter().all(|spec| !spec.hints.open_world));
                assert!(available.iter().any(|spec| spec.name == "add_finding"));
                assert!(available.iter().any(|spec| spec.name == "update_finding"));
            }
            BuiltinToolSet::Validate => {
                assert!(available.iter().any(|spec| spec.name == "send_request"));
                assert!(available.iter().any(|spec| spec.name == "new_repeater_tab"));
                assert!(disabled.iter().any(|name| name == "set_intercept"));
                assert!(disabled.iter().any(|name| name == "manage_tool"));
            }
            BuiltinToolSet::All => unreachable!(),
        }
        disabled.retain(|name| name != "manage_tool");
        assert!(
            !preset.is_active(&disabled),
            "individual switches make a custom set"
        );
        BuiltinToolSet::All.apply(&mut disabled);
        assert_eq!(disabled, ["future_builtin"]);
    }
}

#[test]
fn builtin_tool_sets_round_trip_in_existing_project_settings() {
    let mut settings = crate::settings::Settings::default();
    settings.project_tools.push(crate::local_tool::ProjectTool {
        name: "sandbox_login".into(),
        enabled: true,
        parameters: [("token".into(), "project-value".into())].into(),
        ..Default::default()
    });
    let shell = settings.project_tools.clone();
    let permissions = settings.mcp.clone();
    BuiltinToolSet::Review.apply(&mut settings.disabled_tools);
    let project = crate::settings::ProjectFile::from_toml(&settings.extract_project().to_toml());
    let mut restored = crate::settings::Settings::default();
    restored.apply_project(project);
    assert!(BuiltinToolSet::Review.is_active(&restored.disabled_tools));
    assert_eq!(restored.project_tools, shell);
    assert_eq!(settings.mcp, permissions);
    let guide: Value = serde_json::from_str(
        &futures::executor::block_on(Tools::new(Bridge::new().0).read("recon://guides/tools"))
            .unwrap(),
    )
    .unwrap();
    assert_eq!(guide["tool_sets"].as_array().unwrap().len(), 4);
}

#[test]
fn oversized_results_preserve_completion_without_confusing_finding_ids_with_exchanges() {
    let value =
        json!({"id":42,"description":"x".repeat(super::super::read::MAX_RESULT_BYTES)}).to_string();
    let error = bounded_answer(Ok(value), false, "update_finding").unwrap_err();
    let failure = ToolFailure::from_error(&error, false);
    assert_eq!(failure.code, "result_too_large");
    assert_eq!(failure.action_completed, Some(true));
    assert!(!failure.retryable);
    assert_eq!(failure.exchange_id, None);
    let nested =
        json!({"number":2,"sent":{"id":7},"text":"x".repeat(super::super::read::MAX_RESULT_BYTES)})
            .to_string();
    assert_eq!(
        ToolFailure::from_error(
            &bounded_answer(Ok(nested), false, "new_repeater_tab").unwrap_err(),
            false
        )
        .exchange_id,
        Some(7)
    );
    let error = bounded_answer(Err("中文".repeat(100000)), false, "send_request").unwrap_err();
    assert!(error.len() < super::super::read::MAX_RESULT_BYTES);
    assert_eq!(
        ToolFailure::from_error(&error, false).action_completed,
        None
    );
}

#[test]
fn input_failures_keep_the_opaque_reference_and_explicitly_say_nothing_was_sent() {
    let error = bounded_answer(
        Err(json!({"status":"needs_input","reference":"{{recon:login.password}}", "resource":"login.password", "message":"The password has expired"}).to_string()),
        false,
        "send_request",
    )
    .unwrap_err();
    let value: Value = serde_json::from_str(&error).unwrap();
    assert_eq!(value["status"], "needs_input");
    assert_eq!(value["reference"], "{{recon:login.password}}");
    assert_eq!(value["code"], "needs_input");
    assert_eq!(value["action_completed"], false);
    assert_eq!(value["retryable"], false);
    let round_trip: ToolFailure = serde_json::from_str(&error).unwrap();
    assert_eq!(round_trip.message, "The password has expired");
    assert_eq!(round_trip.details["resource"], "login.password");
    assert_eq!(error.matches("\"message\":").count(), 1);
}
#[test]
fn context_reads_accept_stable_references_or_legacy_ids_and_reject_missing_selectors() {
    let context = spec("get_agent_context");
    let reference = "recon://projects/project/context/0123456789abcdef0123456789abcdef";
    assert!(check(context, &json!({"reference":reference})).is_ok());
    assert_eq!(check(context, &json!({"id":"1"})).unwrap()["id"], 1);
    for invalid in [json!({}), json!({"reference":null}), json!({"reference":1})] {
        assert!(check(context, &invalid).is_err());
    }
    assert_eq!(
        describe(context).input_schema["anyOf"],
        json!([{"required":["id"]},{"required":["reference"]}])
    );
    assert_eq!(
        Tools::new(Bridge::new().0)
            .get_info()
            .capabilities
            .resources
            .unwrap()
            .list_changed,
        Some(true)
    );
}
#[test]
fn batch_activity_counts_failures_and_keeps_them_in_error_filters() {
    for (rows, summary, failed) in [
        (
            json!([{"id":1,"status":200},{"error":"timed out"}]),
            "1 completed · 1 failed",
            true,
        ),
        (
            json!([{"error":"bad request"},{"id":2,"error":"connection refused"}]),
            "0 completed · 2 failed",
            true,
        ),
        (
            json!([{"id":1,"status":200},{"id":2,"status":404}]),
            "2 completed",
            false,
        ),
    ] {
        let answered = Ok(json!({"results":rows}).to_string());
        assert_eq!(summarize_result("send_requests", &answered).0, summary);
        assert_eq!(activity_failed("send_requests", &answered), failed);
    }
    assert!(activity_failed(
        "send_requests",
        &Err("Recon is closing".into())
    ));
    assert!(!activity_failed(
        "get_history",
        &Ok(json!({"results":[{"error":"stored result"}]}).to_string())
    ));
}
#[test]
fn finding_evidence_arguments_validate_submitted_content_without_an_exchange_id() {
    let evidence = json!([{ "label":"External reproduction", "host":"example.test",
        "request":"POST /check HTTP/1.1\r\nHost: example.test\r\n\r\n中文", "response":"" }]);
    for (name, required) in [
        ("add_finding", json!({"title":"Report"})),
        ("update_finding", json!({"id":4})),
    ] {
        let mut arguments = required;
        arguments["evidence"] = evidence.clone();
        let checked = check(spec(name), &arguments).unwrap();
        assert_eq!(checked["evidence"], evidence);
        assert!(checked.get("exchange_id").is_none());
        assert_eq!(
            describe(spec(name)).input_schema["properties"]["evidence"]["items"]["additionalProperties"],
            false
        );
        for invalid in [
            json!([{"label":"Only label"}]),
            json!([{"label":"Empty", "request":"", "response":""}]),
            json!([{"label":" ", "request":"data"}]),
            json!([{"label":"Wrong type", "response":42}]),
            json!([{"label":"Forged capture", "request":"data", "hash":"forged"}]),
        ] {
            arguments["evidence"] = invalid;
            assert!(
                check(spec(name), &arguments)
                    .unwrap_err()
                    .contains("evidence")
            );
        }
    }
}

#[test]
fn manage_tool_has_one_action_enum_and_checks_typed_nested_arguments() {
    let management = spec("manage_tool");
    let schema = describe(management);
    assert_eq!(
        schema.input_schema["properties"]["action"]["enum"],
        json!(["list", "add", "update", "disable"])
    );
    assert_eq!(
        schema.input_schema["properties"]["parameters"]["items"]["additionalProperties"],
        false
    );
    for arguments in [
        json!({"action":"remove"}),
        json!({"action":"add","parameters":[{"name":"x","description":"x","type":"number"}]}),
        json!({"action":"add","parameters":[{"name":"x","description":"x","type":"string","unknown":true}]}),
        json!({"action":"update","defaults":{"x":1.5}}),
        json!({"action":"update","defaults":{"x":{}}}),
    ] {
        assert!(check(management, &arguments).is_err(), "{arguments}");
    }
    let args = check(management, &json!({"action":"UPDATE","name":"sandbox_2fa","timeout_secs":"20","defaults":{"attempts":2,"remember":false}})).unwrap();
    assert_eq!(args["action"], "update");
    assert_eq!(args["timeout_secs"], 20);
    let request: crate::local_tool::ManageTool = serde_json::from_value(args).unwrap();
    assert!(request.validate().is_ok());
}
fn call(name: &str, arguments: Value) -> Result<String, String> {
    Tools::run(name, &arguments)
}
#[test]
fn a_query_an_agent_got_wrong_comes_back_as_an_error() {
    let (bridge, receiver) = crate::mcp::bridge::Bridge::new();
    drop(receiver);
    let tools = Tools::new(bridge);
    let history =
        |filter: &str| futures::executor::block_on(tools.history(&json!({ "filter": filter })));
    let error = history("req.nope eq 1").unwrap_err();
    assert!(
        error.contains("there is no field called `req.nope`"),
        "{error}"
    );
    let error = history("resp.code eq abc").unwrap_err();
    assert!(error.contains("`abc` is not a number"), "{error}");
    let error = history("resp.code gte 500").unwrap_err();
    assert!(error.contains("not running"), "{error}");
}
#[test]
fn finding_tools_describe_no_review_step_and_update_takes_a_status() {
    let spec = |name: &str| SPECS.iter().find(|spec| spec.name == name).unwrap();
    let add = spec("add_finding").description;
    assert!(
        !add.contains("Proposed") && !add.contains("review"),
        "{add}"
    );
    let update = spec("update_finding");
    assert!(!update.description.contains("not editable"));
    let status = update.args.iter().find(|arg| arg.name == "status").unwrap();
    assert!(!status.required);
    assert_eq!(
        status.description,
        "Set the status: open, confirmed, remediated or false-positive."
    );
    let reproduction = update
        .args
        .iter()
        .find(|arg| arg.name == "reproduction")
        .unwrap();
    assert!(!reproduction.required);
    assert!(
        reproduction.description.starts_with("Deprecated:")
            && reproduction.description.contains("## Reproduction"),
        "{}",
        reproduction.description
    );
    assert!(!spec("get_finding").description.contains("reproduction"));
    for (tool, field) in [
        ("add_finding", "description"),
        ("update_finding", "description"),
    ] {
        let arg = spec(tool)
            .args
            .iter()
            .find(|arg| arg.name == field)
            .unwrap();
        assert!(arg.description.contains("Markdown is rendered in the app."));
        assert!(arg.description.contains("finding title"));
    }
}
#[test]
fn every_advertised_tool_can_actually_be_called() {
    for spec in &SPECS {
        if BRIDGED.contains(&spec.name) {
            continue;
        }
        let mut arguments = Map::new();
        for arg in spec.args {
            let value = match arg.kind {
                Kind::Bool => json!(false),
                Kind::Integer => json!(1),
                Kind::Count(min, _) => json!(min),
                Kind::TextList => json!(["GET / HTTP/1.1"]),
                Kind::Parameters => json!([]),
                Kind::Defaults => json!({}),
                Kind::Evidence => json!([]),
                Kind::Choice(choices) => json!(choices[0]),
                Kind::Text => json!("GET / HTTP/1.1"),
            };
            arguments.insert(arg.name.to_string(), value);
        }
        let answer = Tools::run(spec.name, &Value::Object(arguments));
        assert!(
            answer.is_ok() || !answer.unwrap_err().starts_with("No tool named"),
            "{} is listed but not implemented",
            spec.name
        );
    }
    for name in BRIDGED {
        assert!(
            SPECS.iter().any(|spec| spec.name == name),
            "{name} is dispatched but not advertised"
        );
        assert!(
            Tools::run(name, &json!({})).is_err(),
            "{name} reaches the app, so the pure path must not claim it"
        );
    }
}
#[test]
fn the_codecs_round_trip_and_say_so_when_they_cannot() {
    let encode =
        |format: &str, text: &str| call("encode_text", json!({ "format": format, "text": text }));
    let decode =
        |format: &str, text: &str| call("decode_text", json!({ "format": format, "text": text }));
    assert_eq!(encode("url", "a b&c").unwrap(), "a%20b%26c");
    assert_eq!(decode("url", "a%20b%26c").unwrap(), "a b&c");
    assert!(decode("url", "%zz").is_err());
    assert_eq!(encode("base64", "hi").unwrap(), "aGk=");
    assert_eq!(decode("base64", "aGk=").unwrap(), "hi");
    assert!(decode("base64", "!!!").is_err());
    assert!(decode("base64", "/w==").is_err());
    assert_eq!(encode("html", "<a>").unwrap(), "&lt;a&gt;");
    assert_eq!(decode("html", "&lt;a&gt;").unwrap(), "<a>");
    let error = encode("rot13", "x").unwrap_err();
    assert!(error.contains("url, base64 or html"), "{error}");
}
#[test]
fn a_missing_or_wrong_argument_says_which_one() {
    let error = call("encode_text", json!({ "format": "url" })).unwrap_err();
    assert!(error.contains("`text` is required"), "{error}");
    let error = call("encode_text", json!({ "format": "url", "text": 7 })).unwrap_err();
    assert!(error.contains("`text` must be a string"), "{error}");
    assert!(
        call("nonesuch", json!({}))
            .unwrap_err()
            .contains("nonesuch")
    );
}
#[test]
fn formatting_touches_the_body_and_leaves_the_head_alone() {
    let raw = "HTTP/2 200 OK\nContent-Type: application/json\n\n{\"a\":1}";
    let formatted = call("format_message", json!({ "message": raw })).unwrap();
    assert!(formatted.starts_with("HTTP/2 200 OK\nContent-Type: application/json"));
    assert!(formatted.contains("\n  \"a\": 1"));
    let plain = "HTTP/2 200 OK\nContent-Type: text/plain\n\nhello";
    assert_eq!(
        call("format_message", json!({ "message": plain })).unwrap(),
        plain
    );
}
#[test]
fn inspection_comes_back_as_json_an_agent_can_index() {
    let raw = "POST /a?q=1 HTTP/1.1\nHost: x.com\nCookie: s=2\n\
                   Content-Type: application/x-www-form-urlencoded\n\nb=3";
    let parsed: Value =
        serde_json::from_str(&call("inspect_request", json!({ "request": raw })).unwrap()).unwrap();
    assert_eq!(parsed["method"], "POST");
    assert_eq!(parsed["target"], "/a?q=1");
    assert_eq!(parsed["query"][0]["name"], "q");
    assert_eq!(parsed["query"][0]["value"], "1");
    assert_eq!(parsed["cookies"][0]["name"], "s");
    assert_eq!(parsed["body"][0]["name"], "b");
    assert!(
        parsed["headers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|header| header["name"] == "Host")
    );
}
#[test]
fn compare_reports_only_the_changed_fragments() {
    let out = call(
        "compare",
        json!({ "left": "value 431", "right": "value 452" }),
    )
    .unwrap();
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["identical"], false);
    assert_eq!(parsed["granularity"], "words");
    assert_eq!(parsed["removed"][0], "431");
    assert_eq!(parsed["added"][0], "452");
    assert_eq!(parsed["left_annotated"], "value [-431-]");
    assert_eq!(parsed["right_annotated"], "value {+452+}");
}
#[test]
fn compare_calls_identical_messages_identical() {
    let same = "GET / HTTP/1.1\nHost: x\n\n";
    let out = call("compare", json!({ "left": same, "right": same })).unwrap();
    let parsed: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(parsed["identical"], true);
    assert_eq!(parsed["removed"].as_array().unwrap().len(), 0);
    assert_eq!(parsed["added"].as_array().unwrap().len(), 0);
}
#[test]
fn compare_bytes_refine_finer_than_words() {
    let words = call(
        "compare",
        json!({ "left": "value 431", "right": "value 452", "granularity": "words" }),
    )
    .unwrap();
    let bytes = call(
        "compare",
        json!({ "left": "value 431", "right": "value 452", "granularity": "bytes" }),
    )
    .unwrap();
    let words: Value = serde_json::from_str(&words).unwrap();
    let bytes: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(words["removed"][0], "431");
    assert_eq!(bytes["removed"][0], "31");
    assert_eq!(bytes["added"][0], "52");
    assert_eq!(bytes["granularity"], "bytes");
}
#[test]
fn compare_rejects_an_unknown_granularity() {
    let error = call(
        "compare",
        json!({ "left": "a", "right": "b", "granularity": "lines" }),
    )
    .unwrap_err();
    assert!(error.contains("words"), "{error}");
}
#[test]
fn set_scope_reads_a_list_and_reports_a_bad_one() {
    let error = string_list(&json!({ "hosts": "example.com" }), "hosts").unwrap_err();
    assert!(error.contains("list of strings"), "{error}");
    let error = string_list(&json!({}), "hosts").unwrap_err();
    assert!(error.contains("required"), "{error}");
    let hosts = string_list(&json!({ "hosts": ["a.com", "b.com"] }), "hosts").unwrap();
    assert_eq!(hosts, vec!["a.com".to_string(), "b.com".to_string()]);
}
fn spec(name: &str) -> &'static Spec {
    SPECS.iter().find(|spec| spec.name == name).unwrap()
}
#[test]
fn text_paging_keeps_byte_limits_separate_from_row_paging() {
    for (tool, mut arguments) in [
        ("get_project_resource", json!({"name": "login.guide"})),
        ("get_exchange", json!({"id": 1})),
        ("get_repeater_tab", json!({"number": 1})),
        ("get_finding", json!({"id": 1})),
    ] {
        arguments["offset"] = json!(2_000_000);
        arguments["limit"] = json!(65_536);
        assert!(check(spec(tool), &arguments).is_ok(), "{tool}");
        for limit in [3, 65_537] {
            arguments["limit"] = json!(limit);
            assert!(check(spec(tool), &arguments).is_err(), "{tool}: {limit}");
        }
    }
    assert!(
        check(
            spec("get_history"),
            &json!({"count": 200, "offset": 1_000_000})
        )
        .is_ok()
    );
    for arguments in [json!({"count": 201}), json!({"offset": 1_000_001})] {
        assert!(check(spec("get_history"), &arguments).is_err());
    }
}
#[test]
fn every_tool_is_described_annotated_and_counted_in_a_group() {
    let mut seen = std::collections::HashSet::new();
    for spec in &SPECS {
        assert!(seen.insert(spec.name), "{} is listed twice", spec.name);
        assert!(
            spec.description.len() >= 25,
            "{} has no real description",
            spec.name
        );
        assert!(GROUPS.contains(&spec.group), "{} is in no group", spec.name);
        for arg in spec.args {
            assert!(
                !arg.description.trim().is_empty(),
                "{}.{} has no description",
                spec.name,
                arg.name
            );
        }
        let hints = &spec.hints;
        assert!(
            !(hints.read_only && hints.destructive),
            "{} cannot be read-only and destructive",
            spec.name
        );
        let tool = describe(spec);
        let annotations = tool.annotations.expect("every tool carries annotations");
        assert_eq!(annotations.read_only_hint, Some(hints.read_only));
        assert_eq!(annotations.open_world_hint, Some(hints.open_world));
        assert_eq!(
            tool.input_schema.get("additionalProperties"),
            Some(&json!(false)),
            "{} accepts arguments it never declared",
            spec.name
        );
    }
    let counted: usize = group_counts().iter().map(|(_, count)| count).sum();
    assert_eq!(counted, count(), "a tool is missing from the group counts");
}
#[test]
fn what_a_tool_reads_or_changes_is_what_it_claims() {
    for name in [
        "get_history",
        "get_exchange",
        "get_status",
        "list_findings",
        "get_finding",
        "passive_scan",
        "compare",
    ] {
        let hints = &spec(name).hints;
        assert!(hints.read_only && !hints.open_world, "{name}");
    }
    for name in [
        "send_request",
        "send_requests",
        "new_repeater_tab",
        "websocket_send",
    ] {
        assert!(spec(name).hints.open_world, "{name} reaches the network");
        assert!(!spec(name).hints.read_only, "{name}");
    }
    for name in ["set_scope", "update_finding", "resolve_intercepted"] {
        assert!(
            spec(name).hints.destructive,
            "{name} overwrites or discards"
        );
    }
    assert!(spec("set_intercept").hints.idempotent);
}
#[test]
fn a_fixed_set_of_words_is_an_enum_in_the_schema_and_a_range_is_a_range() {
    for spec in &SPECS {
        let schema = describe(spec).input_schema;
        for arg in spec.args {
            let property = &schema["properties"][arg.name];
            match &arg.kind {
                Kind::Choice(choices) => {
                    assert_eq!(
                        property["enum"],
                        json!(choices),
                        "{}.{}",
                        spec.name,
                        arg.name
                    )
                }
                Kind::Count(min, max) => {
                    assert_eq!(property["minimum"], json!(min));
                    assert_eq!(property["maximum"], json!(max));
                }
                _ => {}
            }
        }
    }
    for (tool, arg) in [
        ("resolve_intercepted", "action"),
        ("add_finding", "severity"),
        ("update_finding", "severity"),
        ("update_finding", "status"),
        ("compare", "granularity"),
    ] {
        let found = spec(tool).args.iter().find(|a| a.name == arg).unwrap();
        assert!(
            matches!(found.kind, Kind::Choice(_)),
            "{tool}.{arg} should be an enum"
        );
    }
}
#[test]
fn every_list_tool_pages() {
    for name in [
        "list_findings",
        "list_repeater_tabs",
        "list_intercepted",
        "list_projects",
        "passive_scan",
    ] {
        let names: Vec<&str> = spec(name).args.iter().map(|arg| arg.name).collect();
        assert!(
            names.contains(&"limit") && names.contains(&"offset"),
            "{name} cannot be paged"
        );
    }
    let names: Vec<&str> = spec("get_history").args.iter().map(|a| a.name).collect();
    assert!(names.contains(&"count") && names.contains(&"offset"));
}
#[test]
fn a_page_says_how_much_there_is_and_where_the_next_one_starts() {
    let rows: Vec<Value> = (0..5).map(|n| json!({ "n": n })).collect();
    let first = paged("rows", rows.clone(), &json!({ "limit": 2 }));
    assert_eq!(first["rows"].as_array().unwrap().len(), 2);
    assert_eq!(first["total"], 5);
    assert_eq!(first["next_offset"], 2);
    let last = paged("rows", rows.clone(), &json!({ "limit": 2, "offset": 4 }));
    assert_eq!(last["rows"][0]["n"], 4);
    assert_eq!(last["next_offset"], Value::Null);
    let past = paged("rows", rows, &json!({ "offset": 9 }));
    assert!(past["rows"].as_array().unwrap().is_empty());
    assert_eq!(past["next_offset"], Value::Null);
}
#[test]
fn checking_arguments_names_the_mistake_and_the_way_out() {
    let add = spec("add_finding");
    let error = check(add, &json!({ "title": "x", "severity": "urgent" })).unwrap_err();
    assert!(
        error.contains("one of info, low, medium, high, critical") && error.contains("urgent"),
        "{error}"
    );
    let error = check(add, &json!({ "title": "x", "colour": "red" })).unwrap_err();
    assert!(
        error.contains("`colour` is not an argument of `add_finding`"),
        "{error}"
    );
    assert!(
        error.contains("title"),
        "the message lists what it does take: {error}"
    );
    let error = check(add, &json!({})).unwrap_err();
    assert!(error.contains("`title` is required"), "{error}");
    let error = check(spec("get_history"), &json!({ "count": 500 })).unwrap_err();
    assert!(error.contains("between 1 and 200"), "{error}");
    let error = check(spec("get_scope"), &json!({ "x": 1 })).unwrap_err();
    assert!(error.contains("takes no arguments"), "{error}");
    let error = check(spec("set_scope"), &json!({ "hosts": "a.com" })).unwrap_err();
    assert!(error.contains("list of strings"), "{error}");
}
#[test]
fn checked_arguments_come_out_in_the_shape_handlers_read() {
    let fixed = check(
        spec("update_finding"),
        &json!({ "id": "7", "severity": " HIGH ", "status": "False-Positive", "title": null }),
    )
    .unwrap();
    assert_eq!(fixed["id"], 7);
    assert_eq!(fixed["severity"], "high");
    assert_eq!(fixed["status"], "false-positive");
    assert!(fixed.get("title").is_none(), "null counts as not given");
}
#[test]
fn resources_and_prompts_are_advertised_and_resolve() {
    let (bridge, receiver) = crate::mcp::bridge::Bridge::new();
    drop(receiver);
    let tools = Tools::new(bridge);
    let read = |uri: &str| futures::executor::block_on(tools.read(uri));
    let error = read("recon://nonsense").unwrap_err();
    assert!(error.contains("recon://findings"), "{error}");
    // A known address reaches the app, which is not running here.
    assert!(
        read("recon://findings")
            .unwrap_err()
            .contains("not running")
    );
    assert!(
        read("recon://findings/3")
            .unwrap_err()
            .contains("not running")
    );
    for (uri, _, _) in RESOURCES {
        match read(uri) {
            Ok(text) => {
                assert!(
                    serde_json::from_str::<Value>(&text).is_ok(),
                    "{uri} returns structured guidance"
                );
            }
            Err(error) => assert!(
                !error.contains("No resource at"),
                "{uri} is listed but not readable"
            ),
        }
    }
    for prompt in &PROMPTS {
        let mut arguments = Map::new();
        for (name, _, _) in prompt.args {
            arguments.insert(name.to_string(), json!("1"));
        }
        let text = prompt_text(prompt.name, &Value::Object(arguments)).unwrap();
        assert!(text.len() > 40, "{}", prompt.name);
    }
    let error = prompt_text("write_finding", &json!({})).unwrap_err();
    assert!(error.contains("exchange_id"), "{error}");
    assert!(
        prompt_text("nope", &json!({}))
            .unwrap_err()
            .contains("review_traffic")
    );
}

#[test]
fn agent_finding_reports_receive_the_same_complete_template_without_resource_support() {
    let headings = [
        "# [漏洞标题]",
        "**Severity:**",
        "**Affected Component:**",
        "**CWE:**",
        "## 1. Summary（漏洞概述）",
        "## 2. Root Cause（漏洞根因）",
        "**Code Location:**",
        "## 3. Reproduction（复现步骤）",
        "## 4. Evidence（漏洞证据）",
        "## 5. Impact（安全影响）",
        "## 6. Remediation（修复建议）",
    ];
    let prompt = prompt_text("write_finding", &json!({"exchange_id":"42"})).unwrap();
    let (bridge, receiver) = crate::mcp::bridge::Bridge::new();
    drop(receiver);
    let guide: Value = serde_json::from_str(
        &futures::executor::block_on(Tools::new(bridge).read("recon://guides/findings")).unwrap(),
    )
    .unwrap();
    assert!(
        RESOURCES
            .iter()
            .any(|(uri, _, _)| *uri == "recon://guides/findings")
    );
    assert_eq!(guide["template"], FINDING_TEMPLATE);
    assert!(prompt.contains(FINDING_TEMPLATE));
    for tool in ["add_finding", "update_finding"] {
        let description = spec(tool)
            .args
            .iter()
            .find(|arg| arg.name == "description")
            .unwrap()
            .description;
        assert!(description.contains(FINDING_TEMPLATE), "{tool}");
        assert!(!description.contains("Do not repeat"), "{tool}");
        for heading in headings {
            assert!(description.contains(heading), "{tool}: {heading}");
        }
        assert!(description.contains("unverified"));
        assert!(description.contains("consistent with the tool fields"));
    }
    // Keep old report payloads and metadata-only updates accepted.
    assert!(
        check(
            spec("add_finding"),
            &json!({"title":"Existing format", "description":"Legacy text"})
        )
        .is_ok()
    );
    assert!(
        check(
            spec("update_finding"),
            &json!({"id":42, "status":"confirmed"})
        )
        .is_ok()
    );
}

#[test]
fn copied_finding_references_resolve_through_tools_and_resource_pages() {
    use crate::mcp::bridge::Command;
    let reference = "recon://projects/example/findings/7";
    let evidence = format!("{reference}/evidence/{}", "a".repeat(64));
    let description = "中文🙂正文".repeat(20);
    let (bridge, mut receiver) = Bridge::new();
    let source = description.clone();
    let evidence_uri = evidence.clone();
    let worker = std::thread::spawn(move || {
        while let Some(command) = receiver.blocking_recv() {
            let Command::Scoped {
                command, rejection, ..
            } = command
            else {
                panic!("scoped read expected")
            };
            let Command::ReadFinding {
                id,
                reference: target,
                reply,
            } = *command
            else {
                panic!("finding read expected")
            };
            assert_eq!(id, 7);
            let target = target.unwrap();
            let value = if target == evidence_uri {
                json!({"uri":target, "finding_id":7, "request":"GET / HTTP/1.1\r\n\r\n", "response":"HTTP/1.1 200 OK\r\n\r\n中文🙂"})
            } else {
                assert_eq!(target, "recon://projects/example/findings/7");
                json!({"id":7, "uri":target, "description":source, "evidence":[{"reference":evidence_uri}]})
            };
            reply.send(Ok(value)).unwrap();
            drop(rejection);
        }
    });
    let tools = Tools::new(bridge);
    let read = |uri: &str| -> Value {
        serde_json::from_str(&futures::executor::block_on(tools.read(uri)).unwrap()).unwrap()
    };
    let summary = read(reference);
    assert!(summary.get("description").is_none());
    assert_eq!(summary["sizes"]["description"], description.len());
    let mut uri = format!("{reference}/description?limit=17");
    let mut complete = String::new();
    loop {
        let page = read(&uri);
        complete.push_str(page["content"].as_str().unwrap());
        if let Some(next) = page["next_uri"].as_str() {
            uri = next.into();
        } else {
            break;
        }
    }
    assert_eq!(complete, description);
    let evidence_summary = read(&evidence);
    assert!(evidence_summary.get("request").is_none());
    let response: Value = serde_json::from_str(
        &futures::executor::block_on(
            tools.get_finding(&json!({"reference":evidence,"part":"response"})),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(response["content"], "HTTP/1.1 200 OK\r\n\r\n中文🙂");
    assert!(response.get("request").is_none());
    assert!(
        futures::executor::block_on(tools.get_finding(&json!({"reference":reference,"id":8})))
            .is_err()
    );
    let spec = spec("get_finding");
    assert!(check(spec, &json!({"reference":reference})).is_ok());
    assert!(check(spec, &json!({})).is_err());
    assert_eq!(
        describe(spec).input_schema["anyOf"],
        json!([{"required":["id"]},{"required":["reference"]}])
    );
    for invalid in [
        format!("{reference}/request"),
        format!("{reference}/description?limit=1"),
        format!("{reference}/description?offset=0&offset=1"),
        format!("{reference}/evidence/3"),
        format!("{reference}/description?project=elsewhere"),
    ] {
        assert!(
            super::super::read::finding_uri(&invalid).is_err(),
            "{invalid}"
        );
    }
    drop(tools);
    worker.join().unwrap();
}

#[test]
fn imported_finding_references_accept_the_shared_id_and_keep_the_legacy_uri() {
    use crate::mcp::bridge::Command;
    let reference = "recon://projects/alpha/findings/1";
    let (bridge, mut receiver) = Bridge::new();
    let worker = std::thread::spawn(move || {
        while let Some(Command::Scoped {
            command, rejection, ..
        }) = receiver.blocking_recv()
        {
            let Command::ReadFinding {
                id,
                reference,
                reply,
            } = *command
            else {
                panic!("finding read expected");
            };
            assert_eq!(id, 1);
            reply.send(Ok(json!({"id":23,"uri":reference,"project_id":"alpha","description":"Original report"}))).unwrap();
            drop(rejection);
        }
    });
    let tools = Tools::new(bridge);
    for id in [1, 23] {
        let result =
            futures::executor::block_on(tools.get_finding(&json!({"id":id,"reference":reference})))
                .unwrap();
        let value: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(value["id"], 23);
        assert_eq!(value["uri"], reference);
    }
    assert!(
        futures::executor::block_on(tools.get_finding(&json!({"id":24,"reference":reference})))
            .is_err()
    );
    drop(tools);
    worker.join().unwrap();
}
