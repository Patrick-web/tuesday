//! The strip along the bottom of the window.
//!
//! Left: sync, one item showing the most important state. Right: the board summary,
//! the API budget, and the app's own CPU and memory use. An update to Tuesday shows
//! next to sync, only when there is something to do about it.
//!
//! The rules come from research into status bars (VS Code's guidelines, JetBrains'
//! memory indicator, Figma's offline states): workspace state on the left, context
//! on the right; few items, muted; colour only the text that needs attention, and a
//! coloured background only for a failed sync; numbers smoothed, with fixed-width
//! digits; detail in tooltips and a popover; performance numbers can be hidden.
//!
//! It is its own view, so its once-a-second sample redraws only this strip.

use std::{collections::VecDeque, time::Instant};

use gpui::{
    App, Context, Entity, Hsla, SharedString, Subscription, Task, WeakEntity, Window, div,
    prelude::*, px,
};
use gpui_kit::component::{
    Icon, IconName, Sizable as _,
    button::{Button, ButtonVariants as _},
    popover::Popover,
    status_bar::StatusBar,
    switch::Switch,
    tooltip::Tooltip,
};
use tuesday_cputime::{Usage, cpu_percent, process_usage};
use tuesday_ui::theme::{ActiveTheme, Theme, space, text_size};

use crate::{Refresh, board::BoardView, board::thousands, root::Root};

/// Seconds of history kept for the performance popover.
const HISTORY: usize = 60;
/// Seconds a level must hold before its colour changes.
const HOLD: usize = 5;
/// Calls kept back for edits (matches the poller's reserve).
pub const RESERVE: u64 = 150;

/// What the sync item shows, most important first.
#[derive(Clone, Debug, PartialEq)]
pub enum SyncState {
    /// A download or check failed.
    Failed(SharedString),
    /// Downloading boards or tasks.
    Downloading(SharedString),
    /// Edits are queued and the last send failed.
    Offline { waiting: usize },
    /// Edits are queued to send.
    Waiting(usize),
    /// A check for changes has been running for a moment.
    Checking,
    /// Checked at this local time.
    UpToDate(SharedString),
    /// Not checked since the app opened.
    NotChecked,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tone {
    Muted,
    Warning,
    Danger,
}

/// The sync item's icon, text and tone.
pub fn sync_label(state: &SyncState) -> (Icon, String, Tone) {
    match state {
        SyncState::Failed(_) => (
            Icon::new(IconName::CircleAlert),
            "Sync failed".into(),
            Tone::Danger,
        ),
        SyncState::Downloading(what) => (
            Icon::new(IconName::LoaderCircle),
            what.to_string(),
            Tone::Muted,
        ),
        SyncState::Offline { waiting } => (
            Icon::empty().path("tuesday/cloud-off.svg"),
            format!("Offline · {} saved here", changes(*waiting)),
            Tone::Warning,
        ),
        SyncState::Waiting(n) => (
            Icon::empty().path("tuesday/cloud-upload.svg"),
            format!("{} waiting", changes(*n)),
            Tone::Muted,
        ),
        SyncState::Checking => (
            Icon::new(IconName::RefreshCw),
            "Checking…".into(),
            Tone::Muted,
        ),
        SyncState::UpToDate(at) => (
            Icon::empty().path("tuesday/cloud-check.svg"),
            format!("Up to date · {at}"),
            Tone::Muted,
        ),
        SyncState::NotChecked => (
            Icon::empty().path("tuesday/cloud.svg"),
            "Not checked yet".into(),
            Tone::Muted,
        ),
    }
}

fn changes(n: usize) -> String {
    if n == 1 {
        "1 change".into()
    } else {
        format!("{n} changes")
    }
}

/// Memory as "112 MB" or "1.2 GB" (3 significant figures at most).
pub fn format_memory(bytes: u64) -> String {
    let mb = bytes as f64 / 1_048_576.0;
    if mb < 1000.0 {
        format!("{mb:.0} MB")
    } else {
        format!("{:.1} GB", mb / 1024.0)
    }
}

/// The tone a series of samples earns: a level counts only once the last `HOLD`
/// samples all reach it, so a short spike doesn't flash a colour.
pub fn held_tone(recent: &[f64], warn: f64, danger: f64) -> Tone {
    if recent.len() < HOLD {
        return Tone::Muted;
    }
    let last = &recent[recent.len() - HOLD..];
    if last.iter().all(|v| *v > danger) {
        Tone::Danger
    } else if last.iter().all(|v| *v > warn) {
        Tone::Warning
    } else {
        Tone::Muted
    }
}

/// The budget meter's tone: amber inside the edit reserve, red near empty.
pub fn budget_tone(left: u64) -> Tone {
    if left < 50 {
        Tone::Danger
    } else if left < RESERVE {
        Tone::Warning
    } else {
        Tone::Muted
    }
}

/// How often the CPU and memory figures are redrawn: every second in use, every minute
/// once the app has been left alone.
fn seconds_between_draws(idle: std::time::Duration) -> u64 {
    if idle.as_secs() < 5 { 1 } else { 60 }
}

#[derive(Clone, Copy)]
struct Sample {
    cpu: f64,
    memory: u64,
}

pub struct StatusBarView {
    root: WeakEntity<Root>,
    board: Option<Entity<BoardView>>,
    _board_watch: Option<Subscription>,
    _root_watch: Option<Subscription>,
    _update_watch: Option<Subscription>,
    samples: VecDeque<Sample>,
    /// Samples taken since the figures were last drawn.
    since_drawn: u64,
    /// The performance popover is open: its graphs move every second.
    history_open: bool,
    last: (Instant, Usage),
    _sampler: Task<()>,
    /// The kind of sync state last drawn, and how many times it has changed: each change
    /// fades the new label in.
    sync_kind: Option<std::mem::Discriminant<SyncState>>,
    sync_round: u64,
    /// Set when queued edits have all gone: the label glows in the accent once.
    sent_round: u64,
}

impl StatusBarView {
    pub fn new(root: &Entity<Root>, cx: &mut Context<Self>) -> Self {
        let sampler = cx.spawn(async move |this: WeakEntity<Self>, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(1))
                    .await;
                if this.update(cx, |this, cx| this.sample(cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            root: root.downgrade(),
            board: None,
            _board_watch: None,
            _root_watch: Some(cx.observe(root, |_, _, cx| cx.notify())),
            _update_watch: crate::updater::get(cx).map(|u| cx.observe(&u, |_, _, cx| cx.notify())),
            samples: VecDeque::with_capacity(HISTORY),
            since_drawn: 0,
            history_open: false,
            last: (Instant::now(), process_usage()),
            _sampler: sampler,
            sync_kind: None,
            sync_round: 0,
            sent_round: 0,
        }
    }

    /// One reading of CPU and memory (two system calls, about a microsecond).
    fn sample(&mut self, cx: &mut Context<Self>) {
        let now = (Instant::now(), process_usage());
        let wall = now.0.duration_since(self.last.0).as_secs_f64() * 1000.0;
        let cpu = cpu_percent(self.last.1, now.1, wall);
        self.last = now;
        if self.samples.len() == HISTORY {
            self.samples.pop_front();
        }
        self.samples.push_back(Sample {
            cpu,
            memory: now.1.memory_bytes,
        });
        // Drawing costs about 50 MB for a second or two (macOS's graphics driver), so while
        // nobody is using the app these figures don't keep it awake.
        let idle = self
            .root
            .upgrade()
            .map_or(std::time::Duration::ZERO, |r| r.read(cx).idle_for());
        self.since_drawn += 1;
        let due = self.history_open || self.since_drawn >= seconds_between_draws(idle);
        if due && crate::settings::get(cx).status_bar.show_performance {
            self.since_drawn = 0;
            cx.notify();
        }
    }

    /// Follow the board on show, so its summary stays current.
    fn watch_board(&mut self, board: Option<Entity<BoardView>>, cx: &mut Context<Self>) {
        if self.board.as_ref().map(|b| b.entity_id()) == board.as_ref().map(|b| b.entity_id()) {
            return;
        }
        self._board_watch = board
            .as_ref()
            .map(|b| cx.observe(b, |_, _, cx| cx.notify()));
        self.board = board;
    }

    fn cpu_now(&self) -> f64 {
        let n = self.samples.len().min(HOLD);
        if n == 0 {
            return 0.0;
        }
        self.samples
            .iter()
            .rev()
            .take(n)
            .map(|s| s.cpu)
            .sum::<f64>()
            / n as f64
    }
}

fn tone_color(tone: Tone, theme: &Theme) -> Hsla {
    match tone {
        Tone::Muted => theme.text_muted,
        Tone::Warning => theme.warning,
        Tone::Danger => theme.danger,
    }
}

/// One item: an icon and text, with a tooltip.
fn item(
    id: &'static str,
    icon: Option<Icon>,
    text: impl Into<SharedString>,
    color: Hsla,
    tip: impl Into<SharedString>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .h_full()
        .px(space::S)
        .flex()
        .items_center()
        .gap(space::XS)
        .rounded(px(4.))
        .text_color(color)
        .hover(|s| s.bg(theme.layer_hover()))
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .children(icon.map(|i| i.size(px(12.))))
        .child(text.into())
}

impl Render for StatusBarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let Some(root) = self.root.upgrade() else {
            return div();
        };
        let (state, detail, calls_today, board) = {
            let r = root.read(cx);
            (r.sync_state(), r.sync_detail(), r.calls_today(), r.board())
        };
        self.watch_board(board, cx);
        let show_performance = crate::settings::get(cx).status_bar.show_performance;

        // Left: sync.
        let kind = std::mem::discriminant(&state);
        if let Some(was) = self.sync_kind
            && was != kind
        {
            self.sync_round += 1;
            let was_queued = was == std::mem::discriminant(&SyncState::Waiting(0))
                || was == std::mem::discriminant(&SyncState::Offline { waiting: 0 });
            if was_queued && matches!(state, SyncState::UpToDate(_) | SyncState::Checking) {
                self.sent_round += 1;
            }
        }
        self.sync_kind = Some(kind);
        let (icon, text, tone) = sync_label(&state);
        let failed = matches!(state, SyncState::Failed(_));
        let sync = item(
            "status-sync",
            Some(icon),
            text,
            if failed {
                theme.on_fill
            } else {
                tone_color(tone, &theme)
            },
            detail,
            &theme,
        )
        .cursor_pointer()
        .when(failed, |d| d.bg(theme.danger).hover(|s| s.bg(theme.danger)))
        .on_click(|_, window, cx| window.dispatch_action(Box::new(Refresh), cx));
        let base_color = tone_color(tone, &theme);
        let sync = if self.sent_round > 0 && !failed {
            // Everything saved here has reached monday.com.
            crate::motion::glow(
                sync,
                ("sync-sent", self.sent_round as usize),
                base_color,
                theme.success,
            )
            .into_any_element()
        } else {
            sync.into_any_element()
        };
        let sync = if self.sync_round > 0 {
            crate::motion::fade_in(
                div().child(sync),
                ("sync-state", self.sync_round as usize),
                crate::motion::QUICK,
            )
            .into_any_element()
        } else {
            sync
        };

        // Right: board summary, API budget, CPU and memory.
        let summary = self.board.as_ref().map(|b| b.read(cx).summary());
        let left = crate::root::DAILY_CALLS.saturating_sub(calls_today);
        let budget_color = tone_color(budget_tone(left), &theme);
        let fill = left as f32 / crate::root::DAILY_CALLS as f32;
        let budget = item(
            "status-budget",
            None,
            format!(
                "{} / {}",
                thousands(left as usize),
                thousands(crate::root::DAILY_CALLS as usize)
            ),
            budget_color,
            format!(
                "monday.com calls left today: {} used, {RESERVE} kept back for your edits. The count starts again each day (UTC).",
                thousands(calls_today as usize)
            ),
            &theme,
        )
        .child(
            div()
                .w(px(40.))
                .h(px(4.))
                .rounded(px(2.))
                .bg(theme.border)
                .child(
                    div()
                        .h_full()
                        .rounded(px(2.))
                        .w(px(40. * fill.clamp(0., 1.)))
                        .bg(if left < RESERVE { budget_color } else { theme.text_muted }),
                ),
        );

        let mut right: Vec<gpui::AnyElement> = vec![];
        if let Some(s) = summary {
            right.push(
                div()
                    .px(space::S)
                    .text_color(theme.text_muted)
                    .child(SharedString::from(s))
                    .into_any_element(),
            );
        }
        right.push(budget.into_any_element());
        if show_performance {
            right.push(self.performance(window, &theme, cx).into_any_element());
        }

        let mut bar = StatusBar::new()
            .h(px(24.))
            .py_0()
            .px(space::S)
            .text_size(text_size::META)
            .font_family(theme.font_family)
            .left(sync);
        if let Some(update) = self.update_item(&theme, cx) {
            bar = bar.left(update);
        }
        for r in right {
            bar = bar.right(r);
        }
        div().w_full().flex_none().child(bar)
    }
}

impl StatusBarView {
    /// An update that is ready, blocked, or was asked about.
    fn update_item(&self, theme: &Theme, cx: &App) -> Option<impl IntoElement + use<>> {
        use crate::updater::State;
        let updater = crate::updater::get(cx)?;
        let (text, tip) = updater.read(cx).label()?;
        let (color, acts) = match updater.read(cx).state() {
            State::Ready(_) | State::Blocked(..) => (theme.accent, true),
            State::Failed(_) => (theme.text_muted, true),
            _ => (theme.text_muted, false),
        };
        Some(
            item("status-update", None, text, color, tip, theme).when(acts, |d| {
                d.cursor_pointer()
                    .on_click(move |_, _, cx| updater.update(cx, |u, cx| u.act(cx)))
            }),
        )
    }

    /// CPU and memory, opening a popover with the last minute of both.
    fn performance(
        &self,
        _: &mut Window,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let cpu = self.cpu_now();
        let cpus: Vec<f64> = self.samples.iter().map(|s| s.cpu).collect();
        let mems: Vec<f64> = self
            .samples
            .iter()
            .map(|s| s.memory as f64 / 1_048_576.0)
            .collect();
        let memory = self.samples.back().map_or(0, |s| s.memory);
        let cpu_color = tone_color(held_tone(&cpus, 50.0, 85.0), theme);
        let mem_color = tone_color(held_tone(&mems, 500.0, f64::INFINITY), theme);
        let trigger = Button::new("status-performance")
            .ghost()
            .xsmall()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(space::M)
                    .text_size(text_size::META)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::XS)
                            .text_color(cpu_color)
                            .child(Icon::new(IconName::Cpu).size(px(12.)))
                            // At least 4 characters, so the bar doesn't move as it changes.
                            .child(
                                div()
                                    .min_w(px(30.))
                                    .child(SharedString::from(format!("{:.0}%", cpu))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(space::XS)
                            .text_color(mem_color)
                            .child(Icon::new(IconName::MemoryStick).size(px(12.)))
                            .child(
                                div()
                                    .min_w(px(46.))
                                    .child(SharedString::from(format_memory(memory))),
                            ),
                    ),
            )
            .tooltip("Tuesday's own CPU and memory use");
        let samples: Vec<Sample> = self.samples.iter().copied().collect();
        let this = cx.weak_entity();
        Popover::new("performance")
            .anchor(gpui::Anchor::BottomRight)
            .trigger(trigger)
            .on_open_change(move |open, _, cx| {
                this.update(cx, |this, _| this.history_open = *open).ok();
            })
            .content(move |_, _, cx| performance_panel(&samples, cx))
    }
}

/// The popover: a minute of CPU and memory as bar charts, peaks, and the switch
/// that hides these numbers.
fn performance_panel(samples: &[Sample], cx: &mut gpui::App) -> gpui::Div {
    let theme = cx.theme().clone();
    let cpus: Vec<f64> = samples.iter().map(|s| s.cpu).collect();
    let mems: Vec<f64> = samples.iter().map(|s| s.memory as f64).collect();
    let peak_cpu = cpus.iter().copied().fold(0.0, f64::max);
    let peak_mem = mems.iter().copied().fold(0.0, f64::max);
    let show = crate::settings::get(cx).status_bar.show_performance;
    div()
        .w(px(280.))
        .p(space::M)
        .flex()
        .flex_col()
        .gap(space::M)
        .text_size(text_size::META)
        .child(chart(
            "CPU, last minute",
            format!("peak {peak_cpu:.0}%"),
            &cpus,
            peak_cpu.max(10.0),
            &theme,
        ))
        .child(chart(
            "Memory, last minute",
            format!("peak {}", format_memory(peak_mem as u64)),
            &mems,
            peak_mem.max(1.0),
            &theme,
        ))
        .child(
            Switch::new("show-performance")
                .checked(show)
                .label("Show in the status bar")
                .on_click(|on, _, cx| {
                    let on = *on;
                    crate::settings::update(cx, |s| s.status_bar.show_performance = on);
                }),
        )
}

/// A tiny bar chart: one bar per second, scaled to `top`.
fn chart(title: &str, note: String, values: &[f64], top: f64, theme: &Theme) -> gpui::Div {
    const H: f32 = 36.;
    div()
        .flex()
        .flex_col()
        .gap(space::XS)
        .child(
            div()
                .flex()
                .justify_between()
                .text_color(theme.text_muted)
                .child(SharedString::from(title.to_string()))
                .child(SharedString::from(note)),
        )
        .child(
            div()
                .h(px(H))
                .flex()
                .items_end()
                .gap(px(1.))
                .border_b_1()
                .border_color(theme.border)
                .children(values.iter().map(|v| {
                    div()
                        .flex_1()
                        .h(px((H * (*v / top) as f32).clamp(1., H)))
                        .bg(theme.accent)
                })),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn figures_are_drawn_rarely_once_idle() {
        let every = |s| seconds_between_draws(std::time::Duration::from_secs(s));
        assert_eq!(every(0), 1);
        assert_eq!(every(5), 60);
    }

    #[test]
    fn sync_text_for_each_state() {
        let text = |s| sync_label(&s).1;
        assert_eq!(text(SyncState::Failed("x".into())), "Sync failed");
        assert_eq!(
            text(SyncState::Offline { waiting: 3 }),
            "Offline · 3 changes saved here"
        );
        assert_eq!(text(SyncState::Waiting(1)), "1 change waiting");
        assert_eq!(text(SyncState::Checking), "Checking…");
        assert_eq!(
            text(SyncState::UpToDate("14:32".into())),
            "Up to date · 14:32"
        );
        assert_eq!(sync_label(&SyncState::Failed("x".into())).2, Tone::Danger);
        assert_eq!(
            sync_label(&SyncState::Offline { waiting: 1 }).2,
            Tone::Warning
        );
    }

    #[test]
    fn colours_wait_for_a_level_to_hold() {
        assert_eq!(held_tone(&[90.0; 4], 50.0, 85.0), Tone::Muted, "too soon");
        assert_eq!(held_tone(&[90.0; 5], 50.0, 85.0), Tone::Danger);
        assert_eq!(
            held_tone(&[90.0, 90.0, 60.0, 90.0, 90.0], 50.0, 85.0),
            Tone::Warning
        );
        assert_eq!(
            held_tone(&[90.0, 90.0, 10.0, 90.0, 90.0], 50.0, 85.0),
            Tone::Muted
        );
    }

    #[test]
    fn memory_and_budget() {
        assert_eq!(format_memory(112 * 1_048_576), "112 MB");
        assert_eq!(format_memory(1_288_490_189), "1.2 GB");
        assert_eq!(budget_tone(857), Tone::Muted);
        assert_eq!(budget_tone(120), Tone::Warning);
        assert_eq!(budget_tone(10), Tone::Danger);
    }
}
