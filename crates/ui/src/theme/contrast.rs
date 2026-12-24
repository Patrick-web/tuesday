//! WCAG 2 contrast ratios, so each theme is checked against a standard rather than by
//! eye. <https://www.w3.org/TR/WCAG21/#dfn-contrast-ratio>

use gpui::{Hsla, Rgba};

/// Relative luminance of an opaque colour (0 black to 1 white).
pub fn luminance(c: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = c.into();
    let lin = |v: f32| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}

/// Contrast ratio between two opaque colours, from 1 (same) to 21 (black on white).
pub fn ratio(a: Hsla, b: Hsla) -> f32 {
    let (x, y) = (luminance(a), luminance(b));
    let (hi, lo) = if x > y { (x, y) } else { (y, x) };
    (hi + 0.05) / (lo + 0.05)
}

/// Text colour for a label filled with `fill`: white or near-black, whichever has
/// more contrast. monday draws white on every label, which is hard to read on light
/// ones (white on yellow is about 1.6:1).
pub fn ink_on(fill: Hsla) -> Hsla {
    let white: Hsla = gpui::rgb(0xFFFFFF).into();
    let dark: Hsla = gpui::rgb(0x1B1B1F).into();
    if ratio(white, fill) >= ratio(dark, fill) {
        white
    } else {
        dark
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::defs::{builtin, parse_hex};

    #[test]
    fn known_ratios() {
        let w = parse_hex("#FFFFFF").unwrap();
        let k = parse_hex("#000000").unwrap();
        assert!((ratio(w, k) - 21.0).abs() < 0.01);
        assert!((ratio(w, w) - 1.0).abs() < 0.001);
    }

    #[test]
    fn ink_is_dark_on_light_labels_and_white_on_dark_ones() {
        let yellow = parse_hex("#FFCB00").unwrap();
        let navy = parse_hex("#225091").unwrap();
        assert!(luminance(ink_on(yellow)) < 0.1);
        assert!(luminance(ink_on(navy)) > 0.9);
    }

    #[test]
    fn avatar_initials_are_readable_on_every_avatar_colour() {
        for name in [
            "Ada", "Bo", "Cy", "Di", "Ed", "Flo", "Gus", "Hal", "Ivy", "Jo", "Kit",
        ] {
            let bg = crate::theme::avatar_color(name);
            assert!(
                ratio(ink_on(bg), bg) >= 4.5,
                "{name}: {}",
                ratio(ink_on(bg), bg)
            );
        }
    }

    /// The thresholds every theme must meet:
    /// - body text 7:1 (WCAG AAA);
    /// - muted text 4.5:1 (AA);
    /// - accent and focus ring 3:1 against the window (non-text);
    /// - text on the accent fill 3:1;
    /// - hover and selection visibly apart from plain rows.
    #[test]
    fn every_theme_meets_contrast() {
        let mut failures = vec![];
        for t in builtin() {
            let c = &t.colors;
            let mut need = |what: &str, a: Hsla, b: Hsla, min: f32| {
                let r = ratio(a, b);
                if r < min {
                    failures.push(format!("{}: {what} is {r:.2}:1, needs {min}:1", t.name));
                }
            };
            need("text on bg", c.text, c.bg, 7.0);
            need("text on rows", c.text, c.surface, 7.0);
            need("text on selected", c.text, c.selected, 7.0);
            need("muted on bg", c.text_muted, c.bg, 4.5);
            need("muted on rows", c.text_muted, c.surface, 4.5);
            need("muted on popover", c.text_muted, c.popover, 4.5);
            need("accent on bg", c.accent, c.bg, 3.0);
            need("focus ring on rows", c.focus_ring, c.surface, 3.0);
            need("text on accent", c.on_fill, c.accent, 3.0);
            need("selected vs rows", c.selected, c.surface, 1.15);
            need("hover vs rows", c.raised, c.surface, 1.05);
        }
        assert!(failures.is_empty(), "\n{}", failures.join("\n"));
    }
}

/// Views must use theme roles, never colour literals, so every theme covers the whole
/// app. Scans the UI and app sources.
#[cfg(test)]
mod no_raw_colours {
    use std::path::Path;

    /// Files allowed to name colours: the theme itself, and the font self-check, which
    /// draws in a window of its own before any theme exists.
    const ALLOWED: &[&str] = &["ui/src/theme/", "app/src/selfcheck.rs"];
    const PATTERNS: &[&str] = &["rgb(0x", "rgba(0x", "hsla(", "white()", "black()"];

    fn scan(dir: &Path, found: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                scan(&path, found);
                continue;
            }
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let shown = path.to_string_lossy().replace('\\', "/");
            if ALLOWED.iter().any(|a| shown.contains(a)) {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            for (n, line) in text.lines().enumerate() {
                // Transparent is "no colour", the same in every theme.
                let code = line
                    .split("//")
                    .next()
                    .unwrap_or("")
                    .replace("transparent_black()", "");
                if PATTERNS.iter().any(|p| code.contains(p)) {
                    found.push(format!("{shown}:{}: {}", n + 1, line.trim()));
                }
            }
        }
    }

    #[test]
    fn views_use_theme_roles() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut found = vec![];
        scan(&crates.join("ui/src"), &mut found);
        scan(&crates.join("app/src"), &mut found);
        assert!(
            found.is_empty(),
            "use a theme role (cx.theme().<role>) instead of a colour:\n{}",
            found.join("\n")
        );
    }
}
