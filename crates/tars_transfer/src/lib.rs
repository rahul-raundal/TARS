//! Moves notes between Tars and files of other apps.
//!
//! This crate knows neither the database nor the window. It is given pages, and
//! gives files back, or the other way round.

mod book;
mod error;
mod html;
mod import;
mod lost;
mod markdown;
mod pdf;
mod polish;
mod source;
mod word;
mod write;

pub use book::{Book, Cell, ExportPage, Sheet, SheetRow};
pub use error::{Result, TransferError};
pub use html::{Draw, NoDrawing};
pub use import::{
    ImportKind, Imported, Keep, NewFolder, NewKind, NewPage, import, is_importable, read_table,
};
pub use lost::Lost;
pub use pdf::{Paper, PaperLook, write_pdf};
pub use write::{Content, Export, Format, OutFile, export};

#[cfg(test)]
mod tests;
