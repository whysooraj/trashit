use ratatui::style::Color;

use crate::model::Source;

pub const THEME_NAMES: [&str; 5] = ["obsidian", "amber", "nord", "catppuccin", "mono"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub surface: Color,
    pub border: Color,
    pub border_focus: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_alt: Color,
    pub danger: Color,
    pub warn: Color,
    pub ok: Color,
    pub row_select_bg: Color,
    pub row_select_fg: Color,
    pub badge_fg: Color,
}

impl Theme {
    pub fn by_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "amber" => Self::amber(),
            "nord" => Self::nord(),
            "catppuccin" => Self::catppuccin(),
            "mono" => Self::mono(),
            _ => Self::obsidian(),
        }
    }

    pub fn index_of(name: &str) -> usize {
        let lower = name.trim().to_ascii_lowercase();
        THEME_NAMES.iter().position(|n| *n == lower).unwrap_or(0)
    }

    pub fn obsidian() -> Self {
        Self {
            name: "obsidian",
            bg: Color::Rgb(15, 17, 21),
            surface: Color::Rgb(22, 25, 31),
            border: Color::Rgb(52, 58, 70),
            border_focus: Color::Rgb(86, 182, 194),
            text: Color::Rgb(229, 233, 240),
            muted: Color::Rgb(126, 134, 150),
            accent: Color::Rgb(86, 182, 194),
            accent_alt: Color::Rgb(229, 192, 123),
            danger: Color::Rgb(224, 108, 117),
            warn: Color::Rgb(229, 192, 123),
            ok: Color::Rgb(152, 195, 121),
            row_select_bg: Color::Rgb(35, 42, 54),
            row_select_fg: Color::Rgb(245, 247, 250),
            badge_fg: Color::Rgb(15, 17, 21),
        }
    }

    pub fn amber() -> Self {
        Self {
            name: "amber",
            bg: Color::Rgb(20, 18, 15),
            surface: Color::Rgb(28, 25, 21),
            border: Color::Rgb(74, 65, 53),
            border_focus: Color::Rgb(235, 179, 86),
            text: Color::Rgb(238, 230, 216),
            muted: Color::Rgb(148, 135, 116),
            accent: Color::Rgb(235, 179, 86),
            accent_alt: Color::Rgb(217, 130, 76),
            danger: Color::Rgb(219, 102, 86),
            warn: Color::Rgb(235, 179, 86),
            ok: Color::Rgb(168, 191, 114),
            row_select_bg: Color::Rgb(46, 39, 30),
            row_select_fg: Color::Rgb(250, 244, 232),
            badge_fg: Color::Rgb(20, 18, 15),
        }
    }

    pub fn nord() -> Self {
        Self {
            name: "nord",
            bg: Color::Rgb(46, 52, 64),
            surface: Color::Rgb(59, 66, 82),
            border: Color::Rgb(76, 86, 106),
            border_focus: Color::Rgb(136, 192, 208),
            text: Color::Rgb(236, 239, 244),
            muted: Color::Rgb(147, 158, 179),
            accent: Color::Rgb(136, 192, 208),
            accent_alt: Color::Rgb(129, 161, 193),
            danger: Color::Rgb(191, 97, 106),
            warn: Color::Rgb(235, 203, 139),
            ok: Color::Rgb(163, 190, 140),
            row_select_bg: Color::Rgb(67, 76, 94),
            row_select_fg: Color::Rgb(245, 247, 250),
            badge_fg: Color::Rgb(46, 52, 64),
        }
    }

    pub fn catppuccin() -> Self {
        Self {
            name: "catppuccin",
            bg: Color::Rgb(24, 24, 30),
            surface: Color::Rgb(33, 34, 42),
            border: Color::Rgb(69, 71, 86),
            border_focus: Color::Rgb(148, 226, 213),
            text: Color::Rgb(220, 224, 232),
            muted: Color::Rgb(138, 143, 160),
            accent: Color::Rgb(148, 226, 213),
            accent_alt: Color::Rgb(250, 179, 135),
            danger: Color::Rgb(243, 139, 168),
            warn: Color::Rgb(249, 226, 175),
            ok: Color::Rgb(166, 227, 161),
            row_select_bg: Color::Rgb(44, 46, 58),
            row_select_fg: Color::Rgb(242, 244, 248),
            badge_fg: Color::Rgb(24, 24, 30),
        }
    }

    pub fn mono() -> Self {
        Self {
            name: "mono",
            bg: Color::Rgb(12, 12, 12),
            surface: Color::Rgb(22, 22, 22),
            border: Color::Rgb(78, 78, 78),
            border_focus: Color::Rgb(240, 240, 240),
            text: Color::Rgb(235, 235, 235),
            muted: Color::Rgb(140, 140, 140),
            accent: Color::Rgb(245, 245, 245),
            accent_alt: Color::Rgb(190, 190, 190),
            danger: Color::Rgb(220, 220, 220),
            warn: Color::Rgb(200, 200, 200),
            ok: Color::Rgb(235, 235, 235),
            row_select_bg: Color::Rgb(48, 48, 48),
            row_select_fg: Color::Rgb(255, 255, 255),
            badge_fg: Color::Rgb(12, 12, 12),
        }
    }

    pub fn source_color(&self, source: Source) -> Color {
        match source {
            Source::Native => self.accent,
            Source::Aur => self.accent_alt,
            Source::Flatpak => self.ok,
            Source::Cargo => self.warn,
            Source::Pipx => self.text,
            Source::Npm => self.danger,
            Source::AppImage => self.muted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_up_all_themes_and_falls_back() {
        for name in THEME_NAMES {
            assert_eq!(Theme::by_name(name).name, name);
        }
        assert_eq!(Theme::by_name("NORD").name, "nord");
        assert_eq!(Theme::by_name("unknown-theme").name, "obsidian");
        assert_eq!(Theme::index_of("amber"), 1);
        assert_eq!(Theme::index_of("nope"), 0);
    }
}
