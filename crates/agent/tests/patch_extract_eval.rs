//! Evaluates change extraction against hand-labelled lines from the 1.0.0 notes (P2.3).
//!
//! ```text
//! cargo test -p agent --test patch_extract_eval -- --ignored --nocapture
//! ```
//!
//! A line is correct when every labelled entity is among the extracted ones (extra entities are
//! allowed) and the direction matches. The check passes at 90% or more.

use agent::bedrock::{self, ModelChoice};
use agent::patch_extract::{ExtractOptions, LineInput, StrandsClassifier, extract};
use poe_core::patch::{Direction, PatchChange};
use serde::Deserialize;

const LABELLED: &str = include_str!("fixtures/labelled_changes_1_0_0.json");

#[derive(Deserialize)]
struct Labelled {
    section_path: Vec<String>,
    parents: Vec<String>,
    text: String,
    entities: Vec<String>,
    direction: Direction,
}

fn labelled() -> Vec<Labelled> {
    serde_json::from_str(LABELLED).unwrap()
}

/// Lowercase, straight apostrophes, no trailing plural `s`.
fn norm(name: &str) -> String {
    let lower = name.trim().replace('\u{2019}', "'").to_lowercase();
    lower.strip_suffix('s').map(str::to_owned).unwrap_or(lower)
}

fn entities_match(expected: &[String], change: &PatchChange) -> bool {
    expected.iter().all(|want| {
        let want = norm(want);
        change.entities.iter().any(|got| norm(&got.name) == want)
    })
}

#[test]
fn fixture_has_thirty_lines_with_entities() {
    let labelled = labelled();
    assert_eq!(labelled.len(), 30);
    assert!(labelled.iter().all(|l| !l.entities.is_empty()));
}

#[tokio::test]
#[ignore = "calls Bedrock with the poe-agent AWS profile"]
async fn haiku_extracts_labelled_lines() {
    let labelled = labelled();
    let lines: Vec<LineInput> = labelled
        .iter()
        .enumerate()
        .map(|(id, l)| LineInput {
            id,
            section_path: l.section_path.clone(),
            parents: l.parents.clone(),
            text: l.text.clone(),
        })
        .collect();

    let config = bedrock::sdk_config(bedrock::PROFILE, bedrock::REGION).await;
    let effort = std::env::var("POE_EVAL_EFFORT")
        .ok()
        .map(|v| v.parse::<bedrock::Effort>().unwrap())
        .unwrap_or(agent::patch_extract::EXTRACTION_EFFORT);
    let model = bedrock::model_with_effort(ModelChoice::Haiku, config, 16_000, effort);
    println!("effort {effort:?}");
    let classifier = StrandsClassifier::new(model);
    let started = std::time::Instant::now();
    let out = extract(&classifier, &lines, ExtractOptions::default()).await;
    let elapsed = started.elapsed();
    assert!(out.report.is_complete(), "{:#?}", out.report);

    let mut correct = 0;
    for (want, got) in labelled.iter().zip(&out.changes) {
        assert_eq!(want.text, got.raw_line);
        let entity_ok = entities_match(&want.entities, got);
        let direction_ok = want.direction == got.direction;
        if entity_ok && direction_ok {
            correct += 1;
        } else {
            let names: Vec<&str> = got.entities.iter().map(|e| e.name.as_str()).collect();
            println!(
                "MISS {}\n  want {:?} {:?}\n  got  {:?} {:?} ({:?}) {}",
                want.text,
                want.entities,
                want.direction,
                names,
                got.direction,
                got.kind,
                got.summary
            );
        }
    }
    let u = out.report.usage;
    println!(
        "{correct}/30 correct in {elapsed:.1?}; {} model calls; tokens in {} out {} cache read {} write {}; dropped {:?}",
        out.report.model_calls,
        u.input,
        u.output,
        u.cache_read,
        u.cache_write,
        out.report.dropped_entities
    );
    assert!(correct >= 27, "{correct}/30 correct, need 27");
}
