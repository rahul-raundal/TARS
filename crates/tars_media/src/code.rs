use std::{ops::Range, sync::LazyLock};

use syntect::{
    parsing::{ParseState, ScopeStack, SyntaxReference, SyntaxSet},
    util::LinesWithEndings,
};

/// What a piece of code is, for its colour. Everything else is plain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Token {
    Comment,
    Text,
    Number,
    Keyword,
    Function,
    Type,
    Name,
    /// Added and removed lines of a comparison.
    Added,
    Removed,
}

impl Token {
    /// The scopes that Sublime Text and TextMate name, most telling first.
    const SCOPES: [(&'static str, Self); 21] = [
        ("comment", Self::Comment),
        ("punctuation.definition.comment", Self::Comment),
        ("string", Self::Text),
        ("constant.character", Self::Text),
        ("constant", Self::Number),
        ("entity.name.function", Self::Function),
        ("support.function", Self::Function),
        ("variable.function", Self::Function),
        ("entity.name.tag", Self::Keyword),
        ("entity.other.attribute-name", Self::Name),
        ("entity.name.section", Self::Keyword),
        ("markup.heading", Self::Keyword),
        ("markup.inserted", Self::Added),
        ("markup.deleted", Self::Removed),
        ("storage.type", Self::Keyword),
        ("storage", Self::Keyword),
        ("keyword.operator", Self::Name),
        ("keyword", Self::Keyword),
        ("support.type.property-name", Self::Name),
        ("support", Self::Type),
        ("entity.name", Self::Type),
    ];

    fn of(stack: &ScopeStack) -> Option<Self> {
        stack.as_slice().iter().rev().find_map(|scope| {
            let name = scope.build_string();
            Self::SCOPES.iter().find_map(|(prefix, token)| {
                let rest = name.strip_prefix(prefix)?;
                (rest.is_empty() || rest.starts_with('.')).then_some(*token)
            })
        })
    }
}

static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

/// Names that people use and the library doesn't.
const OTHER_NAMES: [(&str, &str); 8] = [
    ("c#", "C#"),
    ("csharp", "C#"),
    ("shell", "Bash"),
    ("objective-c", "Objective-C"),
    ("golang", "Go"),
    ("docker", "Dockerfile"),
    ("vb.net", "VB.NET"),
    ("jsx", "tsx"),
];

fn syntax(language: &str) -> Option<&'static SyntaxReference> {
    let name = OTHER_NAMES
        .iter()
        .find(|(other, _)| language.eq_ignore_ascii_case(other))
        .map_or(language, |(_, name)| *name);
    SYNTAXES.find_syntax_by_token(name)
}

/// The languages that can be coloured, by name.
pub fn languages() -> Vec<&'static str> {
    let mut names: Vec<_> = SYNTAXES
        .syntaxes()
        .iter()
        .filter(|syntax| !syntax.hidden && syntax.name != "Plain Text")
        .map(|syntax| syntax.name.as_str())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names
}

/// The full name of a language, such as `Rust` for `rs`.
pub fn language_name(language: &str) -> Option<&'static str> {
    Some(&syntax(language)?.name)
}

/// The parts of some code that have a colour. Empty for an unknown language.
pub fn highlight(language: &str, code: &str) -> Vec<(Range<usize>, Token)> {
    let Some(syntax) = syntax(language) else {
        return Vec::new();
    };
    let mut state = ParseState::new(syntax);
    let mut stack = ScopeStack::new();
    let mut found: Vec<(Range<usize>, Token)> = Vec::new();
    let mut line_start = 0;
    for line in LinesWithEndings::from(code) {
        let changes = match state.parse_line(line, &SYNTAXES) {
            Ok(changes) => changes,
            Err(error) => {
                tracing::warn!(language, "could not colour code: {error}");
                return found;
            }
        };
        let mut from = 0;
        let ends = changes.iter().map(|(at, _)| *at).chain([line.len()]);
        let mut changes = changes.iter();
        for end in ends {
            if from < end
                && let Some(token) = Token::of(&stack)
            {
                let part = line_start + from..line_start + end;
                match found.last_mut() {
                    Some((last, same)) if last.end == part.start && *same == token => {
                        last.end = part.end;
                    }
                    _ => found.push((part, token)),
                }
            }
            from = end;
            if let Some((_, change)) = changes.next()
                && let Err(error) = stack.apply(change)
            {
                tracing::warn!(language, "could not colour code: {error}");
                return found;
            }
        }
        line_start += line.len();
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn token(language: &str, code: &str, part: &str) -> Option<Token> {
        let at = code.find(part).unwrap();
        highlight(language, code)
            .into_iter()
            .find(|(range, _)| range.contains(&at))
            .map(|(_, token)| token)
    }

    #[test]
    fn code_is_coloured_by_what_it_is() {
        let code = "// Says hello.\nfn main() {\n    let a = \"hi\"; let b = 42;\n}\n";
        assert_eq!(token("rust", code, "Says"), Some(Token::Comment));
        assert_eq!(token("rust", code, "fn"), Some(Token::Keyword));
        assert_eq!(token("rust", code, "main"), Some(Token::Function));
        assert_eq!(token("rust", code, "hi"), Some(Token::Text));
        assert_eq!(token("rust", code, "42"), Some(Token::Number));
        assert_eq!(token("rust", code, "a ="), None);
    }

    #[test]
    fn languages_have_the_names_people_use() {
        for name in [
            "python",
            "TypeScript",
            "c#",
            "json",
            "Bash",
            "sql",
            "js",
            "html",
            "jsx",
        ] {
            assert!(syntax(name).is_some(), "{name}");
        }
        assert!(highlight("nothing like it", "a").is_empty());
        assert_eq!(language_name("rs"), Some("Rust"));
        let names = languages();
        assert!(names.len() > 100);
        assert!(names.iter().all(|name| syntax(name).is_some()));
    }
}
