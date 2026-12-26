//! The task window: a modal over the board with the title, then every field in a
//! two-column grid, then subitems. It opens from memory (no network, no database).
//!
//! Keys: j/k or ↓/↑ move between fields, e or Enter edits, ⌘↓/⌘↑ next or previous
//! task, Esc closes.

use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding,
    SharedString, Subscription, Window, actions, div, point, prelude::*, px, rgb,
};
use gpui_kit::component::input::{Escape as InputEscape, InputEvent, TextareaState};
use gpui_kit::component::{
    Icon, IconName, IndexPath, Sizable as _,
    button::{Button, ButtonVariants as _},
    select::{Select, SelectEvent, SelectState},
    skeleton::Skeleton,
    tab::{Tab, TabBar},
};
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
type GroupSelect = SelectState<crate::cell_pickers::Items>;
/// The task, the group it's in, and the board's group ids.
type GroupKey = (Id, Option<usize>, Vec<String>);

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
    /// Comments monday has just confirmed: they fade up from the "Sending…" look.
    sent: std::collections::HashSet<Id>,
    /// Counts failed posts; each one shakes the comment box once.
    refused: u64,
    /// Still fetching comments from monday.
    pub updates_loading: bool,
    /// The comment box (GPUI Kit's input), made on first draw: it needs a window.
    composer: Option<Entity<TextareaState>>,
    /// Text to put in the comment box when it is next drawn (a failed post, or the
    /// draft of the task just switched to).
    draft: Option<String>,
    /// Unposted comment text per task, so a draft stays with the task it was
    /// written for when the panel moves to another one.
    drafts: std::collections::HashMap<Id, String>,
    reply_to: Option<Id>,
    /// Move focus back to the window on the next render.
    refocus: bool,
    /// Show every subitem, not only the first few.
    all_subitems: bool,
    /// Drawn inside the Columns view's preview pane, not as the side panel.
    pub embedded: bool,
    /// Drawn inside a GPUI Kit Sheet (the side panel), which gives the overlay,
    /// the slide-in and click-outside-to-close.
    pub in_sheet: bool,
    /// Kit Selects and Comboboxes for the fields you pick values for.
    pickers: crate::cell_pickers::CellPickers,
    /// The open tab: 0 fields, 1 subtasks, 2 comments.
    tab: usize,
    /// The field cursor shows once j/k has moved it, not on a mouse-opened panel.
    keyboard: bool,
    /// The group menu: for which item, its Select, and its events.
    /// Remade when the task, its group or the board's groups change: the menu's
    /// handler compares against the group the task was in when it was made.
    group_pick: Option<(GroupKey, Entity<GroupSelect>, Subscription)>,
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
            sent: Default::default(),
            refused: 0,
            updates_loading: false,
            composer: None,
            draft: None,
            drafts: Default::default(),
            reply_to: None,
            refocus: false,
            all_subitems: false,
            embedded: false,
            in_sheet: false,
            pickers: crate::cell_pickers::CellPickers::with_look(crate::cell_pickers::Look::Field),
            field_bounds: Default::default(),
            tab: 0,
            keyboard: false,
            group_pick: None,
            group_bounds: Default::default(),
            _composer_events: None,
        }
    }

    /// Show another item (the Columns view's preview follows the selection).
    pub fn show(&mut self, item: Id, cx: &mut Context<Self>) {
        if self.item != item {
            self.switch_to(item, cx);
            self.field = 0;
            self.editor = None;
            self.all_subitems = false;
        }
        cx.notify();
    }

    /// Point the panel at another task: the comment box keeps each task's own draft,
    /// and a reply never carries over to a comment of another task.
    fn switch_to(&mut self, item: Id, cx: &mut Context<Self>) {
        if let Some(c) = &self.composer {
            let text = c.read(cx).value().to_string();
            if text.trim().is_empty() {
                self.drafts.remove(&self.item);
            } else {
                self.drafts.insert(self.item, text);
            }
            self.draft = Some(self.drafts.remove(&item).unwrap_or_default());
        }
        self.item = item;
        self.reply_to = None;
    }

    /// New comments for the task shown. Those that replace one still sending are the
    /// ones just posted.
    pub fn set_updates(&mut self, list: Vec<Update>) {
        if self.updates.iter().any(|u| is_sending(u.id)) {
            let had: std::collections::HashSet<Id> = self.updates.iter().map(|u| u.id).collect();
            self.sent.extend(
                list.iter()
                    .map(|u| u.id)
                    .filter(|id| !is_sending(*id) && !had.contains(id)),
            );
        }
        self.updates = list;
    }

    /// Put text back for `item` (a post that failed), in the box if it's on show.
    pub fn restore_draft(&mut self, item: Id, body: &str, cx: &mut Context<Self>) {
        if item == self.item {
            self.draft = Some(body.to_string());
            self.refused += 1;
        } else {
            self.drafts.insert(item, body.to_string());
        }
        cx.notify();
    }

    /// The comment box, made the first time it's needed.
    fn composer(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<TextareaState> {
        if let Some(c) = &self.composer {
            return c.clone();
        }
        // Grows with the text up to 8 lines; Enter posts, Shift-Enter starts a line.
        let input = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(1, 8)
                .submit_on_enter(true)
                .placeholder("Write a comment…")
        });
        let sub = cx.subscribe_in(&input, window, |this, input, e: &InputEvent, window, cx| {
            // Shift-Enter has put a line break in: that's not a post.
            if !matches!(e, InputEvent::PressEnter { shift: false, .. }) {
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
        let now = data.groups.iter().position(|g| g.items.contains(&ix));
        let groups: Vec<String> = data.groups.iter().map(|g| g.id.to_string()).collect();
        let key: GroupKey = (item, now, groups.clone());
        if self.group_pick.as_ref().is_none_or(|(k, _, _)| *k != key) {
            let choices: Vec<_> = data
                .groups
                .iter()
                .enumerate()
                .map(|(i, g)| {
                    crate::cell_pickers::choice(g.title.clone(), Some(rgb(g.color).into()), i)
                        .look(crate::cell_pickers::Look::Dot)
                })
                .collect();
            let state = cx.new(|cx| {
                SelectState::new(
                    gpui_kit::component::searchable_list::SearchableVec::new(choices),
                    now.map(IndexPath::new),
                    window,
                    cx,
                )
                .searchable(true)
            });
            let sub = cx.subscribe(
                &state,
                move |_, _, e: &SelectEvent<crate::cell_pickers::Items>, cx| {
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
            self.group_pick = Some((key, state, sub));
        }
        let state = self
            .group_pick
            .as_ref()
            .map(|(_, s, _)| s.clone())
            .expect("made above");
        div()
            .relative()
            .child(crate::board::track_bounds(&self.group_bounds))
            .rounded(px(5.))
            .hover(|s| s.bg(cx.theme().raised))
            .child(
                Select::new(&state)
                    .small()
                    .appearance(false)
                    // The box is wider than most group names: its caret would sit
                    // far from the name. The hover background shows it opens.
                    .icon(Icon::empty())
                    .menu_width(px(240.))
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

    /// The rows j/k step through: the title (0), then each field shown, numbered
    /// from 1 in column order, filled ones first, then the empty ones.
    fn stops(&self, cx: &App) -> Vec<usize> {
        let b = self.board.read(cx);
        let Some(&ix) = b.data.by_id.get(&self.item) else {
            return vec![0];
        };
        let it = &b.data.items[ix];
        let cols = b.data.columns_for(it);
        let blank: Vec<bool> = cols
            .iter()
            .zip(&it.values)
            .map(|(c, v)| is_blank(&crate::prepared::cell(c.kind, v, &c.settings, &b.data.ctx)))
            .collect();
        let shown = |want: bool| -> Vec<usize> {
            (0..cols.len())
                .filter(|&i| blank[i] == want)
                .map(|i| i + 1)
                .collect()
        };
        let mut stops = vec![0];
        stops.extend(shown(false));
        stops.extend(shown(true));
        stops
    }

    fn move_field(&mut self, delta: isize, cx: &mut Context<Self>) {
        let stops = self.stops(cx);
        let at = stops.iter().position(|&f| f == self.field).unwrap_or(0) as isize;
        let next = (at + delta).clamp(0, stops.len() as isize - 1) as usize;
        self.field = stops[next];
        self.keyboard = true;
        cx.notify();
    }

    fn close(&mut self, _: &Close, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(TaskEvent::Close);
    }

    fn next_field(&mut self, _: &NextField, _: &mut Window, cx: &mut Context<Self>) {
        self.move_field(1, cx);
    }

    fn prev_field(&mut self, _: &PrevField, _: &mut Window, cx: &mut Context<Self>) {
        self.move_field(-1, cx);
    }

    fn next_task(&mut self, _: &NextTask, _: &mut Window, cx: &mut Context<Self>) {
        self.step(1, cx);
    }

    fn prev_task(&mut self, _: &PrevTask, _: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, cx);
    }

    fn step(&mut self, delta: isize, cx: &mut Context<Self>) {
        if let Some(next) = self.board.read(cx).neighbor(self.item, delta) {
            self.switch_to(next, cx);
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
                .map(|u| format!("Replying to {}", author(u)).into())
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
                .child(div().text_color(theme.text_muted).child(if is_sending(id) {
                    SharedString::from("Sending…")
                } else {
                    SharedString::from(when(u.created_at.as_deref(), ctx.utc_offset_minutes))
                }))
                .when(!is_reply && !is_sending(id), |d| {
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
            let card = div()
                .ml(if is_reply { px(28.) } else { px(0.) })
                .p(space::M)
                .rounded(px(6.))
                // Solid in the side panel (it floats over the board); see-through in
                // the Columns preview, which sits on the glass pane.
                .bg(if self.in_sheet {
                    theme.surface
                } else {
                    theme.layer()
                })
                .border_1()
                .border_color(theme.border)
                .when(is_sending(id), |d| d.opacity(0.6))
                .flex()
                .flex_col()
                .gap(space::XS)
                .child(header)
                .child(
                    div()
                        .text_size(text_size::CELL)
                        .child(SharedString::from(u.body_text.clone())),
                );
            list = list.child(if self.sent.contains(&id) {
                // Just confirmed: from the "Sending…" dim up to full.
                crate::motion::fade_from(card, ("sent", id as usize), crate::motion::BASE, 0.6)
                    .into_any_element()
            } else {
                card.into_any_element()
            });
        }
        div()
            .flex()
            .flex_col()
            .gap(space::M)
            // The tab says how many there are; only say when they are still coming.
            .when(self.updates_loading && self.updates.is_empty(), |d| {
                // Placeholder lines where the comments will be (the kit's Skeleton).
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(space::S)
                        .p(space::M)
                        .child(Skeleton::new().w(px(120.)).h(px(10.)))
                        .child(Skeleton::new().h(px(10.)))
                        .child(Skeleton::new().w(px(220.)).h(px(10.))),
                )
            })
            .children(reply_label.map(|l| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::M)
                    .text_size(text_size::META)
                    .child(div().text_color(theme.accent).child(l))
                    .child(
                        div()
                            .id("cancel-reply")
                            .text_color(theme.text_muted)
                            .cursor_pointer()
                            .hover(|s| s.text_color(theme.text))
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                this.reply_to = None;
                                cx.notify();
                            }))
                            .child("Cancel"),
                    )
            }))
            .child(
                div()
                    // Esc in the box drops a reply and gives the keys back to the panel.
                    .on_action(cx.listener(|this, _: &InputEscape, _, cx| {
                        this.reply_to = None;
                        this.refocus = true;
                        cx.notify();
                    }))
                    .children(self.composer.clone().map(|c| {
                        // A failed post shakes the box it was put back in.
                        let refused = self.refused;
                        let b = div().child(crate::fields::comment_box(&c));
                        if refused > 0 {
                            crate::motion::shake(b, ("refused", refused as usize))
                                .into_any_element()
                        } else {
                            b.into_any_element()
                        }
                    })),
            )
            .child(list)
    }
}

/// A comment shown before monday has confirmed it: its stand-in id counts down
/// from the top of the id range (see Root's `next_temp_id`).
fn is_sending(id: Id) -> bool {
    id > Id::MAX / 2
}

/// A field row's height: the kit's medium picker, so plain and picked values line up.
const ROW_H: gpui::Pixels = px(32.);

/// What an empty field says: what you can do with it, or "None" when Tuesday
/// can't change it. Friendlier than a dash, and it says the row is clickable.
fn empty_hint(kind: ColumnKind) -> &'static str {
    use ColumnKind as K;
    match kind {
        K::Status => "Set status",
        K::Dropdown => "Choose options",
        K::Rating => "Rate",
        K::Team => "Choose a team",
        K::People | K::Person => "Assign",
        K::Date => "Pick a date",
        K::Timeline => "Set dates",
        K::Week => "Pick a week",
        K::Hour => "Set a time",
        K::Text | K::Name => "Add text",
        K::LongText => "Add notes",
        K::Numbers => "Add a number",
        K::Link => "Add a link",
        K::Email => "Add an email",
        K::Phone => "Add a phone number",
        K::WorldClock => "Choose a time zone",
        K::Checkbox => "Tick",
        _ => "None",
    }
}

/// A tab's count, quieter than its name.
fn count(n: usize, theme: &tuesday_ui::Theme) -> gpui::Div {
    div()
        .ml(space::XS)
        .text_color(theme.text_muted)
        .child(SharedString::from(n.to_string()))
}

/// A field with nothing in it, shown after the filled ones.
fn is_blank(cell: &crate::prepared::CellView) -> bool {
    cell.text.trim().is_empty() && matches!(cell.fill, None | Some(crate::prepared::Fill::Empty))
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
            self.pickers.prepare(
                &now,
                &[ix],
                None,
                window,
                cx,
                |_, id, column, kind, value, cx| {
                    cx.emit(BoardEvent::Edit {
                        item: id,
                        column: column.to_string(),
                        kind,
                        value,
                    })
                },
            );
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

        let cursor_on = |n: usize| self.keyboard && n == field;
        // One "label → value" row per field, in column order: labels on one edge,
        // values on another, so the eye runs down a single line.
        let mut filled = vec![];
        let mut blank = vec![];
        for (i, (col, v)) in columns.iter().zip(&it.values).enumerate() {
            let cell = crate::prepared::cell(col.kind, v, &col.settings, &data.ctx);
            let n = i + 1;
            let picker = self.pickers.get(it.id, i).cloned();
            let has_picker = picker.is_some();
            let editable = tuesday_columns::editable(col.kind) && !has_picker;
            let empty = is_blank(&cell);
            let trigger_text = cell.text.clone();
            let value = div()
                .relative()
                .when(n == field, |d| {
                    d.child(crate::board::track_bounds(&self.field_bounds))
                })
                .flex_1()
                .min_w_0()
                .min_h(ROW_H)
                .flex()
                .items_center()
                .when_some(picker, |d, state| {
                    d.h(ROW_H).child(crate::cell_pickers::element(
                        &state,
                        theme.text,
                        gpui_kit::component::Size::Medium,
                        ROW_H,
                        crate::cell_pickers::Look::Field,
                        empty_hint(col.kind),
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
                .when(!has_picker, |d| {
                    // Line up with the pickers' values, which sit behind the kit's
                    // own medium padding.
                    let d = d.pl(px(10.));
                    if empty {
                        d.text_color(theme.text_muted).child(empty_hint(col.kind))
                    } else if let Some(f) = cell.fill {
                        let c = f.color(&theme);
                        d.child(
                            div()
                                .h(px(22.))
                                .px(px(9.))
                                .flex()
                                .items_center()
                                .rounded(px(4.))
                                .bg(c)
                                .text_color(tuesday_ui::theme::contrast::ink_on(c))
                                .text_size(text_size::COLUMN)
                                .font_weight(FontWeight::MEDIUM)
                                .child(cell.text.clone()),
                        )
                    } else {
                        // Plain text wraps: a description reads in full.
                        d.py(space::XS).child(cell.text.clone())
                    }
                });
            let row = div()
                .id(("field", n))
                .flex()
                .items_start()
                .gap(space::M)
                .px(space::S)
                .rounded(px(6.))
                .when(cursor_on(n), |d| d.bg(theme.selected))
                // Only rows you can change light up under the pointer.
                .when(editable || has_picker, |d| d.hover(|s| s.bg(theme.raised)))
                .when(editable, |d| {
                    d.cursor_pointer().on_click(cx.listener(
                        move |this, e: &ClickEvent, window, cx| {
                            this.edit(n, e.position(), window, cx)
                        },
                    ))
                })
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .h(ROW_H)
                        .flex()
                        .items_center()
                        .text_size(text_size::COLUMN)
                        .text_color(theme.text_muted)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .child(col.title.clone()),
                )
                .child(value);
            if empty {
                blank.push(row);
            } else {
                filled.push(row);
            }
        }
        // Filled fields first, then the empty ones, each saying what it takes.
        let fields = div().flex().flex_col().children(filled).children(blank);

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
            .children(kids.into_iter().map(|(name, status)| {
                div()
                    .h(px(34.))
                    .px(space::S)
                    .flex()
                    .items_center()
                    .gap(space::M)
                    .rounded(px(6.))
                    .overflow_hidden()
                    .hover(|s| s.bg(theme.raised))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(name),
                    )
                    .children(status.filter(|st| !is_blank(st)).map(|st| {
                        let c = st.fill.map(|f| f.color(&theme));
                        div()
                            .flex_none()
                            .max_w(px(160.))
                            .h(px(22.))
                            .px(px(9.))
                            .flex()
                            .items_center()
                            .rounded(px(4.))
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(text_size::META)
                            .font_weight(FontWeight::MEDIUM)
                            .when_some(c, |d, c| {
                                d.bg(c).text_color(tuesday_ui::theme::contrast::ink_on(c))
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
                d.child(
                    Tab::new()
                        .label("Subtasks")
                        .suffix(count(kid_total, &theme)),
                )
            })
            .child(
                Tab::new()
                    .label("Comments")
                    .suffix(count(comment_count, &theme)),
            );
        let header = div()
            .flex()
            .flex_col()
            .gap(space::XS)
            // Where the task lives, as a tag above its name (not a field of it).
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::XS)
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .px(space::S)
                    .child("in")
                    .child(div().w(px(220.)).child(group_select)),
            )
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
                            .px(space::S)
                            .py(space::XXS)
                            .rounded(px(6.))
                            .text_size(text_size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(cursor_on(0), |d| d.bg(theme.selected))
                            .hover(|s| s.bg(theme.raised))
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
                            // The kit Sheet has its own close button.
                            .when(!self.embedded && !self.in_sheet, |d| {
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
            );
        let panel = div()
            .id("task-panel")
            .occlude()
            // Docked on the right, full height, like monday's item panel; or filling
            // the preview pane.
            // Fills the kit Sheet (side panel) or the Columns preview pane.
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(space::XL)
            .p(space::XXL)
            .bg(if self.in_sheet {
                theme.bg
            } else {
                theme.nested()
            })
            // The kit Sheet draws its own edge.
            .when(!self.in_sheet, |d| {
                d.border_l_1().border_color(theme.border)
            })
            .text_color(theme.text)
            .font_family(theme.font_family)
            .text_size(text_size::BODY)
            .child(header)
            .child(tab_bar)
            .when(tab == 0, |d| d.child(fields))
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
        div()
            .key_context("TaskWindow")
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::close))
            .on_action(cx.listener(Self::next_field))
            .on_action(cx.listener(Self::prev_field))
            .on_action(cx.listener(Self::edit_field))
            .when(self.in_sheet, |d| {
                d.on_action(cx.listener(Self::next_task))
                    .on_action(cx.listener(Self::prev_task))
            })
            .on_action(cx.listener(Self::comment))
            .on_action(cx.listener(Self::move_to_group))
            .on_action(cx.listener(Self::duplicate))
            .on_action(cx.listener(Self::archive))
            .size_full()
            .child(panel)
            .children(editor)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editable_fields_say_what_to_do_and_the_rest_say_none() {
        assert_eq!(empty_hint(ColumnKind::Date), "Pick a date");
        assert_eq!(empty_hint(ColumnKind::Person), "Assign");
        assert_eq!(empty_hint(ColumnKind::File), "None");
        // Every kind Tuesday can edit gets its own words.
        for k in [
            ColumnKind::Status,
            ColumnKind::Text,
            ColumnKind::Numbers,
            ColumnKind::Link,
        ] {
            assert!(tuesday_columns::editable(k));
            assert_ne!(empty_hint(k), "None");
        }
    }
}
