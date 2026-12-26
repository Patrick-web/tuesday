//! The board table: one `uniform_list` of group, task and subitem rows, 36 px each.
//! The Name column stays pinned; the other columns scroll sideways together.

use std::{collections::HashSet, ops::Range, rc::Rc, sync::Arc, time::Instant};

use gpui::{
    AnyElement, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    Hsla, InteractiveElement, IntoElement, KeyBinding, Pixels, Point, ScrollEvent, ScrollStrategy,
    SharedString, Subscription, UniformListScrollHandle, Window, actions, div, point, prelude::*,
    px, rgb, uniform_list,
};
use gpui_kit::component::input::{
    Escape as InputEscape, InputEvent, InputState, MoveDown as InputDown,
};
use gpui_kit::component::tooltip::Tooltip;
use tuesday_columns::PersonRef;
use tuesday_columns::{CellValue, ColumnKind};
use tuesday_core::Id;
use tuesday_store::Store;
use tuesday_ui::theme::{ActiveTheme, Theme, space, text_size};

mod avatars;
mod bulk;
pub use bulk::plural;
mod columns;
mod export;
mod outline;
mod resize;
pub(crate) mod search;
mod switcher;

use columns::ColumnsState;
use tuesday_settings::ViewKind;

use crate::{
    editors::{self, EditorDone, OpenEditor},
    prepared::{CellView, ColumnView, NAME_WIDTH, PreparedBoard},
};

/// What the board asks the window to do.
#[derive(Debug, Clone)]
pub enum BoardEvent {
    /// A short notice for the corner (an export done, say).
    Notice(String),
    /// The view changed (Table, Outline or Columns).
    ViewChanged(ViewKind),
    /// Columns view: show this item's details in the preview pane (or none).
    Preview(Option<Id>),
    /// Columns view: move the keyboard into the details.
    FocusPreview,
    /// A task was dragged to just before another.
    Place {
        item: Id,
        before: Id,
    },
    OpenTask(Id),
    /// Add a task at the top of a group.
    Create {
        group: String,
        name: String,
    },
    /// Set one field on many tasks (the bulk bar).
    EditMany {
        items: Vec<Id>,
        column: String,
        kind: ColumnKind,
        value: CellValue,
    },
    /// Move many tasks to a group.
    MoveMany {
        items: Vec<Id>,
        group: String,
    },
    /// Archive many tasks.
    ArchiveMany(Vec<Id>),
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

actions!(
    board,
    [
        NextRow,
        PrevRow,
        NextCol,
        PrevCol,
        OpenRow,
        EditCell,
        Toggle,
        CollapseGroup,
        CollapseAll,
        NewTask,
        CheckRow,
        Search,
        PersonFilter,
        StatusFilter,
        ClearFilters,
        ToggleSubitems,
        ViewTable,
        ViewOutline,
        ViewColumns,
        FocusPreview
    ]
);

pub fn bind_keys(cx: &mut App) {
    // Not while typing in a kit text box (its key context is "Input").
    const CX: Option<&str> = Some("Board && !Input");
    cx.bind_keys([
        KeyBinding::new("j", NextRow, CX),
        KeyBinding::new("down", NextRow, CX),
        KeyBinding::new("k", PrevRow, CX),
        KeyBinding::new("up", PrevRow, CX),
        KeyBinding::new("l", NextCol, CX),
        KeyBinding::new("right", NextCol, CX),
        KeyBinding::new("h", PrevCol, CX),
        KeyBinding::new("left", PrevCol, CX),
        KeyBinding::new("enter", OpenRow, CX),
        KeyBinding::new("e", EditCell, CX),
        KeyBinding::new("space", Toggle, CX),
        KeyBinding::new("shift-x", CollapseAll, CX),
        KeyBinding::new("o", ToggleSubitems, CX),
        KeyBinding::new("n", NewTask, CX),
        KeyBinding::new("x", CheckRow, CX),
        KeyBinding::new("/", Search, CX),
        KeyBinding::new("p", PersonFilter, CX),
        KeyBinding::new("s", StatusFilter, CX),
        KeyBinding::new("escape", ClearFilters, CX),
        KeyBinding::new("tab", FocusPreview, CX),
        KeyBinding::new("cmd-1", ViewTable, Some("Board")),
        KeyBinding::new("cmd-2", ViewOutline, Some("Board")),
        KeyBinding::new("cmd-3", ViewColumns, Some("Board")),
    ]);
}

/// What the board is narrowed to. Groups open up while a filter is on.
#[derive(Default, Clone)]
pub struct Filter {
    /// Lowercased.
    pub text: String,
    pub person: Option<(Id, SharedString)>,
    /// (column index, label ID, label name).
    pub status: Option<(usize, i64, SharedString)>,
}

impl Filter {
    pub fn is_active(&self) -> bool {
        !self.text.is_empty() || self.person.is_some() || self.status.is_some()
    }

    /// The person and status filters (the search text is matched separately, since it
    /// reaches into subtasks).
    fn matches(&self, it: &crate::prepared::ItemView) -> bool {
        if let Some((id, _)) = &self.person {
            let has = it.values.iter().any(|v| match v {
                CellValue::People(list) => list.contains(&PersonRef::Person(*id)),
                _ => false,
            });
            if !has {
                return false;
            }
        }
        if let Some((col, label, _)) = &self.status
            && !matches!(it.values.get(*col), Some(CellValue::Status(l)) if l == label)
        {
            return false;
        }
        true
    }
}

/// Column widths dragged on this board: (a subtask column?, column id) to width.
type Widths = std::collections::HashMap<(bool, SharedString), f32>;

pub struct BoardView {
    pub data: Arc<PreparedBoard>,
    store: Arc<Store>,
    widths: Widths,
    /// Where the mouse went down on a column's resize handle.
    resize_from: Option<gpui::Pixels>,
    collapsed: Vec<bool>,
    expanded: HashSet<Id>,
    rows: Rc<Vec<Row>>,
    /// While filtering: how many tasks of each group match.
    matches: Vec<usize>,
    /// Per group, how many subtasks match the search.
    sub_matches: Vec<usize>,
    /// Search hits by item index: how well each name matched, and which letters.
    pub(super) hits: std::collections::HashMap<usize, search::Hit>,
    /// Rows holding a search hit, top to bottom, and which one the cursor is on.
    match_rows: Vec<usize>,
    match_at: Option<usize>,
    scroll: UniformListScrollHandle,
    scroll_x: f32,
    /// Where the cell cursor was drawn last frame, so keyboard editors open under it.
    cursor_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>,
    /// Called once, when the first frame with tasks is drawn (startup timing).
    pub on_first_frame: Option<FirstFrame>,
    /// Called once, when the whole board (not just the first screen) is drawn.
    pub on_full_frame: Option<FirstFrame>,
    pub selected: Option<Id>,
    /// Column cursor for the keyboard: 0 is the name, then the columns.
    col: usize,
    editor: Option<OpenEditor>,
    focus: FocusHandle,
    pub filter: Filter,
    /// The search box (GPUI Kit's input), made when a search starts.
    search: Option<Entity<InputState>>,
    searching: bool,
    _search_events: Option<Subscription>,
    /// The task whose name is being edited in its cell, the box, and its events.
    renaming: Option<(Id, Entity<InputState>, Subscription)>,
    /// Rows highlighted for a moment (jumped to, changed on monday.com, dropped), each
    /// with the round that lit it and how long it holds before fading.
    flash: std::collections::HashMap<Id, (u64, std::time::Duration)>,
    flash_round: u64,
    /// The next [`Self::replace`] comes from a check with monday.com: light what changed.
    pub(crate) flash_changes: bool,
    /// Tasks checked for a bulk change, and the last one checked (Shift-click ranges).
    pub(crate) checked: std::collections::BTreeSet<Id>,
    last_checked: Option<Id>,
    /// This view, for handlers that run outside it (kit checkboxes).
    me: gpui::WeakEntity<Self>,
    /// The group whose "+ Add task" row is a text box, the box, and its events.
    adding: Option<(usize, Entity<InputState>, Subscription)>,
    /// Give focus back to the board on the next render.
    refocus: bool,
    /// TUESDAY_BENCH=scroll.
    pub bench: Option<ScrollBench>,
    /// How the board is drawn: Table, Outline or Columns.
    pub view: ViewKind,
    /// Where the Columns view is.
    cols: ColumnsState,
    /// The kit picker of the cell in use: under the mouse, or being picked for. One for
    /// every cell on screen took 15 MB and most of each frame's CPU time.
    pickers: crate::cell_pickers::CellPickers,
    /// The picker cell under the mouse (item, column index).
    pointed: Option<(Id, usize)>,
    /// The cell whose Select is open (or focused): it gets an outline.
    active_select: Option<(Id, usize)>,
    /// The details shown in the Columns view (the window's task view, embedded).
    pub preview: Option<gpui::AnyView>,
}

/// Flings down the board on every frame and records how each frame went.
pub struct ScrollBench {
    frames: u32,
    /// Time between frames.
    intervals: Vec<f64>,
    /// Main-thread CPU time between frames (all of building, layout and painting).
    cpu: Vec<f64>,
    /// Time spent building rows, per frame.
    build: Vec<f64>,
    build_now: f64,
    last: Option<(Instant, f64)>,
}

const BENCH_FRAMES: u32 = 900;

/// Memory the app is using now, in MB.
pub fn rss_mb() -> f64 {
    tuesday_cputime::process_usage().memory_bytes as f64 / 1_048_576.0
}

impl ScrollBench {
    pub fn new() -> Self {
        Self {
            frames: 0,
            intervals: vec![],
            cpu: vec![],
            build: vec![],
            build_now: 0.0,
            last: None,
        }
    }

    fn report(&self, rows: usize) {
        let pct = |v: &[f64], p: f64| {
            let mut v = v.to_vec();
            v.sort_by(|a, b| a.total_cmp(b));
            v.get(((v.len() as f64 - 1.0) * p) as usize)
                .copied()
                .unwrap_or(0.0)
        };
        let slow_at: Vec<String> = self
            .intervals
            .iter()
            .enumerate()
            .filter(|(_, i)| **i > 16.7 * 1.5)
            .map(|(n, i)| format!("#{n}:{i:.0}ms"))
            .collect();
        let slow = slow_at.len();
        let rss = rss_mb();
        println!(
            "RESULT scroll rows={rows} frames={} interval_ms p50={:.1} p99={:.1} max={:.1} dropped={slow} \
             cpu_ms p50={:.2} p99={:.2} max={:.2} build_ms p99={:.2} rss_mb={rss:.0}",
            self.intervals.len(),
            pct(&self.intervals, 0.5),
            pct(&self.intervals, 0.99),
            pct(&self.intervals, 1.0),
            pct(&self.cpu, 0.5),
            pct(&self.cpu, 0.99),
            pct(&self.cpu, 1.0),
            pct(&self.build, 0.99),
        );
        if slow > 0 {
            println!("RESULT slow_frames {}", slow_at.join(" "));
        }
    }
}

impl Focusable for BoardView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl EventEmitter<BoardEvent> for BoardView {}

impl BoardView {
    pub fn new(data: Arc<PreparedBoard>, store: Arc<Store>, cx: &mut Context<Self>) -> Self {
        let collapsed = data.groups.iter().map(|g| g.collapsed).collect();
        let mut this = Self {
            data,
            store,
            widths: Widths::new(),
            resize_from: None,
            collapsed,
            expanded: HashSet::new(),
            rows: Rc::default(),
            matches: Vec::new(),
            sub_matches: Vec::new(),
            hits: Default::default(),
            match_rows: Vec::new(),
            match_at: None,
            scroll: UniformListScrollHandle::new(),
            scroll_x: 0.0,
            cursor_bounds: Default::default(),
            on_first_frame: None,
            on_full_frame: None,
            selected: None,
            col: 0,
            editor: None,
            focus: cx.focus_handle(),
            filter: Filter::default(),
            search: None,
            searching: false,
            refocus: false,
            _search_events: None,
            renaming: None,
            flash: Default::default(),
            flash_round: 0,
            flash_changes: false,
            adding: None,
            checked: Default::default(),
            last_checked: None,
            me: cx.weak_entity(),
            bench: None,
            view: ViewKind::Table,
            cols: ColumnsState::default(),
            pickers: Default::default(),
            pointed: None,
            active_select: None,
            preview: None,
        };
        this.view = crate::settings::get(cx)
            .boards
            .view_for(&this.data.board.id.to_string());
        // Bench and screenshot runs can start in a given view.
        if let Ok(v) = std::env::var("TUESDAY_VIEW") {
            this.view = ViewKind::from(v);
        }
        this.rebuild_rows();
        this.rebuild_rows();
        this
    }

    /// New data for the same board (after a sync): keeps collapse, opened tasks and scroll.
    pub fn replace(&mut self, data: Arc<PreparedBoard>, cx: &mut Context<Self>) {
        // After a first screen, groups not yet read only looked empty (and collapsed).
        let keep = !self.data.partial;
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
            .map(|g| {
                was.get(&g.id)
                    .copied()
                    .filter(|_| keep)
                    .unwrap_or(g.collapsed)
            })
            .collect();
        if std::mem::take(&mut self.flash_changes) && !self.data.partial {
            let changed = changed_tasks(&self.data, &data);
            // Dozens at once is a bulk change, not something to point at row by row.
            if !changed.is_empty() && changed.len() <= 50 {
                self.flash_rows(changed, std::time::Duration::from_millis(300), cx);
            }
        }
        self.data = data;
        // Labels may have changed: the cells' Selects are made again as they show.
        self.pickers.clear();
        self.rebuild_rows();
        cx.notify();
    }

    pub fn task_count(&self) -> usize {
        self.data.groups.iter().map(|g| g.items.len()).sum()
    }

    fn rebuild_rows(&mut self) {
        let d = &self.data;
        let filtering = self.filter.is_active();
        // The Outline has one header for the whole board, not one per group.
        let outline = self.view == ViewKind::Outline;
        let mut rows = Vec::with_capacity(d.items.len() + d.groups.len() * 2);
        let mut matches = vec![0; d.groups.len()];
        let mut sub_matches = vec![0; d.groups.len()];
        // Search: every task and subtask name, so subtask matches show too.
        let words = search::words(&self.filter.text);
        let searching = !words.is_empty();
        let hits: std::collections::HashMap<usize, search::Hit> = if searching {
            d.items
                .iter()
                .enumerate()
                .filter_map(|(i, it)| search::find(&it.name, &words).map(|h| (i, h)))
                .collect()
        } else {
            Default::default()
        };
        let kid_hits = |id: &Id| -> Vec<usize> {
            d.children
                .get(id)
                .map(|k| k.iter().copied().filter(|k| hits.contains_key(k)).collect())
                .unwrap_or_default()
        };
        for (gi, g) in d.groups.iter().enumerate() {
            let shown: Vec<usize> = if filtering {
                g.items
                    .iter()
                    .copied()
                    .filter(|&i| self.filter.matches(&d.items[i]))
                    // A task stays when it matches, or when one of its subtasks does.
                    .filter(|&i| {
                        !searching || hits.contains_key(&i) || !kid_hits(&d.items[i].id).is_empty()
                    })
                    .collect()
            } else {
                g.items.clone()
            };
            matches[gi] = shown.len();
            sub_matches[gi] = shown.iter().map(|&i| kid_hits(&d.items[i].id).len()).sum();
            if filtering && shown.is_empty() {
                continue;
            }
            rows.push(Row::Group(gi));
            if self.collapsed[gi] && !filtering {
                continue;
            }
            if !outline {
                rows.push(Row::Header(gi));
            }
            for item in shown {
                rows.push(Row::Item { group: gi, item });
                let id = d.items[item].id;
                if searching {
                    // Only the matching subtasks, opened for you (until the search ends).
                    let kids = kid_hits(&id);
                    if !kids.is_empty() {
                        rows.push(Row::SubHeader { group: gi });
                        rows.extend(
                            kids.into_iter()
                                .map(|k| Row::Subitem { group: gi, item: k }),
                        );
                    }
                } else if self.expanded.contains(&id)
                    && let Some(kids) = d.children.get(&id)
                {
                    rows.push(Row::SubHeader { group: gi });
                    rows.extend(kids.iter().map(|&k| Row::Subitem { group: gi, item: k }));
                }
            }
            if !filtering {
                rows.push(Row::AddItem(gi));
            }
        }
        self.match_rows = rows
            .iter()
            .enumerate()
            .filter_map(|(r, row)| match row {
                Row::Item { item, .. } | Row::Subitem { item, .. } if hits.contains_key(item) => {
                    Some(r)
                }
                _ => None,
            })
            .collect();
        self.match_at = None;
        self.hits = hits;
        self.rows = Rc::new(rows);
        self.matches = matches;
        self.sub_matches = sub_matches;
    }

    // ---- keyboard ----

    /// Visible task and subitem rows: (row index, item index).
    fn item_rows(&self) -> Vec<(usize, usize)> {
        self.rows
            .iter()
            .enumerate()
            .filter_map(|(r, row)| match row {
                Row::Item { item, .. } | Row::Subitem { item, .. } => Some((r, *item)),
                _ => None,
            })
            .collect()
    }

    /// Put the cursor on the best match (ties: the highest on the board).
    fn select_best(&mut self, cx: &mut Context<Self>) {
        if self.match_rows.is_empty() {
            return self.select_first();
        }
        let best = (0..self.match_rows.len())
            .max_by_key(|&m| {
                let r = self.match_rows[m];
                let score = match self.rows[r] {
                    Row::Item { item, .. } | Row::Subitem { item, .. } => {
                        self.hits.get(&item).map_or(0, |h| h.score)
                    }
                    _ => 0,
                };
                (score, std::cmp::Reverse(r))
            })
            .unwrap_or(0);
        self.go_to_match(best, cx);
    }

    /// Enter / Shift-Enter in the search box: the next or previous match, wrapping.
    fn step_match(&mut self, delta: isize, cx: &mut Context<Self>) {
        let n = self.match_rows.len() as isize;
        if n == 0 {
            return;
        }
        let at = self
            .match_at
            .map_or(0, |a| (a as isize + delta).rem_euclid(n));
        self.go_to_match(at as usize, cx);
    }

    fn go_to_match(&mut self, m: usize, cx: &mut Context<Self>) {
        let row = self.match_rows[m];
        if let Row::Item { item, .. } | Row::Subitem { item, .. } = self.rows[row] {
            self.selected = Some(self.data.items[item].id);
        }
        self.match_at = Some(m);
        self.col = 0;
        self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        // The Columns view follows, so the panes show the match.
        if self.view == ViewKind::Columns {
            self.columns_start(cx);
        }
    }

    /// Scroll so the selected row shows (after the rows changed under it).
    /// Show a task picked in the palette: drop a filter that would hide it, open
    /// its group and its parent's subtasks, select it, scroll it to the middle and
    /// highlight it for a moment.
    pub fn reveal(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(ix) = self.data.items.iter().position(|i| i.id == id) else {
            return;
        };
        let parent = self.data.items[ix].parent;
        let top = parent.unwrap_or(id);
        if self.filter.is_active() {
            self.filter = Filter::default();
            self.search = None;
            self.searching = false;
        }
        let items = &self.data.items;
        if let Some(gi) = self
            .data
            .groups
            .iter()
            .position(|g| g.items.iter().any(|&i| items[i].id == top))
            && self.collapsed[gi]
        {
            self.toggle_group(gi, cx);
        }
        if let Some(p) = parent {
            self.expanded.insert(p);
        }
        self.rebuild_rows();
        self.selected = Some(id);
        self.col = 0;
        self.reveal_selected();
        self.flash_rows([id], std::time::Duration::from_millis(900), cx);
        cx.notify();
    }

    /// Highlight rows: the highlight holds for `hold`, then fades out.
    fn flash_rows(
        &mut self,
        ids: impl IntoIterator<Item = Id>,
        hold: std::time::Duration,
        cx: &mut Context<Self>,
    ) {
        self.flash_round += 1;
        let round = self.flash_round;
        for id in ids {
            self.flash.insert(id, (round, hold));
        }
        cx.spawn(
            async move |this: gpui::WeakEntity<Self>, cx: &mut gpui::AsyncApp| {
                cx.background_executor()
                    .timer(hold + crate::motion::FLASH)
                    .await;
                this.update(cx, |b, cx| {
                    b.flash.retain(|_, (r, _)| *r != round);
                    cx.notify();
                })
                .ok();
            },
        )
        .detach();
    }

    fn reveal_selected(&mut self) {
        if let Some(row) = self.selected.and_then(|s| {
            self.rows.iter().position(|r| {
                matches!(r, Row::Item { item, .. } | Row::Subitem { item, .. }
                    if self.data.items[*item].id == s)
            })
        }) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
    }

    /// "3 of 8", plus "· 5 subtasks" when subtasks match the search.
    pub(super) fn filtered_count(&self, gi: usize) -> String {
        let n = self.data.groups[gi].items.len();
        let shown = self.matches.get(gi).copied().unwrap_or(0);
        match self.sub_matches.get(gi).copied().unwrap_or(0) {
            0 => format!("{shown} of {n}"),
            1 => format!("{shown} of {n} · 1 subtask"),
            s => format!("{shown} of {n} · {s} subtasks"),
        }
    }

    /// The board in one line, for the status bar: "375 tasks · 598 subtasks · 9 groups",
    /// or "19 of 375 tasks match" while filtering.
    pub fn summary(&self) -> String {
        let d = &self.data;
        if d.partial {
            return "Loading all tasks…".into();
        }
        if self.filter.is_active() {
            let n: usize = self.matches.iter().sum();
            return format!(
                "{} of {} tasks match",
                thousands(n),
                thousands(self.task_count())
            );
        }
        let subitems: usize = d.children.values().map(Vec::len).sum();
        format!(
            "{} tasks · {} subtasks · {} groups",
            thousands(self.task_count()),
            thousands(subitems),
            d.groups.len()
        )
    }

    /// "7 / 23" while searching.
    pub(super) fn match_counter(&self) -> Option<String> {
        if self.filter.text.is_empty() {
            return None;
        }
        let n = self.match_rows.len();
        Some(match (n, self.match_at) {
            (0, _) => "No matches".into(),
            (n, Some(a)) => format!("{} / {n}", a + 1),
            (n, None) => format!("{n} matches"),
        })
    }

    fn select_first(&mut self) {
        self.selected = self
            .item_rows()
            .first()
            .map(|(_, i)| self.data.items[*i].id);
        self.scroll.scroll_to_item(0, ScrollStrategy::Top);
    }

    fn move_row(&mut self, delta: isize, cx: &mut Context<Self>) {
        let rows = self.item_rows();
        if rows.is_empty() {
            return;
        }
        let at = self
            .selected
            .and_then(|s| rows.iter().position(|(_, i)| self.data.items[*i].id == s));
        let next = match at {
            Some(p) => (p as isize + delta).clamp(0, rows.len() as isize - 1) as usize,
            None => 0,
        };
        let (row, item) = rows[next];
        self.selected = Some(self.data.items[item].id);
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// The selected item's own column under the keyboard's column cursor (`col` - 1).
    fn cursor_own_col(&self, _item: usize) -> Option<usize> {
        self.col.checked_sub(1)
    }

    /// Switch how the board is drawn, keep the selection in view, and remember the
    /// choice for this board.
    pub fn set_view(&mut self, view: ViewKind, cx: &mut Context<Self>) {
        if self.view == view {
            return;
        }
        self.view = view;
        self.col = 0;
        self.scroll_x = 0.0;
        self.rebuild_rows();
        if let Some(row) = self.selected.and_then(|s| {
            self.rows.iter().position(|r| {
                matches!(r, Row::Item { item, .. } | Row::Subitem { item, .. }
                    if self.data.items[*item].id == s)
            })
        }) {
            self.scroll.scroll_to_item(row, ScrollStrategy::Center);
        }
        let board = self.data.board.id.to_string();
        crate::settings::update(cx, |s| {
            s.boards.views.insert(board, view);
        });
        cx.emit(BoardEvent::ViewChanged(view));
        if view == ViewKind::Columns {
            self.columns_start(cx);
        }
        cx.notify();
    }

    fn focus_preview(&mut self, _: &FocusPreview, _: &mut Window, cx: &mut Context<Self>) {
        if self.view == ViewKind::Columns && self.selected.is_some() {
            cx.emit(BoardEvent::FocusPreview);
        }
    }

    fn view_table(&mut self, _: &ViewTable, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view(ViewKind::Table, cx);
    }

    fn view_outline(&mut self, _: &ViewOutline, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view(ViewKind::Outline, cx);
    }

    fn view_columns(&mut self, _: &ViewColumns, _: &mut Window, cx: &mut Context<Self>) {
        self.set_view(ViewKind::Columns, cx);
    }

    fn selected_item(&self) -> Option<usize> {
        self.selected
            .and_then(|id| self.data.by_id.get(&id).copied())
    }

    fn group_of_selection(&self) -> Option<usize> {
        let s = self.selected?;
        self.rows.iter().find_map(|r| match r {
            Row::Item { group, item } | Row::Subitem { group, item }
                if self.data.items[*item].id == s =>
            {
                Some(*group)
            }
            _ => None,
        })
    }

    fn next_row(&mut self, _: &NextRow, _: &mut Window, cx: &mut Context<Self>) {
        if self.view == ViewKind::Columns {
            return self.columns_move(1, cx);
        }
        self.move_row(1, cx);
    }

    fn prev_row(&mut self, _: &PrevRow, _: &mut Window, cx: &mut Context<Self>) {
        if self.view == ViewKind::Columns {
            return self.columns_move(-1, cx);
        }
        self.move_row(-1, cx);
    }

    fn next_col(&mut self, _: &NextCol, _: &mut Window, cx: &mut Context<Self>) {
        if self.view == ViewKind::Columns {
            self.columns_right(cx);
            return;
        }
        // Outline, on the name: → opens a closed task first, as in Finder.
        if self.view == ViewKind::Outline
            && self.col == 0
            && let Some(id) = self.selected
            && self.data.children.get(&id).is_some_and(|k| !k.is_empty())
            && !self.expanded.contains(&id)
        {
            return self.toggle_subitems(id, cx);
        }
        let max = match self.selected_item() {
            Some(i) => self.data.columns_for(&self.data.items[i]).len(),
            None => self.data.columns.len(),
        };
        self.col = (self.col + 1).min(max);
        self.reveal_col();
        cx.notify();
    }

    fn prev_col(&mut self, _: &PrevCol, _: &mut Window, cx: &mut Context<Self>) {
        if self.view == ViewKind::Columns {
            return self.columns_left(cx);
        }
        // Outline, on the name: ← closes an open task, or goes up to the subtask's task.
        if self.view == ViewKind::Outline
            && self.col == 0
            && let Some(item) = self.selected_item()
        {
            let it = &self.data.items[item];
            if self.expanded.contains(&it.id) {
                return self.toggle_subitems(it.id, cx);
            }
            if let Some(parent) = it.parent {
                self.selected = Some(parent);
                if let Some(row) = self.rows.iter().position(
                    |r| matches!(r, Row::Item { item, .. } if self.data.items[*item].id == parent),
                ) {
                    self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
                cx.notify();
                return;
            }
        }
        self.col = self.col.saturating_sub(1);
        self.reveal_col();
        cx.notify();
    }

    /// Scroll sideways so the column cursor is in view (roughly: keep it near the left).
    fn reveal_col(&mut self) {
        if self.col == 0 {
            self.scroll_x = 0.0;
            return;
        }
        let left: f32 = self
            .data
            .columns
            .iter()
            .take(self.col - 1)
            .map(|c| resize::width_of(&self.widths, false, c))
            .sum();
        if left < self.scroll_x || left > self.scroll_x + 600.0 {
            self.scroll_x = (left - 200.0).max(0.0);
        }
    }

    fn open_row(&mut self, _: &OpenRow, _: &mut Window, cx: &mut Context<Self>) {
        // Columns view: Enter goes a pane right, or into the details at the end.
        if self.view == ViewKind::Columns {
            if !self.columns_right(cx) && self.selected.is_some() {
                cx.emit(BoardEvent::FocusPreview);
            }
            return;
        }
        if let Some(id) = self.selected {
            cx.emit(BoardEvent::OpenTask(id));
        }
    }

    /// Under the cell cursor; the top middle of the window if it is off-screen.
    fn keyboard_point(&self, window: &Window) -> Point<Pixels> {
        self.cursor_bounds
            .get()
            .map(|b| b.bottom_left() + point(px(0.), px(2.)))
            .unwrap_or_else(|| point(window.viewport_size().width / 2. - px(130.), px(140.)))
    }

    fn edit_current(&mut self, _: &EditCell, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.selected_item() else {
            return;
        };
        let at = self.keyboard_point(window);
        if self.col == 0 {
            self.rename(item, at, window, cx);
        } else if let Some(own) = self.cursor_own_col(item) {
            let kind = self
                .data
                .columns_for(&self.data.items[item])
                .get(own)
                .map(|c| c.kind);
            // A Select opens only from a click on it, so click the cell for the keyboard.
            if kind.is_some_and(crate::cell_pickers::is_picker)
                && let Some(b) = self.cursor_bounds.get()
            {
                self.open_picker((self.data.items[item].id, own), b.center(), window, cx);
                return;
            }
            self.edit_cell(item, own, at, window, cx);
        }
    }

    /// Open the picker of a cell that may not have one yet: make it, then click it once
    /// it is drawn.
    fn open_picker(
        &mut self,
        cell: (Id, usize),
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.pickers.get(cell.0, cell.1).is_some() {
            click_at(at, window, cx);
            return;
        }
        self.pointed = Some(cell);
        cx.notify();
        // The first callback runs before the frame with the picker, the second after it.
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, cx| click_at(at, window, cx));
            window.refresh();
        });
    }

    /// Edit a task's name in a box at `at`.
    /// Rename a task. In the Table and the Outline the name cell turns into a text
    /// box; the Columns view, which has no name cell, uses the pop-up box at `at`.
    fn rename(
        &mut self,
        item: usize,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let it = &self.data.items[item];
        let (id, name) = (it.id, it.name.clone());
        self.selected = Some(id);
        self.col = 0;
        if self.view == ViewKind::Columns {
            self.editor = Some(editors::open_name(
                id,
                &name,
                at,
                window,
                cx,
                move |this: &mut Self, done, _, cx| {
                    this.editor_done(id, "name", ColumnKind::Name, done, cx)
                },
            ));
            cx.notify();
            return;
        }
        self.refocus = false;
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_value(name, window, cx);
            state.select_all(window, cx);
            state
        });
        // Enter saves, and so does clicking anywhere else; Esc cancels (see render_row).
        let events = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, window, cx| {
            let saves = match e {
                InputEvent::PressEnter { .. } => true,
                InputEvent::Blur => really_left(input, window, cx),
                _ => false,
            };
            if saves {
                this.finish_rename(true, cx);
            }
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.renaming = Some((id, input, events));
        cx.notify();
    }

    /// Close the name box, saving the new name when `save` and it changed.
    fn finish_rename(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some((id, input, _events)) = self.renaming.take() else {
            return;
        };
        let name = input.read(cx).value().trim().to_string();
        let old = self
            .data
            .items
            .iter()
            .find(|i| i.id == id)
            .map(|i| i.name.clone());
        if save && !name.is_empty() && old.as_deref() != Some(name.as_str()) {
            self.editor_done(
                id,
                "name",
                ColumnKind::Name,
                EditorDone::Commit(CellValue::Text(name)),
                cx,
            );
        }
        self.refocus = true;
        cx.notify();
    }

    fn toggle(&mut self, _: &Toggle, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = self.selected_item()
            && let Some(own) = self.cursor_own_col(item)
            && self
                .data
                .columns_for(&self.data.items[item])
                .get(own)
                .map(|c| c.kind)
                == Some(ColumnKind::Checkbox)
        {
            let at = self.keyboard_point(window);
            self.edit_cell(item, own, at, window, cx);
        } else if let Some(g) = self.group_of_selection() {
            self.toggle_group(g, cx);
        }
    }

    fn collapse_group(&mut self, _: &CollapseGroup, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(g) = self.group_of_selection() {
            self.toggle_group(g, cx);
        }
    }

    fn collapse_all(&mut self, _: &CollapseAll, _: &mut Window, cx: &mut Context<Self>) {
        self.fold_all(cx);
    }

    /// Fold every group shut, or open them all when they're all shut already.
    fn fold_all(&mut self, cx: &mut Context<Self>) {
        let collapse = self.collapsed.iter().any(|c| !c);
        for gi in 0..self.collapsed.len() {
            if self.collapsed[gi] != collapse {
                self.toggle_group(gi, cx);
            }
        }
    }

    fn toggle_subitems_key(&mut self, _: &ToggleSubitems, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            self.toggle_subitems(id, cx);
        }
    }

    /// `n`: add a task to the selected task's group, in its "+ Add task" row.
    fn new_task(&mut self, _: &NewTask, window: &mut Window, cx: &mut Context<Self>) {
        let gi = self.group_of_selection().unwrap_or(0);
        if gi >= self.data.groups.len() {
            return;
        }
        // The Columns view has no add row: a pop-up box there.
        if self.view == ViewKind::Columns {
            let group = self.data.groups[gi].id.to_string();
            let at = self.keyboard_point(window);
            self.editor = Some(editors::open_name(
                0,
                "",
                at,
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
                    this.refocus = true;
                    cx.notify();
                },
            ));
            cx.notify();
            return;
        }
        if self.collapsed[gi] {
            self.toggle_group(gi, cx);
        }
        self.start_adding(gi, window, cx);
        if let Some(row) = self
            .rows
            .iter()
            .position(|r| matches!(r, Row::AddItem(g) if *g == gi))
        {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    /// Turn a group's "+ Add task" row into a text box. Enter adds the task and
    /// leaves the box open for the next one, as monday does; clicking elsewhere adds
    /// what was typed and closes it; Esc closes it.
    fn start_adding(&mut self, gi: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A leftover request to refocus the table would take focus (and close the box).
        self.refocus = false;
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Task name"));
        let events = cx.subscribe_in(
            &input,
            window,
            move |this, input, e: &InputEvent, window, cx| match e {
                InputEvent::PressEnter { .. } => {
                    this.add_typed(gi, input, cx);
                    input.update(cx, |s, cx| s.set_value("", window, cx));
                }
                InputEvent::Blur if really_left(input, window, cx) => {
                    this.add_typed(gi, input, cx);
                    this.adding = None;
                    cx.notify();
                }
                _ => {}
            },
        );
        input.update(cx, |s, cx| s.focus(window, cx));
        self.adding = Some((gi, input, events));
        cx.notify();
    }

    /// Create a task from the add box's text, if any.
    fn add_typed(&mut self, gi: usize, input: &Entity<InputState>, cx: &mut Context<Self>) {
        let name = input.read(cx).value().trim().to_string();
        let Some(group) = self.data.groups.get(gi).map(|g| g.id.to_string()) else {
            return;
        };
        if !name.is_empty() {
            cx.emit(BoardEvent::Create { group, name });
        }
    }

    fn stop_adding(&mut self, cx: &mut Context<Self>) {
        // Dropping the subscription first: closing must not add on the way out.
        self.adding = None;
        self.refocus = true;
        cx.notify();
    }

    fn start_search(&mut self, _: &Search, window: &mut Window, cx: &mut Context<Self>) {
        self.searching = true;
        // A leftover request to refocus the table would take focus back on the next key.
        self.refocus = false;
        let text = self.filter.text.clone();
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Search this board");
            state.set_value(text, window, cx);
            state
        });
        let sub = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, _, cx| {
            match e {
                InputEvent::Change => {
                    this.filter.text = input.read(cx).value().trim().to_string();
                    this.rebuild_rows();
                    this.select_best(cx);
                }
                // Enter and Shift-Enter step through the matches, staying in the box.
                InputEvent::PressEnter { shift, .. } => {
                    this.step_match(if *shift { -1 } else { 1 }, cx)
                }
                _ => {}
            }
            cx.notify();
        });
        input.update(cx, |s, cx| s.focus(window, cx));
        self.search = Some(input);
        self._search_events = Some(sub);
        cx.notify();
    }

    /// Close the search box. `clear` also drops the search (Esc); otherwise its
    /// matches stay shown (↓ into the results).
    fn end_search(&mut self, clear: bool, cx: &mut Context<Self>) {
        self.searching = false;
        self.search = None;
        self._search_events = None;
        if clear {
            self.filter.text.clear();
            self.rebuild_rows();
            // Esc keeps the row you were on.
            self.reveal_selected();
        }
        self.refocus = true;
        cx.notify();
    }

    pub fn is_searching(&self) -> bool {
        self.searching
    }

    pub fn search_text(&self) -> &str {
        &self.filter.text
    }

    fn person_filter(&mut self, _: &PersonFilter, window: &mut Window, cx: &mut Context<Self>) {
        let mut people: Vec<(Id, String)> = self
            .data
            .ctx
            .users
            .iter()
            .map(|(i, n)| (*i, n.clone()))
            .collect();
        people.sort_by_key(|(_, n)| n.to_lowercase());
        let items = people
            .iter()
            .map(|(_, n)| editors::ChoiceItem::new(n.clone()))
            .collect();
        let at = self.keyboard_point(window);
        self.editor = Some(editors::open_choice(
            items,
            "Show tasks of…",
            at,
            window,
            cx,
            move |this: &mut Self, chosen, _, cx| {
                if let Some(i) = chosen {
                    this.filter.person = Some((people[i].0, people[i].1.clone().into()));
                    this.rebuild_rows();
                    this.select_first();
                }
                this.editor = None;
                this.refocus = true;
                this.refocus = true;
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn status_filter(&mut self, _: &StatusFilter, window: &mut Window, cx: &mut Context<Self>) {
        let mut choices: Vec<(usize, i64, SharedString)> = vec![];
        let mut items = vec![];
        for (ci, col) in self.data.columns.iter().enumerate() {
            if col.kind != ColumnKind::Status {
                continue;
            }
            let mut labels: Vec<_> = col
                .settings
                .labels
                .iter()
                .filter(|l| !l.name.is_empty())
                .collect();
            labels.sort_by_key(|l| l.position);
            for l in labels {
                choices.push((ci, l.id, l.name.clone().into()));
                items.push(editors::ChoiceItem {
                    label: format!("{} · {}", l.name, col.title).into(),
                    color: l
                        .color
                        .as_deref()
                        .and_then(crate::prepared::hex)
                        .map(|c| rgb(c).into()),
                });
            }
        }
        let at = self.keyboard_point(window);
        self.editor = Some(editors::open_choice(
            items,
            "Show tasks with status…",
            at,
            window,
            cx,
            move |this: &mut Self, chosen, _, cx| {
                if let Some(i) = chosen {
                    this.filter.status = Some(choices[i].clone());
                    this.rebuild_rows();
                    this.select_first();
                }
                this.editor = None;
                this.refocus = true;
                this.refocus = true;
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn clear_filters(&mut self, _: &ClearFilters, _: &mut Window, cx: &mut Context<Self>) {
        if self.editor.take().is_some() {
            cx.notify();
            return;
        }
        // Esc drops a bulk selection before the filters.
        if !self.checked.is_empty() {
            return self.clear_checked(cx);
        }
        if self.filter.is_active() {
            self.filter = Filter::default();
            self.search = None;
            self.searching = false;
            self.rebuild_rows();
            cx.notify();
        }
    }

    fn toggle_group(&mut self, gi: usize, cx: &mut Context<Self>) {
        self.collapsed[gi] = !self.collapsed[gi];
        let (store, board, group, collapsed) = (
            self.store.clone(),
            self.data.board.id,
            self.data.groups[gi].id.to_string(),
            self.collapsed[gi],
        );
        // Test runs share the real database: folding there must not change yours.
        if is_test_run() {
            self.rebuild_rows();
            cx.notify();
            return;
        }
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
            self.send_edit(id, column_id, kind, CellValue::Checkbox(!on), cx);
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
            EditorDone::Cancel => (None, true),
        };
        if let Some(value) = value {
            self.send_edit(item, column.to_string(), kind, value, cx);
        }
        if close {
            self.editor = None;
            self.refocus = true;
        }
        cx.notify();
    }

    fn columns_width(&self) -> f32 {
        self.data
            .columns
            .iter()
            .map(|c| resize::width_of(&self.widths, false, c))
            .sum()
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
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t0 = self.bench.is_some().then(Instant::now);
        let theme = cx.theme().clone();
        let rows = self.rows.clone();
        let items: Vec<usize> = rows[range.clone()]
            .iter()
            .filter_map(|r| match r {
                Row::Item { item, .. } | Row::Subitem { item, .. } => Some(*item),
                _ => None,
            })
            .collect();
        let data = self.data.clone();
        let wanted: Vec<_> = self.pointed.into_iter().collect();
        self.pickers.keep_only(&wanted, window, cx);
        self.pickers.prepare(
            &data,
            &items,
            Some(&wanted),
            window,
            cx,
            |this, id, column, kind, value, cx| {
                this.selected = Some(id);
                this.editor_done(id, column, kind, EditorDone::Commit(value), cx);
            },
        );
        self.active_select = self.pickers.active(window, cx);
        let out = range
            .map(|ix| match rows[ix] {
                Row::Group(gi) if self.view == ViewKind::Outline => {
                    self.outline_group_row(ix, gi, &theme, cx)
                }
                Row::Group(gi) => self.group_row(ix, gi, &theme, cx),
                Row::Header(gi) => self.header_row(ix, gi, &self.data.columns, false, &theme),
                Row::SubHeader { .. } if self.view == ViewKind::Outline => {
                    self.outline_sub_header(ix, &theme)
                }
                Row::SubHeader { group } => {
                    self.header_row(ix, group, &self.data.sub_columns, true, &theme)
                }
                Row::Item { group, item } => self.item_row(ix, group, item, false, &theme, cx),
                Row::Subitem { group, item } => self.item_row(ix, group, item, true, &theme, cx),
                Row::AddItem(gi) => self.add_row(ix, gi, &theme, cx),
            })
            .collect();
        if let (Some(t0), Some(b)) = (t0, &mut self.bench) {
            b.build_now += t0.elapsed().as_secs_f64() * 1000.0;
        }
        out
    }

    /// Bench: open every group, then fling down a few rows per frame.
    pub fn start_bench(&mut self, cx: &mut Context<Self>) {
        self.collapsed.iter_mut().for_each(|c| *c = false);
        self.rebuild_rows();
        self.bench = Some(ScrollBench::new());
        cx.notify();
    }

    fn bench_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rows = self.rows.len();
        let Some(b) = &mut self.bench else { return };
        let (now, cpu) = (Instant::now(), tuesday_cputime::thread_cpu_ms());
        if let Some((last, last_cpu)) = b.last {
            b.intervals
                .push(now.duration_since(last).as_secs_f64() * 1000.0);
            b.cpu.push(cpu - last_cpu);
            b.build.push(b.build_now);
        }
        b.build_now = 0.0;
        b.last = Some((now, cpu));
        b.frames += 1;
        if b.frames > BENCH_FRAMES {
            b.report(rows);
            cx.quit();
            return;
        }
        let handle = self.scroll.0.borrow().base_handle.clone();
        let max = handle.max_offset().y;
        let mut y = handle.offset().y - px(36. * 7.3);
        if -y > max && max > px(0.) {
            y = px(0.);
        }
        handle.set_offset(point(px(0.), y));
        window.request_animation_frame();
    }

    fn group_row(&self, ix: usize, gi: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let g = &self.data.groups[gi];
        // Filtering opens every group, so the arrow must say so too.
        let collapsed = self.collapsed[gi] && !self.filter.is_active();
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
                    .pb(px(3.))
                    .child(outline::chevron(!collapsed, 14., color)),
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
                    // The count sits at the far end, away from the name.
                    .ml_auto()
                    .pr(space::S)
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .whitespace_nowrap()
                    .child(SharedString::from(
                        match (self.filter.is_active(), g.items.len()) {
                            (true, _) => self.filtered_count(gi),
                            (false, 1) => "1 task".to_string(),
                            (false, n) => format!("{n} tasks"),
                        },
                    )),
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
        let cells = columns
            .iter()
            .enumerate()
            .map(|(n, c)| self.title_cell(sub, c, ix * 1024 + n, theme));
        div()
            .id(("row", ix))
            .h(theme.row_height)
            .w_full()
            .flex()
            .text_size(text_size::COLUMN)
            .text_color(theme.text)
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
                            .flex()
                            .items_center()
                            .gap(space::S)
                            .child(self.header_check(
                                ("check-head", ix),
                                if sub {
                                    self.subtask_ids_above(ix)
                                } else {
                                    self.group_ids(gi)
                                },
                            ))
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
        // Open by hand, or opened by the search to show matching subtasks.
        let open = self.expanded.contains(&it.id)
            || matches!(self.rows.get(ix + 1), Some(Row::SubHeader { .. }));
        let id = it.id;

        let name_cursor = self.selected == Some(id) && self.col == 0;
        let renaming = self
            .renaming
            .as_ref()
            .filter(|r| r.0 == id)
            .map(|r| r.1.clone());
        let mut name = div()
            .id(("name", ix))
            .relative()
            .when(name_cursor, |d| d.child(track_bounds(&self.cursor_bounds)))
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(space::S)
            .px(space::L)
            .cursor_pointer()
            // A click selects the task, and opens or closes its subtasks when it has
            // some. The task panel opens only from the expand button (or Enter).
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.selected = Some(id);
                this.col = 0;
                if kids > 0 {
                    this.toggle_subitems(id, cx);
                }
                cx.notify();
            }))
            .child(self.row_check(id, ix, SharedString::from(format!("task-row-{ix}"))))
            .when_some(renaming.clone(), |d, input| {
                d.child(
                    div()
                        .flex_1()
                        .min_w_0()
                        // Clicks in the box are the box's, not the row's.
                        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_action(
                            cx.listener(|this, _: &InputEscape, _, cx| {
                                this.finish_rename(false, cx)
                            }),
                        )
                        // No padding of its own: the text stays where the name was.
                        .child(crate::fields::bare_text_box(&input)),
                )
            })
            .when(renaming.is_none(), |d| {
                d.child(
                    div()
                        // Takes the room left, so a subtask count sits at the far end.
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        // A task shown only for its matching subtasks is dimmed.
                        .when(
                            !self.hits.is_empty() && !self.hits.contains_key(&item),
                            |d| d.text_color(theme.text_muted),
                        )
                        .child(search::highlighted(&it.name, self.hits.get(&item), theme)),
                )
            });
        // The full name on hover, when it may be cut off.
        if it.name.chars().count() > 40 {
            let full = it.name.clone();
            name = name.tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx));
        }
        let outline = self.view == ViewKind::Outline;
        if kids > 0 && outline && renaming.is_none() {
            name = name.child(
                div()
                    .flex_none()
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .child(SharedString::from(kids.to_string())),
            );
        }
        if kids > 0 && !outline && renaming.is_none() {
            name = name.child(
                div()
                    .id(("subitems", ix))
                    .flex_none()
                    .px(space::S)
                    .rounded(px(4.))
                    .text_size(text_size::META)
                    .text_color(if open { theme.accent } else { theme.text_muted })
                    .bg(theme.layer_hover())
                    .cursor_pointer()
                    .hover(|s| s.text_color(theme.text))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        // Only open the subitems, without the row click toggling them back.
                        cx.stop_propagation();
                        this.selected = Some(id);
                        this.toggle_subitems(id, cx)
                    }))
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(outline::chevron(
                        open,
                        11.,
                        if open { theme.accent } else { theme.text_muted },
                    ))
                    .child(SharedString::from(kids.to_string())),
            );
        }

        // On hover: rename, drag to a new place, open the task.
        let row_group = SharedString::from(format!("task-row-{ix}"));
        let name_text = it.name.clone();
        name = name.when(renaming.is_none(), |name| {
            name.child(
                // Over the end of the cell, only while the row is hovered: in the flow,
                // the hidden buttons would hold the count away from the far end.
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(space::S)
                    .pl(space::XS)
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .bg(theme.raised)
                    .invisible()
                    .group_hover(row_group.clone(), |s| s.visible())
                    .child(
                        row_button(
                            ("rename", ix),
                            gpui_kit::component::Icon::empty().path("tuesday/pencil.svg"),
                            "Rename",
                            row_group.clone(),
                            theme,
                        )
                        .on_click(cx.listener(
                            move |this, e: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                this.rename(item, e.position(), window, cx)
                            },
                        )),
                    )
                    .when(!sub, |d| {
                        d.child(
                            row_button(
                                ("drag", ix),
                                gpui_kit::component::Icon::empty().path("tuesday/grip.svg"),
                                "Drag to move",
                                row_group.clone(),
                                theme,
                            )
                            .cursor_grab()
                            .on_click(|_, _, cx| cx.stop_propagation())
                            .on_drag(
                                DraggedTask {
                                    id,
                                    name: name_text.clone(),
                                },
                                |task, _, _, cx| cx.new(|_| task.clone()),
                            ),
                        )
                    })
                    .child(
                        row_button(
                            ("open", ix),
                            gpui_kit::component::Icon::new(gpui_kit::component::IconName::Maximize),
                            "Open",
                            row_group.clone(),
                            theme,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.selected = Some(id);
                                cx.emit(BoardEvent::OpenTask(id));
                                cx.notify();
                            },
                        )),
                    ),
            )
        });

        // (width, own column index) per drawn column: the item's own columns in the
        // Table; the shared header in the Outline, where some columns aren't the item's.
        let slots: Vec<(f32, Option<usize>)> = columns
            .iter()
            .enumerate()
            .map(|(c, col)| (resize::width_of(&self.widths, sub, col), Some(c)))
            .collect();
        let cells: Vec<_> = slots
            .into_iter()
            .enumerate()
            .map(|(slot, (width, own))| {
                let Some(c) = own else {
                    return div()
                        .w(px(width))
                        .h_full()
                        .flex_none()
                        .border_l_1()
                        .border_color(theme.border)
                        .id(("cell", ix * 1024 + slot));
                };
                let (col, raw) = (&columns[c], &it.values[c]);
                let picker = self.pickers.get(id, c).cloned();
                let has_picker = picker.is_some();
                let shown = crate::prepared::cell(col.kind, raw, &col.settings, &self.data.ctx);
                // The picker, open or closed, draws the value; the cell keeps its colour.
                let picks = crate::cell_pickers::is_picker(col.kind);
                let v = &if picks {
                    CellView {
                        text: SharedString::default(),
                        ..shown.clone()
                    }
                } else {
                    shown.clone()
                };
                let editable = tuesday_columns::editable(col.kind) && !picks;
                let cursor = self.selected == Some(id) && self.col == slot + 1;
                // What a many-value cell shows: avatars for people, else the labels.
                let trigger = {
                    let (people, ctx, text) = match raw {
                        CellValue::People(p) => (p.clone(), self.data.ctx.clone(), shown.text),
                        _ => (vec![], self.data.ctx.clone(), shown.text),
                    };
                    let key = ix * 1024 + slot;
                    move |cx: &App| -> AnyElement {
                        if people.is_empty() {
                            div()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(text.clone())
                                .into_any_element()
                        } else {
                            let theme = cx.theme().clone();
                            avatars::avatars(("people", key), &people, &ctx, &theme)
                                .into_any_element()
                        }
                    }
                };
                let text_color = match v.fill {
                    Some(f) => tuesday_ui::theme::contrast::ink_on(f.color(theme)),
                    None => theme.text,
                };
                cell(width, v, theme)
                    // The cell being picked for is outlined, like the cell cursor.
                    .when(self.active_select == Some((id, c)), |d| {
                        d.relative().child(outline_overlay(2., theme.focus_ring))
                    })
                    .map(|d| {
                        let Some(state) = picker else {
                            return if picks {
                                d.child(crate::cell_pickers::closed(
                                    col.kind,
                                    trigger(cx),
                                    text_color,
                                ))
                            } else {
                                d
                            };
                        };
                        d.relative()
                            .group(crate::cell_pickers::CELL_GROUP)
                            .child(crate::cell_pickers::element(
                                &state,
                                text_color,
                                gpui_kit::component::Size::Medium,
                                // The row's height less its bottom line.
                                theme.row_height - px(1.),
                                crate::cell_pickers::Look::Cell,
                                "",
                                move |_, cx| trigger(cx),
                            ))
                            .child(crate::cell_pickers::hover_caret(text_color.opacity(0.7)))
                    })
                    .when(cursor, |d| {
                        d.relative()
                            .child(outline_overlay(1., theme.accent))
                            .child(track_bounds(&self.cursor_bounds))
                    })
                    .id(("cell", ix * 1024 + slot))
                    .when(may_cut_off(&v.text, width), |d| {
                        let full = v.text.clone();
                        d.tooltip(move |window, cx| Tooltip::new(full.clone()).build(window, cx))
                    })
                    .when(picks, |d| {
                        d.on_hover(cx.listener(move |this, over: &bool, _, cx| {
                            if *over {
                                this.pointed = Some((id, c));
                            } else if this.pointed == Some((id, c)) {
                                this.pointed = None;
                            } else {
                                return;
                            }
                            cx.notify();
                        }))
                    })
                    // A press that beats the picker's first frame still opens it.
                    .when(picks && !has_picker, |d| {
                        d.on_mouse_down(
                            gpui::MouseButton::Left,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, window, cx| {
                                this.open_picker((id, c), e.position, window, cx);
                            }),
                        )
                    })
                    .when(editable, |d| {
                        d.cursor_pointer()
                            .hover(|s| s.border_color(theme.accent))
                            .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                                this.edit_cell(item, c, e.position(), window, cx);
                                if let Some(ed) = &mut this.editor {
                                    ed.by_mouse = true;
                                }
                            }))
                    })
            })
            .collect();
        let selected = self.selected == Some(id);
        let theme_accent = theme.accent;
        div()
            .id(("row", ix))
            .group(row_group)
            // A task row takes a dragged task: it goes just above this one.
            .when(!sub, |d| {
                d.drag_over::<DraggedTask>(move |s, dragged, _, _| {
                    if dragged.id == id {
                        s
                    } else {
                        s.shadow(vec![gpui::BoxShadow {
                            color: theme_accent,
                            offset: gpui::point(px(0.), px(-2.)),
                            blur_radius: px(0.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                    }
                })
                .on_drop(cx.listener(
                    move |this, dragged: &DraggedTask, _, cx| {
                        if dragged.id != id {
                            // Show where it landed once it has moved.
                            this.flash_rows(
                                [dragged.id],
                                std::time::Duration::from_millis(200),
                                cx,
                            );
                            cx.emit(BoardEvent::Place {
                                item: dragged.id,
                                before: id,
                            });
                        }
                    },
                ))
            })
            .h(theme.row_height)
            .w_full()
            .flex()
            .text_size(text_size::CELL)
            .border_b_1()
            .border_color(theme.border)
            .bg(if selected {
                theme.layer_hover()
            } else {
                theme.layer()
            })
            .hover(|s| s.bg(theme.layer_hover()))
            .relative()
            // First, so the row's content draws over it.
            .children(self.flash.get(&id).map(|(round, hold)| {
                crate::motion::flash(
                    ("row-flash", *round as usize),
                    theme.accent.opacity(0.25),
                    *hold,
                    cx,
                )
            }))
            .child(
                div()
                    .w(px(NAME_WIDTH))
                    .flex_none()
                    .h_full()
                    .flex()
                    .when(!outline, |d| {
                        d.pl(if sub { px(36.) } else { px(0.) })
                            .child(div().w(px(6.)).h_full().flex_none().bg(color))
                    })
                    .when(outline, |d| {
                        let (last, parent_last) = outline::tree_pos(&self.rows, ix);
                        let depth = if sub { 2 } else { 1 };
                        d.items_center()
                            .child(outline::guides(depth, last, parent_last, theme))
                            .child(
                                outline::arrow((kids > 0).then_some(open), theme.text_muted)
                                    .id(("arrow", ix))
                                    .h_full()
                                    .flex()
                                    .items_center()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        cx.stop_propagation();
                                        this.selected = Some(id);
                                        this.toggle_subitems(id, cx)
                                    })),
                            )
                    })
                    .child(name),
            )
            .child(self.scrolling(cells))
            .into_any_element()
    }

    fn add_row(&self, ix: usize, gi: usize, theme: &Theme, cx: &mut Context<Self>) -> AnyElement {
        let color: Hsla = rgb(self.data.groups[gi].color).into();
        let typing = self
            .adding
            .as_ref()
            .filter(|a| a.0 == gi)
            .map(|a| a.1.clone());
        div()
            .id(("row", ix))
            .h(theme.row_height)
            .w_full()
            .flex()
            .text_size(text_size::CELL)
            .text_color(theme.text_muted)
            .border_b_1()
            .border_color(theme.border)
            .when(self.view != ViewKind::Outline, |d| {
                d.child(
                    div()
                        .w(px(6.))
                        .h_full()
                        .bg(color.opacity(0.5))
                        .rounded_bl(px(4.)),
                )
            })
            // In the Outline, "+ Add task" sits where the group's task names start.
            .when(self.view == ViewKind::Outline, |d| {
                d.pl(px(outline::INDENT + 4.))
            })
            .when_some(typing.clone(), |d, input| {
                d.child(self.add_box(&input, theme, cx))
            })
            .when(typing.is_none(), |d| {
                d.child(
                    div()
                        .id(("add", ix))
                        .px(space::L)
                        .h_full()
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.text))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            this.start_adding(gi, window, cx)
                        }))
                        .child("+ Add task"),
                )
            })
            .into_any_element()
    }

    /// The add row while typing: a text box where "+ Add task" was.
    fn add_box(
        &self,
        input: &Entity<InputState>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        div()
            .w(px(NAME_WIDTH))
            .flex_none()
            .h_full()
            .relative()
            .flex()
            .items_center()
            .px(space::L)
            .text_color(theme.text)
            .bg(theme.layer())
            .child(outline_overlay(1., theme.accent))
            // Clicks in the box are the box's.
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_action(cx.listener(|this, _: &InputEscape, _, cx| this.stop_adding(cx)))
            .child(div().flex_1().child(crate::fields::bare_text_box(input)))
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

/// An outline drawn over a cell, taking no space, so the cell's text doesn't move.
fn outline_overlay(width: f32, color: Hsla) -> gpui::Div {
    div()
        .absolute()
        .inset_0()
        .border(px(width))
        .border_color(color)
}

/// A task being dragged to a new place.
/// Tasks whose name or values differ between two copies of a board, new ones excluded.
fn changed_tasks(old: &PreparedBoard, new: &PreparedBoard) -> Vec<Id> {
    new.items
        .iter()
        .filter(|n| {
            old.by_id
                .get(&n.id)
                .is_some_and(|&i| old.items[i].name != n.name || old.items[i].values != n.values)
        })
        .map(|n| n.id)
        .collect()
}

#[derive(Clone)]
pub struct DraggedTask {
    id: Id,
    name: SharedString,
}

impl Render for DraggedTask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .px(space::M)
            .py(space::XS)
            .max_w(px(320.))
            .rounded(px(6.))
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border_strong)
            .shadow_lg()
            .text_size(text_size::CELL)
            .text_color(theme.text)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(self.name.clone())
    }
}

/// A small icon button that shows when its row is hovered.
fn row_button(
    id: impl Into<gpui::ElementId>,
    icon: gpui_kit::component::Icon,
    tip: &'static str,
    group: SharedString,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .size(px(22.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .text_color(theme.text_muted)
        .invisible()
        .group_hover(group, |s| s.visible())
        .hover(|s| s.bg(theme.selected).text_color(theme.text))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
        .child(icon.size(px(13.)))
}

/// A mouse click at a window position, as if made by the user.
pub(crate) fn click_at(position: Point<Pixels>, window: &mut Window, cx: &mut App) {
    use gpui::{MouseButton, MouseDownEvent, MouseUpEvent, PlatformInput};
    let down = MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Default::default(),
        click_count: 1,
        first_mouse: false,
    };
    window.dispatch_event(PlatformInput::MouseDown(down), cx);
    let up = MouseUpEvent {
        button: MouseButton::Left,
        position,
        modifiers: Default::default(),
        click_count: 1,
    };
    window.dispatch_event(PlatformInput::MouseUp(up), cx);
}

/// An invisible layer that records its parent's window bounds when painted.
pub(crate) fn track_bounds(
    store: &std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<Pixels>>>>,
) -> impl IntoElement {
    let store = store.clone();
    gpui::canvas(move |b, _, _| store.set(Some(b)), |_, _, _, _| {})
        .absolute()
        .top_0()
        .left_0()
        .size_full()
}

thread_local! {
    /// A press on a drag strip that has not moved yet (one window, so one flag).
    static DRAG_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// An area that moves the window when dragged and zooms it on double-click, like a
/// title bar (the window draws its own: see `TitlebarOptions` in main.rs).
///
/// The move starts on the first mouse move after a press, as Zed does. Starting it
/// inside the mouse-down handler runs macOS's drag loop while the click is still
/// being handled, which can crash.
pub fn drag_strip(id: &'static str) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .on_mouse_down(gpui::MouseButton::Left, |e, window, _| {
            if e.click_count == 2 {
                DRAG_PENDING.set(false);
                window.titlebar_double_click();
            } else {
                DRAG_PENDING.set(true);
            }
        })
        .on_mouse_up(gpui::MouseButton::Left, |_, _, _| DRAG_PENDING.set(false))
        .on_mouse_down_out(|_, _, _| DRAG_PENDING.set(false))
        .on_mouse_move(|e, window, _| {
            if DRAG_PENDING.get() && e.pressed_button == Some(gpui::MouseButton::Left) {
                DRAG_PENDING.set(false);
                window.start_window_move();
            }
        })
}

/// Whether text is likely too wide for a cell (about 7.5 px a character at 14 px).
fn may_cut_off(text: &str, width: f32) -> bool {
    text.chars().count() as f32 * 7.5 > width - 24.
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
    // No box when there is no text: its padding would push a picker off centre.
    let text = (!v.text.is_empty()).then(|| {
        div()
            .px(space::S)
            .overflow_hidden()
            .whitespace_nowrap()
            .text_ellipsis()
            .child(v.text.clone())
    });
    let base = if v.centered {
        base.justify_center()
    } else {
        base
    };
    match v.fill {
        Some(fill) => base
            .bg(fill.color(theme))
            .text_color(tuesday_ui::theme::contrast::ink_on(fill.color(theme)))
            .justify_center()
            .children(text),
        None => base.children(text),
    }
}

impl Render for BoardView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(done) = self.on_first_frame.take() {
            window.on_next_frame(done);
        }
        self.cursor_bounds.set(None);
        if !self.data.partial
            && let Some(done) = self.on_full_frame.take()
        {
            window.on_next_frame(done);
        }
        self.bench_frame(window, cx);
        let theme = cx.theme().clone();
        let columns = (self.view == ViewKind::Columns).then(|| self.columns_body(window, cx));
        let d = &self.data;
        let mut list = uniform_list(
            "board-rows",
            self.rows.len(),
            cx.processor(Self::render_rows),
        )
        .track_scroll(&self.scroll)
        .flex_1();
        // A sideways swipe moves the columns, not the list.
        list.interactivity().base_style.restrict_scroll_to_axis = Some(true);

        if std::mem::take(&mut self.refocus) {
            window.focus(&self.focus, cx);
        }
        let chips = self.filter_chips(&theme, cx);
        div()
            .key_context("Board")
            .on_drag_move(cx.listener(Self::on_resize_move))
            .on_drop(cx.listener(Self::on_resize_drop))
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::next_row))
            .on_action(cx.listener(Self::prev_row))
            .on_action(cx.listener(Self::next_col))
            .on_action(cx.listener(Self::prev_col))
            .on_action(cx.listener(Self::open_row))
            .on_action(cx.listener(Self::edit_current))
            .on_action(cx.listener(Self::toggle))
            .on_action(cx.listener(Self::collapse_group))
            .on_action(cx.listener(Self::collapse_all))
            .on_action(cx.listener(Self::toggle_subitems_key))
            .on_action(cx.listener(Self::new_task))
            .on_action(cx.listener(|b, _: &CheckRow, _, cx| b.check_current(cx)))
            .on_action(cx.listener(Self::start_search))
            .on_action(cx.listener(Self::person_filter))
            .on_action(cx.listener(Self::status_filter))
            .on_action(cx.listener(Self::clear_filters))
            .on_action(cx.listener(Self::view_table))
            .on_action(cx.listener(Self::view_outline))
            .on_action(cx.listener(Self::view_columns))
            .on_action(cx.listener(Self::focus_preview))
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .px(space::XL)
                    // The window's title bar sits above, so little space is needed here.
                    .pt(space::XS)
                    .pb(space::M)
                    .flex()
                    .items_end()
                    .gap(space::L)
                    .child(
                        drag_strip("board-title")
                            .text_size(text_size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(SharedString::from(d.board.name.clone())),
                    )
                    .child(chips)
                    // The fold button and the views: one pair of matching controls.
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(space::S)
                            .when(self.view != ViewKind::Columns, |d| {
                                d.child(self.fold_button(&theme, cx))
                            })
                            .child(self.view_switcher(&theme, cx)),
                    ),
            )
            .when_some(columns, |d, body| d.child(body))
            .when(self.view != ViewKind::Columns, |d| {
                d.child(
                    div()
                        .id("board-scroll")
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .px(space::XL)
                        .on_scroll(cx.listener(Self::on_scroll))
                        .when(self.view == ViewKind::Outline, |d| {
                            d.child(self.outline_header(&theme))
                        })
                        .child(list),
                )
            })
            .children(self.bulk_bar(&theme, cx))
            .children(self.editor.as_ref().map(|e| {
                e.render(cx, |this: &mut Self, _, cx| {
                    this.editor = None;
                    this.refocus = true;
                    cx.notify();
                })
            }))
    }
}

impl BoardView {
    /// Search box (while searching) and the active filters, each with a ×.
    fn filter_chips(&self, theme: &Theme, cx: &mut Context<Self>) -> gpui::Div {
        let chip = |id: &'static str, label: SharedString, cx: &mut Context<Self>| {
            div()
                .id(id)
                .px(space::M)
                .py(space::XXS)
                .rounded(px(10.))
                .bg(theme.layer_hover())
                .text_size(text_size::META)
                .cursor_pointer()
                .hover(|s| s.text_color(theme.accent))
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    match id {
                        "chip-person" => this.filter.person = None,
                        "chip-status" => this.filter.status = None,
                        _ => {
                            this.filter.text.clear();
                            this.search = None;
                            this.searching = false;
                        }
                    }
                    this.rebuild_rows();
                    cx.notify();
                }))
                .child(label)
        };
        let mut row = div()
            .ml_auto()
            .flex()
            .gap(space::S)
            .items_center()
            .pb(space::XXS);
        if let Some(input) = self.search.clone().filter(|_| self.searching) {
            row = row.child(
                div()
                    // Esc ends the search; ↓ goes into the results, keeping it.
                    .on_action(
                        cx.listener(|this, _: &InputEscape, _, cx| this.end_search(true, cx)),
                    )
                    .capture_action(cx.listener(|this, _: &InputDown, _, cx| {
                        cx.stop_propagation();
                        this.end_search(false, cx)
                    }))
                    .w(px(240.))
                    .child(crate::fields::search_box(&input, theme)),
            );
        }
        if let Some(count) = self.match_counter() {
            row = row.child(
                div()
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .whitespace_nowrap()
                    .child(SharedString::from(count)),
            );
        }
        if !self.searching && !self.filter.text.is_empty() {
            row = row.child(chip(
                "chip-text",
                format!("“{}” ×", self.filter.text).into(),
                cx,
            ));
        }
        if let Some((_, name)) = &self.filter.person {
            row = row.child(chip("chip-person", format!("{name} ×").into(), cx));
        }
        if let Some((_, _, name)) = &self.filter.status {
            row = row.child(chip("chip-status", format!("{name} ×").into(), cx));
        }
        row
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

/// A test run (`TUESDAY_BENCH`, used by `scripts/shoot.sh`): it shares the real
/// database, so nothing it does may be saved.
pub(crate) fn is_test_run() -> bool {
    std::env::var_os("TUESDAY_BENCH").is_some()
}

/// The kit sends `Blur` also when another app comes to the front, while the box
/// keeps its focus. Only a real move away (a click elsewhere) should save.
fn really_left(input: &Entity<InputState>, window: &Window, cx: &App) -> bool {
    !input.read(cx).focus_handle(cx).is_focused(window)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prepared::ItemView;

    fn item(name: &str, values: Vec<CellValue>) -> ItemView {
        ItemView {
            id: 1,
            board_id: 1,
            parent: None,
            name: name.to_string().into(),
            values,
        }
    }

    #[test]
    fn filters_combine() {
        let it = item(
            "Fix Mombasa transfer",
            vec![
                CellValue::Status(2),
                CellValue::People(vec![PersonRef::Person(7)]),
            ],
        );
        let mut f = Filter::default();
        assert!(f.matches(&it) && !f.is_active());
        // Typed text is matched by the search (which reaches subtasks), not here.
        f.text = "nairobi".into();
        assert!(f.matches(&it) && f.is_active());
        f.person = Some((7, "Ann".into()));
        assert!(f.matches(&it));
        f.status = Some((0, 2, "Done".into()));
        assert!(f.matches(&it));
        f.status = Some((0, 3, "Stuck".into()));
        assert!(!f.matches(&it), "every filter must match");
        f.status = None;
        f.person = Some((8, "Bo".into()));
        assert!(!f.matches(&it));
    }
}
