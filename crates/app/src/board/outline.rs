//! The Outline view: the board as one tree (group → task → subtask) with every column,
//! like Finder's list view. It shares rows, selection, filters and editing with the
//! Table view; only the drawing and the arrow keys differ.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, SharedString, div, prelude::*, px, rgb,
};
use gpui_kit::component::{Icon, IconName};
use tuesday_ui::theme::{Theme, space, text_size};

use super::{BoardView, Row};
use crate::prepared::NAME_WIDTH;

/// Indent per tree level.
pub const INDENT: f32 = 20.;
/// Room for the ▸/▾ arrow.
const ARROW: f32 = 16.;

/// Where a row sits in the tree, for the guide lines: is it the last of its siblings,
/// and (for a subtask) is its task the last of its group?
pub fn tree_pos(rows: &[Row], ix: usize) -> (bool, bool) {
    let task_last = |ix: usize| {
        let mut j = ix + 1;
        while matches!(
            rows.get(j),
            Some(Row::Subitem { .. } | Row::SubHeader { .. })
        ) {
            j += 1;
        }
        !matches!(rows.get(j), Some(Row::Item { .. }))
    };
    match rows.get(ix) {
        Some(Row::Item { .. }) => (task_last(ix), false),
        // A subtask header always has subtasks after it.
        Some(Row::SubHeader { .. }) => {
            let parent = (0..ix).rev().find(|&j| matches!(rows[j], Row::Item { .. }));
            (false, parent.is_none_or(task_last))
        }
        Some(Row::Subitem { .. }) => {
            let last = !matches!(rows.get(ix + 1), Some(Row::Subitem { .. }));
            let parent = (0..ix).rev().find(|&j| matches!(rows[j], Row::Item { .. }));
            (last, parent.is_none_or(task_last))
        }
        _ => (true, true),
    }
}

/// The guide lines left of a row's name: one 20 px box per level. Ancestor levels show
/// a line when more siblings follow; the row's own level shows ├ or └.
pub fn guides(depth: usize, last: bool, parent_last: bool, theme: &Theme) -> gpui::Div {
    let line = theme.text_muted.opacity(0.35);
    let level = |own: bool, continues: bool| {
        div()
            .w(px(INDENT))
            .h_full()
            .flex_none()
            .relative()
            .when(continues || own, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(INDENT / 2. - 0.5))
                        .top_0()
                        .w(px(1.))
                        .when(own && !continues, |d| d.h_1_2())
                        .when(continues, |d| d.h_full())
                        .bg(line),
                )
            })
            .when(own, |d| {
                d.child(
                    div()
                        .absolute()
                        .left(px(INDENT / 2.))
                        .top_1_2()
                        .w(px(INDENT / 2. - 2.))
                        .h(px(1.))
                        .bg(line),
                )
            })
    };
    let mut row = div().h_full().flex().flex_none();
    for l in 1..=depth {
        row = row.child(if l == depth {
            level(true, !last)
        } else {
            level(false, !parent_last)
        });
    }
    row
}

/// A chevron pointing right (closed) or down (open).
pub fn chevron(open: bool, size: f32, color: Hsla) -> Icon {
    Icon::new(if open {
        IconName::ChevronDown
    } else {
        IconName::ChevronRight
    })
    .size(px(size))
    .text_color(color)
}

/// The open/close chevron, or the same width of space when there is nothing to open.
pub fn arrow(open: Option<bool>, color: Hsla) -> gpui::Div {
    div()
        .w(px(ARROW))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .children(open.map(|o| chevron(o, 14., color)))
}

impl BoardView {
    /// A group: arrow, a dot in the group's colour, the name and the count.
    pub(super) fn outline_group_row(
        &self,
        ix: usize,
        gi: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let g = &self.data.groups[gi];
        let collapsed = self.collapsed[gi] && !self.filter.is_active();
        let color: Hsla = rgb(g.color).into();
        let count = match (self.filter.is_active(), g.items.len()) {
            (true, _) => self.filtered_count(gi),
            (false, n) => n.to_string(),
        };
        div()
            .id(("row", ix))
            .h(theme.row_height)
            .w_full()
            .flex()
            .items_center()
            .gap(space::S)
            .border_b_1()
            .border_color(theme.border)
            .cursor_pointer()
            .hover(|s| s.bg(theme.raised))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_group(gi, cx)))
            .child(arrow(Some(!collapsed), theme.text_muted).ml(px(2.)))
            .child(div().size(px(10.)).rounded_full().bg(color).flex_none())
            .child(self.header_check(("check-group", ix), self.group_ids(gi)))
            .child(
                div()
                    .text_size(text_size::BODY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child(g.title.clone()),
            )
            .child(
                div()
                    .ml_auto()
                    .pr(space::M)
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .child(SharedString::from(count)),
            )
            .into_any_element()
    }

    /// The one column header, pinned above the Outline's rows.
    pub(super) fn outline_header(&self, theme: &Theme) -> gpui::Div {
        let cells = self.data.columns.iter().map(|c| {
            div()
                .w(px(c.width))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .px(space::S)
                .border_l_1()
                .border_color(theme.border)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(c.title.clone())
        });
        div()
            .flex_none()
            .h(px(32.))
            .flex()
            .text_size(text_size::COLUMN)
            .border_b_1()
            .border_color(theme.border_strong)
            .child(
                div()
                    .w(px(NAME_WIDTH))
                    .flex_none()
                    .flex()
                    .items_center()
                    // Lines up with task names: one indent, the arrow, the name padding.
                    .pl(px(INDENT + ARROW + 12.))
                    .child("Name"),
            )
            .child(self.scrolling(cells))
    }
}

impl BoardView {
    /// The column titles of a task's subtasks, which have columns of their own (as on
    /// monday), under the opened task and in line with its subtasks.
    pub(super) fn outline_sub_header(&self, ix: usize, theme: &Theme) -> AnyElement {
        let (last, parent_last) = tree_pos(&self.rows, ix);
        let cells = self.data.sub_columns.iter().map(|c| {
            div()
                .w(px(c.width))
                .h_full()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .px(space::S)
                .border_l_1()
                .border_color(theme.border)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(c.title.clone())
        });
        div()
            .id(("row", ix))
            .h(theme.row_height)
            .w_full()
            .flex()
            .text_size(text_size::COLUMN)
            .text_color(theme.text_muted)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .w(px(NAME_WIDTH))
                    .flex_none()
                    .h_full()
                    .flex()
                    .items_center()
                    .child(guides(2, last, parent_last, theme))
                    .child(
                        div()
                            .pl(px(ARROW + 12.))
                            .flex()
                            .items_center()
                            .gap(space::S)
                            .child(
                                self.header_check(
                                    ("check-subhead", ix),
                                    self.subtask_ids_above(ix),
                                ),
                            )
                            .child("Subtask"),
                    ),
            )
            .child(self.scrolling(cells))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_positions() {
        use Row::*;
        let rows = [
            Group(0),
            Item { group: 0, item: 0 },
            SubHeader { group: 0 },
            Subitem { group: 0, item: 5 },
            Subitem { group: 0, item: 6 },
            Item { group: 0, item: 1 },
            SubHeader { group: 0 },
            Subitem { group: 0, item: 7 },
            AddItem(0),
        ];
        let at = |ix| tree_pos(&rows, ix);
        assert_eq!(at(1), (false, false), "a task with a sibling after it");
        assert_eq!(at(2), (false, false), "a subtask header goes on");
        assert_eq!(at(3), (false, false));
        assert_eq!(at(4), (true, false), "last subtask, its task goes on");
        assert_eq!(at(5), (true, false), "the group's last task");
        assert_eq!(at(6), (false, true), "header under the last task");
        assert_eq!(at(7), (true, true), "under the last task");
    }
}
