//! ⌘K: one list of actions, boards and tasks, filtered as you type, drawn with GPUI
//! Kit's `Command`. Boards and tasks come from the workspace of the board on show. The list is built on a background thread whenever tasks are
//! re-read, so opening it only shares it; filtering stays ours (11k+ tasks).
//!
//! "Search this workspace" and "Search this board" turn the palette into a search
//! of that scope: a chip in the search box names it, and the results are tasks and
//! subtasks with the matched letters marked and where each one sits. Picking one
//! jumps to it on its board. Backspace in an empty box, or Esc, drops the chip.
//!
//! The kit's own search field has no room for a chip, so the palette draws its
//! own (a standard text box from `fields.rs`) and drives the kit list from it.

use std::{collections::HashMap, sync::Arc};

use gpui::{
    Action, App, Context, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use gpui_kit::component::{
    Icon, IconName, IndexPath,
    command::{Command as KitCommand, CommandItem, CommandState},
    input::{Enter as InputEnter, Escape as InputEscape, InputEvent, InputState, MoveDown, MoveUp},
};
use tuesday_core::Id;
use tuesday_store::{Sidebar, TaskRef};
use tuesday_ui::theme::{ActiveTheme as _, Theme, space, text_size};

use crate::board::{self, search};

/// What a palette entry does.
#[derive(Clone, Copy)]
pub enum Command {
    Refresh,
    OpenSettings,
    ToggleSidebar,
    TogglePin,
    /// Run a board shortcut.
    Board(BoardCommand),
    OpenBoard(Id),
    OpenTask {
        board: Id,
        item: Id,
    },
    /// Narrow the palette to searching one workspace or board.
    Scope(ScopeKind),
    /// Go to a task or subtask on its board and highlight it.
    Reveal {
        board: Id,
        item: Id,
    },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum ScopeKind {
    Board,
    Workspace,
}

#[derive(Clone, Copy)]
pub enum BoardCommand {
    Search,
    Person,
    Status,
    Clear,
    New,
    CollapseAll,
    Subitems,
    ViewTable,
    ViewOutline,
    ViewColumns,
}

impl BoardCommand {
    pub fn action(self) -> Box<dyn Action> {
        match self {
            Self::Search => Box::new(board::Search),
            Self::Person => Box::new(board::PersonFilter),
            Self::Status => Box::new(board::StatusFilter),
            Self::Clear => Box::new(board::ClearFilters),
            Self::New => Box::new(board::NewTask),
            Self::CollapseAll => Box::new(board::CollapseAll),
            Self::Subitems => Box::new(board::ToggleSubitems),
            Self::ViewTable => Box::new(board::ViewTable),
            Self::ViewOutline => Box::new(board::ViewOutline),
            Self::ViewColumns => Box::new(board::ViewColumns),
        }
    }
}

/// A task or subtask, for scoped search.
struct TaskEntry {
    id: Id,
    board: Id,
    parent: Option<Id>,
    name: SharedString,
    group: SharedString,
}

/// Everything the palette lists, ready to show.
pub struct PaletteIndex {
    labels: Vec<SharedString>,
    details: Vec<SharedString>,
    /// Lowercased "label detail", for filtering.
    haystack: Vec<String>,
    commands: Vec<Command>,
    /// The workspace each entry belongs to (boards and tasks); `None` for commands,
    /// which show everywhere.
    entry_ws: Vec<Option<Option<Id>>>,
    /// Every task and subtask, for scoped search.
    tasks: Vec<TaskEntry>,
    task_at: HashMap<Id, usize>,
    /// Board id → (name, workspace).
    boards: HashMap<Id, (SharedString, Option<Id>)>,
    /// Workspace id (None: the main workspace) → name.
    workspaces: HashMap<Option<Id>, SharedString>,
}

/// Rows shown at once; typing narrows them.
const SHOWN: usize = 60;

/// Indexes of the entries whose text holds every word of `query` (lowercased).
pub fn filter(haystack: &[String], query: &str) -> Vec<usize> {
    let words: Vec<&str> = query.split_whitespace().collect();
    haystack
        .iter()
        .enumerate()
        .filter(|(_, h)| words.iter().all(|w| h.contains(w)))
        .map(|(i, _)| i)
        .collect()
}

impl PaletteIndex {
    /// Build off the main thread: 100k tasks take ~25 ms.
    pub fn build(sidebar: &Sidebar, tasks: &[TaskRef]) -> Self {
        let n = tasks.len() + sidebar.boards.len() + 16;
        let mut this = Self {
            labels: Vec::with_capacity(n),
            details: Vec::with_capacity(n),
            haystack: Vec::with_capacity(n),
            commands: Vec::with_capacity(n),
            entry_ws: Vec::with_capacity(n),
            tasks: Vec::with_capacity(tasks.len()),
            task_at: HashMap::with_capacity(tasks.len()),
            boards: HashMap::new(),
            workspaces: HashMap::new(),
        };
        let add = |this: &mut Self, label: SharedString, detail: SharedString, c: Command| {
            this.haystack
                .push(format!("{label} {detail}").to_lowercase());
            this.labels.push(label);
            this.details.push(detail);
            this.commands.push(c);
            this.entry_ws.push(None);
        };
        add(
            &mut this,
            "Search this workspace".into(),
            "Tasks and subtasks".into(),
            Command::Scope(ScopeKind::Workspace),
        );
        add(
            &mut this,
            "Search this board".into(),
            "Tasks and subtasks".into(),
            Command::Scope(ScopeKind::Board),
        );
        use BoardCommand as B;
        for (label, key, c) in [
            ("Filter this board", "/", B::Search),
            ("Show tasks of a person", "p", B::Person),
            ("Show tasks with a status", "s", B::Status),
            ("Clear filters", "esc", B::Clear),
            ("New task", "n", B::New),
            ("Collapse or expand all groups", "⇧X", B::CollapseAll),
            ("Show or hide subitems", "o", B::Subitems),
            ("Table view", "⌘1", B::ViewTable),
            ("Outline view", "⌘2", B::ViewOutline),
            ("Columns view", "⌘3", B::ViewColumns),
        ] {
            add(&mut this, label.into(), key.into(), Command::Board(c));
        }
        add(
            &mut this,
            "Refresh from monday".into(),
            "⌘R".into(),
            Command::Refresh,
        );
        add(
            &mut this,
            "Settings".into(),
            "⌘,".into(),
            Command::OpenSettings,
        );
        add(
            &mut this,
            "Show or hide sidebar".into(),
            "⌘\\".into(),
            Command::ToggleSidebar,
        );
        add(
            &mut this,
            "Pin or unpin this board".into(),
            "".into(),
            Command::TogglePin,
        );
        for w in &sidebar.workspaces {
            this.workspaces.insert(Some(w.id), w.name.clone().into());
        }
        this.workspaces.insert(None, "Main workspace".into());
        for b in &sidebar.boards {
            let name = SharedString::from(b.name.clone());
            this.boards.insert(b.id, (name.clone(), b.workspace_id));
            add(&mut this, name, "Board".into(), Command::OpenBoard(b.id));
            *this.entry_ws.last_mut().unwrap() = Some(b.workspace_id);
        }
        for t in tasks {
            let name = SharedString::from(t.name.clone());
            this.task_at.insert(t.id, this.tasks.len());
            this.tasks.push(TaskEntry {
                id: t.id,
                board: t.board_id,
                parent: t.parent_id,
                name: name.clone(),
                group: t.group.clone().into(),
            });
            // The everyday list holds tasks; subtasks come up in scoped search.
            if t.parent_id.is_none() {
                let (board, ws) = this
                    .boards
                    .get(&t.board_id)
                    .map(|b| (b.0.clone(), b.1))
                    .unwrap_or_default();
                add(
                    &mut this,
                    name,
                    board,
                    Command::OpenTask {
                        board: t.board_id,
                        item: t.id,
                    },
                );
                *this.entry_ws.last_mut().unwrap() = Some(ws);
            }
        }
        this
    }

    /// Entries matching `query` (lowercased), keeping boards and tasks to `workspace`
    /// when one is given; commands always stay.
    fn filter_in(&self, query: &str, workspace: Option<Option<Id>>) -> Vec<usize> {
        let mut found = filter(&self.haystack, query);
        if let Some(ws) = workspace {
            found.retain(|&i| self.entry_ws[i].is_none_or(|w| w == ws));
        }
        found
    }

    /// Tasks and subtasks in a scope that match `query`, best first.
    fn search(&self, scope: &Scope, query: &str) -> Vec<(usize, search::Hit)> {
        let words = search::words(query);
        if words.is_empty() {
            return vec![];
        }
        let mut hits: Vec<(usize, search::Hit)> = self
            .tasks
            .iter()
            .enumerate()
            .filter(|(_, t)| self.in_scope(scope, t.board))
            .filter_map(|(i, t)| search::find(&t.name, &words).map(|h| (i, h)))
            .collect();
        // Best score first; ties keep board order.
        hits.sort_by(|a, b| b.1.score.cmp(&a.1.score).then(a.0.cmp(&b.0)));
        hits.truncate(SHOWN);
        hits
    }

    fn in_scope(&self, scope: &Scope, board: Id) -> bool {
        match scope.kind {
            ScopeKind::Board => Some(board) == scope.board,
            ScopeKind::Workspace => self
                .boards
                .get(&board)
                .is_some_and(|(_, ws)| *ws == scope.workspace),
        }
    }

    /// Where a task sits: "Board › Group › Parent task" (the board left out when
    /// searching one board).
    fn place(&self, task: &TaskEntry, with_board: bool) -> SharedString {
        let mut parts: Vec<SharedString> = vec![];
        if with_board && let Some((name, _)) = self.boards.get(&task.board) {
            parts.push(name.clone());
        }
        if !task.group.is_empty() {
            parts.push(task.group.clone());
        }
        if let Some(p) = task.parent.and_then(|p| self.task_at.get(&p)) {
            parts.push(self.tasks[*p].name.clone());
        }
        parts.join("  ›  ").into()
    }
}

/// The workspace or board a scoped search covers.
#[derive(Clone)]
struct Scope {
    kind: ScopeKind,
    board: Option<Id>,
    workspace: Option<Id>,
    label: SharedString,
}

pub enum PaletteEvent {
    Run(Command),
    Dismissed,
}

pub struct Palette {
    state: Entity<CommandState>,
    input: Entity<InputState>,
    _input_events: Subscription,
    index: Arc<PaletteIndex>,
    /// The board on show, for "this board" and "this workspace".
    current: Option<Id>,
    scope: Option<Scope>,
    /// Matches of the current query, best first (index order).
    matches: Vec<usize>,
    /// Scoped search results: task index and its match.
    hits: Vec<(usize, search::Hit)>,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    pub fn new(
        index: Arc<PaletteIndex>,
        current: Option<Id>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let state = cx.new(|cx| CommandState::new(window, cx));
        let input = cx.new(|cx| InputState::new(window, cx));
        let events = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, window, cx| {
            match e {
                InputEvent::Change => {
                    let q = input.read(cx).value().to_string();
                    this.set_query(&q, cx);
                    // The highlight goes back to the top as the list changes.
                    let first = (this.row_count() > 0).then(|| IndexPath::new(0).section(0));
                    this.state
                        .update(cx, |s, cx| s.set_selected_index(first, window, cx));
                }
                InputEvent::PressEnter { .. } => {
                    let row = this.state.read(cx).selected_index().map_or(0, |i| i.row);
                    this.run(row, window, cx);
                }
                _ => {}
            }
        });
        let mut this = Self {
            state,
            input,
            _input_events: events,
            index,
            current,
            scope: None,
            matches: vec![],
            hits: vec![],
        };
        this.set_query("", cx);
        this
    }

    /// Filter for a query (typing, or the speed benchmark).
    pub fn set_query(&mut self, q: &str, cx: &mut Context<Self>) {
        match &self.scope {
            Some(scope) => self.hits = self.index.search(scope, q),
            // The everyday list covers the workspace of the board on show.
            None => {
                let ws = self
                    .current
                    .and_then(|b| self.index.boards.get(&b))
                    .map(|(_, ws)| *ws);
                self.matches = self.index.filter_in(&q.to_lowercase(), ws)
            }
        }
        cx.notify();
    }

    pub fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn row_count(&self) -> usize {
        match self.scope {
            Some(_) => self.hits.len(),
            None => self.matches.len().min(SHOWN),
        }
    }

    fn run(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.scope.is_some() {
            if let Some((t, _)) = self.hits.get(row) {
                let t = &self.index.tasks[*t];
                cx.emit(PaletteEvent::Run(Command::Reveal {
                    board: t.board,
                    item: t.id,
                }));
            }
            return;
        }
        let Some(&i) = self.matches.get(row) else {
            return;
        };
        match self.index.commands[i] {
            Command::Scope(kind) => self.enter_scope(kind, window, cx),
            c => cx.emit(PaletteEvent::Run(c)),
        }
    }

    /// Turn the palette into a search of the board on show, or of its workspace.
    fn enter_scope(&mut self, kind: ScopeKind, window: &mut Window, cx: &mut Context<Self>) {
        let board = self.current;
        let workspace = board
            .and_then(|b| self.index.boards.get(&b))
            .and_then(|(_, ws)| *ws);
        let label = match kind {
            ScopeKind::Board => board
                .and_then(|b| self.index.boards.get(&b))
                .map(|(n, _)| n.clone()),
            ScopeKind::Workspace => self.index.workspaces.get(&workspace).cloned(),
        };
        let Some(label) = label else { return };
        self.scope = Some(Scope {
            kind,
            board,
            workspace,
            label,
        });
        self.clear_query(window, cx);
    }

    fn leave_scope(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.scope = None;
        self.hits.clear();
        self.clear_query(window, cx);
    }

    fn clear_query(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |s, cx| s.set_value("", window, cx));
        self.set_query("", cx);
        let first = (self.row_count() > 0).then(|| IndexPath::new(0).section(0));
        self.state
            .update(cx, |s, cx| s.set_selected_index(first, window, cx));
    }

    /// ↑ / ↓ in the search box move the highlight in the list.
    fn step(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        let n = self.row_count();
        if n == 0 {
            return;
        }
        let at = self
            .state
            .read(cx)
            .selected_index()
            .map_or(-1, |i| i.row as isize);
        let next = (at + delta).clamp(0, n as isize - 1) as usize;
        self.state.update(cx, |s, cx| {
            s.set_selected_index(Some(IndexPath::new(next).section(0)), window, cx)
        });
    }

    /// One scoped result: the name with its matched letters, and where it sits.
    fn result_item(&self, task: usize, hit: &search::Hit, theme: &Theme) -> CommandItem {
        let t = &self.index.tasks[task];
        let with_board = self
            .scope
            .as_ref()
            .is_some_and(|s| s.kind == ScopeKind::Workspace);
        let place = self.index.place(t, with_board);
        let (name, hit, sub) = (t.name.clone(), hit.clone(), t.parent.is_some());
        let theme = theme.clone();
        CommandItem::new().label(name.clone()).child(move |_, _| {
            let mut line = div()
                .flex()
                .items_center()
                .gap(space::XS)
                .min_w_0()
                .text_color(theme.text);
            if sub {
                // A subtask: the corner arrow says "inside the task below".
                line = line.child(
                    Icon::empty()
                        .path("tuesday/corner-down-right.svg")
                        .size(px(13.))
                        .text_color(theme.text_muted),
                );
            }
            line = line.child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(search::highlighted(&name, Some(&hit), &theme)),
            );
            div()
                .w_full()
                .py(space::XXS)
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(line)
                .child(
                    div()
                        .text_size(text_size::META)
                        .text_color(theme.text_muted)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(place.clone()),
                )
        })
    }

    /// The search box, with the scope chip in front while searching a scope.
    fn search_row(&self, theme: &Theme, cx: &mut Context<Self>) -> impl IntoElement {
        let chip = self.scope.as_ref().map(|s| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(space::XS)
                .px(space::S)
                .py(px(1.))
                .rounded(px(4.))
                .bg(theme.accent.opacity(0.18))
                .text_color(theme.accent)
                .text_size(text_size::META)
                .child(
                    Icon::new(match s.kind {
                        ScopeKind::Board => IconName::LayoutDashboard,
                        ScopeKind::Workspace => IconName::Folder,
                    })
                    .size(px(12.)),
                )
                .child(s.label.clone())
        });
        let input = match chip {
            Some(chip) => crate::fields::text_box(&self.input).prefix(
                div()
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .child(crate::fields::search_icon(theme))
                    .child(chip),
            ),
            None => crate::fields::search_box(&self.input, theme),
        };
        div()
            .p(space::S)
            .border_b_1()
            .border_color(theme.border)
            .capture_action(cx.listener(|this, _: &MoveUp, window, cx| {
                cx.stop_propagation();
                this.step(-1, window, cx)
            }))
            .capture_action(cx.listener(|this, _: &MoveDown, window, cx| {
                cx.stop_propagation();
                this.step(1, window, cx)
            }))
            // Backspace in an empty box drops the chip.
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "backspace"
                    && this.scope.is_some()
                    && this.input.read(cx).value().is_empty()
                {
                    cx.stop_propagation();
                    this.leave_scope(window, cx);
                }
            }))
            // The box passes Enter on (it runs the highlighted row through
            // PressEnter); stop it here, or the dialog takes it as "close".
            .on_action(|_: &InputEnter, _, cx| cx.stop_propagation())
            // Esc drops the chip first, then closes the palette.
            .on_action(cx.listener(|this, _: &InputEscape, window, cx| {
                if this.scope.is_some() {
                    this.leave_scope(window, cx);
                } else {
                    cx.emit(PaletteEvent::Dismissed);
                }
            }))
            .child(input)
    }
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let placeholder = if self.scope.is_some() {
            "Search tasks and subtasks"
        } else {
            "Type a command, board or task"
        };
        self.input
            .update(cx, |s, cx| s.set_placeholder(placeholder, window, cx));
        let items: Vec<CommandItem> = match &self.scope {
            Some(_) => self
                .hits
                .iter()
                .map(|(t, h)| self.result_item(*t, h, &theme))
                .collect(),
            None => self
                .matches
                .iter()
                .take(SHOWN)
                .map(|&i| {
                    let (label, detail) =
                        (self.index.labels[i].clone(), self.index.details[i].clone());
                    let muted = theme.text_muted;
                    let scope = matches!(self.index.commands[i], Command::Scope(_));
                    CommandItem::new().label(label.clone()).child(move |_, _| {
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap(space::M)
                            // Every row keeps the icon's room, so all the labels line up.
                            .child(div().size(px(13.)).flex_none().when(scope, |d| {
                                d.child(Icon::new(IconName::Search).size(px(13.)).text_color(muted))
                            }))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(label.clone()),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(text_size::META)
                                    .text_color(muted)
                                    .child(detail.clone()),
                            )
                    })
                })
                .collect(),
        };
        let empty: SharedString = match &self.scope {
            Some(s) if self.input.read(cx).value().trim().is_empty() => {
                format!("Type to search tasks and subtasks in {}", s.label).into()
            }
            Some(_) => "No tasks or subtasks match".into(),
            None => "Nothing matches".into(),
        };
        let me = cx.weak_entity();
        let (c, x) = (me.clone(), me);
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(self.search_row(&theme, cx))
            .child(
                KitCommand::new(&self.state)
                    // Our own search box above; our own filtering (11k+ tasks).
                    .searchable(false)
                    .filterable(false)
                    .bordered(false)
                    .max_h(px(440.))
                    .items(items)
                    .empty(move |_, _, cx| {
                        div()
                            .p(space::L)
                            .text_size(text_size::META)
                            .text_color(cx.theme().text_muted)
                            .child(empty.clone())
                    })
                    .on_confirm(move |ix, window, cx| {
                        c.update(cx, |p, cx| p.run(ix.row, window, cx)).ok();
                    })
                    .on_cancel(move |_, cx| {
                        x.update(cx, |_, cx| cx.emit(PaletteEvent::Dismissed)).ok();
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuesday_core::{Board, BoardKind, Workspace};

    fn board(id: Id, workspace_id: Option<Id>, name: &str) -> Board {
        Board {
            id,
            workspace_id,
            name: name.into(),
            kind: BoardKind::Board,
            items_count: None,
            parent_board_id: None,
            position: 0,
        }
    }

    #[test]
    fn every_word_must_match_in_any_order() {
        let h: Vec<String> = ["fix mombasa transfer", "mombasa hotel", "nairobi"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(filter(&h, ""), vec![0, 1, 2]);
        assert_eq!(filter(&h, "mombasa"), vec![0, 1]);
        assert_eq!(filter(&h, "transfer mom"), vec![0]);
        assert!(filter(&h, "zzz").is_empty());
    }

    fn task(id: Id, board: Id, parent: Option<Id>, name: &str, group: &str) -> TaskRef {
        TaskRef {
            id,
            board_id: board,
            name: name.into(),
            parent_id: parent,
            group: group.into(),
        }
    }

    #[test]
    fn everyday_list_keeps_to_the_current_workspace() {
        let sidebar = Sidebar {
            workspaces: vec![Workspace {
                id: 7,
                name: "Ops".into(),
                kind: "open".into(),
            }],
            boards: vec![board(1, Some(7), "Launch"), board(3, None, "Elsewhere")],
        };
        let index = PaletteIndex::build(
            &sidebar,
            &[
                task(10, 1, None, "Press release", ""),
                task(30, 3, None, "Press kit", ""),
            ],
        );
        let shown = |ws| -> Vec<SharedString> {
            index
                .filter_in("", ws)
                .into_iter()
                .map(|i| index.labels[i].clone())
                .collect()
        };
        let ops = shown(Some(Some(7)));
        assert!(ops.contains(&"Launch".into()) && ops.contains(&"Press release".into()));
        assert!(!ops.contains(&"Elsewhere".into()) && !ops.contains(&"Press kit".into()));
        assert!(ops.contains(&"Settings".into()), "commands stay");
        let main = shown(Some(None));
        assert!(main.contains(&"Press kit".into()) && !main.contains(&"Launch".into()));
        assert_eq!(
            shown(None).len(),
            index.labels.len(),
            "no board open: everything"
        );
    }

    #[test]
    fn scoped_search_finds_subtasks_and_says_where_they_sit() {
        let sidebar = Sidebar {
            workspaces: vec![Workspace {
                id: 7,
                name: "Ops".into(),
                kind: "open".into(),
            }],
            boards: vec![
                board(1, Some(7), "Launch"),
                board(2, Some(7), "Hiring"),
                board(3, None, "Elsewhere"),
            ],
        };
        let index = PaletteIndex::build(
            &sidebar,
            &[
                task(10, 1, None, "Write the press release", "This week"),
                task(11, 1, Some(10), "Press photos", "This week"),
                task(20, 2, None, "Press interviews", "Open roles"),
                task(30, 3, None, "Press kit", "Later"),
            ],
        );
        let ws = Scope {
            kind: ScopeKind::Workspace,
            board: Some(1),
            workspace: Some(7),
            label: "Ops".into(),
        };
        let found: Vec<Id> = index
            .search(&ws, "press")
            .iter()
            .map(|(t, _)| index.tasks[*t].id)
            .collect();
        assert!(found.contains(&11), "subtasks are found");
        assert!(found.contains(&20), "every board in the workspace");
        assert!(!found.contains(&30), "but not other workspaces");

        let board = Scope {
            kind: ScopeKind::Board,
            ..ws
        };
        let found: Vec<Id> = index
            .search(&board, "press")
            .iter()
            .map(|(t, _)| index.tasks[*t].id)
            .collect();
        assert_eq!(found.len(), 2, "only this board: {found:?}");

        let sub = &index.tasks[index.task_at[&11]];
        assert_eq!(
            index.place(sub, true),
            "Launch  ›  This week  ›  Write the press release"
        );
        assert_eq!(
            index.place(sub, false),
            "This week  ›  Write the press release"
        );
        assert!(
            index.search(&board, "").is_empty(),
            "nothing until you type"
        );
    }
}
