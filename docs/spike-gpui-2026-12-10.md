# Spike: can GPUI draw a monday-style board smoothly?

Tested 2026-12-10 on an Apple M4 (24 GB) with a 60 Hz 2560×1664 screen. Code: `spikes/gpui-list`. GPUI 0.3.0 from crates.io, Rust 1.100.1 (pinned in `rust-toolchain.toml`).

**Verdict: pass.** GPUI scrolls a million monday-style rows at a locked 60 fps with real text. Three setup traps are listed below, each with its fix.

## 1. Scrolling results

The benchmark scrolls about 7 new rows into view on every frame (a fast fling) for 900 frames. Each row has a name, notes, three coloured status pills, an owner badge and a date, all in Google Sans Flex.

| Tasks | First frame | Average | Frames over 33 ms (visible stutter) | Worst frame | Building rows (p95) | Memory |
|---|---|---|---|---|---|---|
| 100,000 | 164 – 260 ms | **60.0 fps** | **0** | 21.9 ms | 0.13 ms | 74 MB |
| 1,000,000 | 437 – 441 ms | **60.0 fps** | **0** | 20.3 ms | 0.13 ms | 77 MB |
| monday.com, 1,671 tasks | 10,500 ms | 31 fps | 18% of frames | 1,233 ms | n/a | ~260 MB (JS only) |

- The first frame includes generating the fake data (47 ms for 100k, 344 ms for 1M). The app itself is ready in about 120–200 ms.
- Row building costs 0.13 ms per frame at p95, under 1% of the 16.7 ms frame budget, so there's a lot of headroom.
- Still to check: this screen runs at 60 Hz, so 120 Hz (ProMotion) can't be tested here. Memory is as `ps` reports it and should be confirmed in Instruments.

## 2. Setup traps (all fixed in the spike)

1. **Real text is off by default.** Without the `font-kit` feature on `gpui_platform`, text uses a placeholder that measures every font the same and draws no real glyphs. The first benchmark ran like that and had to be repeated. Fix: `gpui_platform = { version = "0.3.0", features = ["font-kit"] }`.
2. **Variable-font weights are ignored.** Google Sans Flex comes as one variable font, and GPUI drew semibold the same as regular. Fix: cut fixed weights (Regular 400, Medium 500, SemiBold 600, Bold 700) with `fonttools varLib.instancer`. They're in `assets/fonts/google-sans-flex/` (OFL licence included), 131 KB each against 3.9 MB for the variable file.
3. **New toolchain needed.** GPUI 0.3.0 needs Rust 1.100 or later and Xcode's Metal Toolchain component (`xcodebuild -downloadComponent MetalToolchain`).

## 3. Text editing

- **GPUI has no ready-made text field.** Its `input` example is about 750 lines covering typing, selection, copy and paste, IME and the emoji picker. It is copied into `spikes/gpui-list/src/bin/input.rs`.
- **gpui-component** (60+ widgets, including inputs) is built on a **fork** of GPUI (`gpui-pre` / `gpui-fast`), not the official crate. Adopting it means following the fork.
- **Checked by you (2026-12-10):** typing, selection, copy and paste, emoji and accented letters all work.

## 4. What this decides

| Question | Answer |
|---|---|
| Can GPUI handle large boards? | Yes. 1M rows is 600× your biggest board, with no stutter. |
| Is virtualisation enough, or do we need tricks? | `uniform_list` is enough for fixed-height rows. Group headers use the same row height. |
| Text inputs | Start from GPUI's input example and grow it into Tuesday's own field. Don't take on the fork for now. |
| Font | Google Sans Flex, four fixed weights bundled into the app. |
