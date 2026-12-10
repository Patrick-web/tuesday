//! `TUESDAY_SELFCHECK=1`: open a window, check that real Google Sans Flex text is drawn,
//! print the result and quit (exit code 1 on failure). Run by scripts/check.sh.

use gpui::{Context, FontWeight, TextRun, Window, div, font, prelude::*, px};

pub struct Shell {
    pub self_check: bool,
    pub checked: bool,
}

impl Shell {
    /// Text set in different fonts or weights must measure differently. If it doesn't,
    /// GPUI is using its placeholder text system (the `font-kit` feature is missing) or
    /// the font failed to load (see docs/spike-gpui-2026-12-10.md).
    fn font_check(window: &mut Window) -> Result<String, String> {
        let text = "Redesign the booking quote pages";
        let width = |family: &'static str, weight: FontWeight| {
            let run = TextRun {
                len: text.len(),
                font: gpui::Font {
                    weight,
                    ..font(family)
                },
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .layout_line(text, px(16.), &[run], None)
                .width
        };
        let regular = width(tuesday_ui::fonts::FAMILY, FontWeight::NORMAL);
        let semibold = width(tuesday_ui::fonts::FAMILY, FontWeight::SEMIBOLD);
        let helvetica = width("Helvetica", FontWeight::NORMAL);
        let summary = format!("regular={regular:?} semibold={semibold:?} helvetica={helvetica:?}");
        if regular == helvetica {
            return Err(format!("Google Sans Flex is not in use ({summary})"));
        }
        if regular == semibold {
            return Err(format!("font weights are not applied ({summary})"));
        }
        Ok(summary)
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.self_check && !self.checked {
            self.checked = true;
            match Self::font_check(window) {
                Ok(summary) => println!("SELFCHECK ok: real Google Sans Flex text ({summary})"),
                Err(problem) => {
                    eprintln!("SELFCHECK failed: {problem}");
                    std::process::exit(1);
                }
            }
            cx.quit();
        }

        div()
    }
}
