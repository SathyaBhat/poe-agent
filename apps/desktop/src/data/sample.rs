//! Sample patch posts, shown until a server is connected. The summaries are shaped like the
//! server's, so the feed renders them with the same code.

use super::patches::{Entry, PostListItem, Summary};

/// A few patch posts, for running without a server.
pub fn patches() -> Vec<Entry> {
    let json = serde_json::json!([
        {
            "post": { "id": 3, "title": "Patch Notes 1.0.2 - Hotfix", "url": "https://www.pathofexile.com/forum/view-forum/2212",
                      "author": "GGG", "created_at": "2026-12-14T03:12:00Z", "processed_at": "2026-12-14T09:00:00Z",
                      "line_count": 6, "change_count": 6, "complete": true, "skipped_reason": null },
            "summary": { "areas": [
                { "area": "skills", "buffs": 1, "nerfs": 2, "groups": {
                    "nerfs": [
                        { "line": 1, "entities": ["Comet"], "direction": "nerf", "summary": "Comet's base cast time rose from 1 to 2.4 seconds.", "raw_line": "Comet: Now has 2.4 seconds Base Cast Time (previously 1 second)." },
                        { "line": 2, "entities": ["Tempest Flurry"], "direction": "nerf", "summary": "Tempest Flurry's damage multiplier fell from 160% to 140%.", "raw_line": "Tempest Flurry: Reduced damage multiplier from 160% to 140%." }
                    ],
                    "buffs": [
                        { "line": 3, "entities": ["Ball Lightning"], "direction": "buff", "summary": "Ball Lightning projectiles now hit 20% more often.", "raw_line": "Ball Lightning: Increased hit frequency by 20%." }
                    ] } },
                { "area": "unique_items", "buffs": 1, "nerfs": 0, "groups": {
                    "buffs": [
                        { "line": 4, "entities": ["Stellar Amulet of the Storm"], "direction": "buff", "summary": "The amulet's all-resistance bonus rose from 6% to 8%.", "raw_line": "Stellar Amulet of the Storm: Increased resistance to 8%." }
                    ] } },
                { "area": "bug_fixes", "buffs": 0, "nerfs": 0, "groups": {
                    "fixes": [
                        { "line": 5, "entities": [], "direction": "neutral", "summary": "Fixed a crash when opening the passive tree while dead.", "raw_line": "Fixed a crash when opening the passive tree while dead." },
                        { "line": 6, "entities": [], "direction": "neutral", "summary": "Fixed Rapid Shot ignoring the attack speed of crossbows.", "raw_line": "Fixed Rapid Shot ignoring the attack speed of crossbows." }
                    ] } }
            ] }
        },
        {
            "post": { "id": 2, "title": "Patch Notes 1.0.1 - Hotfix", "url": "https://www.pathofexile.com/forum/view-forum/2212",
                      "author": "GGG", "created_at": "2026-12-11T05:40:00Z", "processed_at": "2026-12-11T09:00:00Z",
                      "line_count": 4, "change_count": 4, "complete": true, "skipped_reason": null },
            "summary": { "areas": [
                { "area": "ascendancies", "buffs": 1, "nerfs": 0, "groups": {
                    "reworks": [
                        { "line": 1, "entities": ["Invoker"], "direction": "mixed", "summary": "Invoker's Elemental Conflux passive now rotates every 6 seconds instead of 4.", "raw_line": "Invoker: Reworked Elemental Conflux." }
                    ],
                    "buffs": [
                        { "line": 2, "entities": ["Stormweaver"], "direction": "buff", "summary": "Stormweaver's Shock effect rose by 10%.", "raw_line": "Stormweaver: 10% increased Shock effect." }
                    ] } },
                { "area": "mechanics", "buffs": 0, "nerfs": 1, "groups": {
                    "nerfs": [
                        { "line": 3, "entities": ["Freeze"], "direction": "nerf", "summary": "Freeze duration against bosses was cut by 25%.", "raw_line": "Freeze: Reduced duration against bosses." }
                    ] } }
            ] }
        },
        {
            "post": { "id": 1, "title": "Path of Exile 2: 1.0.0 Release Notes", "url": "https://www.pathofexile.com/forum/view-forum/2212",
                      "author": "GGG", "created_at": "2026-12-05T02:00:00Z", "processed_at": null,
                      "line_count": 2007, "change_count": null, "complete": null,
                      "skipped_reason": "2007 lines is over the limit of 500; extraction needs a manual go-ahead" },
            "summary": null
        }
    ]);
    let entries: Vec<serde_json::Value> = serde_json::from_value(json).expect("sample is a list");
    entries
        .into_iter()
        .map(|e| Entry {
            post: serde_json::from_value::<PostListItem>(e["post"].clone()).expect("sample post"),
            summary: serde_json::from_value::<Option<Summary>>(e["summary"].clone())
                .expect("sample summary"),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn sample_patches_parse_and_match_a_build() {
        let entries = patches();
        assert_eq!(entries.len(), 3);
        let names: HashSet<String> = ["comet", "ball lightning", "stellar amulet of the storm"]
            .map(String::from)
            .into();
        let summary = entries[0].summary.as_ref().unwrap();
        assert_eq!(summary.relevant_count(&names), 3);
        assert!(entries[2].summary.is_none());
    }
}
