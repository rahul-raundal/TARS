use emojis::{Emoji, EmojiVersion};

/// The emoji that the fonts of an up to date Windows 11 can draw.
fn known_emojis() -> impl Iterator<Item = &'static Emoji> {
    emojis::iter().filter(|emoji| emoji.emoji_version() < EmojiVersion::new(16, 0))
}

pub(crate) fn find_emojis(query: &str) -> Vec<&'static Emoji> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return known_emojis().collect();
    }
    let rank = |emoji: &Emoji| {
        let starts = emoji.shortcodes().any(|code| code.starts_with(&query));
        let word = |text: &str| {
            text.split([' ', '_', '-'])
                .any(|word| word.to_lowercase().starts_with(&query))
        };
        if emoji.shortcodes().any(|code| code == query) {
            Some(0)
        } else if starts {
            Some(1)
        } else if word(emoji.name()) || emoji.shortcodes().any(word) {
            Some(2)
        } else {
            None
        }
    };
    let mut found: Vec<_> = known_emojis()
        .filter_map(|emoji| Some((rank(emoji)?, emoji)))
        .collect();
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, emoji)| emoji).collect()
}

/// The emojis that fit some words, best first. No words give all of them.
pub fn search_emojis(query: &str) -> Vec<&'static str> {
    find_emojis(query).into_iter().map(Emoji::as_str).collect()
}
