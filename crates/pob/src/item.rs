//! Parses the tooltip text stored in a PoB `<Item>` element.

/// Item rarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rarity {
    #[default]
    Normal,
    Magic,
    Rare,
    Unique,
    Relic,
}

impl Rarity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Magic => "Magic",
            Self::Rare => "Rare",
            Self::Unique => "Unique",
            Self::Relic => "Relic",
        }
    }
}

/// One socket. Sockets in the same group are linked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Socket {
    /// R, G, B, W or A.
    pub color: char,
    pub group: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Requirements {
    pub level: u32,
    pub str: u32,
    pub dex: u32,
    pub int: u32,
}

/// A modifier line with PoB's `{...}` tags removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModLine {
    pub text: String,
    /// The line carried a `{crafted}` tag.
    pub crafted: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ParsedItem {
    pub name: String,
    pub base_type: String,
    pub rarity: Rarity,
    pub sockets: Vec<Socket>,
    pub requirements: Requirements,
    pub item_level: u32,
    pub implicits: Vec<ModLine>,
    pub explicits: Vec<ModLine>,
    pub influences: Vec<String>,
    pub corrupted: bool,
    pub mirrored: bool,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ItemError {
    #[error("empty item text")]
    Empty,
}

const INFLUENCES: &[&str] = &[
    "shaper item",
    "elder item",
    "crusader item",
    "hunter item",
    "warlord item",
    "redeemer item",
];

/// Lines that are PoB metadata or base-stat lines, not mods.
const META_PREFIXES: &[&str] = &[
    "quality:",
    "armour:",
    "evasion:",
    "energy shield:",
    "ward:",
    "spirit:",
    "chance to block:",
    "physical damage:",
    "elemental damage:",
    "critical strike chance:",
    "attacks per second:",
    "weapon range:",
    "crafted:",
    "prefix:",
    "suffix:",
    "catalyst:",
    "catalystquality:",
    "variant:",
    "selected variant:",
    "has alt variant:",
    "selected alt variant:",
    "unreleased:",
    "cluster jewel skill:",
    "cluster jewel node count:",
    "talisman tier:",
    "radius:",
    "limited to:",
    "league:",
    "unique id:",
    "split",
    "fractured item",
    "synthesised item",
];

/// Parses an item's raw tooltip text.
pub fn parse_item(raw: &str) -> Result<ParsedItem, ItemError> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Err(ItemError::Empty);
    }
    let mut sections = raw.split("--------");
    let header: Vec<&str> = non_empty_lines(sections.next().unwrap_or_default());
    let mut item = ParsedItem::default();
    parse_header(&mut item, &header);

    // Flat-format items have no separators and keep everything in section 0, so every section
    // including the first goes through the same line scan.
    let mut implicit_count: Option<usize> = None;
    let mut implicits_done = false;
    let mut implicit_lines = 0;
    let mut selected_variant = 0;

    for section in raw.split("--------") {
        for line in non_empty_lines(section) {
            let lower = line.to_lowercase();
            if lower.starts_with("rarity:") {
                continue;
            }
            if let Some(v) = strip_prefix_ci(line, "sockets:") {
                item.sockets = parse_sockets(v);
            } else if let Some(v) = strip_prefix_ci(line, "levelreq:") {
                item.requirements.level = number(v);
            } else if let Some(v) = strip_prefix_ci(line, "requires level") {
                item.requirements.level = number(v);
            } else if let Some(v) = strip_prefix_ci(line, "str:") {
                item.requirements.str = number(v);
            } else if let Some(v) = strip_prefix_ci(line, "dex:") {
                item.requirements.dex = number(v);
            } else if let Some(v) = strip_prefix_ci(line, "int:") {
                item.requirements.int = number(v);
            } else if let Some(v) = strip_prefix_ci(line, "item level:") {
                item.item_level = number(v);
            } else if let Some(v) = strip_prefix_ci(line, "implicits:") {
                implicit_count = Some(number(v) as usize);
                implicits_done = false;
                implicit_lines = 0;
            } else if let Some(v) = strip_prefix_ci(line, "selected variant:") {
                selected_variant = number(v);
            } else if lower == "corrupted" {
                item.corrupted = true;
            } else if lower == "mirrored" {
                item.mirrored = true;
            } else if INFLUENCES.contains(&lower.as_str()) {
                item.influences.push(line.to_owned());
            } else if is_meta(&lower) {
                continue;
            } else {
                let active = is_variant_active(line, selected_variant);
                let (text, crafted) = clean_mod(line);
                if text.is_empty() {
                    continue;
                }
                let mod_line = ModLine { text, crafted };
                match implicit_count {
                    // No `Implicits:` yet: header or stat line.
                    None => {}
                    Some(n) if n > 0 && !implicits_done => {
                        // Every variant line counts against the implicit budget.
                        implicit_lines += 1;
                        if implicit_lines >= n {
                            implicits_done = true;
                        }
                        if active {
                            item.implicits.push(mod_line);
                        }
                    }
                    Some(_) if active => item.explicits.push(mod_line),
                    Some(_) => {}
                }
            }
        }
    }
    Ok(item)
}

fn parse_header(item: &mut ParsedItem, lines: &[&str]) {
    let mut names = Vec::new();
    for line in lines {
        if let Some(value) = strip_prefix_ci(line, "rarity:") {
            item.rarity = match value.trim().to_uppercase().as_str() {
                "MAGIC" => Rarity::Magic,
                "RARE" => Rarity::Rare,
                "UNIQUE" => Rarity::Unique,
                "RELIC" => Rarity::Relic,
                _ => Rarity::Normal,
            };
        } else {
            names.push(*line);
        }
    }
    let first = names.first().copied().unwrap_or_default().to_owned();
    match item.rarity {
        Rarity::Rare | Rarity::Unique => {
            item.base_type = names
                .get(1)
                .map_or_else(|| first.clone(), |s| (*s).to_owned());
            item.name = first;
        }
        _ => {
            item.base_type = first.clone();
            item.name = first;
        }
    }
}

fn non_empty_lines(text: &str) -> Vec<&str> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect()
}

/// Case-insensitive `strip_prefix`; the prefixes are ASCII.
fn strip_prefix_ci<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let head = line.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| line[prefix.len()..].trim())
}

fn number(text: &str) -> u32 {
    text.trim().parse().unwrap_or(0)
}

fn is_meta(lower: &str) -> bool {
    META_PREFIXES.iter().any(|p| lower.starts_with(p))
}

fn parse_sockets(text: &str) -> Vec<Socket> {
    let mut sockets = Vec::new();
    let mut group = 0;
    for c in text.chars() {
        match c {
            'R' | 'G' | 'B' | 'W' | 'A' => sockets.push(Socket { color: c, group }),
            ' ' => group += 1,
            _ => {}
        }
    }
    sockets
}

/// Leading `{...}` tags of a mod line.
fn split_tags(mut line: &str) -> (Vec<&str>, &str) {
    let mut tags = Vec::new();
    while line.starts_with('{') {
        let Some(end) = line.find('}') else { break };
        tags.push(&line[1..end]);
        line = &line[end + 1..];
    }
    (tags, line.trim())
}

fn clean_mod(line: &str) -> (String, bool) {
    let (tags, text) = split_tags(line);
    let crafted = tags.iter().any(|t| t.eq_ignore_ascii_case("crafted"));
    (text.to_owned(), crafted)
}

/// A line without a `{variant:...}` tag is always active. `selected <= 0` disables filtering.
fn is_variant_active(line: &str, selected: u32) -> bool {
    if selected == 0 {
        return true;
    }
    let (tags, _) = split_tags(line);
    let Some(list) = tags.iter().find_map(|t| t.strip_prefix("variant:")) else {
        return true;
    };
    list.split(',').any(|v| v.trim().parse() == Ok(selected))
}

impl ParsedItem {
    /// Longest run of linked sockets.
    pub fn link_count(&self) -> usize {
        let mut counts = std::collections::BTreeMap::new();
        for s in &self.sockets {
            *counts.entry(s.group).or_insert(0) += 1;
        }
        counts.into_values().max().unwrap_or(0)
    }

    /// Sockets as "R-G-B R".
    pub fn socket_string(&self) -> String {
        let mut out = String::new();
        let mut previous: Option<&Socket> = None;
        for s in &self.sockets {
            if let Some(p) = previous {
                out.push(if p.group == s.group { '-' } else { ' ' });
            }
            out.push(s.color);
            previous = Some(s);
        }
        out
    }

    /// "Name (Base)" for rares and uniques, else the name.
    pub fn display(&self) -> String {
        let named = matches!(self.rarity, Rarity::Rare | Rarity::Unique);
        if named && !self.base_type.is_empty() && self.base_type != self.name {
            format!("{} ({})", self.name, self.base_type)
        } else {
            self.name.clone()
        }
    }

    /// Every mod, implicits first.
    pub fn mods(&self) -> impl Iterator<Item = &ModLine> {
        self.implicits.iter().chain(&self.explicits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "Rarity: UNIQUE\nShavronne's Wrappings\nOccultist's Vestment\n--------\n\
        Sockets: B-B-B-B-B-B\nLevelReq: 62\n--------\nItem Level: 85\n--------\nImplicits: 0\n\
        --------\n{range:0.5}+(1-4) to Level of Socketed Gems\nSocketed Gems are Supported by \
        Level 30 Blasphemy";

    #[test]
    fn unique_header_sockets_and_mods() {
        let item = parse_item(BODY).unwrap();
        assert_eq!(item.rarity, Rarity::Unique);
        assert_eq!(item.name, "Shavronne's Wrappings");
        assert_eq!(item.base_type, "Occultist's Vestment");
        assert_eq!(item.socket_string(), "B-B-B-B-B-B");
        assert_eq!(item.link_count(), 6);
        assert_eq!(item.requirements.level, 62);
        assert_eq!(item.item_level, 85);
        assert!(item.implicits.is_empty());
        assert_eq!(item.explicits.len(), 2);
        assert_eq!(item.explicits[0].text, "+(1-4) to Level of Socketed Gems");
        assert_eq!(
            item.display(),
            "Shavronne's Wrappings (Occultist's Vestment)"
        );
    }

    #[test]
    fn rare_implicits_and_crafted() {
        let item = parse_item(
            "Rarity: RARE\nGloom Visor\nBone Circlet\n--------\nSockets: B-R G\n--------\n\
             Str: 25\nDex: 15\n--------\nImplicits: 1\n{range:0.5}+(20-30) to maximum Energy \
             Shield\n--------\n+80 to maximum Life\n{crafted}+35% to Cold Resistance\nCorrupted",
        )
        .unwrap();
        assert_eq!(item.socket_string(), "B-R G");
        assert_eq!(item.link_count(), 2);
        assert_eq!(item.requirements.str, 25);
        assert_eq!(item.implicits.len(), 1);
        assert_eq!(item.explicits.len(), 2);
        assert!(item.explicits[1].crafted);
        assert!(!item.explicits[0].crafted);
        assert!(item.corrupted);
    }

    #[test]
    fn magic_and_normal_use_name_as_base() {
        let item = parse_item("Rarity: MAGIC\nSturdy Iron Ring of Fire").unwrap();
        assert_eq!(item.base_type, item.name);
        assert_eq!(item.display(), "Sturdy Iron Ring of Fire");
    }

    #[test]
    fn variants_are_filtered_and_count_against_implicits() {
        let item = parse_item(
            "Rarity: UNIQUE\nThing\nBase\nSelected Variant: 2\nImplicits: 2\n\
             {variant:1}+10 to Strength\n{variant:2}+20 to Strength\n\
             {variant:1,2}+5 to Dexterity\n{variant:1}Only one",
        )
        .unwrap();
        let implicits: Vec<_> = item.implicits.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(implicits, ["+20 to Strength"]);
        let explicits: Vec<_> = item.explicits.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(explicits, ["+5 to Dexterity"]);
    }

    #[test]
    fn flat_format_skips_lines_before_implicits() {
        let item = parse_item(
            "Rarity: RARE\nA\nB\nQuality: 20\nArmour: 300\nImplicits: 0\n+1 to something",
        )
        .unwrap();
        assert_eq!(item.explicits.len(), 1);
    }

    #[test]
    fn empty_is_an_error() {
        assert_eq!(parse_item("  \n "), Err(ItemError::Empty));
    }
}
