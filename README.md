# Tars

A desktop notes app for Windows, written in Rust with [GPUI](https://gpui.rs). Notes are stored on your computer only.

**Status:** all phases are built: notes in folders, with a Notion-style block editor, drawings, media, links between pages, tags, smart folders, search, a graph of all notes, databases, locked notes, comments, version history, reminders, automations, tabs, import and export, and the events of other calendars. Some checks are still open, and the installer has only been tried on one PC. See the [roadmap](docs/roadmap.md).

## Set up

1. Install [Rust](https://rustup.rs) 1.100 or newer.
2. Install the Visual Studio 2022 Build Tools with **Desktop development with C++**, including a Windows 11 SDK.
3. Optional: install [Docker Desktop](https://www.docker.com/products/docker-desktop/) for the container checks.

## Run

```powershell
cargo run
```

The first build compiles all of GPUI and takes several minutes. Later builds are much faster.

| Variable | Effect |
|---|---|
| `TARS_DATA_DIR` | Keep notes, logs and crash reports in this folder. Tars then doesn't ask where to keep notes, and can't move them. |
| `TARS_HOME_DIR` | Use this folder in place of `%LOCALAPPDATA%\Tars`, to try out choosing and moving the notes folder. |
| `TARS_LOG` | Log detail, for example `debug`. The default is `info`. |

At the first start Tars asks where to keep the notes. `location.json` in `%LOCALAPPDATA%\Tars` remembers it. Logs go to `logs` in that same folder, and crash reports to `crashes`. Nothing is uploaded.

## Make an installer

1. Install [Inno Setup 6](https://jrsoftware.org/isinfo.php).
2. Run:

```powershell
powershell -ExecutionPolicy Bypass -File script\package.ps1
```

This makes `dist\Tars-<version>-setup.exe`. The first build takes about 40 minutes. It installs Tars for one user, without administrator rights. A newer installer updates Tars, and uninstalling keeps the notes.

The installer isn't signed, so Windows shows a warning the first time it is run on a PC.

The app icon is drawn in `crates/tars/assets/tars.svg`. After changing it, run `cargo run -p tars_media --example make_icon`.

## Documentation

The website for people who use Tars is in `web/docs`. It needs [Bun](https://bun.sh) 1.4 or newer, and nothing else:

```powershell
cd web\docs
bun install --ignore-scripts
bun dev
```

This opens it at http://localhost:3000. How it is put together is in [its README](web/docs/README.md).

## Check

On Windows, run format, lint and tests:

```powershell
powershell -ExecutionPolicy Bypass -File script\check.ps1
```

In Docker, run the same checks on Linux with the oldest supported Rust, plus licences, known vulnerabilities and crate boundaries:

```powershell
docker compose run --rm check
```

Add a step name to run only that one: `docker compose run --rm check check lint`. The steps are `fmt`, `deny`, `lint` and `test`.

After changing anything in `docker/`, run `docker compose build`.

### Why the app isn't in the container

Tars is a Windows app that draws with Direct3D 11. The containers here run Linux and have no Windows desktop, so the app is built and run on Windows itself. Docker covers everything that doesn't need a real window, including the UI tests, which use GPUI's simulated one.

## Layout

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

See the [architecture](docs/architecture.md).
