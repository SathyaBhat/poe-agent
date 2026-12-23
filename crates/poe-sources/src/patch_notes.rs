//! PoE 2 patch notes from the pathofexile2.com community posts API.
//!
//! The patch-notes page at <https://pathofexile2.com/community/patch-notes> is a
//! client-rendered app. It loads posts from an undocumented JSON endpoint:
//!
//! ```text
//! GET /internal-api/community/posts?limit=N&offset=0&sort=new&tags[]=patch-notes
//! ```
//!
//! Each list entry already includes the full post body as a ProseMirror document, so one
//! request per page of up to 40 posts is enough. Because the API is undocumented, parsing is
//! strict: any missing field or unexpected shape is an error, never a silent skip.

use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

/// Default API origin.
pub const DEFAULT_BASE_URL: &str = "https://pathofexile2.com";
/// Tag that marks a community post as patch notes.
pub const PATCH_NOTES_TAG: &str = "patch-notes";
/// Largest page size the site itself requests.
pub const MAX_LIMIT: u32 = 40;
/// Most posts one [`PatchNotesSource::latest`] call fetches, over several pages. Enough for the
/// whole history for years; the site had 20 patch-notes posts on 2026-12-20.
pub const MAX_POSTS: u32 = 1000;

const POSTS_PATH: &str = "/internal-api/community/posts";

/// One patch-notes or hotfix post.
#[derive(Debug, Clone, PartialEq)]
pub struct PatchPost {
    pub id: u64,
    pub title: String,
    pub created_at: DateTime<Utc>,
    /// Public page for the post.
    pub url: String,
    pub author: String,
    /// The post body as a ProseMirror document (`{"type":"doc","content":[...]}`).
    pub content: Value,
    /// SHA-256 of the title and canonicalised content, hex-encoded. Changes when GGG edits the post.
    pub content_hash: String,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("request to {url} failed: {source}")]
    Request {
        url: String,
        #[source]
        source: reqwest::Error,
    },
    #[error("{url} returned HTTP {status}")]
    Status {
        url: String,
        status: reqwest::StatusCode,
        /// Seconds from `Retry-After`, when the server sent one.
        retry_after: Option<u64>,
    },
    #[error("unexpected response shape from {url}: {reason}")]
    UnexpectedShape { url: String, reason: String },
}

pub type Result<T> = std::result::Result<T, Error>;

/// A source of patch-notes posts, newest first. `limit` can exceed one page.
///
/// Kept as a trait so the forum HTML (or anything else) can stand in if the JSON API changes.
pub trait PatchNotesSource {
    fn latest(&self, limit: u32) -> impl Future<Output = Result<Vec<PatchPost>>> + Send;
}

/// Client for the pathofexile2.com community posts API.
#[derive(Debug, Clone)]
pub struct Poe2CommunityClient {
    http: reqwest::Client,
    base_url: String,
}

impl Poe2CommunityClient {
    /// `user_agent` should identify the app and a contact, as GGG asks of API clients.
    pub fn new(user_agent: &str) -> Result<Self> {
        Self::with_base_url(user_agent, DEFAULT_BASE_URL)
    }

    /// Same as [`Self::new`] against another origin, for tests.
    pub fn with_base_url(user_agent: &str, base_url: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|source| Error::Request {
                url: base_url.to_owned(),
                source,
            })?;
        Ok(Self {
            http,
            base_url: base_url.trim_end_matches('/').to_owned(),
        })
    }
}

impl PatchNotesSource for Poe2CommunityClient {
    /// Pages through the list [`MAX_LIMIT`] posts at a time until it has `limit` posts or the
    /// site has no more.
    async fn latest(&self, limit: u32) -> Result<Vec<PatchPost>> {
        let limit = limit.clamp(1, MAX_POSTS);
        let mut posts: Vec<PatchPost> = Vec::new();
        while posts.len() < limit as usize {
            let want = (limit - posts.len() as u32).min(MAX_LIMIT);
            let page = self.page(want, posts.len() as u32).await?;
            let done = page.posts.len() < want as usize
                || page
                    .total
                    .is_some_and(|total| (posts.len() + page.posts.len()) as u64 >= total);
            // A post published between two requests shifts the next page by one; skip repeats.
            for post in page.posts {
                if !posts.iter().any(|p| p.id == post.id) {
                    posts.push(post);
                }
            }
            if done {
                break;
            }
        }
        posts.truncate(limit as usize);
        tracing::debug!(count = posts.len(), "fetched patch-notes posts");
        Ok(posts)
    }
}

#[derive(Debug)]
struct Page {
    posts: Vec<PatchPost>,
    total: Option<u64>,
}

impl Poe2CommunityClient {
    async fn page(&self, limit: u32, offset: u32) -> Result<Page> {
        let url = format!("{}{POSTS_PATH}", self.base_url);
        let limit = limit.clamp(1, MAX_LIMIT).to_string();
        let offset = offset.to_string();
        let resp = self
            .http
            .get(&url)
            .query(&[
                ("limit", limit.as_str()),
                ("offset", offset.as_str()),
                ("sort", "new"),
                ("tags[]", PATCH_NOTES_TAG),
            ])
            .header("Accept", "application/json")
            .send()
            .await
            .map_err(|source| Error::Request {
                url: url.clone(),
                source,
            })?;

        let status = resp.status();
        if !status.is_success() {
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse().ok());
            return Err(Error::Status {
                url,
                status,
                retry_after,
            });
        }

        let body = resp.bytes().await.map_err(|source| Error::Request {
            url: url.clone(),
            source,
        })?;
        parse_list(&body, &self.base_url).map_err(|reason| Error::UnexpectedShape {
            url: url.clone(),
            reason,
        })
    }
}

#[derive(Deserialize)]
struct ListResponse {
    data: Vec<RawPost>,
    meta: Meta,
}

#[derive(Deserialize)]
struct Meta {
    pagination: Pagination,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    count: u64,
    /// Posts across all pages.
    #[serde(default)]
    total: Option<u64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPost {
    id: u64,
    title: String,
    create_time: DateTime<Utc>,
    #[serde(rename = "type")]
    kind: String,
    tags: Vec<RawTag>,
    author: RawAuthor,
    content: Value,
}

#[derive(Deserialize)]
struct RawTag {
    id: String,
}

#[derive(Deserialize)]
struct RawAuthor {
    name: String,
}

/// Parses a list response body. Errors describe what didn't match.
fn parse_list(body: &[u8], base_url: &str) -> std::result::Result<Page, String> {
    let list: ListResponse = serde_json::from_slice(body).map_err(|e| e.to_string())?;
    if list.meta.pagination.count != list.data.len() as u64 {
        return Err(format!(
            "pagination count {} does not match {} posts",
            list.meta.pagination.count,
            list.data.len()
        ));
    }
    let total = list.meta.pagination.total;
    let posts = list
        .data
        .into_iter()
        .map(|raw| into_post(raw, base_url))
        .collect::<std::result::Result<_, _>>()?;
    Ok(Page { posts, total })
}

fn into_post(raw: RawPost, base_url: &str) -> std::result::Result<PatchPost, String> {
    let id = raw.id;
    if raw.kind != "patch_notes" {
        return Err(format!(
            "post {id} has type {:?}, expected \"patch_notes\"",
            raw.kind
        ));
    }
    if !raw.tags.iter().any(|t| t.id == PATCH_NOTES_TAG) {
        return Err(format!("post {id} is missing the {PATCH_NOTES_TAG:?} tag"));
    }
    match raw.content.get("type").and_then(Value::as_str) {
        Some("doc") => {}
        other => {
            return Err(format!(
                "post {id} content type is {other:?}, expected \"doc\""
            ));
        }
    }
    if !raw.content.get("content").is_some_and(Value::is_array) {
        return Err(format!("post {id} content has no node array"));
    }
    let content_hash = content_hash(&raw.title, &raw.content);
    Ok(PatchPost {
        id,
        url: format!("{base_url}/community/post/{id}"),
        title: raw.title,
        created_at: raw.create_time,
        author: raw.author.name,
        content: raw.content,
        content_hash,
    })
}

/// Hashes the title and content with object keys sorted, so key order in the response doesn't matter.
pub fn content_hash(title: &str, content: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(title.as_bytes());
    hasher.update([0]);
    hash_value(&mut hasher, content);
    hex::encode(hasher.finalize())
}

fn hash_value(h: &mut Sha256, v: &Value) {
    match v {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            h.update(b"{");
            for k in keys {
                h.update(serde_json::to_string(k).unwrap_or_default().as_bytes());
                h.update(b":");
                hash_value(h, &map[k]);
                h.update(b",");
            }
            h.update(b"}");
        }
        Value::Array(items) => {
            h.update(b"[");
            for item in items {
                hash_value(h, item);
                h.update(b",");
            }
            h.update(b"]");
        }
        scalar => h.update(scalar.to_string().as_bytes()),
    }
}

/// Whether a fetched post needs processing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PostStatus {
    New,
    /// Seen before, but GGG edited it since.
    Changed,
    Unchanged,
}

/// Compares fetched posts against known `post id → content hash` pairs.
pub fn classify<'a>(
    posts: &'a [PatchPost],
    known: &HashMap<u64, String>,
) -> Vec<(&'a PatchPost, PostStatus)> {
    posts
        .iter()
        .map(|p| {
            let status = match known.get(&p.id) {
                None => PostStatus::New,
                Some(hash) if *hash == p.content_hash => PostStatus::Unchanged,
                Some(_) => PostStatus::Changed,
            };
            (p, status)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn hash_ignores_key_order() {
        let a = json!({"type": "doc", "content": [{"text": "x", "type": "text"}]});
        let b = json!({"content": [{"type": "text", "text": "x"}], "type": "doc"});
        assert_eq!(content_hash("t", &a), content_hash("t", &b));
    }

    #[test]
    fn hash_changes_with_title_or_content() {
        let doc = json!({"type": "doc", "content": []});
        let edited = json!({"type": "doc", "content": [{"type": "paragraph"}]});
        assert_ne!(content_hash("a", &doc), content_hash("b", &doc));
        assert_ne!(content_hash("a", &doc), content_hash("a", &edited));
    }

    fn body(post: Value) -> Vec<u8> {
        serde_json::to_vec(&json!({"data": [post], "meta": {"pagination": {"count": 1}}})).unwrap()
    }

    fn valid_post() -> Value {
        json!({
            "id": 1, "title": "t", "createTime": "2026-12-13T03:16:09+00:00", "type": "patch_notes",
            "tags": [{"id": "patch-notes"}], "author": {"name": "a"},
            "content": {"type": "doc", "content": []}
        })
    }

    #[test]
    fn rejects_unexpected_shapes() {
        assert!(parse_list(&body(valid_post()), "https://x").is_ok());

        let mut p = valid_post();
        p["type"] = json!("news");
        assert!(
            parse_list(&body(p), "https://x")
                .unwrap_err()
                .contains("type")
        );

        let mut p = valid_post();
        p["tags"] = json!([{"id": "announcement"}]);
        assert!(
            parse_list(&body(p), "https://x")
                .unwrap_err()
                .contains("tag")
        );

        let mut p = valid_post();
        p["content"] = json!("<p>html</p>");
        assert!(
            parse_list(&body(p), "https://x")
                .unwrap_err()
                .contains("content")
        );

        let mut p = valid_post();
        p.as_object_mut().unwrap().remove("createTime");
        assert!(parse_list(&body(p), "https://x").is_err());

        assert!(parse_list(br#"{"data": []}"#, "https://x").is_err());
    }
}
