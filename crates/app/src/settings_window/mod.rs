//! The Settings window, opened with ⌘, or Tuesday → Settings….
//!
//! It follows the macOS conventions: one window, changes take effect at once (no Save
//! button), and it opens on the page you used last.
//!
//! ## How to add a setting
//!
//! 1. Add the field and its default in `tuesday_settings` (see that crate's docs).
//! 2. Add a row on its page here: a `SettingItem` in the page's file, reading the value
//!    with `settings::get(cx)` and writing it with `settings::update(cx, |s| ...)`.
//! 3. For a new page, add a file with `pub fn page(pages, window, cx) -> SettingPage`
//!    and list it in [`PAGES`]. A row that keeps state between frames (focus, say) is
//!    a view made once in [`Pages::new`].

mod appearance;
mod boards;
mod preview;
mod updates;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, Global, Render,
    TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions, div, prelude::*, px, size,
};
use gpui_kit::component::setting::{SelectIndex, SettingPage, Settings, SettingsState};
use tuesday_ui::theme::ActiveTheme;

use crate::{CloseWindow, settings};

/// The pages, in sidebar order.
const PAGES: &[fn(&Pages, &mut Window, &mut App) -> SettingPage] =
    &[appearance::page, boards::page, updates::page];

/// Views that pages show and that must live as long as the window.
pub struct Pages {
    theme_picker: Entity<appearance::ThemePicker>,
}

impl Pages {
    fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            theme_picker: cx.new(|cx| appearance::ThemePicker::new(window, cx)),
        }
    }
}

/// The open Settings window, so ⌘, brings it forward instead of opening another.
/// (the window, whether one is being opened).
#[derive(Default)]
struct OpenWindow(Option<WindowHandle<gpui_kit::base::Root>>, bool);

impl Global for OpenWindow {}

/// Open the Settings window, or bring the open one to the front.
pub fn open(cx: &mut App) {
    if cx.try_global::<OpenWindow>().is_some_and(|w| w.1) {
        return;
    }
    if let Some(handle) = cx.try_global::<OpenWindow>().and_then(|w| w.0)
        && handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let bounds = Bounds::centered(None, size(px(820.), px(600.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(640.), px(480.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Settings".into()),
            appears_transparent: true,
            traffic_light_position: Some(gpui::point(px(14.), px(14.))),
        }),
        ..Default::default()
    };
    // Opening is asynchronous: mark it, so a second ⌘, meanwhile doesn't open another.
    cx.set_global(OpenWindow(None, true));
    let opening = cx.open_window(options, |window, cx| {
        let view = cx.new(|cx| SettingsView::new(window, cx));
        cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
    });
    cx.spawn(async move |cx| {
        let handle = match opening.await {
            Ok(handle) => Some(handle),
            Err(e) => {
                log::warn!("could not open Settings: {e:#}");
                None
            }
        };
        cx.update(|cx| cx.set_global(OpenWindow(handle, false)));
    })
    .detach();
}

struct SettingsView {
    focus: FocusHandle,
    state: Entity<SettingsState>,
    pages: Pages,
}

impl SettingsView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            focus,
            state: cx.new(|cx| SettingsState::new(window, cx)),
            pages: Pages::new(window, cx),
        }
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Remember the page for next time (a no-op unless it changed).
        let page = self.state.read(cx).selected_index().page_ix;
        if page != settings::get(cx).window.last_settings_page {
            cx.defer(move |cx| settings::update(cx, |s| s.window.last_settings_page = page));
        }
        let last = settings::get(cx)
            .window
            .last_settings_page
            .min(PAGES.len() - 1);
        let theme = cx.theme().clone();
        let pages: Vec<SettingPage> = PAGES
            .iter()
            .map(|page| page(&self.pages, window, cx))
            .collect();
        div()
            .key_context("SettingsWindow")
            .track_focus(&self.focus)
            // ⌘W closes this window (in the main window it hides the app).
            .on_action(cx.listener(|_, _: &CloseWindow, window, _| window.remove_window()))
            .size_full()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(theme.font_family)
            .pt(px(28.)) // room for the traffic lights
            .child(
                Settings::new("settings")
                    .state(&self.state)
                    .default_selected_index(SelectIndex {
                        page_ix: last,
                        group_ix: None,
                    })
                    .sidebar_width(px(200.))
                    .pages(pages),
            )
    }
}
