use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum TransferError {
    #[error("could not read {path}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("could not write {path}")]
    Write {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("this is not a ZIP file that can be read")]
    Zip(#[from] zip::result::ZipError),
    #[error("could not make a CSV file")]
    Csv(#[from] csv::Error),
    #[error("the Word document is damaged")]
    Word(#[from] quick_xml::Error),
    #[error("the file is too large to import")]
    TooLarge,
    #[error("Microsoft Edge is not installed")]
    NoBrowser,
    #[error("the browser could not make a PDF")]
    Pdf,
    #[error("there is nothing here that Tars can import")]
    Nothing,
}

pub type Result<T, E = TransferError> = std::result::Result<T, E>;
