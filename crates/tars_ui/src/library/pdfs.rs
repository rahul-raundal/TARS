//! Reads the words of PDF files in the background, so searches find them.

use gpui::{AppContext as _, Context};
use tars_core::FileHash;
use tars_media::Pdf;

use super::Library;

/// Where reading the PDF files stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PdfReading {
    /// There may be files that were not read yet.
    ToDo,
    Running {
        /// Whether files were added since it began.
        again: bool,
    },
    Done,
}

impl PdfReading {
    /// Call when a PDF may have been added.
    pub(super) fn again(&mut self) {
        *self = match self {
            Self::ToDo | Self::Done => Self::ToDo,
            Self::Running { .. } => Self::Running { again: true },
        };
    }
}

impl Library {
    /// Starts to read new PDF files, if there are any and it isn't reading yet.
    pub(crate) fn read_pdfs(&mut self, cx: &mut Context<Self>) {
        if self.pdf_reading != PdfReading::ToDo {
            return;
        }
        self.pdf_reading = PdfReading::Running { again: false };
        let store = self.store.clone();
        let files = self.store.files();
        let read = cx.background_spawn(async move {
            for hash in store.run(|database| database.files_without_text()).await? {
                let text = words_in(&files.path(&hash), &hash);
                store
                    .run(move |database| database.save_file_text(&hash, &text))
                    .await?;
            }
            Ok::<_, tars_store::StoreError>(())
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = read.await {
                // Tried again when a PDF is added, or Tars starts.
                let error = &error as &dyn std::error::Error;
                tracing::error!(error, "could not keep the text of PDF files");
            }
            // An error here only means the app is closing.
            this.update(cx, |this, _| {
                this.pdf_reading = match this.pdf_reading {
                    PdfReading::Running { again: false } => PdfReading::Done,
                    PdfReading::Running { again: true } | PdfReading::ToDo | PdfReading::Done => {
                        PdfReading::ToDo
                    }
                };
            })
            .ok();
        })
        .detach();
    }
}

/// A file that can't be read has no words, so it isn't read again and again.
fn words_in(path: &std::path::Path, hash: &FileHash) -> String {
    Pdf::open(path)
        .and_then(|pdf| pdf.text())
        .unwrap_or_else(|error| {
            let error = &error as &dyn std::error::Error;
            tracing::warn!(error, file = hash.as_str(), "could not read a PDF");
            String::new()
        })
}
