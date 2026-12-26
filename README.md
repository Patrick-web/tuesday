<p align="center">
  <img src="assets/icon/Tuesday.svg" width="112" alt="">
</p>

<h1 align="center">Tuesday</h1>

<p align="center">
  A native app for your monday.com boards.<br>
  A board with 1,700 tasks is on screen in about 0.2 seconds.
</p>

<p align="center">
  <a href="https://patrick-web.github.io/tuesday/"><b>Try it in your browser</b></a> &nbsp;|&nbsp;
  <a href="https://github.com/Patrick-web/tuesday/releases/latest"><b>Download</b></a> &nbsp;|&nbsp;
  <a href="https://patrick-web.github.io/tuesday/#install"><b>How to install</b></a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="site/img/big-board-dark.webp">
  <img src="site/img/big-board-light.webp" alt="Tuesday showing a board: a sidebar of boards, and coloured groups of tasks with status, owner, due date, priority and budget.">
</picture>

<sub>The company, its people and its tasks are made up.</sub>

Tuesday keeps a copy of your boards on your computer, so they open without waiting for the network. What you change shows at once and goes back to monday.com in the background. It is written in Rust and draws with [GPUI](https://www.gpui.rs).

## What it does

- **Three views of a board:** table, outline and columns. It remembers your choice for each board.
- **Change many tasks together:** tick them, edit one, and the rest follow.
- **Subtasks and comments** in a panel beside the board.
- **Works through a dropped network:** changes are saved on your computer and sent later.
- **Search and commands** from one place, with ⌘K.
- **Export** for a spreadsheet, Slack or email, or as a CSV.
- **Four themes:** Paper, Graphite, Monday Night and Black.

Dashboards, docs and automations stay on monday.com. Windows and Linux versions run, but have had less testing than the Mac one.

## Install

1. Download the file for your computer from the [latest release](https://github.com/Patrick-web/tuesday/releases/latest).

   | Computer | File ends in | Then |
   |---|---|---|
   | Mac, M1 or later | `macos-arm64.dmg` | Drag Tuesday to Applications |
   | Mac, Intel | `macos-x86_64.dmg` | Drag Tuesday to Applications |
   | Windows | `windows-x86_64.zip` | Unpack it and open `Tuesday.exe` |
   | Linux | `linux-x86_64.tar.gz` | Unpack it and run `./tuesday` |

   The Mac app needs macOS 13 or later.
2. In monday.com, click your picture, then **Developers**, then **My access tokens**, and copy your token. It works like a password for your boards, so keep it to yourself.
3. In Tuesday, press **Paste token from clipboard**.

The [install guide](https://patrick-web.github.io/tuesday/#install) acts out each step, and covers what to do if your computer blocks the app.

## Keyboard

The ones to learn first, as they are on a Mac:

| Key | What it does |
|---|---|
| `⌘K` | Search tasks, boards and commands |
| `J` `K` `H` `L` or arrows | Move around the board |
| `Enter` | Open the task |
| `E` | Edit the selected cell |
| `N` | New task |
| `X` | Tick the task |
| `O` | Show or hide its subtasks |
| `/` `P` `S` | Filter by text, person or status |
| `⌘1` `⌘2` `⌘3` | Table, outline or columns view |

## Your data

- Your token and boards go only to monday.com. There is no tracking.
- From version 0.4.0, Tuesday also asks GitHub whether there is a newer version. You can turn that off in Settings, under Updates.
- The token is kept in the system's own secret store: Keychain on a Mac, Credential Manager on Windows, or the Secret Service on Linux.
- Each request counts towards your monday.com plan's daily limit. The status bar shows how much is left.

## Build it yourself

You need [Rust](https://rustup.rs); `rust-toolchain.toml` picks the right version. On Linux, install the packages listed in [`release.yml`](.github/workflows/release.yml) first.

```sh
cargo run --release -p tuesday-app
```

`scripts/check.sh` runs the formatting, lint, test and font checks. Some column tests compare against cells recorded from real boards. Those recordings are private, so these tests fail in a fresh copy of the repo.

| Folder | What is in it |
|---|---|
| `crates/app` | The app: sidebar, boards, task panel, shortcuts |
| `crates/ui` | Themes, fonts and icons |
| `crates/sync` | Keeping the local copy in step with monday.com |
| `crates/store` | The local copy, in SQLite |
| `crates/monday-api` | Talking to monday.com |
| `crates/columns` | Reading and writing each column type |
| `site` | The home page |

Start with the [architecture](docs/plan.md). The [speed measurements](docs/perf-2026-12-26.md) and [release steps](docs/releasing.md) are written down too.

---

Tuesday is an independent app. It isn't made or endorsed by monday.com.
