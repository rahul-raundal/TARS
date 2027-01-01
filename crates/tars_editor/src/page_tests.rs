//! Mentions, tags, pages inside a page, and finding text.

use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

use gpui::{App, ClipboardItem, Modifiers, MouseButton, Task, TestAppContext, point, px};
use jiff::civil::{Date, date};
use tars_core::{
    Block, BlockId, BlockKind, Bookmark, FileHash, Mention, PageId, PageLink, PageRole, Position,
    RichText, Selection, Span, StoredFile, Style, SyncId, Table, Tag, TextKind, plain_text,
};

use crate::{
    EditorEvent, Failure, FoundPage, NewDatabase, NewFile, PageHost,
    tests::{Harness, at},
};

/// A page that was made or added to: its ID, title and text.
type Made = (PageId, String, String);

#[derive(Default)]
pub(crate) struct Pages {
    known: RefCell<Vec<(PageId, Arc<str>)>>,
    made: RefCell<Vec<Made>>,
    /// Files that were opened, by name.
    pub(crate) opened: RefCell<Vec<Arc<str>>>,
    /// How many other pages show every synced block.
    pub(crate) synced: std::cell::Cell<usize>,
    databases: RefCell<Vec<(PageId, NewDatabase)>>,
    pub(crate) learned: RefCell<Vec<String>>,
    /// Where every stored file is.
    pub(crate) file: RefCell<Option<PathBuf>>,
}

impl PageHost for Pages {
    fn today(&self) -> Date {
        date(2026, 12, 26)
    }

    fn find_pages(&self, typed: &str, _: &App) -> Vec<FoundPage> {
        let typed = typed.to_lowercase();
        self.known
            .borrow()
            .iter()
            .filter(|(_, title)| title.to_lowercase().starts_with(&typed))
            .map(|(page, title)| FoundPage {
                page: *page,
                title: title.clone(),
                place: "Notes".into(),
            })
            .collect()
    }

    fn page_titled(&self, title: &str, cx: &App) -> Option<FoundPage> {
        let found = self.find_pages(title, cx);
        found
            .into_iter()
            .find(|found| found.title.eq_ignore_ascii_case(title))
    }

    fn title(&self, page: PageId, _: &App) -> Option<Arc<str>> {
        let known = self.known.borrow();
        let (_, title) = known.iter().find(|(other, _)| *other == page)?;
        Some(title.clone())
    }

    fn lives_here(&self, _: PageId, _: &App) -> bool {
        true
    }

    fn find_tags(&self, typed: &str, _: &App) -> Vec<Tag> {
        ["Work", "world"]
            .into_iter()
            .filter(|tag| tag.to_lowercase().starts_with(&typed.to_lowercase()))
            .map(|tag| tag.parse().unwrap())
            .collect()
    }

    fn create_page(&self, page: PageId, title: &str, blocks: Vec<Block>, _: bool, _: &mut App) {
        self.known.borrow_mut().push((page, title.into()));
        let made = (page, title.to_owned(), plain_text(&blocks));
        self.made.borrow_mut().push(made);
    }

    fn append_blocks(&self, page: PageId, blocks: Vec<Block>, _: &mut App) -> bool {
        let made = (page, String::new(), plain_text(&blocks));
        self.made.borrow_mut().push(made);
        true
    }

    fn is_database(&self, page: PageId, _: &App) -> bool {
        self.databases.borrow().iter().any(|(one, _)| *one == page)
    }

    fn create_database(&self, page: PageId, new: NewDatabase, _: &mut App) {
        self.databases.borrow_mut().push((page, new));
    }

    fn link_to(&self, block: BlockId) -> Option<PageLink> {
        let page = self.known.borrow().first()?.0;
        Some(PageLink {
            page,
            block: Some(block),
        })
    }

    fn synced_elsewhere(&self, _: SyncId, _: &App) -> usize {
        self.synced.get()
    }

    fn find_emoji(&self, typed: &str, _: &App) -> Vec<(Arc<str>, FileHash)> {
        let fits = "parrot".starts_with(typed);
        let parrot = ("parrot".into(), "cd".repeat(32).parse().unwrap());
        fits.then_some(parrot).into_iter().collect()
    }

    fn check_spelling(&self, text: &str, _: &mut App) -> Task<Vec<std::ops::Range<usize>>> {
        Task::ready(self.unknown_words(text))
    }

    fn spelling_suggestions(&self, _: &str, _: &mut App) -> Task<Vec<String>> {
        Task::ready(vec!["the".into(), "ten".into()])
    }

    fn learn_word(&self, word: &str, _: bool, _: &mut App) {
        self.learned.borrow_mut().push(word.into());
    }

    fn file_path(&self, _: &FileHash) -> Option<PathBuf> {
        self.file.borrow().clone()
    }

    fn add_file(&self, file: NewFile, _: &mut App) -> Task<Result<StoredFile, Failure>> {
        let name: Arc<str> = match file {
            NewFile::Path(path) => path.file_name().unwrap().to_string_lossy().into(),
            NewFile::Bytes { name, .. } => name.as_ref().into(),
            NewFile::Web(url) => url.rsplit('/').next().unwrap().into(),
        };
        Task::ready(if name.starts_with("bad") {
            Err("No such file".into())
        } else {
            Ok(StoredFile {
                hash: "ab".repeat(32).parse().unwrap(),
                name,
                size: 2048,
            })
        })
    }

    fn open_file(&self, file: &StoredFile, _: &mut App) {
        self.opened.borrow_mut().push(file.name.clone());
    }

    fn read_web_page(&self, url: &str, _: &mut App) -> Task<Result<Bookmark, Failure>> {
        Task::ready(Ok(Bookmark {
            url: url.into(),
            title: Some("A site".into()),
            ..Bookmark::default()
        }))
    }
}

pub(crate) fn open(lines: &[&str], cx: &mut TestAppContext) -> (Harness, Rc<Pages>) {
    let blocks = lines.iter().map(|line| Block::paragraph(*line)).collect();
    open_blocks(blocks, cx)
}

pub(crate) fn open_blocks(blocks: Vec<Block>, cx: &mut TestAppContext) -> (Harness, Rc<Pages>) {
    let mut page = Harness::with_blocks(blocks, cx);
    let pages = Rc::new(Pages::default());
    for title in ["Plan", "Shopping"] {
        let known = (PageId::new(), title.into());
        pages.known.borrow_mut().push(known);
    }
    let host = pages.clone();
    page.editor
        .update(&mut page.cx, |editor, _| editor.set_host(host));
    (page, pages)
}

impl Harness {
    pub(crate) fn select(&mut self, selection: Selection) {
        self.input(|editor, window, cx| editor.choose_text(selection, window, cx));
    }

    pub(crate) fn mentions(&self, block: usize) -> Vec<Mention> {
        self.block(block).mentions().cloned().collect()
    }

    fn opened(&self) -> Vec<PageLink> {
        self.events
            .borrow()
            .iter()
            .filter_map(|event| match event {
                EditorEvent::OpenPage(link) => Some(*link),
                _ => None,
            })
            .collect()
    }
}

#[gpui::test]
fn brackets_find_a_page_and_mention_it(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&["see "], cx);
    page.keys("end");
    page.write("[[pl");
    page.keys("enter");
    assert_eq!(page.text(), "see Plan ");
    let plan = pages.known.borrow()[0].0;
    assert_eq!(
        page.mentions(0),
        [Mention::Page {
            link: PageLink::page(plan),
            title: "Plan".into()
        }]
    );
    page.write("x");
    assert_eq!(page.text(), "see Plan x");
    page.keys("ctrl-z ctrl-z");
    assert_eq!(page.text(), "see [[pl");
    // Backspace takes a whole mention.
    page.keys("ctrl-y left backspace");
    assert_eq!(page.text(), "see  ");
}

#[gpui::test]
fn closing_brackets_keep_a_title_that_has_no_page(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&[""], cx);
    page.write("[[shopping]] and [[Later]]");
    assert_eq!(page.text(), "Shopping and Later");
    let mentions = page.mentions(0);
    assert!(matches!(mentions[0], Mention::Page { .. }));
    assert!(matches!(mentions[1], Mention::NoPage { .. }));
    assert!(pages.made.borrow().is_empty());

    // A click makes the page and opens it.
    let later = page.block(0).as_str().rfind(tars_core::MENTION).unwrap();
    let spot = page.point(0, later);
    page.cx
        .simulate_click(spot + point(px(4.), px(0.)), Modifiers::default());
    let made = pages.made.borrow()[0].clone();
    assert_eq!((made.1.as_str(), made.2.as_str()), ("Later", ""));
    assert!(matches!(page.mentions(0)[1], Mention::Page { .. }));
    assert_eq!(page.opened(), [PageLink::page(made.0)]);
}

#[gpui::test]
fn arrows_open_the_same_menu_and_can_make_a_page(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&["to"], cx);
    page.keys("end");
    page.write(" >>New idea");
    page.keys("enter");
    assert_eq!(page.text(), "to New idea ");
    assert_eq!(pages.made.borrow()[0].1, "New idea");
}

#[gpui::test]
fn dates_and_pages_can_be_mentioned(cx: &mut TestAppContext) {
    let (mut page, _) = open(&[""], cx);
    page.write("@tomo");
    page.keys("enter");
    assert_eq!(page.text(), "@Tomorrow ");
    assert!(
        matches!(page.mentions(0)[..], [Mention::Date { date: day, .. }] if day == date(2026, 12, 27))
    );
    page.write("@next wed");
    page.keys("enter");
    assert!(
        matches!(page.mentions(0)[1], Mention::Date { date: day, .. } if day == date(2026, 12, 30))
    );
    page.write("@plan");
    page.keys("enter");
    assert!(matches!(page.mentions(0)[2], Mention::Page { .. }));
}

#[gpui::test]
fn an_at_sign_in_ordinary_text_stays(cx: &mut TestAppContext) {
    let (mut page, _) = open(&[""], cx);
    page.write("me@home and @ noon");
    page.keys("enter");
    page.write("@someone else entirely");
    page.keys("enter");
    assert_eq!(page.text(), "me@home and @ noon\n@someone else entirely\n");
}

#[gpui::test]
fn a_hash_and_a_word_become_a_tag(cx: &mut TestAppContext) {
    let (mut page, _) = open(&[""], cx);
    // The known spelling wins.
    page.write("#work, #new-idea #12 a#b");
    page.keys("enter");
    assert_eq!(page.text(), "#Work, #new-idea #12 a#b\n");
    let tags: Vec<_> = page
        .mentions(0)
        .iter()
        .map(|tag| tag.shown().into_owned())
        .collect();
    assert_eq!(tags, ["#Work", "#new-idea"]);
    // Without a space after it, Enter picks the tag from the menu first.
    page.write("#wor");
    page.keys("down enter");
    assert_eq!(page.mentions(1).len(), 1);
    assert_eq!(page.text(), "#Work, #new-idea #12 a#b\n#Work ");
}

#[gpui::test]
fn a_hash_and_a_space_are_still_a_heading(cx: &mut TestAppContext) {
    let (mut page, _) = open(&[""], cx);
    page.write("## Title");
    assert!(matches!(page.kind(0), TextKind::Heading(_)));
    assert_eq!(page.text(), "Title");
}

#[gpui::test]
fn renaming_a_page_changes_its_mentions_but_not_undo(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&[""], cx);
    page.write("[[plan]] and more");
    pages.known.borrow_mut()[0].1 = "A much longer name".into();
    page.editor
        .update(&mut page.cx, |editor, cx| editor.relabel(cx));
    assert_eq!(page.text(), "A much longer name and more");
    page.write("!");
    assert_eq!(page.text(), "A much longer name and more!");
    while page.text() != "" {
        let before = page.text();
        page.keys("ctrl-z");
        assert_ne!(page.text(), before);
    }
}

#[gpui::test]
fn the_cursor_and_mouse_treat_a_mention_as_one_character(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&[""], cx);
    let title: Arc<str> = "a long title that wraps ".repeat(6).into();
    pages.known.borrow_mut()[0].1 = title.clone();
    let mention = Mention::Page {
        link: PageLink::page(pages.known.borrow()[0].0),
        title,
    };
    let mut line = RichText::from("ab");
    line.append(&RichText::mention(mention, &Style::default()));
    line.push("cd", &Style::default());
    let end = line.len();
    page.editor.update(&mut page.cx, |editor, cx| {
        editor.open(
            tars_core::Document::new(vec![Block::paragraph(line), Block::paragraph("z")]),
            cx,
        );
    });
    page.cx.run_until_parked();
    page.select(Selection::cursor(at(0, 0)));
    page.keys("right right right");
    assert_eq!(page.selection().head, at(0, end - 2));
    page.keys("left");
    assert_eq!(page.selection().head, at(0, 2));
    // Every arrow press down gets further, even through a wrapped title.
    page.keys("down down down down down down down");
    assert_eq!(page.selection().head.block, 1);
    for x in [5., 60., 200., 350.] {
        let spot = page.row_point(0, x);
        page.cx
            .simulate_mouse_down(spot, MouseButton::Left, Modifiers::shift());
        page.cx
            .simulate_mouse_up(spot, MouseButton::Left, Modifiers::shift());
        let head = page.selection().head;
        assert!(page.block(0).as_str().is_char_boundary(head.offset));
    }
}

#[gpui::test]
fn a_page_inside_the_page_is_made_and_opened(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&[""], cx);
    page.write("/page");
    page.keys("enter");
    let made = pages.made.borrow()[0].0;
    assert_eq!(page.opened(), [PageLink::page(made)]);
    let role = page
        .editor
        .read_with(&page.cx, |editor, _| match &editor.blocks()[0].kind {
            BlockKind::Page { role, .. } => Some(*role),
            _ => None,
        });
    assert_eq!(role, Some(PageRole::SubPage));
}

#[gpui::test]
fn blocks_become_pages_and_move_to_pages(cx: &mut TestAppContext) {
    let blocks = vec![
        Block::text_block(TextKind::Bullet, "Trip"),
        Block::paragraph("pack").at_depth(1),
        Block::paragraph("rest"),
    ];
    let (mut page, pages) = open_blocks(blocks, cx);
    page.keys("ctrl-shift-9");
    assert_eq!(page.text(), "Trip\nrest");
    let made = pages.made.borrow()[0].clone();
    assert_eq!((made.1.as_str(), made.2.as_str()), ("Trip", "pack"));

    page.select(Selection::cursor(at(1, 0)));
    page.keys("ctrl-/");
    page.write("move to");
    page.keys("enter");
    page.write("shop");
    page.keys("enter");
    let shopping = pages.known.borrow()[1].0;
    assert_eq!(
        pages.made.borrow()[1],
        (shopping, String::new(), "rest".into())
    );
    assert!(!page.text().contains("rest"));
}

#[gpui::test]
fn copied_links_become_mentions(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&["one", "two"], cx);
    page.keys("ctrl-/");
    page.write("copy link");
    page.keys("enter");
    let copied = page.cx.read_from_clipboard().unwrap().text().unwrap();
    let link: PageLink = copied.parse().unwrap();
    assert_eq!(link.page, pages.known.borrow()[0].0);
    assert!(link.block.is_some());
    page.select(Selection::cursor(at(1, 3)));
    page.keys("ctrl-v");
    assert_eq!(page.text(), "one\ntwoPlan ");
    // Over selected text, the text stays and gets the link.
    page.select(Selection {
        anchor: at(0, 0),
        head: at(0, 3),
    });
    page.cx
        .write_to_clipboard(ClipboardItem::new_string(copied));
    page.keys("ctrl-v");
    assert_eq!(page.text(), "one\ntwoPlan ");
    let spot = page.point(0, 1);
    page.cx.simulate_click(spot, Modifiers::default());
    assert_eq!(page.opened(), [link]);
    // With Ctrl it opens in a tab, as in a browser.
    page.cx.simulate_click(spot, Modifiers::control());
    assert_eq!(page.opened(), [link]);
    let in_tab =
        |event: &EditorEvent| matches!(event, EditorEvent::OpenPageInTab(to) if *to == link);
    assert!(page.events.borrow().iter().any(in_tab));
}

#[gpui::test]
fn finding_goes_round_and_opens_toggles(cx: &mut TestAppContext) {
    let blocks = vec![
        Block::paragraph("Cat and cat"),
        Block::text_block(TextKind::Toggle { open: false }, "closed"),
        Block::paragraph("CAT").at_depth(1),
    ];
    let (mut page, _) = open_blocks(blocks, cx);
    let step = |page: &mut Harness, forward| {
        page.editor.update(&mut page.cx, |editor, cx| {
            editor.find_next(forward, cx);
            (editor.found(), editor.selection().head)
        })
    };
    page.editor
        .update(&mut page.cx, |editor, cx| editor.find("cat", cx));
    assert_eq!(page.selection().range(), at(0, 0)..at(0, 3));
    assert_eq!(step(&mut page, true), ((2, 3), at(0, 11)));
    assert_eq!(step(&mut page, true), ((3, 3), at(2, 3)));
    assert_eq!(page.kind(1), TextKind::Toggle { open: true });
    assert_eq!(step(&mut page, true), ((1, 3), at(0, 3)));
    assert_eq!(step(&mut page, false), ((3, 3), at(2, 3)));
    // Matches follow edits.
    page.write("dog");
    let found = page.editor.read_with(&page.cx, |editor, _| editor.found());
    assert_eq!(found, (2, 2));
}

/// Without this, a mention's place in the text and on screen could differ.
#[gpui::test]
fn text_from_outside_cannot_fake_a_mention(cx: &mut TestAppContext) {
    let (mut page, _) = open(&[""], cx);
    let item = ClipboardItem::new_string(format!("a{}b", tars_core::MENTION));
    page.cx.write_to_clipboard(item);
    page.keys("ctrl-v");
    assert_eq!(page.block(0).as_str(), "ab");
    assert_eq!(page.selection().head, Position::new(0, 2));
}

#[gpui::test]
fn a_table_becomes_a_database_with_its_text(cx: &mut TestAppContext) {
    let mut looks = Table::new(2);
    looks.header_row = true;
    let mut blocks = vec![
        Block::paragraph("before"),
        Block::new(BlockKind::Table(looks)),
    ];
    for row in [["Job", "Price"], ["Shed", "12"], ["", ""], ["Pond", ""]] {
        blocks.push(Block::new(BlockKind::Row).at_depth(1));
        blocks
            .extend(row.map(|text| Block::text_block(TextKind::Cell(Span::ONE), text).at_depth(2)));
    }
    blocks.push(Block::paragraph("after"));
    let (mut page, pages) = open_blocks(blocks.clone(), cx);
    let shown = |page: &Harness| {
        page.editor
            .read_with(&page.cx, |editor, _| editor.blocks().to_vec())
    };
    let is_table = |block: &&Block| matches!(block.kind, BlockKind::Table(_));
    let table = blocks.iter().find(is_table).unwrap().id;
    page.cx.update(|window, cx| {
        page.editor
            .update(cx, |editor, cx| editor.table_to_database(table, window, cx));
    });
    let made = pages.databases.borrow();
    let [(database, NewDatabase::Filled { names, lines })] = made.as_slice() else {
        panic!("expected one filled database");
    };
    assert_eq!(names, &["Job", "Price"]);
    assert_eq!(lines, &[["Shed", "12"], ["Pond", ""]]);
    let kinds: Vec<_> = shown(&page).into_iter().map(|block| block.kind).collect();
    let is_shown = |kind: &BlockKind| matches!(kind, BlockKind::Page { page, role: PageRole::Inline, .. } if page == database);
    assert_eq!(kinds.iter().filter(|kind| is_shown(kind)).count(), 1);
    assert!(!kinds.iter().any(|kind| matches!(kind, BlockKind::Table(_))));
    page.keys("ctrl-z");
    assert_eq!(shown(&page), blocks);
}

#[gpui::test]
fn screen_readers_hear_the_text_and_the_cursor(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["Plans", "see ", ""], cx);
    page.select(Selection::cursor(at(1, 4)));
    page.write("[[plan");
    page.keys("enter");
    page.write("now");
    let spoken = |page: &mut Harness| page.input(|editor, _, _| editor.spoken().marked());
    assert_eq!(spoken(&mut page), ["Plans", "see Plan now|", ""]);
    page.keys("home shift-right");
    assert_eq!(spoken(&mut page), ["Plans", "[s|ee Plan now", ""]);
    // Two whole blocks.
    page.keys("escape shift-down");
    assert_eq!(spoken(&mut page), ["Plans", "[see Plan now", "|"]);
}
