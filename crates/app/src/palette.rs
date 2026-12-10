//! ⌘K: one list of actions, boards and tasks, filtered as you type.

use gpui::{
    Action, Context, Entity, EventEmitter, FocusHandle, Focusable, SharedString, Subscription,
    Window, prelude::*, px,
};
use tuesday_core::Id;
use tuesday_store::{Sidebar, TaskRef};
use tuesday_ui::{Picker, PickerEvent, PickerItem};

use crate::board;

/// What a palette entry does.
pub enum Command {
    Refresh,
    /// Run a board shortcut (search, filters, new task…).
    Board(Box<dyn Action>),
    OpenBoard(Id),
    OpenTask {
        board: Id,
        item: Id,
    },
}

pub enum PaletteEvent {
    Run(Command),
    Dismissed,
}

pub struct Palette {
    pub picker: Entity<Picker>,
    commands: Vec<Command>,
    _events: Subscription,
}

impl EventEmitter<PaletteEvent> for Palette {}

impl Palette {
    pub fn new(
        sidebar: &Sidebar,
        tasks: &[TaskRef],
        board_open: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut items = vec![];
        let mut commands = vec![];
        let mut add = |label: &str, detail: &str, c: Command| {
            items.push(PickerItem {
                label: SharedString::from(label.to_string()),
                color: None,
                detail: Some(SharedString::from(detail.to_string())),
                selected: false,
            });
            commands.push(c);
        };
        if board_open {
            let actions: [(&str, &str, Box<dyn Action>); 7] = [
                ("Search this board", "/", Box::new(board::Search)),
                ("Show tasks of a person", "p", Box::new(board::PersonFilter)),
                (
                    "Show tasks with a status",
                    "s",
                    Box::new(board::StatusFilter),
                ),
                ("Clear filters", "esc", Box::new(board::ClearFilters)),
                ("New task", "n", Box::new(board::NewTask)),
                (
                    "Collapse or expand all groups",
                    "⇧X",
                    Box::new(board::CollapseAll),
                ),
                (
                    "Show or hide subitems",
                    "o",
                    Box::new(board::ToggleSubitems),
                ),
            ];
            for (label, key, action) in actions {
                add(label, key, Command::Board(action));
            }
        }
        add("Refresh from monday", "⌘R", Command::Refresh);
        let board_name = |id: Id| {
            sidebar
                .boards
                .iter()
                .find(|b| b.id == id)
                .map(|b| b.name.as_str())
                .unwrap_or("")
        };
        for b in &sidebar.boards {
            add(&b.name, "Board", Command::OpenBoard(b.id));
        }
        for t in tasks {
            add(
                &t.name,
                board_name(t.board_id),
                Command::OpenTask {
                    board: t.board_id,
                    item: t.id,
                },
            );
        }
        let picker = cx.new(|cx| {
            Picker::new(items, false, "Type a command, board or task", window, cx)
                .with_width(px(560.))
        });
        let sub = cx.subscribe(&picker, |this: &mut Self, _, e: &PickerEvent, cx| match e {
            PickerEvent::Chosen(i) => {
                // Each palette is used once, so the command can be moved out.
                let c = std::mem::replace(&mut this.commands[*i], Command::Refresh);
                cx.emit(PaletteEvent::Run(c));
            }
            PickerEvent::Dismissed => cx.emit(PaletteEvent::Dismissed),
            PickerEvent::Changed(_) => {}
        });
        Self {
            picker,
            commands,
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
