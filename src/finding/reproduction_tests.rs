use super::*;
fn legacy(description: &str, reproduction: &str) -> Finding {
    serde_json::from_value(serde_json::json!({
        "id": 1, "title": "t", "description": description, "reproduction": reproduction,
    }))
    .unwrap()
}
#[test]
fn a_legacy_reproduction_moves_under_a_heading_in_the_description() {
    let mut finding = legacy("Why it matters.\n\n", "\n 1. GET /\n2. Look \n");
    assert!(finding.merge_reproduction(77));
    assert_eq!(
        finding.description,
        "Why it matters.\n\n## Reproduction\n\n1. GET /\n2. Look"
    );
    assert!(finding.reproduction.is_empty());
    let note = finding.history.last().unwrap();
    assert_eq!(note.what, "Reproduction merged into the description");
    assert_eq!((note.by.as_str(), note.at), ("Recon", 77));
}
#[test]
fn an_empty_description_starts_with_the_heading_and_an_empty_reproduction_changes_nothing() {
    let mut finding = legacy("", "steps");
    assert!(finding.merge_reproduction(1));
    assert_eq!(finding.description, "## Reproduction\n\nsteps");
    let mut blank = legacy("keep", "  \n");
    assert!(!blank.merge_reproduction(1));
    assert_eq!(blank.description, "keep");
    assert!(blank.history.is_empty(), "no history line without a merge");
}
#[test]
fn merging_twice_changes_nothing_the_second_time() {
    let mut finding = legacy("d", "r");
    assert!(finding.merge_reproduction(1));
    let once = finding.clone();
    assert!(!finding.merge_reproduction(2));
    assert_eq!(finding, once);
}
#[test]
fn loading_an_old_project_merges_once_and_writes_the_file_back_without_the_key() {
    let dir = tempfile::tempdir().unwrap();
    let old = r#"{"findings":[{"id":1,"title":"Old","description":"d","reproduction":"1. do it","history":[],"created":5,"updated":5}],"next_id":2}"#;
    std::fs::write(dir.path().join("findings.json"), old).unwrap();
    let loaded = Findings::load(dir.path()).unwrap();
    let finding = &loaded.findings[0];
    assert_eq!(finding.description, "d\n\n## Reproduction\n\n1. do it");
    assert_eq!(finding.updated, 5, "a merge is not an edit");
    assert_eq!(
        finding.history.last().unwrap().what,
        "Reproduction merged into the description"
    );
    let on_disk = std::fs::read_to_string(dir.path().join("findings.json")).unwrap();
    assert!(!on_disk.contains("\"reproduction\""), "{on_disk}");
    let again = Findings::load(dir.path()).unwrap();
    assert_eq!(
        again.findings, loaded.findings,
        "the second load is a no-op"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("findings.json")).unwrap(),
        on_disk
    );
}
#[test]
fn a_saved_finding_never_writes_a_reproduction_key() {
    let mut findings = Findings::default();
    findings.add(legacy("d", ""), 1);
    let text = serde_json::to_string(&findings).unwrap();
    assert!(!text.contains("reproduction"), "{text}");
}
#[test]
fn the_report_has_no_reproduction_section_of_its_own() {
    let mut finding = legacy("Plain description", "old steps");
    finding.id = 1;
    let report = markdown_report(std::slice::from_ref(&finding), "R", &[], "now");
    assert!(report.contains("Plain description"));
    assert!(!report.contains("Reproduction"), "{report}");
    finding.merge_reproduction(1);
    let report = markdown_report(&[finding], "R", &[], "now");
    assert!(report.contains("## Reproduction\n\nold steps"), "{report}");
    assert!(!report.contains("### Reproduction"));
}
#[test]
fn the_reproduction_section_is_appended_or_replaced_in_place() {
    assert_eq!(set_reproduction_section("", "a"), "## Reproduction\n\na");
    assert_eq!(
        set_reproduction_section("Intro\n", "a"),
        "Intro\n\n## Reproduction\n\na"
    );
    let doc = "Intro\n\n## Reproduction\n\nold\nmore\n\n## Impact\n\nbad";
    assert_eq!(
        set_reproduction_section(doc, "new"),
        "Intro\n\n## Reproduction\n\nnew\n\n## Impact\n\nbad"
    );
    let last = "Intro\n\n## Reproduction\n\nold";
    assert_eq!(
        set_reproduction_section(last, "new"),
        "Intro\n\n## Reproduction\n\nnew"
    );
    let fenced = "## Reproduction\n\n```\n## not a heading\n```\n\n## Impact";
    assert_eq!(
        set_reproduction_section(fenced, "x"),
        "## Reproduction\n\nx\n\n## Impact"
    );
}
