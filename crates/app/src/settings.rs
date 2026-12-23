//! The app's settings: loaded before the first window (so the theme never flashes),
//! changed through [`update`], saved in the background.
//!
//! Views that depend on a setting read [`get`] while rendering; to act on a change, use
//! `cx.observe_global::<SettingsGlobal>`. To add a setting, see `tuesday_settings`.

use std::time::Duration;

use gpui::{App, AppContext as _, Global, Task, WindowAppearance};
use tuesday_settings::{LoadProblem, Settings, SettingsFile, ThemeChoice};
use tuesday_ui::theme::{self, defs};

pub struct SettingsGlobal {
    settings: Settings,
    file: SettingsFile,
    /// Set by `TUESDAY_THEME` in bench runs: show that theme, never write the file.
    read_only: bool,
    save: Option<Task<()>>,
    /// Why the file couldn't be read, shown once the window is up.
    problem: Option<String>,
}

impl Global for SettingsGlobal {}

/// Read the settings file. Runs before GPUI starts, so it takes no context.
pub fn load() -> (Settings, SettingsFile, Option<String>) {
    let file = SettingsFile::new(SettingsFile::default_path());
    let (settings, problem) = file.load();
    let problem = problem.map(|p| match p {
        LoadProblem::Unreadable { error, kept_at } => format!(
            "Settings couldn't be read ({error}), so the defaults are in use. The old file is at {}.",
            kept_at.display()
        ),
        LoadProblem::Io(e) => format!("Settings couldn't be read: {e}"),
    });
    (settings, file, problem)
}

/// Install the loaded settings and apply them. Call before opening any window.
pub fn init(mut settings: Settings, file: SettingsFile, problem: Option<String>, cx: &mut App) {
    let override_theme = std::env::var("TUESDAY_THEME").ok();
    if let Some(id) = &override_theme {
        settings.appearance.theme = ThemeChoice::from(id.clone());
    }
    cx.set_global(SettingsGlobal {
        settings,
        file,
        // Bench and screenshot runs must not change what you chose.
        read_only: override_theme.is_some() || std::env::var_os("TUESDAY_BENCH").is_some(),
        save: None,
        problem,
    });
    apply_theme(cx);
}

/// A problem reading the settings file, to show once (then `None`).
pub fn take_problem(cx: &mut App) -> Option<String> {
    cx.global_mut::<SettingsGlobal>().problem.take()
}

pub fn get(cx: &App) -> &Settings {
    &cx.global::<SettingsGlobal>().settings
}

/// Change settings. What changed takes effect at once, and the file is saved 300 ms
/// after the last change, off the main thread.
pub fn update(cx: &mut App, f: impl FnOnce(&mut Settings)) {
    let before = get(cx).clone();
    let g = cx.global_mut::<SettingsGlobal>();
    f(&mut g.settings);
    if g.settings == before {
        return;
    }
    if g.settings.appearance.theme != before.appearance.theme {
        apply_theme(cx);
    }
    let g = cx.global::<SettingsGlobal>();
    if g.read_only {
        return;
    }
    let (file, settings) = (g.file.clone(), g.settings.clone());
    let task = cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(300))
            .await;
        let saved = cx
            .background_spawn(async move { file.save(&settings) })
            .await;
        if let Err(e) = saved {
            log::warn!("could not save settings: {e}");
        }
    });
    cx.global_mut::<SettingsGlobal>().save = Some(task);
}

/// The theme the settings ask for, following macOS for "Follow macOS".
pub fn theme_def(cx: &App) -> &'static defs::ThemeDef {
    match &get(cx).appearance.theme {
        ThemeChoice::Fixed(id) => defs::find(id),
        ThemeChoice::System => match cx.window_appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => {
                defs::find(defs::DEFAULT_LIGHT)
            }
            WindowAppearance::Dark | WindowAppearance::VibrantDark => {
                defs::find(defs::DEFAULT_DARK)
            }
        },
    }
}

/// Make the chosen theme active, if it isn't already. Also called when macOS switches
/// between light and dark.
pub fn apply_theme(cx: &mut App) {
    let def = theme_def(cx);
    if cx.has_global::<theme::Theme>() && theme::Theme::id_of(cx) == def.id {
        return;
    }
    theme::set(def, cx);
}
