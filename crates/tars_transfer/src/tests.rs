use std::{
    collections::HashMap,
    fs,
    io::Write as _,
    path::{Path, PathBuf},
    sync::Mutex,
};

use jiff::civil::{Date, date};
use tars_core::{
    Block, BlockKind, Bookmark, Color, Cover, CoverPicture, FileHash, Level, Mark, Media, Mention,
    NoteSummary, PageIcon, PageId, PageLink, PageRole, RichText, Span, StoredFile, Style,
    TableCell, TextKind, Tint, preview, table_blocks, text_for_other_apps,
};
use tars_data::{CellFile, PropertyType, Value};
use zip::write::SimpleFileOptions;

use super::*;

const TODAY: Date = date(2026, 5, 1);

/// Stands for the folder where Tars keeps files.
struct Kept {
    folder: tempfile::TempDir,
    files: Mutex<Vec<String>>,
}

impl Kept {
    fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            files: Mutex::default(),
        }
    }

    fn keep(&self, name: &str, bytes: &[u8]) -> StoredFile {
        let sum = bytes.iter().fold(7_u64, |sum, byte| {
            sum.wrapping_mul(31).wrapping_add(u64::from(*byte))
        });
        let hash: FileHash = format!("{sum:064x}").parse().unwrap();
        fs::write(self.folder.path().join(hash.as_str()), bytes).unwrap();
        self.files.lock().unwrap().push(name.to_owned());
        StoredFile {
            hash,
            name: name.into(),
            size: bytes.len() as u64,
        }
    }

    fn import(&self, kind: ImportKind, path: &Path) -> Imported {
        let keep = |name: &str, bytes: &[u8]| Some(self.keep(name, bytes));
        import(kind, &[path.to_owned()], TODAY, &keep).unwrap()
    }

    /// Exports pages and imports them again.
    fn there_and_back(&self, book: &Book, format: Format) -> (Export, Imported) {
        let folder = tempfile::tempdir().unwrap();
        let mut done = export(book, format, &NoDrawing).unwrap();
        let first = done
            .write(folder.path(), &|hash| {
                self.folder.path().join(hash.as_str())
            })
            .unwrap();
        assert!(first.is_file());
        let back = self.import(ImportKind::Folder, folder.path());
        assert_eq!(back.unread, [""; 0]);
        (done, back)
    }
}

fn page(title: &str, blocks: Vec<Block>) -> ExportPage {
    let note = NoteSummary {
        title: title.into(),
        ..NoteSummary::new(None)
    };
    ExportPage {
        note,
        folder: None,
        blocks,
        comments: 0,
        sheet: None,
    }
}

fn inside(mut page: ExportPage, parent: &ExportPage) -> ExportPage {
    page.note.parent = Some(parent.note.id);
    page
}

fn styled(text: &str, change: impl Fn(&mut Style)) -> RichText {
    let mut style = Style::default();
    change(&mut style);
    RichText::styled(text, &style)
}

fn marked(text: &str, marks: &[Mark]) -> RichText {
    styled(text, |style| {
        for mark in marks {
            style.marks.set(*mark, true);
        }
    })
}

fn joined(parts: &[RichText]) -> RichText {
    let mut out = RichText::default();
    for part in parts {
        out.append(part);
    }
    out
}

fn equation(source: &str) -> RichText {
    let source = source.into();
    RichText::mention(Mention::Equation { source }, &Style::default())
}

/// Blocks without what is new each time.
fn shape(blocks: &[Block], names: &HashMap<PageId, String>) -> Vec<String> {
    let line = |block: &Block| {
        let mut text = format!("{} {:?} {:?}", block.depth, block.tint, block.kind);
        for (page, name) in names {
            text = text.replace(&page.to_string(), name);
        }
        text
    };
    blocks.iter().map(line).collect()
}

fn assert_same(before: &Book, after: &Imported) {
    let old: HashMap<_, _> = before
        .pages
        .iter()
        .map(|page| (page.note.id, page.note.title.clone()))
        .collect();
    let new: HashMap<_, _> = after
        .pages
        .iter()
        .map(|page| (page.id, page.title.clone()))
        .collect();
    for page in &before.pages {
        let found = after.pages.iter().find(|new| new.title == page.note.title);
        let found = found.unwrap_or_else(|| panic!("no page {:?}", page.note.title));
        assert_eq!(
            found.parent.map(|parent| new[&parent].clone()),
            page.note.parent.map(|parent| old[&parent].clone()),
            "place of {:?}",
            page.note.title
        );
        let (is, should_be) = (shape(&found.blocks, &new), shape(&page.blocks, &old));
        for (is, should_be) in is.iter().zip(&should_be) {
            assert_eq!(is, should_be, "in {:?}", page.note.title);
        }
        assert_eq!(is.len(), should_be.len(), "{is:#?}");
    }
}

/// Text that is hard to write as Markdown.
fn hard_lines() -> Vec<Block> {
    let bold = [Mark::Bold];
    let lines = [
        RichText::from("Plain * text_with [signs] `and` <b>tags</b> & &amp; 5 < 6 ~~x~~ \\ end"),
        "# not a heading".into(),
        "1. not a list".into(),
        "- not a list either".into(),
        "+ nor this".into(),
        "> no quote".into(),
        "$5 and $6, or a|b".into(),
        joined(&[
            // Bare addresses come back as links.
            styled("https://example.com/a_b_c", |style| {
                style.link = Some("https://example.com/a_b_c".into());
            }),
            " or so".into(),
        ]),
        "हिन्दी पाठ, 日本語 and 🎉".into(),
        "first line\nsecond line\n- third".into(),
        joined(&["un".into(), marked("believ", &bold), "able".into()]),
        joined(&[
            marked("bold ", &bold),
            marked("both", &[Mark::Bold, Mark::Italic]),
            " end".into(),
        ]),
        joined(&[
            marked("one", &[Mark::Italic]),
            marked("two", &bold),
            marked("three", &[Mark::Underline, Mark::Strikethrough]),
        ]),
        joined(&[
            "a ".into(),
            marked("let x = `y`;", &[Mark::Code]),
            " b".into(),
        ]),
        joined(&[
            "see ".into(),
            styled("this page (new)", |style| {
                style.link = Some("https://a.b/c_(d)?e=f&g".into());
            }),
            ".".into(),
        ]),
        joined(&[
            "area ".into(),
            equation("\\pi r^2"),
            " and ".into(),
            equation("a_1"),
        ]),
        joined(&["(".into(), marked("in brackets", &bold), ")".into()]),
        joined(&["\"".into(), marked("quoted\"", &bold), "word".into()]),
    ];
    lines.into_iter().map(Block::paragraph).collect()
}

fn every_block(file: &StoredFile, picture: &StoredFile) -> Vec<Block> {
    let text = |kind: TextKind, text: &str| Block::text_block(kind, text);
    let mut blocks = vec![
        text(TextKind::Heading(Level::One), "Big"),
        text(TextKind::Heading(Level::Three), "Small"),
        text(TextKind::Bullet, "one"),
        text(TextKind::Bullet, "two").at_depth(1),
        text(TextKind::Number, "three").at_depth(2),
        Block::paragraph("inside three").at_depth(3),
        text(TextKind::Bullet, ""),
        text(TextKind::Number, "first"),
        text(TextKind::Number, "second"),
        text(TextKind::ToDo { checked: true }, "done"),
        text(TextKind::ToDo { checked: false }, "to do"),
        text(TextKind::ToDo { checked: false }, "inside").at_depth(1),
        text(TextKind::Quote, "wise"),
        Block::paragraph("more of it").at_depth(1),
        text(
            TextKind::Callout {
                icon: "🔥".into()
            },
            "Careful",
        ),
        text(TextKind::Bullet, "hot").at_depth(1),
        text(TextKind::Toggle { open: false }, "More & more"),
        Block::paragraph("hidden").at_depth(1),
        text(TextKind::Toggle { open: true }, "Deeper").at_depth(1),
        text(TextKind::Bullet, "deep").at_depth(2),
        text(
            TextKind::ToggleHeading {
                level: Level::Two,
                open: true,
            },
            "Folded",
        ),
        Block::paragraph("under it").at_depth(1),
        text(
            TextKind::Code {
                language: "rust".into(),
                wrap: false,
                view: tars_core::CodeView::default(),
            },
            "fn main() {\n    \"```\";\n\n}",
        ),
        Block::divider(),
        Block::new(BlockKind::Equation("E = mc^2".into())),
        Block::media(Media {
            alt: Some("A cat".into()),
            ..Media::of(picture.clone())
        }),
        Block::text_block(
            TextKind::Caption,
            joined(&["The ".into(), marked("cat", &[Mark::Bold])]),
        )
        .at_depth(1),
        Block::media(Media::of(file.clone())),
    ];
    let row = |cells: [RichText; 2]| cells.map(TableCell::from).to_vec();
    blocks.extend(table_blocks(
        vec![
            row(["Name".into(), "Value".into()]),
            row([marked("a|b", &[Mark::Bold]), "two\nlines".into()]),
        ],
        true,
        false,
    ));
    blocks.push(Block::paragraph("between"));
    blocks.extend(table_blocks(
        vec![
            row(["no".into(), "header".into()]),
            row(["".into(), equation("x|y")]),
        ],
        false,
        false,
    ));
    blocks
}

#[test]
fn markdown_keeps_everything_that_it_has() {
    let kept = Kept::new();
    let file = kept.keep("Plan (final) #2.pdf", b"pdf");
    let picture = kept.keep("cat.png", b"png");
    let mut home = page("Home: a/b?", every_block(&file, &picture));
    let mut child = inside(page("Child", hard_lines()), &home);
    let other = inside(
        page("Child", vec![Block::paragraph("The other one")]),
        &home,
    );
    let mut deep = inside(page("Deep", Vec::new()), &child);
    let link = |to: &ExportPage| {
        let mention = Mention::Page {
            link: PageLink::page(to.note.id),
            title: to.note.title.as_str().into(),
        };
        RichText::mention(mention, &Style::default())
    };
    deep.blocks = vec![
        Block::paragraph(joined(&[
            "Back to ".into(),
            link(&home),
            " from here".into(),
        ])),
        Block::paragraph(joined(&[
            "a ".into(),
            styled("named link", |style| {
                style.link = Some(PageLink::page(home.note.id).to_string().into());
            }),
        ])),
        Block::paragraph(joined(&[
            "with ".into(),
            RichText::mention(Mention::Tag("मराठी".parse().unwrap()), &Style::default()),
            " and # alone, #1".into(),
        ])),
    ];
    let sub_page =
        |to: &ExportPage| Block::page(to.note.id, to.note.title.as_str(), PageRole::SubPage);
    home.blocks.insert(1, sub_page(&child));
    home.blocks.push(sub_page(&other));
    child.blocks.push(sub_page(&deep));
    // Two pages with one title can't be told apart below.
    let twin = other.note.id;
    let book = Book {
        pages: vec![home, child, other, deep],
        ..Book::default()
    };
    let (done, back) = kept.there_and_back(&book, Format::Markdown);
    assert_eq!(done.lost, []);
    assert_eq!(back.unused, 0);
    assert_eq!(back.pages.len(), 4);
    let second = back
        .pages
        .iter()
        .find(|page| preview(&page.blocks) == "The other one");
    let second = second.unwrap();
    assert_eq!(second.title, "Child");
    let second = second.id;
    let without_twin = Book {
        pages: book
            .pages
            .into_iter()
            .filter(|page| page.note.id != twin)
            .collect(),
        ..Book::default()
    };
    let mut names = without_twin;
    // The twin's title still has to be known.
    for page in &mut names.pages {
        page.blocks.retain(|block| block.sub_page() != Some(twin));
    }
    let mut back = back;
    back.pages.retain(|page| page.id != second);
    for page in &mut back.pages {
        page.blocks.retain(|block| block.sub_page() != Some(second));
    }
    assert_same(&names, &back);
}

/// Lines made of pieces that Markdown could mistake for something, always in the
/// same order.
#[test]
fn no_mix_of_signs_and_marks_changes_the_text() {
    const PIECES: [&str; 26] = [
        "a", "B c", " ", "*", "**", "_", "`", "[", "](x)", "<b>", "&lt;", "$", "~~", "\\", "1. ",
        "- ", "# ", "\n", "|", "!", "ñ", "। ", "🎉", ")", ":", "=",
    ];
    let mut seed = 42_u64;
    let mut next = |below: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (seed >> 33) as usize % below
    };
    let mut lines = Vec::new();
    for _ in 0..3000 {
        let mut line = RichText::default();
        for _ in 0..=next(5) {
            let text: String = (0..=next(3)).map(|_| PIECES[next(PIECES.len())]).collect();
            let marks: Vec<_> = Mark::ALL.into_iter().filter(|_| next(4) == 0).collect();
            let has_link = next(6) == 0;
            line.append(&marked(&text, &marks).restyled(|style| {
                if has_link {
                    style.link = Some("https://a.b/(c)?d=*e*".into());
                }
            }));
        }
        // Space at the ends of a line is not kept.
        let text = line.as_str();
        let start = text.len() - text.trim_start().len();
        let end = text.trim_end().len().max(start);
        let line = line.slice(start..end);
        if !line.is_empty() {
            lines.push(line);
        }
    }
    let blocks = |kind: &TextKind| -> Vec<_> {
        let block = |line: &RichText| Block::text_block(kind.clone(), line.clone());
        lines.iter().map(block).collect()
    };
    let kept = Kept::new();
    for kind in [TextKind::Paragraph, TextKind::Bullet] {
        let book = Book {
            pages: vec![page("Lines", blocks(&kind))],
            ..Book::default()
        };
        let (_, back) = kept.there_and_back(&book, Format::Markdown);
        let found = &back.pages[0].blocks;
        let wrong: Vec<_> = found
            .iter()
            .zip(&lines)
            .filter(|(is, should_be)| {
                is.text_kind() != Some(&kind) || !markdown::is_same(is.text().unwrap(), should_be)
            })
            .collect();
        assert!(
            wrong.is_empty(),
            "{} of {}: {:#?}",
            wrong.len(),
            lines.len(),
            &wrong[..1]
        );
        assert_eq!(found.len(), lines.len());
    }
}

#[test]
fn web_pages_keep_colours_columns_and_looks_too() {
    let kept = Kept::new();
    let file = kept.keep("Plan.pdf", b"pdf");
    let picture = kept.keep("cat.png", b"png");
    let mut blocks = every_block(&file, &picture);
    blocks.extend(hard_lines());
    let mut tinted = Block::paragraph(joined(&[
        "some ".into(),
        styled("red", |style| style.tint = Some(Tint::Text(Color::Red))),
        styled(" ground", |style| {
            style.tint = Some(Tint::Background(Color::Blue))
        }),
    ]));
    tinted.tint = Some(Tint::Background(Color::Yellow));
    blocks.push(tinted);
    blocks.extend([
        Block::new(BlockKind::Columns),
        Block::new(BlockKind::Column { share: 500 }).at_depth(1),
        Block::paragraph("left").at_depth(2),
        Block::new(BlockKind::Column { share: 500 }).at_depth(1),
        Block::paragraph("right").at_depth(2),
        Block::new(BlockKind::Bookmark(Box::new(Bookmark {
            url: "https://a.b/?c=1&d=2".into(),
            title: Some("A site".into()),
            description: Some("About things".into()),
            icon: None,
            picture: None,
        }))),
        Block::new(BlockKind::Contents),
    ]);
    let wide = TableCell {
        span: Span {
            columns: 2,
            rows: 1,
        },
        ..TableCell::from(RichText::from("wide"))
    };
    let cell = |text: &str| TableCell::from(RichText::from(text));
    blocks.extend(table_blocks(
        vec![vec![wide, cell("x")], vec![cell("1"), cell("2"), cell("3")]],
        false,
        true,
    ));
    let mut home = page("Colours", blocks);
    home.note.icon = Some(PageIcon::Emoji("🎨".into()));
    home.note.cover = Some(Cover {
        picture: CoverPicture::Image(picture.hash),
        position: 250,
    });
    let book = Book {
        pages: vec![home],
        ..Book::default()
    };
    let (done, back) = kept.there_and_back(&book, Format::Html);
    assert_eq!(done.lost, []);
    let (new, old) = (&back.pages[0], &book.pages[0].note);
    assert_eq!((&new.icon, &new.cover), (&old.icon, &old.cover));
    assert_same(&book, &back);
}

fn tasks(kept: &Kept) -> Book {
    let file = kept.keep("bill.pdf", b"bill");
    let mut tasks = page("Tasks", Vec::new());
    let first = inside(
        page("Pay, \"now\"", vec![Block::paragraph("Cost: a lot")]),
        &tasks,
    );
    let second = inside(page("Same", vec![Block::paragraph("the first")]), &tasks);
    let third = inside(page("Same", vec![Block::paragraph("the second")]), &tasks);
    let row = |page: &ExportPage, cells: [&str; 5], file: Option<&StoredFile>| {
        let mut cells: Vec<_> = cells.map(|text| Cell::Text(text.into())).into();
        let file = file.cloned().map(CellFile::Stored);
        cells.push(Cell::Files(file.into_iter().collect()));
        SheetRow {
            page: page.note.id,
            title: page.note.title.as_str().into(),
            cells,
        }
    };
    tasks.sheet = Some(Sheet {
        columns: ["Name", "Cost", "Due", "Done", "Stage", "Notes", "Files"]
            .map(Into::into)
            .into(),
        rows: vec![
            row(
                &first,
                ["12.5", "3 May 2026", "Yes", "Doing", "two\nlines"],
                Some(&file),
            ),
            row(&second, ["3", "", "No", "Doing", ""], None),
            row(&third, ["4", "2026-06-01", "No", "Doing", "x, y"], None),
        ],
    });
    Book {
        pages: vec![tasks, first, second, third],
        ..Book::default()
    }
}

#[test]
fn databases_come_back_with_their_types_and_rows() {
    for format in [Format::Markdown, Format::Html] {
        let kept = Kept::new();
        let (done, back) = kept.there_and_back(&tasks(&kept), format);
        assert_eq!(done.lost, [(Lost::Views, 1)], "{format:?}");
        assert_eq!(back.pages.len(), 4, "{format:?}");
        let NewKind::Database(schema) = &back.pages[0].kind else {
            panic!("{format:?}: not a database");
        };
        assert_eq!(back.pages[0].title, "Tasks");
        let kinds: Vec<_> = schema.live().map(|one| one.kind.kind()).collect();
        assert_eq!(
            kinds,
            [
                PropertyType::Title,
                PropertyType::Number,
                PropertyType::Date,
                PropertyType::Checkbox,
                PropertyType::Select,
                PropertyType::Text,
                PropertyType::Files,
            ]
        );
        let mut rows: Vec<_> = back
            .pages
            .iter()
            .filter_map(|page| match &page.kind {
                NewKind::Row(values) => Some((page, values)),
                _ => None,
            })
            .collect();
        rows.sort_by(|a, b| a.1.position.total_cmp(&b.1.position));
        let texts: Vec<_> = rows
            .iter()
            .map(|(page, _)| (&*page.title, text_for_other_apps(&page.blocks)))
            .collect();
        // Rows with the same title keep their own text.
        assert_eq!(
            texts,
            [
                ("Pay, \"now\"", "Cost: a lot".to_owned()),
                ("Same", "the first".to_owned()),
                ("Same", "the second".to_owned()),
            ]
        );
        let ids: Vec<_> = schema.live().map(|one| one.id).collect();
        let cost: Vec<_> = rows.iter().map(|(_, row)| row.cells.get(&ids[1])).collect();
        assert_eq!(cost, [12.5, 3., 4.].map(Value::Number).each_ref().map(Some));
        assert!(matches!(
            rows[0].1.cells.get(&ids[6]),
            Some(Value::Files(files)) if &**files[0].name() == "bill.pdf"
        ));
        assert_eq!(back.unused, 0);
    }
}

#[test]
fn what_a_format_cannot_keep_is_listed() {
    let missing = PageId::new();
    let mut tinted = Block::paragraph("x");
    tinted.tint = Some(Tint::Text(Color::Red));
    let mut home = page(
        "Home",
        vec![
            tinted,
            Block::page(missing, "Elsewhere", PageRole::Link),
            Block::new(BlockKind::Contents),
            Block::paragraph("a"),
            Block::paragraph("inside").at_depth(1),
        ],
    );
    home.comments = 3;
    home.note.icon = Some(PageIcon::Emoji("🎨".into()));
    let book = Book {
        pages: vec![home],
        ..Book::default()
    };
    let done = export(&book, Format::Markdown, &NoDrawing).unwrap();
    assert_eq!(
        done.lost,
        [
            (Lost::Colors, 1),
            (Lost::Indents, 1),
            (Lost::Comments, 3),
            (Lost::Contents, 1),
            (Lost::PageLinks, 1),
            (Lost::IconsAndCovers, 1),
        ]
    );
    let done = export(&book, Format::OneHtml, &NoDrawing).unwrap();
    assert_eq!(done.files.len(), 1);
}

#[test]
fn an_export_never_replaces_files() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("Home.md"), "mine").unwrap();
    let book = Book {
        pages: vec![page("Home", vec![Block::paragraph("x")])],
        ..Book::default()
    };
    let mut done = export(&book, Format::Markdown, &NoDrawing).unwrap();
    let path = done.write(folder.path(), &|_| PathBuf::new()).unwrap();
    assert_eq!(path, folder.path().join("Tars export").join("Home.md"));
    let mine = fs::read_to_string(folder.path().join("Home.md")).unwrap();
    assert_eq!(mine, "mine");
}

fn write_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files {
        zip.start_file(*name, SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

const HOME: &str = "0123456789abcdef0123456789abcdef";
const TASK: &str = "1123456789abcdef0123456789abcdef";
const SUB: &str = "2123456789abcdef0123456789abcdef";

#[test]
fn a_notion_export_is_read_with_its_pages_and_databases() {
    let home = format!(
        "# Home\n\nHello **you**, see [Sub page](Home%20{HOME}/Sub%20page%20{SUB}.md)\n\n\
         [Sub page](Home%20{HOME}/Sub%20page%20{SUB}.md)\n\n\
         ![cat.png](Home%20{HOME}/cat.png)\n\n[Tasks](Home%20{HOME}/Tasks%20{TASK}.csv)\n\n\
         [there](https://www.notion.so/Sub-page-{SUB}?pvs=21)\n\n\
         <aside>\n💡 Tip\n\n</aside>\n"
    );
    let row = "# Buy milk\n\nStatus: Done\nParts: Butter (Butter%20x.md)\n\nBody\n";
    let inner = write_zip(&[
        (&format!("Home {HOME}.md"), home.as_bytes()),
        (
            &format!("Home {HOME}/Sub page {SUB}.md"),
            b"# Sub page\n\nDeep\n",
        ),
        (&format!("Home {HOME}/cat.png"), b"png"),
        (
            &format!("Home {HOME}/Tasks {TASK}.csv"),
            "Name,Status\nBuy milk,Done\n".as_bytes(),
        ),
        (
            &format!("Home {HOME}/Tasks {TASK}_all.csv"),
            "\u{feff}Name,Status,Parts\nBuy milk,Done,\"Butter (Butter%20x.md)\"\nSleep,Done,\n"
                .as_bytes(),
        ),
        (
            &format!("Home {HOME}/Tasks/Buy milk {TASK}.md"),
            row.as_bytes(),
        ),
        ("../outside.md", b"# No"),
    ]);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Export-abc.zip");
    fs::write(&path, write_zip(&[("Export-abc-Part-1.zip", &inner)])).unwrap();
    let kept = Kept::new();
    let back = kept.import(ImportKind::Zip, &path);
    let titles: Vec<_> = back.pages.iter().map(|page| &*page.title).collect();
    assert_eq!(titles, ["Home", "Sub page", "Tasks", "Buy milk", "Sleep"]);
    let [home, sub, tasks, milk, sleep] = &back.pages[..] else {
        unreachable!("there are five")
    };
    assert_eq!((home.parent, home.folder), (None, Some(0)));
    assert_eq!((sub.parent, tasks.parent), (Some(home.id), Some(home.id)));
    assert_eq!(
        (milk.parent, sleep.parent),
        (Some(tasks.id), Some(tasks.id))
    );
    assert_eq!(text_for_other_apps(&milk.blocks), "Body");
    let kinds: Vec<_> = home.blocks.iter().map(|block| block.sub_page()).collect();
    assert_eq!(kinds[..4], [None, Some(sub.id), None, Some(tasks.id)]);
    let mention = home.blocks[0].text().unwrap().mentions().next();
    assert!(matches!(mention, Some(Mention::Page { link, .. }) if link.page == sub.id));
    let there = home.blocks[4].text().unwrap().link_at(0).unwrap().1;
    assert_eq!(*there, *PageLink::page(sub.id).to_string());
    assert!(matches!(
        home.blocks[5].text_kind(),
        Some(TextKind::Callout { icon }) if &**icon == "💡"
    ));
    let NewKind::Database(schema) = &tasks.kind else {
        panic!("not a database");
    };
    let names: Vec<_> = schema.live().map(|one| &*one.name).collect();
    assert_eq!(names, ["Name", "Status", "Parts"]);
    assert_eq!(*kept.files.lock().unwrap(), ["cat.png"]);
}

#[test]
fn an_obsidian_vault_keeps_folders_links_and_tags() {
    let vault = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| {
        let path = vault.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    write(".obsidian/app.json", "{}");
    write(
        "Work/Plan.md",
        "---\ntags: [work, big/idea]\naliases:\n  - The plan\n---\n# Goals\n\
         See [[Ideas|my ideas]], [[Ideas#One]] and [[Nowhere]] #now\n\n![[pic.png|200]]\n\n\
         `#code [[x]]` a#b\n",
    );
    write("Ideas.md", "one\n\n> [!warning] Hot\n> Very\n");
    write("Files/pic.png", "png");
    write("Files/unused.bin", "x");
    let kept = Kept::new();
    let back = kept.import(ImportKind::Folder, vault.path());
    assert_eq!(back.unused, 1);
    let folders: Vec<_> = back
        .folders
        .iter()
        .skip(1)
        .map(|one| (&*one.name, one.parent))
        .collect();
    assert_eq!(folders, [("Work", Some(0))]);
    let page = |title: &str| back.pages.iter().find(|page| page.title == title).unwrap();
    let (plan, ideas) = (page("Plan"), page("Ideas"));
    assert_eq!((plan.folder, ideas.folder), (Some(1), Some(0)));
    assert_eq!(
        text_for_other_apps(&plan.blocks[..4]),
        "#work #big-idea\n- Properties\n    - aliases: The plan\n# Goals"
    );
    let line = plan.blocks[4].text().unwrap();
    assert_eq!(line.to_text(), "See my ideas, Ideas and Nowhere #now");
    let kinds: Vec<_> = line.mentions().collect();
    assert!(matches!(
        kinds[..],
        [
            Mention::Page { .. },
            Mention::NoPage { .. },
            Mention::Tag(_)
        ]
    ));
    assert!(matches!(&plan.blocks[5].kind, BlockKind::Media(media) if media.file.is_some()));
    assert_eq!(plan.blocks[6].text().unwrap().mentions().count(), 0);
    assert!(matches!(
        ideas.blocks[1].text_kind(),
        Some(TextKind::Callout { .. })
    ));
}

#[test]
fn single_files_are_read_by_their_kind() {
    let folder = tempfile::tempdir().unwrap();
    let kept = Kept::new();
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.path().join(name);
        fs::write(&path, bytes).unwrap();
        path
    };
    let wide: Vec<u8> = "\u{feff}é\r\nzwei"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let page = &kept
        .import(ImportKind::Files, &write("Notes.txt", &wide))
        .pages[0];
    assert_eq!((&*page.title, page.folder), ("Notes", None));
    assert_eq!(text_for_other_apps(&page.blocks), "é\nzwei");
    let page = &kept
        .import(ImportKind::Files, &write("Old.txt", b"caf\xe9 \x80"))
        .pages[0];
    assert_eq!(text_for_other_apps(&page.blocks), "café €");

    let (header, rows) = read_table("Name;Price\nTea;1,5\n;\n".as_bytes()).unwrap();
    assert_eq!(
        (header, rows.len()),
        (vec!["Name".into(), "Price".into()], 1)
    );
    let empty = kept.import(ImportKind::Files, &write("Empty.csv", b""));
    assert!(matches!(empty.pages[0].kind, NewKind::Database(_)));
}

#[test]
fn word_documents_keep_text_lists_tables_and_pictures() {
    let paragraph = |look: &str, runs: &str| format!("<w:p><w:pPr>{look}</w:pPr>{runs}</w:p>");
    let run = |look: &str, text: &str| {
        format!("<w:r><w:rPr>{look}</w:rPr><w:t xml:space=\"preserve\">{text}</w:t></w:r>")
    };
    let item = |level: u8, list: u8, text: &str| {
        paragraph(
            &format!("<w:numPr><w:ilvl w:val=\"{level}\"/><w:numId w:val=\"{list}\"/></w:numPr>"),
            &run("", text),
        )
    };
    let cell = |look: &str, text: &str| {
        format!(
            "<w:tc><w:tcPr>{look}</w:tcPr>{}</w:tc>",
            paragraph("", &run("", text))
        )
    };
    let body = [
        paragraph("<w:pStyle w:val=\"T\"/>", &run("", "Report")),
        paragraph("<w:pStyle w:val=\"H\"/>", &run("", "Part one")),
        paragraph(
            "",
            &format!(
                "{}{}<w:hyperlink r:id=\"r1\">{}</w:hyperlink><w:del>{}</w:del>",
                run("", "Fish &amp; "),
                run("<w:b/><w:i w:val=\"0\"/>", "chips"),
                run("<w:u w:val=\"single\"/>", " here"),
                run("", "gone")
            ),
        ),
        item(0, 1, "a"),
        item(1, 1, "b"),
        item(0, 2, "one"),
        paragraph("", &run("", "☒ done")),
        "<w:p><w:r><w:drawing><wp:inline><wp:docPr descr=\"A cat\"/><a:blip r:embed=\"r2\"/>\
         </wp:inline></w:drawing></w:r></w:p>"
            .into(),
        format!(
            "<w:tbl><w:tr><w:trPr><w:tblHeader/></w:trPr>{}</w:tr><w:tr>{}{}</w:tr>\
             <w:tr>{}{}</w:tr></w:tbl>",
            cell("<w:gridSpan w:val=\"2\"/>", "wide"),
            cell("<w:vMerge w:val=\"restart\"/>", "tall"),
            cell("", "1"),
            cell("<w:vMerge/>", ""),
            cell("", "2"),
        ),
    ];
    let document = format!(
        "<w:document><w:body>{}</w:body></w:document>",
        body.concat()
    );
    let bytes = write_zip(&[
        ("word/document.xml", document.as_bytes()),
        (
            "word/_rels/document.xml.rels",
            b"<Relationships><Relationship Id=\"r1\" Target=\"https://a.b/\"/>\
              <Relationship Id=\"r2\" Target=\"media/image1.png\"/></Relationships>",
        ),
        (
            "word/styles.xml",
            b"<w:styles><w:style w:styleId=\"T\"><w:name w:val=\"Title\"/></w:style>\
              <w:style w:styleId=\"H\"><w:name w:val=\"heading 2\"/></w:style></w:styles>",
        ),
        (
            "word/numbering.xml",
            b"<w:numbering><w:abstractNum w:abstractNumId=\"7\"><w:lvl><w:numFmt w:val=\"bullet\"/>\
              </w:lvl><w:lvl><w:numFmt w:val=\"bullet\"/></w:lvl></w:abstractNum>\
              <w:abstractNum w:abstractNumId=\"8\"><w:lvl><w:numFmt w:val=\"decimal\"/></w:lvl>\
              </w:abstractNum><w:num w:numId=\"1\"><w:abstractNumId w:val=\"7\"/></w:num>\
              <w:num w:numId=\"2\"><w:abstractNumId w:val=\"8\"/></w:num></w:numbering>",
        ),
        ("word/media/image1.png", b"png"),
    ]);
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("report.docx");
    fs::write(&path, bytes).unwrap();
    let kept = Kept::new();
    let back = kept.import(ImportKind::Files, &path);
    let page = &back.pages[0];
    assert_eq!(page.title, "Report");
    let text = page.blocks[1].text().unwrap();
    assert_eq!(text.as_str(), "Fish & chips here");
    assert_eq!(&*text.link_at(13).unwrap().1, "https://a.b/");
    assert_eq!(
        text_for_other_apps(&page.blocks[..6]),
        "## Part one\nFish & chips here\n- a\n    - b\n1. one\n- [x] done"
    );
    assert!(matches!(
        &page.blocks[6].kind,
        BlockKind::Media(media) if media.alt.as_deref() == Some("A cat")
    ));
    assert!(matches!(&page.blocks[7].kind, BlockKind::Table(table) if table.header_row));
    let spans: Vec<_> = page.blocks[8..]
        .iter()
        .filter(|block| block.span() != Span::ONE)
        .map(|block| (block.span().columns, block.span().rows))
        .collect();
    assert_eq!(spans, [(2, 1), (1, 2)]);

    fs::write(&path, b"not a document").unwrap();
    let keep = |_: &str, _: &[u8]| None;
    let read = import(ImportKind::Files, &[path], TODAY, &keep);
    assert!(matches!(read, Err(TransferError::Nothing)));
}

#[test]
fn folders_survive_an_export_of_all_notes() {
    let folder = |name: &str, parent| NewFolder {
        name: name.into(),
        parent,
    };
    let put = |mut page: ExportPage, folder| {
        page.folder = folder;
        page
    };
    let work = page("Work", vec![Block::paragraph("in no folder")]);
    let child = inside(page("Child", vec![Block::paragraph("a")]), &work);
    let link = Mention::Page {
        link: PageLink::page(child.note.id),
        title: "Child".into(),
    };
    let link = RichText::mention(link, &Style::default());
    let deep = page("Deep", vec![Block::paragraph(link)]);
    let book = Book {
        pages: vec![
            work,
            child,
            put(deep, Some(1)),
            put(page("Plan", Vec::new()), Some(0)),
        ],
        folders: vec![folder("Work", None), folder("2026: old?", Some(0))],
    };
    let kept = Kept::new();
    let out = tempfile::tempdir().unwrap();
    let mut done = export(&book, Format::Markdown, &NoDrawing).unwrap();
    assert_eq!(
        done.write(out.path(), &|_| PathBuf::new()).unwrap(),
        out.path()
    );
    let back = kept.import(ImportKind::Folder, out.path());
    let names: Vec<_> = back
        .folders
        .iter()
        .map(|folder| (&*folder.name, folder.parent))
        .collect();
    // The first one is the folder that was chosen.
    assert_eq!(
        names[1..],
        [("Work", Some(0)), ("2026_ old_", Some(1))],
        "{names:?}"
    );
    let find = |title: &str| back.pages.iter().find(|page| page.title == title).unwrap();
    assert_eq!(find("Child").parent, Some(find("Work").id));
    assert_eq!(
        (find("Plan").folder, find("Deep").folder),
        (Some(1), Some(2))
    );
    let links = tars_core::PageFacts::new(&find("Deep").blocks).links;
    assert_eq!(links[0].to.unwrap().page, find("Child").id);
}
