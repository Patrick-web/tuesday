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

    /// Text boxes share one size: `Input::new` only in fields.rs.
    #[test]
    fn text_boxes_come_from_fields() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = vec![];
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                } else if path.extension().is_some_and(|e| e == "rs")
                    && !path.ends_with("fields.rs")
                    && !path.ends_with("ui_rules.rs")
                    && std::fs::read_to_string(&path)
                        .unwrap()
                        .contains("Input::new(")
                {
                    found.push(path.display().to_string());
                }
            }
        }
        assert!(
            found.is_empty(),
            "use crate::fields::text_box / search_box instead of Input::new in:\n{}",
            found.join("\n")
        );
    }

    /// A kit menu given a plain `Vec` ignores what you type in its search box;
    /// only a `SearchableVec` filters. Every Select and Combobox must use one.
    #[test]
    fn menus_filter_as_you_type() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = vec![];
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("ui_rules.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for bad in [
                    "SelectState<Vec<",
                    "ComboboxState<Vec<",
                    "SelectEvent<Vec<",
                    "ComboboxEvent<Vec<",
                ] {
                    if text.contains(bad) {
                        found.push(format!("{}: {bad}", path.display()));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "use SearchableVec for menu items in:\n{}",
            found.join("\n")
        );
    }

    /// The kit sends `InputEvent::Blur` also when another app comes to the front.
    /// A box that saves on blur must first check that focus really left it, or
    /// switching apps to copy something saves a half-typed name.
    #[test]
    fn switching_apps_does_not_save_a_text_box() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = vec![];
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("ui_rules.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                for (n, line) in text.lines().enumerate() {
                    if line.contains("InputEvent::Blur") && !line.contains("really_left") {
                        found.push(format!("{}:{}", path.display(), n + 1));
                    }
                }
            }
        }
        assert!(
            found.is_empty(),
            "check really_left(..) before saving on blur:\n{}",
            found.join("\n")
        );
    }

    /// GPUI lets the last binding of a key win without a word, so a key bound twice
    /// in one context leaves the first action dead (`x` once both checked a row and
    /// folded its group).
    #[test]
    fn no_key_is_bound_twice() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = vec![];
        let mut stack = vec![dir];
        while let Some(d) = stack.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                if path.extension().is_none_or(|e| e != "rs") || path.ends_with("ui_rules.rs") {
                    continue;
                }
                let text = std::fs::read_to_string(&path).unwrap();
                let mut seen = std::collections::HashMap::new();
                for line in text.lines() {
                    let Some(rest) = line.trim().strip_prefix("KeyBinding::new(\"") else {
                        continue;
                    };
                    let Some((key, rest)) = rest.split_once('"') else {
                        continue;
                    };
                    let rest = rest.trim_end_matches([',', ')', ' ']);
                    let context = rest.rsplit(',').next().unwrap_or("").trim().to_string();
                    if let Some(first) = seen.insert((key.to_string(), context), line.trim()) {
                        found.push(format!("{}: {first} / {}", path.display(), line.trim()));
                    }
                }
            }
        }
        assert!(found.is_empty(), "keys bound twice:\n{}", found.join("\n"));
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
