//! Cells you pick a value for, as GPUI Kit components: a `Select` for one value
//! (status, rating, team) and a multi-select `Combobox` for several (dropdown,
//! people). Used by the board rows, the task panel and the Columns details.
//!
//! The kit's pickers keep state (a search box, a list, focus), about 10 KB and some 30
//! elements each. A host prepares them for the items it is about to draw; they are kept
//! by (item, column) and made again when the cell's value changes (after an edit or a
//! sync). The board, with hundreds of cells on screen, has one only for the cell in use
//! and draws the others with `closed`.

use std::{collections::HashMap, sync::Arc};

use gpui::{
    AnyElement, App, Context, Entity, Focusable as _, Hsla, IntoElement, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use gpui_kit::component::{
    IndexPath, Sizable as _, Size,
    combobox::{Combobox, ComboboxEvent, ComboboxState},
    searchable_list::SearchableListItem,
    searchable_list::SearchableVec,
    select::{Select, SelectEvent, SelectState},
};
use tuesday_columns::{CellValue, ColumnKind, FmtCtx, PersonRef};
use tuesday_core::Id;
use tuesday_ui::theme::{ActiveTheme as _, space};

use crate::prepared::{ColumnView, PreparedBoard, hex};

/// How a picker shows its value when closed.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Look {
    /// Centred, filling a coloured cell, as monday's board does.
    #[default]
    Cell,
    /// Left-aligned; a label is a small tag sized to its text. The task panel's
    /// field rows, where full-width colour blocks would outshout the title.
    Field,
    /// Left-aligned behind a small colour square (the panel's group).
    Dot,
}

/// One choice in a cell's menu.
#[derive(Clone)]
pub struct Choice {
    title: SharedString,
    color: Option<Hsla>,
    detail: Option<SharedString>,
    ix: usize,
    look: Look,
}

impl SearchableListItem for Choice {
    type Value = usize;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &usize {
        &self.ix
    }

    /// A colour swatch for labels, the name, and a note (such as "Team").
    fn render(&self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let muted = cx.theme().text_muted;
        div()
            .flex()
            .items_center()
            .gap(space::S)
            .when_some(self.color, |d, c| {
                d.child(div().size(px(12.)).flex_none().rounded(px(3.)).bg(c))
            })
            .child(self.title.clone())
            .when_some(self.detail.clone(), |d, t| {
                d.child(div().text_color(muted).child(t))
            })
    }

    /// A Select's button shows only the value: centred in a board cell, as monday
    /// does; a tag or a plain value in a panel field.
    fn display_title(&self) -> Option<AnyElement> {
        let text = || {
            div()
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(self.title.clone())
        };
        let row = div().flex_1().min_w_0().flex().items_center();
        Some(match (self.look, self.color) {
            (Look::Cell, _) => row.justify_center().child(text()).into_any_element(),
            (Look::Field, Some(c)) => row
                .child(
                    text()
                        .h(px(22.))
                        .px(px(9.))
                        .flex()
                        .items_center()
                        .rounded(px(4.))
                        .bg(c)
                        .text_color(tuesday_ui::theme::contrast::ink_on(c))
                        .text_size(tuesday_ui::theme::text_size::COLUMN)
                        .font_weight(gpui::FontWeight::MEDIUM),
                )
                .into_any_element(),
            (Look::Dot, Some(c)) => row
                .gap(space::S)
                .child(div().size(px(8.)).flex_none().rounded(px(2.)).bg(c))
                .child(text())
                .into_any_element(),
            _ => row.child(text()).into_any_element(),
        })
    }
}

/// A cell's choices and what each one sets.
pub struct Choices {
    pub items: Vec<Choice>,
    /// For one-value cells: the value each choice sets.
    values: Vec<CellValue>,
    /// For many-value cells: the label id or person each choice stands for.
    refs: Vec<Pick>,
    pub selected: Vec<usize>,
    pub multi: bool,
}

#[derive(Clone)]
enum Pick {
    Label(i64),
    Person(PersonRef),
}

/// Columns edited with a picker.
pub fn is_picker(kind: ColumnKind) -> bool {
    use ColumnKind as K;
    matches!(
        kind,
        K::Status | K::Rating | K::Team | K::Dropdown | K::People | K::Person
    )
}

/// A choice for a menu of our own (a task's group, say).
pub fn choice(title: impl Into<SharedString>, color: Option<Hsla>, ix: usize) -> Choice {
    Choice {
        title: title.into(),
        color,
        detail: None,
        ix,
        look: Look::Cell,
    }
}

impl Choice {
    pub fn look(mut self, look: Look) -> Self {
        self.look = look;
        self
    }
}

/// The choices for a cell of this column.
pub fn choices(column: &ColumnView, current: &CellValue, ctx: &FmtCtx) -> Option<Choices> {
    use ColumnKind as K;
    let kind = column.kind;
    let mut c = Choices {
        items: vec![],
        values: vec![],
        refs: vec![],
        selected: vec![],
        multi: matches!(kind, K::Dropdown | K::People | K::Person),
    };
    match kind {
        K::Rating => {
            let now = match current {
                CellValue::Rating(r) => *r,
                _ => 0,
            };
            for r in 0..=5i64 {
                let title = if r == 0 {
                    "No rating".to_string()
                } else {
                    "★".repeat(r as usize)
                };
                c.items.push(choice(title, None, r as usize));
                c.values.push(if r == 0 {
                    CellValue::Empty
                } else {
                    CellValue::Rating(r)
                });
                if r == now {
                    c.selected.push(r as usize);
                }
            }
        }
        K::Status | K::Dropdown => {
            let mut labels: Vec<_> = column
                .settings
                .labels
                .iter()
                .filter(|l| !l.name.is_empty())
                .collect();
            labels.sort_by_key(|l| l.position);
            for (ix, l) in labels.iter().enumerate() {
                let color = l
                    .color
                    .as_deref()
                    .and_then(hex)
                    .map(|c| gpui::rgb(c).into());
                c.items.push(choice(l.name.clone(), color, ix));
                c.values.push(CellValue::Status(l.id));
                c.refs.push(Pick::Label(l.id));
                let on = match current {
                    CellValue::Status(s) => *s == l.id,
                    CellValue::Dropdown(ids) => ids.contains(&l.id),
                    _ => false,
                };
                if on {
                    c.selected.push(ix);
                }
            }
            if kind == K::Status {
                c.items.push(choice("Clear", None, labels.len()));
                c.values.push(CellValue::Empty);
            }
        }
        K::Team => {
            let mut teams: Vec<(Id, String)> =
                ctx.teams.iter().map(|(id, n)| (*id, n.clone())).collect();
            teams.sort_by_key(|(_, n)| n.to_lowercase());
            let now = match current {
                CellValue::Team(id) => Some(*id),
                _ => None,
            };
            for (ix, (id, n)) in teams.iter().enumerate() {
                c.items.push(choice(n.clone(), None, ix));
                c.values.push(CellValue::Team(*id));
                if Some(*id) == now {
                    c.selected.push(ix);
                }
            }
            c.items.push(choice("Clear", None, teams.len()));
            c.values.push(CellValue::Empty);
        }
        K::People | K::Person => {
            let chosen: Vec<PersonRef> = match current {
                CellValue::People(p) => p.clone(),
                _ => vec![],
            };
            let mut people: Vec<(PersonRef, String, bool)> = ctx
                .users
                .iter()
                .map(|(id, n)| (PersonRef::Person(*id), n.clone(), false))
                .chain(
                    ctx.teams
                        .iter()
                        .map(|(id, n)| (PersonRef::Team(*id), n.clone(), true)),
                )
                .collect();
            // People already chosen first, then by name.
            people.sort_by_key(|(r, n, _)| (!chosen.contains(r), n.to_lowercase()));
            for (ix, (r, n, team)) in people.into_iter().enumerate() {
                let mut ch = choice(n, None, ix);
                if team {
                    ch.detail = Some("Team".into());
                }
                c.items.push(ch);
                if chosen.contains(&r) {
                    c.selected.push(ix);
                }
                c.refs.push(Pick::Person(r));
            }
        }
        _ => return None,
    }
    Some(c)
}

impl Choices {
    /// The value a one-value pick sets.
    fn one(&self, ix: Option<usize>) -> CellValue {
        ix.and_then(|i| self.values.get(i).cloned())
            .unwrap_or(CellValue::Empty)
    }

    /// The value a many-value pick sets.
    fn many(&self, picked: &[usize]) -> CellValue {
        let refs: Vec<&Pick> = picked.iter().filter_map(|i| self.refs.get(*i)).collect();
        if refs.is_empty() {
            return CellValue::Empty;
        }
        if matches!(refs[0], Pick::Label(_)) {
            CellValue::Dropdown(
                refs.iter()
                    .filter_map(|p| match p {
                        Pick::Label(id) => Some(*id),
                        Pick::Person(_) => None,
                    })
                    .collect(),
            )
        } else {
            CellValue::People(
                refs.iter()
                    .filter_map(|p| match p {
                        Pick::Person(r) => Some(r.clone()),
                        Pick::Label(_) => None,
                    })
                    .collect(),
            )
        }
    }
}

/// The kit only filters a menu as you type when its items are a `SearchableVec`;
/// a plain `Vec` shows every item whatever you type.
pub type Items = SearchableVec<Choice>;
pub type OneState = SelectState<Items>;
pub type ManyState = ComboboxState<Items>;

/// A cell's picker: a Select or a Combobox.
#[derive(Clone)]
pub enum PickerState {
    One(Entity<OneState>),
    Many(Entity<ManyState>),
}

impl PickerState {
    fn is_focused(&self, window: &Window, cx: &App) -> bool {
        match self {
            PickerState::One(s) => s.focus_handle(cx).contains_focused(window, cx),
            PickerState::Many(s) => s.focus_handle(cx).contains_focused(window, cx),
        }
    }
}

struct CellPicker {
    state: PickerState,
    current: CellValue,
    _subs: [Subscription; 2],
}

/// Saves a picked value: (host, item, column id, kind, value).
pub type Commit<V> = fn(&mut V, Id, &str, ColumnKind, CellValue, &mut Context<V>);

/// The pickers of the cells a host shows, by (item, column index).
#[derive(Default)]
pub struct CellPickers {
    map: HashMap<(Id, usize), CellPicker>,
    look: Look,
}

impl CellPickers {
    /// Pickers whose closed value looks like `look`.
    pub fn with_look(look: Look) -> Self {
        Self {
            map: HashMap::new(),
            look,
        }
    }

    pub fn clear(&mut self) {
        self.map.clear();
    }

    pub fn get(&self, item: Id, col: usize) -> Option<&PickerState> {
        self.map.get(&(item, col)).map(|p| &p.state)
    }

    /// The cell whose picker is open or focused.
    pub fn active(&self, window: &Window, cx: &App) -> Option<(Id, usize)> {
        self.map
            .iter()
            .find(|(_, p)| p.state.is_focused(window, cx))
            .map(|(k, _)| *k)
    }

    /// Drop every picker except those of `cells` and any that is open or focused.
    pub fn keep_only(&mut self, cells: &[(Id, usize)], window: &Window, cx: &App) {
        self.map
            .retain(|k, p| cells.contains(k) || p.state.is_focused(window, cx));
    }

    /// Make (or refresh) the pickers for these items' cells, before drawing them.
    /// `only`: just these cells (item, column index), not every one.
    pub fn prepare<V: 'static>(
        &mut self,
        data: &PreparedBoard,
        items: &[usize],
        only: Option<&[(Id, usize)]>,
        window: &mut Window,
        cx: &mut Context<V>,
        commit: Commit<V>,
    ) {
        for &item in items {
            let it = &data.items[item];
            for (c, col) in data.columns_for(it).iter().enumerate() {
                if !is_picker(col.kind) || only.is_some_and(|o| !o.contains(&(it.id, c))) {
                    continue;
                }
                let current = &it.values[c];
                if self
                    .map
                    .get(&(it.id, c))
                    .is_some_and(|p| &p.current == current)
                {
                    continue;
                }
                let Some(mut ch) = choices(col, current, &data.ctx) else {
                    continue;
                };
                for c in &mut ch.items {
                    c.look = self.look;
                }
                let (id, kind, column) = (it.id, col.kind, col.id.to_string());
                let was = current.clone();
                let ch = Arc::new(ch);
                let (state, subs) = if ch.multi {
                    let selected = ch.selected.iter().map(|i| IndexPath::new(*i)).collect();
                    let items = ch.items.clone();
                    let state = cx.new(|cx| {
                        ComboboxState::new(SearchableVec::new(items), selected, window, cx)
                            .multiple(true)
                            .searchable(true)
                    });
                    let ch2 = ch.clone();
                    let events =
                        cx.subscribe(&state, move |host, _, e: &ComboboxEvent<Items>, cx| {
                            // Saved once, when the menu closes.
                            if let ComboboxEvent::Confirm(picked) = e {
                                let value = ch2.many(picked);
                                if value != was {
                                    commit(host, id, &column, kind, value, cx);
                                }
                            }
                        });
                    let changes = cx.observe(&state, |_, _, cx| cx.notify());
                    (PickerState::Many(state), [events, changes])
                } else {
                    let selected = ch.selected.first().map(|i| IndexPath::new(*i));
                    let items = ch.items.clone();
                    let state = cx.new(|cx| {
                        SelectState::new(SearchableVec::new(items), selected, window, cx)
                            .searchable(true)
                    });
                    let ch2 = ch.clone();
                    let events =
                        cx.subscribe(&state, move |host, _, e: &SelectEvent<Items>, cx| {
                            let SelectEvent::Confirm(picked) = e;
                            let value = ch2.one(*picked);
                            if value != was {
                                commit(host, id, &column, kind, value, cx);
                            }
                        });
                    let changes = cx.observe(&state, |_, _, cx| cx.notify());
                    (PickerState::One(state), [events, changes])
                };
                self.map.insert(
                    (it.id, c),
                    CellPicker {
                        state,
                        current: current.clone(),
                        _subs: subs,
                    },
                );
            }
        }
    }
}

/// The picker drawn in a board cell or a panel field. `trigger` draws a Combobox
/// cell's content (avatars, labels); a Select shows its value itself, in
/// `text_color`. `size` is the kit's size, `height` the room the row gives it.
pub fn element(
    state: &PickerState,
    text_color: Hsla,
    size: Size,
    height: gpui::Pixels,
    look: Look,
    empty: &'static str,
    trigger: impl Fn(&mut Window, &mut App) -> AnyElement + 'static,
) -> AnyElement {
    let centred = look == Look::Cell;
    match state {
        PickerState::One(s) => Select::new(s)
            .with_size(size)
            .appearance(false)
            // An empty cell stays empty, as on monday; a panel field says what
            // you can do with it.
            .placeholder(empty)
            // No arrow of the kit's own: a field row opens from anywhere on it, and a
            // board cell draws its arrow only under the mouse (`hover_caret`).
            .icon(gpui_kit::component::Icon::empty())
            .when(!centred, |d| {
                // Same text and middle line as the panel's plain values.
                d.text_size(tuesday_ui::theme::text_size::BODY)
            })
            // The kit's empty icon still takes 12 px and a 4 px gap on the right.
            .when(centred, |d| d.pl(px(14.)).pr_0())
            .search_placeholder("Search")
            .menu_width(px(220.))
            .w_full()
            // `h_full` would shrink to the text and stick to the top, because the kit's
            // wrapper has no height of its own.
            .h(height)
            .py_0()
            .text_color(text_color)
            .into_any_element(),
        PickerState::Many(s) => Combobox::new(s)
            .with_size(size)
            .appearance(false)
            .icon(gpui_kit::component::Icon::empty())
            .search_placeholder("Search")
            .menu_width(px(240.))
            .w_full()
            .h(height)
            .py_0()
            // The kit leaves a 4 px gap for the icon a drawn trigger doesn't have.
            .when(centred, |d| d.pl(px(10.)).pr(px(6.)))
            .render_trigger(move |_, window, cx| {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .when(centred, |d| d.justify_center())
                    .overflow_hidden()
                    .child(trigger(window, cx))
            })
            .into_any_element(),
    }
}

/// A board cell that has no picker yet, drawn exactly as its closed picker would be, so
/// nothing moves when the picker takes its place. Home-made because the kit's Select
/// and Combobox can't be drawn without their state.
pub fn closed(kind: ColumnKind, content: AnyElement, text_color: Hsla) -> gpui::Div {
    let one = matches!(
        kind,
        ColumnKind::Status | ColumnKind::Rating | ColumnKind::Team
    );
    div()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        // The padding `element` gives each kind, and the kit's 1 px border.
        .px(px(if one { 17. } else { 11. }))
        .text_sm()
        .text_color(text_color)
        .child(div().min_w_0().overflow_hidden().child(content))
}

/// The group name a board cell with a picker takes, for `hover_caret`.
pub const CELL_GROUP: &str = "picker-cell";

/// The menu arrow of a board cell, shown only while the mouse is over the cell:
/// a thousand arrows on a board are noise, and one under the mouse says "opens".
/// Draws over the picker without taking its clicks.
pub fn hover_caret(color: Hsla) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .bottom_0()
        .right(px(8.))
        .flex()
        .items_center()
        .invisible()
        .group_hover(CELL_GROUP, |s| s.visible())
        .child(
            gpui_kit::component::Icon::new(gpui_kit::component::IconName::ChevronDown)
                .size(px(14.))
                .text_color(color),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_value_picks_make_the_right_values() {
        let c = Choices {
            items: vec![],
            values: vec![],
            refs: vec![Pick::Label(3), Pick::Label(5)],
            selected: vec![],
            multi: true,
        };
        assert_eq!(c.many(&[1, 0]), CellValue::Dropdown(vec![5, 3]));
        assert_eq!(c.many(&[]), CellValue::Empty);
        let p = Choices {
            refs: vec![
                Pick::Person(PersonRef::Person(1)),
                Pick::Person(PersonRef::Team(2)),
            ],
            ..c
        };
        assert_eq!(
            p.many(&[0, 1]),
            CellValue::People(vec![PersonRef::Person(1), PersonRef::Team(2)])
        );
    }
}
