//! Reads calendar files (ICS), as Google, Outlook, Apple and others share them,
//! and works out when their events are.
//!
//! This crate must not depend on GPUI or SQLite.

mod address;
mod columns;
mod details;
mod event;
mod read;
mod when;

pub use address::{Address, NotAnAddress};
pub use columns::{Column, columns};
pub use details::Details;
pub use event::{Event, EventKey, Span};
pub use read::{Calendar, NotACalendar};
