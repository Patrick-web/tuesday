//! Cell editors, shown in a popover where you clicked: a text input that understands
//! what you type (dates like `fri 2pm`, ranges like `dec 1 - 5`, numbers like `$1,200`).
//! Picked values (status, dropdown, people…) use GPUI Kit pickers in the cell itself:
//! see `cell_pickers`.

use chrono::NaiveDate;
use gpui::{
    AnyView, App, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, MouseButton, Pixels,
    Point, SharedString, Subscription, Window, anchored, deferred, div, prelude::*, px,
};
use gpui_kit::component::calendar::{Calendar, CalendarEvent, CalendarState, Date as CalDate};
use gpui_kit::component::command::{Command, CommandItem, CommandState};
use gpui_kit::component::input::{Escape as InputEscape, InputEvent, InputState};
use tuesday_columns::{CellValue, ColumnKind, FmtCtx, typed};
use tuesday_core::Id;
use tuesday_ui::theme::{ActiveTheme, space};

use crate::prepared::ColumnView;

/// What an editor reports.
pub enum EditorDone {
    /// Save this value and close.
    Commit(CellValue),
    Cancel,
}

/// An open editor, owned by the board or the task window.
pub struct OpenEditor {
    pub position: Point<Pixels>,
    /// Opened with a click: it fades in. From the keyboard it shows at once (Enter on a
    /// cell is too frequent for any motion).
    pub by_mouse: bool,
    view: AnyView,
    _events: Subscription,
}

impl OpenEditor {
    /// The popover plus a backdrop that closes it on an outside click.
    pub fn render<V: 'static>(
        &self,
        cx: &mut Context<V>,
        on_outside: impl Fn(&mut V, &mut Window, &mut Context<V>) + 'static,
    ) -> impl IntoElement {
        let theme = cx.theme().clone();
        // Pinned to the host's top-left (as a plain child it sat below the host's
        // content), and reaching well past every edge, so a click anywhere outside
        // the editor closes it.
        div()
            .absolute()
            .top_0()
            .left_0()
            .child(
                deferred(
                    div()
                        .id("editor-backdrop")
                        .absolute()
                        .top(px(-5_000.))
                        .left(px(-5_000.))
                        .size(px(20_000.))
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| on_outside(this, window, cx)),
                        ),
                )
                .with_priority(10),
            )
            .child(
                deferred(
                    anchored()
                        .position(self.position)
                        .snap_to_window_with_margin(px(8.))
                        .child({
                            let panel = div()
                                .occlude()
                                .text_color(theme.text)
                                .font_family(theme.font_family)
                                .child(self.view.clone());
                            if self.by_mouse {
                                crate::motion::rise_in(panel, "editor-in", crate::motion::QUICK, 4.)
                                    .into_any_element()
                            } else {
                                panel.into_any_element()
                            }
                        }),
                )
                .with_priority(11),
            )
    }
}

/// Is there an editor for this column? (Checkboxes toggle without one.)
pub fn has_editor(kind: ColumnKind) -> bool {
    tuesday_columns::editable(kind) && kind != ColumnKind::Checkbox
}

/// Open the editor for one cell. `on_done` runs in the host view.
#[allow(clippy::too_many_arguments)]
pub fn open<V: 'static>(
    item: Id,
    column: &ColumnView,
    current: &CellValue,
    ctx: &FmtCtx,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
    on_done: impl Fn(&mut V, EditorDone, &mut Window, &mut Context<V>) + 'static,
) -> Option<OpenEditor> {
    use ColumnKind as K;
    let kind = column.kind;
    if !has_editor(kind) {
        return None;
    }
    let (view, focus, events) = match kind {
        // Picked values use GPUI Kit's Select and Combobox in the cell itself.
        _ if crate::cell_pickers::is_picker(kind) => return None,
        _ => {
            let text = initial_text(kind, current, ctx);
            let hint = match kind {
                K::Date => "fri 2pm, +3d, dec 24",
                K::Timeline => "dec 1 - dec 5",
                K::Numbers => "Number",
                K::Link => "https://…",
                K::Hour => "9:30",
                K::Week => "Any day in the week: fri, dec 24",
                K::WorldClock => "Africa/Nairobi",
                _ => "",
            };
            let offset = ctx.utc_offset_minutes;
            let previous = current.clone();
            let on_done = std::rc::Rc::new(on_done);
            let calendar = calendar_for(kind, current, window, cx).map(|cal| {
                let on_done = on_done.clone();
                let previous = previous.clone();
                let sub = cx.subscribe_in(
                    &cal,
                    window,
                    move |this, _, e: &CalendarEvent, window, cx| {
                        let CalendarEvent::Selected(date) = e;
                        let value = match *date {
                            CalDate::Single(Some(d)) => {
                                parse_typed(kind, &d.to_string(), &previous, offset)
                            }
                            CalDate::Range(Some(a), Some(b)) => Some(CellValue::Timeline {
                                from: a.to_string(),
                                to: b.to_string(),
                            }),
                            _ => None,
                        };
                        if let Some(v) = value {
                            on_done(this, EditorDone::Commit(v), window, cx)
                        }
                    },
                );
                (cal, sub)
            });
            let theme = cx.theme().clone();
            let width = column
                .width
                .max(if calendar.is_some() { 300. } else { 260. });
            let wrapped =
                cx.new(|cx| InputBox::new(hint, &text, width, theme.raised, calendar, window, cx));
            let sub = cx.subscribe_in(
                &wrapped,
                window,
                move |this, _, e: &BoxEvent, window, cx| {
                    let done = match e {
                        BoxEvent::Submit(text) => {
                            match parse_typed(kind, text, &previous, offset) {
                                Some(v) => EditorDone::Commit(v),
                                None => return, // can't read it yet: keep editing
                            }
                        }
                        BoxEvent::Cancel => EditorDone::Cancel,
                    };
                    on_done(this, done, window, cx)
                },
            );
            let focus = wrapped.read(cx).input.focus_handle(cx);
            (AnyView::from(wrapped), focus, sub)
        }
    };
    window.focus(&focus, cx);
    let _ = item;
    Some(OpenEditor {
        position,
        by_mouse: false,
        view,
        _events: events,
    })
}

/// One choice in a list opened by `open_choice`.
pub struct ChoiceItem {
    pub label: SharedString,
    /// Shown as a swatch (a status label or a group).
    pub color: Option<Hsla>,
}

impl ChoiceItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            color: None,
        }
    }
}

enum ChoiceEvent {
    Chosen(usize),
    Dismissed,
}

/// A searchable list in a popover, drawn with GPUI Kit's `Command`.
struct ChoiceList {
    state: Entity<CommandState>,
    items: Vec<ChoiceItem>,
    placeholder: SharedString,
}

impl EventEmitter<ChoiceEvent> for ChoiceList {}

impl Focusable for ChoiceList {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.state.focus_handle(cx)
    }
}

impl Render for ChoiceList {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let me = cx.weak_entity();
        let items = self.items.iter().map(|it| {
            let (label, color) = (it.label.clone(), it.color);
            CommandItem::new().label(label.clone()).child(move |_, _| {
                div()
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .when_some(color, |d, c| {
                        d.child(div().size(px(12.)).flex_none().rounded(px(3.)).bg(c))
                    })
                    .child(label.clone())
            })
        });
        let (a, b) = (me.clone(), me);
        div()
            .w(px(300.))
            .rounded(px(8.))
            .border_1()
            .border_color(theme.border_strong)
            .bg(theme.popover)
            .shadow_lg()
            .overflow_hidden()
            .child(
                Command::new(&self.state)
                    .placeholder(self.placeholder.clone())
                    .max_h(px(320.))
                    .items(items)
                    .on_confirm(move |ix, _, cx| {
                        a.update(cx, |_, cx| cx.emit(ChoiceEvent::Chosen(ix.row)))
                            .ok();
                    })
                    .on_cancel(move |_, cx| {
                        b.update(cx, |_, cx| cx.emit(ChoiceEvent::Dismissed)).ok();
                    }),
            )
    }
}

/// A one-choice list in a popover (a person or status to filter by).
/// `on_done` gets the chosen index, or `None` when dismissed.
pub fn open_choice<V: 'static>(
    items: Vec<ChoiceItem>,
    placeholder: &str,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
    on_done: impl Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>) + 'static,
) -> OpenEditor {
    let placeholder = SharedString::from(placeholder.to_string());
    let list = cx.new(|cx| ChoiceList {
        state: cx.new(|cx| CommandState::new(window, cx)),
        items,
        placeholder,
    });
    let sub = cx.subscribe_in(
        &list,
        window,
        move |this, _, e: &ChoiceEvent, window, cx| match e {
            ChoiceEvent::Chosen(i) => on_done(this, Some(*i), window, cx),
            ChoiceEvent::Dismissed => on_done(this, None, window, cx),
        },
    );
    let focus = list.focus_handle(cx);
    window.focus(&focus, cx);
    OpenEditor {
        position,
        by_mouse: false,
        view: AnyView::from(list),
        _events: sub,
    }
}

/// Rename editor (the Name column).
pub fn open_name<V: 'static>(
    item: Id,
    name: &str,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
    on_done: impl Fn(&mut V, EditorDone, &mut Window, &mut Context<V>) + 'static,
) -> OpenEditor {
    let column = ColumnView {
        id: "name".into(),
        title: "Name".into(),
        width: 380.,
        kind: ColumnKind::Name,
        settings: Default::default(),
    };
    open(
        item,
        &column,
        &CellValue::Text(name.to_string()),
        &FmtCtx::default(),
        position,
        window,
        cx,
        on_done,
    )
    .expect("names are editable")
}

/// The text an input starts with: what you'd type to get the current value.
fn initial_text(kind: ColumnKind, v: &CellValue, ctx: &FmtCtx) -> String {
    use ColumnKind as K;
    match (kind, v) {
        (_, CellValue::Empty) => String::new(),
        (K::Date | K::Timeline, _) => {
            tuesday_columns::monday_text(kind, v, &Default::default(), ctx)
        }
        (K::Link, CellValue::Link { url, .. }) => url.clone(),
        (K::Email, CellValue::Email { email, .. }) => email.clone(),
        (K::Phone, CellValue::Phone { phone, .. }) => phone.clone(),
        (K::Hour, CellValue::Hour { hour, minute }) => format!("{hour:02}:{minute:02}"),
        (K::Week, CellValue::Week { start, .. }) => start.clone(),
        (K::WorldClock, CellValue::WorldClock(tz)) => tz.clone(),
        (_, CellValue::Text(t) | CellValue::LongText(t) | CellValue::Number(t)) => t.clone(),
        _ => tuesday_columns::monday_text(kind, v, &Default::default(), ctx),
    }
}

fn today(offset_minutes: i32) -> NaiveDate {
    (chrono::Utc::now() + chrono::Duration::minutes(offset_minutes as i64)).date_naive()
}

/// Read what was typed into a value of this column's type. Empty text clears the cell.
pub fn parse_typed(
    kind: ColumnKind,
    text: &str,
    previous: &CellValue,
    offset: i32,
) -> Option<CellValue> {
    use ColumnKind as K;
    let t = text.trim();
    if t.is_empty() {
        return Some(match kind {
            K::Name => return None, // a task needs a name
            _ => CellValue::Empty,
        });
    }
    Some(match kind {
        K::Name | K::Text => CellValue::Text(t.to_string()),
        K::LongText => CellValue::LongText(t.to_string()),
        K::Numbers => CellValue::Number(typed::parse_number(t)?),
        K::Date => {
            let d = typed::parse_date(t, today(offset))?;
            let (date, time) = d.to_utc(offset);
            CellValue::Date { date, time }
        }
        K::Timeline => {
            let (from, to) = typed::parse_range(t, today(offset)).or_else(|| {
                let d = typed::parse_date(t, today(offset))?.date;
                Some((d, d))
            })?;
            CellValue::Timeline {
                from: from.format("%Y-%m-%d").to_string(),
                to: to.format("%Y-%m-%d").to_string(),
            }
        }
        K::Link => {
            let url = if t.contains("://") {
                t.to_string()
            } else {
                format!("https://{t}")
            };
            let text = match previous {
                CellValue::Link { text, url: old } if !text.is_empty() && text != old => {
                    text.clone()
                }
                _ => url.clone(),
            };
            CellValue::Link { url, text }
        }
        K::Email => {
            if !t.contains('@') {
                return None;
            }
            CellValue::Email {
                email: t.to_string(),
                text: t.to_string(),
            }
        }
        K::Phone => CellValue::Phone {
            phone: t
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '+')
                .collect(),
            country: match previous {
                CellValue::Phone { country, .. } => country.clone(),
                _ => None,
            },
        },
        K::Week => {
            use chrono::Datelike;
            let d = typed::parse_date(t, today(offset))?.date;
            let monday = d - chrono::Duration::days(d.weekday().num_days_from_monday() as i64);
            CellValue::Week {
                start: monday.format("%Y-%m-%d").to_string(),
                end: (monday + chrono::Duration::days(6))
                    .format("%Y-%m-%d")
                    .to_string(),
            }
        }
        K::WorldClock => {
            // Region/City names such as Africa/Nairobi or Europe/London.
            if !t.contains('/') || t.contains(' ') {
                return None;
            }
            CellValue::WorldClock(t.to_string())
        }
        K::Hour => {
            let time = typed::parse_time(t).or_else(|| typed::parse_time(&format!("{t}:00")))?;
            use chrono::Timelike;
            CellValue::Hour {
                hour: time.hour(),
                minute: time.minute(),
            }
        }
        _ => return None,
    })
}

/// A calendar for date and timeline cells, opened on the current value.
fn calendar_for<V: 'static>(
    kind: ColumnKind,
    current: &CellValue,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Option<Entity<CalendarState>> {
    let day = |s: &str| s.get(..10)?.parse::<jiff::civil::Date>().ok();
    let date = match (kind, current) {
        (ColumnKind::Date, CellValue::Date { date, .. }) => CalDate::Single(day(date)),
        (ColumnKind::Date, _) => CalDate::Single(None),
        (ColumnKind::Timeline, CellValue::Timeline { from, to }) => {
            CalDate::Range(day(from), day(to))
        }
        (ColumnKind::Timeline, _) => CalDate::Range(None, None),
        _ => return None,
    };
    Some(cx.new(|cx| {
        let mut state = CalendarState::new(window, cx);
        state.set_date(date, window, cx);
        state
    }))
}

/// A text input in a popover box, with a calendar under it for dates.
struct InputBox {
    input: Entity<InputState>,
    width: f32,
    bg: gpui::Hsla,
    calendar: Option<(Entity<CalendarState>, Subscription)>,
    _input_events: Subscription,
}

/// Enter (with the text) or Esc in an editor's text box.
enum BoxEvent {
    Submit(String),
    Cancel,
}

impl EventEmitter<BoxEvent> for InputBox {}

impl InputBox {
    fn new(
        hint: &str,
        text: &str,
        width: f32,
        bg: gpui::Hsla,
        calendar: Option<(Entity<CalendarState>, Subscription)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let (hint, text) = (hint.to_string(), text.to_string());
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder(hint);
            state.set_value(text, window, cx);
            // Typing replaces the old value.
            state.select_all(window, cx);
            state
        });
        let events = cx.subscribe(&input, |_, input, e: &InputEvent, cx| {
            if let InputEvent::PressEnter { .. } = e {
                cx.emit(BoxEvent::Submit(input.read(cx).value().to_string()));
            }
        });
        Self {
            input,
            width,
            bg,
            calendar,
            _input_events: events,
        }
    }
}

impl Render for InputBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            // The kit's input passes Esc on when it has nothing of its own to close.
            .on_action(cx.listener(|_, _: &InputEscape, _, cx| cx.emit(BoxEvent::Cancel)))
            .w(px(self.width))
            .p(space::S)
            .bg(self.bg)
            .border_1()
            .border_color(theme.border)
            .rounded(px(8.))
            .shadow_lg()
            .child(crate::fields::text_box(&self.input))
            .when_some(self.calendar.as_ref(), |el, (cal, _)| {
                el.child(
                    div()
                        .mt(space::S)
                        .pt(space::S)
                        .border_t_1()
                        .border_color(theme.border)
                        .child(Calendar::new(cal)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Datelike;

    #[test]
    fn typed_values_for_each_type() {
        let p = |k, s| parse_typed(k, s, &CellValue::Empty, 180);
        assert_eq!(
            p(ColumnKind::Numbers, "$1,200"),
            Some(CellValue::Number("1200".into()))
        );
        assert_eq!(p(ColumnKind::Numbers, "lots"), None);
        assert_eq!(
            p(ColumnKind::Text, "  "),
            Some(CellValue::Empty),
            "empty clears"
        );
        assert_eq!(p(ColumnKind::Name, ""), None, "a task keeps a name");
        assert_eq!(
            p(ColumnKind::Link, "monday.com"),
            Some(CellValue::Link {
                url: "https://monday.com".into(),
                text: "https://monday.com".into()
            })
        );
        assert_eq!(
            p(ColumnKind::Hour, "9"),
            Some(CellValue::Hour { hour: 9, minute: 0 })
        );
        assert_eq!(p(ColumnKind::Email, "nope"), None);
        assert_eq!(
            p(ColumnKind::Week, "2026-12-10"),
            Some(CellValue::Week {
                start: "2026-12-07".into(),
                end: "2026-12-13".into()
            }),
            "the Monday-to-Sunday week holding the day"
        );
        assert_eq!(p(ColumnKind::WorldClock, "Nairobi"), None);
        let year = today(180).year();
        match p(ColumnKind::Date, "dec 24 14:00") {
            Some(CellValue::Date { date, time }) => {
                assert!(date.ends_with("-12-24"));
                assert!(
                    date.starts_with(&year.to_string())
                        || date.starts_with(&(year + 1).to_string())
                );
                assert_eq!(time.as_deref(), Some("11:00:00"), "stored in UTC");
            }
            other => panic!("{other:?}"),
        }
    }
}
