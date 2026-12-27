//! What addresses in a document from another app lead to.

use std::sync::Arc;

use crate::{Block, BlockKind, Media, RichText, StoredFile, Style, TextKind, normalize_link};

/// Knows the files that belong to a document.
pub trait Resolver {
    /// A picture or file that comes with the document, now kept with the notes.
    fn file(&self, address: &str) -> Option<StoredFile>;

    /// What a link in the document should lead to in Tars.
    fn link(&self, address: &str) -> Option<Arc<str>>;
}

/// For text that comes alone, such as from the clipboard.
#[derive(Debug, Clone, Copy)]
pub struct WebOnly;

impl Resolver for WebOnly {
    fn file(&self, _: &str) -> Option<StoredFile> {
        None
    }

    fn link(&self, address: &str) -> Option<Arc<str>> {
        normalize_link(address).map(Into::into)
    }
}

/// A picture or file as blocks, with the text under it.
pub(crate) fn media_blocks(
    resolver: &dyn Resolver,
    address: &str,
    alt: Option<&str>,
    caption: Option<RichText>,
) -> Option<Vec<Block>> {
    let file = resolver.file(address)?;
    let mut media = Media::of(file);
    let name = media.file.as_ref().map(|file| file.name.clone());
    media.alt = alt
        .map(str::trim)
        .filter(|alt| !alt.is_empty() && Some(*alt) != name.as_deref())
        .map(Into::into);
    let caption = caption.filter(|caption| !caption.as_str().trim().is_empty());
    let caption = caption.map(|caption| Block::text_block(TextKind::Caption, caption).at_depth(1));
    Some(
        std::iter::once(Block::media(media))
            .chain(caption)
            .collect(),
    )
}

/// Text that stands for a picture that isn't there: a link to it if it is on
/// the web.
pub(crate) fn picture_link(
    resolver: &dyn Resolver,
    address: &str,
    alt: Option<&str>,
    style: &Style,
) -> Option<(String, Style)> {
    let link = resolver.link(address);
    let alt = alt.map(str::trim).filter(|alt| !alt.is_empty());
    if link.is_none() && alt.is_none() {
        return None;
    }
    let style = Style {
        link: link.or_else(|| style.link.clone()),
        ..style.clone()
    };
    Some((alt.unwrap_or("Image").to_owned(), style))
}

/// A first emoji, which other apps put before the text of a callout.
pub(crate) fn split_icon(text: &RichText) -> (Option<String>, RichText) {
    use unicode_segmentation::UnicodeSegmentation as _;
    let first = text.as_str().graphemes(true).next().unwrap_or_default();
    // Letters, digits and signs of every script are below these.
    let is_emoji = first.chars().next().is_some_and(|char| {
        matches!(
            char,
            '\u{203c}' | '\u{2049}' | '\u{2139}' | '\u{2190}'
                ..='\u{2bff}' | '\u{3030}' | '\u{303d}'
        ) || char >= '\u{1f000}'
            || first.contains('\u{fe0f}')
    });
    if !is_emoji {
        return (None, text.clone());
    }
    let rest = &text.as_str()[first.len()..];
    let start = text.len() - rest.trim_start().len();
    (Some(first.to_owned()), text.slice(start..text.len()))
}

/// A callout with the blocks that were read inside it. Its text is the first
/// paragraph.
pub(crate) fn callout(mut inside: Vec<Block>, depth: usize, out: &mut Vec<Block>) {
    let is_text = inside.first().is_some_and(|block| {
        block.depth == depth + 1 && block.text_kind() == Some(&TextKind::Paragraph)
    });
    let text = if is_text {
        match inside.remove(0).kind {
            BlockKind::Text { text, .. } => text,
            _ => RichText::default(),
        }
    } else {
        RichText::default()
    };
    let (icon, text) = split_icon(&text);
    let kind = icon.map_or_else(TextKind::callout, |icon| TextKind::Callout {
        icon: icon.into(),
    });
    out.push(Block::text_block(kind, text).at_depth(depth));
    // What was beside its first line may be deeper than anything around it now.
    out.extend(inside);
}
