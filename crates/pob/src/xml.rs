//! The parts of a PoB XML document the app reads.

use serde::Deserialize;

/// Root `<PathOfBuilding>` (or `<PathOfBuilding2>`) element.
#[derive(Debug, Default, Deserialize)]
pub struct PobDocument {
    #[serde(rename = "@gameId", default)]
    pub game_id: String,
    #[serde(rename = "Build", default)]
    pub build: BuildInfo,
    #[serde(rename = "Items", default)]
    pub items: Items,
    #[serde(rename = "Skills", default)]
    pub skills: Skills,
}

/// High-level build metadata.
#[derive(Debug, Default, Deserialize)]
pub struct BuildInfo {
    #[serde(rename = "@level", default)]
    pub level: String,
    #[serde(rename = "@className", default)]
    pub class_name: String,
    #[serde(rename = "@ascendClassName", default)]
    pub ascend_class_name: String,
}

/// `<Items>`: every item the build knows and the sets that equip them.
#[derive(Debug, Default, Deserialize)]
pub struct Items {
    #[serde(rename = "@activeItemSet", default)]
    pub active_item_set: String,
    #[serde(rename = "Item", default)]
    pub item_list: Vec<RawItem>,
    /// Slots outside any set, from builds that predate item sets.
    #[serde(rename = "Slot", default)]
    pub legacy_slots: Vec<Slot>,
    #[serde(rename = "ItemSet", default)]
    pub item_sets: Vec<ItemSet>,
}

/// An item as the tooltip text stored in `<Item id="N">`.
#[derive(Debug, Default, Deserialize)]
pub struct RawItem {
    #[serde(rename = "@id", default)]
    pub id: u32,
    #[serde(rename = "$text", default)]
    pub text: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct Slot {
    #[serde(rename = "@name", default)]
    pub name: String,
    #[serde(rename = "@itemId", default)]
    pub item_id: u32,
}

#[derive(Debug, Default, Deserialize)]
pub struct ItemSet {
    #[serde(rename = "@id", default)]
    pub id: String,
    #[serde(rename = "@title", default)]
    pub title: String,
    #[serde(rename = "Slot", default)]
    pub slots: Vec<Slot>,
}

#[derive(Debug, Default, Deserialize)]
pub struct Skills {
    #[serde(rename = "@activeSkillSet", default)]
    pub active_skill_set: String,
    /// Skills outside any set, from builds that predate skill sets.
    #[serde(rename = "Skill", default)]
    pub skill_list: Vec<Skill>,
    #[serde(rename = "SkillSet", default)]
    pub skill_sets: Vec<SkillSet>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SkillSet {
    #[serde(rename = "@id", default)]
    pub id: String,
    #[serde(rename = "Skill", default)]
    pub skills: Vec<Skill>,
}

/// Linked gems: the main gem first, then its supports. `slot` is set only when the user tied the
/// group to a gear slot.
#[derive(Debug, Default, Deserialize)]
pub struct Skill {
    #[serde(rename = "@slot", default)]
    pub slot: String,
    #[serde(rename = "@enabled", default)]
    pub enabled: bool,
    #[serde(rename = "Gem", default)]
    pub gems: Vec<RawGem>,
}

#[derive(Debug, Default, Deserialize)]
pub struct RawGem {
    #[serde(rename = "@skillId", default)]
    pub skill_id: String,
    #[serde(rename = "@nameSpec", default)]
    pub name_spec: String,
    #[serde(rename = "@level", default)]
    pub level: u32,
    #[serde(rename = "@quality", default)]
    pub quality: u32,
}
