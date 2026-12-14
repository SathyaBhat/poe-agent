//! Builds summaries of the eight 1.0.0 hotfix posts, recorded on 2026-12-14, with a stub
//! classifier, so grouping and coverage are checked on real post layouts without a model.

use agent::patch_extract::{
    ChangeClassifier, ClassifiedBatch, ExtractOptions, LineClassification, LineInput, extract,
    lines_of,
};
use agent::patch_summary::{PatchSummary, summarize};
use agent::{AgentError, TokenUsage};
use async_trait::async_trait;
use poe_core::patch::{ChangeKind, Direction};
use serde::Deserialize;

const HOTFIXES: &str = include_str!("fixtures/hotfixes_1_0_0.json");

#[derive(Deserialize)]
struct Post {
    title: String,
    content: serde_json::Value,
}

/// Classifies every line as an unnamed neutral change, except the ids in `skip`.
struct Stub {
    skip: Vec<usize>,
}

#[async_trait]
impl ChangeClassifier for Stub {
    async fn classify(
        &self,
        lines: &[LineInput],
    ) -> Result<(ClassifiedBatch, TokenUsage), AgentError> {
        let lines = lines
            .iter()
            .filter(|line| !self.skip.contains(&line.id))
            .map(|line| LineClassification {
                id: line.id,
                entities: vec![],
                kind: ChangeKind::Fixed,
                comparison: vec![],
                direction: Direction::Buff,
                summary: line.text.clone(),
            })
            .collect();
        Ok((ClassifiedBatch { lines }, TokenUsage::default()))
    }
}

async fn summary_of(post: &Post, skip: Vec<usize>) -> (PatchSummary, Vec<LineInput>) {
    let split = poe_sources::patch_sections::split(&post.content);
    let lines = lines_of(&split.sections);
    let extraction = extract(&Stub { skip }, &lines, ExtractOptions::default()).await;
    let summary = summarize(
        &post.title,
        None,
        &split.sections,
        &split.report,
        &extraction,
    );
    (summary, lines)
}

fn posts() -> Vec<Post> {
    serde_json::from_str(HOTFIXES).unwrap()
}

#[tokio::test]
async fn hotfix_summaries_cover_every_section_and_line() {
    let posts = posts();
    assert_eq!(posts.len(), 8);
    let mut total = 0;
    for post in &posts {
        let (summary, lines) = summary_of(post, vec![]).await;
        assert!(!lines.is_empty(), "{} has no change lines", post.title);
        assert!(summary.is_complete(), "{}", post.title);
        assert_eq!(summary.len(), lines.len());
        assert!(
            summary
                .coverage
                .iter()
                .all(|s| s.summarised == s.change_lines)
        );
        let md = summary.to_markdown();
        assert!(md.starts_with(&format!("# {}\n", post.title)));
        for line in &lines {
            assert!(
                md.contains(&format!("- L{}: {}", line.id, line.text)),
                "{}: L{} missing",
                post.title,
                line.id
            );
        }
        total += lines.len();
    }
    assert_eq!(total, 33);
}

#[tokio::test]
async fn missing_lines_show_in_coverage_and_report() {
    let posts = posts();
    let post = posts.iter().find(|p| p.title == "1.0.0 Hotfix 3").unwrap();
    let (summary, lines) = summary_of(post, vec![1]).await;

    assert!(!summary.is_complete());
    assert_eq!(summary.len(), lines.len() - 1);
    assert!(summary.to_markdown().contains(&format!(
        "Not classified (not in the model output): {}",
        lines[1].text
    )));
}
