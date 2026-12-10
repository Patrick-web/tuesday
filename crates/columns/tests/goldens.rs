//! M0: the harness loads the real examples. From M1 on, every example's local
//! formatting is compared with monday.com's `text` here.

#[test]
fn golden_examples_load() {
    let goldens = tuesday_columns::goldens::load().expect("load column examples");
    let examples: usize = goldens.values().map(Vec::len).sum();
    assert!(
        goldens.len() >= 20,
        "expected 20+ column types, got {}",
        goldens.len()
    );
    for kind in [
        "status",
        "people",
        "date",
        "text",
        "long_text",
        "numbers",
        "timeline",
        "dropdown",
    ] {
        assert!(goldens.contains_key(kind), "no examples for `{kind}`");
    }
    println!("{} column types, {examples} examples", goldens.len());
}
