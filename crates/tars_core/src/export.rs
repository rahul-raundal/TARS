//! Blocks as plain text for other apps, written like Markdown.

use crate::{Block, BlockKind, RichText, TextKind};

/// Text for other apps. Lists, headings, tables and code are written as in
/// Markdown.
pub fn text_for_other_apps(blocks: &[Block]) -> String {
    let mut lines = Vec::with_capacity(blocks.len());
    write(blocks, 0, &mut lines);
    lines.join("\n")
}

/// The first block and everything inside it.
fn first_whole(blocks: &[Block]) -> usize {
    let depth = blocks[0].depth;
    blocks[1..]
        .iter()
        .position(|block| block.depth <= depth)
        .map_or(blocks.len(), |inside| inside + 1)
}

fn write(mut blocks: &[Block], level: usize, lines: &mut Vec<String>) {
    let indent = "    ".repeat(level);
    // How many items the numbered list has so far.
    let mut count = 0;
    while !blocks.is_empty() {
        let (whole, rest) = blocks.split_at(first_whole(blocks));
        blocks = rest;
        let (block, inside) = (&whole[0], &whole[1..]);
        count = if block.text_kind() == Some(&TextKind::Number) {
            count + 1
        } else {
            0
        };
        let line = match &block.kind {
            BlockKind::Text { kind, text } => {
                let text = text.to_text().into_owned();
                match kind {
                    TextKind::Paragraph | TextKind::Cell(_) | TextKind::Caption => text,
                    TextKind::Heading(heading) | TextKind::ToggleHeading { level: heading, .. } => {
                        format!("{} {text}", "#".repeat(heading.number().into()))
                    }
                    TextKind::Bullet | TextKind::Toggle { .. } => format!("- {text}"),
                    TextKind::Number => format!("{count}. {text}"),
                    TextKind::ToDo { checked: true } => format!("- [x] {text}"),
                    TextKind::ToDo { checked: false } => format!("- [ ] {text}"),
                    TextKind::Quote => format!("> {text}"),
                    TextKind::Callout { icon } => format!("{icon} {text}"),
                    TextKind::Code { language, .. } => fenced(language, &text),
                }
            }
            BlockKind::Divider => "---".into(),
            BlockKind::Page { title, .. } => title.as_ref().into(),
            BlockKind::Media(media) => media
                .file
                .as_ref()
                .map(|file| file.name.as_ref().into())
                .unwrap_or_default(),
            BlockKind::Bookmark(bookmark) => bookmark.url.as_ref().into(),
            BlockKind::Embed(embed) => embed.url.as_ref().into(),
            BlockKind::Equation(source) => format!("$$\n{source}\n$$"),
            BlockKind::Table(_) => {
                write_table(inside, &indent, lines);
                continue;
            }
            // These only arrange other blocks.
            BlockKind::Columns
            | BlockKind::Column { .. }
            | BlockKind::Row
            | BlockKind::Synced { .. } => {
                write(inside, level, lines);
                continue;
            }
            BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => continue,
        };
        lines.push(format!("{indent}{line}"));
        write(inside, level + usize::from(!block.has_caption()), lines);
    }
}

/// Code between lines of backticks, more of them than the code has itself.
fn fenced(language: &str, code: &str) -> String {
    let longest = code
        .split(|char| char != '`')
        .map(str::len)
        .max()
        .unwrap_or_default();
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{language}\n{code}\n{fence}")
}

fn write_table(mut rows: &[Block], indent: &str, lines: &mut Vec<String>) {
    let mut is_first = true;
    while !rows.is_empty() {
        let (row, rest) = rows.split_at(first_whole(rows));
        rows = rest;
        let cells: Vec<_> = row
            .iter()
            .filter_map(Block::text)
            .map(RichText::to_text)
            .map(|text| text.replace('|', "\\|").replace('\n', " "))
            .collect();
        lines.push(format!("{indent}| {} |", cells.join(" | ")));
        if is_first {
            lines.push(format!("{indent}|{}", " --- |".repeat(cells.len())));
            is_first = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Level, Table};

    #[test]
    fn other_apps_get_lists_as_markdown() {
        let blocks = [
            Block::text_block(TextKind::Heading(Level::Two), "Plan"),
            Block::text_block(TextKind::Number, "one"),
            Block::text_block(TextKind::ToDo { checked: true }, "inside").at_depth(1),
            Block::text_block(TextKind::Number, "two"),
            Block::divider(),
            Block::text_block(TextKind::Number, "again"),
        ];
        assert_eq!(
            text_for_other_apps(&blocks),
            "## Plan\n1. one\n    - [x] inside\n2. two\n---\n1. again"
        );
    }

    #[test]
    fn a_table_becomes_a_markdown_table() {
        let blocks = [
            Block::new(BlockKind::Table(Table::new(2))),
            Block::new(BlockKind::Row).at_depth(1),
            Block::cell("a|b").at_depth(2),
            Block::cell("c").at_depth(2),
            Block::new(BlockKind::Row).at_depth(1),
            Block::cell("1\n2").at_depth(2),
            Block::cell("").at_depth(2),
            Block::paragraph("after"),
        ];
        assert_eq!(
            text_for_other_apps(&blocks),
            "| a\\|b | c |\n| --- | --- |\n| 1 2 |  |\nafter"
        );
    }

    #[test]
    fn columns_are_written_one_after_the_other() {
        let column = BlockKind::Column { share: 1 };
        let blocks = [
            Block::new(BlockKind::Columns),
            Block::new(column.clone()).at_depth(1),
            Block::text_block(TextKind::Bullet, "left").at_depth(2),
            Block::text_block(TextKind::Bullet, "inside").at_depth(3),
            Block::new(column).at_depth(1),
            Block::paragraph("right").at_depth(2),
        ];
        assert_eq!(text_for_other_apps(&blocks), "- left\n    - inside\nright");
    }

    #[test]
    fn code_with_backticks_gets_a_longer_fence() {
        let blocks = [Block::text_block(TextKind::code(), "a ``` b")];
        assert_eq!(text_for_other_apps(&blocks), "````\na ``` b\n````");
    }
}
