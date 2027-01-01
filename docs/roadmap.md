# Tars roadmap

Fourteen phases, 0 to 13. Each ends with an app that runs. IDs such as L01 refer to [product-spec.md](product-spec.md), where every item carries its phase.

**A phase is finished when** its exit checks pass, formatting, lint and tests are clean, and you have tried it and agreed.

| Phase | Name | Size | You can then |
|---|---|---|---|
| 0 | Foundation | Small | Open an empty Tars window |
| 1 | Apple Notes shell | Medium | Keep plain-text notes in folders |
| 2 | Editor core | Very large | Write formatted text that feels right |
| 3 | Blocks and commands | Large | Write the way you do in Notion |
| 4 | Links, tags and search | Medium | Connect and find notes |
| 5 | Graph | Medium | Explore notes as in Obsidian |
| 6 | Rich blocks and media | Large | Use images, tables, columns, code and synced blocks |
| 7 | Databases, part 1 | Large | Use tables, boards, lists and galleries |
| 8 | Databases, part 2 | Very large | Use relations, formulas, calendar, timeline and charts |
| 9 | Finish and release | Large | Install it, lock notes, import and export |
| 10 | Looks | Medium | Change how all of Tars looks |
| 11 | Drawing | Medium | Draw diagrams without learning a syntax |
| 12 | Calendars | Medium | See the events of other calendars and write notes about them |
| 13 | Documentation | Large | Read how everything works, with examples to try |

The graph waits until Phase 5 because it needs links to draw.

---

## Phase 0: Foundation

**Before starting:**
- Visual Studio 2022 C++ Build Tools and Windows 11 SDK 10.0.26100, including `fxc.exe`: installed 2026-12-25.
- Rust 1.100.0 or newer: 1.101.0 installed 2026-12-25.

**Build**
- Git repository, Cargo workspace, `.gitignore`, `rust-toolchain.toml`
- Formatting, Clippy rules, and dependency and licence checks
- Error handling, log files and a crash log
- Docker container for every check that doesn't need Windows
- GitHub Actions: the Docker checks, plus lint, test and release build on Windows
- A window that opens using the shared theme

**Exit checks**
- The window opens in debug and release builds.
- `cargo tree -d` shows one copy of `gpui`.
- One unit test and one `#[gpui::test]` pass.

## Phase 1: Apple Notes shell

**Build**
- Three-column window with Windows buttons, light and dark theme
- SQLite storage, migrations and autosave.
- Folders, pinned notes, date groups, sorting, counts, Recently Deleted
- Plain-text notes, saved as paragraph blocks from day one so nothing needs converting later
- Graph icon in place, opening an empty screen

**Exit checks**
- Notes survive a forced kill of the app during typing, apart from the last moment of input.
- A list of 10,000 notes scrolls smoothly.
- Snap layouts, high-DPI and moving between monitors work.

**Status, 2026-12-25:** built. Window and storage tests pass. The three exit checks above still need a real run.

## Phase 2: Editor core

The riskiest phase. It adds almost no visible block types on purpose.

**Build**
- Block tree on screen, drawing only what is visible
- Cursor, mouse and keyboard selection, including across blocks
- Bold, italic, underline, strikethrough, inline code, links
- Undo and redo, copy and paste
- IME input for Hindi, Japanese and Chinese, plus emoji and accents

**Exit checks**
- Typing in a 5,000-block page stays under 16 ms per key.
- Random-edit tests always undo back to the exact starting page.
- Microsoft Hindi and Japanese IMEs type correctly, with the candidate window beside the cursor.

**Status, 2026-12-25:** built. The random-edit test passes. In a 5,000-block note a key takes about 3 ms in an optimised build (95% under 5 ms, slowest 8 ms). That covers handling the key and building the next frame, not the graphics card showing it. Measure again with `cargo run --release -p tars --example typing_speed`. The input-method code passes simulated tests, but real Hindi and Japanese keyboards still need a try by hand.

## Phase 3: Blocks and commands

**Build**
- Headings, lists, to-dos, toggles, quotes, callouts, dividers
- `/` menu, floating toolbar, drag handles, turn into, colours
- Markdown shortcuts and Notion's keyboard shortcuts
- Paste from Markdown and the web

**Exit checks**
- Every Phase 3 row in the spec works.
- Every command can be done with the keyboard alone.

Ctrl+Shift+8 (code) and Ctrl+Shift+9 (page) start working when those blocks arrive in Phases 6 and 4.

**Status, 2026-12-26:** built. Tests pass for the block commands, menus, shortcuts, dragging and pasting. Every block type and menu has been looked at in the real window. In a 5,000-block note of mixed blocks a key takes about 10 ms in an unoptimised build (95% under 15 ms), so the 16 ms goal holds. Still to try by hand: pasting from a real browser, and dragging with a real mouse. Windows can keep Ctrl+Shift+0 for switching keyboards; the `/` menu also has Text.

## Phase 4: Links, tags and search

**Build**
- Sub-pages, `[[` and `@` links, backlinks, links to blocks
- `#tags`, smart folders, favourites, recents
- Full search and find in page
- Gallery view, separate note windows, page lock

**Exit checks**
- Renaming or moving a page breaks no links.
- Search over 10,000 notes answers in under 100 ms.
- Restoring a deleted page restores its links.

**Status, 2026-12-26:** built. Window tests cover the exit checks: links survive renaming, moving, deleting, restoring and a restart. The new screens have been looked at in the real window, and a version 2 database upgraded without errors.

Search over 10,000 notes in a release build takes 1 to 55 ms in the middle case. The slowest single search was 104 ms, for three words that nearly every made-up test note contains.

Typing in a 5,000-block note is about 3 ms (12%) slower than in Phase 3, measured side by side in unoptimised builds. On battery that is 27 ms a key, and the Phase 3 build takes 24 ms there. The 10 ms noted for Phase 3 came from a faster run, probably on mains power. Measure the 16 ms goal again in a release build on mains power.

Suggested searches for attachments (part of F08) arrive with attachments in Phase 6. Still to try by hand: the back and forward buttons of a real mouse.

## Phase 5: Graph

**Build**
- Force layout on a background thread
- Zoom, pan, hover, drag, click to open
- Filters, colour groups, display and force settings (the attachments filter waits for Phase 6)
- Time-lapse and local graph with depth

**Exit checks**
- 5,000 dots move at 60 fps.
- Every Phase 5 row in section 5 works.
- Settings are remembered, and Restore defaults works.

**Status, 2026-12-26:** built. With 5,000 notes and about 10,000 links, the moving graph shows 60 frames a second in an unoptimised build on mains power (95% of frames within 18 ms). One layout step takes about 4 ms, on another thread. Measure again with `cargo run --release -p tars --example graph_speed`.

Tests cover zooming, panning, dragging, clicking, the time-lapse, filters, hidden folders, the graph around a note, and saving and restoring settings. The screens have been looked at in the real window, light and dark.

What happens when a dot is let go (G06) is still unconfirmed: Obsidian's help doesn't say. In Tars the dot joins the moving layout again, and positions are not saved.

Still to try by hand: dragging dots and turning the wheel with a real mouse.

## Phase 6: Rich blocks and media

**First, short experiments** for equations, Mermaid, web embeds, video, audio and PDF. Each ends in build it, use the fallback, or drop it. You decide.

**Build**
- Images, files, bookmarks, attachments browser
- Simple tables, columns, synced blocks
- Code blocks with highlighting, contents list, breadcrumb
- Page icons and covers

**Exit checks**
- Columns, tables and synced blocks all work with undo, drag and copy.
- Deleting a synced original explains what will happen first.

**Decided after the experiments, 2026-12-26:** all of them are built. Web pages load only after a click, and hide while a menu or dialog is open.

**Status, 2026-12-26:** built. Tests cover making, editing, copying, dragging and undoing tables, columns and synced blocks, the question before a synced original is deleted, files, equations, diagrams, icons, covers, the outline and the attachments browser. The new screens have been looked at in the real window.

Known limits:
- Tables, code and pictures copied from a website are pasted as plain blocks of text.
- Video and sound play only the formats that Windows supports.
- The preview of a video in the attachments browser is an icon.

Notion's help confirms neither Mermaid diagrams (B22) nor three backticks for code (K12), so Tars follows general knowledge of both.

Still to try by hand: hearing sound, real websites such as YouTube and Figma, and dropping files from Explorer.

## Phase 7: Databases, part 1

**Build**
- Properties, and rows that are real pages
- Table, board, list and gallery views
- Simple filters, sorts, groups and column totals

**Exit checks**
- A table with 10,000 rows scrolls, filters and sorts smoothly.
- Changing a property's type warns before losing data.

**Status, 2026-12-26:** built. In an unoptimised build, sorting, filtering or grouping 10,000 rows and drawing the result takes about 40 ms, and one step of scrolling about 10 ms. This was timed in tests, without a graphics card. Still to do: watch it scroll in a release build.

Tests cover making databases, typing in cells, new options, undo, filters, sorts, groups, totals, dragging rows and cards, the warning before a type change, opening rows beside the table and moving between them, frozen columns, locks, restoring a property, and turning a table into a database. The new screens have been looked at in the real window, light and dark.

Notion's help confirms percent (D18). It doesn't say how these work, so Tars follows general knowledge: the exact conditions of each filter, whether a new row takes the value of its group or filter, that empty cells are sorted last, and the shortcuts for the next and previous row (Ctrl+Shift+J and Ctrl+Shift+K).

Known limits:
- Text cells hold plain text, without bold or links.
- Typing 50 in a percent property means 50%.
- Search finds rows by their title and page, but not by their other properties.
- The attachments browser doesn't list files that are only in a property.
- A copied page still shows the same database, not a copy of it.
- Where a synced block shows a database, only one of its places shows the rows. The others show a link.
- Undo inside a database is forgotten when Tars closes.
- On the page of a row, long lists of properties scroll separately from the text.

Still to try by hand: dragging rows, cards and column edges with a real mouse, and opening links, mail and phone numbers.

## Phase 8: Databases, part 2

**Build**
- Relations, rollups, formulas
- Calendar, timeline, charts, forms
- Sub-items, dependencies, templates, buttons, linked views
- Advanced filters and colour rules

**Exit checks**
- Every listed formula function has tests.
- Circular formulas and relations show an error and never hang.

**Status, 2026-12-26:** built, and both exit checks pass as tests. Every function has examples that are run, and circular formulas, circular relations and very deep formulas end with an error.

Tests also cover, in a window: moving cards in the calendar, moving bars and what waits for them, clicking a chart, answering a form, linked databases, relations with rollups and formulas, sub-items, templates, buttons, filling many cells and sub-groups. The new screens have been looked at in the real window: most in light, and the main ones in dark.

Known limits:
- Patterns in formulas have no look-ahead and no back-references, so that a pattern can never hang.
- A question in a form can't be duplicated.
- Weeks start on Monday, and this can't be changed yet.
- A place is only an address. There is no map.
- A form is filled in inside Tars. There is no link to send to others.
- A button block adds its blocks as Markdown, so it can't add what Markdown has no way to write.
- The limits of Phase 7 still apply.

Still to try by hand: dragging calendar cards, timeline bars and form questions with a real mouse, and saving a chart with the real dialog.

## Phase 9: Finish and release

**Build**
- Locked notes, version history, reminders, Quick Note
- Automations and repeating templates
- Import and export
- Installer, updates, spell check, tabs, editable shortcuts
- Screen reader and keyboard-only review

**Exit checks**
- Export followed by import keeps everything the format supports, and lists what it can't.
- A clean Windows PC can install, update and uninstall without losing notes.

**Decided, 2026-12-26:**
- Spell check and search inside PDFs are built.
- Tars stays in the tray when its last window closes, unless that is turned off.
- The installer isn't signed, because a certificate costs money, so Windows shows a SmartScreen warning. Tars never looks for updates. A newer installer is run by hand.

**Status, 2026-12-26:** built. Tests cover locking notes and changing the password, versions, comments, reminders, repeating templates, automations, tabs, shortcuts, the toolbar, own emoji, spelling, search in everyday words and inside PDFs, and using the window with keys alone. The first exit check passes as a test: notes and databases are exported, imported again and compared, and what is lost is listed.

The new screens have been looked at in the real window, most in the dark look and some in the light one. Printing opened its preview there. Windows' accessibility interface reads the sidebar, lists, text and tables of the running app.

The second exit check passes on the PC that Tars is developed on, 2026-12-27. The installer (28 MB, made with Inno Setup 6.7.4) installed Tars without an administrator, updated it while it was open, refused to go back to an older version, and uninstalled it. A folder with 93 pages was identical afterwards. A PC that never had developer tools on it is still to try.

Tars also compiles on Linux, but its window was never opened there. PDF export, video and sound, web pages, pasting formatted text, spell check, the tray, notifications and an installer are missing on Linux. A Linux version would be a phase of its own.

Known limits:
- A forgotten password can't be recovered. Files attached to a locked note aren't encrypted, and older backups can still hold its text.
- Versions don't keep the properties of a row, or the settings of a database.
- Reminders and automations need Tars to run. It doesn't start with Windows.
- Scanned PDFs have no text to search, and Hindi PDFs work only in part.
- Words are only checked in languages that Windows has a dictionary for, and only in Latin script.
- A PDF file is made for one note at a time and needs Microsoft Edge.
- Exporting a folder or everything leaves out locked and archived notes, and says how many.
- An import doesn't download pictures from the web, and relations from Notion arrive as text.
- Tabs are not remembered after Tars quits.

Still to try by hand: the real tray icon, notifications and the quick note keys, a real printer, a real export from Notion, Obsidian and Word, and listening with Narrator or NVDA.

---

## Phase 10: Looks

- Dot matrix: black, white and one red, with titles made of dots
- Glass: panes of frosted glass over a picture, which gives the app its colours
- Blueprint: white lines on blue paper, with handwritten titles
- An Appearance section in the settings, with a small picture of each look

**Exit checks**
- Every screen can be read in every look, light and dark.
- The Classic look is as it was.

**Status, 2026-12-27:** built. Tests cover choosing and keeping a look, the colours taken from a picture, and that text on glass reaches a contrast of 4.5 to 1, also over the worst part of the picture. The main screens have been looked at in the real window in each look, but not every screen in every look.

Known limits:
- GPUI can't blur what is behind an element, so glass shows a copy of the picture that was blurred once. Menus and dialogs have a plain background.
- The dot letters cover Latin script. Other scripts are shown in the normal font.
- Blueprint uses fonts that come with Windows. Without them the normal font is used.

---

## Phase 11: Drawing

- `/drawing` adds a drawing to a note and opens it in a window of its own
- A drawing in a note is an ordinary picture, so it can be resized, copied, captioned and exported
- Double-click or the pencil opens it again

**Exit checks**
- Somebody who never saw the syntax of Mermaid can draw two boxes and an arrow.
- Nothing that was drawn is lost by closing the window, leaving the note, locking it or quitting.

**Decided, 2026-12-27:** Excalidraw (MIT) is used, and shown in a web view, rather than a canvas of our own.

**Status, 2026-12-27:** built. Tests cover adding, changing, erasing and undoing a drawing, notes that were left or locked meanwhile, and what the page may load. In the real window, drawing, writing in Hindi, reopening, erasing, and closing in the middle of a word were tried.

Known limits:
- Drawing needs WebView2, so it only works on Windows. The pictures are shown everywhere.
- A drawing keeps its white paper in dark looks.
- The text in a drawing isn't found by the search.
- Chinese, Japanese and Korean use a font of Windows, not a handwritten one.

---

## Phase 12: Calendars

- Paste the ICS link of a calendar from Google, Outlook, iCloud or another app
- A calendar page with months and weeks, from the sidebar, the button beside the graph or Ctrl+Shift+C
- The details of an event, a button for its video call, and a note about it
- A Calendars section in the settings

**Exit checks**
- Repeating events, exceptions and time zones land on the right day and hour.
- The last events are shown without the internet.
- A note stays with its event when the event moves.

**Decided, 2026-12-27:** links come first, because they need no account, no approval by Google or Microsoft and no server. Signing in comes later, if at all.

**Status, 2026-12-27:** built. Tests cover repeating events with their exceptions in several time zones, wrong links, no internet, hiding and removing, and notes that stay with a moved event. A month with 16,000 events is worked out in about 0.05 seconds. In the real window, made-up calendars were added and looked at in every look. Still to try: real links of Google, Outlook and iCloud.

Known limits:
- Calendars are only read. Events can't be added or changed.
- Google and Outlook can take hours to put a change into the link.
- A work account may not allow such links.
- Events don't give reminders, and they aren't found by the search.

---

## Phase 13: Documentation

A website for people who use Tars, in `web/docs`.

**Build**
1. The site in the style of HeroUI's documentation, with the four looks as themes
2. Getting started, all shortcuts, and a page with an example for every kind of block
3. Pages about databases
4. Pages about folders, search, links, the graph, drawing and calendars
5. Pages about settings, import and export, locked notes and other help
6. Put it on a web server

**Exit checks**
- Every feature that is built has a page, and nothing that is parked does.
- No link is broken, and every page can be read in every look, light and dark.

**Decided, 2027-01-01:** The site is made with Bun, React and TypeScript, like the documentation of HeroUI. A first version with Docusaurus didn't look good enough. The pages are for people who use Tars, not for developers. Where the site is hosted is open.

**Status, 2027-01-01:** steps 1 to 5 are built: a page for everything in phases 1 to 12, most of them with an example to try. Step 6 waits for the decision where the site is hosted.

Known limits:
- The examples are small copies of the app. They show one thing each, and not everything that the app can do with it.
- Locked notes, import, export and backups have no example. A page that asks for a password would invite people to type a real one.
- There are no pictures of the real app.

---

## After phase 13

**The notes folder (L35), 2027-01-01:** built. Tars asks for a folder at the first start, and the settings can move the notes. Notes in `%LOCALAPPDATA%\Tars` stay there until they are moved. Tests cover choosing, refusing, moving there and back, errors and interrupted copies. In the real window, choosing, moving, a missing folder, a failed move and one that was killed halfway have been tried.

Known limits:
- Tars doesn't warn about folders that OneDrive, Dropbox or Google Drive copy. Those can damage an open database.
- The settings can't switch to a folder that already has other notes.

---

## Parked

Not scheduled, because each needs a server, accounts or another company's service: sync between devices, sharing, live collaboration, person mentions, suggested edits, AI, public pages, and mail or Slack actions, and signing in to calendars. A few local items are also parked: handwriting, feed and map views, and dashboards.
