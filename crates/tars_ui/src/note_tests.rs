//! Tests of comments, old versions, the archive and locked notes.

use std::time::Duration;

use gpui::TestAppContext;
use tars_core::{
    About, Block, BlockId, BlockKind, Comments, Media, MediaKind, PageId, StoredFile, plain_text,
};
use tars_store::StoreError;

use crate::{
    library::{LibraryEvent, Source, files::Drawing},
    locks,
    main_window::tests::Harness,
};

fn comments(window: &Harness, title: &str) -> Comments {
    let page = window.saved_note(title).id;
    window
        .store
        .run_blocking(move |database| database.comments(page))
        .unwrap()
}

fn is_locked(window: &Harness, title: &str) -> bool {
    let page = window.saved_note(title).id;
    let blocks = window
        .store
        .run_blocking(move |database| database.blocks(page));
    matches!(blocks, Err(StoreError::Locked))
}

fn ask_to_lock(window: &mut Harness, title: &str) {
    let page = window.saved_note(title).id;
    let library = window.library();
    window
        .cx
        .update(|cx_window, cx| locks::lock(&library, page, cx_window, cx));
    window.settle();
}

/// Writes a note and locks it with the password "secret".
async fn with_locked_note(cx: &mut TestAppContext) -> Harness {
    let mut window = Harness::new(cx).await;
    window.write_note("Diary", "nobody may know");
    window.wait_for_autosave();
    ask_to_lock(&mut window, "Diary");
    window.cx.simulate_input("secret");
    window.keys("tab");
    window.cx.simulate_input("secret");
    window.keys("tab");
    window.cx.simulate_input("the usual");
    window.keys("enter");
    window
}

#[gpui::test]
async fn a_note_is_locked_with_a_new_password(cx: &mut TestAppContext) {
    let mut window = with_locked_note(cx).await;
    let note = window.saved_note("Diary");
    assert!(note.sealed);
    assert_eq!(note.preview, "");
    // It stays open until it is locked again.
    assert_eq!(plain_text(&window.blocks()), "nobody may know");
    window.focus_text();
    window.keys("ctrl-end");
    window.cx.simulate_input("!");
    // What was just typed is kept too.
    window.click("lock-now");
    assert!(is_locked(&window, "Diary"));
    assert_eq!(plain_text(&window.blocks()), "");

    window.cx.simulate_input("wrong");
    window.keys("enter");
    assert!(is_locked(&window, "Diary"));
    window.cx.simulate_input("secret");
    window.keys("enter");
    assert_eq!(plain_text(&window.blocks()), "nobody may know!");
}

#[gpui::test]
async fn locked_notes_ask_for_the_password_after_a_restart(cx: &mut TestAppContext) {
    let window = with_locked_note(cx).await;
    let mut window = window.reopen(cx).await;
    assert_eq!(plain_text(&window.blocks()), "");
    window.click("use-password");
    window.cx.simulate_input("secret");
    window.keys("enter");
    assert_eq!(plain_text(&window.blocks()), "nobody may know");
    // Another note is locked with the same password, without asking.
    window.write_note("Second", "also hidden");
    window.wait_for_autosave();
    ask_to_lock(&mut window, "Second");
    assert!(window.saved_note("Second").sealed);
}

#[gpui::test]
async fn notes_lock_themselves_when_nobody_is_there(cx: &mut TestAppContext) {
    let mut window = with_locked_note(cx).await;
    window.update_library(|library, cx| {
        library.update_settings(cx, |settings| settings.lock_after_minutes = 1);
    });
    window.cx.executor().advance_clock(Duration::from_secs(40));
    window.settle();
    assert!(!is_locked(&window, "Diary"));
    window.focus_text();
    window.keys("ctrl-end");
    window.cx.simulate_input("!");
    window.cx.executor().advance_clock(Duration::from_secs(40));
    window.settle();
    assert!(!is_locked(&window, "Diary"));
    window.cx.executor().advance_clock(Duration::from_secs(40));
    window.settle();
    assert!(is_locked(&window, "Diary"));
}

#[gpui::test]
async fn an_archived_note_is_only_in_the_archive(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Old plan", "walrus");
    window.wait_for_autosave();
    let page = window.saved_note("Old plan").id;
    window.update_library(|library, cx| library.archive(page, cx));
    let listed = |window: &Harness, source: &Source| {
        let library = window.library();
        library.read_with(&window.cx, |library, _| library.notes_in(source).len())
    };
    assert_eq!(listed(&window, &Source::AllNotes), 0);
    assert_eq!(listed(&window, &Source::Archive), 1);
    window.keys("ctrl-p");
    window.cx.simulate_input("walrus");
    window.settle();
    assert_eq!(window.found(), Vec::<String>::new());
    window.keys("escape");

    // A link still opens it, and it can come back from there.
    window.open_note("Old plan");
    window.click("unarchive");
    assert_eq!(window.saved_note("Old plan").archived_at, None);
    assert_eq!(listed(&window, &Source::AllNotes), 1);
}

#[gpui::test]
async fn text_gets_a_comment_with_replies(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Plan", "ship it");
    window.wait_for_autosave();
    window.keys("ctrl-a ctrl-shift-m");
    window.cx.simulate_input("when?");
    window.keys("enter");
    let saved = comments(&window, "Plan");
    assert_eq!(saved.threads.len(), 1);
    let thread = &saved.threads[0];
    assert_eq!(&*thread.comments[0].text, "when?");
    let quote = About::Text {
        quote: "ship it".into(),
    };
    assert_eq!(thread.about, quote);
    let is_marked = |window: &Harness| {
        let editor = window
            .note()
            .read_with(&window.cx, |note, _| note.editor().clone());
        editor.read_with(&window.cx, |editor, _| editor.has_comment(thread.id))
    };
    assert!(is_marked(&window));

    // The comment is still there after a restart.
    window.wait_for_autosave();
    let mut window = window.reopen(cx).await;
    assert!(is_marked(&window));
    window.click("comments-button");
    assert!(window.is_shown("comments"));

    // One that is given up leaves no mark behind.
    window.focus_text();
    window.keys("ctrl-end enter");
    window.cx.simulate_input("other");
    window.keys("shift-home ctrl-shift-m escape");
    window.wait_for_autosave();
    assert_eq!(comments(&window, "Plan").threads.len(), 1);
    let marks = window.blocks()[1]
        .text()
        .unwrap()
        .runs()
        .filter(|(_, style)| style.comment.is_some())
        .count();
    assert_eq!(marks, 0);
}

#[gpui::test]
async fn an_old_version_comes_back_and_can_be_undone(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Plan", "first");
    window.wait_for_autosave();
    let page = window.saved_note("Plan").id;
    window.update_library(|library, cx| library.keep_version(page, cx));
    window.keys("ctrl-a");
    window.cx.simulate_input("second");
    window.wait_for_autosave();

    let note = window.note();
    window
        .cx
        .update(|cx_window, cx| note.update(cx, |note, cx| note.show_versions(cx_window, cx)));
    window.settle();
    assert!(window.is_shown("versions"));
    window.click("restore-version");
    assert_eq!(plain_text(&window.blocks()), "first");
    window.keys("ctrl-z");
    assert_eq!(plain_text(&window.blocks()), "second");
}

// Drawings

/// Adds an empty drawing to the end of a note that is open.
fn add_drawing(window: &mut Harness, title: &str) -> (PageId, BlockId) {
    let page = window.saved_note(title).id;
    let block = Block::media(Media::empty(MediaKind::Image));
    let id = block.id;
    window.update_library(|library, cx| library.append_blocks(page, vec![block], cx));
    (page, id)
}

fn some_picture() -> Drawing {
    Drawing::Picture {
        name: StoredFile::NEW_DRAWING.into(),
        bytes: b"picture".as_slice().into(),
    }
}

fn drawings(blocks: &[Block]) -> Vec<Option<&StoredFile>> {
    let media = blocks.iter().filter_map(|block| match &block.kind {
        BlockKind::Media(media) => Some(media.file.as_ref()),
        _ => None,
    });
    media.collect()
}

#[gpui::test]
async fn a_drawing_reaches_a_note_that_was_left(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Plan", "text");
    window.wait_for_autosave();
    let (page, block) = add_drawing(&mut window, "Plan");
    window.write_note("Other", "y");
    window.update_library(|library, cx| library.set_drawing(page, block, some_picture(), cx));
    window.open_note("Plan");
    let blocks = window.blocks();
    let [Some(file)] = drawings(&blocks)[..] else {
        panic!("the drawing is missing");
    };
    assert!(file.is_drawing());
    let path = window.update_library(|library, _| library.file_path(&file.hash));
    assert_eq!(std::fs::read(path).unwrap(), b"picture");
    // An open note shows it at once, also when it goes away.
    window.update_library(|library, cx| library.set_drawing(page, block, Drawing::Nothing, cx));
    assert!(drawings(&window.blocks()).is_empty());
    assert_eq!(plain_text(&window.blocks()).trim(), "text");
}

#[gpui::test]
async fn an_open_note_takes_a_drawing_and_undoes_it(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Plan", "text");
    window.wait_for_autosave();
    let (page, block) = add_drawing(&mut window, "Plan");
    let file = StoredFile {
        hash: "cd".repeat(32).parse().unwrap(),
        name: StoredFile::NEW_DRAWING.into(),
        size: 7,
    };
    let note = window.note();
    let set = |window: &mut Harness, page| {
        let file = Some(file.clone());
        let is_set = window.cx.update(|window, cx| {
            note.update(cx, |note, cx| {
                note.set_drawing(page, block, file, window, cx)
            })
        });
        window.settle();
        is_set
    };
    assert!(set(&mut window, page));
    assert_eq!(drawings(&window.blocks()), [Some(&file)]);
    let stored = window
        .store
        .run_blocking(move |database| database.blocks(page));
    assert_eq!(drawings(&stored.unwrap()), [Some(&file)]);
    window.focus_text();
    window.keys("ctrl-z");
    assert_eq!(drawings(&window.blocks()), [None]);
    // Another note is open now.
    window.write_note("Other", "y");
    assert!(!set(&mut window, page));
}

#[gpui::test]
async fn a_drawing_is_kept_when_its_note_locks(cx: &mut TestAppContext) {
    let mut window = with_locked_note(cx).await;
    let page = window.saved_note("Diary").id;
    let block = Block::media(Media::empty(MediaKind::Image));
    let id = block.id;
    let note = window.saved_note("Diary");
    let blocks = [Block::paragraph("nobody may know"), block];
    window
        .store
        .run_blocking(move |database| database.save_note(&note, &blocks).map(drop))
        .unwrap();
    // This is what the drawing window does when it hears that notes lock.
    window.update_library(|library, cx| {
        library.set_drawing(page, id, some_picture(), cx);
        library.lock_all(cx);
    });
    assert!(is_locked(&window, "Diary"));
    window.update_library(|library, _| assert!(library.attachments(&Source::AllNotes).is_empty()));
    window.cx.simulate_input("secret");
    window.keys("enter");
    assert!(matches!(drawings(&window.blocks())[..], [Some(_)]));
}

#[gpui::test]
async fn the_user_hears_when_a_drawing_has_no_note(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Plan", "text");
    window.wait_for_autosave();
    let page = window.saved_note("Plan").id;
    let library = window.library();
    let notices = std::rc::Rc::new(std::cell::Cell::new(0));
    let heard = notices.clone();
    window.cx.update(|_, cx| {
        cx.subscribe(&library, move |_, event, _| {
            if matches!(event, LibraryEvent::Notice(_)) {
                heard.set(heard.get() + 1);
            }
        })
        .detach();
    });
    let gone = BlockId::new();
    window.update_library(|library, cx| library.set_drawing(page, gone, Drawing::Nothing, cx));
    assert_eq!(notices.get(), 0);
    window.update_library(|library, cx| library.set_drawing(page, gone, some_picture(), cx));
    assert_eq!(notices.get(), 1);
}
