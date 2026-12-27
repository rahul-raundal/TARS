//! Tests of comments, old versions, the archive and locked notes.

use std::time::Duration;

use gpui::TestAppContext;
use tars_core::{About, Comments, plain_text};
use tars_store::StoreError;

use crate::{library::Source, locks, main_window::tests::Harness};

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
