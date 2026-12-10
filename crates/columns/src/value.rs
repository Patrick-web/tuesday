//! Parsing raw cell JSON and formatting it. Formats were matched against real monday
//! responses (research/fixtures/column-goldens.json and samples/).

use chrono::{DateTime, Datelike, NaiveDate, Utc};
use serde_json::Value;
use tuesday_core::Id;

use crate::{ColumnKind, ColumnSettings, FmtCtx};

#[derive(Debug, Clone, PartialEq)]
pub enum CellValue {
    Empty,
    Text(String),
    LongText(String),
    Number(String),
    Status(i64),
    Dropdown(Vec<i64>),
    /// People and teams, in monday's order.
    People(Vec<PersonRef>),
    Date {
        date: String,
        time: Option<String>,
    },
    Timeline {
        from: String,
        to: String,
    },
    Checkbox(bool),
    Link {
        url: String,
        text: String,
    },
    Email {
        email: String,
        text: String,
    },
    Phone {
        phone: String,
        country: Option<String>,
    },
    TimeTracking {
        seconds: u64,
        running: bool,
    },
    CreationLog {
        created_at: String,
        creator_id: Option<Id>,
    },
    LastUpdated {
        updated_at: String,
        updater_id: Option<Id>,
    },
    Rating(i64),
    Hour {
        hour: u32,
        minute: u32,
    },
    Country {
        code: String,
        name: String,
    },
    Week {
        start: String,
        end: String,
    },
    WorldClock(String),
    Location(String),
    Tags(Vec<Id>),
    Team(Id),
    ColorPicker(String),
    Files(Vec<String>),
    /// Server-computed text (mirror, formula, board relation, dependency) or a value
    /// shown as-is.
    Display(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum PersonRef {
    Person(Id),
    Team(Id),
}

fn id_of(v: &Value) -> Option<Id> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
}

fn s(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

pub fn parse(kind: ColumnKind, value: Option<&str>, display_value: Option<&str>) -> CellValue {
    use ColumnKind as K;
    if kind.uses_display_value() {
        return match display_value {
            Some(d) if !d.is_empty() => CellValue::Display(d.to_string()),
            _ => CellValue::Empty,
        };
    }
    let Some(raw) = value.filter(|v| !v.is_empty() && *v != "null") else {
        return match display_value {
            Some(d) if !d.is_empty() => CellValue::Display(d.to_string()),
            _ => CellValue::Empty,
        };
    };
    let Ok(v) = serde_json::from_str::<Value>(raw) else {
        return CellValue::Display(raw.to_string());
    };
    let parsed = match kind {
        K::Text | K::Name => v.as_str().map(|t| CellValue::Text(t.to_string())),
        K::Numbers => match &v {
            Value::String(n) if !n.is_empty() => Some(CellValue::Number(n.clone())),
            Value::Number(n) => Some(CellValue::Number(n.to_string())),
            _ => None,
        },
        K::LongText => Some(CellValue::LongText(s(&v["text"]))),
        K::Status => v["index"].as_i64().map(CellValue::Status),
        K::Dropdown => Some(CellValue::Dropdown(
            v["ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_i64)
                .collect(),
        )),
        K::People | K::Person => Some(CellValue::People(
            v["personsAndTeams"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|p| {
                    let id = id_of(&p["id"])?;
                    Some(if p["kind"].as_str() == Some("team") {
                        PersonRef::Team(id)
                    } else {
                        PersonRef::Person(id)
                    })
                })
                .collect(),
        )),
        K::Date => v["date"]
            .as_str()
            .filter(|d| !d.is_empty())
            .map(|d| CellValue::Date {
                date: d.to_string(),
                time: v["time"]
                    .as_str()
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
            }),
        K::Timeline => match (v["from"].as_str(), v["to"].as_str()) {
            (Some(from), Some(to)) => Some(CellValue::Timeline {
                from: from.into(),
                to: to.into(),
            }),
            _ => None,
        },
        K::Checkbox => Some(CellValue::Checkbox(
            v["checked"]
                .as_bool()
                .unwrap_or(v["checked"].as_str() == Some("true")),
        )),
        K::Link => v["url"].as_str().map(|u| CellValue::Link {
            url: u.into(),
            text: s(&v["text"]),
        }),
        K::Email => v["email"].as_str().map(|e| CellValue::Email {
            email: e.into(),
            text: s(&v["text"]),
        }),
        K::Phone => Some(CellValue::Phone {
            phone: s(&v["phone"]),
            country: v["countryShortName"].as_str().map(str::to_string),
        }),
        K::TimeTracking => Some(CellValue::TimeTracking {
            seconds: v["duration"].as_u64().unwrap_or(0),
            running: v["running"]
                .as_bool()
                .unwrap_or(v["running"].as_str() == Some("true")),
        }),
        K::CreationLog => v["created_at"].as_str().map(|c| CellValue::CreationLog {
            created_at: c.into(),
            creator_id: id_of(&v["creator_id"]),
        }),
        K::LastUpdated => v["updated_at"].as_str().map(|u| CellValue::LastUpdated {
            updated_at: u.into(),
            updater_id: id_of(&v["updater_id"]),
        }),
        K::Rating => v["rating"].as_i64().map(CellValue::Rating),
        K::Hour => v["hour"].as_u64().map(|h| CellValue::Hour {
            hour: h as u32,
            minute: v["minute"].as_u64().unwrap_or(0) as u32,
        }),
        K::Country => v["countryCode"].as_str().map(|c| CellValue::Country {
            code: c.into(),
            name: s(&v["countryName"]),
        }),
        K::Week => match (
            v["week"]["startDate"].as_str(),
            v["week"]["endDate"].as_str(),
        ) {
            (Some(a), Some(b)) => Some(CellValue::Week {
                start: a.into(),
                end: b.into(),
            }),
            _ => None,
        },
        K::WorldClock => v["timezone"]
            .as_str()
            .map(|t| CellValue::WorldClock(t.into())),
        K::Location => v["address"].as_str().map(|a| CellValue::Location(a.into())),
        K::Tags => Some(CellValue::Tags(
            v["tag_ids"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(id_of)
                .collect(),
        )),
        K::Team => id_of(&v["team_id"]).map(CellValue::Team),
        K::ColorPicker => v["color"]["hex"]
            .as_str()
            .map(|h| CellValue::ColorPicker(h.into())),
        K::File | K::Doc | K::DirectDoc => Some(CellValue::Files(
            v["files"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|f| s(&f["name"]))
                .collect(),
        )),
        _ => None,
    };
    match parsed {
        Some(p) => p,
        None => match display_value {
            Some(d) if !d.is_empty() => CellValue::Display(d.to_string()),
            _ => CellValue::Empty,
        },
    }
}

fn people_names(list: &[PersonRef], ctx: &FmtCtx) -> Vec<String> {
    list.iter()
        .map(|p| match p {
            PersonRef::Person(id) => ctx
                .users
                .get(id)
                .cloned()
                .unwrap_or_else(|| format!("User {id}")),
            PersonRef::Team(id) => ctx
                .teams
                .get(id)
                .cloned()
                .unwrap_or_else(|| format!("Team {id}")),
        })
        .collect()
}

fn label_names(ids: &[i64], s: &ColumnSettings) -> Vec<String> {
    ids.iter()
        .filter_map(|id| s.label(*id).map(|l| l.name.clone()))
        .collect()
}

/// monday stores a date's time in UTC and shows it in your timezone.
fn local_datetime(date: &str, time: &str, ctx: &FmtCtx) -> Option<chrono::NaiveDateTime> {
    let utc = chrono::NaiveDateTime::parse_from_str(&format!("{date} {time}"), "%Y-%m-%d %H:%M:%S")
        .ok()?;
    Some(utc + chrono::Duration::minutes(ctx.utc_offset_minutes as i64))
}

fn hms(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

/// `2026-09-11T18:08:11Z` → `2026-09-11 18:08:11 UTC`
fn utc_text(ts: &str) -> String {
    match ts.parse::<DateTime<Utc>>() {
        Ok(t) => t.format("%Y-%m-%d %H:%M:%S UTC").to_string(),
        Err(_) => ts.to_string(),
    }
}

pub fn monday_text(kind: ColumnKind, v: &CellValue, s: &ColumnSettings, ctx: &FmtCtx) -> String {
    use CellValue as V;
    match v {
        V::Empty => match kind {
            ColumnKind::Button => s.button_text.clone().unwrap_or_default(),
            // An unset status shows monday's default label, which is always index 5.
            ColumnKind::Status => s.label(5).map(|l| l.name.clone()).unwrap_or_default(),
            _ => String::new(),
        },
        V::Text(t)
        | V::LongText(t)
        | V::Number(t)
        | V::Display(t)
        | V::WorldClock(t)
        | V::Location(t)
        | V::ColorPicker(t) => t.clone(),
        V::Status(i) => s.label(*i).map(|l| l.name.clone()).unwrap_or_default(),
        V::Dropdown(ids) => label_names(ids, s).join(", "),
        V::People(list) => people_names(list, ctx).join(", "),
        V::Date { date, time } => {
            match time.as_deref().and_then(|t| local_datetime(date, t, ctx)) {
                Some(local) => local.format("%Y-%m-%d %H:%M").to_string(),
                None => date.clone(),
            }
        }
        V::Timeline { from, to } => format!("{from} - {to}"),
        V::Checkbox(c) => {
            if *c {
                "v".into()
            } else {
                String::new()
            }
        }
        V::Link { url, text } | V::Email { email: url, text } => {
            if text.is_empty() || text == url {
                url.clone()
            } else {
                format!("{text} - {url}")
            }
        }
        V::Phone { phone, .. } => phone.clone(),
        V::TimeTracking { seconds, .. } => {
            if *seconds == 0 {
                String::new()
            } else {
                hms(*seconds)
            }
        }
        V::CreationLog { created_at, .. } => utc_text(created_at),
        V::LastUpdated { updated_at, .. } => utc_text(updated_at),
        V::Rating(r) => r.to_string(),
        V::Hour { hour, minute } => format!("{hour:02}:{minute:02}"),
        V::Country { name, .. } => name.clone(),
        V::Week { start, end } => format!("{start} - {end}"),
        V::Tags(ids) => ids
            .iter()
            .map(|i| i.to_string())
            .collect::<Vec<_>>()
            .join(", "),
        V::Team(id) => ctx.teams.get(id).cloned().unwrap_or_default(),
        V::Files(names) => names.join(", "),
    }
}

/// `2026-11-09` → `Nov 9` this year, `Nov 9, 2024` otherwise.
fn short_date(date: &str, ctx: &FmtCtx) -> String {
    match NaiveDate::parse_from_str(date, "%Y-%m-%d") {
        Ok(d) if d.year() == ctx.this_year => d.format("%b %-d").to_string(),
        Ok(d) => d.format("%b %-d, %Y").to_string(),
        Err(_) => date.to_string(),
    }
}

fn short_ts(ts: &str, ctx: &FmtCtx) -> String {
    match ts.parse::<DateTime<Utc>>() {
        Ok(t) => short_date(&t.format("%Y-%m-%d").to_string(), ctx),
        Err(_) => ts.to_string(),
    }
}

/// Adds thousands separators to the integer part: `150000.5` → `150,000.5`.
fn group_thousands(n: &str) -> String {
    let (sign, rest) = n.strip_prefix('-').map(|r| ("-", r)).unwrap_or(("", n));
    let (int, frac) = rest
        .split_once('.')
        .map(|(a, b)| (a, Some(b)))
        .unwrap_or((rest, None));
    if !int.chars().all(|c| c.is_ascii_digit()) {
        return n.to_string();
    }
    let mut out = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    match frac {
        Some(f) => format!("{sign}{out}.{f}"),
        None => format!("{sign}{out}"),
    }
}

pub fn display(kind: ColumnKind, v: &CellValue, s: &ColumnSettings, ctx: &FmtCtx) -> String {
    use CellValue as V;
    match v {
        V::Date { date, time } => {
            match time.as_deref().and_then(|t| local_datetime(date, t, ctx)) {
                Some(local) => format!(
                    "{} {}",
                    short_date(&local.format("%Y-%m-%d").to_string(), ctx),
                    local.format("%H:%M")
                ),
                None => short_date(date, ctx),
            }
        }
        V::Timeline { from, to } => format!("{} – {}", short_date(from, ctx), short_date(to, ctx)),
        V::Number(n) => {
            let n = group_thousands(n);
            match &s.unit {
                Some(u) if s.unit_left => format!("{u}{n}"),
                Some(u) if u.starts_with(' ') || u.len() == 1 => format!("{n}{u}"),
                Some(u) => format!("{n} {u}"),
                None => n,
            }
        }
        V::LongText(t) => t
            .lines()
            .find(|l| !l.trim().is_empty())
            .unwrap_or_default()
            .trim()
            .to_string(),
        V::Checkbox(c) => {
            if *c {
                "✓".into()
            } else {
                String::new()
            }
        }
        V::Link { url, text } => {
            if text.is_empty() {
                url.clone()
            } else {
                text.clone()
            }
        }
        V::Email { email, .. } => email.clone(),
        V::CreationLog {
            created_at,
            creator_id,
        } => match (s.mode.as_deref(), creator_id) {
            (Some("personOnly"), Some(id)) => ctx.users.get(id).cloned().unwrap_or_default(),
            _ => short_ts(created_at, ctx),
        },
        V::LastUpdated { updated_at, .. } => short_ts(updated_at, ctx),
        V::Files(names) => match names.len() {
            0 => String::new(),
            1 => names[0].clone(),
            n => format!("{n} files"),
        },
        V::TimeTracking { seconds, running } => {
            let t = if *seconds == 0 {
                String::new()
            } else {
                hms(*seconds)
            };
            if *running { format!("▶ {t}") } else { t }
        }
        V::Rating(r) => "★".repeat((*r).clamp(0, 10) as usize),
        V::Display(t) => t.replace('\n', " "),
        _ => monday_text(kind, v, s, ctx),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> FmtCtx {
        FmtCtx {
            users: [(1, "Patrick".to_string())].into(),
            teams: Default::default(),
            this_year: 2026,
            utc_offset_minutes: 180,
        }
    }

    #[test]
    fn display_is_short_and_friendly() {
        let none = ColumnSettings::default();
        let date = parse(ColumnKind::Date, Some(r#"{"date":"2026-11-09"}"#), None);
        assert_eq!(display(ColumnKind::Date, &date, &none, &ctx()), "Nov 9");
        let old = parse(ColumnKind::Date, Some(r#"{"date":"2024-01-17"}"#), None);
        assert_eq!(
            display(ColumnKind::Date, &old, &none, &ctx()),
            "Jan 17, 2024"
        );
        let money = ColumnSettings::parse(r#"{"unit":{"symbol":"$","direction":"left"}}"#);
        let n = parse(ColumnKind::Numbers, Some(r#""150000""#), None);
        assert_eq!(display(ColumnKind::Numbers, &n, &money, &ctx()), "$150,000");
        let hours = ColumnSettings::parse(
            r#"{"unit":{"symbol":"custom","custom_unit":" Hr","direction":"right"}}"#,
        );
        assert_eq!(
            display(
                ColumnKind::Numbers,
                &parse(ColumnKind::Numbers, Some(r#""12""#), None),
                &hours,
                &ctx()
            ),
            "12 Hr"
        );
        let long = parse(
            ColumnKind::LongText,
            Some(r#"{"text":"\nHOW TO TEST\nOpen the page"}"#),
            None,
        );
        assert_eq!(
            display(ColumnKind::LongText, &long, &none, &ctx()),
            "HOW TO TEST"
        );
    }

    #[test]
    fn computed_columns_use_display_value() {
        let v = parse(ColumnKind::Mirror, None, Some("55000, 100000"));
        assert_eq!(v, CellValue::Display("55000, 100000".into()));
        assert_eq!(
            parse(ColumnKind::Formula, Some("null"), None),
            CellValue::Empty
        );
    }

    #[test]
    fn unknown_or_odd_values_never_panic() {
        for kind in ColumnKind::ALL.iter().map(|(_, k)| *k) {
            for raw in [
                None,
                Some(""),
                Some("null"),
                Some("{}"),
                Some("[]"),
                Some("\"x\""),
                Some("42"),
                Some("{not json"),
            ] {
                let v = parse(kind, raw, None);
                let _ = monday_text(kind, &v, &ColumnSettings::default(), &ctx());
                let _ = display(kind, &v, &ColumnSettings::default(), &ctx());
            }
        }
    }
}
