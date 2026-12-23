//! The Outline view: the board as one tree (group → task → subtask) with every column,
//! like Finder's list view. It shares rows, selection, filters and editing with the
//! Table view; only the drawing and the arrow keys differ.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, SharedString, div, prelude::*, px, rgb,
};
use gpui_kit::component::{Icon, IconName};
use tuesday_ui::theme::{Theme, space, text_size};

use super::{BoardView, Row};
use crate::prepared::{ColumnView, NAME_WIDTH};

/// Indent per tree level.
pub const INDENT: f32 = 20.;
/// Room for the ▸/▾ arrow.
const ARROW: f32 = 16.;

/// The one column header of the Outline, and where each subtask column lands under it.
/// Subtasks have their own columns; the ones that match a task column by title and
/// type line up under it, and the rest get columns of their own at the right end.
#[derive(Clone, Default)]
pub struct OutlineCols {
    pub header: Vec<ColumnView>,
    /// For each header column, the subtask column shown in it.
    pub sub_map: Vec<Option<usize>>,
    /// How many header columns are task columns (the rest are subtask-only).
    pub task_count: usize,
}

impl OutlineCols {
    pub fn build(tasks: &[ColumnView], subs: &[ColumnView], subs_visible: bool) -> Self {
        let mut header = tasks.to_vec();
        let mut sub_map = vec![None; tasks.len()];
        let mut extra = vec![];
        for (s, sc) in subs.iter().enumerate() {
            let matched = tasks.iter().enumerate().position(|(t, tc)| {
                sub_map[t].is_none()
                    && tc.kind == sc.kind
                    && tc.title.trim().eq_ignore_ascii_case(sc.title.trim())
            });
            match matched {
                Some(t) => sub_map[t] = Some(s),
                None => extra.push(s),
            }
        }
        if subs_visible {
            for s in extra {
                header.push(subs[s].clone());
                sub_map.push(Some(s));
            }
        }
        Self {
            header,
            sub_map,
            task_count: tasks.len(),
        }
    }

    /// The item's own column shown under header column `h`.
    pub fn own(&self, h: usize, sub: bool) -> Option<usize> {
        if sub {
            self.sub_map.get(h).copied().flatten()
        } else {
            (h < self.task_count).then_some(h)
        }
    }
}

/// Where a row sits in the tree, for the guide lines: is it the last of its siblings,
/// and (for a subtask) is its task the last of its group?
pub fn tree_pos(rows: &[Row], ix: usize) -> (bool, bool) {
    let task_last = |ix: usize| {
        let mut j = ix + 1;
        while matches!(rows.get(j), Some(Row::Subitem { .. })) {
            j += 1;
        }
        !matches!(rows.get(j), Some(Row::Item { .. }))
    };
    match rows.get(ix) {
        Some(Row::Item { .. }) => (task_last(ix), false),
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
            (true, n) => format!("{} of {n}", self.matches.get(gi).copied().unwrap_or(0)),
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
            .child(
                div()
                    .text_size(text_size::BODY)
                    .font_weight(FontWeight::SEMIBOLD)
                    .whitespace_nowrap()
                    .child(g.title.clone()),
            )
            .child(
                div()
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .child(SharedString::from(count)),
            )
            .into_any_element()
    }

    /// The one column header, pinned above the Outline's rows.
    pub(super) fn outline_header(&self, theme: &Theme) -> gpui::Div {
        let cells = self.outline.header.iter().enumerate().map(|(h, c)| {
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
                // Subtask-only columns say so.
                .when(h >= self.outline.task_count, |d| {
                    d.text_color(theme.text_muted)
                })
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use tuesday_columns::ColumnKind;

    use super::*;

    fn col(title: &str, kind: ColumnKind) -> ColumnView {
        ColumnView {
            id: title.to_lowercase().into(),
            title: title.into(),
            width: 140.,
            kind,
            settings: Arc::default(),
        }
    }

    #[test]
    fn subtask_columns_line_up_by_title_and_type() {
        let tasks = [
            col("Person", ColumnKind::People),
            col("Status", ColumnKind::Status),
            col("Date", ColumnKind::Date),
        ];
        let subs = [
            col("Owner", ColumnKind::People),
            col("status", ColumnKind::Status),
            col("Date", ColumnKind::Text),
        ];
        let o = OutlineCols::build(&tasks, &subs, true);
        assert_eq!(o.task_count, 3);
        assert_eq!(
            o.header.len(),
            5,
            "Owner and the text Date get their own columns"
        );
        assert_eq!(o.own(1, true), Some(1), "Status matches, whatever the case");
        assert_eq!(o.own(0, true), None, "Owner is not Person");
        assert_eq!(o.own(2, true), None, "same title, other type");
        assert_eq!(o.own(3, true), Some(0));
        assert_eq!(o.own(4, true), Some(2));
        assert_eq!(
            o.own(3, false),
            None,
            "tasks have nothing in subtask columns"
        );
        let hidden = OutlineCols::build(&tasks, &subs, false);
        assert_eq!(
            hidden.header.len(),
            3,
            "no subtask columns while none are open"
        );
    }

    #[test]
    fn tree_positions() {
        use Row::*;
        let rows = [
            Group(0),
            Item { group: 0, item: 0 },
            Subitem { group: 0, item: 5 },
            Subitem { group: 0, item: 6 },
            Item { group: 0, item: 1 },
            Subitem { group: 0, item: 7 },
            AddItem(0),
        ];
        assert_eq!(
            tree_pos(&rows, 1),
            (false, false),
            "a task with a sibling after it"
        );
        assert_eq!(tree_pos(&rows, 2), (false, false));
        assert_eq!(
            tree_pos(&rows, 3),
            (true, false),
            "last subtask, its task goes on"
        );
        assert_eq!(tree_pos(&rows, 4), (true, false), "the group's last task");
        assert_eq!(tree_pos(&rows, 5), (true, true), "under the last task");
    }
}
