//! MCP endpoint at `/mcp` (streamable HTTP, no auth) exposing the read-only patch API as tools.
//!
//! Tools: `get_status`, `list_patches`, `get_patch`, `list_patch_runs`, `search_patch_lines` and `run_patches`.
//! `run_patches` spends model calls on new or changed posts. The endpoint has no auth, so it
//! relies on the network path (tailnet only) for access control.

use std::sync::Arc;

use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, ContentBlock, ErrorData};
use rmcp::transport::streamable_http_server::session::never::NeverSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use rmcp::{schemars, tool, tool_router};
use serde::{Deserialize, Serialize};

use crate::patches::{PipelineError, Trigger};
use crate::{AppState, DEFAULT_LIST_LIMIT, MAX_LIST_LIMIT, patches};

#[derive(Deserialize, schemars::JsonSchema)]
struct LimitParams {
    /// How many items to return (default 20, max 100).
    limit: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct RunParams {
    /// How many of the latest posts to fetch (default 10, max 40).
    limit: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct SearchParams {
    /// Words that must all appear (case-insensitive) in the line, its headings, parent
    /// bullets, entities or summary, e.g. "Comet".
    q: Option<String>,
    /// Only lines from this post id.
    post_id: Option<i64>,
    /// Lowercase direction, e.g. "buff", "nerf".
    direction: Option<String>,
    /// Lowercase area, e.g. "skills", "supports", "items", "mechanics".
    area: Option<String>,
    /// Only lines from posts created at or after this RFC 3339 time.
    since: Option<chrono::DateTime<chrono::Utc>>,
    /// How many lines to return (default 50, max 200).
    limit: Option<i64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
struct PostParams {
    /// Post id, as listed by `list_patches`.
    id: i64,
}

#[derive(Clone)]
pub struct PatchTools {
    state: AppState,
}

fn json_result<T: Serialize>(value: &T) -> Result<CallToolResult, ErrorData> {
    let text = serde_json::to_string_pretty(value)
        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
    Ok(CallToolResult::success(vec![ContentBlock::text(text)]))
}

fn db_error(context: &str, error: &sqlx::Error) -> ErrorData {
    tracing::error!(%error, "{context}");
    ErrorData::internal_error(context.to_owned(), None)
}

fn clamp(limit: Option<i64>) -> i64 {
    limit.unwrap_or(DEFAULT_LIST_LIMIT).clamp(1, MAX_LIST_LIMIT)
}

#[tool_router(server_handler)]
impl PatchTools {
    #[tool(description = "Server version and latest applied database migration")]
    async fn get_status(&self) -> Result<CallToolResult, ErrorData> {
        json_result(
            &crate::server_status(&self.state.pool)
                .await
                .map_err(|e| db_error("status query failed", &e))?,
        )
    }

    #[tool(description = "List stored Path of Exile 2 patch-note posts, newest first")]
    async fn list_patches(
        &self,
        Parameters(LimitParams { limit }): Parameters<LimitParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let posts = patches::list_posts(&self.state.pool, clamp(limit))
            .await
            .map_err(|e| db_error("listing patch posts failed", &e))?;
        json_result(&serde_json::json!({ "posts": posts }))
    }

    #[tool(
        description = "One patch post with its change summary (areas, buffs, nerfs, reworks, fixes) and parse report"
    )]
    async fn get_patch(
        &self,
        Parameters(PostParams { id }): Parameters<PostParams>,
    ) -> Result<CallToolResult, ErrorData> {
        match patches::get_post(&self.state.pool, id)
            .await
            .map_err(|e| db_error("reading a patch post failed", &e))?
        {
            Some(post) => json_result(&post),
            None => Err(ErrorData::invalid_params("no such post", None)),
        }
    }

    #[tool(description = "Recent scheduled and manual patch pipeline runs, newest first")]
    async fn list_patch_runs(
        &self,
        Parameters(LimitParams { limit }): Parameters<LimitParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let runs = patches::list_runs(&self.state.pool, clamp(limit))
            .await
            .map_err(|e| db_error("listing patch runs failed", &e))?;
        json_result(&serde_json::json!({ "runs": runs }))
    }

    #[tool(
        description = "Search change lines across every stored patch post, newest post first. Use it for questions like \"when was Comet buffed?\""
    )]
    async fn search_patch_lines(
        &self,
        Parameters(p): Parameters<SearchParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let query = crate::line_query(p.q, p.post_id, p.direction, p.area, p.since, p.limit)
            .map_err(|message| ErrorData::invalid_params(message, None))?;
        let lines = patches::search_lines(&self.state.pool, &query)
            .await
            .map_err(|e| db_error("searching patch lines failed", &e))?;
        json_result(&serde_json::json!({ "lines": lines }))
    }

    #[tool(
        description = "Fetch the latest patch posts now and process new or changed ones (calls the model). Returns the run report, or an error if a run is already in progress"
    )]
    async fn run_patches(
        &self,
        Parameters(RunParams { limit }): Parameters<RunParams>,
    ) -> Result<CallToolResult, ErrorData> {
        let limit = limit.map(|l| {
            u32::try_from(l.clamp(1, i64::from(poe_sources::patch_notes::MAX_LIMIT))).unwrap_or(1)
        });
        let tool_error =
            |message: String| Ok(CallToolResult::error(vec![ContentBlock::text(message)]));
        match self
            .state
            .patches
            .run(&self.state.pool, Trigger::Manual, limit)
            .await
        {
            None => tool_error("a patch run is already in progress".to_owned()),
            Some(Ok(report)) => json_result(&report),
            Some(Err(error @ PipelineError::Fetch(_))) => {
                tracing::error!(%error, "patch run failed");
                tool_error(error.to_string())
            }
            Some(Err(error)) => {
                tracing::error!(%error, "patch run failed");
                tool_error("patch run failed".to_owned())
            }
        }
    }
}

/// The `/mcp` service. Stateless with JSON responses. Host validation is off because the
/// server is reached under other hostnames (Traefik, tailnet) and the tools are read-only.
pub fn service(state: AppState) -> StreamableHttpService<PatchTools, NeverSessionManager> {
    let config = StreamableHttpServerConfig::default()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .disable_allowed_hosts();
    StreamableHttpService::new(
        move || {
            Ok(PatchTools {
                state: state.clone(),
            })
        },
        Arc::new(NeverSessionManager::default()),
        config,
    )
}
