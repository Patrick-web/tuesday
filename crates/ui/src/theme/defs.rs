//! Theme definitions: the built-in themes, read from the JSON files in `crates/ui/themes/`.
//!
//! A theme sets colour *roles* only (see [`Colors`]). Views never name a colour; they
//! ask the theme for the role, so every theme, light or dark, covers the whole app.

use std::sync::OnceLock;

use gpui::{Hsla, Rgba};
use serde::{Deserialize, Deserializer};

/// Whether a theme is light or dark (what macOS calls appearance).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Light,
    Dark,
}

/// Every colour role a theme sets. Add a role here and in each JSON file together:
/// a missing role is a parse error, caught by the tests.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    /// The window behind the board.
    #[serde(deserialize_with = "hex")]
    pub bg: Hsla,
    #[serde(deserialize_with = "hex")]
    pub sidebar: Hsla,
    /// Table rows and cards.
    #[serde(deserialize_with = "hex")]
    pub surface: Hsla,
    /// Hover, chips and fields: one step up from `surface`.
    #[serde(deserialize_with = "hex")]
    pub raised: Hsla,
    /// The selected row or item.
    #[serde(deserialize_with = "hex")]
    pub selected: Hsla,
    /// Menus, pickers and other popovers.
    #[serde(deserialize_with = "hex")]
    pub popover: Hsla,
    /// The dimming behind the task panel and the palette.
    #[serde(deserialize_with = "hex")]
    pub overlay: Hsla,
    #[serde(deserialize_with = "hex")]
    pub border: Hsla,
    /// Borders that must show: popover edges, focused fields.
    #[serde(deserialize_with = "hex")]
    pub border_strong: Hsla,
    #[serde(deserialize_with = "hex")]
    pub text: Hsla,
    #[serde(deserialize_with = "hex")]
    pub text_muted: Hsla,
    #[serde(deserialize_with = "hex")]
    pub text_placeholder: Hsla,
    /// Text on a coloured fill: status labels, the accent.
    #[serde(deserialize_with = "hex")]
    pub on_fill: Hsla,
    #[serde(deserialize_with = "hex")]
    pub accent: Hsla,
    #[serde(deserialize_with = "hex")]
    pub accent_hover: Hsla,
    #[serde(deserialize_with = "hex")]
    pub focus_ring: Hsla,
    #[serde(deserialize_with = "hex")]
    pub danger: Hsla,
    #[serde(deserialize_with = "hex")]
    pub success: Hsla,
    #[serde(deserialize_with = "hex")]
    pub warning: Hsla,
    /// A status cell with no label.
    #[serde(deserialize_with = "hex")]
    pub empty_label: Hsla,
}

/// One theme as defined in its JSON file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeDef {
    pub id: String,
    pub name: String,
    pub appearance: Appearance,
    pub colors: Colors,
}

/// The default theme, and the dark half of "Follow macOS".
pub const DEFAULT_DARK: &str = "black";
/// The light half of "Follow macOS".
pub const DEFAULT_LIGHT: &str = "paper";

const SOURCES: &[&str] = &[
    include_str!("../../themes/black.json"),
    include_str!("../../themes/monday-night.json"),
    include_str!("../../themes/graphite.json"),
    include_str!("../../themes/paper.json"),
];

/// The built-in themes, in picker order. Parsed once.
pub fn builtin() -> &'static [ThemeDef] {
    static THEMES: OnceLock<Vec<ThemeDef>> = OnceLock::new();
    THEMES.get_or_init(|| {
        SOURCES
            .iter()
            .map(|s| serde_json::from_str(s).expect("built-in theme JSON is checked by tests"))
            .collect()
    })
}

/// A theme by id, or the default when there is no such theme (a removed theme, say).
pub fn find(id: &str) -> &'static ThemeDef {
    let all = builtin();
    all.iter()
        .find(|t| t.id == id)
        .or_else(|| all.iter().find(|t| t.id == DEFAULT_DARK))
        .expect("the default theme is built in")
}

/// `#RRGGBB` or `#RRGGBBAA`.
pub fn parse_hex(s: &str) -> Option<Hsla> {
    let h = s.strip_prefix('#')?;
    let v = u32::from_str_radix(h, 16).ok()?;
    let rgba = match h.len() {
        6 => (v << 8) | 0xff,
        8 => v,
        _ => return None,
    };
    Some(Rgba::from(gpui::rgba(rgba)).into())
}

fn hex<'de, D: Deserializer<'de>>(d: D) -> Result<Hsla, D::Error> {
    let s = String::deserialize(d)?;
    parse_hex(&s).ok_or_else(|| serde::de::Error::custom(format!("not a #RRGGBB colour: {s}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_builtin_theme_parses_with_a_unique_id() {
        let all = builtin();
        assert_eq!(all.len(), SOURCES.len());
        let mut ids: Vec<_> = all.iter().map(|t| t.id.as_str()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), all.len(), "theme ids must be unique");
        assert_eq!(find(DEFAULT_DARK).appearance, Appearance::Dark);
        assert_eq!(find(DEFAULT_LIGHT).appearance, Appearance::Light);
        assert_eq!(find("no-such-theme").id, DEFAULT_DARK);
    }

    #[test]
    fn hex_colours() {
        assert!(parse_hex("#0B0B0D").is_some());
        assert!((parse_hex("#00000080").unwrap().a - 0.5).abs() < 0.01);
        assert!(parse_hex("0B0B0D").is_none());
        assert!(parse_hex("#12345").is_none());
    }
}
