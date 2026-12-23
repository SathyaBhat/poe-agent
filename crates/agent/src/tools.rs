//! Agent tools. Tools do the arithmetic so the model never has to, and look up game facts so it
//! doesn't guess them.

use poe_sources::poe2db::{Lookup as DbLookup, Poe2DbClient};
use poe_sources::wiki::{Lookup as WikiLookup, WikiClient};
use serde::Serialize;
use strands::{ToolError, tool, tools};

/// Elemental resistance penalty in PoE 2 endgame, in percentage points.
pub const ENDGAME_RESISTANCE_PENALTY: i32 = 60;
/// Default maximum elemental resistance.
pub const DEFAULT_MAX_RESISTANCE: i32 = 75;
/// Hard ceiling on maximum resistance.
const RESISTANCE_HARD_CAP: i32 = 90;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct ResistanceStatus {
    /// Resistance after the endgame penalty, before the maximum is applied.
    pub after_penalty: i32,
    /// Resistance that applies in game: `after_penalty` limited to `max_resistance`.
    pub effective: i32,
    pub max_resistance: i32,
    pub capped: bool,
    /// Points needed to reach the cap; 0 when capped.
    pub shortfall: i32,
    /// Points above the cap; 0 when not capped.
    pub overcap: i32,
}

/// Computes resistance status after the PoE 2 endgame penalty.
pub fn resistance_status(total: i32, max_resistance: i32) -> ResistanceStatus {
    let after_penalty = total - ENDGAME_RESISTANCE_PENALTY;
    ResistanceStatus {
        after_penalty,
        effective: after_penalty.min(max_resistance),
        max_resistance,
        capped: after_penalty >= max_resistance,
        shortfall: (max_resistance - after_penalty).max(0),
        overcap: (after_penalty - max_resistance).max(0),
    }
}

/// Works out a Path of Exile 2 elemental resistance after the endgame -60% penalty: the value
/// that applies, whether it is capped, and how many points are missing or over the cap. Use it
/// whenever resistance numbers come up instead of doing the arithmetic yourself.
#[tool]
pub async fn check_resistance(
    /// Total resistance from gear, passives and other sources, before the endgame penalty.
    total: i32,
    /// Maximum resistance for this element. Defaults to 75.
    max_resistance: Option<i32>,
) -> Result<ResistanceStatus, ToolError> {
    let max_resistance = max_resistance.unwrap_or(DEFAULT_MAX_RESISTANCE);
    if !(0..=RESISTANCE_HARD_CAP).contains(&max_resistance) {
        return Err(ToolError::msg(format!(
            "max_resistance must be between 0 and {RESISTANCE_HARD_CAP}, got {max_resistance}"
        )));
    }
    if !(-1000..=1000).contains(&total) {
        return Err(ToolError::msg(format!(
            "total must be between -1000 and 1000, got {total}"
        )));
    }
    Ok(resistance_status(total, max_resistance))
}

/// Game facts from the community PoE 2 wiki and from poe2db.
pub struct Lookups {
    wiki: WikiClient,
    db: Poe2DbClient,
}

impl Lookups {
    pub fn new(wiki: WikiClient, db: Poe2DbClient) -> Self {
        Self { wiki, db }
    }
}

fn check_name(name: &str) -> Result<&str, ToolError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(ToolError::msg("name must be 1 to 100 characters"));
    }
    Ok(name)
}

#[tools]
impl Lookups {
    /// Looks up a Path of Exile 2 skill gem, support gem, unique item, base type, ascendancy or
    /// mechanic on the community wiki (poe2wiki.net) and returns how it works. Call it for any
    /// name you don't know for certain, before saying you don't recognise it. Returns
    /// `not_found` with similar page titles when no page matches; look one of those up if it
    /// fits. For exact numbers, follow up with lookup_poe2db using the title this returns.
    #[tool]
    pub async fn lookup_wiki(
        &self,
        /// The in-game name, for example "Soulrend" or "Rending Staff".
        name: String,
    ) -> Result<WikiLookup, ToolError> {
        Ok(self.wiki.lookup(check_name(&name)?).await?)
    }

    /// Looks up exact Path of Exile 2 numbers on poe2db.tw, which reads them from the game files:
    /// a gem's tags, cast time, cost, requirements and damage at every level, or a base type's
    /// or unique's requirements and modifiers. Use it when the answer depends on numbers. The
    /// name must be spelled exactly as in game ("Soulrend", not "Soul Rend"); if it returns
    /// `not_found`, find the right spelling with lookup_wiki first. `levels` is a table: a
    /// header row, then one row per gem level.
    #[tool]
    pub async fn lookup_poe2db(
        &self,
        /// The exact in-game name, for example "Soulrend" or "Rending Staff".
        name: String,
    ) -> Result<DbLookup, ToolError> {
        Ok(self.db.lookup(check_name(&name)?).await?)
    }
}

/// Longest tool summary, in characters, before it is cut with an ellipsis.
const SUMMARY_LIMIT: usize = 140;

/// One line of Markdown saying what a tool call returned, for showing under the call. `output`
/// is the tool's result as the model got it; see [`crate::AgentEvent::ToolResult`].
pub fn summarize_result(name: &str, ok: bool, output: &serde_json::Value) -> String {
    use serde_json::Value;
    let text = |key: &str| output.get(key).and_then(Value::as_str).unwrap_or_default();
    if !ok {
        let message = output
            .as_str()
            .map_or_else(|| output.to_string(), str::to_owned);
        let message = message.strip_prefix("Error: ").unwrap_or(&message);
        return format!("**error:** {}", clip(first_line(message)));
    }
    let not_found = text("result") == "not_found";
    match name {
        "check_resistance" => {
            let get = |key: &str| output.get(key).and_then(Value::as_i64).unwrap_or_default();
            let max = get("max_resistance");
            if output.get("capped").and_then(Value::as_bool) == Some(true) {
                format!("capped at {max}%, {} over", get("overcap"))
            } else {
                format!(
                    "{}%, {} short of the {max}% cap",
                    get("effective"),
                    get("shortfall")
                )
            }
        }
        "lookup_wiki" if not_found => {
            let candidates: Vec<&str> = output
                .get("candidates")
                .and_then(Value::as_array)
                .map(|c| c.iter().filter_map(Value::as_str).take(5).collect())
                .unwrap_or_default();
            if candidates.is_empty() {
                "no page found".to_owned()
            } else {
                clip(&format!("no page; similar: {}", candidates.join(", ")))
            }
        }
        "lookup_wiki" => {
            let extract = first_sentence(text("extract"));
            let line = format!("[{}]({}) {extract}", text("title"), text("url"));
            clip_after_link(&line, text("title").len() + text("url").len() + 4)
        }
        "lookup_poe2db" if not_found => "no page with that exact name".to_owned(),
        "lookup_poe2db" => {
            let popup: Vec<&str> = output
                .get("popup")
                .and_then(Value::as_array)
                .map(|lines| lines.iter().filter_map(Value::as_str).take(2).collect())
                .unwrap_or_default();
            let levels = output
                .get("levels")
                .and_then(Value::as_array)
                .map_or(0, |rows| rows.len().saturating_sub(1));
            let mut line = format!("[{}]({})", text("name"), text("url"));
            let link = line.len();
            if !popup.is_empty() {
                line.push_str(&format!(" {}", popup.join(" · ")));
            }
            if levels > 0 {
                line.push_str(&format!(", {levels} levels"));
            }
            clip_after_link(&line, link)
        }
        "list_patches" => {
            let posts = output.get("posts").and_then(Value::as_array);
            let count = posts.map_or(0, Vec::len);
            match posts.and_then(|p| p.first()).and_then(|p| p.get("title")) {
                Some(Value::String(newest)) => clip(&format!("{count} posts, newest {newest}")),
                _ => format!("{count} posts"),
            }
        }
        "search_patch_notes" => {
            let lines = output.get("lines").and_then(Value::as_array);
            let count = lines.map_or(0, Vec::len);
            let mut posts: Vec<&str> = Vec::new();
            for title in lines
                .into_iter()
                .flatten()
                .filter_map(|l| l.get("post_title").and_then(Value::as_str))
            {
                if !posts.contains(&title) {
                    posts.push(title);
                }
            }
            match (count, posts.len()) {
                (0, _) => "no matching lines".to_owned(),
                (_, 1) => clip(&format!("{count} lines from {}", posts[0])),
                (_, n) => clip(&format!(
                    "{count} lines from {n} posts, newest {}",
                    posts[0]
                )),
            }
        }
        _ => clip(&output.to_string()),
    }
}

fn first_line(text: &str) -> &str {
    text.lines()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("")
        .trim()
}

fn first_sentence(text: &str) -> &str {
    let line = first_line(text);
    match line.find(". ") {
        Some(end) => &line[..=end],
        None => line,
    }
}

/// `text` cut to [`SUMMARY_LIMIT`] characters, with an ellipsis when cut.
fn clip(text: &str) -> String {
    clip_from(text, 0)
}

/// Like [`clip`], but never cuts inside the first `keep` bytes (a Markdown link), and counts
/// only the text after them.
fn clip_after_link(text: &str, keep: usize) -> String {
    clip_from(text, keep.min(text.len()))
}

fn clip_from(text: &str, keep: usize) -> String {
    let (head, tail) = text.split_at(text.floor_char_boundary(keep));
    if tail.chars().count() <= SUMMARY_LIMIT {
        return text.to_owned();
    }
    let cut: String = tail.chars().take(SUMMARY_LIMIT - 1).collect();
    format!("{head}{}…", cut.trim_end())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn uncapped_resistance_reports_shortfall() {
        let status = resistance_status(120, 75);
        assert_eq!(status.after_penalty, 60);
        assert_eq!(status.effective, 60);
        assert!(!status.capped);
        assert_eq!(status.shortfall, 15);
        assert_eq!(status.overcap, 0);
    }

    #[test]
    fn capped_resistance_reports_overcap() {
        let status = resistance_status(150, 75);
        assert_eq!(status.effective, 75);
        assert!(status.capped);
        assert_eq!(status.shortfall, 0);
        assert_eq!(status.overcap, 15);
    }

    #[test]
    fn negative_resistance_after_penalty() {
        let status = resistance_status(20, 75);
        assert_eq!(status.effective, -40);
        assert_eq!(status.shortfall, 115);
    }

    #[test]
    fn summarizes_resistance() {
        let output = serde_json::to_value(resistance_status(120, 75)).unwrap();
        assert_eq!(
            summarize_result("check_resistance", true, &output),
            "60%, 15 short of the 75% cap"
        );
        let output = serde_json::to_value(resistance_status(150, 75)).unwrap();
        assert_eq!(
            summarize_result("check_resistance", true, &output),
            "capped at 75%, 15 over"
        );
    }

    #[test]
    fn summarizes_a_wiki_page_by_its_first_sentence() {
        let output = json!({
            "result": "page",
            "title": "Soulrend",
            "url": "https://www.poe2wiki.net/wiki/Soulrend",
            "infobox": [],
            "extract": "Soulrend is an active skill gem. It fires a projectile.\nMore text.",
        });
        assert_eq!(
            summarize_result("lookup_wiki", true, &output),
            "[Soulrend](https://www.poe2wiki.net/wiki/Soulrend) Soulrend is an active skill gem."
        );
    }

    #[test]
    fn summarizes_a_missing_wiki_page_with_its_candidates() {
        let output = json!({"result": "not_found", "candidates": ["Soulrend", "Soul Offering"]});
        assert_eq!(
            summarize_result("lookup_wiki", true, &output),
            "no page; similar: Soulrend, Soul Offering"
        );
    }

    #[test]
    fn summarizes_a_poe2db_gem_with_its_level_count() {
        let output = json!({
            "result": "page",
            "name": "Soulrend",
            "url": "https://poe2db.tw/us/Soulrend",
            "popup": ["Spell", "Projectile, Chaos", "Level: (1 to 20)", "More"],
            "levels": [["Level", "Damage"], ["1", "5-8"], ["2", "6-9"]],
        });
        assert_eq!(
            summarize_result("lookup_poe2db", true, &output),
            "[Soulrend](https://poe2db.tw/us/Soulrend) Spell · Projectile, Chaos, 2 levels"
        );
    }

    #[test]
    fn summarizes_patch_searches_by_their_posts() {
        let output = json!({"lines": [
            {"post_title": "1.0.0c Patch Notes", "raw_line": "a"},
            {"post_title": "1.0.0c Patch Notes", "raw_line": "b"},
            {"post_title": "1.0.0b Hotfix", "raw_line": "c"},
        ]});
        assert_eq!(
            summarize_result("search_patch_notes", true, &output),
            "3 lines from 2 posts, newest 1.0.0c Patch Notes"
        );
        assert_eq!(
            summarize_result("search_patch_notes", true, &json!({"lines": []})),
            "no matching lines"
        );
        let posts = json!({"posts": [{"title": "1.0.0c Hotfix 5"}, {"title": "x"}]});
        assert_eq!(
            summarize_result("list_patches", true, &posts),
            "2 posts, newest 1.0.0c Hotfix 5"
        );
    }

    #[test]
    fn summarizes_an_error_by_its_message() {
        let output = json!("Error: name must be 1 to 100 characters");
        assert_eq!(
            summarize_result("lookup_wiki", false, &output),
            "**error:** name must be 1 to 100 characters"
        );
    }

    #[test]
    fn long_summaries_are_clipped_after_the_link() {
        let output = json!({
            "result": "page",
            "title": "Long",
            "url": "https://example.com/Long",
            "infobox": [],
            "extract": "x".repeat(400),
        });
        let summary = summarize_result("lookup_wiki", true, &output);
        assert!(
            summary.starts_with("[Long](https://example.com/Long) x"),
            "{summary}"
        );
        assert!(summary.ends_with('…'), "{summary}");
        assert_eq!(summary.chars().count(), 32 + 1 + SUMMARY_LIMIT - 1);
    }
}
