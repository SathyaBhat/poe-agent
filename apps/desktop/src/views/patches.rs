//! Patch notes as a reader: a feed of posts on the left, the selected post's summary on the right.

use std::collections::HashSet;

use chrono::{DateTime, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Disableable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::data::patches::{Area, Change, Direction, Entry, area_title, group_title};
use crate::data::sample;
use crate::net::Server;
use crate::theme::{Palette, Tone, palette};
use crate::ui::{ago, banner, empty_state, icon, kicker, now, page_header, panel, tally};

const FEED_WIDTH: f32 = 400.;
const ARTICLE_WIDTH: f32 = 1100.;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    Loading,
    Ready,
    Failed,
}

struct Notice {
    text: String,
    error: bool,
}

pub enum PatchesEvent {
    /// The user wants to connect to a server.
    OpenSettings,
}

pub struct PatchesView {
    server: Option<Server>,
    /// Bumped when the server changes, so a reply from the old one is dropped.
    epoch: u64,
    entries: Vec<Entry>,
    load: Load,
    checking: bool,
    notice: Option<Notice>,
    selected: Option<i64>,
    /// Posts that arrived from a check and haven't been opened yet.
    unseen: HashSet<i64>,
    watch: HashSet<String>,
    watch_label: String,
    only_mine: bool,
    synced_at: Option<DateTime<Utc>>,
}

impl EventEmitter<PatchesEvent> for PatchesView {}

impl PatchesView {
    pub fn new(server: Option<Server>, cx: &mut Context<Self>) -> Self {
        let mut this = Self {
            server: None,
            epoch: 0,
            entries: Vec::new(),
            load: Load::Loading,
            checking: false,
            notice: None,
            selected: None,
            unseen: HashSet::new(),
            watch: HashSet::new(),
            watch_label: String::new(),
            only_mine: false,
            synced_at: None,
        };
        this.set_server(server, cx);
        this
    }

    pub fn unseen_count(&self) -> usize {
        self.unseen.len()
    }

    /// Switches to another server, or to sample posts when `None`.
    pub fn set_server(&mut self, server: Option<Server>, cx: &mut Context<Self>) {
        self.epoch += 1;
        self.server = server;
        self.entries.clear();
        self.unseen.clear();
        self.notice = None;
        self.selected = None;
        self.synced_at = None;
        self.checking = false;
        if self.server.is_some() {
            self.load = Load::Loading;
            self.sync(false, cx);
        } else {
            self.entries = sample::patches();
            self.load = Load::Ready;
            self.selected = self.entries.first().map(|e| e.post.id);
        }
        cx.notify();
    }

    /// Names to highlight, taken from the selected character.
    pub fn set_watch(&mut self, label: String, names: HashSet<String>, cx: &mut Context<Self>) {
        self.watch_label = label;
        self.watch = names;
        cx.notify();
    }

    /// Reloads the feed, first asking the server to look for new posts when `check` is set.
    fn sync(&mut self, check: bool, cx: &mut Context<Self>) {
        let Some(server) = self.server.clone() else {
            cx.emit(PatchesEvent::OpenSettings);
            return;
        };
        if self.checking {
            return;
        }
        self.checking = true;
        self.notice = None;
        let epoch = self.epoch;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut fresh = HashSet::new();
            let mut check_error = None;
            if check {
                match server.check_for_new().await {
                    Ok(report) => fresh = report.processed.iter().map(|p| p.id).collect(),
                    Err(error) => check_error = Some(error),
                }
            }
            let feed = server.load_feed().await;
            let _ = this.update(cx, |this, cx| {
                if this.epoch == epoch {
                    this.finish_sync(feed, fresh, check_error, check, cx);
                }
            });
        })
        .detach();
    }

    fn finish_sync(
        &mut self,
        feed: Result<Vec<Entry>, String>,
        fresh: HashSet<i64>,
        check_error: Option<String>,
        checked: bool,
        cx: &mut Context<Self>,
    ) {
        self.checking = false;
        match feed {
            Ok(entries) => {
                self.entries = entries;
                self.load = Load::Ready;
                self.synced_at = Some(now());
                self.unseen.extend(fresh.iter().copied());
                let keep = self
                    .selected
                    .filter(|id| self.entries.iter().any(|e| e.post.id == *id));
                self.selected = keep.or_else(|| self.entries.first().map(|e| e.post.id));
                self.notice = match check_error {
                    Some(error) => Some(Notice {
                        text: format!("The check failed: {error} Showing stored posts."),
                        error: true,
                    }),
                    None if checked && fresh.is_empty() => Some(Notice {
                        text: "You're up to date. No new patch notes.".into(),
                        error: false,
                    }),
                    None if checked => Some(Notice {
                        text: format!(
                            "{} new patch note{} added.",
                            fresh.len(),
                            if fresh.len() == 1 { "" } else { "s" }
                        ),
                        error: false,
                    }),
                    None => None,
                };
            }
            Err(error) => {
                if self.entries.is_empty() {
                    self.load = Load::Failed;
                }
                self.notice = Some(Notice {
                    text: format!("Couldn't load patch notes. {error}"),
                    error: true,
                });
            }
        }
        cx.notify();
    }

    fn select(&mut self, id: i64, cx: &mut Context<Self>) {
        self.selected = Some(id);
        self.unseen.remove(&id);
        cx.notify();
    }
}

impl Render for PatchesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        let subtitle = match (&self.server, self.synced_at) {
            (Some(s), Some(at)) => format!("{} · updated {}", s.host(), ago(at, now())),
            (Some(s), None) => s.host().to_owned(),
            (None, _) => "Sample posts, not connected".to_owned(),
        };
        let action = self.server.as_ref().map(|_| {
            Button::new("check-updates")
                .primary()
                .icon(IconName::RefreshCw)
                .label(if self.checking {
                    "Checking…"
                } else {
                    "Check for updates"
                })
                .loading(self.checking)
                .disabled(self.checking)
                .on_click(cx.listener(|this, _, _, cx| this.sync(true, cx)))
                .into_any_element()
        });

        let mut page = v_flex()
            .size_full()
            .child(page_header("Patch notes", subtitle, action, &p));
        if self.server.is_none() {
            page = page.child(banner(
                p.accent,
                IconName::Plug,
                "These are sample posts. Connect to your server to read real patch notes.",
                Some(
                    Button::new("connect")
                        .primary()
                        .label("Connect")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(PatchesEvent::OpenSettings)))
                        .into_any_element(),
                ),
            ));
        }
        if let Some(notice) = &self.notice {
            let (tone, name) = if notice.error {
                (p.nerf, IconName::TriangleAlert)
            } else {
                (p.neutral, IconName::Info)
            };
            let dismiss = Button::new("dismiss-notice")
                .ghost()
                .small()
                .icon(IconName::Close)
                .tooltip("Dismiss")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.notice = None;
                    cx.notify();
                }))
                .into_any_element();
            page = page.child(banner(tone, name, notice.text.clone(), Some(dismiss)));
        }
        page.child(
            h_flex()
                .flex_1()
                .min_h_0()
                .child(self.feed(&p, cx))
                .child(self.detail(&p, cx)),
        )
    }
}

impl PatchesView {
    fn feed(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let body: AnyElement = match (self.load, self.entries.is_empty()) {
            (Load::Loading, true) => empty_state(
                IconName::Newspaper,
                "Loading patch notes…",
                "Fetching the latest posts from the server.",
                p,
            )
            .into_any_element(),
            (Load::Failed, true) => empty_state(
                IconName::TriangleAlert,
                "Couldn't reach the server",
                "Check the address and token in Settings.",
                p,
            )
            .into_any_element(),
            (_, true) => empty_state(
                IconName::Newspaper,
                "No patch notes yet",
                "Choose Check for updates to look for new posts.",
                p,
            )
            .into_any_element(),
            _ => {
                let now = now();
                let mut rows = Vec::new();
                for entry in &self.entries {
                    rows.push(self.feed_row(entry, now, p, cx));
                }
                v_flex().children(rows).into_any_element()
            }
        };
        div()
            .w(px(FEED_WIDTH))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(p.border)
            .child(v_flex().size_full().overflow_y_scrollbar().child(body))
    }

    fn feed_row(
        &self,
        entry: &Entry,
        now: DateTime<Utc>,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = entry.post.id;
        let selected = self.selected == Some(id);
        let unseen = self.unseen.contains(&id);

        let mut details = v_flex().gap_2();
        match (&entry.summary, &entry.post.skipped_reason) {
            (Some(summary), _) => {
                let d = summary.digest();
                let mut tallies = h_flex().gap_3().flex_wrap();
                for (count, one, many, tone) in [
                    (d.buffs, "buff", "buffs", p.buff),
                    (d.nerfs, "nerf", "nerfs", p.nerf),
                    (d.reworks, "rework", "reworks", p.rework),
                    (d.fixes, "fix", "fixes", p.fix),
                ] {
                    if count > 0 {
                        tallies = tallies.child(tally(count, one, many, tone));
                    }
                }
                details = details.child(tallies);
                let relevant = summary.relevant_count(&self.watch);
                if relevant > 0 && !self.watch_label.is_empty() {
                    details = details.child(
                        h_flex()
                            .gap_1p5()
                            .items_center()
                            .child(icon(IconName::Sparkles, p.accent.fg))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(p.accent.fg)
                                    .child(format!("{relevant} affect {}", self.watch_label)),
                            ),
                    );
                }
                let areas = summary.top_areas(3);
                if !areas.is_empty() {
                    details =
                        details.child(div().text_sm().text_color(p.faint).child(areas.join(" · ")));
                }
            }
            (None, Some(reason)) => {
                details = details.child(
                    div()
                        .text_sm()
                        .text_color(p.faint)
                        .line_clamp(2)
                        .child(format!("Not summarised: {reason}")),
                );
            }
            (None, None) => {
                details = details.child(
                    div()
                        .text_sm()
                        .text_color(p.faint)
                        .child("Summary not ready yet"),
                );
            }
        }

        h_flex()
            .id(("post", usize::try_from(id).unwrap_or_default()))
            .relative()
            .w_full()
            .gap_3()
            .px_5()
            .py_4()
            .items_start()
            .border_b_1()
            .border_color(p.border)
            .cursor_pointer()
            .bg(if selected {
                p.hover
            } else {
                transparent_black()
            })
            .hover(|s| s.bg(if selected { p.hover } else { p.surface }))
            .on_click(cx.listener(move |this, _, _, cx| this.select(id, cx)))
            .when(selected, |row| {
                row.child(
                    div()
                        .absolute()
                        .left_0()
                        .top_0()
                        .bottom_0()
                        .w(px(3.))
                        .bg(p.accent.solid),
                )
            })
            .child(
                div().w(px(8.)).flex_none().pt(px(7.)).child(
                    div()
                        .size_2()
                        .when(unseen, |d| d.rounded_full().bg(p.accent.solid)),
                ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_clamp(2)
                            .child(entry.post.title.clone()),
                    )
                    .child(div().text_sm().text_color(p.muted).child(format!(
                        "{} · {}",
                        entry.post.created_at.format("%d %b %Y"),
                        ago(entry.post.created_at, now)
                    )))
                    .child(details),
            )
    }

    fn detail(&self, p: &Palette, cx: &mut Context<Self>) -> Div {
        let selected = self
            .selected
            .and_then(|id| self.entries.iter().find(|e| e.post.id == id));
        let content: AnyElement = match selected {
            None => empty_state(
                IconName::Newspaper,
                "Select a post",
                "Its summary appears here, grouped by area.",
                p,
            )
            .into_any_element(),
            Some(entry) => self.article(entry, p, cx),
        };
        div().flex_1().min_w_0().h_full().child(content)
    }

    fn article(&self, entry: &Entry, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let post = &entry.post;
        let url = post.url.clone();
        let relevant = entry
            .summary
            .as_ref()
            .map_or(0, |s| s.relevant_count(&self.watch));
        let can_filter = relevant > 0 && !self.watch_label.is_empty();
        let only_mine = self.only_mine && can_filter;

        let mut body = v_flex()
            .w_full()
            .max_w(px(ARTICLE_WIDTH))
            .px_8()
            .py_6()
            .gap_6();
        body = body.child(
            h_flex()
                .gap_4()
                .items_start()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_2()
                        .child(
                            div()
                                .text_size(px(30.))
                                .line_height(relative(1.2))
                                .font_weight(FontWeight::BOLD)
                                .child(post.title.clone()),
                        )
                        .child(div().text_color(p.muted).child(format!(
                            "{} · {}",
                            post.created_at.format("%d %B %Y"),
                            post.author
                        ))),
                )
                .child(
                    Button::new("open-post")
                        .outline()
                        .icon(IconName::ExternalLink)
                        .label("Open post")
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                ),
        );

        if let Some(summary) = &entry.summary {
            let d = summary.digest();
            body = body.child(
                h_flex()
                    .gap_3()
                    .child(stat(d.buffs, "Buff", "Buffs", p.buff, p))
                    .child(stat(d.nerfs, "Nerf", "Nerfs", p.nerf, p))
                    .child(stat(d.reworks, "Rework", "Reworks", p.rework, p))
                    .child(stat(d.fixes, "Fix", "Fixes", p.fix, p)),
            );
        }

        if can_filter {
            let label = self.watch_label.clone();
            body = body.child(
                h_flex()
                    .gap_3()
                    .items_center()
                    .p_4()
                    .rounded_xl()
                    .bg(p.accent.bg)
                    .border_1()
                    .border_color(p.accent.border)
                    .child(icon(IconName::Sparkles, p.accent.fg))
                    .child(div().flex_1().text_color(p.accent.fg).child(format!(
                        "{relevant} change{} affect {label}'s skills, uniques or ascendancy.",
                        if relevant == 1 { "" } else { "s" }
                    )))
                    .child(
                        Button::new("only-mine")
                            .outline()
                            .label(if only_mine { "Show all" } else { "Only these" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.only_mine = !this.only_mine;
                                cx.notify();
                            })),
                    ),
            );
        }

        match (&entry.summary, &post.skipped_reason) {
            (Some(summary), _) => {
                for area in &summary.areas {
                    if let Some(section) = self.area_section(area, only_mine, p) {
                        body = body.child(section);
                    }
                }
            }
            (None, Some(reason)) => {
                body = body.child(panel(p).p_5().text_color(p.muted).child(format!(
                    "This post is stored but wasn't summarised: {reason}."
                )));
            }
            (None, None) => {
                body = body.child(
                    panel(p)
                        .p_5()
                        .text_color(p.muted)
                        .child("The summary for this post isn't ready yet."),
                );
            }
        }
        if post.complete == Some(false) {
            body =
                body.child(div().text_sm().text_color(p.mixed.fg).child(
                    "Some lines of this post weren't classified, so the summary is partial.",
                ));
        }
        v_flex()
            .size_full()
            .overflow_y_scrollbar()
            .child(body)
            .into_any_element()
    }

    fn area_section(&self, area: &Area, only_mine: bool, p: &Palette) -> Option<Div> {
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut shown_total = 0;
        for (key, changes) in area.ordered_groups() {
            let shown: Vec<&Change> = changes
                .iter()
                .filter(|c| !only_mine || c.touches(&self.watch))
                .collect();
            if shown.is_empty() {
                continue;
            }
            shown_total += shown.len();
            let tone = group_tone(key, p);
            let mut head = h_flex()
                .gap_2()
                .px_5()
                .py_2()
                .bg(p.bg)
                .child(kicker(group_title(key), tone.fg))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(p.faint)
                        .child(shown.len().to_string()),
                );
            if !rows.is_empty() {
                head = head.border_t_1().border_color(p.border);
            }
            rows.push(head.into_any_element());
            for change in shown {
                rows.push(self.change_row(key, change, p).into_any_element());
            }
        }
        if rows.is_empty() {
            return None;
        }
        Some(
            v_flex()
                .gap_3()
                .child(
                    h_flex()
                        .gap_3()
                        .items_baseline()
                        .child(
                            div()
                                .text_size(px(20.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(area_title(&area.area)),
                        )
                        .child(div().text_sm().text_color(p.faint).child(format!(
                            "{shown_total} change{}",
                            if shown_total == 1 { "" } else { "s" }
                        ))),
                )
                .child(panel(p).children(rows)),
        )
    }

    fn change_row(&self, group: &str, change: &Change, p: &Palette) -> Div {
        let mine = change.touches(&self.watch);
        let (name, tone) = change_style(group, change.direction, p);
        let entities = change.entities.join(", ");
        let show_raw = !change.raw_line.is_empty() && !same_text(&change.raw_line, &change.summary);
        h_flex()
            .gap_3()
            .items_start()
            .px_4()
            .py_3()
            .border_t_1()
            .border_color(p.border)
            .when(mine, |row| row.bg(p.accent.bg.opacity(0.5)))
            .child(
                div()
                    .size_7()
                    .flex_none()
                    .rounded_lg()
                    .bg(tone.bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(name, tone.fg)),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .when(!entities.is_empty(), |col| {
                        col.child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if mine { p.accent.fg } else { p.muted })
                                .child(entities),
                        )
                    })
                    .child(
                        div()
                            .line_height(relative(1.45))
                            .child(change.summary.clone()),
                    )
                    .when(show_raw, |col| {
                        col.child(
                            div()
                                .text_sm()
                                .text_color(p.faint)
                                .line_clamp(2)
                                .child(change.raw_line.clone()),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(p.faint)
                    .child(format!("L{}", change.line)),
            )
    }
}

fn stat(count: usize, one: &'static str, many: &'static str, tone: Tone, p: &Palette) -> Div {
    let label = if count == 1 { one } else { many };
    v_flex()
        .flex_1()
        .gap_1()
        .p_4()
        .rounded_xl()
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .child(
            div()
                .text_size(px(30.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if count > 0 { tone.fg } else { p.faint })
                .child(count.to_string()),
        )
        .child(div().text_sm().text_color(p.muted).child(label))
}

fn group_tone(key: &str, p: &Palette) -> Tone {
    match key {
        "buffs" | "new" => p.buff,
        "nerfs" | "removed" => p.nerf,
        "reworks" => p.rework,
        "mixed" => p.mixed,
        "fixes" => p.fix,
        _ => p.neutral,
    }
}

/// Icon and color of a change: by its group when the group says what it is, else by direction.
fn change_style(group: &str, direction: Direction, p: &Palette) -> (IconName, Tone) {
    match group {
        "reworks" => (IconName::Wrench, p.rework),
        "fixes" => (IconName::Bug, p.fix),
        "new" => (IconName::Plus, p.buff),
        "removed" => (IconName::Minus, p.nerf),
        _ => match direction {
            Direction::Buff => (IconName::TrendingUp, p.buff),
            Direction::Nerf => (IconName::TrendingDown, p.nerf),
            Direction::Mixed => (IconName::ArrowLeftRight, p.mixed),
            Direction::Neutral | Direction::Unclear => (IconName::Minus, p.neutral),
        },
    }
}

/// Whether two lines say the same thing, ignoring case and punctuation.
fn same_text(a: &str, b: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    norm(a) == norm(b)
}

#[cfg(test)]
mod tests {
    use super::same_text;

    #[test]
    fn same_text_ignores_case_and_punctuation() {
        assert!(same_text("Fixed a crash.", "fixed a crash"));
        assert!(!same_text("Fixed a crash.", "Fixed a hang."));
    }
}
