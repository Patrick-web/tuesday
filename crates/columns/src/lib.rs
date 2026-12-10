//! Column registry: turns monday.com's raw column `value` JSON into text, and (from M3)
//! edits back into mutation JSON. No GPUI here (docs/plan.md, section 4).
//!
//! Two kinds of text come out of a cell:
//! - [`monday_text`] reproduces monday's own `text` field exactly. The golden tests hold
//!   it to that, and search and copy use it.
//! - [`display`] is what Tuesday shows: shorter and friendlier (`Nov 9` instead of `2026-11-09`).

pub mod edit;
pub mod goldens;
mod kind;
mod settings;
pub mod typed;
mod value;

pub use edit::{Encoded, editable, encode};
pub use kind::ColumnKind;
pub use settings::{ColumnSettings, Label};
pub use value::{CellValue, PersonRef};

use std::collections::HashMap;

use tuesday_core::Id;

/// What formatting needs beyond the cell itself: who people are, today's date.
#[derive(Debug, Clone, Default)]
pub struct FmtCtx {
    pub users: HashMap<Id, String>,
    pub teams: HashMap<Id, String>,
    /// `YYYY` of today, so dates in the current year can drop the year.
    pub this_year: i32,
    /// Your monday timezone; date-times are shown in it, as monday does.
    pub utc_offset_minutes: i32,
}

impl FmtCtx {
    pub fn new(
        users: impl IntoIterator<Item = (Id, String)>,
        teams: impl IntoIterator<Item = (Id, String)>,
    ) -> Self {
        use chrono::Datelike;
        Self {
            users: users.into_iter().collect(),
            teams: teams.into_iter().collect(),
            this_year: chrono::Utc::now().year(),
            utc_offset_minutes: 0,
        }
    }
}

/// Parse a stored cell.
pub fn parse(kind: ColumnKind, value: Option<&str>, display_value: Option<&str>) -> CellValue {
    value::parse(kind, value, display_value)
}

/// monday's own `text` for this cell, as the API would return it.
pub fn monday_text(kind: ColumnKind, v: &CellValue, s: &ColumnSettings, ctx: &FmtCtx) -> String {
    value::monday_text(kind, v, s, ctx)
}

/// The short text Tuesday shows in a cell.
pub fn display(kind: ColumnKind, v: &CellValue, s: &ColumnSettings, ctx: &FmtCtx) -> String {
    value::display(kind, v, s, ctx)
}

/// Types whose monday `text` can't be reproduced locally, e.g. file download URLs, or
/// text that changes over time (running timers). Golden tests skip these.
pub fn text_is_server_only(kind: ColumnKind) -> bool {
    use ColumnKind::*;
    matches!(
        kind,
        File | Doc
            | DirectDoc
            | Subtasks
            | Integration
            | Progress
            | AutoNumber
            | Unsupported
            | Vote
            | ItemAssignees
    )
}
