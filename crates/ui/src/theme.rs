//! Colours, spacing and type sizes. Status colours are not here: they come from each
//! column's own settings on monday.com.

use gpui::{Global, Hsla, Pixels, px, rgb};

#[derive(Clone, Debug)]
pub struct Theme {
    pub bg: Hsla,
    pub surface: Hsla,
    pub raised: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub danger: Hsla,
    pub success: Hsla,
    pub row_height: Pixels,
    pub sidebar_width: Pixels,
    pub font_family: &'static str,
}

impl Global for Theme {}

/// Spacing scale in pixels: 2, 4, 6, 8, 12, 16, 24, 32.
pub mod space {
    use gpui::{Pixels, px};
    pub const XXS: Pixels = px(2.);
    pub const XS: Pixels = px(4.);
    pub const S: Pixels = px(6.);
    pub const M: Pixels = px(8.);
    pub const L: Pixels = px(12.);
    pub const XL: Pixels = px(16.);
    pub const XXL: Pixels = px(24.);
    pub const XXXL: Pixels = px(32.);
}

/// Type sizes: meta 12, column headers 13, cells 14, body 14, headers 16, task title 20.
/// (monday uses 15 px cells and 14 px column headers; one step smaller suits a native
/// window at the same 36 px row.)
pub mod text_size {
    use gpui::{Pixels, px};
    pub const META: Pixels = px(12.);
    pub const COLUMN: Pixels = px(13.);
    pub const CELL: Pixels = px(14.);
    pub const BODY: Pixels = px(14.);
    pub const HEADER: Pixels = px(16.);
    pub const TITLE: Pixels = px(20.);
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            bg: rgb(0x181b34).into(),
            surface: rgb(0x1f2240).into(),
            raised: rgb(0x292f4c).into(),
            border: rgb(0x3a3f5c).into(),
            text: rgb(0xd5d8df).into(),
            text_muted: rgb(0x9699a6).into(),
            accent: rgb(0x579bfc).into(),
            danger: rgb(0xe2445c).into(),
            success: rgb(0x00c875).into(),
            row_height: px(36.),
            sidebar_width: px(240.),
            font_family: crate::fonts::FAMILY,
        }
    }
}

pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for gpui::App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// Give GPUI Kit's components Tuesday's dark monday look: same colours, font and radii.
pub fn apply_to_kit(cx: &mut gpui::App) {
    use gpui_kit::component::theme::{Theme as Kit, ThemeMode, ThemeTokens};
    let t = Theme::dark();
    Kit::change(ThemeMode::Dark, None, cx);
    let k = Kit::global_mut(cx);
    k.font_family = t.font_family.into();
    k.font_size = text_size::BODY;
    k.radius = px(4.);
    k.radius_lg = px(8.);
    k.colors.background = t.bg;
    k.colors.foreground = t.text;
    k.colors.muted = t.raised;
    k.colors.muted_foreground = t.text_muted;
    k.colors.border = t.border;
    k.colors.input = t.border;
    k.colors.ring = t.accent;
    k.colors.caret = t.text;
    k.colors.selection = t.accent.opacity(0.35);
    k.colors.primary = rgb(0x0073ea).into();
    k.colors.primary_hover = rgb(0x0060b9).into();
    k.colors.primary_foreground = gpui::white();
    k.colors.accent = t.raised;
    k.colors.accent_foreground = t.text;
    k.colors.popover = rgb(0x30324e).into();
    k.colors.popover_foreground = t.text;
    k.colors.list = rgb(0x30324e).into();
    k.colors.list_hover = t.raised;
    k.colors.list_active = t.raised;
    k.colors.danger = t.danger;
    k.colors.success = t.success;
    k.colors.secondary = t.raised;
    k.colors.secondary_hover = t.raised;
    k.colors.secondary_foreground = t.text;
    // Components such as the calendar read these tokens, not the colours: copy them over.
    k.tokens = ThemeTokens::from(k.colors);
}
