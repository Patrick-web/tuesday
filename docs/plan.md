# Tuesday: architecture and build plan

## Context

monday.com's web app is slow on your the client board board (1,671 tasks, 28 groups). It takes 10.5 s to show the first task, scrolls at 31 fps with 18% of frames stuttering, and opens a task in 180–780 ms. It makes about 228 requests per load, most of them tracking, AI and pricing calls. Tuesday is a native Mac client in Rust and GPUI that shows only Workspaces → Boards → Groups → Tasks, can edit from day one, and has a fast, keyboard-first task window.

Today's spikes proved the risky parts:
- **GPUI:** 1M rows at a locked 60 fps in Google Sans Flex.
- **API:** the whole board in 8.2 s; the last day's changes in 0.95 s.
- **Sign-in:** personal token now; OAuth broker later.

Evidence: `docs/baseline-2026-12-10.md`, `docs/api-findings-2026-12-10.md`, `docs/spike-gpui-2026-12-10.md`, `docs/spike-signin-2026-12-10.md`.

**Decisions:**
- Official GPUI `=0.3.0` plus `gpui_platform` with the `font-kit` feature. Our own components, no forks, no JS.
- Google Sans Flex in 4 fixed weights.
- Personal API token in the Keychain, behind a `TokenSource` trait.
- All 40 column types supported.
- **All 28 groups shown, with the ones monday's view hides collapsed.**
- **Table view only** in v1.

**Speed targets:**

| What | Target |
|---|---|
| Open to tasks visible (from cache) | < 300 ms |
| First sync of this board | < 5 s |
| Task window open | < 33 ms |
| Frames | none over 16.7 ms; < 8 ms CPU at p99 |
| Memory | < 150 MB |
| Network | no tracking requests |

**The constraint that shapes sync:** your Standard plan allows **1,000 API calls a day**.

## 1. Workspace layout (Cargo workspace; `Cargo.lock` committed)

```
crates/
  core/        ids, domain types, CellValue, Clock trait, fake-data generator
  monday-api/  Transport trait → HttpTransport (reqwest on a private 2-thread tokio runtime;
               JoinHandles awaited from GPUI's executor) + ReplayTransport; queries as const strings,
               checked against research/schema-2026-10.graphql (apollo-compiler test);
               TokenSource (Keychain), CallLedger, rate-limit/backoff
  columns/     ColumnType registry: parse / format / to_mutation / sort_key / matches   (no GPUI)
  store/       rusqlite (bundled, WAL, FTS5), migrations, 1 writer thread + 2 readers (never main thread)
  sync/        first sync, poll + apply activity events, outbox flush, budget governor  (no GPUI)
  ui/          theme + components (GPUI only)
  app/         binary `tuesday`: sidebar, board, task window, cell renderers, keymap, SyncCoordinator
scripts/check.sh   fmt, clippy -D warnings, tests, goldens
spikes/gpui-list   kept for reference (bench pattern, input.rs)
```

GPUI is used only in `ui` and `app`. Everything else builds and tests in seconds without Metal.

**Data flow:**
1. `monday-api` → `sync` (on the background executor) → `store` writer.
2. The writer notifies the `BoardModel` entity, which holds `Arc` snapshots on the main thread.
3. Edits run the other way: overlay → outbox → `monday-api`.

## 2. Local schema (SQLite)

**Structure tables:**
- `accounts`, `workspaces`
- `boards`, with `activity_cursor` and `last_full_sync_at`
- `groups`, with `collapsed_local` and `hidden_in_view`
- `columns`, with `settings_json`, `width_local` and `hidden_local`

**Task and people tables:**
- `items`, with `parent_item_id` for subitems and `order_key`
- `column_values(item_id, column_id, value_json, display_value, linked_ids)`
- `users`, `teams`, `updates`
- `item_fts`, an FTS5 search index

**Sync and app tables:**
- `sync_state`
- `api_calls(day_utc, calls, complexity)` and `api_call_log`
- `pending_mutations`, the outbox
- `kv`, for window state

**Formatting:** only the raw `value` and the server's `display_value` are stored. Formatted text is computed on a background thread when a board loads.

## 3. Sync engine

**Structure sync** (1–2 calls when older than 1 h):
- workspaces, boards, groups, columns, users and teams
- each board's **views** (`views{type settings_str}`). The main table view's filter tells us which groups to mark `hidden_in_view`, and those start collapsed.
- Fallback if the view settings can't be parsed: collapse only empty groups.

**First sync** (target under 5 s, about 45 calls once):
- Page item IDs per group, with groups in parallel.
- Pipeline each batch of 100 IDs into an `items(ids:)` detail call, up to 17 in flight. Fetch raw `value`, plus `display_value` for mirror, formula, relation and dependency. Never fetch `text`.
- Write one transaction per chunk, so groups appear as they arrive.

**Incremental sync:**
- **One `boards(ids:[…tracked]){activity_logs(from: cursor−120s)}` call covers every open board.**
- Skip events already seen, by event ID.
- Apply moves, archives, deletes and renames directly.
- Collect changed item IDs and fetch them again in one aliased call. A poll costs 1 call, or 2 when something changed.
- `created_at` in the log is in 100 ns ticks (checked: `17968891327423830`).
- Full resync if the log is saturated (1,000 events) or older than its retention window.
- Once a day, reconcile each opened board with an ID-only pass.

**Budget governor:**
- Poll every 20 s when focused and active, 60 s when focused but idle, 180 s when unfocused. Nothing while the Mac sleeps.
- The interval stretches further when remaining calls run low.
- **Keep 150 calls in reserve** for edits. Below that, only manual refresh (⌘R) runs.
- The ledger shows "~N calls left today".

**Edits:**
- **Optimistic:** the overlay and the outbox row are written in the same step.
- **Batched:** a 400 ms debounce, then merged into `change_multiple_column_values` and aliased documents.
- **On success:** the result is applied and our own echo in the activity log is skipped.
- **On a 4xx error:** roll back and show a toast with Retry.
- **On a network error:** keep the change and retry with backoff. The outbox survives a relaunch.
- **Conflicts:** a newer server change wins over an edit not yet sent. A toast offers "Reapply".

**Backoff:**
- Read the `ratelimit` header and `complexity{}`.
- On 429 or `COMPLEXITY_BUDGET_EXHAUSTED`, wait for `retry_in_seconds`.
- Concurrency is capped at 40.

## 4. Column registry

- `columns::ColumnType` handles parse, format, mutation JSON, sort and filter. `app::cells::CellRenderer` handles the cell element and the editor view.
- `CellValue` is an enum: Status, People, Date, Timeline, Number, Text, LongText, Checkbox, Link, Dropdown, Email, Phone, Display and Empty.
- **All 40 schema types get an entry.** Types without their own code use `ReadOnlyText`, which shows `display_value`, then the raw value, then "—".
- A per-type fallback flag fetches `text` from monday for types we can't format locally.
- **Golden tests:** `format(parse(value)) == monday text` for every example in `research/fixtures/column-goldens.json`.
  - Accepted differences live in `goldens-allow.toml`.
  - If the fixtures are missing, the test fails with a clear message.

## 5. UI

- **Sidebar (240 px):** workspaces → boards.
- **Board bar:** search, person filter, status filter and the sync indicator with calls left.
- **Board table:** one `uniform_list` of `Row::{Group, Item, Subitem, AddItem}` at 36 px.
  - The rows are rebuilt off the main thread when filters, collapse state or data change.
  - The Name column is pinned. Other columns scroll sideways with our own `scroll_x`.
  - Column widths are set by dragging and remembered.
- **Task window** (modal, 780 px): title, then **fields first** (2-column grid of every column), then the description, then updates (`list()`).
  - It opens from memory. Updates refresh in the background, skipped if fetched in the last 5 minutes.
- **⌘K command palette:** actions, boards, tasks (search) and groups. Filters run locally.

**Keys:**

| Where | Keys |
|---|---|
| Board | `j/k` row, `h/l` cell, `enter` open task, `e` edit cell, `space` toggle checkbox or collapse group, `x` / `X` collapse one / all, `n` new task, `/` search, `p` person filter, `s` status filter, `esc` clear |
| Task window | `j/k` field, `e` edit, `c` comment, ⌘↵ send, ⌘↑ / ⌘↓ previous / next task, `esc` close |
| Anywhere | ⌘R refresh, ⌘Z undo last edit |

## 6. Components (own code, built from GPUI primitives, following gpui.rs)

1. **TextInput**, refactored from `spikes/gpui-list/src/bin/input.rs` (already checked by you).
2. **Small pieces:** Button, Pill, Avatar, Checkbox, Icon.
3. **Popover:** `deferred(anchored())`, with focus returned to the opener.
4. **Picker\<Delegate\>:** a text input plus a `uniform_list`. Status, dropdown, people and the command palette all use it.
5. **ModalLayer**, then the task window.
6. **DatePicker:** typed input such as `fri`, `+3d` or `2026-12-24`, with a range mode for timeline.
7. **PeoplePicker.**
8. **TextArea:** wrapped plain text or markdown.
9. **Toast, Tooltip, Scrollbar.**

**Theme:** a GPUI Global.
- Dark monday-like palette: background `#181b34`, surface `#1f2240`, text `#d5d8df`, accent `#579bfc`.
- Status colours come from each column's own settings.
- Spacing scale 2–32 px.
- Google Sans Flex at 12, 13, 14, 16 and 20 px: Medium for names, SemiBold for groups.

## 7. Milestones (about 36–45 working days)

| # | What | Days | Done when (measured) |
|---|---|---|---|
| M0 | git init, workspace, crate skeletons, `check.sh`, theme and fonts | 1 | `check.sh` green; themed window shows real Google Sans Flex text; golden harness loads the fixture |
| M1 | Token paste flow, transports, store, structure sync incl. views, first sync, read-only formatters for every type, sidebar, board table | 7–8 | First sync of the client board under 5 s (3 runs); relaunch to first task under 300 ms; 1,671 tasks and 28 groups match the API; hidden groups collapsed; goldens pass or are allow-listed |
| M2 | Polling, applying events, fetching changed tasks, governor, ledger, backoff, focus and wake handling | 4–5 | A change in monday web appears within one interval + 2 s; a simulated 10-hour day with 5 boards uses ≤ 850 calls; ledger equals requests sent |
| M3 | Components 1–8, outbox, overlay, rollback, editors for status, people, date, text, long text, numbers, dropdown, checkbox, timeline, link | 10–12 | Task window opens under 33 ms at p95 over 200 tasks; all 10 types pass the real round trip; forced failure rolls back with a toast; edits queued at quit are sent on relaunch |
| M4 | Remaining editable types, subitems, updates (read, write, reply), create, move, duplicate and archive tasks, groups | 7–9 | All 40 schema types have a registry entry (test); subitem counts match; an update posted from Tuesday shows in monday web |
| M5 | ⌘K palette, search, full keyboard map | 4–5 | Palette opens under 16 ms; search over 11,318 tasks under 10 ms per keystroke; no-mouse checklist passes |
| M6 | Performance pass with 100k tasks through the real store | 3–4 | No frame over 16.7 ms; CPU under 8 ms at p99; under 150 MB in Instruments; network capture shows only `api.monday.com`; results in `docs/perf-<date>.md` |

## 8. Verification

- **Golden tests:** `columns` formatting checked against monday's own text, plus mutation JSON snapshots.
- **ReplayTransport:** recorded responses with `TUESDAY_RECORD=1`. Can inject latency, rate-limit headers and errors. A small `FakeMonday` tests the outbox.
- **Bench harness from the spike:** `TUESDAY_BENCH=scroll|open|search` with `TUESDAY_TASKS=N`. Prints first frame, frame histogram and task-open p95.
- **Real round trip:** `roundtrip --board <scratch board>` sets every type on a scratch task, reads it back, compares, then archives it (about 2 calls per type). Then a visual check in monday web through Chrome.
- **Call log:** `tuesday --calls` prints today's calls and complexity by operation.

## 9. Risks

| Risk | Handling |
|---|---|
| GPUI changes before 1.0 | Pinned `=0.3.0` with a committed lock file; GPUI only in 2 crates; upgrades only on their own branch |
| Text editing | Start from the input that already works; plain text and markdown only; TextArea budgeted at 3–4 days |
| 1,000 calls a day | Governor, reserve, one poll for all boards, batched calls, skipping our own echoes, manual refresh; webhooks through a broker later |
| Activity log gaps | 120 s overlap, skip by event ID, resync when saturated, daily reconcile |
| Local formatting differs from monday | Golden tests plus the per-type `text` fallback |
| Rows of different heights needed later | `BoardRows` abstraction can switch to `list()` |
| Database work freezing the screen | Store only runs off the main thread (debug assertion) |
