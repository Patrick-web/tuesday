# monday.com API: what the raw data shows

Recorded 2026-12-10 with your personal token against the real account. API version **2026-10** (current). The raw responses are in `research/fixtures/` (11 MB, git-ignored because it is real company data).

## 1. Your account in numbers

- 4 workspaces, 21 boards, 31 subitem boards, **11,318 tasks** in total.
- Largest boards: 4,340 · 1,697 · 1,671 (the client board) · 1,619 · 497 tasks.
- the client board through the API: **1,671 tasks in 28 groups**. The web page showed 1,601 in 17, so it is hiding 11 groups (hidden or filtered in the view).
- 16 columns on the client board: name, subtasks, long text, 7 × status, date, people, text, two kinds of doc, file.

## 2. Column types

- The schema defines **40 column types**. Your account uses **25** of them.
- Most used: status (102 columns), name (57), date (52), people (42), numbers (18), text (19), subtasks (15), board relation (14).
- Real examples of **21 types** are saved in `research/fixtures/column-goldens.json`. Each one holds the raw `value`, monday.com's own formatted `text`, and the column's settings. These become Tuesday's correctness tests: format the raw value locally, then compare it with monday.com's text.
- Three types carry **no raw value at all**: mirror, formula and board relation. Their data only comes from monday.com's computed `display_value`, so Tuesday must fetch it and can't work it out locally.
- People values hold only user IDs, so Tuesday needs a cached user list to show names.
- Status values point to label IDs. Label names and colours are in the column settings, so they can be drawn locally.

## 3. Downloading a whole board (first sync)

| How | Time for 1,671 tasks |
|---|---|
| Pages of 500, all fields including `text` | **25.0 s** (3.8 MB) |
| Same, without the `text` field | about 2.5× faster per page |
| One request per group, 28 in parallel | 6.3 s, but a 1,320-task group still needs sequential pages |
| **IDs first (4 pages), then details in 17 parallel chunks of 100** | **8.2 s** (5.2 s IDs + 3.0 s details) |

What makes it slow: the **`text` field**. monday.com formats every value on its server, and a page of 500 takes 6.2 s with it against 2.9 s with raw `value` only. Tuesday should never ask for `text` during sync. It can format values itself, except for mirror, formula and relation, which use `display_value` (1.8 s per 500).

The fastest first sync is likely to be **IDs per group in parallel, then details in parallel chunks**. Estimate: under 5 s. Still to measure.

## 4. Keeping up to date (incremental sync)

| How | Time | What it gives |
|---|---|---|
| **Board activity log, last 24 h** | **0.95 s**, 1,320 complexity points | 131 events: 122 value changes, 6 batch changes, 2 new tasks, 1 move |
| Items filtered by updated date | 1.3 s, 500 points | 48 changed tasks, but no deletions or moves |

Plan: poll the activity log for the boards you have open (every 10–30 s), then fetch only the changed task IDs. There are **no GraphQL subscriptions**. Webhooks exist, but they need a public URL, so leave them for later.

## 5. Budget

- **10,000,000 complexity points per minute**, resetting every 60 s.
- A full sync of the client board costs about 83,600 points (under 1% of a minute's budget). Listing all 52 boards with their columns cost 286,000.
- An activity-log poll costs about 1,300 points, so polling 20 boards every 10 s uses about 1.6% of the budget.

## 6. What this changes in the plan

1. **Sync without `text`.** Store raw `value` and `display_value`, and format values locally from the column settings.
2. **Test every column against monday.com.** The recorded examples are the test cases: local formatting must match monday.com's `text`.
3. **First sync: IDs, then parallel chunks.** Show groups as soon as their tasks arrive, rather than waiting for the whole board.
4. **Stay current through the activity log,** fetching changed tasks by ID. No sockets needed.
5. **Respect hidden groups.** Decide whether Tuesday shows all 28 groups or follows the web view's filter.
