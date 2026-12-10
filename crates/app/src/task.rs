//! The task window: a modal over the board with the title, then every field in a
//! two-column grid, then subitems. It opens from memory (no network, no database).
//!
//! Keys: j/k or ↓/↑ move between fields, e or Enter edits, ⌘↓/⌘↑ next or previous
//! task, Esc closes.

use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding,
    MouseButton, SharedString, Window, actions, deferred, div, point, prelude::*, px, rgb,
};
use tuesday_columns::{CellValue, ColumnKind};
use tuesday_core::Id;
use tuesday_ui::theme::{ActiveTheme, space, text_size};

use crate::{
    board::{BoardEvent, BoardView},
    editors::{self, EditorDone, OpenEditor},
};

actions!(
    task,
    [Close, NextField, PrevField, EditField, NextTask, PrevTask]
);

pub fn bind_keys(cx: &mut App) {
    const CX: Option<&str> = Some("TaskWindow");
    cx.bind_keys([
        KeyBinding::new("escape", Close, CX),
        KeyBinding::new("j", NextField, CX),
        KeyBinding::new("down", NextField, CX),
        KeyBinding::new("k", PrevField, CX),
        KeyBinding::new("up", PrevField, CX),
        KeyBinding::new("e", EditField, CX),
        KeyBinding::new("enter", EditField, CX),
        KeyBinding::new("cmd-down", NextTask, CX),
        KeyBinding::new("cmd-up", PrevTask, CX),
    ]);
}

pub enum TaskEvent {
    Close,
    /// Opened the next (+1) or previous (-1) task on the board.
    Move(Id),
}

pub struct TaskWindow {
    board: Entity<BoardView>,
    pub item: Id,
    focus: FocusHandle,
    /// Highlighted field; 0 is the title.
    field: usize,
    editor: Option<OpenEditor>,
    pub on_first_frame: Option<crate::board::FirstFrame>,
}

impl EventEmitter<TaskEvent> for TaskWindow {}
impl EventEmitter<BoardEvent> for TaskWindow {}

impl Focusable for TaskWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TaskWindow {
    pub fn new(board: Entity<BoardView>, item: Id, cx: &mut Context<Self>) -> Self {
        Self {
            board,
            item,
            focus: cx.focus_handle(),
            field: 0,
            editor: None,
            on_first_frame: None,
        }
    }

    fn field_count(&self, cx: &App) -> usize {
        let b = self.board.read(cx);
        let Some(&ix) = b.data.by_id.get(&self.item) else {
            return 1;
        };
        1 + b.data.columns_for(&b.data.items[ix]).len()
    }

    fn close(&mut self, _: &Close, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TaskEvent::Close);
    }

    fn next_field(&mut self, _: &NextField, _: &mut Window, cx: &mut Context<Self>) {
        self.field = (self.field + 1).min(self.field_count(cx) - 1);
        cx.notify();
    }

    fn prev_field(&mut self, _: &PrevField, _: &mut Window, cx: &mut Context<Self>) {
        self.field = self.field.saturating_sub(1);
        cx.notify();
    }

    fn next_task(&mut self, _: &NextTask, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, cx);
    }

    fn prev_task(&mut self, _: &PrevTask, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, cx);
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(next) = self.board.read(cx).neighbor(self.item, delta) {
            self.item = next;
            self.editor = None;
            cx.emit(TaskEvent::Move(next));
            cx.notify();
        }
    }

    fn edit_field(&mut self, _: &EditField, window: &mut Window, cx: &mut Context<Self>) {
        // From the keyboard the editor opens near the top of the window.
        let at = point(window.viewport_size().width / 2. - px(130.), px(160.));
        self.edit(self.field, at, window, cx);
    }

    fn edit(
        &mut self,
        field: usize,
        at: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.field = field;
        let data = self.board.read(cx).data.clone();
        let Some(&ix) = data.by_id.get(&self.item) else {
            return;
        };
        let it = &data.items[ix];
        let id = it.id;
        if field == 0 {
            self.editor = Some(editors::open_name(
                id,
                &it.name,
                at,
                window,
                cx,
                move |this: &mut Self, done, window, cx| {
                    this.done(id, "name", ColumnKind::Name, done, window, cx)
                },
            ));
            cx.notify();
            return;
        }
        let col = &data.columns_for(it)[field - 1];
        let (kind, column_id) = (col.kind, col.id.to_string());
        if kind == ColumnKind::Checkbox {
            let on = matches!(it.values[field - 1], CellValue::Checkbox(true));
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
            col,
            &it.values[field - 1],
            &data.ctx,
            at,
            window,
            cx,
            move |this: &mut Self, done, window, cx| {
                this.done(id, &column_id, kind, done, window, cx)
            },
        );
        cx.notify();
    }

    fn done(
        &mut self,
        item: Id,
        column: &str,
        kind: ColumnKind,
        done: EditorDone,
        window: &mut Window,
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
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }
}

impl Render for TaskWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(done) = self.on_first_frame.take() {
            window.on_next_frame(done);
        }
        let theme = cx.theme().clone();
        let board = self.board.read(cx);
        let data = board.data.clone();
        let Some(&ix) = data.by_id.get(&self.item) else {
            return div().into_any_element();
        };
        let it = &data.items[ix];
        let columns = data.columns_for(it);
        let field = self.field;

        let fields = columns
            .iter()
            .zip(&it.cells)
            .enumerate()
            .map(|(i, (col, cell))| {
                let n = i + 1;
                let editable = tuesday_columns::editable(col.kind);
                let value = div()
                    .h(px(30.))
                    .px(space::M)
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when_some(cell.fill, |d, f| {
                        d.bg(rgb(f)).text_color(gpui::white()).justify_center()
                    })
                    .when(cell.fill.is_none(), |d| d.bg(theme.surface))
                    .child(if cell.text.is_empty() {
                        SharedString::from("—")
                    } else {
                        cell.text.clone()
                    });
                div()
                    .id(("field", n))
                    .flex()
                    .flex_col()
                    .gap(space::XXS)
                    .p(space::XS)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if n == field {
                        theme.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .when(editable, |d| {
                        d.cursor_pointer().on_click(cx.listener(
                            move |this, e: &ClickEvent, window, cx| {
                                this.edit(n, e.position(), window, cx)
                            },
                        ))
                    })
                    .child(
                        div()
                            .text_size(text_size::META)
                            .text_color(theme.text_muted)
                            .child(col.title.clone()),
                    )
                    .child(value)
            });

        let kids: Vec<SharedString> = data
            .children
            .get(&it.id)
            .map(|k| k.iter().map(|&i| data.items[i].name.clone()).collect())
            .unwrap_or_default();

        let panel = div()
            .id("task-panel")
            .occlude()
            .w(px(780.))
            .max_h(window.viewport_size().height - px(96.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(space::XL)
            .p(space::XXL)
            .bg(theme.bg)
            .border_1()
            .border_color(theme.border)
            .rounded(px(10.))
            .shadow_lg()
            .text_color(theme.text)
            .font_family(theme.font_family)
            .text_size(text_size::BODY)
            .child(
                div()
                    .id("task-title")
                    .p(space::XS)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if field == 0 {
                        theme.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .text_size(text_size::TITLE)
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
                        this.edit(0, e.position(), window, cx)
                    }))
                    .child(it.name.clone()),
            )
            .child(div().grid().grid_cols(2).gap(space::M).children(fields))
            .when(!kids.is_empty(), |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::XS)
                        .child(
                            div()
                                .text_size(text_size::META)
                                .text_color(theme.text_muted)
                                .child(SharedString::from(format!("Subitems ({})", kids.len()))),
                        )
                        .children(kids.into_iter().map(|k| {
                            div()
                                .px(space::M)
                                .py(space::XS)
                                .rounded(px(4.))
                                .bg(theme.surface)
                                .child(k)
                        })),
                )
            })
            .child(
                div()
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .child("j/k move · e edit · ⌘↓/⌘↑ next/previous task · esc close"),
            );

        div()
            .child(
                deferred(
                    div()
                        .id("task-backdrop")
                        .key_context("TaskWindow")
                        .track_focus(&self.focus)
                        .on_action(cx.listener(Self::close))
                        .on_action(cx.listener(Self::next_field))
                        .on_action(cx.listener(Self::prev_field))
                        .on_action(cx.listener(Self::edit_field))
                        .on_action(cx.listener(Self::next_task))
                        .on_action(cx.listener(Self::prev_task))
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .w(window.viewport_size().width)
                        .h(window.viewport_size().height)
                        .bg(gpui::black().opacity(0.45))
                        .flex()
                        .justify_center()
                        .pt(px(48.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.emit(TaskEvent::Close)),
                        )
                        .child(panel),
                )
                .with_priority(5),
            )
            .children(self.editor.as_ref().map(|e| {
                e.render(cx, |this: &mut Self, window, cx| {
                    this.editor = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                })
            }))
            .into_any_element()
    }
}
