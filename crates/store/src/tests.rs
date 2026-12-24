use super::*;
use monday_api::queries::Structure;

fn temp_store(name: &str) -> Store {
    let dir =
        std::env::temp_dir().join(format!("tuesday-store-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    Store::open(&dir.join("t.db")).unwrap()
}

fn structure() -> Structure {
    Structure {
        boards: vec![
            Board {
                id: 1,
                workspace_id: Some(7),
                name: "Main".into(),
                kind: BoardKind::Board,
                items_count: Some(2),
                parent_board_id: None,
                position: 0,
            },
            Board {
                id: 2,
                workspace_id: Some(7),
                name: "Subitems of Main".into(),
                kind: BoardKind::SubItems,
                items_count: Some(1),
                parent_board_id: Some(1),
                position: 1,
            },
        ],
        groups: vec![
            Group {
                board_id: 1,
                id: "b".into(),
                title: "Second".into(),
                color: "#fff".into(),
                position: 2.0,
                archived: false,
            },
            Group {
                board_id: 1,
                id: "a".into(),
                title: "First".into(),
                color: "#000".into(),
                position: 1.0,
                archived: false,
            },
        ],
        columns: vec![Column {
            board_id: 1,
            id: "status".into(),
            title: "Status".into(),
            kind: "status".into(),
            settings: "{}".into(),
            position: 0,
        }],
    }
}

fn item(id: Id, group: &str, parent: Option<Id>, order: f64) -> Item {
    Item {
        id,
        board_id: if parent.is_some() { 2 } else { 1 },
        group_id: group.into(),
        parent_item_id: parent,
        name: format!("Task {id}"),
        order_key: order,
        state: "active".into(),
        created_at: None,
        updated_at: None,
    }
}

#[test]
fn round_trips_a_board_with_subitems() {
    let s = temp_store("roundtrip");
    s.save_structure(
        &[Workspace {
            id: 7,
            name: "WS".into(),
            kind: "open".into(),
        }],
        &structure(),
    )
    .unwrap();
    let cells = vec![RawCell {
        item_id: 10,
        column_id: "status".into(),
        value: Some(r#"{"index":1}"#.into()),
        display_value: None,
    }];
    s.save_items(
        &[
            item(10, "a", None, 0.0),
            item(11, "b", None, 0.0),
            item(12, "topics", Some(10), 0.0),
        ],
        &cells,
    )
    .unwrap();
    let data = s.load_board(1).unwrap();
    assert_eq!(
        data.groups
            .iter()
            .map(|g| g.group.id.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"],
        "groups in monday's order"
    );
    assert_eq!(data.items.len(), 3, "subitems load with their board");
    assert_eq!(
        data.cells[&(10, "status".into())].value.as_deref(),
        Some(r#"{"index":1}"#)
    );
    assert_eq!(
        s.sidebar().unwrap().boards.len(),
        1,
        "subitem boards stay out of the sidebar"
    );
}

#[test]
fn keeps_local_choices_across_structure_syncs() {
    let s = temp_store("local");
    s.save_structure(&[], &structure()).unwrap();
    s.set_group_collapsed(1, "a", true).unwrap();
    s.set_column_width(1, "status", 180.0).unwrap();
    s.save_structure(&[], &structure()).unwrap();
    let data = s.load_board(1).unwrap();
    assert!(
        data.groups
            .iter()
            .find(|g| g.group.id == "a")
            .unwrap()
            .collapsed
            == Some(true)
    );
    assert_eq!(data.columns[0].width, Some(180.0));
}

#[test]
fn removes_items_monday_no_longer_has() {
    let s = temp_store("remove");
    s.save_structure(&[], &structure()).unwrap();
    s.save_items(
        &[
            item(10, "a", None, 0.0),
            item(11, "a", None, 1.0),
            item(12, "topics", Some(11), 0.0),
        ],
        &[],
    )
    .unwrap();
    assert_eq!(s.remove_items_not_in(1, &[10]).unwrap(), 1);
    let ids: Vec<Id> = s
        .load_board(1)
        .unwrap()
        .items
        .iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(ids, [10], "item 11 and its subitem are gone");
}

#[test]
fn search_finds_items_by_name_prefix() {
    let s = temp_store("search");
    s.save_structure(&[], &structure()).unwrap();
    let mut a = item(10, "a", None, 0.0);
    a.name = "Redesign the booking page".into();
    let mut b = item(11, "a", None, 1.0);
    b.name = "Fix payments".into();
    s.save_items(&[a, b], &[]).unwrap();
    assert_eq!(s.search_items("book", 10).unwrap(), [10]);
    assert_eq!(s.search_items("pay", 10).unwrap(), [11]);
    assert!(s.search_items("  ", 10).unwrap().is_empty());
}

#[test]
fn counts_calls_for_the_daily_cap() {
    let s = temp_store("ledger");
    for op in ["me", "boards", "boards"] {
        s.on_call(&CallRecord {
            op,
            ms: 5,
            status: 200,
            complexity: Some(100),
            complexity_left: None,
            error: None,
        });
    }
    assert_eq!(
        s.calls_today().unwrap(),
        CallsToday {
            calls: 3,
            complexity: 300
        }
    );
    assert_eq!(
        s.call_breakdown_today().unwrap()[0],
        ("boards".to_string(), 2, 200, 10)
    );
}

#[test]
fn polling_state_and_partial_structure_saves() {
    let s = temp_store("polling");
    s.save_structure(&[], &structure()).unwrap();
    assert!(
        s.polled_boards().unwrap().is_empty(),
        "nothing downloaded yet"
    );
    s.mark_board_synced(1).unwrap();
    let polled = s.polled_boards().unwrap();
    assert_eq!(polled.len(), 1);
    assert_eq!(polled[0].subitems_board, Some(2));
    assert_eq!(polled[0].cursor, None);
    s.set_activity_cursor(1, 50).unwrap();
    s.set_activity_cursor(1, 40).unwrap();
    assert_eq!(
        s.polled_boards().unwrap()[0].cursor,
        Some(50),
        "never goes back"
    );

    // A group renamed on board 1 only: board 2 and board 1's other data stay.
    let mut one = structure();
    one.boards.truncate(1);
    one.groups.retain(|g| g.id == "a");
    one.groups[0].title = "Renamed".into();
    s.save_boards(&one).unwrap();
    let data = s.load_board(1).unwrap();
    assert_eq!(
        data.groups.len(),
        1,
        "a group missing from the fresh copy is gone"
    );
    assert_eq!(data.groups[0].group.title, "Renamed");
    assert!(s.board(2).unwrap().is_some(), "other boards are kept");
}

#[test]
fn deleted_and_archived_items_leave_the_board() {
    let s = temp_store("item-state");
    s.save_structure(&[], &structure()).unwrap();
    let item = |id, parent: Option<Id>| Item {
        id,
        board_id: if parent.is_some() { 2 } else { 1 },
        group_id: "a".into(),
        parent_item_id: parent,
        name: format!("i{id}"),
        order_key: id as f64,
        state: "active".into(),
        created_at: None,
        updated_at: None,
    };
    s.save_items(&[item(10, None), item(11, None), item(20, Some(10))], &[])
        .unwrap();
    assert_eq!(s.order_keys(&[10, 99]).unwrap().len(), 1);
    assert_eq!(s.next_order_key().unwrap(), 21.0);
    assert_eq!(
        s.set_items_state(&[10], "archived").unwrap(),
        2,
        "with its subitem"
    );
    let ids: Vec<Id> = s
        .load_board(1)
        .unwrap()
        .items
        .iter()
        .map(|i| i.id)
        .collect();
    assert_eq!(ids, [11]);
}

#[test]
fn edits_show_at_once_survive_refetch_and_roll_back() {
    let s = temp_store("outbox");
    s.save_structure(&[], &structure()).unwrap();
    let cell = |v: &str| RawCell {
        item_id: 10,
        column_id: "status".into(),
        value: Some(v.into()),
        display_value: None,
    };
    s.save_items(&[item(10, "a", None, 1.0)], &[cell(r#"{"index":1}"#)])
        .unwrap();
    let value = |s: &Store| {
        s.load_board(1).unwrap().cells[&(10, "status".to_string())]
            .value
            .clone()
    };
    let edit = |v: &str| EditRequest {
        board_id: 1,
        item_id: 10,
        column_id: "status".into(),
        stored: Some(v.into()),
        mutation: serde_json::json!({ "index": 9 }),
    };

    s.queue_edit(&edit(r#"{"index":2}"#), 400).unwrap();
    s.queue_edit(&edit(r#"{"index":3}"#), 400).unwrap();
    assert_eq!(
        value(&s).as_deref(),
        Some(r#"{"index":3}"#),
        "shown at once"
    );
    assert_eq!(
        s.pending_edit_count().unwrap(),
        1,
        "edits of one cell merge"
    );
    assert!(
        s.due_edits(now_ms()).unwrap().is_empty(),
        "waits for the debounce"
    );

    // A poll re-fetches the item before the edit is sent: the edit stays on top.
    s.save_items(&[item(10, "a", None, 1.0)], &[cell(r#"{"index":1}"#)])
        .unwrap();
    assert_eq!(value(&s).as_deref(), Some(r#"{"index":3}"#));

    let due = s.due_edits(now_ms() + 1000).unwrap();
    assert_eq!(due.len(), 1);
    s.edit_rollback(&due[0]).unwrap();
    assert_eq!(
        value(&s).as_deref(),
        Some(r#"{"index":1}"#),
        "the value from before both edits"
    );
    assert_eq!(s.pending_edit_count().unwrap(), 0);
}

#[test]
fn renames_and_sent_edits() {
    let s = temp_store("rename");
    s.save_structure(&[], &structure()).unwrap();
    s.save_items(&[item(10, "a", None, 1.0)], &[]).unwrap();
    s.queue_edit(
        &EditRequest {
            board_id: 1,
            item_id: 10,
            column_id: "name".into(),
            stored: Some(serde_json::json!("Renamed").to_string()),
            mutation: serde_json::json!("Renamed"),
        },
        0,
    )
    .unwrap();
    assert_eq!(s.load_board(1).unwrap().items[0].name, "Renamed");
    assert_eq!(s.search_items("renamed", 5).unwrap(), [10]);
    let due = s.due_edits(now_ms() + 1).unwrap();
    s.edit_sent(&due[0]).unwrap();
    assert_eq!(s.pending_edit_count().unwrap(), 0);
}

#[test]
fn comments_are_threaded_newest_first() {
    let s = temp_store("updates");
    let u = |id, parent: Option<Id>, at: &str| Update {
        id,
        item_id: 10,
        parent_id: parent,
        creator_id: Some(7),
        body_html: format!("<p>{id}</p>"),
        body_text: id.to_string(),
        created_at: Some(at.into()),
        edited_at: None,
    };
    s.save_updates(
        &[10],
        &[
            u(1, None, "2026-12-01"),
            u(2, None, "2026-12-05"),
            u(3, Some(1), "2026-12-03"),
            u(4, Some(1), "2026-12-02"),
        ],
    )
    .unwrap();
    let ids: Vec<Id> = s.updates(10).unwrap().iter().map(|u| u.id).collect();
    assert_eq!(ids, [2, 1, 4, 3]);
    s.save_updates(&[10], &[u(5, None, "2026-12-06")]).unwrap();
    assert_eq!(s.updates(10).unwrap().len(), 1, "a fresh fetch replaces");
}

#[test]
fn moving_and_placeholders() {
    let s = temp_store("actions");
    s.save_structure(&[], &structure()).unwrap();
    s.save_items(&[item(10, "a", None, 5.0), item(11, "b", None, 3.0)], &[])
        .unwrap();
    assert_eq!(s.set_item_group(10, "b").unwrap().as_deref(), Some("a"));
    let d = s.load_board(1).unwrap();
    let moved = d.items.iter().find(|i| i.id == 10).unwrap();
    assert_eq!(
        (moved.group_id.as_str(), moved.order_key),
        ("b", 2.0),
        "on top of its new group"
    );
    assert_eq!(s.top_order_key(1, "b").unwrap(), 1.0);
    s.forget_item(11).unwrap();
    assert_eq!(s.load_board(1).unwrap().items.len(), 1);
}

#[test]
fn first_screen_then_streamed_cells() {
    let s = temp_store("head");
    s.save_structure(&[], &structure()).unwrap();
    let items: Vec<Item> = (0..5)
        .map(|i| item(10 + i, "a", None, i as f64))
        .chain([item(20, "b", None, 0.0), item(21, "b", None, 1.0)])
        .collect();
    let cells: Vec<RawCell> = items
        .iter()
        .map(|i| RawCell {
            item_id: i.id,
            column_id: "status".into(),
            value: Some(format!("{{\"index\":{}}}", i.id)),
            display_value: None,
        })
        .collect();
    s.save_items(&items, &cells).unwrap();

    let head = s.load_board_shape(1, Some(3)).unwrap();
    assert!(head.partial && head.cells.is_empty());
    let ids: Vec<Id> = head.items.iter().map(|i| i.id).collect();
    assert_eq!(
        ids,
        vec![10, 11, 12, 20],
        "first 3 of group a, then one to show b isn't empty"
    );

    let mut seen = vec![];
    s.for_each_cell(1, Some(&ids), &mut |item, col, v, _| {
        seen.push((item, col.to_string(), v.map(str::to_string)))
    })
    .unwrap();
    seen.sort();
    assert_eq!(seen.len(), 4);
    assert_eq!(
        seen[0],
        (10, "status".into(), Some("{\"index\":10}".into()))
    );

    let full = s.load_board(1).unwrap();
    assert!(!full.partial);
    assert_eq!((full.items.len(), full.cells.len()), (7, 7));
}

#[test]
fn place_item_before_another_and_undo() {
    let s = temp_store("place");
    s.save_structure(
        &[Workspace {
            id: 7,
            name: "WS".into(),
            kind: "open".into(),
        }],
        &structure(),
    )
    .unwrap();
    s.save_items(
        &[
            item(1, "a", None, 1.0),
            item(2, "a", None, 2.0),
            item(3, "a", None, 3.0),
            item(4, "b", None, 1.0),
        ],
        &[],
    )
    .unwrap();
    let order = |s: &Store, g: &str| -> Vec<Id> {
        let mut v: Vec<(f64, Id)> = s
            .load_board(1)
            .unwrap()
            .items
            .iter()
            .filter(|it| it.group_id == g)
            .map(|it| (it.order_key, it.id))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().map(|(_, id)| id).collect()
    };
    // 3 goes above 2, in the same group.
    let was = s.place_item_before(3, 2).unwrap().unwrap();
    assert_eq!(order(&s, "a"), [1, 3, 2]);
    // 4 moves from group b to the top of group a.
    s.place_item_before(4, 1).unwrap();
    assert_eq!(order(&s, "a"), [4, 1, 3, 2]);
    assert!(order(&s, "b").is_empty());
    // Undo the first move.
    s.set_item_place(3, &was.0, was.1).unwrap();
    assert_eq!(order(&s, "a"), [4, 1, 2, 3]);
}

#[test]
fn task_index_puts_subtasks_on_their_parents_board_and_group() {
    let s = temp_store("task_index");
    s.save_structure(&[], &structure()).unwrap();
    s.save_items(
        &[
            item(10, "a", None, 0.0),
            item(11, "b", None, 1.0),
            item(12, "topics", Some(10), 0.0),
        ],
        &[],
    )
    .unwrap();
    let index = s.task_index().unwrap();
    let sub = index.iter().find(|t| t.id == 12).unwrap();
    assert_eq!(sub.board_id, 1, "a subtask shows on its parent's board");
    assert_eq!(sub.parent_id, Some(10));
    let parent = index.iter().find(|t| t.id == 10).unwrap();
    assert_eq!(sub.group, parent.group, "and in its parent's group");
    assert_eq!(parent.parent_id, None);
    assert_eq!(index.len(), 3);
}
