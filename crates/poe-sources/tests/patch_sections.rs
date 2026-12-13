//! Splits the recorded 1.0.0 Full Release notes and checks the parse report accounts for everything.

use poe_sources::patch_sections::split;
use serde_json::Value;

const POST_683: &str = include_str!("fixtures/post_683_content.json");

fn post_683() -> poe_sources::patch_sections::SplitPost {
    let doc: Value = serde_json::from_str(POST_683).unwrap();
    split(&doc)
}

#[test]
fn every_heading_becomes_a_section() {
    let out = post_683();
    // The post has 67 headings and no text before the first one.
    assert_eq!(out.report.sections, 67);
    assert_eq!(
        out.sections[0].path,
        vec!["Content Update 1.0.0 — Path of Exile 2: Full Release"]
    );
    let lich = out
        .sections
        .iter()
        .find(|s| s.path.last().map(String::as_str) == Some("Lich"))
        .expect("Lich section");
    assert_eq!(lich.path[1], "Ascendancy Changes");
    assert!(!lich.changes.is_empty());
}

#[test]
fn report_accounts_for_every_node() {
    let out = post_683();
    // Counted from the raw document: 2007 list items, all with text.
    assert_eq!(out.report.change_lines, 2007);
    // 22 top-level paragraphs + 28 inside spoilers, minus 3 spoiler titles,
    // 11 image-only and 2 empty paragraphs.
    assert_eq!(out.report.notes, 22 + 28 - 3 - 11 - 2);
    let images = out
        .report
        .skipped
        .iter()
        .filter(|s| s.reason == "image")
        .count();
    let empty = out
        .report
        .skipped
        .iter()
        .filter(|s| s.reason == "empty")
        .count();
    assert_eq!((images, empty), (11, 2));
    assert_eq!(out.report.skipped.len(), 13);
    assert!(out.report.is_clean(), "{:#?}", out.report.skipped);
}

#[test]
fn spoiler_lines_are_grouped() {
    let out = post_683();
    let grouped = out
        .sections
        .iter()
        .flat_map(|s| &s.changes)
        .filter(|c| c.group.as_deref() == Some("Unique Items"))
        .count();
    assert!(grouped > 0);
}
