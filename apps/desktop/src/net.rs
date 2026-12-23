//! Client for the patch-notes server (`/api/v1`, bearer token). The address and token come from
//! the settings page (see `settings`).
//!
//! reqwest needs a tokio runtime and GPUI's executor isn't one, so requests run on a small
//! runtime thread and the UI awaits the join handle.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use agent::patch_history::{LineSearch, PatchHistory};
use serde::de::DeserializeOwned;
use tokio::runtime::Handle;
use tokio::task::JoinSet;

use crate::data::patches::{Entry, PostDetail, PostList, RunReport};

const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
const READ_TIMEOUT: Duration = Duration::from_secs(30);
/// A run can call the model for every new post.
const RUN_TIMEOUT: Duration = Duration::from_secs(300);
/// Posts shown in the feed.
const FEED_LIMIT: u32 = 20;

/// Starts the runtime thread and returns a handle on it.
pub fn start_runtime() -> Handle {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("net".into())
        .spawn(move || {
            let runtime = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("build the network runtime");
            let _ = tx.send(runtime.handle().clone());
            runtime.block_on(std::future::pending::<()>());
        })
        .expect("spawn the network thread");
    rx.recv().expect("receive the network runtime handle")
}

#[derive(Clone)]
pub struct Server {
    http: reqwest::Client,
    base: String,
    token: String,
    runtime: Handle,
}

impl Server {
    pub fn new(base: &str, token: String, runtime: Handle) -> Result<Self, String> {
        let http = reqwest::Client::builder()
            .user_agent(concat!("poe-agent-desktop/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            http,
            base: base.trim().trim_end_matches('/').to_owned(),
            token,
            runtime,
        })
    }

    pub fn host(&self) -> &str {
        self.base
            .split("://")
            .last()
            .unwrap_or(&self.base)
            .split('/')
            .next()
            .unwrap_or_default()
    }

    /// Confirms the address and token work. Returns the server's version.
    pub async fn check(&self) -> Result<String, String> {
        #[derive(serde::Deserialize)]
        struct Status {
            version: String,
        }
        let this = self.clone();
        let status: Status = self
            .runtime
            .spawn(async move { this.get("/status", CHECK_TIMEOUT).await })
            .await
            .map_err(|e| e.to_string())??;
        Ok(status.version)
    }

    /// Recent posts with their summaries, newest first. A post whose summary fails to load is
    /// listed without one.
    pub async fn load_feed(&self) -> Result<Vec<Entry>, String> {
        let this = self.clone();
        self.runtime
            .spawn(async move {
                let list: PostList = this
                    .get(&format!("/patches?limit={FEED_LIMIT}"), READ_TIMEOUT)
                    .await?;
                let mut details = JoinSet::new();
                for (index, post) in list.posts.iter().enumerate() {
                    if post.processed_at.is_none() || post.skipped_reason.is_some() {
                        continue;
                    }
                    let client = this.clone();
                    let id = post.id;
                    details.spawn(async move {
                        let detail: Result<PostDetail, String> =
                            client.get(&format!("/patches/{id}"), READ_TIMEOUT).await;
                        (index, detail)
                    });
                }
                let mut summaries = vec![None; list.posts.len()];
                while let Some(joined) = details.join_next().await {
                    match joined {
                        Ok((index, Ok(detail))) => summaries[index] = detail.summary,
                        Ok((index, Err(error))) => {
                            tracing::warn!(post = list.posts[index].id, %error, "summary failed");
                        }
                        Err(error) => tracing::warn!(%error, "summary task failed"),
                    }
                }
                Ok(list
                    .posts
                    .into_iter()
                    .zip(summaries)
                    .map(|(post, summary)| Entry { post, summary })
                    .collect())
            })
            .await
            .map_err(|e| e.to_string())?
    }

    /// `GET path` on the server's runtime, as JSON.
    async fn get_json(&self, path: String) -> Result<serde_json::Value, String> {
        let this = self.clone();
        self.runtime
            .spawn(async move { this.get(&path, READ_TIMEOUT).await })
            .await
            .map_err(|e| e.to_string())?
    }

    /// Asks the server to fetch and process new posts now.
    pub async fn check_for_new(&self) -> Result<RunReport, String> {
        let this = self.clone();
        self.runtime
            .spawn(async move {
                let response = this
                    .http
                    .post(format!("{}/api/v1/patches/run", this.base))
                    .bearer_auth(&this.token)
                    .timeout(RUN_TIMEOUT)
                    .send()
                    .await
                    .map_err(|e| this.describe(&e))?;
                read_json(response).await
            })
            .await
            .map_err(|e| e.to_string())?
    }

    async fn get<T: DeserializeOwned>(&self, path: &str, timeout: Duration) -> Result<T, String> {
        let response = self
            .http
            .get(format!("{}/api/v1{path}", self.base))
            .bearer_auth(&self.token)
            .timeout(timeout)
            .send()
            .await
            .map_err(|e| self.describe(&e))?;
        read_json(response).await
    }

    /// A request error in words that don't include the URL.
    fn describe(&self, error: &reqwest::Error) -> String {
        if error.is_timeout() {
            format!("{} didn't answer in time", self.host())
        } else if error.is_connect() {
            format!(
                "Couldn't reach {}. Check the address and your network.",
                self.host()
            )
        } else {
            format!("The request to {} failed", self.host())
        }
    }
}

/// The connected server, shared with the agent's patch-history tools. The window updates it when
/// the user connects or disconnects.
#[derive(Clone, Default)]
pub struct ServerSlot(Arc<RwLock<Option<Server>>>);

impl ServerSlot {
    pub fn set(&self, server: Option<Server>) {
        *self.0.write().unwrap_or_else(|e| e.into_inner()) = server;
    }

    fn get(&self) -> Result<Server, String> {
        self.0
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| {
                "No patch-notes server is connected, so the patch history isn't available. \
                 The user can connect one in Settings."
                    .to_owned()
            })
    }
}

#[async_trait::async_trait]
impl PatchHistory for ServerSlot {
    async fn posts(&self, limit: u32) -> Result<serde_json::Value, String> {
        self.get()?
            .get_json(format!("/patches?limit={limit}"))
            .await
    }

    async fn lines(&self, search: &LineSearch) -> Result<serde_json::Value, String> {
        let query = lines_query(search)?;
        self.get()?
            .get_json(format!("/patches/lines?{query}"))
            .await
    }
}

/// The query string for `GET /patches/lines`.
fn lines_query(search: &LineSearch) -> Result<String, String> {
    let mut url = reqwest::Url::parse("http://query").map_err(|e| e.to_string())?;
    {
        let mut pairs = url.query_pairs_mut();
        let fields = [
            ("q", search.text.clone()),
            ("post_id", search.post_id.map(|id| id.to_string())),
            ("direction", search.direction.clone()),
            ("area", search.area.clone()),
            ("since", search.since.clone()),
            ("limit", Some(search.limit.to_string())),
        ];
        for (key, value) in fields {
            if let Some(value) = value {
                pairs.append_pair(key, &value);
            }
        }
    }
    Ok(url.query().unwrap_or_default().to_owned())
}

async fn read_json<T: DeserializeOwned>(response: reqwest::Response) -> Result<T, String> {
    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 => "The server rejected the token (401)".into(),
            409 => "A check is already running on the server".into(),
            _ => format!("The server answered {status}"),
        });
    }
    response.json().await.map_err(|e| e.to_string())
}

/// The most a shared build may be, compressed. Real builds are tens of kilobytes.
const MAX_BUILD_BYTES: usize = 2 * 1024 * 1024;
const POBB_TIMEOUT: Duration = Duration::from_secs(15);

/// The PoB code behind a `pobb.in` link. Only pobb.in is contacted, whatever the link says.
pub async fn fetch_pobb(runtime: &Handle, link: &str) -> Result<String, String> {
    let id = pobb_id(link)?;
    let url = format!("https://pobb.in/pob/{id}");
    runtime
        .spawn(async move {
            let client = reqwest::Client::builder()
                .user_agent(concat!("poe-agent-desktop/", env!("CARGO_PKG_VERSION")))
                .timeout(POBB_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|e| e.to_string())?;
            let mut response = client
                .get(url)
                .send()
                .await
                .map_err(|_| "Couldn't reach pobb.in. Check your network.".to_owned())?;
            match response.status().as_u16() {
                200 => {}
                404 => return Err("pobb.in has no build at that link.".to_owned()),
                other => return Err(format!("pobb.in answered {other}.")),
            }
            let mut body = Vec::new();
            while let Some(chunk) = response
                .chunk()
                .await
                .map_err(|_| "The download from pobb.in was interrupted.".to_owned())?
            {
                if body.len() + chunk.len() > MAX_BUILD_BYTES {
                    return Err("That build is too large to import.".to_owned());
                }
                body.extend_from_slice(&chunk);
            }
            String::from_utf8(body)
                .map_err(|_| "pobb.in sent something that isn't a build.".to_owned())
        })
        .await
        .map_err(|e| e.to_string())?
}

/// The build id in a pobb.in link such as `https://pobb.in/AbC123_-`.
pub fn pobb_id(link: &str) -> Result<String, String> {
    let url =
        reqwest::Url::parse(link.trim()).map_err(|_| "That isn't a valid link.".to_owned())?;
    if !matches!(url.host_str(), Some("pobb.in" | "www.pobb.in")) || url.scheme() != "https" {
        return Err("Only https://pobb.in links can be imported.".into());
    }
    let id = url
        .path_segments()
        .and_then(|mut parts| parts.rfind(|part| !part.is_empty()))
        .unwrap_or_default();
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Err("That pobb.in link has no build id.".into());
    }
    Ok(id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{LineSearch, lines_query, pobb_id};

    #[test]
    fn line_searches_are_url_encoded() {
        let search = LineSearch {
            text: Some("Comet & 50%".into()),
            direction: Some("buff".into()),
            since: Some("2026-12-14T00:00:00Z".into()),
            limit: 40,
            ..LineSearch::default()
        };
        assert_eq!(
            lines_query(&search).unwrap(),
            "q=Comet+%26+50%25&direction=buff&since=2026-12-14T00%3A00%3A00Z&limit=40"
        );
    }

    #[test]
    fn pobb_links() {
        assert_eq!(pobb_id("https://pobb.in/AbC_12-x").unwrap(), "AbC_12-x");
        assert_eq!(pobb_id(" https://www.pobb.in/AbC/ ").unwrap(), "AbC");
        assert_eq!(pobb_id("https://pobb.in/u/someone/AbC?x=1").unwrap(), "AbC");
        assert!(pobb_id("https://pobb.in/").is_err());
        assert!(pobb_id("http://pobb.in/AbC").is_err());
        assert!(pobb_id("https://evil.example/AbC").is_err());
        assert!(pobb_id("https://pobb.in.evil.example/AbC").is_err());
        assert!(pobb_id("https://pobb.in/a%2Fb").is_err());
        assert!(pobb_id("nonsense").is_err());
    }
}
