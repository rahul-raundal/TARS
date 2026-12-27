//! Things in the text that are more than text: pages, dates and tags.

use std::{borrow::Cow, fmt, str::FromStr, sync::Arc};

use jiff::civil::{Date, Time};
use serde::{Deserialize, Serialize};

use crate::{BlockId, FileHash, PageId, ParseIdError, Remind};

/// Each mention is this one character in the text, and its style says what it
/// is. Renaming a page then changes no text offsets, so undo keeps working.
pub const MENTION: char = '\u{fffc}';

const SCHEME: &str = "tars://page/";

/// Where a link inside Tars goes. It holds IDs, so renaming or moving the page
/// never breaks it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PageLink {
    pub page: PageId,
    pub block: Option<BlockId>,
}

/// The text was not a link to a page.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InvalidPageLink {
    #[error("a page link must start with {SCHEME}")]
    Scheme,
    #[error("the page link has a damaged ID")]
    Id(#[from] ParseIdError),
}

impl PageLink {
    pub const fn page(page: PageId) -> Self {
        Self { page, block: None }
    }
}

impl fmt::Display for PageLink {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}{}", self.page)?;
        if let Some(block) = self.block {
            write!(f, "#{block}")?;
        }
        Ok(())
    }
}

impl FromStr for PageLink {
    type Err = InvalidPageLink;

    fn from_str(text: &str) -> Result<Self, InvalidPageLink> {
        let ids = text
            .trim()
            .strip_prefix(SCHEME)
            .ok_or(InvalidPageLink::Scheme)?;
        let (page, block) = match ids.split_once('#') {
            Some((page, block)) => (page, Some(block.parse()?)),
            None => (ids, None),
        };
        Ok(Self {
            page: page.parse()?,
            block,
        })
    }
}

impl TryFrom<String> for PageLink {
    type Error = InvalidPageLink;

    fn try_from(text: String) -> Result<Self, InvalidPageLink> {
        text.parse()
    }
}

impl From<PageLink> for String {
    fn from(link: PageLink) -> Self {
        link.to_string()
    }
}

/// A tag's name without the `#`. It is one word with at least one letter.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Tag(Arc<str>);

/// The text can't be a tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("a tag is one word with at least one letter")]
pub struct InvalidTag;

impl Tag {
    /// Whether a tag can contain `char`.
    pub fn allows(char: char) -> bool {
        // Hindi and related scripts need signs that don't count as letters.
        let is_sign = matches!(char, '\u{300}'..='\u{36f}' | '\u{900}'..='\u{dff}' | '\u{200c}' | '\u{200d}')
            && !matches!(char, '\u{964}' | '\u{965}');
        char.is_alphanumeric() || matches!(char, '-' | '_') || is_sign
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether two tags differ at most in capital letters.
    pub fn is_same(&self, other: &Self) -> bool {
        self.0.to_lowercase() == other.0.to_lowercase()
    }
}

impl FromStr for Tag {
    type Err = InvalidTag;

    fn from_str(text: &str) -> Result<Self, InvalidTag> {
        let name = text.trim();
        let name = name.strip_prefix('#').unwrap_or(name);
        if name.chars().all(Self::allows) && name.contains(char::is_alphabetic) {
            Ok(Self(name.into()))
        } else {
            Err(InvalidTag)
        }
    }
}

impl TryFrom<String> for Tag {
    type Error = InvalidTag;

    fn try_from(text: String) -> Result<Self, InvalidTag> {
        text.parse()
    }
}

impl From<Tag> for String {
    fn from(tag: Tag) -> Self {
        tag.0.as_ref().to_owned()
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{}", self.0)
    }
}

/// What one [`MENTION`] character stands for.
///
/// Titles and date labels are copies of what was last shown. `relabel` brings
/// them up to date.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mention {
    Page {
        link: PageLink,
        title: Arc<str>,
    },
    /// A title that no page had when it was typed.
    NoPage {
        title: Arc<str>,
    },
    Date {
        date: Date,
        label: Arc<str>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        time: Option<Time>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        remind: Option<Remind>,
    },
    Tag(Tag),
    /// A formula written in LaTeX.
    Equation {
        source: Arc<str>,
    },
    /// A picture that the user made into an emoji.
    Emoji {
        name: Arc<str>,
        hash: FileHash,
    },
    /// A web page shown by its name.
    Web {
        url: Arc<str>,
        title: Arc<str>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        icon: Option<FileHash>,
    },
}

impl Mention {
    /// How it reads in the text.
    pub fn shown(&self) -> Cow<'_, str> {
        match self {
            Self::Page { title, .. } | Self::NoPage { title } => Cow::Borrowed(title),
            Self::Date { label, .. } => Cow::Owned(format!("@{label}")),
            Self::Tag(tag) => Cow::Owned(tag.to_string()),
            Self::Equation { source } => Cow::Borrowed(source),
            Self::Emoji { name, .. } => Cow::Owned(format!(":{name}:")),
            Self::Web { title, .. } => Cow::Borrowed(title),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_links_survive_text() {
        let page = PageId::new();
        for block in [None, Some(BlockId::new())] {
            let link = PageLink { page, block };
            assert_eq!(link.to_string().parse(), Ok(link));
        }
        for text in ["https://a.b", "tars://page/", "tars://page/x#y"] {
            assert!(text.parse::<PageLink>().is_err(), "{text}");
        }
    }

    #[test]
    fn tags_are_single_words_with_a_letter() {
        for text in ["#work", "to-do_2", "नमस्ते", "日本語", "2026plan"] {
            assert!(text.parse::<Tag>().is_ok(), "{text}");
        }
        for text in ["", "#", "#1", "two words", "a.b", "--"] {
            assert!(text.parse::<Tag>().is_err(), "{text}");
        }
        assert!(
            "Work"
                .parse::<Tag>()
                .unwrap()
                .is_same(&"work".parse().unwrap())
        );
    }
}
