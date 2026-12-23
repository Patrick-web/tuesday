//! A search box over a list: type to filter, ↑/↓ to move, Enter to choose, Esc to
//! close. With `multi`, Enter and clicks toggle items and the list stays open. Used for
//! status labels, dropdowns and people (and later the ⌘K palette).

use gpui::{
    App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, KeyBinding,
    SharedString, Subscription, UniformListScrollHandle, Window, actions, div, prelude::*, px,
    uniform_list,
};
use gpui_kit::component::{Icon, IconName};

use crate::{
    InputEvent, TextInput,
    theme::{ActiveTheme, space, text_size},
};

actions!(picker, [SelectPrev, SelectNext]);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectPrev, Some("Picker")),
        KeyBinding::new("down", SelectNext, Some("Picker")),
        KeyBinding::new("ctrl-p", SelectPrev, Some("Picker")),
        KeyBinding::new("ctrl-n", SelectNext, Some("Picker")),
    ]);
}

#[derive(Clone, Debug)]
pub struct PickerItem {
    pub label: SharedString,
    /// Shown as a swatch (status labels) or ignored.
    pub color: Option<Hsla>,
    /// Smaller text after the label (an email, a team).
    pub detail: Option<SharedString>,
    pub selected: bool,
}

impl PickerItem {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            color: None,
            detail: None,
            selected: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum PickerEvent {
    /// Single choice made (index into the items given).
    Chosen(usize),
    /// Multi: the selection changed; the indexes now selected.
    Changed(Vec<usize>),
    Dismissed,
}

pub struct Picker {
    input: Entity<TextInput>,
    list: std::sync::Arc<PickerList>,
    matches: Vec<usize>,
    highlighted: usize,
    multi: bool,
    scroll: UniformListScrollHandle,
    /// The query, lowercased.
    input_text_lower: String,
    width: gpui::Pixels,
    _input_events: Subscription,
}

/// Items with their text lowercased once for filtering. Can be built on a background
/// thread and shared between pickers (the palette lists every task).
#[derive(Clone, Default)]
pub struct PickerList {
    pub items: Vec<PickerItem>,
    haystack: Vec<String>,
}

impl PickerList {
    pub fn new(items: Vec<PickerItem>) -> Self {
        let haystack = items
            .iter()
            .map(|i| match &i.detail {
                Some(d) => format!("{} {}", i.label, d).to_lowercase(),
                None => i.label.to_lowercase(),
            })
            .collect();
        Self { items, haystack }
    }
}

/// Indexes of the items whose text holds every word of `query` (already lowercased).
pub fn filter_items(haystack: &[String], query: &str) -> Vec<usize> {
    let words: Vec<&str> = query.split_whitespace().collect();
    haystack
        .iter()
        .enumerate()
        .filter(|(_, h)| words.iter().all(|w| h.contains(w)))
        .map(|(i, _)| i)
        .collect()
}

const ROW: f32 = 30.0;
const MAX_ROWS: usize = 9;

impl EventEmitter<PickerEvent> for Picker {}

impl Picker {
    pub fn new(
        items: Vec<PickerItem>,
        multi: bool,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_list(
            std::sync::Arc::new(PickerList::new(items)),
            multi,
            placeholder,
            window,
            cx,
        )
    }

    pub fn with_list(
        list: std::sync::Arc<PickerList>,
        multi: bool,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = cx.new(|cx| TextInput::new(placeholder.to_string(), cx));
        let sub = cx.subscribe_in(&input, window, |this, _, e: &InputEvent, _, cx| match e {
            InputEvent::Changed => this.filter(cx),
            InputEvent::Submit | InputEvent::SubmitBack => this.confirm(cx),
            InputEvent::Cancel => cx.emit(PickerEvent::Dismissed),
            InputEvent::Up => this.move_by(-1, cx),
            InputEvent::Down => this.move_by(1, cx),
        });
        let highlighted = if multi {
            0
        } else {
            list.items.iter().position(|i| i.selected).unwrap_or(0)
        };
        let mut this = Self {
            input,
            matches: vec![],
            width: px(260.),
            list,
            highlighted,
            multi,
            scroll: UniformListScrollHandle::new(),
            input_text_lower: String::new(),
            _input_events: sub,
        };
        this.scroll
            .scroll_to_item(this.highlighted, gpui::ScrollStrategy::Center);
        this.filter_inner();
        this
    }

    pub fn with_width(mut self, width: gpui::Pixels) -> Self {
        self.width = width;
        self
    }

    /// Type a query (used by the speed benchmark).
    pub fn set_query(&mut self, q: &str, cx: &mut Context<Self>) {
        self.input.update(cx, |i, cx| i.set_text(q.to_string(), cx));
        self.filter(cx);
    }

    pub fn match_count(&self) -> usize {
        self.matches.len()
    }

    fn filter_inner(&mut self) {
        self.matches = filter_items(&self.list.haystack, &self.input_text_lower);
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        self.input_text_lower = self.input.read(cx).text(cx).to_lowercase();
        self.filter_inner();
        self.highlighted = 0;
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        cx.notify();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        let Some(&ix) = self.matches.get(self.highlighted) else {
            return;
        };
        self.pick(ix, cx);
    }

    fn pick(&mut self, ix: usize, cx: &mut Context<Self>) {
        if self.multi {
            let list = std::sync::Arc::make_mut(&mut self.list);
            list.items[ix].selected = !list.items[ix].selected;
            let selected = list
                .items
                .iter()
                .enumerate()
                .filter(|(_, i)| i.selected)
                .map(|(i, _)| i)
                .collect();
            cx.emit(PickerEvent::Changed(selected));
            cx.notify();
        } else {
            cx.emit(PickerEvent::Chosen(ix));
        }
    }

    fn select_prev(&mut self, _: &SelectPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.move_by(-1, cx);
    }

    fn select_next(&mut self, _: &SelectNext, _: &mut Window, cx: &mut Context<Self>) {
        self.move_by(1, cx);
    }

    /// Move the highlight up (-1) or down (1) the list.
    fn move_by(&mut self, delta: isize, cx: &mut Context<Self>) {
        let n = self.matches.len() as isize;
        let next = self.highlighted as isize + delta;
        if (0..n).contains(&next) {
            self.highlighted = next as usize;
            self.scroll
                .scroll_to_item(self.highlighted, gpui::ScrollStrategy::Nearest);
            cx.notify();
        }
    }
}

impl Focusable for Picker {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.focus_handle(cx)
    }
}

impl Render for Picker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let rows = self.matches.len().clamp(1, MAX_ROWS);
        div()
            .key_context("Picker")
            .on_action(cx.listener(Self::select_prev))
            .on_action(cx.listener(Self::select_next))
            .w(self.width)
            .flex()
            .flex_col()
            .bg(theme.popover)
            .border_1()
            .border_color(theme.border_strong)
            .rounded(px(8.))
            .shadow_lg()
            .overflow_hidden()
            .text_size(text_size::CELL)
            .child(
                div()
                    .px(space::M)
                    .py(space::S)
                    .flex()
                    .items_center()
                    .gap(space::S)
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Icon::new(IconName::Search)
                            .size(px(14.))
                            .text_color(theme.text_muted),
                    )
                    .child(self.input.clone()),
            )
            .child(if self.matches.is_empty() {
                div()
                    .p(space::M)
                    .text_color(theme.text_muted)
                    .child("No matches")
                    .into_any_element()
            } else {
                uniform_list(
                    "picker-items",
                    self.matches.len(),
                    cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                        let theme = cx.theme().clone();
                        range
                            .map(|row| {
                                let ix = this.matches[row];
                                let item = &this.list.items[ix];
                                let hl = row == this.highlighted;
                                div()
                                    .id(row)
                                    .h(px(ROW))
                                    .px(space::M)
                                    .flex()
                                    .items_center()
                                    .gap(space::M)
                                    .rounded(px(4.))
                                    .w_full()
                                    .cursor_pointer()
                                    .when(hl, |d| d.bg(theme.selected))
                                    .hover(|d| d.bg(theme.raised))
                                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                        this.pick(ix, cx)
                                    }))
                                    .when(this.multi, |d| {
                                        d.child(div().w(px(14.)).when(item.selected, |d| {
                                            d.child(
                                                Icon::new(IconName::Check)
                                                    .size(px(14.))
                                                    .text_color(theme.accent),
                                            )
                                        }))
                                    })
                                    .when_some(item.color, |d, c| {
                                        d.child(div().size(px(14.)).rounded(px(4.)).bg(c))
                                    })
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .text_ellipsis()
                                            .child(item.label.clone()),
                                    )
                                    .when_some(item.detail.clone(), |d, detail| {
                                        d.child(
                                            div()
                                                .text_size(text_size::META)
                                                .text_color(theme.text_muted)
                                                .whitespace_nowrap()
                                                .child(detail),
                                        )
                                    })
                            })
                            .collect()
                    }),
                )
                .track_scroll(&self.scroll)
                .h(px(ROW * rows as f32 + 8.))
                .p(space::XS)
                .into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::filter_items;

    #[test]
    fn every_word_must_match_in_any_order() {
        let h: Vec<String> = ["fix mombasa transfer client", "mombasa hotel", "nairobi"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(filter_items(&h, ""), vec![0, 1, 2]);
        assert_eq!(filter_items(&h, "mombasa"), vec![0, 1]);
        assert_eq!(filter_items(&h, "transfer mom"), vec![0]);
        assert!(filter_items(&h, "zzz").is_empty());
    }

    /// `cargo test -p tuesday-ui --release -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn search_speed_at_scale() {
        for n in [11_318usize, 100_000] {
            let h: Vec<String> = (0..n)
                .map(|i| {
                    format!(
                        "task {i} transfer to hotel number {} client overview",
                        i * 7
                    )
                })
                .collect();
            let q = "transfer mombasa";
            let mut worst = 0.0f64;
            for end in 1..=q.len() {
                let t = std::time::Instant::now();
                std::hint::black_box(filter_items(&h, &q[..end]));
                worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
            }
            println!("RESULT search n={n} worst_keystroke_ms={worst:.2}");
        }
    }
}
