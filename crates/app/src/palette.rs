//! ⌘K: one list of actions, boards and tasks, filtered as you type, drawn with GPUI
//! Kit's `Command`. The list is built on a background thread whenever tasks are
//! re-read, so opening it only shares it; filtering stays ours (11k+ tasks).

use std::sync::Arc;

use gpui::{
    Action, App, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Window, div,
    prelude::*, px,
};
use gpui_kit::component::command::{Command as KitCommand, CommandItem, CommandState};
use tuesday_core::Id;
use tuesday_store::{Sidebar, TaskRef};
use tuesday_ui::theme::{ActiveTheme as _, space, text_size};

use crate::board;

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

/// Everything the palette lists, ready to show.
pub struct PaletteIndex {
    labels: Vec<SharedString>,
    details: Vec<SharedString>,
    /// Lowercased "label detail", for filtering.
    haystack: Vec<String>,
    commands: Vec<Command>,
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
        };
        let mut add = |label: SharedString, detail: SharedString, c: Command| {
            this.haystack
                .push(format!("{label} {detail}").to_lowercase());
            this.labels.push(label);
            this.details.push(detail);
            this.commands.push(c);
        };
        use BoardCommand as B;
        for (label, key, c) in [
            ("Search this board", "/", B::Search),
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
            add(label.into(), key.into(), Command::Board(c));
        }
        add("Refresh from monday".into(), "⌘R".into(), Command::Refresh);
        add("Settings".into(), "⌘,".into(), Command::OpenSettings);
        add(
            "Show or hide sidebar".into(),
            "⌘\\".into(),
            Command::ToggleSidebar,
        );
        add(
            "Pin or unpin this board".into(),
            "".into(),
            Command::TogglePin,
        );
        let mut board_names = std::collections::HashMap::new();
        for b in &sidebar.boards {
            let name = SharedString::from(b.name.clone());
            board_names.insert(b.id, name.clone());
            add(name, "Board".into(), Command::OpenBoard(b.id));
        }
        for t in tasks {
            add(
                t.name.clone().into(),
                board_names.get(&t.board_id).cloned().unwrap_or_default(),
                Command::OpenTask {
                    board: t.board_id,
                    item: t.id,
                },
            );
        }
        this
    }
}

pub enum PaletteEvent {
    Run(Command),
    Dismissed,
}

pub struct Palette {
    state: Entity<CommandState>,
    index: Arc<PaletteIndex>,
    /// Matches of the current query, best first (index order).
    matches: Vec<usize>,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    pub fn new(index: Arc<PaletteIndex>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = cx.new(|cx| CommandState::new(window, cx));
        let matches = filter(&index.haystack, "");
        Self {
            state,
            index,
            matches,
        }
    }

    /// Filter for a query (typing, or the speed benchmark).
    pub fn set_query(&mut self, q: &str, cx: &mut Context<Self>) {
        self.matches = filter(&self.index.haystack, &q.to_lowercase());
        cx.notify();
    }

    pub fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn run(&mut self, row: usize, cx: &mut Context<Self>) {
        if let Some(&i) = self.matches.get(row) {
            cx.emit(PaletteEvent::Run(self.index.commands[i]));
        }
    }
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let me = cx.weak_entity();
        let items = self.matches.iter().take(SHOWN).map(|&i| {
            let (label, detail) = (self.index.labels[i].clone(), self.index.details[i].clone());
            let muted = theme.text_muted;
            CommandItem::new().label(label.clone()).child(move |_, _| {
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(space::M)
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
        });
        let (q, c, x) = (me.clone(), me.clone(), me);
        div().w(px(600.)).child(
            KitCommand::new(&self.state)
                .placeholder("Type a command, board or task")
                // Our own filtering: fast over 11k+ tasks.
                .filterable(false)
                .max_h(px(420.))
                .items(items)
                .on_query(move |query, _, cx| {
                    q.update(cx, |p, cx| p.set_query(query, cx)).ok();
                })
                .on_confirm(move |ix, _, cx| {
                    c.update(cx, |p, cx| p.run(ix.row, cx)).ok();
                })
                .on_cancel(move |_, cx| {
                    x.update(cx, |_, cx| cx.emit(PaletteEvent::Dismissed)).ok();
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::filter;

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
}
