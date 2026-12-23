//! A board turned into display text, ready to draw. Built on a background thread when a
//! board loads (formatting 30k cells takes a few milliseconds, too long for a frame).

use std::{collections::HashMap, sync::Arc};

use gpui::SharedString;
use tuesday_columns::{CellValue, ColumnKind, ColumnSettings, FmtCtx};
use tuesday_core::{Board, Id};
use tuesday_store::{BoardData, ColumnState, Store};

/// Tasks read for the first screen before the rest of a board.
pub const HEAD: usize = 150;

/// Width of the pinned Name column.
pub const NAME_WIDTH: f32 = 380.0;

#[derive(Clone)]
pub struct PreparedBoard {
    pub board: Board,
    pub ctx: Arc<FmtCtx>,
    /// Item ID → index into `items`.
    pub by_id: HashMap<Id, usize>,
    pub groups: Vec<GroupView>,
    pub columns: Vec<ColumnView>,
    pub sub_columns: Vec<ColumnView>,
    pub items: Vec<ItemView>,
    /// Subitems (indexes into `items`) of each top-level item.
    pub children: HashMap<Id, Vec<usize>>,
    /// Only the first screen so far; the whole board is on its way.
    pub partial: bool,
}

#[derive(Clone)]
pub struct GroupView {
    pub id: SharedString,
    pub title: SharedString,
    pub color: u32,
    /// Top-level items (indexes into `items`), in board order.
    pub items: Vec<usize>,
    pub collapsed: bool,
}

#[derive(Clone)]
pub struct ColumnView {
    pub id: SharedString,
    pub title: SharedString,
    pub width: f32,
    pub kind: ColumnKind,
    pub settings: Arc<ColumnSettings>,
}

#[derive(Clone)]
pub struct ItemView {
    pub id: Id,
    pub board_id: Id,
    pub parent: Option<Id>,
    pub name: SharedString,
    /// Parsed values, one per column of `columns_for` this item. Display text is
    /// made from them when a row is drawn (storing it for 100k tasks costs ~60 MB).
    pub values: Vec<CellValue>,
}

#[derive(Clone, Default)]
pub struct CellView {
    pub text: SharedString,
    /// Filled cell (status labels), as monday draws them.
    pub fill: Option<Fill>,
    pub centered: bool,
}

/// How a filled cell is coloured. Cells are prepared off the main thread, where the
/// theme isn't known, so an empty status says so and the theme picks its grey.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fill {
    /// A label's own colour from monday, as 0xRRGGBB.
    Label(u32),
    /// A status with no label.
    Empty,
}

impl Fill {
    pub fn color(self, theme: &tuesday_ui::Theme) -> gpui::Hsla {
        match self {
            Fill::Label(c) => gpui::rgb(c).into(),
            Fill::Empty => theme.empty_label,
        }
    }
}

/// Read a board from the store and format it, cells streamed straight from the
/// database (no copy of all raw values is held). `head`: only the first screen.
pub fn load(
    store: &Store,
    board: Id,
    ctx: &Arc<FmtCtx>,
    head: bool,
) -> anyhow::Result<Option<PreparedBoard>> {
    let data = store.load_board_shape(board, head.then_some(HEAD))?;
    let ids: Option<Vec<Id>> = head.then(|| data.items.iter().map(|i| i.id).collect());
    prepare_with(data, ctx, |f| {
        store.for_each_cell(board, ids.as_deref(), f)?;
        Ok(())
    })
}

/// Format a board whose cells are already in `data`.
#[cfg(test)]
pub fn prepare(mut data: BoardData, ctx: &Arc<FmtCtx>) -> Option<PreparedBoard> {
    let cells = std::mem::take(&mut data.cells);
    prepare_with(data, ctx, |f| {
        for c in cells.values() {
            f(
                c.item_id,
                &c.column_id,
                c.value.as_deref(),
                c.display_value.as_deref(),
            );
        }
        Ok(())
    })
    .ok()
    .flatten()
}

type CellFeed<'a> = tuesday_store::CellVisitor<'a>;

fn prepare_with(
    data: BoardData,
    ctx: &Arc<FmtCtx>,
    feed: impl FnOnce(CellFeed) -> anyhow::Result<()>,
) -> anyhow::Result<Option<PreparedBoard>> {
    let Some(board) = data.board else {
        return Ok(None);
    };
    let columns = visible_columns(&data.columns);
    let sub_columns = visible_columns(&data.subitem_columns);
    // What a column shows when monday sent no value for it.
    let blank = |cols: &[ColumnView]| -> Vec<CellValue> {
        cols.iter()
            .map(|c| tuesday_columns::parse(c.kind, None, None))
            .collect()
    };
    let (blank_top, blank_sub) = (blank(&columns), blank(&sub_columns));
    let position = |cols: &[ColumnView]| -> HashMap<String, usize> {
        cols.iter()
            .enumerate()
            .map(|(i, c)| (c.id.to_string(), i))
            .collect()
    };
    let (pos_top, pos_sub) = (position(&columns), position(&sub_columns));

    let mut items = Vec::with_capacity(data.items.len());
    let mut by_group: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut children: HashMap<Id, Vec<usize>> = HashMap::new();
    for item in &data.items {
        let ix = items.len();
        items.push(ItemView {
            id: item.id,
            board_id: item.board_id,
            parent: item.parent_item_id,
            name: item.name.clone().into(),
            values: if item.parent_item_id.is_some() {
                blank_sub.clone()
            } else {
                blank_top.clone()
            },
        });
        match item.parent_item_id {
            Some(parent) => children.entry(parent).or_default().push(ix),
            None => by_group.entry(item.group_id.as_str()).or_default().push(ix),
        }
    }

    let groups = data
        .groups
        .iter()
        .map(|g| {
            let members = by_group.remove(g.group.id.as_str()).unwrap_or_default();
            GroupView {
                id: g.group.id.clone().into(),
                title: g.group.title.clone().into(),
                color: hex(&g.group.color).unwrap_or(0x579bfc),
                // Groups you never opened or closed: empty ones start collapsed (monday's
                // view hides them, and the API doesn't say which it hides).
                collapsed: g.collapsed.unwrap_or(members.is_empty()),
                items: members,
            }
        })
        .collect();

    let by_id: HashMap<Id, usize> = items.iter().enumerate().map(|(i, it)| (it.id, i)).collect();
    feed(&mut |item, column, value, display| {
        let Some(&ix) = by_id.get(&item) else { return };
        let it = &mut items[ix];
        let (cols, pos) = if it.parent.is_some() {
            (&sub_columns, &pos_sub)
        } else {
            (&columns, &pos_top)
        };
        if let Some(&c) = pos.get(column) {
            it.values[c] = tuesday_columns::parse(cols[c].kind, value, display);
        }
    })?;
    Ok(Some(PreparedBoard {
        board,
        ctx: ctx.clone(),
        by_id,
        groups,
        columns,
        sub_columns,
        items,
        children,
        partial: data.partial,
    }))
}

/// Columns shown after the pinned Name column.
fn visible_columns(columns: &[ColumnState]) -> Vec<ColumnView> {
    columns
        .iter()
        .filter(|c| !c.hidden && c.column.kind != "name" && c.column.kind != "subtasks")
        .map(|c| {
            let kind = ColumnKind::from_api(&c.column.kind);
            ColumnView {
                id: c.column.id.clone().into(),
                title: c.column.title.clone().into(),
                width: c.width.unwrap_or_else(|| kind.default_width()),
                kind,
                settings: Arc::new(ColumnSettings::parse(&c.column.settings)),
            }
        })
        .collect()
}

impl PreparedBoard {
    pub fn columns_for(&self, item: &ItemView) -> &[ColumnView] {
        if item.parent.is_some() {
            &self.sub_columns
        } else {
            &self.columns
        }
    }

    /// Show an edit at once (before monday has it). `column` "name" renames.
    pub fn patch(&mut self, item: Id, column: &str, value: &CellValue) {
        let Some(&ix) = self.by_id.get(&item) else {
            return;
        };
        if column == "name" {
            if let CellValue::Text(t) = value {
                self.items[ix].name = t.clone().into();
            }
            return;
        }
        let cols = if self.items[ix].parent.is_some() {
            &self.sub_columns
        } else {
            &self.columns
        };
        let Some(c) = cols.iter().position(|c| c.id.as_ref() == column) else {
            return;
        };
        self.items[ix].values[c] = value.clone();
    }
}

pub fn cell(kind: ColumnKind, value: &CellValue, s: &ColumnSettings, ctx: &FmtCtx) -> CellView {
    let text: SharedString = tuesday_columns::display(kind, value, s, ctx).into();
    match (kind, value) {
        (ColumnKind::Status, CellValue::Status(id)) => CellView {
            fill: Some(
                s.label(*id)
                    .and_then(|l| l.color.as_deref())
                    .and_then(hex)
                    .map_or(Fill::Empty, Fill::Label),
            ),
            centered: true,
            text,
        },
        (ColumnKind::Status, _) => CellView {
            fill: Some(Fill::Empty),
            centered: true,
            text: SharedString::default(),
        },
        (
            ColumnKind::Date
            | ColumnKind::Timeline
            | ColumnKind::Checkbox
            | ColumnKind::Rating
            | ColumnKind::Hour
            | ColumnKind::Week
            | ColumnKind::People
            | ColumnKind::Person,
            _,
        ) => CellView {
            text,
            fill: None,
            centered: true,
        },
        _ => CellView {
            text,
            fill: None,
            centered: false,
        },
    }
}

/// `#fdab3d` → 0xfdab3d.
pub fn hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim_start_matches('#'), 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tuesday_core::{Column, Group, Item, RawCell};
    use tuesday_store::GroupState;

    fn data() -> BoardData {
        let board = Board {
            id: 1,
            workspace_id: None,
            name: "B".into(),
            kind: tuesday_core::BoardKind::Board,
            items_count: Some(2),
            parent_board_id: None,
            position: 0,
        };
        let group = |id: &str, collapsed| GroupState {
            group: Group {
                board_id: 1,
                id: id.into(),
                title: id.to_uppercase(),
                color: "#00c875".into(),
                position: 0.0,
                archived: false,
            },
            collapsed,
        };
        let item = |id, parent: Option<Id>, group: &str| Item {
            id,
            board_id: if parent.is_some() { 2 } else { 1 },
            group_id: group.into(),
            parent_item_id: parent,
            name: format!("item {id}"),
            order_key: id as f64,
            state: "active".into(),
            created_at: None,
            updated_at: None,
        };
        let status = Column {
            board_id: 1,
            id: "status".into(),
            title: "Status".into(),
            kind: "status".into(),
            settings: r##"{"labels":{"1":"Done"},"labels_colors":{"1":{"color":"#00c875"}}}"##
                .into(),
            position: 1,
        };
        let name = Column {
            id: "name".into(),
            kind: "name".into(),
            title: "Name".into(),
            ..status.clone()
        };
        let mut cells = HashMap::new();
        cells.insert(
            (10, "status".to_string()),
            RawCell {
                item_id: 10,
                column_id: "status".into(),
                value: Some(r#"{"index":1}"#.into()),
                display_value: None,
            },
        );
        BoardData {
            partial: false,
            board: Some(board),
            groups: vec![
                group("a", None),
                group("empty", None),
                group("b", Some(true)),
            ],
            columns: [name, status]
                .into_iter()
                .map(|column| ColumnState {
                    column,
                    width: None,
                    hidden: false,
                })
                .collect(),
            items: vec![
                item(10, None, "a"),
                item(11, None, "b"),
                item(20, Some(10), "s"),
            ],
            cells,
            subitem_columns: vec![],
        }
    }

    #[test]
    fn groups_items_subitems_and_status_colours() {
        let p = prepare(data(), &Arc::new(FmtCtx::default())).unwrap();
        assert_eq!(p.columns.len(), 1, "name column is pinned, not repeated");
        let collapsed: Vec<bool> = p.groups.iter().map(|g| g.collapsed).collect();
        assert_eq!(
            collapsed,
            [false, true, true],
            "empty groups start collapsed"
        );
        assert_eq!(p.groups[0].items, [0]);
        assert_eq!(p.children[&10], [2]);
        let show = |i: usize| {
            cell(
                p.columns[0].kind,
                &p.items[i].values[0],
                &p.columns[0].settings,
                &p.ctx,
            )
        };
        let done = &show(0);
        assert_eq!(done.text.as_ref(), "Done");
        assert_eq!(done.fill, Some(Fill::Label(0x00c875)));
        assert_eq!(show(1).fill, Some(Fill::Empty));
    }
}

#[cfg(test)]
mod sizes {
    #[test]
    #[ignore]
    fn print_sizes() {
        use std::mem::size_of;
        println!(
            "SIZES CellValue={} CellView={} ItemView={} Item={}",
            size_of::<tuesday_columns::CellValue>(),
            size_of::<super::CellView>(),
            size_of::<super::ItemView>(),
            size_of::<tuesday_core::Item>()
        );
    }
}
