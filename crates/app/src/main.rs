//! Tuesday: a fast, lean monday.com client. See docs/plan.md.
//!
//! - `TUESDAY_SELFCHECK=1`: check the font is really drawn, then quit (scripts/check.sh).
//! - `TUESDAY_BENCH=open`: print the time from launch to the first frame showing tasks,
//!   read from the local copy (no network), then quit.
//! - `TUESDAY_BENCH=task|palette|scroll`: task window, palette, scrolling timings.
//! - `TUESDAY_BENCH=keys TUESDAY_KEYS="j enter escape cmd-k"`: press keys one per frame and
//!   print what is open after each (checks shortcuts without a keyboard).
//! - `TUESDAY_LOG=1`: debug timings on stderr.
//! - `TUESDAY_DB=<path>`: use another database file.

mod board;
mod editors;
mod palette;
mod prepared;
mod root;
mod selfcheck;
mod task;

use std::{path::PathBuf, sync::Arc, time::Instant};

use gpui::{App, Bounds, KeyBinding, WindowBounds, WindowOptions, actions, prelude::*, px, size};
use gpui_platform::application;
use tuesday_store::Store;

actions!(tuesday, [Refresh, Quit, OpenPalette]);

fn main() {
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

    application().run(move |cx: &mut App| {
        if let Err(error) = tuesday_ui::init(cx) {
            eprintln!("could not start Tuesday: {error:#}");
            cx.quit();
            return;
        }
        cx.bind_keys([
            KeyBinding::new("cmd-r", Refresh, None),
            KeyBinding::new("cmd-q", Quit, None),
            KeyBinding::new("cmd-k", OpenPalette, None),
        ]);
        cx.on_action(|_: &Quit, cx| cx.quit());
        task::bind_keys(cx);
        board::bind_keys(cx);
        let bounds = Bounds::centered(None, size(px(1400.), px(860.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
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
                    cx.new(|cx| root::Root::new(store, preload, started, window, cx))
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
