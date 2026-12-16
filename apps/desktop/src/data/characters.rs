//! Characters and their builds, as the views show them, and how they are saved.
//!
//! A build comes from a Path of Building export (gear the app reviews) or from a PoE2 Build
//! Planner file (a guide's plan with advice per slot). Only the source text is saved. Everything
//! else is derived from it when the app starts.

use std::collections::HashSet;
use std::path::Path;

use pob::build_file::{BuildFile, gem_name};
use pob::{BuildReport, BuildSummary, Rarity, SkillGroup, analyze, decode, summarize};
use serde::{Deserialize, Serialize};

/// Where a build came from. This is what gets saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Source {
    /// A Path of Building share code.
    Pob { code: String },
    /// The text of a Build Planner `.build` file.
    BuildFile { json: String },
}

#[derive(Debug, Clone)]
pub enum Kind {
    /// Gear from a PoB export, reviewed by the app.
    Gear {
        summary: BuildSummary,
        report: BuildReport,
    },
    /// A guide's plan: skills, passives and advice for each inventory slot.
    Plan(BuildFile),
}

#[derive(Debug, Clone)]
pub struct BuildEntry {
    pub name: String,
    pub source: Source,
    pub kind: Kind,
}

impl BuildEntry {
    pub fn from_source(source: Source) -> Result<Self, String> {
        match &source {
            Source::Pob { code } => {
                let doc = decode(code).map_err(|e| e.to_string())?;
                let summary = summarize(&doc, None).map_err(|e| e.to_string())?;
                if summary.items.is_empty() && summary.skill_groups.is_empty() {
                    return Err("It has no gear or skills in it.".into());
                }
                let report = analyze(&summary);
                let name = main_skill(&summary)
                    .map(|g| g.skill.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| summary.class_name.clone());
                let name = if name.is_empty() {
                    "Build".to_owned()
                } else {
                    name
                };
                Ok(Self {
                    name,
                    kind: Kind::Gear { summary, report },
                    source,
                })
            }
            Source::BuildFile { json } => {
                let plan = pob::build_file::parse(json).map_err(|e| e.to_string())?;
                Ok(Self {
                    name: plan.name.clone(),
                    kind: Kind::Plan(plan),
                    source,
                })
            }
        }
    }

    /// The class, or the ascendancy once the build has one.
    pub fn label(&self) -> String {
        match &self.kind {
            Kind::Gear { summary, .. } => {
                if summary.ascendancy.is_empty() {
                    summary.class_name.clone()
                } else {
                    summary.ascendancy.clone()
                }
            }
            Kind::Plan(plan) => plan
                .ascendancy
                .clone()
                .unwrap_or_else(|| "Build file".to_owned()),
        }
    }

    pub fn level(&self) -> Option<u32> {
        match &self.kind {
            Kind::Gear { summary, .. } => Some(summary.level).filter(|l| *l > 0),
            Kind::Plan(_) => None,
        }
    }

    pub fn is_plan(&self) -> bool {
        matches!(self.kind, Kind::Plan(_))
    }

    pub fn weak_count(&self) -> usize {
        match &self.kind {
            Kind::Gear { report, .. } => report.weak_count(),
            Kind::Plan(_) => 0,
        }
    }

    /// The character this build goes under when the user doesn't name one.
    pub fn default_character_name(&self) -> String {
        let label = self.label();
        if label.is_empty() || label == "Build file" {
            "Character".to_owned()
        } else {
            label
        }
    }

    /// The main skill of a gear build: the first enabled group, else the first.
    pub fn main_skill(&self) -> Option<&SkillGroup> {
        match &self.kind {
            Kind::Gear { summary, .. } => main_skill(summary),
            Kind::Plan(_) => None,
        }
    }

    /// Lowercase names that a patch change can be about: gems, unique items and the ascendancy.
    pub fn watch_names(&self) -> HashSet<String> {
        let mut names = HashSet::new();
        match &self.kind {
            Kind::Gear { summary, .. } => {
                for group in &summary.skill_groups {
                    names.insert(group.skill.name.to_lowercase());
                    names.extend(group.supports.iter().map(|g| g.name.to_lowercase()));
                }
                for equipped in &summary.items {
                    if equipped.item.rarity == Rarity::Unique {
                        names.insert(equipped.item.name.to_lowercase());
                    }
                }
                if !summary.ascendancy.is_empty() {
                    names.insert(summary.ascendancy.to_lowercase());
                }
            }
            Kind::Plan(plan) => {
                for skill in &plan.skills {
                    names.insert(gem_name(&skill.id).to_lowercase());
                    names.extend(
                        skill
                            .supports
                            .iter()
                            .map(|s| gem_name(&s.id).to_lowercase()),
                    );
                }
                names.extend(
                    plan.slots
                        .iter()
                        .filter_map(|s| s.unique_name.as_ref())
                        .map(|n| n.to_lowercase()),
                );
                if let Some(ascendancy) = &plan.ascendancy {
                    names.insert(ascendancy.to_lowercase());
                }
            }
        }
        names
    }
}

fn main_skill(summary: &BuildSummary) -> Option<&SkillGroup> {
    let groups = &summary.skill_groups;
    groups.iter().find(|g| g.enabled).or_else(|| groups.first())
}

#[derive(Debug, Clone)]
pub struct Character {
    pub name: String,
    pub builds: Vec<BuildEntry>,
}

impl Character {
    pub fn initial(&self) -> String {
        self.name
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default()
    }

    /// "Stormweaver 94", or just the class when no build has a level.
    pub fn summary_line(&self) -> String {
        let Some(first) = self.builds.first() else {
            return String::new();
        };
        match first.level() {
            Some(level) => format!("{} {level}", first.label()),
            None => first.label(),
        }
    }
}

/// Adds a build to the character with this name (any letter case), creating the character if
/// needed. Returns the character and build indexes. A build with the same source is not added
/// twice, and a build whose name is taken gets a number.
pub fn add_build(
    characters: &mut Vec<Character>,
    name: &str,
    mut build: BuildEntry,
) -> (usize, usize) {
    let name = name.trim();
    let existing = characters
        .iter()
        .position(|c| c.name.eq_ignore_ascii_case(name));
    let Some(index) = existing else {
        characters.push(Character {
            name: name.to_owned(),
            builds: vec![build],
        });
        return (characters.len() - 1, 0);
    };
    let builds = &mut characters[index].builds;
    if let Some(same) = builds.iter().position(|b| b.source == build.source) {
        return (index, same);
    }
    let base = build.name.clone();
    let mut number = 2;
    while builds
        .iter()
        .any(|b| b.name.eq_ignore_ascii_case(&build.name))
    {
        build.name = format!("{base} ({number})");
        number += 1;
    }
    builds.push(build);
    (index, builds.len() - 1)
}

/// Removes a build, and its character when that was the last build.
pub fn remove_build(characters: &mut Vec<Character>, character: usize, build: usize) {
    let Some(entry) = characters.get_mut(character) else {
        return;
    };
    if build < entry.builds.len() {
        entry.builds.remove(build);
    }
    if entry.builds.is_empty() {
        characters.remove(character);
    }
}

#[derive(Serialize, Deserialize)]
struct Saved {
    characters: Vec<SavedCharacter>,
}

#[derive(Serialize, Deserialize)]
struct SavedCharacter {
    name: String,
    builds: Vec<Source>,
}

/// Reads the saved characters. A file that can't be read is moved to `.bak` so the next save
/// doesn't overwrite it. A build that no longer parses is skipped and logged.
pub fn load_from(path: &Path) -> Vec<Character> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let saved: Saved = match serde_json::from_str(&text) {
        Ok(saved) => saved,
        Err(error) => {
            let backup = path.with_extension("json.bak");
            tracing::warn!(%error, ?backup, "saved characters are unreadable; keeping a backup");
            let _ = std::fs::rename(path, backup);
            return Vec::new();
        }
    };
    let mut characters = Vec::new();
    for saved in saved.characters {
        for source in saved.builds {
            match BuildEntry::from_source(source) {
                Ok(build) => {
                    add_build(&mut characters, &saved.name, build);
                }
                Err(error) => tracing::warn!(%error, character = saved.name, "skipping a build"),
            }
        }
    }
    characters
}

/// Writes the characters through a temporary file, so an interrupted save can't leave a
/// half-written file.
pub fn save_to(path: &Path, characters: &[Character]) -> Result<(), String> {
    let saved = Saved {
        characters: characters
            .iter()
            .map(|c| SavedCharacter {
                name: c.name.clone(),
                builds: c.builds.iter().map(|b| b.source.clone()).collect(),
            })
            .collect(),
    };
    let text = serde_json::to_string_pretty(&saved).map_err(|e| e.to_string())?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Couldn't create {dir:?}: {e}"))?;
    }
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, text).map_err(|e| format!("Couldn't save your characters: {e}"))?;
    std::fs::rename(&temp, path).map_err(|e| format!("Couldn't save your characters: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const POB_XML: &str = r#"<PathOfBuilding gameId="PoE2"><Build level="90" className="Sorceress" ascendClassName="Stormweaver"/>
<Items activeItemSet="1">
<Item id="1">Rarity: RARE
Dread Crown
Sorcerer Hat
Item Level: 82
Implicits: 0
+78 to maximum Energy Shield
+31% to Fire Resistance</Item>
<Item id="2">Rarity: UNIQUE
Stellar Amulet of the Storm
Stellar Amulet
Implicits: 0
+8% to all Elemental Resistances</Item>
<ItemSet id="1"><Slot name="Helmet" itemId="1"/><Slot name="Amulet" itemId="2"/></ItemSet></Items>
<Skills activeSkillSet="1"><SkillSet id="1"><Skill slot="Helmet" enabled="true">
<Gem nameSpec="Ball Lightning" level="20"/><Gem nameSpec="Spell Echo" level="18"/></Skill></SkillSet></Skills></PathOfBuilding>"#;

    const PLAN: &str = r#"{"name": "Earthquake Warrior", "author": "Guide", "ascendancy": "Titan",
        "skills": [{"id": "Metadata/Items/Gems/SkillGemEarthquake",
                    "support_skills": ["Metadata/Items/Gems/SupportGemFastForward"]}],
        "inventory_slots": [{"inventory_id": "Weapon1", "unique_name": "Kalandra's Touch",
                             "additional_text": "<b>{ Look for }\n1. +# to maximum Life"}]}"#;

    fn pob_build() -> BuildEntry {
        BuildEntry::from_source(Source::Pob {
            code: pob::encode(POB_XML),
        })
        .unwrap()
    }

    fn plan_build() -> BuildEntry {
        BuildEntry::from_source(Source::BuildFile { json: PLAN.into() }).unwrap()
    }

    #[test]
    fn pob_and_plan_builds_are_named_and_labelled() {
        let gear = pob_build();
        assert_eq!(gear.name, "Ball Lightning");
        assert_eq!(gear.label(), "Stormweaver");
        assert_eq!(gear.level(), Some(90));
        assert_eq!(gear.default_character_name(), "Stormweaver");
        assert!(gear.weak_count() >= 1);

        let plan = plan_build();
        assert_eq!(plan.name, "Earthquake Warrior");
        assert_eq!(plan.label(), "Titan");
        assert_eq!(plan.level(), None);
        assert_eq!(plan.weak_count(), 0);
    }

    #[test]
    fn watch_names_cover_gems_uniques_and_ascendancy() {
        let gear = pob_build().watch_names();
        for name in [
            "ball lightning",
            "spell echo",
            "stellar amulet of the storm",
            "stormweaver",
        ] {
            assert!(gear.contains(name), "{name}");
        }
        let plan = plan_build().watch_names();
        for name in ["earthquake", "fast forward", "kalandra's touch", "titan"] {
            assert!(plan.contains(name), "{name}");
        }
    }

    #[test]
    fn bad_sources_give_errors() {
        let empty = r#"<PathOfBuilding><Build level="1"/></PathOfBuilding>"#;
        let err = |source| BuildEntry::from_source(source).unwrap_err();
        assert!(err(Source::Pob { code: "!!!".into() }).contains("base64"));
        assert!(
            err(Source::Pob {
                code: pob::encode(empty)
            })
            .contains("no gear")
        );
        assert!(err(Source::BuildFile { json: "{}".into() }).contains("no name"));
    }

    #[test]
    fn adding_groups_by_name_and_skips_duplicates() {
        let mut characters = Vec::new();
        assert_eq!(
            add_build(&mut characters, "Stormweaver", pob_build()),
            (0, 0)
        );
        // Same source again: not added twice.
        assert_eq!(
            add_build(&mut characters, "stormweaver", pob_build()),
            (0, 0)
        );
        // A different source goes under the same character.
        assert_eq!(
            add_build(&mut characters, "STORMWEAVER", plan_build()),
            (0, 1)
        );
        // A different PoB with the same main skill gets a number.
        let other = BuildEntry::from_source(Source::Pob {
            code: pob::encode(&POB_XML.replace("level=\"90\"", "level=\"91\"")),
        })
        .unwrap();
        assert_eq!(add_build(&mut characters, "Stormweaver", other), (0, 2));
        assert_eq!(characters[0].builds[2].name, "Ball Lightning (2)");
        assert_eq!(add_build(&mut characters, "Other", plan_build()), (1, 0));
        assert_eq!(characters.len(), 2);
        assert_eq!(characters[0].summary_line(), "Stormweaver 90");
        assert_eq!(characters[0].initial(), "S");
    }

    #[test]
    fn a_guide_and_a_pob_build_compare_end_to_end() {
        use pob::compare::{Verdict, compare_skills, compare_slot};

        // The guide wants a Helmet with Energy Shield and Cold Resistance, and a unique amulet.
        let guide = BuildEntry::from_source(Source::BuildFile {
            json: r#"{"name": "Guide", "skills": [
                {"id": "Metadata/Items/Gems/SkillGemBallLightning",
                 "support_skills": ["Metadata/Items/Gems/SupportGemSpellEcho",
                                    "Metadata/Items/Gems/SupportGemMeatShield"]}],
              "inventory_slots": [
                {"inventory_id": "Helm", "additional_text": "<b>{ Look for }\n1. +# to maximum Energy Shield\n2. +#% to Cold Resistance"},
                {"inventory_id": "Amulet", "unique_name": "Stellar Amulet of the Storm"}]}"#
                .into(),
        })
        .unwrap();
        let gear = pob_build();
        let (Kind::Plan(plan), Kind::Gear { summary, .. }) = (&guide.kind, &gear.kind) else {
            panic!("one guide and one gear build");
        };

        let helmet = plan
            .slots
            .iter()
            .find(|s| s.inventory_id == "Helm")
            .unwrap();
        let helmet = compare_slot(helmet, &summary.items);
        assert_eq!(helmet.equipped.as_deref(), Some("Dread Crown"));
        // The crown has Energy Shield but no Cold Resistance.
        assert_eq!((helmet.found(), helmet.asked()), (1, 2));
        assert_eq!(helmet.verdict(), Verdict::Partial);

        let amulet = plan
            .slots
            .iter()
            .find(|s| s.inventory_id == "Amulet")
            .unwrap();
        assert_eq!(
            compare_slot(amulet, &summary.items).verdict(),
            Verdict::Match
        );

        let skills = compare_skills(plan, &summary.skill_groups);
        assert!(skills[0].have);
        assert_eq!(
            skills[0].supports,
            [
                ("Spell Echo".to_owned(), true),
                ("Meat Shield".to_owned(), false)
            ]
        );

        // The pair is found from either side.
        let mut characters = Vec::new();
        add_build(&mut characters, "Me", gear);
        add_build(&mut characters, "Me", guide);
        let builds = &characters[0].builds;
        assert_ne!(builds[0].is_plan(), builds[1].is_plan());
    }

    #[test]
    fn removing_the_last_build_removes_the_character() {
        let mut characters = Vec::new();
        add_build(&mut characters, "A", pob_build());
        add_build(&mut characters, "A", plan_build());
        remove_build(&mut characters, 0, 0);
        assert_eq!(characters[0].builds.len(), 1);
        remove_build(&mut characters, 0, 0);
        assert!(characters.is_empty());
        remove_build(&mut characters, 3, 0);
    }

    #[test]
    fn saves_and_reloads_and_survives_damage() {
        let dir = std::env::temp_dir().join(format!("poe-agent-chars-{}", std::process::id()));
        let path = dir.join("characters.json");
        assert!(load_from(&path).is_empty());

        let mut characters = Vec::new();
        add_build(&mut characters, "Stormweaver", pob_build());
        add_build(&mut characters, "Stormweaver", plan_build());
        save_to(&path, &characters).unwrap();
        assert!(!path.with_extension("json.tmp").exists());

        let loaded = load_from(&path);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].builds.len(), 2);
        assert_eq!(loaded[0].builds[0].name, "Ball Lightning");
        assert_eq!(loaded[0].builds[1].source, characters[0].builds[1].source);

        std::fs::write(&path, "{ broken").unwrap();
        assert!(load_from(&path).is_empty());
        assert!(path.with_extension("json.bak").exists());
        assert!(!path.exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
