//! The GraphQL Tuesday sends. Each one selects `complexity { query after }` so the
//! call ledger can record its cost. Never ask for column `text`: monday formats it on
//! the server, which makes syncs 2.5× slower (docs/api-findings-2026-12-10.md).
//! `tests/schema.rs` checks every query against the recorded schema.

use serde_json::{Value, json};
use tuesday_core::{
    Account, Board, BoardKind, Column, Group, Id, Item, RawCell, Team, User, Workspace, parse_id,
};

use crate::{ApiError, Client};

pub const ME: &str = "query Me { me { id name utc_hours_diff account { id name slug tier } } complexity { query after } }";

pub const WORKSPACES: &str =
    "query Workspaces { workspaces(limit: 100) { id name kind } complexity { query after } }";

pub const BOARDS_PAGE: &str = "query BoardsPage($page: Int!) { boards(limit: 50, page: $page, state: active, order_by: used_at) { id name type workspace_id items_count groups { id title color position archived } columns { id title type settings_str } } complexity { query after } }";

/// The same fields for chosen boards, after their groups or columns changed.
pub const BOARDS_BY_ID: &str = "query BoardsById($ids: [ID!]) { boards(ids: $ids) { id name type workspace_id items_count groups { id title color position archived } columns { id title type settings_str } } complexity { query after } }";

/// What changed on the given boards since `from`: one call however many boards.
pub const ACTIVITY: &str = "query Activity($ids: [ID!], $from: ISO8601DateTime) { boards(ids: $ids) { id activity_logs(from: $from, limit: 1000) { id event entity created_at data } } complexity { query after } }";

/// Most events one activity call returns per board; a full page means some were missed.
pub const ACTIVITY_LIMIT: usize = 1000;

pub const USERS: &str = "query Users { users(limit: 1000, status: [ACTIVE, PENDING, INACTIVE]) { id name email is_deleted } teams { id name } complexity { query after } }";

/// First page of item IDs for several groups of a board, in one call.
pub const BOARD_ITEM_IDS: &str = "query BoardItemIds($board: [ID!], $groups: [String]) { boards(ids: $board) { groups(ids: $groups) { id items_page(limit: 500) { cursor items { id } } } } complexity { query after } }";

pub const GROUP_ITEM_IDS: &str = "query GroupItemIds($board: [ID!], $group: [String]) { boards(ids: $board) { groups(ids: $group) { items_page(limit: 500) { cursor items { id } } } } complexity { query after } }";

pub const NEXT_ITEM_IDS: &str = "query NextItemIds($cursor: String!) { next_items_page(limit: 500, cursor: $cursor) { cursor items { id } } complexity { query after } }";

/// Column values: raw `value`, plus monday's text only where it can't be worked out locally.
const CELLS: &str = "column_values { id value ... on MirrorValue { display_value } ... on BoardRelationValue { display_value } ... on FormulaValue { display_value } ... on DependencyValue { display_value } ... on SubtasksValue { subitems_ids } }";
const ITEM_FIELDS: &str = "id name state created_at updated_at board { id } group { id }";

/// Items with their cells. Subitems come separately ([`subitems_query`]), so a board's
/// tasks can show before its subitems have downloaded.
pub fn item_details_query() -> String {
    format!(
        "query ItemDetails($ids: [ID!]) {{ items(ids: $ids, limit: 100) {{ {ITEM_FIELDS} parent_item {{ id }} {CELLS} }} complexity {{ query after }} }}"
    )
}

/// The subitems (with cells) of the given parent items.
pub fn subitems_query() -> String {
    format!(
        "query Subitems($ids: [ID!]) {{ items(ids: $ids, limit: 100) {{ id subitems {{ {ITEM_FIELDS} {CELLS} }} }} complexity {{ query after }} }}"
    )
}

/// Edits to `n` items in one call, aliased `e0`, `e1`, …; variables `$b<i>` (board),
/// `$i<i>` (item) and `$v<i>` (the `column_values` JSON).
pub fn edits_mutation(n: usize) -> String {
    let vars: Vec<String> = (0..n)
        .map(|i| format!("$b{i}: ID!, $i{i}: ID, $v{i}: JSON!"))
        .collect();
    let body: Vec<String> = (0..n)
        .map(|i| {
            format!("e{i}: change_multiple_column_values(board_id: $b{i}, item_id: $i{i}, column_values: $v{i}) {{ id }}")
        })
        .collect();
    format!(
        "mutation Edits({}) {{ {} }}",
        vars.join(", "),
        body.join(" ")
    )
}

/// Every query, for the schema test.
pub fn all() -> Vec<(&'static str, String)> {
    vec![
        ("Me", ME.into()),
        ("Workspaces", WORKSPACES.into()),
        ("BoardsPage", BOARDS_PAGE.into()),
        ("BoardsById", BOARDS_BY_ID.into()),
        ("Activity", ACTIVITY.into()),
        ("Users", USERS.into()),
        ("BoardItemIds", BOARD_ITEM_IDS.into()),
        ("GroupItemIds", GROUP_ITEM_IDS.into()),
        ("Subitems", subitems_query()),
        ("NextItemIds", NEXT_ITEM_IDS.into()),
        ("ItemDetails", item_details_query()),
        ("Edits", edits_mutation(2)),
    ]
}

// ---- decoding helpers -------------------------------------------------------------

fn id_of(v: &Value) -> Option<Id> {
    match v {
        Value::String(s) => parse_id(s),
        Value::Number(n) => n.as_u64(),
        _ => None,
    }
}

fn str_of(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

// ---- structure ----------------------------------------------------------------------

pub async fn me(client: &Client) -> Result<Account, ApiError> {
    let data = client.query("me", ME, json!({})).await?;
    let me = &data["me"];
    let account = &me["account"];
    Ok(Account {
        id: id_of(&account["id"]).unwrap_or_default(),
        name: str_of(&account["name"]),
        slug: str_of(&account["slug"]),
        tier: account["tier"].as_str().map(str::to_string),
        me_user_id: id_of(&me["id"]).unwrap_or_default(),
        me_name: str_of(&me["name"]),
        utc_offset_minutes: (me["utc_hours_diff"].as_f64().unwrap_or(0.0) * 60.0).round() as i32,
    })
}

pub async fn workspaces(client: &Client) -> Result<Vec<Workspace>, ApiError> {
    let data = client.query("workspaces", WORKSPACES, json!({})).await?;
    Ok(data["workspaces"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            Some(Workspace {
                id: id_of(&w["id"])?,
                name: str_of(&w["name"]),
                kind: str_of(&w["kind"]),
            })
        })
        .collect())
}

/// Boards with their groups and columns.
#[derive(Debug, Clone, Default)]
pub struct Structure {
    pub boards: Vec<Board>,
    pub groups: Vec<Group>,
    pub columns: Vec<Column>,
}

/// All active boards, 50 per call (most recently used first).
pub async fn boards(client: &Client) -> Result<Structure, ApiError> {
    let mut out = Structure::default();
    for page in 1.. {
        let data = client
            .query("boards", BOARDS_PAGE, json!({ "page": page }))
            .await?;
        let count = push_boards(&mut out, &data);
        if count < 50 {
            break;
        }
    }
    link_subitem_boards(&mut out);
    Ok(out)
}

/// Structure of chosen boards only (after a group or column change).
pub async fn boards_by_id(client: &Client, ids: &[Id]) -> Result<Structure, ApiError> {
    let ids: Vec<String> = ids.iter().map(Id::to_string).collect();
    let data = client
        .query("boards_by_id", BOARDS_BY_ID, json!({ "ids": ids }))
        .await?;
    let mut out = Structure::default();
    push_boards(&mut out, &data);
    link_subitem_boards(&mut out);
    Ok(out)
}

fn push_boards(out: &mut Structure, data: &Value) -> usize {
    let list = data["boards"].as_array().cloned().unwrap_or_default();
    let count = list.len();
    {
        for b in list {
            let Some(board_id) = id_of(&b["id"]) else {
                continue;
            };
            let kind = if b["type"].as_str() == Some("sub_items_board") {
                BoardKind::SubItems
            } else {
                BoardKind::Board
            };
            out.boards.push(Board {
                id: board_id,
                workspace_id: id_of(&b["workspace_id"]),
                name: str_of(&b["name"]),
                kind,
                items_count: b["items_count"].as_u64(),
                parent_board_id: None,
                position: out.boards.len() as i64,
            });
            for g in b["groups"].as_array().into_iter().flatten() {
                out.groups.push(Group {
                    board_id,
                    id: str_of(&g["id"]),
                    title: str_of(&g["title"]),
                    color: str_of(&g["color"]),
                    position: g["position"]
                        .as_str()
                        .and_then(|p| p.parse().ok())
                        .unwrap_or(0.0),
                    archived: g["archived"].as_bool().unwrap_or(false),
                });
            }
            for (i, c) in b["columns"].as_array().into_iter().flatten().enumerate() {
                out.columns.push(Column {
                    board_id,
                    id: str_of(&c["id"]),
                    title: str_of(&c["title"]),
                    kind: str_of(&c["type"]),
                    settings: c["settings_str"].as_str().unwrap_or("{}").to_string(),
                    position: i as i64,
                });
            }
        }
    }
    count
}

/// A `subtasks` column's settings name the subitems board (`boardIds`); record the
/// parent on that board so the UI can show subitems under their items.
fn link_subitem_boards(s: &mut Structure) {
    let links: Vec<(Id, Id)> = s
        .columns
        .iter()
        .filter(|c| c.kind == "subtasks")
        .filter_map(|c| {
            let settings: Value = serde_json::from_str(&c.settings).ok()?;
            let sub = settings["boardIds"].as_array()?.first().and_then(id_of)?;
            Some((sub, c.board_id))
        })
        .collect();
    for (sub, parent) in links {
        if let Some(b) = s.boards.iter_mut().find(|b| b.id == sub) {
            b.parent_board_id = Some(parent);
        }
    }
}

pub async fn users(client: &Client) -> Result<(Vec<User>, Vec<Team>), ApiError> {
    let data = client.query("users", USERS, json!({})).await?;
    let users = data["users"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|u| {
            Some(User {
                id: id_of(&u["id"])?,
                name: str_of(&u["name"]),
                email: u["email"].as_str().map(str::to_string),
                enabled: !u["is_deleted"].as_bool().unwrap_or(false),
            })
        })
        .collect();
    let teams = data["teams"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| {
            Some(Team {
                id: id_of(&t["id"])?,
                name: str_of(&t["name"]),
            })
        })
        .collect();
    Ok((users, teams))
}

// ---- items ---------------------------------------------------------------------------

/// One page of item IDs, plus the cursor for the next page (if any).
pub async fn group_item_ids(
    client: &Client,
    board: Id,
    group: &str,
) -> Result<(Vec<Id>, Option<String>), ApiError> {
    let data = client
        .query(
            "group_item_ids",
            GROUP_ITEM_IDS,
            json!({ "board": [board.to_string()], "group": [group] }),
        )
        .await?;
    let page = &data["boards"][0]["groups"][0]["items_page"];
    Ok(ids_and_cursor(page))
}

/// First page of IDs for the given groups: (group, ids, cursor for the next page).
pub async fn board_item_ids(
    client: &Client,
    board: Id,
    groups: &[String],
) -> Result<Vec<(String, Vec<Id>, Option<String>)>, ApiError> {
    let data = client
        .query(
            "board_item_ids",
            BOARD_ITEM_IDS,
            json!({ "board": [board.to_string()], "groups": groups }),
        )
        .await?;
    Ok(data["boards"][0]["groups"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|g| {
            let (ids, cursor) = ids_and_cursor(&g["items_page"]);
            (str_of(&g["id"]), ids, cursor)
        })
        .collect())
}

pub async fn next_item_ids(
    client: &Client,
    cursor: &str,
) -> Result<(Vec<Id>, Option<String>), ApiError> {
    let data = client
        .query("next_item_ids", NEXT_ITEM_IDS, json!({ "cursor": cursor }))
        .await?;
    Ok(ids_and_cursor(&data["next_items_page"]))
}

fn ids_and_cursor(page: &Value) -> (Vec<Id>, Option<String>) {
    let ids = page["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| id_of(&i["id"]))
        .collect();
    let cursor = page["cursor"].as_str().map(str::to_string);
    (ids, cursor)
}

/// Items with their cells, and their subitems with theirs.
#[derive(Debug, Clone, Default)]
pub struct ItemBatch {
    pub items: Vec<Item>,
    pub cells: Vec<RawCell>,
}

/// Details for up to 100 items. `order_of` gives each item's position (from paging).
pub async fn item_details(
    client: &Client,
    ids: &[Id],
    order_of: impl Fn(Id) -> f64,
) -> Result<ItemBatch, ApiError> {
    let ids: Vec<String> = ids.iter().map(Id::to_string).collect();
    let data = client
        .query("item_details", &item_details_query(), json!({ "ids": ids }))
        .await?;
    let mut batch = ItemBatch::default();
    for item in data["items"].as_array().into_iter().flatten() {
        let Some(id) = id_of(&item["id"]) else {
            continue;
        };
        let parent = id_of(&item["parent_item"]["id"]);
        push_item(&mut batch, item, parent, order_of(id));
    }
    Ok(batch)
}

/// One entry of a board's activity log.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityEvent {
    pub id: String,
    pub board_id: Id,
    pub event: String,
    pub entity: String,
    /// monday's timestamp: 100-nanosecond ticks since 1970.
    pub ticks: i64,
    pub data: Value,
}

/// Activity on `boards` since `from` (RFC 3339), oldest first, plus which boards came
/// back with a full page (some of their events were cut off).
pub async fn activity(
    client: &Client,
    boards: &[Id],
    from: &str,
) -> Result<(Vec<ActivityEvent>, Vec<Id>), ApiError> {
    let ids: Vec<String> = boards.iter().map(Id::to_string).collect();
    let data = client
        .query("activity", ACTIVITY, json!({ "ids": ids, "from": from }))
        .await?;
    Ok(parse_activity(&data))
}

pub fn parse_activity(data: &Value) -> (Vec<ActivityEvent>, Vec<Id>) {
    let mut events = vec![];
    let mut full = vec![];
    for b in data["boards"].as_array().into_iter().flatten() {
        let Some(board_id) = id_of(&b["id"]) else {
            continue;
        };
        let logs = b["activity_logs"].as_array().cloned().unwrap_or_default();
        if logs.len() >= ACTIVITY_LIMIT {
            full.push(board_id);
        }
        for l in logs {
            events.push(ActivityEvent {
                id: str_of(&l["id"]),
                board_id,
                event: str_of(&l["event"]),
                entity: str_of(&l["entity"]),
                ticks: l["created_at"]
                    .as_str()
                    .and_then(|t| t.parse().ok())
                    .unwrap_or(0),
                // `data` is JSON sent as a string.
                data: l["data"]
                    .as_str()
                    .and_then(|d| serde_json::from_str(d).ok())
                    .unwrap_or(Value::Null),
            });
        }
    }
    events.sort_by_key(|e| e.ticks);
    (events, full)
}

/// Subitems of the given parents, with their cells.
pub async fn subitems(client: &Client, parents: &[Id]) -> Result<ItemBatch, ApiError> {
    let ids: Vec<String> = parents.iter().map(Id::to_string).collect();
    let data = client
        .query("subitems", &subitems_query(), json!({ "ids": ids }))
        .await?;
    let mut batch = ItemBatch::default();
    for item in data["items"].as_array().into_iter().flatten() {
        let Some(parent) = id_of(&item["id"]) else {
            continue;
        };
        for (i, sub) in item["subitems"]
            .as_array()
            .into_iter()
            .flatten()
            .enumerate()
        {
            push_item(&mut batch, sub, Some(parent), i as f64);
        }
    }
    Ok(batch)
}

fn push_item(batch: &mut ItemBatch, v: &Value, parent: Option<Id>, order_key: f64) {
    let Some(id) = id_of(&v["id"]) else { return };
    batch.items.push(Item {
        id,
        board_id: id_of(&v["board"]["id"]).unwrap_or_default(),
        group_id: str_of(&v["group"]["id"]),
        parent_item_id: parent,
        name: str_of(&v["name"]),
        order_key,
        state: v["state"].as_str().unwrap_or("active").to_string(),
        created_at: v["created_at"].as_str().map(str::to_string),
        updated_at: v["updated_at"].as_str().map(str::to_string),
    });
    for cell in v["column_values"].as_array().into_iter().flatten() {
        let mut value = cell["value"]
            .as_str()
            .map(str::to_string)
            .filter(|s| s != "null");
        if let Some(subs) = cell["subitems_ids"].as_array().filter(|a| !a.is_empty()) {
            // Keep subitem IDs in the subitems column so counts show before subitems load.
            value = Some(json!({ "subitems_ids": subs }).to_string());
        }
        let display_value = cell["display_value"]
            .as_str()
            .map(str::to_string)
            .filter(|s| !s.is_empty());
        if value.is_none() && display_value.is_none() {
            continue; // empty cells aren't stored
        }
        batch.cells.push(RawCell {
            item_id: id,
            column_id: str_of(&cell["id"]),
            value,
            display_value,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ScriptedTransport, StaticToken};
    use futures::executor::block_on;
    use std::sync::Arc;

    fn client(t: ScriptedTransport) -> Client {
        Client::new(Arc::new(t), Arc::new(StaticToken("t".into())), Arc::new(()))
    }

    #[test]
    fn item_details_keeps_raw_values_and_subitem_ids() {
        let body = r#"{"data":{"items":[{"id":"10","name":"Task","state":"active","board":{"id":"1"},"group":{"id":"g"},
          "column_values":[{"id":"status","value":"{\"index\":2}"},{"id":"empty","value":null},{"id":"mirror","value":null,"display_value":"55000"},
            {"id":"subitems","value":null,"subitems_ids":["11","12"]}]}]}}"#;
        let c = client(ScriptedTransport::new().on("ItemDetails", body));
        let batch = block_on(item_details(&c, &[10], |_| 3.0)).unwrap();
        assert_eq!(batch.items.len(), 1);
        assert_eq!(batch.items[0].order_key, 3.0);
        assert_eq!(batch.cells.len(), 3, "the empty cell is dropped");
        assert_eq!(batch.cells[1].display_value.as_deref(), Some("55000"));
        assert_eq!(
            batch.cells[2].value.as_deref(),
            Some(r#"{"subitems_ids":["11","12"]}"#)
        );
    }

    #[test]
    fn boards_link_subitem_boards_to_their_parent() {
        let body = r##"{"data":{"boards":[
          {"id":"1","name":"Main","type":"board","workspace_id":"7","items_count":3,"groups":[{"id":"g","title":"G","color":"#fff","position":"65536","archived":false}],
           "columns":[{"id":"subitems","title":"Sub","type":"subtasks","settings_str":"{\"boardIds\":[2]}"}]},
          {"id":"2","name":"Subitems of Main","type":"sub_items_board","workspace_id":"7","items_count":1,"groups":[],"columns":[]}]}}"##;
        let s = block_on(boards(&client(
            ScriptedTransport::new().on("BoardsPage", body),
        )))
        .unwrap();
        assert_eq!(s.boards[1].kind, BoardKind::SubItems);
        assert_eq!(s.boards[1].parent_board_id, Some(1));
        assert_eq!(s.groups[0].position, 65536.0);
    }
}
