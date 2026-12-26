use gpui::{App, ClipboardItem, Global};
use serde::{Deserialize, Serialize};
use tars_core::{
    Block, BlockId, BlockKind, Fragment, MENTION, RichText, StoredBlock, Style, TextKind,
    from_html, from_markdown, looks_like_markdown, text_for_other_apps,
};

const VERSION: u32 = 2;

/// What Tars copied, stored beside the plain text that other apps read.
#[derive(Serialize, Deserialize)]
struct Copied {
    tars: u32,
    #[serde(flatten)]
    content: Content,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Content {
    Text(RichText),
    Blocks(Vec<StoredBlock>),
}

/// What can be pasted.
pub(crate) enum Pasted {
    Fragment(Fragment),
    /// Plain text, one item for each line.
    Lines(Vec<RichText>),
}

impl Pasted {
    pub(crate) fn into_blocks(self) -> Vec<Block> {
        match self {
            Self::Fragment(Fragment::Blocks(blocks)) => blocks,
            Self::Fragment(Fragment::Text(text)) => vec![Block::paragraph(text)],
            Self::Lines(lines) => lines.into_iter().map(Block::paragraph).collect(),
        }
    }
}

/// Reads web content from the clipboard, which GPUI can't do.
struct HtmlReader(Box<dyn Fn() -> Option<String>>);

impl Global for HtmlReader {}

/// Sets how to read web content from the clipboard. Without this, only plain
/// text is pasted from other apps.
pub fn set_html_reader(cx: &mut App, read: impl Fn() -> Option<String> + 'static) {
    cx.set_global(HtmlReader(Box::new(read)));
}

pub(crate) fn write(fragment: Fragment) -> ClipboardItem {
    let (text, content) = match fragment {
        Fragment::Text(text) => (text.to_text().into_owned(), Content::Text(text)),
        Fragment::Blocks(blocks) => {
            let text = text_for_other_apps(&blocks);
            let stored: Result<_, _> = blocks.iter().map(StoredBlock::new).collect();
            match stored {
                Ok(stored) => (text, Content::Blocks(stored)),
                Err(error) => {
                    tracing::error!("copied without formatting: {error}");
                    return ClipboardItem::new_string(text);
                }
            }
        }
    };
    let copied = Copied {
        tars: VERSION,
        content,
    };
    ClipboardItem::new_string_with_json_metadata(text, copied)
}

pub(crate) fn read(item: &ClipboardItem, cx: &App) -> Option<Pasted> {
    let copied = item
        .metadata()
        // Other apps' metadata fails to parse, which is expected.
        .and_then(|metadata| serde_json::from_str::<Copied>(metadata).ok())
        .filter(|copied| copied.tars == VERSION);
    if let Some(copied) = copied {
        return Some(Pasted::Fragment(match copied.content {
            Content::Text(text) => Fragment::Text(text),
            Content::Blocks(blocks) => Fragment::Blocks(
                blocks
                    .into_iter()
                    .map(|block| block.into_block(BlockId::new()))
                    .filter(|block| !matches!(block.kind, BlockKind::Unknown { .. }))
                    .collect(),
            ),
        }));
    }
    let web = cx
        .try_global::<HtmlReader>()
        .and_then(|reader| from_html(&(reader.0)()?));
    let text = item.text().filter(|text| !text.is_empty());
    let blocks = web
        // Many apps copy Markdown as a web page of plain lines.
        .filter(|blocks| !is_plain(blocks) || !text.as_deref().is_some_and(looks_like_markdown))
        .or_else(|| {
            let text = text.as_deref().filter(|text| looks_like_markdown(text))?;
            from_markdown(text)
        });
    match blocks {
        Some(blocks) => Some(Pasted::Fragment(Fragment::Blocks(blocks))),
        None => Some(Pasted::Lines(lines(&text?, &Style::default()))),
    }
}

fn is_plain(blocks: &[Block]) -> bool {
    blocks.iter().all(|block| {
        block.text_kind() == Some(&TextKind::Paragraph)
            && block
                .text()
                .is_none_or(|text| text.runs().all(|(_, style)| *style == Style::default()))
    })
}

pub(crate) fn read_plain(item: &ClipboardItem, style: &Style) -> Option<Vec<RichText>> {
    let text = item.text().filter(|text| !text.is_empty())?;
    Some(lines(&text, style))
}

/// Splits text from outside into blocks, without characters that can't be shown.
pub(crate) fn lines(text: &str, style: &Style) -> Vec<RichText> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    text.split('\n')
        .map(|line| {
            let line: String = line
                .chars()
                // The mention character means nothing in text from outside.
                .filter(|char| (!char.is_control() || *char == '\t') && *char != MENTION)
                .collect();
            RichText::styled(&line, style)
        })
        .collect()
}
