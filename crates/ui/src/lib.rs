//! Tuesday's look and its own components, built on GPUI primitives.
//! The only crate besides `app` that depends on GPUI (see docs/plan.md, section 1).

pub mod fonts;
pub mod input;
pub mod picker;
pub mod theme;

pub use input::{InputEvent, TextInput};
pub use picker::{Picker, PickerEvent, PickerItem, PickerList, filter_items};
pub use theme::Theme;

/// Icons and images GPUI Kit's components draw. Pass to `Application::with_assets`.
pub use gpui_kit::assets::Assets;

/// Load fonts and install the theme. Call once at startup.
pub fn init(cx: &mut gpui::App) -> anyhow::Result<()> {
    fonts::load(cx)?;
    gpui_kit::init(cx);
    picker::bind_keys(cx);
    cx.set_global(Theme::default_theme());
    theme::apply_to_kit(cx);
    Ok(())
}
