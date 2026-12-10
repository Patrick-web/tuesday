//! Downloading a whole board, fast (target: tasks on screen in under 5 s for 1,671 tasks).
//!
//! 1. First pages of IDs, about six groups per call, all calls in parallel. (One call for
//!    all 28 groups takes 4.1 s because monday works through groups one by one; one call
//!    per group spends 28 of the 1,000 daily calls.) Groups over 500 items page on.
//! 2. IDs are pooled across groups and sent on in 100s to detail requests (up to 17 in
//!    flight), without subitems, so the board's tasks are ready as early as possible.
//!    Each batch is saved as it lands.
//! 3. Subitems follow, packed about 250 per request using the subitem IDs that step 2
//!    returned in the subitems column.
//!
//! Measured on the client board (1,671 tasks, 4,340 subitems): docs/perf-m1.md.

use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use futures::{SinkExt, StreamExt, TryStreamExt, channel::mpsc, stream};
use monday_api::{Client, queries};
use parking_lot::Mutex;
use tuesday_core::Id;
use tuesday_store::Store;

use crate::SyncError;

pub const DETAIL_CHUNK: usize = 100;
pub const DETAILS_IN_FLIGHT: usize = 17;
/// Subitems per request; parents are packed until their subitems reach this.
pub const SUBITEMS_PER_CALL: usize = 250;
/// Groups per ID request.
pub const GROUPS_PER_CALL: usize = 6;

#[derive(Debug, Clone, Default)]
pub struct FirstSyncReport {
    pub items: usize,
    pub subitems: usize,
    pub calls: usize,
    pub removed: usize,
    /// When every task (not subitem) was saved.
    pub tasks_ready: Duration,
    pub elapsed: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    /// Top-level tasks saved so far.
    Tasks(usize),
    /// All tasks saved; subitems are downloading.
    TasksDone(usize),
    Subitems(usize),
}

/// Download every item of `board`, then its subitems. `on_progress` runs after each
/// saved batch (on the calling task's thread).
pub async fn first_sync_board(
    client: &Client,
    store: &Arc<Store>,
    board: Id,
    on_progress: impl Fn(Progress) + Send + Sync,
) -> Result<FirstSyncReport, SyncError> {
    let started = Instant::now();
    // Changes made while downloading are picked up by the first poll.
    let started_ticks = crate::poll::now_ticks();
    let calls = Arc::new(Mutex::new(0usize));
    let order: Arc<Mutex<HashMap<Id, f64>>> = Default::default();
    let subitem_ids: Arc<Mutex<HashMap<Id, usize>>> = Default::default();
    let on_progress = Arc::new(on_progress);

    // ---- 1 + 2: IDs, piped into detail requests ------------------------------------------
    let (tx, rx) = mpsc::channel::<Vec<Id>>(64);
    let groups: Vec<String> = store
        .groups(board)?
        .into_iter()
        .map(|g| g.group.id)
        .collect();
    let pool = Arc::new(Mutex::new(Vec::<Id>::new()));
    let producer = {
        let (calls, order, pool) = (calls.clone(), order.clone(), pool.clone());
        async move {
            // Pool IDs across groups; send full chunks of 100 as soon as they fill.
            let forward = |ids: &[Id], position: &mut usize| {
                let mut ready = Vec::new();
                {
                    let mut order = order.lock();
                    for id in ids {
                        order.insert(*id, *position as f64);
                        *position += 1;
                    }
                    let mut pool = pool.lock();
                    pool.extend_from_slice(ids);
                    while pool.len() >= DETAIL_CHUNK {
                        ready.push(pool.drain(..DETAIL_CHUNK).collect::<Vec<_>>());
                    }
                }
                ready
            };
            let batches: Vec<Vec<String>> = groups
                .chunks(GROUPS_PER_CALL)
                .map(<[String]>::to_vec)
                .collect();
            stream::iter(batches)
                .map(Ok::<_, SyncError>)
                .try_for_each_concurrent(None, |batch| {
                    let (calls, mut tx) = (calls.clone(), tx.clone());
                    let forward = &forward;
                    async move {
                        let first = queries::board_item_ids(client, board, &batch).await?;
                        *calls.lock() += 1;
                        let mut chains = Vec::new();
                        for (_group, ids, cursor) in first {
                            let mut position = 0;
                            for chunk in forward(&ids, &mut position) {
                                let _ = tx.send(chunk).await;
                            }
                            if let Some(cursor) = cursor {
                                chains.push((cursor, position));
                            }
                        }
                        // Groups with more than 500 items: follow each cursor.
                        for (cursor, mut position) in chains {
                            let mut cursor = Some(cursor);
                            while let Some(c) = cursor.take() {
                                let (ids, next) = queries::next_item_ids(client, &c).await?;
                                *calls.lock() += 1;
                                for chunk in forward(&ids, &mut position) {
                                    let _ = tx.send(chunk).await;
                                }
                                cursor = next;
                            }
                        }
                        Ok(())
                    }
                })
                .await?;
            let rest: Vec<Id> = std::mem::take(&mut *pool.lock());
            let mut tx = tx;
            for chunk in rest.chunks(DETAIL_CHUNK) {
                let _ = tx.send(chunk.to_vec()).await;
            }
            drop(tx);
            Ok::<_, SyncError>(())
        }
    };

    let saved = Arc::new(Mutex::new(0usize));
    let consumer = {
        let (calls, order, saved, subitem_ids, on_progress) = (
            calls.clone(),
            order.clone(),
            saved.clone(),
            subitem_ids.clone(),
            on_progress.clone(),
        );
        rx.map(move |chunk| {
            let order = order.clone();
            async move {
                queries::item_details(client, &chunk, |id| {
                    order.lock().get(&id).copied().unwrap_or(0.0)
                })
                .await
            }
        })
        .buffer_unordered(DETAILS_IN_FLIGHT)
        .map(Ok::<_, SyncError>)
        .try_for_each(move |batch| {
            let (calls, saved, store, subitem_ids, on_progress) = (
                calls.clone(),
                saved.clone(),
                store.clone(),
                subitem_ids.clone(),
                on_progress.clone(),
            );
            async move {
                let batch = batch?;
                *calls.lock() += 1;
                store.save_items(&batch.items, &batch.cells)?;
                {
                    let mut subs = subitem_ids.lock();
                    for cell in &batch.cells {
                        if let Some(n) = subitem_count(cell.value.as_deref()) {
                            subs.insert(cell.item_id, n);
                        }
                    }
                }
                let total = {
                    let mut s = saved.lock();
                    *s += batch.items.len();
                    *s
                };
                on_progress(Progress::Tasks(total));
                Ok(())
            }
        })
    };

    let (produced, consumed) = futures::join!(producer, consumer);
    produced?;
    consumed?;
    let items = *saved.lock();
    let tasks_ready = started.elapsed();
    on_progress(Progress::TasksDone(items));

    // ---- 3: subitems, packed ---------------------------------------------------------------
    let parents = pack_parents(&subitem_ids.lock(), SUBITEMS_PER_CALL);
    let sub_saved = Arc::new(Mutex::new(0usize));
    stream::iter(parents)
        .map(|pack| async move { queries::subitems(client, &pack).await })
        .buffer_unordered(DETAILS_IN_FLIGHT)
        .map(Ok::<_, SyncError>)
        .try_for_each(|batch| {
            let (calls, sub_saved, store, on_progress) = (
                calls.clone(),
                sub_saved.clone(),
                store.clone(),
                on_progress.clone(),
            );
            async move {
                let batch = batch?;
                *calls.lock() += 1;
                store.save_items(&batch.items, &batch.cells)?;
                let total = {
                    let mut s = sub_saved.lock();
                    *s += batch.items.len();
                    *s
                };
                on_progress(Progress::Subitems(total));
                Ok(())
            }
        })
        .await?;

    let keep: Vec<Id> = order.lock().keys().copied().collect();
    let removed = store.remove_items_not_in(board, &keep)?;
    store.mark_board_synced(board)?;
    store.set_activity_cursor(board, started_ticks)?;
    let subitems = *sub_saved.lock();
    let calls = *calls.lock();
    Ok(FirstSyncReport {
        items,
        subitems,
        calls,
        removed,
        tasks_ready,
        elapsed: started.elapsed(),
    })
}

/// The number of subitems recorded in a subitems-column value (`{"subitems_ids":[…]}`).
pub fn subitem_count(value: Option<&str>) -> Option<usize> {
    let v: serde_json::Value = serde_json::from_str(value?).ok()?;
    v["subitems_ids"]
        .as_array()
        .map(Vec::len)
        .filter(|n| *n > 0)
}

/// Group parents so each request carries about `per_call` subitems (and at most 100 parents).
fn pack_parents(counts: &HashMap<Id, usize>, per_call: usize) -> Vec<Vec<Id>> {
    let mut parents: Vec<(Id, usize)> = counts.iter().map(|(k, v)| (*k, *v)).collect();
    parents.sort_by_key(|(id, n)| (std::cmp::Reverse(*n), *id));
    let mut packs: Vec<(Vec<Id>, usize)> = Vec::new();
    for (id, n) in parents {
        match packs
            .iter_mut()
            .find(|(p, total)| total + n <= per_call && p.len() < 100)
        {
            Some((p, total)) => {
                p.push(id);
                *total += n;
            }
            None => packs.push((vec![id], n)),
        }
    }
    packs.into_iter().map(|(p, _)| p).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use monday_api::{ScriptedTransport, StaticToken};
    use tuesday_core::{Board, BoardKind, Group};

    fn store(name: &str) -> Arc<Store> {
        let dir =
            std::env::temp_dir().join(format!("tuesday-sync-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let s = Store::open(&dir.join("t.db")).unwrap();
        let structure = queries::Structure {
            boards: vec![Board {
                id: 1,
                workspace_id: None,
                name: "B".into(),
                kind: BoardKind::Board,
                items_count: None,
                parent_board_id: None,
                position: 0,
            }],
            groups: ["a", "b"]
                .iter()
                .enumerate()
                .map(|(i, g)| Group {
                    board_id: 1,
                    id: g.to_string(),
                    title: g.to_string(),
                    color: String::new(),
                    position: i as f64,
                    archived: false,
                })
                .collect(),
            columns: vec![],
        };
        s.save_structure(&[], &structure).unwrap();
        Arc::new(s)
    }

    fn ids_json(ids: std::ops::Range<u64>) -> String {
        ids.map(|i| format!(r#"{{"id":"{i}"}}"#))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn inner(json: String) -> String {
        let start = json.find('[').unwrap() + 1;
        json[start..json.rfind(']').unwrap()].to_string()
    }

    fn items_json(ids: std::ops::Range<u64>, group: &str, with_subs: bool) -> String {
        let items: Vec<String> = ids
            .map(|id| {
                let subs = if with_subs && id == 1000 { r#",{"id":"subitems","value":null,"subitems_ids":["5000","5001"]}"# } else { "" };
                format!(r#"{{"id":"{id}","name":"Task {id}","state":"active","board":{{"id":"1"}},"group":{{"id":"{group}"}},"column_values":[{{"id":"text","value":"\"x\""}}{subs}]}}"#)
            })
            .collect();
        format!(r#"{{"data":{{"items":[{}]}}}}"#, items.join(","))
    }

    #[test]
    fn syncs_tasks_then_subitems_with_few_calls() {
        // Group a: 150 items over two pages; group b: 1 item. Task 1000 has 2 subitems.
        let first = format!(
            r#"{{"data":{{"boards":[{{"groups":[
                {{"id":"a","items_page":{{"cursor":"c1","items":[{}]}}}},
                {{"id":"b","items_page":{{"cursor":null,"items":[{}]}}}}]}}]}}}}"#,
            ids_json(1000..1100),
            ids_json(2000..2001)
        );
        let next = format!(
            r#"{{"data":{{"next_items_page":{{"cursor":null,"items":[{}]}}}}}}"#,
            ids_json(1100..1150)
        );
        let subs = r#"{"data":{"items":[{"id":"1000","subitems":[
            {"id":"5000","name":"Sub 1","state":"active","board":{"id":"2"},"group":{"id":"topics"},"column_values":[]},
            {"id":"5001","name":"Sub 2","state":"active","board":{"id":"2"},"group":{"id":"topics"},"column_values":[]}]}]}}"#;
        let t = Arc::new(
            ScriptedTransport::new()
                .on("BoardItemIds", first)
                .on("NextItemIds", next)
                .on("query Subitems", subs)
                .on("\"1000\"", items_json(1000..1100, "a", true))
                .on(
                    "\"2000\"",
                    format!(
                        r#"{{"data":{{"items":[{},{}]}}}}"#,
                        inner(items_json(2000..2001, "b", false)),
                        inner(items_json(1100..1150, "a", false))
                    ),
                ),
        );
        let client = Client::new(t.clone(), Arc::new(StaticToken("t".into())), Arc::new(()));
        let store = store("sync");
        let seen = Mutex::new(Vec::new());
        let report = futures::executor::block_on(first_sync_board(&client, &store, 1, |p| {
            seen.lock().push(p)
        }))
        .unwrap();
        assert_eq!((report.items, report.subitems), (151, 2));
        assert_eq!(
            report.calls, 5,
            "1 ID call + 1 next page + 2 pooled detail chunks + 1 subitem pack"
        );
        assert!(seen.lock().contains(&Progress::TasksDone(151)));
        let data = store.load_board(1).unwrap();
        assert_eq!(data.items.len(), 153);
        assert_eq!(
            data.items.iter().find(|i| i.id == 1100).unwrap().order_key,
            100.0,
            "positions continue across pages"
        );
        assert_eq!(
            data.items
                .iter()
                .find(|i| i.id == 5001)
                .unwrap()
                .parent_item_id,
            Some(1000)
        );
    }

    #[test]
    fn packs_parents_by_subitem_count() {
        let counts: HashMap<Id, usize> = [(1, 200), (2, 100), (3, 40), (4, 10), (5, 250)].into();
        let packs = pack_parents(&counts, 250);
        assert!(
            packs
                .iter()
                .all(|p| p.iter().map(|id| counts[id]).sum::<usize>() <= 250)
        );
        assert_eq!(packs.iter().map(Vec::len).sum::<usize>(), 5);
        assert_eq!(packs.len(), 3);
    }
}
