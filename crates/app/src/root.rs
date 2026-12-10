//! The window: token screen, or sidebar (workspaces → boards) beside the open board.
//! Everything that touches the database or the network runs off the main thread.

use std::{sync::Arc, time::Instant};

use futures::{
    StreamExt,
    channel::{mpsc, oneshot},
};
use gpui::{
    App, AsyncApp, ClickEvent, Context, Entity, FocusHandle, FontWeight, SharedString, Task,
    WeakEntity, Window, div, prelude::*, px,
};
use monday_api::{Client, HttpTransport, KeychainToken};
use tuesday_columns::FmtCtx;
use tuesday_core::Id;
use tuesday_store::{Sidebar, Store};
use tuesday_sync::Progress;
use tuesday_ui::theme::{ActiveTheme, space, text_size};

use crate::{
    Refresh,
    board::{BoardView, thousands},
    prepared::{PreparedBoard, prepare},
};

const LAST_BOARD: &str = "last_board";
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
}

/// What startup reads from the database, before the first frame with tasks.
pub struct Startup {
    pub sidebar: Sidebar,
    pub ctx: FmtCtx,
    pub board: Option<PreparedBoard>,
    pub synced: bool,
    pub calls_today: u64,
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
                let board = prepare(data, &ctx);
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
        let bench_open = std::env::var("TUESDAY_BENCH").is_ok_and(|v| v == "open");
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
                let bench = self.bench_open;
                let board = cx.new(|_| {
                    let mut v = BoardView::new(data, store);
                    if bench {
                        let tasks = v.task_count();
                        v.on_first_frame = Some(Box::new(move |_, cx: &mut App| {
                            println!(
                                "RESULT first_task_frame_ms={:.0} tasks={tasks}",
                                started.elapsed().as_secs_f64() * 1000.0
                            );
                            cx.quit();
                        }));
                    }
                    v
                });
                self.board = Some(board);
            }
        }
    }

    /// Start-up downloads: the account's boards when there are none yet, and the open
    /// board when it was never downloaded. Everything else waits for ⌘R (polling is M2).
    fn sync_if_needed(&mut self, cx: &mut Context<Self>) {
        if self.has_token != Some(true) || self.bench_open {
            return;
        }
        if self.sidebar.boards.is_empty() {
            self.run_sync(true, None, cx);
        } else if self.status.as_deref() == Some("Not downloaded yet") {
            self.run_sync(false, self.selected, cx);
        }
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

    fn run_sync(&mut self, structure: bool, board: Option<Id>, cx: &mut Context<Self>) {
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
                let result = sync(client, store, structure, board, this.clone(), cx).await;
                this.update(cx, |this, cx| {
                    this.sync = None;
                    this.calls_today = this
                        .store
                        .calls_today()
                        .map_or(this.calls_today, |c| c.calls);
                    this.status = result.err().map(SharedString::from);
                    cx.notify();
                })
                .ok();
            }),
        );
    }

    fn refresh(&mut self, _: &Refresh, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_token == Some(true) {
            self.run_sync(true, self.selected, cx);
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
                            this.run_sync(false, Some(id), cx);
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
                        this.run_sync(true, None, cx);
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
                    .child(SharedString::from(format!(
                        "~{} calls left today · ⌘R refresh",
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
    board: Option<Id>,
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
    let Some(board) = board.or_else(|| this.read_with(cx, |r, _| r.selected).ok().flatten()) else {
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
            .on_action(cx.listener(Self::refresh));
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
        base.child(self.render_sidebar(cx)).child(main)
    }
}
