//! The Appearance page: the theme picker and the translucent window.

use gpui::{
    App, ClickEvent, Context, FocusHandle, KeyDownEvent, Render, SharedString, Window, div,
    prelude::*, px,
};
use gpui_kit::component::{
    Icon, IconName,
    setting::{SettingField, SettingGroup, SettingItem, SettingPage},
};
use tuesday_settings::{GlassAmount, ThemeChoice};
use tuesday_ui::theme::{ActiveTheme, defs, space, text_size};

use super::{Pages, preview::preview};
use crate::settings;

pub fn page(pages: &Pages, _: &mut Window, cx: &mut App) -> SettingPage {
    let glass_on = settings::get(cx).appearance.translucent_window;
    let picker = pages.theme_picker.clone();
    let amounts = GlassAmount::ALL
        .into_iter()
        .map(|a| (SharedString::from(a.id()), SharedString::from(a.name())))
        .collect();
    SettingPage::new("Appearance")
        .group(
            SettingGroup::new()
                .title("Theme")
                .description(
                    "Status and group colours come from monday.com and look the same in every theme.",
                )
                .item(
                    SettingItem::render(move |_, _, _| picker.clone())
                        .keywords(["theme", "colour", "color", "dark", "light", "black"]),
                ),
        )
        .group(
            SettingGroup::new()
                .title("Window")
                .item(
                    SettingItem::new(
                        "Translucent window",
                        SettingField::switch(
                            |cx: &App| settings::get(cx).appearance.translucent_window,
                            |on: bool, cx: &mut App| {
                                settings::update(cx, |s| s.appearance.translucent_window = on)
                            },
                        )
                        .default_value(false),
                    )
                    .description(
                        "The desktop shows through the whole window, blurred, in any theme. Off while macOS's Reduce transparency is on.",
                    )
                    .keywords([
                        "blur",
                        "glass",
                        "transparent",
                        "translucent",
                        "vibrancy",
                        "see-through",
                    ]),
                )
                .item(
                    SettingItem::new(
                        "Transparency",
                        SettingField::dropdown(
                            amounts,
                            |cx: &App| settings::get(cx).appearance.glass_amount.id().into(),
                            |id: SharedString, cx: &mut App| {
                                let amount = GlassAmount::from(id.to_string());
                                settings::update(cx, |s| s.appearance.glass_amount = amount);
                            },
                        )
                        .default_value(SharedString::from(GlassAmount::default().id())),
                    )
                    .description("How much of the desktop shows through. Strong trades some contrast in dark themes for the look.")
                    .disabled(!glass_on)
                    .keywords(["blur", "glass", "transparent", "translucent", "opacity"]),
                ),
        )
}

const CARD_W: f32 = 184.;
const CARD_H: f32 = 116.;

/// The choices in order: every built-in theme, then Follow macOS.
fn choices() -> Vec<ThemeChoice> {
    defs::builtin()
        .iter()
        .map(|t| ThemeChoice::Fixed(t.id.clone()))
        .chain([ThemeChoice::System])
        .collect()
}

/// A grid of theme cards. Click a card, or use the arrow keys and Enter.
pub struct ThemePicker {
    focus: FocusHandle,
    /// The card the arrow keys are on.
    cursor: usize,
}

impl ThemePicker {
    pub fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let current = &settings::get(cx).appearance.theme;
        let cursor = choices().iter().position(|c| c == current).unwrap_or(0);
        Self {
            focus: cx.focus_handle(),
            cursor,
        }
    }

    fn choose(&mut self, ix: usize, cx: &mut Context<Self>) {
        self.cursor = ix;
        if let Some(choice) = choices().get(ix).cloned() {
            settings::update(cx, |s| s.appearance.theme = choice);
        }
        cx.notify();
    }

    fn on_key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let n = choices().len();
        match e.keystroke.key.as_str() {
            "right" | "down" => self.cursor = (self.cursor + 1) % n,
            "left" | "up" => self.cursor = (self.cursor + n - 1) % n,
            "enter" | "space" => return self.choose(self.cursor, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for ThemePicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let current = settings::get(cx).appearance.theme.clone();
        let focused = self.focus.is_focused(window);
        let cards = choices().into_iter().enumerate().map(|(ix, choice)| {
            let selected = choice == current;
            let (name, picture) = match &choice {
                ThemeChoice::Fixed(id) => {
                    let def = defs::find(id);
                    (
                        SharedString::from(def.name.clone()),
                        preview(&def.colors, px(CARD_W), px(CARD_H)).into_any_element(),
                    )
                }
                ThemeChoice::System => {
                    let dark = &defs::find(defs::DEFAULT_DARK).colors;
                    let light = &defs::find(defs::DEFAULT_LIGHT).colors;
                    // Light on the left, dark on the right: each half of a full preview.
                    let half = |c, right: bool| {
                        div()
                            .w(px(CARD_W / 2.))
                            .h(px(CARD_H))
                            .overflow_hidden()
                            .child(div().when(right, |d| d.ml(px(-CARD_W / 2.))).child(preview(
                                c,
                                px(CARD_W),
                                px(CARD_H),
                            )))
                    };
                    (
                        SharedString::from("Follow macOS"),
                        div()
                            .flex()
                            .child(half(light, false))
                            .child(half(dark, true))
                            .into_any_element(),
                    )
                }
            };
            let ring = if selected {
                theme.accent
            } else if focused && ix == self.cursor {
                theme.focus_ring.opacity(0.6)
            } else {
                theme.border
            };
            div()
                .id(("theme-card", ix))
                .flex()
                .flex_col()
                .gap(space::S)
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    this.choose(ix, cx)
                }))
                .child(
                    div()
                        .relative()
                        .rounded(px(10.))
                        .p(px(3.))
                        .border_2()
                        .border_color(ring)
                        .hover(|s| {
                            s.border_color(if selected {
                                theme.accent
                            } else {
                                theme.border_strong
                            })
                        })
                        .child(div().rounded(px(7.)).overflow_hidden().child(picture))
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(8.))
                                    .right(px(8.))
                                    .size(px(18.))
                                    .rounded_full()
                                    .bg(theme.accent)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(
                                        Icon::new(IconName::Check)
                                            .size(px(12.))
                                            .text_color(theme.on_fill),
                                    ),
                            )
                        }),
                )
                .child(
                    div()
                        .text_size(text_size::CELL)
                        .text_color(if selected {
                            theme.text
                        } else {
                            theme.text_muted
                        })
                        .child(name),
                )
        });
        div()
            .id("theme-picker")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .flex()
            .flex_wrap()
            .gap(space::XL)
            .py(space::S)
            .children(cards)
    }
}
