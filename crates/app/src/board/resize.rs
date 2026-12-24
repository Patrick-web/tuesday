//! Column widths you drag: a handle on the right edge of each column title.
//!
//! Our own, not a kit component: the board table is our own (for speed), and the
//! kit's resizable panels split a window, they don't size table columns.

use gpui::{
    Context, DragMoveEvent, Empty, IntoElement, MouseButton, Pixels, Render, SharedString,
    Stateful, Styled, Window, div, prelude::*, px,
};
use tuesday_ui::theme::Theme;

use super::BoardView;
use crate::prepared::ColumnView;

pub(super) const MIN_WIDTH: f32 = 60.;
pub(super) const MAX_WIDTH: f32 = 800.;

/// A column being resized: which one, and its width when the drag began.
#[derive(Clone)]
pub(super) struct ColResize {
    sub: bool,
    id: SharedString,
    start: f32,
}

/// A drag draws nothing under the mouse: the column itself shows the new width.
struct NoChip;

impl Render for NoChip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// The width a column has: dragged to, or as stored.
pub(super) fn width_of(widths: &super::Widths, sub: bool, c: &ColumnView) -> f32 {
    widths.get(&(sub, c.id.clone())).copied().unwrap_or(c.width)
}

/// The new width for a drag that moved `dx` from a column `start` wide.
pub(super) fn dragged(start: f32, dx: f32) -> f32 {
    (start + dx).clamp(MIN_WIDTH, MAX_WIDTH)
}

impl BoardView {
    /// A column title with its resize handle on the right edge.
    pub(super) fn title_cell(
        &self,
        sub: bool,
        c: &ColumnView,
        key: usize,
        theme: &Theme,
    ) -> Stateful<gpui::Div> {
        let width = width_of(&self.widths, sub, c);
        let me = self.me.clone();
        let drag = ColResize {
            sub,
            id: c.id.clone(),
            start: width,
        };
        div()
            .id(("col-title", key))
            .relative()
            .w(px(width))
            .h_full()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .px(gpui::px(8.))
            .border_l_1()
            .border_color(theme.border)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(c.title.clone())
            .child(
                div()
                    .id(("col-resize", key))
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(6.))
                    .cursor_col_resize()
                    .hover(|s| s.bg(theme.accent.opacity(0.5)))
                    .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                        cx.stop_propagation();
                        let x = e.position.x;
                        me.update(cx, |b, _| b.resize_from = Some(x)).ok();
                    })
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .on_drag(drag, |_, _, _, cx| cx.new(|_| NoChip)),
            )
    }

    pub(super) fn on_resize_move(
        &mut self,
        e: &DragMoveEvent<ColResize>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = self.resize_from else { return };
        let r = e.drag(cx);
        let dx: Pixels = e.event.position.x - from;
        let w = dragged(r.start, f32::from(dx));
        let key = (r.sub, r.id.clone());
        if self.widths.get(&key) != Some(&w) {
            self.widths.insert(key, w);
            cx.notify();
        }
    }

    /// Keep the width the drag ended on, for this board (or its subtasks' board).
    pub(super) fn on_resize_drop(&mut self, r: &ColResize, _: &mut Window, cx: &mut Context<Self>) {
        self.resize_from = None;
        let Some(&w) = self.widths.get(&(r.sub, r.id.clone())) else {
            return;
        };
        // Test runs share the real database: they never save.
        if std::env::var_os("TUESDAY_BENCH").is_some() {
            return;
        }
        let (store, board, sub, column) = (
            self.store.clone(),
            self.data.board.id,
            r.sub,
            r.id.to_string(),
        );
        cx.background_spawn(async move {
            let board = if sub {
                match store.subitems_board_of(board) {
                    Ok(Some(b)) => b,
                    _ => return,
                }
            } else {
                board
            };
            if let Err(e) = store.set_column_width(board, &column, w) {
                log::warn!("could not save column width: {e:#}");
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dragged_width_stays_in_bounds() {
        assert_eq!(dragged(140., 30.), 170.);
        assert_eq!(dragged(140., -200.), MIN_WIDTH);
        assert_eq!(dragged(700., 400.), MAX_WIDTH);
    }
}
