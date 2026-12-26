//! Where the cursor goes, using only the text.

use std::ops::Range;

use tars_core::{Document, Position};
use unicode_segmentation::UnicodeSegmentation as _;

/// Scripts where one visible letter is often several typed characters.
const INDIC: std::ops::RangeInclusive<char> = '\u{0900}'..='\u{0DFF}';

fn text(document: &Document, block: usize) -> &str {
    document.text(block).map_or("", |text| text.as_str())
}

pub(crate) fn next_grapheme(text: &str, offset: usize) -> usize {
    text[offset..]
        .graphemes(true)
        .next()
        .map_or(offset, |grapheme| offset + grapheme.len())
}

pub(crate) fn previous_grapheme(text: &str, offset: usize) -> usize {
    text[..offset]
        .graphemes(true)
        .next_back()
        .map_or(offset, |grapheme| offset - grapheme.len())
}

/// The whole character around `offset`.
pub(crate) fn grapheme_around(text: &str, offset: usize) -> Range<usize> {
    let offset = text.floor_char_boundary(offset);
    text.grapheme_indices(true)
        .map(|(start, grapheme)| start..start + grapheme.len())
        .find(|range| offset < range.end)
        .unwrap_or(text.len()..text.len())
}

pub(crate) fn left(document: &Document, at: Position) -> Position {
    if at.offset > 0 {
        let offset = previous_grapheme(text(document, at.block), at.offset);
        Position::new(at.block, offset)
    } else {
        document
            .previous_text(at.block)
            .map_or(at, |block| Position::new(block, document.len_of(block)))
    }
}

pub(crate) fn right(document: &Document, at: Position) -> Position {
    if at.offset < document.len_of(at.block) {
        let offset = next_grapheme(text(document, at.block), at.offset);
        Position::new(at.block, offset)
    } else {
        document
            .next_text(at.block)
            .map_or(at, |block| Position::new(block, 0))
    }
}

/// What Backspace removes. In Hindi and related scripts it is one typed
/// character, so a wrong vowel sign can be fixed without retyping the letter.
pub(crate) fn backspace(document: &Document, at: Position) -> Position {
    match text(document, at.block)[..at.offset].chars().next_back() {
        Some(last) if INDIC.contains(&last) => Position::new(at.block, at.offset - last.len_utf8()),
        _ => left(document, at),
    }
}

/// The start of the word before the cursor.
pub(crate) fn word_left(document: &Document, at: Position) -> Position {
    if at.offset == 0 {
        return left(document, at);
    }
    let offset = text(document, at.block)[..at.offset]
        .split_word_bound_indices()
        .rev()
        .find(|(_, word)| !word.trim().is_empty())
        .map_or(0, |(start, _)| start);
    Position::new(at.block, offset)
}

/// The start of the next word, as other Windows apps do.
pub(crate) fn word_right(document: &Document, at: Position) -> Position {
    let text = text(document, at.block);
    if at.offset == text.len() {
        return right(document, at);
    }
    let offset = text[at.offset..]
        .split_word_bound_indices()
        .skip(1)
        .find(|(_, word)| !word.trim().is_empty())
        .map_or(text.len(), |(start, _)| at.offset + start);
    Position::new(at.block, offset)
}

/// The word, or the run of spaces, that a double click selects.
pub(crate) fn word_around(document: &Document, at: Position) -> Range<Position> {
    let text = text(document, at.block);
    let word = text
        .split_word_bound_indices()
        .map(|(start, word)| start..start + word.len())
        .find(|range| at.offset < range.end)
        .or_else(|| {
            let (start, word) = text.split_word_bound_indices().next_back()?;
            Some(start..start + word.len())
        })
        .unwrap_or(0..0);
    Position::new(at.block, word.start)..Position::new(at.block, word.end)
}

pub(crate) fn block_around(document: &Document, at: Position) -> Range<Position> {
    Position::new(at.block, 0)..Position::new(at.block, document.len_of(at.block))
}

#[cfg(test)]
mod tests {
    use tars_core::Block;

    use super::*;

    fn document(lines: &[&str]) -> Document {
        Document::new(lines.iter().map(|line| Block::paragraph(*line)).collect())
    }

    /// Every place `step` stops at, starting from `from`.
    fn stops(
        document: &Document,
        from: Position,
        step: fn(&Document, Position) -> Position,
    ) -> Vec<(usize, usize)> {
        let mut stops = Vec::new();
        let mut at = from;
        loop {
            let next = step(document, at);
            if next == at {
                return stops;
            }
            stops.push((next.block, next.offset));
            at = next;
        }
    }

    #[test]
    fn arrows_step_over_whole_characters_and_blocks() {
        // A family emoji, "e" with a separate accent, and Hindi letters.
        let document = document(&["👨‍👩‍👧e\u{301}", "नि"]);
        let family = "👨‍👩‍👧".len();
        let line = family + 3;
        let forward = [(0, family), (0, line), (1, 0), (1, 6)];
        assert_eq!(stops(&document, Position::default(), right), forward);
        let back = [(1, 0), (0, line), (0, family), (0, 0)];
        assert_eq!(stops(&document, document.end(), left), back);
    }

    #[test]
    fn backspace_takes_one_hindi_sign_but_a_whole_emoji() {
        let document = document(&["👨‍👩‍👧नि"]);
        let family = "👨‍👩‍👧".len();
        let expected = [(0, family + 3), (0, family), (0, 0)];
        assert_eq!(stops(&document, document.end(), backspace), expected);
    }

    #[test]
    fn words_stop_at_their_start() {
        let document = document(&["one  two.", "x"]);
        let forward = [(0, 5), (0, 8), (0, 9), (1, 0), (1, 1)];
        assert_eq!(stops(&document, Position::default(), word_right), forward);
        let back = [(1, 0), (0, 9), (0, 8), (0, 5), (0, 0)];
        assert_eq!(stops(&document, document.end(), word_left), back);
    }

    #[test]
    fn double_click_finds_the_word() {
        let document = document(&["one two", ""]);
        let word = |block, offset| {
            let range = word_around(&document, Position::new(block, offset));
            range.start.offset..range.end.offset
        };
        assert_eq!(word(0, 1), 0..3);
        assert_eq!(word(0, 7), 4..7);
        assert_eq!(word(1, 0), 0..0);
    }
}
