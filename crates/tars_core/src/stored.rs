use serde::{Deserialize, Serialize};

use crate::{
    Block, BlockId, BlockKind, Level, PageId, PageRole, RichText, TextKind, Tint,
    block::DEFAULT_ICON,
};

/// Version 1 had no formatting. Version 2 added `formats`. Version 3 added every
/// kind of block except paragraphs, and colours. Version 4 added mentions and
/// blocks that are pages.
const VERSION: u32 = 4;
const DIVIDER: &str = "divider";
const SUB_PAGE: &str = "page";
const PAGE_LINK: &str = "page_link";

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

#[derive(Serialize, Deserialize)]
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
            level: None,
            checked: None,
            open: None,
            icon: None,
            page: None,
            title: None,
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
            BlockKind::Page { page, title, role } => {
                body.page = Some(page.to_string());
                body.title = Some(title.to_string());
                match role {
                    PageRole::SubPage => SUB_PAGE,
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
    if kind == DIVIDER {
        return Some(BlockKind::Divider);
    }
    let role = match kind {
        SUB_PAGE => Some(PageRole::SubPage),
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
        for role in [PageRole::SubPage, PageRole::Link] {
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
                label: "Tomorrow".into(),
            },
            Mention::Tag("work".parse().unwrap()),
        ] {
            line.append(&RichText::mention(mention, &Style::default()));
        }
        let block = Block::paragraph(line);
        assert_eq!(read_back(&block), block);
    }

    #[test]
    fn what_cannot_be_read_is_kept_unchanged() {
        for (kind, body) in [
            ("hologram", r#"{"v":3,"text":"a"}"#),
            ("paragraph", r#"{"v":5,"text":"a"}"#),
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
