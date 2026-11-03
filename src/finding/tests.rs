use super::*;

#[test]
fn finding_edits_record_only_changes_and_keep_evidence_provenance() {
    let mut finding = Finding::default();
    let original = finding.clone();
    assert!(!finding.set_title(finding.title.clone(), YOU, 10));
    assert!(!finding.set_description(finding.description.clone(), YOU, 10));
    assert!(!finding.set_severity(finding.severity, YOU, 10));
    assert!(!finding.set_status(finding.status, YOU, 10));
    assert_eq!(finding, original);

    assert!(finding.set_title("IDOR".into(), YOU, 11));
    assert!(finding.set_description("Reproduction steps".into(), "codex", 12));
    assert!(finding.set_severity(Severity::Critical, "codex", 13));
    assert!(finding.set_status(Status::Confirmed, YOU, 14));
    let evidence = EvidenceInput {
        label: "Submitted capture".into(),
        host: "example.test".into(),
        request: "GET /raw%2Fpath HTTP/1.1\r\n\r\n".into(),
        response: String::new(),
        kind: None,
        content: String::new(),
        path: None,
        lines: None,
        language: None,
    }
    .capture("codex", 15)
    .unwrap();
    assert!(finding.attach_evidence(evidence.clone(), "codex", 15));
    assert!(!finding.attach_evidence(evidence.clone(), "other", 16));
    assert_eq!(finding.evidence, vec![evidence]);
    assert_eq!(finding.updated, 15);
    let changes: Vec<_> = finding
        .history
        .iter()
        .map(|c| (c.by.as_str(), c.what.as_str(), c.at))
        .collect();
    assert_eq!(
        changes,
        vec![
            (YOU, "Title edited", 11),
            ("codex", "Description edited", 12),
            ("codex", "Severity Medium → Critical", 13),
            (YOU, "Confirmed", 14),
            ("codex", "Evidence attached", 15),
        ]
    );
}

#[test]
fn a_report_shows_code_as_a_fenced_block_and_text_as_a_quote() {
    let mut code = Evidence::capture(
        "handler".into(),
        String::new(),
        String::new(),
        "x = 1\n```\ny".into(),
        1,
    );
    code.kind = EvidenceKind::Text;
    code.path = Some("a/b.py".into());
    code.lines = Some("3-4".into());
    code.language = Some("python".into());
    let note = Evidence::capture(
        "chat".into(),
        String::new(),
        String::new(),
        "line one\nline two".into(),
        1,
    );
    let finding = Finding {
        id: 1,
        title: "t".into(),
        evidence: vec![code, note],
        ..Finding::default()
    };
    let report = markdown_report(&[finding], "r", &[], "now");
    assert!(report.contains("Source: `a/b.py:3-4`"));
    assert!(report.contains("````python\nx = 1\n```\ny\n````"));
    assert!(report.contains("> line one\n> line two\n"));
    assert!(!report.contains("Response:"));
}
#[test]
fn evidence_kinds_validate_store_and_read_back_old_files_as_http() {
    let code = EvidenceInput {
        label: "handler".into(),
        host: String::new(),
        request: String::new(),
        response: String::new(),
        kind: Some("text".into()),
        content: "def post(): pass".into(),
        path: Some("apps/views.py".into()),
        lines: Some("22-44".into()),
        language: Some("python".into()),
    };
    let item = code.clone().capture("agent", 5).unwrap();
    assert_eq!(item.kind, EvidenceKind::Text);
    assert!(item.is_code());
    assert_eq!(item.response, "def post(): pass");
    assert!(item.request.is_empty());
    assert_eq!(item.path.as_deref(), Some("apps/views.py"));
    assert_eq!(item.shown_kind(), EvidenceKind::Text);
    let json = serde_json::to_value(&item).unwrap();
    assert_eq!(json["kind"], "text");
    // Code is not HTTP: a response beside it is refused, and so is a missing body.
    let mut mixed = code.clone();
    mixed.response = "HTTP/1.1 200 OK".into();
    assert!(mixed.validate().is_err());
    let mut empty = code.clone();
    empty.content.clear();
    assert!(empty.validate().is_err());
    let mut unknown = code;
    unknown.kind = Some("binary".into());
    assert!(unknown.validate().is_err());
    // Evidence saved before kinds existed has none; HTTP stays unmarked in the file.
    let old: Evidence = serde_json::from_str(
        r#"{"label":"x","host":"h","request":"GET / HTTP/1.1\r\n\r\n","response":"","at":1,"hash":""}"#,
    )
    .unwrap();
    assert_eq!(old.shown_kind(), EvidenceKind::Http);
    assert!(serde_json::to_value(&old).unwrap().get("kind").is_none());
    // A note filed as a bare response reads as text.
    let note = Evidence::capture(
        "slack".into(),
        String::new(),
        String::new(),
        "频道记录".into(),
        1,
    );
    assert_eq!(note.shown_kind(), EvidenceKind::Text);
    assert!(!note.is_code());
    // An earlier build saved source evidence as `code`.
    let earlier: Evidence =
        serde_json::from_str(r#"{"label":"x","response":"a","kind":"code","path":"p.py"}"#)
            .unwrap();
    assert_eq!(earlier.kind, EvidenceKind::Text);
    assert!(earlier.is_code());
    assert_eq!(EvidenceKind::parse("code"), Ok(EvidenceKind::Text));
}
#[test]
fn evidence_hashes_its_bytes_and_detects_tampering() {
    let mut evidence = Evidence::capture(
        "login".into(),
        "x".into(),
        "GET / HTTP/1.1".into(),
        "HTTP/1.1 200 OK".into(),
        1,
    );
    assert!(!evidence.hash.is_empty());
    assert!(evidence.intact());
    evidence.response.push_str(" tampered");
    assert!(!evidence.intact());
}
#[test]
fn a_snapshot_survives_because_it_is_copied_not_referenced() {
    let mut findings = Findings::default();
    let id = findings.add(
        Finding {
            title: "IDOR".into(),
            evidence: vec![Evidence::capture(
                "req".into(),
                "api.x".into(),
                "GET /users/2 HTTP/1.1".into(),
                "HTTP/1.1 200 OK".into(),
                1,
            )],
            ..Default::default()
        },
        10,
    );
    let finding = findings.get(id).unwrap();
    assert_eq!(finding.id, 1);
    assert_eq!(finding.created, 10);
    assert!(finding.evidence[0].request.contains("/users/2"));
}
#[test]
fn default_redactions_mask_headers_and_params() {
    let message = "POST /login?token=abc123 HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer secret\r\nCookie: s=1\r\n\r\nuser=alice&password=hunter2";
    let out = redact(message, &[]);
    assert!(out.contains("Authorization: [redacted]"), "{out}");
    assert!(out.contains("Cookie: [redacted]"), "{out}");
    assert!(out.contains("token=[redacted]"), "{out}");
    assert!(out.contains("password=[redacted]"), "{out}");
    assert!(out.contains("user=alice"), "non-secret params stay: {out}");
    assert!(out.contains("Host: x"), "{out}");
}
#[test]
fn a_fence_outgrows_backticks_in_the_text_it_holds_even_when_indented() {
    assert_eq!(fence_for("plain"), "```");
    assert_eq!(fence_for("a\n```\nb"), "````");
    assert_eq!(fence_for("   ````\nx"), "`````");
}
#[test]
fn redaction_covers_related_header_names_and_json_values() {
    let message = "POST /a?access_token=zzz HTTP/1.1\r\nProxy-Authorization: Basic abc\r\nX-Auth-Token: t\r\nHost: x\r\n\r\n{\"password\": \"hunter2\", \"name\": \"bob\"}";
    let out = redact(message, &[]);
    assert!(out.contains("Proxy-Authorization: [redacted]"), "{out}");
    assert!(out.contains("X-Auth-Token: [redacted]"), "{out}");
    assert!(out.contains("access_token=[redacted]"), "{out}");
    assert!(out.contains("\"password\": \"[redacted]\""), "{out}");
    assert!(out.contains("\"name\": \"bob\""), "{out}");
}
#[test]
fn a_custom_redaction_rule_adds_to_the_defaults() {
    let out = redact(
        "GET / HTTP/1.1\r\nX-Secret: abc\r\nHost: x",
        &["x-secret".into()],
    );
    assert!(out.contains("X-Secret: [redacted]"), "{out}");
}
#[test]
fn redaction_never_touches_the_stored_evidence() {
    let finding = Finding {
        evidence: vec![Evidence::capture(
            "e".into(),
            "x".into(),
            "GET /?token=keep HTTP/1.1".into(),
            String::new(),
            1,
        )],
        ..Default::default()
    };
    let _ = markdown_report(std::slice::from_ref(&finding), "R", &[], "now");
    assert!(
        finding.evidence[0].request.contains("token=keep"),
        "original untouched"
    );
}
#[test]
fn a_report_orders_by_severity_and_masks_secrets() {
    let findings = vec![
        Finding {
            id: 1,
            title: "Low thing".into(),
            severity: Severity::Low,
            ..Default::default()
        },
        Finding {
            id: 2,
            title: "Critical thing".into(),
            severity: Severity::Critical,
            description: "bad".into(),
            evidence: vec![Evidence::capture(
                "req".into(),
                "x".into(),
                "GET /?token=SECRET HTTP/1.1".into(),
                "HTTP/1.1 500".into(),
                1,
            )],
            ..Default::default()
        },
    ];
    let report = markdown_report(&findings, "Engagement", &[], "2026-01-01");
    assert!(report.starts_with("# Engagement"));
    let critical = report.find("Critical thing").unwrap();
    let low = report.find("Low thing").unwrap();
    assert!(critical < low, "critical is reported before low");
    assert!(
        report.contains("token=[redacted]"),
        "secret masked in report"
    );
    assert!(report.contains("SHA-256"));
}
#[test]
fn findings_round_trip_through_disk() {
    let dir = tempfile::tempdir().unwrap();
    let mut findings = Findings::default();
    findings.add(
        Finding {
            title: "one".into(),
            ..Default::default()
        },
        5,
    );
    findings.save(dir.path()).unwrap();
    let loaded = Findings::load(dir.path()).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded.next_id, 2);
    assert_eq!(loaded.findings[0].title, "one");
}
#[test]
fn damaged_findings_are_reported_and_never_replaced_by_a_new_collection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("findings.json");
    let original = "{unfinished";
    std::fs::write(&path, original).unwrap();
    assert!(Findings::load(dir.path()).is_err());
    let mut replacement = Findings::default();
    replacement.add(Finding::default(), 1);
    assert!(replacement.save(dir.path()).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), original);
}
#[test]
fn a_missing_findings_file_is_empty_but_an_unreadable_one_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    assert!(Findings::load(dir.path()).unwrap().is_empty());
    std::fs::create_dir(dir.path().join("findings.json")).unwrap();
    assert!(Findings::load(dir.path()).is_err());
    assert!(Findings::default().save(dir.path()).is_err());
}
