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
    /// The roles in use: `base`, with grey text lifted while the window is glass.
    pub colors: Colors,
    /// The theme's own roles, as written in its file.
    pub base: Colors,
    pub row_height: Pixels,
    pub sidebar_width: Pixels,
    pub font_family: &'static str,
    /// Whether the window is glass (blurred desktop behind it), and how much. The fill
    /// roles stay solid: only the window's own layers ask for see-through fills, through
    /// [`Theme::pane`] and its neighbours, so popovers, the task panel and other windows
    /// stay readable.
    pub glass: Glass,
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
            base: def.colors,
            row_height: px(36.),
            sidebar_width: px(240.),
            font_family: crate::fonts::FAMILY,
            glass: Glass::Off,
        }
    }

    /// Whether the window is glass.
    pub fn is_glass(&self) -> bool {
        self.glass != Glass::Off
    }

    /// How opaque the board area is. Dark themes keep more of their own colour: a
    /// bright desktop would wash them out to grey. Light themes show more of the glass,
    /// since white over a desktop barely changes otherwise.
    pub fn pane_opacity(&self) -> f32 {
        let dark = self.appearance == Appearance::Dark;
        match self.glass {
            Glass::Off => 1.,
            Glass::Subtle => {
                if dark {
                    0.92
                } else {
                    0.85
                }
            }
            Glass::Medium => {
                if dark {
                    0.85
                } else {
                    0.7
                }
            }
            Glass::Strong => {
                if dark {
                    0.75
                } else {
                    0.55
                }
            }
        }
    }

    /// How opaque the sidebar and status bar are: more see-through than the board, as
    /// in macOS, where chrome is glass and the content you read stays steady.
    pub fn chrome_opacity(&self) -> f32 {
        if self.is_glass() {
            self.pane_opacity() - CHROME_GAP
        } else {
            1.
        }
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
        self.sidebar.opacity(self.chrome_opacity())
    }

    /// The main area beside the sidebar: the board and its title bar.
    pub fn pane(&self) -> gpui::Hsla {
        self.bg.opacity(self.pane_opacity())
    }

    /// Rows, cards and boxes on the pane (the `surface` role). When glass, a faint lift
    /// in the text colour, so it always reads one step up (lighter in a dark theme,
    /// darker in a light one) whatever the desktop behind is.
    pub fn layer(&self) -> gpui::Hsla {
        self.lift(self.surface, LIFT_LAYER)
    }

    /// Hover on the pane, and chips (the `raised` role).
    pub fn layer_hover(&self) -> gpui::Hsla {
        let (dark, light) = LIFT_HOVER;
        self.lift(self.raised, self.by_appearance(dark, light))
    }

    /// The selected row or button on the pane (the `selected` role).
    pub fn layer_selected(&self) -> gpui::Hsla {
        let (dark, light) = LIFT_SELECTED;
        self.lift(self.selected, self.by_appearance(dark, light))
    }

    /// The background drawn inside a [`Theme::layer`]: clear when glass (the layer
    /// under it already tints it), the plain background otherwise.
    pub fn nested(&self) -> gpui::Hsla {
        self.window_fill()
    }

    fn lift(&self, solid: gpui::Hsla, amount: f32) -> gpui::Hsla {
        if self.is_glass() {
            self.text.opacity(amount)
        } else {
            solid
        }
    }

    fn by_appearance(&self, dark: f32, light: f32) -> f32 {
        if self.appearance == Appearance::Dark {
            dark
        } else {
            light
        }
    }

    /// Work `colors` out from `base` and `glass`.
    fn derive(&mut self) {
        let mut c = self.base;
        if self.is_glass() {
            let (muted, placeholder) = match self.appearance {
                Appearance::Dark => GLASS_TEXT_DARK,
                Appearance::Light => GLASS_TEXT_LIGHT,
            };
            // The pane is lighter (dark themes) or greyer (light ones) than the solid
            // background: lift grey text toward the main text so it still reads.
            c.text_muted = c.text_muted.blend(c.text.opacity(muted));
            c.text_placeholder = c.text_placeholder.blend(c.text.opacity(placeholder));
            // Empty status cells: a lift like the rows, not a solid slab on the glass.
            c.empty_label = c.text.opacity(LIFT_EMPTY);
        }
        self.colors = c;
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

/// Whether the main window is glass, and how much of the desktop shows through.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Glass {
    #[default]
    Off,
    Subtle,
    Medium,
    Strong,
}

/// How much more see-through the sidebar and status bar are than the board.
const CHROME_GAP: f32 = 0.08;
/// The text colour's opacity for rows and cards on a glass pane ([`Theme::layer`]).
const LIFT_LAYER: f32 = 0.03;
/// The same for hover and chips: (dark themes, light themes).
const LIFT_HOVER: (f32, f32) = (0.06, 0.05);
/// The same for the selected row: (dark themes, light themes).
const LIFT_SELECTED: (f32, f32) = (0.1, 0.08);
/// The same for an empty status cell.
const LIFT_EMPTY: f32 = 0.08;
/// How far grey text and placeholders move toward the main text on glass.
const GLASS_TEXT_DARK: (f32, f32) = (0.35, 0.5);
const GLASS_TEXT_LIGHT: (f32, f32) = (0.15, 0.35);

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
        theme.derive();
    }
    cx.set_global(theme);
    apply_to_kit(cx);
    cx.refresh_windows();
}

/// Make the main window's backgrounds see-through (`opacity` below 1) or solid, kit
/// sidebar and status bar included.
pub fn set_glass(glass: Glass, cx: &mut App) {
    let t = cx.global_mut::<Theme>();
    t.glass = glass;
    t.derive();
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

    fn with(id: &str, glass: Glass) -> Theme {
        let mut t = Theme::from_def(defs::find(id));
        t.glass = glass;
        t.derive();
        t
    }

    #[test]
    fn solid_when_glass_is_off() {
        let t = with(defs::DEFAULT_DARK, Glass::Off);
        assert_eq!(t.window_fill(), t.bg);
        assert_eq!(t.pane(), t.bg);
        assert_eq!(t.layer(), t.surface);
        assert_eq!(t.layer_hover(), t.raised);
        assert_eq!(t.colors.text_muted, t.base.text_muted);
    }

    #[test]
    fn glass_keeps_layers_see_through_and_grey_text_readable() {
        for id in ["black", "graphite", "monday-night", "paper"] {
            let t = with(id, Glass::Medium);
            assert_eq!(t.window_fill().a, 0., "{id}");
            assert!(t.chrome_opacity() < t.pane_opacity(), "{id}");
            assert!(t.layer().a < 0.1, "{id}");
            // Grey text never loses contrast against its own theme's background.
            assert!(
                contrast::ratio(t.text_muted, t.bg) >= contrast::ratio(t.base.text_muted, t.bg),
                "{id}"
            );
        }
        let dark = with("black", Glass::Medium);
        let light = with("paper", Glass::Medium);
        assert!(dark.pane_opacity() > light.pane_opacity());
    }
}
