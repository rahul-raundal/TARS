//! Pictures, files and web pages shown in a note.

use std::{fmt, str::FromStr, sync::Arc};

use serde::{Deserialize, Serialize};

/// The name of a stored file, made from its content. The same content is only
/// stored once.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct FileHash(Arc<str>);

/// The text was not the name of a stored file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid file name")]
pub struct InvalidFileHash;

impl FileHash {
    /// 32 bytes, written as hexadecimal.
    const LENGTH: usize = 64;

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for FileHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<FileHash> for String {
    fn from(hash: FileHash) -> Self {
        hash.0.as_ref().into()
    }
}

impl TryFrom<String> for FileHash {
    type Error = InvalidFileHash;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

/// This becomes part of a path, so nothing else is let through.
impl FromStr for FileHash {
    type Err = InvalidFileHash;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let is_hash = text.len() == Self::LENGTH
            && text
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        is_hash.then(|| Self(text.into())).ok_or(InvalidFileHash)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Image,
    Video,
    Audio,
    Pdf,
    File,
}

impl MediaKind {
    pub const ALL: [Self; 5] = [Self::Image, Self::Video, Self::Audio, Self::Pdf, Self::File];

    /// What a file is, from the end of its name.
    pub fn of_name(name: &str) -> Self {
        let Some((_, extension)) = name.rsplit_once('.') else {
            return Self::File;
        };
        match extension.to_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "ico" => {
                Self::Image
            }
            "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" => Self::Video,
            "mp3" | "wav" | "m4a" | "flac" | "ogg" | "wma" | "aac" => Self::Audio,
            "pdf" => Self::Pdf,
            _ => Self::File,
        }
    }
}

/// A file kept with the notes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredFile {
    pub hash: FileHash,
    /// What the user calls it, with its extension.
    pub name: Arc<str>,
    /// In bytes.
    pub size: u64,
}

impl StoredFile {
    /// What a new drawing is called. Other programs for Excalidraw drawings use
    /// the same ending for a picture that has its drawing inside.
    pub const NEW_DRAWING: &'static str = "Drawing.excalidraw.png";
    const DRAWING_END: &'static str = ".excalidraw.png";
    /// How many pixels of its picture one of a drawing takes. The page of the
    /// drawing window makes the pictures.
    pub const DRAWING_SCALE: f32 = 2.;

    /// Whether it is a picture that can be drawn on again.
    pub fn is_drawing(&self) -> bool {
        let start = self.name.len().checked_sub(Self::DRAWING_END.len());
        start
            .and_then(|start| self.name.get(start..))
            .is_some_and(|end| end.eq_ignore_ascii_case(Self::DRAWING_END))
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    Left,
    #[default]
    Center,
    Right,
}

impl Align {
    pub const ALL: [Self; 3] = [Self::Left, Self::Center, Self::Right];
}

/// The outline that a picture is cut to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    Rectangle,
    Rounded,
    Circle,
}

impl Shape {
    pub const ALL: [Self; 3] = [Self::Rectangle, Self::Rounded, Self::Circle];
}

/// The part of a picture that is shown, in thousandths of its size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crop {
    pub left: u16,
    pub top: u16,
    pub right: u16,
    pub bottom: u16,
}

impl Crop {
    pub const WHOLE: Self = Self {
        left: 0,
        top: 0,
        right: 1000,
        bottom: 1000,
    };
    /// Smaller parts would be impossible to grab again.
    pub const SMALLEST: u16 = 50;

    /// The nearest part that is inside the picture and not too small.
    #[must_use]
    pub fn clamped(self) -> Self {
        let left = self.left.min(1000 - Self::SMALLEST);
        let top = self.top.min(1000 - Self::SMALLEST);
        Self {
            left,
            top,
            right: self.right.clamp(left + Self::SMALLEST, 1000),
            bottom: self.bottom.clamp(top + Self::SMALLEST, 1000),
        }
    }
}

/// A picture or file in a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Media {
    pub kind: MediaKind,
    /// `None` until the user picks one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<StoredFile>,
    /// How wide it is, in thousandths of the room there is. `None` uses its
    /// own size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u16>,
    #[serde(default)]
    pub align: Align,
    #[serde(default)]
    pub shape: Shape,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub crop: Option<Crop>,
    /// What the picture shows, for people who can't see it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alt: Option<Arc<str>>,
    /// What a click on it opens.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<Arc<str>>,
    /// Where it was downloaded from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<Arc<str>>,
}

impl Media {
    pub const fn empty(kind: MediaKind) -> Self {
        Self {
            kind,
            file: None,
            width: None,
            align: Align::Center,
            shape: Shape::Rectangle,
            crop: None,
            alt: None,
            link: None,
            from: None,
        }
    }

    pub fn of(file: StoredFile) -> Self {
        Self {
            kind: MediaKind::of_name(&file.name),
            file: Some(file),
            ..Self::empty(MediaKind::File)
        }
    }

    pub fn is_drawing(&self) -> bool {
        self.kind == MediaKind::Image && self.file.as_ref().is_some_and(StoredFile::is_drawing)
    }
}

/// A web page shown as a card. What it says was read when it was added.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bookmark {
    pub url: Arc<str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Arc<str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<Arc<str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<FileHash>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<FileHash>,
}

/// A web page shown live once the user asks for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Embed {
    pub url: Arc<str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<Arc<str>>,
    /// In pixels at the normal text size.
    pub height: u32,
}

impl Embed {
    pub const HEIGHT: u32 = 360;
    pub const LOWEST: u32 = 120;
    pub const HIGHEST: u32 = 1600;

    pub const fn new(url: Arc<str>) -> Self {
        Self {
            url,
            title: None,
            height: Self::HEIGHT,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_hash_can_name_a_file() {
        let good = "0123456789abcdef".repeat(4);
        assert_eq!(good.parse::<FileHash>().unwrap().as_str(), good);
        for bad in ["", "abc", "../../secret", &good[1..], &good.to_uppercase()] {
            assert_eq!(bad.parse::<FileHash>(), Err(InvalidFileHash), "{bad}");
        }
    }

    #[test]
    fn the_name_says_what_a_file_is() {
        assert_eq!(MediaKind::of_name("Photo.JPG"), MediaKind::Image);
        assert_eq!(MediaKind::of_name("a.b.pdf"), MediaKind::Pdf);
        assert_eq!(MediaKind::of_name("song.mp3"), MediaKind::Audio);
        assert_eq!(MediaKind::of_name("clip.mp4"), MediaKind::Video);
        assert_eq!(MediaKind::of_name("README"), MediaKind::File);
    }

    #[test]
    fn the_name_says_whether_a_picture_can_be_drawn_on() {
        let is_drawing = |name: &str| {
            StoredFile {
                hash: "0123456789abcdef".repeat(4).parse().unwrap(),
                name: name.into(),
                size: 1,
            }
            .is_drawing()
        };
        assert!(is_drawing(StoredFile::NEW_DRAWING));
        assert!(is_drawing("नोट.Excalidraw.PNG"));
        for name in ["plan.png", "excalidraw.png", "plan.excalidraw", "é", ""] {
            assert!(!is_drawing(name), "{name}");
        }
        assert_eq!(
            MediaKind::of_name(StoredFile::NEW_DRAWING),
            MediaKind::Image
        );
    }

    #[test]
    fn a_crop_always_leaves_something_to_see() {
        let crop = Crop {
            left: 990,
            top: 400,
            right: 10,
            bottom: 5000,
        };
        let crop = crop.clamped();
        assert_eq!((crop.left, crop.right), (950, 1000));
        assert_eq!((crop.top, crop.bottom), (400, 1000));
    }
}
