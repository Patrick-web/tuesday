//! Database layout and upgrades. Add a new entry to `MIGRATIONS` for every change;
//! never edit one that has shipped.

use anyhow::Result;
use rusqlite::Connection;

const MIGRATIONS: &[&str] = &[
    r#"
CREATE TABLE accounts(id INTEGER PRIMARY KEY, name TEXT, slug TEXT, tier TEXT, me_user_id INTEGER, me_name TEXT);
CREATE TABLE workspaces(id INTEGER PRIMARY KEY, name TEXT NOT NULL, kind TEXT);
CREATE TABLE boards(
  id INTEGER PRIMARY KEY, workspace_id INTEGER, name TEXT NOT NULL, kind TEXT NOT NULL,
  items_count INTEGER, parent_board_id INTEGER, position INTEGER,
  last_full_sync_at INTEGER, activity_cursor INTEGER, opened_at INTEGER);
CREATE TABLE groups(
  board_id INTEGER NOT NULL, id TEXT NOT NULL, title TEXT, color TEXT, position REAL, archived INTEGER DEFAULT 0,
  collapsed_local INTEGER, seen INTEGER DEFAULT 1, PRIMARY KEY(board_id, id));
CREATE TABLE columns(
  board_id INTEGER NOT NULL, id TEXT NOT NULL, title TEXT, kind TEXT, settings TEXT, position INTEGER,
  width_local REAL, hidden_local INTEGER, seen INTEGER DEFAULT 1, PRIMARY KEY(board_id, id));
CREATE TABLE items(
  id INTEGER PRIMARY KEY, board_id INTEGER NOT NULL, group_id TEXT, parent_item_id INTEGER,
  name TEXT NOT NULL, order_key REAL, state TEXT, created_at TEXT, updated_at TEXT,
  description_md TEXT, detail_fetched_at INTEGER);
CREATE INDEX items_board ON items(board_id, order_key);
CREATE INDEX items_parent ON items(parent_item_id);
CREATE TABLE column_values(
  item_id INTEGER NOT NULL, column_id TEXT NOT NULL, value TEXT, display_value TEXT,
  PRIMARY KEY(item_id, column_id)) WITHOUT ROWID;
CREATE TABLE users(id INTEGER PRIMARY KEY, name TEXT, email TEXT, enabled INTEGER);
CREATE TABLE teams(id INTEGER PRIMARY KEY, name TEXT);
CREATE TABLE updates(
  id INTEGER PRIMARY KEY, item_id INTEGER NOT NULL, parent_id INTEGER, creator_id INTEGER,
  body_html TEXT, body_text TEXT, created_at TEXT, edited_at TEXT);
CREATE INDEX updates_item ON updates(item_id);
CREATE VIRTUAL TABLE item_fts USING fts5(name, body, tokenize = 'unicode61 remove_diacritics 2');
CREATE TABLE sync_state(scope TEXT PRIMARY KEY, last_poll_at INTEGER, last_structure_at INTEGER, seen_event_ids TEXT);
CREATE TABLE api_calls(day_utc INTEGER PRIMARY KEY, calls INTEGER NOT NULL, complexity INTEGER NOT NULL);
CREATE TABLE api_call_log(ts INTEGER, op TEXT, ms INTEGER, status INTEGER, complexity INTEGER, error TEXT);
CREATE TABLE pending_mutations(
  id INTEGER PRIMARY KEY, created_at INTEGER, board_id INTEGER, item_id INTEGER, coalesce_key TEXT,
  kind TEXT, payload TEXT, state TEXT, attempts INTEGER DEFAULT 0, next_attempt_at INTEGER, last_error TEXT);
CREATE TABLE kv(key TEXT PRIMARY KEY, value TEXT);
"#,
    r#"
ALTER TABLE accounts ADD COLUMN utc_offset_minutes INTEGER DEFAULT 0;
"#,
    r#"
CREATE UNIQUE INDEX pending_key ON pending_mutations(coalesce_key);
CREATE INDEX pending_item ON pending_mutations(item_id);
"#,
];

pub fn configure(c: &Connection) -> Result<()> {
    c.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = OFF;
         PRAGMA temp_store = MEMORY; PRAGMA cache_size = -32000;",
    )?;
    Ok(())
}

pub fn configure_reader(c: &Connection) -> Result<()> {
    c.execute_batch("PRAGMA cache_size = -16000; PRAGMA temp_store = MEMORY;")?;
    Ok(())
}

pub fn migrate(c: &Connection) -> Result<()> {
    let version = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(version) {
        c.execute_batch(&format!(
            "BEGIN; {sql}; PRAGMA user_version = {}; COMMIT;",
            i + 1
        ))?;
    }
    Ok(())
}
