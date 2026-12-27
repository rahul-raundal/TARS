//! The window to draw in. It shows Excalidraw, which is made for the web, in a
//! web view. Its page is part of Tars and can't reach the internet. The page is
//! made in `web/draw`.
//!
//! A drawing is a PNG picture with the drawing inside, so everything that works
//! with pictures works with it too.

use gpui::{AnyWindowHandle, App, Entity, WeakEntity};
use tars_core::{BlockId, PageId, StoredFile};

use crate::{
    library::{Library, files::Drawing},
    note_pane::NotePane,
};

/// Where a drawing belongs.
#[derive(Clone)]
pub(crate) struct DrawingPlace {
    pub(crate) library: Entity<Library>,
    /// Where the note is open, and its window.
    pub(crate) pane: WeakEntity<NotePane>,
    pub(crate) window: AnyWindowHandle,
    pub(crate) page: PageId,
    pub(crate) block: BlockId,
}

impl DrawingPlace {
    /// Puts a new picture of the drawing in the note, or removes the drawing.
    pub(crate) fn set(&self, file: Option<StoredFile>, cx: &mut App) {
        let (page, block) = (self.page, self.block);
        let is_set = self.window.update(cx, |_, window, cx| {
            self.pane.update(cx, |pane, cx| {
                pane.set_drawing(page, block, file.clone(), window, cx)
            })
        });
        // Errors here mean that the note's window was closed.
        if !matches!(is_set, Ok(Ok(true))) {
            self.library.update(cx, |library, cx| {
                let drawing = file.map_or(Drawing::Nothing, Drawing::File);
                library.set_drawing(page, block, drawing, cx);
            });
        }
    }
}

#[cfg(windows)]
pub(crate) use windows::open;

/// Web views are only there on Windows.
#[cfg(not(windows))]
pub(crate) fn open(place: DrawingPlace, file: Option<StoredFile>, cx: &mut App) {
    place.library.update(cx, |_, cx| {
        cx.emit(crate::library::LibraryEvent::Notice(
            "Drawing only works on Windows.".into(),
        ));
    });
    if file.is_none() {
        cx.defer(move |cx| place.set(None, cx));
    }
}

#[cfg(windows)]
mod page;

#[cfg(windows)]
mod windows;
