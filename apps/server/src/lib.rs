//! axum + MCP server, schedulers and Postgres store.
//!
//! `GET /health` (no auth, used by the container health check) and the bearer-token-protected
//! `/api/v1` routes, on Postgres with embedded sqlx migrations:
//!
//! - `GET /api/v1/status`: server version and latest migration.
//! - `GET /api/v1/patches?limit=N`: stored patch posts, newest first.
//! - `GET /api/v1/patches/{id}`: one post with its summary.
//! - `POST /api/v1/patches/run?limit=N`: fetch the latest posts and process new or changed ones.
//! - `GET /api/v1/patches/runs?limit=N`: recent scheduled and manual runs, newest first.
//! - `GET /api/v1/patches/lines?q=&post_id=&direction=&area=&since=&limit=N`: change lines from
//!   every stored post, newest post first, for questions like "when was Comet buffed?".
//!
//! `/mcp` (no auth) serves the read-only patch routes as MCP tools, see [`mcp`].
//!
//! [`scheduler`] runs the pipeline once every 6 hours.

pub mod auth;
pub mod config;
pub mod healthcheck;
pub mod mcp;
pub mod patches;
pub mod scheduler;

use std::sync::Arc;

use agent::patch_extract::ChangeClassifier;
use async_trait::async_trait;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router, middleware};
use poe_sources::patch_notes::PatchNotesSource;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::auth::ApiToken;
use crate::patches::{PipelineError, RunOptions, RunReport, Trigger};

/// Migrations from `apps/server/migrations`, embedded in the binary.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub patches: Arc<dyn PatchRunner>,
}

/// Runs the patch pipeline. Object-safe, so [`AppState`] doesn't depend on the source type.
#[async_trait]
pub trait PatchRunner: Send + Sync {
    /// Runs once over the latest `fetch_limit` posts and records the run in `patch_runs`, or
    /// returns `None` if a run is already in progress.
    async fn run(
        &self,
        pool: &PgPool,
        trigger: Trigger,
        fetch_limit: Option<u32>,
    ) -> Option<Result<RunReport, PipelineError>>;
}

/// The pipeline on a patch-notes source and a change classifier. One run at a time.
pub struct Pipeline<S> {
    source: S,
    classifier: Arc<dyn ChangeClassifier>,
    options: RunOptions,
    running: tokio::sync::Mutex<()>,
}

impl<S> Pipeline<S> {
    pub fn new(source: S, classifier: Arc<dyn ChangeClassifier>, options: RunOptions) -> Self {
        Self {
            source,
            classifier,
            options,
            running: tokio::sync::Mutex::new(()),
        }
    }
}

#[async_trait]
impl<S: PatchNotesSource + Send + Sync> PatchRunner for Pipeline<S> {
    async fn run(
        &self,
        pool: &PgPool,
        trigger: Trigger,
        fetch_limit: Option<u32>,
    ) -> Option<Result<RunReport, PipelineError>> {
        let _guard = self.running.try_lock().ok()?;
        let mut options = self.options;
        if let Some(limit) = fetch_limit {
            options.fetch_limit = limit;
        }
        let run_id = match patches::start_run(pool, trigger).await {
            Ok(id) => id,
            Err(error) => return Some(Err(error.into())),
        };
        let outcome = patches::run_once(
            pool,
            &self.source,
            self.classifier.as_ref(),
            options,
            run_id,
        )
        .await;
        if let Err(error) = patches::finish_run(pool, run_id, &outcome).await {
            tracing::error!(%error, run_id, "recording the end of a patch run failed");
        }
        Some(outcome)
    }
}

pub fn router(state: AppState, token: ApiToken) -> Router {
    let api = Router::new()
        .route("/status", get(status))
        .route("/patches", get(list_patches))
        .route("/patches/run", post(run_patches))
        .route("/patches/runs", get(list_runs))
        .route("/patches/lines", get(search_lines))
        .route("/patches/{id}", get(get_patch))
        .route_layer(middleware::from_fn_with_state(token, auth::require_token));
    Router::new()
        .route("/health", get(health))
        .nest("/api/v1", api)
        .nest_service("/mcp", mcp::service(state.clone()))
        .with_state(state)
}

/// 200 when the database answers, 503 when it doesn't.
async fn health(State(state): State<AppState>) -> (StatusCode, Json<Value>) {
    match sqlx::query("SELECT 1").execute(&state.pool).await {
        Ok(_) => (StatusCode::OK, Json(json!({ "status": "ok" }))),
        Err(error) => {
            tracing::warn!(%error, "health check: database unreachable");
            (
                StatusCode::SERVICE_UNAVAILABLE,
                Json(json!({ "status": "database unavailable" })),
            )
        }
    }
}

/// Server version and the latest applied migration.
pub(crate) async fn server_status(pool: &PgPool) -> Result<Value, sqlx::Error> {
    let migration: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(pool)
            .await?;
    Ok(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "migration": migration,
    }))
}

async fn status(State(state): State<AppState>) -> Result<Json<Value>, StatusCode> {
    server_status(&state.pool).await.map(Json).map_err(|error| {
        tracing::error!(%error, "status: migration query failed");
        StatusCode::INTERNAL_SERVER_ERROR
    })
}

pub(crate) const DEFAULT_LIST_LIMIT: i64 = 20;
pub(crate) const MAX_LIST_LIMIT: i64 = 100;

#[derive(Deserialize)]
struct LimitQuery {
    limit: Option<i64>,
}

fn internal_error(context: &str, error: &dyn std::fmt::Display) -> Response {
    tracing::error!(%error, "{context}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": context })),
    )
        .into_response()
}

async fn list_patches(State(state): State<AppState>, Query(query): Query<LimitQuery>) -> Response {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_LIST_LIMIT)
        .clamp(1, MAX_LIST_LIMIT);
    match patches::list_posts(&state.pool, limit).await {
        Ok(posts) => Json(json!({ "posts": posts })).into_response(),
        Err(error) => internal_error("listing patch posts failed", &error),
    }
}

async fn get_patch(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    match patches::get_post(&state.pool, id).await {
        Ok(Some(post)) => Json(post).into_response(),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "no such post" })),
        )
            .into_response(),
        Err(error) => internal_error("reading a patch post failed", &error),
    }
}

async fn run_patches(State(state): State<AppState>, Query(query): Query<LimitQuery>) -> Response {
    let limit = query.limit.map(|l| {
        u32::try_from(l.clamp(1, i64::from(poe_sources::patch_notes::MAX_POSTS))).unwrap_or(1)
    });
    match state.patches.run(&state.pool, Trigger::Manual, limit).await {
        None => (
            StatusCode::CONFLICT,
            Json(json!({ "error": "a patch run is already in progress" })),
        )
            .into_response(),
        Some(Ok(report)) => Json(report).into_response(),
        Some(Err(error @ PipelineError::Fetch(_))) => {
            tracing::error!(%error, "patch run failed");
            (
                StatusCode::BAD_GATEWAY,
                Json(json!({ "error": error.to_string() })),
            )
                .into_response()
        }
        Some(Err(error)) => internal_error("patch run failed", &error),
    }
}

async fn list_runs(State(state): State<AppState>, Query(query): Query<LimitQuery>) -> Response {
    let limit = query
        .limit
        .unwrap_or(DEFAULT_LIST_LIMIT)
        .clamp(1, MAX_LIST_LIMIT);
    match patches::list_runs(&state.pool, limit).await {
        Ok(runs) => Json(json!({ "runs": runs })).into_response(),
        Err(error) => internal_error("listing patch runs failed", &error),
    }
}

const DEFAULT_LINE_LIMIT: i64 = 50;
const MAX_LINE_LIMIT: i64 = 200;
/// Longest accepted `q`, in characters.
const MAX_QUERY_CHARS: usize = 200;

#[derive(Deserialize)]
struct LinesQuery {
    q: Option<String>,
    post_id: Option<i64>,
    direction: Option<String>,
    area: Option<String>,
    since: Option<chrono::DateTime<chrono::Utc>>,
    limit: Option<i64>,
}

fn bad_request(message: &str) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({ "error": message }))).into_response()
}

/// A lowercase identifier such as `buff` or `passive_tree`, or `None` when empty.
fn identifier(value: Option<String>, name: &str) -> Result<Option<String>, String> {
    let Some(value) = value
        .map(|v| v.trim().to_lowercase())
        .filter(|v| !v.is_empty())
    else {
        return Ok(None);
    };
    if value.len() > 32 || !value.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
        return Err(format!("{name} must be a lowercase name"));
    }
    Ok(Some(value))
}

/// Validates the search parameters shared by the REST route and the MCP tool.
pub(crate) fn line_query(
    q: Option<String>,
    post_id: Option<i64>,
    direction: Option<String>,
    area: Option<String>,
    since: Option<chrono::DateTime<chrono::Utc>>,
    limit: Option<i64>,
) -> Result<patches::LineQuery, String> {
    let text = q.map(|q| q.trim().to_owned()).filter(|q| !q.is_empty());
    if text
        .as_ref()
        .is_some_and(|q| q.chars().count() > MAX_QUERY_CHARS)
    {
        return Err("q is too long".to_owned());
    }
    Ok(patches::LineQuery {
        text,
        post_id,
        direction: identifier(direction, "direction")?,
        area: identifier(area, "area")?,
        since,
        limit: limit.unwrap_or(DEFAULT_LINE_LIMIT).clamp(1, MAX_LINE_LIMIT),
    })
}

async fn search_lines(State(state): State<AppState>, Query(query): Query<LinesQuery>) -> Response {
    let line_query = match line_query(
        query.q,
        query.post_id,
        query.direction,
        query.area,
        query.since,
        query.limit,
    ) {
        Ok(line_query) => line_query,
        Err(message) => return bad_request(&message),
    };
    match patches::search_lines(&state.pool, &line_query).await {
        Ok(lines) => Json(json!({ "lines": lines })).into_response(),
        Err(error) => internal_error("searching patch lines failed", &error),
    }
}
