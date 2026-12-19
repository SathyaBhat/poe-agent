//! Exact game numbers from poe2db.tw: per-level gem stats, base types and uniques.
//!
//! poe2db has no API, so this reads the item popup and the level table from the page HTML.
//! Pages are at `/us/<Name_With_Underscores>`, and the name must match the game's spelling and
//! capitals ("Soulrend", not "Soul Rend"). `robots.txt` allows these pages, and the content is
//! CC BY-NC-SA 3.0. A layout change on poe2db shows up as [`Error::UnexpectedShape`] instead of
//! an empty answer.

use std::time::Duration;

use scraper::{ElementRef, Html, Selector};
use serde::Serialize;

pub const DEFAULT_BASE_URL: &str = "https://poe2db.tw";
const LANGUAGE_PATH: &str = "/us/";
/// Rows of the level table to keep. Gems go to level 40 with corruption and quality.
const MAX_LEVEL_ROWS: usize = 40;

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
    #[error("unexpected page from {url}: {reason}")]
    UnexpectedShape { url: String, reason: String },
}

pub type Result<T> = std::result::Result<T, Error>;

/// What a lookup found.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Lookup {
    Page(DbPage),
    /// No page has that exact name.
    NotFound,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DbPage {
    pub name: String,
    pub url: String,
    /// The item popup: the type line, properties, requirements, description and modifiers, one
    /// line each, in page order.
    pub popup: Vec<String>,
    /// Per-level stats for a gem: a header row, then one row per level.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub levels: Vec<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct Poe2DbClient {
    http: reqwest::Client,
    base_url: String,
}

impl Poe2DbClient {
    /// `user_agent` should identify the app and a contact.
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

    /// Fetches the page for an exact in-game name.
    pub async fn lookup(&self, name: &str) -> Result<Lookup> {
        let url = format!("{}{LANGUAGE_PATH}{}", self.base_url, page_name(name));
        let resp = self
            .http
            .get(&url)
            .send()
            .await
            .map_err(|source| Error::Request {
                url: url.clone(),
                source,
            })?;
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_FOUND {
            return Ok(Lookup::NotFound);
        }
        if !status.is_success() {
            return Err(Error::Status { url, status });
        }
        let body = resp.text().await.map_err(|source| Error::Request {
            url: url.clone(),
            source,
        })?;
        parse_page(&body, &url)
            .map(Lookup::Page)
            .map_err(|reason| Error::UnexpectedShape { url, reason })
    }
}

/// "Kalandra's Touch" becomes `Kalandras_Touch`, the way poe2db names its pages.
fn page_name(name: &str) -> String {
    let words: Vec<String> = name
        .split_whitespace()
        .map(|word| {
            word.chars()
                .filter(|c| c.is_alphanumeric() || *c == '-')
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .collect();
    // Only letters, digits, '-' and '_' are left, so the path needs no escaping.
    words.join("_")
}

/// Reads the first item popup and the gem level table.
pub fn parse_page(html: &str, url: &str) -> std::result::Result<DbPage, String> {
    let doc = Html::parse_document(html);
    let popup = doc
        .select(&selector(".newItemPopup"))
        .next()
        .ok_or("no item popup")?;
    let name = popup
        .select(&selector(".itemName"))
        .next()
        .map(text)
        .filter(|n| !n.is_empty())
        .ok_or("no item name")?;
    let lines = popup_lines(popup);
    if lines.is_empty() {
        return Err("the item popup is empty".into());
    }
    Ok(DbPage {
        name,
        url: url.to_owned(),
        popup: lines,
        levels: level_table(&doc),
    })
}

/// Each line of the popup after the name, skipping the raw stat ids poe2db hides.
fn popup_lines(popup: ElementRef<'_>) -> Vec<String> {
    let line = selector(
        ".itemName.typeLine, .property, .requirements, .secDescrText, .implicitMod, \
         .explicitMod, .enchantMod, .runeMod, .FlavourText, .TitleBar .ItemType",
    );
    popup
        .select(&line)
        .filter(|el| el.select(&selector(".secondary")).next().is_none())
        .map(text)
        .filter(|t| !t.is_empty())
        .collect()
}

/// The table whose first header is "Level", capped at [`MAX_LEVEL_ROWS`] levels.
fn level_table(doc: &Html) -> Vec<Vec<String>> {
    let rows = selector("tr");
    let cells = selector("th, td");
    for table in doc.select(&selector("table")) {
        let mut out: Vec<Vec<String>> = table
            .select(&rows)
            .map(|row| row.select(&cells).map(text).collect())
            .filter(|row: &Vec<String>| !row.is_empty())
            .collect();
        if out.first().and_then(|h| h.first()).map(String::as_str) == Some("Level") {
            out.truncate(MAX_LEVEL_ROWS + 1);
            return out;
        }
    }
    Vec::new()
}

/// The element's text with whitespace collapsed, and poe2db's range dash as " to ".
fn text(el: ElementRef<'_>) -> String {
    let raw: String = el.text().collect();
    raw.replace('\u{2014}', " to ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn selector(css: &str) -> Selector {
    Selector::parse(css).expect("a valid selector")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_names_use_underscores_and_drop_punctuation() {
        assert_eq!(page_name("Soulrend"), "Soulrend");
        assert_eq!(page_name(" Rending  Staff "), "Rending_Staff");
        assert_eq!(page_name("Kalandra's Touch"), "Kalandras_Touch");
        assert_eq!(page_name("../etc/passwd?x=1"), "etcpasswdx1");
    }

    #[test]
    fn a_page_without_a_popup_is_an_error() {
        let error = parse_page("<html><body><p>Hi</p></body></html>", "u").unwrap_err();
        assert_eq!(error, "no item popup");
    }
}
