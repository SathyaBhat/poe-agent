//! Path of Exile 2 Build Planner files (`*.build`, JSON). See
//! <https://www.pathofexile.com/developer/docs/game> ("Build Planner"). Format version 1 is
//! marked experimental by the game's authors, so every field but `name` is optional here.
//!
//! A build file has no item modifiers. Its `inventory_slots` carry the guide author's advice per
//! slot in `additional_text`, which is where affix suggestions live.

use serde::Deserialize;

/// A level range such as `[0, 100]`, or a single level.
pub type Levels = Option<(u32, u32)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildFile {
    pub name: String,
    pub author: Option<String>,
    pub link: Option<String>,
    pub description: Option<String>,
    pub ascendancy: Option<String>,
    pub passives: Vec<Passive>,
    pub skills: Vec<Skill>,
    pub slots: Vec<SlotHint>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Passive {
    /// A PassiveSkills table id, for example `strength89`.
    pub id: String,
    pub levels: Levels,
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skill {
    /// A BaseItemTypes id, for example `Metadata/Items/Gems/SkillGemEarthquake`.
    pub id: String,
    pub levels: Levels,
    pub text: Option<String>,
    pub supports: Vec<Support>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Support {
    pub id: String,
    pub levels: Levels,
    pub text: Option<String>,
}

/// The guide author's advice for one inventory slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotHint {
    /// An Inventories table id, for example `Weapon1`.
    pub inventory_id: String,
    pub x: u32,
    pub y: u32,
    pub levels: Levels,
    pub unique_name: Option<String>,
    /// The popup text, with the game's markup removed.
    pub text: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum BuildFileError {
    #[error("not a build file: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the build has no name")]
    NoName,
}

/// Parses the contents of a `.build` file.
pub fn parse(json: &str) -> Result<BuildFile, BuildFileError> {
    // Editors save a byte order mark that serde_json rejects.
    let raw: Raw = serde_json::from_str(json.trim_start_matches('\u{feff}'))?;
    if raw.name.trim().is_empty() {
        return Err(BuildFileError::NoName);
    }
    Ok(BuildFile {
        name: raw.name.trim().to_owned(),
        author: clean(raw.author),
        link: clean(raw.link),
        description: raw
            .description
            .map(|d| plain_text(&d))
            .filter(|d| !d.is_empty()),
        ascendancy: clean(raw.ascendancy),
        passives: raw.passives.into_iter().map(Passive::from).collect(),
        skills: raw.skills.into_iter().map(Skill::from).collect(),
        slots: raw
            .inventory_slots
            .into_iter()
            .map(SlotHint::from)
            .collect(),
    })
}

fn clean(value: Option<String>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

#[derive(Deserialize)]
struct Raw {
    #[serde(default)]
    name: String,
    author: Option<String>,
    link: Option<String>,
    description: Option<String>,
    ascendancy: Option<String>,
    #[serde(default)]
    passives: Vec<RawPassive>,
    #[serde(default)]
    skills: Vec<RawSkill>,
    #[serde(default)]
    inventory_slots: Vec<RawSlot>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Interval {
    One(u32),
    Range(Vec<u32>),
}

fn levels(interval: Option<Interval>) -> Levels {
    match interval? {
        Interval::One(level) => Some((level, level)),
        Interval::Range(values) => match values.as_slice() {
            [] => None,
            [only] => Some((*only, *only)),
            [from, to, ..] => Some((*from, *to)),
        },
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawPassive {
    Id(String),
    Full {
        id: String,
        level_interval: Option<Interval>,
        additional_text: Option<String>,
    },
}

impl From<RawPassive> for Passive {
    fn from(raw: RawPassive) -> Self {
        match raw {
            RawPassive::Id(id) => Self {
                id,
                levels: None,
                text: None,
            },
            RawPassive::Full {
                id,
                level_interval,
                additional_text,
            } => Self {
                id,
                levels: levels(level_interval),
                text: additional_text
                    .map(|t| plain_text(&t))
                    .filter(|t| !t.is_empty()),
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSupport {
    Id(String),
    Full {
        id: String,
        level_interval: Option<Interval>,
        additional_text: Option<String>,
    },
}

impl From<RawSupport> for Support {
    fn from(raw: RawSupport) -> Self {
        match raw {
            RawSupport::Id(id) => Self {
                id,
                levels: None,
                text: None,
            },
            RawSupport::Full {
                id,
                level_interval,
                additional_text,
            } => Self {
                id,
                levels: levels(level_interval),
                text: additional_text
                    .map(|t| plain_text(&t))
                    .filter(|t| !t.is_empty()),
            },
        }
    }
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RawSkill {
    Id(String),
    Full {
        id: String,
        level_interval: Option<Interval>,
        additional_text: Option<String>,
        #[serde(default)]
        support_skills: Vec<RawSupport>,
    },
}

impl From<RawSkill> for Skill {
    fn from(raw: RawSkill) -> Self {
        match raw {
            RawSkill::Id(id) => Self {
                id,
                levels: None,
                text: None,
                supports: Vec::new(),
            },
            RawSkill::Full {
                id,
                level_interval,
                additional_text,
                support_skills,
            } => Self {
                id,
                levels: levels(level_interval),
                text: additional_text
                    .map(|t| plain_text(&t))
                    .filter(|t| !t.is_empty()),
                supports: support_skills.into_iter().map(Support::from).collect(),
            },
        }
    }
}

#[derive(Deserialize)]
struct RawSlot {
    #[serde(default)]
    inventory_id: String,
    #[serde(default)]
    slot_x: u32,
    #[serde(default)]
    slot_y: u32,
    level_interval: Option<Interval>,
    unique_name: Option<String>,
    additional_text: Option<String>,
}

impl From<RawSlot> for SlotHint {
    fn from(raw: RawSlot) -> Self {
        Self {
            inventory_id: raw.inventory_id,
            x: raw.slot_x,
            y: raw.slot_y,
            levels: levels(raw.level_interval),
            unique_name: clean(raw.unique_name),
            text: raw
                .additional_text
                .map(|t| plain_text(&t))
                .filter(|t| !t.is_empty()),
        }
    }
}

/// Removes the game's markup from popup text. A markup run is one or more `<key>` tags followed
/// by `{ text }`, for example `<b><red>{ Life }`. Anything else is kept as written.
pub fn plain_text(markup: &str) -> String {
    let chars: Vec<char> = markup.chars().collect();
    let mut out = String::with_capacity(markup.len());
    let mut depth = 0usize;
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '<' => {
                if let Some(next) = skip_tags_then_brace(&chars, i) {
                    depth += 1;
                    i = next;
                    // The text inside is written as "{ text }"; drop the padding.
                    while chars.get(i) == Some(&' ') {
                        i += 1;
                    }
                    continue;
                }
                out.push('<');
            }
            '}' if depth > 0 => {
                depth -= 1;
                while out.ends_with(' ') {
                    out.pop();
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// If `chars[start..]` is `<tag>`s followed by `{`, the index after the `{`.
fn skip_tags_then_brace(chars: &[char], start: usize) -> Option<usize> {
    let mut i = start;
    let mut tags = 0;
    while chars.get(i) == Some(&'<') {
        let close = chars[i..].iter().position(|c| *c == '>')? + i;
        let name = &chars[i + 1..close];
        if name.is_empty() || !name.iter().all(|c| c.is_ascii_alphabetic()) {
            return None;
        }
        tags += 1;
        i = close + 1;
    }
    (tags > 0 && chars.get(i) == Some(&'{')).then_some(i + 1)
}

/// A readable gem name from a BaseItemTypes id:
/// `Metadata/Items/Gems/SupportGemFastForward` becomes "Fast Forward".
pub fn gem_name(id: &str) -> String {
    let last = id.rsplit('/').next().unwrap_or(id);
    let stem = ["SkillGem", "SupportGem", "UncutSkillGem", "UncutSupportGem"]
        .iter()
        .find_map(|prefix| last.strip_prefix(prefix))
        .unwrap_or(last);
    split_words(stem)
}

/// "BodyArmour" becomes "Body Armour" and "Weapon1" becomes "Weapon 1".
pub fn split_words(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 4);
    let mut previous: Option<char> = None;
    for c in text.chars() {
        if let Some(p) = previous {
            let boundary = (c.is_uppercase() && (p.is_lowercase() || p.is_ascii_digit()))
                || (c.is_ascii_digit() && p.is_alphabetic());
            if boundary {
                out.push(' ');
            }
        }
        out.push(if c == '_' { ' ' } else { c });
        previous = Some(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_is_removed() {
        assert_eq!(plain_text("<b>{ Life }"), "Life");
        assert_eq!(
            plain_text("<b><red>{ Bold red } and plain"),
            "Bold red and plain"
        );
        assert_eq!(
            plain_text("1. <b>{ +# to maximum Life }\n2. <green>{ Resists }"),
            "1. +# to maximum Life\n2. Resists"
        );
        // A bare angle bracket or an unknown shape is kept.
        assert_eq!(
            plain_text("keep life < 3000 and <b> alone"),
            "keep life < 3000 and <b> alone"
        );
        assert_eq!(plain_text("{ not markup }"), "{ not markup }");
    }

    #[test]
    fn gem_and_slot_names() {
        assert_eq!(
            gem_name("Metadata/Items/Gems/SupportGemFastForward"),
            "Fast Forward"
        );
        assert_eq!(
            gem_name("Metadata/Items/Gems/SkillGemEarthquake"),
            "Earthquake"
        );
        assert_eq!(split_words("Weapon1"), "Weapon 1");
        assert_eq!(split_words("BodyArmour"), "Body Armour");
    }

    const SAMPLE: &str = r#"{
        "name": "Earthquake Warrior",
        "author": "A Guide Author",
        "link": "https://example.com/guide",
        "description": "<b>{ Slam build }",
        "ascendancy": "Titan",
        "passives": ["strength89", { "id": "dex12", "level_interval": [10, 40], "additional_text": "Take early" }],
        "skills": [
            "Metadata/Items/Gems/SkillGemRage",
            { "id": "Metadata/Items/Gems/SkillGemEarthquake", "level_interval": 20,
              "support_skills": ["Metadata/Items/Gems/SupportGemFastForward",
                { "id": "Metadata/Items/Gems/SupportGemMeatShield", "additional_text": "<b>{ Optional }" }] }
        ],
        "inventory_slots": [
            { "inventory_id": "Weapon1", "unique_name": "Kalandra's Touch",
              "additional_text": "<b>{ Look for }\n1. +# to maximum Life\n2. +#% Fire Resistance" },
            { "inventory_id": "Gloves", "slot_x": 1, "level_interval": [0, 50] }
        ]
    }"#;

    #[test]
    fn parses_a_full_build() {
        let build = parse(SAMPLE).unwrap();
        assert_eq!(build.name, "Earthquake Warrior");
        assert_eq!(build.author.as_deref(), Some("A Guide Author"));
        assert_eq!(build.description.as_deref(), Some("Slam build"));
        assert_eq!(build.passives.len(), 2);
        assert_eq!(build.passives[1].levels, Some((10, 40)));
        assert_eq!(build.skills.len(), 2);
        assert_eq!(build.skills[0].supports.len(), 0);
        assert_eq!(build.skills[1].levels, Some((20, 20)));
        assert_eq!(build.skills[1].supports.len(), 2);
        assert_eq!(
            build.skills[1].supports[1].text.as_deref(),
            Some("Optional")
        );
        assert_eq!(build.slots.len(), 2);
        assert_eq!(
            build.slots[0].unique_name.as_deref(),
            Some("Kalandra's Touch")
        );
        assert_eq!(
            build.slots[0].text.as_deref(),
            Some("Look for\n1. +# to maximum Life\n2. +#% Fire Resistance")
        );
        assert_eq!(build.slots[1].x, 1);
        assert_eq!(build.slots[1].levels, Some((0, 50)));
        assert!(build.slots[1].text.is_none());
    }

    #[test]
    fn minimal_and_invalid_files() {
        assert_eq!(parse("\u{feff}{\"name\": \"Tiny\"}").unwrap().name, "Tiny");
        assert!(matches!(parse("{}"), Err(BuildFileError::NoName)));
        assert!(matches!(
            parse("{\"name\": \"  \"}"),
            Err(BuildFileError::NoName)
        ));
        assert!(matches!(parse("[1, 2]"), Err(BuildFileError::Json(_))));
        assert!(matches!(parse("not json"), Err(BuildFileError::Json(_))));
    }
}
