//! Searching the text of every page.

use std::{ops::Range, str::FromStr as _};

use rusqlite::{Connection, params_from_iter};
use tars_core::{PageId, find_all};

use crate::Result;

/// How much of a page to show, and how much of that comes before what was found.
const EXCERPT_CHARS: usize = 120;
const CHARS_BEFORE: usize = 30;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SearchOrder {
    #[default]
    BestMatch,
    Edited,
    Created,
}

impl SearchOrder {
    pub const ALL: [Self; 3] = [Self::BestMatch, Self::Edited, Self::Created];
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// Words in any order. Words in quotes must follow each other.
    pub text: String,
    pub title_only: bool,
    pub order: SearchOrder,
    pub limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub page: PageId,
    /// The part of the page around what was found, on one line.
    pub excerpt: String,
    /// The found words in `excerpt`, as bytes.
    pub found: Vec<Range<usize>>,
    /// The name of the file that it was found in, if it is not in the page.
    pub file: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
struct Term {
    text: String,
    /// The user may still be typing the last word.
    is_prefix: bool,
}

fn terms(text: &str) -> Vec<Term> {
    let mut terms = Vec::new();
    let parts: Vec<&str> = text.split('"').collect();
    let last = parts.len() - 1;
    for (index, part) in parts.into_iter().enumerate() {
        if index % 2 == 1 {
            terms.push(Term {
                text: part.trim().to_owned(),
                is_prefix: index == last,
            });
        } else {
            terms.extend(part.split_whitespace().map(|word| Term {
                text: word.to_owned(),
                is_prefix: true,
            }));
        }
    }
    terms.retain(|term| term.text.contains(char::is_alphanumeric));
    terms
}

/// Scripts written without spaces, where the index only knows whole phrases.
fn has_no_spaces(text: &str) -> bool {
    text.contains(|char| {
        matches!(char,
            '\u{e00}'..='\u{eff}'
            | '\u{1000}'..='\u{109f}'
            | '\u{1780}'..='\u{17ff}'
            | '\u{3040}'..='\u{30ff}'
            | '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{3ffff}')
    })
}

/// The query in the language of FTS5. Quotes make every term plain text, so
/// nothing the user types can be read as a command.
fn fts_query(terms: &[Term], title_only: bool) -> String {
    let words: Vec<_> = terms
        .iter()
        .map(|term| {
            let star = if term.is_prefix { "*" } else { "" };
            format!("\"{}\"{star}", term.text)
        })
        .collect();
    let words = words.join(" AND ");
    if title_only {
        format!("{{title}} : ({words})")
    } else {
        words
    }
}

pub(crate) fn search(
    connection: &Connection,
    query: &SearchQuery,
    fits: impl Fn(PageId) -> bool,
) -> Result<Vec<SearchHit>> {
    let terms = terms(&query.text);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    if terms.iter().any(|term| has_no_spaces(&term.text)) {
        return search_inside(connection, query, &terms, fits);
    }
    let fts = fts_query(&terms, query.title_only);
    // Ranking is slow with other tables joined, so pages are looked up after it.
    let mut found = connection.prepare_cached(match query.order {
        // A word in the title counts for more than one in the text.
        SearchOrder::BestMatch => {
            "SELECT rowid FROM search
             WHERE search MATCH ?1 AND rank MATCH 'bm25(10.0, 1.0)' ORDER BY rank"
        }
        SearchOrder::Edited => {
            "SELECT search.rowid FROM search
             JOIN page_text ON page_text.id = search.rowid
             JOIN pages ON pages.id = page_text.page_id
             WHERE search MATCH ?1 ORDER BY pages.edited_at DESC"
        }
        SearchOrder::Created => {
            "SELECT search.rowid FROM search
             JOIN page_text ON page_text.id = search.rowid
             JOIN pages ON pages.id = page_text.page_id
             WHERE search MATCH ?1 ORDER BY pages.created_at DESC"
        }
    })?;
    let mut page = connection.prepare_cached("SELECT page_id FROM page_text WHERE id = ?1")?;
    let mut body = connection.prepare_cached("SELECT body FROM page_text WHERE id = ?1")?;
    let mut rows = found.query([&fts])?;
    let mut hits = Vec::new();
    while let Some(row) = rows.next()? {
        if hits.len() == query.limit {
            break;
        }
        let id: i64 = row.get(0)?;
        let page = page_id(&page.query_row([id], |row| row.get::<_, String>(0))?);
        if let Some(page) = page.filter(|page| fits(*page)) {
            let hit = body.query_row([id], |row| {
                Ok(excerpt(page, row.get_ref(0)?.as_str()?, &terms))
            })?;
            hits.push(hit);
        }
    }
    drop(rows);
    search_files(connection, query, &terms, fits, &mut hits)?;
    Ok(hits)
}

/// Adds the pages with a file that has the words inside it, after those with
/// the words in their own text.
fn search_files(
    connection: &Connection,
    query: &SearchQuery,
    terms: &[Term],
    fits: impl Fn(PageId) -> bool,
    hits: &mut Vec<SearchHit>,
) -> Result<()> {
    if query.title_only || hits.len() >= query.limit {
        return Ok(());
    }
    let order = match query.order {
        SearchOrder::BestMatch | SearchOrder::Edited => "pages.edited_at DESC",
        SearchOrder::Created => "pages.created_at DESC",
    };
    let (test, values) = if terms.iter().any(|term| has_no_spaces(&term.text)) {
        let tests: Vec<_> = (1..=terms.len())
            .map(|number| format!("instr(lower(file_text.body), ?{number}) > 0"))
            .collect();
        let words = terms.iter().map(|term| term.text.to_ascii_lowercase());
        (tests.join(" AND "), words.collect())
    } else {
        (
            "file_text.id IN (SELECT rowid FROM file_search WHERE file_search MATCH ?1)".to_owned(),
            vec![fts_query(terms, false)],
        )
    };
    let mut statement = connection.prepare_cached(&format!(
        "SELECT page_files.page_id, page_files.title, file_text.body
         FROM file_text JOIN page_files USING (hash) JOIN pages ON pages.id = page_files.page_id
         WHERE {test} ORDER BY {order}"
    ))?;
    let mut rows = statement.query(params_from_iter(values))?;
    while let Some(row) = rows.next()? {
        if hits.len() == query.limit {
            break;
        }
        let page = page_id(row.get_ref(0)?.as_str().unwrap_or_default());
        let is_new = |page: &PageId| hits.iter().all(|hit| hit.page != *page) && fits(*page);
        if let Some(page) = page.filter(is_new) {
            hits.push(SearchHit {
                file: Some(row.get(1)?),
                ..excerpt(page, row.get_ref(2)?.as_str().unwrap_or_default(), terms)
            });
        }
    }
    Ok(())
}

/// Every page that a search finds, in no order. This is much faster than
/// [`search`] when there are many, because it reads none of their text.
pub(crate) fn matching_pages(connection: &Connection, text: &str) -> Result<Vec<PageId>> {
    let terms = terms(text);
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    if terms.iter().any(|term| has_no_spaces(&term.text)) {
        let query = SearchQuery {
            text: text.to_owned(),
            limit: usize::MAX,
            ..SearchQuery::default()
        };
        let hits = search_inside(connection, &query, &terms, |_| true)?;
        return Ok(hits.into_iter().map(|hit| hit.page).collect());
    }
    let pages = connection
        .prepare_cached(
            "SELECT page_text.page_id FROM search JOIN page_text ON page_text.id = search.rowid
             WHERE search MATCH ?1
             UNION
             SELECT page_files.page_id FROM file_search
                 JOIN file_text ON file_text.id = file_search.rowid JOIN page_files USING (hash)
             WHERE file_search MATCH ?1",
        )?
        .query_map([fts_query(&terms, false)], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(pages.iter().filter_map(|page| page_id(page)).collect())
}

/// Looks through all the text without the index.
fn search_inside(
    connection: &Connection,
    query: &SearchQuery,
    terms: &[Term],
    fits: impl Fn(PageId) -> bool,
) -> Result<Vec<SearchHit>> {
    let order = match query.order {
        SearchOrder::BestMatch => "instr(lower(page_text.title), ?1) = 0, pages.edited_at DESC",
        SearchOrder::Edited => "pages.edited_at DESC",
        SearchOrder::Created => "pages.created_at DESC",
    };
    let mut tests = Vec::new();
    for number in 1..=terms.len() {
        let mut test = format!("instr(lower(page_text.title), ?{number}) > 0");
        if !query.title_only {
            test = format!("({test} OR instr(lower(page_text.body), ?{number}) > 0)");
        }
        tests.push(test);
    }
    let mut statement = connection.prepare(&format!(
        "SELECT page_text.page_id, page_text.body
         FROM page_text JOIN pages ON pages.id = page_text.page_id
         WHERE {} ORDER BY {order}",
        tests.join(" AND ")
    ))?;
    let values = terms.iter().map(|term| term.text.to_ascii_lowercase());
    let mut rows = statement.query(params_from_iter(values))?;
    let mut hits = Vec::new();
    while let Some(row) = rows.next()? {
        if hits.len() == query.limit {
            break;
        }
        let page = page_id(&row.get::<_, String>(0)?);
        if let Some(page) = page.filter(|page| fits(*page)) {
            hits.push(excerpt(
                page,
                row.get_ref(1)?.as_str().unwrap_or_default(),
                terms,
            ));
        }
    }
    drop(rows);
    search_files(connection, query, terms, fits, &mut hits)?;
    Ok(hits)
}

/// The text around the first place that has one of the words.
fn excerpt(page: PageId, body: &str, terms: &[Term]) -> SearchHit {
    let first = terms
        .iter()
        .filter_map(|term| word_starts(body, &term.text).first().cloned())
        .map(|found| found.start)
        .min()
        .unwrap_or(0);
    let start = body[..first]
        .char_indices()
        .rev()
        .nth(CHARS_BEFORE)
        .map_or(0, |(index, _)| index);
    // Start with a whole word, if the text has spaces.
    let start = match body[start..first].find(char::is_whitespace) {
        Some(space) if start > 0 => start + space + 1,
        _ => start,
    };
    let mut excerpt = String::new();
    if start > 0 {
        excerpt.push('…');
    }
    excerpt.extend(body[start..].chars().take(EXCERPT_CHARS).map(one_line));
    let mut found: Vec<_> = terms
        .iter()
        .flat_map(|term| word_starts(&excerpt, &term.text))
        .collect();
    found.sort_by_key(|range| (range.start, range.end));
    found.dedup_by(|next, last| {
        let overlaps = next.start < last.end;
        if overlaps {
            last.end = last.end.max(next.end);
        }
        overlaps
    });
    SearchHit {
        page,
        excerpt,
        found,
        file: None,
    }
}

/// Where `word` is found, without the middles of other words if possible.
fn word_starts(text: &str, word: &str) -> Vec<Range<usize>> {
    let mut found = find_all(text, word);
    let starts_word = |range: &Range<usize>| !text[..range.start].ends_with(char::is_alphanumeric);
    if !has_no_spaces(word) && found.iter().any(starts_word) {
        found.retain(starts_word);
    }
    found
}

fn one_line(char: char) -> char {
    if char.is_control() { ' ' } else { char }
}

/// A damaged ID can't be opened, so it is left out.
fn page_id(text: &str) -> Option<PageId> {
    PageId::from_str(text)
        .inspect_err(|error| tracing::warn!("search found a damaged page: {error}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use tars_core::{Block, Media, NoteSummary, now};

    use super::*;
    use crate::Database;

    fn database(notes: &[(&str, &str)]) -> (Database, Vec<PageId>) {
        let mut database = Database::in_memory();
        let ids = notes
            .iter()
            .zip(1_000..)
            .map(|((title, body), time)| {
                let mut note = NoteSummary::new(None);
                note.title = (*title).into();
                note.edited_at = jiff::Timestamp::from_second(time).unwrap();
                database
                    .save_note(&note, &[Block::paragraph(*body)])
                    .unwrap();
                note.id
            })
            .collect();
        (database, ids)
    }

    fn query(text: &str) -> SearchQuery {
        SearchQuery {
            text: text.into(),
            limit: 50,
            ..SearchQuery::default()
        }
    }

    /// Which notes a search finds, by their place in the list.
    fn found(database: &Database, ids: &[PageId], query: &SearchQuery) -> Vec<usize> {
        let hits = database.search(query, |_| true).unwrap();
        hits.iter()
            .map(|hit| ids.iter().position(|id| *id == hit.page).unwrap())
            .collect()
    }

    #[test]
    fn words_match_from_their_start_in_any_order() {
        let (database, ids) = database(&[
            ("Shopping", "milk and bread"),
            ("Bread recipe", "flour, water"),
            ("Café", "नमस्ते दुनिया"),
        ]);
        let find = |text| found(&database, &ids, &query(text));
        assert_eq!(find("bre"), [1, 0], "a title counts for more");
        assert_eq!(find("bread mil"), [0]);
        assert_eq!(find("cafe"), [2]);
        assert_eq!(find("नमस्ते"), [2]);
        assert_eq!(find("दुनि"), [2]);
        // Part of a Hindi word is not another word.
        assert_eq!(find("निया"), [] as [usize; 0]);
        assert_eq!(find("read"), [] as [usize; 0]);
    }

    #[test]
    fn quotes_find_exact_phrases() {
        let (database, ids) = database(&[("a", "red green blue"), ("b", "green red blue")]);
        let find = |text| found(&database, &ids, &query(text));
        assert_eq!(find("\"red green\""), [0]);
        assert_eq!(find("\"green red\" blue"), [1]);
        assert_eq!(find("\"red gre"), [0], "while still typing");
        assert_eq!(find("\"red gre\""), [] as [usize; 0]);
    }

    #[test]
    fn nothing_typed_is_read_as_a_command() {
        let (database, ids) = database(&[("a", "one OR two-three NOT four")]);
        let find = |text| found(&database, &ids, &query(text));
        for text in ["", "\"", "\"\"", "*", "()", "- !", "^"] {
            assert_eq!(find(text), [] as [usize; 0], "{text}");
        }
        for text in [
            "OR",
            "NOT four",
            "two-three",
            "one*",
            "title:one",
            "NEAR(one",
            "^one",
        ] {
            database.search(&query(text), |_| true).unwrap();
        }
        assert_eq!(find("two-three"), [0]);
    }

    #[test]
    fn languages_without_spaces_are_found_inside_a_sentence() {
        let (database, ids) = database(&[("メモ", "明日は東京に行きます"), ("x", "y")]);
        let hits = database.search(&query("東京"), |_| true).unwrap();
        assert_eq!(hits[0].page, ids[0]);
        assert_eq!(&hits[0].excerpt[hits[0].found[0].clone()], "東京");
        assert_eq!(database.pages_with("東京").unwrap(), [ids[0]]);
        assert_eq!(database.pages_with(" ").unwrap(), []);
    }

    #[test]
    fn results_can_be_ordered_and_limited_to_titles_and_places() {
        let (database, ids) = database(&[("plan", "x"), ("y", "plan plan"), ("my plan", "z")]);
        let mut query = query("plan");
        query.order = SearchOrder::Edited;
        assert_eq!(found(&database, &ids, &query), [2, 1, 0]);
        query.title_only = true;
        assert_eq!(found(&database, &ids, &query), [2, 0]);
        let hits = database.search(&query, |page| page == ids[0]).unwrap();
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn excerpts_show_what_was_found() {
        let long = format!(
            "{} the needle here {}",
            "word ".repeat(200),
            "word ".repeat(200)
        );
        let (database, _) = database(&[("t", &long)]);
        let hit = &database.search(&query("needle"), |_| true).unwrap()[0];
        assert_eq!(&hit.excerpt[hit.found[0].clone()], "needle");
        assert!(hit.excerpt.starts_with("…word ") && hit.excerpt.len() < 200);
        let (database, _) = self::database(&[("t", "unplanned, then a Plan\nfor plans")]);
        let hit = &database.search(&query("plans pla"), |_| true).unwrap()[0];
        assert_eq!(hit.excerpt, "unplanned, then a Plan for plans");
        assert_eq!(hit.found, [18..21, 27..32]);
    }

    #[test]
    fn the_index_follows_edits_and_deletes() {
        let (mut database, ids) = database(&[("a", "old words")]);
        let mut note = database.library().unwrap().notes.remove(0);
        note.title = "renamed".into();
        database
            .save_note(&note, &[Block::paragraph("new text")])
            .unwrap();
        assert_eq!(found(&database, &ids, &query("old")), [] as [usize; 0]);
        assert_eq!(found(&database, &ids, &query("renamed text")), [0]);
        database.delete_note(note.id).unwrap();
        assert_eq!(found(&database, &ids, &query("text")), [] as [usize; 0]);
        database.check_search().unwrap();
    }

    /// The target for finding something in 10,000 notes is 100 ms. This is only
    /// for measuring: `cargo test -p tars_store --release -- --ignored --nocapture`.
    #[test]
    fn text_inside_a_pdf_leads_to_the_pages_that_have_it() {
        let folder = tempfile::tempdir().unwrap();
        let mut database = Database::in_memory();
        let file = crate::Files::new(folder.path())
            .add_bytes("tax 2026.pdf", b"pdf")
            .unwrap();
        database.add_attachment(&file).unwrap();
        let hash = file.hash.clone();
        let note = NoteSummary::new(None);
        let pdf = Block::media(Media::of(file));
        database.save_note(&note, &[pdf]).unwrap();
        assert_eq!(
            database.files_without_text().unwrap(),
            std::slice::from_ref(&hash)
        );
        let text = "Income for the year\nनोट\n東京都の税金";
        database.save_file_text(&hash, text).unwrap();
        assert!(database.files_without_text().unwrap().is_empty());
        for word in ["income", "inc", "नोट", "税金"] {
            let hits = database.search(&query(word), |_| true).unwrap();
            assert_eq!(hits.len(), 1, "{word}");
            assert_eq!(hits[0].page, note.id);
            assert_eq!(hits[0].file.as_deref(), Some("tax 2026.pdf"));
            assert!(!hits[0].found.is_empty());
            assert_eq!(database.pages_with(word).unwrap(), [note.id], "{word}");
        }
        let title_only = SearchQuery {
            title_only: true,
            ..query("income")
        };
        assert!(database.search(&title_only, |_| true).unwrap().is_empty());
        assert!(
            database
                .search(&query("income"), |_| false)
                .unwrap()
                .is_empty()
        );
        database.save_note(&note, &[]).unwrap();
        assert!(
            database
                .search(&query("income"), |_| true)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    #[ignore = "a measurement"]
    #[expect(clippy::print_stderr, reason = "the point is to show the times")]
    fn search_speed() {
        const WORDS: [&str; 16] = [
            "plan",
            "project",
            "meeting",
            "water",
            "garden",
            "music",
            "holiday",
            "budget",
            "नोट",
            "review",
            "ideas",
            "travel",
            "kitchen",
            "letter",
            "school",
            "weather",
        ];
        let folder = tempfile::tempdir().unwrap();
        let mut database = Database::open(folder.path()).unwrap();
        let start = Instant::now();
        for number in 0..10_000_usize {
            let mut note = NoteSummary::new(None);
            note.title = format!("Note {number}");
            note.edited_at = now();
            let blocks: Vec<_> = (0..12)
                .map(|line| {
                    let words: Vec<_> = (0..14)
                        .map(|word| WORDS[(number * 7 + line * 5 + word * word * 3) % WORDS.len()])
                        .collect();
                    Block::paragraph(words.join(" ").as_str())
                })
                .collect();
            database.save_note(&note, &blocks).unwrap();
        }
        eprintln!("saving 10,000 notes: {:?}", start.elapsed());
        for text in ["p", "plan", "plan water mus", "\"note 77", "77", "नो"] {
            let mut times: Vec<_> = (0..15)
                .map(|_| {
                    let start = Instant::now();
                    database.search(&query(text), |_| true).unwrap();
                    start.elapsed()
                })
                .collect();
            times.sort();
            eprintln!("{text:>16}: middle {:?}, worst {:?}", times[7], times[14]);
        }
        let start = Instant::now();
        let library = database.library().unwrap();
        eprintln!(
            "reading the library: {:?}, {} notes",
            start.elapsed(),
            library.notes.len()
        );
    }
}
