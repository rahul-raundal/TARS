//! Text from the keyboard and from input methods such as Japanese or Hindi.
//!
//! Windows counts in UTF-16 and knows nothing about blocks. The text it sees is
//! the block that holds the cursor.

use std::ops::Range;

use gpui::{
    Bounds, ClipboardItem, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window,
    point, size,
};
use tars_core::{EditKind, Position, Selection};

use crate::{
    clipboard,
    editor::{Editor, Marked},
    layout::Spot,
};

fn from_utf16(text: &str, offset: usize) -> usize {
    let mut units = 0;
    for (index, char) in text.char_indices() {
        if units >= offset {
            return index;
        }
        units += char.len_utf16();
    }
    text.len()
}

fn to_utf16(text: &str, offset: usize) -> usize {
    text[..offset].encode_utf16().count()
}

impl Editor {
    fn input_text(&self) -> &str {
        let block = self.selection().head.block;
        self.document().text(block).map_or("", |text| text.as_str())
    }

    fn range_from_utf16(&self, range: &Range<usize>) -> Range<Position> {
        let block = self.selection().head.block;
        let text = self.input_text();
        let start = from_utf16(text, range.start);
        let end = from_utf16(text, range.end).max(start);
        Position::new(block, start)..Position::new(block, end)
    }

    /// What new text replaces: the given range, the unfinished text, or the
    /// selection.
    fn input_target(&self, range: Option<Range<usize>>) -> Range<Position> {
        match (range, self.marked()) {
            (Some(range), _) => self.range_from_utf16(&range),
            (None, Some(marked)) => {
                Position::new(marked.block, marked.range.start)
                    ..Position::new(marked.block, marked.range.end)
            }
            (None, None) => self.selection().range(),
        }
    }
}

impl EntityInputHandler for Editor {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        let text = self.input_text();
        let range = range.start.offset..range.end.offset;
        adjusted.replace(to_utf16(text, range.start)..to_utf16(text, range.end));
        Some(text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let selection = self.selection();
        let head = selection.head;
        let text = self.input_text();
        // A selection over several blocks can't be described here, so only its
        // moving end is.
        let anchor = if selection.anchor.block == head.block {
            selection.anchor.offset
        } else {
            head.offset
        };
        Some(UTF16Selection {
            range: to_utf16(text, anchor.min(head.offset))..to_utf16(text, anchor.max(head.offset)),
            reversed: head.offset < anchor,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let marked = self.marked()?;
        let text = self.document().text(marked.block)?.as_str();
        Some(to_utf16(text, marked.range.start)..to_utf16(text, marked.range.end))
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.finish_composition(cx);
    }

    fn paste(&mut self, item: ClipboardItem, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_item(&item, window, cx);
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.type_in_menu(text, cx) {
            return;
        }
        let composing = self.marked().is_some();
        // A Japanese input method sends an empty text to say that nothing is
        // being composed. That must not delete the selected text.
        if text.is_empty() && range.is_none() && !composing {
            return;
        }
        if range.is_none() && !composing {
            self.clear_selected_cells(window, cx);
        }
        let target = self.input_target(range);
        let lines = clipboard::lines(text, &self.typing_style(&target));
        let kind = if composing {
            EditKind::Composing
        } else {
            EditKind::Typing
        };
        self.replace(target, lines, kind, window, cx);
        if composing {
            self.finish_composition(cx);
        }
        self.text_typed(text, window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.ignores_typing() {
            return;
        }
        let continuing = self.marked().is_some();
        if text.is_empty() && range.is_none() && !continuing {
            return;
        }
        if !continuing {
            self.clear_selected_cells(window, cx);
            self.start_composition();
        }
        let target = self.input_target(range);
        let lines = clipboard::lines(text, &self.typing_style(&target));
        let start = target.start;
        self.replace(target, lines, EditKind::Composing, window, cx);

        let head = self.selection().head;
        if head.block != start.block || head.offset <= start.offset {
            self.finish_composition(cx);
            return;
        }
        let marked = Marked {
            block: start.block,
            range: start.offset..head.offset,
        };
        if let Some(selected) = selected {
            let end = start.offset + from_utf16(text, selected.end);
            let begin = start.offset + from_utf16(text, selected.start);
            self.select_in_composition(Selection {
                anchor: Position::new(start.block, begin.min(head.offset)),
                head: Position::new(start.block, end.min(head.offset)),
            });
        }
        self.set_marked(marked, window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let range = self.range_from_utf16(&range);
        let block = range.start.block;
        let origin = self.painted_origin(block)?;
        // The screen can be one frame behind, so this measures the text again.
        let layout = self.shape(block, window)?;
        let at = |position: Position| {
            layout.point_of(Spot {
                offset: position.offset,
                at_row_end: false,
            })
        };
        let start = at(range.start);
        let end = at(range.end);
        let width = if start.y == end.y {
            end.x - start.x
        } else {
            Pixels::ZERO
        };
        Some(Bounds::new(
            origin + point(start.x, start.y),
            size(width, layout.line_height()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let (position, _) = self.position_at(point)?;
        (position.block == self.selection().head.block)
            .then(|| to_utf16(self.input_text(), position.offset))
    }

    fn accepts_text_input(&self, _: &mut Window, _: &mut Context<Self>) -> bool {
        self.can_edit() && (self.chosen().is_none() || self.menu_takes_typing())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf16_offsets_convert_both_ways() {
        let text = "aé日🙂b";
        for (index, _) in text.char_indices() {
            assert_eq!(from_utf16(text, to_utf16(text, index)), index);
        }
        assert_eq!(to_utf16(text, text.len()), 6);
        assert_eq!(from_utf16(text, 99), text.len());
        // The middle of a surrogate pair moves to the next character.
        assert_eq!(from_utf16(text, 4), 10);
    }
}
