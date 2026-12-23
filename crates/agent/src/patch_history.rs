//! Agent tools over the stored patch-notes history, so the model can answer "what changed in the
//! last patch?" or "when was Comet buffed?" from the patch notes instead of from memory.
//!
//! The history lives on the patch-notes server. [`PatchHistory`] is how the tools reach it, so
//! this crate doesn't depend on the desktop's server client.

use std::sync::Arc;

use async_trait::async_trait;
use poe_core::patch::Direction;
use serde::Serialize;
use serde_json::Value;
use strands::{ToolError, tools};

use crate::patch_summary::Area;

/// Most posts `list_patches` returns.
const MAX_POSTS: u32 = 100;
/// Most lines `search_patch_notes` returns.
const MAX_LINES: u32 = 200;
const DEFAULT_LINES: u32 = 40;

/// A search of the stored change lines. Every set field must match.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct LineSearch {
    /// Words that must all appear in the line, its headings, entities or summary.
    pub text: Option<String>,
    pub post_id: Option<i64>,
    /// A `Direction` name such as `buff`.
    pub direction: Option<String>,
    /// An `Area` name such as `skills`.
    pub area: Option<String>,
    /// RFC 3339 timestamp: only posts from then on.
    pub since: Option<String>,
    pub limit: u32,
}

/// Where the patch-notes history comes from. Errors are messages for the model.
#[async_trait]
pub trait PatchHistory: Send + Sync {
    /// Posts newest first, as the server's `GET /api/v1/patches` returns them.
    async fn posts(&self, limit: u32) -> Result<Value, String>;
    /// Matching change lines, newest post first, as `GET /api/v1/patches/lines` returns them.
    async fn lines(&self, search: &LineSearch) -> Result<Value, String>;
}

/// The patch-history tools on a [`PatchHistory`].
pub struct PatchTools {
    history: Arc<dyn PatchHistory>,
}

impl PatchTools {
    pub fn new(history: Arc<dyn PatchHistory>) -> Self {
        Self { history }
    }
}

#[tools]
impl PatchTools {
    /// Lists Path of Exile 2 patch-notes and hotfix posts, newest first, with each post's id,
    /// title, date and number of changes. Use it to find out what the latest patch is, when a
    /// patch came out, or which post id to pass to search_patch_notes.
    #[tool]
    pub async fn list_patches(
        &self,
        /// How many posts, newest first. Defaults to 20.
        limit: Option<u32>,
    ) -> Result<Value, ToolError> {
        let limit = limit.unwrap_or(20).clamp(1, MAX_POSTS);
        self.history.posts(limit).await.map_err(ToolError::msg)
    }

    /// Searches every change line of every stored Path of Exile 2 patch-notes and hotfix post.
    /// Each result has the post's title and date, the line as GGG wrote it, its section headings,
    /// and, when classified, the entities it names, whether it is a buff or nerf, and a summary.
    /// Use it for questions about patch history, such as "when was Comet buffed?", "what changed
    /// for the Lich?" or "what did the last hotfix fix?", and answer from the lines it returns,
    /// citing the post and date. Search for a gem, item or mechanic by its in-game name; words
    /// match anywhere in the line, its headings or its summary. Combine filters to narrow a broad
    /// search. Lines from very large posts may be unclassified, with no direction: read their text.
    #[tool]
    pub async fn search_patch_notes(
        &self,
        /// Words that must all appear, such as "Comet" or "Lich energy shield". Leave out to list
        /// the lines that match the other filters.
        query: Option<String>,
        /// Only changes in this direction.
        direction: Option<Direction>,
        /// Only changes in this area.
        area: Option<Area>,
        /// Only lines from this post, by its id from list_patches.
        post_id: Option<i64>,
        /// Only posts from this date on, as YYYY-MM-DD.
        since: Option<String>,
        /// Most lines to return. Defaults to 40, at most 200.
        limit: Option<u32>,
    ) -> Result<Value, ToolError> {
        let search = line_search(query, direction, area, post_id, since, limit)?;
        self.history.lines(&search).await.map_err(ToolError::msg)
    }
}

fn line_search(
    query: Option<String>,
    direction: Option<Direction>,
    area: Option<Area>,
    post_id: Option<i64>,
    since: Option<String>,
    limit: Option<u32>,
) -> Result<LineSearch, ToolError> {
    let text = query.map(|q| q.trim().to_owned()).filter(|q| !q.is_empty());
    if text.as_ref().is_some_and(|q| q.chars().count() > 200) {
        return Err(ToolError::msg("query must be at most 200 characters"));
    }
    let since = since
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .map(|s| {
            chrono::NaiveDate::parse_from_str(&s, "%Y-%m-%d")
                .map(|date| format!("{date}T00:00:00Z"))
                .map_err(|_| ToolError::msg(format!("since must be YYYY-MM-DD, got {s:?}")))
        })
        .transpose()?;
    Ok(LineSearch {
        text,
        post_id,
        direction: direction.map(|d| name_of(&d)),
        area: area.map(|a| name_of(&a)),
        since,
        limit: limit.unwrap_or(DEFAULT_LINES).clamp(1, MAX_LINES),
    })
}

fn name_of(value: &impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(name)) => name,
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use serde_json::json;

    use super::*;

    #[test]
    fn builds_a_search_from_tool_input() {
        let search = line_search(
            Some("  Comet ".into()),
            Some(Direction::Nerf),
            Some(Area::PassiveTree),
            Some(7),
            Some("2026-12-14".into()),
            Some(5000),
        )
        .unwrap();
        assert_eq!(
            search,
            LineSearch {
                text: Some("Comet".into()),
                post_id: Some(7),
                direction: Some("nerf".into()),
                area: Some("passive_tree".into()),
                since: Some("2026-12-14T00:00:00Z".into()),
                limit: MAX_LINES,
            }
        );
        let empty = line_search(Some(" ".into()), None, None, None, None, None).unwrap();
        assert_eq!(empty.text, None);
        assert_eq!(empty.limit, DEFAULT_LINES);
        assert!(line_search(None, None, None, None, Some("last week".into()), None).is_err());
    }

    struct Recorded(Mutex<Vec<LineSearch>>);

    #[async_trait]
    impl PatchHistory for Recorded {
        async fn posts(&self, limit: u32) -> Result<Value, String> {
            Ok(json!({ "posts": [], "limit": limit }))
        }
        async fn lines(&self, search: &LineSearch) -> Result<Value, String> {
            self.0.lock().unwrap().push(search.clone());
            Err("no patch server is connected".into())
        }
    }

    #[tokio::test]
    async fn tools_pass_the_search_through_and_report_errors() {
        let history = Arc::new(Recorded(Mutex::new(Vec::new())));
        let tools = Arc::new(PatchTools::new(history.clone()));
        let posts = tools.list_patches(Some(500)).await.unwrap();
        assert_eq!(posts["limit"], MAX_POSTS);
        let error = tools
            .search_patch_notes(
                Some("Comet".into()),
                Some(Direction::Buff),
                None,
                None,
                None,
                None,
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("no patch server"), "{error}");
        assert_eq!(
            history.0.lock().unwrap()[0].direction.as_deref(),
            Some("buff")
        );
    }
}
