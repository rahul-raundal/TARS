//! Tars storage: the SQLite database, migrations and backups.
//!
//! This is the only crate that touches SQL. See the `sqlite-migrations` skill
//! before changing the schema.

mod database;
mod error;
mod migrations;
mod search;
mod store;

pub use database::{Database, LibraryData};
pub use error::{Result, StoreError};
pub use search::{SearchHit, SearchOrder, SearchQuery};
pub use store::Store;
