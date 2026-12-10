//! Sending queued edits (docs/plan.md, section 3, "Edits").
//!
//! Edits are already applied locally when queued. A flush sends every due edit, one
//! `change_multiple_column_values` per item, up to 20 items per call. When monday
//! accepts, the edit is dropped from the queue. A network or rate-limit failure keeps
//! it and retries with growing waits (up to 5 minutes), including after a relaunch.
//! When monday refuses a call that held several items, each item is sent alone to find
//! the refused one; a refused item has its old values put back and is reported.

use std::{collections::BTreeMap, sync::Arc};

use monday_api::{ApiError, Client, queries};
use serde_json::{Map, Value, json};
use tuesday_core::Id;
use tuesday_store::{PendingEdit, Store};

use crate::SyncError;

const ITEMS_PER_CALL: usize = 20;
const MAX_RETRY_WAIT_MS: i64 = 5 * 60 * 1000;

/// Wait before the debounced send of a fresh edit.
pub const DEBOUNCE_MS: i64 = 400;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct FlushReport {
    pub sent: usize,
    pub retrying: usize,
    /// Refused by monday and undone locally.
    pub rolled_back: Vec<Refused>,
    pub calls: usize,
    /// Items whose values changed locally (redraw them).
    pub items: Vec<Id>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Refused {
    pub item_id: Id,
    pub columns: Vec<String>,
    pub error: String,
}

type ItemEdits = Vec<((Id, Id), Vec<PendingEdit>)>;

pub async fn flush(
    client: &Client,
    store: &Arc<Store>,
    now_ms: i64,
) -> Result<FlushReport, SyncError> {
    let mut report = FlushReport::default();
    let due = store.due_edits(now_ms)?;
    if due.is_empty() {
        return Ok(report);
    }
    let mut by_item: BTreeMap<(Id, Id), Vec<PendingEdit>> = BTreeMap::new();
    for e in due {
        by_item.entry((e.board_id, e.item_id)).or_default().push(e);
    }
    let items: ItemEdits = by_item.into_iter().collect();
    for chunk in items.chunks(ITEMS_PER_CALL) {
        send(client, store, chunk, now_ms, &mut report).await?;
    }
    Ok(report)
}

async fn send(
    client: &Client,
    store: &Arc<Store>,
    chunk: &[((Id, Id), Vec<PendingEdit>)],
    now_ms: i64,
    report: &mut FlushReport,
) -> Result<(), SyncError> {
    let mut vars = Map::new();
    for (i, ((board, item), edits)) in chunk.iter().enumerate() {
        let mut values = Map::new();
        for e in edits {
            let mutation: Value = serde_json::from_str(&e.mutation).unwrap_or(Value::Null);
            values.insert(e.column_id.clone(), mutation);
        }
        vars.insert(format!("b{i}"), json!(board.to_string()));
        vars.insert(format!("i{i}"), json!(item.to_string()));
        vars.insert(format!("v{i}"), json!(Value::Object(values).to_string()));
    }
    let doc = queries::edits_mutation(chunk.len());
    let result = client.query("edits", &doc, Value::Object(vars)).await;
    report.calls += 1;
    match result {
        Ok(_) => {
            for (_, edits) in chunk {
                for e in edits {
                    store.edit_sent(e)?;
                }
                report.sent += edits.len();
            }
        }
        Err(e) if keeps_edits(&e) => {
            for (_, edits) in chunk {
                for pe in edits {
                    let wait = (1000i64 << pe.attempts.clamp(0, 16)).min(MAX_RETRY_WAIT_MS);
                    let wait = match &e {
                        ApiError::RateLimited(d) => wait.max(d.as_millis() as i64),
                        _ => wait,
                    };
                    store.edit_retry(pe, &e.to_string(), now_ms + wait)?;
                }
                report.retrying += edits.len();
            }
        }
        Err(e) if chunk.len() > 1 => {
            // One item spoiled the batch; find which.
            log::warn!("edits refused as a batch ({e}); sending one by one");
            for one in chunk {
                Box::pin(send(
                    client,
                    store,
                    std::slice::from_ref(one),
                    now_ms,
                    report,
                ))
                .await?;
            }
        }
        Err(e) => {
            let ((_, item), edits) = &chunk[0];
            for pe in edits {
                store.edit_rollback(pe)?;
            }
            report.items.push(*item);
            report.rolled_back.push(Refused {
                item_id: *item,
                columns: edits.iter().map(|e| e.column_id.clone()).collect(),
                error: e.to_string(),
            });
        }
    }
    Ok(())
}

/// Failures that say nothing about the edit itself: keep it and try again later.
fn keeps_edits(e: &ApiError) -> bool {
    e.is_transient()
        || matches!(
            e,
            ApiError::Unauthorized
                | ApiError::DailyLimit
                | ApiError::Token(_)
                | ApiError::Decode(_)
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use monday_api::{ScriptedTransport, StaticToken};
    use tuesday_core::{Board, BoardKind, Group, Item};
    use tuesday_store::EditRequest;

    fn store(name: &str) -> Arc<Store> {
        let dir =
            std::env::temp_dir().join(format!("tuesday-outbox-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = Arc::new(Store::open(&dir.join("t.db")).unwrap());
        store
            .save_structure(
                &[],
                &queries::Structure {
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
                        position: 0.0,
                        archived: false,
                    }],
                    columns: vec![],
                },
            )
            .unwrap();
        let items: Vec<Item> = [10, 11]
            .map(|id| Item {
                id,
                board_id: 1,
                group_id: "g".into(),
                parent_item_id: None,
                name: format!("t{id}"),
                order_key: id as f64,
                state: "active".into(),
                created_at: None,
                updated_at: None,
            })
            .to_vec();
        store.save_items(&items, &[]).unwrap();
        for (item, col, v) in [(10, "text", "a"), (10, "text2", "b"), (11, "text", "c")] {
            store
                .queue_edit(
                    &EditRequest {
                        board_id: 1,
                        item_id: item,
                        column_id: col.into(),
                        stored: Some(json!(v).to_string()),
                        mutation: json!(v),
                    },
                    0,
                )
                .unwrap();
        }
        store
    }

    fn client(t: ScriptedTransport, store: &Arc<Store>) -> Client {
        Client::new(
            Arc::new(t),
            Arc::new(StaticToken("t".into())),
            store.clone(),
        )
    }

    const LATER: i64 = i64::MAX / 2;

    #[test]
    fn edits_to_two_items_go_in_one_call() {
        let store = store("batch");
        let c = client(
            ScriptedTransport::new().on(
                "mutation Edits",
                r#"{"data":{"e0":{"id":"10"},"e1":{"id":"11"}}}"#,
            ),
            &store,
        );
        let r = futures::executor::block_on(flush(&c, &store, LATER)).unwrap();
        assert_eq!((r.sent, r.calls), (3, 1));
        assert_eq!(store.pending_edit_count().unwrap(), 0);
    }

    #[test]
    fn network_failures_keep_edits_for_later() {
        let store = store("retry");
        let c = client(ScriptedTransport::new(), &store); // no rules: every request fails
        let r = futures::executor::block_on(flush(&c, &store, LATER)).unwrap();
        assert_eq!(r.retrying, 3);
        assert!(r.rolled_back.is_empty());
        assert_eq!(store.pending_edit_count().unwrap(), 3);
        assert!(
            store.due_edits(LATER).unwrap().is_empty(),
            "waits before retrying"
        );
        assert_eq!(store.due_edits(LATER + 1000).unwrap().len(), 3);
    }

    #[test]
    fn a_refused_item_is_undone_and_the_rest_is_sent() {
        let store = store("refused");
        let refused = r#"{"errors":[{"message":"invalid value","extensions":{"code":"ColumnValueException"}}]}"#;
        let c = client(
            ScriptedTransport::new()
                .on("\"i1\"", refused) // the batch (has a second item)
                .on("\"i0\":\"11\"", refused) // item 11 alone
                .on("mutation Edits", r#"{"data":{"e0":{"id":"10"}}}"#),
            &store,
        );
        let r = futures::executor::block_on(flush(&c, &store, LATER)).unwrap();
        assert_eq!(r.sent, 2);
        assert_eq!(r.rolled_back.len(), 1);
        assert_eq!(r.rolled_back[0].item_id, 11);
        assert_eq!(store.pending_edit_count().unwrap(), 0);
        let cells = store.load_board(1).unwrap().cells;
        assert!(
            !cells.contains_key(&(11, "text".to_string())),
            "old (empty) value is back"
        );
        assert!(cells.contains_key(&(10, "text".to_string())));
    }
}
