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
