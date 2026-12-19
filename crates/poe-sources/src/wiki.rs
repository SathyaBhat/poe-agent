//! Lookups on the community PoE 2 wiki (<https://www.poe2wiki.net>) through its MediaWiki API.
//!
//! A page is found by its exact title first, then with the spaces removed ("Soul Rend" is the
//! page "Soulrend"), then by full-text search. The plain-text extract carries the description,
//! and the item infobox adds the fields the extract leaves out, such as a gem's tags.

use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const DEFAULT_BASE_URL: &str = "https://www.poe2wiki.net";
const API_PATH: &str = "/api.php";
/// Longest extract returned, in characters. Gem pages run to several thousand.
const MAX_EXTRACT: usize = 4000;
/// Infobox fields worth passing on. The rest are internal ids and stat tables.
const INFOBOX_FIELDS: [&str; 12] = [
    "class_id",
    "gem_tags",
    "gem_description",
    "cast_time",
    "attack_speed_multiplier",
    "required_level",
    "required_strength",
    "required_dexterity",
    "required_intelligence",
    "implicit_stat_text",
    "explicit_stat_text",
    "flavour_text",
];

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
    },
    #[error("unexpected response from {url}: {reason}")]
    UnexpectedShape { url: String, reason: String },
}

pub type Result<T> = std::result::Result<T, Error>;

/// What a lookup found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Lookup {
    Page(WikiPage),
    /// No page has the name; these titles came up in search instead.
    NotFound {
        candidates: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WikiPage {
    pub title: String,
    pub url: String,
    /// Infobox fields as `(name, value)`, with wiki markup removed.
    pub infobox: Vec<(String, String)>,
    pub extract: String,
}

#[derive(Debug, Clone)]
pub struct WikiClient {
    http: reqwest::Client,
    base_url: String,
}

impl WikiClient {
    /// `user_agent` should identify the app and a contact, as the wiki asks of API clients.
    pub fn new(user_agent: &str) -> Result<Self> {
        Self::with_base_url(user_agent, DEFAULT_BASE_URL)
    }

    /// Same as [`Self::new`] against another origin, for tests.
    pub fn with_base_url(user_agent: &str, base_url: &str) -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(user_agent)
            .timeout(Duration::from_secs(20))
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

    /// Finds the page for a gem, item, mechanic or other name.
    pub async fn lookup(&self, name: &str) -> Result<Lookup> {
        let name = name.trim();
        let squashed: String = name.split_whitespace().collect();
        // Titles are case-sensitive after the first letter: "Soul Rend" is the page "Soulrend".
        let mut chars = squashed.chars();
        let sentence: String = chars
            .next()
            .map(|first| {
                first
                    .to_uppercase()
                    .chain(chars.as_str().to_lowercase().chars())
                    .collect()
            })
            .unwrap_or_default();
        let mut tried = vec![name.to_owned()];
        for title in [squashed, sentence] {
            if !tried.contains(&title) {
                tried.push(title);
            }
        }
        for title in &tried {
            if let Some(page) = self.page(title).await? {
                return Ok(Lookup::Page(page));
            }
        }
        let candidates = self.search(name).await?;
        // A search hit that differs from the name only in case or spacing is the page.
        let key = |s: &str| s.split_whitespace().collect::<String>().to_lowercase();
        if let Some(hit) = candidates.iter().find(|c| key(c) == key(name))
            && let Some(page) = self.page(hit).await?
        {
            return Ok(Lookup::Page(page));
        }
        Ok(Lookup::NotFound { candidates })
    }

    async fn page(&self, title: &str) -> Result<Option<WikiPage>> {
        let body: QueryResponse = self
            .get(&[
                ("action", "query"),
                ("prop", "extracts|revisions"),
                ("explaintext", "1"),
                ("rvprop", "content"),
                ("rvslots", "main"),
                ("redirects", "1"),
                ("titles", title),
            ])
            .await?;
        let Some(page) = body.query.and_then(|q| q.pages.into_iter().next()) else {
            return Ok(None);
        };
        if page.missing || page.invalid {
            return Ok(None);
        }
        let wikitext = page
            .revisions
            .first()
            .map(|r| r.slots.main.content.as_str())
            .unwrap_or_default();
        Ok(Some(WikiPage {
            url: format!("{}/wiki/{}", self.base_url, page.title.replace(' ', "_")),
            title: page.title,
            infobox: infobox(wikitext),
            extract: trim_extract(&page.extract.unwrap_or_default()),
        }))
    }

    async fn search(&self, name: &str) -> Result<Vec<String>> {
        let body: QueryResponse = self
            .get(&[
                ("action", "query"),
                ("list", "search"),
                ("srsearch", name),
                ("srlimit", "5"),
            ])
            .await?;
        Ok(body
            .query
            .map(|q| q.search.into_iter().map(|s| s.title).collect())
            .unwrap_or_default())
    }

    async fn get<T: for<'de> Deserialize<'de>>(&self, params: &[(&str, &str)]) -> Result<T> {
        let url = format!("{}{API_PATH}", self.base_url);
        let resp = self
            .http
            .get(&url)
            .query(params)
            .query(&[("format", "json"), ("formatversion", "2")])
            .send()
            .await
            .map_err(|source| Error::Request {
                url: url.clone(),
                source,
            })?;
        let status = resp.status();
        if !status.is_success() {
            return Err(Error::Status { url, status });
        }
        let bytes = resp.bytes().await.map_err(|source| Error::Request {
            url: url.clone(),
            source,
        })?;
        serde_json::from_slice(&bytes).map_err(|e| Error::UnexpectedShape {
            url,
            reason: e.to_string(),
        })
    }
}

#[derive(Deserialize)]
struct QueryResponse {
    query: Option<Query>,
}

#[derive(Deserialize)]
struct Query {
    #[serde(default)]
    pages: Vec<RawPage>,
    #[serde(default)]
    search: Vec<SearchHit>,
}

#[derive(Deserialize)]
struct RawPage {
    #[serde(default)]
    title: String,
    #[serde(default)]
    missing: bool,
    #[serde(default)]
    invalid: bool,
    extract: Option<String>,
    #[serde(default)]
    revisions: Vec<Revision>,
}

#[derive(Deserialize)]
struct Revision {
    slots: Slots,
}

#[derive(Deserialize)]
struct Slots {
    main: Slot,
}

#[derive(Deserialize)]
struct Slot {
    #[serde(default)]
    content: String,
}

#[derive(Deserialize)]
struct SearchHit {
    title: String,
}

/// The wanted fields of the page's leading `{{Item ...}}` template.
fn infobox(wikitext: &str) -> Vec<(String, String)> {
    let Some(start) = wikitext.find("{{Item") else {
        return Vec::new();
    };
    let mut fields = Vec::new();
    for line in wikitext[start..].lines().skip(1) {
        if line.starts_with("}}") {
            break;
        }
        let Some((key, value)) = line.trim_start_matches('|').split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = strip_markup(value.trim());
        if INFOBOX_FIELDS.contains(&key) && !value.is_empty() {
            fields.push((key.to_owned(), value));
        }
    }
    fields
}

/// Turns `[[Target|Label]]` into `Label`, `[[Target]]` into `Target`, and `<br>` into a break.
fn strip_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find("[[") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 2..];
        let Some(close) = after.find("]]") else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let link = &after[..close];
        out.push_str(link.rsplit('|').next().unwrap_or(link));
        rest = &after[close + 2..];
    }
    out.push_str(rest);
    out.replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n")
}

/// The extract without empty sections, cut at a line break near [`MAX_EXTRACT`].
fn trim_extract(extract: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in extract.lines().map(str::trim_end) {
        if line.is_empty() {
            continue;
        }
        // A heading directly after a heading means the first section had no text.
        if line.starts_with("==") && lines.last().is_some_and(|l| l.starts_with("==")) {
            lines.pop();
        }
        lines.push(line);
    }
    if lines.last().is_some_and(|l| l.starts_with("==")) {
        lines.pop();
    }
    let text = lines.join("\n");
    if text.chars().count() <= MAX_EXTRACT {
        return text;
    }
    let cut: String = text.chars().take(MAX_EXTRACT).collect();
    let end = cut.rfind('\n').unwrap_or(cut.len());
    format!("{}\n[...]", &cut[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infobox_keeps_wanted_fields_without_links() {
        let wikitext = "{{Item\n|name = Soulrend\n|class_id = Active Skill Gem\n\
                        |gem_tags = Spell, Projectile, Chaos\n\
                        |gem_description = Fire a [[Pierce|Piercing]] [[Projectile]].\n\
                        |static_stat1_id = base_is_projectile\n}}\n'''Soulrend''' is a skill.";
        assert_eq!(
            infobox(wikitext),
            [
                ("class_id".to_owned(), "Active Skill Gem".to_owned()),
                ("gem_tags".to_owned(), "Spell, Projectile, Chaos".to_owned()),
                (
                    "gem_description".to_owned(),
                    "Fire a Piercing Projectile.".to_owned()
                ),
            ]
        );
        assert!(infobox("No template here.").is_empty());
    }

    #[test]
    fn extract_drops_empty_sections() {
        let text = "Intro.\n\n\n== Modifiers ==\n\n\n== Unique versions ==\nNone.\n\n== History ==";
        assert_eq!(trim_extract(text), "Intro.\n== Unique versions ==\nNone.");
    }

    #[test]
    fn long_extracts_are_cut_at_a_line() {
        let text = format!("{}\n{}", "a".repeat(MAX_EXTRACT - 10), "b".repeat(50));
        let cut = trim_extract(&text);
        assert!(cut.ends_with("\n[...]"));
        assert!(!cut.contains('b'));
    }
}
