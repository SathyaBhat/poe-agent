//! Patch notes as the server returns them, and what the feed shows of each.

use std::collections::{BTreeMap, HashSet};

use chrono::{DateTime, Utc};
use serde::Deserialize;

/// One post in the server's list endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct PostListItem {
    pub id: i64,
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub author: String,
    pub created_at: DateTime<Utc>,
    pub processed_at: Option<DateTime<Utc>>,
    pub complete: Option<bool>,
    pub skipped_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PostList {
    pub posts: Vec<PostListItem>,
}

/// The part of the detail endpoint the feed uses.
#[derive(Debug, Clone, Deserialize)]
pub struct PostDetail {
    pub summary: Option<Summary>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Summary {
    #[serde(default)]
    pub areas: Vec<Area>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Area {
    pub area: String,
    /// Group key ("buffs", "nerfs", ...) to its changes.
    #[serde(default)]
    pub groups: BTreeMap<String, Vec<Change>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Buff,
    Nerf,
    Mixed,
    Neutral,
    #[serde(other)]
    Unclear,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Change {
    pub line: usize,
    #[serde(default)]
    pub entities: Vec<String>,
    pub direction: Direction,
    pub summary: String,
    #[serde(default)]
    pub raw_line: String,
}

/// A post in the feed, with its summary once loaded.
#[derive(Debug, Clone)]
pub struct Entry {
    pub post: PostListItem,
    pub summary: Option<Summary>,
}

/// What the server reports after a check for new posts.
#[derive(Debug, Default, Deserialize)]
pub struct RunReport {
    #[serde(default)]
    pub processed: Vec<RunPost>,
}

#[derive(Debug, Deserialize)]
pub struct RunPost {
    pub id: i64,
}

/// Group keys in display order.
pub const GROUP_ORDER: [&str; 8] = [
    "buffs", "nerfs", "reworks", "mixed", "new", "removed", "fixes", "other",
];

pub fn group_title(key: &str) -> &'static str {
    match key {
        "buffs" => "Buffs",
        "nerfs" => "Nerfs",
        "reworks" => "Reworks",
        "mixed" => "Mixed",
        "new" => "New",
        "removed" => "Removed",
        "fixes" => "Fixes",
        _ => "Other changes",
    }
}

pub fn area_title(key: &str) -> &'static str {
    match key {
        "skills" => "Skills",
        "supports" => "Support gems",
        "ascendancies" => "Ascendancies",
        "passive_tree" => "Passive tree",
        "unique_items" => "Unique items",
        "items" => "Items",
        "mechanics" => "Mechanics",
        "endgame" => "Endgame and leagues",
        "monsters" => "Monsters",
        "interface" => "Interface",
        "bug_fixes" => "Bug fixes",
        _ => "Other",
    }
}

/// Counts shown on a feed card.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Digest {
    pub buffs: usize,
    pub nerfs: usize,
    pub reworks: usize,
    pub fixes: usize,
    pub total: usize,
}

impl Area {
    pub fn item_count(&self) -> usize {
        self.groups.values().map(Vec::len).sum()
    }

    fn group_len(&self, key: &str) -> usize {
        self.groups.get(key).map_or(0, Vec::len)
    }

    /// Changes in display order, with their group key.
    pub fn ordered_groups(&self) -> impl Iterator<Item = (&str, &[Change])> {
        GROUP_ORDER
            .iter()
            .filter_map(|key| self.groups.get(*key).map(|items| (*key, items.as_slice())))
            .filter(|(_, items)| !items.is_empty())
    }
}

impl Change {
    /// Whether the change names something in `names` (lowercase).
    pub fn touches(&self, names: &HashSet<String>) -> bool {
        self.entities
            .iter()
            .any(|entity| names.contains(&entity.trim().to_lowercase()))
    }
}

impl Summary {
    pub fn digest(&self) -> Digest {
        let mut digest = Digest::default();
        for area in &self.areas {
            // From the groups, not the area's own counts: older servers counted a fix marked
            // as a buff as both.
            digest.buffs += area.group_len("buffs");
            digest.nerfs += area.group_len("nerfs");
            digest.reworks += area.group_len("reworks");
            digest.fixes += area.group_len("fixes");
            digest.total += area.item_count();
        }
        digest
    }

    /// Changes that name something in `names` (lowercase).
    pub fn relevant_count(&self, names: &HashSet<String>) -> usize {
        self.areas
            .iter()
            .flat_map(|area| area.groups.values().flatten())
            .filter(|change| change.touches(names))
            .count()
    }

    /// The areas with the most changes, largest first.
    pub fn top_areas(&self, n: usize) -> Vec<&'static str> {
        let mut areas: Vec<_> = self
            .areas
            .iter()
            .map(|a| (a.item_count(), area_title(&a.area)))
            .filter(|(count, _)| *count > 0)
            .collect();
        areas.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
        areas.into_iter().take(n).map(|(_, title)| title).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> Summary {
        serde_json::from_value(serde_json::json!({
            "title": "ignored extra field",
            "areas": [
                { "area": "skills", "buffs": 1, "nerfs": 1, "groups": {
                    "buffs": [{ "line": 1, "entities": ["Ball Lightning"], "direction": "buff",
                                "summary": "More damage.", "raw_line": "raw" }],
                    "nerfs": [{ "line": 2, "entities": ["Comet"], "direction": "nerf",
                                "summary": "Slower.", "raw_line": "raw" }] } },
                { "area": "bug_fixes", "buffs": 1, "nerfs": 0, "groups": {
                    "fixes": [{ "line": 3, "entities": [], "direction": "buff",
                                "summary": "Fixed a crash.", "raw_line": "raw" },
                              { "line": 4, "entities": [], "direction": "something_new",
                                "summary": "Fixed another.", "raw_line": "raw" }] } }
            ]
        }))
        .unwrap()
    }

    #[test]
    fn digest_counts_groups() {
        let digest = summary().digest();
        assert_eq!(
            digest,
            Digest {
                buffs: 1,
                nerfs: 1,
                reworks: 0,
                fixes: 2,
                total: 4
            }
        );
    }

    #[test]
    fn unknown_direction_is_unclear() {
        let summary = summary();
        let fixes = &summary.areas[1].groups["fixes"];
        assert_eq!(fixes[1].direction, Direction::Unclear);
    }

    #[test]
    fn relevance_matches_lowercase_entity_names() {
        let names: HashSet<String> = ["comet".to_owned()].into();
        assert_eq!(summary().relevant_count(&names), 1);
        assert_eq!(summary().relevant_count(&HashSet::new()), 0);
    }

    #[test]
    fn groups_come_out_in_display_order() {
        let summary = summary();
        let keys: Vec<_> = summary.areas[0].ordered_groups().map(|(k, _)| k).collect();
        assert_eq!(keys, ["buffs", "nerfs"]);
        // Both areas have two changes; the stable sort keeps their order.
        assert_eq!(summary.top_areas(2), ["Skills", "Bug fixes"]);
    }

    #[test]
    fn server_payloads_parse() {
        let detail: PostDetail = serde_json::from_value(serde_json::json!({
            "id": 7, "title": "T", "content_hash": "abc", "summary": null,
            "summary_markdown": null
        }))
        .unwrap();
        assert!(detail.summary.is_none());
        let list: PostList = serde_json::from_value(serde_json::json!({ "posts": [{
            "id": 7, "title": "T", "url": "https://x", "author": "GGG",
            "created_at": "2026-12-12T08:00:00Z", "processed_at": null,
            "line_count": null, "change_count": null, "complete": null,
            "skipped_reason": "too long"
        }] }))
        .unwrap();
        assert_eq!(list.posts[0].id, 7);
        let run: RunReport = serde_json::from_value(serde_json::json!({
            "fetched": 3, "processed": [{ "id": 7, "title": "T" }], "unchanged": 2
        }))
        .unwrap();
        assert_eq!(run.processed[0].id, 7);
    }
}
