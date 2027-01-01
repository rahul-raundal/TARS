# Tars architecture

This is the plan, and each phase builds part of it. Update this file when a decision changes.

## Stack

| Part | Choice | Status |
|---|---|---|
| Language | Rust, stable, edition 2024 | Needs 1.100.0 or newer: `gpui` 0.3.0 does not compile on 1.95.0 (`trim_prefix` is unstable there). GPUI pins 1.100.0 itself |
| UI framework | `gpui` 0.3.0 with `gpui_platform` 0.3.0 | Released 2026-12-09, Apache-2.0, pre-1.0 |
| Ready-made widgets | `gpui-component` 1.1.0 | Apache-2.0. Requires exactly `gpui` 0.3.0 |
| Storage | SQLite through `rusqlite`, with FTS5 for search | `rusqlite` 0.44.0 is current, MIT. Use its `bundled` feature, so SQLite is compiled in |

| Equations | `ratex-*` | Draws LaTeX as SVG in under 3 ms |
| Diagrams | `merman` with `resvg` | Mermaid without a browser, 16 to 66 ms each. Adds minutes to a full build |
| Code colours | `syntect` with `two-face` | |
| PDF | `hayro` | Pages take 2 to 11 ms |
| Video and sound | Windows' own media player | Only the formats that Windows can play |
| Live web pages, printing | `gpui-webview` 1.1.0 with `wry` | Uses the WebView2 that comes with Windows |
| Drawing | Excalidraw 0.18.1 in a web view | MIT. Adds about 1 MB. Its page is packed by `web/draw` |
| Calendars | `calcard` for ICS files, `jiff` for time zones | Apache-2.0 or MIT |
| Locked notes | `argon2` and `chacha20poly1305` | Argon2id for the password, XChaCha20-Poly1305 for the notes |
| Tray, notifications, spell check | `windows` | Windows' own parts |
| Import and export | `zip`, `csv`, `quick-xml` | PDF files are made by Microsoft Edge, without a window |
| Installer | Inno Setup 6 | Per user, not signed |

**Checked:** Cargo resolves all three UI crates to a single copy of `gpui` 0.3.0.
**Checked:** the C++ build tools link Rust programs on this PC, and `rusqlite` with `bundled` includes working FTS5 search.
**Checked:** a window using all three opens on this PC with Rust 1.101.0, in debug and release builds.

Pin the UI crates to exact versions and upgrade them together. `gpui-component` pins its own GPUI version, so it decides when we can move.

### What the widget library gives us, and what it doesn't

It has the sidebar, resizable panes, menus, popovers, dialogs, inputs, date picker, virtual lists, tables, charts and themes.

It has **no editable rich-text or block editor**. Its Markdown view is read-only and its editor is for source code. We build the block editor ourselves on GPUI's text shaping and `EntityInputHandler`. This is the largest and riskiest part of the project.

Zed's own `editor` crate is GPL-licensed. Don't copy code from it.

## Crates

```text
Tars/
  crates/
    tars/         the app: startup, windows, menus, settings
    tars_ui/      sidebar, notes list, theme, shared widgets
    tars_editor/  block editor view, text input, selection, slash menu
    tars_graph/   graph layout maths and the graph view
    tars_core/    document model, edits, undo, links, Markdown   (no GPUI)
    tars_store/   SQLite, migrations, search, attachments,
                  encryption, versions                            (no GPUI)
    tars_media/   equations, diagrams, code colours, PDF, video,
                  small pictures, downloads                       (no GPUI)
    tars_data/    properties, filters, sorts, formulas, charts,
                  automations                                     (no GPUI)
    tars_system/  tray, notifications, spell check, global keys   (no GPUI)
    tars_transfer/ import and export of files                     (no GPUI)
    tars_calendar/ calendar files, repeating events, time zones   (no GPUI)
  web/draw/       the page of the drawing window
  web/docs/       the website for people who use Tars
  docs/
```

- `tars_core`, `tars_store`, `tars_media`, `tars_data`, `tars_system`, `tars_transfer` and `tars_calendar` must never depend on GPUI. They are tested without a window.
- `tars_transfer` knows neither the database nor the window. It gets pages and gives files back, or the other way round. `tars_ui` connects it to the library.
- `tars_system` only does something on Windows. The app crate hands it to `tars_ui` through the `Desktop` trait.
- In `tars_graph`, the data, layout and camera modules don't import GPUI. Only the view and the drawing do.
- `tars_core` depends on no other Tars crate.
- Create a crate when its phase starts, not before. All of these exist now.
- `deny.toml` lists the crates allowed to use GPUI. Never add one of the six above.
- `tars_media` turns a source or a file into plain pixels. The editor turns those into pictures for the screen.

## Checks

| Where | Rust | What runs |
|---|---|---|
| Windows (`script/check.ps1`) | Your stable version | Format, lint, tests |
| Docker (`docker compose run --rm check`) | 1.100.0, the oldest supported | Format, licences, vulnerabilities, crate boundaries, lint, tests |
| GitHub Actions | Both | All of the above, plus a Windows release build |

The app itself can't run in Docker: it needs Windows and Direct3D 11, and the container runs Linux. UI tests do run there, because GPUI simulates the window.

## Document model

- A page is a tree of blocks. Each block has a permanent UUIDv7 ID, a parent, a sort key and a typed body.
- Text is stored as a plain string plus formatting ranges. Links and mentions are ranges that hold a target ID.
- A mention of a page, date or tag is one placeholder character (U+FFFC) in the text, and its style says what it stands for. Renaming a page changes no text offsets, so undo keeps working. Titles inside mentions are only labels: they are refreshed when a note opens and when the library changes, and that is not an edit.
- Links to pages and blocks are written `tars://page/ID#ID`. They hold IDs, so renaming or moving a page can't break them.
- A page block either holds its page (`SubPage`) or only links to it (`Link`). A page has one parent, so copies of a page block become links. Deleting the block that holds a page moves the page to Recently Deleted, and undo brings it back.
- The editor knows nothing about other notes. It asks through the `PageHost` trait, which `tars_ui` implements.
- Every change is an **operation**: insert, delete or move a block, edit text, set an attribute. Undo stores the reverse operations.
- In memory and in the database, the tree is an ordered list in which every block has a depth. A block's parent is the nearest block above it with a smaller depth. Moving a block moves everything inside it.
- `tars_core` has one method for each editing command, all built on two operations: replace a run of blocks, and replace text in a block. After every change the document repairs depths that make no sense, such as a child with no parent.
- Markdown and web content become blocks in `tars_core`. GPUI's Windows clipboard has no web content, so the app crate reads it with `arboard` and hands it to the editor.
- Undo history lives in memory for every note edited since the app opened. It is dropped if the note's text no longer matches it.
- A page with a block this version can't read is read-only, so editing can't damage it.
- Links may only be web or email addresses, or pages in Tars. This is checked when a link is made and again when it is clicked.
- One user action is one transaction, one undo step and one save.
- Columns, tables and synced blocks are containers in the same list. After each change the document repairs them: rows get equal lengths, merged cells stay inside the table, and a single column that is left becomes ordinary blocks.
- Synced content is stored once. An open page holds the blocks in every place that shows them, and an edit in one place is repeated in the others in the same undo step. Other open pages reload.
- Deleting the original of synced blocks that other pages show asks first: keep them there as ordinary blocks, or delete them everywhere.

Permanent IDs and operations also leave the door open for sync later. Sync itself is not designed here.

## Storage

`pages`, `folders`, `blocks` and `settings` exist so far, created by migration `0001_notes.sql`. `0002_blocks_and_page_look.sql` added block depth and the look of a page. `0003_links_tags_and_search.sql` added parent pages, locks, favourites, smart folder rules, `links`, `page_tags`, `page_text` and `search`. Real data folders use the first two, so they may never be edited. Treat the third the same way. `0004_files_and_synced_blocks.sql` added icons, covers, files and synced blocks. `0005_databases.sql` added databases. `0006_templates_and_linked_databases.sql` added templates, the settings of a database, and databases that show the rows of another one. `0007_history_locks_and_comments.sql` added the archive, locked notes, versions, comments, reminders, own emoji and the text of PDF files. `0008_calendars.sql` added calendars. Columns below that it lacks come with the phase that needs them.

One database in the folder that the user chose, plus an `attachments` folder with files named by content hash. See [Where the notes are](#where-the-notes-are).

| Table | Holds |
|---|---|
| `pages` | Title, icon, cover, folder or parent page, created, edited, deleted, last opened, pinned, place among the favourites, checklist state, font, small text, full width, edit lock (P05), whether it is a template, when it was archived |
| `folders` | Name, parent, sort settings, and rules when it is a smart folder |
| `blocks` | Page, position, depth, type, JSON body with a version number. Bodies are version 8, which added times, reminders, own emoji and commented text. Older versions still open |
| `settings` | One JSON value for each key |
| `links` | From page and block, to page (may be empty) and block, typed title, kind. A copy of what is in the blocks |
| `page_tags` | The tags of each page, also a copy. A tag exists while a page has it, so there is no `tags` table |
| `page_text` | The text of each page as people read it, for searching |
| `attachments` | Hash, size, when it was added, and since when no note uses it |
| `page_files` | The files and websites of each page with their names, also a copy |
| `synced`, `synced_blocks` | Content shown in more than one place |
| `synced_places` | Which pages show it, also a copy |
| `databases` | Marks a page as a database: its two locks, the next unique ID, settings for sub-items, dependencies and the usual template as JSON, and the database whose rows it shows if it is a linked one |
| `properties` | Name, kind, order, whether pages show it, settings such as the options of a select as JSON, and when it was deleted |
| `views` | Name, layout and order, with its columns, filters, sorts, groups and totals as JSON |
| `database_rows` | Unique ID and place of each row. The row itself is an entry in `pages`, with the database as its parent |
| `property_values` | One JSON value for each cell that is not empty |
| `page_versions`, `version_files` | What pages said before, and the files that those versions need |
| `vaults` | One row for each password that notes were locked with: its hint, and a random key that is encrypted with the password |
| `sealed_pages`, `sealed_files` | The encrypted content of locked notes, and the files they need |
| `page_comments` | All comments of a page, encrypted if the note is locked |
| `calendars` | Name, colour, address, whether it is shown, and the last downloaded file with its time |
| `event_notes` | Which page is about which event |
| `reminders` | When to remind the user, a copy of what is in the blocks and cells |
| `schedule_runs` | When repeating templates and scheduled automations last ran |
| `custom_emoji` | Names and pictures of the user's own emoji |
| `file_text`, `file_search` | The text inside PDF files, and its FTS5 index |
| `search` | FTS5 index of `page_text`, kept up to date by triggers |

Rules:

- A link to a page that doesn't exist is saved with its typed title and no target. That is what the graph's "existing files only" switch hides.
- `links`, `page_tags`, `page_text`, `page_files`, `synced_places` and the checklist state are rewritten in the same transaction as the blocks they come from.
- A page is a row while its parent is a database. If it moves away, its values stay and come back with it. Rows are left out of the lists of notes, except in search and the graph.
- A deleted property keeps its values until the database is deleted, so it can be restored.
- Filtering, sorting and grouping happen in `tars_data`, in memory. A database loads its rows when it is first shown. SQL never looks inside a cell.
- A linked database has only views. Its properties and rows are those of its source, so an edit in either place shows in both. When the source is deleted for good, a linked page stays but is no longer a database.
- Both sides of a two-way relation are stored. They are always changed together, in one transaction and one undo step.
- Results of formulas and rollups are never stored. `World` in `tars_data` works them out from the databases they lead to, each cell once. A cell that needs itself shows an error, chains may be 15 properties deep, and the work and length of one cell are limited, so a formula can't hang the app.
- Formulas are stored with the IDs of properties, so renaming one breaks nothing.
- A template is a page that is in no list, search or graph. The template of a row belongs to its database.
- Charts are drawn once in `tars_data` as shapes. The screen and the saved PNG and SVG files use the same shapes.
- Every change to a database is one `Edit` with an opposite, which undo applies. A change is saved in one transaction.
- All windows share one `Library`. A window that saves a note tells the others, which reload it unless the user is typing there.
- A file that no note has used for 30 days is deleted at the next start, before a note opens. Until then undo and Recently Deleted can bring it back.
- Use WAL mode with foreign keys on. One background writer owns all writes.
- Migrations are numbered, only move forward, and each has a test. Back up the database file before migrating.
- Save within 400 ms of an edit, and always on page switch and on exit. Continuous typing is saved every 400 ms.
- The app locks `tars.lock` in the data folder, so two copies never open the same notes.

### Where the notes are

- `%LOCALAPPDATA%\Tars` is the home of Tars. It always holds `logs`, `crashes` and `location.json`, which names the folder with the notes. Without that file the notes are in the home itself, as they were before there was a choice. `place.rs` in `tars` decides this.
- If nothing is known and the home has no notes, Tars asks. If a folder is known but has no `tars.db`, Tars says that the notes are missing. It never starts empty ones there by itself, as the disk may only be unplugged.
- A chosen folder with other files gets a folder `Tars` inside. One that already has notes is opened at the start, and refused for a move.
- Moving happens at a restart, before anything is open. The settings only write `moving_to` and quit.

```text
copy files -> compare each with its original -> check tars.db -> give it its name
  -> location.json names the new folder -> open the notes -> remove the old ones
```

- The database gets its name last, so a folder with `tars.db` is always complete. After a crash the next start goes on. After an error the copy is removed and the old folder stays in use.
- Only what Tars made is removed from the old folder. `relocate.rs` in `tars_store` lists it, so **a new file or folder beside the database must be added there**, or it stays behind.
- What websites stored (`web`) may be left behind if a browser process still holds it. The user then signs in again.

**Locked notes**

- A locked note has no rows in `blocks`, or in anything worked out from them such as links, tags and search. Its content is one encrypted value in `sealed_pages`. The title stays readable.
- The password makes a key with Argon2id. That key only opens a second, random one, which encrypts the notes. A new password therefore doesn't mean encrypting every note again.
- Neither the password nor an open key is written to disk. There is no recovery if the password is lost, and the app says so where a password is set.
- Notes lock again when Tars wasn't used for 15 minutes, which can be changed, and when Tars closes.
- Attached files are not encrypted. Neither are backups that were made before a note was locked.

**Versions**

- A page gets a version every 10 minutes while it is edited, and 2 minutes after the last edit. Restoring one first keeps what the page says now, so it can be undone.
- Versions hold the title and the blocks, not the properties of a row.

**Reminders, templates and automations**

- `Library` looks every 20 seconds at what is due, on the same clock for all windows. Nothing happens while Tars is closed. What was missed runs once at the next start.
- Times are stored as clocks show them, without a time zone.
- An automation waits 3 seconds after an edit, so several edits count as one. What an automation changes doesn't start another one. What a button changes does.

## How data moves

```text
key press -> tars_editor -> operation -> tars_core updates the page in memory -> repaint
                                   \--> background writer -> SQLite, links, search index
                                                                     \--> graph refresh
```

Typing never waits for the disk.

**The graph**

- Only a graph on the screen does any work. Drawing it asks for the next layout step, so a hidden one stops.
- Each step runs on another thread while the last one is shown. The step's result appears with the next frame.
- A change to the notes marks the graph as out of date. It reads the library again a quarter of a second later, and dots that were there stay where they are.
- Dots, lines and arrows are small pictures that the graphics card stretches. Drawing 10,000 lines as paths managed 13 frames a second, and as pictures 57.

**Import and export**

- An export first lists every page it needs, then writes the files on another thread. What the format can't hold is counted and shown at the end.
- An import turns files into pages in memory, and saves them all in one transaction. If one file can't be read, the others still arrive, and it is listed.
- Nothing is downloaded during an import. Pictures that are only on the web stay links.

**Outside the windows**

- With the tray icon on, Tars goes on after its last window closes. A second start of Tars shows the running one, which it finds by the data folder.
- Windows tells Tars to end when it shuts down, and so does the installer. Tars saves first, and has 4.5 seconds for it.
- Spell check uses Windows' own dictionaries, on its own thread. Nothing is sent anywhere.

**Screen readers and keys**

- Everything that can be clicked has a role and a name, given by `pressable` in `tars_ui` or by the widget library.
- GPUI doesn't tell screen readers about plain text, so the editor hands its text over itself, 200 blocks before and after the cursor, with words such as "Heading 1" and "To do".
- F6 and Shift+F6 go between the sidebar, the list and the note, because Tab belongs to the text.

**Looks**

- `theme/palette.rs` in `tars_ui` decides the colours of a look, and `theme/surface.rs` paints the window and its panes. A view takes its background from `theme`, never from a look directly.
- `backdrop.rs` in `tars_media` draws the four pictures or opens the user's own, blurs a copy and measures its colours. That happens on another thread.
- Glass gets denser until grey text, and text on a selected row, have a contrast of 4.5 to 1 on the brightest and darkest part of the picture. `readable` moves only the lightness of a colour, so it keeps its hue.
- The user's own pictures are copied to `backdrops` in the data folder. The chosen look is part of the settings.
- The font with dot letters is made by `dot_font.rs` in `tars_media` when Tars starts, so no font file is shipped.

**Files and web pages**

- Attachments have no extension on disk. To open one in another program, Tars copies it to the temporary folder with its name, read-only. It never opens programs or scripts.
- Tars contacts a website only when the user adds a link as a bookmark, mention or picture, or clicks "Load this page". Opening a note contacts nothing.
- A live web page is a Windows control drawn over the window, so Tars hides it while a menu, dialog or another view is open. Links that open a new window go to the browser, and downloads are refused. Cookies are kept in `web` in the data folder.
- Video frames, PDF pages and drawings are made on other threads and shown as pictures.

## Drawings

- A drawing is a `Media` block with a picture whose name ends in `.excalidraw.png`. That file is an ordinary PNG with the drawing inside, a format that other apps read too. So there is no block kind of its own, and copying, versions and export needed no changes.
- Pictures are made at twice their size to be sharp, and shown at half of it.
- `draw_window` in `tars_ui` shows Excalidraw in a `WebView`. The page, its script and its fonts are part of the program and served through a custom protocol. Its content security policy allows nothing else, so it works offline and a drawing from a stranger can't report that it was opened.
- The page sends a new picture about a second after each change. The window keeps the latest one in memory. It goes into the note when the window is left or closed, on Ctrl+S, and otherwise every 30 seconds. Storing every change would fill the undo history and the attachments folder.
- If the note is open, the picture goes through its editor and can be undone. If not, `Library::set_drawing` reads, changes and saves the note in one step in the database. The same step is used just before a note locks and when Tars quits, where there is no time to wait.
- `crates/tars_ui/drawing` is made by a script and is committed, so building Tars doesn't need Node. To make it again, run `npm ci --ignore-scripts` and `npm run build` in `web/draw`.

## Calendars

- `tars_calendar` reads a calendar file and gives the events between two days, on the user's own clock. It knows neither the internet nor the database.
- `Calendar::between` works out repeating events each time for the days on the screen, on another thread. Nothing about single events is stored.
- `calcard` parses the files. It also finds the days of a repeating event, but only gets a small made-up event without a time zone: with the real one it compares the end of the series in the wrong zone.
- An event is known by its ID and, if it repeats, by the day for which it was planned first. Both stay the same when one or all of them are moved to another hour, so its note does too.
- The library downloads each calendar every half hour, and five minutes after a failure. The last file is kept in the database, so the events are there without the internet.
- The address of a calendar is a secret: whoever has it can read the calendar. It is stored as plainly as the notes are, is never logged, and is only sent to the website it names. The Windows web cache isn't used.
- Tars only downloads from addresses that the user pasted. Links inside events are only opened when they are clicked, and only if they are `https`.

## Documentation for users

- `web/docs` is a website made with Bun, React and TypeScript: Next.js with Fumadocs, Tailwind and HeroUI. It is not part of the app, and building Tars doesn't need it. Its packages have exact versions, as in `web/draw`.
- It is for people who use Tars. `docs/` stays the place for the spec, the roadmap and this file.
- The frame around the pages is adapted from the documentation of HeroUI (Apache-2.0). Those files say so, and the licence is in `web/docs/licenses`. Its name, logo and pictures are not used.
- `src/styles/looks.css` has the four looks with the colours of `theme/palette.rs`. If a colour changes there, change it here too.
- Examples that can be tried are small React copies of the editor, because GPUI can't run in a browser. `src/editor/blocks.ts` follows the rules of `tars_core`, and its tests repeat those of `commands.rs`. In the same way, `src/notes` follows the search in everyday words and the forces of the graph. A test compares the shortcuts and their keys with the key bindings of the app.
- The finished site is plain files. The search index is one of them, and searching happens in the browser.

## Performance targets

These are goals I'm proposing. They get measured in the phase that introduces the feature.

| What | Target | Phase |
|---|---|---|
| Key press to screen, 5,000-block page | under 16 ms | 2 |
| Cold start to usable window | under 1 second | 1 |
| Scrolling a list of 10,000 notes | 60 fps | 1 |
| Search across 10,000 notes | under 100 ms | 4 |
| Graph with 5,000 dots | 60 fps while moving | 5 |

## Main risks

| Risk | What we do about it |
|---|---|
| Block editor is hard: IME, selection across blocks, undo | Phase 2 does only this. No extra block types until it is solid. |
| GPUI is pre-1.0 and changes often | Exact version pins. Upgrades get their own change. |
| `gpui-component` may lag or change | Wrap its widgets in `tars_ui` so replacing one touches one place. |
| Video, sound and web pages use parts of Windows | They sit behind small interfaces in `tars_media` and `tars_ui`, which other systems can fill in later. |
| Losing notes | Transactions, backups before migration, crash tests from Phase 1. |
| A forgotten password | Nothing can be done. The app says so when a password is set, and asks for a hint. |
| Scope is very large | Every phase ends with an app you can use. |
