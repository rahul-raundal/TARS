//! Tars storage: the SQLite database, migrations and backups.
//!
//! This is the only crate that touches SQL. See the `sqlite-migrations` skill
//! before changing the schema.

mod calendars;
mod comments;
mod data;
mod database;
mod error;
mod files;
mod history;
mod import;
mod migrations;
mod relocate;
mod search;
mod store;
mod synced;
mod times;
mod vault;

pub use calendars::{EventNote, StoredCalendar};
pub use data::StoredDatabase;
pub use database::{CustomEmoji, Database, LibraryData};
pub use error::{Result, StoreError};
pub use files::Files;
pub use history::PageVersion;
pub use import::{NewPage, NewPageKind, NewPages};
pub use relocate::{BACKDROPS, CopyProgress, PRINTING, WEB, copy_notes, has_notes, remove_notes};
pub use search::{SearchHit, SearchOrder, SearchQuery};
pub use store::Store;
pub use synced::{ChangedPage, Copies, Saved};
pub use times::{Due, ScheduleRun};
pub use vault::{CannotLock, Vault};
