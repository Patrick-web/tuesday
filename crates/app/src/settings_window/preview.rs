//! A small picture of Tuesday drawn in a theme's own colours, for the theme picker.

use gpui::{Div, Hsla, Pixels, div, prelude::*, px};
use tuesday_ui::theme::{Colors, sample_labels};

/// A miniature of the board: sidebar, title, a header and four rows with status pills,
/// the second row selected.
pub fn preview(c: &Colors, width: Pixels, height: Pixels) -> Div {
    let [done, working, stuck] = sample_labels();
    let bar = |w: f32, color: Hsla| div().w(px(w)).h(px(4.)).rounded(px(2.)).bg(color);
    let row = |name_w: f32, label: Hsla, selected: bool| {
        div()
            .h(px(14.))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .border_b_1()
            .border_color(c.border)
            .bg(if selected { c.selected } else { c.surface })
            .child(div().flex_1().child(bar(name_w, c.text_muted)))
            .child(div().w(px(26.)).h(px(9.)).rounded(px(2.)).bg(label))
    };
    div()
        .w(width)
        .h(height)
        .flex()
        .overflow_hidden()
        .bg(c.bg)
        .child(
            div()
                .w(px(34.))
                .h_full()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(5.))
                .p(px(6.))
                .pt(px(14.))
                .bg(c.sidebar)
                .border_r_1()
                .border_color(c.border)
                .child(bar(18., c.text_muted))
                .child(bar(14., c.text_muted))
                .child(div().rounded(px(2.)).bg(c.selected).child(bar(16., c.text)))
                .child(bar(12., c.text_muted)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(8.))
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .items_center()
                        .child(bar(38., c.text).h(px(6.)))
                        .child(bar(18., c.text_muted)),
                )
                .child(bar(30., c.accent))
                .child(
                    div()
                        .rounded(px(3.))
                        .overflow_hidden()
                        .border_1()
                        .border_color(c.border)
                        .child(row(40., done, false))
                        .child(row(28., working, true))
                        .child(row(46., stuck, false))
                        .child(row(34., done, false)),
                ),
        )
}
