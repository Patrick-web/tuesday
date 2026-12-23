//! Single-choice cells (status, rating, team) as GPUI Kit Selects: the cell shows its
//! value with a chevron, and a click opens the kit's searchable menu.
//!
//! A Select keeps state, so each visible cell needs one. They are made for the rows
//! on screen just before those rows are drawn, kept by (item, column), and remade
//! when the cell's value changes (after an edit or a sync).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, Context, Entity, Hsla, IntoElement, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use gpui_kit::component::{
    IndexPath,
    searchable_list::SearchableListItem,
    select::{SelectEvent, SelectState},
};
use tuesday_columns::{CellValue, ColumnKind};
use tuesday_core::Id;
use tuesday_ui::theme::{ActiveTheme as _, space};

use super::BoardView;
use crate::editors::{self, EditorDone};

/// One choice in a cell's menu.
#[derive(Clone)]
pub struct Choice {
    title: SharedString,
    color: Option<Hsla>,
    ix: usize,
}

impl SearchableListItem for Choice {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &usize {
        &self.ix
    }

    /// The menu row: a colour swatch for labels, then the name.
    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .flex()
            .items_center()
            .gap(space::S)
            .when_some(self.color, |d, c| {
                d.child(div().size(px(12.)).flex_none().rounded(px(3.)).bg(c))
            })
            .child(self.title.clone())
    }

    /// The cell itself shows only the value, centred, as monday does.
    fn display_title(&self) -> Option<AnyElement> {
        Some(
            div()
                .flex_1()
                .flex()
                .justify_center()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(self.title.clone())
                .into_any_element(),
        )
    }
}

pub type CellSelectState = SelectState<Vec<Choice>>;

/// A cell's Select, the value it was made for, and what each choice sets.
pub struct CellSelect {
    pub state: Entity<CellSelectState>,
    current: CellValue,
    _events: Subscription,
    /// Redraw the board when the Select opens or closes (its cell's outline).
    _changes: Subscription,
}

/// Columns drawn as Selects: one value each.
pub fn is_select(kind: ColumnKind) -> bool {
    matches!(
        kind,
        ColumnKind::Status | ColumnKind::Rating | ColumnKind::Team
    )
}

impl BoardView {
    /// Make (or refresh) the Selects for the items in these rows, before drawing them.
    pub(super) fn prepare_selects(
        &mut self,
        items: &[usize],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Kept small: a few screens of cells.
        if self.selects.len() > 800 {
            self.selects.clear();
        }
        let data = self.data.clone();
        for &item in items {
            let it = &data.items[item];
            for (c, col) in data.columns_for(it).iter().enumerate() {
                if !is_select(col.kind) {
                    continue;
                }
                let current = &it.values[c];
                if self
                    .selects
                    .get(&(it.id, c))
                    .is_some_and(|s| &s.current == current)
                {
                    continue;
                }
                let (items, values) = if col.kind == ColumnKind::Team {
                    editors::team_items(&data.ctx, current)
                } else {
                    editors::label_items(col.kind, col, current)
                };
                let choices: Vec<Choice> = items
                    .iter()
                    .enumerate()
                    .map(|(ix, p)| Choice {
                        title: p.label.clone(),
                        color: p.color,
                        ix,
                    })
                    .collect();
                let selected = items.iter().position(|p| p.selected).map(IndexPath::new);
                let state =
                    cx.new(|cx| SelectState::new(choices, selected, window, cx).searchable(true));
                let (id, kind, column) = (it.id, col.kind, col.id.to_string());
                let events =
                    cx.subscribe(&state, move |this, _, e: &SelectEvent<Vec<Choice>>, cx| {
                        let SelectEvent::Confirm(choice) = e;
                        let value = choice
                            .and_then(|ix| values.get(ix).cloned())
                            .unwrap_or(CellValue::Empty);
                        this.selected = Some(id);
                        this.editor_done(id, &column, kind, EditorDone::Commit(value), cx);
                    });
                let changes = cx.observe(&state, |_, _, cx| cx.notify());
                self.selects.insert(
                    (it.id, c),
                    CellSelect {
                        state,
                        current: current.clone(),
                        _events: events,
                        _changes: changes,
                    },
                );
            }
        }
    }

    /// The Select for a cell, if it was prepared.
    pub(super) fn cell_select(&self, item: Id, col: usize) -> Option<&Entity<CellSelectState>> {
        self.selects.get(&(item, col)).map(|s| &s.state)
    }
}

/// Cell Selects by (item, column index).
pub type Selects = HashMap<(Id, usize), CellSelect>;

/// Text colour for a Select's value: white on a label colour, else the body text.
pub fn value_color(filled: bool, cx: &App) -> Hsla {
    let theme = cx.theme();
    if filled { theme.on_fill } else { theme.text }
}
