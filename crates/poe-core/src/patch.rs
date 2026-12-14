//! Patch changes extracted from patch-notes lines.
//!
//! Doc comments on these types are part of the JSON schema the extraction model sees, so they
//! say how to classify a line.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// A named game entity a change line is about.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct Entity {
    /// The entity's in-game name exactly as written in the line, without a trailing colon, for
    /// example "Ball Lightning", "Umbral Well" or "Apron of Emiran". One name per entity: list
    /// "Slim Mace" and "Flared Mace" as two entities.
    pub name: String,
    pub kind: EntityKind,
}

/// What sort of thing an entity is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    /// An active skill gem or a skill granted by something else.
    Skill,
    /// A support gem.
    Support,
    /// An ascendancy class or ascendancy passive skill.
    Ascendancy,
    /// A passive tree node, notable or keystone.
    Passive,
    /// A unique item.
    UniqueItem,
    /// An item base type, rune, modifier or other non-unique item.
    Item,
    /// A game mechanic, buff, ailment, charge or other effect, such as "Poison" or "Arcane Surge".
    Mechanic,
    /// A monster or boss.
    Monster,
    /// Atlas, maps, league mechanic or other endgame content.
    Endgame,
    /// User interface, controls or quality-of-life features.
    Interface,
    /// Anything else.
    Other,
}

/// What kind of change a line describes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    /// Something new was added.
    Added,
    /// Something was removed or can no longer be obtained.
    Removed,
    /// Values or behaviour were adjusted.
    Changed,
    /// The entity works in a substantially different way.
    Reworked,
    /// Only the name changed.
    Renamed,
    /// A bug fix.
    Fixed,
}

/// The effect of a change on players who use the entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Stronger, faster, cheaper, longer or otherwise better for the player.
    Buff,
    /// Weaker, slower, costlier, removed or otherwise worse for the player.
    Nerf,
    /// Some parts better and some worse, or one bonus swapped for a different one.
    Mixed,
    /// No change in power: new content, renames, clarifications and interface changes.
    Neutral,
    /// The line alone does not say, such as a heading like "Reworked Unique item: X".
    Unclear,
}

/// One change line, classified.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PatchChange {
    /// Position of the line among the post's change lines, in document order, starting at 0.
    pub line: usize,
    /// Heading path of the section the line is in.
    pub section_path: Vec<String>,
    /// Text of the enclosing bullets, outermost first.
    pub parents: Vec<String>,
    /// The line as written in the patch notes.
    pub raw_line: String,
    pub entities: Vec<Entity>,
    pub kind: ChangeKind,
    pub direction: Direction,
    /// One sentence restating the change, keeping the numbers from the line.
    pub summary: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patch_change_round_trips() {
        let change = PatchChange {
            line: 12,
            section_path: vec!["Skill Changes".into(), "Elemental Skill Changes".into()],
            parents: vec![],
            raw_line: "Comet: Now has 2.4 seconds Base Cast Time (previously 1 second).".into(),
            entities: vec![Entity {
                name: "Comet".into(),
                kind: EntityKind::Skill,
            }],
            kind: ChangeKind::Changed,
            direction: Direction::Nerf,
            summary: "Comet's base cast time rose from 1 to 2.4 seconds.".into(),
        };
        let json = serde_json::to_value(&change).unwrap();
        assert_eq!(json["entities"][0]["kind"], "skill");
        assert_eq!(json["direction"], "nerf");
        let back: PatchChange = serde_json::from_value(json).unwrap();
        assert_eq!(back, change);
    }
}
