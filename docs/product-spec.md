# Tars product spec

Tars is a desktop notes app. It takes its **layout from Apple Notes**, its **graph from Obsidian** and its **editor and databases from Notion**.

Researched 2026-12-25 from the official help pages listed at the end.

## Decisions made

| Decision | Choice | What it means |
|---|---|---|
| Storage | Local SQLite database plus an attachments folder | Every feature fits. Markdown is for import and export, not the storage format. |
| Online | Local only, single user | No account and no server. Calendars that the user adds are the one thing Tars downloads by itself. Team features are parked, not forgotten. |
| Platform | Windows first | Code stays portable, but only Windows is tested and packaged. |
| Window | Apple Notes layout with Windows buttons | Minimise, maximise and close stay at top right. |

## How to read the checklists

**Phase** is when the item gets built. See [roadmap.md](roadmap.md). `Parked` means it is not scheduled.

**Fit** is how closely it can match the original:

- **Same**: works the way the original does.
- **Local**: changed to make sense for one person working offline.
- **Spike**: we don't yet know how well GPUI can do it. A short experiment comes first.
- **Server**: needs accounts, a backend or a paid third-party service.

A **†** means the help pages I read did not confirm the item. It comes from general knowledge of the product, so check it before building.

---

## 1. How the pieces fit together

- A **page** is the one basic thing. A note is a page, a sub-page is a page, and a database row is a page.
- A page holds **blocks** (paragraph, heading, to-do, image and so on). Blocks can contain other blocks.
- A page lives in one **folder** or inside another page. Folders are the Apple Notes part, and sub-pages are the Notion part.
- A page can link to other pages. Links, tags and attachments become the **graph**.
- A **database** is a set of pages that share properties, shown through one or more views.
- Links point at a page's permanent ID, so renaming a page never breaks a link.

---

## 2. Window and layout (Apple Notes)

```text
+------------------+----------------------+-------------------------------------+
| [toggle]  search | Folder name     [+]  |  toolbar                  _  []  X  |
|------------------|----------------------|-------------------------------------|
| All Notes     42 | PINNED               |          25 December 2026           |
| Notes         10 |  Trip plan           |                                     |
| > Work        12 |  10:42  Book the...  |  Page title                         |
|   Personal     8 | TODAY                |                                     |
| Smart folders    |  Meeting notes       |  Blocks...                          |
| Recently Deleted |  09:15  Agreed to... |                                     |
|                  | PREVIOUS 30 DAYS     |                                     |
| TAGS             |  Reading list        |                                     |
| #idea  #work     |  12 Dec  Rust...     |                                     |
|------------------|                      |                                     |
| (graph) (gear)   |                      |                                     |
+------------------+----------------------+-------------------------------------+
```

The graph icon sits at the bottom left of the sidebar, as you asked.

| ID | Feature | Phase | Fit |
|---|---|---|---|
| L01 | Three columns: sidebar, notes list, note | 1 | Same |
| L02 | Drag to resize columns; sizes are remembered | 1 | Same |
| L03 | Show or hide the sidebar | 1 | Same |
| L04 | Light and dark theme, following Windows | 1 | Same |
| L05 | Graph icon at the bottom left of the sidebar | 1 | Same |
| L06 | Note row: title, date, preview line † | 1 | Same |
| L32 | Image thumbnail in the note row | 6 | Same |
| L33 | Duplicate a note | 1 | Same |
| L34 | Turn a folder into a smart folder; "untagged only" rule | 4 | Same |
| L35 | Type `>>` to link to another note | 4 | Same |
| L36 | Choose which buttons the toolbar shows | 9 | Same |
| L37 | Print a note | 9 | Same |
| L38 | Math Notes: solve sums as you type † | Parked | Spike |
| L07 | List view | 1 | Same |
| L08 | Gallery view with thumbnails | 4 | Same |
| L09 | Group notes by date (Today, Yesterday, Previous 30 Days) | 1 | Same |
| L10 | Sort by edited, created or title; default and per folder | 1 | Same |
| L11 | Pinned section at the top of the list | 1 | Same |
| L12 | Note counts beside folders, with an on/off switch | 1 | Same |
| L13 | Date at top of note; click to switch edited/created | 1 | Same |
| L14 | Folders and nested folders; drag to move | 1 | Same |
| L15 | All Notes first, Notes second, Recently Deleted last | 1 | Same |
| L16 | Recently Deleted keeps notes 30 days, then removes them | 1 | Same |
| L17 | Open a note in its own window | 4 | Same |
| L18 | Smart folders with match-any or match-all rules | 4 | Same |
| L19 | Smart folder rules: tags, created, edited, checklists | 4 | Same |
| L20 | Typing `#tag` in a note makes a tag | 4 | Same |
| L21 | Tags section in the sidebar; match all or any selected | 4 | Same |
| L22 | Rename, merge and delete tags everywhere at once | 4 | Same |
| L23 | Attachments browser with categories | 6 | Same |
| L24 | Quick Note from a global hotkey | 9 | Local |
| L25 | Locked notes with a password; auto-lock when idle | 9 | Local |
| L26 | Text size setting and zoom | 1 | Same |
| L27 | Move checked to-dos to the bottom (setting) | 3 | Same |
| L28 | Choose which style new notes start with | 3 | Same |
| L29 | Multiple accounts (iCloud and others) | Parked | Server |
| L30 | Shared notes and folders | Parked | Server |
| L31 | Handwriting, scanning and search inside images | Parked | Spike |
| L32 | Looks: Classic, Dot matrix, Glass and Blueprint, each with light and dark colours | 10 | Tars only |
| L33 | Glass: a picture behind the window, one of four or the user's own, that gives the app its colours | 10 | Tars only |
| L34 | Glass strength: clear, balanced or frosted | 10 | Tars only |
| L35 | Choose the folder for the notes at the first start, and move them to another one from the settings | After 13 | Tars only |
| L39 | New button at the top of the sidebar, for notes, folders and smart folders | After 13 | Tars only |

---

## 3. Editor (Notion)

### 3.1 Basic blocks

| ID | Feature | Phase | Fit |
|---|---|---|---|
| B01 | Text | 2 | Same |
| B02 | Heading 1, 2, 3 | 3 | Same |
| B03 | Toggle heading 1, 2, 3 | 3 | Same |
| B04 | Bulleted list, nested | 3 | Same |
| B05 | Numbered list, nested, renumbers itself | 3 | Same |
| B06 | To-do list, nested | 3 | Same |
| B07 | Toggle list | 3 | Same |
| B08 | Quote | 3 | Same |
| B09 | Divider | 3 | Same |
| B10 | Callout with icon and background colour | 3 | Same |
| B11 | Page (sub-page inside a page) | 4 | Same |
| B12 | Link to page | 4 | Same |
| B13 | Simple table | 6 | Same |
| B14 | Table: add, remove, move and resize rows and columns | 6 | Same |
| B15 | Table: header row, header column, fit to page width | 6 | Same |
| B16 | Table: colour cells, clear cells, merge and unmerge | 6 | Same |

### 3.2 Advanced blocks

| ID | Feature | Phase | Fit |
|---|---|---|---|
| B20 | Code block with language picker and highlighting | 6 | Same |
| B21 | Code block: wrap, caption, copy button | 6 | Same |
| B22 | Mermaid diagrams in code blocks † | 6 | Same |
| B23 | Block equation (LaTeX) | 6 | Same |
| B24 | Table of contents block, and page outline | 6 | Same |
| B25 | Breadcrumb | 6 | Same |
| B26 | Columns: drag beside another block, resize, remove | 6 | Same |
| B27 | Synced blocks: edit one, all copies change | 6 | Same |
| B28 | Unsync one copy or all copies | 6 | Same |
| B29 | Drawing: shapes, arrows, text, pictures and freehand lines in a window of its own | 11 | Tars only |
| B30 | Open and change `.excalidraw.png` pictures from other apps | 11 | Tars only |
| B29 | Button: insert blocks, add or edit pages, open page or URL, confirm | 8 | Same |
| B31 | Button: variables used across its steps | 8 | Same |
| B30 | Button: send mail, webhook or Slack message | Parked | Server |

### 3.3 Media and embeds

| ID | Feature | Phase | Fit |
|---|---|---|---|
| M01 | Image from file, clipboard, drag and drop, or link | 6 | Same |
| M02 | Image resize, align, caption, alt text, full screen | 6 | Same |
| M03 | Image crop, replace, download, add link | 6 | Same |
| M11 | Mask an image to a shape | 6 | Same |
| M04 | File attachment | 6 | Same |
| M05 | Video playback inside a note (formats Windows can play) | 6 | Same |
| M06 | Audio playback inside a note (formats Windows can play) | 6 | Same |
| M07 | PDF preview inside a note | 6 | Same |
| M08 | Web bookmark card (needs internet when added) | 6 | Local |
| M09 | Live web embeds: YouTube, Figma, Maps, tweets and so on. A card first, and the page after a click | 6 | Same |
| M10 | Unsplash image picker | Parked | Server |

If live embeds don't work well, they fall back to a bookmark card that opens in the browser. Video, audio and PDF fall back to a file card that opens in the default app.

### 3.4 Text styles and inline items

| ID | Feature | Phase | Fit |
|---|---|---|---|
| T01 | Bold, italic, underline, strikethrough, inline code | 2 | Same |
| T02 | Web link on text | 2 | Same |
| T03 | Text colour and background: grey, brown, orange, yellow, green, blue, purple, pink, red | 3 | Same |
| T04 | Colour for a whole block | 3 | Same |
| T05 | Reuse the last colour | 3 | Same |
| T06 | Floating toolbar when text is selected | 3 | Same |
| T07 | Inline equation | 6 | Same |
| T08 | Emoji picker with `:name` | 3 | Same |
| T09 | Custom uploaded emoji | 9 | Local |
| T10 | Mention a page with `@` or `[[` | 4 | Same |
| T11 | Mention a date, including "tomorrow" and "next Wednesday" | 4 | Same |
| T12 | Reminder with `@remind`, as a Windows notification | 9 | Local |
| T13 | Paste a web link as a mention with title and icon | 6 | Local |
| T14 | Mention a person or group | Parked | Server |

Reminders can only fire while Tars is running, so by default it stays in the system tray when its last window closes. A setting turns this off.

Notion's help names only "30 minutes beforehand" as a choice for when to be reminded. The other choices in Tars follow general knowledge.

### 3.5 Things you can do to blocks

| ID | Feature | Phase | Fit |
|---|---|---|---|
| A01 | `/` menu to insert a block or run an action, with search | 3 | Same |
| A02 | `+` button and drag handle on hover | 3 | Same |
| A03 | Drag to reorder and nest, with a guide line | 3 | Same |
| A04 | Turn into another block type | 3 | Same |
| A05 | Turn a block into a page | 4 | Same |
| A06 | Duplicate and delete | 3 | Same |
| A07 | Move to another page | 4 | Same |
| A08 | Copy link to block | 4 | Same |
| A09 | Select text across several blocks | 2 | Same |
| A10 | Select whole blocks by Esc, Shift+click or dragging from the margin | 3 | Same |
| A11 | Edit many selected blocks at once | 3 | Same |
| A12 | Indent and un-indent | 3 | Same |
| A13 | Unlimited undo and redo while the app is open | 2 | Same |
| A14 | Copy and paste keeps formatting inside Tars | 2 | Same |
| A15 | Paste Markdown or web content as proper blocks | 3 | Same |
| A16 | Comments on text, blocks and pages, as notes to yourself | 9 | Local |
| A19 | Reply to, resolve and reopen comments; filter by open or resolved | 9 | Local |
| A20 | Emoji reactions on text and comments | 9 | Local |
| A17 | Suggested edits | Parked | Server |
| A18 | AI writing and editing | Parked | Server |

### 3.6 Markdown while typing

| ID | Type this | Get this | Phase | Fit |
|---|---|---|---|---|
| K01 | `**text**` | Bold | 3 | Same |
| K02 | `*text*` | Italic | 3 | Same |
| K03 | `` `text` `` | Inline code | 3 | Same |
| K04 | `~text~` | Strikethrough | 3 | Same |
| K05 | `*`, `-` or `+` then space | Bulleted list | 3 | Same |
| K06 | `1.`, `a.` or `i.` then space | Numbered list | 3 | Same |
| K07 | `[]` | To-do | 3 | Same |
| K08 | `#`, `##`, `###` then space | Heading 1, 2, 3 | 3 | Same |
| K09 | `>` then space | Toggle list | 3 | Same |
| K10 | `"` then space | Quote | 3 | Same |
| K11 | `---` | Divider | 3 | Same |
| K12 | ` ``` ` † | Code block | 6 | Same |
| K13 | `$$text$$` | Inline equation | 6 | Same |
| K14 | `[[` | Page link menu | 4 | Same |
| K15 | `@` | Mention menu | 4 | Same |

### 3.7 Keyboard shortcuts

Apple Notes and Notion use some of the same keys for different things. **Notion's Windows keys win**, because the editor follows Notion.

| ID | Keys | Action | Phase | Fit |
|---|---|---|---|---|
| S01 | Ctrl+B / I / U | Bold, italic, underline | 2 | Same |
| S02 | Ctrl+Shift+S | Strikethrough | 2 | Same |
| S03 | Ctrl+E | Inline code | 2 | Same |
| S04 | Ctrl+K with text selected | Add link | 2 | Same |
| S31 | Ctrl+K with nothing selected | Search | 4 | Same |
| S05 | Ctrl+P | Search or jump to a recent page | 4 | Same |
| S06 | Ctrl+F | Find in page | 4 | Same |
| S07 | Ctrl+N | New note | 1 | Same |
| S08 | Ctrl+Shift+N | New window | 4 | Same |
| S09 | Ctrl+T, Ctrl+Shift+T | New tab, reopen closed tab | 9 | Same |
| S10 | Ctrl+[ and Ctrl+] | Back and forward | 4 | Same |
| S11 | Ctrl+\ | Show or hide the sidebar | 1 | Same |
| S12 | Ctrl+Shift+L | Switch light and dark | 1 | Same |
| S13 | Ctrl+Shift+0 to 9 | Text, H1, H2, H3, to-do, bullet, number, toggle, code, page | 3 | Same |
| S14 | Tab, Shift+Tab | Indent, un-indent | 3 | Same |
| S15 | Shift+Enter | Line break inside a block | 2 | Same |
| S16 | Ctrl+Enter | Tick a to-do, open a toggle or page | 3 | Same |
| S17 | Ctrl+D | Duplicate selected blocks | 3 | Same |
| S18 | Ctrl+/ | Action menu for the selection | 3 | Same |
| S19 | Ctrl+Shift+arrows | Move a selected block | 3 | Same |
| S20 | Alt+drag | Duplicate by dragging | 3 | Same |
| S21 | Esc, Ctrl+A | Select the block | 3 | Same |
| S22 | Alt+Shift+click | Add or remove one block from the selection | 3 | Same |
| S23 | Ctrl+Alt+T | Open or close all toggles | 3 | Same |
| S24 | Ctrl+Shift+H | Reuse the last colour | 3 | Same |
| S25 | Ctrl+Shift+M | Comment | 9 | Local |
| S26 | Ctrl+Shift+U | Go up one page level | 4 | Same |
| S27 | Ctrl+= and Ctrl+- | Zoom | 1 | Same |
| S28 | Ctrl+L | Copy page link | 4 | Local |
| S29 | Ctrl+Shift+E | Inline equation | 6 | Same |
| S30 | Ctrl+Z, Ctrl+Y | Undo, redo † | 2 | Same |

Some Ctrl+Shift+number keys can clash with Windows keyboard-layout switching, so shortcuts will be editable (P15).

### 3.8 Page options

| ID | Feature | Phase | Fit |
|---|---|---|---|
| P01 | Page icon: emoji, built-in icon or uploaded image | 6 | Same |
| P02 | Page cover: built-in, uploaded or from a link | 6 | Same |
| P03 | Font style: Default, Serif, Mono | 3 | Same |
| P04 | Small text and full width | 3 | Same |
| P05 | Lock page against accidental edits | 4 | Same |
| P06 | Word and character count | 3 | Same |
| P07 | Spell check with Windows' own dictionaries | 9 | Local |
| P08 | Backlinks shown under the title | 4 | Same |
| P09 | Favourites and recents | 4 | Same |
| P10 | Version history: look back, restore, copy from an old version | 9 | Local |
| P11 | Page templates | 8 | Same |
| P12 | Import Markdown, text, HTML and CSV | 9 | Same |
| P13 | Import Word and Notion export ZIP | 9 | Local |
| P14 | Export Markdown with CSV, HTML and PDF | 9 | Same |
| P15 | Editable keyboard shortcuts | 9 | Local |
| P16 | Public web pages and share links | Parked | Server |
| P17 | Archive a page: hidden from search, links still work | 9 | Same |

### 3.9 Search

| ID | Feature | Phase | Fit |
|---|---|---|---|
| F01 | Search all page text and titles as you type | 4 | Same |
| F02 | Exact phrases in quotes | 4 | Same |
| F03 | Sort by best match, edited or created | 4 | Same |
| F04 | Filter by title only, location and date | 4 | Same |
| F08 | Suggested searches, such as notes with checklists or attachments | 4 | Same |
| F09 | Everyday phrases such as "notes created last week" | 9 | Local |
| F05 | Locked notes show only their title in results | 9 | Same |
| F06 | Search attachment names | 6 | Same |
| F07 | Search inside PDFs that have text, not in scans | 9 | Local |

---

## 4. Databases (Notion)

### 4.1 Views

| ID | Feature | Phase | Fit |
|---|---|---|---|
| V01 | Table | 7 | Same |
| V02 | Board | 7 | Same |
| V03 | List | 7 | Same |
| V04 | Gallery | 7 | Same |
| V05 | Calendar | 8 | Same |
| V06 | Timeline | 8 | Same |
| V07 | Chart: vertical bar, horizontal bar, line, donut, number | 8 | Same |
| V15 | Chart options: group by, sort, omit zeros, running total, visible groups | 8 | Same |
| V16 | Chart style: colours, height, grid, labels, legend, smooth line, area fill | 8 | Same |
| V17 | Chart: click a part to see its rows; save as PNG or SVG | 8 | Same |
| V08 | Form that adds a row | 8 | Local |
| V18 | Form questions: required, description, long answer, list or dropdown, limits | 8 | Same |
| V19 | Form: show a question based on an earlier answer; custom submit screen | 8 | Same |
| V20 | Form shared on the web | Parked | Server |
| V09 | Feed and map views † | Parked | Spike |
| V10 | Dashboard view | Parked | Local |
| V11 | Full-page and inline databases | 7 | Same |
| V12 | Several views on one database | 7 | Same |
| V13 | Linked view of a database on another page | 8 | Same |
| V14 | Open a row beside, in the centre or full page | 7 | Same |
| V21 | Move to the next or previous row while one is open beside | 7 | Same |

### 4.2 Property types

| ID | Feature | Phase | Fit |
|---|---|---|---|
| D01 | Title and text | 7 | Same |
| D02 | Number, with currency and progress bar | 7 | Same |
| D18 | Number shown as a percent | 7 | Same |
| D03 | Select, multi-select | 7 | Same |
| D04 | Status (To-do, In progress, Complete groups) | 7 | Same |
| D05 | Date, with range and time | 7 | Same |
| D06 | Date reminder | 9 | Local |
| D07 | Checkbox | 7 | Same |
| D08 | URL, email, phone | 7 | Same |
| D09 | Files and images | 7 | Same |
| D10 | Created time, last edited time | 7 | Same |
| D11 | Unique ID | 7 | Same |
| D12 | Relation: one-way, two-way, to itself, limit to one | 8 | Same |
| D13 | Rollup: counts, percents, sum, average, median, min, max, range, dates | 8 | Same |
| D14 | Formula | 8 | Same |
| D15 | Button | 8 | Same |
| D16 | Place, as a typed address | 8 | Local |
| D17 | Person, created by, last edited by | Parked | Server |

### 4.3 Working with data

| ID | Feature | Phase | Fit |
|---|---|---|---|
| W01 | Simple filters on any property | 7 | Same |
| W02 | Advanced filters: AND/OR groups up to three deep | 8 | Same |
| W03 | Several sorts, in order | 7 | Same |
| W04 | Group rows; hide empty groups | 7 | Same |
| W05 | Sub-groups | 8 | Same |
| W06 | Show, hide, reorder and resize properties per view | 7 | Same |
| W07 | Totals at the foot of a column | 7 | Same |
| W08 | Search inside a database | 7 | Same |
| W09 | Freeze a column, wrap text | 7 | Same |
| W10 | Edit and paste many cells at once; fill down and right (Ctrl+D, Ctrl+R) | 8 | Same |
| W11 | Colour rows by rule | 8 | Same |
| W12 | Sub-items | 8 | Same |
| W13 | Dependencies, with automatic date shifting | 8 | Same |
| W14 | Row templates | 8 | Same |
| W15 | Repeating templates: daily, weekly, monthly, yearly | 9 | Local |
| W16 | Turn a simple table into a database | 7 | Same |
| W17 | Lock a database or its views | 7 | Same |
| W20 | Restore a deleted property | 7 | Same |
| W18 | Automations: when a page is added or edited, or on a schedule | 9 | Local |
| W19 | Automations that send mail, webhooks or Slack messages | Parked | Server |

Repeating templates and scheduled automations catch up the next time Tars opens.

### 4.4 Formula functions

| ID | Group | Functions | Phase | Fit |
|---|---|---|---|---|
| X01 | Operators | `+ - * / % ^`, comparisons, `and or not`, `a ? b : c`, `prop()` | 8 | Same |
| X02 | Logic | if, ifs, empty, equal, unequal, let, lets | 8 | Same |
| X03 | Text | length, substring, contains, test, match, replace, replaceAll, lower, upper, repeat, trim, link, style, unstyle, format, split | 8 | Same |
| X04 | Number | add, subtract, multiply, divide, mod, pow, min, max, sum, median, mean, abs, round, ceil, floor, sqrt, cbrt, exp, ln, log10, log2, sign, pi, e, toNumber, formatNumber | 8 | Same |
| X05 | Date | now, today, timestamp, fromTimestamp, parseDate, formatDate, minute, hour, day, date, week, month, year, dateAdd, dateSubtract, dateBetween, dateRange, dateStart, dateEnd | 8 | Same |
| X06 | List | at, first, last, slice, concat, sort, reverse, join, unique, includes, find, findIndex, filter, some, every, map, flat | 8 | Same |
| X07 | Other | id | 8 | Same |
| X08 | Person | name, email | Parked | Server |

---

## 5. Graph (Obsidian)

Opened from the icon at the bottom left. Every page is a dot and every link is a line.

| ID | Feature | Phase | Fit |
|---|---|---|---|
| G01 | Whole-vault graph that updates as notes change | 5 | Same |
| G02 | Zoom with the wheel or `+` and `-` | 5 | Same |
| G03 | Pan by dragging or arrow keys; Shift moves faster | 5 | Same |
| G04 | Click a dot to open the note | 5 | Same |
| G05 | Hover to highlight a note's connections | 5 | Same |
| G06 | Drag a dot to move it † | 5 | Same |
| G07 | More incoming links make a bigger dot | 5 | Same |
| G08 | Right-click menu on a dot | 5 | Same |
| G09 | Filter by search | 5 | Same |
| G10 | Filter: show tags | 5 | Same |
| G11 | Filter: show attachments (images and files arrive in Phase 6) | 6 | Same |
| G12 | Filter: existing files only | 5 | Same |
| G13 | Filter: orphans | 5 | Same |
| G14 | Exclude chosen folders | 5 | Local |
| G15 | Colour groups, each set by a search | 5 | Same |
| G16 | Display: arrows | 5 | Same |
| G17 | Display: text fade | 5 | Same |
| G18 | Display: node size and link thickness | 5 | Same |
| G19 | Forces: centre, repel, link force, link distance | 5 | Same |
| G20 | Time-lapse of notes appearing in the order they were made | 5 | Same |
| G21 | Local graph for the open note, with a depth slider | 5 | Same |
| G22 | Local graph: incoming, outgoing and neighbour links | 5 | Same |
| G23 | Restore default settings | 5 | Same |

Sub-pages and database relations are not in Obsidian. Tars will draw both as lines, each with its own on/off switch.

| ID | Feature | Phase | Fit |
|---|---|---|---|
| G24 | Sub-page lines, with a switch | 5 | Local |
| G25 | Database relation lines, with a switch | 8 | Local |

---

## 6. Calendars of other apps (Tars only)

| ID | Feature | Phase | Fit |
|---|---|---|---|
| K01 | Add a calendar of Google, Outlook, iCloud or another app with its ICS link, only for reading | 12 | Tars only |
| K02 | Month and week, with whole-day events, overlapping events and a line for the present | 12 | Tars only |
| K03 | Repeating events with their exceptions, and time zones | 12 | Tars only |
| K04 | Details of an event, with a button to join its video call | 12 | Tars only |
| K05 | A note about an event, which stays with it when the event moves | 12 | Tars only |
| K06 | Name, colour, hide and remove each calendar | 12 | Tars only |
| K07 | Look for changes every half hour, and show the last events without the internet | 12 | Tars only |
| K08 | Sign in with Google or Microsoft | Parked | Server |
| K09 | Sign in to iCloud and other calendars with CalDAV | Parked | Server |
| K10 | Add and change events | Parked | Server |

---

## 7. Not yet researched

These have their own Notion help pages that I did not read. Each is checked at the start of its phase.

- Dashboards (parked)

## Legal limits on copying

- Apple's San Francisco font and SF Symbols are not bundled. Tars uses a Windows font and an open icon set.
- No Apple, Notion or Obsidian names, logos, icons or artwork appear in the app.

## Sources

**Apple Notes:** [View notes](https://support.apple.com/guide/notes/apd8b73d28be/mac), [folders](https://support.apple.com/guide/notes/add-and-remove-folders-apd558a85438/mac), [smart folders](https://support.apple.com/guide/notes/use-smart-folders-apd58edc7964/mac), [tags](https://support.apple.com/guide/notes/use-tags-apdc88ed7f1d/mac), [sort and pin](https://support.apple.com/guide/notes/sort-and-pin-notes-apdb54e469b6/mac), [lock](https://support.apple.com/guide/notes/lock-your-notes-not28c5f5468/mac), [search](https://support.apple.com/guide/notes/search-your-notes-not18ab658ed/mac), [attachments](https://support.apple.com/guide/notes/view-attachments-apd9953dabf9/mac), [Quick Note](https://support.apple.com/guide/notes/create-a-quick-note-apdf028f7034/mac), [delete](https://support.apple.com/guide/notes/delete-a-note-not5585d71a8/mac), [settings](https://support.apple.com/guide/notes/change-notes-settings-apd97da26aed/mac), [shortcuts](https://support.apple.com/guide/notes/keyboard-shortcuts-and-gestures-apd46c25187e/mac)

**Obsidian:** [Graph view](https://obsidian.md/help/plugins/graph)

**Notion editor:** [Writing and editing](https://www.notion.com/help/writing-and-editing-basics), [shortcuts](https://www.notion.com/help/keyboard-shortcuts), [columns and headings](https://www.notion.com/help/columns-headings-and-dividers), [synced blocks](https://www.notion.com/help/synced-blocks), [styling](https://www.notion.com/help/customize-and-style-your-content), [tables](https://www.notion.com/help/tables), [code](https://www.notion.com/help/code-blocks), [equations](https://www.notion.com/help/math-equations), [media](https://www.notion.com/help/images-files-and-media), [buttons](https://www.notion.com/help/buttons), [comments](https://www.notion.com/help/comments-mentions-and-reminders), [links and backlinks](https://www.notion.com/help/create-links-and-backlinks), [search](https://www.notion.com/help/search), [sidebar](https://www.notion.com/help/navigate-with-the-sidebar), [restore](https://www.notion.com/help/duplicate-delete-and-restore-content), [import](https://www.notion.com/help/import-data-into-notion), [export](https://www.notion.com/help/export-your-content)

**Notion databases:** [Intro](https://www.notion.com/help/intro-to-databases), [properties](https://www.notion.com/help/database-properties), [views, filters and sorts](https://www.notion.com/help/views-filters-and-sorts), [relations and rollups](https://www.notion.com/help/relations-and-rollups), [sub-items and dependencies](https://www.notion.com/help/tasks-and-dependencies), [templates](https://www.notion.com/help/database-templates), [formulas](https://www.notion.com/help/formula-syntax), [forms](https://www.notion.com/help/forms), [charts](https://www.notion.com/help/charts), [calendars](https://www.notion.com/help/calendars), [timelines](https://www.notion.com/help/timelines), [formula errors](https://www.notion.com/help/common-formula-errors), [linked databases](https://www.notion.com/help/data-sources-and-linked-databases), [automations](https://www.notion.com/help/database-automations)
