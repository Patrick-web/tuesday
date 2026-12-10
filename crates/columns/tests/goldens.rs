//! Local formatting must reproduce monday.com's own `text` for every real cell recorded
//! from your boards (docs/plan.md, section 4). Types whose text is server-only (file URLs,
//! docs) are skipped; accepted differences are listed in `goldens-allow.txt`.

use std::collections::BTreeMap;

use tuesday_columns::{
    ColumnKind, ColumnSettings, FmtCtx, goldens, monday_text, parse, text_is_server_only,
};

#[test]
fn golden_examples_load() {
    let goldens = goldens::load().expect("load column examples");
    assert!(
        goldens.len() >= 20,
        "expected 20+ column types, got {}",
        goldens.len()
    );
}

fn allowed() -> Vec<(String, String)> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/goldens-allow.txt");
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let (kind, rest) = l.split_once('\t')?;
            let (pattern, _reason) = rest.split_once('\t').unwrap_or((rest, ""));
            Some((kind.to_string(), pattern.to_string()))
        })
        .collect()
}

#[test]
fn local_text_matches_monday_for_every_real_cell() {
    let samples = goldens::samples().expect("load recorded board samples");
    let (users, teams) = goldens::people().expect("load recorded users");
    let mut ctx = FmtCtx::new(users, teams);
    ctx.this_year = 2026;
    ctx.utc_offset_minutes = goldens::utc_offset_minutes().expect("timezone");
    let allow = allowed();

    let mut checked: BTreeMap<String, usize> = BTreeMap::new();
    let mut skipped: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures = Vec::new();
    for s in &samples {
        let kind = ColumnKind::from_api(&s.kind);
        if text_is_server_only(kind) {
            *skipped.entry(s.kind.clone()).or_default() += 1;
            continue;
        }
        let v = parse(kind, s.value.as_deref(), s.display_value.as_deref());
        let ours = monday_text(kind, &v, &ColumnSettings::parse(&s.settings), &ctx);
        if ours == s.text {
            *checked.entry(s.kind.clone()).or_default() += 1;
        } else if allow
            .iter()
            .any(|(k, p)| *k == s.kind && (p == "*" || s.text.contains(p.as_str())))
        {
            *skipped.entry(format!("{} (allowed)", s.kind)).or_default() += 1;
        } else {
            failures.push(format!(
                "{} board {} item {} column {}: monday {:?}, ours {:?} (value {:?})",
                s.kind, s.board, s.item, s.column, s.text, ours, s.value
            ));
        }
    }
    println!("matched: {checked:?}\nskipped: {skipped:?}");
    let mut by_kind: BTreeMap<&str, usize> = BTreeMap::new();
    for f in &failures {
        *by_kind
            .entry(f.split(' ').next().unwrap_or("?"))
            .or_default() += 1;
    }
    println!("failures by type: {by_kind:?}");
    let total: usize = checked.values().sum();
    assert!(total > 1000, "only {total} cells checked");
    assert!(
        failures.is_empty(),
        "{} of {} cells differ from monday:\n{}",
        failures.len(),
        total + failures.len(),
        {
            let mut shown: BTreeMap<String, usize> = BTreeMap::new();
            failures
                .iter()
                .filter(|f| {
                    let k = f.split(' ').next().unwrap_or("").to_string();
                    let n = shown.entry(k).or_default();
                    *n += 1;
                    *n <= 4
                })
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        }
    );
}
