//! Splits patch-notes posts, extracts their changes with Haiku and writes one summary per post.
//!
//! ```text
//! cargo run -p agent --example summarize_patch -- <posts.json> <out-dir>
//! ```
//!
//! `<posts.json>` is either one post body (a ProseMirror document) or a list of
//! `{"id", "title", "content"}` posts, such as `crates/agent/tests/fixtures/hotfixes_1_0_0.json`.
//! Writes `<id>.md` and `<id>.json` per post to `<out-dir>`, and logs metrics to stderr.

#![allow(clippy::print_stdout, clippy::print_stderr, reason = "a console tool")]

use std::path::PathBuf;
use std::time::Instant;

use agent::bedrock::{self, ModelChoice};
use agent::patch_extract::{
    EXTRACTION_EFFORT, ExtractOptions, StrandsClassifier, extract, lines_of,
};
use agent::patch_summary::summarize;
use serde_json::Value;

const USAGE: &str = "usage: summarize_patch <posts.json> <out-dir>";
const POST_URL: &str = "https://pathofexile2.com/community/patch-notes";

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

struct Post {
    id: String,
    title: Option<String>,
    content: Value,
}

fn posts_of(json: Value) -> Result<Vec<Post>, Box<dyn std::error::Error>> {
    match json {
        Value::Array(items) => items
            .into_iter()
            .map(|mut item| {
                let id = item
                    .get("id")
                    .map(Value::to_string)
                    .ok_or("post without an id")?;
                let title = item.get("title").and_then(Value::as_str).map(str::to_owned);
                let content = item
                    .get_mut("content")
                    .map(Value::take)
                    .ok_or("post without content")?;
                Ok(Post { id, title, content })
            })
            .collect(),
        doc => Ok(vec![Post {
            id: "post".to_owned(),
            title: None,
            content: doc,
        }]),
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().ok_or(USAGE)?;
    let out_dir = PathBuf::from(args.next().ok_or(USAGE)?);
    if args.next().is_some() {
        return Err(USAGE.into());
    }
    let posts = posts_of(serde_json::from_str(&std::fs::read_to_string(&input)?)?)?;
    std::fs::create_dir_all(&out_dir)?;

    let config = bedrock::sdk_config(bedrock::PROFILE, bedrock::REGION).await;
    let model = bedrock::model_with_effort(ModelChoice::Haiku, config, 16_000, EXTRACTION_EFFORT);
    let classifier = StrandsClassifier::new(model);

    for post in posts {
        let split = poe_sources::patch_sections::split(&post.content);
        let title = post
            .title
            .or_else(|| split.sections.first().and_then(|s| s.path.first().cloned()))
            .unwrap_or_else(|| "Patch notes".to_owned());
        let lines = lines_of(&split.sections);
        let started = Instant::now();
        let extraction = extract(&classifier, &lines, ExtractOptions::default()).await;
        let elapsed_s = started.elapsed().as_secs_f64();
        let summary = summarize(
            &title,
            Some(POST_URL),
            &split.sections,
            &split.report,
            &extraction,
        );

        std::fs::write(
            out_dir.join(format!("{}.md", post.id)),
            summary.to_markdown(),
        )?;
        std::fs::write(
            out_dir.join(format!("{}.json", post.id)),
            serde_json::to_string_pretty(&summary)?,
        )?;
        let u = extraction.report.usage;
        tracing::info!(
            post = %title,
            lines = lines.len(),
            changes = summary.len(),
            complete = summary.is_complete(),
            dropped_entities = extraction.report.dropped_entities.len(),
            model_calls = extraction.report.model_calls,
            elapsed_s,
            input_tokens = u.input,
            output_tokens = u.output,
            cache_read_tokens = u.cache_read,
            cache_write_tokens = u.cache_write,
            "summary written"
        );
    }
    Ok(())
}
