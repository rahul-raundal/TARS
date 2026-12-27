//! What is drawn on the text without being a part of it: comments, spelling
//! mistakes and pictures for custom emoji. Also dates with a reminder.

use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use gpui::{Bounds, Context, Div, Pixels, Point, Task, Window, div, prelude::*, px, rems, size};
use jiff::civil::{Date, DateTime, Time};
use tars_core::{
    About, Block, BlockId, CommentId, EditKind, FileHash, Mark, Mention, Position, Remind,
    RichText, Selection, TextKind, moment_label,
};

use super::{
    DrawnEquation, Editor, EditorEvent,
    menu::{MenuKind, MenuPlace},
    typed_text,
};
use crate::movement;

/// Spelling is checked once typing stops for this long.
const SPELLING_DELAY: Duration = Duration::from_millis(350);

/// The comments that the page shows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentMarks {
    /// Text with one of these is marked.
    pub text: HashSet<CommentId>,
    pub blocks: HashMap<BlockId, BlockComments>,
}

/// What is shown under a block with comments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockComments {
    pub thread: CommentId,
    pub count: usize,
    pub reactions: Vec<Arc<str>>,
}

/// A date in the text that the user clicked. Answer with [`Editor::set_date`].
#[derive(Debug, Clone, PartialEq)]
pub struct DateRequest {
    pub at: Position,
    pub date: Date,
    pub time: Option<Time>,
    pub remind: Option<Remind>,
    pub bounds: Bounds<Pixels>,
}

/// Which words are not in the dictionary.
#[derive(Default)]
pub(super) struct Spelling {
    is_on: bool,
    /// The text that was checked, and what is wrong with it.
    checked: HashMap<BlockId, (String, Vec<Range<usize>>)>,
    waiting: Option<Task<()>>,
    /// Blocks on screen whose text has changed.
    changed: HashSet<BlockId>,
}

/// Moves mistakes along with the text around them. Those in the changed part
/// are left out until it is checked again.
fn carried(old: &str, new: &str, wrong: &[Range<usize>]) -> Vec<Range<usize>> {
    let same =
        |pairs: &mut dyn Iterator<Item = (u8, u8)>| pairs.take_while(|(a, b)| a == b).count();
    let start = same(&mut old.bytes().zip(new.bytes()));
    let end = same(&mut old.bytes().rev().zip(new.bytes().rev()));
    let end = end.min(old.len().min(new.len()) - start);
    let shift = |offset: usize| offset + new.len() - old.len();
    wrong
        .iter()
        .filter_map(|range| {
            if range.end < start || old == new {
                Some(range.clone())
            } else if range.start > old.len() - end {
                Some(shift(range.start)..shift(range.end))
            } else {
                None
            }
        })
        .collect()
}

/// Mistakes that are worth showing: not in code or an address.
fn in_prose(text: &RichText, wrong: Vec<Range<usize>>) -> Vec<Range<usize>> {
    let is_prose = |range: &Range<usize>| {
        text.as_str().get(range.clone()).is_some()
            && text
                .runs()
                .filter(|(run, _)| run.start < range.end && range.start < run.end)
                .all(|(_, style)| {
                    !style.marks.has(Mark::Code) && style.link.is_none() && style.mention.is_none()
                })
    };
    wrong.into_iter().filter(is_prose).collect()
}

const fn has_spelling(block: &Block) -> bool {
    matches!(block.text_kind(), Some(kind) if !matches!(kind, TextKind::Code { .. }))
}

impl Editor {
    // Comments

    /// Sets which text and blocks have comments.
    pub fn set_comments(&mut self, comments: CommentMarks, cx: &mut Context<Self>) {
        if comments != self.comments {
            self.comments = comments;
            // Blocks with comments are taller.
            self.list.remeasure();
            cx.notify();
        }
    }

    /// Asks for a comment on the selected text or block, or for a reaction.
    pub(super) fn comment_on(
        &mut self,
        reaction: Option<Arc<str>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.host.is_none() || !self.can_edit() {
            return;
        }
        let range = self.selection.range();
        if self.chosen.is_none() && !self.selection.is_cursor() {
            let quote: Vec<_> = (range.start.block..=range.end.block)
                .filter_map(|block| {
                    let part = self.document.part_of(&range, block);
                    Some(
                        self.document
                            .text(block)?
                            .slice(part)
                            .to_text()
                            .into_owned(),
                    )
                })
                .collect();
            let id = CommentId::new();
            self.edit(window, cx, |document, selection| {
                document.restyle(&range, selection, |style| style.comment = Some(id))
            });
            cx.emit(EditorEvent::Comment {
                id,
                about: About::Text {
                    quote: quote.join("\n").into(),
                },
                reaction,
            });
            return;
        }
        let Some(block) = self.targets().first().copied() else {
            return;
        };
        cx.emit(EditorEvent::Comment {
            id: CommentId::new(),
            about: About::Block(self.document.blocks()[block].id),
            reaction,
        });
    }

    /// Where the text of a comment is, or was before some of it was deleted.
    fn commented(&self, id: CommentId) -> Option<Range<Position>> {
        let mut found: Option<Range<Position>> = None;
        for block in 0..self.document.blocks().len() {
            let Some(text) = self.document.text(block) else {
                continue;
            };
            for (range, style) in text.runs() {
                if style.comment == Some(id) {
                    let start = Position::new(block, range.start);
                    let end = Position::new(block, range.end);
                    found = Some(found.map_or(start, |found| found.start)..end);
                }
            }
        }
        found
    }

    /// Whether text has this comment.
    pub fn has_comment(&self, id: CommentId) -> bool {
        self.commented(id).is_some()
    }

    /// Takes the mark of a comment off the text.
    pub fn remove_comment(&mut self, id: CommentId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(range) = self.commented(id) else {
            return;
        };
        self.edit(window, cx, |document, selection| {
            document.restyle(&range, selection, |style| {
                if style.comment == Some(id) {
                    style.comment = None;
                }
            })
        });
    }

    /// Scrolls to what a comment is about.
    pub fn go_to_comment(
        &mut self,
        id: CommentId,
        about: &About,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match about {
            About::Page => {}
            About::Block(block) => self.go_to_block(*block, cx),
            About::Text { .. } => {
                if let Some(range) = self.commented(id) {
                    self.open_around(range.start.block, cx);
                    self.select(Selection::cursor(range.start), window, cx);
                }
            }
        }
    }

    /// The comment of the text at a point, for a click.
    pub(super) fn comment_at(&self, point: Point<Pixels>) -> Option<CommentId> {
        let (block, painted) = self
            .painted
            .iter()
            .find(|(_, painted)| painted.bounds.contains(&point))?;
        let offset = painted.layout.character_at(point - painted.bounds.origin)?;
        let mut runs = self.document.text(*block)?.runs();
        let (_, style) = runs.find(|(range, _)| range.contains(&offset))?;
        style
            .comment
            .filter(|comment| self.comments.text.contains(comment))
    }

    /// The number of comments and the reactions under a block.
    pub(super) fn render_comments(&self, id: BlockId, cx: &Context<Self>) -> Option<Div> {
        let comments = self.comments.blocks.get(&id)?;
        let thread = comments.thread;
        let chip = |name: &'static str, index: usize| {
            div()
                .id((name, index))
                .px_2()
                .flex()
                .items_center()
                .rounded_full()
                .border_1()
                .border_color(self.style.border)
                .text_size(rems(0.75))
                .text_color(self.style.muted)
                .cursor_pointer()
                .hover(|chip| chip.bg(self.style.hover))
        };
        let open = cx.listener(move |_, _: &gpui::MouseDownEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(EditorEvent::OpenComment(thread));
        });
        let count = (comments.count > 0).then(|| {
            chip("block-comments", 0)
                .debug_selector(|| "block-comments".into())
                .child(format!("💬 {}", comments.count))
                .on_mouse_down(gpui::MouseButton::Left, open)
        });
        let reactions = comments.reactions.iter().enumerate().map(|(index, emoji)| {
            let toggled = emoji.clone();
            chip("reaction", index)
                .child(emoji.to_string())
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |_, _, _, cx| {
                        cx.stop_propagation();
                        cx.emit(EditorEvent::Comment {
                            id: thread,
                            about: About::Block(id),
                            reaction: Some(toggled.clone()),
                        });
                    }),
                )
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap_1()
                .pt_1()
                .children(count)
                .children(reactions),
        )
    }

    /// Puts an old version of the page in place of what it says now.
    pub fn restore(&mut self, blocks: Vec<Block>, window: &mut Window, cx: &mut Context<Self>) {
        self.edit(window, cx, |document, selection| {
            document.replace_all(blocks, selection)
        });
    }

    // Dates

    pub(super) fn ask_date(&self, at: Position, cx: &mut Context<Self>) {
        let mention = self
            .document
            .text(at.block)
            .and_then(|text| text.mention_at(at.offset));
        let Some(Mention::Date {
            date, time, remind, ..
        }) = mention
        else {
            return;
        };
        let end = movement::next_grapheme(typed_text(&self.document, at), at.offset);
        cx.emit(EditorEvent::EditDate(DateRequest {
            at,
            date: *date,
            time: *time,
            remind: *remind,
            bounds: self.bounds_of(&(at..Position::new(at.block, end))),
        }));
    }

    /// Changes the date at a place, if there still is one.
    pub fn set_date(
        &mut self,
        at: Position,
        date: Date,
        time: Option<Time>,
        remind: Option<Remind>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(today) = self.host.as_ref().map(|host| host.today()) else {
            return;
        };
        let text = self.document.text(at.block);
        let is_date = matches!(
            text.and_then(|text| text.mention_at(at.offset)),
            Some(Mention::Date { .. })
        );
        if !is_date {
            return;
        }
        let end = movement::next_grapheme(typed_text(&self.document, at), at.offset);
        let range = at..Position::new(at.block, end);
        self.edit(window, cx, |document, selection| {
            document.restyle(&range, selection, |style| {
                style.mention = Some(Mention::Date {
                    date,
                    label: moment_label(date, time, today).into(),
                    time,
                    remind,
                });
            })
        });
    }

    // Custom emoji

    /// Loads the pictures of the emoji in a block.
    pub(super) fn prepare_emoji(
        &mut self,
        row: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = self.block_of(row).text() else {
            return;
        };
        let new: Vec<FileHash> = text
            .runs()
            .filter_map(|(_, style)| match &style.mention {
                Some(Mention::Emoji { hash, .. }) if !self.emoji.contains_key(hash) => {
                    Some(hash.clone())
                }
                _ => None,
            })
            .collect();
        for hash in new {
            // Loading draws the page again once it is done.
            if let Some(Ok(image)) = self.picture(&hash, window, cx) {
                self.emoji.insert(hash, image);
            }
        }
    }

    /// A custom emoji, a little taller than the letters around it.
    pub(super) fn drawn_emoji(
        &self,
        hash: &FileHash,
        font_size: Pixels,
    ) -> Option<Rc<DrawnEquation>> {
        let image = self.emoji.get(hash)?;
        let natural = image.size(0);
        let (width, height) = (natural.width.0 as f32, natural.height.0 as f32);
        let scale = font_size.as_f32() * 1.25 / width.max(height).max(1.);
        let size = size(px(width * scale), px(height * scale));
        Some(Rc::new(DrawnEquation {
            image: image.clone(),
            size,
            baseline: size.height * 0.82,
        }))
    }

    // Spelling

    /// Turns the red lines under unknown words on or off.
    pub fn set_spelling(&mut self, is_on: bool, cx: &mut Context<Self>) {
        if is_on != self.spelling.is_on {
            self.spelling = Spelling {
                is_on,
                ..Spelling::default()
            };
            cx.notify();
        }
    }

    pub(super) fn forget_spelling(&mut self) {
        self.spelling = Spelling {
            is_on: self.spelling.is_on,
            ..Spelling::default()
        };
    }

    /// Has a block checked if its text has changed. Call it for each on screen.
    pub(super) fn prepare_spelling(&mut self, row: usize, cx: &mut Context<Self>) {
        if !self.spelling.is_on || !self.can_edit() {
            return;
        }
        let block = self.block_of(row);
        let Some(text) = block.text().filter(|_| has_spelling(block)) else {
            return;
        };
        let known = self.spelling.checked.get(&block.id);
        if text.is_empty() || known.is_some_and(|(checked, _)| checked == text.as_str()) {
            return;
        }
        let id = block.id;
        if self.spelling.changed.insert(id) {
            // Every new change starts the wait again.
            self.spelling.waiting = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SPELLING_DELAY).await;
                let Ok(tasks) = this.update(cx, Self::check_changed) else {
                    return;
                };
                for (id, text, task) in tasks {
                    let wrong = task.await;
                    let shown = this.update(cx, |this, cx| {
                        this.spelling.checked.insert(id, (text, wrong));
                        cx.notify();
                    });
                    if shown.is_err() {
                        return;
                    }
                }
            }));
        }
    }

    #[expect(clippy::type_complexity, reason = "only used right above")]
    fn check_changed(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Vec<(BlockId, String, Task<Vec<Range<usize>>>)> {
        let Some(host) = self.host.clone() else {
            return Vec::new();
        };
        let changed = std::mem::take(&mut self.spelling.changed);
        changed
            .into_iter()
            .filter_map(|id| {
                let text = self.document.text(self.document.index_of(id)?)?;
                let text = text.as_str().to_owned();
                let task = host.check_spelling(&text, cx);
                Some((id, text, task))
            })
            .collect()
    }

    /// The unknown words of a block.
    pub(super) fn misspelled(&self, block: usize) -> Vec<Range<usize>> {
        let of = &self.document.blocks()[block];
        let (Some(text), Some((checked, wrong))) = (of.text(), self.spelling.checked.get(&of.id))
        else {
            return Vec::new();
        };
        if !self.can_edit() {
            return Vec::new();
        }
        let mut wrong = in_prose(text, carried(checked, text.as_str(), wrong));
        // Not the word that is being typed.
        let head = self.selection.head;
        if self.selection.is_cursor() && head.block == block {
            wrong.retain(|word| word.end != head.offset);
        }
        wrong
    }

    /// Opens the menu for an unknown word under the pointer. `false` if there
    /// is none.
    pub(super) fn open_spelling(&mut self, point: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some((position, _)) = self.position_at(point) else {
            return false;
        };
        let block = position.block;
        let word = self
            .misspelled(block)
            .into_iter()
            .find(|word| word.start <= position.offset && position.offset <= word.end);
        let (Some(word), Some(host)) = (word, self.host.clone()) else {
            return false;
        };
        let text = typed_text(&self.document, position)[word.clone()].to_owned();
        let range = Position::new(block, word.start)..Position::new(block, word.end);
        let suggestions = host.spelling_suggestions(&text, cx);
        cx.spawn(async move |this, cx| {
            let suggestions = suggestions.await;
            let opened = this.update(cx, |this, cx| {
                // The page may have changed meanwhile.
                let now = typed_text(&this.document, range.start);
                if now.get(range.start.offset..range.end.offset) == Some(text.as_str()) {
                    this.suggestions = suggestions;
                    this.open_menu(
                        MenuKind::Spelling(range.start, range.end),
                        MenuPlace::Text(range.start),
                        cx,
                    );
                }
            });
            // An error here only means the editor is gone.
            drop(opened);
        })
        .detach();
        true
    }

    pub(super) fn correct(
        &mut self,
        range: Range<Position>,
        word: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let style = self
            .document
            .text(range.start.block)
            .and_then(|text| {
                let mut runs = text.runs();
                let (_, style) = runs.find(|(run, _)| run.contains(&range.start.offset))?;
                Some(style.clone())
            })
            .unwrap_or_default();
        let text = RichText::styled(word, &style);
        self.replace(range, vec![text], EditKind::Other, window, cx);
    }

    /// Accepts a word from now on.
    pub(super) fn learn_word(
        &mut self,
        range: &Range<Position>,
        for_good: bool,
        cx: &mut Context<Self>,
    ) {
        let word = typed_text(&self.document, range.start)
            .get(range.start.offset..range.end.offset)
            .unwrap_or_default()
            .to_owned();
        if let Some(host) = self.host.clone() {
            host.learn_word(&word, for_good, cx);
        }
        self.forget_spelling();
        cx.notify();
    }
}

#[cfg(test)]
impl Editor {
    pub(crate) fn wrong_words(&self, block: usize) -> Vec<Range<usize>> {
        self.misspelled(block)
    }

    pub(crate) fn turn_into_kind(
        &mut self,
        kind: &TextKind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.turn_into(kind, window, cx);
    }
}

/// Whether the time of a reminder has come.
pub(crate) fn is_over(
    date: Date,
    time: Option<Time>,
    remind: Option<Remind>,
    now: DateTime,
) -> bool {
    remind
        .and_then(|remind| remind.at(date, time))
        .is_some_and(|at| at <= now)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[expect(clippy::single_range_in_vec_init, reason = "these are lists of places")]
    fn mistakes_move_with_the_text_around_them() {
        let old = "teh cat saw teh dog";
        let wrong = [0..3, 12..15];
        for (new, expected) in [
            (old, vec![0..3, 12..15]),
            ("teh cat saws teh dog", vec![0..3, 13..16]),
            ("teh cat saw the dog", vec![0..3]),
            ("a teh cat saw teh dog", vec![14..17]),
            ("teh cat", vec![0..3]),
            ("", vec![]),
        ] {
            assert_eq!(carried(old, new, &wrong), expected, "{new}");
        }
    }
}
