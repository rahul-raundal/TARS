//! Tables, columns, synced blocks, code, equations, files and web pages.

use std::path::PathBuf;

use gpui::{ClipboardItem, ExternalPaths, Modifiers, MouseButton, TestAppContext, point, px};
use tars_core::{
    Block, BlockId, BlockKind, CodeView, Media, Mention, Selection, Span, StoredFile, SyncId,
    SyncRole, Table, TextKind,
};

use crate::{
    Ask, EditorEvent, Question,
    page_tests::{open, open_blocks},
    tests::{Harness, at},
};

/// A short name for the kind of each block, indented by its depth.
fn outline(page: &Harness) -> Vec<String> {
    page.editor.read_with(&page.cx, |editor, _| {
        editor
            .blocks()
            .iter()
            .map(|block| {
                let name = match &block.kind {
                    BlockKind::Text { text, .. } => text.as_str().to_owned(),
                    BlockKind::Columns => "columns".into(),
                    BlockKind::Column { .. } => "column".into(),
                    BlockKind::Table(_) => "table".into(),
                    BlockKind::Row => "row".into(),
                    BlockKind::Synced { role, .. } => match role {
                        SyncRole::Original => "original".into(),
                        SyncRole::Copy => "copy".into(),
                    },
                    BlockKind::Media(media) => match &media.file {
                        Some(file) => format!("file {}", file.name),
                        None => "empty file".into(),
                    },
                    BlockKind::Bookmark(bookmark) => format!(
                        "bookmark {} {}",
                        bookmark.url,
                        bookmark.title.as_deref().unwrap_or("-")
                    ),
                    BlockKind::Embed(embed) => format!("embed {}", embed.url),
                    BlockKind::Equation(source) => format!("equation {source}"),
                    BlockKind::Contents => "contents".into(),
                    BlockKind::Breadcrumb => "breadcrumb".into(),
                    BlockKind::Divider => "divider".into(),
                    BlockKind::Button(_) => "button".into(),
                    BlockKind::Page { .. } => "page".into(),
                    BlockKind::Unknown { .. } => "unknown".into(),
                };
                format!("{}{name}", ".".repeat(block.depth))
            })
            .collect()
    })
}

fn id_of(page: &Harness, block: usize) -> BlockId {
    page.editor
        .read_with(&page.cx, |editor, _| editor.blocks()[block].id)
}

fn asked(page: &Harness) -> Option<Question> {
    page.events
        .borrow()
        .iter()
        .rev()
        .find_map(|event| match event {
            EditorEvent::Ask(question) => Some(question.clone()),
            _ => None,
        })
}

fn answer(page: &mut Harness, answer: &str) -> Result<(), &'static str> {
    let ask = asked(page).expect("nothing was asked").ask;
    page.input(|editor, window, cx| editor.answer(&ask, answer, window, cx))
}

/// Shows the next frame, in which blocks that were just added get their place.
fn next_frame(page: &mut Harness) {
    page.cx.update(|window, cx| window.simulate_next_frame(cx));
    page.cx.run_until_parked();
}

// Tables

/// A table of 3 rows and 2 columns, with the cursor in the first cell.
fn table(cx: &mut TestAppContext) -> Harness {
    let mut page = Harness::new(&["", "end"], cx);
    page.write("/table");
    page.keys("enter");
    let cells = page.editor.read_with(&page.cx, |editor, _| {
        let is_cell = |block: &&Block| matches!(block.text_kind(), Some(TextKind::Cell(_)));
        editor.blocks().iter().filter(is_cell).count()
    });
    assert_eq!(cells, 6, "3 rows of 2 cells");
    page
}

#[gpui::test]
fn a_table_is_filled_with_tab_and_enter(cx: &mut TestAppContext) {
    let mut page = table(cx);
    page.write("a");
    page.keys("tab");
    page.write("b");
    page.keys("enter");
    page.write("d");
    page.keys("shift-tab");
    page.write("c");
    assert_eq!(
        outline(&page)[..8],
        ["table", ".row", "..a", "..b", ".row", "..c", "..d", ".row"]
    );
    // Tab in the last cell adds a row.
    let count = outline(&page).len();
    page.keys("tab tab tab tab");
    page.write("new");
    assert_eq!(outline(&page).len(), count + 3);
    page.keys("ctrl-z ctrl-z");
    assert_eq!(outline(&page).len(), count);
}

#[gpui::test]
fn the_cursor_moves_up_and_down_in_a_column(cx: &mut TestAppContext) {
    let mut page = table(cx);
    page.keys("tab");
    page.write("b");
    page.keys("down");
    page.write("d");
    page.keys("down");
    page.write("f");
    page.keys("down");
    assert_eq!(page.block(page.head().block).as_str(), "end");
    page.keys("up up");
    page.write("!");
    let outline = outline(&page);
    assert_eq!(outline[3], "..b");
    assert_eq!((&*outline[6], &*outline[9]), ("..d!", "..f"));
}

#[gpui::test]
fn several_cells_are_cleared_and_marked_together(cx: &mut TestAppContext) {
    let mut page = table(cx);
    for text in ["a", "b", "c", "d"] {
        page.write(text);
        page.keys("tab");
    }
    // From b to d is one column.
    page.select(Selection {
        anchor: at(3, 0),
        head: at(6, 0),
    });
    page.keys("ctrl-b");
    let is_bold = |page: &Harness, block| {
        let text = page.block(block);
        text.runs()
            .any(|(_, style)| style.marks.has(tars_core::Mark::Bold))
    };
    assert!(is_bold(&page, 3) && is_bold(&page, 6));
    assert!(!is_bold(&page, 5), "c is outside");
    page.keys("delete");
    assert_eq!(outline(&page)[2..7], ["..a", "..", ".row", "..c", ".."]);
    page.keys("ctrl-z");
    assert_eq!(outline(&page)[5..7], ["..c", "..d"]);
}

#[gpui::test]
fn the_menu_of_a_cell_merges_and_splits(cx: &mut TestAppContext) {
    let mut page = table(cx);
    page.write("a");
    page.keys("tab");
    page.write("b");
    page.select(Selection {
        anchor: at(2, 0),
        head: at(3, 0),
    });
    let inside = page.point(2, 0);
    page.cx
        .simulate_mouse_down(inside, MouseButton::Right, Modifiers::default());
    page.write("merge");
    page.keys("enter");
    assert_eq!(page.block(2).as_str(), "a\nb");
    let span = |page: &Harness| {
        page.editor
            .read_with(&page.cx, |editor, _| editor.blocks()[2].span())
    };
    assert_eq!(span(&page).columns, 2);
    let inside = page.point(2, 0);
    page.cx
        .simulate_mouse_down(inside, MouseButton::Right, Modifiers::default());
    page.write("unmerge");
    page.keys("enter");
    assert_eq!(span(&page).columns, 1);
}

#[gpui::test]
fn escape_selects_the_table_and_delete_removes_it(cx: &mut TestAppContext) {
    let mut page = table(cx);
    page.write("a");
    page.keys("escape");
    assert_eq!(page.chosen(), (0..10).collect::<Vec<_>>());
    page.keys("delete");
    assert_eq!(outline(&page), ["end"]);
    page.keys("ctrl-z");
    assert_eq!(outline(&page)[2], "..a");
}

#[gpui::test]
fn a_click_goes_to_the_cell_under_it(cx: &mut TestAppContext) {
    let mut page = table(cx);
    page.write("a");
    page.keys("tab");
    page.write("b");
    let second = page.point(3, 0);
    page.click(second, 1);
    assert_eq!(page.head(), at(3, 0));
    let first = page.point(2, 0);
    page.drag(first, second);
    assert_eq!(page.selection().range(), at(2, 0)..at(3, 0));
}

// Columns

#[gpui::test]
fn columns_are_made_and_written_in(cx: &mut TestAppContext) {
    let mut page = Harness::new(&["", "end"], cx);
    page.write("/2 columns");
    page.keys("enter");
    page.write("left");
    page.keys("enter");
    page.write("below");
    assert_eq!(
        outline(&page),
        [
            "columns", ".column", "..left", "..below", ".column", "..", "end"
        ]
    );
    let right = page.point(5, 0);
    page.click(right, 1);
    page.write("right");
    assert_eq!(outline(&page)[5], "..right");
    let left = page.point(2, 0);
    assert!(right.x > left.x + px(100.));
    assert!((right.y - left.y).abs() < px(3.), "side by side");
    page.keys("down");
    assert_eq!(page.head().block, 6);
}

#[gpui::test]
fn a_block_dropped_beside_another_makes_columns(cx: &mut TestAppContext) {
    let mut page = Harness::new(&["one", "two", "three"], cx);
    let from = page.row_point(2, 10.);
    page.cx
        .simulate_mouse_move(from, None, Modifiers::default());
    let handle = page.row_point(2, 22.);
    let beside = page.row_point(0, 380.);
    page.drag(handle, beside);
    assert_eq!(
        outline(&page),
        ["columns", ".column", "..one", ".column", "..three", "two"]
    );
    // Dragged back, the columns are gone again.
    let inside = page.point(4, 0);
    page.cx
        .simulate_mouse_move(inside, None, Modifiers::default());
    let row = page.point(4, 0);
    let handle = point(row.x - px(12.), row.y);
    let below = page.row_point(5, 40.) + point(px(0.), px(8.));
    page.drag(handle, below);
    assert_eq!(outline(&page), ["one", "two", "three"]);
    page.keys("ctrl-z ctrl-z");
    assert_eq!(outline(&page), ["one", "two", "three"]);
}

#[gpui::test]
fn columns_are_resized_by_the_edge_between_them(cx: &mut TestAppContext) {
    let mut page = Harness::new(&["", "end"], cx);
    page.write("/2 columns");
    page.keys("enter");
    page.write("a");
    let shares = |page: &Harness| {
        page.editor.read_with(&page.cx, |editor, _| {
            let share = |block: &Block| match block.kind {
                BlockKind::Column { share } => Some(share),
                _ => None,
            };
            editor.blocks().iter().filter_map(share).collect::<Vec<_>>()
        })
    };
    let before = shares(&page);
    assert_eq!(before[0], before[1]);
    let left = page.row_point(1, 0.);
    let right = page.row_point(3, 0.);
    // The edge is in the gap before the second column.
    let edge = point(right.x - px(23.), left.y);
    page.drag(edge, edge + point(px(60.), px(0.)));
    let after = shares(&page);
    assert!(after[0] > after[1], "{after:?} at {edge:?}");
    page.keys("ctrl-z");
    assert_eq!(shares(&page), before);
}

// Synced blocks

#[gpui::test]
fn synced_blocks_change_together_and_undo_together(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["one", "end"], cx);
    page.write("/synced");
    page.keys("enter");
    assert_eq!(outline(&page), ["original", ".one", "end"]);
    page.keys("escape");
    let id = id_of(&page, 0);
    page.input(|editor, window, cx| editor.copy_synced(id, window, cx));
    page.click(page_end(&page), 1);
    page.keys("ctrl-end enter ctrl-v");
    assert_eq!(
        outline(&page),
        ["original", ".one", "end", "copy", ".one"],
        "the copy is synced too"
    );
    let inside = page.point(1, 0);
    page.click(inside, 1);
    page.keys("end");
    page.write("!");
    assert_eq!(
        outline(&page),
        ["original", ".one!", "end", "copy", ".one!"]
    );
    page.keys("ctrl-z");
    assert_eq!(outline(&page), ["original", ".one", "end", "copy", ".one"]);

    // A copy can become ordinary blocks alone.
    let copy = id_of(&page, 3);
    page.input(|editor, window, cx| editor.unsync(copy, window, cx));
    assert_eq!(outline(&page), ["original", ".one", "end", "one"]);
}

/// Whole columns, tables and synced blocks can be copied and dragged, and undo
/// brings the page back.
#[gpui::test]
fn whole_containers_are_copied_dragged_and_undone(cx: &mut TestAppContext) {
    let part = |kind: BlockKind, depth| Block::new(kind).at_depth(depth);
    let text = |text: &str, depth| Block::paragraph(text).at_depth(depth);
    let cell = |text: &str| Block::text_block(TextKind::Cell(Span::ONE), text).at_depth(2);
    let synced = BlockKind::Synced {
        sync: SyncId::new(),
        role: SyncRole::Original,
    };
    let column = || part(BlockKind::Column { share: 500 }, 1);
    let containers = [
        vec![
            part(BlockKind::Table(Table::new(2)), 0),
            part(BlockKind::Row, 1),
            cell("a"),
            cell("b"),
        ],
        vec![
            part(BlockKind::Columns, 0),
            column(),
            text("left", 2),
            column(),
            text("right", 2),
        ],
        vec![part(synced, 0), text("same", 1)],
    ];
    for container in containers {
        let len = container.len();
        let mut blocks = container;
        blocks.push(text("end", 0));
        let (mut page, _) = open_blocks(blocks, cx);
        let before = outline(&page);

        page.input(|editor, _, cx| editor.choose_blocks(&[0], cx));
        page.keys("ctrl-c");
        let end = page_end(&page);
        page.click(end, 1);
        page.keys("end enter ctrl-v");
        let after = outline(&page);
        assert_eq!(after[..=len], before[..]);
        let copied: Vec<_> = before[..len]
            .iter()
            .map(|name| name.replace("original", "copy"))
            .collect();
        assert_eq!(after[len + 1..], copied);
        page.keys("ctrl-z ctrl-z");
        assert_eq!(outline(&page), before);

        // Dragged below the last line. The handle can belong to a block
        // inside, but it drags everything that is selected.
        page.input(|editor, _, cx| editor.choose_blocks(&[0], cx));
        let first = page.editor.read_with(&page.cx, |editor, _| {
            editor
                .blocks()
                .iter()
                .position(|block| block.text().is_some())
        });
        let near = page.point(first.unwrap(), 0);
        page.cx
            .simulate_mouse_move(near, None, Modifiers::default());
        let handle = page.cx.debug_bounds("handle").unwrap().center();
        let below = page.row_point(len, 34.) + point(px(0.), px(8.));
        page.drag(handle, below);
        let mut moved = before.clone();
        moved.rotate_right(1);
        assert_eq!(outline(&page), moved);
        page.keys("ctrl-z");
        assert_eq!(outline(&page), before);
    }
}

fn page_end(page: &Harness) -> gpui::Point<gpui::Pixels> {
    let rows = page
        .editor
        .read_with(&page.cx, |editor, _| editor.blocks().len());
    page.row_point(rows - 1, 60.)
}

#[gpui::test]
fn deleting_an_original_asks_when_other_pages_show_it(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&["one", "end"], cx);
    page.write("/synced");
    page.keys("enter");
    pages.synced.set(2);
    page.keys("escape escape");
    let id = id_of(&page, 0);
    page.input(|editor, _, cx| editor.choose_blocks(&[0], cx));
    page.keys("delete");
    assert_eq!(outline(&page), ["original", ".one", "end"]);
    let event = page.events.borrow().last().cloned();
    let Some(EditorEvent::EndSync {
        block,
        sync,
        deletes: true,
    }) = event
    else {
        panic!("{event:?}");
    };
    assert_eq!(block, id);
    page.input(|editor, window, cx| editor.end_sync(sync, id, true, true, window, cx));
    assert_eq!(outline(&page), ["end"]);
}

// Code and equations

#[gpui::test]
fn code_keeps_lines_and_indents_with_tab(cx: &mut TestAppContext) {
    let mut page = Harness::new(&[""], cx);
    page.write("```");
    assert!(matches!(page.kind(0), TextKind::Code { .. }));
    page.write("**a**");
    page.keys("enter tab");
    page.write("b");
    assert_eq!(
        page.block(0).as_str(),
        "**a**\n    b",
        "nothing is formatted"
    );
    page.keys("ctrl-a tab");
    assert_eq!(page.block(0).as_str(), "    **a**\n        b");
    page.keys("shift-tab shift-tab");
    assert_eq!(page.block(0).as_str(), "**a**\nb");
    page.keys("end ctrl-b");
    page.write("c");
    assert!(
        page.block(0)
            .runs()
            .all(|(_, style)| *style == tars_core::Style::default())
    );
}

#[gpui::test]
fn the_language_of_code_is_searched_for(cx: &mut TestAppContext) {
    let mut page = Harness::new(&[""], cx);
    page.write("/mermaid");
    page.keys("enter");
    let TextKind::Code { language, view, .. } = page.kind(0) else {
        panic!("not code");
    };
    assert_eq!((language.as_ref(), view), ("mermaid", CodeView::Split));
    let id = id_of(&page, 0);
    page.input(|editor, window, cx| editor.set_language(id, "Rust", window, cx));
    let TextKind::Code { language, .. } = page.kind(0) else {
        panic!("not code");
    };
    assert_eq!(language.as_ref(), "Rust");
}

#[gpui::test]
fn equations_are_written_in_the_text_and_edited(cx: &mut TestAppContext) {
    let mut page = Harness::new(&[""], cx);
    page.write("Area $$\\pi r^2$$ ok");
    let source = |page: &Harness| {
        page.mentions(0)
            .into_iter()
            .find_map(|mention| match mention {
                Mention::Equation { source } => Some(source.to_string()),
                _ => None,
            })
    };
    assert_eq!(source(&page).as_deref(), Some("\\pi r^2"));
    let on_it = page.point(0, 5) + point(px(3.), px(0.));
    page.click(on_it, 1);
    let question = asked(&page).unwrap();
    assert_eq!(question.current.as_ref(), "\\pi r^2");
    assert!(matches!(question.ask, Ask::InlineEquation(_)));
    answer(&mut page, "x+1").unwrap();
    assert_eq!(source(&page).as_deref(), Some("x+1"));
    answer(&mut page, "").unwrap();
    assert_eq!(source(&page), None);
    page.keys("ctrl-shift-e");
    answer(&mut page, "y").unwrap();
    assert_eq!(source(&page).as_deref(), Some("y"));
}

#[gpui::test]
fn an_equation_block_asks_for_its_formula(cx: &mut TestAppContext) {
    let mut page = Harness::new(&["", "end"], cx);
    page.write("/block equation");
    page.keys("enter");
    next_frame(&mut page);
    assert!(matches!(asked(&page).unwrap().ask, Ask::Equation(_)));
    answer(&mut page, "\\frac{1}{2}").unwrap();
    assert_eq!(outline(&page)[0], "equation \\frac{1}{2}");
    let on_it = page.row_point(0, 200.);
    page.click(on_it, 1);
    assert_eq!(asked(&page).unwrap().current.as_ref(), "\\frac{1}{2}");
}

// Files

#[gpui::test]
fn dropped_files_become_blocks(cx: &mut TestAppContext) {
    let (mut page, pages) = open(&["one", "two"], cx);
    let below = page.row_point(0, 60.);
    page.cx
        .simulate_mouse_move(below, None, Modifiers::default());
    let paths = ["C:/a/cat.png", "C:/a/song.mp3", "C:/a/plan.zip"];
    let paths = ExternalPaths(paths.map(PathBuf::from).into_iter().collect());
    page.input(|editor, window, cx| editor.drop_files(&paths, window, cx));
    assert_eq!(
        outline(&page),
        [
            "one",
            "file cat.png",
            "file song.mp3",
            "file plan.zip",
            "two"
        ]
    );
    let on_it = page.row_point(3, 100.);
    page.click(on_it, 1);
    assert_eq!(*pages.opened.borrow(), ["plan.zip".into()]);
    page.keys("ctrl-z");
    assert_eq!(outline(&page)[0], "one");
}

#[gpui::test]
fn a_file_that_cant_be_added_leaves_an_empty_block(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["one"], cx);
    let paths = ExternalPaths([PathBuf::from("C:/a/bad.png")].into_iter().collect());
    page.input(|editor, window, cx| editor.drop_files(&paths, window, cx));
    assert_eq!(outline(&page), ["one", "empty file"]);
}

#[gpui::test]
fn a_copied_picture_is_pasted(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["one"], cx);
    let picture = gpui::Image::from_bytes(gpui::ImageFormat::Png, vec![1, 2, 3]);
    page.cx
        .write_to_clipboard(ClipboardItem::new_image(&picture));
    page.keys("end ctrl-v");
    assert_eq!(outline(&page), ["one", "file Pasted picture.png", ""]);
}

// Web pages

fn paste_address(page: &mut Harness) {
    let address = ClipboardItem::new_string("https://example.com/a".into());
    page.cx.write_to_clipboard(address);
    page.keys("ctrl-v");
}

#[gpui::test]
fn a_pasted_address_is_a_link_until_something_else_is_picked(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["see ", "end"], cx);
    page.keys("end");
    paste_address(&mut page);
    assert_eq!(page.block(0).as_str(), "see https://example.com/a");
    assert!(page.block(0).link_at(6).is_some());
    // Writing on closes the menu and is not a part of the link.
    page.write(" x");
    assert_eq!(page.block(0).as_str(), "see https://example.com/a x");
    assert!(page.block(0).link_at(26).is_none());
    page.keys("enter");
    paste_address(&mut page);
    page.keys("down down enter");
    assert_eq!(
        outline(&page),
        [
            "see https://example.com/a x",
            "bookmark https://example.com/a A site",
            "end"
        ]
    );
}

#[gpui::test]
fn a_pasted_address_becomes_a_mention_with_its_title(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["see "], cx);
    page.keys("end");
    paste_address(&mut page);
    page.keys("down enter");
    let mentions = page.mentions(0);
    let [Mention::Web { url, title, .. }] = &mentions[..] else {
        panic!("{mentions:?}");
    };
    assert_eq!(url.as_ref(), "https://example.com/a");
    assert_eq!(title.as_ref(), "A site");
}

#[gpui::test]
fn an_embed_is_only_loaded_after_a_click(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["", "end"], cx);
    page.write("/embed");
    page.keys("enter");
    next_frame(&mut page);
    assert!(answer(&mut page, "not an address").is_err());
    answer(&mut page, "example.com").unwrap();
    assert_eq!(outline(&page)[0], "embed https://example.com");
}

// Contents

#[gpui::test]
fn headings_are_listed_and_found(cx: &mut TestAppContext) {
    let mut blocks = tars_core::from_markdown("# One\ntext\n## Two\n###").unwrap();
    blocks.insert(0, Block::new(BlockKind::Contents));
    let (mut page, _) = open_blocks(blocks, cx);
    let headings = page
        .editor
        .read_with(&page.cx, |editor, _| editor.headings());
    let titles: Vec<_> = headings.iter().map(|heading| &*heading.title).collect();
    assert_eq!(titles, ["One", "Two"]);
    let second = headings[1].id;
    page.input(|editor, window, cx| editor.go_to_heading(second, window, cx));
    assert_eq!(page.head(), at(3, 0));
}

// Drawings

/// The drawings that were opened, by the name of their file.
fn drawn_on(page: &Harness) -> Vec<(BlockId, Option<String>)> {
    let events = page.events.borrow();
    let drawings = events.iter().filter_map(|event| match event {
        EditorEvent::Draw { block, file } => {
            Some((*block, file.as_ref().map(|file| file.name.to_string())))
        }
        _ => None,
    });
    drawings.collect()
}

fn picture(name: &str) -> StoredFile {
    StoredFile {
        hash: "cd".repeat(32).parse().unwrap(),
        name: name.into(),
        size: 2048,
    }
}

#[gpui::test]
fn a_drawing_is_added_and_changed(cx: &mut TestAppContext) {
    let (mut page, _) = open(&["one", ""], cx);
    page.keys("ctrl-end");
    page.write("/drawing");
    page.keys("enter");
    assert_eq!(outline(&page)[..2], ["one", "empty file"]);
    let id = id_of(&page, 1);
    assert_eq!(drawn_on(&page), [(id, None)]);

    let file = picture(StoredFile::NEW_DRAWING);
    let is_set =
        page.input(|editor, window, cx| editor.set_drawing(id, Some(file.clone()), window, cx));
    assert!(is_set);
    assert_eq!(outline(&page)[1], "file Drawing.excalidraw.png");
    next_frame(&mut page);
    let on_it = page.row_point(1, 60.);
    page.click(on_it, 2);
    assert_eq!(drawn_on(&page)[1..], [(id, Some(file.name.to_string()))]);

    // With nothing on it the drawing goes, and can be brought back.
    let is_set = page.input(|editor, window, cx| editor.set_drawing(id, None, window, cx));
    assert!(is_set);
    assert!(!outline(&page).iter().any(|name| name.contains("file")));
    let is_set = page.input(|editor, window, cx| editor.set_drawing(id, None, window, cx));
    assert!(!is_set);
    page.keys("ctrl-z");
    assert_eq!(outline(&page)[1], "file Drawing.excalidraw.png");
}

#[gpui::test]
fn only_drawings_can_be_drawn_on(cx: &mut TestAppContext) {
    let blocks = ["photo.png", "plan.excalidraw.png"]
        .map(|name| Block::media(Media::of(picture(name))))
        .to_vec();
    let (mut page, _) = open_blocks(blocks, cx);
    next_frame(&mut page);
    let photo = page.row_point(0, 60.);
    page.click(photo, 2);
    assert!(drawn_on(&page).is_empty());
    let plan = page.row_point(1, 60.);
    page.click(plan, 2);
    assert_eq!(drawn_on(&page).len(), 1);
}
