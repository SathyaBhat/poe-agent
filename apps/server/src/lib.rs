//! axum + MCP server, schedulers and Postgres store.
//!
//! P1.4 skeleton: `GET /health` (no auth, used by the container health check) and the
//! bearer-token-protected `/api/v1` routes, on Postgres with embedded sqlx migrations.

pub mod auth;
pub mod config;
pub mod healthcheck;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router, middleware};
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::auth::ApiToken;

/// Migrations from `apps/server/migrations`, embedded in the binary.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!();

#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
}

pub fn router(state: AppState, token: ApiToken) -> Router {
    let api = Router::new()
        .route("/status", get(status))
        .route_layer(middleware::from_fn_with_state(token, auth::require_token));
    Router::new()
        .route("/health", get(health))
        .nest("/api/v1", api)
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
async fn status(State(state): State<AppState>) -> Result<Json<Value>, StatusCode> {
    let migration: Option<i64> =
        sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
            .fetch_one(&state.pool)
            .await
            .map_err(|error| {
                tracing::error!(%error, "status: migration query failed");
                StatusCode::INTERNAL_SERVER_ERROR
            })?;
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "migration": migration,
    })))
}
