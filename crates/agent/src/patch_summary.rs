//! Patch summary: classified changes grouped by area, with buffs, nerfs and reworks called out.
//!
//! This is deterministic: it groups and counts [`PatchChange`]s and never calls a model. Every
//! item keeps its line number and raw line, and the coverage table lists every section the
//! splitter read, so a reader can check nothing was lost.

use std::collections::BTreeMap;
use std::fmt::Write as _;

use poe_core::patch::{ChangeKind, Direction, EntityKind, PatchChange};
use poe_sources::patch_sections::{ParseReport, Section};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::patch_extract::{Extraction, ExtractionReport};

/// Where a change belongs in the summary, in display order.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Skills,
    Supports,
    Ascendancies,
    PassiveTree,
    UniqueItems,
    Items,
    Mechanics,
    Endgame,
    Monsters,
    Interface,
    BugFixes,
    Other,
}

impl Area {
    pub fn title(self) -> &'static str {
        match self {
            Self::Skills => "Skills",
            Self::Supports => "Support gems",
            Self::Ascendancies => "Ascendancies",
            Self::PassiveTree => "Passive tree",
            Self::UniqueItems => "Unique items",
            Self::Items => "Items",
            Self::Mechanics => "Mechanics",
            Self::Endgame => "Endgame and leagues",
            Self::Monsters => "Monsters",
            Self::Interface => "Interface",
            Self::BugFixes => "Bug fixes",
            Self::Other => "Other",
        }
    }
}

/// Section heading keywords, checked against the deepest heading first.
const HEADING_AREAS: &[(&str, Area)] = &[
    ("support gem", Area::Supports),
    ("skill gem", Area::Skills),
    ("ascendanc", Area::Ascendancies),
    ("passive", Area::PassiveTree),
    ("unique", Area::UniqueItems),
    ("skill", Area::Skills),
    ("item", Area::Items),
    ("endgame", Area::Endgame),
    ("atlas", Area::Endgame),
    ("league", Area::Endgame),
    ("monster", Area::Monsters),
    ("user interface", Area::Interface),
    ("player", Area::Mechanics),
];

/// The area of a change: bug fixes by kind, then the section headings, then the first entity.
pub fn area_of(change: &PatchChange) -> Area {
    if change.kind == ChangeKind::Fixed {
        return Area::BugFixes;
    }
    // The top heading is the post title, and "Bug Fixes" headings also hold non-fix updates.
    for heading in change.section_path.iter().skip(1).rev() {
        let heading = heading.to_lowercase();
        if heading.contains("bug fix") {
            continue;
        }
        if let Some(&(_, area)) = HEADING_AREAS.iter().find(|(key, _)| heading.contains(key)) {
            return area;
        }
    }
    match change.entities.first().map(|e| e.kind) {
        Some(EntityKind::Skill) => Area::Skills,
        Some(EntityKind::Support) => Area::Supports,
        Some(EntityKind::Ascendancy) => Area::Ascendancies,
        Some(EntityKind::Passive) => Area::PassiveTree,
        Some(EntityKind::UniqueItem) => Area::UniqueItems,
        Some(EntityKind::Item) => Area::Items,
        Some(EntityKind::Mechanic) => Area::Mechanics,
        Some(EntityKind::Monster) => Area::Monsters,
        Some(EntityKind::Endgame) => Area::Endgame,
        Some(EntityKind::Interface) => Area::Interface,
        Some(EntityKind::Other) | None => Area::Other,
    }
}

/// How a change is listed within its area, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Fixes,
    Buffs,
    Nerfs,
    Reworks,
    Mixed,
    New,
    Removed,
    Other,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Self::Fixes => "Fixes",
            Self::Buffs => "Buffs",
            Self::Nerfs => "Nerfs",
            Self::Reworks => "Reworks",
            Self::Mixed => "Mixed",
            Self::New => "New",
            Self::Removed => "Removed",
            Self::Other => "Other changes",
        }
    }
}

/// The group a change is listed under within its area.
pub fn group_of(change: &PatchChange) -> Group {
    match (change.kind, change.direction) {
        (ChangeKind::Fixed, _) => Group::Fixes,
        (ChangeKind::Reworked, _) => Group::Reworks,
        (_, Direction::Buff) => Group::Buffs,
        (_, Direction::Nerf) => Group::Nerfs,
        (_, Direction::Mixed) => Group::Mixed,
        (ChangeKind::Added, _) => Group::New,
        (ChangeKind::Removed, _) => Group::Removed,
        _ => Group::Other,
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SummaryItem {
    /// Line number among the post's change lines, starting at 0.
    pub line: usize,
    pub entities: Vec<String>,
    pub direction: Direction,
    pub summary: String,
    pub raw_line: String,
    pub section_path: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AreaSummary {
    pub area: Area,
    pub buffs: usize,
    pub nerfs: usize,
    pub groups: BTreeMap<Group, Vec<SummaryItem>>,
}

impl AreaSummary {
    pub fn len(&self) -> usize {
        self.groups.values().map(Vec::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// How many lines of one section made it into the summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SectionCoverage {
    pub path: Vec<String>,
    pub change_lines: usize,
    pub summarised: usize,
    pub notes: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PatchSummary {
    pub title: String,
    pub url: Option<String>,
    pub areas: Vec<AreaSummary>,
    pub coverage: Vec<SectionCoverage>,
    pub parse_report: ParseReport,
    pub extraction_report: ExtractionReport,
}

impl PatchSummary {
    /// Number of listed changes.
    pub fn len(&self) -> usize {
        self.areas.iter().map(AreaSummary::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// True when every change line the splitter read is in the summary.
    pub fn is_complete(&self) -> bool {
        self.coverage.iter().all(|s| s.summarised == s.change_lines)
    }
}

/// Builds the summary of a split and extracted post.
///
/// `extraction` must come from [`crate::patch_extract::lines_of`] over the same `sections`, so
/// line numbers line up.
pub fn summarize(
    title: &str,
    url: Option<&str>,
    sections: &[Section],
    parse_report: &ParseReport,
    extraction: &Extraction,
) -> PatchSummary {
    let mut areas: BTreeMap<Area, AreaSummary> = BTreeMap::new();
    for change in &extraction.changes {
        let area = area_of(change);
        let entry = areas.entry(area).or_insert_with(|| AreaSummary {
            area,
            buffs: 0,
            nerfs: 0,
            groups: BTreeMap::new(),
        });
        // Count by group, so a fix marked as a buff counts as a fix only.
        let group = group_of(change);
        match group {
            Group::Buffs => entry.buffs += 1,
            Group::Nerfs => entry.nerfs += 1,
            _ => {}
        }
        entry.groups.entry(group).or_default().push(SummaryItem {
            line: change.line,
            entities: change.entities.iter().map(|e| e.name.clone()).collect(),
            direction: change.direction,
            summary: change.summary.clone(),
            raw_line: change.raw_line.clone(),
            section_path: change.section_path.clone(),
        });
    }

    // Line numbers run through the sections in order, as in `lines_of`.
    let mut summarised = vec![false; sections.iter().map(|s| s.changes.len()).sum()];
    for change in &extraction.changes {
        if let Some(slot) = summarised.get_mut(change.line) {
            *slot = true;
        }
    }
    let mut next = 0;
    let coverage = sections
        .iter()
        .map(|section| {
            let range = next..next + section.changes.len();
            next = range.end;
            SectionCoverage {
                path: section.path.clone(),
                change_lines: section.changes.len(),
                summarised: summarised[range].iter().filter(|&&done| done).count(),
                notes: section.notes.len(),
            }
        })
        .collect();

    PatchSummary {
        title: title.to_owned(),
        url: url.map(str::to_owned),
        areas: areas.into_values().collect(),
        coverage,
        parse_report: parse_report.clone(),
        extraction_report: extraction.report.clone(),
    }
}

impl PatchSummary {
    /// Renders the summary as Markdown. Each item ends with its line number, and the raw lines
    /// follow in an appendix under the same numbers.
    pub fn to_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# {}\n", self.title);
        if let Some(url) = &self.url {
            let _ = writeln!(out, "Source: {url}\n");
        }
        let _ = writeln!(out, "{} changes.\n", self.len());
        let _ = writeln!(out, "| Area | Changes | Buffs | Nerfs |\n|---|---|---|---|");
        for area in &self.areas {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                area.area.title(),
                area.len(),
                area.buffs,
                area.nerfs
            );
        }

        for area in &self.areas {
            let _ = writeln!(out, "\n## {}\n", area.area.title());
            for (group, items) in &area.groups {
                let _ = writeln!(out, "### {} ({})\n", group.title(), items.len());
                for item in items {
                    let name = if item.entities.is_empty() {
                        String::new()
                    } else {
                        format!("**{}**: ", item.entities.join(", "))
                    };
                    let _ = writeln!(out, "- {name}{} [L{}]", item.summary, item.line);
                }
                out.push('\n');
            }
        }

        self.render_reports(&mut out);

        let _ = writeln!(out, "\n## Raw lines\n");
        let mut items: Vec<&SummaryItem> = self
            .areas
            .iter()
            .flat_map(|a| a.groups.values().flatten())
            .collect();
        items.sort_by_key(|item| item.line);
        for item in items {
            let _ = writeln!(out, "- L{}: {}", item.line, item.raw_line);
        }
        out
    }

    fn render_reports(&self, out: &mut String) {
        let p = &self.parse_report;
        let e = &self.extraction_report;
        let _ = writeln!(out, "## Parse report\n");
        let _ = writeln!(
            out,
            "Read {} sections, {} change lines and {} notes. Skipped {} nodes. Summarised {} of {} change lines in {} model calls.\n",
            p.sections,
            p.change_lines,
            p.notes,
            p.skipped.len(),
            e.classified,
            e.lines_in,
            e.model_calls
        );
        for skipped in &p.skipped {
            let _ = writeln!(
                out,
                "- Skipped {} ({}) in {}",
                skipped.node_type,
                skipped.reason,
                skipped.path.join(" > ")
            );
        }
        for line in &e.unclassified {
            let _ = writeln!(out, "- Not classified ({}): {}", line.reason, line.text);
        }
        for dropped in &e.dropped_entities {
            let _ = writeln!(
                out,
                "- Dropped entity {:?}, not in its line: {}",
                dropped.name, dropped.raw_line
            );
        }
        let _ = writeln!(
            out,
            "\n| Section | Change lines | Summarised | Notes |\n|---|---|---|---|"
        );
        for section in &self.coverage {
            let path = section.path.iter().skip(1).cloned().collect::<Vec<_>>();
            let name = if path.is_empty() {
                section.path.join(" > ")
            } else {
                path.join(" > ")
            };
            let _ = writeln!(
                out,
                "| {name} | {} | {} | {} |",
                section.change_lines, section.summarised, section.notes
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use poe_core::patch::Entity;
    use poe_sources::patch_sections::ChangeLine;

    use super::*;
    use crate::patch_extract::UnclassifiedLine;

    fn change(line: usize, path: &[&str], kind: ChangeKind, direction: Direction) -> PatchChange {
        PatchChange {
            line,
            section_path: path.iter().map(|s| (*s).to_owned()).collect(),
            parents: vec![],
            raw_line: format!("raw {line}"),
            entities: vec![Entity {
                name: format!("E{line}"),
                kind: EntityKind::Skill,
            }],
            kind,
            direction,
            summary: format!("summary {line}"),
        }
    }

    #[test]
    fn areas_come_from_kind_then_headings_then_entities() {
        let post = "Content Update 1.0.0";
        let c = change(
            0,
            &[post, "Skill Changes", "Bow Skill Changes"],
            ChangeKind::Changed,
            Direction::Buff,
        );
        assert_eq!(area_of(&c), Area::Skills);
        let c = change(
            0,
            &[post, "Support Gem Changes"],
            ChangeKind::Changed,
            Direction::Buff,
        );
        assert_eq!(area_of(&c), Area::Supports);
        let c = change(
            0,
            &[post, "Ascendancy Changes", "Lich"],
            ChangeKind::Changed,
            Direction::Buff,
        );
        assert_eq!(area_of(&c), Area::Ascendancies);
        let c = change(
            0,
            &[post, "Item Changes"],
            ChangeKind::Fixed,
            Direction::Buff,
        );
        assert_eq!(area_of(&c), Area::BugFixes);
        // An update listed under Bug Fixes that isn't a fix goes by its entity.
        let c = change(
            0,
            &[post, "Bug Fixes", "Updated Patch Notes:"],
            ChangeKind::Changed,
            Direction::Nerf,
        );
        assert_eq!(area_of(&c), Area::Skills);
        // The post title never decides the area, even though it may contain a keyword.
        let mut c = change(
            0,
            &["Hotfix for the Unique Items update"],
            ChangeKind::Changed,
            Direction::Nerf,
        );
        c.entities.clear();
        assert_eq!(area_of(&c), Area::Other);
    }

    #[test]
    fn groups_call_out_buffs_nerfs_and_reworks() {
        let path = ["P", "Skill Changes"];
        assert_eq!(
            group_of(&change(0, &path, ChangeKind::Reworked, Direction::Mixed)),
            Group::Reworks
        );
        assert_eq!(
            group_of(&change(0, &path, ChangeKind::Changed, Direction::Buff)),
            Group::Buffs
        );
        assert_eq!(
            group_of(&change(0, &path, ChangeKind::Removed, Direction::Nerf)),
            Group::Nerfs
        );
        assert_eq!(
            group_of(&change(0, &path, ChangeKind::Added, Direction::Neutral)),
            Group::New
        );
        assert_eq!(
            group_of(&change(0, &path, ChangeKind::Fixed, Direction::Buff)),
            Group::Fixes
        );
        assert_eq!(
            group_of(&change(0, &path, ChangeKind::Renamed, Direction::Neutral)),
            Group::Other
        );
    }

    fn section(path: &[&str], lines: usize) -> Section {
        Section {
            path: path.iter().map(|s| (*s).to_owned()).collect(),
            changes: (0..lines)
                .map(|i| ChangeLine {
                    text: format!("raw {i}"),
                    parents: vec![],
                    group: None,
                })
                .collect(),
            notes: vec![],
        }
    }

    #[test]
    fn fixes_do_not_count_as_buffs_or_nerfs() {
        let path = ["P", "Bug Fixes"];
        let extraction = Extraction {
            changes: vec![
                change(0, &path, ChangeKind::Fixed, Direction::Buff),
                change(1, &path, ChangeKind::Fixed, Direction::Nerf),
            ],
            report: ExtractionReport::default(),
        };
        let summary = summarize(
            "P",
            None,
            &[section(&path, 2)],
            &ParseReport::default(),
            &extraction,
        );
        let area = &summary.areas[0];
        assert_eq!((area.buffs, area.nerfs), (0, 0));
        assert_eq!(area.groups[&Group::Fixes].len(), 2);
    }

    #[test]
    fn coverage_counts_each_sections_lines_and_flags_missing_ones() {
        let sections = [
            section(&["P"], 0),
            section(&["P", "Skill Changes"], 2),
            section(&["P", "Item Changes"], 1),
        ];
        let extraction = Extraction {
            changes: vec![
                change(
                    0,
                    &["P", "Skill Changes"],
                    ChangeKind::Changed,
                    Direction::Buff,
                ),
                change(
                    2,
                    &["P", "Item Changes"],
                    ChangeKind::Changed,
                    Direction::Nerf,
                ),
            ],
            report: ExtractionReport {
                lines_in: 3,
                classified: 2,
                unclassified: vec![UnclassifiedLine {
                    section_path: vec!["P".into(), "Skill Changes".into()],
                    text: "raw 1".into(),
                    reason: "not in the model output".into(),
                }],
                ..ExtractionReport::default()
            },
        };
        let summary = summarize("P", None, &sections, &ParseReport::default(), &extraction);

        let counts: Vec<(usize, usize)> = summary
            .coverage
            .iter()
            .map(|s| (s.change_lines, s.summarised))
            .collect();
        assert_eq!(counts, [(0, 0), (2, 1), (1, 1)]);
        assert!(!summary.is_complete());
        assert_eq!(summary.len(), 2);
        assert_eq!(summary.areas[0].area, Area::Skills);
        assert_eq!(summary.areas[0].buffs, 1);

        let md = summary.to_markdown();
        assert!(md.contains("- **E0**: summary 0 [L0]"), "{md}");
        assert!(md.contains("- L2: raw 2"), "{md}");
        assert!(
            md.contains("Not classified (not in the model output): raw 1"),
            "{md}"
        );
    }
}
