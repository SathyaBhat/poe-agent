//! Compares the gear a character wears with a guide's Build Planner advice.
//!
//! A guide writes its advice for a slot as free text in `additional_text`, for example
//! "1. +# to maximum Life". There is no schema, so matching is approximate: a line is compared
//! with an item's modifiers by their words, with every number replaced by `#`. A modifier
//! satisfies a line when it contains all of the line's words. Flat and percent values stay
//! distinct ("+# to maximum Life" does not match "#% increased maximum Life"). A line the
//! matcher can't find may still be satisfied, so callers should present it as "not found", not
//! as "wrong".

use std::collections::{BTreeSet, HashSet};

use crate::build_file::{BuildFile, SlotHint, gem_name, split_words};
use crate::gear::{EquippedItem, SkillGroup};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdviceStatus {
    /// An item modifier contains all of the line's words.
    Found,
    /// The line reads like a modifier, but none on the item matches.
    NotFound,
    /// A heading or prose, not something to look for.
    Note,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdviceLine {
    pub text: String,
    pub status: AdviceStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UniqueCheck {
    /// The guide names no unique for this slot.
    NotAsked,
    Have,
    /// The guide names a unique and the character wears something else, or nothing.
    Differs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The guide gives nothing to check for this slot.
    NoAdvice,
    /// The guide has advice and the slot is empty.
    Empty,
    Match,
    Partial,
    Differs,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotComparison {
    /// The name of the equipped item, if the slot has one.
    pub equipped: Option<String>,
    pub unique: UniqueCheck,
    pub advice: Vec<AdviceLine>,
}

impl SlotComparison {
    /// Advice lines that read like modifiers.
    pub fn asked(&self) -> usize {
        self.advice
            .iter()
            .filter(|l| l.status != AdviceStatus::Note)
            .count()
    }

    pub fn found(&self) -> usize {
        self.advice
            .iter()
            .filter(|l| l.status == AdviceStatus::Found)
            .count()
    }

    pub fn verdict(&self) -> Verdict {
        let asked = self.asked();
        if asked == 0 && self.unique == UniqueCheck::NotAsked {
            return Verdict::NoAdvice;
        }
        if self.equipped.is_none() {
            return Verdict::Empty;
        }
        if self.unique == UniqueCheck::Differs {
            return Verdict::Differs;
        }
        if asked == 0 {
            return Verdict::Match;
        }
        match self.found() {
            0 => Verdict::Differs,
            n if n == asked => Verdict::Match,
            _ => Verdict::Partial,
        }
    }
}

/// Letters and digits in lower case, so "Body Armour", "BodyArmour" and "body_armour" agree.
pub fn norm(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// The game's inventory a guide names, as the slot Path of Building calls it and a label for
/// people.
///
/// The game names its inventories `Helm1`, `BodyArmour1`, `Weapon1`, `Offhand1`, and puts several
/// flasks or charms in one inventory at different `slot_x`. Path of Building says `Helmet`,
/// `Body Armour`, `Weapon 1`, `Weapon 2`, `Flask 2`. `Weapon1` and `Offhand1` are the main and
/// off hand of weapon set one (PoB's `Weapon 1` and `Weapon 2`), and `Weapon2` and `Offhand2` are
/// set two (PoB's swap slots).
pub fn resolve_slot(inventory_id: &str, x: u32) -> (String, String) {
    let id = inventory_id.trim();
    let base = id.trim_end_matches(|c: char| c.is_ascii_digit());
    let digits = &id[base.len()..];
    let number: u32 = if digits.is_empty() {
        1
    } else {
        digits.parse().unwrap_or(0)
    };
    let same = |name: &str| (name.to_owned(), name.to_owned());
    let numbered = |name: &str| same(&format!("{name} {}", number + x));
    match (norm(base).as_str(), number) {
        ("helm" | "helmet", 1) => same("Helmet"),
        ("bodyarmour" | "body", 1) => same("Body Armour"),
        ("gloves" | "glove", 1) => same("Gloves"),
        ("boots" | "boot", 1) => same("Boots"),
        ("amulet", 1) => same("Amulet"),
        ("belt", 1) => same("Belt"),
        ("ring", 1..) => numbered("Ring"),
        ("flask", 1..) => numbered("Flask"),
        ("charm", 1..) => numbered("Charm"),
        ("weapon", 1) => ("Weapon 1".to_owned(), "Main hand".to_owned()),
        ("weapon", 2) => ("Weapon 1 Swap".to_owned(), "Swap main hand".to_owned()),
        ("offhand", 1) => ("Weapon 2".to_owned(), "Off hand".to_owned()),
        ("offhand", 2) => ("Weapon 2 Swap".to_owned(), "Swap off hand".to_owned()),
        _ => {
            let label = split_words(id);
            (label.clone(), label)
        }
    }
}

/// A readable name for a guide's slot, such as "Main hand" or "Flask 2".
pub fn slot_label(hint: &SlotHint) -> String {
    resolve_slot(&hint.inventory_id, hint.x).1
}

/// A comparable form of a PoB slot name.
pub fn slot_key(name: &str) -> String {
    norm(name)
}

fn hint_key(hint: &SlotHint) -> String {
    slot_key(&resolve_slot(&hint.inventory_id, hint.x).0)
}

/// The equipped item in the slot a guide's hint is about.
pub fn find_equipped<'a>(hint: &SlotHint, items: &'a [EquippedItem]) -> Option<&'a EquippedItem> {
    let key = hint_key(hint);
    items.iter().find(|e| slot_key(&e.slot) == key)
}

/// The guide's hint for an equipped slot such as "Body Armour".
pub fn find_hint<'a>(plan: &'a BuildFile, slot: &str) -> Option<&'a SlotHint> {
    let key = slot_key(slot);
    plan.slots.iter().find(|h| hint_key(h) == key)
}

const STOP_WORDS: &[&str] = &[
    "to",
    "of",
    "a",
    "an",
    "the",
    "your",
    "and",
    "on",
    "with",
    "in",
    "for",
    "per",
    "by",
    "is",
    "are",
    "at",
    "increased",
];

/// The words of a modifier or advice line: lower case, every number or range replaced by `#`,
/// `%` kept next to its number, filler words dropped.
fn tokens(text: &str) -> BTreeSet<String> {
    let lower = text.to_lowercase().replace(['(', ')'], "");
    // "#% increased maximum Energy Shield" and "#% increased Energy Shield" name the same
    // affix, and guides use both. "maximum" still separates "+# to maximum Life" from
    // "+# to Life" and a maximum resistance from a resistance.
    let drop_maximum = lower.contains("increased");
    let mut spaced = String::with_capacity(lower.len());
    let mut chars = lower.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            // "54", "1.5" and "20-30" are each one number.
            while chars
                .peek()
                .is_some_and(|n| n.is_ascii_digit() || matches!(n, '.' | '-' | '\u{2013}'))
            {
                chars.next();
            }
            spaced.push('#');
        } else if c.is_alphanumeric() || matches!(c, '#' | '%') {
            spaced.push(c);
        } else {
            spaced.push(' ');
        }
    }
    spaced
        .split_whitespace()
        .filter(|t| !STOP_WORDS.contains(t) && !(drop_maximum && *t == "maximum"))
        .map(str::to_owned)
        .collect()
}

/// Whether a modifier's words cover the advice line's. "maximum" must agree, so a guide's
/// "+#% to Fire Resistance" isn't satisfied by "+1% to maximum Fire Resistance".
fn satisfies(modifier: &BTreeSet<String>, wanted: &BTreeSet<String>) -> bool {
    wanted.is_subset(modifier) && wanted.contains("maximum") == modifier.contains("maximum")
}

fn has_words(tokens: &BTreeSet<String>) -> bool {
    tokens.iter().any(|t| t.chars().any(char::is_alphabetic))
}

/// The line without a leading "1." or "-", and whether it had one.
fn strip_marker(line: &str) -> (&str, bool) {
    let line = line.trim();
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits > 0 {
        let rest = &line[digits..];
        // "1." and "2)" mark a list; "1.5% increased" is a number.
        if let Some(after) = rest.strip_prefix('.').or_else(|| rest.strip_prefix(')'))
            && after.starts_with(char::is_whitespace)
        {
            return (after.trim(), true);
        }
    }
    for bullet in ["-", "*", "\u{2022}", "\u{2013}"] {
        if let Some(after) = line.strip_prefix(bullet)
            && after.starts_with(char::is_whitespace)
        {
            return (after.trim(), true);
        }
    }
    (line, false)
}

/// Compares one of the guide's slot hints with what the character wears in that slot.
pub fn compare_slot(hint: &SlotHint, items: &[EquippedItem]) -> SlotComparison {
    let equipped = find_equipped(hint, items);
    let mods: Vec<BTreeSet<String>> = equipped
        .map(|e| e.item.mods().map(|m| tokens(&m.text)).collect())
        .unwrap_or_default();

    let advice = hint
        .text
        .as_deref()
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let (text, marked) = strip_marker(line);
            let reads_like_a_mod = marked
                || text
                    .chars()
                    .any(|c| c.is_ascii_digit() || c == '#' || c == '%');
            let wanted = tokens(text);
            let status = if !reads_like_a_mod || !has_words(&wanted) {
                AdviceStatus::Note
            } else if mods.iter().any(|m| satisfies(m, &wanted)) {
                AdviceStatus::Found
            } else {
                AdviceStatus::NotFound
            };
            AdviceLine {
                text: text.to_owned(),
                status,
            }
        })
        .collect();

    let unique = match (&hint.unique_name, equipped) {
        (None, _) => UniqueCheck::NotAsked,
        (Some(wanted), Some(e)) if norm(wanted) == norm(&e.item.name) => UniqueCheck::Have,
        _ => UniqueCheck::Differs,
    };
    SlotComparison {
        equipped: equipped.map(|e| e.item.name.clone()),
        unique,
        advice,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillComparison {
    pub name: String,
    pub have: bool,
    pub supports: Vec<(String, bool)>,
}

/// Which of the guide's skills and supports the character's build has. A gem counts wherever it
/// is socketed. Names come from the game's gem ids, so a gem PoB names differently shows as
/// missing.
pub fn compare_skills(plan: &BuildFile, groups: &[SkillGroup]) -> Vec<SkillComparison> {
    let have: HashSet<String> = groups
        .iter()
        .flat_map(|g| std::iter::once(&g.skill).chain(&g.supports))
        .map(|gem| norm(&gem.name))
        .collect();
    plan.skills
        .iter()
        .map(|skill| {
            let name = gem_name(&skill.id);
            SkillComparison {
                have: have.contains(&norm(&name)),
                name,
                supports: skill
                    .supports
                    .iter()
                    .map(|s| {
                        let name = gem_name(&s.id);
                        let have = have.contains(&norm(&name));
                        (name, have)
                    })
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build_file::parse;
    use crate::gear::Gem;
    use crate::item::parse_item;

    fn equipped(slot: &str, rarity: &str, name: &str, mods: &[&str]) -> EquippedItem {
        let text = format!(
            "Rarity: {rarity}\n{name}\nBase\nItem Level: 80\nImplicits: 0\n{}",
            mods.join("\n")
        );
        EquippedItem {
            slot: slot.to_owned(),
            item: parse_item(&text).unwrap(),
            skills: Vec::new(),
        }
    }

    fn hint(inventory_id: &str, unique: Option<&str>, text: Option<&str>) -> SlotHint {
        SlotHint {
            inventory_id: inventory_id.to_owned(),
            x: 0,
            y: 0,
            levels: None,
            unique_name: unique.map(str::to_owned),
            text: text.map(str::to_owned),
        }
    }

    fn statuses(cmp: &SlotComparison) -> Vec<AdviceStatus> {
        cmp.advice.iter().map(|l| l.status).collect()
    }

    fn pob_name(inventory_id: &str, x: u32) -> String {
        resolve_slot(inventory_id, x).0
    }

    #[test]
    fn game_inventories_map_to_pob_slots() {
        // The ids a real PoE2 guide uses.
        for (id, x, pob) in [
            ("Helm1", 0, "Helmet"),
            ("BodyArmour1", 0, "Body Armour"),
            ("Gloves1", 0, "Gloves"),
            ("Boots1", 0, "Boots"),
            ("Amulet1", 0, "Amulet"),
            ("Belt1", 0, "Belt"),
            ("Ring1", 0, "Ring 1"),
            ("Ring2", 0, "Ring 2"),
            ("Weapon1", 0, "Weapon 1"),
            ("Offhand1", 0, "Weapon 2"),
            ("Weapon2", 0, "Weapon 1 Swap"),
            ("Offhand2", 0, "Weapon 2 Swap"),
            ("Flask1", 0, "Flask 1"),
            ("Flask1", 1, "Flask 2"),
            ("Charm1", 0, "Charm 1"),
            ("Charm1", 2, "Charm 3"),
            // Names without the trailing 1.
            ("Helm", 0, "Helmet"),
            ("BodyArmour", 0, "Body Armour"),
        ] {
            assert_eq!(pob_name(id, x), pob, "{id} x{x}");
        }
        // An id this code doesn't know keeps a readable name.
        assert_eq!(resolve_slot("TrinketSlot", 0).1, "Trinket Slot");
        assert_eq!(slot_key("Body Armour"), slot_key("BodyArmour"));
        assert_ne!(slot_key("Ring 1"), slot_key("Ring 2"));
    }

    #[test]
    fn slot_labels_are_for_people() {
        let label = |id: &str, x: u32| resolve_slot(id, x).1;
        assert_eq!(label("Weapon1", 0), "Main hand");
        assert_eq!(label("Offhand1", 0), "Off hand");
        assert_eq!(label("Weapon2", 0), "Swap main hand");
        assert_eq!(label("Flask1", 1), "Flask 2");
        assert_eq!(label("Helm1", 0), "Helmet");
    }

    #[test]
    fn matches_advice_to_modifiers() {
        let items = [equipped(
            "Body Armour",
            "RARE",
            "Pain Robe",
            &[
                "+54 to maximum Life",
                "+(20-30)% to Fire Resistance",
                "+38% to Cold Resistance",
                "10% increased maximum Mana",
            ],
        )];
        let text = "Look for\n1. +# to maximum Life\n2. +#% Fire Resistance\n\
                    3. +#% to Lightning Resistance\n4. +# to maximum Mana\n- #% to Cold Resistance\n\
                    Prefer high rolls";
        let cmp = compare_slot(&hint("BodyArmour1", None, Some(text)), &items);
        assert_eq!(cmp.equipped.as_deref(), Some("Pain Robe"));
        assert_eq!(
            statuses(&cmp),
            [
                AdviceStatus::Note,
                AdviceStatus::Found,
                AdviceStatus::Found,
                AdviceStatus::NotFound,
                // Flat mana is not "10% increased maximum Mana".
                AdviceStatus::NotFound,
                AdviceStatus::Found,
                AdviceStatus::Note,
            ]
        );
        assert_eq!(cmp.advice[1].text, "+# to maximum Life");
        assert_eq!((cmp.found(), cmp.asked()), (3, 5));
        assert_eq!(cmp.verdict(), Verdict::Partial);
    }

    #[test]
    fn increased_maximum_and_increased_are_the_same_affix() {
        let items = [equipped(
            "Helmet",
            "RARE",
            "Crown",
            &[
                "26% increased Energy Shield",
                "+1% to Maximum Fire Resistance",
            ],
        )];
        let text = "1. 15% increased maximum Energy Shield\n2. +#% to Fire Resistance\n\
                    3. +# to maximum Energy Shield";
        let cmp = compare_slot(&hint("Helm1", None, Some(text)), &items);
        // The flat "+# to maximum" line and a maximum resistance are not the percent affix.
        assert_eq!(
            statuses(&cmp),
            [
                AdviceStatus::Found,
                AdviceStatus::NotFound,
                AdviceStatus::NotFound
            ]
        );
    }

    #[test]
    fn a_decimal_is_a_number_not_a_list_marker() {
        let items = [equipped(
            "Belt",
            "RARE",
            "Grim Cord",
            &["1.5% of Life Regenerated per second"],
        )];
        let cmp = compare_slot(
            &hint("Belt", None, Some("1.5% of Life Regenerated per second")),
            &items,
        );
        assert_eq!(statuses(&cmp), [AdviceStatus::Found]);
    }

    #[test]
    fn uniques_are_checked_by_name() {
        let items = [equipped(
            "Weapon 1",
            "UNIQUE",
            "Kalandra's Touch",
            &["+50 to maximum Life"],
        )];
        let have = compare_slot(
            &hint("Weapon1", Some("Kalandra\u{2019}s Touch"), None),
            &items,
        );
        assert_eq!(have.unique, UniqueCheck::Have);
        assert_eq!(have.verdict(), Verdict::Match);

        let differs = compare_slot(&hint("Weapon1", Some("Mjolner"), None), &items);
        assert_eq!(differs.unique, UniqueCheck::Differs);
        assert_eq!(differs.verdict(), Verdict::Differs);
    }

    #[test]
    fn verdicts_for_empty_and_silent_slots() {
        let items = [equipped(
            "Belt",
            "RARE",
            "Grim Cord",
            &["+68 to maximum Life"],
        )];
        // Nothing worn in the slot the guide has advice for.
        let empty = compare_slot(&hint("Gloves", None, Some("1. +# to maximum Life")), &items);
        assert_eq!(empty.equipped, None);
        assert_eq!(empty.verdict(), Verdict::Empty);
        // No advice at all.
        let silent = compare_slot(&hint("Belt", None, None), &items);
        assert_eq!(silent.verdict(), Verdict::NoAdvice);
        // Only notes.
        let notes = compare_slot(&hint("Belt", None, Some("Any belt will do")), &items);
        assert_eq!(notes.verdict(), Verdict::NoAdvice);
        // All lines found, none found.
        let all = compare_slot(&hint("Belt", None, Some("1. +# to maximum Life")), &items);
        assert_eq!(all.verdict(), Verdict::Match);
        let none = compare_slot(
            &hint("Belt", None, Some("1. +#% to Fire Resistance")),
            &items,
        );
        assert_eq!(none.verdict(), Verdict::Differs);
    }

    #[test]
    fn finds_hints_by_slot() {
        let plan = parse(
            r#"{"name": "x", "inventory_slots": [
                {"inventory_id": "BodyArmour1", "additional_text": "hi"},
                {"inventory_id": "Flask1", "slot_x": 1, "additional_text": "mana"},
                {"inventory_id": "Offhand1", "additional_text": "focus"}]}"#,
        )
        .unwrap();
        assert!(find_hint(&plan, "Body Armour").is_some());
        assert!(find_hint(&plan, "Boots").is_none());
        assert_eq!(
            find_hint(&plan, "Flask 2").unwrap().text.as_deref(),
            Some("mana")
        );
        assert!(find_hint(&plan, "Flask 1").is_none());
        assert_eq!(
            find_hint(&plan, "Weapon 2").unwrap().text.as_deref(),
            Some("focus")
        );
    }

    #[test]
    fn skills_are_found_wherever_they_are_socketed() {
        let plan = parse(
            r#"{"name": "x", "skills": [
                {"id": "Metadata/Items/Gems/SkillGemEarthquake",
                 "support_skills": ["Metadata/Items/Gems/SupportGemFastForward",
                                    "Metadata/Items/Gems/SupportGemMeatShield"]},
                "Metadata/Items/Gems/SkillGemRage"]}"#,
        )
        .unwrap();
        let gem = |name: &str| Gem {
            name: name.to_owned(),
            level: 20,
            quality: 0,
        };
        let groups = [SkillGroup {
            skill: gem("Earthquake"),
            supports: vec![gem("Fast Forward")],
            enabled: true,
        }];
        let result = compare_skills(&plan, &groups);
        assert_eq!(result.len(), 2);
        assert!(result[0].have);
        assert_eq!(
            result[0].supports,
            [
                ("Fast Forward".to_owned(), true),
                ("Meat Shield".to_owned(), false)
            ]
        );
        assert!(!result[1].have);
    }
}
