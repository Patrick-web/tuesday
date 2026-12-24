//! Board search: forgiving name matching with the matched letters, scored so the best
//! match comes first.
//!
//! Every word typed must match. A word matches best at the start of a word in the
//! name, then anywhere as a run of letters, and last as letters in order with gaps
//! ("rgstr" finds "Registration"), the way fzf and Sublime rank matches. Gapped
//! matches need 3+ letters, start at a word and can't spread far, so they stay precise.

/// A name that matched: how well, and which characters (indexes into the name's chars)
/// to highlight.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub score: i32,
    pub chars: Vec<usize>,
}

/// The query, split into lowercased words.
pub fn words(query: &str) -> Vec<Vec<char>> {
    query
        .split_whitespace()
        .map(|w| w.chars().flat_map(char::to_lowercase).collect())
        .collect()
}

/// Match a name against the query's words; `None` if any word is missing.
pub fn find(name: &str, words: &[Vec<char>]) -> Option<Hit> {
    if words.is_empty() {
        return None;
    }
    // One lowercase char per original char, so indexes line up with the name.
    let lower: Vec<char> = name
        .chars()
        .map(|c| c.to_lowercase().next().unwrap_or(c))
        .collect();
    let mut score = 0;
    let mut chars = vec![];
    for w in words {
        let (s, at) = word(&lower, w)?;
        score += s;
        chars.extend(at);
    }
    chars.sort_unstable();
    chars.dedup();
    // Between equal matches, shorter names are closer to what was typed.
    score -= (lower.len() / 20) as i32;
    Some(Hit { score, chars })
}

fn starts_word(s: &[char], i: usize) -> bool {
    i == 0 || !s[i - 1].is_alphanumeric()
}

/// The best match of one word: (score, matched char indexes).
fn word(s: &[char], w: &[char]) -> Option<(i32, Vec<usize>)> {
    let n = w.len();
    if n == 0 || n > s.len() {
        return None;
    }
    // A run of letters: best at a word start, and better still as a whole word.
    let mut best: Option<(i32, usize)> = None;
    for i in 0..=s.len() - n {
        if s[i..i + n] == *w {
            let mut sc = 60;
            if starts_word(s, i) {
                sc = 100;
                if i + n == s.len() || !s[i + n].is_alphanumeric() {
                    sc = 120;
                }
            }
            if best.is_none_or(|(b, _)| sc > b) {
                best = Some((sc, i));
            }
        }
    }
    if let Some((sc, i)) = best {
        return Some((sc, (i..i + n).collect()));
    }
    // Letters in order, with gaps: only for 3+ letters, and not spread too thin.
    if n < 3 {
        return None;
    }
    let mut best: Option<(i32, Vec<usize>)> = None;
    // Gapped matches start at a word, so letters scattered across words don't count.
    for start in (0..s.len()).filter(|&i| s[i] == w[0] && starts_word(s, i)) {
        let mut at = vec![start];
        let mut j = start + 1;
        for &c in &w[1..] {
            while j < s.len() && s[j] != c {
                j += 1;
            }
            if j == s.len() {
                break;
            }
            at.push(j);
            j += 1;
        }
        if at.len() < n {
            break; // later starts can't do better
        }
        let span = at[n - 1] - at[0] + 1;
        // The gaps together can't be longer than the word typed.
        if span > n * 2 {
            continue;
        }
        let gaps = (span - n) as i32;
        let sc = 40 - gaps * 2 + if starts_word(s, start) { 10 } else { 0 };
        if best.as_ref().is_none_or(|(b, _)| sc > *b) {
            best = Some((sc, at));
        }
    }
    best.filter(|(sc, _)| *sc > 0)
}

/// A name with its matched letters marked, as find-in-page does.
pub fn highlighted(
    name: &gpui::SharedString,
    hit: Option<&Hit>,
    theme: &tuesday_ui::Theme,
) -> gpui::AnyElement {
    use gpui::{FontWeight, HighlightStyle, IntoElement, StyledText};
    let Some(hit) = hit.filter(|h| !h.chars.is_empty()) else {
        return name.clone().into_any_element();
    };
    // Char indexes to byte ranges, joining neighbours into runs.
    let starts: Vec<usize> = name.char_indices().map(|(b, _)| b).collect();
    let end_of = |c: usize| starts.get(c + 1).copied().unwrap_or(name.len());
    let mut ranges: Vec<std::ops::Range<usize>> = vec![];
    for &c in &hit.chars {
        let (s, e) = (starts[c], end_of(c));
        match ranges.last_mut() {
            Some(r) if r.end == s => r.end = e,
            _ => ranges.push(s..e),
        }
    }
    let style = HighlightStyle {
        background_color: Some(theme.accent.opacity(0.28)),
        font_weight: Some(FontWeight::SEMIBOLD),
        ..Default::default()
    };
    StyledText::new(name.clone())
        .with_highlights(ranges.into_iter().map(|r| (r, style)))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(name: &str, q: &str) -> Option<Hit> {
        find(name, &words(q))
    }

    #[test]
    fn every_word_must_match() {
        assert!(hit("Fix the redirect loop", "redirect fix").is_some());
        assert!(hit("Fix the redirect loop", "redirect cache").is_none());
        assert!(hit("Anything", "").is_none());
    }

    #[test]
    fn word_starts_beat_middles_and_gaps() {
        let start = hit("Registration form", "reg").unwrap().score;
        let middle = hit("Deregistered", "reg").unwrap().score;
        let gaps = hit("Registration", "rgstr").unwrap().score;
        assert!(start > middle && middle > gaps, "{start} {middle} {gaps}");
        assert_eq!(hit("Registration", "rgstr").unwrap().chars, [0, 2, 4, 5, 6]);
    }

    #[test]
    fn short_or_scattered_gaps_do_not_match() {
        assert!(hit("Registration", "rg").is_none(), "gaps need 3+ letters");
        assert!(
            hit("a long name where letters are far apart", "lfp").is_none(),
            "too spread out"
        );
    }

    #[test]
    fn letters_scattered_across_words_do_not_match() {
        assert!(hit("Chris needs to approve holds", "role").is_none());
        assert!(hit("Roles cleanup", "role").is_some());
    }

    #[test]
    fn highlights_line_up_with_accented_names() {
        let h = hit("Émile Zola", "zola").unwrap();
        assert_eq!(h.chars, [6, 7, 8, 9]);
        assert!(hit("ÉMILE", "émile").is_some());
    }
}
