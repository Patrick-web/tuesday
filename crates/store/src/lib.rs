//! Tuesday's local copy of monday.com: SQLite in WAL mode. One writer connection and two
//! readers, used from background threads only, never the UI thread (docs/plan.md, section 2).
//!
//! Only raw `value` JSON and monday's `display_value` are stored. Display text is worked
//! out when a board loads, so a change in column settings never leaves stale text behind.

mod schema;

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
};

use anyhow::{Context, Result};
use monday_api::{CallObserver, CallRecord, queries::Structure};
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension, params};
use tuesday_core::{
    Account, Board, BoardKind, Column, Group, Id, Item, RawCell, Team, Update, User, Workspace,
};

pub struct Store {
    path: PathBuf,
    writer: Mutex<Connection>,
    readers: Vec<Mutex<Connection>>,
    next_reader: AtomicUsize,
}

/// Called for each cell read: (item, column, value, display_value).
pub type CellVisitor<'a> = &'a mut dyn FnMut(Id, &str, Option<&str>, Option<&str>);

/// A task as the command palette lists it.
#[derive(Debug, Clone)]
pub struct TaskRef {
    pub id: Id,
    /// The board it shows on: a subtask's is its parent's.
    pub board_id: Id,
    pub name: String,
    /// The task a subtask belongs to.
    pub parent_id: Option<Id>,
    /// The group title (a subtask's parent's group).
    pub group: String,
}

/// Everything needed to draw one board.
#[derive(Debug, Clone, Default)]
pub struct BoardData {
    pub board: Option<Board>,
    pub groups: Vec<GroupState>,
    pub columns: Vec<ColumnState>,
    /// Top-level items and subitems, sorted by group order then position.
    pub items: Vec<Item>,
    pub cells: HashMap<(Id, String), RawCell>,
    /// Columns of the subitems board, if the board has one.
    pub subitem_columns: Vec<ColumnState>,
    /// Only the first screenful of tasks (see `load_board_shape`); the rest follows.
    pub partial: bool,
}

#[derive(Debug, Clone)]
pub struct GroupState {
    pub group: Group,
    /// Collapsed in Tuesday; `None` until you collapse or expand it yourself.
    pub collapsed: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct ColumnState {
    pub column: Column,
    pub width: Option<f32>,
    pub hidden: bool,
}

/// An edit to queue: the value to store locally and the JSON to send.
#[derive(Debug, Clone, PartialEq)]
pub struct EditRequest {
    pub board_id: Id,
    pub item_id: Id,
    /// `name` edits the item's name.
    pub column_id: String,
    pub stored: Option<String>,
    pub mutation: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PendingEdit {
    pub id: i64,
    pub board_id: Id,
    pub item_id: Id,
    pub column_id: String,
    /// JSON for this column in `change_multiple_column_values`.
    pub mutation: String,
    pub attempts: i64,
    /// The whole stored row, to tell whether it changed while sending.
    pub payload: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PolledBoard {
    pub id: Id,
    /// Activity log position (100 ns ticks); `None` until the first poll.
    pub cursor: Option<i64>,
    /// When the board was last downloaded in full (seconds since 1970).
    pub synced_at: i64,
    pub subitems_board: Option<Id>,
}

#[derive(Debug, Clone, Default)]
pub struct Sidebar {
    pub workspaces: Vec<Workspace>,
    pub boards: Vec<Board>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CallsToday {
    pub calls: u64,
    pub complexity: u64,
}

impl Store {
    /// `~/Library/Application Support/Tuesday/tuesday.db`
    pub fn default_path() -> PathBuf {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        home.join("Library/Application Support/Tuesday/tuesday.db")
    }

    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        }
        let writer = Connection::open(path).with_context(|| format!("open {}", path.display()))?;
        schema::configure(&writer)?;
        schema::migrate(&writer)?;
        let readers = (0..2)
            .map(|_| {
                let c =
                    Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
                schema::configure_reader(&c)?;
                Ok(Mutex::new(c))
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            path: path.to_path_buf(),
            writer: Mutex::new(writer),
            readers,
            next_reader: AtomicUsize::new(0),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn write<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        assert_off_main_thread();
        f(&mut self.writer.lock())
    }

    fn read<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        assert_off_main_thread();
        let i = self.next_reader.fetch_add(1, Ordering::Relaxed) % self.readers.len();
        f(&self.readers[i].lock())
    }

    // ---- structure ------------------------------------------------------------------

    pub fn save_account(&self, a: &Account) -> Result<()> {
        self.write(|c| {
            c.execute(
                "INSERT INTO accounts(id, name, slug, tier, me_user_id, me_name, utc_offset_minutes) VALUES (?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name, slug=excluded.slug, tier=excluded.tier,
                   me_user_id=excluded.me_user_id, me_name=excluded.me_name, utc_offset_minutes=excluded.utc_offset_minutes",
                params![a.id as i64, a.name, a.slug, a.tier, a.me_user_id as i64, a.me_name, a.utc_offset_minutes],
            )?;
            Ok(())
        })
    }

    pub fn account(&self) -> Result<Option<Account>> {
        self.read(|c| {
            Ok(c.query_row("SELECT id, name, slug, tier, me_user_id, me_name, utc_offset_minutes FROM accounts LIMIT 1", [], |r| {
                Ok(Account {
                    id: r.get::<_, i64>(0)? as Id,
                    name: r.get(1)?,
                    slug: r.get(2)?,
                    tier: r.get(3)?,
                    me_user_id: r.get::<_, i64>(4)? as Id,
                    me_name: r.get(5)?,
                    utc_offset_minutes: r.get::<_, Option<i32>>(6)?.unwrap_or(0),
                })
            })
            .optional()?)
        })
    }

    /// Replace workspaces, boards, groups and columns with what monday returned, keeping
    /// local choices (collapsed groups, column widths). Boards no longer returned are removed.
    /// The whole account: boards missing from `s` are removed.
    pub fn save_structure(&self, workspaces: &[Workspace], s: &Structure) -> Result<()> {
        self.save_structure_inner(Some(workspaces), s)
    }

    /// Only the boards in `s` (after their groups or columns changed); others are kept.
    pub fn save_boards(&self, s: &Structure) -> Result<()> {
        self.save_structure_inner(None, s)
    }

    fn save_structure_inner(&self, workspaces: Option<&[Workspace]>, s: &Structure) -> Result<()> {
        self.write(|c| {
            let tx = c.transaction()?;
            if let Some(workspaces) = workspaces {
                tx.execute("DELETE FROM workspaces", [])?;
                for w in workspaces {
                    tx.execute("INSERT INTO workspaces(id, name, kind) VALUES (?1,?2,?3)", params![w.id as i64, w.name, w.kind])?;
                }
            }
            tx.execute("CREATE TEMP TABLE IF NOT EXISTS seen_boards(id INTEGER PRIMARY KEY)", [])?;
            tx.execute("DELETE FROM seen_boards", [])?;
            for b in &s.boards {
                tx.execute("INSERT OR IGNORE INTO seen_boards(id) VALUES (?1)", [b.id as i64])?;
                tx.execute(
                    "INSERT INTO boards(id, workspace_id, name, kind, items_count, parent_board_id, position)
                     VALUES (?1,?2,?3,?4,?5,?6,?7)
                     ON CONFLICT(id) DO UPDATE SET workspace_id=excluded.workspace_id, name=excluded.name, kind=excluded.kind,
                       items_count=excluded.items_count, parent_board_id=excluded.parent_board_id, position=excluded.position",
                    params![
                        b.id as i64,
                        b.workspace_id.map(|w| w as i64),
                        b.name,
                        kind_str(b.kind),
                        b.items_count.map(|n| n as i64),
                        b.parent_board_id.map(|p| p as i64),
                        b.position
                    ],
                )?;
                tx.execute("UPDATE groups SET seen = 0 WHERE board_id = ?1", [b.id as i64])?;
                tx.execute("UPDATE columns SET seen = 0 WHERE board_id = ?1", [b.id as i64])?;
            }
            for g in &s.groups {
                tx.execute(
                    "INSERT INTO groups(board_id, id, title, color, position, archived, seen) VALUES (?1,?2,?3,?4,?5,?6,1)
                     ON CONFLICT(board_id, id) DO UPDATE SET title=excluded.title, color=excluded.color,
                       position=excluded.position, archived=excluded.archived, seen=1",
                    params![g.board_id as i64, g.id, g.title, g.color, g.position, g.archived],
                )?;
            }
            for col in &s.columns {
                tx.execute(
                    "INSERT INTO columns(board_id, id, title, kind, settings, position, seen) VALUES (?1,?2,?3,?4,?5,?6,1)
                     ON CONFLICT(board_id, id) DO UPDATE SET title=excluded.title, kind=excluded.kind,
                       settings=excluded.settings, position=excluded.position, seen=1",
                    params![col.board_id as i64, col.id, col.title, col.kind, col.settings, col.position],
                )?;
            }
            tx.execute("DELETE FROM groups WHERE seen = 0", [])?;
            tx.execute("DELETE FROM columns WHERE seen = 0", [])?;
            if workspaces.is_some() {
                tx.execute("DELETE FROM boards WHERE id NOT IN (SELECT id FROM seen_boards)", [])?;
                tx.execute("DELETE FROM items WHERE board_id NOT IN (SELECT id FROM boards)", [])?;
                tx.execute("DELETE FROM column_values WHERE item_id NOT IN (SELECT id FROM items)", [])?;
                tx.execute("INSERT INTO kv(key, value) VALUES ('structure_synced_at', ?1) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [now_secs().to_string()])?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn save_people(&self, users: &[User], teams: &[Team]) -> Result<()> {
        self.write(|c| {
            let tx = c.transaction()?;
            tx.execute("DELETE FROM users", [])?;
            tx.execute("DELETE FROM teams", [])?;
            for u in users {
                tx.execute(
                    "INSERT INTO users(id, name, email, enabled) VALUES (?1,?2,?3,?4)",
                    params![u.id as i64, u.name, u.email, u.enabled],
                )?;
            }
            for t in teams {
                tx.execute(
                    "INSERT INTO teams(id, name) VALUES (?1,?2)",
                    params![t.id as i64, t.name],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn people(&self) -> Result<(Vec<User>, Vec<Team>)> {
        self.read(|c| {
            let users = c
                .prepare("SELECT id, name, email, enabled FROM users ORDER BY name")?
                .query_map([], |r| {
                    Ok(User {
                        id: r.get::<_, i64>(0)? as Id,
                        name: r.get(1)?,
                        email: r.get(2)?,
                        enabled: r.get(3)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let teams = c
                .prepare("SELECT id, name FROM teams ORDER BY name")?
                .query_map([], |r| {
                    Ok(Team {
                        id: r.get::<_, i64>(0)? as Id,
                        name: r.get(1)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok((users, teams))
        })
    }

    pub fn sidebar(&self) -> Result<Sidebar> {
        self.read(|c| {
            let workspaces = c
                .prepare("SELECT id, name, kind FROM workspaces ORDER BY name COLLATE NOCASE")?
                .query_map([], |r| {
                    Ok(Workspace {
                        id: r.get::<_, i64>(0)? as Id,
                        name: r.get(1)?,
                        kind: r.get(2)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let boards = c
                .prepare(&format!(
                    "{BOARD_SELECT} WHERE kind = 'board' ORDER BY name COLLATE NOCASE"
                ))?
                .query_map([], board_row)?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(Sidebar { workspaces, boards })
        })
    }

    pub fn board(&self, id: Id) -> Result<Option<Board>> {
        self.read(|c| {
            Ok(c.query_row(
                &format!("{BOARD_SELECT} WHERE id = ?1"),
                [id as i64],
                board_row,
            )
            .optional()?)
        })
    }

    pub fn subitems_board_of(&self, parent: Id) -> Result<Option<Id>> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT id FROM boards WHERE parent_board_id = ?1",
                [parent as i64],
                |r| r.get::<_, i64>(0),
            )
            .optional()?
            .map(|i| i as Id))
        })
    }

    pub fn groups(&self, board: Id) -> Result<Vec<GroupState>> {
        self.read(|c| groups_of(c, board))
    }

    // ---- items ------------------------------------------------------------------------

    /// Save items with their cells. Each item's cells are replaced as a whole, because
    /// monday omits empty cells.
    pub fn save_items(&self, items: &[Item], cells: &[RawCell]) -> Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        self.write(|c| {
            let tx = c.transaction()?;
            {
                let mut upsert = tx.prepare_cached(
                    "INSERT INTO items(id, board_id, group_id, parent_item_id, name, order_key, state, created_at, updated_at)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)
                     ON CONFLICT(id) DO UPDATE SET board_id=excluded.board_id, group_id=excluded.group_id,
                       parent_item_id=excluded.parent_item_id, name=excluded.name, order_key=excluded.order_key,
                       state=excluded.state, created_at=excluded.created_at, updated_at=excluded.updated_at",
                )?;
                let mut clear = tx.prepare_cached("DELETE FROM column_values WHERE item_id = ?1")?;
                let mut fts_del = tx.prepare_cached("DELETE FROM item_fts WHERE rowid = ?1")?;
                let mut fts_ins = tx.prepare_cached("INSERT INTO item_fts(rowid, name, body) VALUES (?1, ?2, '')")?;
                for i in items {
                    upsert.execute(params![
                        i.id as i64,
                        i.board_id as i64,
                        i.group_id,
                        i.parent_item_id.map(|p| p as i64),
                        i.name,
                        i.order_key,
                        i.state,
                        i.created_at,
                        i.updated_at
                    ])?;
                    clear.execute([i.id as i64])?;
                    fts_del.execute([i.id as i64])?;
                    fts_ins.execute(params![i.id as i64, i.name])?;
                }
                let mut put = tx.prepare_cached(
                    "INSERT OR REPLACE INTO column_values(item_id, column_id, value, display_value) VALUES (?1,?2,?3,?4)",
                )?;
                for cell in cells {
                    put.execute(params![cell.item_id as i64, cell.column_id, cell.value, cell.display_value])?;
                }
                // Edits not yet sent stay on top of what monday just returned.
                let mut pending = tx.prepare_cached(
                    "SELECT json_extract(payload, '$.column'), json_extract(payload, '$.stored') FROM pending_mutations WHERE item_id = ?1",
                )?;
                for i in items {
                    let rows = pending
                        .query_map([i.id as i64], |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)))?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    for (column, stored) in rows {
                        apply_local(&tx, i.id, &column, stored.as_deref())?;
                    }
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    // ---- task actions ----

    /// Put an item just before another (in that one's group), locally. Returns where
    /// it was (group, order), to undo with [`Store::set_item_place`].
    pub fn place_item_before(&self, item: Id, before: Id) -> Result<Option<(String, f64)>> {
        self.write(|c| {
            let tx = c.transaction()?;
            let was: Option<(String, f64)> = tx
                .query_row(
                    "SELECT group_id, order_key FROM items WHERE id = ?1",
                    [item as i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let Some((group, target)): Option<(String, f64)> = tx
                .query_row(
                    "SELECT group_id, order_key FROM items WHERE id = ?1",
                    [before as i64],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?
            else {
                return Ok(None);
            };
            // Halfway between the task above the target and the target.
            let above: Option<f64> = tx.query_row(
                "SELECT max(order_key) FROM items
                 WHERE group_id = ?1 AND parent_item_id IS NULL AND order_key < ?2 AND id != ?3",
                params![group, target, item as i64],
                |r| r.get(0),
            )?;
            let key = match above {
                Some(a) => (a + target) / 2.0,
                None => target - 1.0,
            };
            tx.execute(
                "UPDATE items SET group_id = ?2, order_key = ?3 WHERE id = ?1",
                params![item as i64, group, key],
            )?;
            tx.commit()?;
            Ok(was)
        })
    }

    /// Put an item back in a group at an order (undoing a move).
    pub fn set_item_place(&self, item: Id, group: &str, order: f64) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE items SET group_id = ?2, order_key = ?3 WHERE id = ?1",
                params![item as i64, group, order],
            )?;
            Ok(())
        })
    }

    /// Move an item to another group locally; returns the group it was in.
    pub fn set_item_group(&self, item: Id, group: &str) -> Result<Option<String>> {
        self.write(|c| {
            let tx = c.transaction()?;
            let was: Option<String> = tx
                .query_row("SELECT group_id FROM items WHERE id = ?1", [item as i64], |r| r.get(0))
                .optional()?;
            let top: f64 = tx.query_row(
                "SELECT coalesce(min(order_key), 1) - 1 FROM items WHERE group_id = ?1 AND parent_item_id IS NULL",
                [group],
                |r| r.get(0),
            )?;
            tx.execute(
                "UPDATE items SET group_id = ?2, order_key = ?3 WHERE id = ?1",
                params![item as i64, group, top],
            )?;
            tx.commit()?;
            Ok(was)
        })
    }

    /// Position above every task in the group (new tasks go on top, as in monday).
    pub fn top_order_key(&self, board: Id, group: &str) -> Result<f64> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT coalesce(min(order_key), 1) - 1 FROM items WHERE board_id = ?1 AND group_id = ?2",
                params![board as i64, group],
                |r| r.get(0),
            )?)
        })
    }

    /// Remove an item stored only locally (a placeholder for one being created).
    pub fn forget_item(&self, item: Id) -> Result<()> {
        self.write(|c| {
            c.execute("DELETE FROM items WHERE id = ?1", [item as i64])?;
            c.execute(
                "DELETE FROM column_values WHERE item_id = ?1",
                [item as i64],
            )?;
            c.execute("DELETE FROM item_fts WHERE rowid = ?1", [item as i64])?;
            Ok(())
        })
    }

    // ---- comments (monday's updates) ----

    /// Replace the stored comments of `items` with `updates`. Comments still being
    /// sent stay: their stand-in ids count down from `Id::MAX`, stored as negative.
    pub fn save_updates(&self, items: &[Id], updates: &[Update]) -> Result<()> {
        self.write(|c| {
            let tx = c.transaction()?;
            for item in items {
                tx.execute(
                    "DELETE FROM updates WHERE item_id = ?1 AND id >= 0",
                    [*item as i64],
                )?;
            }
            for u in updates {
                insert_update(&tx, u)?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// Add one comment (one just posted).
    pub fn add_update(&self, u: &Update) -> Result<()> {
        self.write(|c| insert_update(c, u))
    }

    pub fn remove_update(&self, id: Id) -> Result<()> {
        self.write(|c| {
            c.execute("DELETE FROM updates WHERE id = ?1", [id as i64])?;
            Ok(())
        })
    }

    /// Comments on an item, newest first, each followed by its replies (oldest first).
    pub fn updates(&self, item: Id) -> Result<Vec<Update>> {
        self.read(|c| {
            let all = c
                .prepare_cached(
                    "SELECT id, item_id, parent_id, creator_id, body_html, body_text, created_at, edited_at
                     FROM updates WHERE item_id = ?1",
                )?
                .query_map([item as i64], |r| {
                    Ok(Update {
                        id: r.get::<_, i64>(0)? as Id,
                        item_id: r.get::<_, i64>(1)? as Id,
                        parent_id: r.get::<_, Option<i64>>(2)?.map(|p| p as Id),
                        creator_id: r.get::<_, Option<i64>>(3)?.map(|p| p as Id),
                        body_html: r.get(4)?,
                        body_text: r.get(5)?,
                        created_at: r.get(6)?,
                        edited_at: r.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            let (mut top, replies): (Vec<Update>, Vec<Update>) =
                all.into_iter().partition(|u| u.parent_id.is_none());
            top.sort_by(|a, b| b.created_at.cmp(&a.created_at));
            let mut out = Vec::with_capacity(top.len() + replies.len());
            for t in top {
                let id = t.id;
                out.push(t);
                let mut mine: Vec<&Update> = replies.iter().filter(|r| r.parent_id == Some(id)).collect();
                mine.sort_by(|a, b| a.created_at.cmp(&b.created_at));
                out.extend(mine.into_iter().cloned());
            }
            Ok(out)
        })
    }

    // ---- outbox: edits are applied here first, then sent (docs/plan.md, section 3) ----

    /// Apply an edit locally and queue it for sending after `delay_ms` (the debounce).
    /// A second edit of the same cell before sending replaces the first, keeping the
    /// value from before both for rollback.
    pub fn queue_edit(&self, e: &EditRequest, delay_ms: i64) -> Result<()> {
        self.write(|c| {
            let tx = c.transaction()?;
            let key = format!("{}:{}", e.item_id, e.column_id);
            let existing: Option<(i64, Option<String>)> = tx
                .query_row(
                    "SELECT id, json_extract(payload, '$.previous') FROM pending_mutations WHERE coalesce_key = ?1",
                    [&key],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let previous = match &existing {
                Some((_, prev)) => prev.clone(),
                None => current_local(&tx, e.item_id, &e.column_id)?,
            };
            apply_local(&tx, e.item_id, &e.column_id, e.stored.as_deref())?;
            let payload = serde_json::json!({
                "column": e.column_id,
                "stored": e.stored,
                "mutation": e.mutation,
                "previous": previous,
            })
            .to_string();
            let due = now_ms() + delay_ms;
            match existing {
                Some((id, _)) => tx.execute(
                    "UPDATE pending_mutations SET payload = ?2, next_attempt_at = ?3, attempts = 0, last_error = NULL WHERE id = ?1",
                    params![id, payload, due],
                )?,
                None => tx.execute(
                    "INSERT INTO pending_mutations(created_at, board_id, item_id, coalesce_key, kind, payload, state, next_attempt_at)
                     VALUES (?1, ?2, ?3, ?4, 'column_value', ?5, 'queued', ?6)",
                    params![now_ms(), e.board_id as i64, e.item_id as i64, key, payload, due],
                )?,
            };
            tx.commit()?;
            Ok(())
        })
    }

    /// Edits ready to send now (their debounce or retry wait has passed).
    pub fn due_edits(&self, now_ms: i64) -> Result<Vec<PendingEdit>> {
        self.read(|c| {
            Ok(c.prepare(
                "SELECT id, board_id, item_id, json_extract(payload, '$.column'), json_extract(payload, '$.mutation'), attempts, payload
                 FROM pending_mutations WHERE state = 'queued' AND next_attempt_at <= ?1 ORDER BY id",
            )?
            .query_map([now_ms], |r| {
                Ok(PendingEdit {
                    id: r.get(0)?,
                    board_id: r.get::<_, i64>(1)? as Id,
                    item_id: r.get::<_, i64>(2)? as Id,
                    column_id: r.get(3)?,
                    mutation: r.get(4)?,
                    attempts: r.get(5)?,
                    payload: r.get(6)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Edits waiting to be sent (for the UI and for quitting safely).
    pub fn pending_edit_count(&self) -> Result<usize> {
        self.read(|c| {
            Ok(
                c.query_row("SELECT count(*) FROM pending_mutations", [], |r| {
                    r.get::<_, i64>(0)
                })? as usize,
            )
        })
    }

    /// When the next queued edit is due (ms since 1970), if any.
    pub fn next_edit_due(&self) -> Result<Option<i64>> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT min(next_attempt_at) FROM pending_mutations WHERE state = 'queued'",
                [],
                |r| r.get(0),
            )?)
        })
    }

    /// monday accepted it. Kept if the cell was edited again while this was sending.
    pub fn edit_sent(&self, e: &PendingEdit) -> Result<()> {
        self.write(|c| {
            c.execute(
                "DELETE FROM pending_mutations WHERE id = ?1 AND payload = ?2",
                params![e.id, e.payload],
            )?;
            Ok(())
        })
    }

    /// Couldn't send (network, rate limit): try again at `retry_at_ms`.
    pub fn edit_retry(&self, e: &PendingEdit, error: &str, retry_at_ms: i64) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE pending_mutations SET attempts = attempts + 1, next_attempt_at = ?2, last_error = ?3 WHERE id = ?1",
                params![e.id, retry_at_ms, error],
            )?;
            Ok(())
        })
    }

    /// monday refused it: put the old value back and drop the edit.
    pub fn edit_rollback(&self, e: &PendingEdit) -> Result<()> {
        self.write(|c| {
            let tx = c.transaction()?;
            let previous: Option<Option<String>> = tx
                .query_row("SELECT json_extract(payload, '$.previous') FROM pending_mutations WHERE id = ?1", [e.id], |r| r.get(0))
                .optional()?;
            tx.execute("DELETE FROM pending_mutations WHERE id = ?1", [e.id])?;
            if let Some(previous) = previous {
                apply_local(&tx, e.item_id, &e.column_id, previous.as_deref())?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// After a full sync: drop this board's top-level items that monday no longer has
    /// (and their subitems).
    pub fn remove_items_not_in(&self, board: Id, keep: &[Id]) -> Result<usize> {
        self.write(|c| {
            let tx = c.transaction()?;
            tx.execute("CREATE TEMP TABLE IF NOT EXISTS keep_items(id INTEGER PRIMARY KEY)", [])?;
            tx.execute("DELETE FROM keep_items", [])?;
            {
                let mut ins = tx.prepare_cached("INSERT OR IGNORE INTO keep_items(id) VALUES (?1)")?;
                for id in keep {
                    ins.execute([*id as i64])?;
                }
            }
            let gone: Vec<i64> = tx
                .prepare("SELECT id FROM items WHERE board_id = ?1 AND parent_item_id IS NULL AND id NOT IN (SELECT id FROM keep_items)")?
                .query_map([board as i64], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for id in &gone {
                tx.execute("DELETE FROM items WHERE id = ?1 OR parent_item_id = ?1", [id])?;
            }
            tx.execute("DELETE FROM column_values WHERE item_id NOT IN (SELECT id FROM items)", [])?;
            tx.execute("DELETE FROM item_fts WHERE rowid NOT IN (SELECT id FROM items)", [])?;
            tx.commit()?;
            Ok(gone.len())
        })
    }

    pub fn mark_board_synced(&self, board: Id) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE boards SET last_full_sync_at = ?2 WHERE id = ?1",
                params![board as i64, now_secs()],
            )?;
            Ok(())
        })
    }

    /// Downloaded boards, which polling keeps current, with their subitems boards.
    pub fn polled_boards(&self) -> Result<Vec<PolledBoard>> {
        self.read(|c| {
            Ok(c.prepare(
                "SELECT b.id, b.activity_cursor, b.last_full_sync_at, (SELECT s.id FROM boards s WHERE s.parent_board_id = b.id)
                 FROM boards b WHERE b.last_full_sync_at IS NOT NULL ORDER BY b.opened_at DESC, b.id",
            )?
            .query_map([], |r| {
                Ok(PolledBoard {
                    id: r.get::<_, i64>(0)? as Id,
                    cursor: r.get(1)?,
                    synced_at: r.get(2)?,
                    subitems_board: r.get::<_, Option<i64>>(3)?.map(|i| i as Id),
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Where reading a board's activity log resumes (monday's 100 ns ticks).
    pub fn set_activity_cursor(&self, board: Id, ticks: i64) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE boards SET activity_cursor = max(coalesce(activity_cursor, 0), ?2) WHERE id = ?1",
                params![board as i64, ticks],
            )?;
            Ok(())
        })
    }

    /// Stored positions of these items, so a re-fetched item keeps its place.
    pub fn order_keys(&self, ids: &[Id]) -> Result<HashMap<Id, f64>> {
        self.read(|c| {
            let mut stmt = c.prepare_cached("SELECT order_key FROM items WHERE id = ?1")?;
            let mut out = HashMap::new();
            for id in ids {
                if let Some(k) = stmt
                    .query_row([*id as i64], |r| r.get::<_, f64>(0))
                    .optional()?
                {
                    out.insert(*id, k);
                }
            }
            Ok(out)
        })
    }

    /// Position after every stored item (for new items).
    pub fn next_order_key(&self) -> Result<f64> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT coalesce(max(order_key), 0) + 1 FROM items",
                [],
                |r| r.get(0),
            )?)
        })
    }

    /// Mark items deleted or archived; they disappear from boards.
    pub fn set_items_state(&self, ids: &[Id], state: &str) -> Result<usize> {
        self.write(|c| {
            let tx = c.transaction()?;
            let mut n = 0;
            {
                let mut stmt = tx.prepare_cached(
                    "UPDATE items SET state = ?2 WHERE id = ?1 OR parent_item_id = ?1",
                )?;
                for id in ids {
                    n += stmt.execute(params![*id as i64, state])?;
                }
            }
            tx.commit()?;
            Ok(n)
        })
    }

    pub fn board_synced_at(&self, board: Id) -> Result<Option<i64>> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT last_full_sync_at FROM boards WHERE id = ?1",
                [board as i64],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
        })
    }

    /// Everything needed to draw a board: groups, columns, items (with subitems) and cells.
    /// The whole board, cells included.
    pub fn load_board(&self, board: Id) -> Result<BoardData> {
        let mut data = self.load_board_shape(board, None)?;
        let mut cells = HashMap::with_capacity(data.items.len() * 8);
        self.for_each_cell(
            board,
            None,
            &mut |item_id, column_id, value, display_value| {
                cells.insert(
                    (item_id, column_id.to_string()),
                    RawCell {
                        item_id,
                        column_id: column_id.to_string(),
                        value: value.map(str::to_string),
                        display_value: display_value.map(str::to_string),
                    },
                );
            },
        )?;
        data.cells = cells;
        Ok(data)
    }

    /// The board without its cells. With `head: Some(n)`, only the first `n` tasks of
    /// the groups that are open (no subitems): enough to draw the first screen at once.
    pub fn load_board_shape(&self, board: Id, head: Option<usize>) -> Result<BoardData> {
        self.read(|c| {
            let Some(b) = c.query_row(&format!("{BOARD_SELECT} WHERE id = ?1"), [board as i64], board_row).optional()? else {
                return Ok(BoardData::default());
            };
            let groups = groups_of(c, board)?;
            let columns = columns_of(c, board)?;
            let sub_board: Option<i64> =
                c.query_row("SELECT id FROM boards WHERE parent_board_id = ?1", [board as i64], |r| r.get(0)).optional()?;
            let subitem_columns = match sub_board {
                Some(s) => columns_of(c, s as Id)?,
                None => vec![],
            };
            let items = match head {
                None => {
                    let mut items = c
                        .prepare_cached(
                            "SELECT i.id, i.board_id, i.group_id, i.parent_item_id, i.name, i.order_key, i.state, i.created_at, i.updated_at
                             FROM items i
                             WHERE i.board_id = ?1 OR i.parent_item_id IN (SELECT id FROM items WHERE board_id = ?1)
                             ORDER BY i.order_key",
                        )?
                        .query_map([board as i64], item_row)?
                        .collect::<rusqlite::Result<Vec<_>>>()?;
                    items.retain(|i| i.state == "active");
                    items
                }
                Some(n) => {
                    let mut stmt = c.prepare_cached(
                        "SELECT id, board_id, group_id, parent_item_id, name, order_key, state, created_at, updated_at
                         FROM items WHERE board_id = ?1 AND group_id = ?2 AND parent_item_id IS NULL AND state = 'active'
                         ORDER BY order_key LIMIT ?3",
                    )?;
                    let mut items = vec![];
                    for g in &groups {
                        if g.collapsed == Some(true) {
                            continue;
                        }
                        // Past the first screen, one task is enough to know the group isn't empty.
                        let limit = n.saturating_sub(items.len()).max(1);
                        items.extend(
                            stmt.query_map(params![board as i64, g.group.id, limit as i64], item_row)?
                                .collect::<rusqlite::Result<Vec<_>>>()?,
                        );
                    }
                    items
                }
            };
            Ok(BoardData {
                board: Some(b),
                groups,
                columns,
                items,
                cells: HashMap::new(),
                subitem_columns,
                partial: head.is_some(),
            })
        })
    }

    /// Every cell of the board (or of `only` these items), read straight from the
    /// database without collecting them: (item, column, value, display_value).
    pub fn for_each_cell(&self, board: Id, only: Option<&[Id]>, f: CellVisitor) -> Result<()> {
        self.read(|c| {
            let mut emit = |rows: &mut rusqlite::Rows| -> Result<()> {
                while let Some(r) = rows.next()? {
                    let item = r.get::<_, i64>(0)? as Id;
                    let column = r.get_ref(1)?.as_str()?;
                    let value = r.get_ref(2)?.as_str_or_null()?;
                    let display = r.get_ref(3)?.as_str_or_null()?;
                    f(item, column, value, display);
                }
                Ok(())
            };
            match only {
                None => {
                    let mut stmt = c.prepare_cached(
                        "SELECT v.item_id, v.column_id, v.value, v.display_value FROM column_values v
                         JOIN items i ON i.id = v.item_id
                         WHERE i.board_id = ?1 OR i.parent_item_id IN (SELECT id FROM items WHERE board_id = ?1)",
                    )?;
                    emit(&mut stmt.query([board as i64])?)?;
                }
                Some(ids) => {
                    for chunk in ids.chunks(500) {
                        let marks = vec!["?"; chunk.len()].join(",");
                        let mut stmt = c.prepare(&format!(
                            "SELECT item_id, column_id, value, display_value FROM column_values WHERE item_id IN ({marks})"
                        ))?;
                        emit(&mut stmt.query(rusqlite::params_from_iter(chunk.iter().map(|i| *i as i64)))?)?;
                    }
                }
            }
            Ok(())
        })
    }

    /// Item IDs matching a search, best match first (FTS5 prefix search on names).
    /// Every active task and subtask on every board, for the command palette. A
    /// subtask carries its parent's board and group (monday keeps subtasks on a
    /// hidden board of their own).
    pub fn task_index(&self) -> Result<Vec<TaskRef>> {
        self.read(|c| {
            let rows = c
                .prepare_cached(
                    "SELECT i.id, COALESCE(p.board_id, i.board_id), i.name, i.parent_item_id,
                            COALESCE(g.title, '')
                     FROM items i
                     LEFT JOIN items p ON p.id = i.parent_item_id
                     LEFT JOIN groups g ON g.board_id = COALESCE(p.board_id, i.board_id)
                                       AND g.id = COALESCE(p.group_id, i.group_id)
                     WHERE i.state = 'active' AND (p.id IS NULL OR p.state = 'active')
                     ORDER BY 2, COALESCE(p.order_key, i.order_key), i.parent_item_id IS NOT NULL,
                              i.order_key",
                )?
                .query_map([], |r| {
                    Ok(TaskRef {
                        id: r.get::<_, i64>(0)? as Id,
                        board_id: r.get::<_, i64>(1)? as Id,
                        name: r.get(2)?,
                        parent_id: r.get::<_, Option<i64>>(3)?.map(|v| v as Id),
                        group: r.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }

    pub fn search_items(&self, query: &str, limit: usize) -> Result<Vec<Id>> {
        let terms: Vec<String> = query
            .split_whitespace()
            .map(|t| {
                t.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            })
            .filter(|t| !t.is_empty())
            .map(|t| format!("\"{t}\"*"))
            .collect();
        if terms.is_empty() {
            return Ok(vec![]);
        }
        self.read(|c| {
            let ids = c
                .prepare_cached(
                    "SELECT rowid FROM item_fts WHERE item_fts MATCH ?1 ORDER BY rank LIMIT ?2",
                )?
                .query_map(params![terms.join(" "), limit as i64], |r| {
                    r.get::<_, i64>(0)
                })?
                .map(|r| r.map(|i| i as Id))
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(ids)
        })
    }

    // ---- local UI state ----------------------------------------------------------------

    pub fn set_group_collapsed(&self, board: Id, group: &str, collapsed: bool) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE groups SET collapsed_local = ?3 WHERE board_id = ?1 AND id = ?2",
                params![board as i64, group, collapsed],
            )?;
            Ok(())
        })
    }

    pub fn set_column_width(&self, board: Id, column: &str, width: f32) -> Result<()> {
        self.write(|c| {
            c.execute(
                "UPDATE columns SET width_local = ?3 WHERE board_id = ?1 AND id = ?2",
                params![board as i64, column, width],
            )?;
            Ok(())
        })
    }

    pub fn get_kv(&self, key: &str) -> Result<Option<String>> {
        self.read(|c| {
            Ok(
                c.query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
                    .optional()?,
            )
        })
    }

    pub fn set_kv(&self, key: &str, value: &str) -> Result<()> {
        self.write(|c| {
            c.execute("INSERT INTO kv(key, value) VALUES (?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [key, value])?;
            Ok(())
        })
    }

    // ---- API call ledger ------------------------------------------------------------------

    pub fn calls_today(&self) -> Result<CallsToday> {
        self.read(|c| {
            Ok(c.query_row(
                "SELECT calls, complexity FROM api_calls WHERE day_utc = ?1",
                [today_utc()],
                |r| {
                    Ok(CallsToday {
                        calls: r.get::<_, i64>(0)? as u64,
                        complexity: r.get::<_, i64>(1)? as u64,
                    })
                },
            )
            .optional()?
            .unwrap_or_default())
        })
    }

    pub fn record_call(&self, r: &CallRecord) -> Result<()> {
        self.write(|c| {
            let tx = c.transaction()?;
            tx.execute(
                "INSERT INTO api_calls(day_utc, calls, complexity) VALUES (?1, 1, ?2)
                 ON CONFLICT(day_utc) DO UPDATE SET calls = calls + 1, complexity = complexity + excluded.complexity",
                params![today_utc(), r.complexity.unwrap_or(0) as i64],
            )?;
            tx.execute(
                "INSERT INTO api_call_log(ts, op, ms, status, complexity, error) VALUES (?1,?2,?3,?4,?5,?6)",
                params![now_secs(), r.op, r.ms as i64, r.status, r.complexity.map(|n| n as i64), r.error],
            )?;
            tx.execute("DELETE FROM api_call_log WHERE ts < ?1", [now_secs() - 7 * 86_400])?;
            tx.commit()?;
            Ok(())
        })
    }

    /// Today's calls grouped by operation: (op, calls, complexity, total ms).
    pub fn call_breakdown_today(&self) -> Result<Vec<(String, u64, u64, u64)>> {
        let start = now_secs() - now_secs() % 86_400;
        self.read(|c| {
            let rows = c
                .prepare("SELECT op, COUNT(*), COALESCE(SUM(complexity),0), SUM(ms) FROM api_call_log WHERE ts >= ?1 GROUP BY op ORDER BY 2 DESC")?
                .query_map([start], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? as u64, r.get::<_, i64>(2)? as u64, r.get::<_, i64>(3)? as u64)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
    }
}

/// Lets the API client count every request against the daily cap.
impl CallObserver for Store {
    fn on_call(&self, record: &CallRecord) {
        if let Err(e) = self.record_call(record) {
            log::warn!("could not record API call: {e:#}");
        }
    }
}

const BOARD_SELECT: &str =
    "SELECT id, workspace_id, name, kind, items_count, parent_board_id, position FROM boards";

fn board_row(r: &rusqlite::Row) -> rusqlite::Result<Board> {
    let kind: String = r.get(3)?;
    Ok(Board {
        id: r.get::<_, i64>(0)? as Id,
        workspace_id: r.get::<_, Option<i64>>(1)?.map(|w| w as Id),
        name: r.get(2)?,
        kind: if kind == "sub_items" {
            BoardKind::SubItems
        } else {
            BoardKind::Board
        },
        items_count: r.get::<_, Option<i64>>(4)?.map(|n| n as u64),
        parent_board_id: r.get::<_, Option<i64>>(5)?.map(|p| p as Id),
        position: r.get(6)?,
    })
}

fn item_row(r: &rusqlite::Row) -> rusqlite::Result<Item> {
    Ok(Item {
        id: r.get::<_, i64>(0)? as Id,
        board_id: r.get::<_, i64>(1)? as Id,
        group_id: r.get(2)?,
        parent_item_id: r.get::<_, Option<i64>>(3)?.map(|p| p as Id),
        name: r.get(4)?,
        order_key: r.get(5)?,
        state: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

fn groups_of(c: &Connection, board: Id) -> Result<Vec<GroupState>> {
    Ok(c.prepare("SELECT id, title, color, position, archived, collapsed_local FROM groups WHERE board_id = ?1 AND archived = 0 ORDER BY position")?
        .query_map([board as i64], |r| {
            Ok(GroupState {
                group: Group { board_id: board, id: r.get(0)?, title: r.get(1)?, color: r.get(2)?, position: r.get(3)?, archived: r.get(4)? },
                collapsed: r.get::<_, Option<bool>>(5)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn columns_of(c: &Connection, board: Id) -> Result<Vec<ColumnState>> {
    Ok(c.prepare("SELECT id, title, kind, settings, position, width_local, hidden_local FROM columns WHERE board_id = ?1 ORDER BY position")?
        .query_map([board as i64], |r| {
            Ok(ColumnState {
                column: Column { board_id: board, id: r.get(0)?, title: r.get(1)?, kind: r.get(2)?, settings: r.get(3)?, position: r.get(4)? },
                width: r.get(5)?,
                hidden: r.get::<_, Option<bool>>(6)?.unwrap_or(false),
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?)
}

fn kind_str(k: BoardKind) -> &'static str {
    match k {
        BoardKind::Board => "board",
        BoardKind::SubItems => "sub_items",
    }
}

fn insert_update(c: &Connection, u: &Update) -> Result<()> {
    c.execute(
        "INSERT OR REPLACE INTO updates(id, item_id, parent_id, creator_id, body_html, body_text, created_at, edited_at)
         VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",
        params![
            u.id as i64,
            u.item_id as i64,
            u.parent_id.map(|p| p as i64),
            u.creator_id.map(|p| p as i64),
            u.body_html,
            u.body_text,
            u.created_at,
            u.edited_at
        ],
    )?;
    Ok(())
}

/// The cell's raw value as stored now; for `name`, the item's name as a JSON string.
fn current_local(c: &Connection, item: Id, column: &str) -> Result<Option<String>> {
    if column == "name" {
        let name: Option<String> = c
            .query_row("SELECT name FROM items WHERE id = ?1", [item as i64], |r| {
                r.get(0)
            })
            .optional()?;
        return Ok(name.map(|n| serde_json::Value::String(n).to_string()));
    }
    Ok(c.query_row(
        "SELECT value FROM column_values WHERE item_id = ?1 AND column_id = ?2",
        params![item as i64, column],
        |r| r.get::<_, Option<String>>(0),
    )
    .optional()?
    .flatten())
}

/// Write a cell's raw value (or an item's name) locally.
fn apply_local(c: &Connection, item: Id, column: &str, stored: Option<&str>) -> Result<()> {
    if column == "name" {
        let name = stored
            .and_then(|s| serde_json::from_str::<String>(s).ok())
            .unwrap_or_default();
        c.execute(
            "UPDATE items SET name = ?2 WHERE id = ?1",
            params![item as i64, name],
        )?;
        c.execute("DELETE FROM item_fts WHERE rowid = ?1", [item as i64])?;
        c.execute(
            "INSERT INTO item_fts(rowid, name, body) VALUES (?1, ?2, '')",
            params![item as i64, name],
        )?;
        return Ok(());
    }
    match stored {
        Some(v) => c.execute(
            "INSERT OR REPLACE INTO column_values(item_id, column_id, value, display_value) VALUES (?1, ?2, ?3, NULL)",
            params![item as i64, column, v],
        )?,
        None => c.execute(
            "DELETE FROM column_values WHERE item_id = ?1 AND column_id = ?2",
            params![item as i64, column],
        )?,
    };
    Ok(())
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// monday's daily call cap is assumed to reset at UTC midnight (docs/plan.md, section 3).
fn today_utc() -> i64 {
    now_secs() / 86_400
}

/// Database work on the UI thread would freeze frames. Debug builds catch it.
fn assert_off_main_thread() {
    debug_assert!(
        std::thread::current().name() != Some("main")
            || std::env::var_os("TUESDAY_ALLOW_MAIN_THREAD_DB").is_some(),
        "Store used on the main (UI) thread"
    );
}

#[cfg(test)]
mod tests;
