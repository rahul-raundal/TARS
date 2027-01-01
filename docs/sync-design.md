# Sync design

**Status, 2027-01-01: experiments.** Only step 0 of [Building it](#building-it) has started. It would be Phase 14, after Documentation.

Tars keeps notes in step between a person's computers, through a Supabase project that belongs to that person. We run no server and never see the notes.

## Decisions

The four recommendations were accepted on 2027-01-01 for the experiments. The results of step 0 can still change them, above all the second.

| # | Question | Recommendation |
|---|---|---|
| 1 | The spec says "Local only, single user" and the roadmap parks sync. Change that? | Yes: "Local first. Sync is optional, off by default, and uses the user's own account." |
| 2 | How does Tars get into the project? | With a secret key that the user makes, in a project used for nothing else. See [Access](#access) for the catch. |
| 3 | Is everything encrypted before it leaves the computer? | Yes, always, with a passphrase. There is no option to turn it off. |
| 4 | What happens when a note was changed on two computers? | One version stays in the note and the other is kept in its history, with a notice. Text is never merged by guessing. |

## What it does and doesn't do

**In the first version**
- Notes, folders, databases, comments, synced blocks, locked notes, own emoji and files are the same on every connected computer.
- Everything works offline. Changes go out when there is a connection.
- Setting up a second computer takes one code and the passphrase.

**Not in the first version**
- Phones and the web. Tars only runs on Windows, so "any device" means any Windows PC.
- Several people, sharing, or two people typing in one note.
- Settings, looks, window sizes and shortcuts. They stay per computer.
- Page history. Each computer keeps its own, except for versions from a conflict.
- Files over 50 MB, the limit per file on Supabase's free plan. They stay on the computer that has them, and the note says so.
- Other providers. The code leaves room for them behind one small trait.

## The main idea

1. The local SQLite file stays the main copy. The app reads and writes only that, as today.
2. The cloud holds a numbered list of encrypted **objects**. It can't read them and knows nothing about notes.
3. A computer may only send changes **after it has taken in everything newer**. The cloud refuses otherwise.
4. So all merging happens on a computer that has both versions, and the cloud part stays tiny.

```text
 Computer A                      User's Supabase project              Computer B
 +-----------+   push: "I have   +------------------------+   pull:   +-----------+
 | tars.db   |   seen up to 41"  | tars_space   seq = 41  |  "after   | tars.db   |
 | (main     | ----------------> | tars_objects           |   38?"    | (main     |
 |  copy)    |                   |   name | seq | bytes   | <-------- |  copy)    |
 | files     | ----------------> | tars-files (storage)   | --------> | files     |
 +-----------+    encrypted      +------------------------+ encrypted +-----------+
```

One person rarely edits on two computers in the same second, so refusing a late sender costs almost nothing.

### Why not something simpler

| Idea | Why not |
|---|---|
| Upload the whole `tars.db` | Two computers overwrite each other's work. |
| Turso's own sync | It is beta. Its engine has no FTS5, and can't update or delete rows in `WITHOUT ROWID` tables, which Tars uses 17 of. |
| Copy the tables to Postgres | Every migration of ours would have to run on databases we can't reach, and note text would be readable there. |
| Merge row by row | Saving a note deletes and inserts all its blocks (`write_content`), so two versions could end up mixed. |

---

## What is synced

Each object is synced as a whole. IDs are the ones Tars already has.

| Object | Holds | If both computers changed it |
|---|---|---|
| `folder` | One row of `folders` | Merge by field |
| `page` | Title, folder, parent, created, edited, deleted, pinned, favourite, look, edit lock, icon, cover, template, archived | Merge by field |
| `content` | The page's own blocks, or its encrypted value if the note is locked | Keep both versions |
| `synced` | The blocks of one piece of synced content | Keep both versions |
| `comments` | All comments of a page | Merge by comment ID |
| `database` | A row of `databases` with its properties and views | Merge by property and view, then by field |
| `row` | A row of `database_rows` with its cells | Merge by cell |
| `vault` | One password for locked notes: hint, salt, encrypted key | The later change to arrive wins |
| `emoji` | Name and picture of one | The later change to arrive wins |
| `schedule` | When a schedule last ran | The later time wins |
| `version` | A version that lost a conflict, and whether it was seen | Merge by field. Its content only changes when the note is locked or unlocked |

**Not synced, because each computer works it out again:** `links`, `page_tags`, `page_text`, `page_files`, `synced_places`, `sealed_files`, `reminders`, `file_text`, both search indexes, previews and checklist states.

A locked note is the exception. A computer without its password can't work anything out, so `content` also carries its reminders and file names.

**Not synced on purpose:** `settings`, `opened_at`, `page_versions` and `attachments.unused_since`.

**Calendars** are synced as `calendar` (name, colour, address, but not the downloaded content) and `event_note`. `calendars.address` is unique, so calendars added on two computers are matched by address, not ID.

Objects are written from the columns as stored, not through our Rust types. Reading goes through types that turn damaged data into something safe, such as a property into plain text. Sending that would spread the damage.

---

## The cloud side

The user runs one script once, in Supabase's SQL editor. It works in an ordinary Postgres 17, but **has not been run in Supabase yet**. That is part of the first step.

The script is [setup.sql](../crates/tars_sync/supabase/setup.sql). It makes three tables, `tars_space`, `tars_objects` and `tars_devices`, and the functions `tars_pull`, `tars_get`, `tars_push` and `tars_script`.

- Tars makes the private bucket `tars-files` itself, through the Storage API.
- Tars makes the row in `tars_space`, changes `key_box` and raises `format` directly in the table, each with a `where` on the old value so that two computers can't both do it.
- `tars_pull` answers `null` if the space is another one.
- The objects are opaque, so new Tars features don't need a new script. That matters, because we can't upgrade these databases ourselves. If one is ever needed, `tars_script` tells Tars that an old one is there, and it asks the user to run the new one.
- The grants are written out because Supabase is ending the automatic ones.

### Access

A secret key can do anything in its project, and Supabase says never to put one in an app that you ship. We don't ship one: each user makes a key for their own project and types it into their own computer. It still means:

- The project must be used only for Tars. Setup looks for other tables and warns.
- The key, and the space key from [Encryption](#encryption), are kept in the Windows credential store, never in `tars.db`, a backup, a log or an error message.
- Whoever has the key can delete the cloud copy, but can't read it. The local copies are safe.
- Each computer can have a key of its own. A lost laptop is then shut out by deleting its key in Supabase.
- Supabase refuses secret keys from anything that looks like a browser. `web.rs` calls itself `Mozilla/5.0 (compatible; Tars)`, so sync needs its own name, `Tars`.

The alternative is Supabase's sign-in with the publishable key and access rules. Then a stolen login reaches only the Tars tables. It needs a user account in the project, more setup steps, and access rules for the storage bucket. It is the better choice if people will share a project with other apps.

---

## Encryption

This follows `vault.rs`, which already does the same for locked notes.

- The passphrase makes a key with Argon2id. That only opens a random **space key**. The encrypted space key is stored in `key_box`.
- From the space key come three keys, made with HMAC-SHA256: one for objects, one for names and one for files.
- An object is JSON with a version number, compressed, then sealed with XChaCha20-Poly1305. It is bound to its space and its name, so the cloud can't swap two objects.
- Names are HMACs of the kind and ID. File names are HMACs of the content hash. Otherwise the cloud could tell whether you have a certain well-known file.
- Files are sealed in pieces of 1 MB, each bound to its number and to whether it is the last. A large file never has to be in memory, and a shortened one is noticed.
- A locked note is encrypted twice. Its own password is still needed to read it on any computer.

**The cloud can still see** how many objects there are, their sizes, and when they change. It could also hold back changes or return old ones. Tars notices if the whole list goes back in time, but not one object.

**A forgotten passphrase** is less serious than a forgotten note password. Any computer that is still connected has the space key and can set a new passphrase, and every computer has its notes in the clear. Only the cloud copy is lost, if no connected computer is left.

Setup offers a generated passphrase of six words. A typed one needs at least 12 characters, because the connection code can be attacked without asking anybody.

New dependency: `hmac` (MIT or Apache-2.0). It is already in `Cargo.lock` through other crates.

---

## The local side

### New tables

Migration `0009_sync.sql`.

```sql
-- One row while sync is on, and none otherwise.
CREATE TABLE sync_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    address TEXT NOT NULL,
    space_id TEXT NOT NULL,
    -- New each time a computer is connected.
    device_id TEXT NOT NULL,
    -- What this computer is called in conflicts.
    device_name TEXT NOT NULL,
    -- Everything in the cloud up to this number is in this database.
    seen INTEGER NOT NULL CHECK (seen >= 0),
    -- The push whose answer hasn't arrived.
    sending TEXT
) STRICT;

CREATE TABLE sync_objects (
    kind TEXT NOT NULL,
    id TEXT NOT NULL,
    -- Goes up with each change here. 0 when there is nothing to send.
    edits INTEGER NOT NULL CHECK (edits >= 0),
    -- What this computer and the cloud last agreed on. Only a hash for blocks.
    base BLOB,
    -- What the push in `sending` holds, in the same form as `base`.
    sent BLOB,
    PRIMARY KEY (kind, id)
) STRICT, WITHOUT ROWID;

-- Values that lost against another computer's, until the user has seen them.
CREATE TABLE sync_lost_values (
    page_id TEXT NOT NULL REFERENCES pages (id) ON DELETE CASCADE,
    property_id TEXT NOT NULL REFERENCES properties (id) ON DELETE CASCADE,
    device TEXT NOT NULL,
    value TEXT NOT NULL CHECK (json_valid(value)),
    lost_at INTEGER NOT NULL,
    PRIMARY KEY (page_id, property_id, device)
) STRICT, WITHOUT ROWID;

CREATE INDEX sync_lost_values_property_id_index ON sync_lost_values (property_id);

-- Set for a version from a conflict: the same ID everywhere, and where it is from.
ALTER TABLE page_versions ADD COLUMN sync_id TEXT;
ALTER TABLE page_versions ADD COLUMN lost_from TEXT;
ALTER TABLE page_versions ADD COLUMN seen_at INTEGER;

-- `vaults.id` is 1 on every computer, so it can't be used between them.
ALTER TABLE vaults ADD COLUMN sync_id TEXT;
-- From the salt, so that copies of a data folder agree on it. New ones do the same.
UPDATE vaults SET sync_id = lower(hex(salt));
CREATE UNIQUE INDEX vaults_sync_id_index ON vaults (sync_id);
```

`seen` is in the same file as the notes. If an old backup is put back, it goes back too, and the next pull fetches what is missing.

### Knowing what changed

- Triggers on `pages`, `folders`, `databases`, `properties`, `views`, `database_rows`, `property_values`, `page_comments`, `vaults`, `custom_emoji`, `synced` and `schedule_runs` add to `edits`. So does one on `page_versions`, for versions from a conflict. They do nothing while `sync_state` is empty.
- Triggers also catch rows that go away through `ON DELETE CASCADE`. This was tried in SQLite.
- Blocks have no triggers, as a long note would fire thousands on each save. `write_content`, `write_sealed` and `synced::write` are the only places that write them, and mark the page themselves.
- Marking too much is harmless. Before sending, an object is compared with `base`, and dropped if it is the same. Opening a note, for example, only changes `opened_at`.
- An object that is marked but no longer exists is sent as a **delete marker**. Markers are small and stay forever.

### Where the code goes

| Crate | Gets |
|---|---|
| `tars_sync` (new) | Objects, encryption, merging, the `Remote` trait, Supabase. No GPUI and no SQL. |
| `tars_store` | `sync.rs`: reads objects out of the database, and works out and saves what a pull changes. |
| `tars_system` | The Windows credential store. |
| `tars_ui` | When to sync, setup, the status, and showing conflicts. |

```rust
/// Somewhere that keeps objects and files for one user. It never sees plain text.
pub trait Remote {
    fn pull(&self, after: Seq) -> Result<Pulled>;
    fn get(&self, names: &[ObjectName]) -> Result<Vec<SealedObject>>;
    fn push(&self, base: Seq, change: ChangeId, items: &[SealedObject]) -> Result<Pushed>;
    fn put_file(&self, name: &FileName, from: &Path) -> Result<()>;
    fn get_file(&self, name: &FileName, to: &Path) -> Result<()>;
}
```

HTTP uses Windows' own client, as `web.rs` does, so there is no new TLS library. `deny.toml` gets `tars_sync` in its list of crates that never use GPUI.

---

## One round of sync

```text
1. PULL     get everything after `seen`, up to `head`
2. MERGE    compare each object with `base` and with what is here now
3. SAVE     notes, new `base` and new `seen`, all in one transaction
4. FILES    upload files that the outgoing notes need
5. PUSH     send what is marked, saying `seen`
              saved   -> `base` = what was sent, `seen` = the new `head`. Done
              behind  -> go to 1
```

**When it runs**

| Moment | What |
|---|---|
| Start, or coming back to the window | A round |
| 5 seconds after the last edit, or every 30 seconds while typing | A round |
| Window in use, nothing edited | Look for changes every 30 seconds |
| Only in the tray | Every 5 minutes |
| No connection | Wait 10 seconds, then twice as long each time, up to 5 minutes |
| Quitting | Try for 3 seconds. When Windows shuts down, don't try at all, as saving comes first |

What wasn't sent stays marked and goes out next time.

**Answers that get lost.** If the connection breaks after a push, Tars can't know whether it arrived. So the cloud remembers the last push of each computer, and every pull returns it. If it is the one in `sending`, it arrived, and `sent` becomes `base` *before* anything is merged. This also works if another computer has changed the same objects since. Without it, Tars would report conflicts with itself, or put an old value over a newer one.

**Edits during a push.** `edits` is compared before and after. If it went up, the object stays marked.

**Order.** Files go up before the notes that use them. One user action goes into one push, unless it is over about 1 MB, such as an import.

### Not overwriting a pull with old data

This is the easiest place to lose something. `Library` keeps every note's details in memory and always saves all of them. If a pull changed the database first, the next save would put the old values back, and the save would look like a new edit.

So a pull has three steps:

1. `Library` sends `SaveNow`, so that typed text reaches the database. It then notes how many writes it has queued so far.
2. The store thread works out the result of the merge, **without saving it**.
3. Back on the UI thread, if nothing was written or typed since step 1, `Library` takes the result into memory and queues the save, in one go. Otherwise the result is thrown away and it starts again.

Every later write is then based on the new state. No function that saves notes has to change.

After three failed tries, because somebody is typing without a pause, the open note is left out of the round and the rest goes ahead. The left-out object is remembered and `seen` doesn't move past it, so nothing is pushed until it was taken in.

---

## Merging

`base` is the version both sides last agreed on. If only one side differs from it, that side is taken. The rest is about both sides differing. Deleting for good is decided first, as described below.

| What | Rule |
|---|---|
| Two different fields | Both changes are kept. |
| The same field | The change arriving in the cloud last wins. |
| Title | Same, but the other title is kept as a version. |
| Cell | Same, but the other value goes to `sync_lost_values`, and the row shows it on the computer that merged. |
| Lists: relations, multi-select, files | What each side added or removed is applied. Both sides of a two-way relation get the same treatment, so they still match. |
| Edited time | The later one. |
| Comments | By ID. A reply on each side gives both replies. |
| Text of a note | See below. |

### Text changed on both sides

1. If the note is open here and was edited in the last two minutes, the text here stays. Nothing moves under your cursor.
2. Otherwise the text with the later edit time stays. A wrong clock only changes which one is shown, not what is kept.
3. The other one is added to the page's history, whatever the usual 10-minute rule says, and is synced so that every computer has it.
4. The note shows: *"This note was also changed on Laptop. See that version."* Seeing or restoring it ends the notice.

Such a version isn't thinned out until it was seen. This reuses the history that exists, including restoring and locked notes.

If both texts are the same after all, there is no conflict.

### Deleting

**To Recently Deleted** is an ordinary change of one field.

**For good** is decided for a page as a whole: its `page`, `content`, `comments`, `row`, `database` and `version` objects. Deciding for each object alone would lose text. If B restored a note while A deleted it, only `page` changed on both sides, and B's untouched text would be deleted with A's marker.

- *A marker arrives.* If any part of the page has unsent changes here, the page stays. **All** its parts are marked to be sent again, also the unchanged ones, as their markers have replaced them in the cloud.
- *A change arrives for a page that was deleted here,* and the marker wasn't sent yet. The page comes back, and Tars fetches its other parts with `tars_get`. This covers a computer that was off for 40 days: it empties Recently Deleted when it starts, before it knows that a note was restored elsewhere.
- *A database* also stays if one of its rows has unsent changes here.
- *Synced content* also stays if a page here still shows it. It is then marked to be sent again.

**A deleted folder** stays deleted. Notes that were put in it meanwhile move to Notes, and folders in it move to the top. They are moved *before* the folder goes, as `folders.parent_id` deletes along.

### Putting things right afterwards

Two changes that are fine alone can be wrong together. After each merge, and with the same result on every computer:

| Problem | Repair |
|---|---|
| A page is inside itself through others, after two moves | Of those pages, the one with the lowest ID goes to Notes. Same for folders. |
| A page has a parent, but no block there shows it | A page block is added at the end of the parent. |
| A block shows a page that lives elsewhere | It becomes a link, as with copies today. |
| Two rows have the same unique ID | The later page ID gets a new number. The change is made in an order that never breaks `UNIQUE (database_id, number)`. |
| `next_number` is behind | It becomes the highest number plus one. |
| A page that arrives shows synced content that was deleted here | It is fetched with `tars_get`. If the cloud has only a marker, the block becomes an empty ordinary one. This needs a bug or a damaged space, so it is logged. |
| Two folders, properties or views have the same place | The lower ID comes first, on every computer. |
| Something refers to an object that hasn't arrived | It is kept aside and tried again at the end of the pull. |

---

## Parts that need special care

**Locked notes**
- A pull can bring a locked note to a computer where the password isn't open. Its encrypted value is stored as it is.
- Links, tags, search text and blocks of the note are deleted here too, and `erase_deleted` runs.
- Old versions here are still readable then, and can't be encrypted without the password. They are hidden, and encrypted the next time it is entered. The app must say so honestly.
- `base` may hold readable comments, so locking a note empties it. Its versions from conflicts are encrypted and sent again.
- If one side locked the note and the other edited it, the locked one stays, whatever the times. The edited text becomes a version. Without the password it can't be encrypted, so it waits hidden on that computer, and is only sent once the password was entered.
- Locking overwrites the object in the cloud. Supabase's own backups can still hold the older one, encrypted with the space key only.
- The password for new notes is the vault with the highest `id` today. It must become the one with the latest `created_at`, or a vault that arrives by sync would take over.

**Repeating templates and automations**
- Two computers would both create this week's page. Tars therefore pulls before it runs something that is due, and skips it if `schedule` says it ran.
- If both are offline, each creates one. The new page's ID is worked out from the schedule and the time it was due, so the two become one page.
- Changes that arrive by sync never start an automation. The computer where the change was made already did.

**Reminders** appear on every computer that is on. Fine for now.

**Files**
- A note can arrive before its picture. The picture's place shows that it is coming.
- Files are fetched when a note that needs them opens, and all others slowly in the background.
- If a download doesn't match its hash, it is thrown away.
- Nothing is ever deleted from the cloud by itself. A "Free up space" button removes files that no object names and that are over 30 days old, after asking.

**Different versions of Tars**
- `format` goes up when older versions would misread an object. The first computer with the new version raises it.
- Older ones then stop syncing and say *"Update Tars on this computer to keep syncing."* They go on working locally.
- Unknown block types are kept as they are, as today.

---

## Connecting

**First computer**
1. *Settings > Sync > Set up*. A page explains what is needed and links to Supabase.
2. The user makes a free project, and pastes the script that Tars copied for them into the SQL editor.
3. The user pastes the project's address and a secret key. Tars checks both and the script.
4. The user picks a passphrase, and is told to write it down.
5. Tars uploads everything, with progress. It can be interrupted and goes on where it stopped.

**Another computer**
1. *Settings > Sync > Connect another computer* on the first one shows a code. It holds the address and the key, encrypted with the passphrase.
2. The code and the passphrase go into the new computer. To give it a key of its own, the user enters address and key instead.

**Notes on both sides** are put together. Objects with the same ID, from a copied data folder, are compared. If they differ and there is no `base`, both are kept as in a conflict. Before the first pull, Tars backs up the database as it does before a migration.

**Disconnecting** forgets the key and empties the sync tables. All notes stay here, and the cloud copy stays there. Deleting the cloud copy is a separate button, and asks first.

**Status** is one line at the bottom of the sidebar: *Synced*, *Syncing*, *3 changes waiting*, or what is wrong.

---

## When something goes wrong

| What happens | What Tars does |
|---|---|
| Project paused after about a week of little use (free plan) | Says so, with a link to resume it. Changes wait. Supabase allows resuming for a year. |
| Quota used up (`402`), or the database is read-only | Says so. Local work goes on. |
| Key deleted or changed (`401`) | Asks for a new one. |
| The cloud list is older than `seen`, or has another `space_id` | Stops, and lets the user choose: upload this computer's notes as a new space, or disconnect. |
| An object can't be decrypted or read | Stops before saving anything, and names the kind of object, never its content. |
| The database can't be written | As today: the save fails with a notice. `seen` doesn't move. |

Logs hold counts, kinds, sizes and error codes. Never titles, text, keys, the address or the passphrase.

## Limits of the free plan

| Limit | What it means for Tars |
|---|---|
| 500 MB database, averaged over the month and across all projects of the organisation | Text is small. Compressed, 10,000 ordinary notes should be some tens of MB. To be measured. |
| 1 GB of files, 50 MB each | This is the one people will reach. Setup shows how much their files need. |
| 5 GB of downloads a month | A new computer downloads everything once. Looking for changes costs roughly 1 MB a day. |
| 2 GB disk including Postgres' log | The first upload goes in batches of about 1 MB, one after the other. A large note being typed in is sent less often. |

---

## Building it

Each step ends with something that can be tried. Large overall.

**Step 0: experiments, before deciding for good**
- Run the script in a real project, and send, fetch and refuse changes with a secret key through Windows' HTTP client.
- Find out whether looking for changes every day keeps a free project from being paused.
- Store and read a key in the Windows credential store from an unpackaged app.
- Find out whether the same key works for files. The documentation of Supabase doesn't say.

| Question | So far, 2027-01-01 |
|---|---|
| Does the script do what it should? | Yes in Postgres 17, with `crates/tars_sync/supabase/test.sh`. Two senders at once, other spaces and formats, lost answers, long lists, and the public roles are covered. Open in Supabase. |
| Does Windows' HTTP client manage it? | Yes against a pretend project on this computer. Open in Supabase. |
| Where does the key go? | In the header `apikey`, not in `Authorization`, by the documentation. |
| Do files work with the same key? | Open. |
| Does the credential store work? | Yes in tests. Open: written in one ordinary window and read in another. |
| Does a daily look keep a project awake? | Supabase says that a few requests a day are "typically" enough, and promises nothing. Open: needs about three weeks of daily checks, as the warning comes about a week before the pause. |

To try it, in a new and empty Supabase project that is used for nothing else:

1. Run all of `crates/tars_sync/supabase/setup.sql` in the SQL editor.
2. Make a secret key under *Settings > API Keys*. The address is under *Connect*.
3. In an ordinary PowerShell window, in this folder, run `cargo run -p tars_sync --example try_supabase -- connect`. It asks for both, and doesn't show the key.
4. Run the same with `run` instead of `connect` in a second window.
5. Run it with `check` once a day for about three weeks. Each answer is added to `target/sync-experiment.log`. Don't open the project in the dashboard or use `run` meanwhile, as both count as activity. An email that warns of a pause means that a daily look is not enough.
6. Run it with `forget` at the end, and delete the key in Supabase.

It uses made-up data and never opens any notes.

**Step 1: the engine, without network or UI.** Objects, tracking, merging, repairs and a pretend cloud in memory. Most of the risk is here.

**Step 2: notes and folders through Supabase.** Setup, second computer, status, encryption, locked notes, conflicts.

**Step 3: databases, comments, synced blocks, schedules.**

**Step 4: files.**

Until step 4 is done, sync stays behind a hidden setting, because a half-synced library is confusing.

### The test that matters most

Several databases in memory share the pretend cloud. A property test makes random edits, moves, deletes, locks and restores on each. It syncs in random order, loses answers, and stops halfway. At the end, when all have synced:

1. Every computer has the same library.
2. Every piece of text that was typed, and not deleted by somebody who had seen it, is in a note or in its history.
3. No page is unreachable, and `foreign_key_check` finds nothing.

Also needed:
- One test for each row of the merge and repair tables, and each case under Deleting.
- By name, as both were wrong in the first draft: *A deletes a note for good while B, offline, had restored it*, and *A's answer is lost and B changes the same note before A pulls*.
- A test that calls every function of `Database` that writes, and compares all objects before and after with what was marked. A new feature that forgets sync then fails a test.
- The four tests that every migration needs.
- What a pull does while somebody types, with `TestAppContext`.

### Exit checks

- Two real computers, both offline, edit the same note. Afterwards both texts can be found on both.
- Pulling the plug during an upload, a download and a save loses nothing.
- A look into the Supabase project shows no title, text, file name or address.
- With sync off, no request is made and saving is as fast as before.

### Other documents to change once this is agreed

- `product-spec.md`: the "Online" decision, and a new section with IDs.
- `roadmap.md`: Phase 14, and "sync between devices" leaves the parked list.
- `architecture.md`: the sentence "Sync itself is not designed here", the crates and the tables.
- `CLAUDE.md`: "Local only", and `tars_sync` in the crate boundaries.

## Sources

Read on 2026-12-27.

**Supabase:** [API keys](https://supabase.com/docs/guides/api/api-keys), [securing the Data API](https://supabase.com/docs/guides/api/securing-your-api), [database size and the free plan](https://supabase.com/docs/guides/platform/database-size), [pausing](https://supabase.com/docs/guides/platform/free-project-pausing), [file limits](https://supabase.com/docs/guides/storage/uploads/file-limits), [egress](https://supabase.com/docs/guides/platform/manage-your-usage/egress), [pricing](https://supabase.com/pricing)

**Turso:** [feature status](https://docs.turso.tech/feature-status), [compatibility](https://github.com/tursodatabase/turso/blob/main/COMPAT.md)
