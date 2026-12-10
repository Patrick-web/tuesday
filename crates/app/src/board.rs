//! The board table: one `uniform_list` of group, task and subitem rows, 36 px each.
//! The Name column stays pinned; the other columns scroll sideways together.

use std::{collections::HashSet, ops::Range, rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, ClickEvent, Context, EventEmitter, FontWeight, Hsla, InteractiveElement,
    IntoElement, Pixels, Point, ScrollEvent, SharedString, UniformListScrollHandle, Window, div,
    prelude::*, px, rgb, uniform_list,
};
use tuesday_columns::{CellValue, ColumnKind};
use tuesday_core::Id;
use tuesday_store::Store;
use tuesday_ui::theme::{ActiveTheme, Theme, space, text_size};

use crate::{
    editors::{self, EditorDone, OpenEditor},
    prepared::{CellView, ColumnView, NAME_WIDTH, PreparedBoard},
};

/// What the board asks the window to do.
#[derive(Debug, Clone)]
pub enum BoardEvent {
    OpenTask(Id),
    /// Add a task at the top of a group.
    Create {
        group: String,
        name: String,
    },
    /// Save an edit. `close`: the editor is done.
    Edit {
        item: Id,
        column: String,
        kind: ColumnKind,
        value: CellValue,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Group(usize),
    /// Column titles under a group.
    Header(usize),
    Item {
        group: usize,
        item: usize,
    },
    /// Column titles of the subitems board, under an opened task.
    SubHeader {
        group: usize,
    },
    Subitem {
        group: usize,
        item: usize,
    },
    /// "+ Add task" under a group's tasks.
    AddItem(usize),
}

pub type FirstFrame = Box<dyn FnOnce(&mut Window, &mut App)>;

pub struct BoardView {
    pub data: Arc<PreparedBoard>,
    store: Arc<Store>,
    collapsed: Vec<bool>,
    expanded: HashSet<Id>,
    rows: Rc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    scroll_x: f32,
    /// Called once, when the first frame with tasks is drawn (startup timing).
    pub on_first_frame: Option<FirstFrame>,
    pub selected: Option<Id>,
    editor: Option<OpenEditor>,
}

impl EventEmitter<BoardEvent> for BoardView {}

impl BoardView {
    pub fn new(data: Arc<PreparedBoard>, store: Arc<Store>) -> Self {
        let collapsed = data.groups.iter().map(|g| g.collapsed).collect();
        let mut this = Self {
            data,
            store,
            collapsed,
            expanded: HashSet::new(),
            rows: Rc::default(),
            scroll: UniformListScrollHandle::new(),
            scroll_x: 0.0,
            on_first_frame: None,
            selected: None,
            editor: None,
        };
        this.rebuild_rows();
        this
    }

    /// New data for the same board (after a sync): keeps collapse, opened tasks and scroll.
    pub fn replace(&mut self, data: Arc<PreparedBoard>, cx: &mut Context<Self>) {
        let was: std::collections::HashMap<SharedString, bool> = self
            .data
            .groups
            .iter()
            .zip(&self.collapsed)
            .map(|(g, c)| (g.id.clone(), *c))
            .collect();
        self.collapsed = data
            .groups
            .iter()
            .map(|g| was.get(&g.id).copied().unwrap_or(g.collapsed))
            .collect();
        self.data = data;
        self.rebuild_rows();
        cx.notify();
    }

    pub fn task_count(&self) -> usize {
        self.data.groups.iter().map(|g| g.items.len()).sum()
    }

    fn rebuild_rows(&mut self) {
        let d = &self.data;
        let mut rows = Vec::with_capacity(d.items.len() + d.groups.len() * 2);
        for (gi, g) in d.groups.iter().enumerate() {
            rows.push(Row::Group(gi));
            if self.collapsed[gi] {
                continue;
            }
            rows.push(Row::Header(gi));
            for &item in &g.items {
                rows.push(Row::Item { group: gi, item });
                let id = d.items[item].id;
                if self.expanded.contains(&id)
                    && let Some(kids) = d.children.get(&id)
                {
                    rows.push(Row::SubHeader { group: gi });
                    rows.extend(kids.iter().map(|&k| Row::Subitem { group: gi, item: k }));
                }
            }
            rows.push(Row::AddItem(gi));
        }
        self.rows = Rc::new(rows);
    }

    fn toggle_group(&mut self, gi: usize, cx: &mut Context<Self>) {
        self.collapsed[gi] = !self.collapsed[gi];
        let (store, board, group, collapsed) = (
            self.store.clone(),
            self.data.board.id,
            self.data.groups[gi].id.to_string(),
            self.collapsed[gi],
        );
        cx.background_spawn(async move {
            if let Err(e) = store.set_group_collapsed(board, &group, collapsed) {
                log::warn!("could not save collapsed group: {e:#}");
            }
        })
        .detach();
        self.rebuild_rows();
        cx.notify();
    }

    fn toggle_subitems(&mut self, id: Id, cx: &mut Context<Self>) {
        if !self.expanded.remove(&id) {
            self.expanded.insert(id);
        }
        self.rebuild_rows();
        cx.notify();
    }

    /// The task `delta` rows after `item` among visible task and subitem rows.
    pub fn neighbor(&self, item: Id, delta: isize) -> Option<Id> {
        let ids: Vec<Id> = self
            .rows
            .iter()
            .filter_map(|r| match r {
                Row::Item { item, .. } | Row::Subitem { item, .. } => {
                    Some(self.data.items[*item].id)
                }
                _ => None,
            })
            .collect();
        let pos = ids.iter().position(|i| *i == item)? as isize + delta;
        usize::try_from(pos).ok().and_then(|p| ids.get(p).copied())
    }

    /// Show an edit at once.
    pub fn patch(&mut self, item: Id, column: &str, value: &CellValue, cx: &mut Context<Self>) {
        Arc::make_mut(&mut self.data).patch(item, column, value);
        cx.notify();
    }

    fn edit_cell(
        &mut self,
        item: usize,
        col: usize,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let data = self.data.clone();
        let it = &data.items[item];
        self.selected = Some(it.id);
        let column = &data.columns_for(it)[col];
        let (id, kind, column_id) = (it.id, column.kind, column.id.to_string());
        if kind == ColumnKind::Checkbox {
            let on = matches!(it.values[col], CellValue::Checkbox(true));
            cx.emit(BoardEvent::Edit {
                item: id,
                column: column_id,
                kind,
                value: CellValue::Checkbox(!on),
            });
            return;
        }
        self.editor = editors::open(
            id,
            column,
            &it.values[col],
            &data.ctx,
            position,
            window,
            cx,
            move |this: &mut Self, done, _, cx| this.editor_done(id, &column_id, kind, done, cx),
        );
        cx.notify();
    }

    fn editor_done(
        &mut self,
        item: Id,
        column: &str,
        kind: ColumnKind,
        done: EditorDone,
        cx: &mut Context<Self>,
    ) {
        let (value, close) = match done {
            EditorDone::Commit(v) => (Some(v), true),
            EditorDone::Update(v) => (Some(v), false),
            EditorDone::Cancel => (None, true),
        };
        if let Some(value) = value {
            cx.emit(BoardEvent::Edit {
                item,
                column: column.to_string(),
                kind,
                value,
            });
        }
        if close {
            self.editor = None;
        }
        cx.notify();
    }

    fn columns_width(&self) -> f32 {
        self.data.columns.iter().map(|c| c.width).sum()
    }

    fn on_scroll(&mut self, e: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let d = e.delta.pixel_delta(px(20.));
        if d.x.abs() <= d.y.abs() {
            return;
        }
        let visible = f32::from(window.viewport_size().width)
            - f32::from(cx.theme().sidebar_width)
            - NAME_WIDTH;
        let max = (self.columns_width() - visible + 40.0).max(0.0);
        let x = (self.scroll_x - f32::from(d.x)).clamp(0.0, max);
        if x != self.scroll_x {
            self.scroll_x = x;
            cx.notify();
        }
    }

    fn render_rows(
        &mut self,
        range: Range<usize>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = cx.theme().clone();
        let rows = self.rows.clone();
        range
            .map(|ix| match rows[ix] {
                Row::Group(gi) => self.group_row(ix, gi, &theme, cx),
                Row::Header(gi) => self.header_row(ix, gi, &self.data.columns, false, &theme),
                Row::SubHeader { group } => {
                    self.header_row(ix, group, &self.data.sub_columns, true, &theme)
                }
                Row::Item { group, item } => self.item_row(ix, group, item, false, &theme, cx),
                Row::Subitem { group, item } => self.item_row(ix, group, item, true, &theme, cx),
                Row::AddItem(gi) => self.add_row(ix, gi, &theme, cx),
            })
            .collect()
    }

    fn group_row(&self, ix: usize, gi: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let g = &self.data.groups[gi];
        let collapsed = self.collapsed[gi];
        let color: Hsla = rgb(g.color).into();
        div()
            .id(("row", ix))
            .h(theme.row_height)
            .w_full()
            .flex()
            .items_end()
            .gap(space::M)
            .px(space::M)
            .pb(space::XS)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.toggle_group(gi, cx)))
            .child(
                div()
                    .w(px(14.))
                    .text_color(color)
                    .child(if collapsed { "▸" } else { "▾" }),
            )
            .child(
                div()
                    .text_size(text_size::HEADER)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(color)
                    .whitespace_nowrap()
                    .child(g.title.clone()),
            )
            .child(
                div()
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .whitespace_nowrap()
                    .child(SharedString::from(match g.items.len() {
                        1 => "1 task".to_string(),
                        n => format!("{n} tasks"),
                    })),
            )
            .into_any_element()
    }

    fn header_row(
        &self,
        ix: usize,
        gi: usize,
        columns: &[ColumnView],
        sub: bool,
        theme: &Theme,
    ) -> AnyElement {
        let color: Hsla = rgb(self.data.groups[gi].color).into();
        let indent = if sub { px(36.) } else { px(0.) };
        let cells = columns.iter().map(|c| {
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
            .text_size(text_size::META)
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
                    .pl(indent)
                    .child(div().w(px(6.)).h_full().bg(color).rounded_tl(px(4.)))
                    .child(
                        div()
                            .pl(space::L)
                            .child(if sub { "Subitem" } else { "Task" }),
                    ),
            )
            .child(self.scrolling(cells))
            .into_any_element()
    }

    fn item_row(
        &self,
        ix: usize,
        gi: usize,
        item: usize,
        sub: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let it = &self.data.items[item];
        let color: Hsla = rgb(self.data.groups[gi].color).into();
        let columns = if sub {
            &self.data.sub_columns
        } else {
            &self.data.columns
        };
        let kids = (!sub)
            .then(|| self.data.children.get(&it.id).map(Vec::len))
            .flatten()
            .unwrap_or(0);
        let open = self.expanded.contains(&it.id);
        let id = it.id;

        let mut name = div()
            .id(("name", ix))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(space::S)
            .px(space::L)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = Some(id);
                cx.emit(BoardEvent::OpenTask(id));
                cx.notify();
            }))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .font_weight(FontWeight::MEDIUM)
                    .child(it.name.clone()),
            );
        if kids > 0 {
            name =
                name.child(
                    div()
                        .id(("subitems", ix))
                        .flex_none()
                        .px(space::S)
                        .rounded(px(4.))
                        .text_size(text_size::META)
                        .text_color(if open { theme.accent } else { theme.text_muted })
                        .bg(theme.raised)
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.text))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.toggle_subitems(id, cx)
                        }))
                        .child(SharedString::from(format!(
                            "{} {kids}",
                            if open { "▾" } else { "▸" }
                        ))),
                );
        }

        let cells: Vec<_> = columns
            .iter()
            .zip(&it.cells)
            .enumerate()
            .map(|(c, (col, v))| {
                let editable = tuesday_columns::editable(col.kind);
                cell(col.width, v, theme)
                    .id(("cell", ix * 1024 + c))
                    .when(editable, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.border_color(theme.accent))
                            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                                this.edit_cell(item, c, e.position(), window, cx)
                            }))
                    })
            })
            .collect();
        let selected = self.selected == Some(id);
        div()
            .id(("row", ix))
            .h(theme.row_height)
            .w_full()
            .flex()
            .text_size(text_size::CELL)
            .border_b_1()
            .border_color(theme.border)
            .bg(if selected {
                theme.raised
            } else {
                theme.surface
            })
            .hover(|s| s.bg(theme.raised))
            .child(
                div()
                    .w(px(NAME_WIDTH))
                    .flex_none()
                    .h_full()
                    .flex()
                    .pl(if sub { px(36.) } else { px(0.) })
                    .child(div().w(px(6.)).h_full().flex_none().bg(color))
                    .child(name),
            )
            .child(self.scrolling(cells))
            .into_any_element()
    }

    fn add_row(&self, ix: usize, gi: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let color: Hsla = rgb(self.data.groups[gi].color).into();
        let group = self.data.groups[gi].id.to_string();
        div()
            .id(("row", ix))
            .h(theme.row_height)
            .w_full()
            .flex()
            .text_size(text_size::CELL)
            .text_color(theme.text_muted)
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .w(px(6.))
                    .h_full()
                    .bg(color.opacity(0.5))
                    .rounded_bl(px(4.)),
            )
            .child(
                div()
                    .id(("add", ix))
                    .px(space::L)
                    .h_full()
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme.text))
                    .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                        let group = group.clone();
                        this.editor = Some(editors::open_name(
                            0,
                            "",
                            e.position(),
                            window,
                            cx,
                            move |this: &mut Self, done, _, cx| {
                                if let EditorDone::Commit(CellValue::Text(name)) = done {
                                    cx.emit(BoardEvent::Create {
                                        group: group.clone(),
                                        name,
                                    });
                                }
                                this.editor = None;
                                cx.notify();
                            },
                        ));
                        cx.notify();
                    }))
                    .child("+ Add task"),
            )
            .into_any_element()
    }

    /// Cells after the pinned Name column, moved left by the sideways scroll.
    fn scrolling(&self, cells: impl IntoIterator<Item = impl IntoElement>) -> gpui::Div {
        div().flex_1().h_full().overflow_hidden().child(
            div()
                .h_full()
                .flex()
                .flex_none()
                .ml(px(-self.scroll_x))
                .children(cells),
        )
    }
}

fn cell(width: f32, v: &CellView, theme: &Theme) -> gpui::Div {
    let base = div()
        .w(px(width))
        .h_full()
        .flex_none()
        .flex()
        .items_center()
        .border_l_1()
        .border_color(theme.border)
        .overflow_hidden();
    let text = div()
        .px(space::S)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(v.text.clone());
    let base = if v.centered {
        base.justify_center()
    } else {
        base
    };
    match v.fill {
        Some(fill) => base
            .bg(rgb(fill))
            .text_color(gpui::white())
            .justify_center()
            .child(text),
        None => base.child(text),
    }
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(done) = self.on_first_frame.take() {
            window.on_next_frame(done);
        }
        let theme = cx.theme().clone();
        let d = &self.data;
        let subitems: usize = d.children.values().map(Vec::len).sum();
        let mut list = uniform_list(
            "board-rows",
            self.rows.len(),
            cx.processor(Self::render_rows),
        )
        .track_scroll(&self.scroll)
        .flex_1();
        // A sideways swipe moves the columns, not the list.
        list.interactivity().base_style.restrict_scroll_to_axis = Some(true);

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(space::XL)
                    .pt(space::XL)
                    .pb(space::M)
                    .flex()
                    .items_end()
                    .gap(space::L)
                    .child(
                        div()
                            .text_size(text_size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SharedString::from(d.board.name.clone())),
                    )
                    .child(
                        div()
                            .text_size(text_size::META)
                            .text_color(theme.text_muted)
                            .pb(space::XXS)
                            .child(SharedString::from(format!(
                                "{} tasks · {} subitems · {} groups",
                                thousands(self.task_count()),
                                thousands(subitems),
                                d.groups.len()
                            ))),
                    ),
            )
            .child(
                div()
                    .id("board-scroll")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .px(space::XL)
                    .on_scroll(cx.listener(Self::on_scroll))
                    .child(list),
            )
            .children(self.editor.as_ref().map(|e| {
                e.render(cx, |this: &mut Self, _, cx| {
                    this.editor = None;
                    cx.notify();
                })
            }))
    }
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
