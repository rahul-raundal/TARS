//! Tars storage: the SQLite database, migrations and backups.
//!
//! This is the only crate that touches SQL. See the `sqlite-migrations` skill
//! before changing the schema.

mod data;
mod database;
mod error;
mod files;
mod migrations;
mod search;
mod store;
mod synced;

pub use data::StoredDatabase;
pub use database::{Database, LibraryData};
pub use error::{Result, StoreError};
pub use files::Files;
pub use search::{SearchHit, SearchOrder, SearchQuery};
pub use store::Store;
pub use synced::{ChangedPage, Copies, Saved};
