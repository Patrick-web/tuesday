# Tuesday: notes for working in this repo

Tuesday is a native macOS client for monday.com in Rust on GPUI 0.3 with GPUI Kit. See `docs/plan.md` for the architecture.

## UI components: GPUI Kit first

- Use a GPUI Kit component (`gpui_kit::component::*`) whenever one fits: text boxes (`InputState` + `Input`), selects and comboboxes, the command palette (`Command`), buttons and button groups, avatars, tabs, popovers, tooltips, notifications, the sidebar, the status bar, settings, the calendar.
- Build our own only when the kit has nothing that fits, and say why in a comment where it is defined. Today that is: the board table rows (speed), the Outline guide lines, the Columns panes, the theme preview cards and the drag chip.
- Text boxes come from `crates/app/src/fields.rs` (`text_box`, `search_box`): one size everywhere. A test keeps `Input::new` there.
- Style kit components through the theme (`tuesday_ui::theme::apply_to_kit` maps our colour roles onto the kit's), not per call site.
- `crates/app/src/ui_rules.rs` holds a test that fails if a removed home-made component comes back.

## Colours

Views use theme roles (`cx.theme().bg`, `.text`, `.accent`…), never colour literals; a test enforces it.

## Checks and commits

- Run `scripts/check.sh` and commit only when it exits 0. Don't pipe it into `tail` or similar: that hides the exit code.
- Test runs (`TUESDAY_BENCH=…`, used by `scripts/shoot.sh`) share the real database: they must never save or send changes (Root's `test_run` guards this).
- Never commit `research/fixtures/` (real data).
