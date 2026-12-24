//! The task window: a modal over the board with the title, then every field in a
//! two-column grid, then subitems. It opens from memory (no network, no database).
//!
//! Keys: j/k or ↓/↑ move between fields, e or Enter edits, ⌘↓/⌘↑ next or previous
//! task, Esc closes.

use gpui::{
    Animation, AnimationExt as _, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, KeyBinding, MouseButton, SharedString, Subscription, Window, actions,
    deferred, div, ease_out_quint, point, prelude::*, px, rgb,
};
use gpui_kit::component::input::{Escape as InputEscape, Input, InputEvent, InputState};
use gpui_kit::component::{
    Icon, IconName, IndexPath, Sizable as _,
    button::{Button, ButtonVariants as _},
    select::{Select, SelectEvent, SelectState},
    tab::{Tab, TabBar},
};
use std::time::Duration;
use tuesday_columns::{CellValue, ColumnKind};
use tuesday_core::{Id, Update};
use tuesday_ui::theme::{ActiveTheme, space, text_size};

use crate::{
    board::{BoardEvent, BoardView},
    editors::{self, EditorDone, OpenEditor},
};

actions!(
    task,
    [
        Close,
        NextField,
        PrevField,
        EditField,
        NextTask,
        PrevTask,
        Comment,
        MoveToGroup,
        Duplicate,
        Archive
    ]
);

pub fn bind_keys(cx: &mut App) {
    // Not while typing in a kit text box (its key context is "Input").
    const CX: Option<&str> = Some("TaskWindow && !Input");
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
        KeyBinding::new("c", Comment, CX),
        KeyBinding::new("m", MoveToGroup, CX),
        KeyBinding::new("d", Duplicate, CX),
        KeyBinding::new("cmd-backspace", Archive, CX),
    ]);
}

pub enum TaskEvent {
    Close,
    /// Moved to another task on the board.
    Move(Id),
    MoveTo {
        item: Id,
        group: String,
    },
    Duplicate(Id),
    Archive(Id),
    /// Post a comment, or a reply to `parent`.
    Post {
        item: Id,
        parent: Option<Id>,
        body: String,
    },
}

/// The kit Select listing a board's groups.
type GroupSelect = SelectState<Vec<crate::cell_pickers::Choice>>;

/// Subitems listed before "Show all", so comments stay in view.
const SUBITEMS_SHOWN: usize = 8;

pub struct TaskWindow {
    board: Entity<BoardView>,
    pub item: Id,
    focus: FocusHandle,
    /// Highlighted field; 0 is the title.
    field: usize,
    editor: Option<OpenEditor>,
    pub on_first_frame: Option<crate::board::FirstFrame>,
    /// Comments, newest first, each followed by its replies.
    pub updates: Vec<Update>,
    /// Still fetching comments from monday.
    pub updates_loading: bool,
    /// The comment box (GPUI Kit's input), made on first draw: it needs a window.
    composer: Option<Entity<InputState>>,
    /// Text to put in the comment box when it is next drawn (a failed post).
    draft: Option<String>,
    reply_to: Option<Id>,
    /// Move focus back to the window on the next render.
    refocus: bool,
    /// Show every subitem, not only the first few.
    all_subitems: bool,
    /// Drawn inside the Columns view's preview pane, not as the side panel.
    pub embedded: bool,
    /// Kit Selects and Comboboxes for the fields you pick values for.
    pickers: crate::cell_pickers::CellPickers,
    /// The open tab: 0 fields, 1 subtasks, 2 comments.
    tab: usize,
    /// The group menu: for which item, its Select, and its events.
    group_pick: Option<(Id, Entity<GroupSelect>, Subscription)>,
    /// Where the group menu is, so `m` can open it.
    group_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// Where the highlighted field's value is, so `e` can click its picker.
    field_bounds: std::rc::Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    _composer_events: Option<Subscription>,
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
            updates: vec![],
            updates_loading: false,
            composer: None,
            draft: None,
            reply_to: None,
            refocus: false,
            all_subitems: false,
            embedded: false,
            pickers: Default::default(),
            field_bounds: Default::default(),
            tab: 0,
            group_pick: None,
            group_bounds: Default::default(),
            _composer_events: None,
        }
    }

    /// Show another item (the Columns view's preview follows the selection).
    pub fn show(&mut self, item: Id, cx: &mut Context<Self>) {
        if self.item != item {
            self.item = item;
            self.field = 0;
            self.editor = None;
            self.all_subitems = false;
            self.reply_to = None;
        }
        cx.notify();
    }

    /// Put text back in the composer (a post that failed).
    pub fn restore_draft(&mut self, body: &str, cx: &mut Context<Self>) {
        self.draft = Some(body.to_string());
        cx.notify();
    }

    /// The comment box, made the first time it's needed.
    fn composer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(c) = &self.composer {
            return c.clone();
        }
        let input = cx
            .new(|cx| InputState::new(window, cx).placeholder("Write a comment… (Enter to post)"));
        let sub = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, window, cx| {
            if !matches!(e, InputEvent::PressEnter { .. }) {
                return;
            }
            let body = input.read(cx).value().trim().to_string();
            if body.is_empty() {
                return;
            }
            cx.emit(TaskEvent::Post {
                item: this.item,
                parent: this.reply_to.take(),
                body,
            });
            input.update(cx, |s, cx| s.set_value("", window, cx));
            cx.notify();
        });
        self.composer = Some(input.clone());
        self._composer_events = Some(sub);
        input
    }

    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = self.composer(window, cx);
        input.update(cx, |s, cx| s.focus(window, cx));
    }

    /// `m`: open the group menu (a kit Select opens from a click on it).
    fn move_to_group(&mut self, _: &MoveToGroup, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = 0;
        if let Some(b) = self.group_bounds.get() {
            crate::board::click_at(b.center(), window, cx);
        }
    }

    /// The task's group as a kit Select; picking another moves the task there.
    fn group_select(
        &mut self,
        data: &crate::prepared::PreparedBoard,
        item: Id,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let Some(&ix) = data.by_id.get(&item) else {
            return div().into_any_element();
        };
        if self
            .group_pick
            .as_ref()
            .is_none_or(|(id, _, _)| *id != item)
        {
            let choices: Vec<_> = data
                .groups
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    crate::cell_pickers::choice(g.title.clone(), Some(rgb(g.color).into()), i)
                })
                .collect();
            let now = data.groups.iter().position(|g| g.items.contains(&ix));
            let groups: Vec<String> = data.groups.iter().map(|g| g.id.to_string()).collect();
            let state = cx.new(|cx| {
                SelectState::new(choices, now.map(IndexPath::new), window, cx).searchable(true)
            });
            let sub = cx.subscribe(
                &state,
                move |_, _, e: &SelectEvent<Vec<crate::cell_pickers::Choice>>, cx| {
                    let SelectEvent::Confirm(Some(g)) = e else {
                        return;
                    };
                    if Some(*g) != now
                        && let Some(group) = groups.get(*g)
                    {
                        cx.emit(TaskEvent::MoveTo {
                            item,
                            group: group.clone(),
                        });
                    }
                },
            );
            self.group_pick = Some((item, state, sub));
        }
        let state = self
            .group_pick
            .as_ref()
            .map(|(_, s, _)| s.clone())
            .expect("made above");
        div()
            .relative()
            .child(crate::board::track_bounds(&self.group_bounds))
            .child(
                Select::new(&state)
                    .small()
                    .search_placeholder("Search groups"),
            )
            .into_any_element()
    }

    fn duplicate(&mut self, _: &Duplicate, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TaskEvent::Duplicate(self.item));
    }

    fn archive(&mut self, _: &Archive, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TaskEvent::Archive(self.item));
    }

    fn comment(&mut self, _: &Comment, window: &mut Window, cx: &mut Context<Self>) {
        self.tab = 2;
        self.focus_composer(window, cx);
        cx.notify();
    }

    fn reply(&mut self, parent: Id, window: &mut Window, cx: &mut Context<Self>) {
        self.reply_to = Some(parent);
        self.focus_composer(window, cx);
        cx.notify();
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
            self.all_subitems = false;
            self.editor = None;
            self.refocus = true;
            cx.emit(TaskEvent::Move(next));
            cx.notify();
        }
    }

    fn edit_field(&mut self, _: &EditField, window: &mut Window, cx: &mut Context<Self>) {
        // A picker field opens from a click on it: click it for the keyboard.
        if self.field > 0
            && let Some(b) = self.field_bounds.get()
            && self.field_is_picker(cx)
        {
            crate::board::click_at(b.center(), window, cx);
            return;
        }
        // From the keyboard the editor opens near the top of the window.
        let at = point(window.viewport_size().width / 2. - px(130.), px(160.));
        self.edit(self.field, at, window, cx);
    }

    fn field_is_picker(&self, cx: &App) -> bool {
        let b = self.board.read(cx);
        let Some(&ix) = b.data.by_id.get(&self.item) else {
            return false;
        };
        b.data
            .columns_for(&b.data.items[ix])
            .get(self.field.wrapping_sub(1))
            .is_some_and(|c| crate::cell_pickers::is_picker(c.kind))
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
            self.refocus = true;
            window.focus(&self.focus, cx);
        }
        cx.notify();
    }
}

impl TaskWindow {
    fn render_comments(&self, theme: &tuesday_ui::Theme, cx: &mut Context<Self>) -> gpui::Div {
        let ctx = self.board.read(cx).data.ctx.clone();
        let author = |u: &Update| -> SharedString {
            u.creator_id
                .and_then(|id| ctx.users.get(&id).cloned())
                .unwrap_or_else(|| "Someone".into())
                .into()
        };
        let reply_label: Option<SharedString> = self.reply_to.and_then(|p| {
            self.updates
                .iter()
                .find(|u| u.id == p)
                .map(|u| format!("Replying to {} · Esc to cancel", author(u)).into())
        });
        let mut list = div().flex().flex_col().gap(space::M);
        for u in &self.updates {
            let id = u.id;
            let is_reply = u.parent_id.is_some();
            let header = div()
                .flex()
                .gap(space::M)
                .items_center()
                .text_size(text_size::META)
                .child(div().font_weight(FontWeight::SEMIBOLD).child(author(u)))
                .child(
                    div()
                        .text_color(theme.text_muted)
                        .child(SharedString::from(when(
                            u.created_at.as_deref(),
                            ctx.utc_offset_minutes,
                        ))),
                )
                .when(!is_reply, |d| {
                    d.child(
                        div()
                            .id(("reply", id))
                            .ml_auto()
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.accent))
                            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                                this.reply(id, window, cx)
                            }))
                            .child("Reply"),
                    )
                });
            list = list.child(
                div()
                    .ml(if is_reply { px(28.) } else { px(0.) })
                    .p(space::M)
                    .rounded(px(6.))
                    .bg(theme.surface)
                    .flex()
                    .flex_col()
                    .gap(space::XS)
                    .child(header)
                    .child(
                        div()
                            .text_size(text_size::CELL)
                            .child(SharedString::from(u.body_text.clone())),
                    ),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap(space::M)
            // The tab says how many there are; only say when they are still coming.
            .when(self.updates_loading && self.updates.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(text_size::META)
                        .text_color(theme.text_muted)
                        .child("Loading comments…"),
                )
            })
            .children(reply_label.map(|l| {
                div()
                    .text_size(text_size::META)
                    .text_color(theme.accent)
                    .child(l)
            }))
            .child(
                div()
                    .px(space::M)
                    .py(space::S)
                    .rounded(px(6.))
                    .border_1()
                    .border_color(theme.border)
                    .text_size(text_size::CELL)
                    // Esc in the box drops a reply and gives the keys back to the panel.
                    .on_action(cx.listener(|this, _: &InputEscape, _, cx| {
                        this.reply_to = None;
                        this.refocus = true;
                        cx.notify();
                    }))
                    .children(
                        self.composer
                            .clone()
                            .map(|c| Input::new(&c).appearance(false)),
                    ),
            )
            .child(list)
    }
}

/// `2026-12-10T08:03:00Z` → `Dec 10, 11:03` in your timezone.
fn when(at: Option<&str>, offset_minutes: i32) -> String {
    at.and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
        .map(|t| {
            (t.naive_utc() + chrono::Duration::minutes(offset_minutes as i64))
                .format("%b %-d, %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

impl Render for TaskWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(done) = self.on_first_frame.take() {
            window.on_next_frame(done);
        }
        if std::mem::take(&mut self.refocus) {
            window.focus(&self.focus, cx);
        }
        let theme = cx.theme().clone();
        // The comment box exists before the comments are drawn.
        let composer = self.composer(window, cx);
        if let Some(draft) = self.draft.take() {
            composer.update(cx, |s, cx| s.set_value(draft, window, cx));
        }
        let comments = self.render_comments(&theme, cx);
        let now = self.board.read(cx).data.clone();
        if let Some(&ix) = now.by_id.get(&self.item) {
            self.pickers
                .prepare(&now, &[ix], window, cx, |_, id, column, kind, value, cx| {
                    cx.emit(BoardEvent::Edit {
                        item: id,
                        column: column.to_string(),
                        kind,
                        value,
                    })
                });
        }
        self.field_bounds.set(None);
        let item_id = self.item;
        let group_select = self.group_select(&now, item_id, window, cx);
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
            .zip(&it.values)
            .enumerate()
            .map(|(i, (col, v))| {
                let cell = crate::prepared::cell(col.kind, v, &col.settings, &data.ctx);
                let n = i + 1;
                let picker = self.pickers.get(it.id, i).cloned();
                let editable = tuesday_columns::editable(col.kind) && picker.is_none();
                let text_color = if cell.fill.is_some() {
                    theme.on_fill
                } else {
                    theme.text
                };
                let trigger_text = cell.text.clone();
                let value = div()
                    .relative()
                    .when(n == field, |d| {
                        d.child(crate::board::track_bounds(&self.field_bounds))
                    })
                    .h(px(30.))
                    .px(space::M)
                    .flex()
                    .items_center()
                    .rounded(px(4.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .when_some(cell.fill, |d, f| {
                        d.bg(f.color(&theme))
                            .text_color(theme.on_fill)
                            .justify_center()
                    })
                    .when(cell.fill.is_none(), |d| d.bg(theme.surface))
                    .when_some(picker.clone(), |d, state| {
                        d.px_0().child(crate::cell_pickers::element(
                            &state,
                            text_color,
                            move |_, _| {
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(trigger_text.clone())
                                    .into_any_element()
                            },
                        ))
                    })
                    .when(picker.is_none(), |d| {
                        d.child(if cell.text.is_empty() && cell.fill.is_none() {
                            SharedString::from("—")
                        } else {
                            cell.text.clone()
                        })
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

        // Each subitem with its first status, like monday's subitem table.
        let kid_ix: &[usize] = data.children.get(&it.id).map_or(&[], |k| k.as_slice());
        let kid_total = kid_ix.len();
        let shown = if self.all_subitems {
            kid_total
        } else {
            kid_total.min(SUBITEMS_SHOWN)
        };
        let kids: Vec<(SharedString, Option<crate::prepared::CellView>)> = kid_ix[..shown]
            .iter()
            .map(|&i| {
                let k = &data.items[i];
                let status = data
                    .columns_for(k)
                    .iter()
                    .zip(&k.values)
                    .find(|(c, _)| c.kind == tuesday_columns::ColumnKind::Status)
                    .map(|(c, v)| crate::prepared::cell(c.kind, v, &c.settings, &data.ctx));
                (k.name.clone(), status)
            })
            .collect();

        // Subtasks, each with its first status, like monday's subitem table.
        let subtasks = div()
            .flex()
            .flex_col()
            .gap(space::XS)
            .child(
                div()
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .child(SharedString::from(format!("Subitems ({kid_total})"))),
            )
            .children(kids.into_iter().map(|(name, status)| {
                div()
                    .h(px(32.))
                    .pl(space::M)
                    .flex()
                    .items_center()
                    .gap(space::M)
                    .rounded(px(4.))
                    .overflow_hidden()
                    .bg(theme.surface)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(name),
                    )
                    .children(status.map(|st| {
                        div()
                            .w(px(120.))
                            .h_full()
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(text_size::META)
                            .when_some(st.fill, |d, f| {
                                d.bg(f.color(&theme)).text_color(theme.on_fill)
                            })
                            .child(st.text)
                    }))
            }))
            .when(shown < kid_total, |d| {
                d.child(
                    div()
                        .id("all-subitems")
                        .px(space::M)
                        .py(space::XS)
                        .text_size(text_size::META)
                        .text_color(theme.text_muted)
                        .cursor_pointer()
                        .hover(|s| s.text_color(theme.text))
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                            this.all_subitems = true;
                            cx.notify();
                        }))
                        .child(SharedString::from(format!("Show all {kid_total}"))),
                )
            });
        let tab = if kid_total == 0 && self.tab == 1 {
            0
        } else {
            self.tab
        };
        let comment_count = self.updates.len();
        // Tabs shown: Fields, Subtasks (only when there are some), Comments.
        let kinds: Vec<usize> = [0, 1, 2]
            .into_iter()
            .filter(|k| *k != 1 || kid_total > 0)
            .collect();
        let selected = kinds.iter().position(|k| *k == tab).unwrap_or(0);
        let tab_bar = TabBar::new("task-tabs")
            .underline()
            .selected_index(selected)
            .on_click(cx.listener(move |this, ix: &usize, _, cx| {
                this.tab = kinds.get(*ix).copied().unwrap_or(0);
                cx.notify();
            }))
            .child(Tab::new().label("Fields"))
            .when(kid_total > 0, |d| {
                d.child(Tab::new().label(SharedString::from(format!("Subtasks {kid_total}"))))
            })
            .child(Tab::new().label(SharedString::from(format!("Comments {comment_count}"))));
        let header = div()
            .flex()
            .flex_col()
            .gap(space::M)
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap(space::M)
                    .child(
                        div()
                            .id("task-title")
                            .flex_1()
                            .min_w_0()
                            .text_size(text_size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            // The field cursor: a thin accent line, no fill.
                            .border_l_2()
                            .pl(space::S)
                            .border_color(if field == 0 {
                                theme.accent
                            } else {
                                gpui::transparent_black()
                            })
                            .cursor_text()
                            .on_click(cx.listener(|this, e: &ClickEvent, window, cx| {
                                this.edit(0, e.position(), window, cx)
                            }))
                            .child(it.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(2.))
                            .child(
                                Button::new("dup")
                                    .ghost()
                                    .small()
                                    .icon(Icon::new(IconName::Copy))
                                    .tooltip("Duplicate")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.emit(TaskEvent::Duplicate(this.item))
                                    })),
                            )
                            .child(
                                Button::new("archive")
                                    .ghost()
                                    .small()
                                    .icon(Icon::empty().path("tuesday/archive.svg"))
                                    .tooltip("Archive")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.emit(TaskEvent::Archive(this.item))
                                    })),
                            )
                            .when(!self.embedded, |d| {
                                d.child(
                                    Button::new("close")
                                        .ghost()
                                        .small()
                                        .icon(Icon::new(IconName::Close))
                                        .tooltip("Close")
                                        .on_click(
                                            cx.listener(|_, _, _, cx| cx.emit(TaskEvent::Close)),
                                        ),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::M)
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .child("Group")
                    .child(div().w(px(240.)).child(group_select)),
            );
        let embedded = self.embedded;
        let panel = div()
            .id("task-panel")
            .occlude()
            // Docked on the right, full height, like monday's item panel; or filling
            // the preview pane.
            .when(!embedded, |d| {
                d.w(px(780.).min(window.viewport_size().width - px(280.)))
                    .h(window.viewport_size().height)
                    .shadow_lg()
            })
            .when(embedded, |d| d.size_full())
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(space::XL)
            .p(space::XXL)
            .bg(theme.bg)
            .border_l_1()
            .border_color(theme.border)
            .text_color(theme.text)
            .font_family(theme.font_family)
            .text_size(text_size::BODY)
            .child(header)
            .child(tab_bar)
            .when(tab == 0, |d| {
                d.child(div().grid().grid_cols(2).gap(space::M).children(fields))
            })
            .when(tab == 1 && kid_total > 0, |d| d.child(subtasks))
            .when(tab == 2, |d| d.child(comments));

        let editor = self.editor.as_ref().map(|e| {
            e.render(cx, |this: &mut Self, window, cx| {
                this.editor = None;
                this.refocus = true;
                window.focus(&this.focus, cx);
                cx.notify();
            })
            .into_any_element()
        });
        if embedded {
            return div()
                .key_context("TaskWindow")
                .track_focus(&self.focus)
                .on_action(cx.listener(Self::close))
                .on_action(cx.listener(Self::next_field))
                .on_action(cx.listener(Self::prev_field))
                .on_action(cx.listener(Self::edit_field))
                .on_action(cx.listener(Self::comment))
                .on_action(cx.listener(Self::move_to_group))
                .on_action(cx.listener(Self::duplicate))
                .on_action(cx.listener(Self::archive))
                .size_full()
                .child(panel)
                .children(editor)
                .into_any_element();
        }
        // Pinned to the window's top-left: as a plain flex child it sat past the right
        // edge, so the panel was drawn off-screen.
        div()
            .absolute()
            .top_0()
            .left_0()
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
                        .on_action(cx.listener(Self::comment))
                        .on_action(cx.listener(Self::move_to_group))
                        .on_action(cx.listener(Self::duplicate))
                        .on_action(cx.listener(Self::archive))
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .w(window.viewport_size().width)
                        .h(window.viewport_size().height)
                        .bg(theme.overlay)
                        .flex()
                        .justify_end()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.emit(TaskEvent::Close)),
                        )
                        .child(
                            panel.with_animation(
                                "task-slide-in",
                                Animation::new(Duration::from_millis(160))
                                    .with_easing(ease_out_quint()),
                                |el, t| el.mr(px(-48. * (1. - t))).opacity(0.4 + 0.6 * t),
                            ),
                        ),
                )
                .with_priority(5),
            )
            .children(editor)
            .into_any_element()
    }
}
