//! Tests of tabs, shortcuts, the toolbar, emoji, searches in everyday words, and
//! using Tars without a mouse or a screen.

use std::{
    cell::RefCell,
    path::{Path, PathBuf},
    rc::Rc,
};

use gpui::{SharedString, TestAppContext};
use gpui_component::ActiveTheme as _;
use tars_core::{Block, Media, PageLink, plain_text};
use tars_editor::NewFile;

use crate::{
    FolderChoice, NotesFolder,
    main_window::tests::Harness,
    note_pane::NotePaneEvent,
    settings::{BackdropChoice, Look, ThemeChoice, ToolbarButton},
};

async fn with_three_notes(cx: &mut TestAppContext) -> Harness {
    let mut window = Harness::new(cx).await;
    for title in ["Garden", "House", "Boat"] {
        window.write_note(title, "some words");
        window.wait_for_autosave();
    }
    window
}

fn pick_in_search(window: &mut Harness, title: &str) {
    window.cx.simulate_input(title);
    window.settle();
    window.keys("enter");
}

#[gpui::test]
async fn tabs_open_close_and_come_back(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.keys("ctrl-t");
    pick_in_search(&mut window, "Garden");
    assert_eq!(window.tabs(), ["Boat", "*Garden"]);
    // Each tab has its own way back.
    window.open_note("House");
    window.keys("ctrl-tab");
    assert_eq!(window.tabs(), ["*Boat", "House"]);
    assert_eq!(window.selected_title().as_deref(), Some("Boat"));
    window.keys("ctrl-[");
    assert_eq!(window.tabs(), ["*House", "House"]);
    window.keys("ctrl-shift-tab ctrl-[");
    assert_eq!(window.tabs(), ["House", "*Garden"]);

    window.click("close-tab-1");
    assert_eq!(window.tabs(), ["*House"]);
    window.keys("ctrl-shift-t");
    assert_eq!(window.tabs(), ["House", "*Garden"]);
    window.click("tab-0");
    assert_eq!(window.tabs(), ["*House", "Garden"]);
    window.keys("ctrl-w");
    assert_eq!(window.tabs(), ["*Garden"]);
}

#[gpui::test]
async fn what_was_typed_in_a_tab_is_saved_and_shown_in_the_others(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.keys("ctrl-t escape");
    assert_eq!(window.tabs(), ["Boat", "*Boat"]);
    window.focus_text();
    window.keys("ctrl-end");
    window.cx.simulate_input(" more");
    window.keys("ctrl-tab");
    assert_eq!(plain_text(&window.blocks()), "some words more");
    window.wait_for_autosave();
    assert_eq!(window.saved_note("Boat").preview, "some words more");
}

#[gpui::test]
async fn a_tab_of_a_deleted_note_does_not_come_back(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.keys("ctrl-t");
    pick_in_search(&mut window, "Garden");
    window.keys("ctrl-w");
    let page = window.saved_note("Garden").id;
    window.update_library(|library, cx| {
        library.trash_note(page, cx);
        library.delete_note_forever(page, cx);
    });
    window.keys("ctrl-shift-t");
    assert_eq!(window.tabs(), ["*Boat"]);
}

#[gpui::test]
async fn a_page_opens_in_a_tab_behind(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    let page = window.saved_note("House").id;
    window.note().update(&mut window.cx, |_, cx| {
        cx.emit(NotePaneEvent::OpenPageInTab(PageLink::page(page)));
    });
    window.settle();
    assert_eq!(window.tabs(), ["*Boat", "House"]);
}

#[gpui::test]
async fn shortcuts_can_be_changed_and_are_kept(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.keys("ctrl-,");
    window.click("settings-Shortcuts");
    window.click("tars::OpenTab");
    window.keys("ctrl-alt-t");
    // Those belong to the toggles in the text.
    assert!(window.is_shown("take-keys"));
    window.click("take-keys");
    window.keys("escape ctrl-t");
    assert_eq!(window.tabs(), ["*Boat"]);
    window.keys("ctrl-alt-t escape");
    assert_eq!(window.tabs(), ["Boat", "*Boat"]);

    let mut window = window.reopen(cx).await;
    window.keys("ctrl-alt-t escape");
    assert_eq!(window.tabs().len(), 2);
    window.update_library(|library, cx| {
        library.update_settings(cx, |settings| settings.shortcuts.clear());
    });
    window.keys("ctrl-t escape");
    assert_eq!(window.tabs().len(), 3);
}

#[gpui::test]
async fn the_toolbar_shows_what_was_chosen(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.update_library(|library, cx| {
        library.update_settings(cx, |settings| {
            settings.toolbar = vec![ToolbarButton::Theme, ToolbarButton::NewTab];
        });
    });
    assert!(window.is_shown("toolbar-NewTab") && window.is_shown("toolbar-Theme"));
    assert!(!window.is_shown("toolbar-Search"));
}

#[gpui::test]
async fn a_look_changes_the_window_and_is_kept(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    let colors = |window: &mut Harness| {
        window.cx.update(|_, cx| {
            let theme = cx.theme();
            (theme.background, theme.radius, theme.radius_lg)
        })
    };
    let before = colors(&mut window);
    window.keys("ctrl-,");
    window.click("settings-Appearance");
    for name in ["look-Dots", "look-Glass", "look-Blueprint"] {
        window.click(name);
        assert_ne!(colors(&mut window), before, "{name}");
    }
    let mut window = window.reopen(cx).await;
    assert_ne!(colors(&mut window), before);
    let look = window.update_library(|library, _| library.settings().look);
    assert_eq!(look, Look::Blueprint);
    // The classic look comes back as it was.
    window.keys("ctrl-,");
    window.click("settings-Appearance");
    window.click("look-Classic");
    assert_eq!(colors(&mut window), before);
}

#[gpui::test]
async fn text_on_glass_follows_the_picture(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    let folder = tempfile::tempdir().unwrap();
    let add = |window: &mut Harness, name: &str, shade: u8| {
        let path = folder.path().join(name);
        let picture = image::RgbImage::from_pixel(40, 20, image::Rgb([shade; 3]));
        picture.save(&path).unwrap();
        let added = window.update_library(|library, cx| library.add_backdrop(path, cx));
        let name = window.wait_for(added).unwrap();
        window.update_library(|library, cx| {
            library.update_settings(cx, |settings| {
                settings.look = Look::Glass;
                settings.theme = ThemeChoice::System;
                settings.backdrop = BackdropChoice::Own(name);
            });
        });
        window.settle();
        window.cx.update(|_, cx| cx.theme().foreground)
    };
    assert_eq!(add(&mut window, "night.png", 20), gpui::white());
    assert!(add(&mut window, "snow.png", 240).l < 0.2);
    assert_eq!(add(&mut window, "night.png", 20), gpui::white());

    // The copies are listed, and something else is refused.
    window.keys("ctrl-,");
    window.click("settings-Appearance");
    let names = window.update_library(|library, cx| library.backdrops(cx));
    let names = window.wait_for(names);
    assert_eq!(names, ["night 2.png", "night.png", "snow.png"]);
    let text = folder.path().join("words.txt");
    std::fs::write(&text, "words").unwrap();
    let added = window.update_library(|library, cx| library.add_backdrop(text, cx));
    assert!(window.wait_for(added).is_err());

    // Without its file, one of the scenes takes its place.
    let removed = window.update_library(|library, cx| library.remove_backdrop("night 2.png", cx));
    window.wait_for(removed);
    let mut window = window.reopen(cx).await;
    window.settle();
    assert_eq!(
        window.cx.update(|_, cx| cx.theme().foreground),
        gpui::white()
    );
}

#[gpui::test]
async fn searches_understand_everyday_words(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.keys("ctrl-p");
    window.cx.simulate_input("notes created today");
    window.settle();
    assert_eq!(window.found().len(), 3);
    window.keys("escape ctrl-p");
    window.cx.simulate_input("garden notes created last year");
    window.settle();
    assert!(window.found().is_empty());
    window.keys("escape ctrl-p");
    window.cx.simulate_input("garden edited today");
    window.settle();
    assert_eq!(window.found(), ["Garden"]);
    // The words themselves are in no note.
    window.click("search-words");
    assert!(window.found().is_empty());
}

/// A PDF of one page that says "walrus".
fn walrus_pdf() -> Vec<u8> {
    let content = "BT /F1 12 Tf 10 50 Td (walrus) Tj ET";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Contents 4 0 R /Resources \
         << /Font << /F1 << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> >> >> >>"
            .to_owned(),
        format!(
            "<< /Length {} >>\nstream\n{content}\nendstream",
            content.len()
        ),
    ];
    let mut file = "%PDF-1.4\n".to_owned();
    let mut places = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        places.push(file.len());
        file += &format!("{} 0 obj\n{object}\nendobj\n", index + 1);
    }
    let table = file.len();
    file += "xref\n0 5\n0000000000 65535 f \n";
    for place in places {
        file += &format!("{place:010} 00000 n \n");
    }
    file += &format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{table}\n%%EOF");
    file.into_bytes()
}

#[gpui::test]
async fn words_inside_a_pdf_are_found(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("letter.pdf");
    std::fs::write(&path, walrus_pdf()).unwrap();
    let added = window.update_library(|library, cx| library.add_file(NewFile::Path(path), cx));
    let file = window.wait_for(added).unwrap();
    let page = window.saved_note("House").id;
    window.update_library(|library, cx| {
        library.append_blocks(page, vec![Block::media(Media::of(file))], cx)
    });
    // It is read by the next look at the clock.
    window
        .cx
        .executor()
        .advance_clock(std::time::Duration::from_secs(30));
    window.settle();
    window.settle();
    window.keys("ctrl-p");
    window.cx.simulate_input("walrus");
    window.settle();
    assert_eq!(window.found(), ["House"]);
}

#[gpui::test]
async fn a_picture_becomes_an_emoji(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("Party Parrot.png");
    let picture = image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 30, 30, 255]));
    picture.save(&path).unwrap();
    let wrong = folder.path().join("notes.txt");
    std::fs::write(&wrong, "words").unwrap();

    let add = |window: &mut Harness, path: &std::path::Path| {
        let path = path.to_owned();
        let added = window.update_library(|library, cx| library.add_emoji("", path, cx));
        window.wait_for(added)
    };
    assert!(add(&mut window, &wrong).is_err());
    add(&mut window, &path).unwrap();

    window.focus_text();
    window.keys("ctrl-end");
    window.cx.simulate_input(" :parrot");
    window.keys("enter");
    assert!(plain_text(&window.blocks()).contains(":party_parrot:"));

    // It is still there after a restart, though no note had to use it.
    let window = window.reopen(cx).await;
    let library = window.library();
    library.read_with(&window.cx, |library, _| {
        let [emoji] = library.emoji() else {
            panic!("there is one emoji");
        };
        assert_eq!(emoji.name, "party_parrot");
        assert!(library.file_path(&emoji.hash).exists());
    });
}

#[gpui::test]
async fn everything_is_reached_without_a_mouse(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.update_library(|library, cx| {
        let plans = library.create_folder(None, cx);
        library.rename_folder(plans, "Plans".into(), cx);
        let inside = library.create_folder(Some(plans), cx);
        library.rename_folder(inside, "Inside".into(), cx);
        let page = library.notes_in(&crate::library::Source::AllNotes);
        let page = page.iter().find(|note| note.title == "House").unwrap().id;
        library.move_note(page, Some(inside), cx);
    });
    window.focus_text();
    // From the note back to the list, and on to the sidebar.
    window.keys("shift-f6 down");
    assert_eq!(window.selected_title().as_deref(), Some("House"));
    window.keys("shift-f6 down down down");
    assert_eq!(window.selected_title().as_deref(), Some("House"));
    // Left goes to the folder around it, then closes that one.
    window.keys("left left down");
    assert_eq!(window.selected_title(), None);
    window.keys("up right down");
    assert_eq!(window.selected_title().as_deref(), Some("House"));
    window.keys("f2");
    window.cx.simulate_input("Homes");
    window.keys("enter");
    let folders = window.saved().folders;
    assert!(folders.iter().any(|folder| folder.name == "Homes"));
    // Enter in the list goes to the text.
    window.keys("f6 enter ctrl-end");
    if !plain_text(&window.blocks()).ends_with("some words") {
        panic!("the note is not open");
    }
    window.cx.simulate_input("!");
    assert_eq!(plain_text(&window.blocks()), "some words!");
}

#[gpui::test]
async fn screen_readers_hear_the_window(cx: &mut TestAppContext) {
    let mut window = with_three_notes(cx).await;
    window.cx.simulate_accessibility_activation();
    window.focus_text();
    window.keys("ctrl-end enter");
    window.cx.simulate_input("[]buy 🙂 paint");
    window.settle();
    let tree = window.cx.update(|window, _| window.debug_a11y_tree_json());
    let tree = tree.unwrap();
    for text in [
        "All Notes",
        "Garden",
        "New note",
        "Title",
        "some words",
        "To do: buy 🙂 paint",
    ] {
        assert!(tree.contains(text), "{text} is missing");
    }
}

/// Folders with "bad" in their name are refused.
#[derive(Default)]
struct Folders {
    planned: RefCell<Vec<PathBuf>>,
}

impl NotesFolder for Folders {
    fn check(&self, _: &Path) -> Result<FolderChoice, SharedString> {
        Err("No.".into())
    }

    fn check_move(&self, chosen: &Path) -> Result<PathBuf, SharedString> {
        if chosen.ends_with("bad") {
            Err("No.".into())
        } else {
            Ok(chosen.join("Tars"))
        }
    }

    fn move_at_restart(&self, folder: &Path) -> Result<(), SharedString> {
        self.planned.borrow_mut().push(folder.to_owned());
        Ok(())
    }
}

#[gpui::test]
async fn notes_move_only_after_a_question(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.keys("ctrl-,");
    window.click("settings-About");
    // Nobody can say where else they could go.
    assert!(!window.is_shown("move-folder"));
    window.keys("escape");

    let folders = Rc::new(Folders::default());
    window
        .cx
        .update(|_, cx| crate::set_notes_folder(cx, folders.clone()));
    window.keys("ctrl-,");
    window.click("settings-About");
    let choose = |window: &mut Harness, folder: &str| {
        window.click("move-folder");
        let folder = PathBuf::from(folder);
        window
            .cx
            .simulate_path_prompt_response(|_| Some(vec![folder]));
        window.settle();
    };
    // This one is refused, so nothing is in the way of choosing again.
    choose(&mut window, "bad");
    choose(&mut window, "good");
    window.keys("escape");
    assert!(folders.planned.borrow().is_empty());
    choose(&mut window, "good");
    // Cancel comes first.
    window.keys("tab");
    window.press_enter();
    assert_eq!(*folders.planned.borrow(), [Path::new("good/Tars")]);
}
