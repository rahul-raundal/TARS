//! The spell checker that comes with Windows.

use std::{ops::Range, sync::mpsc, thread};

use windows::{
    Win32::{
        Globalization::{
            GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoTaskMemFree, IEnumString,
        },
    },
    core::{HSTRING, PWSTR, Result},
};

/// Used beside the user's own language.
const ENGLISH: [&str; 2] = ["en-US", "en-GB"];
const MOST_SUGGESTIONS: usize = 6;

type Job = Box<dyn FnOnce(&Dictionaries) + Send>;

/// Checks words on a thread of its own.
#[derive(Clone)]
pub struct SpellChecker {
    jobs: mpsc::Sender<Job>,
}

impl SpellChecker {
    /// Starts it. Without a dictionary, nothing is ever wrong.
    pub fn start() -> std::io::Result<Self> {
        let (jobs, waiting) = mpsc::channel::<Job>();
        thread::Builder::new()
            .name("spelling".into())
            .spawn(move || {
                let dictionaries = match Dictionaries::open() {
                    Ok(dictionaries) => dictionaries,
                    Err(error) => {
                        tracing::warn!("spelling is not checked: {error}");
                        Dictionaries(Vec::new())
                    }
                };
                for job in waiting {
                    job(&dictionaries);
                }
            })?;
        Ok(Self { jobs })
    }

    fn send(&self, job: impl FnOnce(&Dictionaries) + Send + 'static) {
        if self.jobs.send(Box::new(job)).is_err() {
            tracing::warn!("the spell checker has stopped");
        }
    }

    /// Finds the words that no dictionary has.
    pub fn check(&self, text: String, answer: impl FnOnce(Vec<Range<usize>>) + Send + 'static) {
        self.send(move |dictionaries| {
            answer(dictionaries.check(&text).unwrap_or_else(|error| {
                tracing::warn!("could not check spelling: {error}");
                Vec::new()
            }));
        });
    }

    pub fn suggest(&self, word: String, answer: impl FnOnce(Vec<String>) + Send + 'static) {
        self.send(move |dictionaries| {
            answer(dictionaries.suggest(&word).unwrap_or_else(|error| {
                tracing::warn!("could not suggest words: {error}");
                Vec::new()
            }));
        });
    }

    /// Accepts a word: from now on in every app, or until Tars closes.
    pub fn learn(&self, word: String, for_good: bool) {
        self.send(move |dictionaries| {
            if let Err(error) = dictionaries.learn(&word, for_good) {
                tracing::warn!("could not learn a word: {error}");
            }
        });
    }
}

struct Dictionaries(Vec<ISpellChecker>);

impl Dictionaries {
    #[expect(
        unsafe_code,
        reason = "the spell checker of Windows has no safe interface"
    )]
    fn open() -> Result<Self> {
        // SAFETY: called once, at the start of a thread that never stops using
        // COM, and the created objects never leave it.
        let factory: ISpellCheckerFactory = unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)?
        };
        let mut found = Vec::new();
        let own = user_language();
        let own_english = own.clone().filter(|own| own.starts_with("en"));
        // One English is enough. The user's own comes first.
        let english = ENGLISH.map(str::to_owned);
        let english = own_english.into_iter().chain(english);
        let is_supported = |language: &String| {
            // SAFETY: the text lives until the call returns.
            unsafe { factory.IsSupported(&HSTRING::from(language)) }
                .is_ok_and(|is_supported| is_supported.as_bool())
        };
        let mut languages: Vec<String> = own.into_iter().filter(|own| is_supported(own)).collect();
        languages.extend(english.into_iter().find(is_supported));
        languages.dedup();
        for language in languages {
            // SAFETY: as above.
            found.push(unsafe { factory.CreateSpellChecker(&HSTRING::from(&language)) }?);
        }
        Ok(Self(found))
    }

    fn check(&self, text: &str) -> Result<Vec<Range<usize>>> {
        let Some((first, others)) = self.0.split_first() else {
            return Ok(Vec::new());
        };
        let mut wrong = mistakes(first, text)?;
        for other in others {
            if wrong.is_empty() {
                break;
            }
            let also = mistakes(other, text)?;
            wrong.retain(|word| {
                also.iter()
                    .any(|other| word.start < other.end && other.start < word.end)
            });
        }
        wrong.retain(|word| text.get(word.clone()).is_some_and(is_latin));
        Ok(wrong)
    }

    #[expect(
        unsafe_code,
        reason = "the spell checker of Windows has no safe interface"
    )]
    fn suggest(&self, word: &str) -> Result<Vec<String>> {
        let mut found: Vec<String> = Vec::new();
        for checker in &self.0 {
            // SAFETY: the text lives until the call returns.
            let words = strings(&unsafe { checker.Suggest(&HSTRING::from(word)) }?);
            found.extend(words.into_iter().take(MOST_SUGGESTIONS));
        }
        let mut seen = std::collections::HashSet::new();
        found.retain(|word| seen.insert(word.clone()));
        found.truncate(MOST_SUGGESTIONS);
        Ok(found)
    }

    #[expect(
        unsafe_code,
        reason = "the spell checker of Windows has no safe interface"
    )]
    fn learn(&self, word: &str, for_good: bool) -> Result<()> {
        let word = HSTRING::from(word);
        // One dictionary is enough, as a word is only wrong if all say so.
        let Some(checker) = self.0.first() else {
            return Ok(());
        };
        // SAFETY: the text lives until the call returns.
        unsafe {
            if for_good {
                checker.Add(&word)
            } else {
                checker.Ignore(&word)
            }
        }
    }
}

#[expect(
    unsafe_code,
    reason = "the spell checker of Windows has no safe interface"
)]
fn mistakes(checker: &ISpellChecker, text: &str) -> Result<Vec<Range<usize>>> {
    // SAFETY: the text lives until the call returns, and the errors are owned.
    let errors = unsafe { checker.Check(&HSTRING::from(text)) }?;
    let mut found = Vec::new();
    let offsets = Offsets::new(text);
    loop {
        let mut error = None;
        // SAFETY: `error` is a valid place for the answer.
        let result = unsafe { errors.Next(&mut error) };
        let (Ok(()), Some(error)) = (result.ok(), error) else {
            break;
        };
        // SAFETY: these only read numbers.
        let (start, length) = unsafe { (error.StartIndex()?, error.Length()?) };
        let start = usize::try_from(start).unwrap_or(usize::MAX);
        let end = start.saturating_add(usize::try_from(length).unwrap_or(0));
        found.extend(offsets.bytes(start..end));
    }
    Ok(found)
}

/// Turns places in UTF-16, which Windows counts in, into places in the text.
struct Offsets(Vec<usize>);

impl Offsets {
    fn new(text: &str) -> Self {
        let mut offsets = Vec::with_capacity(text.len() + 1);
        for (at, char) in text.char_indices() {
            offsets.extend(std::iter::repeat_n(at, char.len_utf16()));
        }
        offsets.push(text.len());
        Self(offsets)
    }

    fn bytes(&self, range: Range<usize>) -> Option<Range<usize>> {
        let (start, end) = (*self.0.get(range.start)?, *self.0.get(range.end)?);
        (start < end).then_some(start..end)
    }
}

/// Words in other scripts are left alone, as there is rarely a dictionary.
fn is_latin(word: &str) -> bool {
    word.chars()
        .filter(|char| char.is_alphabetic())
        .all(|char| matches!(u32::from(char), 0..=0x24F | 0x1E00..=0x1EFF))
}

#[expect(unsafe_code, reason = "Windows has no safe interface for this")]
fn user_language() -> Option<String> {
    // The longest name of a language, by the documentation.
    let mut name = [0_u16; 85];
    // SAFETY: the buffer is as long as the call is told.
    let length = unsafe { GetUserDefaultLocaleName(&mut name) };
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    String::from_utf16(name.get(..length)?).ok()
}

#[expect(
    unsafe_code,
    reason = "the spell checker of Windows has no safe interface"
)]
fn strings(list: &IEnumString) -> Vec<String> {
    let mut found = Vec::new();
    loop {
        let mut one = [PWSTR::null()];
        let mut count = 0;
        // SAFETY: there is space for one text, and `count` says if there is one.
        let result = unsafe { list.Next(&mut one, Some(&mut count)) };
        let [text] = one;
        if result.is_err() || count == 0 || text.is_null() {
            return found;
        }
        // SAFETY: Windows gave a text that ends in zero, for us to free.
        unsafe {
            found.extend(text.to_string());
            CoTaskMemFree(Some(text.0.cast_const().cast()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_found_after_letters_of_any_width() {
        let text = "a🙂é bad";
        let offsets = Offsets::new(text);
        // The emoji counts twice in UTF-16.
        assert_eq!(offsets.bytes(5..8), Some(8..11));
        assert_eq!(&text[8..11], "bad");
        assert_eq!(offsets.bytes(5..99), None);
    }

    #[test]
    fn only_latin_words_are_checked() {
        assert!(is_latin("naïve") && is_latin("don't"));
        assert!(!is_latin("शब्द") && !is_latin("слово"));
    }

    #[test]
    fn windows_finds_a_wrong_word() {
        let checker = SpellChecker::start().unwrap();
        let (send, answer) = mpsc::channel();
        let words = send.clone();
        checker.check("🙂 a recieve हिन्दी".into(), move |wrong| {
            send.send(wrong.len()).unwrap();
        });
        checker.suggest("recieve".into(), move |found| {
            words.send(found.len()).unwrap();
        });
        let (wrong, suggested) = (answer.recv().unwrap(), answer.recv().unwrap());
        // A computer without any dictionary finds nothing.
        assert!(wrong <= 1);
        assert_eq!(wrong == 1, suggested > 0);
    }
}
