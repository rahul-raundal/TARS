<div align="center">

<img src="crates/tars/assets/tars.svg" width="112" alt="The Tars icon: three dots joined by lines in the shape of a T">

# Tars

**The calm of Apple Notes, the blocks of Notion and the graph of Obsidian.**<br>
One native notes app for Windows, with everything on your own computer.

![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20%7C%2011-f0a21a?style=flat-square)
![Written in Rust](https://img.shields.io/badge/Rust-1.100+-3a2a08?style=flat-square&logo=rust&logoColor=white)
![No account needed](https://img.shields.io/badge/account-not%20needed-2e7d32?style=flat-square)

[Features](#-what-it-does) · [Looks](#-four-looks) · [Privacy](#-your-notes-stay-yours) · [Get started](#-get-started) · [Roadmap](docs/roadmap.md)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/hero-dark.png">
  <img src="docs/images/hero-light.png" width="100%" alt="The Tars window: folders and tags on the left, the list of notes in the middle, and a travel note with a cover, a callout, to-dos and a table on the right">
</picture>

</div>

## ✨ What it does

- **Write in blocks.** Type `/` for headings, to-dos, tables, callouts, columns, code, equations, diagrams, drawings, pictures, PDFs and video.
- **Link your thoughts.** Type `[[` to link to another note. Every note shows what links back to it.
- **Stay organised without trying.** Folders, tags, favourites, and smart folders that fill themselves.
- **Find things the way you remember them.** Press `Ctrl+P` and type `notes edited last week`.

### Databases that are made of notes

Every row is a page of its own. See the same rows as a table, board, list, gallery, calendar, timeline, chart or form, with filters, formulas, relations and automations.

<img src="docs/images/board.png" width="100%" alt="A reading list as a board, with books that are not started, in progress and done">

### See how it all connects

Notes are dots, and links are lines. Colour them by any search, watch them appear in a time-lapse, or show only what is near the open note.

<img src="docs/images/graph.png" width="100%" alt="The graph: notes as coloured dots with their names, joined by lines">

## 🎨 Four looks

Each one comes in light and dark. Glass takes its colours from a picture, which can be your own.

<table>
  <tr>
    <td width="50%"><img src="docs/images/glass.png" alt="Glass: see-through panes in front of northern lights"><br><p align="center"><b>Glass</b></p></td>
    <td width="50%"><img src="docs/images/blueprint.png" alt="Blueprint: white lines and handwritten headings on blue paper"><br><p align="center"><b>Blueprint</b></p></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/images/dots.png" alt="Dot matrix: black, white and red, with headings made of dots"><br><p align="center"><b>Dot matrix</b></p></td>
    <td width="50%"><img src="docs/images/hero-light.png" alt="Classic in light colours"><br><p align="center"><b>Classic</b></p></td>
  </tr>
</table>

## 🧰 And also

| Feature | What it does |
|---|---|
| ⚡ **Quick notes** | `Win+Shift+N` opens a small note on top of any app |
| 🔒 **Locked notes** | The text is encrypted with your password |
| 🕘 **Version history** | See how a note was before, and bring it back |
| ⏰ **Reminders** | Windows tells you when something is due |
| 📅 **Calendars** | Events from Google, Outlook or iCloud, and notes about them |
| 💬 **Comments** | Remarks beside a note that don't change its text |
| 🗂️ **Tabs and windows** | Several notes open at once |
| 📥 **Import** | Notion, Obsidian, Word, Markdown, HTML and CSV |
| 📤 **Export** | Markdown, HTML and PDF, or straight to the printer |

## 🔐 Your notes stay yours

Tars has no account, no server and no tracking. Everything is in one folder on your computer. It goes online only for what you ask for: web pages in a note, addresses that you open, and calendars that you add.

That also means nobody else has a copy, so back up that folder.

## 🚀 Get started

> [!NOTE]
> Tars is at version 0.1, and there is no download yet. For now you build it yourself, on Windows.

1. Install [Rust](https://rustup.rs) 1.100 or newer.
2. Install the Visual Studio 2022 Build Tools with **Desktop development with C++**, including a Windows 11 SDK.

Then get the code and run it:

```powershell
git clone https://github.com/rahul-raundal/TARS.git
cd TARS
cargo run
```

The first build compiles all of GPUI and takes several minutes. Later builds are much faster.

| Variable | Effect |
|---|---|
| `TARS_DATA_DIR` | Use another data folder. The default is `%LOCALAPPDATA%\Tars`. |
| `TARS_LOG` | Log detail, for example `debug`. The default is `info`. |

Logs go to `logs` in the data folder, and crash reports to `crashes`. Nothing is uploaded.

## 🛠️ For developers

Tars is written in Rust with [GPUI](https://gpui.rs), and stores notes in SQLite. The [architecture](docs/architecture.md) explains how it fits together, the [product spec](docs/product-spec.md) lists every feature, and the [roadmap](docs/roadmap.md) says what is built and what is still open.

<details>
<summary><b>Make an installer</b></summary>

1. Install [Inno Setup 6](https://jrsoftware.org/isinfo.php).
2. Run:

```powershell
powershell -ExecutionPolicy Bypass -File script\package.ps1
```

This makes `dist\Tars-<version>-setup.exe`. The first build takes about 40 minutes. It installs Tars for one user, without administrator rights. A newer installer updates Tars, and uninstalling keeps the notes.

The installer isn't signed, so Windows shows a warning the first time it is run on a PC. It has only been tried on one PC so far.

The app icon is drawn in `crates/tars/assets/tars.svg`. After changing it, run `cargo run -p tars_media --example make_icon`.

</details>

<details>
<summary><b>Run the documentation website</b></summary>

The website for people who use Tars is in `web/docs`. It needs [Bun](https://bun.sh) 1.4 or newer, and nothing else:

```powershell
cd web\docs
bun install --ignore-scripts
bun dev
```

This opens it at http://localhost:3000. How it is put together is in [its README](web/docs/README.md).

</details>

<details>
<summary><b>Run the checks</b></summary>

On Windows, run format, lint and tests:

```powershell
powershell -ExecutionPolicy Bypass -File script\check.ps1
```

With [Docker Desktop](https://www.docker.com/products/docker-desktop/), run the same checks on Linux with the oldest supported Rust, plus licences, known vulnerabilities and crate boundaries:

```powershell
docker compose run --rm check
```

Add a step name to run only that one: `docker compose run --rm check check lint`. The steps are `fmt`, `deny`, `lint` and `test`.

After changing anything in `docker/`, run `docker compose build`.

**Why the app isn't in the container.** Tars is a Windows app that draws with Direct3D 11. The containers here run Linux and have no Windows desktop, so the app is built and run on Windows itself. Docker covers everything that doesn't need a real window, including the UI tests, which use GPUI's simulated one.

</details>

<details>
<summary><b>Find your way around the code</b></summary>

```text
crates/
  tars/        the app: startup, data folder, logs, crash reports
  tars_ui/     windows, theme, shared widgets
  tars_editor/ block editor
  tars_graph/  graph layout and drawing
  tars_core/   document model, with no UI or storage code
  tars_data/   properties, filters, sorts and groups, with no UI code
  tars_media/  equations, diagrams, PDF, video and pictures, with no UI code
  tars_store/  SQLite database, migrations, backups and encryption
  tars_system/ tray icon, notifications, spell check and keys of Windows
  tars_transfer/ import and export, with no UI or storage code
  tars_calendar/ calendar files and repeating events, with no UI code
web/draw/      the page of the drawing window, only needed to change it
web/docs/      the website that shows how to use Tars
installer/     script for the Windows installer
docker/        image and script for the container checks
docs/          product spec, roadmap, architecture
script/        Windows helper scripts
```

</details>
