# Tars

A desktop notes app for Windows, written in Rust with [GPUI](https://gpui.rs). Notes are stored on your computer only.

**Status:** Phases 1 to 8 are built: notes in folders, with a Notion-style block editor, media, links between pages, tags, smart folders, search, a graph of all notes, and databases with formulas, relations, calendars, timelines, charts and forms. Some checks are still open. See the [roadmap](docs/roadmap.md).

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
| `TARS_DATA_DIR` | Use another data folder. The default is `%LOCALAPPDATA%\Tars`. |
| `TARS_LOG` | Log detail, for example `debug`. The default is `info`. |

Logs go to `logs` in the data folder, and crash reports to `crashes`. Nothing is uploaded.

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
  tars_store/  SQLite database, migrations and backups
docker/        image and script for the container checks
docs/          product spec, roadmap, architecture
script/        Windows helper scripts
```

More crates arrive with their phases. See the [architecture](docs/architecture.md).
