//! One look for every text box: the sidebar filter, board search, the palette's
//! search, the comment box and the cell editors. All are GPUI Kit's `Input` at its
//! medium size (32 px high, 10 px side padding, the theme's border), so they line
//! up wherever they sit. The only exception is renaming a task in its cell, where
//! the box sits flush in place of the name (see `board.rs`).
//!
//! A test in `ui_rules.rs` keeps `Input::new` here.

use gpui::{Entity, Styled as _, px};
use gpui_kit::component::{
    Icon, IconName,
    input::{Input, InputState, Textarea, TextareaState},
};
use tuesday_ui::Theme;

/// The standard text box's frame, for things that must line up with one (the title
/// bar's palette button): the kit `Input` at medium size is 32 px high with 10 px
/// side padding and 6 px between its icon and its text.
pub const BOX_HEIGHT: gpui::Pixels = px(32.);
pub const BOX_PADDING: gpui::Pixels = px(10.);
pub const BOX_GAP: gpui::Pixels = px(6.);

/// A text box at the standard size.
pub fn text_box(state: &Entity<InputState>) -> Input {
    Input::new(state)
}

/// The comment box: several lines, growing with the text, same frame as the others.
pub fn comment_box(state: &Entity<TextareaState>) -> Textarea {
    Textarea::new(state)
}

/// A search box: the standard text box with a magnifier and a clear button.
pub fn search_box(state: &Entity<InputState>, theme: &Theme) -> Input {
    text_box(state).cleanable(true).prefix(search_icon(theme))
}

pub fn search_icon(theme: &Theme) -> Icon {
    Icon::new(IconName::Search)
        .size(px(14.))
        .text_color(theme.text_muted)
}

/// A text box drawn inside something else (a task's name cell): no frame, no padding.
pub fn bare_text_box(state: &Entity<InputState>) -> Input {
    Input::new(state).appearance(false).px_0()
}
