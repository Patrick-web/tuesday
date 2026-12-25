//! The board header's controls: the fold button and the view switcher (Table, Outline
//! and Columns, like Finder's toolbar control). Both are drawn here, not with kit
//! buttons, so they share one frame and size: the kit has no segmented control. The
//! view icons are drawn from boxes, in theme colours.

use gpui::{ClickEvent, Context, ElementId, Hsla, SharedString, Stateful, div, prelude::*, px};
use gpui_kit::component::{Icon, tooltip::Tooltip};
use tuesday_settings::ViewKind;
use tuesday_ui::theme::Theme;

use super::BoardView;

/// A 14×12 picture of each view.
fn glyph(view: ViewKind, c: Hsla) -> gpui::Div {
    let bar = |w: f32| div().w(px(w)).h(px(2.)).rounded(px(1.)).bg(c);
    let base = div().w(px(14.)).h(px(12.)).flex();
    match view {
        // Three full rows under a header.
        ViewKind::Table => base
            .flex_col()
            .justify_between()
            .child(bar(14.))
            .child(bar(14.).opacity(0.6))
            .child(bar(14.).opacity(0.6))
            .child(bar(14.).opacity(0.6)),
        // Rows stepping in, like a tree.
        ViewKind::Outline => base
            .flex_col()
            .justify_between()
            .child(bar(12.))
            .child(div().pl(px(3.)).child(bar(11.).opacity(0.7)))
            .child(div().pl(px(6.)).child(bar(8.).opacity(0.7)))
            .child(div().pl(px(3.)).child(bar(11.).opacity(0.7))),
        // Three panes side by side.
        ViewKind::Columns => base.gap(px(1.5)).children((0..3).map(|i| {
            div()
                .flex_1()
                .h_full()
                .rounded(px(1.5))
                .border_1()
                .border_color(c)
                .when(i == 2, |d| d.bg(c.opacity(0.35)))
        })),
    }
}

/// One button in a [`frame`]: 30×24, filled when on, tinted on hover.
fn segment(
    id: impl Into<ElementId>,
    on: bool,
    tip: impl Into<SharedString>,
    theme: &Theme,
) -> Stateful<gpui::Div> {
    let tip = tip.into();
    div()
        .id(id)
        .w(px(30.))
        .h(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(5.))
        .cursor_pointer()
        .when(on, |d| d.bg(theme.layer_selected()))
        .when(!on, |d| d.hover(|s| s.bg(theme.layer_hover())))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

/// The rounded box around one or more [`segment`]s.
fn frame(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .p(px(2.))
        .gap(px(2.))
        .rounded(px(7.))
        .border_1()
        .border_color(theme.border)
        .bg(theme.layer())
}

impl BoardView {
    /// Fold every group shut, or open them all (⇧X), beside the view control.
    pub(super) fn fold_button(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let any_open = self.collapsed.iter().any(|c| !c);
        let (icon, tip) = if any_open {
            ("tuesday/fold.svg", "Fold all groups  ⇧X")
        } else {
            ("tuesday/unfold.svg", "Unfold all groups  ⇧X")
        };
        frame(theme).child(
            segment("fold-all", false, tip, theme)
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.fold_all(cx)))
                .child(
                    Icon::empty()
                        .path(icon)
                        .size(px(14.))
                        .text_color(theme.text_muted),
                ),
        )
    }

    /// The three-way view control.
    pub(super) fn view_switcher(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let buttons = ViewKind::ALL.into_iter().enumerate().map(|(i, view)| {
            let on = self.view == view;
            let tip = format!("{} view  ⌘{}", view.name(), i + 1);
            segment(("view", i), on, tip, theme)
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_view(view, cx)))
                .child(glyph(view, if on { theme.text } else { theme.text_muted }))
        });
        frame(theme).children(buttons)
    }
}
