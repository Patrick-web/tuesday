//! Column settings (`settings_str`), parsed once per column.

use std::collections::HashMap;

use serde_json::Value;

#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub id: i64,
    pub name: String,
    /// Hex colour, e.g. `#fdab3d`.
    pub color: Option<String>,
    /// Position in monday's label picker.
    pub position: i64,
    pub done: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ColumnSettings {
    /// Status and dropdown labels by ID, in picker order.
    pub labels: Vec<Label>,
    label_index: HashMap<i64, usize>,
    /// Numbers: unit symbol (`$`, `%`, or custom text) and side.
    pub unit: Option<String>,
    pub unit_left: bool,
    /// Button text.
    pub button_text: Option<String>,
    /// Creation log: `dateOnly`, `personOnly` or default.
    pub mode: Option<String>,
    pub raw: Value,
}

impl ColumnSettings {
    pub fn parse(settings: &str) -> Self {
        let raw: Value = serde_json::from_str(settings).unwrap_or(Value::Null);
        let mut s = ColumnSettings::default();

        // Status: labels {"2":"High"}, labels_colors {"2":{"color":"#ffcb00"}}, labels_positions_v2 {"2":1}
        if let Some(map) = raw["labels"].as_object() {
            let done: Vec<i64> = raw["done_colors"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .collect();
            for (k, name) in map {
                let Ok(id) = k.parse::<i64>() else { continue };
                s.labels.push(Label {
                    id,
                    name: name.as_str().unwrap_or_default().to_string(),
                    color: raw["labels_colors"][k]["color"]
                        .as_str()
                        .map(str::to_string),
                    position: raw["labels_positions_v2"][k].as_i64().unwrap_or(id),
                    done: done.contains(&id),
                });
            }
        }
        // Dropdown: labels [{"id":1,"name":"North America"}]
        if let Some(list) = raw["labels"].as_array() {
            for (i, l) in list.iter().enumerate() {
                if let Some(id) = l["id"].as_i64() {
                    s.labels.push(Label {
                        id,
                        name: l["name"].as_str().unwrap_or_default().to_string(),
                        color: None,
                        position: i as i64,
                        done: false,
                    });
                }
            }
        }
        s.labels.sort_by_key(|l| (l.position, l.id));
        s.label_index = s
            .labels
            .iter()
            .enumerate()
            .map(|(i, l)| (l.id, i))
            .collect();

        if let Some(unit) = raw.get("unit") {
            let symbol = unit["symbol"].as_str().unwrap_or_default();
            let text = if symbol == "custom" {
                unit["custom_unit"].as_str().unwrap_or_default()
            } else {
                symbol
            };
            if !text.is_empty() {
                s.unit = Some(text.to_string());
                s.unit_left = unit["direction"].as_str() == Some("left");
            }
        }
        s.button_text = raw["buttonText"].as_str().map(str::to_string);
        s.mode = raw["mode"].as_str().map(str::to_string);
        s.raw = raw;
        s
    }

    pub fn label(&self, id: i64) -> Option<&Label> {
        self.label_index.get(&id).map(|&i| &self.labels[i])
    }
}
