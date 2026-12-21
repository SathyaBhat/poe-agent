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
    #[serde(rename = "Config", default)]
    pub config: Config,
}

impl PobDocument {
    /// A `<PlayerStat>` value PoB calculated when it saved the build.
    pub fn player_stat(&self, stat: &str) -> Option<f64> {
        self.build
            .player_stats
            .iter()
            .find(|s| s.stat == stat)
            .and_then(|s| s.value.trim().parse().ok())
    }

    /// A numeric `<Input>` of the active config set.
    pub fn config_number(&self, name: &str) -> Option<f64> {
        let active = Some(self.config.active_config_set.as_str()).filter(|id| !id.is_empty());
        let set = self
            .config
            .config_sets
            .iter()
            .find(|s| active.is_none_or(|id| s.id == id))?;
        set.inputs
            .iter()
            .find(|i| i.name == name)
            .and_then(|i| i.number.trim().parse().ok())
    }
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
    /// Totals PoB calculated on save, such as `FireResist`.
    #[serde(rename = "PlayerStat", default)]
    pub player_stats: Vec<PlayerStat>,
}

#[derive(Debug, Default, Deserialize)]
pub struct PlayerStat {
    #[serde(rename = "@stat", default)]
    pub stat: String,
    #[serde(rename = "@value", default)]
    pub value: String,
}

/// `<Config>`: the Configuration tab, such as the act's resistance penalty.
#[derive(Debug, Default, Deserialize)]
pub struct Config {
    #[serde(rename = "@activeConfigSet", default)]
    pub active_config_set: String,
    #[serde(rename = "ConfigSet", default)]
    pub config_sets: Vec<ConfigSet>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ConfigSet {
    #[serde(rename = "@id", default)]
    pub id: String,
    #[serde(rename = "Input", default)]
    pub inputs: Vec<ConfigInput>,
}

#[derive(Debug, Default, Deserialize)]
pub struct ConfigInput {
    #[serde(rename = "@name", default)]
    pub name: String,
    #[serde(rename = "@number", default)]
    pub number: String,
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
