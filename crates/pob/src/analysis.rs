//! Heuristic review of a build's gear: which items are weak and which affixes would help.
//!
//! A PoB file holds items and gems but no per-item advice and no modifier tier tables. This
//! module therefore judges only what the item text shows: rarity, open affix slots, item level
//! against the character's level, and whether the build's resistance totals reach the cap. Slot
//! defaults fill the recommendations. It does not know the tier of a rolled modifier.

use crate::gear::{BuildSummary, EquippedItem};
use crate::item::Rarity;

/// Resistance cap before any map or boss penalties.
pub const RESISTANCE_CAP: i32 = 75;
/// Modifiers a rare item can hold.
const RARE_AFFIXES: usize = 6;
/// Item level at which the top modifier tiers can roll.
const TOP_TIER_ITEM_LEVEL: u32 = 82;
/// How far under the character's level an item may be before it counts as outdated.
const ITEM_LEVEL_SLACK: u32 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Good,
    Fair,
    Weak,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recommendation {
    pub affix: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemReport {
    pub slot: String,
    pub severity: Severity,
    pub issues: Vec<String>,
    pub recommended: Vec<Recommendation>,
    /// Affix slots still empty on a rare item.
    pub open_affixes: usize,
}

/// A build's resistance totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Resistances {
    pub fire: i32,
    pub cold: i32,
    pub lightning: i32,
    pub chaos: i32,
    /// `Some` when the totals are PoB's own, which include the passive tree and this elemental
    /// penalty (such as -40). `None` when they are summed from the gear alone, before penalties.
    pub penalty: Option<i32>,
}

impl Resistances {
    /// What the totals include, for the Build page and the chat context.
    pub fn label(&self) -> String {
        match self.penalty {
            Some(0) => "PoB totals, with no resistance penalty".to_owned(),
            Some(p) => format!("PoB totals, after the {p}% resistance penalty"),
            None => "Gear only, before the passive tree and penalties".to_owned(),
        }
    }
    /// Elements below the cap, with their totals.
    pub fn below_cap(&self) -> Vec<(&'static str, i32)> {
        [
            ("Fire", self.fire),
            ("Cold", self.cold),
            ("Lightning", self.lightning),
        ]
        .into_iter()
        .filter(|(_, total)| *total < RESISTANCE_CAP)
        .collect()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildReport {
    pub resistances: Resistances,
    /// Build-wide problems, such as resistances under the cap.
    pub issues: Vec<String>,
    /// One report per equipped item, in the same order as [`BuildSummary::items`].
    pub items: Vec<ItemReport>,
}

impl BuildReport {
    pub fn weak_count(&self) -> usize {
        self.items
            .iter()
            .filter(|r| r.severity == Severity::Weak)
            .count()
    }
}

pub fn analyze(summary: &BuildSummary) -> BuildReport {
    let resistances = summary.pob_resistances.map_or_else(
        || total_resistances(&summary.items),
        |r| Resistances {
            fire: r.fire,
            cold: r.cold,
            lightning: r.lightning,
            chaos: r.chaos,
            penalty: Some(r.penalty),
        },
    );
    let below = resistances.below_cap();
    let issues = below
        .iter()
        .map(|(element, total)| {
            format!(
                "{element} resistance is {total}%, {}% short of the cap",
                RESISTANCE_CAP - total
            )
        })
        .collect();
    let items = summary
        .items
        .iter()
        .map(|equipped| review(equipped, summary.level, &below))
        .collect();
    BuildReport {
        resistances,
        issues,
        items,
    }
}

fn review(
    equipped: &EquippedItem,
    character_level: u32,
    below: &[(&'static str, i32)],
) -> ItemReport {
    let item = &equipped.item;
    let slot = equipped.slot.as_str();
    let mut report = ItemReport {
        slot: equipped.slot.clone(),
        severity: Severity::Good,
        issues: Vec::new(),
        recommended: Vec::new(),
        open_affixes: 0,
    };
    // Flasks and charms are judged by their use, not their modifiers.
    if slot.starts_with("Flask") || slot.starts_with("Charm") || item.rarity == Rarity::Unique {
        return report;
    }

    match item.rarity {
        Rarity::Normal => {
            report.severity = Severity::Weak;
            report.issues.push("Normal item with no modifiers".into());
        }
        Rarity::Magic => {
            report.severity = Severity::Fair;
            report
                .issues
                .push("Magic item holds at most 2 modifiers; a rare holds 6".into());
        }
        _ => {
            let open = RARE_AFFIXES.saturating_sub(item.explicits.len());
            report.open_affixes = open;
            if open >= 2 {
                report.severity = Severity::Weak;
            } else if open == 1 {
                report.severity = Severity::Fair;
            }
            if open > 0 {
                let plural = if open == 1 { "" } else { "s" };
                report
                    .issues
                    .push(format!("{open} open affix slot{plural}"));
            }
        }
    }

    let expected = character_level.min(TOP_TIER_ITEM_LEVEL);
    if item.item_level > 0 && item.item_level + ITEM_LEVEL_SLACK < expected {
        report.severity = report.severity.max(Severity::Fair);
        report.issues.push(format!(
            "Item level {} is well below level {expected}; higher tiers can't roll",
            item.item_level
        ));
    }

    let rolls_resists = can_roll_resistances(slot);
    let has_resist = item
        .explicits
        .iter()
        .any(|m| !resists_in(&m.text).is_empty());
    if rolls_resists && !has_resist && !below.is_empty() && item.rarity != Rarity::Normal {
        report.severity = report.severity.max(Severity::Fair);
        let names: Vec<_> = below.iter().map(|(n, _)| *n).collect();
        report.issues.push(format!(
            "No resistance while {} is under the cap",
            names.join(", ")
        ));
    }

    if report.severity != Severity::Good {
        if rolls_resists {
            for (element, total) in below {
                let present = item
                    .explicits
                    .iter()
                    .any(|m| resists_in(&m.text).iter().any(|(e, _)| e == element));
                if !present {
                    report.recommended.push(Recommendation {
                        affix: format!("+#% to {element} Resistance"),
                        reason: format!("Build is at {total}% of {RESISTANCE_CAP}%"),
                    });
                }
            }
        }
        for (affix, reason) in slot_defaults(slot) {
            let key = affix.to_lowercase().replace("+#", "").replace('#', "");
            let key = key.trim_matches(|c: char| !c.is_alphabetic()).to_owned();
            let present = item
                .explicits
                .iter()
                .any(|m| m.text.to_lowercase().contains(&key));
            if !present {
                report.recommended.push(Recommendation {
                    affix: (*affix).to_owned(),
                    reason: (*reason).to_owned(),
                });
            }
        }
        report.recommended.truncate(5);
    }
    report
}

fn can_roll_resistances(slot: &str) -> bool {
    !slot.starts_with("Weapon")
}

fn slot_defaults(slot: &str) -> &'static [(&'static str, &'static str)] {
    match slot {
        "Helmet" => &[
            ("+# to maximum Life", "Raises the survivability floor"),
            (
                "+# to maximum Energy Shield",
                "Scales with the base's defence",
            ),
            (
                "#% increased Rarity of Items found",
                "Free value on a helmet",
            ),
        ],
        "Body Armour" => &[
            ("+# to maximum Life", "Largest single life source"),
            (
                "#% increased Armour, Evasion or Energy Shield",
                "Scales the base defence",
            ),
            ("+# to Spirit", "Funds more persistent skills"),
        ],
        "Gloves" => &[
            (
                "#% increased Attack Speed",
                "Raises damage of attack skills",
            ),
            ("+# to maximum Life", "Raises the survivability floor"),
            ("Adds # to # Damage", "Flat damage on hit"),
        ],
        "Boots" => &[
            (
                "#% increased Movement Speed",
                "The one boots modifier every build wants",
            ),
            ("+# to maximum Life", "Raises the survivability floor"),
        ],
        "Belt" => &[
            ("+# to maximum Life", "Raises the survivability floor"),
            ("+# to Strength", "Cheap attribute and life"),
        ],
        "Amulet" => &[
            ("+# to Spirit", "Funds more persistent skills"),
            ("+# to maximum Life", "Raises the survivability floor"),
            ("#% increased Critical Hit Chance", "Scales crit builds"),
        ],
        "Ring 1" | "Ring 2" => &[
            ("+# to maximum Life", "Raises the survivability floor"),
            ("Adds # to # Damage", "Flat damage on hit"),
            ("#% increased Rarity of Items found", "Free value on a ring"),
        ],
        _ => &[
            (
                "#% increased Spell or Attack Damage",
                "Matches your main skill's damage type",
            ),
            ("#% increased Critical Hit Chance", "Scales crit builds"),
            ("+# to Level of all Skills", "Strong on weapons and amulets"),
        ],
    }
}

fn total_resistances(items: &[EquippedItem]) -> Resistances {
    let mut total = Resistances::default();
    for equipped in items {
        for m in equipped.item.mods() {
            for (element, value) in resists_in(&m.text) {
                match element {
                    "Fire" => total.fire += value,
                    "Cold" => total.cold += value,
                    "Lightning" => total.lightning += value,
                    _ => total.chaos += value,
                }
            }
        }
    }
    total
}

/// Resistances a modifier line grants, as (element, value). Maximum-resistance lines don't count.
fn resists_in(text: &str) -> Vec<(&'static str, i32)> {
    let lower = text.to_lowercase();
    if !lower.contains("resistance") || lower.contains("maximum") {
        return Vec::new();
    }
    let Some(value) = leading_number(&lower) else {
        return Vec::new();
    };
    if lower.contains("all elemental resistances") {
        return vec![("Fire", value), ("Cold", value), ("Lightning", value)];
    }
    [
        ("Fire", "fire"),
        ("Cold", "cold"),
        ("Lightning", "lightning"),
        ("Chaos", "chaos"),
    ]
    .into_iter()
    .filter(|(_, word)| lower.contains(word))
    .map(|(element, _)| (element, value))
    .collect()
}

/// The number at the start of "+31% to ..." or "31% increased ...". Ranges are already resolved
/// by [`crate::item::parse_item`], so a leftover "+(1-4)" has no value and returns `None`.
fn leading_number(text: &str) -> Option<i32> {
    let digits: String = text
        .trim_start_matches(['+', '-'])
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    let value: i32 = digits.parse().ok()?;
    Some(if text.starts_with('-') { -value } else { value })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::decode::from_xml;
    use crate::gear::summarize;

    fn item(slot_id: u32, rarity: &str, mods: &[&str], ilvl: u32) -> String {
        format!(
            "<Item id=\"{slot_id}\">Rarity: {rarity}\nName {slot_id}\nBase\nItem Level: {ilvl}\nImplicits: 0\n{}</Item>",
            mods.join("\n")
        )
    }

    fn build(items: &[(&str, String)]) -> BuildSummary {
        let mut xml = String::from(
            "<PathOfBuilding gameId=\"PoE2\"><Build level=\"82\" className=\"Witch\"/><Items activeItemSet=\"1\">",
        );
        let mut slots = String::new();
        for (i, (slot, body)) in items.iter().enumerate() {
            let id = i + 1;
            xml += &body.replace("{id}", &id.to_string());
            slots += &format!("<Slot name=\"{slot}\" itemId=\"{id}\"/>");
        }
        xml += &format!("<ItemSet id=\"1\">{slots}</ItemSet></Items></PathOfBuilding>");
        summarize(&from_xml(&xml).unwrap(), None).unwrap()
    }

    #[test]
    fn open_affixes_and_resistance_gaps() {
        let helm = item(
            1,
            "RARE",
            &["+78 to maximum Energy Shield", "+31% to Fire Resistance"],
            84,
        );
        let boots = item(
            2,
            "RARE",
            &[
                "30% increased Movement Speed",
                "+60 to maximum Energy Shield",
                "+28% to Cold Resistance",
                "+40 to maximum Mana",
                "+40 to maximum Life",
                "+22% to Lightning Resistance",
            ],
            84,
        );
        let summary = build(&[("Helmet", helm), ("Boots", boots)]);
        let report = analyze(&summary);

        assert_eq!(report.resistances.fire, 31);
        assert_eq!(report.resistances.cold, 28);
        assert_eq!(report.resistances.penalty, None);
        assert_eq!(report.issues.len(), 3);
        assert!(report.issues[0].starts_with("Fire resistance is 31%, 44% short"));

        let helmet = &report.items[0];
        assert_eq!(helmet.severity, Severity::Weak);
        assert_eq!(helmet.open_affixes, 4);
        assert_eq!(helmet.issues[0], "4 open affix slots");
        // Cold and lightning are missing from the helmet and under the cap; fire is present.
        let affixes: Vec<_> = helmet
            .recommended
            .iter()
            .map(|r| r.affix.as_str())
            .collect();
        assert!(affixes.contains(&"+#% to Cold Resistance"));
        assert!(affixes.contains(&"+#% to Lightning Resistance"));
        assert!(!affixes.contains(&"+#% to Fire Resistance"));

        let boots = &report.items[1];
        assert_eq!(boots.severity, Severity::Good);
        assert!(boots.recommended.is_empty());
    }

    #[test]
    fn rarity_and_item_level_rules() {
        let normal = item(1, "NORMAL", &[], 80);
        let magic = item(2, "MAGIC", &["+10 to maximum Life"], 80);
        let low = item(
            3,
            "RARE",
            &[
                "+1 to maximum Life",
                "+2 to Strength",
                "+3 to Dexterity",
                "+4 to Intelligence",
                "+5 to maximum Mana",
                "+6 to maximum Energy Shield",
            ],
            50,
        );
        let unique = item(4, "UNIQUE", &["+50 to maximum Life"], 50);
        let summary = build(&[
            ("Helmet", normal),
            ("Gloves", magic),
            ("Boots", low),
            ("Belt", unique),
        ]);
        let report = analyze(&summary);
        assert_eq!(report.items[0].severity, Severity::Weak);
        assert_eq!(report.items[1].severity, Severity::Fair);
        assert_eq!(report.items[2].severity, Severity::Fair);
        assert!(
            report.items[2]
                .issues
                .iter()
                .any(|i| i.starts_with("Item level 50"))
        );
        assert_eq!(report.items[3].severity, Severity::Good);
        assert_eq!(report.weak_count(), 1);
    }

    #[test]
    fn ranged_resistance_lines_count_by_their_roll() {
        let belt = item(
            1,
            "RARE",
            &[
                "{tags:cold}{suffix}{range:0.75}+(21-25)% to Cold Resistance",
                "{range:1}+(7-10)% to all Elemental Resistances",
            ],
            39,
        );
        let report = analyze(&build(&[("Belt", belt)]));
        assert_eq!(report.resistances.cold, 34);
        assert_eq!(report.resistances.fire, 10);
        assert_eq!(report.resistances.lightning, 10);
    }

    #[test]
    fn pob_player_stats_are_the_totals() {
        let xml = r#"<PathOfBuilding2><Build level="57" className="Witch">
            <PlayerStat stat="FireResist" value="46"/><PlayerStat stat="ColdResist" value="63"/>
            <PlayerStat stat="LightningResist" value="62"/><PlayerStat stat="ChaosResist" value="0"/>
            </Build><Items activeItemSet="1"><Item id="1">Rarity: RARE
A
B
Implicits: 0
+30% to Fire Resistance</Item>
            <ItemSet id="1"><Slot name="Belt" itemId="1"/></ItemSet>
            <ItemSet id="2"><Slot name="Belt" itemId="1"/></ItemSet></Items>
            <Config activeConfigSet="1"><ConfigSet id="1">
            <Input name="resistancePenalty" number="-40"/></ConfigSet></Config></PathOfBuilding2>"#;
        let doc = from_xml(xml).unwrap();
        let report = analyze(&summarize(&doc, None).unwrap());
        let r = report.resistances;
        assert_eq!((r.fire, r.cold, r.lightning, r.chaos), (46, 63, 62, 0));
        assert_eq!(r.penalty, Some(-40));
        assert_eq!(r.label(), "PoB totals, after the -40% resistance penalty");
        assert!(report.issues[0].starts_with("Fire resistance is 46%, 29% short"));

        // PoB saved totals for set 1 only; another set falls back to the gear sum.
        let other = analyze(&summarize(&doc, Some("2")).unwrap()).resistances;
        assert_eq!((other.fire, other.penalty), (30, None));
    }

    #[test]
    fn all_elemental_resistances_and_maximum_lines() {
        assert_eq!(
            resists_in("+8% to all Elemental Resistances"),
            [("Fire", 8), ("Cold", 8), ("Lightning", 8)]
        );
        assert!(resists_in("+1% to Maximum Fire Resistance").is_empty());
        assert!(resists_in("+(5-10)% to Fire Resistance").is_empty());
        assert_eq!(resists_in("-10% to Chaos Resistance"), [("Chaos", -10)]);
    }
}
