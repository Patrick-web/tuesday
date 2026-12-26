//! Tuesday's settings: a typed, versioned JSON file in Application Support.
//!
//! ## How to add a setting
//!
//! 1. Add a field to the section it belongs to (or a new section struct), with its
//!    default in that section's `Default`. Every section is `#[serde(default)]`, so an
//!    older file without the field loads with the default.
//! 2. Add one row for it on its page in the Settings window
//!    (`crates/app/src/settings_window/`).
//! 3. If it needs to act when changed, react in `crates/app/src/settings.rs`.
//!
//! Renaming or changing the meaning of a field needs a step in [`migrate`] and a bump
//! of [`CURRENT_VERSION`].
//!
//! Keys this build doesn't know are kept (`extra`), so running an older build never
//! deletes settings a newer one wrote.

use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The version this build writes.
pub const CURRENT_VERSION: u32 = 1;

/// Everything the user can set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub version: u32,
    pub appearance: AppearanceSettings,
    pub boards: BoardSettings,
    pub sidebar: SidebarSettings,
    pub status_bar: StatusBarSettings,
    pub updates: UpdateSettings,
    pub window: WindowSettings,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: CURRENT_VERSION,
            appearance: Default::default(),
            boards: Default::default(),
            sidebar: Default::default(),
            status_bar: Default::default(),
            updates: Default::default(),
            window: Default::default(),
            extra: Default::default(),
        }
    }
}

/// The Appearance page.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme: ThemeChoice,
    /// The whole window lets the desktop show through, blurred, over any theme.
    /// (Earlier builds glassed only the sidebar, under the old name.)
    #[serde(alias = "translucent_sidebar")]
    pub translucent_window: bool,
    /// How much shows through while `translucent_window` is on.
    pub glass_amount: GlassAmount,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// How see-through a translucent window is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum GlassAmount {
    Subtle,
    #[default]
    Medium,
    Strong,
}

impl GlassAmount {
    pub const ALL: [GlassAmount; 3] = [
        GlassAmount::Subtle,
        GlassAmount::Medium,
        GlassAmount::Strong,
    ];

    pub fn id(self) -> &'static str {
        match self {
            GlassAmount::Subtle => "subtle",
            GlassAmount::Medium => "medium",
            GlassAmount::Strong => "strong",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            GlassAmount::Subtle => "Subtle",
            GlassAmount::Medium => "Medium",
            GlassAmount::Strong => "Strong",
        }
    }
}

impl From<String> for GlassAmount {
    /// An amount this build doesn't know reads as the default.
    fn from(s: String) -> Self {
        GlassAmount::ALL
            .into_iter()
            .find(|a| a.id() == s)
            .unwrap_or_default()
    }
}

impl From<GlassAmount> for String {
    fn from(a: GlassAmount) -> Self {
        a.id().into()
    }
}

/// The Boards page, and each board's view.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BoardSettings {
    /// The view a board opens in until you pick one for it.
    pub default_view: ViewKind,
    /// The view picked for each board, by board id.
    pub views: BTreeMap<String, ViewKind>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl BoardSettings {
    /// The view to show a board in.
    pub fn view_for(&self, board: &str) -> ViewKind {
        self.views.get(board).copied().unwrap_or(self.default_view)
    }
}

/// How a board is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum ViewKind {
    /// Groups as sections, each a table: monday's layout.
    #[default]
    Table,
    /// One tree: group, task, subtask, with every column.
    Outline,
    /// Finder-style panes: groups, tasks, subtasks, then the details.
    Columns,
}

impl ViewKind {
    pub const ALL: [ViewKind; 3] = [ViewKind::Table, ViewKind::Outline, ViewKind::Columns];

    pub fn id(self) -> &'static str {
        match self {
            ViewKind::Table => "table",
            ViewKind::Outline => "outline",
            ViewKind::Columns => "columns",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            ViewKind::Table => "Table",
            ViewKind::Outline => "Outline",
            ViewKind::Columns => "Columns",
        }
    }
}

impl From<String> for ViewKind {
    /// A view this build doesn't know (written by a newer one) reads as the default.
    fn from(s: String) -> Self {
        ViewKind::ALL
            .into_iter()
            .find(|v| v.id() == s)
            .unwrap_or_default()
    }
}

impl From<ViewKind> for String {
    fn from(v: ViewKind) -> Self {
        v.id().into()
    }
}

/// The sidebar: hidden or shown, and the boards pinned to its top.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarSettings {
    pub collapsed: bool,
    /// Board ids, in the order they were pinned.
    pub pinned: Vec<String>,
    /// Workspaces opened in the sidebar (ids; `"main"` for the main workspace).
    /// Every other workspace starts folded shut.
    pub opened: Vec<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl SidebarSettings {
    pub fn is_pinned(&self, board: &str) -> bool {
        self.pinned.iter().any(|b| b == board)
    }

    pub fn is_open(&self, workspace: &str) -> bool {
        self.opened.iter().any(|w| w == workspace)
    }

    /// Open a workspace in the sidebar, or fold it shut again.
    pub fn toggle_open(&mut self, workspace: &str) {
        if self.is_open(workspace) {
            self.opened.retain(|w| w != workspace);
        } else {
            self.opened.push(workspace.to_string());
        }
    }

    /// Pin a board at the end, or unpin it.
    pub fn toggle_pin(&mut self, board: &str) {
        if self.is_pinned(board) {
            self.pinned.retain(|b| b != board);
        } else {
            self.pinned.push(board.to_string());
        }
    }
}

/// The strip along the bottom of the window.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatusBarSettings {
    /// Show the app's CPU and memory use.
    pub show_performance: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for StatusBarSettings {
    fn default() -> Self {
        Self {
            show_performance: true,
            extra: Default::default(),
        }
    }
}

/// Updates to Tuesday itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Look for, download and install new versions in the background.
    pub automatic: bool,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        Self {
            automatic: true,
            extra: Default::default(),
        }
    }
}

/// Remembered window state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowSettings {
    /// The page the Settings window showed last.
    pub last_settings_page: usize,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Which theme to use. Stored as the theme's id, or `"system"`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub enum ThemeChoice {
    /// Light or dark theme to match macOS.
    System,
    /// One theme by id, such as `"black"`.
    Fixed(String),
}

impl ThemeChoice {
    pub const SYSTEM: &'static str = "system";
}

impl Default for ThemeChoice {
    fn default() -> Self {
        ThemeChoice::Fixed("black".into())
    }
}

impl From<String> for ThemeChoice {
    fn from(s: String) -> Self {
        if s == Self::SYSTEM {
            ThemeChoice::System
        } else {
            ThemeChoice::Fixed(s)
        }
    }
}

impl From<ThemeChoice> for String {
    fn from(c: ThemeChoice) -> Self {
        match c {
            ThemeChoice::System => ThemeChoice::SYSTEM.into(),
            ThemeChoice::Fixed(id) => id,
        }
    }
}

/// Bring settings written by an older build up to [`CURRENT_VERSION`].
pub fn migrate(mut s: Settings) -> Settings {
    // Version 1 is the first: nothing to move yet. Future steps go here, oldest first:
    // if s.version < 2 { ...; }
    if s.version < CURRENT_VERSION {
        s.version = CURRENT_VERSION;
    }
    s
}

/// Why settings couldn't be read (they fall back to defaults).
#[derive(Debug)]
pub enum LoadProblem {
    /// The file wasn't valid; it was moved aside to `kept_at`.
    Unreadable {
        error: String,
        kept_at: PathBuf,
    },
    Io(io::Error),
}

/// The settings file on disk.
#[derive(Clone, Debug)]
pub struct SettingsFile {
    path: PathBuf,
}

impl SettingsFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// `~/Library/Application Support/Tuesday/settings.json`
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library/Application Support/Tuesday/settings.json")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Read the settings. A missing file gives the defaults. A broken file is moved to
    /// `settings.json.bad` (so nothing is lost) and the defaults are used.
    pub fn load(&self) -> (Settings, Option<LoadProblem>) {
        let text = match std::fs::read_to_string(&self.path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return (Settings::default(), None),
            Err(e) => return (Settings::default(), Some(LoadProblem::Io(e))),
        };
        match serde_json::from_str::<Settings>(&text) {
            Ok(s) => (migrate(s), None),
            Err(e) => {
                let kept_at = self.path.with_extension("json.bad");
                let problem = match std::fs::rename(&self.path, &kept_at) {
                    Ok(()) => LoadProblem::Unreadable {
                        error: e.to_string(),
                        kept_at,
                    },
                    Err(io) => LoadProblem::Io(io),
                };
                (Settings::default(), Some(problem))
            }
        }
    }

    /// Write the settings: to a temporary file first, then renamed over the real one,
    /// so a crash mid-write never leaves a half-written file.
    pub fn save(&self, s: &Settings) -> io::Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(s).map_err(io::Error::other)?;
        std::fs::write(&tmp, text + "\n")?;
        std::fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file(name: &str) -> SettingsFile {
        let dir =
            std::env::temp_dir().join(format!("tuesday-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        SettingsFile::new(dir.join("settings.json"))
    }

    #[test]
    fn missing_file_gives_defaults() {
        let f = temp_file("missing");
        let (s, problem) = f.load();
        assert_eq!(s, Settings::default());
        assert!(problem.is_none());
        assert_eq!(s.appearance.theme, ThemeChoice::Fixed("black".into()));
    }

    #[test]
    fn old_sidebar_glass_turns_on_the_window_glass() {
        let a: AppearanceSettings =
            serde_json::from_str(r#"{"translucent_sidebar": true}"#).unwrap();
        assert!(a.translucent_window);
        assert_eq!(a.glass_amount, GlassAmount::Medium);
        let a: AppearanceSettings = serde_json::from_str(r#"{"glass_amount": "strong"}"#).unwrap();
        assert!(!a.translucent_window);
        assert_eq!(a.glass_amount, GlassAmount::Strong);
    }

    #[test]
    fn round_trip() {
        let f = temp_file("round");
        let mut s = Settings::default();
        s.appearance.theme = ThemeChoice::System;
        s.window.last_settings_page = 2;
        f.save(&s).unwrap();
        assert_eq!(f.load().0, s);
        let text = std::fs::read_to_string(f.path()).unwrap();
        assert!(text.contains("\"theme\": \"system\""), "{text}");
        assert!(!f.path().with_extension("json.tmp").exists());
    }

    #[test]
    fn missing_fields_take_defaults_and_unknown_keys_survive() {
        let f = temp_file("unknown");
        std::fs::create_dir_all(f.path().parent().unwrap()).unwrap();
        std::fs::write(
            f.path(),
            r#"{"appearance":{"theme":"graphite","font_scale":1.2},"panels":{"docked":[1]}}"#,
        )
        .unwrap();
        let (s, problem) = f.load();
        assert!(problem.is_none());
        assert_eq!(s.appearance.theme, ThemeChoice::Fixed("graphite".into()));
        assert_eq!(s.window, WindowSettings::default());
        assert!(
            s.status_bar.show_performance,
            "performance shows unless turned off"
        );
        assert_eq!(
            s.version, CURRENT_VERSION,
            "an unversioned file is migrated"
        );
        f.save(&s).unwrap();
        let text = std::fs::read_to_string(f.path()).unwrap();
        assert!(text.contains("font_scale"), "{text}");
        assert!(text.contains("docked"), "{text}");
    }

    #[test]
    fn views_per_board_with_a_default() {
        let f = temp_file("views");
        let mut s = Settings::default();
        assert_eq!(s.boards.view_for("1"), ViewKind::Table);
        s.boards.default_view = ViewKind::Outline;
        s.boards.views.insert("2".into(), ViewKind::Columns);
        f.save(&s).unwrap();
        let back = f.load().0;
        assert_eq!(back.boards.view_for("1"), ViewKind::Outline);
        assert_eq!(back.boards.view_for("2"), ViewKind::Columns);
        assert_eq!(ViewKind::from("kanban".to_string()), ViewKind::Table);
    }

    #[test]
    fn workspaces_start_folded_and_toggle_open() {
        let mut s = SidebarSettings::default();
        assert!(!s.is_open("7"));
        s.toggle_open("7");
        assert!(s.is_open("7"));
        s.toggle_open("7");
        assert!(!s.is_open("7"));
    }

    #[test]
    fn pins_keep_their_order() {
        let mut s = SidebarSettings::default();
        s.toggle_pin("3");
        s.toggle_pin("1");
        s.toggle_pin("2");
        s.toggle_pin("1");
        assert_eq!(s.pinned, ["3", "2"]);
        assert!(s.is_pinned("2") && !s.is_pinned("1"));
    }

    #[test]
    fn broken_file_is_kept_aside() {
        let f = temp_file("broken");
        std::fs::create_dir_all(f.path().parent().unwrap()).unwrap();
        std::fs::write(f.path(), "{ not json").unwrap();
        let (s, problem) = f.load();
        assert_eq!(s, Settings::default());
        match problem {
            Some(LoadProblem::Unreadable { kept_at, .. }) => {
                assert_eq!(std::fs::read_to_string(kept_at).unwrap(), "{ not json");
            }
            other => panic!("{other:?}"),
        }
        assert!(!f.path().exists());
    }
}
