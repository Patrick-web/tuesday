//! Values typed into editors: dates like `fri`, `+3d`, `dec 24 14:00`, `2026-12-24`;
//! ranges like `dec 1 - dec 5`; times like `9:30` or `2pm`; numbers like `$1,200`.

use chrono::{Datelike, Duration, NaiveDate, NaiveTime, Weekday};

/// A date and optional time as typed, in your timezone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TypedDate {
    pub date: NaiveDate,
    pub time: Option<NaiveTime>,
}

impl TypedDate {
    /// monday's stored form: `date`, and `time` in UTC (the date may shift with it).
    pub fn to_utc(self, utc_offset_minutes: i32) -> (String, Option<String>) {
        match self.time {
            None => (self.date.format("%Y-%m-%d").to_string(), None),
            Some(t) => {
                let utc = self.date.and_time(t) - Duration::minutes(utc_offset_minutes as i64);
                (
                    utc.date().format("%Y-%m-%d").to_string(),
                    Some(utc.time().format("%H:%M:%S").to_string()),
                )
            }
        }
    }
}

/// Parse a typed date relative to `today`. `None` when it can't be read.
pub fn parse_date(input: &str, today: NaiveDate) -> Option<TypedDate> {
    let words: Vec<String> = input
        .trim()
        .to_lowercase()
        .replace(',', " ")
        .split_whitespace()
        .map(str::to_string)
        .collect();
    if words.is_empty() {
        return None;
    }
    // A trailing time: "14:00", "2pm", "9:30am", "at 9".
    let (date_words, time) = match words.len() {
        1 => match parse_time(&words[0]) {
            Some(t) => (&words[..0], Some(t)),
            None => (&words[..], None),
        },
        n => match parse_time(&words[n - 1]) {
            Some(t) => {
                let end = if words[n - 2] == "at" { n - 2 } else { n - 1 };
                (&words[..end], Some(t))
            }
            None => (&words[..], None),
        },
    };
    let date = if date_words.is_empty() {
        today
    } else {
        parse_day(&date_words.join(" "), today)?
    };
    Some(TypedDate { date, time })
}

fn parse_day(s: &str, today: NaiveDate) -> Option<NaiveDate> {
    match s {
        "today" | "tod" | "now" => return Some(today),
        "tomorrow" | "tom" | "tmr" => return Some(today + Duration::days(1)),
        "yesterday" => return Some(today - Duration::days(1)),
        _ => {}
    }
    // "+3d", "+2w", "-1d", "3d"
    if let Some(rest) = s
        .strip_prefix('+')
        .or_else(|| s.strip_prefix('-').map(|_| s))
    {
        let sign = if s.starts_with('-') { -1 } else { 1 };
        let rest = rest.trim_start_matches('-');
        let (n, unit) = rest.split_at(rest.find(|c: char| !c.is_ascii_digit())?);
        let n: i64 = n.parse().ok()?;
        let days = match unit.trim() {
            "d" | "day" | "days" => n,
            "w" | "wk" | "week" | "weeks" => 7 * n,
            "m" | "mo" | "month" | "months" => 30 * n,
            _ => return None,
        };
        return Some(today + Duration::days(sign * days));
    }
    // Weekday: the next one after today ("next fri" also works).
    let day = s.strip_prefix("next ").unwrap_or(s);
    if let Some(wd) = weekday(day) {
        let ahead = (wd.num_days_from_monday() as i64
            - today.weekday().num_days_from_monday() as i64)
            .rem_euclid(7);
        return Some(today + Duration::days(if ahead == 0 { 7 } else { ahead }));
    }
    for fmt in ["%Y-%m-%d", "%Y/%m/%d", "%d/%m/%Y", "%d.%m.%Y"] {
        if let Ok(d) = NaiveDate::parse_from_str(s, fmt) {
            return Some(d);
        }
    }
    // "dec 24", "24 dec", "december 24", "24/12": this year, or next if already past.
    let parts: Vec<&str> = s.split([' ', '/']).filter(|p| !p.is_empty()).collect();
    let (day, month, year) = match parts.as_slice() {
        [a, b] => match (a.parse::<u32>(), b.parse::<u32>(), month(a), month(b)) {
            (_, Ok(d), Some(m), _) => (d, m, None),
            (Ok(d), _, _, Some(m)) => (d, m, None),
            (Ok(d), Ok(m), _, _) => (d, m, None),
            _ => return None,
        },
        [a, b, y] => {
            let y: i32 = y.parse().ok()?;
            match (a.parse::<u32>(), b.parse::<u32>(), month(a), month(b)) {
                (_, Ok(d), Some(m), _) => (d, m, Some(y)),
                (Ok(d), _, _, Some(m)) => (d, m, Some(y)),
                _ => return None,
            }
        }
        _ => return None,
    };
    match year {
        Some(y) => NaiveDate::from_ymd_opt(y, month, day),
        None => {
            let this = NaiveDate::from_ymd_opt(today.year(), month, day)?;
            if this < today - Duration::days(60) {
                NaiveDate::from_ymd_opt(today.year() + 1, month, day)
            } else {
                Some(this)
            }
        }
    }
}

fn weekday(s: &str) -> Option<Weekday> {
    Some(match s {
        "mon" | "monday" => Weekday::Mon,
        "tue" | "tues" | "tuesday" => Weekday::Tue,
        "wed" | "wednesday" => Weekday::Wed,
        "thu" | "thur" | "thurs" | "thursday" => Weekday::Thu,
        "fri" | "friday" => Weekday::Fri,
        "sat" | "saturday" => Weekday::Sat,
        "sun" | "sunday" => Weekday::Sun,
        _ => return None,
    })
}

fn month(s: &str) -> Option<u32> {
    const NAMES: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    if s.len() < 3 {
        return None;
    }
    NAMES
        .iter()
        .position(|m| s.starts_with(m))
        .map(|i| i as u32 + 1)
}

/// "14:00", "9:30", "2pm", "9:30am", "noon".
pub fn parse_time(s: &str) -> Option<NaiveTime> {
    let s = s.trim().to_lowercase();
    if s == "noon" {
        return NaiveTime::from_hms_opt(12, 0, 0);
    }
    let (body, pm) = if let Some(b) = s.strip_suffix("pm") {
        (b, Some(true))
    } else if let Some(b) = s.strip_suffix("am") {
        (b, Some(false))
    } else {
        (s.as_str(), None)
    };
    let (h, m) = match body.split_once(':') {
        Some((h, m)) => (h.parse::<u32>().ok()?, m.parse::<u32>().ok()?),
        None if pm.is_some() => (body.parse::<u32>().ok()?, 0),
        None => return None, // a bare number is a day, not a time
    };
    let h = match pm {
        Some(true) if h < 12 => h + 12,
        Some(false) if h == 12 => 0,
        _ => h,
    };
    NaiveTime::from_hms_opt(h, m, 0)
}

/// "dec 1 - dec 5", "dec 1 to 5": two dates, earliest first.
pub fn parse_range(input: &str, today: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
    let s = input.to_lowercase();
    let (a, b) = s
        .split_once(" - ")
        .or_else(|| s.split_once(" to "))
        .or_else(|| s.split_once('–'))?;
    let from = parse_date(a, today)?.date;
    // "dec 1 to 5": the end borrows the start's month.
    let to = match b.trim().parse::<u32>() {
        Ok(day) => from.with_day(day)?,
        Err(_) => parse_date(b, today)?.date,
    };
    Some(if to < from { (to, from) } else { (from, to) })
}

/// "$1,200.50" → "1200.50". `None` when it isn't a number.
pub fn parse_number(input: &str) -> Option<String> {
    let cleaned: String = input
        .trim()
        .chars()
        .filter(|c| !matches!(c, ',' | ' ' | '$' | '€' | '£' | '%'))
        .collect();
    cleaned.parse::<f64>().ok().map(|_| cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn dates_people_type() {
        let today = d(2026, 12, 10); // a Thursday
        let p = |s: &str| parse_date(s, today).map(|t| t.date);
        assert_eq!(p("today"), Some(today));
        assert_eq!(p("tomorrow"), Some(d(2026, 12, 11)));
        assert_eq!(p("fri"), Some(d(2026, 12, 11)));
        assert_eq!(p("thu"), Some(d(2026, 12, 17)), "a week ahead, not today");
        assert_eq!(p("+3d"), Some(d(2026, 12, 13)));
        assert_eq!(p("+2w"), Some(d(2026, 12, 24)));
        assert_eq!(p("-1d"), Some(d(2026, 12, 9)));
        assert_eq!(p("2026-12-24"), Some(d(2026, 12, 24)));
        assert_eq!(p("dec 24"), Some(d(2026, 12, 24)));
        assert_eq!(p("24 Dec"), Some(d(2026, 12, 24)));
        assert_eq!(p("24/12"), Some(d(2026, 12, 24)));
        assert_eq!(
            p("jan 5"),
            Some(d(2027, 1, 5)),
            "past dates roll to next year"
        );
        assert_eq!(
            p("nov 30"),
            Some(d(2026, 11, 30)),
            "recent past stays this year"
        );
        assert_eq!(p("March 3, 2025"), Some(d(2025, 3, 3)));
        assert_eq!(p("banana"), None);
        assert_eq!(p(""), None);
    }

    #[test]
    fn times_and_timezones() {
        let today = d(2026, 12, 10);
        let t = parse_date("fri 2pm", today).unwrap();
        assert_eq!(t.time, NaiveTime::from_hms_opt(14, 0, 0));
        assert_eq!(
            t.to_utc(180),
            ("2026-12-11".into(), Some("11:00:00".into())),
            "Nairobi 14:00 is 11:00 UTC"
        );
        let early = parse_date("dec 11 at 1:30", today).unwrap();
        assert_eq!(
            early.to_utc(180),
            ("2026-12-10".into(), Some("22:30:00".into())),
            "crosses midnight"
        );
        assert_eq!(parse_date("14:00", today).unwrap().date, today);
        assert_eq!(parse_time("12am"), NaiveTime::from_hms_opt(0, 0, 0));
        assert_eq!(parse_time("9"), None);
    }

    #[test]
    fn ranges_and_numbers() {
        let today = d(2026, 12, 10);
        assert_eq!(
            parse_range("dec 1 - dec 5", today),
            Some((d(2026, 12, 1), d(2026, 12, 5)))
        );
        assert_eq!(
            parse_range("dec 20 to 22", today),
            Some((d(2026, 12, 20), d(2026, 12, 22)))
        );
        assert_eq!(
            parse_range("fri - mon", today),
            Some((d(2026, 12, 11), d(2026, 12, 14)))
        );
        assert_eq!(parse_number("$1,200.50"), Some("1200.50".into()));
        assert_eq!(parse_number("-3"), Some("-3".into()));
        assert_eq!(parse_number("twelve"), None);
    }
}
