//! Colors for the app, taken from the Radix Colors dark scales (https://www.radix-ui.com/colors).
//!
//! Each Radix scale has 12 steps with fixed roles: 1-2 backgrounds, 3-5 components, 6-8
//! borders, 9-10 solid fills, 11-12 text. The neutral is "sand" (warm grey) and the accent is
//! "amber". Green, red, violet, blue and orange carry meaning only: buff, nerf, rework, fix
//! and mixed. Each of those is a [`Tone`]: a tinted background with readable text on it.

use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::*;
use pob::{Rarity, Severity};

/// A color with the background, border and text color that go with it.
#[derive(Clone, Copy)]
pub struct Tone {
    /// Text and icons on the tinted background (step 11).
    pub fg: Hsla,
    /// Tinted background (step 3).
    pub bg: Hsla,
    pub border: Hsla,
    /// Solid fill (step 9).
    pub solid: Hsla,
}

#[derive(Clone, Copy)]
pub struct Palette {
    /// Sidebar and title bar (sand 1).
    pub sidebar: Hsla,
    /// Page background (sand 2).
    pub bg: Hsla,
    /// Cards and panels (sand 3).
    pub surface: Hsla,
    /// Hovered rows (sand 4).
    pub hover: Hsla,
    /// Selected rows (sand 5).
    pub active: Hsla,
    pub border: Hsla,
    pub border_strong: Hsla,
    pub text: Hsla,
    /// Secondary text (sand 11).
    pub muted: Hsla,
    /// Tertiary text and placeholders (sand 10).
    pub faint: Hsla,
    pub accent: Tone,
    /// Text on a solid accent fill.
    pub on_accent: Hsla,
    pub buff: Tone,
    pub nerf: Tone,
    pub rework: Tone,
    pub mixed: Tone,
    pub fix: Tone,
    pub neutral: Tone,
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn tone(fg: u32, bg: u32, border: u32, solid: u32) -> Tone {
    Tone {
        fg: hex(fg),
        bg: hex(bg),
        border: hex(border),
        solid: hex(solid),
    }
}

pub fn palette() -> Palette {
    Palette {
        sidebar: hex(0x111110),
        bg: hex(0x191918),
        surface: hex(0x222221),
        hover: hex(0x2A2A28),
        active: hex(0x31312E),
        border: hex(0x31312E),
        border_strong: hex(0x494844),
        text: hex(0xEEEEEC),
        muted: hex(0xB5B3AD),
        faint: hex(0x7C7B74),
        accent: tone(0xFFCA16, 0x302008, 0x5C3D05, 0xFFC53D),
        on_accent: hex(0x21201C),
        buff: tone(0x3DD68C, 0x132D21, 0x20573E, 0x30A46C),
        nerf: tone(0xFF9592, 0x3B1219, 0x72232D, 0xE5484D),
        rework: tone(0xBAA7FF, 0x291F43, 0x473876, 0x6E56CF),
        mixed: tone(0xFFA057, 0x331E0B, 0x66350C, 0xF76B15),
        fix: tone(0x70B8FF, 0x0D2847, 0x104D87, 0x0090FF),
        neutral: tone(0xB5B3AD, 0x2A2A28, 0x3B3A37, 0x6F6D66),
    }
}

impl Palette {
    pub fn rarity(&self, rarity: Rarity) -> Hsla {
        match rarity {
            Rarity::Normal => self.muted,
            Rarity::Magic => self.fix.fg,
            Rarity::Rare => self.accent.fg,
            Rarity::Unique => self.mixed.fg,
            Rarity::Relic => self.buff.fg,
        }
    }

    pub fn severity(&self, severity: Severity) -> Tone {
        match severity {
            Severity::Good => self.buff,
            Severity::Fair => self.mixed,
            Severity::Weak => self.nerf,
        }
    }
}

/// Element colors for the resistance readout.
pub fn fire() -> Hsla {
    hex(0xFF977D)
}
pub fn cold() -> Hsla {
    hex(0x70B8FF)
}
pub fn lightning() -> Hsla {
    hex(0xFFD60A)
}
pub fn chaos() -> Hsla {
    hex(0xBAA7FF)
}

/// Switches to the dark theme and maps the palette onto the component library.
pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    let p = palette();
    Theme::update(cx, |theme| {
        theme.background = p.bg;
        theme.foreground = p.text;
        theme.border = p.border;
        theme.input = p.border_strong;
        theme.muted = p.hover;
        theme.muted_foreground = p.muted;
        theme.popover = p.surface;
        theme.popover_foreground = p.text;
        theme.secondary = p.hover;
        theme.secondary_hover = p.active;
        theme.secondary_active = p.active;
        theme.secondary_foreground = p.text;
        theme.accent = p.hover;
        theme.accent_foreground = p.text;
        theme.primary = p.accent.solid;
        theme.primary_hover = p.accent.solid.opacity(0.9);
        theme.primary_active = p.accent.solid.opacity(0.8);
        theme.primary_foreground = p.on_accent;
        theme.button_primary = p.accent.solid;
        theme.button_primary_hover = p.accent.solid.opacity(0.9);
        theme.button_primary_active = p.accent.solid.opacity(0.8);
        theme.button_primary_foreground = p.on_accent;
        theme.ring = p.accent.solid.opacity(0.6);
        theme.link = p.accent.fg;
        theme.selection = p.accent.solid.opacity(0.3);
        theme.sidebar = p.sidebar;
        theme.sidebar_border = p.border;
        theme.title_bar = p.sidebar;
        theme.title_bar_border = p.border;
        theme.list_hover = p.hover;
        theme.list_active = p.active;
        theme.scrollbar_thumb = p.border_strong;
        theme.scrollbar_thumb_hover = p.faint;
    });
}
