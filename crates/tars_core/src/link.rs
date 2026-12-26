use crate::PageLink;

const SCHEMES: [&str; 3] = ["https://", "http://", "mailto:"];

/// Turns what the user typed into a link target, or `None` if it can't be one.
///
/// Only web, email and page links are allowed. Clicking a link hands it to Windows,
/// and a `file:` or app link could start a program.
pub fn normalize_link(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty()
        || text.contains(|char: char| char.is_whitespace() || char.is_control() || char == '\\')
    {
        return None;
    }
    if is_safe_link(text) || text.parse::<PageLink>().is_ok() {
        return Some(text.to_owned());
    }
    if text.contains("://") {
        return None;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or_default();
    let (name, port) = host.split_once(':').unwrap_or((host, ""));
    if !port.chars().all(|char| char.is_ascii_digit()) {
        return None;
    }
    if let Some((user, domain)) = name.split_once('@') {
        return (!user.is_empty() && domain.contains('.')).then(|| format!("mailto:{text}"));
    }
    (name.contains('.') && !name.starts_with('.') && !name.ends_with('.'))
        .then(|| format!("https://{text}"))
}

/// Whether a stored link may be opened. Notes can come from other places, so
/// this is checked again when a link is clicked.
pub fn is_safe_link(link: &str) -> bool {
    SCHEMES.iter().any(|scheme| {
        link.len() > scheme.len()
            && link
                .get(..scheme.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_become_links() {
        for (typed, link) in [
            (" https://a.b/c?d#e ", "https://a.b/c?d#e"),
            ("HTTP://a.b", "HTTP://a.b"),
            ("example.com", "https://example.com"),
            ("example.com:80/x", "https://example.com:80/x"),
            ("me@example.com", "mailto:me@example.com"),
            ("उदाहरण.भारत", "https://उदाहरण.भारत"),
        ] {
            assert_eq!(normalize_link(typed).as_deref(), Some(link));
        }
    }

    #[test]
    fn anything_that_could_start_a_program_is_refused() {
        for typed in [
            "",
            "word",
            "two words.com",
            "https://",
            "file:///C:/Windows/notepad.exe",
            "javascript:alert(1)",
            "ms-settings:display",
            "C:\\tool.exe",
            "\\\\server\\share.x",
            "a.b\nc",
        ] {
            assert_eq!(normalize_link(typed), None, "{typed}");
        }
        assert!(!is_safe_link("file:///C:/x"));
        assert!(!is_safe_link("é"));
    }
}
