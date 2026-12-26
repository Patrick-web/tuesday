//! The window: token screen, or sidebar (workspaces → boards) beside the open board.
//! Everything that touches the database or the network runs off the main thread.

use std::{
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui::{
    AnyWindowHandle, App, AsyncApp, ClickEvent, Context, Entity, FocusHandle, Focusable,
    FontWeight, SharedString, Subscription, Task, WeakEntity, Window, div, prelude::*, px,
};
use gpui_kit::component::{
    Icon, IconName, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    input::{Escape as InputEscape, InputEvent, InputState},
    notification::Notification,
    sidebar::{
        Sidebar as KitSidebar, SidebarCollapsible, SidebarGroup, SidebarMenu, SidebarMenuItem,
    },
    tooltip::Tooltip,
};
use monday_api::{Client, HttpTransport, KeychainToken};
use tuesday_columns::{CellValue, ColumnKind, FmtCtx};
use tuesday_core::Id;
use tuesday_store::{EditRequest, Sidebar, Store, TaskRef};
use tuesday_sync::{Activity, Governor, Poller, Progress};
use tuesday_ui::theme::{ActiveTheme, space, text_size};

use crate::{
    OpenPalette, Refresh, TogglePin, ToggleSidebar,
    board::{BoardEvent, BoardView, thousands},
    palette::{Command, Palette, PaletteEvent, PaletteIndex},
    prepared::PreparedBoard,
    task::{TaskEvent, TaskWindow},
};

/// `TUESDAY_BENCH`: measure and quit.
#[derive(Clone, Copy, PartialEq)]
enum Bench {
    Off,
    /// Launch to first frame with tasks.
    Open,
    /// Task window open time over 200 tasks.
    Task,
    /// Palette open time and time per keystroke.
    Palette,
    /// Frame times while flinging through the whole board.
    Scroll,
    /// Press the keys in TUESDAY_KEYS once the board is shown, then report.
    Keys,
    /// Like Keys, but pause after each step and print `SHOT <n> <step>` so a script can
    /// photograph the window. Steps: a key, `hover:x,y`, `click:x,y`, or `wait`. TUESDAY_SHOOT_MS sets
    /// the pause (default 900).
    Shoot,
}

const LAST_BOARD: &str = "last_board";

/// Test runs (TUESDAY_BENCH=keys/shoot) start their steps on the first board only.
static STEPS_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What a task action sends to monday: an optional note to show when it worked.
type RemoteFuture = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Option<String>, tuesday_sync::SyncError>> + Send>,
>;

/// Which board's tasks a download fetches (after the boards list, if asked for).
#[derive(Clone, Copy)]
enum Download {
    Board(Id),
    /// The board open when the boards list has arrived.
    Selected,
    NoBoard,
}
/// The Standard plan's daily call limit.
pub(crate) const DAILY_CALLS: u64 = 1000;

pub struct Root {
    store: Arc<Store>,
    focus: FocusHandle,
    sidebar: Sidebar,
    has_token: Option<bool>,
    token_error: Option<SharedString>,
    ctx: Arc<FmtCtx>,
    selected: Option<Id>,
    board: Option<Entity<BoardView>>,
    status: Option<SharedString>,
    calls_today: u64,
    sync: Option<Task<()>>,
    client: Option<Arc<Client>>,
    started: Instant,
    bench_open: bool,
    bench: Bench,
    window: AnyWindowHandle,
    task: Option<Entity<TaskWindow>>,
    _task_events: Vec<Subscription>,
    _board_events: Option<Subscription>,
    palette: Option<(Entity<Palette>, Subscription)>,
    /// Focus to move to on the next draw. Focusing through the window handle fails while
    /// the window is busy handling input (most of the time we'd want to), so it's queued.
    focus_next: Option<FocusHandle>,
    /// Every action and board for the palette, and every task for its scoped search
    /// (built off the main thread).
    palette_index: Option<Arc<PaletteIndex>>,
    /// Task to show and highlight once the board being loaded is shown (palette search).
    pending_reveal: Option<Id>,
    flushing: Option<Task<()>>,
    flush_again: bool,
    task_times: Vec<f64>,
    /// When each item's comments were last fetched from monday.
    updates_fetched: std::collections::HashMap<Id, Instant>,
    /// IDs for comments not yet confirmed by monday count down from the top.
    next_temp_id: Id,
    me: Option<Id>,
    // ---- keeping current (docs/plan.md, section 3) ----
    poller: Poller,
    governor: Governor,
    polling: Option<Task<()>>,
    focused: bool,
    last_input: Instant,
    last_poll: Option<Instant>,
    /// Local time of the last successful check, e.g. `14:32`.
    checked_at: Option<SharedString>,
    /// (UTC day number, first poll of that day in seconds since 1970).
    day: (u64, u64),
    structure_age: Option<u64>,
    /// The sidebar's filter box, its subscription, and its text in lower case.
    filter: Option<Entity<InputState>>,
    _filter_events: Option<Subscription>,
    filter_text: String,
    /// Edits waiting to be sent, read every 5 s.
    pending: usize,
    /// The last attempt to send edits failed (offline, most likely).
    send_failed: bool,
    status_bar: Option<Entity<crate::status_bar::StatusBarView>>,
}

/// What startup reads from the database, before the first frame with tasks.
pub struct Startup {
    pub sidebar: Sidebar,
    pub ctx: FmtCtx,
    pub board: Option<PreparedBoard>,
    pub synced: bool,
    pub calls_today: u64,
    /// Your monday user ID.
    pub me: Option<Id>,
    /// Seconds since the account's boards were last downloaded.
    pub structure_age: Option<u64>,
}

impl Startup {
    pub fn load(store: &Store) -> anyhow::Result<Self> {
        let sidebar = store.sidebar()?;
        let ctx = fmt_ctx(store)?;
        let last = store
            .get_kv(LAST_BOARD)?
            .and_then(|v| v.parse::<Id>().ok())
            .filter(|id| sidebar.boards.iter().any(|b| b.id == *id))
            .or_else(|| sidebar.boards.first().map(|b| b.id));
        log::debug!("sidebar and people read");
        let (board, synced) = match last {
            Some(id) => {
                // The first screen only; the rest follows once it is drawn.
                let board = crate::prepared::load(store, id, &Arc::new(ctx.clone()), true)?;
                log::debug!(
                    "first screen read and formatted: {} tasks",
                    board.as_ref().map_or(0, |b| b.items.len())
                );
                (board, store.board_synced_at(id)?.is_some())
            }
            None => (None, false),
        };
        Ok(Self {
            sidebar,
            ctx,
            board,
            synced,
            calls_today: store.calls_today()?.calls,
            me: store.account()?.map(|a| a.me_user_id),
            structure_age: store
                .get_kv("structure_synced_at")?
                .and_then(|t| t.parse::<u64>().ok())
                .map(|t| unix_now().saturating_sub(t)),
        })
    }
}

fn fmt_ctx(store: &Store) -> anyhow::Result<FmtCtx> {
    let (users, teams) = store.people()?;
    let mut ctx = FmtCtx::new(
        users.into_iter().map(|u| (u.id, u.name)),
        teams.into_iter().map(|t| (t.id, t.name)),
    );
    ctx.utc_offset_minutes = store.account()?.map_or(0, |a| a.utc_offset_minutes);
    Ok(ctx)
}

impl Root {
    /// `preload` is the startup read, begun on its own thread at launch so it runs while
    /// the window is being set up.
    pub fn new(
        store: Arc<Store>,
        preload: oneshot::Receiver<anyhow::Result<Startup>>,
        started: Instant,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        log::debug!("window open");
        // "Follow macOS" switches theme when the Mac switches between light and dark.
        cx.observe_window_appearance(window, |_, _, cx| crate::settings::apply_theme(cx))
            .detach();
        // The glass sidebar follows its setting and macOS's Reduce transparency.
        crate::motion::read_system(cx);
        // Deferred: the kit's root, whose background must clear, wraps this view after.
        cx.defer_in(window, |_, window, cx| {
            crate::motion::apply_glass(window, cx)
        });
        cx.observe_global_in::<crate::settings::SettingsGlobal>(window, |_, window, cx| {
            crate::motion::apply_glass(window, cx)
        })
        .detach();
        if let Some(problem) = crate::settings::take_problem(cx) {
            cx.defer_in(window, move |this, _, cx| this.show_toast(problem, cx));
        }
        tuesday_cputime::window_buffers::use_two(window);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let bench = match std::env::var("TUESDAY_BENCH").as_deref() {
            Ok("open") => Bench::Open,
            Ok("task") => Bench::Task,
            Ok("palette") => Bench::Palette,
            Ok("scroll") => Bench::Scroll,
            Ok("keys") => Bench::Keys,
            Ok("shoot") => Bench::Shoot,
            _ => Bench::Off,
        };
        let bench_open = bench != Bench::Off;
        let this = Self {
            store: store.clone(),
            focus,
            sidebar: Sidebar::default(),
            has_token: None,
            token_error: None,
            ctx: Arc::default(),
            selected: None,
            board: None,
            status: Some("Opening…".into()),
            calls_today: 0,
            sync: None,
            client: None,
            started,
            bench_open,
            bench,
            window: window.window_handle(),
            task: None,
            _task_events: vec![],
            _board_events: None,
            palette: None,
            focus_next: None,
            palette_index: None,
            pending_reveal: None,
            flushing: None,
            flush_again: false,
            task_times: vec![],
            updates_fetched: Default::default(),
            next_temp_id: Id::MAX,
            me: None,
            poller: Poller::new(),
            governor: Governor::default(),
            polling: None,
            focused: true,
            last_input: Instant::now(),
            last_poll: None,
            checked_at: None,
            day: (0, 0),
            structure_age: None,
            filter: None,
            _filter_events: None,
            filter_text: String::new(),
            pending: 0,
            send_failed: false,
            status_bar: None,
        };
        let mut preload = preload;
        // Usually ready by now: take it, so the very first frame already shows tasks.
        let ready = match preload.try_recv() {
            Ok(Some(loaded)) => Some(loaded),
            _ => None,
        };
        let mut this = this;
        let waiting = ready.is_none();
        if let Some(loaded) = ready {
            log::debug!("startup data ready");
            this.started_up(loaded, cx);
        }
        cx.observe_window_activation(window, |this, window, cx| {
            let was = this.focused;
            this.focused = window.is_window_active();
            if this.focused && !was {
                // Accessibility settings may have changed while away.
                crate::motion::read_system(cx);
                crate::motion::apply_glass(window, cx);
                // Back at Tuesday: check now unless a check ran in the last 20 s.
                this.last_input = Instant::now();
                this.poll_if_due(true, cx);
            }
        })
        .detach();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            // Re-evaluate every 5 s (no network unless a poll is due). A tick that
            // arrives much later than asked means the Mac slept: check straight away.
            let mut last = Instant::now();
            // The last input after which freed memory was handed back to macOS.
            let mut released: Option<Instant> = None;
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let woke = last.elapsed() > Duration::from_secs(60);
                last = Instant::now();
                let alive = this.update(cx, |this, cx| {
                    this.poll_if_due(woke, cx);
                    this.flush(cx); // retries, and edits left from last time
                    (this.store.clone(), this.last_input)
                });
                let Ok((store, input)) = alive else { break };
                // Once per pause in use: loading a board or closing the palette leaves
                // megabytes of freed memory behind.
                let idle = input.elapsed() > Duration::from_secs(4);
                let release = idle && released != Some(input);
                if release {
                    released = Some(input);
                }
                // Every time: a check for changes may have drawn a frame since.
                if idle {
                    let window = this.read_with(cx, |this, _| this.window);
                    if let Ok(window) = window {
                        window
                            .update(cx, |_, window, _| {
                                tuesday_cputime::window_buffers::drop_spare(window)
                            })
                            .ok();
                    }
                }
                let pending = cx
                    .background_spawn(async move {
                        if release {
                            tuesday_cputime::release_free_memory();
                        }
                        store.pending_edit_count().unwrap_or(0)
                    })
                    .await;
                let alive = this.update(cx, |this, cx| {
                    if this.pending != pending {
                        this.pending = pending;
                        cx.notify();
                    }
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            if waiting {
                let loaded = preload
                    .await
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("startup read stopped")));
                log::debug!("startup data ready (late)");
                this.update(cx, |this, cx| this.started_up(loaded, cx)).ok();
            }
            let has_token = cx.background_spawn(async { KeychainToken::exists() }).await;
            this.update(cx, |this, cx| {
                this.has_token = Some(has_token);
                this.sync_if_needed(cx);
                cx.notify();
            })
            .ok();
        })
        .detach();
        this
    }

    /// How long since the mouse or keyboard was last used here.
    pub fn idle_for(&self) -> Duration {
        self.last_input.elapsed()
    }

    fn started_up(&mut self, loaded: anyhow::Result<Startup>, cx: &mut Context<Self>) {
        match loaded {
            Ok(s) => {
                self.sidebar = s.sidebar;
                self.ctx = Arc::new(s.ctx);
                self.calls_today = s.calls_today;
                self.me = s.me;
                self.structure_age = s.structure_age;
                self.status = None;
                if let Some(board) = s.board {
                    self.selected = Some(board.board.id);
                    self.show_board(board, cx);
                    if !s.synced {
                        self.status = Some("Not downloaded yet".into());
                    }
                }
            }
            Err(e) => self.status = Some(format!("Could not open the local copy: {e:#}").into()),
        }
        cx.notify();
    }

    fn show_board(&mut self, data: PreparedBoard, cx: &mut Context<Self>) {
        if data.partial {
            // Only the first screen so far: read the whole board behind it.
            let (store, id) = (self.store.clone(), data.board.id);
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                let started = Instant::now();
                reload_board(&store, id, &this, cx).await;
                log::debug!("whole board shown after {:?}", started.elapsed());
            })
            .detach();
        }
        let data = Arc::new(data);
        match &self.board {
            Some(view) if view.read(cx).data.board.id == data.board.id => {
                view.update(cx, |v, cx| v.replace(data, cx));
            }
            _ => {
                let store = self.store.clone();
                let started = self.started;
                let bench = self.bench;
                let root = cx.weak_entity();
                let board = cx.new(|cx| {
                    let mut v = BoardView::new(data, store, cx);
                    match bench {
                        Bench::Open => {
                            v.on_first_frame = Some(Box::new(move |_, _: &mut App| {
                                println!(
                                    "RESULT first_task_frame_ms={:.0}",
                                    started.elapsed().as_secs_f64() * 1000.0
                                );
                            }));
                            let board = cx.weak_entity();
                            v.on_full_frame = Some(Box::new(move |_, cx: &mut App| {
                                let tasks = board.read_with(cx, |b, _| b.task_count()).unwrap_or(0);
                                println!(
                                    "RESULT whole_board_frame_ms={:.0} tasks={tasks} rss_mb={:.0}",
                                    started.elapsed().as_secs_f64() * 1000.0,
                                    crate::board::rss_mb()
                                );
                                if let Ok(out) = std::env::var("TUESDAY_VMMAP") {
                                    let o = std::process::Command::new("vmmap")
                                        .args(["--summary", &std::process::id().to_string()])
                                        .output();
                                    if let Ok(o) = o {
                                        std::fs::write(out, o.stdout).ok();
                                    }
                                }
                                cx.quit();
                            }));
                        }
                        Bench::Task => {
                            v.on_full_frame = Some(Box::new(move |_, cx: &mut App| {
                                root.update(cx, |r, cx| r.bench_next_task(cx)).ok();
                            }));
                        }
                        Bench::Scroll => {
                            let board = cx.weak_entity();
                            v.on_full_frame = Some(Box::new(move |_, cx: &mut App| {
                                board.update(cx, |b, cx| b.start_bench(cx)).ok();
                            }));
                        }
                        Bench::Palette => {
                            v.on_full_frame = Some(Box::new(move |_, cx: &mut App| {
                                root.update(cx, |r, cx| r.bench_palette(cx)).ok();
                            }));
                        }
                        // Once per run: a board opened by a step mustn't start the steps again.
                        Bench::Keys | Bench::Shoot
                            if !STEPS_STARTED.swap(true, std::sync::atomic::Ordering::Relaxed) =>
                        {
                            let shoot = self.bench == Bench::Shoot;
                            v.on_full_frame = Some(Box::new(move |window, cx: &mut App| {
                                // Keystroke::parse wants 'static text; this runs once.
                                let all: &'static str = Box::leak(
                                    std::env::var("TUESDAY_KEYS")
                                        .unwrap_or_default()
                                        .into_boxed_str(),
                                );
                                let keys: Vec<&'static str> = all.split_whitespace().collect();
                                if shoot {
                                    shoot_steps(root.clone(), keys, window, cx);
                                } else {
                                    press_keys(root, keys, 0, window, cx);
                                }
                            }));
                        }
                        Bench::Off | Bench::Keys | Bench::Shoot => {}
                    }
                    v
                });
                self._board_events = Some(cx.subscribe(&board, |this, _, e: &BoardEvent, cx| {
                    this.on_board_event(e, cx)
                }));
                self.task = None;
                // A board saved in the Columns view starts with its details showing.
                if board.read(cx).view == tuesday_settings::ViewKind::Columns {
                    board.update(cx, |b, cx| b.columns_start(cx));
                }
                let focus = board.focus_handle(cx);
                self.focus_next = Some(focus);
                cx.notify();
                self.board = Some(board);
                if self.palette_index.is_none() {
                    self.refresh_palette(cx);
                }
                if let Some(item) = self.pending_reveal.take()
                    && let Some(b) = &self.board
                {
                    b.update(cx, |b, cx| b.reveal(item, cx));
                }
            }
        }
    }

    fn on_board_event(&mut self, e: &BoardEvent, cx: &mut Context<Self>) {
        match e {
            BoardEvent::Notice(text) => self.show_note(text.clone(), cx),
            BoardEvent::OpenTask(id) => self.open_task(*id, cx),
            // The Columns view's preview pane is handled when it lands (step 4).
            BoardEvent::ViewChanged(view) => {
                if *view != tuesday_settings::ViewKind::Columns {
                    self.close_preview(cx);
                }
            }
            BoardEvent::Preview(id) => self.preview_task(*id, cx),
            BoardEvent::FocusPreview => {
                if let Some(t) = &self.task {
                    self.focus_next = Some(t.focus_handle(cx));
                    cx.notify();
                }
            }
            BoardEvent::Edit {
                item,
                column,
                kind,
                value,
            } => self.apply_edit(*item, column, *kind, value, cx),
            BoardEvent::EditMany {
                items,
                column,
                kind,
                value,
            } => self.apply_edits(items.clone(), column, *kind, value, cx),
            BoardEvent::MoveMany { items, group } => {
                self.move_tasks(items.clone(), group.clone(), cx)
            }
            BoardEvent::ArchiveMany(items) => self.archive_tasks(items.clone(), cx),
            BoardEvent::Create { group, name } => self.create_task(group.clone(), name.clone(), cx),
            BoardEvent::Place { item, before } => self.place_task(*item, *before, cx),
        }
    }

    /// Run a task action: `local` changes the local copy at once and returns what undoes
    /// it; `remote` tells monday. If monday refuses, `undo` runs and a notice says why.
    fn task_action<U: Send + 'static>(
        &mut self,
        what: &'static str,
        local: impl FnOnce(&Store) -> anyhow::Result<U> + Send + 'static,
        remote: impl FnOnce(Arc<Client>, Arc<Store>) -> RemoteFuture + Send + 'static,
        undo: impl FnOnce(&Store, U) -> anyhow::Result<()> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.test_run(what, cx) {
            return;
        }
        let (Ok(client), Some(board)) = (self.client(), self.selected) else {
            return;
        };
        let store = self.store.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let undo_with = {
                let store = store.clone();
                cx.background_spawn(async move { local(&store) }).await
            };
            reload_board(&store, board, &this, cx).await;
            let undo_with = match undo_with {
                Ok(u) => u,
                Err(e) => {
                    this.update(cx, |this, cx| {
                        this.show_toast(format!("Couldn't {what}: {e:#}"), cx)
                    })
                    .ok();
                    return;
                }
            };
            let result = {
                let store = store.clone();
                cx.background_spawn(async move {
                    match remote(client, store.clone()).await {
                        Ok(note) => Ok(note),
                        Err(e) => {
                            undo(&store, undo_with).ok();
                            Err(e)
                        }
                    }
                })
                .await
            };
            reload_board(&store, board, &this, cx).await;
            this.update(cx, |this, cx| match result {
                Ok(Some(note)) => this.show_note(note, cx),
                Ok(None) => {}
                Err(e) => this.show_toast(format!("Couldn't {what}, so it was undone: {e}"), cx),
            })
            .ok();
        })
        .detach();
    }

    fn create_task(&mut self, group: String, name: String, cx: &mut Context<Self>) {
        if self.test_run("add the task", cx) {
            return;
        }
        let Some(board) = self.selected else { return };
        let temp = self.next_temp_id;
        self.next_temp_id -= 1;
        let g = group.clone();
        let n = name.clone();
        self.task_action(
            "add the task",
            move |store| {
                let order = store.top_order_key(board, &g)?;
                store.save_items(
                    &[tuesday_core::Item {
                        id: temp,
                        board_id: board,
                        group_id: g,
                        parent_item_id: None,
                        name: n,
                        order_key: order,
                        state: "active".into(),
                        created_at: None,
                        updated_at: None,
                    }],
                    &[],
                )?;
                Ok(order)
            },
            move |client, store| {
                Box::pin(async move {
                    let mut batch =
                        monday_api::queries::create_item(&client, board, &group, None, &name)
                            .await?;
                    let order = store.top_order_key(board, &group)?;
                    for i in &mut batch.items {
                        i.order_key = order;
                    }
                    store.forget_item(temp)?;
                    store.save_items(&batch.items, &batch.cells)?;
                    Ok(None)
                })
            },
            move |store, _| store.forget_item(temp),
            cx,
        );
    }

    fn move_task(&mut self, item: Id, group: String, cx: &mut Context<Self>) {
        let g = group.clone();
        self.task_action(
            "move the task",
            move |store| store.set_item_group(item, &g),
            move |client, _| {
                Box::pin(async move {
                    monday_api::queries::move_item(&client, item, &group).await?;
                    Ok(None)
                })
            },
            move |store, was| {
                if let Some(was) = was {
                    store.set_item_group(item, &was)?;
                }
                Ok(())
            },
            cx,
        );
    }

    /// A task dragged to just above another (maybe in another group).
    fn place_task(&mut self, item: Id, before: Id, cx: &mut Context<Self>) {
        self.task_action(
            "move the task",
            move |store| store.place_item_before(item, before),
            move |client, _| {
                Box::pin(async move {
                    monday_api::queries::place_item(&client, item, before).await?;
                    Ok(None)
                })
            },
            move |store, was| {
                if let Some((group, order)) = was {
                    store.set_item_place(item, &group, order)?;
                }
                Ok(())
            },
            cx,
        );
    }

    fn duplicate_task(&mut self, item: Id, cx: &mut Context<Self>) {
        let Some(board) = self.selected else { return };
        self.task_action(
            "duplicate the task",
            |_| Ok(()),
            move |client, store| {
                Box::pin(async move {
                    let mut batch =
                        monday_api::queries::duplicate_item(&client, board, item).await?;
                    let group = batch
                        .items
                        .first()
                        .map(|i| i.group_id.clone())
                        .unwrap_or_default();
                    let order = store.top_order_key(board, &group)?;
                    for i in &mut batch.items {
                        i.order_key = order;
                    }
                    store.save_items(&batch.items, &batch.cells)?;
                    Ok(Some(
                        "Duplicated: the copy is at the top of the group".into(),
                    ))
                })
            },
            |_, _| Ok(()),
            cx,
        );
    }

    /// One field set on many tasks (the board's bulk bar). Each goes through the
    /// outbox, which sends 20 tasks per monday call.
    fn apply_edits(
        &mut self,
        items: Vec<Id>,
        column: &str,
        kind: ColumnKind,
        value: &CellValue,
        cx: &mut Context<Self>,
    ) {
        if self.bench_open {
            // Shown, not saved, with one notice instead of one per task.
            if let Some(b) = &self.board {
                b.update(cx, |b, cx| {
                    for item in &items {
                        b.patch(*item, column, value, cx);
                    }
                });
            }
            self.test_run("save the changes", cx);
            return;
        }
        for item in items {
            self.apply_edit(item, column, kind, value, cx);
        }
    }

    /// Move many tasks to a group: one monday call per 20 tasks.
    fn move_tasks(&mut self, items: Vec<Id>, group: String, cx: &mut Context<Self>) {
        let n = items.len();
        let (local_items, remote_items, g) = (items.clone(), items, group.clone());
        self.task_action(
            "move the tasks",
            move |store| {
                local_items
                    .iter()
                    .map(|i| Ok((*i, store.set_item_group(*i, &g)?)))
                    .collect::<anyhow::Result<Vec<_>>>()
            },
            move |client, _| {
                Box::pin(async move {
                    monday_api::queries::move_items(&client, &remote_items, &group).await?;
                    Ok(Some(format!("Moved {}.", crate::board::plural(n))))
                })
            },
            move |store, was| {
                for (item, group) in was {
                    if let Some(group) = group {
                        store.set_item_group(item, &group)?;
                    }
                }
                Ok(())
            },
            cx,
        );
    }

    /// Archive many tasks: one monday call per 20 tasks.
    fn archive_tasks(&mut self, items: Vec<Id>, cx: &mut Context<Self>) {
        if self
            .task
            .as_ref()
            .is_some_and(|t| items.contains(&t.read(cx).item))
        {
            self.close_task(cx);
        }
        let n = items.len();
        let (local_items, remote_items, undo_items) = (items.clone(), items.clone(), items);
        self.task_action(
            "archive the tasks",
            move |store| store.set_items_state(&local_items, "archived"),
            move |client, _| {
                Box::pin(async move {
                    monday_api::queries::archive_items(&client, &remote_items).await?;
                    Ok(Some(format!(
                        "Archived {}. Restore them from the board's archive on monday.com.",
                        crate::board::plural(n)
                    )))
                })
            },
            move |store, _| store.set_items_state(&undo_items, "active").map(|_| ()),
            cx,
        );
    }

    fn archive_task(&mut self, item: Id, cx: &mut Context<Self>) {
        if self.task.as_ref().is_some_and(|t| t.read(cx).item == item) {
            self.close_task(cx);
        }
        self.task_action(
            "archive the task",
            move |store| store.set_items_state(&[item], "archived"),
            move |client, _| {
                Box::pin(async move {
                    monday_api::queries::archive_item(&client, item).await?;
                    Ok(Some(
                        "Archived. Restore it from the board's archive on monday.com.".into(),
                    ))
                })
            },
            move |store, _| store.set_items_state(&[item], "active").map(|_| ()),
            cx,
        );
    }

    fn open_task(&mut self, id: Id, cx: &mut Context<Self>) {
        self.open_task_view(id, false, cx);
    }

    /// The Columns view's details pane: the task view, drawn inside the board.
    fn preview_task(&mut self, id: Option<Id>, cx: &mut Context<Self>) {
        match (id, self.task.clone()) {
            (Some(id), Some(t)) if t.read(cx).embedded => {
                t.update(cx, |t, cx| t.show(id, cx));
                self.load_comments(id, cx);
            }
            (Some(id), _) => self.open_task_view(id, true, cx),
            (None, _) => self.close_preview(cx),
        }
    }

    /// Drop the details pane (leaving the Columns view, or nothing picked).
    fn close_preview(&mut self, cx: &mut Context<Self>) {
        if self.task.as_ref().is_some_and(|t| t.read(cx).embedded) {
            self.task = None;
            self._task_events.clear();
        }
        if let Some(b) = &self.board {
            b.update(cx, |b, cx| {
                b.preview = None;
                cx.notify();
            });
        }
        cx.notify();
    }

    fn open_task_view(&mut self, id: Id, embedded: bool, cx: &mut Context<Self>) {
        let Some(board) = self.board.clone() else {
            return;
        };
        let opened = Instant::now();
        let view = cx.new(|cx| {
            let mut t = TaskWindow::new(board.clone(), id, cx);
            t.embedded = embedded;
            t
        });
        if embedded {
            board.update(cx, |b, cx| {
                b.preview = Some(view.clone().into());
                cx.notify();
            });
        }
        if self.bench == Bench::Task {
            let root = cx.weak_entity();
            view.update(cx, |t, _| {
                t.on_first_frame = Some(Box::new(move |_, cx: &mut App| {
                    let ms = opened.elapsed().as_secs_f64() * 1000.0;
                    root.update(cx, |r, cx| {
                        r.task_times.push(ms);
                        r.bench_next_task(cx);
                    })
                    .ok();
                }));
            });
        }
        self._task_events = vec![
            cx.subscribe(&view, move |this, view, e: &TaskEvent, cx| match e {
                // In the Columns view, Esc leaves the details for the lists.
                TaskEvent::Close if view.read(cx).embedded => {
                    if let Some(b) = &this.board {
                        this.focus_next = Some(b.focus_handle(cx));
                        cx.notify();
                    }
                }
                TaskEvent::Close => this.close_task(cx),
                TaskEvent::Move(id) => {
                    let id = *id;
                    board.update(cx, |b, cx| {
                        b.selected = Some(id);
                        cx.notify();
                    });
                    this.load_comments(id, cx);
                }
                TaskEvent::Post { item, parent, body } => {
                    this.post_comment(*item, *parent, body.clone(), cx)
                }
                TaskEvent::MoveTo { item, group } => this.move_task(*item, group.clone(), cx),
                TaskEvent::Duplicate(item) => this.duplicate_task(*item, cx),
                TaskEvent::Archive(item) => this.archive_task(*item, cx),
            }),
            cx.subscribe(&view, |this, _, e: &BoardEvent, cx| {
                this.on_board_event(e, cx)
            }),
        ];
        if !embedded {
            // The side panel is a GPUI Kit Sheet: its overlay takes the click that
            // closes it (nothing underneath gets it), and Esc or a click outside closes it.
            view.update(cx, |t, _| t.in_sheet = true);
            self.focus_next = Some(view.focus_handle(cx));
            let (handle, content, root) = (self.window, view.clone(), cx.weak_entity());
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, window, cx| {
                        window.open_sheet(cx, move |sheet, _, _| {
                            let root = root.clone();
                            sheet
                                .size(px(640.))
                                .resizable(false)
                                .child(content.clone())
                                .on_close(move |_, _, cx| {
                                    root.update(cx, |r, cx| r.sheet_closed(cx)).ok();
                                })
                        });
                    })
                    .ok();
            });
        }
        cx.notify();
        self.task = Some(view);
        self.load_comments(id, cx);
        cx.notify();
    }

    /// Show stored comments at once; fetch fresh ones if the task stays open 0.6 s and
    /// they are over 5 minutes old (so flicking through tasks spends no calls).
    fn load_comments(&mut self, item: Id, cx: &mut Context<Self>) {
        let Some(view) = self.task.clone() else {
            return;
        };
        let stale = self
            .updates_fetched
            .get(&item)
            .is_none_or(|t| t.elapsed() > Duration::from_secs(300));
        let client = (stale && self.has_token == Some(true) && !self.bench_open)
            .then(|| self.client().ok())
            .flatten();
        view.update(cx, |t, cx| {
            t.updates.clear();
            t.updates_loading = client.is_some();
            cx.notify();
        });
        let store = self.store.clone();
        let view = view.downgrade();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let local = {
                let store = store.clone();
                cx.background_spawn(async move { store.updates(item) })
                    .await
            };
            let still_open =
                |cx: &mut AsyncApp| view.read_with(cx, |t, _| t.item == item).unwrap_or(false);
            view.update(cx, |t, cx| {
                if t.item == item {
                    t.set_updates(local.unwrap_or_default());
                    cx.notify();
                }
            })
            .ok();
            let Some(client) = client else { return };
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            if !still_open(cx) {
                return;
            }
            // Opened twice within the wait (away and back): the first fetch is enough.
            let first = this
                .update(cx, |this, _| {
                    let fresh = this
                        .updates_fetched
                        .get(&item)
                        .is_some_and(|t| t.elapsed() < Duration::from_secs(300));
                    if !fresh {
                        this.updates_fetched.insert(item, Instant::now());
                    }
                    !fresh
                })
                .unwrap_or(false);
            if !first {
                view.update(cx, |t, cx| {
                    t.updates_loading = false;
                    cx.notify();
                })
                .ok();
                return;
            }
            let fresh = cx
                .background_spawn(async move {
                    let updates = monday_api::queries::item_updates(&client, &[item]).await?;
                    store.save_updates(&[item], &updates)?;
                    store.updates(item).map_err(tuesday_sync::SyncError::from)
                })
                .await;
            view.update(cx, |t, cx| {
                if t.item == item {
                    t.updates_loading = false;
                    if let Ok(u) = &fresh {
                        t.set_updates(u.clone());
                    }
                    cx.notify();
                }
            })
            .ok();
            if let Err(e) = fresh {
                this.update(cx, |this, cx| {
                    // Try again next time the task opens, not 5 minutes later.
                    this.updates_fetched.remove(&item);
                    this.show_toast(format!("Couldn't load comments: {e}"), cx)
                })
                .ok();
            }
        })
        .detach();
    }

    /// Show the comment at once, post it, then swap in monday's ID (or take it back out
    /// and return the text to the composer if monday refuses).
    fn post_comment(&mut self, item: Id, parent: Option<Id>, body: String, cx: &mut Context<Self>) {
        if self.test_run("post the comment", cx) {
            return;
        }
        let Ok(client) = self.client() else { return };
        let temp = self.next_temp_id;
        self.next_temp_id -= 1;
        let html = format!("<p>{}</p>", escape_html(&body));
        let pending = tuesday_core::Update {
            id: temp,
            item_id: item,
            parent_id: parent,
            creator_id: self.me,
            body_html: html.clone(),
            body_text: body.clone(),
            created_at: Some(chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
            edited_at: None,
        };
        let store = self.store.clone();
        let view = self.task.as_ref().map(|v| v.downgrade());
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let refresh = async |cx: &mut AsyncApp, store: &Arc<Store>| {
                let s = store.clone();
                let list = cx.background_spawn(async move { s.updates(item) }).await;
                if let (Some(view), Ok(list)) = (&view, list) {
                    view.update(cx, |t, cx| {
                        if t.item == item {
                            t.set_updates(list);
                            cx.notify();
                        }
                    })
                    .ok();
                }
            };
            {
                let (s, u) = (store.clone(), pending.clone());
                cx.background_spawn(async move { s.add_update(&u) })
                    .await
                    .ok();
            }
            refresh(cx, &store).await;
            let posted = cx
                .background_spawn({
                    let store = store.clone();
                    async move {
                        let id = monday_api::queries::create_update(&client, item, parent, &html)
                            .await?;
                        // Posted: from here a failure is only our copy's, and must not
                        // hand the text back (a second post would make a duplicate).
                        let kept = store.remove_update(temp).and_then(|_| {
                            store.add_update(&tuesday_core::Update { id, ..pending })
                        });
                        if let Err(e) = kept {
                            log::warn!("comment posted, but not stored here: {e:#}");
                        }
                        Ok::<_, tuesday_sync::SyncError>(())
                    }
                })
                .await;
            if let Err(e) = posted {
                let s = store.clone();
                cx.background_spawn(async move { s.remove_update(temp) })
                    .await
                    .ok();
                if let Some(view) = &view {
                    view.update(cx, |t, cx| t.restore_draft(item, &body, cx))
                        .ok();
                }
                this.update(cx, |this, cx| {
                    this.show_toast(format!("Couldn't post the comment: {e}"), cx)
                })
                .ok();
            }
            refresh(cx, &store).await;
        })
        .detach();
    }

    /// The Sheet closed itself (click outside, Esc): forget the task it showed.
    fn sheet_closed(&mut self, cx: &mut Context<Self>) {
        if self.task.as_ref().is_some_and(|t| t.read(cx).in_sheet) {
            self.task = None;
            self._task_events.clear();
            if let Some(b) = &self.board {
                self.focus_next = Some(b.focus_handle(cx));
            }
            cx.notify();
        }
    }

    fn close_task(&mut self, cx: &mut Context<Self>) {
        // Closing from our side (the close button, a palette command): close the Sheet.
        if self.task.as_ref().is_some_and(|t| t.read(cx).in_sheet) {
            let handle = self.window;
            cx.defer(move |cx| {
                handle
                    .update(cx, |_, window, cx| window.close_sheet(cx))
                    .ok();
            });
        }
        self.task = None;
        self._task_events.clear();
        let focus = match &self.board {
            Some(b) => b.focus_handle(cx),
            None => self.focus.clone(),
        };
        self.focus_next = Some(focus);
        cx.notify();
        cx.notify();
    }

    /// Re-read every task and rebuild the palette's list, off the main thread.
    fn refresh_palette(&mut self, cx: &mut Context<Self>) {
        let (store, sidebar) = (self.store.clone(), self.sidebar.clone());
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let built = cx
                .background_spawn(async move {
                    let tasks: Vec<TaskRef> = store.task_index()?;
                    anyhow::Ok(PaletteIndex::build(&sidebar, &tasks))
                })
                .await;
            if let Ok(index) = built {
                this.update(cx, |this, _| this.palette_index = Some(Arc::new(index)))
                    .ok();
            }
        })
        .detach();
    }

    fn open_palette(&mut self, _: &OpenPalette, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("palette key");
        if self.palette.take().is_some() {
            window.close_dialog(cx);
            self.focus_main(window, cx);
            cx.notify();
            return;
        }
        if self.has_token != Some(true) && self.sidebar.boards.is_empty() {
            return;
        }
        // Before the first build finishes: actions and boards only.
        let index = self
            .palette_index
            .clone()
            .unwrap_or_else(|| Arc::new(PaletteIndex::build(&self.sidebar, &[])));
        let current = self.selected;
        let palette = cx.new(|cx| Palette::new(index, current, window, cx));
        let sub = cx.subscribe_in(&palette, window, |this, _, e: &PaletteEvent, window, cx| {
            this.palette = None;
            window.close_dialog(cx);
            this.focus_main(window, cx);
            if let PaletteEvent::Run(c) = e {
                this.run_command(*c, window, cx);
            }
            cx.notify();
        });
        // A GPUI Kit Dialog: its overlay takes the click that closes it.
        let (content, root) = (palette.clone(), cx.weak_entity());
        window.open_dialog(cx, move |dialog, _, _| {
            let root = root.clone();
            dialog
                .w(px(600.))
                .margin_top(px(90.))
                .close_button(false)
                .child(content.clone())
                .on_close(move |_, window, cx| {
                    root.update(cx, |r, cx| {
                        r.palette = None;
                        r.focus_main(window, cx);
                        cx.notify();
                    })
                    .ok();
                })
        });
        window.focus(&palette.focus_handle(cx), cx);
        self.palette = Some((palette, sub));
        // Pick up tasks added since the list was built, for next time.
        self.refresh_palette(cx);
        cx.notify();
    }

    /// Focus the task window if open, else the board.
    fn focus_main(&self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = match (&self.task, &self.board) {
            (Some(t), _) => t.focus_handle(cx),
            (None, Some(b)) => b.focus_handle(cx),
            _ => self.focus.clone(),
        };
        window.focus(&focus, cx);
    }

    fn run_command(&mut self, c: Command, window: &mut Window, cx: &mut Context<Self>) {
        match c {
            Command::Refresh => self.refresh(&Refresh, window, cx),
            Command::OpenSettings => cx.defer(crate::settings_window::open),
            Command::ToggleSidebar => self.toggle_sidebar(&ToggleSidebar, window, cx),
            Command::TogglePin => self.toggle_pin_current(&TogglePin, window, cx),
            Command::Board(command) => {
                if self.task.is_some() {
                    self.close_task(cx);
                }
                if let Some(b) = &self.board {
                    window.focus(&b.focus_handle(cx), cx);
                    window.dispatch_action(command.action(), cx);
                }
            }
            Command::OpenBoard(id) => self.open_board(id, cx),
            // Handled inside the palette.
            Command::Scope(_) => {}
            Command::Reveal { board, item } => {
                if self.task.is_some() {
                    self.close_task(cx);
                }
                match &self.board {
                    Some(b) if self.selected == Some(board) => {
                        b.update(cx, |b, cx| b.reveal(item, cx));
                    }
                    _ => {
                        self.pending_reveal = Some(item);
                        self.open_board(board, cx);
                    }
                }
            }
        }
    }

    /// TUESDAY_BENCH=palette: time opening the palette, then each keystroke of a search.
    fn bench_palette(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let Ok(sidebar) = this.read_with(cx, |r, _| r.sidebar.clone()) else { return };
            let (index, n, build_ms) = cx
                .background_spawn(async move {
                    let tasks = store.task_index().unwrap_or_default();
                    let t = Instant::now();
                    let index = PaletteIndex::build(&sidebar, &tasks);
                    (index, tasks.len(), t.elapsed().as_secs_f64() * 1000.0)
                })
                .await;
            println!("RESULT palette_build_ms={build_ms:.1} (background)");
            this.update(cx, |this, _| this.palette_index = Some(Arc::new(index))).ok();
            let Ok(window) = this.read_with(cx, |r, _| r.window) else { return };
            window
                .update(cx, |_, window, cx| {
                    let t0 = Instant::now();
                    this.update(cx, |r, cx| r.open_palette(&OpenPalette, window, cx)).ok();
                    let this = this.clone();
                    window.on_next_frame(move |_, cx| {
                        let open = t0.elapsed().as_secs_f64() * 1000.0;
                        let Some(picker) = this
                            .read_with(cx, |r, _| r.palette.as_ref().map(|(p, _)| p.clone()))
                            .ok()
                            .flatten()
                        else {
                            return cx.quit();
                        };
                        let mut worst: f64 = 0.0;
                        let mut total = 0.0;
                        let query = "transfer mombasa";
                        for end in 1..=query.len() {
                            let t = Instant::now();
                            picker.update(cx, |p, cx| p.set_query(&query[..end], cx));
                            let ms = t.elapsed().as_secs_f64() * 1000.0;
                            worst = worst.max(ms);
                            total += ms;
                        }
                        let found = picker.read(cx).match_count();
                        println!(
                            "RESULT palette_open_ms={open:.1} search_ms avg={:.2} max={worst:.2} tasks={n} found={found}",
                            total / query.len() as f64
                        );
                        cx.quit();
                    });
                })
                .ok();
        })
        .detach();
    }

    /// TUESDAY_BENCH=task: open the first 200 tasks one after another, then report.
    fn bench_next_task(&mut self, cx: &mut Context<Self>) {
        let n = self.task_times.len();
        let next = self.board.as_ref().and_then(|b| {
            let b = b.read(cx);
            b.data
                .items
                .iter()
                .filter(|i| i.parent.is_none())
                .nth(n)
                .map(|i| i.id)
        });
        match next {
            Some(id) if n < 200 => self.open_task(id, cx),
            _ => {
                let mut t = self.task_times.clone();
                t.sort_by(|a, b| a.total_cmp(b));
                let pct = |p: f64| {
                    t.get(((t.len() as f64 - 1.0) * p) as usize)
                        .copied()
                        .unwrap_or(0.0)
                };
                println!(
                    "RESULT task_open_ms p50={:.1} p95={:.1} max={:.1} n={}",
                    pct(0.5),
                    pct(0.95),
                    pct(1.0),
                    t.len()
                );
                cx.quit();
            }
        }
    }

    /// Show an edit at once, save it locally and queue it; it is sent after a short pause
    /// (so quick changes go together).
    fn apply_edit(
        &mut self,
        item: Id,
        column: &str,
        kind: ColumnKind,
        value: &CellValue,
        cx: &mut Context<Self>,
    ) {
        let Some(board) = self.board.clone() else {
            return;
        };
        let Some(encoded) = tuesday_columns::encode(kind, value) else {
            return;
        };
        let board_id = {
            let d = &board.read(cx).data;
            match d.by_id.get(&item) {
                Some(&ix) => d.items[ix].board_id,
                None => return,
            }
        };
        board.update(cx, |b, cx| b.patch(item, column, value, cx));
        // A test run shows the edit but keeps it out of the database: a normal Tuesday
        // running alongside would otherwise send it to monday.com.
        if self.test_run("save the change", cx) {
            return;
        }
        let request = EditRequest {
            board_id,
            item_id: item,
            column_id: column.to_string(),
            stored: encoded.stored,
            mutation: encoded.mutation,
        };
        let store = self.store.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let queued = cx
                .background_spawn(async move {
                    store.queue_edit(&request, tuesday_sync::outbox::DEBOUNCE_MS)
                })
                .await;
            if let Err(e) = queued {
                this.update(cx, |this, cx| {
                    this.show_toast(format!("Couldn't save the change: {e:#}"), cx)
                })
                .ok();
                return;
            }
            cx.background_executor()
                .timer(Duration::from_millis(
                    tuesday_sync::outbox::DEBOUNCE_MS as u64 + 20,
                ))
                .await;
            this.update(cx, |this, cx| this.flush(cx)).ok();
        })
        .detach();
    }

    /// Benchmark and screenshot runs (TUESDAY_BENCH) share the real database, so they
    /// must never save or send a change. Says so, and returns true, in such a run.
    fn test_run(&mut self, what: &str, cx: &mut Context<Self>) -> bool {
        if self.bench == Bench::Off {
            return false;
        }
        log::info!("test run: did not {what}");
        self.show_note(
            format!("Test run: didn't {what} (nothing is saved or sent)"),
            cx,
        );
        true
    }

    /// Send queued edits that are due. Safe to call often.
    fn flush(&mut self, cx: &mut Context<Self>) {
        if self.has_token != Some(true) || self.bench_open {
            return;
        }
        if self.flushing.is_some() {
            self.flush_again = true;
            return;
        }
        let Ok(client) = self.client() else { return };
        let store = self.store.clone();
        self.flushing = Some(
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                let result = cx
                    .background_spawn({
                        let store = store.clone();
                        async move { tuesday_sync::flush(&client, &store, now_ms()).await }
                    })
                    .await;
                let reload = this
                    .update(cx, |this, cx| {
                        this.flushing = None;
                        this.send_failed = result.is_err();
                        let reload = match result {
                            Ok(r) => {
                                this.pending = this.pending.saturating_sub(r.sent);
                                if r.sent > 0 {
                                    log::info!("sent {} edits in {} calls", r.sent, r.calls);
                                }
                                if let Some(refused) = r.rolled_back.first() {
                                    this.show_toast(
                                        format!(
                                            "monday.com refused a change, so it was undone: {}",
                                            refused.error
                                        ),
                                        cx,
                                    );
                                }
                                !r.rolled_back.is_empty()
                            }
                            Err(e) => {
                                this.show_toast(format!("Couldn't send changes: {e}"), cx);
                                false
                            }
                        };
                        if std::mem::take(&mut this.flush_again) {
                            this.flush(cx);
                        }
                        reload.then_some(this.selected).flatten()
                    })
                    .ok()
                    .flatten();
                if let Some(board) = reload {
                    reload_board(&store, board, &this, cx).await;
                }
            }),
        );
    }

    fn show_toast(&mut self, text: String, cx: &mut Context<Self>) {
        self.notify_user(Notification::error(text), cx);
    }

    /// A notice that isn't an error.
    fn show_note(&mut self, text: String, cx: &mut Context<Self>) {
        self.notify_user(Notification::info(text), cx);
    }

    /// Show a notification in the corner. Deferred, since the window may be busy
    /// drawing or handling the event that led here.
    fn notify_user(&mut self, note: Notification, cx: &mut Context<Self>) {
        let handle = self.window;
        cx.defer(move |cx| {
            handle
                .update(cx, |_, window, cx| window.push_notification(note, cx))
                .ok();
        });
    }

    /// Start-up downloads: the account's boards when there are none yet, and the open
    /// board when it was never downloaded. Everything else waits for ⌘R (polling is M2).
    fn sync_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.has_token != Some(true) || self.bench_open {
            return;
        }
        let structure_old = self.structure_age.is_none_or(|age| age > 6 * 3600);
        if self.sidebar.boards.is_empty() {
            self.run_sync(true, Download::Selected, cx);
        } else if self.status.as_deref() == Some("Not downloaded yet") {
            self.run_sync(structure_old, Download::Selected, cx);
        } else if structure_old {
            // New boards and renamed workspaces: about 5 calls, at most every 6 hours.
            self.run_sync(true, Download::NoBoard, cx);
        }
    }

    fn activity(&self) -> Activity {
        if !self.focused {
            Activity::Background
        } else if self.last_input.elapsed() > Duration::from_secs(120) {
            Activity::Idle
        } else {
            Activity::Active
        }
    }

    /// Poll when the pacing rule says it is time. `soon` (focus came back, or the Mac
    /// woke) polls now unless the last poll was under 20 s ago.
    fn poll_if_due(&mut self, soon: bool, cx: &mut Context<Self>) {
        if self.has_token != Some(true)
            || self.bench_open
            || self.sync.is_some()
            || self.polling.is_some()
        {
            return;
        }
        let now = unix_now();
        if self.day.0 != now / 86_400 {
            self.day = (now / 86_400, now);
        }
        let Some(interval) =
            self.governor
                .interval(self.activity(), self.calls_today, now, self.day.1)
        else {
            return;
        };
        let due = match self.last_poll {
            None => true,
            Some(t) => {
                t.elapsed() >= interval
                    || (soon && Governor::base(Activity::Active).is_some_and(|b| t.elapsed() >= b))
            }
        };
        if due {
            self.poll_now(cx);
        }
    }

    fn poll_now(&mut self, cx: &mut Context<Self>) {
        let Ok(client) = self.client() else { return };
        let (poller, store) = (self.poller.clone(), self.store.clone());
        self.last_poll = Some(Instant::now());
        self.polling = Some(
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                let result = cx
                    .background_spawn({
                        let store = store.clone();
                        async move {
                            let r = poller.poll(&client, &store).await;
                            (r, store.calls_today().map(|c| c.calls).ok())
                        }
                    })
                    .await;
                let reload = this
                    .update(cx, |this, cx| {
                        this.polling = None;
                        let (r, calls) = result;
                        if let Some(calls) = calls {
                            this.calls_today = calls;
                        }
                        let reload = match r {
                            Ok(report) => {
                                if report.events > 0 {
                                    log::info!("poll: {report:?}");
                                }
                                this.checked_at = Some(local_time().into());
                                if this
                                    .status
                                    .as_deref()
                                    .is_some_and(|s| s.starts_with("Couldn't check"))
                                {
                                    this.status = None;
                                }
                                this.selected.filter(|b| report.touched.contains(b))
                            }
                            Err(e) => {
                                this.status =
                                    Some(format!("Couldn't check for changes: {e}").into());
                                None
                            }
                        };
                        cx.notify();
                        // Changes from monday.com light up their rows once shown.
                        if reload.is_some()
                            && let Some(b) = &this.board
                        {
                            b.update(cx, |b, _| b.flash_changes = true);
                        }
                        reload
                    })
                    .ok()
                    .flatten();
                if let Some(board) = reload {
                    reload_board(&store, board, &this, cx).await;
                }
            }),
        );
    }

    /// The monday.com client. Never in a test run (TUESDAY_BENCH): those share the real
    /// account's daily call budget and must not spend it.
    fn client(&mut self) -> Result<Arc<Client>, String> {
        if self.bench_open {
            return Err("test runs don't call monday.com".into());
        }
        if let Some(c) = &self.client {
            return Ok(c.clone());
        }
        let client = Arc::new(Client::new(
            Arc::new(HttpTransport::new()?),
            Arc::new(KeychainToken::new()),
            self.store.clone(),
        ));
        self.client = Some(client.clone());
        Ok(client)
    }

    fn run_sync(&mut self, structure: bool, board: Download, cx: &mut Context<Self>) {
        if self.bench_open {
            return;
        }
        if self.sync.is_some() {
            return;
        }
        let client = match self.client() {
            Ok(c) => c,
            Err(e) => {
                self.status = Some(format!("Could not reach monday.com: {e}").into());
                cx.notify();
                return;
            }
        };
        let store = self.store.clone();
        self.status = Some(if structure {
            "Downloading boards…".into()
        } else {
            "Downloading tasks…".into()
        });
        cx.notify();
        self.sync = Some(
            cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
                let result = sync(client, store.clone(), structure, board, this.clone(), cx).await;
                let calls = cx
                    .background_spawn(async move { store.calls_today().map(|c| c.calls).ok() })
                    .await;
                this.update(cx, |this, cx| {
                    this.sync = None;
                    if let Some(calls) = calls {
                        this.calls_today = calls;
                    }
                    if structure && result.is_ok() {
                        this.structure_age = Some(0);
                    }
                    this.status = result.err().map(SharedString::from);
                    cx.notify();
                })
                .ok();
            }),
        );
    }

    /// ⌘R: check for changes now (1–2 calls), or download the board if it never was.
    fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_token != Some(true) || self.sync.is_some() || self.polling.is_some() {
            return;
        }
        if self.status.as_deref() == Some("Not downloaded yet") {
            self.run_sync(false, Download::Selected, cx);
        } else {
            self.poll_now(cx);
        }
    }

    fn open_board(&mut self, id: Id, cx: &mut Context<Self>) {
        if self.selected == Some(id) {
            // Already open: hand the keys back to it (a sidebar click took them).
            if let Some(b) = &self.board {
                self.focus_next = Some(b.focus_handle(cx));
                cx.notify();
            }
            return;
        }
        self.selected = Some(id);
        let store = self.store.clone();
        let ctx = self.ctx.clone();
        // Test runs share the real database: they don't change which board opens next.
        let remember = !self.bench_open;
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let loaded = cx
                .background_spawn(async move {
                    if remember {
                        store.set_kv(LAST_BOARD, &id.to_string())?;
                    }
                    let synced = store.board_synced_at(id)?.is_some();
                    anyhow::Ok((crate::prepared::load(&store, id, &ctx, true)?, synced))
                })
                .await;
            this.update(cx, |this, cx| {
                if this.selected != Some(id) {
                    return;
                }
                match loaded {
                    Ok((Some(board), synced)) => {
                        this.show_board(board, cx);
                        if !synced && this.has_token == Some(true) {
                            this.run_sync(false, Download::Board(id), cx);
                        }
                    }
                    Ok((None, _)) => this.board = None,
                    Err(e) => this.status = Some(format!("{e:#}").into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn paste_token(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) else {
            self.token_error = Some("The clipboard has no text. Copy the token first.".into());
            cx.notify();
            return;
        };
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let saved = cx
                .background_spawn(async move { KeychainToken::save(&text) })
                .await;
            this.update(cx, |this, cx| {
                match saved {
                    Ok(()) => {
                        this.has_token = Some(true);
                        this.token_error = None;
                        this.client = None;
                        this.run_sync(true, Download::Selected, cx);
                    }
                    Err(e) => this.token_error = Some(e.into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn render_token_screen(&self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = cx.theme().clone();
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .w(px(440.))
                    .flex()
                    .flex_col()
                    .gap(space::L)
                    .child(
                        div()
                            .text_size(text_size::TITLE)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Connect to monday.com"),
                    )
                    .child(
                        div().text_color(theme.text_muted).child(
                            "In monday.com, open your avatar → Developers → My access tokens, \
                             copy your token, then press the button. It is kept in your Mac's Keychain.",
                        ),
                    )
                    .child(
                        div()
                            .id("paste-token")
                            .mt(space::M)
                            .px(space::L)
                            .py(space::M)
                            .rounded(px(6.))
                            .bg(theme.accent)
                            .text_color(theme.on_fill)
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex()
                            .justify_center()
                            .cursor_pointer()
                            .on_click(cx.listener(Self::paste_token))
                            .child("Paste token from clipboard"),
                    )
                    .children(
                        self.token_error
                            .clone()
                            .map(|e| div().text_color(theme.danger).child(e)),
                    ),
            )
    }

    /// ⌘\: hide or show the sidebar (remembered).
    fn toggle_sidebar(&mut self, _: &ToggleSidebar, _: &mut Window, cx: &mut Context<Self>) {
        crate::settings::update(cx, |s| s.sidebar.collapsed = !s.sidebar.collapsed);
        // The board's header makes room for the traffic lights while it's hidden.
        if let Some(b) = &self.board {
            b.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// Pin the open board to the top of the sidebar, or unpin it.
    fn toggle_pin_current(&mut self, _: &TogglePin, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.selected {
            toggle_pin(id, cx);
            cx.notify();
        }
    }

    /// What the status bar's sync item shows, most important first.
    pub(crate) fn sync_state(&self) -> crate::status_bar::SyncState {
        use crate::status_bar::SyncState;
        let status = self.status.clone();
        if self.sync.is_some() {
            return SyncState::Downloading(status.unwrap_or_else(|| "Downloading…".into()));
        }
        if let Some(s) = status.filter(|s| s.as_ref() != "Not downloaded yet") {
            return SyncState::Failed(s);
        }
        if self.pending > 0 {
            return if self.send_failed {
                SyncState::Offline {
                    waiting: self.pending,
                }
            } else {
                SyncState::Waiting(self.pending)
            };
        }
        // A quick check isn't worth announcing: only one that takes a moment.
        let slow = self
            .last_poll
            .is_some_and(|t| t.elapsed() > Duration::from_millis(300));
        if self.polling.is_some() && slow {
            return SyncState::Checking;
        }
        match &self.checked_at {
            Some(t) => SyncState::UpToDate(t.clone()),
            None => SyncState::NotChecked,
        }
    }

    /// The sync item's tooltip.
    pub(crate) fn sync_detail(&self) -> SharedString {
        use crate::status_bar::SyncState;
        match self.sync_state() {
            SyncState::Failed(e) => format!("{e}. Click to try again.").into(),
            SyncState::Downloading(_) => "Downloading from monday.com".into(),
            SyncState::Offline { .. } => {
                "Your changes are saved on this Mac and will be sent when monday.com can be reached. Click to try now.".into()
            }
            SyncState::Waiting(_) => "Your changes are saved here and being sent to monday.com.".into(),
            SyncState::Checking => "Checking monday.com for changes".into(),
            SyncState::UpToDate(t) => format!("Last checked at {t}. Click to check now.").into(),
            SyncState::NotChecked => "Click to check monday.com for changes.".into(),
        }
    }

    pub(crate) fn calls_today(&self) -> u64 {
        self.calls_today
    }

    pub(crate) fn board(&self) -> Option<Entity<BoardView>> {
        self.board.clone()
    }

    /// One board in the sidebar: a board icon and its name. The open board, and
    /// pinned boards in the Pinned group, carry a pin button.
    fn board_item(
        &self,
        id: Id,
        name: &str,
        kind: &'static str,
        cx: &mut Context<Self>,
    ) -> SidebarMenuItem {
        let theme = cx.theme();
        let selected = self.selected == Some(id);
        let pinned = crate::settings::get(cx).sidebar.is_pinned(&id.to_string());
        let root = cx.entity().downgrade();
        let open = root.clone();
        SidebarMenuItem::new(SharedString::from(name.to_string()))
            .id(SharedString::from(format!("{kind}-{id}")))
            .icon(
                Icon::new(IconName::LayoutDashboard)
                    .size(px(14.))
                    .text_color(if selected {
                        theme.text
                    } else {
                        theme.text_muted
                    }),
            )
            .active(selected)
            .on_click(move |_, _, cx| {
                open.update(cx, |this, cx| this.open_board(id, cx)).ok();
            })
            .when(selected || kind == "pinned", |item| {
                item.suffix(move |_, _| {
                    let root = root.clone();
                    Button::new(SharedString::from(format!("pin-{kind}-{id}")))
                        .ghost()
                        .xsmall()
                        .icon(Icon::empty().path(if pinned {
                            "tuesday/pin-off.svg"
                        } else {
                            "tuesday/pin.svg"
                        }))
                        .tooltip(if pinned { "Unpin" } else { "Pin to the top" })
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            toggle_pin(id, cx);
                            root.update(cx, |_, cx| cx.notify()).ok();
                        })
                })
            })
    }

    /// The filter box at the top of the sidebar, made on first draw (it needs a window).
    fn sidebar_filter(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        if let Some(input) = &self.filter {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("Filter boards"));
        self._filter_events = Some(cx.subscribe(&input, |this, input, e: &InputEvent, cx| {
            if let InputEvent::Change = e {
                this.filter_text = input.read(cx).value().trim().to_lowercase();
                cx.notify();
            }
        }));
        self.filter = Some(input.clone());
        input
    }

    fn render_sidebar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let filter = self.sidebar_filter(window, cx);
        let words: Vec<String> = self
            .filter_text
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let shown = |name: &str| {
            let name = name.to_lowercase();
            words.iter().all(|w| name.contains(w.as_str()))
        };
        let mut groups: Vec<SidebarGroup<SidebarMenu>> = vec![];
        // Pinned boards first, in the order they were pinned.
        let pinned: Vec<_> = crate::settings::get(cx)
            .sidebar
            .pinned
            .iter()
            .filter_map(|id| self.sidebar.boards.iter().find(|b| b.id.to_string() == *id))
            .filter(|b| shown(&b.name))
            .map(|b| (b.id, b.name.clone()))
            .collect();
        if !pinned.is_empty() {
            let items: Vec<_> = pinned
                .iter()
                .map(|(id, name)| self.board_item(*id, name, "pinned", cx))
                .collect();
            groups.push(SidebarGroup::new("Pinned").child(SidebarMenu::new().children(items)));
        }
        // Workspaces as folders, each with its boards inside. They start folded
        // shut; the opened ones are kept in settings. While filtering, all are open.
        let filtering = !words.is_empty();
        let opened = crate::settings::get(cx).sidebar.opened.clone();
        let mut sections: Vec<(Option<Id>, SharedString)> = self
            .sidebar
            .workspaces
            .iter()
            .map(|w| (Some(w.id), w.name.clone().into()))
            .collect();
        sections.push((None, "Main workspace".into()));
        let mut folders: Vec<SidebarMenuItem> = vec![];
        for (ws, title) in sections {
            let boards: Vec<_> = self
                .sidebar
                .boards
                .iter()
                .filter(|b| b.workspace_id == ws && shown(&b.name))
                .map(|b| (b.id, b.name.clone()))
                .collect();
            if boards.is_empty() {
                continue;
            }
            let key = ws.map_or("main".to_string(), |w| w.to_string());
            let open = filtering || opened.contains(&key);
            let count = SharedString::from(boards.len().to_string());
            let items: Vec<_> = boards
                .iter()
                .map(|(id, name)| self.board_item(*id, name, "board", cx))
                .collect();
            let muted = theme.text_muted;
            let toggle_key = key.clone();
            folders.push(
                SidebarMenuItem::new(title)
                    // The id carries the open state: the kit keeps its own open flag
                    // per id, so a new id starts from what settings say.
                    .id(SharedString::from(format!("ws-{key}-{open}-{filtering}")))
                    .icon(
                        Icon::new(if open {
                            IconName::FolderOpen
                        } else {
                            IconName::Folder
                        })
                        .size(px(14.))
                        .text_color(muted),
                    )
                    .default_open(open)
                    .click_to_toggle(true)
                    .suffix(move |_, _| {
                        div()
                            .text_size(text_size::META)
                            .text_color(muted)
                            .child(count.clone())
                    })
                    .on_click(move |_, _, cx| {
                        let key = toggle_key.clone();
                        crate::settings::update(cx, move |s| s.sidebar.toggle_open(&key));
                    })
                    .children(items),
            );
        }
        if !folders.is_empty() {
            groups
                .push(SidebarGroup::new("Workspaces").child(SidebarMenu::new().children(folders)));
        }
        let nothing = groups.is_empty();

        div()
            .w(theme.sidebar_width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme.sidebar_fill())
            .border_r_1()
            .border_color(theme.border)
            .child(
                crate::board::drag_strip("sidebar-top")
                    .h(px(40.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_end()
                    .pr(space::M)
                    .child(sidebar_button(false, &theme, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .px(space::M)
                    .pb(space::S)
                    // Esc clears the filter.
                    .on_action(cx.listener(|this, _: &InputEscape, window, cx| {
                        this.filter_text.clear();
                        if let Some(input) = &this.filter {
                            input.update(cx, |s, cx| s.set_value("", window, cx));
                        }
                        this.focus_main(window, cx);
                        cx.notify();
                    }))
                    .child(crate::fields::search_box(&filter, &theme)),
            )
            .when(nothing, |d| {
                d.child(
                    div()
                        .px(space::L)
                        .py(space::M)
                        .text_size(text_size::META)
                        .text_color(theme.text_muted)
                        .child(if self.sidebar.boards.is_empty() {
                            "No boards yet"
                        } else {
                            "No boards match"
                        }),
                )
            })
            .child(
                div().flex_1().min_h_0().child(
                    KitSidebar::new("sidebar")
                        .w_full()
                        .border_0()
                        .collapsible(SidebarCollapsible::Offcanvas)
                        .children(groups),
                ),
            )
    }
}

/// Download the account's boards and/or one board's tasks, reporting progress.
async fn sync(
    client: Arc<Client>,
    store: Arc<Store>,
    structure: bool,
    board: Download,
    this: WeakEntity<Root>,
    cx: &mut AsyncApp,
) -> Result<(), String> {
    if structure {
        let (c, s) = (client.clone(), store.clone());
        cx.background_spawn(async move { tuesday_sync::sync_structure(&c, &s).await })
            .await
            .map_err(|e| format!("Download failed: {e}"))?;
        let loaded = {
            let store = store.clone();
            cx.background_spawn(async move { Startup::load(&store) })
                .await
        };
        this.update(cx, |this, cx| {
            if let Ok(s) = loaded {
                this.sidebar = s.sidebar;
                this.ctx = Arc::new(s.ctx);
                if this.selected.is_none() {
                    this.selected = s.board.as_ref().map(|b| b.board.id);
                }
            }
            cx.notify();
        })
        .map_err(|e| e.to_string())?;
    }
    let board = match board {
        Download::Board(id) => Some(id),
        Download::Selected => this.read_with(cx, |r, _| r.selected).ok().flatten(),
        Download::NoBoard => None,
    };
    let Some(board) = board else {
        return Ok(());
    };

    let (tx, mut rx) = mpsc::unbounded::<Progress>();
    let job = cx.background_spawn({
        let (client, store) = (client.clone(), store.clone());
        async move {
            tuesday_sync::first_sync_board(&client, &store, board, move |p| {
                tx.unbounded_send(p).ok();
            })
            .await
        }
    });
    while let Some(p) = rx.next().await {
        let (text, reload) = match p {
            Progress::Tasks(n) => (format!("Downloading tasks… {}", thousands(n)), false),
            Progress::TasksDone(n) => {
                (format!("{} tasks · fetching subitems…", thousands(n)), true)
            }
            Progress::Subitems(n) => (format!("Subitems… {}", thousands(n)), false),
        };
        this.update(cx, |this, cx| {
            this.status = Some(text.into());
            cx.notify();
        })
        .ok();
        if reload {
            reload_board(&store, board, &this, cx).await;
        }
    }
    job.await.map_err(|e| format!("Download failed: {e}"))?;
    reload_board(&store, board, &this, cx).await;
    Ok(())
}

/// TUESDAY_BENCH=shoot: run each step, wait, then print `SHOT n step` for the camera.
fn shoot_steps(
    root: WeakEntity<Root>,
    steps: Vec<&'static str>,
    window: &mut Window,
    cx: &mut App,
) {
    use std::io::Write;
    let pause = std::time::Duration::from_millis(
        std::env::var("TUESDAY_SHOOT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(900),
    );
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(pause).await;
        println!("PID {} -", std::process::id());
        println!("SHOT 0 start");
        std::io::stdout().flush().ok();
        for (i, step) in steps.iter().enumerate() {
            cx.background_executor().timer(pause).await;
            let _ = handle.update(cx, |_, window, cx| {
                if let Some(xy) = step.strip_prefix("click:") {
                    let mut it = xy.split(',').filter_map(|v| v.parse::<f32>().ok());
                    if let (Some(x), Some(y)) = (it.next(), it.next()) {
                        let position = gpui::point(px(x), px(y));
                        window.dispatch_event(
                            gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                position,
                                pressed_button: None,
                                modifiers: Default::default(),
                            }),
                            cx,
                        );
                        window.dispatch_event(
                            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                                button: gpui::MouseButton::Left,
                                position,
                                modifiers: Default::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                        window.dispatch_event(
                            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                                button: gpui::MouseButton::Left,
                                position,
                                modifiers: Default::default(),
                                click_count: 1,
                            }),
                            cx,
                        );
                    }
                } else if let Some(rest) = step
                    .strip_prefix("press:")
                    .map(|r| (r, 0))
                    .or_else(|| step.strip_prefix("moveto:").map(|r| (r, 1)))
                    .or_else(|| step.strip_prefix("release:").map(|r| (r, 2)))
                {
                    // A drag over several steps (frames): press, moveto…, release.
                    let (xy, phase) = rest;
                    let v: Vec<f32> = xy.split(',').filter_map(|v| v.parse().ok()).collect();
                    if let [x, y] = v[..] {
                        let position = gpui::point(px(x), px(y));
                        let event = match phase {
                            0 => gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                                button: gpui::MouseButton::Left,
                                position,
                                modifiers: Default::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            1 => gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                position,
                                pressed_button: Some(gpui::MouseButton::Left),
                                modifiers: Default::default(),
                            }),
                            _ => gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                                button: gpui::MouseButton::Left,
                                position,
                                modifiers: Default::default(),
                                click_count: 1,
                            }),
                        };
                        window.dispatch_event(event, cx);
                    }
                } else if let Some(pts) = step.strip_prefix("drag:") {
                    // drag:x1,y1,x2,y2 — press, move in steps, release.
                    let v: Vec<f32> = pts.split(',').filter_map(|v| v.parse().ok()).collect();
                    if let [x1, y1, x2, y2] = v[..] {
                        let at =
                            |t: f32| gpui::point(px(x1 + (x2 - x1) * t), px(y1 + (y2 - y1) * t));
                        window.dispatch_event(
                            gpui::PlatformInput::MouseDown(gpui::MouseDownEvent {
                                button: gpui::MouseButton::Left,
                                position: at(0.),
                                modifiers: Default::default(),
                                click_count: 1,
                                first_mouse: false,
                            }),
                            cx,
                        );
                        for i in 1..=10 {
                            window.dispatch_event(
                                gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                    position: at(i as f32 / 10.),
                                    pressed_button: Some(gpui::MouseButton::Left),
                                    modifiers: Default::default(),
                                }),
                                cx,
                            );
                        }
                        window.dispatch_event(
                            gpui::PlatformInput::MouseUp(gpui::MouseUpEvent {
                                button: gpui::MouseButton::Left,
                                position: at(1.),
                                modifiers: Default::default(),
                                click_count: 1,
                            }),
                            cx,
                        );
                    }
                } else if let Some(xy) = step.strip_prefix("hover:") {
                    let mut it = xy.split(',').filter_map(|v| v.parse::<f32>().ok());
                    if let (Some(x), Some(y)) = (it.next(), it.next()) {
                        window.dispatch_event(
                            gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
                                position: gpui::point(px(x), px(y)),
                                pressed_button: None,
                                modifiers: Default::default(),
                            }),
                            cx,
                        );
                    }
                } else if let Some(kind) = step.strip_prefix("view:") {
                    // Switch the board's view as ⌘1/2/3 do, and time it to the next frame.
                    let started = Instant::now();
                    let view = tuesday_settings::ViewKind::from(kind.to_string());
                    if let Some(b) = root.upgrade().and_then(|r| r.read(cx).board.clone()) {
                        b.update(cx, |b, cx| b.set_view(view, cx));
                    }
                    let kind = kind.to_string();
                    window.on_next_frame(move |_, _| {
                        println!(
                            "RESULT view_switch to={kind} next_frame_ms={:.1}",
                            started.elapsed().as_secs_f64() * 1000.0
                        );
                    });
                } else if let Some(id) = step.strip_prefix("theme:") {
                    // Switch theme as the picker does, and time it to the next frame.
                    let started = Instant::now();
                    let choice = tuesday_settings::ThemeChoice::from(id.to_string());
                    crate::settings::update(cx, |s| s.appearance.theme = choice);
                    let id = id.to_string();
                    window.on_next_frame(move |_, _| {
                        println!(
                            "RESULT theme_switch to={id} next_frame_ms={:.1}",
                            started.elapsed().as_secs_f64() * 1000.0
                        );
                    });
                } else if *step != "wait"
                    && let Ok(ks) = gpui::Keystroke::parse(step)
                {
                    window.dispatch_keystroke(ks, cx);
                }
                window.refresh();
            });
            cx.background_executor().timer(pause).await;
            let state = handle
                .update(cx, |_, window, cx| {
                    let focused = window.focused(cx).is_some();
                    let board_focused = root
                        .read_with(cx, |r, cx| {
                            r.board
                                .as_ref()
                                .is_some_and(|b| b.focus_handle(cx).contains_focused(window, cx))
                        })
                        .unwrap_or(false);
                    let focused = format!("{focused} board_focused={board_focused}");
                    let in_search = root
                        .read_with(cx, |r, cx| {
                            r.board.as_ref().is_some_and(|b| b.read(cx).is_searching())
                        })
                        .unwrap_or(false);
                    root.read_with(cx, |r, _| {
                        format!(
                            "palette={} task={} focused={focused} in_search={in_search}",
                            r.palette.is_some(),
                            r.task.is_some()
                        )
                    })
                    .map(|s| {
                        let text = root
                            .read_with(cx, |r, cx| {
                                r.board
                                    .as_ref()
                                    .map(|b| b.read(cx).search_text().to_string())
                                    .unwrap_or_default()
                            })
                            .unwrap_or_default();
                        format!("{s} search={text:?}")
                    })
                    .unwrap_or_default()
                })
                .unwrap_or_default();
            eprintln!("after {step}: {state}");
            println!("SHOT {} {}", i + 1, step);
            std::io::stdout().flush().ok();
        }
        // Give the camera time for the last shot before quitting.
        cx.background_executor().timer(pause * 3).await;
        println!("DONE");
        std::io::stdout().flush().ok();
        cx.update(|cx| cx.quit());
    })
    .detach();
}

/// TUESDAY_BENCH=keys: press one key per frame, reporting what is open after each.
fn press_keys(
    root: WeakEntity<Root>,
    keys: Vec<&'static str>,
    i: usize,
    window: &mut Window,
    cx: &mut App,
) {
    if i > 0 {
        let state = root
            .read_with(cx, |r, cx| {
                format!(
                    "palette={} task={} filter={}",
                    r.palette.is_some(),
                    r.task.is_some(),
                    r.board
                        .as_ref()
                        .is_some_and(|b| b.read(cx).filter.is_active())
                )
            })
            .unwrap_or_default();
        let board_focused = root
            .read_with(cx, |r, cx| {
                r.board
                    .as_ref()
                    .is_some_and(|b| b.focus_handle(cx).contains_focused(window, cx))
            })
            .unwrap_or_default();
        println!(
            "RESULT after {}: {state} focused={} board_focused={board_focused}",
            keys[i - 1],
            window.focused(cx).is_some()
        );
    }
    let Some(k) = keys.get(i) else {
        return cx.quit();
    };
    if let Ok(ks) = gpui::Keystroke::parse(k) {
        window.dispatch_keystroke(ks, cx);
    }
    window.refresh();
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, cx| press_keys(root, keys, i + 1, window, cx))
    });
}

/// Counts scrolling as use of the app. Lists keep scroll events to themselves, so this
/// sees them first, without taking them.
fn scroll_watch(root: WeakEntity<Root>) -> impl IntoElement {
    gpui::canvas(
        |_, _, _| {},
        move |_, _, window, _| {
            window.on_mouse_event(move |_: &gpui::ScrollEvent, phase, _, cx| {
                if phase == gpui::DispatchPhase::Capture {
                    root.update(cx, |root, _| root.last_input = Instant::now())
                        .ok();
                }
            });
        },
    )
    .absolute()
    .size_0()
}

async fn reload_board(store: &Arc<Store>, board: Id, this: &WeakEntity<Root>, cx: &mut AsyncApp) {
    let Ok(ctx) = this.read_with(cx, |r, _| r.ctx.clone()) else {
        return;
    };
    let store = store.clone();
    let prepared = cx
        .background_spawn(async move { crate::prepared::load(&store, board, &ctx, false) })
        .await;
    this.update(cx, |this, cx| {
        if let Ok(Some(p)) = prepared
            && this.selected == Some(board)
        {
            this.show_board(p, cx);
        }
        cx.notify();
    })
    .ok();
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(focus) = self.focus_next.take() {
            window.focus(&focus, cx);
        } else if window.focused(cx).is_none() && self.palette.is_none() {
            // What had focus has closed (an editor, a task window): without this every
            // shortcut, ⌘K included, would stop working until something is clicked.
            self.focus_main(window, cx);
        }
        let theme = cx.theme().clone();
        let base = div()
            .size_full()
            .flex()
            // Clear when the window is glass; the sidebar and the board paint their own.
            .bg(theme.window_fill())
            .text_color(theme.text)
            .font_family(theme.font_family)
            .text_size(text_size::BODY)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::refresh))
            .on_action(cx.listener(Self::open_palette))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_pin_current))
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, _, _| {
                this.last_input = Instant::now();
            }))
            .child(scroll_watch(cx.entity().downgrade()))
            .capture_key_down(cx.listener(|this, _: &gpui::KeyDownEvent, _, _| {
                this.last_input = Instant::now();
            }));
        if self.has_token == Some(false) {
            return base.bg(theme.pane()).child(self.render_token_screen(cx));
        }
        let collapsed = crate::settings::get(cx).sidebar.collapsed;
        let board_area = match &self.board {
            Some(board) => div().flex_1().min_h_0().child(board.clone()),
            None => div()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.text_muted)
                .child(if self.sidebar.boards.is_empty() {
                    "No boards yet"
                } else {
                    "Pick a board"
                }),
        };
        // A title bar over the board, like VS Code's: drag to move the window, the
        // command button in the middle, and the show-sidebar button when it's hidden.
        let title_bar = crate::board::drag_strip("title-bar")
            .h(px(40.))
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .when(collapsed, |d| {
                d.pl(px(76.)).child(sidebar_button(true, &theme, cx))
            })
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(command_button(&theme, cx)),
            );
        let main = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.pane())
            .child(title_bar)
            .child(board_area);
        let root = cx.entity();
        let status_bar = self
            .status_bar
            .get_or_insert_with(|| cx.new(|cx| crate::status_bar::StatusBarView::new(&root, cx)))
            .clone();
        base.relative()
            .flex_col()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .flex()
                    .when(!collapsed, |d| d.child(self.render_sidebar(window, cx)))
                    .child(main),
            )
            .child(status_bar)
        // The Columns view draws its details itself.
        // The task panel draws in a kit Sheet, the Columns preview in its pane.
    }
}

/// The button that hides (in the sidebar) or shows (where it was) the sidebar.
fn sidebar_button(
    show: bool,
    theme: &tuesday_ui::Theme,
    cx: &mut Context<Root>,
) -> gpui::Stateful<gpui::Div> {
    let tip = if show {
        "Show sidebar  ⌘\\"
    } else {
        "Hide sidebar  ⌘\\"
    };
    div()
        .id(if show { "sidebar-show" } else { "sidebar-hide" })
        .size(px(26.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .text_color(theme.text_muted)
        .hover(|s| s.bg(theme.layer_hover()).text_color(theme.text))
        .tooltip(move |window, cx| Tooltip::new(tip).build(window, cx))
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.toggle_sidebar(&ToggleSidebar, window, cx)
        }))
        .child(
            Icon::new(if show {
                IconName::PanelLeftOpen
            } else {
                IconName::PanelLeftClose
            })
            .size(px(16.)),
        )
}

/// The command palette as a button in the title bar, as in VS Code.
fn command_button(theme: &tuesday_ui::Theme, cx: &mut Context<Root>) -> gpui::Stateful<gpui::Div> {
    div()
        .id("command-button")
        .w(px(380.))
        .max_w(gpui::relative(0.5))
        // The same frame as a text box (`fields.rs`), so it reads as the search box it opens.
        .h(crate::fields::BOX_HEIGHT)
        .px(crate::fields::BOX_PADDING)
        .flex()
        .items_center()
        .gap(crate::fields::BOX_GAP)
        .rounded(px(4.))
        .border_1()
        .border_color(theme.border_strong)
        .bg(theme.layer())
        .text_size(text_size::BODY)
        .text_color(theme.text_placeholder)
        .cursor_pointer()
        .hover(|s| s.bg(theme.layer_hover()))
        // Its own click, not a window drag.
        .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(cx.listener(|this, _: &ClickEvent, window, cx| {
            this.open_palette(&OpenPalette, window, cx)
        }))
        .child(crate::fields::search_icon(theme))
        .child(
            div()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child("Search boards and commands"),
        )
        .child(
            div()
                .px(space::XS)
                .rounded(px(4.))
                .bg(theme.layer_hover())
                .text_size(text_size::META)
                .text_color(theme.text_muted)
                .child("⌘K"),
        )
}

/// Pin a board to the top of the sidebar, or unpin it (saved in settings).
fn toggle_pin(board: Id, cx: &mut App) {
    let id = board.to_string();
    crate::settings::update(cx, |s| s.sidebar.toggle_pin(&id));
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn local_time() -> String {
    chrono::Local::now().format("%H:%M").to_string()
}
