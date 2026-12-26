//! Tuesday: a fast, lean monday.com client. See docs/plan.md.
//!
//! - `TUESDAY_SELFCHECK=1`: check the font is really drawn, then quit (scripts/check.sh).
//! - `TUESDAY_BENCH=open`: print the time from launch to the first frame showing tasks,
//!   read from the local copy (no network), then quit.
//! - `TUESDAY_BENCH=task|palette|scroll`: task window, palette, scrolling timings.
//! - `TUESDAY_BENCH=keys TUESDAY_KEYS="j enter escape cmd-k"`: press keys one per frame and
//!   print what is open after each (checks shortcuts without a keyboard).
//! - `TUESDAY_BENCH=shoot TUESDAY_KEYS="j hover:400,300 enter"`: like keys, but pause after
//!   each step and print `SHOT n step` so `scripts/shoot.sh` can photograph the window.
//! - `TUESDAY_SIZE=1440x900`: window size.
//! - `TUESDAY_LOG=1`: debug timings on stderr.
//! - `TUESDAY_DB=<path>`: use another database file.
// A window app on Windows: no console window behind it (release builds).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod board;
mod cell_pickers;
mod editors;
mod fields;
mod motion;
mod palette;
mod prepared;
mod root;
mod selfcheck;
mod settings;
mod settings_window;
mod status_bar;
mod task;
mod ui_rules;
mod updater;

use std::{path::PathBuf, sync::Arc, time::Instant};

use gpui::{App, Bounds, KeyBinding, WindowBounds, WindowOptions, actions, prelude::*, px, size};
use gpui_platform::application;
use tuesday_store::Store;

actions!(
    tuesday,
    [
        Refresh,
        Quit,
        OpenPalette,
        Hide,
        HideOthers,
        Minimize,
        Zoom,
        CloseWindow,
        OpenSettings,
        ToggleSidebar,
        TogglePin,
        CheckForUpdates
    ]
);

/// The menu bar. Edit items reach the focused text field through their actions.
fn menus() -> Vec<gpui::Menu> {
    use gpui::{Menu, MenuItem, OsAction};
    use gpui_kit::component::input::{Copy, Cut, Paste, SelectAll};
    let menu = |name: &'static str, items| Menu {
        name: name.into(),
        items,
        disabled: false,
    };
    let mut app_items = vec![
        MenuItem::action("Settings…", OpenSettings),
        MenuItem::separator(),
        MenuItem::action("Hide Tuesday", Hide),
        MenuItem::action("Hide Others", HideOthers),
        MenuItem::separator(),
        MenuItem::action("Quit Tuesday", Quit),
    ];
    if updater::enabled() {
        app_items.insert(0, MenuItem::action("Check for Updates…", CheckForUpdates));
    }
    vec![
        menu("Tuesday", app_items),
        menu(
            "Edit",
            vec![
                MenuItem::os_action("Cut", Cut, OsAction::Cut),
                MenuItem::os_action("Copy", Copy, OsAction::Copy),
                MenuItem::os_action("Paste", Paste, OsAction::Paste),
                MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
            ],
        ),
        menu(
            "View",
            vec![
                MenuItem::action("Command Palette", OpenPalette),
                MenuItem::action("Show or Hide Sidebar", ToggleSidebar),
                MenuItem::action("Pin or Unpin Board", TogglePin),
                MenuItem::action("Check for Changes", Refresh),
            ],
        ),
        menu(
            "Window",
            vec![
                MenuItem::action("Minimize", Minimize),
                MenuItem::action("Zoom", Zoom),
                MenuItem::separator(),
                MenuItem::action("Close", CloseWindow),
            ],
        ),
    ]
}

/// Write panics to ~/Library/Logs/Tuesday/crash.log (a GUI app has no visible stderr),
/// then let the default hook print them too.
fn log_panics() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(home) = std::env::var_os("HOME") {
            let dir = std::path::Path::new(&home).join("Library/Logs/Tuesday");
            let _ = std::fs::create_dir_all(&dir);
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("crash.log"))
            {
                use std::io::Write;
                let secs = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let _ = writeln!(
                    f,
                    "--- {secs} (unix seconds) v{}\n{info}\n{}",
                    env!("CARGO_PKG_VERSION"),
                    std::backtrace::Backtrace::force_capture()
                );
            }
        }
        default(info);
    }));
}

fn main() {
    log_panics();
    let started = Instant::now();
    if std::env::var("TUESDAY_LOG").is_ok() {
        init_logging(started);
    }
    let self_check = std::env::var("TUESDAY_SELFCHECK").is_ok();
    let store = if self_check {
        None
    } else {
        let path = std::env::var_os("TUESDAY_DB")
            .map(PathBuf::from)
            .unwrap_or_else(Store::default_path);
        match Store::open(&path) {
            Ok(s) => Some(Arc::new(s)),
            Err(e) => {
                eprintln!("could not open {}: {e:#}", path.display());
                std::process::exit(1);
            }
        }
    };
    log::debug!("store open");
    // Read the board while GPUI sets up the window (about 170 ms), not after.
    let preload = store.clone().map(|store| {
        let (tx, rx) = futures::channel::oneshot::channel();
        std::thread::spawn(move || tx.send(root::Startup::load(&store)).ok());
        rx
    });
    let mut preload = Some(preload);
    // Settings are read before the window opens, so it starts in the chosen theme.
    let mut loaded_settings = Some(settings::load());

    application()
        .with_assets(tuesday_ui::Assets)
        .run(move |cx: &mut App| {
            cx.on_action(|_: &OpenSettings, cx| settings_window::open(cx));
            if let Err(error) = tuesday_ui::init(cx) {
                eprintln!("could not start Tuesday: {error:#}");
                cx.quit();
                return;
            }
            if let Some((s, file, problem)) = loaded_settings.take() {
                settings::init(s, file, problem, cx);
                updater::init(cx);
            }
            cx.bind_keys([
                KeyBinding::new("cmd-r", Refresh, None),
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-k", OpenPalette, None),
                KeyBinding::new("cmd-,", OpenSettings, None),
                KeyBinding::new("cmd-\\", ToggleSidebar, None),
            ]);
            cx.bind_keys([
                KeyBinding::new("cmd-h", Hide, None),
                KeyBinding::new("alt-cmd-h", HideOthers, None),
                KeyBinding::new("cmd-m", Minimize, None),
                KeyBinding::new("cmd-w", CloseWindow, None),
            ]);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.on_action(|_: &CheckForUpdates, cx| updater::check_now(cx));
            cx.on_action(|_: &Hide, cx| cx.hide());
            cx.on_action(|_: &HideOthers, cx| cx.hide_other_apps());
            let on_window = |cx: &mut App, f: fn(&mut gpui::Window)| {
                if let Some(w) = cx.active_window() {
                    w.update(cx, |_, window, _| f(window)).ok();
                }
            };
            cx.on_action(move |_: &Minimize, cx| on_window(cx, |w| w.minimize_window()));
            cx.on_action(move |_: &Zoom, cx| on_window(cx, |w| w.zoom_window()));
            // One window: ⌘W hides it rather than quitting, so the board, its scroll position
            // and the polling stay as they were when you come back.
            cx.on_action(|_: &CloseWindow, cx| cx.hide());
            cx.set_menus(menus());
            task::bind_keys(cx);
            board::bind_keys(cx);
            // TUESDAY_SIZE=1440x900 fixes the window size (for screenshots).
            let (w, h) = std::env::var("TUESDAY_SIZE")
                .ok()
                .and_then(|v| {
                    let (w, h) = v.split_once('x')?;
                    Some((w.parse().ok()?, h.parse().ok()?))
                })
                .unwrap_or((1400., 860.));
            let bounds = Bounds::centered(None, size(px(w), px(h)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                // Draw our own top strip: the sidebar runs under the traffic lights, like Mail.
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Tuesday".into()),
                    appears_transparent: true,
                    traffic_light_position: Some(gpui::point(px(14.), px(14.))),
                }),
                ..Default::default()
            };
            match store.clone().zip(preload.take().flatten()) {
                None => cx
                    .open_window(options, |_, cx| {
                        cx.new(|_| selfcheck::Shell {
                            self_check: true,
                            checked: false,
                        })
                    })
                    .detach_and_log_err(cx),
                Some((store, preload)) => cx
                    .open_window(options, move |window, cx| {
                        let view =
                            cx.new(|cx| root::Root::new(store, preload, started, window, cx));
                        // GPUI Kit's root draws notifications, dialogs and tooltips.
                        cx.new(|cx| gpui_kit::base::Root::new(view, window, cx))
                    })
                    .detach_and_log_err(cx),
            }
            cx.activate(true);
        });
}

fn init_logging(started: Instant) {
    struct Stderr(Instant);
    impl log::Log for Stderr {
        fn enabled(&self, m: &log::Metadata) -> bool {
            m.target().starts_with("tuesday") || m.target().starts_with("monday")
        }
        fn log(&self, r: &log::Record) {
            if self.enabled(r.metadata()) {
                eprintln!(
                    "[{:.3}] {} {}",
                    self.0.elapsed().as_secs_f64(),
                    r.target(),
                    r.args()
                );
            }
        }
        fn flush(&self) {}
    }
    log::set_logger(Box::leak(Box::new(Stderr(started)))).ok();
    log::set_max_level(log::LevelFilter::Debug);
}
