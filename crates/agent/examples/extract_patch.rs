//! Extracts `PatchChange`s from a saved post body with Haiku and prints them with the report.
//!
//! ```text
//! cargo run -p agent --example extract_patch -- <post-content.json> [--limit N]
//! ```
//!
//! The JSON output goes to stdout and token metrics to stderr. `--limit` caps the number of
//! lines, to keep trial runs cheap.

#![allow(clippy::print_stdout, clippy::print_stderr, reason = "a console tool")]

use agent::bedrock::{self, ModelChoice};
use agent::patch_extract::{
    EXTRACTION_EFFORT, ExtractOptions, StrandsClassifier, extract, lines_of,
};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "info,aws=warn".into()),
        )
        .with_writer(std::io::stderr)
        .init();
    if let Err(error) = run().await {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args
        .first()
        .ok_or("usage: extract_patch <post-content.json> [--limit N]")?;
    let limit = match args.get(1).map(String::as_str) {
        Some("--limit") => Some(
            args.get(2)
                .ok_or("--limit needs a value")?
                .parse::<usize>()?,
        ),
        Some(other) => return Err(format!("unknown argument {other}").into()),
        None => None,
    };

    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path)?)?;
    let split = poe_sources::patch_sections::split(&doc);
    let mut lines = lines_of(&split.sections);
    if let Some(limit) = limit {
        lines.truncate(limit);
    }

    let config = bedrock::sdk_config(bedrock::PROFILE, bedrock::REGION).await;
    let model = bedrock::model_with_effort(ModelChoice::Haiku, config, 16_000, EXTRACTION_EFFORT);
    let classifier = StrandsClassifier::new(model);
    let out = extract(&classifier, &lines, ExtractOptions::default()).await;

    let u = out.report.usage;
    tracing::info!(
        lines = out.report.lines_in,
        classified = out.report.classified,
        unclassified = out.report.unclassified.len(),
        dropped_entities = out.report.dropped_entities.len(),
        model_calls = out.report.model_calls,
        input_tokens = u.input,
        output_tokens = u.output,
        cache_read_tokens = u.cache_read,
        cache_write_tokens = u.cache_write,
        "extraction done"
    );
    let json = serde_json::json!({ "changes": out.changes, "report": out.report });
    println!("{}", serde_json::to_string_pretty(&json)?);
    Ok(())
}
