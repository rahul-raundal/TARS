use std::ops::Range;

/// Every place where `text` contains `query`, ignoring capital letters.
///
/// The places are byte ranges in `text`. They never overlap.
pub fn find_all(text: &str, query: &str) -> Vec<Range<usize>> {
    let query: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let mut found = Vec::new();
    if query.is_empty() {
        return found;
    }
    let mut from = 0;
    while let Some(start) = text.get(from..).filter(|rest| !rest.is_empty()) {
        match match_length(start, &query) {
            Some(length) => {
                found.push(from..from + length);
                from += length;
            }
            None => from += start.chars().next().map_or(1, char::len_utf8),
        }
    }
    found
}

/// How many bytes at the start of `text` match. Lower case can be longer or
/// shorter than what was typed, so the lengths are counted in `text`.
fn match_length(text: &str, query: &[char]) -> Option<usize> {
    let mut query = query.iter().copied().peekable();
    let mut length = 0;
    for char in text.chars() {
        if query.peek().is_none() {
            break;
        }
        for lower in char.to_lowercase() {
            if query.next() != Some(lower) {
                return None;
            }
        }
        length += char.len_utf8();
    }
    query.peek().is_none().then_some(length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finding_ignores_case_in_every_script() {
        assert_eq!(find_all("Cat scat CAT", "cat"), [0..3, 5..8, 9..12]);
        assert_eq!(find_all("aaaa", "aa"), [0..2, 2..4]);
        assert_eq!(find_all("Привет", "привет"), vec![0..12]);
        assert_eq!(find_all("नमस्ते", "मस्"), vec![3..12]);
        assert_eq!(find_all("a", ""), []);
        assert_eq!(find_all("ab", "abc"), []);
    }
}
