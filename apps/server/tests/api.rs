//! Router tests. The default tests need no database: auth is checked before any handler runs,
//! and `/health` must answer 503 when Postgres is unreachable. The ignored tests run against a
//! real, empty Postgres, with the 1.0.0 hotfix posts as the source and a stub classifier:
//!
//! ```text
//! DATABASE_URL=postgres://... cargo test -p poe-agent-server --test api -- --ignored --test-threads 1
//! ```

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agent::patch_extract::{ChangeClassifier, ClassifiedBatch, LineClassification, LineInput};
use agent::{AgentError, TokenUsage};
use async_trait::async_trait;
use poe_core::patch::{ChangeKind, Direction};
use poe_sources::patch_notes::{PatchNotesSource, PatchPost, content_hash};
use std::sync::Mutex;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use http_body_util::BodyExt;
use poe_agent_server::auth::ApiToken;
use poe_agent_server::patches::RunOptions;
use poe_agent_server::{AppState, MIGRATOR, Pipeline, router};
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

const TOKEN: &str = "test-token-0123456789abcdef0123456789";
const HOTFIXES: &str = include_str!("../../../crates/agent/tests/fixtures/hotfixes_1_0_0.json");

/// The eight 1.0.0 hotfix posts, recorded 2026-12-14, newest first. Titles can be edited to
/// simulate GGG changing a post.
#[derive(Clone)]
struct FixtureSource {
    posts: Arc<Mutex<Vec<PatchPost>>>,
}

impl FixtureSource {
    fn new() -> Self {
        let raw: Vec<serde_json::Value> = serde_json::from_str(HOTFIXES).unwrap();
        let posts = raw
            .into_iter()
            .map(|p| {
                let id = p["id"].as_u64().unwrap();
                let title = p["title"].as_str().unwrap().to_owned();
                let content = p["content"].clone();
                PatchPost {
                    id,
                    content_hash: content_hash(&title, &content),
                    url: format!("https://pathofexile2.com/community/post/{id}"),
                    created_at: p["createTime"].as_str().unwrap().parse().unwrap(),
                    author: "fixture".to_owned(),
                    title,
                    content,
                }
            })
            .collect();
        Self {
            posts: Arc::new(Mutex::new(posts)),
        }
    }

    fn edit_title(&self, id: u64, title: &str) {
        let mut posts = self.posts.lock().unwrap();
        let post = posts.iter_mut().find(|p| p.id == id).unwrap();
        post.title = title.to_owned();
        post.content_hash = content_hash(&post.title, &post.content);
    }
}

impl PatchNotesSource for FixtureSource {
    async fn latest(&self, limit: u32) -> poe_sources::patch_notes::Result<Vec<PatchPost>> {
        let posts = self.posts.lock().unwrap();
        Ok(posts.iter().take(limit as usize).cloned().collect())
    }
}

/// Classifies every line as a fixed bug, and counts model calls. Lines whose text contains
/// `skip` (when set) are left out of the output.
#[derive(Default)]
struct CountingStub {
    calls: AtomicUsize,
    skip: Mutex<Option<String>>,
}

#[async_trait]
impl ChangeClassifier for CountingStub {
    async fn classify(
        &self,
        lines: &[LineInput],
    ) -> Result<(ClassifiedBatch, TokenUsage), AgentError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let skip = self.skip.lock().unwrap().clone();
        let lines = lines
            .iter()
            .filter(|line| {
                skip.as_ref()
                    .is_none_or(|s| !line.text.contains(s.as_str()))
            })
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

fn app_with(pool: sqlx::PgPool, source: FixtureSource, stub: Arc<CountingStub>) -> Router {
    let pipeline = Pipeline::new(source, stub, RunOptions::default());
    router(
        AppState {
            pool,
            patches: Arc::new(pipeline),
        },
        ApiToken::new(TOKEN),
    )
}

/// A pool that never connects: port 1 on localhost refuses at once.
fn unreachable_app() -> Router {
    let pool = PgPoolOptions::new()
        .acquire_timeout(Duration::from_secs(2))
        .connect_lazy("postgres://poe:poe@127.0.0.1:1/poe")
        .unwrap();
    app_with(
        pool,
        FixtureSource::new(),
        Arc::new(CountingStub::default()),
    )
}

async fn send(app: Router, path: &str, auth: Option<&str>) -> (StatusCode, serde_json::Value) {
    request(app, "GET", path, auth).await
}

async fn request(
    app: Router,
    method: &str,
    path: &str,
    auth: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut request = Request::builder().method(method).uri(path);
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
    for (method, path) in [
        ("GET", "/api/v1/status"),
        ("GET", "/api/v1/patches"),
        ("GET", "/api/v1/patches/2591"),
        ("POST", "/api/v1/patches/run"),
    ] {
        for auth in [
            None,
            Some("Bearer wrong"),
            Some(&*format!("Bearer {TOKEN}x")),
            Some(&*format!("Basic {TOKEN}")),
            Some(TOKEN),
        ] {
            let (status, _) = request(unreachable_app(), method, path, auth).await;
            assert_eq!(
                status,
                StatusCode::UNAUTHORIZED,
                "{method} {path} with {auth:?}"
            );
        }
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
    let app = app_with(
        pool,
        FixtureSource::new(),
        Arc::new(CountingStub::default()),
    );

    let (status, body) = send(app.clone(), "/health", None).await;
    assert_eq!(
        (status, body["status"].as_str()),
        (StatusCode::OK, Some("ok"))
    );

    let bearer = format!("Bearer {TOKEN}");
    let (status, body) = send(app, "/api/v1/status", Some(&bearer)).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["migration"], 20261220000000_i64);
}

/// Line counts of the eight hotfix posts, newest first, as the splitter reads them.
const HOTFIX_LINES: [(i64, i64); 8] = [
    (6360, 2),
    (4505, 4),
    (4349, 4),
    (2941, 2),
    (2895, 7),
    (2591, 8),
    (2301, 4),
    (1956, 2),
];

#[tokio::test]
#[ignore = "needs DATABASE_URL pointing at an empty Postgres"]
async fn live_patch_run_stores_lists_and_skips_unchanged_posts() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = PgPoolOptions::new().connect(&url).await.unwrap();
    MIGRATOR.run(&pool).await.unwrap();
    sqlx::query("TRUNCATE patch_posts, patch_runs, patch_notifications, patch_lines")
        .execute(&pool)
        .await
        .unwrap();
    let source = FixtureSource::new();
    let stub = Arc::new(CountingStub::default());
    let app = app_with(pool, source.clone(), stub.clone());
    let bearer = format!("Bearer {TOKEN}");
    let auth = Some(bearer.as_str());

    // First run: every post is new and gets extracted.
    let (status, report) = request(app.clone(), "POST", "/api/v1/patches/run", auth).await;
    assert_eq!(status, StatusCode::OK, "{report}");
    assert_eq!(report["fetched"], 8);
    assert_eq!(report["processed"].as_array().unwrap().len(), 8);
    assert_eq!(report["unchanged"], 0);
    assert_eq!(report["notifications"], 8);
    let first_calls = stub.calls.load(Ordering::SeqCst);
    assert_eq!(first_calls, 8, "one batch per post");

    // The list is newest first, and every summary covers every line.
    let (status, list) = send(app.clone(), "/api/v1/patches", auth).await;
    assert_eq!(status, StatusCode::OK);
    let posts = list["posts"].as_array().unwrap();
    let ids: Vec<i64> = posts.iter().map(|p| p["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, HOTFIX_LINES.map(|(id, _)| id));
    for (post, (_, lines)) in posts.iter().zip(HOTFIX_LINES) {
        assert_eq!(post["line_count"], lines, "{post}");
        assert_eq!(post["change_count"], lines, "{post}");
        assert_eq!(post["complete"], true, "{post}");
    }

    let (status, detail) = send(app.clone(), "/api/v1/patches/2591", auth).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(detail["title"], "1.0.0 Hotfix 3");
    let coverage = detail["summary"]["coverage"].as_array().unwrap();
    assert!(!coverage.is_empty());
    assert!(
        coverage
            .iter()
            .all(|s| s["summarised"] == s["change_lines"])
    );
    let markdown = detail["summary_markdown"].as_str().unwrap();
    assert!(markdown.starts_with("# 1.0.0 Hotfix 3\n"));
    assert!(markdown.contains("[L7]"));
    let (status, _) = send(app.clone(), "/api/v1/patches/1", auth).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Every line of every post is searchable, with its classification.
    assert_eq!(report["indexed"], 8);
    let (status, body) = send(app.clone(), "/api/v1/patches/lines?limit=200", auth).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let lines = body["lines"].as_array().unwrap();
    assert_eq!(
        lines.len() as i64,
        HOTFIX_LINES.iter().map(|(_, n)| n).sum::<i64>()
    );
    assert_eq!(lines[0]["post_id"], 6360, "newest post first");
    assert_eq!(lines[0]["line"], 0);
    assert_eq!(lines[0]["post_title"], "1.0.0 Hotfix 8");
    assert_eq!(lines[0]["direction"], "buff");
    assert_eq!(lines[0]["area"], "bug_fixes");
    let word = lines[5]["raw_line"]
        .as_str()
        .unwrap()
        .split_whitespace()
        .max_by_key(|w| w.len())
        .unwrap()
        .to_uppercase();
    let (_, body) = send(
        app.clone(),
        &format!("/api/v1/patches/lines?q={word}"),
        auth,
    )
    .await;
    let hits = body["lines"].as_array().unwrap();
    assert!(!hits.is_empty(), "case-insensitive search for {word}");
    assert!(
        hits.iter()
            .all(|h| { h.to_string().to_lowercase().contains(&word.to_lowercase()) })
    );
    let (_, body) = send(
        app.clone(),
        "/api/v1/patches/lines?post_id=2591&direction=buff&since=2026-01-01T00:00:00Z",
        auth,
    )
    .await;
    assert_eq!(body["lines"].as_array().unwrap().len(), 8);
    let (_, body) = send(app.clone(), "/api/v1/patches/lines?direction=nerf", auth).await;
    assert!(body["lines"].as_array().unwrap().is_empty());
    let (_, body) = send(app.clone(), "/api/v1/patches/lines?q=100%25", auth).await;
    assert!(body["lines"].is_array(), "a % is matched literally");
    let (status, _) = send(app.clone(), "/api/v1/patches/lines?area=drop%20table", auth).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    // Second run: nothing changed, so no model calls.
    let (status, report) = request(app.clone(), "POST", "/api/v1/patches/run", auth).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(report["unchanged"], 8);
    assert_eq!(report["model_calls"], 0);
    assert_eq!(report["notifications"], 0);
    assert_eq!(report["indexed"], 0, "unchanged posts aren't reindexed");
    assert_eq!(stub.calls.load(Ordering::SeqCst), first_calls);

    // An edited post is processed again, and only that one.
    source.edit_title(2591, "1.0.0 Hotfix 3 (edited)");
    let (_, report) = request(app.clone(), "POST", "/api/v1/patches/run", auth).await;
    assert_eq!(report["unchanged"], 7);
    assert_eq!(report["processed"][0]["id"], 2591);
    assert_eq!(
        report["notifications"], 1,
        "an edited post is a new version"
    );
    assert_eq!(report["indexed"], 1);
    let (_, detail) = send(app.clone(), "/api/v1/patches/2591", auth).await;
    assert_eq!(detail["title"], "1.0.0 Hotfix 3 (edited)");
    let (_, body) = send(app.clone(), "/api/v1/patches/lines?post_id=2591", auth).await;
    assert_eq!(body["lines"][0]["post_title"], "1.0.0 Hotfix 3 (edited)");

    // A post left incomplete is retried on the next run until it is complete.
    source.edit_title(2591, "1.0.0 Hotfix 3");
    let (_, detail) = send(app.clone(), "/api/v1/patches/2591", auth).await;
    let first_line = detail["summary"]["areas"][0]["groups"]
        .as_object()
        .unwrap()
        .values()
        .next()
        .unwrap()[0]["raw_line"]
        .as_str()
        .unwrap()
        .to_owned();
    *stub.skip.lock().unwrap() = Some(first_line);
    let (_, report) = request(app.clone(), "POST", "/api/v1/patches/run", auth).await;
    assert_eq!(report["processed"][0]["complete"], false);
    assert_eq!(
        report["notifications"], 0,
        "incomplete summaries aren't notified"
    );
    *stub.skip.lock().unwrap() = None;
    let (_, report) = request(app.clone(), "POST", "/api/v1/patches/run", auth).await;
    assert_eq!(report["processed"].as_array().unwrap().len(), 1);
    assert_eq!(report["processed"][0]["complete"], true);
    assert_eq!(
        report["notifications"], 0,
        "the original version was already notified"
    );
    let (_, report) = request(app.clone(), "POST", "/api/v1/patches/run", auth).await;
    assert_eq!(report["model_calls"], 0);

    let (status, runs) = send(app, "/api/v1/patches/runs", auth).await;
    assert_eq!(status, StatusCode::OK);
    let runs = runs["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 6);
    assert!(
        runs.iter()
            .all(|r| r["trigger"] == "manual" && r["error"].is_null())
    );
    let queued: i64 = runs
        .iter()
        .map(|r| r["notifications"].as_i64().unwrap())
        .sum();
    assert_eq!(queued, 9, "8 posts plus the edited version of one");
}

#[tokio::test]
#[ignore = "needs DATABASE_URL pointing at an empty Postgres"]
async fn live_scheduler_and_manual_runs_queue_each_post_once() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = PgPoolOptions::new().connect(&url).await.unwrap();
    MIGRATOR.run(&pool).await.unwrap();
    sqlx::query("TRUNCATE patch_posts, patch_runs, patch_notifications, patch_lines")
        .execute(&pool)
        .await
        .unwrap();
    let stub = Arc::new(CountingStub::default());
    let runner: Arc<dyn poe_agent_server::PatchRunner> = Arc::new(Pipeline::new(
        FixtureSource::new(),
        stub.clone(),
        RunOptions::default(),
    ));

    use poe_agent_server::scheduler::{CHECK_INTERVAL, tick};

    // First tick: no scheduled run yet, so one runs now.
    assert_eq!(
        tick(&pool, runner.as_ref(), CHECK_INTERVAL).await,
        Duration::ZERO
    );
    // Next tick: not due for another full interval.
    let wait = tick(&pool, runner.as_ref(), CHECK_INTERVAL).await;
    assert!(wait > CHECK_INTERVAL - Duration::from_secs(60), "{wait:?}");

    let manual = runner
        .run(&pool, poe_agent_server::patches::Trigger::Manual, None)
        .await
        .expect("no run in progress")
        .unwrap();
    assert_eq!(manual.unchanged, 8);
    // A manual run doesn't move the schedule.
    let wait = tick(&pool, runner.as_ref(), CHECK_INTERVAL).await;
    assert!(wait > CHECK_INTERVAL - Duration::from_secs(60), "{wait:?}");

    // An interval later, the second scheduled run is due.
    sqlx::query("UPDATE patch_runs SET started_at = started_at - interval '7 hours'")
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        tick(&pool, runner.as_ref(), CHECK_INTERVAL).await,
        Duration::ZERO
    );

    let runs: Vec<(String, i64)> = sqlx::query_as(
        "SELECT trigger, (SELECT count(*) FROM patch_notifications n WHERE n.run_id = r.id) \
         FROM patch_runs r ORDER BY id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    let triggers: Vec<&str> = runs.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(triggers, ["scheduled", "manual", "scheduled"]);
    assert_eq!(runs.iter().map(|(_, n)| n).sum::<i64>(), 8);
    let duplicates: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT post_id FROM patch_notifications \
         GROUP BY post_id HAVING count(*) > 1) d",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(duplicates, 0);
    assert_eq!(stub.calls.load(Ordering::SeqCst), 8);
}

#[tokio::test]
#[ignore = "needs DATABASE_URL pointing at an empty Postgres"]
async fn live_posts_over_the_line_limit_are_searchable_by_raw_line() {
    let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
    let pool = PgPoolOptions::new().connect(&url).await.unwrap();
    MIGRATOR.run(&pool).await.unwrap();
    sqlx::query("TRUNCATE patch_posts, patch_runs, patch_notifications, patch_lines")
        .execute(&pool)
        .await
        .unwrap();
    let options = RunOptions {
        max_lines: 4,
        ..RunOptions::default()
    };
    let pipeline = Pipeline::new(
        FixtureSource::new(),
        Arc::new(CountingStub::default()),
        options,
    );
    let app = router(
        AppState {
            pool,
            patches: Arc::new(pipeline),
        },
        ApiToken::new(TOKEN),
    );
    let bearer = format!("Bearer {TOKEN}");
    let auth = Some(bearer.as_str());

    let (_, report) = request(app.clone(), "POST", "/api/v1/patches/run", auth).await;
    assert_eq!(report["skipped"].as_array().unwrap().len(), 2, "{report}");
    assert_eq!(report["indexed"], 8);

    // 2591 has 8 lines, over the limit: listed by raw line, unclassified.
    let (_, body) = send(app, "/api/v1/patches/lines?post_id=2591", auth).await;
    let lines = body["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 8);
    assert!(lines.iter().all(|l| l["direction"].is_null()
        && l["summary"].is_null()
        && !l["raw_line"].as_str().unwrap().is_empty()));
}

/// POSTs one JSON-RPC message to `/mcp` with no Authorization header.
async fn mcp(app: Router, message: serde_json::Value) -> (StatusCode, String) {
    let request = Request::builder()
        .method("POST")
        .uri("/mcp")
        .header(header::HOST, "localhost")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ACCEPT, "application/json, text/event-stream")
        .body(Body::from(message.to_string()))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

#[tokio::test]
async fn mcp_lists_the_patch_tools_without_auth() {
    let (status, body) = mcp(
        unreachable_app(),
        serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    for tool in [
        "get_status",
        "list_patches",
        "get_patch",
        "list_patch_runs",
        "search_patch_lines",
        "run_patches",
    ] {
        assert!(body.contains(tool), "missing {tool}: {body}");
    }
}
