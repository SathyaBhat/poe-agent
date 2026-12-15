//! Patch-notes pipeline on the server: fetch, split, extract, summarise and store.
//!
//! Posts are stored by id with their content hash. A run extracts a post only when it is new,
//! GGG edited it, or its last extraction left lines unclassified, so a run over unchanged posts
//! makes no model calls.

use std::collections::HashMap;

use agent::TokenUsage;
use agent::patch_extract::{ChangeClassifier, ExtractOptions, extract, lines_of};
use agent::patch_summary::summarize;
use chrono::{DateTime, Utc};
use poe_sources::patch_notes::{PatchNotesSource, PatchPost, PostStatus, classify};
use poe_sources::patch_sections::split;
use serde::Serialize;
use sqlx::PgPool;

/// Posts fetched per run. The site lists newest first.
pub const DEFAULT_FETCH_LIMIT: u32 = 10;
/// Posts with more change lines than this are stored but not extracted, so a major patch (the
/// 1.0.0 notes have 2,007 lines) doesn't run on the model without someone deciding to.
pub const DEFAULT_MAX_LINES: usize = 500;

#[derive(Debug, Clone, Copy)]
pub struct RunOptions {
    pub fetch_limit: u32,
    pub max_lines: usize,
    pub extract: ExtractOptions,
}

impl Default for RunOptions {
    fn default() -> Self {
        Self {
            fetch_limit: DEFAULT_FETCH_LIMIT,
            max_lines: DEFAULT_MAX_LINES,
            extract: ExtractOptions::default(),
        }
    }
}

/// What one run did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct RunReport {
    pub fetched: usize,
    /// Posts that were new, changed, or incomplete, and so were considered for extraction.
    pub to_process: usize,
    /// Posts extracted and summarised in this run.
    pub processed: Vec<ProcessedPost>,
    /// Posts not extracted because they were over the line limit.
    pub skipped: Vec<SkippedPost>,
    pub unchanged: usize,
    /// Notifications queued: one per post version whose summary became complete in this run.
    pub notifications: usize,
    pub model_calls: usize,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProcessedPost {
    pub id: i64,
    pub title: String,
    pub lines: usize,
    pub changes: usize,
    pub complete: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkippedPost {
    pub id: i64,
    pub title: String,
    pub reason: String,
}

#[derive(Debug, thiserror::Error)]
pub enum PipelineError {
    #[error("fetching patch notes: {0}")]
    Fetch(#[from] poe_sources::patch_notes::Error),
    #[error("database: {0}")]
    Database(#[from] sqlx::Error),
    #[error("post id {0} does not fit in a BIGINT")]
    PostId(u64),
    #[error("serialising results: {0}")]
    Json(#[from] serde_json::Error),
}

/// Runs the pipeline once over the latest posts from `source`, as run `run_id` in `patch_runs`.
pub async fn run_once(
    pool: &PgPool,
    source: &impl PatchNotesSource,
    classifier: &dyn ChangeClassifier,
    options: RunOptions,
    run_id: i64,
) -> Result<RunReport, PipelineError> {
    let posts = source.latest(options.fetch_limit).await?;
    let known = done_hashes(pool).await?;
    let mut report = RunReport {
        fetched: posts.len(),
        ..RunReport::default()
    };
    let mut usage = TokenUsage::default();

    for (post, status) in classify(&posts, &known) {
        let id = i64::try_from(post.id).map_err(|_| PipelineError::PostId(post.id))?;
        upsert_post(pool, id, post).await?;
        if status == PostStatus::Unchanged {
            report.unchanged += 1;
            continue;
        }
        report.to_process += 1;

        let split = split(&post.content);
        let lines = lines_of(&split.sections);
        if lines.len() > options.max_lines {
            let reason = format!(
                "{} change lines, over the limit of {}",
                lines.len(),
                options.max_lines
            );
            tracing::warn!(post = id, title = %post.title, %reason, "not extracting post");
            sqlx::query(
                "UPDATE patch_posts SET skipped_reason = $2, line_count = $3 WHERE id = $1",
            )
            .bind(id)
            .bind(&reason)
            .bind(count(lines.len()))
            .execute(pool)
            .await?;
            report.skipped.push(SkippedPost {
                id,
                title: post.title.clone(),
                reason,
            });
            continue;
        }

        let extraction = extract(classifier, &lines, options.extract).await;
        let summary = summarize(
            &post.title,
            Some(&post.url),
            &split.sections,
            &split.report,
            &extraction,
        );
        report.model_calls += extraction.report.model_calls;
        usage.input += extraction.report.usage.input;
        usage.output += extraction.report.usage.output;

        let complete = summary.is_complete();
        sqlx::query(
            "UPDATE patch_posts SET processed_hash = $2, processed_at = now(), line_count = $3, \
             change_count = $4, complete = $5, changes = $6, summary = $7, summary_markdown = $8, \
             skipped_reason = NULL WHERE id = $1",
        )
        .bind(id)
        .bind(&post.content_hash)
        .bind(count(lines.len()))
        .bind(count(summary.len()))
        .bind(complete)
        .bind(serde_json::to_value(&extraction.changes)?)
        .bind(serde_json::to_value(&summary)?)
        .bind(summary.to_markdown())
        .execute(pool)
        .await?;
        if complete {
            report.notifications +=
                queue_notification(pool, id, &post.content_hash, run_id).await?;
        }
        tracing::info!(
            post = id,
            title = %post.title,
            ?status,
            lines = lines.len(),
            changes = summary.len(),
            complete,
            model_calls = extraction.report.model_calls,
            "post summarised"
        );
        report.processed.push(ProcessedPost {
            id,
            title: post.title.clone(),
            lines: lines.len(),
            changes: summary.len(),
            complete,
        });
    }
    report.input_tokens = usage.input;
    report.output_tokens = usage.output;
    tracing::info!(
        fetched = report.fetched,
        processed = report.processed.len(),
        skipped = report.skipped.len(),
        unchanged = report.unchanged,
        notifications = report.notifications,
        model_calls = report.model_calls,
        "patch run finished"
    );
    Ok(report)
}

/// Queues one notification per post version. Returns 1 if queued, 0 if one already exists.
async fn queue_notification(
    pool: &PgPool,
    post_id: i64,
    content_hash: &str,
    run_id: i64,
) -> Result<usize, sqlx::Error> {
    let result = sqlx::query(
        "INSERT INTO patch_notifications (post_id, content_hash, run_id) VALUES ($1, $2, $3) \
         ON CONFLICT (post_id, content_hash) DO NOTHING",
    )
    .bind(post_id)
    .bind(content_hash)
    .bind(run_id)
    .execute(pool)
    .await?;
    Ok(usize::from(result.rows_affected() > 0))
}

/// What started a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    Scheduled,
    Manual,
}

impl Trigger {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Manual => "manual",
        }
    }
}

/// Records the start of a run and returns its id.
pub async fn start_run(pool: &PgPool, trigger: Trigger) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("INSERT INTO patch_runs (trigger) VALUES ($1) RETURNING id")
        .bind(trigger.as_str())
        .fetch_one(pool)
        .await
}

/// Records how a run ended.
pub async fn finish_run(
    pool: &PgPool,
    run_id: i64,
    outcome: &Result<RunReport, PipelineError>,
) -> Result<(), sqlx::Error> {
    let (report, error) = match outcome {
        Ok(report) => (serde_json::to_value(report).ok(), None),
        Err(error) => (None, Some(error.to_string())),
    };
    sqlx::query("UPDATE patch_runs SET finished_at = now(), report = $2, error = $3 WHERE id = $1")
        .bind(run_id)
        .bind(report)
        .bind(error)
        .execute(pool)
        .await?;
    Ok(())
}

/// When the latest scheduled run started, if there has been one.
pub async fn last_scheduled_run(pool: &PgPool) -> Result<Option<DateTime<Utc>>, sqlx::Error> {
    sqlx::query_scalar("SELECT max(started_at) FROM patch_runs WHERE trigger = 'scheduled'")
        .fetch_one(pool)
        .await
}

/// One row of `patch_runs`, for the runs endpoint.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct RunRow {
    pub id: i64,
    pub trigger: String,
    pub started_at: DateTime<Utc>,
    pub finished_at: Option<DateTime<Utc>>,
    pub report: Option<serde_json::Value>,
    pub error: Option<String>,
    /// Notifications this run queued, from `patch_notifications`.
    pub notifications: i64,
}

/// Runs newest first.
pub async fn list_runs(pool: &PgPool, limit: i64) -> Result<Vec<RunRow>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id, r.trigger, r.started_at, r.finished_at, r.report, r.error, \
         (SELECT count(*) FROM patch_notifications n WHERE n.run_id = r.id) AS notifications \
         FROM patch_runs r ORDER BY r.started_at DESC, r.id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
}

/// `post id → content hash` for posts whose stored results are complete for that hash.
async fn done_hashes(pool: &PgPool) -> Result<HashMap<u64, String>, sqlx::Error> {
    let rows: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, processed_hash FROM patch_posts \
         WHERE complete AND processed_hash = content_hash",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, hash)| Some((u64::try_from(id).ok()?, hash)))
        .collect())
}

async fn upsert_post(pool: &PgPool, id: i64, post: &PatchPost) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO patch_posts (id, title, url, author, created_at, content, content_hash) \
         VALUES ($1, $2, $3, $4, $5, $6, $7) \
         ON CONFLICT (id) DO UPDATE SET title = $2, url = $3, author = $4, created_at = $5, \
         content = $6, content_hash = $7, fetched_at = now()",
    )
    .bind(id)
    .bind(&post.title)
    .bind(&post.url)
    .bind(&post.author)
    .bind(post.created_at)
    .bind(&post.content)
    .bind(&post.content_hash)
    .execute(pool)
    .await?;
    Ok(())
}

fn count(n: usize) -> i32 {
    i32::try_from(n).unwrap_or(i32::MAX)
}

/// One post in the list endpoint.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct PostListItem {
    pub id: i64,
    pub title: String,
    pub url: String,
    pub author: String,
    pub created_at: DateTime<Utc>,
    pub processed_at: Option<DateTime<Utc>>,
    pub line_count: Option<i32>,
    pub change_count: Option<i32>,
    pub complete: Option<bool>,
    pub skipped_reason: Option<String>,
}

/// One post with its summary, for the detail endpoint.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct PostDetail {
    #[sqlx(flatten)]
    #[serde(flatten)]
    pub post: PostListItem,
    pub content_hash: String,
    /// The [`agent::patch_summary::PatchSummary`] as JSON: areas, coverage and both reports.
    pub summary: Option<serde_json::Value>,
    pub summary_markdown: Option<String>,
}

/// Posts newest first.
pub async fn list_posts(pool: &PgPool, limit: i64) -> Result<Vec<PostListItem>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, url, author, created_at, processed_at, line_count, change_count, \
         complete, skipped_reason FROM patch_posts ORDER BY created_at DESC, id DESC LIMIT $1",
    )
    .bind(limit)
    .fetch_all(pool)
    .await
}

pub async fn get_post(pool: &PgPool, id: i64) -> Result<Option<PostDetail>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, title, url, author, created_at, processed_at, line_count, change_count, \
         complete, skipped_reason, content_hash, summary, summary_markdown \
         FROM patch_posts WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await
}
