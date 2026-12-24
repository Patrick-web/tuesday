//! The repo's UI rule (see CLAUDE.md): GPUI Kit components first. This test fails if
//! a home-made component the kit replaced comes back.

#[cfg(test)]
mod tests {
    use std::path::Path;

    /// Home-made components replaced by GPUI Kit ones, and what to use instead.
    const REPLACED: &[(&str, &str)] = &[
        (
            "TextInput",
            "gpui_kit::component::input::{InputState, Input}",
        ),
        ("struct Picker", "kit Select / Combobox / Command"),
        ("PickerItem", "cell_pickers::Choice or editors::ChoiceItem"),
    ];

    fn scan(dir: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                scan(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("ui_rules.rs")
            {
                let text = std::fs::read_to_string(&path).unwrap();
                for (name, instead) in REPLACED {
                    if text.contains(name) {
                        found.push(format!("{}: {name} (use {instead})", path.display()));
                    }
                }
            }
        }
    }

    #[test]
    fn ui_uses_gpui_kit() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut found = vec![];
        scan(&crates.join("app/src"), &mut found);
        scan(&crates.join("ui/src"), &mut found);
        assert!(found.is_empty(), "GPUI Kit first:\n{}", found.join("\n"));
    }
}
