use super::*;
#[test]
fn a_filed_finding_starts_its_history_and_keeps_its_author() {
    let mut findings = Findings::default();
    let by_agent = findings.add(
        Finding {
            author: "claude-code".into(),
            ..Default::default()
        },
        10,
    );
    let by_hand = findings.add(Finding::default(), 20);
    let agent = findings.get(by_agent).unwrap();
    assert_eq!(agent.history[0].by, "claude-code");
    assert_eq!(agent.history[0].what, "Filed");
    let hand = findings.get(by_hand).unwrap();
    assert_eq!(hand.author, YOU);
    assert_eq!(hand.history[0].what, "Filed");
}
#[test]
fn a_legacy_proposed_status_reads_as_open() {
    let finding: Finding =
        serde_json::from_str(r#"{"id":1,"title":"old","status":"proposed"}"#).unwrap();
    assert_eq!(finding.status, Status::Open);
    let kebab: Status = serde_json::from_str("\"false-positive\"").unwrap();
    assert_eq!(kebab, Status::FalsePositive);
}
#[test]
fn repeating_a_change_soon_after_moves_the_line_instead_of_adding_one() {
    let mut finding = Finding::default();
    finding.record(YOU, "Description edited", 1_000);
    finding.record(YOU, "Description edited", 2_000);
    assert_eq!(finding.history.len(), 1);
    assert_eq!(finding.history[0].at, 2_000);
    finding.record("codex", "Description edited", 3_000);
    finding.record(YOU, "Description edited", 3_000 + COALESCE_MS);
    assert_eq!(
        finding.history.len(),
        3,
        "another author or a later time is a new line"
    );
    assert_eq!(finding.updated, 3_000 + COALESCE_MS);
}
#[test]
fn findings_saved_before_history_existed_still_load() {
    let old = r#"{"findings":[{"id":1,"title":"Old","severity":"high","status":"open",
        "description":"","reproduction":"","evidence":[],"created":5,"updated":5}],
        "next_id":2,"redactions":[]}"#;
    let loaded: Findings = serde_json::from_str(old).unwrap();
    let finding = &loaded.findings[0];
    assert!(finding.history.is_empty());
}
