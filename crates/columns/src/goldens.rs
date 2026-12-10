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

/// One real cell from a recorded board, with monday's own text for it.
#[derive(Debug, Clone)]
pub struct Sample {
    pub board: String,
    pub item: String,
    pub column: String,
    pub kind: String,
    pub value: Option<String>,
    pub display_value: Option<String>,
    pub text: String,
    pub settings: String,
}

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../research/fixtures")
}

/// Every non-empty cell from the 100-item samples of each board (research/fixtures/samples).
pub fn samples() -> anyhow::Result<Vec<Sample>> {
    let dir = fixtures_dir().join("samples");
    let entries = std::fs::read_dir(&dir).map_err(|e| {
        anyhow::anyhow!(
            "{} missing ({e}); see research/sample-board.sh",
            dir.display()
        )
    })?;
    let mut out = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue; // skip the saved response headers
        }
        let v: serde_json::Value = serde_json::from_slice(&std::fs::read(&path)?)?;
        let board = &v["data"]["boards"][0];
        let settings: BTreeMap<String, String> = board["columns"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|c| {
                (
                    c["id"].as_str().unwrap_or_default().to_string(),
                    c["settings_str"].as_str().unwrap_or("{}").to_string(),
                )
            })
            .collect();
        for item in board["items_page"]["items"]
            .as_array()
            .into_iter()
            .flatten()
        {
            for cell in item["column_values"].as_array().into_iter().flatten() {
                let text = cell["text"].as_str().unwrap_or_default().to_string();
                let value = cell["value"].as_str().map(str::to_string);
                if text.is_empty() && value.is_none() {
                    continue;
                }
                let column = cell["id"].as_str().unwrap_or_default().to_string();
                out.push(Sample {
                    board: board["id"].as_str().unwrap_or_default().to_string(),
                    item: item["id"].as_str().unwrap_or_default().to_string(),
                    kind: cell["type"].as_str().unwrap_or_default().to_string(),
                    value,
                    display_value: cell["display_value"].as_str().map(str::to_string),
                    text,
                    settings: settings
                        .get(&column)
                        .cloned()
                        .unwrap_or_else(|| "{}".into()),
                    column,
                });
            }
        }
    }
    Ok(out)
}

/// Your timezone offset in minutes, recorded with the users.
pub fn utc_offset_minutes() -> anyhow::Result<i32> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixtures_dir().join("users.json"))?)?;
    Ok((v["data"]["me"]["utc_hours_diff"].as_f64().unwrap_or(0.0) * 60.0).round() as i32)
}

/// (id, name) pairs.
pub type Names = Vec<(u64, String)>;

/// (user id, name) and (team id, name) from research/fixtures/users.json.
pub fn people() -> anyhow::Result<(Names, Names)> {
    let v: serde_json::Value =
        serde_json::from_slice(&std::fs::read(fixtures_dir().join("users.json"))?)?;
    let list = |key: &str| {
        v["data"][key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|u| {
                Some((
                    u["id"].as_str()?.parse().ok()?,
                    u["name"].as_str()?.to_string(),
                ))
            })
            .collect::<Vec<_>>()
    };
    Ok((list("users"), list("teams")))
}
