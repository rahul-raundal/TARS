---
name: sqlite-migrations
description: >
  Rules for designing and changing the Tars SQLite schema with rusqlite. Use
  when adding or altering a table, column, index, trigger or FTS5 table, writing
  or reviewing a migration, changing the JSON stored in a column, or touching
  database open, backup or upgrade code.
---

# SQLite migrations

The database holds the user's only copy of their notes. There is no server to
restore from, and an update runs on databases of every age. A migration must
finish completely or change nothing.

## Rules that must never be broken

1. **Never edit, reorder or delete a released migration.** Fix a mistake with a new one.
2. **Forward only.** No down migrations. Going back means restoring the backup.
3. **Back up before migrating** any database that already has a version. If the backup fails, stop.
4. **One transaction per migration**, including the `user_version` change.
5. **Refuse a newer database.** If `user_version` is higher than the app knows, open nothing and say so. Never write to it.
6. **Never drop user data silently.** If a change can't keep a value, move it somewhere the user can find it.

## How a migration runs

- `PRAGMA user_version` holds the number of migrations applied. Migration *n* takes the database from *n - 1* to *n*.
- Migrations are an ordered `const` list in `tars_store`. SQL lives in `migrations/NNNN_name.sql`, loaded with `include_str!`. Use Rust only when SQL can't do the job.
- Begin with `BEGIN IMMEDIATE`, so a second process fails at the start and not halfway.
- Read `user_version` again inside the transaction.
- Run `PRAGMA foreign_key_check` before committing. Any row means roll back.
- After all migrations, run `PRAGMA optimize`.

```rust
let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
transaction.execute_batch(migration.sql)?;
ensure_no_broken_references(&transaction)?;
transaction.pragma_update(None, "user_version", version)?;
transaction.commit()?;
```

### Backup

Use SQLite's online backup API or `VACUUM INTO`. Copying only the `.db` file
loses whatever is still in the `-wal` file. Write to a new file name that
includes the old version, check it with `PRAGMA quick_check`, and keep the last few.

## Settings for every connection

| Setting | Value | Why |
|---|---|---|
| `foreign_keys` | `ON` | Off by default, and set per connection |
| `journal_mode` | `WAL` | Readers don't block the writer. Stored in the file |
| `synchronous` | `NORMAL` | Safe from corruption in WAL mode. A power cut can lose the last commits, an app crash can't |
| `busy_timeout` | 5 seconds | Waits for a lock instead of failing at once |

`PRAGMA foreign_keys` does nothing inside a transaction. Set it before `BEGIN`.

## Changing a table

`ALTER TABLE` can safely rename a table, rename a column, add a column and drop a simple column. An added column:

- needs a constant default if it is `NOT NULL`
- can't be `PRIMARY KEY` or `UNIQUE`
- must default to `NULL` if it has `REFERENCES` while foreign keys are on

Anything else (type, constraint, foreign key, column order) means rebuilding the table, **in this order**:

1. `PRAGMA foreign_keys = OFF`, before the transaction
2. Begin the transaction
3. `CREATE TABLE new_x (...)` with the final shape
4. `INSERT INTO new_x (columns) SELECT columns FROM x`, naming every column
5. `DROP TABLE x`
6. `ALTER TABLE new_x RENAME TO x`
7. Recreate the indexes, triggers and views
8. `PRAGMA foreign_key_check`, then commit
9. `PRAGMA foreign_keys = ON`

Never rename the old table out of the way first. SQLite rewrites references in
other tables to follow the rename, and they end up pointing at the wrong one.

With foreign keys on, `DROP TABLE` first deletes the table's rows, which fires
`ON DELETE CASCADE` in other tables. Skipping step 1 can delete notes.

## Designing tables

- Make every table `STRICT`, so a wrong type is an error.
- Primary keys are the typed IDs from `tars_core`, stored as `TEXT`.
- Times are `INTEGER` UTC milliseconds, in columns ending `_at`.
- Booleans are `INTEGER NOT NULL CHECK (x IN (0, 1))`.
- Default to `NOT NULL`. `NULL` must mean something, such as "not deleted".
- Give every foreign key an explicit `ON DELETE`, and an index on the child column. SQLite doesn't add one.
- Name indexes `table_columns_index`. Use a partial index when queries only want some rows.
- Add an index because a real query needs it. Check with `EXPLAIN QUERY PLAN`.

### JSON columns

- Anything filtered, sorted or joined gets a real column. JSON is for data read as a whole, such as a block's body.
- Store a format version inside the JSON. Read every old version, write only the newest.
- An unknown block type or field is kept as it is and never dropped, so opening a note can't damage it.

### FTS5

- The index can always be rebuilt from the real tables. Never keep data only there.
- Changing its columns or tokenizer means dropping it, recreating it and refilling it in the same migration.

## Large tables

Users wait while a migration runs, before the window can show notes. Prefer one
set-based statement to a loop in Rust. If filling old rows takes over a second
on 10,000 notes, add the column as nullable and fill it later in small batches.

## Every migration needs these tests

1. **From empty:** all migrations run and the schema is as expected.
2. **From the previous version, with real rows:** each value is still there afterwards. Include empty text, Unicode, `NULL`s, deleted notes and nested folders.
3. **Failure:** an error halfway leaves the version and the data unchanged.
4. **Twice:** opening an up-to-date database changes nothing.

Keep a small fixture database for each released version in `tests/fixtures/`, made by that version of the app.

## Before finishing

- [ ] New file with the next number, and no released file changed
- [ ] Table rebuilds follow the order above
- [ ] New foreign keys have `ON DELETE` and an index
- [ ] The four tests exist
- [ ] `docs/architecture.md` matches the new tables

## References

- [ALTER TABLE and the rebuild steps](https://www.sqlite.org/lang_altertable.html)
- [Foreign keys](https://www.sqlite.org/foreignkeys.html)
- [WAL mode](https://www.sqlite.org/wal.html)
- [Online backup](https://www.sqlite.org/backup.html)
- [STRICT tables](https://www.sqlite.org/stricttables.html)
