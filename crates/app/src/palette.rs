//! ⌘K: one list of actions, boards and tasks, filtered as you type. The list is built
//! on a background thread whenever tasks are re-read, so opening it only shares it.

use std::sync::Arc;

use gpui::{
    Action, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription,
    Window, prelude::*, px,
};
use tuesday_core::Id;
use tuesday_store::{Sidebar, TaskRef};
use tuesday_ui::{Picker, PickerEvent, PickerItem, PickerList};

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
    list: Arc<PickerList>,
    commands: Vec<Command>,
}

impl PaletteIndex {
    /// Build off the main thread: 100k tasks take ~25 ms.
    pub fn build(sidebar: &Sidebar, tasks: &[TaskRef]) -> Self {
        let mut items = Vec::with_capacity(tasks.len() + sidebar.boards.len() + 8);
        let mut commands = Vec::with_capacity(items.capacity());
        let mut add = |label: SharedString, detail: SharedString, c: Command| {
            items.push(PickerItem {
                label,
                color: None,
                detail: Some(detail),
                selected: false,
            });
            commands.push(c);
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
        Self {
            list: Arc::new(PickerList::new(items)),
            commands,
        }
    }
}

pub enum PaletteEvent {
    Run(Command),
    Dismissed,
}

pub struct Palette {
    pub picker: Entity<Picker>,
    _events: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    pub fn new(index: Arc<PaletteIndex>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = index.list.clone();
        let picker = cx.new(|cx| {
            Picker::with_list(list, false, "Type a command, board or task", window, cx)
                .with_width(px(560.))
        });
        let sub = cx.subscribe(
            &picker,
            move |_: &mut Self, _, e: &PickerEvent, cx| match e {
                PickerEvent::Chosen(i) => cx.emit(PaletteEvent::Run(index.commands[*i])),
                PickerEvent::Dismissed => cx.emit(PaletteEvent::Dismissed),
                PickerEvent::Changed(_) => {}
            },
        );
        Self {
            picker,
            _events: sub,
        }
    }
}

impl Focusable for Palette {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.picker.focus_handle(cx)
    }
}

impl Render for Palette {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui::div().child(self.picker.clone())
    }
}
