//! Drives the editor in a window with simulated keys, mouse and input methods.

use std::{cell::RefCell, rc::Rc};

use gpui::{
    Bounds, ClipboardItem, Entity, EntityInputHandler as _, Modifiers, MouseButton, Pixels, Point,
    TestAppContext, VisualTestContext, hsla, point, px, rems, size,
};
use tars_core::{
    Block, Color, Document, Level, Mark, Position, RichText, Selection, TextKind, Tint,
    from_markdown, plain_text, text_for_other_apps,
};

use crate::{
    CodeColors, Editor, EditorEvent, EditorStyle,
    layout::{BlockLayout, Spot},
};

const WIDTH: f32 = 400.;
const HEIGHT: f32 = 300.;

pub(crate) struct Harness {
    pub(crate) editor: Entity<Editor>,
    pub(crate) events: Rc<RefCell<Vec<EditorEvent>>>,
    pub(crate) cx: VisualTestContext,
}

fn style() -> EditorStyle {
    let color = hsla(0., 0., 0., 1.);
    EditorStyle {
        font: None,
        heading_font: None,
        text_size: rems(1.),
        line_height: 1.5,
        margin: rems(2.),
        max_width: None,
        text: color,
        muted: color,
        link: color,
        selection: color,
        accent: color,
        accent_text: color,
        border: color,
        popover: color,
        hover: color,
        found: color,
        comment: color,
        found_now: color,
        code_text: color,
        code_background: color,
        code_font: "Consolas".into(),
        text_tints: [color; 9],
        background_tints: [color; 9],
        code_colors: CodeColors {
            comment: color,
            text: color,
            number: color,
            keyword: color,
            function: color,
            kind: color,
            name: color,
            added: color,
            removed: color,
        },
        danger: color,
        synced: color,
        is_dark: false,
    }
}

pub(crate) fn at(block: usize, offset: usize) -> Position {
    Position::new(block, offset)
}

impl Harness {
    pub(crate) fn new(lines: &[&str], cx: &mut TestAppContext) -> Self {
        let blocks = lines.iter().map(|line| Block::paragraph(*line)).collect();
        Self::with_blocks(blocks, cx)
    }

    /// Opens a page written as Markdown, with 4 spaces for each level.
    pub(crate) fn page(markdown: &str, cx: &mut TestAppContext) -> Self {
        Self::with_blocks(from_markdown(markdown).unwrap(), cx)
    }

    pub(crate) fn with_blocks(blocks: Vec<Block>, cx: &mut TestAppContext) -> Self {
        cx.update(crate::init);
        let window = cx.open_window(size(px(WIDTH), px(HEIGHT)), |window, cx| {
            Editor::new(style(), "Start writing", window, cx)
        });
        let editor = window.root(cx).unwrap();
        let events = Rc::new(RefCell::new(Vec::new()));
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            let events = events.clone();
            cx.subscribe(&editor, move |_, event, _| {
                events.borrow_mut().push(event.clone());
            })
            .detach();
            editor.update(cx, |editor, cx| {
                editor.open(Document::new(blocks), cx);
                editor.focus(window, cx);
            });
        });
        cx.run_until_parked();
        Self { editor, events, cx }
    }

    pub(crate) fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
    }

    pub(crate) fn write(&mut self, text: &str) {
        self.cx.simulate_input(text);
    }

    pub(crate) fn text(&self) -> String {
        self.editor
            .read_with(&self.cx, |editor, _| plain_text(editor.blocks()))
    }

    /// The page as Markdown, which shows kinds and nesting.
    pub(crate) fn markdown(&self) -> String {
        self.editor
            .read_with(&self.cx, |editor, _| text_for_other_apps(editor.blocks()))
    }

    pub(crate) fn kind(&self, block: usize) -> TextKind {
        self.editor
            .read_with(&self.cx, |editor, _| {
                editor.blocks()[block].text_kind().cloned()
            })
            .unwrap()
    }

    pub(crate) fn tint(&self, block: usize) -> Option<Tint> {
        self.editor
            .read_with(&self.cx, |editor, _| editor.blocks()[block].tint)
    }

    /// The rows that are selected as whole blocks.
    pub(crate) fn chosen(&self) -> Vec<usize> {
        self.editor
            .read_with(&self.cx, |editor, _| editor.chosen_rows())
    }

    /// A place in a row, from its left edge.
    pub(crate) fn row_point(&self, row: usize, x: f32) -> Point<Pixels> {
        let bounds = self
            .editor
            .read_with(&self.cx, |editor, _| editor.row_bounds(row))
            .expect("the row is on screen");
        point(bounds.left() + px(x), bounds.center().y)
    }

    pub(crate) fn block(&self, block: usize) -> RichText {
        self.editor
            .read_with(&self.cx, |editor, _| editor.blocks()[block].text().cloned())
            .unwrap()
    }

    pub(crate) fn selection(&self) -> Selection {
        self.editor
            .read_with(&self.cx, |editor, _| editor.selection())
    }

    pub(crate) fn head(&self) -> Position {
        self.selection().head
    }

    pub(crate) fn layout<R>(&mut self, block: usize, read: impl FnOnce(&BlockLayout) -> R) -> R {
        let editor = self.editor.clone();
        self.cx
            .update(|window, cx| read(&editor.read(cx).shape(block, window).unwrap()))
    }

    /// The middle of the line at a place in the text, just after its left edge.
    pub(crate) fn point(&mut self, block: usize, offset: usize) -> Point<Pixels> {
        let origin = self
            .editor
            .read_with(&self.cx, |editor, _| editor.painted_origin(block))
            .expect("the block is on screen");
        let spot = Spot {
            offset,
            at_row_end: false,
        };
        self.layout(block, |layout| {
            origin + layout.point_of(spot) + point(px(1.), layout.line_height() / 2.)
        })
    }

    pub(crate) fn drag(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        let none = Modifiers::default();
        let button = MouseButton::Left;
        self.cx.simulate_mouse_down(from, button, none);
        self.cx.simulate_mouse_move(to, button, none);
        self.cx.simulate_mouse_up(to, button, none);
    }

    pub(crate) fn click(&mut self, at: Point<Pixels>, click_count: usize) {
        self.cx.simulate_event(gpui::MouseDownEvent {
            button: MouseButton::Left,
            position: at,
            modifiers: Modifiers::default(),
            click_count,
            first_mouse: false,
        });
        self.cx
            .simulate_mouse_up(at, MouseButton::Left, Modifiers::default());
    }

    pub(crate) fn input<R>(
        &mut self,
        act: impl FnOnce(&mut Editor, &mut gpui::Window, &mut gpui::Context<Editor>) -> R,
    ) -> R {
        let editor = self.editor.clone();
        let result = self
            .cx
            .update(|window, cx| editor.update(cx, |editor, cx| act(editor, window, cx)));
        self.cx.run_until_parked();
        result
    }

    /// What Windows sends while a word is being composed.
    pub(crate) fn compose(&mut self, text: &str) {
        let end = text.encode_utf16().count();
        self.input(|editor, window, cx| {
            editor.replace_and_mark_text_in_range(None, text, Some(end..end), window, cx);
        });
    }

    pub(crate) fn commit(&mut self, text: &str) {
        self.input(|editor, window, cx| {
            editor.replace_text_in_range(None, text, window, cx);
        });
    }
}

#[gpui::test]
fn typing_enter_and_line_breaks(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&[], cx);
    editor.write("one two");
    editor.keys("ctrl-left enter");
    assert_eq!(editor.text(), "one \ntwo");
    editor.keys("end shift-enter");
    editor.write("x");
    assert_eq!(editor.block(1).as_str(), "two\nx");
    editor.keys("home up home backspace");
    assert_eq!(editor.text(), "one two\nx");
    assert_eq!(editor.head(), at(0, 4));
}

#[gpui::test]
fn undo_and_redo_restore_the_cursor(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["start"], cx);
    editor.keys("end");
    editor.write(" one");
    editor.keys("home shift-right ctrl-b");
    assert!(editor.block(0).runs().count() == 2);
    editor.keys("ctrl-z");
    assert_eq!(editor.block(0), "start one".into());
    assert_eq!(editor.selection().range(), at(0, 0)..at(0, 1));
    editor.keys("ctrl-z ctrl-z ctrl-z ctrl-z");
    assert_eq!(editor.text(), "start");
    assert_eq!(editor.head(), at(0, 5));
    editor.keys("ctrl-y ctrl-shift-z ctrl-y");
    assert_eq!(editor.text(), "start one");
    assert_eq!(editor.block(0).runs().count(), 2);
}

#[gpui::test]
fn selecting_and_deleting_across_blocks(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one", "two", "three"], cx);
    editor.keys("right shift-down shift-down");
    assert_eq!(editor.selection().range(), at(0, 1)..at(2, 1));
    editor.write("X");
    assert_eq!(editor.text(), "oXhree");
    editor.keys("ctrl-z ctrl-a ctrl-a delete");
    assert_eq!(editor.text(), "");
    editor.keys("ctrl-z");
    assert_eq!(editor.text(), "one\ntwo\nthree");
}

#[gpui::test]
fn marks_apply_to_the_selection_and_to_new_text(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one", "two"], cx);
    editor.keys("ctrl-a ctrl-a ctrl-b ctrl-i ctrl-u ctrl-shift-s ctrl-e");
    for block in [0, 1] {
        let text = editor.block(block);
        let (_, style) = text.runs().next().unwrap();
        assert!(Mark::ALL.iter().all(|mark| style.marks.has(*mark)));
    }
    editor.keys("ctrl-b ctrl-i ctrl-u ctrl-shift-s ctrl-e");
    assert_eq!(editor.block(0), "one".into());

    editor.keys("escape ctrl-end ctrl-b");
    editor.write("ab");
    editor.keys("ctrl-b");
    editor.write("c");
    let text = editor.block(1);
    let bold: Vec<_> = text
        .runs()
        .map(|(range, style)| (range, style.marks.has(Mark::Bold)))
        .collect();
    assert_eq!(bold, [(0..3, false), (3..5, true), (5..6, false)]);
}

#[gpui::test]
fn formatting_survives_copy_and_paste(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one two", "three"], cx);
    editor.keys("ctrl-shift-right ctrl-b ctrl-a ctrl-a ctrl-c ctrl-end enter enter ctrl-v");
    assert_eq!(editor.text(), "one two\nthree\none two\nthree");
    assert_eq!(editor.block(2), editor.block(0));
    let copied = editor.cx.read_from_clipboard().unwrap();
    assert_eq!(copied.text().as_deref(), Some("one two\nthree"));

    editor.keys("ctrl-home ctrl-shift-end ctrl-shift-v");
    assert_eq!(editor.text(), "one two\nthree");
    editor.keys("ctrl-a ctrl-a ctrl-x");
    assert_eq!(editor.text(), "");
}

#[gpui::test]
fn text_from_other_apps_becomes_blocks(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["[]"], cx);
    editor.keys("right");
    let text = "a\r\nb\tc\0\r\n";
    editor
        .cx
        .write_to_clipboard(ClipboardItem::new_string(text.into()));
    editor.keys("ctrl-v");
    assert_eq!(editor.text(), "[a\nb\tc\n]");
}

#[gpui::test]
fn an_address_pasted_over_text_makes_a_link_that_opens(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["see here now"], cx);
    let from = editor.point(0, 4);
    let to = editor.point(0, 8);
    editor.drag(from, to);
    editor
        .cx
        .write_to_clipboard(ClipboardItem::new_string("https://example.com/a".into()));
    editor.keys("ctrl-v");
    assert_eq!(editor.text(), "see here now");
    assert_eq!(editor.block(0).link_at(5).unwrap().0, 4..8);

    // Dragging over the link selects it and does not open it.
    editor.drag(from, to);
    assert_eq!(editor.cx.opened_url(), None);
    let plain = editor.point(0, 1);
    editor.click(plain, 1);
    assert_eq!(editor.cx.opened_url(), None);
    let link = editor.point(0, 6);
    editor.click(link, 1);
    assert_eq!(
        editor.cx.opened_url().as_deref(),
        Some("https://example.com/a")
    );
}

#[gpui::test]
fn the_link_shortcut_asks_for_an_address(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one two"], cx);
    editor.keys("ctrl-k");
    assert_eq!(*editor.events.borrow(), []);
    editor.keys("ctrl-shift-right ctrl-k");
    let request = match editor.events.borrow().last() {
        Some(EditorEvent::EditLink(request)) => request.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(request.range, at(0, 0)..at(0, 4));
    assert_eq!(request.current, None);
    assert!(request.bounds.size.width > px(10.) && request.bounds.size.width < px(WIDTH));

    let set = |editor: &mut Harness, link: Option<&str>| {
        editor.input(|editor, window, cx| editor.set_link(&request.range, link, window, cx))
    };
    assert!(!set(&mut editor, Some("file:///C:/x.exe")));
    assert_eq!(editor.block(0).link_at(0), None);
    assert!(set(&mut editor, Some("example.com")));
    // With the cursor inside or right after a link, the shortcut edits it.
    editor.keys("home right right right right ctrl-k");
    let current = match editor.events.borrow().last() {
        Some(EditorEvent::EditLink(request)) => request.current.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(current.as_deref(), Some("https://example.com"));
    assert!(set(&mut editor, None));
    assert_eq!(editor.block(0), "one two".into());
}

#[gpui::test]
fn the_mouse_selects_text_words_and_blocks(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one two", "three"], cx);
    let from = editor.point(0, 2);
    let to = editor.point(1, 3);
    editor.drag(from, to);
    assert_eq!(editor.selection().range(), at(0, 2)..at(1, 3));
    editor.drag(to, from);
    assert_eq!(editor.selection().anchor, at(1, 3));
    assert_eq!(editor.selection().head, at(0, 2));

    let word = editor.point(0, 5);
    editor.click(word, 2);
    assert_eq!(editor.selection().range(), at(0, 4)..at(0, 7));
    editor.click(word, 3);
    assert_eq!(editor.selection().range(), at(0, 0)..at(0, 7));

    editor
        .cx
        .simulate_click(point(px(200.), px(HEIGHT - 5.)), Modifiers::default());
    assert_eq!(editor.selection(), Selection::cursor(at(1, 5)));
    let start = editor.point(1, 1);
    editor.cx.simulate_click(start, Modifiers::shift());
    assert_eq!(editor.selection().range(), at(1, 1)..at(1, 5));
    // In another block it selects whole blocks.
    let start = editor.point(0, 0);
    editor.cx.simulate_click(start, Modifiers::shift());
    assert_eq!(editor.chosen(), [0, 1]);
}

#[gpui::test]
fn the_cursor_follows_rows_of_a_wrapped_line(cx: &mut TestAppContext) {
    let long = "word ".repeat(40);
    let mut editor = Harness::new(&[&long, "x"], cx);
    let (rows, first, second) = editor.layout(0, |layout| {
        (layout.row_count(), layout.row_range(0), layout.row_range(1))
    });
    assert!(rows > 2);

    editor.keys("end");
    assert_eq!(editor.head(), at(0, first.end));
    // The end of row one is the start of row two, but Home stays on row one.
    editor.keys("home");
    assert_eq!(editor.head(), at(0, 0));
    editor.keys("down");
    assert_eq!(editor.head(), at(0, second.start));
    editor.keys("end home");
    assert_eq!(editor.head(), at(0, second.start));

    // Going past a short line keeps the column.
    editor.keys("ctrl-end up");
    let column = editor.head().offset;
    let mut presses = String::from("home ");
    presses.push_str(&"right ".repeat(3));
    editor.keys(&presses);
    let wanted = editor.head();
    assert_ne!(wanted.offset, column);
    editor.keys("down");
    assert_eq!(editor.head(), at(1, 1));
    editor.keys("up");
    assert_eq!(editor.head(), wanted);
}

#[gpui::test]
fn up_from_the_first_line_leaves_the_page(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one", "two"], cx);
    editor.keys("down up");
    assert_eq!(*editor.events.borrow(), []);
    editor.keys("up");
    assert_eq!(*editor.events.borrow(), [EditorEvent::LeftTop]);
}

#[gpui::test]
fn composing_a_word_is_one_undo_step(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["ab"], cx);
    editor.keys("right");
    editor.compose("に");
    editor.compose("にほん");
    assert_eq!(editor.text(), "aにほんb");
    let marked = editor.input(|editor, window, cx| editor.marked_text_range(window, cx));
    assert_eq!(marked, Some(1..4));
    editor.compose("日本");
    editor.commit("日本");
    assert_eq!(editor.text(), "a日本b");
    let marked = editor.input(|editor, window, cx| editor.marked_text_range(window, cx));
    assert_eq!(marked, None);
    editor.write("c");
    editor.keys("ctrl-z");
    assert_eq!(editor.text(), "a日本b");
    editor.keys("ctrl-z");
    assert_eq!(editor.text(), "ab");
}

#[gpui::test]
fn hindi_and_accents_arrive_whole(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&[], cx);
    editor.compose("n");
    editor.compose("नम");
    editor.compose("नमस्ते");
    editor.commit("नमस्ते");
    editor.commit(" é🙂");
    assert_eq!(editor.text(), "नमस्ते é🙂");
    editor.keys("backspace backspace backspace backspace");
    assert_eq!(editor.text(), "नमस्त");
}

#[gpui::test]
fn a_cancelled_word_leaves_nothing_to_undo(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["ab"], cx);
    editor.compose("に");
    editor.compose("");
    editor.commit("");
    assert_eq!(editor.text(), "ab");
    editor.editor.read_with(&editor.cx, |editor, _| {
        assert!(!editor.document().has_history())
    });
}

#[gpui::test]
fn an_empty_message_from_an_input_method_keeps_the_selection(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["keep me"], cx);
    editor.keys("ctrl-a");
    editor.commit("");
    editor.compose("");
    assert_eq!(editor.text(), "keep me");
    editor.compose("x");
    editor.commit("x");
    assert_eq!(editor.text(), "x");
}

#[gpui::test]
fn the_candidate_window_goes_beside_the_cursor(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one", "two 🙂 three"], cx);
    editor.keys("down");
    editor.compose("に");
    let bounds = editor
        .input(|editor, window, cx| {
            let selected = editor.selected_text_range(false, window, cx)?;
            assert_eq!(selected.range, 1..1);
            editor.bounds_for_range(selected.range, Bounds::default(), window, cx)
        })
        .unwrap();
    let cursor = editor.point(1, "に".len());
    assert!(bounds.top() < cursor.y && cursor.y < bounds.bottom());
    assert!((bounds.left() - cursor.x).abs() <= px(1.));
}

#[gpui::test]
fn only_blocks_near_the_window_are_drawn_and_the_cursor_stays_in_view(cx: &mut TestAppContext) {
    let lines = vec!["line"; 5_000];
    let mut editor = Harness::new(&lines, cx);
    let drawn = |editor: &Harness| {
        editor
            .editor
            .read_with(&editor.cx, |editor, _| editor.painted_blocks())
    };
    assert!(drawn(&editor).end < 60, "{:?}", drawn(&editor));
    editor.keys("ctrl-end");
    assert!(drawn(&editor).contains(&4_999));
    editor.keys("enter");
    editor.write("typed");
    assert!(drawn(&editor).contains(&5_000));

    // Typing works, and shows the cursor again, after scrolling away from it.
    editor.input(|editor, _, cx| {
        editor.list_state().scroll_to(gpui::ListOffset::default());
        cx.notify();
    });
    assert!(drawn(&editor).start == 0);
    editor.write("!");
    assert_eq!(editor.block(5_000), "typed!".into());
    assert!(drawn(&editor).contains(&5_000));
}

#[gpui::test]
fn dragging_past_the_edge_scrolls(cx: &mut TestAppContext) {
    let lines = vec!["line"; 200];
    let mut editor = Harness::new(&lines, cx);
    let start = editor.point(0, 1);
    let below = point(px(50.), px(HEIGHT + 100.));
    let none = Modifiers::default();
    editor
        .cx
        .simulate_mouse_down(start, MouseButton::Left, none);
    editor
        .cx
        .simulate_mouse_move(below, MouseButton::Left, none);
    let before = editor.head().block;
    for _ in 0..40 {
        editor
            .cx
            .executor()
            .advance_clock(std::time::Duration::from_millis(16));
        editor.cx.run_until_parked();
    }
    assert!(editor.head().block > before + 10, "{:?}", editor.head());
    editor.cx.simulate_mouse_up(below, MouseButton::Left, none);
    let after = editor.head();
    editor
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(1));
    editor.cx.run_until_parked();
    assert_eq!(editor.head(), after);
}

#[gpui::test]
fn a_read_only_page_can_be_copied_but_not_changed(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["text"], cx);
    editor.input(|editor, _, cx| editor.set_read_only(true, cx));
    editor.keys("ctrl-a ctrl-c ctrl-x ctrl-b delete enter ctrl-v ctrl-z");
    editor.write("x");
    editor.compose("に");
    assert_eq!(editor.block(0), "text".into());
    let copied = editor.cx.read_from_clipboard().unwrap();
    assert_eq!(copied.text().as_deref(), Some("text"));
    assert_eq!(*editor.events.borrow(), []);
}

#[gpui::test]
fn markdown_turns_into_blocks_while_typing(cx: &mut TestAppContext) {
    for (typed, page) in [
        ("* a", "- a"),
        ("- a", "- a"),
        ("+ a", "- a"),
        ("1. a", "1. a"),
        ("[]a", "- [ ] a"),
        ("# a", "# a"),
        ("## a", "## a"),
        ("### a", "### a"),
        ("\" a", "> a"),
        ("---a", "---\na"),
    ] {
        let mut editor = Harness::new(&[""], cx);
        editor.write(typed);
        assert_eq!(editor.markdown(), page, "{typed}");
    }
    let mut editor = Harness::new(&[""], cx);
    editor.write("> a");
    assert_eq!(editor.kind(0), TextKind::Toggle { open: true });
    // Undo gives the typed characters back.
    editor.keys("ctrl-z ctrl-z");
    assert_eq!(editor.markdown(), "> ");
    assert_eq!(editor.kind(0), TextKind::Paragraph);
}

#[gpui::test]
fn markdown_marks_end_where_they_were_closed(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&[""], cx);
    editor.write("**one** two *three* `four` ~five~!");
    assert_eq!(editor.text(), "one two three four five!");
    let text = editor.block(0);
    let marked: Vec<_> = text
        .runs()
        .filter_map(|(range, style)| Some((&text.as_str()[range], style.marks.iter().next()?)))
        .collect();
    assert_eq!(
        marked,
        [
            ("one", Mark::Bold),
            ("three", Mark::Italic),
            ("four", Mark::Code),
            ("five", Mark::Strikethrough),
        ]
    );
    // Code is left alone.
    let mut editor = Harness::new(&[""], cx);
    editor.keys("ctrl-e");
    editor.write("a **b** /x");
    assert_eq!(editor.text(), "a **b** /x");
}

#[gpui::test]
fn lists_continue_nest_and_end(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&[""], cx);
    editor.write("- one");
    editor.keys("enter tab");
    editor.write("two");
    editor.keys("enter shift-tab");
    editor.write("three");
    assert_eq!(editor.markdown(), "- one\n    - two\n- three");
    editor.keys("enter enter");
    editor.write("end");
    assert_eq!(editor.markdown(), "- one\n    - two\n- three\nend");
    editor.keys("home backspace");
    assert_eq!(editor.markdown(), "- one\n    - two\n- threeend");
    editor.keys("home backspace");
    assert_eq!(editor.markdown(), "- one\n    - two\nthreeend");
}

#[gpui::test]
fn the_slash_menu_makes_blocks_with_the_keyboard(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["", "text"], cx);
    editor.write("/h2");
    editor.keys("enter");
    editor.write("title");
    assert_eq!(editor.markdown(), "## title\ntext");
    editor.keys("ctrl-end");
    editor.write(" /todo");
    editor.keys("enter");
    editor.write("task");
    assert_eq!(editor.markdown(), "## title\ntext \n- [ ] task");
    editor.write(" /red");
    editor.keys("enter");
    assert_eq!(editor.tint(2), Some(Tint::Text(Color::Red)));
    assert_eq!(editor.block(2).as_str(), "task ");
    editor.write("/turn into quote");
    editor.keys("enter");
    assert_eq!(editor.kind(2), TextKind::Quote);
    // The arrow keys move in the menu, and the first item is plain text.
    editor.keys("enter");
    editor.write("/");
    editor.keys("down down enter");
    assert_eq!(editor.kind(3), TextKind::Heading(Level::Two));
}

#[gpui::test]
fn a_slash_is_only_a_command_when_something_fits(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&[""], cx);
    editor.write("and/or");
    editor.keys("enter");
    editor.write("/zzz");
    editor.keys("enter");
    editor.write("/h1");
    editor.keys("escape enter");
    assert_eq!(editor.text(), "and/or\n/zzz\n/h1\n");
    assert!(editor.chosen().is_empty());
    // Deleting the slash closes the menu.
    editor.write("/");
    editor.keys("backspace enter");
    assert_eq!(editor.text(), "and/or\n/zzz\n/h1\n\n");
}

#[gpui::test]
fn emoji_can_be_found_by_name(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&[""], cx);
    editor.write("go :rocket");
    editor.keys("enter");
    editor.write(" at 10:30: x");
    editor.keys("enter");
    assert_eq!(editor.text(), "go 🚀 at 10:30: x\n");
    editor.write("/emoji");
    editor.keys("enter");
    editor.write("tada");
    editor.keys("enter");
    assert_eq!(editor.text(), "go 🚀 at 10:30: x\n🎉");
    editor.write("/callout");
    editor.keys("enter");
    editor.write("note");
    editor.keys("ctrl-/");
    editor.write("icon");
    editor.keys("enter");
    editor.write("rocket");
    editor.keys("enter");
    let icon = "🚀".into();
    assert_eq!(editor.kind(2), TextKind::Callout { icon });
    assert_eq!(editor.block(2).as_str(), "note");
}

#[gpui::test]
fn shortcuts_change_the_kind_of_block(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["text"], cx);
    for (keys, kind) in [
        ("ctrl-shift-1", TextKind::Heading(Level::One)),
        ("ctrl-shift-2", TextKind::Heading(Level::Two)),
        ("ctrl-shift-3", TextKind::Heading(Level::Three)),
        ("ctrl-shift-4", TextKind::ToDo { checked: false }),
        ("ctrl-shift-5", TextKind::Bullet),
        ("ctrl-shift-6", TextKind::Number),
        ("ctrl-shift-7", TextKind::Toggle { open: true }),
        ("ctrl-shift-0", TextKind::Paragraph),
    ] {
        editor.keys(keys);
        assert_eq!(editor.kind(0), kind);
    }
}

#[gpui::test]
fn whole_blocks_are_selected_with_the_keyboard(cx: &mut TestAppContext) {
    let mut editor = Harness::page("a\n\n- b\n    - c\n\n---\n\nd", cx);
    editor.keys("escape");
    assert_eq!(editor.chosen(), [0]);
    editor.write("ignored");
    editor.keys("down shift-down shift-down");
    assert_eq!(editor.chosen(), [1, 2, 3]);
    editor.keys("shift-up up");
    assert_eq!(editor.chosen(), [1, 2]);
    // The first one holds the second, so both are selected and both move.
    editor.keys("ctrl-shift-down");
    assert_eq!(editor.markdown(), "a\n---\n- b\n    - c\nd");
    editor.keys("ctrl-d");
    assert_eq!(editor.markdown(), "a\n---\n- b\n    - c\n- b\n    - c\nd");
    assert_eq!(editor.chosen(), [4, 5]);
    editor.keys("delete");
    assert_eq!(editor.markdown(), "a\n---\n- b\n    - c\nd");
    assert!(editor.chosen().is_empty());

    editor.keys("ctrl-home ctrl-a");
    assert_eq!(editor.selection().range(), at(0, 0)..at(0, 1));
    editor.keys("ctrl-a");
    assert_eq!(editor.chosen(), [0, 1, 2, 3, 4]);
    editor.keys("ctrl-shift-5 enter");
    assert_eq!(editor.markdown(), "- a\n---\n- b\n    - c\n- d");
    editor.write("!");
    assert_eq!(editor.block(4).as_str(), "d!");
}

#[gpui::test]
fn colours_apply_to_blocks_or_text_and_repeat(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["one two", "three"], cx);
    editor.keys("escape shift-down ctrl-/");
    editor.write("blue back");
    editor.keys("enter");
    let blue = Some(Tint::Background(Color::Blue));
    assert_eq!([editor.tint(0), editor.tint(1)], [blue, blue]);
    editor.keys("escape ctrl-home ctrl-shift-right ctrl-shift-h");
    let text = editor.block(0);
    let tints: Vec<_> = text
        .runs()
        .map(|(range, style)| (range, style.tint))
        .collect();
    assert_eq!(tints, [(0..4, blue), (4..7, None)]);
}

#[gpui::test]
fn ticking_and_folding_with_the_keyboard(cx: &mut TestAppContext) {
    let mut editor = Harness::page("- [ ] a\n- [ ] b", cx);
    editor.input(|editor, _, _| editor.set_sort_checked(true));
    editor.keys("ctrl-enter");
    assert_eq!(editor.markdown(), "- [ ] b\n- [x] a");
    // The cursor went with the item.
    editor.write("!");
    assert_eq!(editor.markdown(), "- [ ] b\n- [x] !a");

    let mut editor = Harness::new(&[""], cx);
    editor.write("> top");
    editor.keys("enter");
    editor.write("inside");
    editor.keys("up");
    let edits = editor.events.borrow().len();
    editor.keys("ctrl-enter");
    assert_eq!(editor.kind(0), TextKind::Toggle { open: false });
    assert_eq!(editor.events.borrow()[edits..], [EditorEvent::Folded]);
    // There is nothing below to go to, so the cursor stays on the toggle.
    editor.keys("down");
    assert_eq!(editor.head(), at(0, 3));
    editor.keys("ctrl-alt-t down");
    assert_eq!(editor.kind(0), TextKind::Toggle { open: true });
    assert_eq!(editor.head().block, 1);
    // Folding takes the cursor out of what it hides.
    editor.keys("ctrl-alt-t");
    assert_eq!(editor.head(), at(0, 3));
}

#[gpui::test]
fn the_mouse_ticks_folds_and_selects_from_the_margin(cx: &mut TestAppContext) {
    let mut editor = Harness::page("- [ ] a\n- [ ] b\n\n---\n\nc", cx);
    // The checkbox is right after the 32 pixel margin.
    let check = editor.row_point(0, 38.);
    editor.click(check, 1);
    assert_eq!(editor.kind(0), TextKind::ToDo { checked: true });
    let from = editor.row_point(0, 10.);
    let to = editor.row_point(2, 60.);
    editor.drag(from, to);
    assert_eq!(editor.chosen(), [0, 1, 2]);
    let toggled = editor.row_point(1, 60.);
    let both = Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::default()
    };
    editor.cx.simulate_click(toggled, both);
    assert_eq!(editor.chosen(), [0, 2]);
    let divider = editor.row_point(2, 60.);
    editor.click(divider, 1);
    assert_eq!(editor.chosen(), [2]);
    let text = editor.point(3, 0);
    editor.click(text, 1);
    assert!(editor.chosen().is_empty());
}

#[gpui::test]
fn blocks_are_dragged_by_their_handle(cx: &mut TestAppContext) {
    let mut editor = Harness::page("- a\n    - b\n- c\n- d", cx);
    let handle = |editor: &mut Harness, row| {
        let near = editor.row_point(row, 60.);
        editor
            .cx
            .simulate_mouse_move(near, None, Modifiers::default());
        editor.row_point(row, 18.)
    };
    // Below the last row, at the left: the item takes its child along.
    let from = handle(&mut editor, 0);
    let to = editor.row_point(3, 34.) + point(px(0.), px(8.));
    editor.drag(from, to);
    assert_eq!(editor.markdown(), "- c\n- d\n- a\n    - b");
    // Further right means inside the row above.
    let from = handle(&mut editor, 1);
    let to = editor.row_point(0, 70.) + point(px(0.), px(8.));
    editor.drag(from, to);
    assert_eq!(editor.markdown(), "- c\n    - d\n- a\n    - b");
    // With Alt it copies.
    let from = handle(&mut editor, 0);
    let to = editor.row_point(2, 34.) + point(px(0.), px(-8.));
    let button = MouseButton::Left;
    editor
        .cx
        .simulate_mouse_down(from, button, Modifiers::default());
    editor.cx.simulate_mouse_move(to, button, Modifiers::alt());
    editor.cx.simulate_mouse_up(to, button, Modifiers::alt());
    assert_eq!(
        editor.markdown(),
        "- c\n    - d\n- c\n    - d\n- a\n    - b"
    );
    // A click opens the action menu instead.
    let at = handle(&mut editor, 0);
    editor.click(at, 1);
    editor.write("delete");
    editor.keys("enter");
    assert_eq!(editor.markdown(), "- c\n    - d\n- a\n    - b");
}

#[gpui::test]
fn the_plus_button_adds_a_block(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["a", "b"], cx);
    let near = editor.row_point(0, 60.);
    editor
        .cx
        .simulate_mouse_move(near, None, Modifiers::default());
    let plus = editor.row_point(0, 0.);
    editor.click(plus, 1);
    editor.write("quote");
    editor.keys("enter");
    editor.write("said");
    assert_eq!(editor.markdown(), "a\n> said\nb");
}

#[gpui::test]
fn markdown_and_web_pages_paste_as_blocks(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&["x"], cx);
    let copy = |editor: &mut Harness, text: &str| {
        editor
            .cx
            .write_to_clipboard(ClipboardItem::new_string(text.into()));
    };
    copy(&mut editor, "# Title\n\n- one\n    - two");
    editor.keys("end enter ctrl-v");
    assert_eq!(editor.markdown(), "x\n# Title\n- one\n    - two");
    // Copying inside Tars keeps kinds and nesting too.
    editor.keys("escape up shift-up ctrl-c up ctrl-v");
    assert_eq!(
        editor.markdown(),
        "x\n# Title\n- one\n    - two\n# Title\n- one\n    - two"
    );

    let html = "<h2>Web</h2><p>a <b>b</b></p>";
    editor
        .cx
        .update(|_, cx| crate::set_html_reader(cx, move || Some(html.into())));
    copy(&mut editor, "Web a b");
    editor.keys("ctrl-a delete ctrl-v");
    assert_eq!(editor.markdown(), "## Web\na b");
}

#[gpui::test]
fn the_text_is_where_it_is_expected_off_screen_too(cx: &mut TestAppContext) {
    let long = "word ".repeat(13);
    let page = format!("- {long}\n    1. {long}\n        > {long}\n\n# {long}");
    let mut editor = Harness::page(&page, cx);
    for block in 0..4 {
        let (drawn, height) = editor.editor.read_with(&editor.cx, |editor, _| {
            let layout = editor.painted_layout(block).unwrap();
            (layout.row_count(), layout.size().height)
        });
        let shaped = editor.layout(block, |layout| (layout.row_count(), layout.size().height));
        assert_eq!((drawn, height), shaped, "block {block}");
    }
}

#[gpui::test]
fn toggle_headings_hold_and_hide_blocks(cx: &mut TestAppContext) {
    let mut editor = Harness::new(&[""], cx);
    editor.write("/toggle heading 2");
    editor.keys("enter");
    editor.write("top");
    editor.keys("enter");
    editor.write("inside");
    let kind = |open| TextKind::ToggleHeading {
        level: Level::Two,
        open,
    };
    assert_eq!(editor.kind(0), kind(true));
    assert_eq!(editor.text(), "top\ninside");
    editor.keys("up ctrl-enter");
    assert_eq!(editor.kind(0), kind(false));
    assert!(editor.editor.read_with(&editor.cx, |editor, _| {
        editor.blocks()[1].depth == 1 && editor.row_bounds(1).is_none()
    }));
}
