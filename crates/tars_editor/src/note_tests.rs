//! Comments, spelling, reminders and custom emoji.

use std::time::Duration;

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use jiff::civil::{date, time};
use tars_core::{About, BlockId, CommentId, Mention, Remind, TextKind};

use crate::{
    BlockComments, CommentMarks, EditorEvent,
    page_tests::{Pages, open},
    tests::{Harness, at},
};

impl Harness {
    /// What the last comment was asked for.
    fn comment(&self) -> (CommentId, About, Option<String>) {
        let events = self.events.borrow();
        let found = events.iter().rev().find_map(|event| match event {
            EditorEvent::Comment {
                id,
                about,
                reaction,
            } => Some((
                *id,
                about.clone(),
                reaction.as_ref().map(ToString::to_string),
            )),
            _ => None,
        });
        found.expect("a comment was asked for")
    }

    fn block_id(&self, block: usize) -> BlockId {
        self.editor
            .read_with(&self.cx, |editor, _| editor.blocks()[block].id)
    }

    fn wrong(&mut self, block: usize) -> Vec<String> {
        // Twice, as the first frame only asks.
        for _ in 0..2 {
            self.cx.executor().advance_clock(Duration::from_millis(500));
            self.cx.run_until_parked();
        }
        let text = self.block(block);
        let wrong = self
            .editor
            .read_with(&self.cx, |editor, _| editor.wrong_words(block));
        wrong
            .into_iter()
            .map(|range| text.as_str()[range].to_owned())
            .collect()
    }

    fn right_click(&mut self, block: usize, offset: usize) {
        let spot = self.point(block, offset) + point(px(4.), px(0.));
        let none = Modifiers::default();
        self.cx.simulate_mouse_down(spot, MouseButton::Right, none);
        self.cx.simulate_mouse_up(spot, MouseButton::Right, none);
    }
}

#[gpui::test]
#[expect(clippy::single_range_in_vec_init, reason = "these are lists of places")]
fn text_and_blocks_can_have_comments(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["one two", "three"], cx);
    page.keys("right ctrl-shift-right ctrl-shift-m");
    let (id, about, reaction) = page.comment();
    assert_eq!(
        about,
        About::Text {
            quote: "ne ".into()
        }
    );
    assert_eq!(reaction, None);
    let marks = CommentMarks {
        text: [id].into(),
        ..CommentMarks::default()
    };
    page.input(|editor, _, cx| editor.set_comments(marks, cx));
    // Typing inside goes on with the comment, and typing after it doesn't.
    page.keys("ctrl-home right right");
    page.write("x");
    page.keys("ctrl-end up end");
    page.write("y");
    let commented: Vec<_> = page
        .block(0)
        .runs()
        .filter(|(_, style)| style.comment == Some(id))
        .map(|(range, _)| range)
        .collect();
    assert_eq!(commented, [1..5]);

    let spot = page.point(0, 2) + point(px(3.), px(0.));
    page.click(spot, 1);
    let opened = page.events.borrow().last().cloned();
    assert_eq!(opened, Some(EditorEvent::OpenComment(id)));
    page.input(|editor, window, cx| editor.remove_comment(id, window, cx));
    assert!(
        !page
            .editor
            .read_with(&page.cx, |editor, _| editor.has_comment(id))
    );

    // Without selected text, it is about the whole block.
    page.keys("ctrl-end ctrl-shift-m");
    let block = page.block_id(1);
    assert_eq!(page.comment().1, About::Block(block));
}

#[gpui::test]
fn a_block_shows_its_comments_and_reactions(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["one", "two"], cx);
    page.keys("escape ctrl-/");
    page.write("react");
    page.keys("enter");
    page.write("tada");
    page.keys("enter");
    let block = page.block_id(0);
    let (thread, about, reaction) = page.comment();
    assert_eq!(about, About::Block(block));
    assert_eq!(reaction.as_deref(), Some("🎉"));

    let height = |page: &Harness| {
        page.editor.read_with(&page.cx, |editor, _| {
            editor.row_bounds(0).unwrap().size.height
        })
    };
    let before = height(&page);
    let comments = BlockComments {
        thread,
        count: 2,
        reactions: vec!["🎉".into()],
    };
    let marks = CommentMarks {
        blocks: [(block, comments)].into(),
        ..CommentMarks::default()
    };
    page.input(|editor, _, cx| editor.set_comments(marks, cx));
    assert!(height(&page) > before);
    let chip = page.cx.debug_bounds("block-comments").unwrap().center();
    page.cx
        .simulate_mouse_down(chip, MouseButton::Left, Modifiers::default());
    let opened = page.events.borrow().last().cloned();
    assert_eq!(opened, Some(EditorEvent::OpenComment(thread)));
}

#[gpui::test]
fn unknown_words_are_marked_and_can_be_corrected(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&["teh cat", "teh"], cx);
    assert!(page.wrong(0).is_empty(), "off until it is turned on");
    page.input(|editor, _, cx| editor.set_spelling(true, cx));
    assert_eq!(page.wrong(0), ["teh"]);
    page.keys("end");
    page.write(" teh");
    assert_eq!(page.wrong(0), ["teh"], "the last one is still being typed");
    page.write(" ");
    assert_eq!(page.wrong(0), ["teh", "teh"]);

    page.right_click(0, 1);
    page.keys("enter");
    assert_eq!(page.text(), "the cat teh \nteh");
    page.keys("ctrl-z");
    page.right_click(0, 1);
    page.write("dict");
    page.keys("enter");
    assert_eq!(*pages.learned.borrow(), ["teh"]);
    assert!(page.wrong(0).is_empty());

    // Code and addresses are not prose.
    pages.learned.borrow_mut().clear();
    page.keys("ctrl-a ctrl-e");
    assert!(page.wrong(0).is_empty());
}

#[gpui::test]
fn code_blocks_are_not_checked(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["teh"], cx);
    page.input(|editor, window, cx| {
        editor.set_spelling(true, cx);
        editor.turn_into_kind(&TextKind::code(), window, cx);
    });
    assert!(page.wrong(0).is_empty());
}

#[gpui::test]
fn a_reminder_is_typed_and_changed(cx: &mut TestAppContext) {
    let (mut page, _) = open(&[""], cx);
    page.write("@remind tomorrow 9:30");
    page.keys("enter");
    let expected = |remind| Mention::Date {
        date: date(2026, 12, 27),
        label: "Tomorrow 09:30".into(),
        time: Some(time(9, 30, 0, 0)),
        remind,
    };
    assert_eq!(page.mentions(0), [expected(Some(Remind(0)))]);
    let spot = page.point(0, 0) + point(px(8.), px(0.));
    page.click(spot, 1);
    let events = page.events.borrow().clone();
    let Some(EditorEvent::EditDate(request)) = events.last() else {
        panic!("the date was not asked for");
    };
    assert_eq!((request.at, request.remind), (at(0, 0), Some(Remind(0))));
    page.input(|editor, window, cx| {
        editor.set_date(at(0, 0), date(2026, 12, 28), None, None, window, cx);
    });
    assert!(matches!(
        page.mentions(0)[..],
        [Mention::Date { date: day, time: None, remind: None, .. }] if day == date(2026, 12, 28)
    ));

    // Without a time, only reminders that can still come are offered.
    page.keys("end");
    page.write("@rem");
    page.keys("enter");
    assert!(matches!(
        page.mentions(0)[1],
        Mention::Date { date: day, remind: Some(_), .. } if day == date(2026, 12, 26)
    ));
    page.write("@today 5pm");
    page.keys("enter");
    assert!(matches!(
        page.mentions(0)[2],
        Mention::Date {
            time: Some(_),
            remind: None,
            ..
        }
    ));
}

#[gpui::test]
fn custom_emoji_are_offered_first(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["hi "], cx);
    page.keys("end");
    page.write(":par");
    page.keys("enter");
    assert!(matches!(
        &page.mentions(0)[..],
        [Mention::Emoji { name, .. }] if &**name == "parrot"
    ));
    assert_eq!(page.text(), "hi :parrot:");
    page.write("!");
    page.keys("left backspace");
    assert_eq!(page.text(), "hi !");
}

impl Pages {
    pub(crate) fn unknown_words(&self, text: &str) -> Vec<std::ops::Range<usize>> {
        if self.learned.borrow().iter().any(|word| word == "teh") {
            return Vec::new();
        }
        let found = text.match_indices("teh");
        found.map(|(at, word)| at..at + word.len()).collect()
    }
}
