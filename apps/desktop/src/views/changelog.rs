//! The changelog page: `CHANGELOG.md` from the repository root, built into the app.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::text::{TextView, TextViewState};
use gpui_kit::component::v_flex;
use gpui_kit::*;

use crate::theme::palette;
use crate::ui::page_header;

/// The app's version, from the workspace `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

const CHANGELOG: &str = include_str!("../../../../CHANGELOG.md");

/// Widest the changelog text gets.
const CHANGELOG_WIDTH: f32 = 860.;

pub struct ChangelogView {
    text: Entity<TextViewState>,
}

impl ChangelogView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        // The page header already says "Changelog", so the file's own title is dropped.
        let body = CHANGELOG
            .strip_prefix("# Changelog")
            .unwrap_or(CHANGELOG)
            .trim_start();
        let text = cx.new(|cx| TextViewState::markdown(body, cx).selectable(true));
        Self { text }
    }
}

impl Render for ChangelogView {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette();
        v_flex()
            .size_full()
            .child(page_header(
                "Changelog",
                format!("PoE Agent {VERSION}"),
                None,
                &p,
            ))
            .child(
                div().flex_1().min_h_0().child(
                    v_flex().size_full().overflow_y_scrollbar().child(
                        div()
                            .w_full()
                            .max_w(px(CHANGELOG_WIDTH))
                            .px_8()
                            .py_6()
                            .child(TextView::new(&self.text)),
                    ),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{CHANGELOG, VERSION};

    #[test]
    fn changelog_has_an_entry_for_this_version() {
        let heading = format!("## [{VERSION}] - ");
        assert!(
            CHANGELOG.lines().any(|line| line.starts_with(&heading)),
            "CHANGELOG.md has no `{heading}<date>` heading; add one when bumping the version"
        );
    }

    #[test]
    fn changelog_keeps_an_unreleased_section() {
        assert!(CHANGELOG.contains("\n## [Unreleased]\n"));
    }
}
