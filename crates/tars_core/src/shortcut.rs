//! Markdown that turns into formatting while it is typed.

use std::ops::Range;

use crate::{Level, Mark, NewBlock, TextKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shortcut {
    /// The first `typed` bytes of the block become a kind of block.
    Block { typed: usize, new: NewBlock },
    /// Everything from `start` to the cursor becomes `text` with a mark.
    Mark {
        start: usize,
        text: Range<usize>,
        mark: Mark,
    },
    /// Everything from `start` to the cursor becomes the equation in `source`.
    Equation { start: usize, source: Range<usize> },
}

impl Shortcut {
    /// Finds what was just finished at `cursor`, the end of the typed text.
    pub fn find(text: &str, cursor: usize, kind: &TextKind) -> Option<Self> {
        let before = text.get(..cursor)?;
        if !kind.accepts_marks() {
            return None;
        }
        block(before, text, kind)
            .or_else(|| equation(before))
            .or_else(|| inline(before))
    }
}

fn block(before: &str, text: &str, kind: &TextKind) -> Option<Shortcut> {
    if matches!(
        kind,
        TextKind::Heading(_)
            | TextKind::ToggleHeading { .. }
            | TextKind::Callout { .. }
            | TextKind::Cell(_)
            | TextKind::Caption
    ) {
        return None;
    }
    let new = match before {
        "---" if text == before => NewBlock::Divider,
        "```" => NewBlock::Text(TextKind::code()),
        "[]" => NewBlock::Text(TextKind::ToDo { checked: false }),
        _ => NewBlock::Text(match before.strip_suffix(' ')? {
            "*" | "-" | "+" => TextKind::Bullet,
            "1." | "a." | "i." => TextKind::Number,
            "#" => TextKind::Heading(Level::One),
            "##" => TextKind::Heading(Level::Two),
            "###" => TextKind::Heading(Level::Three),
            ">" => TextKind::Toggle { open: true },
            "\"" => TextKind::Quote,
            _ => return None,
        }),
    };
    if matches!(&new, NewBlock::Text(new) if new.is_same_type(kind)) {
        return None;
    }
    Some(Shortcut::Block {
        typed: before.len(),
        new,
    })
}

/// Finds `$$x^2$$`, as in Notion.
fn equation(before: &str) -> Option<Shortcut> {
    let end = before.strip_suffix("$$")?.len();
    let line = before[..end].rfind('\n').map_or(0, |at| at + 1);
    let start = line + before[line..end].rfind("$$")?;
    let source = start + 2..end;
    let inside = &before[source.clone()];
    let is_empty = inside.trim().is_empty() || inside.contains(crate::MENTION);
    (!is_empty).then_some(Shortcut::Equation { start, source })
}

fn inline(before: &str) -> Option<Shortcut> {
    let markers = [
        ("**", Mark::Bold),
        ("~~", Mark::Strikethrough),
        ("*", Mark::Italic),
        ("~", Mark::Strikethrough),
        ("`", Mark::Code),
    ];
    let (marker, mark) = markers
        .into_iter()
        .find(|(marker, _)| before.ends_with(marker))?;
    let end = before.len() - marker.len();
    // Only this line, so a marker far above does not match by accident.
    let line = before[..end].rfind('\n').map_or(0, |at| at + 1);
    let start = line + before[line..end].rfind(marker)?;
    let text = start + marker.len()..end;
    let inside = &before[text.clone()];
    let around = &before[line..start];
    let repeated = marker.chars().next()?;
    let is_spaced =
        inside.starts_with(char::is_whitespace) || inside.ends_with(char::is_whitespace);
    // Skips `2*3*4`, and `**text*` on its way to `**text**`.
    let is_inside_a_word = marker.len() == 1
        && mark != Mark::Code
        && around.ends_with(|char: char| char.is_ascii_alphanumeric());
    if inside.is_empty() || is_spaced || is_inside_a_word || around.ends_with(repeated) {
        return None;
    }
    Some(Shortcut::Mark { start, text, mark })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find(text: &str) -> Option<Shortcut> {
        Shortcut::find(text, text.len(), &TextKind::Paragraph)
    }

    #[test]
    fn every_block_shortcut_works() {
        for (typed, kind) in [
            ("* ", TextKind::Bullet),
            ("- ", TextKind::Bullet),
            ("+ ", TextKind::Bullet),
            ("1. ", TextKind::Number),
            ("a. ", TextKind::Number),
            ("i. ", TextKind::Number),
            ("[]", TextKind::ToDo { checked: false }),
            ("# ", TextKind::Heading(Level::One)),
            ("## ", TextKind::Heading(Level::Two)),
            ("### ", TextKind::Heading(Level::Three)),
            ("> ", TextKind::Toggle { open: true }),
            ("\" ", TextKind::Quote),
            ("```", TextKind::code()),
        ] {
            let new = NewBlock::Text(kind);
            let typed_len = typed.len();
            assert_eq!(
                find(typed),
                Some(Shortcut::Block {
                    typed: typed_len,
                    new
                })
            );
        }
        let new = NewBlock::Divider;
        assert_eq!(find("---"), Some(Shortcut::Block { typed: 3, new }));
        assert_eq!(find("a- "), None);
        assert_eq!(Shortcut::find("---text", 3, &TextKind::Paragraph), None);
        assert_eq!(Shortcut::find("- ", 2, &TextKind::Bullet), None);
        let heading = TextKind::Heading(Level::One);
        assert_eq!(Shortcut::find("1. ", 3, &heading), None);
    }

    #[test]
    fn every_inline_shortcut_works() {
        for (typed, inside, mark) in [
            ("a **bold**", "bold", Mark::Bold),
            ("a *नमस्ते*", "नमस्ते", Mark::Italic),
            ("`a b`", "a b", Mark::Code),
            ("~gone~", "gone", Mark::Strikethrough),
            ("~~gone~~", "gone", Mark::Strikethrough),
            ("日本**太字**", "太字", Mark::Bold),
        ] {
            let Some(Shortcut::Mark {
                text, mark: found, ..
            }) = find(typed)
            else {
                panic!("nothing found in {typed}");
            };
            assert_eq!((&typed[text], found), (inside, mark));
        }
        for typed in [
            "**bold*", "~~gone~", "**", "****", "* a*", "*a *", "2*3*", "*a\nb*", "a*",
        ] {
            assert_eq!(find(typed), None, "{typed}");
        }
    }

    #[test]
    fn dollar_signs_make_an_equation() {
        let equation = |start, source| Some(Shortcut::Equation { start, source });
        assert_eq!(find("so $$x^2$$"), equation(3, 5..8));
        assert_eq!(find("$$a$$ and $$b$$"), equation(10, 12..13));
        assert_eq!(find("$$"), None);
        assert_eq!(find("$$ $$"), None);
        assert_eq!(find("$$a\n$$"), None);
    }

    #[test]
    fn code_and_captions_have_no_shortcuts() {
        let find = |text: &str, kind| Shortcut::find(text, text.len(), &kind);
        assert_eq!(find("**a**", TextKind::code()), None);
        assert_eq!(find("- ", TextKind::Caption), None);
    }
}
