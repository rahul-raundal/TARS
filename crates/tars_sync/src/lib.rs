//! Keeps notes the same on several computers. See `docs/sync-design.md`.
//!
//! So far this is only what the experiments before the real work need: a way to
//! reach the Supabase project of the user.

mod http;

pub use http::{Answer, Client, Method, Request, SecretKey, SyncError};

pub type Result<T, E = SyncError> = std::result::Result<T, E>;
