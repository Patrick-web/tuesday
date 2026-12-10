//! Keeping downloaded boards current from monday's activity log (docs/plan.md, section 3).
//!
//! One call reads the log of every downloaded board (and its subitems board) since the
//! last poll, less a 120 s overlap for events that arrive late. Events already seen are
//! skipped by ID. Deleted and archived tasks are removed locally; every other task
//! change is fetched again by ID, 100 per call. Group and column changes fetch that
//! board's structure again. A board whose log overflowed, or that was last read over a
//! week ago, is downloaded again in full.
//!
//! A quiet poll costs 1 call; a poll with changes usually 2.

use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use monday_api::{
    Client,
    queries::{self, ActivityEvent},
};
use parking_lot::Mutex;
use serde_json::Value;
use tuesday_core::Id;
use tuesday_store::Store;

use crate::{SyncError, first_sync::first_sync_board};

/// Ticks (100 ns) per second, monday's activity timestamp unit.
pub const TICKS: i64 = 10_000_000;
/// Re-read this much of the log each poll, for events that arrive late.
const OVERLAP_SECS: i64 = 120;
/// Logs older than this are not trusted to be complete: download the board again.
const STALE_SECS: i64 = 7 * 24 * 3600;
const REFETCH_CHUNK: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Fetch this task (or subitem) again.
    Refetch(Id),
    /// Hide it locally: `deleted` or `archived`.
    Remove(Id, &'static str),
    /// Groups or columns of this board changed.
    Structure(Id),
}

/// What one activity event means for the local copy.
pub fn effects(e: &ActivityEvent) -> Vec<Effect> {
    let d = &e.data;
    let mut items: Vec<Id> = [&d["pulse_id"], &d["pulse"]["id"], &d["item_id"]]
        .into_iter()
        .filter_map(id_of)
        .collect();
    items.extend(
        d["pulse_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(id_of),
    );
    items.sort_unstable();
    items.dedup();
    let ev = e.event.as_str();

    if items.is_empty() {
        let structural = e.entity == "board" || ev.contains("group") || ev.contains("column");
        return if structural {
            vec![Effect::Structure(e.board_id)]
        } else {
            vec![]
        };
    }
    let removal = if ev.contains("delete") {
        Some("deleted")
    } else if ev.contains("archive") {
        Some("archived")
    } else {
        None
    };
    let mut out: Vec<Effect> = items
        .iter()
        .map(|&id| match removal {
            Some(state) => Effect::Remove(id, state),
            None => Effect::Refetch(id),
        })
        .collect();
    // A subitem added, moved or removed changes its parent's subitem count.
    if let Some(parent) = id_of(&d["parent_item_id"])
        && (removal.is_some() || ev.contains("create") || ev.contains("move"))
    {
        out.push(Effect::Refetch(parent));
    }
    out
}

fn id_of(v: &Value) -> Option<Id> {
    match v {
        Value::Number(n) => n.as_u64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct PollReport {
    pub events: usize,
    pub refetched: usize,
    pub removed: usize,
    pub structure: Vec<Id>,
    pub resynced: Vec<Id>,
    /// Main boards whose tasks or structure changed (redraw these).
    pub touched: BTreeSet<Id>,
    pub calls: usize,
}

/// Polls the activity log. Cheap to clone; clones share the seen-event set.
#[derive(Clone, Default)]
pub struct Poller {
    /// Event ID → its ticks, pruned once older than the overlap window.
    seen: Arc<Mutex<HashMap<String, i64>>>,
}

impl Poller {
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn poll(&self, client: &Client, store: &Arc<Store>) -> Result<PollReport, SyncError> {
        self.poll_at(client, store, now_ticks()).await
    }

    /// `now` is injectable so tests control time.
    pub async fn poll_at(
        &self,
        client: &Client,
        store: &Arc<Store>,
        now: i64,
    ) -> Result<PollReport, SyncError> {
        let mut report = PollReport::default();
        let boards = store.polled_boards()?;
        if boards.is_empty() {
            return Ok(report);
        }
        // Each subitems board reports to its main board.
        let mut main_of: HashMap<Id, Id> = HashMap::new();
        let mut stale = vec![];
        let mut from = i64::MAX;
        for b in &boards {
            let cursor = b.cursor.unwrap_or(b.synced_at * TICKS);
            if now - cursor > STALE_SECS * TICKS {
                stale.push(b.id);
                continue;
            }
            from = from.min(cursor);
            main_of.insert(b.id, b.id);
            if let Some(s) = b.subitems_board {
                main_of.insert(s, b.id);
            }
        }
        for board in stale {
            self.resync(client, store, board, &mut report).await?;
        }
        if main_of.is_empty() {
            return Ok(report);
        }

        let ids: Vec<Id> = main_of.keys().copied().collect();
        let from = from - OVERLAP_SECS * TICKS;
        let (events, overflowed) = queries::activity(client, &ids, &iso(from)).await?;
        report.calls += 1;

        let fresh: Vec<&ActivityEvent> = {
            let mut seen = self.seen.lock();
            events
                .iter()
                .filter(|e| seen.insert(e.id.clone(), e.ticks).is_none())
                .collect()
        };
        report.events = fresh.len();

        let mut refetch: Vec<Id> = vec![];
        let mut removals: HashMap<&'static str, Vec<Id>> = HashMap::new();
        let mut structure: BTreeSet<Id> = BTreeSet::new();
        for e in &fresh {
            let main = main_of.get(&e.board_id).copied().unwrap_or(e.board_id);
            report.touched.insert(main);
            for effect in effects(e) {
                match effect {
                    Effect::Refetch(id) => refetch.push(id),
                    Effect::Remove(id, state) => removals.entry(state).or_default().push(id),
                    Effect::Structure(b) => {
                        structure.insert(b);
                    }
                }
            }
        }

        if !structure.is_empty() {
            let ids: Vec<Id> = structure.iter().copied().collect();
            let s = queries::boards_by_id(client, &ids).await?;
            report.calls += 1;
            store.save_boards(&s)?;
            report.structure = ids;
        }

        let removed: HashSet<Id> = removals.values().flatten().copied().collect();
        for (state, ids) in &removals {
            store.set_items_state(ids, state)?;
        }
        report.removed = removed.len();

        refetch.retain(|id| !removed.contains(id));
        refetch.sort_unstable();
        refetch.dedup();
        if !refetch.is_empty() {
            let order = store.order_keys(&refetch)?;
            let mut next = store.next_order_key()?;
            let mut order_of: HashMap<Id, f64> = HashMap::new();
            for id in &refetch {
                order_of.insert(
                    *id,
                    order.get(id).copied().unwrap_or_else(|| {
                        next += 1.0;
                        next
                    }),
                );
            }
            for chunk in refetch.chunks(REFETCH_CHUNK) {
                let batch = queries::item_details(client, chunk, |id| {
                    order_of.get(&id).copied().unwrap_or(0.0)
                })
                .await?;
                report.calls += 1;
                // Asked for but not returned: deleted, or moved where we can't see it.
                let got: HashSet<Id> = batch.items.iter().map(|i| i.id).collect();
                let gone: Vec<Id> = chunk
                    .iter()
                    .copied()
                    .filter(|id| !got.contains(id))
                    .collect();
                store.save_items(&batch.items, &batch.cells)?;
                if !gone.is_empty() {
                    store.set_items_state(&gone, "deleted")?;
                    report.removed += gone.len();
                }
                report.refetched += batch.items.len();
            }
        }

        for board in overflowed {
            let main = main_of.get(&board).copied().unwrap_or(board);
            if !report.resynced.contains(&main) {
                self.resync(client, store, main, &mut report).await?;
            }
        }

        // Next time, read from the newest event seen, or from shortly before this poll
        // (allowing for clock difference with monday) when nothing happened.
        let newest = events.iter().map(|e| e.ticks).max().unwrap_or(0);
        let cursor = newest.max(now - 60 * TICKS);
        for b in &boards {
            store.set_activity_cursor(b.id, cursor)?;
        }
        let keep_after = from - 600 * TICKS;
        self.seen.lock().retain(|_, t| *t >= keep_after);
        Ok(report)
    }

    async fn resync(
        &self,
        client: &Client,
        store: &Arc<Store>,
        board: Id,
        report: &mut PollReport,
    ) -> Result<(), SyncError> {
        log::info!("downloading board {board} again: its activity log is incomplete");
        let r = first_sync_board(client, store, board, |_| {}).await?;
        report.calls += r.calls;
        report.resynced.push(board);
        report.touched.insert(board);
        Ok(())
    }
}

pub fn now_ticks() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64 / 100)
        .unwrap_or(0)
}

/// Ticks → `2026-12-10T05:38:35Z`.
pub fn iso(ticks: i64) -> String {
    chrono::DateTime::from_timestamp(ticks.div_euclid(TICKS), 0)
        .unwrap_or_default()
        .format("%Y-%m-%dT%H:%M:%SZ")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use monday_api::{ScriptedTransport, StaticToken};
    use serde_json::json;
    use tuesday_core::{Board, BoardKind, Group, Item};

    fn event(event: &str, entity: &str, data: Value) -> ActivityEvent {
        ActivityEvent {
            id: format!("{event}-{data}"),
            board_id: 1,
            event: event.into(),
            entity: entity.into(),
            ticks: 0,
            data,
        }
    }

    #[test]
    fn events_map_to_local_changes() {
        use Effect::*;
        let e = |ev, entity, data| effects(&event(ev, entity, data));
        assert_eq!(
            e("update_column_value", "pulse", json!({"pulse_id": 5})),
            [Refetch(5)]
        );
        assert_eq!(
            e(
                "batch_change_pulses_column_value",
                "pulse",
                json!({"pulse_ids": [5, 6]})
            ),
            [Refetch(5), Refetch(6)]
        );
        assert_eq!(
            e(
                "move_pulse_from_group",
                "pulse",
                json!({"pulse": {"id": 7}})
            ),
            [Refetch(7)]
        );
        assert_eq!(
            e("delete_pulse", "pulse", json!({"pulse_id": 5})),
            [Remove(5, "deleted")]
        );
        assert_eq!(
            e(
                "archive_pulse",
                "pulse",
                json!({"pulse_id": 9, "parent_item_id": 5})
            ),
            [Remove(9, "archived"), Refetch(5)],
            "a removed subitem refreshes its parent's count"
        );
        assert_eq!(
            e("create_group", "board", json!({"group_id": "g"})),
            [Structure(1)]
        );
        assert_eq!(
            e("update_column_settings", "pulse", json!({})),
            [Structure(1)]
        );
        assert!(e("create_update", "update", json!({})).is_empty());
    }

    /// Every event recorded from the real board maps to something sensible. Skipped when
    /// the private fixtures are not present (they are never committed).
    #[test]
    fn recorded_day_of_activity() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../research/fixtures/activity-24h.json"
        );
        let Ok(text) = std::fs::read_to_string(path) else {
            eprintln!("skipped: {path} not present");
            return;
        };
        let mut data = serde_json::from_str::<Value>(&text).unwrap()["data"].take();
        data["boards"][0]["id"] = json!("1234567890"); // not asked for when recorded
        let (events, full) = queries::parse_activity(&data);
        assert_eq!(events.len(), 131);
        assert!(full.is_empty());
        let all: Vec<Effect> = events.iter().flat_map(effects).collect();
        let refetch: HashSet<_> = all
            .iter()
            .filter_map(|e| match e {
                Effect::Refetch(id) => Some(*id),
                _ => None,
            })
            .collect();
        assert!(!refetch.is_empty());
        assert!(
            refetch.len() <= REFETCH_CHUNK,
            "a whole day of changes re-fetches in one call ({} tasks)",
            refetch.len()
        );
        assert!(!all.iter().any(|e| matches!(e, Effect::Structure(_))));
    }

    fn store(name: &str) -> Arc<Store> {
        let dir = std::env::temp_dir().join(format!("tuesday-poll-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Arc::new(Store::open(&dir.join("t.db")).unwrap());
        let s = queries::Structure {
            boards: vec![Board {
                id: 1,
                workspace_id: None,
                name: "B".into(),
                kind: BoardKind::Board,
                items_count: None,
                parent_board_id: None,
                position: 0,
            }],
            groups: vec![Group {
                board_id: 1,
                id: "g".into(),
                title: "G".into(),
                color: "#fff".into(),
                position: 1.0,
                archived: false,
            }],
            columns: vec![],
        };
        store.save_structure(&[], &s).unwrap();
        let item = |id| Item {
            id,
            board_id: 1,
            group_id: "g".into(),
            parent_item_id: None,
            name: format!("old {id}"),
            order_key: id as f64,
            state: "active".into(),
            created_at: None,
            updated_at: None,
        };
        store.save_items(&[item(5), item(6)], &[]).unwrap();
        store.mark_board_synced(1).unwrap();
        store
    }

    const NOW: i64 = 1_796_889_132 * TICKS;

    fn log(events: Value) -> String {
        json!({"data": {"boards": [{"id": "1", "activity_logs": events}]}}).to_string()
    }

    fn activity(id: &str, event: &str, data: Value) -> Value {
        json!({"id": id, "event": event, "entity": "pulse", "created_at": (NOW - TICKS).to_string(), "data": data.to_string()})
    }

    #[test]
    fn a_poll_applies_changes_and_skips_events_already_seen() {
        let store = store("apply");
        store.set_activity_cursor(1, NOW - 30 * TICKS).unwrap();
        let events = log(json!([
            activity("e1", "update_name", json!({"pulse_id": 5})),
            activity("e2", "delete_pulse", json!({"pulse_id": 6})),
        ]));
        let details = r#"{"data":{"items":[{"id":"5","name":"new name","state":"active","board":{"id":"1"},"group":{"id":"g"},"parent_item":null,"column_values":[]}]}}"#;
        let transport = ScriptedTransport::new()
            .on("query Activity", events)
            .on("ItemDetails", details);
        let client = Client::new(
            Arc::new(transport),
            Arc::new(StaticToken("t".into())),
            store.clone(),
        );
        let poller = Poller::new();

        let before = store.calls_today().unwrap().calls;
        let r = futures::executor::block_on(poller.poll_at(&client, &store, NOW)).unwrap();
        assert_eq!((r.events, r.refetched, r.removed, r.calls), (2, 1, 1, 2));
        assert_eq!(r.touched, BTreeSet::from([1]));
        assert_eq!(
            store.calls_today().unwrap().calls - before,
            r.calls as u64,
            "the call ledger matches requests sent"
        );
        let names: Vec<String> = store
            .load_board(1)
            .unwrap()
            .items
            .into_iter()
            .map(|i| i.name)
            .collect();
        assert_eq!(names, ["new name"]);

        // Same events again (the overlap window): nothing to do, 1 call.
        let r =
            futures::executor::block_on(poller.poll_at(&client, &store, NOW + 20 * TICKS)).unwrap();
        assert_eq!((r.events, r.calls), (0, 1));
        assert!(store.polled_boards().unwrap()[0].cursor.unwrap() >= NOW - TICKS);
    }
}
