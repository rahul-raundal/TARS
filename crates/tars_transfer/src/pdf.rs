//! Makes PDF files, with the help of the browser that comes with Windows.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::{Content, Export, Result, TransferError};

/// Long exports with many pictures take a while, but never this long.
const LONGEST: Duration = Duration::from_secs(180);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Paper {
    #[default]
    A4,
    A3,
    A5,
    Letter,
    Legal,
}

impl Paper {
    pub const ALL: [Self; 5] = [Self::A4, Self::A3, Self::A5, Self::Letter, Self::Legal];

    pub const fn label(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::A3 => "A3",
            Self::A5 => "A5",
            Self::Letter => "Letter",
            Self::Legal => "Legal",
        }
    }
}

/// How pages look on paper.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaperLook {
    pub paper: Paper,
    pub is_landscape: bool,
    /// The size of everything on it, in percent.
    pub scale: u16,
}

impl Default for PaperLook {
    fn default() -> Self {
        Self {
            paper: Paper::default(),
            is_landscape: false,
            scale: 100,
        }
    }
}

impl PaperLook {
    pub const SCALES: [u16; 7] = [50, 60, 75, 90, 100, 125, 150];

    fn css(self) -> String {
        let paper = self.paper.label();
        let turned = if self.is_landscape {
            "landscape"
        } else {
            "portrait"
        };
        let scale = f32::from(self.scale.clamp(10, 200)) / 100.;
        format!("@page {{ size: {paper} {turned}; margin: 16mm 14mm; }} body {{ zoom: {scale}; }}")
    }
}

impl Export {
    /// Sets the paper of an export in one HTML file.
    pub fn set_paper(&mut self, look: PaperLook) {
        if let Some(Content::Text(html)) = self.files.first_mut().map(|file| &mut file.content)
            && let Some(end) = html.find("</head>")
        {
            html.insert_str(end, &format!("<style>{}</style>\n", look.css()));
        }
    }
}

/// Where Microsoft Edge is, if it is installed.
fn browser() -> Option<PathBuf> {
    ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(env::var_os)
        .map(|folder| Path::new(&folder).join(r"Microsoft\Edge\Application\msedge.exe"))
        .find(|path| path.is_file())
}

/// Turns an HTML file into a PDF. `scratch` is an empty folder for what the
/// browser writes while it runs. Takes some seconds, so call it in the background.
pub fn write_pdf(html: &Path, pdf: &Path, scratch: &Path) -> Result<()> {
    let browser = browser().ok_or(TransferError::NoBrowser)?;
    let failed = |source| TransferError::Write {
        path: pdf.to_owned(),
        source,
    };
    // Written beside the page first, so a failure leaves no half file.
    let made = scratch.join("made.pdf");
    let mut flag = std::ffi::OsString::from("--print-to-pdf=");
    flag.push(&made);
    let mut profile = std::ffi::OsString::from("--user-data-dir=");
    profile.push(scratch.join("browser"));
    let mut child = Command::new(browser)
        .args([
            "--headless",
            "--disable-gpu",
            "--disable-extensions",
            "--disable-sync",
            "--no-first-run",
            "--no-pdf-header-footer",
            // Notes never cause any contact with the internet.
            "--host-resolver-rules=MAP * ~NOTFOUND",
            "--disable-background-networking",
        ])
        .arg(profile)
        .arg(flag)
        .arg(html)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(failed)?;
    let start = Instant::now();
    while child.try_wait().map_err(failed)?.is_none() {
        if start.elapsed() > LONGEST {
            // It may have ended by itself just now.
            child.kill().ok();
            child.wait().map_err(failed)?;
            return Err(TransferError::Pdf);
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "this runs in the background, and a program can't be waited for with a limit"
        )]
        thread::sleep(Duration::from_millis(50));
    }
    let is_pdf = fs::read(&made).is_ok_and(|bytes| bytes.starts_with(b"%PDF"));
    if !is_pdf {
        return Err(TransferError::Pdf);
    }
    fs::copy(&made, pdf).map_err(failed)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use tars_core::{Block, NoteSummary};

    use super::*;
    use crate::{Book, ExportPage, Format, NoDrawing, export};

    #[test]
    fn a_page_becomes_a_pdf_with_its_own_paper() {
        if browser().is_none() {
            return;
        }
        let folder = tempfile::tempdir().unwrap();
        let book = Book {
            pages: vec![ExportPage {
                note: NoteSummary {
                    title: "नोट & more".into(),
                    ..NoteSummary::new(None)
                },
                folder: None,
                blocks: vec![Block::paragraph("Hello")],
                comments: 0,
                sheet: None,
            }],
            ..Book::default()
        };
        let mut done = export(&book, Format::OneHtml, &NoDrawing).unwrap();
        done.set_paper(PaperLook {
            paper: Paper::A5,
            is_landscape: true,
            scale: 50,
        });
        let web = folder.path().join("web page");
        let scratch = folder.path().join("scratch");
        fs::create_dir_all(&web).unwrap();
        fs::create_dir_all(&scratch).unwrap();
        let html = done.write(&web, &|_| PathBuf::new()).unwrap();
        let pdf = folder.path().join("नोट.pdf");
        write_pdf(&html, &pdf, &scratch).unwrap();
        let bytes = fs::read(pdf).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        // 210 x 148 mm in points.
        let size = text.split("/MediaBox [").nth(1).unwrap();
        let size: Vec<f32> = size[..size.find(']').unwrap()]
            .split_whitespace()
            .map(|number| number.parse().unwrap())
            .collect();
        assert!(
            (size[2] - 595.).abs() < 2. && (size[3] - 420.).abs() < 2.,
            "{size:?}"
        );
    }
}
