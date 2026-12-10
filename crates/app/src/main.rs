//! Tuesday: a fast, lean monday.com client. See docs/plan.md.
//!
//! `TUESDAY_SELFCHECK=1 cargo run -p tuesday-app` opens the window, checks that real
//! Google Sans Flex text is being drawn, prints the result and quits (exit code 1 on failure).

use gpui::{
    App, Bounds, Context, FontWeight, SharedString, TextRun, Window, WindowBounds, WindowOptions,
    div, font, prelude::*, px, size,
};
use gpui_platform::application;
use tuesday_ui::theme::{ActiveTheme, space, text_size};

struct Shell {
    self_check: bool,
    checked: bool,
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

        let theme = cx.theme().clone();
        let sample = |label: &'static str, size, weight| {
            div()
                .text_size(size)
                .font_weight(weight)
                .child(SharedString::from(label))
        };

        div()
            .size_full()
            .flex()
            .bg(theme.bg)
            .text_color(theme.text)
            .font_family(theme.font_family)
            .text_size(text_size::BODY)
            .child(
                div()
                    .w(theme.sidebar_width)
                    .h_full()
                    .bg(theme.surface)
                    .border_r_1()
                    .border_color(theme.border)
                    .p(space::L)
                    .flex()
                    .flex_col()
                    .gap(space::S)
                    .child(sample("Tuesday", text_size::HEADER, FontWeight::SEMIBOLD))
                    .child(
                        div()
                            .text_color(theme.text_muted)
                            .text_size(text_size::META)
                            .child("Workspaces load in M1"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .p(space::XXL)
                    .flex()
                    .flex_col()
                    .gap(space::M)
                    .child(sample(
                        "Client board",
                        text_size::TITLE,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(sample(
                        "Group title · SemiBold 16",
                        text_size::HEADER,
                        FontWeight::SEMIBOLD,
                    ))
                    .child(sample(
                        "Task name · Medium 13",
                        text_size::CELL,
                        FontWeight::MEDIUM,
                    ))
                    .child(sample(
                        "Body text · Regular 14",
                        text_size::BODY,
                        FontWeight::NORMAL,
                    ))
                    .child(
                        div()
                            .text_color(theme.text_muted)
                            .text_size(text_size::META)
                            .child("Meta · Regular 12 · 1,671 tasks · 28 groups"),
                    )
                    .child(
                        div()
                            .mt(space::L)
                            .px(space::M)
                            .py(space::XS)
                            .rounded(px(4.))
                            .bg(theme.accent)
                            .text_color(gpui::white())
                            .font_weight(FontWeight::BOLD)
                            .child("Bold 14 on accent"),
                    ),
            )
    }
}

fn main() {
    let self_check = std::env::var("TUESDAY_SELFCHECK").is_ok();
    application().run(move |cx: &mut App| {
        if let Err(error) = tuesday_ui::init(cx) {
            eprintln!("could not start Tuesday: {error:#}");
            cx.quit();
            return;
        }
        let bounds = Bounds::centered(None, size(px(1200.), px(780.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            move |_, cx| {
                cx.new(|_| Shell {
                    self_check,
                    checked: false,
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
