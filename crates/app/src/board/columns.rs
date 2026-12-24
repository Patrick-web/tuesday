//! The Columns view, like Finder's: Groups │ Tasks │ Subtasks │ the selected item's
//! details. ←/→ move between panes, ↑/↓ (or j/k) within one, Tab goes into the details.

use gpui::{
    AnyElement, ClickEvent, Context, FontWeight, Hsla, ScrollHandle, SharedString, div, prelude::*,
    px, rgb,
};
use tuesday_columns::CellValue;
use tuesday_columns::ColumnKind;
use tuesday_core::Id;
use tuesday_ui::theme::{ActiveTheme, Theme, space, text_size};

use super::{BoardEvent, BoardView, outline::chevron};

/// A field row under the picked task, and the coloured box or picker in it: every
/// value sits in the same 22 px box, centred in a 30 px row.
const FIELD_ROW_H: f32 = 30.;
const FIELD_VALUE_H: f32 = 22.;

const ROW: f32 = 32.;
const WIDTHS: [f32; 3] = [220., 320., 280.];

/// Where the Columns view is: one group, maybe a task in it, maybe a subtask of that.
#[derive(Default)]
pub struct ColumnsState {
    pub group: Option<usize>,
    pub task: Option<Id>,
    pub sub: Option<Id>,
    /// The pane the arrow keys act in: 0 groups, 1 tasks, 2 subtasks.
    pub pane: usize,
    pub scroll: [ScrollHandle; 3],
}

impl BoardView {
    /// Groups with something to show (all of them, or those with matches while filtering).
    fn col_groups(&self) -> Vec<usize> {
        (0..self.data.groups.len())
            .filter(|&g| !self.filter.is_active() || self.matches.get(g).copied().unwrap_or(0) > 0)
            .collect()
    }

    /// The selected group's tasks, filtered.
    fn col_tasks(&self) -> Vec<usize> {
        let Some(g) = self.cols.group else {
            return vec![];
        };
        self.data.groups[g]
            .items
            .iter()
            .copied()
            .filter(|&i| !self.filter.is_active() || self.filter.matches(&self.data.items[i]))
            // While searching: tasks that match, or hold matching subtasks.
            .filter(|&i| {
                self.hits.is_empty()
                    || self.hits.contains_key(&i)
                    || self
                        .data
                        .children
                        .get(&self.data.items[i].id)
                        .is_some_and(|k| k.iter().any(|s| self.hits.contains_key(s)))
            })
            .collect()
    }

    /// The selected task's subtasks (only the matching ones while searching).
    fn col_subs(&self) -> Vec<usize> {
        let kids = self
            .cols
            .task
            .and_then(|t| self.data.children.get(&t))
            .cloned()
            .unwrap_or_default();
        if self.hits.is_empty() {
            kids
        } else {
            kids.into_iter()
                .filter(|k| self.hits.contains_key(k))
                .collect()
        }
    }

    fn pane_len(&self, pane: usize) -> usize {
        match pane {
            0 => self.col_groups().len(),
            1 => self.col_tasks().len(),
            _ => self.col_subs().len(),
        }
    }

    /// The item shown in the details: the subtask if one is picked, else the task.
    fn col_item(&self) -> Option<Id> {
        self.cols.sub.or(self.cols.task)
    }

    /// Tell the window which item to preview, and keep the shared selection on it.
    fn col_changed(&mut self, cx: &mut Context<Self>) {
        let item = self.col_item();
        self.selected = item;
        cx.emit(BoardEvent::Preview(item));
        cx.notify();
    }

    /// Start the Columns view on the selected task (or the first group).
    pub fn columns_start(&mut self, cx: &mut Context<Self>) {
        let groups = self.col_groups();
        let sel = self.selected_item().map(|i| &self.data.items[i]);
        let (task, sub) = match sel {
            Some(it) => match it.parent {
                Some(p) => (Some(p), Some(it.id)),
                None => (Some(it.id), None),
            },
            None => (None, None),
        };
        let group = task
            .and_then(|t| self.data.by_id.get(&t))
            .and_then(|&ix| self.data.groups.iter().position(|g| g.items.contains(&ix)))
            .or_else(|| groups.first().copied());
        self.cols.group = group;
        self.cols.task = task;
        self.cols.sub = sub;
        self.cols.pane = if sub.is_some() {
            2
        } else if task.is_some() {
            1
        } else {
            0
        };
        self.col_reveal();
        self.col_changed(cx);
    }

    /// Keep each pane's selection in view.
    fn col_reveal(&self) {
        let g = self
            .cols
            .group
            .and_then(|g| self.col_groups().iter().position(|&x| x == g));
        let t = self.cols.task.and_then(|t| {
            self.col_tasks()
                .iter()
                .position(|&i| self.data.items[i].id == t)
        });
        let s = self.cols.sub.and_then(|s| {
            self.col_subs()
                .iter()
                .position(|&i| self.data.items[i].id == s)
        });
        for (pane, at) in [g, t, s].into_iter().enumerate() {
            if let Some(at) = at {
                self.cols.scroll[pane].scroll_to_item(at);
            }
        }
    }

    /// Pick row `at` in `pane`.
    fn col_pick(&mut self, pane: usize, at: usize, cx: &mut Context<Self>) {
        self.cols.pane = pane;
        match pane {
            0 => {
                let g = self.col_groups().get(at).copied();
                if g != self.cols.group {
                    self.cols.group = g;
                    self.cols.task = None;
                    self.cols.sub = None;
                }
            }
            1 => {
                let t = self.col_tasks().get(at).map(|&i| self.data.items[i].id);
                if t != self.cols.task {
                    self.cols.task = t;
                    self.cols.sub = None;
                }
            }
            _ => self.cols.sub = self.col_subs().get(at).map(|&i| self.data.items[i].id),
        }
        self.col_reveal();
        self.col_changed(cx);
    }

    /// The selected row's position in `pane`.
    fn col_at(&self, pane: usize) -> Option<usize> {
        match pane {
            0 => self
                .cols
                .group
                .and_then(|g| self.col_groups().iter().position(|&x| x == g)),
            1 => self.cols.task.and_then(|t| {
                self.col_tasks()
                    .iter()
                    .position(|&i| self.data.items[i].id == t)
            }),
            _ => self.cols.sub.and_then(|s| {
                self.col_subs()
                    .iter()
                    .position(|&i| self.data.items[i].id == s)
            }),
        }
    }

    /// ↑/↓ within the current pane.
    pub(super) fn columns_move(&mut self, delta: isize, cx: &mut Context<Self>) {
        let pane = self.cols.pane;
        let n = self.pane_len(pane);
        if n == 0 {
            return;
        }
        let at = match self.col_at(pane) {
            Some(a) => (a as isize + delta).clamp(0, n as isize - 1) as usize,
            None => 0,
        };
        self.col_pick(pane, at, cx);
    }

    /// → or Enter: into the next pane, picking its first row if none is picked.
    pub(super) fn columns_right(&mut self, cx: &mut Context<Self>) -> bool {
        let next = self.cols.pane + 1;
        if next > 2 || self.pane_len(next) == 0 {
            return false;
        }
        let at = self.col_at(next).unwrap_or(0);
        self.col_pick(next, at, cx);
        true
    }

    /// ←: back to the previous pane (the subtask pick is let go, as in Finder).
    pub(super) fn columns_left(&mut self, cx: &mut Context<Self>) {
        match self.cols.pane {
            2 => {
                self.cols.sub = None;
                self.cols.pane = 1;
            }
            1 => self.cols.pane = 0,
            _ => return,
        }
        self.col_changed(cx);
    }

    /// The four panes.
    pub(super) fn columns_body(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        // Pickers for the fields shown under the picked task and subtask.
        let data = self.data.clone();
        let picked: Vec<usize> = [self.cols.task, self.cols.sub]
            .into_iter()
            .flatten()
            .filter_map(|id| data.by_id.get(&id).copied())
            .collect();
        self.pickers.prepare(
            &data,
            &picked,
            window,
            cx,
            |this, id, column, kind, value, cx| {
                this.editor_done(
                    id,
                    column,
                    kind,
                    crate::editors::EditorDone::Commit(value),
                    cx,
                );
            },
        );
        let theme = cx.theme().clone();
        let show_subs = !self.col_subs().is_empty();
        // Plain scrolling lists, not uniform ones: the picked row is taller, with its
        // fields under the name. A pane holds one group's tasks, so this stays cheap.
        let pane = |this: &Self, ix: usize, n: usize, cx: &mut Context<Self>| {
            let theme = cx.theme().clone();
            let rows: Vec<AnyElement> = (0..n)
                .map(|row| this.col_row(ix, row, &theme, cx))
                .collect();
            div()
                .id(("col-pane", ix))
                .w(px(WIDTHS[ix]))
                .h_full()
                .flex_none()
                .overflow_y_scroll()
                .track_scroll(&this.cols.scroll[ix])
                .p(space::XS)
                .border_r_1()
                .border_color(theme.border)
                .flex()
                .flex_col()
                .children(rows)
        };
        let groups = self.col_groups().len();
        let tasks = self.col_tasks().len();
        let subs = self.col_subs().len();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .mx(space::XL)
            .mb(space::M)
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border)
            .overflow_hidden()
            .bg(theme.surface)
            .text_size(text_size::CELL)
            .child(pane(self, 0, groups, cx))
            .child(pane(self, 1, tasks, cx))
            .when(show_subs, |d| d.child(pane(self, 2, subs, cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .bg(theme.bg)
                    .when_some(
                        self.preview.clone().filter(|_| self.col_item().is_some()),
                        |d, v| d.child(v),
                    )
                    .when(self.col_item().is_none(), |d| {
                        d.flex()
                            .items_center()
                            .justify_center()
                            .text_color(theme.text_muted)
                            .child("Pick a task to see its details")
                    }),
            )
    }

    /// One row of a pane.
    fn col_row(
        &self,
        pane: usize,
        row: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let picked = self.col_at(pane) == Some(row);
        // The pane being used shows its pick strongly; the trail to it, softly.
        let bg = match (picked, self.cols.pane == pane) {
            (true, true) => Some(theme.selected),
            (true, false) => Some(theme.raised),
            _ => None,
        };
        let base = div()
            .id(("col-row", pane * 100_000 + row))
            .h(px(ROW))
            .flex_none()
            .w_full()
            .overflow_hidden()
            .px(space::M)
            .flex()
            .items_center()
            .gap(space::S)
            .rounded(px(5.))
            .cursor_pointer()
            .when_some(bg, |d, bg| d.bg(bg))
            .when(bg.is_none(), |d| d.hover(|s| s.bg(theme.raised)))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.col_pick(pane, row, cx)));
        let name = |text: SharedString| {
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(text)
        };
        let more = |n: usize, color: Hsla| {
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(2.))
                .text_size(text_size::META)
                .text_color(color)
                .child(SharedString::from(n.to_string()))
                .child(chevron(false, 12., color))
        };
        match pane {
            0 => {
                let Some(&g) = self.col_groups().get(row) else {
                    return base.into_any_element();
                };
                let group = &self.data.groups[g];
                let count = if self.filter.is_active() {
                    self.matches.get(g).copied().unwrap_or(0)
                } else {
                    group.items.len()
                };
                // Chevron in front of the name, the count at the far end.
                base.child(chevron(picked, 12., theme.text_muted))
                    .child(
                        div()
                            .size(px(10.))
                            .flex_none()
                            .rounded_full()
                            .bg(Hsla::from(rgb(group.color))),
                    )
                    .child(name(group.title.clone()).font_weight(FontWeight::MEDIUM))
                    .child(
                        div()
                            .flex_none()
                            .text_size(text_size::META)
                            .text_color(theme.text_muted)
                            .child(SharedString::from(count.to_string())),
                    )
                    .into_any_element()
            }
            _ => {
                let list = if pane == 1 {
                    self.col_tasks()
                } else {
                    self.col_subs()
                };
                let Some(&i) = list.get(row) else {
                    return base.into_any_element();
                };
                let it = &self.data.items[i];
                let kids = if pane == 1 {
                    self.data.children.get(&it.id).map_or(0, Vec::len)
                } else {
                    0
                };
                let line = base
                    .child(self.status_dot(i, theme))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .when(!self.hits.is_empty() && !self.hits.contains_key(&i), |d| {
                                d.text_color(theme.text_muted)
                            })
                            .child(super::search::highlighted(
                                &it.name,
                                self.hits.get(&i),
                                theme,
                            )),
                    )
                    .when(kids > 0, |d| d.child(more(kids, theme.text_muted)));
                if !picked {
                    return line.into_any_element();
                }
                // The picked task or subtask shows its fields under its name.
                div()
                    .flex()
                    .flex_col()
                    .flex_none()
                    .rounded(px(5.))
                    .when_some(bg, |d, bg| d.bg(bg))
                    .child(line)
                    .child(self.col_fields(pane, i, theme, cx))
                    .into_any_element()
            }
        }
    }

    /// Every column of an item as label and value, under its name. Click a value to
    /// edit it.
    fn col_fields(
        &self,
        pane: usize,
        item: usize,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let it = &self.data.items[item];
        let columns = self.data.columns_for(it);
        let empty = |d: gpui::Div, text: &SharedString| {
            d.child(if text.is_empty() {
                SharedString::from("—")
            } else {
                text.clone()
            })
        };
        let fields = columns
            .iter()
            .zip(&it.values)
            .enumerate()
            .map(|(c, (col, raw))| {
                let picker = self.pickers.get(it.id, c).cloned();
                let value: AnyElement = match raw {
                    _ if picker.is_some() => {
                        let v = crate::prepared::cell(col.kind, raw, &col.settings, &self.data.ctx);
                        let people = match raw {
                            CellValue::People(p) => p.clone(),
                            _ => vec![],
                        };
                        let (ctx, text, key) =
                            (self.data.ctx.clone(), v.text.clone(), pane * 1000 + c);
                        div()
                            .h(px(FIELD_VALUE_H))
                            .flex_1()
                            .min_w_0()
                            .rounded(px(4.))
                            .overflow_hidden()
                            .when_some(v.fill, |d, f| d.bg(f.color(theme)))
                            .when(v.fill.is_none(), |d| d.bg(theme.empty_label))
                            .child(crate::cell_pickers::element(
                                picker.as_ref().expect("checked"),
                                match v.fill {
                                    Some(f) => tuesday_ui::theme::contrast::ink_on(f.color(theme)),
                                    None => theme.text,
                                },
                                gpui_kit::component::Size::XSmall,
                                crate::cell_pickers::Look::Cell,
                                "",
                                move |_, cx| {
                                    if people.is_empty() {
                                        div().child(text.clone()).into_any_element()
                                    } else {
                                        let theme = cx.theme().clone();
                                        super::avatars::avatars(
                                            ("col-people", key),
                                            &people,
                                            &ctx,
                                            &theme,
                                        )
                                        .into_any_element()
                                    }
                                },
                            ))
                            .into_any_element()
                    }
                    CellValue::People(p) if !p.is_empty() => super::avatars::avatars(
                        ("col-people", pane * 1000 + c),
                        p,
                        &self.data.ctx,
                        theme,
                    )
                    .into_any_element(),
                    _ => {
                        let v = crate::prepared::cell(col.kind, raw, &col.settings, &self.data.ctx);
                        match v.fill {
                            Some(f) => empty(
                                div()
                                    .px(space::S)
                                    .h(px(FIELD_VALUE_H))
                                    .flex()
                                    .items_center()
                                    .rounded(px(4.))
                                    .bg(f.color(theme))
                                    .text_color(tuesday_ui::theme::contrast::ink_on(
                                        f.color(theme),
                                    )),
                                &v.text,
                            )
                            .into_any_element(),
                            None => empty(
                                div()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_color(if v.text.is_empty() {
                                        theme.text_muted
                                    } else {
                                        theme.text
                                    }),
                                &v.text,
                            )
                            .into_any_element(),
                        }
                    }
                };
                let editable = tuesday_columns::editable(col.kind) && picker.is_none();
                div()
                    .id(("col-field", pane * 1000 + c))
                    .h(px(FIELD_ROW_H))
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .px(space::S)
                    .rounded(px(4.))
                    .when(editable, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(theme.raised))
                            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                                this.edit_cell(item, c, e.position(), window, cx)
                            }))
                    })
                    .child(
                        div()
                            .w(px(84.))
                            .flex_none()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_color(theme.text_muted)
                            .child(col.title.clone()),
                    )
                    .child(div().flex_1().min_w_0().flex().child(value))
            });
        div()
            .flex()
            .flex_col()
            .pl(px(22.))
            .pr(space::XS)
            .pb(space::S)
            .text_size(text_size::META)
            .children(fields)
    }

    /// A dot in the colour of the item's first status label.
    fn status_dot(&self, item: usize, theme: &Theme) -> gpui::Div {
        let it = &self.data.items[item];
        let columns = self.data.columns_for(it);
        let fill = columns
            .iter()
            .zip(&it.values)
            .find(|(c, _)| c.kind == ColumnKind::Status)
            .and_then(|(c, v)| crate::prepared::cell(c.kind, v, &c.settings, &self.data.ctx).fill);
        div()
            .size(px(8.))
            .flex_none()
            .rounded_full()
            .bg(fill.map_or(theme.empty_label, |f| f.color(theme)))
    }
}
