//! A build: a PoB export shown as gear with weak items and suggested affixes, or a Build Planner
//! file shown as the guide author's plan with advice for each slot.

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use pob::build_file::{BuildFile, Levels, SlotHint, gem_name};
use pob::compare::{
    AdviceStatus, SlotComparison, UniqueCheck, Verdict, compare_skills, compare_slot, find_hint,
    slot_label,
};
use pob::{EquippedItem, ItemReport, Severity};

use crate::data::characters::{BuildEntry, Kind};
use crate::theme::{self, Palette, palette};
use crate::ui::{chip, dot, empty_state, icon, icon_tile, kicker, page_header, panel};

const LIST_WIDTH: f32 = 380.;
const DETAIL_WIDTH: f32 = 960.;
/// The "Skills and passives" entry in a plan's list.
const OVERVIEW: &str = "\u{1}overview";

pub enum BuildEvent {
    /// A question to take to the chat.
    Ask(String),
    /// Remove the shown build.
    Remove,
    /// Replace the shown PoB build with a newer code.
    Update,
    /// Go to the page that adds a build.
    Add,
}

pub struct BuildView {
    build: Option<BuildEntry>,
    /// The character's other build of the opposite kind: a guide for gear, gear for a guide.
    /// When there is one, the page compares the two.
    partner: Option<BuildEntry>,
    /// The selected slot. For a plan, [`OVERVIEW`] selects the skills page.
    selected: Option<String>,
    confirm_remove: bool,
}

impl EventEmitter<BuildEvent> for BuildView {}

impl BuildView {
    pub fn new() -> Self {
        Self {
            build: None,
            partner: None,
            selected: None,
            confirm_remove: false,
        }
    }

    pub fn set_build(
        &mut self,
        build: Option<BuildEntry>,
        partner: Option<BuildEntry>,
        cx: &mut Context<Self>,
    ) {
        self.partner = partner;
        self.selected = build.as_ref().and_then(|b| match &b.kind {
            // Open on the weakest item: that is what the user came to fix.
            Kind::Gear { report, .. } => report
                .items
                .iter()
                .min_by_key(|r| rank(r.severity))
                .map(|r| r.slot.clone()),
            Kind::Plan(_) => Some(OVERVIEW.to_owned()),
        });
        self.build = build;
        self.confirm_remove = false;
        cx.notify();
    }

    fn select(&mut self, key: String, cx: &mut Context<Self>) {
        self.selected = Some(key);
        cx.notify();
    }

    fn remove_button(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.confirm_remove {
            h_flex()
                .gap_2()
                .child(
                    Button::new("confirm-remove")
                        .danger()
                        .label("Remove build")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_remove = false;
                            cx.emit(BuildEvent::Remove);
                        })),
                )
                .child(
                    Button::new("cancel-remove")
                        .ghost()
                        .label("Cancel")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.confirm_remove = false;
                            cx.notify();
                        })),
                )
                .into_any_element()
        } else {
            Button::new("remove")
                .ghost()
                .icon(IconName::Delete)
                .label("Remove")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.confirm_remove = true;
                    cx.notify();
                }))
                .into_any_element()
        }
    }
}

fn rank(severity: Severity) -> u8 {
    match severity {
        Severity::Weak => 0,
        Severity::Fair => 1,
        Severity::Good => 2,
    }
}

fn severity_label(severity: Severity) -> &'static str {
    match severity {
        Severity::Good => "Solid",
        Severity::Fair => "Could improve",
        Severity::Weak => "Weak",
    }
}

impl Render for BuildView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        let Some(build) = self.build.clone() else {
            return empty_state(
                IconName::Users,
                "No build selected",
                "Add a build from a Path of Building code, a pobb.in link or a build file.",
                &p,
            )
            .child(
                Button::new("add-first")
                    .primary()
                    .icon(IconName::Plus)
                    .label("Add a build")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BuildEvent::Add))),
            )
            .into_any_element();
        };
        match &build.kind {
            Kind::Gear { summary, report } => self.render_gear(&build, summary, report, &p, cx),
            Kind::Plan(plan) => self.render_plan(&build, plan, &p, cx),
        }
    }
}

// ---- Gear from a PoB export ----

impl BuildView {
    fn render_gear(
        &self,
        build: &BuildEntry,
        summary: &pob::BuildSummary,
        report: &pob::BuildReport,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if summary.items.is_empty() {
            return empty_state(
                IconName::Shield,
                "This build has no gear",
                "The PoB file has no equipped items in the selected item set.",
                p,
            )
            .into_any_element();
        }
        let weak = report.weak_count();
        let subtitle = build.main_skill().map_or_else(
            || "No skills".to_owned(),
            |g| {
                let supports: Vec<_> = g.supports.iter().map(|s| s.name.as_str()).collect();
                if supports.is_empty() {
                    g.skill.name.clone()
                } else {
                    format!("{} + {}", g.skill.name, supports.join(", "))
                }
            },
        );
        let action = h_flex()
            .gap_3()
            .items_center()
            .child(chip(
                if weak == 0 {
                    "No weak items".to_owned()
                } else {
                    format!("{weak} weak item{}", if weak == 1 { "" } else { "s" })
                },
                if weak == 0 { p.buff } else { p.nerf },
            ))
            .child(
                Button::new("update")
                    .outline()
                    .icon(IconName::RefreshCw)
                    .label("Update")
                    .tooltip("Replace this build with a newer Path of Building code")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(BuildEvent::Update))),
            )
            .child(self.remove_button(cx))
            .into_any_element();

        v_flex()
            .size_full()
            .child(page_header(build.name.clone(), subtitle, Some(action), p))
            .child(resistances(report, p))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(self.gear_list(summary, report, p, cx))
                    .child(self.gear_detail(summary, report, p, cx)),
            )
            .into_any_element()
    }

    fn gear_list(
        &self,
        summary: &pob::BuildSummary,
        report: &pob::BuildReport,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let guide = self.guide();
        let mut rows = Vec::new();
        for (equipped, item_report) in summary.items.iter().zip(&report.items) {
            let verdict = guide
                .and_then(|plan| find_hint(plan, &equipped.slot))
                .map(|hint| compare_slot(hint, &summary.items).verdict());
            rows.push(self.slot_row(equipped, item_report, verdict, p, cx));
        }
        list_column(rows, p)
    }

    fn slot_row(
        &self,
        equipped: &EquippedItem,
        report: &ItemReport,
        verdict: Option<Verdict>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let selected = self.selected.as_deref() == Some(equipped.slot.as_str());
        let slot = equipped.slot.clone();
        let tone = p.severity(report.severity);
        row_shell(
            SharedString::from(format!("slot-{}", equipped.slot)),
            selected,
            p,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.select(slot.clone(), cx)))
        .child(div().pt(px(7.)).child(dot(tone.solid)))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(
                    div()
                        .text_sm()
                        .text_color(p.faint)
                        .child(equipped.slot.clone()),
                )
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.rarity(equipped.item.rarity))
                        .truncate()
                        .child(equipped.item.name.clone()),
                )
                .children(
                    report
                        .issues
                        .first()
                        .cloned()
                        .map(|text| div().text_sm().text_color(p.muted).truncate().child(text)),
                )
                .children(verdict.and_then(|v| verdict_chip(v, p))),
        )
    }

    fn gear_detail(
        &self,
        summary: &pob::BuildSummary,
        report: &pob::BuildReport,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let found = summary
            .items
            .iter()
            .zip(&report.items)
            .find(|(e, _)| Some(e.slot.as_str()) == self.selected.as_deref());
        let Some((equipped, item_report)) = found else {
            return div().flex_1().into_any_element();
        };
        let item = &equipped.item;
        let tone = p.severity(item_report.severity);

        let mods = |lines: &[pob::item::ModLine], tint: Hsla| -> Vec<Div> {
            lines
                .iter()
                .map(|m| {
                    h_flex()
                        .gap_2()
                        .child(div().text_color(tint).child(m.text.clone()))
                        .children(m.crafted.then(|| chip("crafted", p.fix)))
                })
                .collect()
        };

        let mut meta = Vec::new();
        if item.item_level > 0 {
            meta.push(format!("Item level {}", item.item_level));
        }
        if item.requirements.level > 0 {
            meta.push(format!("Requires level {}", item.requirements.level));
        }
        let sockets = item.socket_string();
        if !sockets.is_empty() {
            meta.push(format!("Sockets {sockets}"));
        }
        let subtitle = if item.base_type == item.name {
            meta.join(" · ")
        } else {
            std::iter::once(item.base_type.clone())
                .chain(meta)
                .collect::<Vec<_>>()
                .join(" · ")
        };

        let prompt = format!(
            "Is a new {} better than my {}? I'm looking at an upgrade and will paste it next.",
            equipped.slot, item.name
        );

        let mut body = detail_body();
        body = body.child(
            v_flex()
                .gap_3()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(chip(equipped.slot.clone(), p.neutral))
                        .child(chip(item.rarity.as_str(), p.neutral))
                        .child(chip(severity_label(item_report.severity), tone)),
                )
                .child(
                    div()
                        .text_size(px(28.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(p.rarity(item.rarity))
                        .child(item.name.clone()),
                )
                .child(div().text_color(p.muted).child(subtitle)),
        );

        let modifiers = panel(p)
            .p_5()
            .flex()
            .flex_col()
            .gap_2p5()
            .children(mods(&item.implicits, p.muted))
            .children(
                (!item.implicits.is_empty() && !item.explicits.is_empty())
                    .then(|| div().h_px().bg(p.border)),
            )
            .children(mods(&item.explicits, p.text))
            .children(
                (item.implicits.is_empty() && item.explicits.is_empty())
                    .then(|| div().text_color(p.muted).child("No modifiers")),
            );
        body = body.child(
            match self.guide_section(&equipped.slot, &summary.items, p) {
                // Your item on the left, the guide's advice for the slot on the right.
                Some((title, guide)) => h_flex()
                    .gap_4()
                    .items_stretch()
                    .child(side_column(kicker("Your item", p.faint), modifiers))
                    .child(side_column(kicker(title, p.faint), guide)),
                None => v_flex()
                    .gap_3()
                    .child(kicker("Modifiers", p.faint))
                    .child(modifiers),
            },
        );

        if !item_report.issues.is_empty() {
            body = body.child(
                v_flex()
                    .gap_3()
                    .child(kicker("Why it's flagged", p.faint))
                    .child(
                        v_flex()
                            .gap_2()
                            .p_5()
                            .rounded_xl()
                            .bg(tone.bg)
                            .border_1()
                            .border_color(tone.border)
                            .children(item_report.issues.iter().map(|issue| {
                                h_flex()
                                    .gap_3()
                                    .items_start()
                                    .child(
                                        div()
                                            .mt(px(3.))
                                            .child(icon(IconName::TriangleAlert, tone.fg)),
                                    )
                                    .child(div().flex_1().text_color(tone.fg).child(issue.clone()))
                            })),
                    ),
            );
        }

        if !item_report.recommended.is_empty() {
            let rows: Vec<_> = item_report
                .recommended
                .iter()
                .enumerate()
                .map(|(i, rec)| {
                    h_flex()
                        .gap_4()
                        .items_start()
                        .px_5()
                        .py_3p5()
                        .when(i > 0, |row| row.border_t_1().border_color(p.border))
                        .child(icon_tile(IconName::ArrowUp, p.buff))
                        .child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(rec.affix.clone()),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(p.muted)
                                        .child(rec.reason.clone()),
                                ),
                        )
                })
                .collect();
            body = body.child(
                v_flex()
                    .gap_3()
                    .child(kicker("Affixes to look for", p.faint))
                    .child(panel(p).children(rows)),
            );
        }

        body = body.child(ask_button(prompt, cx));

        if !equipped.skills.is_empty() {
            let groups: Vec<_> = equipped
                .skills
                .iter()
                .enumerate()
                .map(|(i, group)| {
                    let supports = group
                        .supports
                        .iter()
                        .map(|s| s.name.as_str())
                        .collect::<Vec<_>>()
                        .join(" · ");
                    v_flex()
                        .gap_1()
                        .px_5()
                        .py_3p5()
                        .when(i > 0, |row| row.border_t_1().border_color(p.border))
                        .child(div().font_weight(FontWeight::MEDIUM).child(format!(
                            "{} · level {}",
                            group.skill.name, group.skill.level
                        )))
                        .child(div().text_sm().text_color(p.muted).child(supports))
                })
                .collect();
            body = body.child(
                v_flex()
                    .gap_3()
                    .child(kicker("Socketed skills", p.faint))
                    .child(panel(p).children(groups)),
            );
        }
        detail_column(body)
    }
}

impl BuildView {
    /// The partner build as a guide, when this page is gear.
    fn guide(&self) -> Option<&BuildFile> {
        match &self.partner.as_ref()?.kind {
            Kind::Plan(plan) => Some(plan),
            Kind::Gear { .. } => None,
        }
    }

    /// The partner build's gear, when this page is a guide.
    fn worn(&self) -> Option<(&pob::BuildSummary, &pob::BuildReport)> {
        match &self.partner.as_ref()?.kind {
            Kind::Gear { summary, report } => Some((summary, report)),
            Kind::Plan(_) => None,
        }
    }

    /// The guide's heading and panel for a worn slot: the unique it names and which advised
    /// affixes the item has.
    fn guide_section(
        &self,
        slot: &str,
        worn: &[EquippedItem],
        p: &Palette,
    ) -> Option<(String, Div)> {
        let plan = self.guide()?;
        let name = self.partner.as_ref().map(|b| b.name.clone())?;
        let title = format!("Guide: {name}");
        let Some(hint) = find_hint(plan, slot) else {
            return Some((
                title,
                panel(p)
                    .p_5()
                    .text_color(p.muted)
                    .child("The guide has nothing for this slot."),
            ));
        };
        let comparison = compare_slot(hint, worn);
        Some((title, comparison_panel(&comparison, hint, p)))
    }
}

/// One side of the item and guide comparison: a heading over a panel, with the panel filling
/// the height so both sides line up.
fn side_column(heading: Div, body: Div) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_3()
        .child(heading)
        .child(body.flex_1())
}

/// What the guide asks for in a slot, with a check beside each thing the item has.
fn comparison_panel(comparison: &SlotComparison, hint: &SlotHint, p: &Palette) -> Div {
    panel(p)
        .p_5()
        .flex()
        .flex_col()
        .gap_3()
        .child(comparison_rows(comparison, hint, p))
}

fn comparison_rows(comparison: &SlotComparison, hint: &SlotHint, p: &Palette) -> Div {
    let mut rows: Vec<Div> = Vec::new();
    if let Some(unique) = &hint.unique_name {
        let (name, tone, text) = match comparison.unique {
            UniqueCheck::Have => (IconName::CircleCheck, p.buff, "You have it"),
            _ => (IconName::CircleAlert, p.mixed, "You wear something else"),
        };
        rows.push(
            h_flex()
                .gap_3()
                .items_start()
                .child(div().mt(px(3.)).child(icon(name, tone.fg)))
                .child(
                    v_flex()
                        .gap_0p5()
                        .child(div().font_weight(FontWeight::MEDIUM).child(unique.clone()))
                        .child(div().text_sm().text_color(tone.fg).child(text)),
                ),
        );
    }
    for line in &comparison.advice {
        let (name, color, text_color) = match line.status {
            AdviceStatus::Found => (IconName::CircleCheck, p.buff.fg, p.text),
            AdviceStatus::NotFound => (IconName::CircleX, p.nerf.fg, p.text),
            AdviceStatus::Note => (IconName::Info, p.faint, p.muted),
        };
        rows.push(
            h_flex()
                .gap_3()
                .items_start()
                .child(div().mt(px(3.)).child(icon(name, color)))
                .child(
                    div()
                        .flex_1()
                        .text_color(text_color)
                        .child(line.text.clone()),
                ),
        );
    }
    if rows.is_empty() {
        rows.push(
            div()
                .text_color(p.muted)
                .child("The guide gives no advice for this slot."),
        );
    }
    let asked = comparison.asked();
    let mut panel = v_flex().gap_3().children(rows);
    if asked > 0 {
        panel = panel.child(
            div()
                .pt_3()
                .border_t_1()
                .border_color(p.border)
                .text_sm()
                .text_color(p.muted)
                .child(format!(
                    "{} of {asked} advised affixes found on your item. The match is by \
                     wording, so a guide's phrasing can miss an affix you do have.",
                    comparison.found()
                )),
        );
    }
    panel
}

/// A one-line "matches the guide" marker for a list row. None when the guide has nothing to
/// check for the slot.
fn verdict_chip(verdict: Verdict, p: &Palette) -> Option<Div> {
    let (text, tone) = match verdict {
        Verdict::NoAdvice => return None,
        Verdict::Match => ("Matches the guide", p.buff),
        Verdict::Partial => ("Partly matches the guide", p.mixed),
        Verdict::Differs => ("Differs from the guide", p.nerf),
        Verdict::Empty => ("Guide has advice, slot empty", p.nerf),
    };
    Some(div().text_sm().text_color(tone.fg).truncate().child(text))
}

fn resistances(report: &pob::BuildReport, p: &Palette) -> Div {
    let r = report.resistances;
    v_flex()
        .flex_none()
        .gap_2()
        .px_8()
        .py_5()
        .border_b_1()
        .border_color(p.border)
        .child(div().text_sm().text_color(p.faint).child(r.label()))
        .child(
            h_flex()
                .gap_3()
                .child(resist_tile("Fire", r.fire, theme::fire(), p))
                .child(resist_tile("Cold", r.cold, theme::cold(), p))
                .child(resist_tile("Lightning", r.lightning, theme::lightning(), p))
                .child(resist_tile("Chaos", r.chaos, theme::chaos(), p)),
        )
}

fn resist_tile(name: &str, total: i32, color: Hsla, p: &Palette) -> Div {
    let cap = pob::analysis::RESISTANCE_CAP;
    let ok = total >= cap;
    let fill = total.clamp(0, cap) as f32 / cap as f32;
    v_flex()
        .flex_1()
        .min_w_0()
        .gap_2()
        .p_4()
        .rounded_xl()
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .child(
            h_flex()
                .gap_2()
                .items_center()
                .child(dot(color))
                .child(div().text_sm().text_color(p.muted).child(name.to_owned())),
        )
        .child(
            h_flex()
                .gap_1p5()
                .items_end()
                .child(
                    div()
                        .text_size(px(26.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if ok { p.buff.fg } else { p.nerf.fg })
                        .child(format!("{total}%")),
                )
                .child(
                    div()
                        .pb_1()
                        .text_sm()
                        .text_color(p.faint)
                        .child(format!("of {cap}%")),
                ),
        )
        .child(
            div()
                .h(px(4.))
                .w_full()
                .rounded_full()
                .bg(p.border)
                .child(div().h_full().w(relative(fill)).rounded_full().bg(color)),
        )
}

// ---- A Build Planner file ----

/// Only web links open from a file, since the file can come from anywhere.
fn safe_link(link: &str) -> Option<String> {
    let url = reqwest::Url::parse(link.trim()).ok()?;
    matches!(url.scheme(), "http" | "https").then(|| url.to_string())
}

fn levels_text(levels: Levels) -> Option<String> {
    levels.map(|(from, to)| {
        if from == to {
            format!("Level {from}")
        } else {
            format!("Levels {from} to {to}")
        }
    })
}

fn slot_title(slot: &SlotHint) -> String {
    slot_label(slot)
}

impl BuildView {
    fn render_plan(
        &self,
        build: &BuildEntry,
        plan: &BuildFile,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut subtitle = vec!["Build file".to_owned()];
        if let Some(author) = &plan.author {
            subtitle.push(format!("by {author}"));
        }
        if let Some(ascendancy) = &plan.ascendancy {
            subtitle.push(ascendancy.clone());
        }
        let mut action = h_flex().gap_3().items_center();
        if let Some(link) = plan.link.as_deref().and_then(safe_link) {
            action = action.child(
                Button::new("open-guide")
                    .outline()
                    .icon(IconName::ExternalLink)
                    .label("Open guide")
                    .on_click(move |_, _, cx| cx.open_url(&link)),
            );
        }
        let action = action.child(self.remove_button(cx)).into_any_element();

        let mut rows = vec![self.overview_row(plan, p, cx)];
        for (i, slot) in plan.slots.iter().enumerate() {
            let verdict = self
                .worn()
                .map(|(summary, _)| compare_slot(slot, &summary.items).verdict());
            rows.push(self.plan_slot_row(i, slot, verdict, p, cx));
        }
        let detail = match plan
            .slots
            .iter()
            .enumerate()
            .find(|(i, _)| self.selected.as_deref() == Some(slot_key(*i).as_str()))
        {
            Some((_, slot)) => self.slot_advice(slot, p, cx),
            None => self.overview(plan, p),
        };

        v_flex()
            .size_full()
            .child(page_header(
                build.name.clone(),
                subtitle.join(" · "),
                Some(action),
                p,
            ))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .child(list_column(rows, p))
                    .child(detail),
            )
            .into_any_element()
    }

    fn overview_row(&self, plan: &BuildFile, p: &Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        let selected = self.selected.as_deref() == Some(OVERVIEW);
        row_shell("overview".into(), selected, p)
            .on_click(cx.listener(|this, _, _, cx| this.select(OVERVIEW.to_owned(), cx)))
            .child(
                div()
                    .pt(px(2.))
                    .child(icon(IconName::BookOpen, p.accent.fg)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_0p5()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Skills and passives"),
                    )
                    .child(div().text_sm().text_color(p.muted).child(format!(
                        "{} skill{} · {} passive{}",
                        plan.skills.len(),
                        if plan.skills.len() == 1 { "" } else { "s" },
                        plan.passives.len(),
                        if plan.passives.len() == 1 { "" } else { "s" },
                    ))),
            )
    }

    fn plan_slot_row(
        &self,
        index: usize,
        slot: &SlotHint,
        verdict: Option<Verdict>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = slot_key(index);
        let selected = self.selected.as_deref() == Some(key.as_str());
        let first_line = slot
            .text
            .as_deref()
            .and_then(|t| t.lines().next())
            .map(str::to_owned);
        row_shell(
            SharedString::from(format!("plan-slot-{index}")),
            selected,
            p,
        )
        .on_click(cx.listener(move |this, _, _, cx| this.select(key.clone(), cx)))
        .child(div().pt(px(7.)).child(dot(if slot.text.is_some() {
            p.accent.solid
        } else {
            p.border_strong
        })))
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_0p5()
                .child(div().text_sm().text_color(p.faint).child(slot_title(slot)))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .text_color(if slot.unique_name.is_some() {
                            p.mixed.fg
                        } else {
                            p.text
                        })
                        .child(
                            slot.unique_name
                                .clone()
                                .unwrap_or_else(|| "Any item".to_owned()),
                        ),
                )
                .children(match verdict.and_then(|v| verdict_chip(v, p)) {
                    Some(chip) => Some(chip),
                    None => first_line
                        .map(|line| div().text_sm().text_color(p.muted).truncate().child(line)),
                }),
        )
    }

    fn slot_advice(&self, slot: &SlotHint, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let title = slot
            .unique_name
            .clone()
            .unwrap_or_else(|| "Any item".to_owned());
        let mut chips = h_flex()
            .gap_2()
            .items_center()
            .child(chip(slot_title(slot), p.neutral));
        if let Some(levels) = levels_text(slot.levels) {
            chips = chips.child(chip(levels, p.neutral));
        }
        let mut body = detail_body().child(
            v_flex().gap_3().child(chips).child(
                div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if slot.unique_name.is_some() {
                        p.mixed.fg
                    } else {
                        p.text
                    })
                    .child(title.clone()),
            ),
        );
        let advice = match &slot.text {
            Some(text) => panel(p).p_5().flex().flex_col().gap_2().children(
                text.lines()
                    .map(|line| div().line_height(relative(1.45)).child(line.to_owned()))
                    .collect::<Vec<_>>(),
            ),
            None => panel(p)
                .p_5()
                .text_color(p.muted)
                .child("The guide gives no advice for this slot."),
        };
        body = body.child(
            v_flex()
                .gap_3()
                .child(kicker("From the guide", p.faint))
                .child(advice),
        );
        if let Some((summary, _)) = self.worn() {
            let comparison = compare_slot(slot, &summary.items);
            let name = self
                .partner
                .as_ref()
                .map(|b| b.name.clone())
                .unwrap_or_default();
            let worn_line = match &comparison.equipped {
                Some(item) => format!("You wear {item}."),
                None => "You wear nothing in this slot.".to_owned(),
            };
            body = body.child(
                v_flex()
                    .gap_3()
                    .child(kicker(format!("Your gear: {name}"), p.faint))
                    .child(
                        panel(p)
                            .p_5()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(div().font_weight(FontWeight::MEDIUM).child(worn_line))
                            .child(comparison_rows(&comparison, slot, p)),
                    ),
            );
        }
        let prompt = match &slot.text {
            Some(text) => format!(
                "My guide's advice for the {} slot is:\n{text}\nI'm considering an item for it \
                 and will paste it next. Does it fit?",
                slot_title(slot)
            ),
            None => format!(
                "I'm considering an item for my {} slot and will paste it next. Is it good?",
                slot_title(slot)
            ),
        };
        body = body.child(ask_button(prompt, cx));
        detail_column(body)
    }

    fn overview(&self, plan: &BuildFile, p: &Palette) -> AnyElement {
        let mut body = detail_body();
        if let Some(description) = &plan.description {
            body = body.child(
                v_flex()
                    .gap_3()
                    .child(kicker("About this build", p.faint))
                    .child(
                        panel(p).p_5().flex().flex_col().gap_2().children(
                            description
                                .lines()
                                .map(|line| {
                                    div().line_height(relative(1.45)).child(line.to_owned())
                                })
                                .collect::<Vec<_>>(),
                        ),
                    ),
            );
        }

        if plan.skills.is_empty() {
            body = body.child(
                v_flex().gap_3().child(kicker("Skills", p.faint)).child(
                    panel(p)
                        .p_5()
                        .text_color(p.muted)
                        .child("This build file lists no skills."),
                ),
            );
        } else {
            // Which of the guide's gems the character's build has, when there is one to compare.
            let have = self
                .worn()
                .map(|(summary, _)| compare_skills(plan, &summary.skill_groups));
            let mark = |found: Option<bool>| -> Option<Div> {
                found.map(|found| {
                    div().child(if found {
                        icon(IconName::CircleCheck, p.buff.fg)
                    } else {
                        icon(IconName::CircleX, p.nerf.fg)
                    })
                })
            };
            let groups: Vec<_> = plan
                .skills
                .iter()
                .enumerate()
                .map(|(i, skill)| {
                    let found = have.as_ref().and_then(|h| h.get(i));
                    let mut group = v_flex()
                        .gap_1p5()
                        .px_5()
                        .py_3p5()
                        .when(i > 0, |row| row.border_t_1().border_color(p.border))
                        .child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .children(mark(found.map(|f| f.have)))
                                .child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(gem_name(&skill.id)),
                                )
                                .children(levels_text(skill.levels).map(|l| chip(l, p.neutral))),
                        )
                        .children(
                            skill
                                .text
                                .clone()
                                .map(|t| div().text_sm().text_color(p.muted).child(t)),
                        );
                    for (n, support) in skill.supports.iter().enumerate() {
                        let support_found = found.and_then(|f| f.supports.get(n)).map(|s| s.1);
                        group = group.child(
                            h_flex()
                                .gap_2()
                                .items_center()
                                .child(icon(IconName::ArrowRight, p.faint))
                                .children(mark(support_found))
                                .child(div().text_color(p.muted).child(gem_name(&support.id)))
                                .children(
                                    support
                                        .text
                                        .clone()
                                        .map(|t| div().text_sm().text_color(p.faint).child(t)),
                                ),
                        );
                    }
                    group
                })
                .collect();
            body = body.child(
                v_flex()
                    .gap_3()
                    .child(kicker("Skills", p.faint))
                    .child(panel(p).children(groups)),
            );
        }

        let notes: Vec<_> = plan
            .passives
            .iter()
            .filter_map(|passive| passive.text.clone().map(|t| (passive.levels, t)))
            .collect();
        body = body.child(
            v_flex().gap_3().child(kicker("Passives", p.faint)).child(
                panel(p)
                    .p_5()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(div().text_color(p.muted).child(format!(
                        "{} passive{} in the plan. They appear in the game's passive tree \
                             when this file is loaded in the Build Planner.",
                        plan.passives.len(),
                        if plan.passives.len() == 1 { "" } else { "s" }
                    )))
                    .children(notes.into_iter().map(|(levels, text)| {
                        div().child(match levels_text(levels) {
                            Some(l) => format!("{l}: {text}"),
                            None => text,
                        })
                    })),
            ),
        );
        detail_column(body)
    }
}

fn slot_key(index: usize) -> String {
    format!("\u{1}slot-{index}")
}

// ---- Shared layout ----

fn list_column(rows: Vec<Stateful<Div>>, p: &Palette) -> Div {
    div()
        .w(px(LIST_WIDTH))
        .flex_none()
        .h_full()
        .border_r_1()
        .border_color(p.border)
        .child(
            v_flex()
                .size_full()
                .overflow_y_scrollbar()
                .child(v_flex().gap_1().p_3().children(rows)),
        )
}

fn row_shell(id: SharedString, selected: bool, p: &Palette) -> Stateful<Div> {
    h_flex()
        .id(id)
        .gap_3()
        .items_start()
        .px_4()
        .py_3()
        .rounded_lg()
        .cursor_pointer()
        .bg(if selected {
            p.hover
        } else {
            transparent_black()
        })
        .hover(|s| s.bg(if selected { p.hover } else { p.surface }))
}

fn detail_body() -> Div {
    v_flex()
        .w_full()
        .max_w(px(DETAIL_WIDTH))
        .px_8()
        .py_6()
        .gap_6()
}

fn detail_column(body: Div) -> AnyElement {
    div()
        .flex_1()
        .min_w_0()
        .h_full()
        .child(v_flex().size_full().overflow_y_scrollbar().child(body))
        .into_any_element()
}

fn ask_button(prompt: String, cx: &mut Context<BuildView>) -> Div {
    h_flex().child(
        Button::new("ask-chat")
            .primary()
            .icon(IconName::MessageSquare)
            .label("Ask about an upgrade")
            .on_click(cx.listener(move |_, _, _, cx| cx.emit(BuildEvent::Ask(prompt.clone())))),
    )
}

#[cfg(test)]
mod tests {
    use super::{levels_text, safe_link};

    #[test]
    fn only_web_links_open() {
        assert!(safe_link("https://example.com/guide").is_some());
        assert!(safe_link(" http://example.com ").is_some());
        assert!(safe_link("file:///C:/Windows/System32/calc.exe").is_none());
        assert!(safe_link("javascript:alert(1)").is_none());
        assert!(safe_link("calc.exe").is_none());
    }

    #[test]
    fn level_ranges_read_naturally() {
        assert_eq!(levels_text(Some((20, 20))).as_deref(), Some("Level 20"));
        assert_eq!(
            levels_text(Some((0, 50))).as_deref(),
            Some("Levels 0 to 50")
        );
        assert_eq!(levels_text(None), None);
    }
}
