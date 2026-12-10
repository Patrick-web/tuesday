//! Edits: a new [`CellValue`] becomes the JSON sent to monday in
//! `change_multiple_column_values`, plus the raw `value` stored locally so the change
//! shows at once (docs/plan.md, section 3, "Edits").
//!
//! Date times in a `CellValue` are UTC, as monday stores them; editors convert from your
//! timezone before building the value.

use serde_json::{Value, json};

use crate::{CellValue, ColumnKind, value::PersonRef};

#[derive(Debug, Clone, PartialEq)]
pub struct Encoded {
    /// monday's `value` after the edit, as stored locally; `None` for an empty cell.
    pub stored: Option<String>,
    /// This column's entry in `change_multiple_column_values`' `column_values`.
    pub mutation: Value,
}

/// Types Tuesday can edit. Others are read-only for now (computed by monday, or M4).
pub fn editable(kind: ColumnKind) -> bool {
    use ColumnKind::*;
    matches!(
        kind,
        Name | Text
            | LongText
            | Numbers
            | Status
            | Dropdown
            | People
            | Person
            | Date
            | Timeline
            | Checkbox
            | Link
            | Email
            | Phone
            | Rating
            | Hour
            | Week
            | WorldClock
            | Team
    )
}

/// `None` when `kind` is not editable or `v` does not fit it.
pub fn encode(kind: ColumnKind, v: &CellValue) -> Option<Encoded> {
    use ColumnKind as K;
    if !editable(kind) {
        return None;
    }
    let both = |j: Value| Encoded {
        stored: Some(j.to_string()),
        mutation: j,
    };
    // Clearing: simple columns take "", JSON columns an empty object.
    let simple = matches!(kind, K::Name | K::Text | K::Numbers);
    if matches!(v, CellValue::Empty) {
        return Some(Encoded {
            stored: None,
            mutation: if simple { json!("") } else { json!({}) },
        });
    }
    Some(match (kind, v) {
        (K::Name | K::Text, CellValue::Text(t)) => Encoded {
            stored: Some(json!(t).to_string()),
            mutation: json!(t),
        },
        (K::Numbers, CellValue::Number(n)) => Encoded {
            stored: Some(json!(n).to_string()),
            mutation: json!(n),
        },
        (K::LongText, CellValue::LongText(t)) => both(json!({ "text": t })),
        (K::Status, CellValue::Status(i)) => both(json!({ "index": i })),
        (K::Dropdown, CellValue::Dropdown(ids)) => both(json!({ "ids": ids })),
        (K::People | K::Person, CellValue::People(list)) => {
            let list: Vec<Value> = list
                .iter()
                .map(|p| match p {
                    PersonRef::Person(id) => json!({ "id": id, "kind": "person" }),
                    PersonRef::Team(id) => json!({ "id": id, "kind": "team" }),
                })
                .collect();
            both(json!({ "personsAndTeams": list }))
        }
        (K::Date, CellValue::Date { date, time }) => match time {
            Some(t) => both(json!({ "date": date, "time": t })),
            None => both(json!({ "date": date })),
        },
        (K::Timeline, CellValue::Timeline { from, to }) => both(json!({ "from": from, "to": to })),
        (K::Checkbox, CellValue::Checkbox(true)) => Encoded {
            stored: Some(json!({ "checked": true }).to_string()),
            mutation: json!({ "checked": "true" }),
        },
        (K::Checkbox, CellValue::Checkbox(false)) => Encoded {
            stored: None,
            mutation: json!({}),
        },
        (K::Link, CellValue::Link { url, text }) => both(json!({ "url": url, "text": text })),
        (K::Email, CellValue::Email { email, text }) => {
            both(json!({ "email": email, "text": text }))
        }
        (K::Phone, CellValue::Phone { phone, country }) => match country {
            Some(c) => both(json!({ "phone": phone, "countryShortName": c })),
            None => both(json!({ "phone": phone })),
        },
        (K::Rating, CellValue::Rating(r)) => both(json!({ "rating": r })),
        (K::Hour, CellValue::Hour { hour, minute }) => {
            both(json!({ "hour": hour, "minute": minute }))
        }
        (K::Week, CellValue::Week { start, end }) => {
            both(json!({ "week": { "startDate": start, "endDate": end } }))
        }
        (K::WorldClock, CellValue::WorldClock(tz)) => both(json!({ "timezone": tz })),
        (K::Team, CellValue::Team(id)) => both(json!({ "team_id": id })),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse;

    /// What is stored after an edit reads back as the same value.
    #[test]
    fn stored_values_read_back_unchanged() {
        use ColumnKind as K;
        let cases = [
            (K::Text, CellValue::Text("Hello \"world\"".into())),
            (K::Numbers, CellValue::Number("150000.5".into())),
            (K::LongText, CellValue::LongText("Line 1\nLine 2".into())),
            (K::Status, CellValue::Status(3)),
            (K::Dropdown, CellValue::Dropdown(vec![1, 4])),
            (
                K::People,
                CellValue::People(vec![PersonRef::Person(98858696), PersonRef::Team(5)]),
            ),
            (
                K::Date,
                CellValue::Date {
                    date: "2026-12-24".into(),
                    time: Some("11:00:00".into()),
                },
            ),
            (
                K::Date,
                CellValue::Date {
                    date: "2026-12-24".into(),
                    time: None,
                },
            ),
            (
                K::Timeline,
                CellValue::Timeline {
                    from: "2026-12-01".into(),
                    to: "2026-12-05".into(),
                },
            ),
            (K::Checkbox, CellValue::Checkbox(true)),
            (
                K::Link,
                CellValue::Link {
                    url: "https://monday.com".into(),
                    text: "monday".into(),
                },
            ),
            (
                K::Email,
                CellValue::Email {
                    email: "a@b.co".into(),
                    text: "A".into(),
                },
            ),
            (K::Rating, CellValue::Rating(4)),
            (
                K::Hour,
                CellValue::Hour {
                    hour: 9,
                    minute: 30,
                },
            ),
            (
                K::Week,
                CellValue::Week {
                    start: "2026-12-07".into(),
                    end: "2026-12-13".into(),
                },
            ),
            (
                K::WorldClock,
                CellValue::WorldClock("Africa/Nairobi".into()),
            ),
            (K::Team, CellValue::Team(5)),
        ];
        for (kind, v) in cases {
            let e = encode(kind, &v).unwrap_or_else(|| panic!("{kind:?} not encodable"));
            assert_eq!(parse(kind, e.stored.as_deref(), None), v, "{kind:?}");
        }
    }

    #[test]
    fn mutations_use_mondays_formats() {
        use ColumnKind as K;
        let m = |k, v| encode(k, &v).unwrap().mutation;
        assert_eq!(m(K::Status, CellValue::Status(1)), json!({"index": 1}));
        assert_eq!(
            m(K::Checkbox, CellValue::Checkbox(true)),
            json!({"checked": "true"})
        );
        assert_eq!(m(K::Checkbox, CellValue::Checkbox(false)), json!({}));
        assert_eq!(m(K::Text, CellValue::Empty), json!(""));
        assert_eq!(m(K::Status, CellValue::Empty), json!({}));
        assert_eq!(m(K::Numbers, CellValue::Number("12".into())), json!("12"));
        assert_eq!(
            encode(K::Checkbox, &CellValue::Checkbox(false))
                .unwrap()
                .stored,
            None
        );
    }

    #[test]
    fn computed_and_mismatched_values_are_refused() {
        assert!(encode(ColumnKind::Formula, &CellValue::Display("1".into())).is_none());
        assert!(encode(ColumnKind::Status, &CellValue::Text("Done".into())).is_none());
    }
}
