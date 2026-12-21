//! Equipped items and socketed gems of a PoB build.

use crate::item::{ItemError, ParsedItem, parse_item};
use crate::xml::{ItemSet, PobDocument, RawGem, Skill, SkillSet, Slot};

const POE1_SLOTS: &[&str] = &[
    "Helmet",
    "Body Armour",
    "Gloves",
    "Boots",
    "Weapon 1",
    "Weapon 2",
    "Amulet",
    "Ring 1",
    "Ring 2",
    "Belt",
    "Flask 1",
    "Flask 2",
    "Flask 3",
    "Flask 4",
    "Flask 5",
];

const POE2_SLOTS: &[&str] = &[
    "Helmet",
    "Body Armour",
    "Gloves",
    "Boots",
    "Weapon 1",
    "Weapon 2",
    "Weapon 1 Swap",
    "Weapon 2 Swap",
    "Amulet",
    "Ring 1",
    "Ring 2",
    "Belt",
    "Charm 1",
    "Charm 2",
    "Charm 3",
    "Flask 1",
    "Flask 2",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Gem {
    pub name: String,
    pub level: u32,
    pub quality: u32,
}

/// A main skill gem and its supports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillGroup {
    pub skill: Gem,
    pub supports: Vec<Gem>,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquippedItem {
    pub slot: String,
    pub item: ParsedItem,
    /// Gem groups the build ties to this slot.
    pub skills: Vec<SkillGroup>,
}

#[derive(Debug, thiserror::Error)]
pub enum GearError {
    #[error("slot {slot:?} item {id}: {source}")]
    Item {
        slot: String,
        id: u32,
        source: ItemError,
    },
}

/// Equipped items of one item set, in slot order. `item_set_id` of `None` selects the build's
/// active set. Empty slots are omitted.
pub fn extract(
    doc: &PobDocument,
    item_set_id: Option<&str>,
) -> Result<Vec<EquippedItem>, GearError> {
    let slots = resolve_slots(doc, item_set_id);
    let skills = resolve_skill_groups(doc, item_set_id);
    let order = if doc.game_id.eq_ignore_ascii_case("PoE2") {
        POE2_SLOTS
    } else {
        POE1_SLOTS
    };

    let mut out = Vec::new();
    for slot in order {
        let Some(id) = slots.iter().find(|s| s.name == *slot).map(|s| s.item_id) else {
            continue;
        };
        let Some(raw) = doc.items.item_list.iter().find(|i| i.id == id) else {
            continue;
        };
        if id == 0 || raw.text.trim().is_empty() {
            continue;
        }
        let item = parse_item(&raw.text).map_err(|source| GearError::Item {
            slot: (*slot).to_owned(),
            id,
            source,
        })?;
        let skills = skills
            .iter()
            .filter(|(s, _)| s == slot)
            .map(|(_, group)| group.clone())
            .collect();
        out.push(EquippedItem {
            slot: (*slot).to_owned(),
            item,
            skills,
        });
    }
    Ok(out)
}

fn resolve_slots<'a>(doc: &'a PobDocument, wanted: Option<&str>) -> &'a [Slot] {
    let items = &doc.items;
    let id = wanted
        .filter(|id| !id.is_empty())
        .or(Some(items.active_item_set.as_str()).filter(|id| !id.is_empty()))
        .unwrap_or("1");
    if let Some(set) = items.item_sets.iter().find(|s| s.id == id) {
        return &set.slots;
    }
    &items.legacy_slots
}

/// Skill groups tied to a slot, as (slot, group). The skill set shares its id with the item set.
fn resolve_skill_groups(doc: &PobDocument, wanted: Option<&str>) -> Vec<(String, SkillGroup)> {
    let skills: &[Skill] = match resolve_skill_set(doc, wanted) {
        Some(set) => &set.skills,
        None => &doc.skills.skill_list,
    };
    skills
        .iter()
        .filter(|s| !s.slot.is_empty() && !s.gems.is_empty())
        .map(|s| {
            let group = SkillGroup {
                skill: to_gem(&s.gems[0]),
                supports: s.gems[1..].iter().map(to_gem).collect(),
                enabled: s.enabled,
            };
            (s.slot.clone(), group)
        })
        .collect()
}

fn resolve_skill_set<'a>(doc: &'a PobDocument, wanted: Option<&str>) -> Option<&'a SkillSet> {
    let sets = &doc.skills.skill_sets;
    if let Some(id) = wanted.filter(|id| !id.is_empty())
        && let Some(set) = sets.iter().find(|s| s.id == id)
    {
        return Some(set);
    }
    let active = Some(doc.skills.active_skill_set.as_str())
        .filter(|id| !id.is_empty())
        .unwrap_or("1");
    sets.iter().find(|s| s.id == active)
}

fn to_gem(gem: &RawGem) -> Gem {
    let name = if gem.name_spec.is_empty() {
        &gem.skill_id
    } else {
        &gem.name_spec
    };
    Gem {
        name: name.clone(),
        level: gem.level,
        quality: gem.quality,
    }
}

/// An item set the build contains.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetInfo {
    pub id: String,
    pub title: String,
    pub active: bool,
}

/// Everything the app shows about one build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildSummary {
    pub class_name: String,
    pub ascendancy: String,
    pub level: u32,
    pub game: String,
    pub item_sets: Vec<SetInfo>,
    pub item_set_id: String,
    pub items: Vec<EquippedItem>,
    /// Main skill of each group with a gem, including groups not tied to a slot.
    pub skill_groups: Vec<SkillGroup>,
    /// Resistance totals PoB calculated on save, with gear, passive tree and the config's
    /// penalty. `None` when the export has none, or for an item set other than the one PoB had
    /// active, since the saved totals are for that set.
    pub pob_resistances: Option<PobResistances>,
}

/// Resistance totals from the export's `<PlayerStat>` elements.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PobResistances {
    pub fire: i32,
    pub cold: i32,
    pub lightning: i32,
    pub chaos: i32,
    /// The elemental penalty the totals include, such as -40 for Act 5.
    pub penalty: i32,
}

/// PoB's default when the config has no `resistancePenalty` input: endgame, -60%.
const DEFAULT_RESISTANCE_PENALTY: i32 = -60;

fn pob_resistances(doc: &PobDocument) -> Option<PobResistances> {
    let stat = |name| doc.player_stat(name).map(|v| v.round() as i32);
    Some(PobResistances {
        fire: stat("FireResist")?,
        cold: stat("ColdResist")?,
        lightning: stat("LightningResist")?,
        chaos: stat("ChaosResist")?,
        penalty: doc
            .config_number("resistancePenalty")
            .map_or(DEFAULT_RESISTANCE_PENALTY, |v| v.round() as i32),
    })
}

/// Summarises the build for one item set (`None` for the active set).
pub fn summarize(doc: &PobDocument, item_set_id: Option<&str>) -> Result<BuildSummary, GearError> {
    let active = Some(doc.items.active_item_set.as_str())
        .filter(|id| !id.is_empty())
        .unwrap_or("1");
    let selected = item_set_id.filter(|id| !id.is_empty()).unwrap_or(active);
    let item_sets = doc
        .items
        .item_sets
        .iter()
        .map(|set: &ItemSet| SetInfo {
            id: set.id.clone(),
            title: if set.title.is_empty() {
                format!("Set {}", set.id)
            } else {
                set.title.clone()
            },
            active: set.id == active,
        })
        .collect();
    let skill_groups = resolve_skill_set(doc, Some(selected))
        .map_or(&doc.skills.skill_list, |set| &set.skills)
        .iter()
        .filter(|s| !s.gems.is_empty())
        .map(|s| SkillGroup {
            skill: to_gem(&s.gems[0]),
            supports: s.gems[1..].iter().map(to_gem).collect(),
            enabled: s.enabled,
        })
        .collect();
    Ok(BuildSummary {
        class_name: doc.build.class_name.clone(),
        ascendancy: doc.build.ascend_class_name.clone(),
        level: doc.build.level.parse().unwrap_or(0),
        game: doc.game_id.clone(),
        item_sets,
        item_set_id: selected.to_owned(),
        items: extract(doc, Some(selected))?,
        skill_groups,
        pob_resistances: (selected == active).then(|| pob_resistances(doc)).flatten(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::{decode, encode};

    const XML: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding>
  <Build level="100" className="Witch" ascendClassName="Elementalist"/>
  <Items activeItemSet="2">
    <Item id="1">
Rarity: UNIQUE
Shavronne's Wrappings
Occultist's Vestment
--------
Sockets: B-B-B-B-B-B
--------
Implicits: 0
+(1-4) to Level of Socketed Gems
</Item>
    <Item id="2">
Rarity: RARE
Gloom Visor
Bone Circlet
--------
Implicits: 0
+80 to maximum Life
</Item>
    <ItemSet id="1" title="Leveling"><Slot name="Helmet" itemId="2"/></ItemSet>
    <ItemSet id="2"><Slot name="Body Armour" itemId="1"/><Slot name="Helmet" itemId="2"/><Slot name="Belt" itemId="0"/></ItemSet>
  </Items>
  <Skills activeSkillSet="2">
    <SkillSet id="2">
      <Skill slot="Body Armour" enabled="true">
        <Gem skillId="BladeVortex" nameSpec="Blade Vortex" level="20" quality="20"/>
        <Gem skillId="SupportAddedFireDamage" nameSpec="Added Fire Damage" level="20"/>
      </Skill>
      <Skill enabled="true"><Gem skillId="Frostbolt" level="1"/></Skill>
    </SkillSet>
  </Skills>
</PathOfBuilding>"#;

    #[test]
    fn extracts_active_set_in_slot_order_with_gems() {
        let doc = decode(&encode(XML)).unwrap();
        let items = extract(&doc, None).unwrap();
        let slots: Vec<_> = items.iter().map(|i| i.slot.as_str()).collect();
        assert_eq!(slots, ["Helmet", "Body Armour"]);
        let body = &items[1];
        assert_eq!(body.skills.len(), 1);
        assert_eq!(body.skills[0].skill.name, "Blade Vortex");
        assert_eq!(body.skills[0].supports[0].name, "Added Fire Damage");
        assert!(items[0].skills.is_empty());
    }

    #[test]
    fn selects_another_item_set() {
        let doc = decode(&encode(XML)).unwrap();
        let items = extract(&doc, Some("1")).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].slot, "Helmet");
    }

    #[test]
    fn summary_lists_sets_and_ungrouped_skills() {
        let doc = decode(&encode(XML)).unwrap();
        let summary = summarize(&doc, None).unwrap();
        assert_eq!(summary.class_name, "Witch");
        assert_eq!(summary.ascendancy, "Elementalist");
        assert_eq!(summary.level, 100);
        assert_eq!(summary.item_set_id, "2");
        assert_eq!(summary.item_sets[0].title, "Leveling");
        assert_eq!(summary.item_sets[1].title, "Set 2");
        assert!(summary.item_sets[1].active);
        // The Frostbolt group has no slot but still appears.
        assert_eq!(summary.skill_groups.len(), 2);
    }

    #[test]
    fn legacy_builds_without_sets() {
        let xml = r#"<PathOfBuilding><Items><Item id="1">Rarity: NORMAL
Iron Ring</Item><Slot name="Ring 1" itemId="1"/></Items></PathOfBuilding>"#;
        let doc = decode(&encode(xml)).unwrap();
        let items = extract(&doc, None).unwrap();
        assert_eq!(items[0].item.name, "Iron Ring");
    }
}
