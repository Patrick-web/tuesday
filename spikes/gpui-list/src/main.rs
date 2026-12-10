//! Spike: can GPUI draw a monday-style board with 100,000 tasks smoothly?
//!
//! Run interactively:  cargo run --release
//! Benchmark:          TUESDAY_BENCH=1 TUESDAY_TASKS=100000 cargo run --release
//!
//! Bench mode scrolls the list by a fixed step on every frame (a fast fling, so
//! fresh rows are built each frame), records frame intervals and the time spent
//! building rows, then prints stats and quits.

use std::{cell::RefCell, rc::Rc, time::Instant};

use gpui::{
    App, Bounds, Context, SharedString, Window, WindowBounds, WindowOptions, div, point,
    prelude::*, px, rgb, size, uniform_list, UniformListScrollHandle,
};
use gpui_platform::application;

const ROW_H: f32 = 36.0;

#[derive(Clone, Copy)]
struct Label {
    name: &'static str,
    color: u32,
}

const PRIORITY: [Label; 4] = [
    Label { name: "Critical", color: 0x333333 },
    Label { name: "High", color: 0xfdab3d },
    Label { name: "Medium", color: 0x579bfc },
    Label { name: "Low", color: 0x9cd326 },
];
const STATUS: [Label; 5] = [
    Label { name: "Working on it", color: 0xfdab3d },
    Label { name: "Done", color: 0x00c875 },
    Label { name: "Stuck", color: 0xdf2f4a },
    Label { name: "In review", color: 0xa25ddc },
    Label { name: "", color: 0x3a3f55 },
];
const SYSTEM: [Label; 4] = [
    Label { name: "Console", color: 0x4e6e9e },
    Label { name: "Customer portal", color: 0x9aadea },
    Label { name: "Owner Portal", color: 0x784bd1 },
    Label { name: "Nexus", color: 0x175a63 },
];
const OWNERS: [&str; 6] = ["PK", "JK", "MN", "GA", "SO", "TB"];
const WORDS: [&str; 16] = [
    "Redesign", "booking", "quote", "pages", "fix", "audit", "issues", "portal", "sync",
    "reports", "client", "payments", "list", "search", "header", "filters",
];

struct Task {
    name: SharedString,
    priority: u8,
    status: u8,
    system: u8,
    owner: u8,
    date: SharedString,
    notes: SharedString,
}

enum Row {
    Group { title: SharedString, color: u32, count: usize },
    Task(usize),
}

struct Stats {
    started: Instant,
    first_frame: Option<f64>,
    last_frame: Option<Instant>,
    intervals: Vec<f64>,
    build_times: Vec<f64>,
}

struct Board {
    tasks: Vec<Task>,
    rows: Rc<Vec<Row>>,
    scroll: UniformListScrollHandle,
    bench: bool,
    bench_frames: usize,
    stats: Rc<RefCell<Stats>>,
}

fn generate(n: usize) -> (Vec<Task>, Vec<Row>) {
    // Cheap deterministic pseudo-random numbers, no extra crates.
    let mut seed: u64 = 0x5eed;
    let mut rnd = move |m: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % m as u64) as usize
    };
    let mut tasks = Vec::with_capacity(n);
    let mut rows = Vec::with_capacity(n + n / 250 + 1);
    let group_colors = [0xe2445c, 0x579bfc, 0x00c875, 0xfdab3d, 0xa25ddc, 0x66ccff];
    let mut g = 0;
    while tasks.len() < n {
        let size = (50 + rnd(450)).min(n - tasks.len());
        rows.push(Row::Group {
            title: format!("Group {} · {}", g + 1, WORDS[rnd(16)]).into(),
            color: group_colors[g % group_colors.len()],
            count: size,
        });
        for _ in 0..size {
            let words = 3 + rnd(8);
            let name: Vec<&str> = (0..words).map(|_| WORDS[rnd(16)]).collect();
            let i = tasks.len();
            tasks.push(Task {
                name: format!("{} #{}", name.join(" "), i + 1).into(),
                priority: rnd(4) as u8,
                status: rnd(5) as u8,
                system: rnd(4) as u8,
                owner: rnd(6) as u8,
                date: format!("Nov {}", 1 + rnd(30)).into(),
                notes: format!("HOW TO TEST open the {} page and check the {}", WORDS[rnd(16)], WORDS[rnd(16)]).into(),
            });
            rows.push(Row::Task(i));
        }
        g += 1;
    }
    (tasks, rows)
}

fn pill(label: Label, w: f32) -> impl IntoElement {
    div()
        .w(px(w))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(label.color))
        .text_color(rgb(0xffffff))
        .text_sm()
        .overflow_hidden()
        .whitespace_nowrap()
        .child(label.name)
}

impl Board {
    fn task_row(&self, ix: usize, t: &Task) -> gpui::AnyElement {
        div()
            .id(ix)
            .h(px(ROW_H))
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(rgb(0x2b2f45))
            .text_color(rgb(0xd5d8df))
            .hover(|s| s.bg(rgb(0x2a2e44)))
            .child(div().w(px(6.)).h_full().bg(rgb(0x579bfc)))
            .child(div().size(px(14.)).mx_2().border_1().border_color(rgb(0x676879)).rounded_sm())
            .child(
                div()
                    .w(px(380.))
                    .px_2()
                    .text_sm()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(t.name.clone()),
            )
            .child(
                div()
                    .w(px(220.))
                    .px_2()
                    .text_xs()
                    .text_color(rgb(0x9699a6))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(t.notes.clone()),
            )
            .child(pill(PRIORITY[t.priority as usize], 100.))
            .child(pill(SYSTEM[t.system as usize], 120.))
            .child(pill(STATUS[t.status as usize], 120.))
            .child(
                div().w(px(70.)).flex().justify_center().child(
                    div()
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgb(0x5559df))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .child(OWNERS[t.owner as usize]),
                ),
            )
            .child(div().w(px(80.)).text_sm().flex().justify_center().child(t.date.clone()))
            .into_any_element()
    }

    fn group_row(ix: usize, title: &SharedString, color: u32, count: usize) -> gpui::AnyElement {
        div()
            .id(ix)
            .h(px(ROW_H))
            .w_full()
            .flex()
            .items_end()
            .gap_3()
            .px_2()
            .pb_1()
            .child(div().text_color(rgb(color)).font_weight(gpui::FontWeight::SEMIBOLD).child(title.clone()))
            .child(div().text_xs().text_color(rgb(0x9699a6)).child(format!("{count} Tasks")))
            .into_any_element()
    }
}

impl Render for Board {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        {
            let mut s = self.stats.borrow_mut();
            if s.first_frame.is_none() {
                let text = "Redesign the booking quote pages";
                let width = |family: &'static str, weight: gpui::FontWeight| {
                    let run = gpui::TextRun { len: text.len(), font: gpui::Font { weight, ..gpui::font(family) }, color: gpui::black(), background_color: None, underline: None, strikethrough: None };
                    window.text_system().layout_line(text, px(16.), &[run], None).width
                };
                println!(
                    "text width @16px: google_regular={:?} google_semibold={:?} helvetica={:?} made_up={:?}",
                    width("Google Sans Flex", gpui::FontWeight::NORMAL),
                    width("Google Sans Flex", gpui::FontWeight::SEMIBOLD),
                    width("Helvetica", gpui::FontWeight::NORMAL),
                    width("No Such Font Xyz", gpui::FontWeight::NORMAL)
                );
                s.first_frame = Some(s.started.elapsed().as_secs_f64() * 1000.0);
            }
            if let Some(last) = s.last_frame {
                s.intervals.push(now.duration_since(last).as_secs_f64() * 1000.0);
            }
            s.last_frame = Some(now);
        }

        if self.bench {
            let handle = self.scroll.0.borrow().base_handle.clone();
            let max = handle.max_offset().y;
            let mut y = handle.offset().y - px(ROW_H * 7.3); // ~7 new rows per frame: a fast fling
            if -y > max && max > px(0.) {
                y = px(0.);
            }
            handle.set_offset(point(px(0.), y));
            self.bench_frames += 1;
            if self.bench_frames > 900 {
                report(&self.stats.borrow(), self.tasks.len());
                cx.quit();
            } else {
                window.request_animation_frame();
            }
        }

        let rows = self.rows.clone();
        let stats = self.stats.clone();
        div()
            .size_full()
            .bg(rgb(0x181b34))
            .font_family("Google Sans Flex")
            .child(
                uniform_list(
                    "tasks",
                    rows.len(),
                    cx.processor(move |this, range: std::ops::Range<usize>, _window, _cx| {
                        let t0 = Instant::now();
                        let out: Vec<_> = range
                            .map(|ix| match &rows[ix] {
                                Row::Group { title, color, count } => Board::group_row(ix, title, *color, *count),
                                Row::Task(i) => this.task_row(ix, &this.tasks[*i]),
                            })
                            .collect();
                        stats.borrow_mut().build_times.push(t0.elapsed().as_secs_f64() * 1000.0);
                        out
                    }),
                )
                .track_scroll(&self.scroll)
                .h_full(),
            )
    }
}

fn pct(v: &mut Vec<f64>, p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p) as usize]
}

fn report(s: &Stats, n: usize) {
    let mut iv: Vec<f64> = s.intervals.iter().skip(30).copied().collect(); // skip warm-up
    let mut bt = s.build_times.clone();
    let frames = iv.len();
    let total: f64 = iv.iter().sum();
    let over_17 = iv.iter().filter(|x| **x > 17.5).count();
    let over_33 = iv.iter().filter(|x| **x > 33.4).count();
    let rss = std::process::Command::new("ps")
        .args(["-o", "rss=", "-p", &std::process::id().to_string()])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|kb| kb / 1024.0)
        .unwrap_or(0.0);
    println!(
        "RESULT tasks={n} first_frame_ms={:.0} frames={frames} avg_fps={:.1} \
         interval_p50={:.2} p95={:.2} p99={:.2} max={:.2} frames_over_17ms={over_17} frames_over_33ms={over_33} \
         row_build_p50={:.3} p95={:.3} max={:.3} rss_mb={rss:.0}",
        s.first_frame.unwrap_or(0.0),
        frames as f64 * 1000.0 / total,
        pct(&mut iv, 0.5),
        pct(&mut iv, 0.95),
        pct(&mut iv, 0.99),
        pct(&mut iv, 1.0),
        pct(&mut bt, 0.5),
        pct(&mut bt, 0.95),
        pct(&mut bt, 1.0),
    );
}

fn main() {
    let started = Instant::now();
    let n: usize = std::env::var("TUESDAY_TASKS").ok().and_then(|v| v.parse().ok()).unwrap_or(100_000);
    let bench = std::env::var("TUESDAY_BENCH").is_ok();
    let (tasks, rows) = generate(n);
    let gen_ms = started.elapsed().as_secs_f64() * 1000.0;
    println!("generated {n} tasks, {} rows in {gen_ms:.0} ms", rows.len());

    application().run(move |cx: &mut App| {
        cx.text_system()
            .add_fonts(vec![
                std::borrow::Cow::Borrowed(include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-Regular.ttf")),
                std::borrow::Cow::Borrowed(include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-Medium.ttf")),
                std::borrow::Cow::Borrowed(include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-SemiBold.ttf")),
                std::borrow::Cow::Borrowed(include_bytes!("../../../assets/fonts/google-sans-flex/GoogleSansFlex-Bold.ttf")),
            ])
            .expect("load Google Sans Flex");
        let names = cx.text_system().all_font_names();
        println!("font names: {:?}", names.iter().filter(|n| n.contains("Google")).collect::<Vec<_>>());
        let id = cx.text_system().resolve_font(&gpui::font("Google Sans Flex"));
        let bold = cx.text_system().resolve_font(&gpui::Font { weight: gpui::FontWeight::SEMIBOLD, ..gpui::font("Google Sans Flex") });
        let fake = cx.text_system().resolve_font(&gpui::font("No Such Font Xyz"));
        let sys = cx.text_system().resolve_font(&gpui::font("Helvetica"));
        println!("font id google_regular={id:?} google_semibold={bold:?} made_up={fake:?} helvetica={sys:?}");
        let bounds = Bounds::centered(None, size(px(1280.0), px(860.0)), cx);
        cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            move |_, cx| {
                cx.new(|_| Board {
                    tasks,
                    rows: Rc::new(rows),
                    scroll: UniformListScrollHandle::new(),
                    bench,
                    bench_frames: 0,
                    stats: Rc::new(RefCell::new(Stats {
                        started,
                        first_frame: None,
                        last_frame: None,
                        intervals: Vec::new(),
                        build_times: Vec::new(),
                    })),
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
