//! Domain types shared by every crate. No I/O, no GPUI.

use serde::{Deserialize, Serialize};

/// monday.com numeric IDs (boards, items, users, workspaces, updates).
pub type Id = u64;
/// Group IDs are strings such as `topics` or `group_mkx1`.
pub type GroupId = String;
/// Column IDs are strings such as `status` or `date4`.
pub type ColumnId = String;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub id: Id,
    pub name: String,
    pub slug: String,
    pub tier: Option<String>,
    pub me_user_id: Id,
    pub me_name: String,
    /// Your monday profile's timezone offset; monday shows date-times in it.
    pub utc_offset_minutes: i32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Workspace {
    pub id: Id,
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardKind {
    Board,
    SubItems,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Board {
    pub id: Id,
    /// `None` for boards in the main workspace that the API reports without one.
    pub workspace_id: Option<Id>,
    pub name: String,
    pub kind: BoardKind,
    pub items_count: Option<u64>,
    /// For a subitems board: the board whose items own the subitems.
    pub parent_board_id: Option<Id>,
    pub position: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Group {
    pub board_id: Id,
    pub id: GroupId,
    pub title: String,
    /// Hex colour such as `#579bfc`.
    pub color: String,
    /// monday's position, a decimal number sent as text.
    pub position: f64,
    pub archived: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub board_id: Id,
    pub id: ColumnId,
    pub title: String,
    /// monday's column type name, e.g. `status`, `people`, `board_relation`.
    pub kind: String,
    /// The raw `settings_str` JSON.
    pub settings: String,
    pub position: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub id: Id,
    pub board_id: Id,
    pub group_id: GroupId,
    pub parent_item_id: Option<Id>,
    pub name: String,
    /// Order within the group (from the order pages arrived in).
    pub order_key: f64,
    pub state: String,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

/// One cell as stored: the raw `value` JSON and, for computed columns, monday's text.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RawCell {
    pub item_id: Id,
    pub column_id: ColumnId,
    pub value: Option<String>,
    pub display_value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct User {
    pub id: Id,
    pub name: String,
    pub email: Option<String>,
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Team {
    pub id: Id,
    pub name: String,
}

/// A comment on an item (monday calls them updates), or a reply to one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Update {
    pub id: Id,
    pub item_id: Id,
    /// The update this replies to.
    pub parent_id: Option<Id>,
    pub creator_id: Option<Id>,
    pub body_html: String,
    pub body_text: String,
    pub created_at: Option<String>,
    pub edited_at: Option<String>,
}

/// Parse monday's numeric ID strings.
pub fn parse_id(s: &str) -> Option<Id> {
    s.parse().ok()
}
