//! Tuesday's look: fonts, the theme and its colour roles, and our own icons. Components
//! come from GPUI Kit (see the repo's CLAUDE.md).
//! The only crate besides `app` that depends on GPUI (see docs/plan.md, section 1).

pub mod assets;
pub mod fonts;
pub mod theme;

pub use theme::Theme;

pub use assets::Assets;

/// Load fonts and install the theme. Call once at startup.
pub fn init(cx: &mut gpui::App) -> anyhow::Result<()> {
    fonts::load(cx)?;
    gpui_kit::init(cx);
    cx.set_global(Theme::default_theme());
    theme::apply_to_kit(cx);
    Ok(())
}
