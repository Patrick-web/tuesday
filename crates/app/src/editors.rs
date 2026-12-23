//! Cell editors, shown in a popover where you clicked. Each column type gets a picker
//! (status, dropdown, people, rating) or a text input that understands what you type
//! (dates like `fri 2pm`, ranges like `dec 1 - 5`, numbers like `$1,200`).

use chrono::NaiveDate;
use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Focusable, MouseButton, Pixels, Point,
    Subscription, Window, anchored, deferred, div, prelude::*, px,
};
use gpui_kit::component::calendar::{Calendar, CalendarEvent, CalendarState, Date as CalDate};
use tuesday_columns::{CellValue, ColumnKind, FmtCtx, PersonRef, typed};
use tuesday_core::Id;
use tuesday_ui::{
    InputEvent, Picker, PickerEvent, PickerItem, TextInput,
    theme::{ActiveTheme, space, text_size},
};

use crate::prepared::{ColumnView, hex};

/// What an editor reports.
pub enum EditorDone {
    /// Save this value and close.
    Commit(CellValue),
    /// Save this value and stay open (multi-select pickers).
    Update(CellValue),
    Cancel,
}

/// An open editor, owned by the board or the task window.
pub struct OpenEditor {
    pub position: Point<Pixels>,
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
        div()
            .child(
                deferred(
                    div()
                        .id("editor-backdrop")
                        .absolute()
                        .top_0()
                        .left_0()
                        .size(px(10_000.))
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
                        .child(
                            div()
                                .occlude()
                                .text_color(theme.text)
                                .font_family(theme.font_family)
                                .child(self.view.clone()),
                        ),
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
        K::Status | K::Dropdown | K::Rating => {
            let multi = kind == K::Dropdown;
            let (items, values) = label_items(kind, column, current);
            let picker = cx.new(|cx| Picker::new(items, multi, "Search labels", window, cx));
            let sub = cx.subscribe_in(
                &picker,
                window,
                move |this, _, e: &PickerEvent, window, cx| {
                    let done = match e {
                        PickerEvent::Chosen(i) => EditorDone::Commit(values[*i].clone()),
                        PickerEvent::Changed(sel) => EditorDone::Update(CellValue::Dropdown(
                            sel.iter()
                                .filter_map(|i| match &values[*i] {
                                    CellValue::Status(id) => Some(*id),
                                    _ => None,
                                })
                                .collect(),
                        )),
                        PickerEvent::Dismissed => EditorDone::Cancel,
                    };
                    on_done(this, done, window, cx)
                },
            );
            picker_parts(picker, sub, cx)
        }
        K::Team => {
            let (items, values) = team_items(ctx, current);
            let picker = cx.new(|cx| Picker::new(items, false, "Search teams", window, cx));
            let sub = cx.subscribe_in(
                &picker,
                window,
                move |this, _, e: &PickerEvent, window, cx| {
                    let done = match e {
                        PickerEvent::Chosen(i) => EditorDone::Commit(values[*i].clone()),
                        PickerEvent::Dismissed => EditorDone::Cancel,
                        PickerEvent::Changed(_) => return,
                    };
                    on_done(this, done, window, cx)
                },
            );
            picker_parts(picker, sub, cx)
        }
        K::People | K::Person => {
            let chosen: Vec<PersonRef> = match current {
                CellValue::People(p) => p.clone(),
                _ => vec![],
            };
            let mut people: Vec<(PersonRef, String, Option<&str>)> = ctx
                .users
                .iter()
                .map(|(id, n)| (PersonRef::Person(*id), n.clone(), None))
                .chain(
                    ctx.teams
                        .iter()
                        .map(|(id, n)| (PersonRef::Team(*id), n.clone(), Some("Team"))),
                )
                .collect();
            // People already chosen first, then by name.
            people.sort_by_key(|(r, n, _)| (!chosen.contains(r), n.to_lowercase()));
            let items = people
                .iter()
                .map(|(r, n, detail)| PickerItem {
                    label: n.clone().into(),
                    color: None,
                    detail: detail.map(Into::into),
                    selected: chosen.contains(r),
                })
                .collect();
            let refs: Vec<PersonRef> = people.into_iter().map(|(r, _, _)| r).collect();
            let picker = cx.new(|cx| Picker::new(items, true, "Search people", window, cx));
            let sub = cx.subscribe_in(
                &picker,
                window,
                move |this, _, e: &PickerEvent, window, cx| {
                    let done = match e {
                        PickerEvent::Changed(sel) => {
                            let list: Vec<PersonRef> =
                                sel.iter().map(|i| refs[*i].clone()).collect();
                            EditorDone::Update(if list.is_empty() {
                                CellValue::Empty
                            } else {
                                CellValue::People(list)
                            })
                        }
                        PickerEvent::Chosen(_) => return,
                        PickerEvent::Dismissed => EditorDone::Cancel,
                    };
                    on_done(this, done, window, cx)
                },
            );
            picker_parts(picker, sub, cx)
        }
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
            let input = cx.new(|cx| {
                let mut i = TextInput::new(hint, cx);
                i.set_text(text, cx);
                i
            });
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
            let sub = cx.subscribe_in(
                &input,
                window,
                move |this, input: &Entity<TextInput>, e: &InputEvent, window, cx| {
                    let done = match e {
                        InputEvent::Submit => {
                            let text = input.read(cx).text(cx).to_string();
                            match parse_typed(kind, &text, &previous, offset) {
                                Some(v) => EditorDone::Commit(v),
                                None => return, // can't read it yet: keep editing
                            }
                        }
                        InputEvent::Cancel => EditorDone::Cancel,
                        InputEvent::Changed
                        | InputEvent::SubmitBack
                        | InputEvent::Up
                        | InputEvent::Down => return,
                    };
                    on_done(this, done, window, cx)
                },
            );
            let focus = input.focus_handle(cx);
            let theme = cx.theme().clone();
            let wrapped = cx.new(|_| InputBox {
                input,
                width: column
                    .width
                    .max(if calendar.is_some() { 300. } else { 260. }),
                bg: theme.raised,
                calendar,
            });
            (AnyView::from(wrapped), focus, sub)
        }
    };
    window.focus(&focus, cx);
    let _ = item;
    Some(OpenEditor {
        position,
        view,
        _events: events,
    })
}

/// A one-choice picker in a popover (e.g. which group to move a task to).
/// `on_done` gets the chosen index, or `None` when dismissed.
pub fn open_choice<V: 'static>(
    items: Vec<PickerItem>,
    placeholder: &str,
    position: Point<Pixels>,
    window: &mut Window,
    cx: &mut Context<V>,
    on_done: impl Fn(&mut V, Option<usize>, &mut Window, &mut Context<V>) + 'static,
) -> OpenEditor {
    let picker = cx.new(|cx| Picker::new(items, false, placeholder, window, cx));
    let sub = cx.subscribe_in(
        &picker,
        window,
        move |this, _, e: &PickerEvent, window, cx| match e {
            PickerEvent::Chosen(i) => on_done(this, Some(*i), window, cx),
            PickerEvent::Dismissed => on_done(this, None, window, cx),
            PickerEvent::Changed(_) => {}
        },
    );
    let (view, focus, events) = picker_parts(picker, sub, cx);
    window.focus(&focus, cx);
    OpenEditor {
        position,
        view,
        _events: events,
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

fn picker_parts(
    picker: Entity<Picker>,
    sub: Subscription,
    cx: &mut App,
) -> (AnyView, FocusHandle, Subscription) {
    let focus = picker.focus_handle(cx);
    (AnyView::from(picker), focus, sub)
}

/// Team choices, with the value each one sets (the last clears the cell).
pub fn team_items(ctx: &FmtCtx, current: &CellValue) -> (Vec<PickerItem>, Vec<CellValue>) {
    let mut teams: Vec<(Id, String)> = ctx.teams.iter().map(|(id, n)| (*id, n.clone())).collect();
    teams.sort_by_key(|(_, n)| n.to_lowercase());
    let now = match current {
        CellValue::Team(id) => Some(*id),
        _ => None,
    };
    let mut items: Vec<PickerItem> = teams
        .iter()
        .map(|(id, n)| PickerItem {
            label: n.clone().into(),
            color: None,
            detail: None,
            selected: Some(*id) == now,
        })
        .collect();
    items.push(PickerItem::new("Clear"));
    let mut values: Vec<CellValue> = teams.iter().map(|(id, _)| CellValue::Team(*id)).collect();
    values.push(CellValue::Empty);
    (items, values)
}

/// Status, dropdown and rating choices, with the value each one sets.
pub fn label_items(
    kind: ColumnKind,
    column: &ColumnView,
    current: &CellValue,
) -> (Vec<PickerItem>, Vec<CellValue>) {
    if kind == ColumnKind::Rating {
        let now = match current {
            CellValue::Rating(r) => *r,
            _ => 0,
        };
        let items = (0..=5)
            .map(|r| PickerItem {
                label: if r == 0 {
                    "No rating".into()
                } else {
                    "★".repeat(r as usize).into()
                },
                color: None,
                detail: None,
                selected: r == now,
            })
            .collect();
        let values = (0..=5)
            .map(|r| {
                if r == 0 {
                    CellValue::Empty
                } else {
                    CellValue::Rating(r)
                }
            })
            .collect();
        return (items, values);
    }
    let mut labels: Vec<_> = column
        .settings
        .labels
        .iter()
        .filter(|l| !l.name.is_empty())
        .collect();
    labels.sort_by_key(|l| l.position);
    let selected = |id: i64| match current {
        CellValue::Status(s) => *s == id,
        CellValue::Dropdown(ids) => ids.contains(&id),
        _ => false,
    };
    let mut items: Vec<PickerItem> = labels
        .iter()
        .map(|l| PickerItem {
            label: l.name.clone().into(),
            color: l
                .color
                .as_deref()
                .and_then(hex)
                .map(|c| gpui::rgb(c).into()),
            detail: None,
            selected: selected(l.id),
        })
        .collect();
    // For dropdowns the Status values are only carriers of label IDs (see `open`).
    let mut values: Vec<CellValue> = labels.iter().map(|l| CellValue::Status(l.id)).collect();
    if kind == ColumnKind::Status {
        items.push(PickerItem::new("Clear"));
        values.push(CellValue::Empty);
    }
    (items, values)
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
    input: Entity<TextInput>,
    width: f32,
    bg: gpui::Hsla,
    calendar: Option<(Entity<CalendarState>, Subscription)>,
}

impl Render for InputBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .w(px(self.width))
            .px(space::M)
            .py(space::S)
            .bg(self.bg)
            .border_1()
            .border_color(theme.accent)
            .rounded(px(6.))
            .shadow_lg()
            .text_size(text_size::CELL)
            .child(self.input.clone())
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
