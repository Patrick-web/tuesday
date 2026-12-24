//! Picking several tasks and changing them together, as on monday.com.
//!
//! Every task and subtask row has a checkbox at its left (shown on hover, and on
//! every row once something is checked). A group's header box checks all its tasks,
//! a subtask header's box all that task's subtasks; Shift-click checks a range and
//! `x` checks the row you're on. While anything is checked a bar floats at the
//! bottom: set a field on all of them, move them to a group, archive them, or clear.
//!
//! Field changes go through the outbox, which sends 20 tasks per monday call; moves
//! and archives are sent 20 per call too (see `monday_api::queries`).

use std::rc::Rc;

use gpui::{Context, ElementId, SharedString, Window, div, prelude::*, px};
use gpui_kit::component::{
    Icon, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
};
use tuesday_columns::CellValue;
use tuesday_core::Id;
use tuesday_ui::{
    Theme,
    theme::{space, text_size},
};

use super::{BoardEvent, BoardView, Row};
use crate::editors;

/// How much of a set is checked, for a header's box.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Checked {
    None,
    Some,
    All,
}

pub fn checked_state(checked: &std::collections::BTreeSet<Id>, ids: &[Id]) -> Checked {
    let n = ids.iter().filter(|i| checked.contains(i)).count();
    match n {
        0 => Checked::None,
        n if n == ids.len() => Checked::All,
        _ => Checked::Some,
    }
}

impl BoardView {
    /// A row's checkbox. Hidden until the row is hovered, unless something is checked.
    pub(super) fn row_check(&self, id: Id, ix: usize, row_group: SharedString) -> gpui::Div {
        let on = self.checked.contains(&id);
        let any = !self.checked.is_empty();
        let me = self.me.clone();
        div()
            .flex_none()
            .flex()
            .items_center()
            .when(!any, |d| {
                d.invisible().group_hover(row_group, |s| s.visible())
            })
            // A click on the box is the box's, not the row's.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Checkbox::new(("check", ix))
                    .checked(on)
                    .on_click(move |_, window, cx| {
                        let shift = window.modifiers().shift;
                        me.update(cx, |b, cx| b.toggle_check(id, shift, cx)).ok();
                    }),
            )
    }

    /// A header's box: checks or clears every task in `ids`.
    pub(super) fn header_check(&self, id: impl Into<ElementId>, ids: Vec<Id>) -> gpui::Div {
        let state = checked_state(&self.checked, &ids);
        let me = self.me.clone();
        let ids = Rc::new(ids);
        div()
            .flex_none()
            .flex()
            .items_center()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                Checkbox::new(id)
                    .checked(state == Checked::All)
                    .indeterminate(state == Checked::Some)
                    .tooltip(if state == Checked::All {
                        "Clear these"
                    } else {
                        "Select all of these"
                    })
                    .on_click(move |_, _, cx| {
                        let ids = ids.clone();
                        me.update(cx, |b, cx| b.check_all(&ids, state != Checked::All, cx))
                            .ok();
                    }),
            )
    }

    /// The tasks of a group, for its header's box.
    pub(super) fn group_ids(&self, gi: usize) -> Vec<Id> {
        self.data.groups[gi]
            .items
            .iter()
            .map(|&i| self.data.items[i].id)
            .collect()
    }

    /// The subtasks under the task drawn just above row `ix` (a subtask header).
    pub(super) fn subtask_ids_above(&self, ix: usize) -> Vec<Id> {
        let parent = ix.checked_sub(1).and_then(|p| match self.rows.get(p) {
            Some(Row::Item { item, .. }) => Some(self.data.items[*item].id),
            _ => None,
        });
        parent
            .and_then(|p| self.data.children.get(&p))
            .map(|kids| kids.iter().map(|&i| self.data.items[i].id).collect())
            .unwrap_or_default()
    }

    /// Check or clear one task. Shift checks every task row between the last one
    /// checked and this one.
    pub(super) fn toggle_check(&mut self, id: Id, shift: bool, cx: &mut Context<Self>) {
        if shift && let Some(from) = self.last_checked {
            let pos = |want: Id, rows: &[Row]| {
                rows.iter().position(|r| {
                    matches!(r, Row::Item { item, .. } | Row::Subitem { item, .. }
                        if self.data.items[*item].id == want)
                })
            };
            if let (Some(a), Some(b)) = (pos(from, &self.rows), pos(id, &self.rows)) {
                let (a, b) = (a.min(b), a.max(b));
                for r in &self.rows[a..=b] {
                    if let Row::Item { item, .. } | Row::Subitem { item, .. } = r {
                        self.checked.insert(self.data.items[*item].id);
                    }
                }
                self.last_checked = Some(id);
                cx.notify();
                return;
            }
        }
        if !self.checked.remove(&id) {
            self.checked.insert(id);
            self.last_checked = Some(id);
        }
        cx.notify();
    }

    pub(super) fn check_all(&mut self, ids: &[Id], on: bool, cx: &mut Context<Self>) {
        for id in ids {
            if on {
                self.checked.insert(*id);
            } else {
                self.checked.remove(id);
            }
        }
        cx.notify();
    }

    /// `x`: check or clear the row you're on.
    pub(super) fn check_current(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.toggle_check(id, false, cx);
        }
    }

    pub(super) fn clear_checked(&mut self, cx: &mut Context<Self>) {
        self.checked.clear();
        self.last_checked = None;
        cx.notify();
    }

    /// Checked tasks still on the board, split into tasks and subtasks.
    fn checked_split(&self) -> (Vec<Id>, Vec<Id>) {
        let mut tasks = vec![];
        let mut subs = vec![];
        for id in &self.checked {
            if let Some(&i) = self.data.by_id.get(id) {
                if self.data.items[i].parent.is_some() {
                    subs.push(*id);
                } else {
                    tasks.push(*id);
                }
            }
        }
        (tasks, subs)
    }

    /// Set a field on every checked task: pick the column, then the value.
    fn bulk_set_field(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tasks, subs) = self.checked_split();
        // (subtask column?, column index)
        let mut options: Vec<(bool, usize)> = vec![];
        let mut items = vec![];
        for (sub, ids, columns) in [
            (false, &tasks, &self.data.columns),
            (true, &subs, &self.data.sub_columns),
        ] {
            if ids.is_empty() {
                continue;
            }
            for (ci, col) in columns.iter().enumerate() {
                if crate::cell_pickers::is_picker(col.kind) {
                    options.push((sub, ci));
                    let label = if sub && !tasks.is_empty() {
                        format!("{} (subtasks)", col.title)
                    } else {
                        col.title.to_string()
                    };
                    items.push(editors::ChoiceItem::new(label));
                }
            }
        }
        if options.is_empty() {
            return;
        }
        let at = self.bulk_menu_point(window);
        self.editor = Some(editors::open_choice(
            items,
            "Set which field?",
            at,
            window,
            cx,
            move |this: &mut Self, chosen, window, cx| {
                this.editor = None;
                match chosen.and_then(|i| options.get(i).copied()) {
                    Some((sub, ci)) => this.bulk_pick_value(sub, ci, window, cx),
                    None => this.refocus = true,
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn bulk_pick_value(
        &mut self,
        sub: bool,
        ci: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let column = if sub {
            self.data.sub_columns[ci].clone()
        } else {
            self.data.columns[ci].clone()
        };
        let Some(choices) =
            crate::cell_pickers::choices(&column, &CellValue::Empty, &self.data.ctx)
        else {
            return;
        };
        let items = choices
            .labels()
            .into_iter()
            .map(|(label, color)| editors::ChoiceItem { label, color })
            .collect();
        let (tasks, subs) = self.checked_split();
        let ids = if sub { subs } else { tasks };
        let at = self.bulk_menu_point(window);
        let placeholder = format!("Set {} on {} to…", column.title, plural(ids.len()));
        self.editor = Some(editors::open_choice(
            items,
            &placeholder,
            at,
            window,
            cx,
            move |this: &mut Self, chosen, _, cx| {
                this.editor = None;
                this.refocus = true;
                if let Some(i) = chosen {
                    cx.emit(BoardEvent::EditMany {
                        items: ids.clone(),
                        column: column.id.to_string(),
                        kind: column.kind,
                        value: choices.set_to(i),
                    });
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// Move the checked tasks (not subtasks) to a group.
    fn bulk_move(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (tasks, _) = self.checked_split();
        if tasks.is_empty() {
            return;
        }
        let groups: Vec<(String, SharedString, gpui::Hsla)> = self
            .data
            .groups
            .iter()
            .map(|g| (g.id.to_string(), g.title.clone(), gpui::rgb(g.color).into()))
            .collect();
        let items = groups
            .iter()
            .map(|(_, t, c)| editors::ChoiceItem {
                label: t.clone(),
                color: Some(*c),
            })
            .collect();
        let at = self.bulk_menu_point(window);
        self.editor = Some(editors::open_choice(
            items,
            &format!("Move {} to…", plural(tasks.len())),
            at,
            window,
            cx,
            move |this: &mut Self, chosen, _, cx| {
                this.editor = None;
                this.refocus = true;
                if let Some(i) = chosen {
                    cx.emit(BoardEvent::MoveMany {
                        items: tasks.clone(),
                        group: groups[i].0.clone(),
                    });
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    /// Archive every checked task, after asking.
    fn bulk_archive(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mut ids, subs) = self.checked_split();
        ids.extend(subs);
        if ids.is_empty() {
            return;
        }
        let me = self.me.clone();
        let n = ids.len();
        let ids = Rc::new(ids);
        window.open_alert_dialog(cx, move |alert, _, _| {
            let (me, ids) = (me.clone(), ids.clone());
            alert
                .confirm()
                .title(format!("Archive {}?", plural(n)))
                .description("They can be restored from the board's archive on monday.com.")
                .ok_text("Archive")
                .on_ok(move |_, _, cx| {
                    let ids = ids.clone();
                    me.update(cx, |b, cx| {
                        cx.emit(BoardEvent::ArchiveMany((*ids).clone()));
                        b.clear_checked(cx);
                    })
                    .ok();
                    true
                })
        });
    }

    /// Menus from the bar open just above it, in the middle.
    fn bulk_menu_point(&self, window: &Window) -> gpui::Point<gpui::Pixels> {
        let size = window.viewport_size();
        gpui::point(size.width / 2. - px(130.), size.height - px(420.))
    }

    /// The bar along the bottom while tasks are checked.
    pub(super) fn bulk_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let n = self.checked.len();
        if n == 0 {
            return None;
        }
        let (tasks, _) = self.checked_split();
        let bar = div()
            .flex()
            .items_center()
            .gap(space::S)
            .pl(space::M)
            .pr(space::S)
            .py(space::S)
            .rounded(px(10.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border_strong)
            .shadow_lg()
            .text_size(text_size::CELL)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .pr(space::M)
                    .mr(space::XS)
                    .border_r_1()
                    .border_color(theme.border)
                    .child(
                        div()
                            .min_w(px(22.))
                            .h(px(22.))
                            .px(space::XS)
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(11.))
                            .bg(theme.accent)
                            .text_color(theme.on_fill)
                            .text_size(text_size::META)
                            .child(SharedString::from(n.to_string())),
                    )
                    .child("selected"),
            )
            .child(
                Button::new("bulk-set")
                    .ghost()
                    .small()
                    .icon(Icon::empty().path("tuesday/pencil.svg"))
                    .label("Set a field")
                    .on_click(cx.listener(|b, _, window, cx| b.bulk_set_field(window, cx))),
            )
            .when(!tasks.is_empty(), |d| {
                d.child(
                    Button::new("bulk-move")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::ArrowRight))
                        .label("Move to group")
                        .on_click(cx.listener(|b, _, window, cx| b.bulk_move(window, cx))),
                )
            })
            .child(
                Button::new("bulk-archive")
                    .ghost()
                    .small()
                    .icon(Icon::empty().path("tuesday/archive.svg"))
                    .label("Archive")
                    .on_click(cx.listener(|b, _, window, cx| b.bulk_archive(window, cx))),
            )
            .child(
                Button::new("bulk-clear")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::Close))
                    .tooltip("Clear the selection")
                    .on_click(cx.listener(|b, _, _, cx| b.clear_checked(cx))),
            );
        Some(
            div()
                .absolute()
                .bottom(space::XL)
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .child(bar),
        )
    }
}

/// "1 task", "12 tasks".
pub fn plural(n: usize) -> String {
    if n == 1 {
        "1 task".into()
    } else {
        format!("{n} tasks")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_box_shows_none_some_or_all() {
        let checked: std::collections::BTreeSet<Id> = [1, 2].into();
        assert_eq!(checked_state(&checked, &[3, 4]), Checked::None);
        assert_eq!(checked_state(&checked, &[1, 3]), Checked::Some);
        assert_eq!(checked_state(&checked, &[1, 2]), Checked::All);
        assert_eq!(plural(1), "1 task");
        assert_eq!(plural(3), "3 tasks");
    }
}
