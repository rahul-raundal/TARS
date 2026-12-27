use serde::{Deserialize, Serialize};

use crate::{
    Block, BlockId, BlockKind, Bookmark, CodeView, Embed, Level, Media, PageId, PageRole, RichText,
    Span, SyncId, SyncRole, Table, TextKind, Tint, block::DEFAULT_ICON,
};

/// Version 1 had no formatting. Version 2 added `formats`. Version 3 added every
/// kind of block except paragraphs, and colours. Version 4 added mentions and
/// blocks that are pages. Version 5 added tables, columns, synced blocks, code,
/// captions, pictures, files, bookmarks, contents and breadcrumbs.
/// Version 6 added databases inside a page. Version 7 added buttons. Version 8
/// added times, reminders, custom emoji and text with comments.
const VERSION: u32 = 8;
const DIVIDER: &str = "divider";
const SUB_PAGE: &str = "page";
const PAGE_LINK: &str = "page_link";
const DATABASE: &str = "database";
const COLUMNS: &str = "columns";
const COLUMN: &str = "column";
const TABLE: &str = "table";
const ROW: &str = "table_row";
const SYNCED: &str = "synced";
const CONTENTS: &str = "contents";
const BREADCRUMB: &str = "breadcrumb";
const MEDIA: &str = "media";
const BOOKMARK: &str = "bookmark";
const EMBED: &str = "embed";
const EQUATION: &str = "equation";
const BUTTON: &str = "button";

/// A block as it is written in the database and on the clipboard. The ID is kept
/// separately.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StoredBlock {
    pub kind: String,
    #[serde(default)]
    pub depth: usize,
    /// JSON.
    pub body: String,
}

#[derive(Default, Serialize, Deserialize)]
struct Body {
    v: u32,
    #[serde(flatten)]
    text: Option<RichText>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<Tint>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    level: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checked: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    open: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    page: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    /// How wide a column is compared with the others.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    share: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    table: Option<StoredTable>,
    /// How many columns and rows a merged cell covers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    span: Option<(usize, usize)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sync: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    original: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    wrap: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media: Option<Media>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bookmark: Option<Bookmark>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    embed: Option<Embed>,
    /// A formula in LaTeX.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    /// How a diagram is shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    view: Option<StoredView>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum StoredView {
    Code,
    Preview,
    Split,
}

#[derive(Serialize, Deserialize)]
struct StoredTable {
    widths: Vec<u32>,
    #[serde(default)]
    header_row: bool,
    #[serde(default)]
    header_column: bool,
    #[serde(default)]
    fit_width: bool,
}

impl StoredBlock {
    /// # Errors
    ///
    /// If the body can't be written as JSON.
    pub fn new(block: &Block) -> serde_json::Result<Self> {
        let mut body = Body {
            v: VERSION,
            text: block.text().cloned(),
            color: block.tint,
            ..Body::default()
        };
        let kind = match &block.kind {
            BlockKind::Unknown { kind, body } => {
                return Ok(Self {
                    kind: kind.clone(),
                    depth: block.depth,
                    body: body.clone(),
                });
            }
            BlockKind::Divider => DIVIDER,
            BlockKind::Columns => COLUMNS,
            BlockKind::Column { share } => {
                body.share = Some(*share);
                COLUMN
            }
            BlockKind::Table(table) => {
                body.table = Some(StoredTable {
                    widths: table.widths.clone(),
                    header_row: table.header_row,
                    header_column: table.header_column,
                    fit_width: table.fit_width,
                });
                TABLE
            }
            BlockKind::Row => ROW,
            BlockKind::Synced { sync, role } => {
                body.sync = Some(sync.to_string());
                body.original = Some(*role == SyncRole::Original);
                SYNCED
            }
            BlockKind::Contents => CONTENTS,
            BlockKind::Breadcrumb => BREADCRUMB,
            BlockKind::Media(media) => {
                body.media = Some(media.as_ref().clone());
                MEDIA
            }
            BlockKind::Bookmark(bookmark) => {
                body.bookmark = Some(bookmark.as_ref().clone());
                BOOKMARK
            }
            BlockKind::Embed(embed) => {
                body.embed = Some(embed.as_ref().clone());
                EMBED
            }
            BlockKind::Equation(source) => {
                body.source = Some(source.to_string());
                EQUATION
            }
            BlockKind::Button(steps) => {
                body.source = Some(steps.to_string());
                BUTTON
            }
            BlockKind::Page { page, title, role } => {
                body.page = Some(page.to_string());
                body.title = Some(title.to_string());
                match role {
                    PageRole::SubPage => SUB_PAGE,
                    PageRole::Inline => DATABASE,
                    PageRole::Link => PAGE_LINK,
                }
            }
            BlockKind::Text { kind, .. } => match kind {
                TextKind::Paragraph => "paragraph",
                TextKind::Heading(level) => {
                    body.level = Some(level.number());
                    "heading"
                }
                TextKind::ToggleHeading { level, open } => {
                    body.level = Some(level.number());
                    body.open = Some(*open);
                    "heading"
                }
                TextKind::Bullet => "bullet",
                TextKind::Number => "number",
                TextKind::ToDo { checked } => {
                    body.checked = Some(*checked);
                    "to_do"
                }
                TextKind::Toggle { open } => {
                    body.open = Some(*open);
                    "toggle"
                }
                TextKind::Quote => "quote",
                TextKind::Callout { icon } => {
                    body.icon = Some(icon.to_string());
                    "callout"
                }
                TextKind::Code {
                    language,
                    wrap,
                    view,
                } => {
                    body.language = Some(language.to_string());
                    body.wrap = Some(*wrap);
                    body.view = Some(match view {
                        CodeView::Code => StoredView::Code,
                        CodeView::Preview => StoredView::Preview,
                        CodeView::Split => StoredView::Split,
                    });
                    "code"
                }
                TextKind::Cell(span) => {
                    body.span = (*span != Span::ONE).then_some((span.columns, span.rows));
                    "cell"
                }
                TextKind::Caption => "caption",
            },
        };
        Ok(Self {
            kind: kind.to_owned(),
            depth: block.depth,
            body: serde_json::to_string(&body)?,
        })
    }

    /// Never fails: what this version can't read is kept as it is.
    pub fn into_block(self, id: BlockId) -> Block {
        let body = serde_json::from_str::<Body>(&self.body)
            .ok()
            .filter(|body| (1..=VERSION).contains(&body.v));
        let tint = body.as_ref().and_then(|body| body.color);
        let kind = match body.and_then(|body| read(&self.kind, body)) {
            Some(kind) => kind,
            None => BlockKind::Unknown {
                kind: self.kind,
                body: self.body,
            },
        };
        Block {
            id,
            depth: self.depth,
            tint,
            kind,
        }
    }
}

/// `None` if a needed part is missing or not understood.
fn read(kind: &str, body: Body) -> Option<BlockKind> {
    match kind {
        DIVIDER => return Some(BlockKind::Divider),
        COLUMNS => return Some(BlockKind::Columns),
        COLUMN => return Some(BlockKind::Column { share: body.share? }),
        ROW => return Some(BlockKind::Row),
        CONTENTS => return Some(BlockKind::Contents),
        BREADCRUMB => return Some(BlockKind::Breadcrumb),
        MEDIA => return Some(BlockKind::Media(Box::new(body.media?))),
        BOOKMARK => return Some(BlockKind::Bookmark(Box::new(body.bookmark?))),
        EMBED => return Some(BlockKind::Embed(Box::new(body.embed?))),
        EQUATION => return Some(BlockKind::Equation(body.source?.into())),
        BUTTON => return Some(BlockKind::Button(body.source?.into())),
        TABLE => {
            let table = body.table?;
            return Some(BlockKind::Table(Table {
                widths: table.widths,
                header_row: table.header_row,
                header_column: table.header_column,
                fit_width: table.fit_width,
            }));
        }
        SYNCED => {
            let sync: SyncId = body.sync?.parse().ok()?;
            let role = if body.original? {
                SyncRole::Original
            } else {
                SyncRole::Copy
            };
            return Some(BlockKind::Synced { sync, role });
        }
        _ => {}
    }
    let role = match kind {
        SUB_PAGE => Some(PageRole::SubPage),
        DATABASE => Some(PageRole::Inline),
        PAGE_LINK => Some(PageRole::Link),
        _ => None,
    };
    if let Some(role) = role {
        let page: PageId = body.page?.parse().ok()?;
        return Some(BlockKind::Page {
            page,
            title: body.title?.into(),
            role,
        });
    }
    let level = match body.level {
        Some(level @ 1..=3) => Some(Level::from_number(level)),
        Some(_) => return None,
        None => None,
    };
    let kind = match kind {
        "paragraph" => TextKind::Paragraph,
        "heading" => match body.open {
            Some(open) => TextKind::ToggleHeading {
                level: level?,
                open,
            },
            None => TextKind::Heading(level?),
        },
        "bullet" => TextKind::Bullet,
        "number" => TextKind::Number,
        "to_do" => TextKind::ToDo {
            checked: body.checked?,
        },
        "toggle" => TextKind::Toggle { open: body.open? },
        "quote" => TextKind::Quote,
        "callout" => TextKind::Callout {
            icon: body.icon.as_deref().unwrap_or(DEFAULT_ICON).into(),
        },
        "code" => TextKind::Code {
            language: body.language?.into(),
            wrap: body.wrap?,
            view: body.view.map_or(CodeView::Split, |view| match view {
                StoredView::Code => CodeView::Code,
                StoredView::Preview => CodeView::Preview,
                StoredView::Split => CodeView::Split,
            }),
        },
        "cell" => TextKind::Cell(body.span.map_or(Span::ONE, |(columns, rows)| Span {
            columns: columns.max(1),
            rows: rows.max(1),
        })),
        "caption" => TextKind::Caption,
        _ => return None,
    };
    Some(BlockKind::Text {
        kind,
        text: body.text?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Mark, Mention, PageLink, Style};

    fn read_back(block: &Block) -> Block {
        StoredBlock::new(block).unwrap().into_block(block.id)
    }

    #[test]
    fn every_kind_survives_saving() {
        let mut style = Style {
            tint: Some(Tint::Background(Color::Pink)),
            ..Style::default()
        };
        style.marks.set(Mark::Bold, true);
        let kinds = [
            TextKind::Paragraph,
            TextKind::Heading(Level::Three),
            TextKind::ToggleHeading {
                level: Level::One,
                open: false,
            },
            TextKind::Bullet,
            TextKind::Number,
            TextKind::ToDo { checked: true },
            TextKind::Toggle { open: true },
            TextKind::Quote,
            TextKind::Callout {
                icon: "🔥".into()
            },
        ];
        for kind in kinds {
            let mut block = Block::text_block(kind, RichText::styled("नोट 🙂", &style)).at_depth(3);
            block.tint = Some(Tint::Text(Color::Red));
            assert_eq!(read_back(&block), block);
        }
        let divider = Block::divider().at_depth(1);
        assert_eq!(read_back(&divider), divider);
        let button = Block::new(BlockKind::Button(r#"{"label":"नया"}"#.into()));
        assert_eq!(read_back(&button), button);
        for role in [PageRole::SubPage, PageRole::Inline, PageRole::Link] {
            let page = Block::page(PageId::new(), "नोट", role).at_depth(1);
            assert_eq!(read_back(&page), page);
        }
    }

    #[test]
    fn every_mention_survives_saving() {
        let link = PageLink {
            page: PageId::new(),
            block: Some(BlockId::new()),
        };
        let mut line = RichText::from("a ");
        for mention in [
            Mention::Page {
                link,
                title: "Plan".into(),
            },
            Mention::NoPage {
                title: "Later".into(),
            },
            Mention::Date {
                date: jiff::civil::date(2026, 12, 27),
                label: "Tomorrow 09:30".into(),
                time: Some(jiff::civil::time(9, 30, 0, 0)),
                remind: Some(crate::Remind(60)),
            },
            Mention::Emoji {
                name: "cat".into(),
                hash: "0".repeat(64).parse().unwrap(),
            },
            Mention::Tag("work".parse().unwrap()),
        ] {
            line.append(&RichText::mention(mention, &Style::default()));
        }
        let commented = Style {
            comment: Some(crate::CommentId::new()),
            ..Style::default()
        };
        line.append(&RichText::styled("noted", &commented));
        let block = Block::paragraph(line);
        assert_eq!(read_back(&block), block);
    }

    #[test]
    fn what_cannot_be_read_is_kept_unchanged() {
        for (kind, body) in [
            ("hologram", r#"{"v":3,"text":"a"}"#),
            ("paragraph", r#"{"v":9,"text":"a"}"#),
            ("page", r#"{"v":4,"page":"x","title":"a"}"#),
            (
                "paragraph",
                r#"{"v":4,"text":"a","formats":[{"start":0,"end":1,"mention":{"tag":"b"}}]}"#,
            ),
            ("paragraph", r#"{"v":3,"text":"a","color":"mauve"}"#),
            ("paragraph", r#"{"v":3}"#),
            (
                "paragraph",
                r#"{"v":3,"text":"a","formats":[{"start":0,"end":1,"glow":1}]}"#,
            ),
            (
                "paragraph",
                r#"{"v":2,"text":"abc","formats":[{"start":0,"end":9,"marks":["bold"]}]}"#,
            ),
            (
                "paragraph",
                r#"{"v":2,"text":"é","formats":[{"start":1,"end":2,"marks":["bold"]}]}"#,
            ),
            (
                "paragraph",
                r#"{"v":2,"text":"abc","formats":[{"start":1,"end":2},{"start":0,"end":1}]}"#,
            ),
            ("heading", r#"{"v":3,"text":"a","level":9}"#),
            ("to_do", r#"{"v":3,"text":"a"}"#),
        ] {
            let stored = StoredBlock {
                kind: kind.into(),
                depth: 2,
                body: body.into(),
            };
            let block = stored.clone().into_block(BlockId::new());
            assert!(matches!(block.kind, BlockKind::Unknown { .. }), "{body}");
            assert_eq!(StoredBlock::new(&block).unwrap(), stored);
        }
    }

    #[test]
    fn older_versions_still_open() {
        for body in [r#"{"v":1,"text":"old"}"#, r#"{"v":2,"text":"old"}"#] {
            let stored = StoredBlock {
                kind: "paragraph".into(),
                depth: 0,
                body: body.into(),
            };
            let block = stored.into_block(BlockId::new());
            assert_eq!(block.text(), Some(&RichText::from("old")));
        }
    }
}
