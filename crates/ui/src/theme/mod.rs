//! Colours, spacing and type sizes.
//!
//! Colours come from the active theme (see [`defs`]) as roles: `bg`, `surface`, `text`,
//! `accent` and so on. Views read `cx.theme().<role>` and never name a colour, so every
//! theme covers the whole app (a test enforces this). Status and group colours are not
//! here: they come from each board's own settings on monday.com.

pub mod contrast;
pub mod defs;

use std::ops::Deref;

use gpui::{App, Global, Pixels, SharedString, px};

pub use defs::{Appearance, Colors, ThemeDef};

/// The active theme: its colour roles (reached through `Deref`, as `theme.bg`) and the
/// sizes, which are the same in every theme.
#[derive(Clone, Debug)]
pub struct Theme {
    pub id: SharedString,
    pub name: SharedString,
    pub appearance: Appearance,
    pub colors: Colors,
    pub row_height: Pixels,
    pub sidebar_width: Pixels,
    pub font_family: &'static str,
    /// How opaque the main window's backgrounds are: 1 normally, less when the window
    /// is glass (blurred desktop behind it). The colour roles stay solid: only the
    /// window's own layers ask for see-through fills, through [`Theme::pane`] and its
    /// neighbours, so popovers, the task panel and other windows stay readable.
    pub glass: f32,
}

impl Deref for Theme {
    type Target = Colors;
    fn deref(&self) -> &Colors {
        &self.colors
    }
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
    pub fn from_def(def: &ThemeDef) -> Self {
        Self {
            id: def.id.clone().into(),
            name: def.name.clone().into(),
            appearance: def.appearance,
            colors: def.colors,
            row_height: px(36.),
            sidebar_width: px(240.),
            font_family: crate::fonts::FAMILY,
            glass: 1.,
        }
    }

    /// Whether the window is glass.
    pub fn is_glass(&self) -> bool {
        self.glass < 1.
    }

    /// What's under everything in the window: clear when it is glass, so the blurred
    /// desktop shows through; the plain background otherwise.
    pub fn window_fill(&self) -> gpui::Hsla {
        if self.is_glass() {
            self.bg.opacity(0.)
        } else {
            self.bg
        }
    }

    /// The sidebar and the status bar, which sit straight on the window.
    pub fn sidebar_fill(&self) -> gpui::Hsla {
        self.sidebar.opacity(self.glass)
    }

    /// The main area beside the sidebar: the board and its title bar.
    pub fn pane(&self) -> gpui::Hsla {
        self.bg.opacity(self.glass)
    }

    /// A layer drawn on a pane: rows, cards, chips, hover. When glass, a light tint of
    /// `color`, so it reads as one step up without stacking up to solid.
    pub fn on_pane(&self, color: gpui::Hsla) -> gpui::Hsla {
        if self.is_glass() {
            color.opacity(GLASS_INNER)
        } else {
            color
        }
    }

    /// The background drawn inside an [`Theme::on_pane`] layer: clear when glass (the
    /// layer under it already tints it), the plain background otherwise.
    pub fn nested(&self) -> gpui::Hsla {
        self.window_fill()
    }

    /// The id of the active theme.
    pub fn id_of(cx: &App) -> &str {
        &cx.global::<Theme>().id
    }

    /// The default theme (Black).
    pub fn default_theme() -> Self {
        Self::from_def(defs::find(defs::DEFAULT_DARK))
    }
}

/// How opaque a layer on a glass pane is (see [`Theme::on_pane`]).
const GLASS_INNER: f32 = 0.4;

/// monday's own Done, Working on it and Stuck colours, for theme previews. Labels keep
/// monday's colours in every theme.
pub fn sample_labels() -> [gpui::Hsla; 3] {
    [
        gpui::rgb(0x00c875).into(),
        gpui::rgb(0xfdab3d).into(),
        gpui::rgb(0xe2445c).into(),
    ]
}

/// A person's avatar colour: one of eight even hues, picked from their name, so the
/// same person always gets the same colour. Mid lightness, so white initials read.
pub fn avatar_color(seed: &str) -> gpui::Hsla {
    let h = seed
        .bytes()
        .fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    gpui::hsla((h % 8) as f32 / 8.0, 0.55, 0.42, 1.0)
}

/// Make `def` the active theme in every window, kit components included.
pub fn set(def: &ThemeDef, cx: &mut App) {
    let mut theme = Theme::from_def(def);
    if let Some(t) = cx.try_global::<Theme>() {
        theme.glass = t.glass;
    }
    cx.set_global(theme);
    apply_to_kit(cx);
    cx.refresh_windows();
}

/// Make the main window's backgrounds see-through (`opacity` below 1) or solid, kit
/// sidebar and status bar included.
pub fn set_glass(opacity: f32, cx: &mut App) {
    cx.global_mut::<Theme>().glass = opacity;
    apply_to_kit(cx);
    cx.refresh_windows();
}

pub trait ActiveTheme {
    fn theme(&self) -> &Theme;
}

impl ActiveTheme for gpui::App {
    fn theme(&self) -> &Theme {
        self.global::<Theme>()
    }
}

/// Give GPUI Kit's components the active theme's colours, font and radii.
pub fn apply_to_kit(cx: &mut App) {
    use gpui_kit::component::theme::{Theme as Kit, ThemeMode, ThemeTokens};
    let t = cx.global::<Theme>().clone();
    let mode = match t.appearance {
        Appearance::Light => ThemeMode::Light,
        Appearance::Dark => ThemeMode::Dark,
    };
    Kit::change(mode, None, cx);
    let k = Kit::global_mut(cx);
    k.font_family = t.font_family.into();
    k.font_size = text_size::BODY;
    k.radius = px(4.);
    k.radius_lg = px(8.);
    let c = &mut k.colors;
    c.background = t.bg;
    c.foreground = t.text;
    c.muted = t.raised;
    c.muted_foreground = t.text_muted;
    c.border = t.border;
    c.input = t.border_strong;
    c.ring = t.focus_ring;
    c.caret = t.text;
    c.selection = t.accent.opacity(0.35);
    c.primary = t.accent;
    c.primary_hover = t.accent_hover;
    c.primary_active = t.accent_hover;
    c.primary_foreground = t.on_fill;
    // The kit's highlighted row (palette, menus, lists) and hover. A tint of our
    // accent: `raised` and even `selected` sit too close to `popover` in the dark
    // themes to see which row Enter will pick.
    c.accent = t.accent.opacity(0.2);
    c.accent_foreground = t.text;
    c.popover = t.popover;
    c.popover_foreground = t.text;
    c.list = t.popover;
    c.list_hover = t.raised;
    c.list_active = t.selected;
    c.danger = t.danger;
    c.success = t.success;
    c.warning = t.warning;
    c.secondary = t.raised;
    c.secondary_hover = t.selected;
    c.secondary_foreground = t.text;
    c.overlay = t.overlay;
    c.scrollbar_thumb = t.border_strong;
    // Glass: the sidebar's own box paints the see-through colour, so the kit's paints none
    // (two layers would add up to nearly solid).
    c.sidebar = if t.is_glass() {
        t.sidebar.opacity(0.)
    } else {
        t.sidebar
    };
    c.sidebar_foreground = t.text;
    c.sidebar_border = t.border;
    c.sidebar_accent = t.selected;
    c.sidebar_accent_foreground = t.text;
    c.sidebar_primary = t.accent;
    c.sidebar_primary_foreground = t.on_fill;
    c.status_bar = t.sidebar_fill();
    c.status_bar_border = t.border;
    // Components such as the calendar read these tokens, not the colours: copy them over.
    k.tokens = ThemeTokens::from(k.colors);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glass_layers_stay_see_through_and_solid_when_off() {
        let mut t = Theme::default_theme();
        assert_eq!(t.window_fill(), t.bg);
        assert_eq!(t.pane(), t.bg);
        assert_eq!(t.on_pane(t.surface), t.surface);
        assert_eq!(t.sidebar_fill().a, t.sidebar.a);

        t.glass = 0.85; // the most opaque amount
        assert_eq!(t.window_fill().a, 0.);
        // A row on the pane: the two layers together must still let the desktop show.
        let (pane, row) = (t.pane().a, t.on_pane(t.surface).a);
        assert!(pane + row * (1. - pane) < 0.95);
        assert_eq!(t.nested().a, 0.);
    }
}
