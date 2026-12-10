//! Tuesday's look and its own components, built on GPUI primitives.
//! The only crate besides `app` that depends on GPUI (see docs/plan.md, section 1).

pub mod fonts;
pub mod input;
pub mod picker;
pub mod theme;

pub use input::{InputEvent, TextInput};
pub use picker::{Picker, PickerEvent, PickerItem, PickerList, filter_items};
pub use theme::Theme;

/// Load fonts and install the theme. Call once at startup.
pub fn init(cx: &mut gpui::App) -> anyhow::Result<()> {
    fonts::load(cx)?;
    input::bind_keys(cx);
    picker::bind_keys(cx);
    cx.set_global(Theme::dark());
    Ok(())
}
