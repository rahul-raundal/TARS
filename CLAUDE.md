# Tars

Windows desktop notes app in Rust and GPUI: Apple Notes layout, Obsidian graph, Notion editor and databases. Local only, single user, SQLite.

- What to build: `docs/product-spec.md` (every feature has an ID, phase and fit)
- When: `docs/roadmap.md`
- How: `docs/architecture.md`

## Working rules

- Work on one phase at a time. Don't build items from a later phase.
- Items marked **Spike** need a short experiment and the user's decision first.
- Items marked **†** in the spec are unconfirmed. Check the real product's behaviour before building.
- While building features, only do quick compiles. The user wants the full checks at the end: `script/check.ps1` on Windows and `docker compose run --rm check`. Still write tests alongside the code.
- Run the app with `TARS_DATA_DIR` set to a scratch folder, so development never touches real notes.
- UI changes must also be run and looked at. Passing tests is not enough.

## Skills

In `.claude/skills/`. This file wins where they disagree.

- `rust-skills`: use for all Rust code.
- `sqlite-migrations`: use before any change to the schema or to code that writes the database.
- `modern-web-guidance`: only for HTML, CSS or JavaScript, such as HTML export. The app's UI is GPUI, not web. Read its bundled `guides/` folder. Don't run its `npx ...@latest` commands, which download and run unpinned code.

## Rust rules

- No `unwrap()` or `expect()` outside tests, except for a true invariant explained in the message.
- Library crates return typed errors (`thiserror`). The app crate may use `anyhow`.
- Never drop an error silently. Handle it, return it, or log it with context.
- No `unsafe` without a `// SAFETY:` comment and a reason safe code won't do.
- Use enums over groups of booleans: `Idle | Loading | Ready | Failed`.
- Match your own enums exhaustively, without `_`, so new variants cause compile errors.
- Use newtypes for IDs (`PageId`, `BlockId`). Never pass raw strings or UUIDs around.
- Prefer `#[expect(lint, reason = "...")]` to `#[allow]`.
- Text offsets are UTF-8 bytes on character boundaries. Convert UTF-16 only at the GPUI input boundary. Move the cursor by grapheme.
- Never log note content. Panic messages can contain it, so they go only in the crash report.
- New dependencies need a reason and a permissive licence. No GPL code, including Zed's `editor` crate.

## Crate boundaries

- `tars_core`, `tars_store`, `tars_media`, `tars_data`, `tars_system`, `tars_transfer` and `tars_calendar` must not depend on GPUI.
- Only `tars_store` touches SQL. Queries always use bound parameters.
- Document changes go through operations in `tars_core`. Views never edit blocks directly, or undo breaks.
- Use `gpui-component` widgets through `tars_ui`.
- `deny.toml` enforces which crates may use GPUI. Don't widen it to get a build passing.

## GPUI rules (0.3.0)

GPUI is pre-1.0 and most online examples are for older versions. Check names against the pinned source in `~/.cargo/registry/src/*/gpui-0.3.0/`, especially `examples/`. The gpui.rs guides follow the main branch and its migration page lists unreleased changes.

**Versions**
- Pin `gpui`, `gpui_platform` and `gpui-component` exactly and upgrade them together.
- `cargo tree -d` must show one `gpui`. Two copies give two different `App` types.

**State**
- `Entity<T>` with `Render` is for views with state. `#[derive(IntoElement)]` with `RenderOnce` is for stateless pieces.
- Call `cx.notify()` after any change that affects the screen. `update` doesn't do it for you.
- `render` only builds elements: no I/O, no database calls, no heavy work.
- Never read or update an entity inside its own `update`. It panics, even when reached through another entity.
- Inside a closure use the `cx` it gives you, not the outer one.

**Ownership**
- Cloning an `Entity` clones a strong handle. Two entities holding each other leak, so back-references use `WeakEntity`.
- Tasks and callbacks stored on an entity capture `WeakEntity`.
- Store a `Subscription` in a field or call `.detach()`. Dropping it cancels it, and `let _ =` drops it at once.

**Observe or subscribe**
- `cx.observe`: something changed, read the latest state.
- `cx.subscribe` with `EventEmitter`: you need to know what happened.

**Async**
- `cx.spawn` runs on the UI thread. Disk, search, parsing and graph layout go in `cx.background_spawn`.
- Dropping a `Task` cancels it at its next `.await`. Store it, await it, or `.detach_and_log_err(cx)`.
- Saves must not be cancelled by closing a view. The writer owns them.
- Give overlapping requests an ID and ignore stale results.
- Never block the UI thread or call `std::thread::sleep`. Use `cx.background_executor().timer(..)`.

**Input and focus**
- User commands are actions (`actions!`) with key bindings scoped by `.key_context(..)`, not raw key handlers.
- `.on_action` fires only on the focus path, so pair it with `.track_focus(..)`.
- GPUI doesn't bind Tab. Bind it to `focus_next` and `focus_prev`.
- Clickable `div`s need an `.id(..)`.
- Text input goes through `EntityInputHandler`, or IME breaks. `examples/input.rs` is the reference.

**Performance**
- Rows of equal height use `uniform_list`. Rows of varying height, such as blocks, use `list` with `ListState`, and call `splice` when a height changes.
- Write a custom `Element` only when built-in ones can't do it: the block text and the graph.

**Testing**
- UI tests use `#[gpui::test]` with `TestAppContext`, and need the `test-support` feature in dev-dependencies.
- Use `run_until_parked()`, `simulate_keystrokes` and `simulate_input`. Never sleep.
- Bug fixes start with a failing test.
- Property tests cover the document model: any edits followed by undo give back the original.

## Windows build

- Needs Rust 1.100.0 or newer, the MSVC C++ build tools and a Windows SDK.
- Release builds need `fxc.exe` from the SDK. If it isn't found, set `GPUI_FXC_PATH` to its full path.
- `where.exe link.exe` must list the Visual Studio one first, not Git's.
