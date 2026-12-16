//! Small shared pieces of UI.

use chrono::{DateTime, Utc};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::*;

use crate::theme::{Palette, Tone};

/// A pill with a tinted background, for labels.
pub fn chip(text: impl Into<SharedString>, tone: Tone) -> Div {
    div()
        .px_2()
        .py_0p5()
        .rounded_full()
        .bg(tone.bg)
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tone.fg)
        .whitespace_nowrap()
        .child(text.into())
}

/// Colored text such as "2 buffs", for the feed.
pub fn tally(count: usize, one: &str, many: &str, tone: Tone) -> Div {
    let word = if count == 1 { one } else { many };
    div()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(tone.fg)
        .whitespace_nowrap()
        .child(format!("{count} {word}"))
}

pub fn icon(name: IconName, color: Hsla) -> Icon {
    Icon::new(name).size_4().text_color(color)
}

pub fn dot(color: Hsla) -> Div {
    div().size_2().flex_none().rounded_full().bg(color)
}

/// A square tile with an icon on a tinted background.
pub fn icon_tile(name: IconName, tone: Tone) -> Div {
    div()
        .size_7()
        .flex_none()
        .rounded_md()
        .bg(tone.bg)
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, tone.fg))
}

/// A bordered panel on the surface color.
pub fn panel(p: &Palette) -> Div {
    div()
        .rounded_xl()
        .bg(p.surface)
        .border_1()
        .border_color(p.border)
        .overflow_hidden()
}

/// Small heading for a group of rows.
pub fn kicker(text: impl Into<SharedString>, color: Hsla) -> Div {
    let text: SharedString = text.into();
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(color)
        .child(text.to_uppercase())
}

/// The title strip at the top of a page.
pub fn page_header(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    action: Option<AnyElement>,
    p: &Palette,
) -> Div {
    h_flex()
        .flex_none()
        .items_center()
        .gap_4()
        .px_8()
        .py_5()
        .border_b_1()
        .border_color(p.border)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(
                    div()
                        .text_2xl()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(p.muted)
                        .truncate()
                        .child(subtitle.into()),
                ),
        )
        .children(action)
}

/// A full-width notice strip under a page header.
pub fn banner(
    tone: Tone,
    name: IconName,
    text: impl Into<SharedString>,
    action: Option<AnyElement>,
) -> Div {
    h_flex()
        .flex_none()
        .items_center()
        .gap_3()
        .px_8()
        .py_2p5()
        .bg(tone.bg)
        .border_b_1()
        .border_color(tone.border)
        .child(icon(name, tone.fg))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_sm()
                .text_color(tone.fg)
                .child(text.into()),
        )
        .children(action)
}

/// Centered message with an icon, for views with nothing to show.
pub fn empty_state(
    name: IconName,
    title: impl Into<SharedString>,
    body: impl Into<SharedString>,
    p: &Palette,
) -> Div {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap_3()
        .p_8()
        .child(
            div()
                .p_4()
                .rounded_full()
                .bg(p.surface)
                .child(Icon::new(name).size_6().text_color(p.faint)),
        )
        .child(div().font_weight(FontWeight::SEMIBOLD).child(title.into()))
        .child(
            div()
                .max_w(px(340.))
                .text_sm()
                .text_color(p.muted)
                .text_center()
                .child(body.into()),
        )
}

/// "3 h ago" style age, falling back to a date after a month.
pub fn ago(then: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let seconds = (now - then).num_seconds();
    match seconds {
        s if s < 60 => "just now".into(),
        s if s < 3_600 => format!("{} min ago", s / 60),
        s if s < 86_400 => format!("{} h ago", s / 3_600),
        s if s < 30 * 86_400 => format!("{} d ago", s / 86_400),
        _ => then.format("%d %b %Y").to_string(),
    }
}

pub fn now() -> DateTime<Utc> {
    DateTime::from(std::time::SystemTime::now())
}

#[cfg(test)]
mod tests {
    // Not `super::*`: that glob brings in gpui's `test` macro, which shadows `#[test]`.
    use super::ago;
    use chrono::{DateTime, Utc};

    #[test]
    fn ago_ages() {
        let now: DateTime<Utc> = "2026-12-15T12:00:00Z".parse().unwrap();
        let ago = |s: &str| ago(s.parse().unwrap(), now);
        assert_eq!(ago("2026-12-15T12:00:30Z"), "just now");
        assert_eq!(ago("2026-12-15T11:30:00Z"), "30 min ago");
        assert_eq!(ago("2026-12-15T09:00:00Z"), "3 h ago");
        assert_eq!(ago("2026-12-12T12:00:00Z"), "3 d ago");
        assert_eq!(ago("2026-10-01T12:00:00Z"), "01 Oct 2026");
    }
}
