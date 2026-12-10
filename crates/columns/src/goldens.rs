//! Real examples of every column type in use, recorded from the monday.com account:
//! the raw `value`, monday's own formatted `text`, and the column's settings.
//! Local formatting must reproduce `text` (docs/plan.md, section 4).
//!
//! The file holds real company data, so it is git-ignored. Record it again with the
//! scripts in `research/` if it is missing.

use std::{collections::BTreeMap, path::PathBuf};

use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct Golden {
    #[serde(rename = "type")]
    pub kind: String,
    pub board: String,
    pub column: String,
    /// Raw `value` JSON as a string, or null.
    pub value: Option<String>,
    /// monday.com's formatted text: what local formatting must match.
    pub text: Option<String>,
    /// Server-computed text for mirror, formula, board relation and dependency.
    pub display_value: Option<String>,
    pub linked_item_ids: Option<Vec<String>>,
    /// The column's `settings_str` JSON.
    pub settings: Option<String>,
}

/// Column type (e.g. "status") → recorded examples.
pub type Goldens = BTreeMap<String, Vec<Golden>>;

pub fn default_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../research/fixtures/column-goldens.json")
}

pub fn load() -> anyhow::Result<Goldens> {
    let path = default_path();
    let bytes = std::fs::read(&path).map_err(|e| {
        anyhow::anyhow!(
            "column examples not found at {} ({e}). They are private and git-ignored; \
             record them with the scripts in research/ (see docs/api-findings-2026-12-10.md).",
            path.display()
        )
    })?;
    Ok(serde_json::from_slice(&bytes)?)
}
