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
use monday_api::{Client, HttpTransport, KeychainToken};
use tuesday_columns::{CellValue, ColumnKind, FmtCtx};
use tuesday_core::Id;
use tuesday_store::{EditRequest, Sidebar, Store};
use tuesday_sync::{Activity, Governor, Poller, Progress};
use tuesday_ui::theme::{ActiveTheme, space, text_size};

use crate::{
    Refresh,
    board::{BoardEvent, BoardView, thousands},
    prepared::{PreparedBoard, prepare},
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
}

const LAST_BOARD: &str = "last_board";

/// Which board's tasks a download fetches (after the boards list, if asked for).
#[derive(Clone, Copy)]
enum Download {
    Board(Id),
    /// The board open when the boards list has arrived.
    Selected,
    NoBoard,
}
/// The Standard plan's daily call limit.
const DAILY_CALLS: u64 = 1000;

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
    flushing: Option<Task<()>>,
    flush_again: bool,
    /// A notice at the bottom of the window, and when it appeared.
    toast: Option<(SharedString, Instant)>,
    task_times: Vec<f64>,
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
}

/// What startup reads from the database, before the first frame with tasks.
pub struct Startup {
    pub sidebar: Sidebar,
    pub ctx: FmtCtx,
    pub board: Option<PreparedBoard>,
    pub synced: bool,
    pub calls_today: u64,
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
                let data = store.load_board(id)?;
                log::debug!(
                    "board read: {} items, {} cells",
                    data.items.len(),
                    data.cells.len()
                );
                let board = prepare(data, &Arc::new(ctx.clone()));
                log::debug!("board formatted");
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
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let bench = match std::env::var("TUESDAY_BENCH").as_deref() {
            Ok("open") => Bench::Open,
            Ok("task") => Bench::Task,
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
            flushing: None,
            flush_again: false,
            toast: None,
            task_times: vec![],
            poller: Poller::new(),
            governor: Governor::default(),
            polling: None,
            focused: true,
            last_input: Instant::now(),
            last_poll: None,
            checked_at: None,
            day: (0, 0),
            structure_age: None,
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
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let woke = last.elapsed() > Duration::from_secs(60);
                last = Instant::now();
                let alive = this.update(cx, |this, cx| {
                    this.poll_if_due(woke, cx);
                    this.flush(cx); // retries, and edits left from last time
                    if this
                        .toast
                        .as_ref()
                        .is_some_and(|(_, at)| at.elapsed() > Duration::from_secs(8))
                    {
                        this.toast = None;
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

    fn started_up(&mut self, loaded: anyhow::Result<Startup>, cx: &mut Context<Self>) {
        match loaded {
            Ok(s) => {
                self.sidebar = s.sidebar;
                self.ctx = Arc::new(s.ctx);
                self.calls_today = s.calls_today;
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
                let board = cx.new(|_| {
                    let mut v = BoardView::new(data, store);
                    match bench {
                        Bench::Open => {
                            let tasks = v.task_count();
                            v.on_first_frame = Some(Box::new(move |_, cx: &mut App| {
                                println!(
                                    "RESULT first_task_frame_ms={:.0} tasks={tasks}",
                                    started.elapsed().as_secs_f64() * 1000.0
                                );
                                cx.quit();
                            }));
                        }
                        Bench::Task => {
                            v.on_first_frame = Some(Box::new(move |_, cx: &mut App| {
                                root.update(cx, |r, cx| r.bench_next_task(cx)).ok();
                            }));
                        }
                        Bench::Off => {}
                    }
                    v
                });
                self._board_events = Some(cx.subscribe(&board, |this, _, e: &BoardEvent, cx| {
                    this.on_board_event(e, cx)
                }));
                self.task = None;
                self.board = Some(board);
            }
        }
    }

    fn on_board_event(&mut self, e: &BoardEvent, cx: &mut Context<Self>) {
        match e {
            BoardEvent::OpenTask(id) => self.open_task(*id, cx),
            BoardEvent::Edit {
                item,
                column,
                kind,
                value,
            } => self.apply_edit(*item, column, *kind, value, cx),
        }
    }

    fn open_task(&mut self, id: Id, cx: &mut Context<Self>) {
        let Some(board) = self.board.clone() else {
            return;
        };
        let opened = Instant::now();
        let view = cx.new(|cx| TaskWindow::new(board.clone(), id, cx));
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
            cx.subscribe(&view, move |this, _, e: &TaskEvent, cx| match e {
                TaskEvent::Close => this.close_task(cx),
                TaskEvent::Move(id) => {
                    let id = *id;
                    board.update(cx, |b, cx| {
                        b.selected = Some(id);
                        cx.notify();
                    });
                }
            }),
            cx.subscribe(&view, |this, _, e: &BoardEvent, cx| {
                this.on_board_event(e, cx)
            }),
        ];
        let focus = view.focus_handle(cx);
        self.window
            .update(cx, |_, window, cx| window.focus(&focus, cx))
            .ok();
        self.task = Some(view);
        cx.notify();
    }

    fn close_task(&mut self, cx: &mut Context<Self>) {
        self.task = None;
        self._task_events.clear();
        let focus = self.focus.clone();
        self.window
            .update(cx, |_, window, cx| window.focus(&focus, cx))
            .ok();
        cx.notify();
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
                        let reload = match result {
                            Ok(r) => {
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
        self.toast = Some((text.into(), Instant::now()));
        cx.notify();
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

    fn client(&mut self) -> Result<Arc<Client>, String> {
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
            return;
        }
        self.selected = Some(id);
        let store = self.store.clone();
        let ctx = self.ctx.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx: &mut AsyncApp| {
            let loaded = cx
                .background_spawn(async move {
                    store.set_kv(LAST_BOARD, &id.to_string())?;
                    let synced = store.board_synced_at(id)?.is_some();
                    anyhow::Ok((prepare(store.load_board(id)?, &ctx), synced))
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
                            .text_color(gpui::white())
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

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let mut list = div()
            .id("sidebar-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(space::XXS)
            .px(space::M);
        let mut sections: Vec<(Option<Id>, SharedString)> = self
            .sidebar
            .workspaces
            .iter()
            .map(|w| (Some(w.id), w.name.clone().into()))
            .collect();
        sections.push((None, "Main workspace".into()));
        for (ws, title) in sections {
            let boards: Vec<_> = self
                .sidebar
                .boards
                .iter()
                .filter(|b| b.workspace_id == ws)
                .collect();
            if boards.is_empty() {
                continue;
            }
            list = list.child(
                div()
                    .pt(space::L)
                    .pb(space::XS)
                    .px(space::S)
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            );
            for b in boards {
                let id = b.id;
                let selected = self.selected == Some(id);
                list = list.child(
                    div()
                        .id(("board", id))
                        .px(space::S)
                        .py(space::XS)
                        .rounded(px(4.))
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .cursor_pointer()
                        .when(selected, |d| d.bg(theme.raised).text_color(gpui::white()))
                        .hover(|s| s.bg(theme.raised))
                        .on_click(
                            cx.listener(move |this, _: &ClickEvent, _, cx| this.open_board(id, cx)),
                        )
                        .child(SharedString::from(b.name.clone())),
                );
            }
        }

        let left = DAILY_CALLS.saturating_sub(self.calls_today);
        div()
            .w(theme.sidebar_width)
            .h_full()
            .flex_none()
            .flex()
            .flex_col()
            .bg(theme.surface)
            .border_r_1()
            .border_color(theme.border)
            .child(
                div()
                    .px(space::L)
                    .pt(space::XL)
                    .text_size(text_size::HEADER)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Tuesday"),
            )
            .child(list)
            .child(
                div()
                    .flex_none()
                    .p(space::L)
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(text_size::META)
                    .text_color(theme.text_muted)
                    .flex()
                    .flex_col()
                    .gap(space::XXS)
                    .children(
                        self.status
                            .clone()
                            .map(|s| div().text_color(theme.text).child(s)),
                    )
                    .child(SharedString::from(
                        match (&self.polling, &self.checked_at) {
                            (Some(_), _) => "Checking for changes…".to_string(),
                            (None, Some(t)) => format!("Up to date · checked {t}"),
                            (None, None) => "⌘R checks for changes".to_string(),
                        },
                    ))
                    .child(SharedString::from(format!(
                        "~{} calls left today",
                        thousands(left as usize)
                    ))),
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

async fn reload_board(store: &Arc<Store>, board: Id, this: &WeakEntity<Root>, cx: &mut AsyncApp) {
    let Ok(ctx) = this.read_with(cx, |r, _| r.ctx.clone()) else {
        return;
    };
    let store = store.clone();
    let prepared = cx
        .background_spawn(async move { store.load_board(board).map(|d| prepare(d, &ctx)) })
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
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let base = div()
            .size_full()
            .flex()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(theme.font_family)
            .text_size(text_size::BODY)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::refresh))
            .on_mouse_move(cx.listener(|this, _: &gpui::MouseMoveEvent, _, _| {
                this.last_input = Instant::now();
            }))
            .capture_key_down(cx.listener(|this, _: &gpui::KeyDownEvent, _, _| {
                this.last_input = Instant::now();
            }));
        if self.has_token == Some(false) {
            return base.child(self.render_token_screen(cx));
        }
        let main = match &self.board {
            Some(board) => div().flex_1().min_w_0().h_full().child(board.clone()),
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
        base.relative()
            .child(self.render_sidebar(cx))
            .child(main)
            .children(self.task.clone())
            .children(self.toast.as_ref().map(|(text, _)| {
                div()
                    .absolute()
                    .bottom(space::XL)
                    .left(theme.sidebar_width + space::XL)
                    .max_w(px(560.))
                    .px(space::L)
                    .py(space::M)
                    .rounded(px(6.))
                    .bg(theme.raised)
                    .border_1()
                    .border_color(theme.danger)
                    .text_size(text_size::CELL)
                    .child(text.clone())
            }))
    }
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
