//! Exporting the checked tasks: to a spreadsheet, a document, a chat, or a file.
//!
//! Four ways out, one per place the tasks usually go:
//! - **Copy for a spreadsheet**: tab-separated, so a paste into Excel, Google Sheets
//!   or Numbers fills one cell per value.
//! - **Copy as a Markdown table**: GitHub, Notion, Linear and most docs draw it.
//! - **Copy as a list**: one line per task with its link, for Slack or email,
//!   where tables don't show.
//! - **Save as CSV**: a file to keep or send.

use std::collections::HashMap;

use gpui::{ClipboardItem, Context, SharedString, Window};
use tuesday_core::Id;

use super::{BoardView, bulk::plural};
use crate::{editors, prepared::PreparedBoard};

/// The checked tasks as a table: column titles, then one row of text per task.
pub struct Table {
    pub head: Vec<String>,
    pub rows: Vec<Vec<String>>,
    /// The task's monday link, per row, when the account is known.
    pub links: Vec<Option<String>>,
}

/// Build the table, in board order. Tasks and subtasks have different columns;
/// a column shared by title is one column, and a row leaves the others blank.
pub fn table(data: &PreparedBoard, ids: &[Id], account_slug: Option<&str>) -> Table {
    let mut ix: Vec<usize> = ids
        .iter()
        .filter_map(|id| data.by_id.get(id).copied())
        .collect();
    ix.sort_unstable();
    let group_of: HashMap<usize, &str> = data
        .groups
        .iter()
        .flat_map(|g| g.items.iter().map(move |&i| (i, g.title.as_ref())))
        .collect();
    let any_sub = ix.iter().any(|&i| data.items[i].parent.is_some());
    let mut head: Vec<String> = vec!["Name".into(), "Group".into()];
    if any_sub {
        head.push("Parent task".into());
    }
    let fixed = head.len();
    let mut titles: Vec<SharedString> = vec![];
    for &i in &ix {
        for c in data.columns_for(&data.items[i]) {
            if !titles.contains(&c.title) {
                titles.push(c.title.clone());
            }
        }
    }
    head.extend(titles.iter().map(|t| t.to_string()));
    let mut rows = vec![];
    let mut links = vec![];
    for &i in &ix {
        let it = &data.items[i];
        let parent = it.parent.and_then(|p| data.by_id.get(&p).copied());
        let group = group_of
            .get(&parent.unwrap_or(i))
            .copied()
            .unwrap_or_default();
        let mut row = vec![String::new(); head.len()];
        row[0] = it.name.to_string();
        row[1] = group.to_string();
        if any_sub {
            row[2] = parent
                .map(|p| data.items[p].name.to_string())
                .unwrap_or_default();
        }
        for (c, v) in data.columns_for(it).iter().zip(&it.values) {
            if let Some(n) = titles.iter().position(|t| *t == c.title) {
                row[fixed + n] = crate::prepared::cell(c.kind, v, &c.settings, &data.ctx)
                    .text
                    .to_string();
            }
        }
        rows.push(row);
        links.push(account_slug.filter(|s| !s.is_empty()).map(|slug| {
            format!(
                "https://{slug}.monday.com/boards/{}/pulses/{}",
                it.board_id, it.id
            )
        }));
    }
    Table { head, rows, links }
}

/// One line for a spreadsheet cell: no tabs or line breaks inside.
fn flat(s: &str) -> String {
    s.split(['\t', '\n', '\r']).collect::<Vec<_>>().join(" ")
}

/// Names come from monday, where anyone on the board can type `=HYPERLINK(…)`.
/// A spreadsheet runs a cell starting with `=`, `+`, `-` or `@` as a formula, so
/// such text gets a leading `'` (shown as text). Plain numbers like -3 stay.
fn neutralize(s: &str) -> String {
    // Leading quotes too: a spreadsheet unwraps `"=1+1"` and then runs it.
    let risky = s
        .trim_start_matches(|c: char| c.is_whitespace() || c == '"')
        .starts_with(['=', '+', '-', '@'])
        || s.starts_with(['\t', '\r', '\n']);
    if risky && s.trim().parse::<f64>().is_err() {
        format!("'{s}")
    } else {
        s.to_string()
    }
}

/// One spreadsheet cell: made safe, and quoted when it holds a quote, so the paste
/// keeps the quotes as text instead of reading them as the cell's wrapping.
fn tsv_field(c: &str) -> String {
    let s = neutralize(&flat(c));
    if s.contains('"') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s
    }
}

/// Tab-separated, for a paste into a spreadsheet.
pub fn tsv(t: &Table) -> String {
    std::iter::once(&t.head)
        .chain(&t.rows)
        .map(|r| {
            r.iter()
                .map(|c| tsv_field(c))
                .collect::<Vec<_>>()
                .join("\t")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Comma-separated, quoted where needed (RFC 4180).
pub fn csv(t: &Table) -> String {
    let field = |s: &String| {
        let s = neutralize(s);
        if s.contains([',', '"', '\n', '\r']) {
            format!("\"{}\"", s.replace('"', "\"\""))
        } else {
            s
        }
    };
    std::iter::once(&t.head)
        .chain(&t.rows)
        .map(|r| r.iter().map(field).collect::<Vec<_>>().join(","))
        .collect::<Vec<_>>()
        .join("\r\n")
        + "\r\n"
}

/// A Markdown table; the name links to the task when the link is known.
pub fn markdown(t: &Table) -> String {
    let cell = |s: &str| flat(s).replace('|', "\\|");
    let mut out = format!(
        "| {} |\n|{}\n",
        t.head
            .iter()
            .map(|h| cell(h))
            .collect::<Vec<_>>()
            .join(" | "),
        " --- |".repeat(t.head.len())
    );
    for (row, link) in t.rows.iter().zip(&t.links) {
        let cells: Vec<String> = row
            .iter()
            .enumerate()
            .map(|(n, c)| match (n, link) {
                (0, Some(l)) => format!("[{}]({l})", cell(c).replace(']', "\\]")),
                _ => cell(c),
            })
            .collect();
        out += &format!("| {} |\n", cells.join(" | "));
    }
    out
}

/// One line per task, its link under it: for a chat or an email.
pub fn list(t: &Table) -> String {
    let status = t.head.iter().position(|h| h == "Status");
    t.rows
        .iter()
        .zip(&t.links)
        .map(|(row, link)| {
            let mut line = format!("• {}", flat(&row[0]));
            if let Some(s) = status.map(|n| &row[n]).filter(|s| !s.is_empty()) {
                line += &format!(" ({})", flat(s));
            }
            if let Some(l) = link {
                line += &format!("\n  {l}");
            }
            line
        })
        .collect::<Vec<_>>()
        .join("\n")
}

const CHOICES: [&str; 4] = [
    "Copy for a spreadsheet",
    "Copy as a Markdown table",
    "Copy as a list (Slack, email)",
    "Save as CSV…",
];

impl BoardView {
    /// The export menu for the checked tasks.
    pub(super) fn bulk_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<Id> = self.checked.iter().copied().collect();
        if ids.is_empty() {
            return;
        }
        let items = CHOICES
            .iter()
            .map(|c| editors::ChoiceItem::new(*c))
            .collect();
        let at = self.bulk_menu_point(window);
        self.editor = Some(editors::open_choice(
            items,
            &format!("Export {}…", plural(ids.len())),
            at,
            window,
            cx,
            move |this: &mut Self, chosen, _, cx| {
                this.editor = None;
                this.refocus = true;
                if let Some(choice) = chosen {
                    this.export(&ids, choice, cx);
                }
                cx.notify();
            },
        ));
        cx.notify();
    }

    fn export(&mut self, ids: &[Id], choice: usize, cx: &mut Context<Self>) {
        let slug = self.store.account().ok().flatten().map(|a| a.slug);
        let t = table(&self.data, ids, slug.as_deref());
        let n = t.rows.len();
        let copied = |text: String, what: &str, cx: &mut Context<Self>| {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            cx.emit(super::BoardEvent::Notice(format!(
                "Copied {} {what}.",
                plural(n)
            )));
        };
        match choice {
            0 => copied(tsv(&t), "for a spreadsheet", cx),
            1 => copied(markdown(&t), "as a Markdown table", cx),
            2 => copied(list(&t), "as a list", cx),
            _ => {
                let text = csv(&t);
                let name = format!("{}.csv", flat(&self.data.board.name).replace('/', "-"));
                let dir = dirs_downloads();
                let path = cx.prompt_for_new_path(&dir, Some(&name));
                cx.spawn(async move |this, cx| {
                    let Ok(Ok(Some(path))) = path.await else {
                        return;
                    };
                    let result = std::fs::write(&path, text);
                    this.update(cx, |_, cx| {
                        cx.emit(super::BoardEvent::Notice(match result {
                            Ok(()) => format!("Saved {} to {}.", plural(n), path.display()),
                            Err(e) => format!("Could not save the file: {e}"),
                        }))
                    })
                    .ok();
                })
                .detach();
            }
        }
    }
}

/// The Downloads folder, where a save starts.
fn dirs_downloads() -> std::path::PathBuf {
    std::env::var_os("HOME")
        .map(|h| std::path::PathBuf::from(h).join("Downloads"))
        .unwrap_or_else(|| std::path::PathBuf::from("."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> Table {
        Table {
            head: vec!["Name".into(), "Group".into(), "Status".into()],
            rows: vec![
                vec![
                    "Fix login, again".into(),
                    "Ada Lovelace".into(),
                    "Done".into(),
                ],
                vec![
                    "Say \"hi\"\tthen | go".into(),
                    "Ada Lovelace".into(),
                    "".into(),
                ],
            ],
            links: vec![Some("https://x.monday.com/boards/1/pulses/2".into()), None],
        }
    }

    #[test]
    fn spreadsheets_never_run_a_name_as_a_formula() {
        for bad in ["=HYPERLINK(\"x\")", "+1+1", "-cmd", "@SUM(A1)", " =1"] {
            assert_eq!(neutralize(bad), format!("'{bad}"));
        }
        assert_eq!(neutralize("-3.5"), "-3.5");
        assert_eq!(neutralize("\"=1+1\""), "'\"=1+1\"");
        let quoted = Table {
            head: vec!["Name".into()],
            rows: vec![vec!["\"=1+1\"".into()]],
            links: vec![None],
        };
        assert!(tsv(&quoted).ends_with("\"'\"\"=1+1\"\"\""));
        assert_eq!(neutralize("Fix login"), "Fix login");
        let t = Table {
            head: vec!["Name".into()],
            rows: vec![vec!["=1+1".into()]],
            links: vec![None],
        };
        assert!(tsv(&t).ends_with("'=1+1"));
        assert!(csv(&t).contains("'=1+1"));
    }

    #[test]
    fn spreadsheet_text_keeps_one_value_per_cell() {
        let s = tsv(&t());
        assert_eq!(s.lines().count(), 3);
        assert_eq!(s.lines().nth(2).unwrap().split('\t').count(), 3);
    }

    #[test]
    fn csv_quotes_commas_and_quotes() {
        let s = csv(&t());
        assert!(s.contains("\"Fix login, again\""));
        assert!(s.contains("\"Say \"\"hi\"\"\tthen | go\""));
    }

    #[test]
    fn markdown_escapes_pipes_and_links_names() {
        let s = markdown(&t());
        assert!(s.contains("[Fix login, again](https://x.monday.com/boards/1/pulses/2)"));
        assert!(s.contains("then \\| go"));
        assert_eq!(s.lines().nth(1).unwrap(), "| --- | --- | --- |");
    }

    #[test]
    fn a_list_shows_status_and_link() {
        let s = list(&t());
        assert!(s.starts_with("• Fix login, again (Done)\n  https://x.monday.com"));
        assert!(s.ends_with("• Say \"hi\" then | go"));
    }
}
