//! Tests of exporting, importing and adding the rows of CSV files.

use std::path::{Path, PathBuf};

use tars_core::Checklist;
use tars_transfer::{Format, ImportKind};

use super::*;
use crate::{
    database::csv_form,
    library::transfer::{ExportScope, ExportTo, Exported, ImportDone, LeftOut},
};

impl Harness {
    fn export(&mut self, scope: ExportScope, folder: &Path) -> Exported {
        let to = ExportTo::Folder(Format::Markdown, folder.to_owned());
        let task = self.update_library(|library, cx| library.export(scope, to, cx));
        self.wait_for(task).unwrap()
    }

    fn import(&mut self, kind: ImportKind, paths: Vec<PathBuf>) -> ImportDone {
        let task = self.update_library(|library, cx| library.import(kind, paths, None, cx));
        self.wait_for(task).unwrap()
    }
}

#[gpui::test]
async fn all_notes_come_back_after_an_export(cx: &mut TestAppContext) {
    let (mut window, database) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Price", PropertyType::Number),
            ("Done", PropertyType::Checkbox),
        ],
        &[
            &[
                Some(text("Shed")),
                Some(Value::Number(12.5)),
                Some(Value::Checked),
            ],
            &[Some(text("Fence")), None, None],
        ],
    )
    .await;
    let folder = window.update_library(|library, cx| {
        let folder = library.create_folder(None, cx);
        library.rename_folder(folder, "Garden".into(), cx);
        library.move_note(database, Some(folder), cx);
        folder
    });
    window.write_note("Tools", "[] spade");
    window.write_note("Old", "gone");
    window.wait_for_autosave();
    let old = window.saved_note("Old").id;
    window.update_library(|library, cx| library.archive(old, cx));
    // Not saved yet when the export starts.
    window.write_note("Last", "just typed");

    let out = tempfile::tempdir().unwrap();
    let done = window.export(ExportScope::All, out.path());
    assert_eq!(done.path, out.path());
    assert_eq!(done.pages, 5);
    let left_out = LeftOut {
        locked: 0,
        archived: 1,
    };
    assert_eq!(done.left_out, left_out);
    let csv = std::fs::read_to_string(out.path().join("Garden/Projects.csv")).unwrap();
    assert_eq!(csv, "\u{feff}Name,Price,Done\nShed,12.5,Yes\nFence,,No\n");

    let mut window = Harness::new(cx).await;
    let back = window.import(ImportKind::Folder, vec![out.path().to_owned()]);
    assert_eq!((back.pages, back.unread.len(), back.unused), (5, 0, 0));
    let last = window.saved_note("Last");
    assert_eq!(last.preview, "just typed");
    let tools = window.saved_note("Tools");
    assert_eq!(tools.checklist, Checklist::Unfinished);
    let saved = window.saved();
    let garden = saved
        .folders
        .iter()
        .find(|folder| folder.name == "Garden")
        .unwrap();
    // Inside the folder that the import made for itself.
    assert!(garden.parent.is_some() && garden.id != folder);
    let projects = window.saved_note("Projects");
    assert_eq!(projects.folder, Some(garden.id));
    // The window knows them without a restart.
    window.show(crate::library::Source::Folder(garden.id));
    window.open_note("Projects");
    assert_eq!(window.rows(), [["Shed", "Fence"]]);
    let cell = |name| window.saved_cell(projects.id, "Shed", name);
    assert_eq!(cell("Price").as_deref(), Some("12.5"));
    assert_eq!(cell("Done").as_deref(), Some("Yes"));
    window.click("new-0");
    window.cx.simulate_input("Gate");
    window.keys("enter");
    assert_eq!(window.rows(), [["Shed", "Fence", "Gate"]]);
}

#[gpui::test]
async fn a_failed_import_changes_nothing(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    let before = window.saved();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("bad.zip");
    std::fs::write(&file, "this is no archive").unwrap();
    let task =
        window.update_library(|library, cx| library.import(ImportKind::Zip, vec![file], None, cx));
    let why = window.wait_for(task).unwrap_err();
    assert_eq!(why, "This ZIP file is damaged or has a password.");
    assert_eq!(window.saved(), before);
}

#[gpui::test]
async fn a_csv_file_adds_rows_to_a_database(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Price", PropertyType::Number),
            ("Kind", PropertyType::Select),
        ],
        &[&[Some(text("Shed"))]],
    )
    .await;
    let line = |text: &str| text.split(',').map(str::to_owned).collect::<Vec<_>>();
    let table = (
        line("Name,price,Kind,Colour"),
        vec![line("Gate,7,Garden,red"), line("Bench,a lot,Garden,blue")],
    );
    let library = window.library();
    window
        .cx
        .update(|w, cx| csv_form::show(library, page, table, w, cx));
    window.settle();
    window.click("import-csv");
    assert_eq!(window.rows(), [["Shed", "Gate", "Bench"]]);
    let cell = |title, name| window.saved_cell(page, title, name);
    assert_eq!(cell("Gate", "Price").as_deref(), Some("7"));
    assert_eq!(cell("Bench", "Price"), None);
    assert_eq!(cell("Bench", "Kind").as_deref(), Some("Garden"));
    window.update_library(|library, cx| library.undo_in_database(page, cx));
    assert_eq!(window.rows(), [["Shed"]]);
}
