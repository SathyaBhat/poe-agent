//! Router tests. The default tests need no database: auth is checked before any handler runs,
//! and `/health` must answer 503 when Postgres is unreachable. The ignored test runs against a
//! real Postgres:
//!
//! ```text
//! DATABASE_URL=postgres://... cargo test -p poe-agent-server --test api -- --ignored
//! ```

use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use poe_agent_server::auth::ApiToken;
use poe_agent_server::{AppState, MIGRATOR, router};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

const TOKEN: &str = "test-token-0123456789abcdef0123456789";

/// A pool that never connects: port 1 on localhost refuses at once.
fn unreachable_app() -> Router {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(2))
        .connect_lazy("postgres://poe:poe@127.0.0.1:1/poe")
        .unwrap();
    router(AppState { pool }, ApiToken::new(TOKEN))
}

async fn send(app: Router, path: &str, auth: Option<&str>) -> (StatusCode, serde_json::Value) {
    let mut request = Request::get(path);
    if let Some(auth) = auth {
        request = request.header(header::AUTHORIZATION, auth);
    }
    let response = app
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    let body = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, body)
}

#[tokio::test]
async fn api_rejects_missing_wrong_and_malformed_tokens() {
    for auth in [
        None,
        Some("Bearer wrong"),
        Some(&*format!("Bearer {TOKEN}x")),
        Some(&*format!("Basic {TOKEN}")),
        Some(TOKEN),
    ] {
        let (status, _) = send(unreachable_app(), "/api/v1/status", auth).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "auth header {auth:?}");
    }
}

#[tokio::test]
async fn health_is_503_when_the_database_is_unreachable() {
    let (status, body) = send(unreachable_app(), "/health", None).await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(body["status"], "database unavailable");
}

#[tokio::test]
#[ignore = "needs DATABASE_URL pointing at a Postgres"]
async fn live_postgres_migrates_and_serves() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = PgPoolOptions::new().connect(&url).await.unwrap();
    MIGRATOR.run(&pool).await.unwrap();
    let app = router(AppState { pool }, ApiToken::new(TOKEN));

    let (status, body) = send(app.clone(), "/health", None).await;
    assert_eq!(
        (status, body["status"].as_str()),
        (StatusCode::OK, Some("ok"))
    );

    let bearer = format!("Bearer {TOKEN}");
    let (status, body) = send(app, "/api/v1/status", Some(&bearer)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["migration"], 20261215000000_i64);
}
