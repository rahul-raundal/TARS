use std::{borrow::Cow, fmt, ops::Range, sync::Arc};

use serde::{Deserialize, Serialize};

use crate::{CommentId, MENTION, Mention, Tint};

/// Formatting that is either on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strikethrough,
    Code,
}

impl Mark {
    pub const ALL: [Self; 5] = [
        Self::Bold,
        Self::Italic,
        Self::Underline,
        Self::Strikethrough,
        Self::Code,
    ];

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// The marks on a piece of text.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Marks(u8);

impl Marks {
    pub const fn has(self, mark: Mark) -> bool {
        self.0 & mark.bit() != 0
    }

    pub const fn set(&mut self, mark: Mark, on: bool) {
        if on {
            self.0 |= mark.bit();
        } else {
            self.0 &= !mark.bit();
        }
    }

    pub fn iter(self) -> impl Iterator<Item = Mark> {
        Mark::ALL.into_iter().filter(move |mark| self.has(*mark))
    }
}

impl fmt::Debug for Marks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.iter()).finish()
    }
}

/// How a piece of text looks and where it links to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Style {
    pub marks: Marks,
    pub tint: Option<Tint>,
    /// A web address, or a `PageLink` as text.
    pub link: Option<Arc<str>>,
    /// What the text stands for, if it is made of [`MENTION`] characters.
    pub mention: Option<Mention>,
    /// The comment about it.
    pub comment: Option<CommentId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    len: usize,
    style: Style,
}

/// Text with formatting. Offsets are UTF-8 bytes.
///
/// The runs cover all the text, none is empty, and neighbours always differ.
/// Equal text with equal formatting is therefore always equal, which undo and
/// its tests rely on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "StoredText", into = "StoredText")]
pub struct RichText {
    text: String,
    runs: Vec<Run>,
}

impl RichText {
    pub fn styled(text: &str, style: &Style) -> Self {
        let mut rich = Self::default();
        rich.push(text, style);
        rich
    }

    pub fn mention(mention: Mention, style: &Style) -> Self {
        let style = Style {
            mention: Some(mention),
            link: None,
            ..style.clone()
        };
        Self::styled(MENTION.encode_utf8(&mut [0; 4]), &style)
    }

    /// The text that offsets count in. Each mention is one [`MENTION`]
    /// character here. See [`Self::to_text`] for text that people read.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// The text with mentions written out.
    pub fn to_text(&self) -> Cow<'_, str> {
        if !self.text.contains(MENTION) {
            return Cow::Borrowed(&self.text);
        }
        let mut text = String::with_capacity(self.text.len());
        for (range, style) in self.runs() {
            match &style.mention {
                Some(mention) => {
                    for _ in 0..range.len() / MENTION.len_utf8() {
                        text.push_str(&mention.shown());
                    }
                }
                None => text.push_str(&self.text[range]),
            }
        }
        Cow::Owned(text)
    }

    pub fn mentions(&self) -> impl Iterator<Item = &Mention> {
        self.runs
            .iter()
            .filter_map(|run| run.style.mention.as_ref())
    }

    pub(crate) fn mentions_mut(&mut self) -> impl Iterator<Item = &mut Mention> {
        self.runs
            .iter_mut()
            .filter_map(|run| run.style.mention.as_mut())
    }

    /// The mention that the character at `offset` stands for.
    pub fn mention_at(&self, offset: usize) -> Option<&Mention> {
        self.style_after(offset)?.mention.as_ref()
    }

    pub const fn len(&self) -> usize {
        self.text.len()
    }

    pub const fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Each piece of text with one style, in order.
    pub fn runs(&self) -> impl Iterator<Item = (Range<usize>, &Style)> {
        self.runs.iter().scan(0, |start, run| {
            let range = *start..*start + run.len;
            *start = range.end;
            Some((range, &run.style))
        })
    }

    /// Adds text at the end.
    pub fn push(&mut self, text: &str, style: &Style) {
        if text.is_empty() {
            return;
        }
        if style.mention.is_some() && !text.chars().all(|char| char == MENTION) {
            // Ordinary text can't stand for anything.
            let style = Style {
                mention: None,
                ..style.clone()
            };
            return self.push(text, &style);
        }
        self.text.push_str(text);
        match self.runs.last_mut() {
            Some(last) if last.style == *style => last.len += text.len(),
            _ => self.runs.push(Run {
                len: text.len(),
                style: style.clone(),
            }),
        }
    }

    pub fn append(&mut self, other: &Self) {
        for (range, style) in other.runs() {
            self.push(&other.text[range], style);
        }
    }

    /// Moves a range inside the text and onto whole characters.
    fn clamp(&self, range: Range<usize>) -> Range<usize> {
        let end = self.text.floor_char_boundary(range.end);
        self.text.floor_char_boundary(range.start).min(end)..end
    }

    pub fn slice(&self, range: Range<usize>) -> Self {
        let range = self.clamp(range);
        let mut slice = Self::default();
        for (run, style) in self.runs() {
            let start = run.start.max(range.start);
            let end = run.end.min(range.end);
            if start < end {
                slice.push(&self.text[start..end], style);
            }
        }
        slice
    }

    /// Replaces a range and returns what was there.
    pub fn replace(&mut self, range: Range<usize>, with: &Self) -> Self {
        let range = self.clamp(range);
        let removed = self.slice(range.clone());
        let mut text = self.slice(0..range.start);
        text.append(with);
        text.append(&self.slice(range.end..self.len()));
        *self = text;
        removed
    }

    /// A copy with every style changed by `change`.
    #[must_use]
    pub fn restyled(&self, change: impl Fn(&mut Style)) -> Self {
        let mut text = Self::default();
        for (range, style) in self.runs() {
            let mut style = style.clone();
            change(&mut style);
            text.push(&self.text[range], &style);
        }
        text
    }

    /// The style that text typed at `offset` should have.
    ///
    /// Marks carry on from the character before. A link only does inside it, so
    /// typing after a link does not make the link longer.
    pub fn style_for_typing(&self, offset: usize) -> Style {
        let before = self.style_before(offset);
        let after = self.style_after(offset);
        let Some(before) = before else {
            return Style::default();
        };
        Style {
            marks: before.marks,
            tint: before.tint,
            link: before
                .link
                .clone()
                .filter(|link| after.is_some_and(|after| after.link.as_ref() == Some(link))),
            mention: None,
            comment: before
                .comment
                .filter(|comment| after.is_some_and(|after| after.comment == Some(*comment))),
        }
    }

    fn style_before(&self, offset: usize) -> Option<&Style> {
        self.runs()
            .find(|(range, _)| range.start < offset && offset <= range.end)
            .map(|(_, style)| style)
    }

    fn style_after(&self, offset: usize) -> Option<&Style> {
        self.runs()
            .find(|(range, _)| range.contains(&offset))
            .map(|(_, style)| style)
    }

    /// The whole link that the character at `offset` belongs to.
    pub fn link_at(&self, offset: usize) -> Option<(Range<usize>, Arc<str>)> {
        let link = self.style_after(offset)?.link.clone()?;
        // One link can be several runs, such as when a word in it is bold.
        let mut found = 0..0;
        for (range, style) in self.runs() {
            if style.link.as_ref() != Some(&link) {
                if found.contains(&offset) {
                    break;
                }
                found = range.end..range.end;
            } else {
                found.end = range.end;
            }
        }
        Some((found, link))
    }
}

impl From<&str> for RichText {
    fn from(text: &str) -> Self {
        Self::styled(text, &Style::default())
    }
}

/// How text is written in the database and on the clipboard.
#[derive(Serialize, Deserialize)]
struct StoredText {
    text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    formats: Vec<StoredFormat>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredFormat {
    start: usize,
    end: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    marks: Vec<Mark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<Tint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    link: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mention: Option<Mention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    comment: Option<CommentId>,
}

/// Stored formatting did not fit its text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("formatting does not fit the text")]
pub struct InvalidFormat;

impl From<RichText> for StoredText {
    fn from(rich: RichText) -> Self {
        let formats = rich
            .runs()
            .filter(|(_, style)| **style != Style::default())
            .map(|(range, style)| StoredFormat {
                start: range.start,
                end: range.end,
                marks: style.marks.iter().collect(),
                color: style.tint,
                link: style.link.as_deref().map(str::to_owned),
                mention: style.mention.clone(),
                comment: style.comment,
            })
            .collect();
        Self {
            text: rich.text,
            formats,
        }
    }
}

impl TryFrom<StoredText> for RichText {
    type Error = InvalidFormat;

    fn try_from(stored: StoredText) -> Result<Self, InvalidFormat> {
        let mut rich = Self::default();
        let mut done = 0;
        for format in stored.formats {
            if format.start >= format.end {
                return Err(InvalidFormat);
            }
            // `get` also refuses offsets that are out of order or split a character.
            let plain = stored.text.get(done..format.start).ok_or(InvalidFormat)?;
            let text = stored
                .text
                .get(format.start..format.end)
                .ok_or(InvalidFormat)?;
            if format.mention.is_some() && !text.chars().all(|char| char == MENTION) {
                return Err(InvalidFormat);
            }
            let mut style = Style {
                tint: format.color,
                link: format.link.map(Arc::from),
                mention: format.mention,
                comment: format.comment,
                ..Style::default()
            };
            for mark in format.marks {
                style.marks.set(mark, true);
            }
            rich.push(plain, &Style::default());
            rich.push(text, &style);
            done = format.end;
        }
        rich.push(&stored.text[done..], &Style::default());
        Ok(rich)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn style(marks: &[Mark], link: Option<&str>) -> Style {
        let mut style = Style {
            link: link.map(Arc::from),
            ..Style::default()
        };
        for mark in marks {
            style.marks.set(*mark, true);
        }
        style
    }

    /// "one **two** three" with "two" bold.
    fn sample() -> RichText {
        let mut text = RichText::from("one ");
        text.push("two", &style(&[Mark::Bold], None));
        text.push(" three", &Style::default());
        text
    }

    #[test]
    fn neighbours_with_one_style_join() {
        let mut text = sample();
        let bold = text.slice(4..7);
        text.replace(4..7, &bold.restyled(|style| *style = Style::default()));
        assert_eq!(text, RichText::from("one two three"));
        assert_eq!(text.runs().count(), 1);
    }

    #[test]
    fn replacing_and_putting_back_gives_the_same_text() {
        let original = sample();
        let mut text = original.clone();
        let removed = text.replace(2..6, &RichText::from("🙂"));
        assert_eq!(text.as_str(), "on🙂o three");
        text.replace(2..6, &removed);
        assert_eq!(text, original);
    }

    #[test]
    fn typing_continues_marks_but_not_the_end_of_a_link() {
        let text = sample();
        assert_eq!(text.style_for_typing(4), Style::default());
        assert_eq!(text.style_for_typing(7), style(&[Mark::Bold], None));

        let mut text = RichText::from("see ");
        text.push("here", &style(&[], Some("https://a.b")));
        assert_eq!(
            text.style_for_typing(6).link.as_deref(),
            Some("https://a.b")
        );
        assert_eq!(text.style_for_typing(8).link, None);
        assert_eq!(text.style_for_typing(4).link, None);
    }

    #[test]
    fn a_link_is_found_whole_even_when_part_is_bold() {
        let link = Some("https://a.b");
        let mut text = RichText::from("go ");
        text.push("to ", &style(&[], link));
        text.push("my", &style(&[Mark::Bold], link));
        text.push(" page", &style(&[], link));
        text.push(" or ", &Style::default());
        text.push("again", &style(&[], link));
        for offset in [3, 6, 12] {
            assert_eq!(text.link_at(offset).unwrap().0, 3..13, "at {offset}");
        }
        assert_eq!(text.link_at(17).unwrap().0, 17..22);
        assert_eq!(text.link_at(0), None);
        assert_eq!(text.link_at(13), None);
        assert_eq!(text.link_at(22), None);
    }

    #[test]
    fn a_mention_is_one_character_and_reads_as_its_title() {
        let page = Mention::NoPage {
            title: "Plan 🙂".into(),
        };
        let mut text = RichText::from("see ");
        text.append(&RichText::mention(page.clone(), &Style::default()));
        text.push("!", &Style::default());
        assert_eq!(text.len(), 4 + MENTION.len_utf8() + 1);
        assert_eq!(text.to_text(), "see Plan 🙂!");
        assert_eq!(text.mention_at(4), Some(&page));
        // Text typed after it is not part of it.
        assert_eq!(text.style_for_typing(7), Style::default());
        // Two in a row are still two.
        text.replace(7..7, &RichText::mention(page, &Style::default()));
        assert_eq!(text.to_text(), "see Plan 🙂Plan 🙂!");
        assert_eq!(text.slice(4..7).to_text(), "Plan 🙂");
    }

    #[test]
    fn ordinary_text_never_becomes_a_mention() {
        let style = Style {
            mention: Some(Mention::Tag("a".parse().unwrap())),
            ..Style::default()
        };
        assert_eq!(RichText::styled("x", &style), RichText::from("x"));
    }
}
