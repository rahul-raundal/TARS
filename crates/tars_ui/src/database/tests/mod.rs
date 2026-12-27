//! Tests of the database views in a real window.

use gpui::{Modifiers, TestAppContext};
use tars_core::{BlockKind, NoteSummary, PageRole};
use tars_data::{Filter, FilterValue, RowValues, Total};

mod automations;
mod transfer;
mod views;

use super::*;
use crate::main_window::tests::Harness;

fn text(value: &str) -> Value {
    Value::Text(value.into())
}

impl Harness {
    /// Opens a new page that is a database with these properties beside the
    /// title. Each row starts with its title.
    async fn with_database(
        cx: &mut TestAppContext,
        layout: Layout,
        properties: &[(&str, PropertyType)],
        rows: &[&[Option<Value>]],
    ) -> (Self, PageId) {
        let mut window = Self::new(cx).await;
        window.write_note("Projects", "");
        window.wait_for_autosave();
        let page = window.saved_note("Projects").id;
        let mut schema = Schema::new(layout);
        schema.properties.truncate(1);
        let ids: Vec<_> = properties
            .iter()
            .map(|(name, kind)| {
                let id = schema.add_property(*kind);
                schema.property_mut(id).unwrap().name = (*name).into();
                id
            })
            .collect();
        for view in &mut schema.views {
            view.grouping = None;
        }
        if matches!(layout, Layout::Board | Layout::Form) {
            schema.views[0].form.questions.clear();
            let view = schema.views[0].id;
            schema.set_layout(view, layout);
        }
        window.update_library(|library, cx| {
            library.turn_into_database(page, schema.clone(), cx);
            for row in rows {
                let new = library
                    .add_row(page, schema.views[0].id, NewRow::default(), cx)
                    .unwrap();
                let mut edit = Edit::default();
                if let Some(Value::Text(title)) = &row[0] {
                    edit.titles.push((new, title.clone()));
                }
                for (property, value) in ids.iter().zip(&row[1..]) {
                    edit.cells.push(CellChange {
                        row: new,
                        property: *property,
                        value: value.clone(),
                    });
                }
                library.edit_database(page, edit, cx);
            }
        });
        (window, page)
    }

    fn database(&self) -> Entity<DatabaseView> {
        let note = self.note();
        note.read_with(&self.cx, |note, _| note.database().cloned())
            .expect("the open page is not a database")
    }

    fn change<R>(
        &mut self,
        change: impl FnOnce(&mut DatabaseView, &mut Window, &mut Context<DatabaseView>) -> R,
    ) -> R {
        let view = self.database();
        let result = self
            .cx
            .update(|window, cx| view.update(cx, |view, cx| change(view, window, cx)));
        self.settle();
        result
    }

    fn drag(&mut self, from: &'static str, to: &'static str) {
        let none = Modifiers::default();
        let from = self.cx.debug_bounds(from).unwrap().center();
        let to = self.cx.debug_bounds(to).unwrap().center();
        self.cx.simulate_mouse_move(from, None, none);
        self.settle();
        self.cx.simulate_mouse_down(from, MouseButton::Left, none);
        let halfway = from + (to - from) / 2.;
        for place in [halfway, to, to] {
            self.cx
                .simulate_mouse_move(place, Some(MouseButton::Left), none);
        }
        self.cx.simulate_mouse_up(to, MouseButton::Left, none);
        self.settle();
    }

    /// The titles of the shown rows, by group.
    fn rows(&self) -> Vec<Vec<String>> {
        let view = self.database();
        view.read_with(&self.cx, |view, cx| {
            let library = view.library.read(cx);
            let title = |page: &PageId| library.note(*page).unwrap().title.clone();
            let groups = view.shown.groups.iter();
            groups
                .map(|group| group.rows.iter().map(title).collect())
                .collect()
        })
    }

    fn schema(&self) -> Arc<Schema> {
        let view = self.database();
        view.read_with(&self.cx, |view, cx| view.schema(cx).unwrap())
    }

    fn property(&self, name: &str) -> PropertyId {
        let schema = self.schema();
        schema.live().find(|one| &*one.name == name).unwrap().id
    }

    /// What a cell shows, read back from the disk.
    fn saved_cell(&self, database: PageId, title: &str, property: &str) -> Option<String> {
        let row = self.saved_note(title).id;
        let schema = self.schema();
        let property = schema.live().find(|one| &*one.name == property).unwrap();
        let rows = self
            .store
            .run_blocking(move |stored| stored.rows(database))
            .unwrap();
        let value = rows[&row].cells.get(&property.id)?;
        Some(property.text(value, dates::today()))
    }
}

#[gpui::test]
async fn a_page_with_a_table_gets_rows_and_values_from_the_keyboard(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Notes", PropertyType::Text),
            ("Price", PropertyType::Number),
        ],
        &[],
    )
    .await;
    window.click("new-0");
    window.cx.simulate_input("Shed");
    window.keys("tab enter");
    window.cx.simulate_input("needs paint");
    window.keys("tab enter");
    window.cx.simulate_input("1,250.5");
    window.keys("enter");
    assert_eq!(window.rows(), [["Shed"]]);
    let saved = |property| window.saved_cell(page, "Shed", property);
    assert_eq!(saved("Notes").as_deref(), Some("needs paint"));
    assert_eq!(saved("Price").as_deref(), Some("1250.5"));

    // Undo takes back one cell at a time, and then the row.
    window.keys("ctrl-z");
    assert_eq!(window.saved_cell(page, "Shed", "Price"), None);
    window.keys("ctrl-y");
    let price = window.saved_cell(page, "Shed", "Price");
    assert_eq!(price.as_deref(), Some("1250.5"));
    window.keys("delete");
    assert_eq!(window.saved_cell(page, "Shed", "Price"), None);
}

#[gpui::test]
async fn typing_a_new_option_makes_and_chooses_it(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Kind", PropertyType::Select),
            ("Done", PropertyType::Checkbox),
        ],
        &[&[Some(text("Shed"))]],
    )
    .await;
    window.click("cell-Shed-Kind");
    window.cx.simulate_input("Garden");
    window.keys("enter");
    let kind = window.saved_cell(page, "Shed", "Kind");
    assert_eq!(kind.as_deref(), Some("Garden"));

    window.click("cell-Shed-Done");
    let done = window.saved_cell(page, "Shed", "Done");
    assert_eq!(done.as_deref(), Some("Yes"));

    // The option goes away again with the choice.
    window.keys("ctrl-z ctrl-z");
    let kind = window.property("Kind");
    let schema = window.schema();
    assert!(schema.property(kind).unwrap().kind.choices().is_empty());
}

#[gpui::test]
async fn a_database_inside_a_page_is_made_from_the_menu(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Home", "/table view");
    window.keys("enter");
    window.wait_for_autosave();
    let home = window.saved_note("Home").id;
    let saved = window.saved();
    assert_eq!(saved.databases.len(), 1);
    let table = saved.databases[0].page;
    let note = saved.notes.iter().find(|note| note.id == table).unwrap();
    assert_eq!(note.parent, Some(home));
    let blocks = window
        .store
        .run_blocking(move |stored| stored.blocks(home))
        .unwrap();
    let is_inline = |block: &tars_core::Block| matches!(&block.kind, BlockKind::Page { page, role, .. } if *page == table && *role == PageRole::Inline);
    assert!(blocks.iter().any(is_inline));

    window.click("new-0");
    window.cx.simulate_input("First");
    window.keys("enter");
    assert_eq!(window.saved_note("First").parent, Some(table));
    // Rows are not in the list of all notes.
    let rows = window.library().read_with(&window.cx, |library, _| {
        library.notes_in(&crate::library::Source::AllNotes).len()
    });
    assert_eq!(rows, 2, "the page and the database inside it");
}

#[gpui::test]
async fn filters_sorts_and_groups_change_what_is_shown(cx: &mut TestAppContext) {
    let (mut window, _) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Price", PropertyType::Number),
            ("Done", PropertyType::Checkbox),
        ],
        &[
            &[Some(text("Shed")), Some(Value::Number(30.)), None],
            &[
                Some(text("Pond")),
                Some(Value::Number(10.)),
                Some(Value::Checked),
            ],
            &[Some(text("Path")), Some(Value::Number(20.)), None],
        ],
    )
    .await;
    assert_eq!(window.rows(), [["Shed", "Pond", "Path"]]);
    let (price, done) = (window.property("Price"), window.property("Done"));
    window.change(|view, _, cx| {
        view.change_view(cx, |view| {
            view.sorts.push(tars_data::Sort {
                property: price,
                descending: true,
            });
            view.totals.insert(price, Total::Sum);
        });
    });
    assert_eq!(window.rows(), [["Shed", "Path", "Pond"]]);
    let total = window
        .database()
        .read_with(&window.cx, |view, _| view.shown.totals[0].1.clone());
    assert_eq!(total, "60");

    window.change(|view, _, cx| view.group_by(panels::Which::Outer, Some(done), cx));
    assert_eq!(window.rows(), [vec!["Shed", "Path"], vec!["Pond"]]);
    window.change(|view, _, cx| {
        let schema = view.schema(cx).unwrap();
        let mut filter = Filter::new(schema.property(price).unwrap());
        filter.set_operator(tars_data::Operator::Less);
        filter.value = FilterValue::Number(25.);
        view.change_view(cx, |view| view.filters.push(filter));
    });
    assert_eq!(window.rows(), [["Path"], ["Pond"]]);

    // A new row in a group gets its value.
    window.click("new-1");
    window.cx.simulate_input("Tap");
    window.keys("enter");
    let row = window.saved_note("Tap").id;
    let values = window
        .library()
        .read_with(&window.cx, |library, _| library.row(row).unwrap());
    assert_eq!(values.values.cells.get(&done), Some(&Value::Checked));
}

#[gpui::test]
async fn dragging_moves_rows_and_cards(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Status", PropertyType::Status)],
        &[
            &[Some(text("A")), None],
            &[Some(text("B")), None],
            &[Some(text("C")), None],
        ],
    )
    .await;
    window.drag("handle-A", "cell-C-Name");
    assert_eq!(window.rows(), [["B", "C", "A"]]);

    window.change(|view, _, cx| {
        let id = view.view;
        view.change_schema(cx, |schema| schema.set_layout(id, Layout::Board));
    });
    assert_eq!(window.rows(), [vec!["B", "C", "A"], vec![], vec![]]);
    window.cx.simulate_resize(gpui::size(px(1600.), px(900.)));
    window.settle();
    window.drag("card-C", "board-column-2");
    assert_eq!(window.rows(), [vec!["B", "A"], vec![], vec!["C"]]);
    let status = window.saved_cell(page, "C", "Status");
    assert_eq!(status.as_deref(), Some("Done"));
}

#[gpui::test]
async fn changing_a_type_warns_before_values_are_lost(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Size", PropertyType::Text)],
        &[
            &[Some(text("Shed")), Some(text("12"))],
            &[Some(text("Pond")), Some(text("large"))],
        ],
    )
    .await;
    let size = window.property("Size");
    window.change(|view, window, cx| view.change_type(size, PropertyType::Number, window, cx));
    assert!(window.cx.update(|window, cx| window.has_active_dialog(cx)));
    let saved = window.saved_cell(page, "Pond", "Size");
    assert_eq!(saved.as_deref(), Some("large"));

    // Nothing is lost here, so nothing is asked.
    window.cx.update(|window, cx| window.close_dialog(cx));
    window.settle();
    window.change(|view, window, cx| view.change_type(size, PropertyType::Select, window, cx));
    assert!(!window.cx.update(|window, cx| window.has_active_dialog(cx)));
    let saved = window.saved_cell(page, "Pond", "Size");
    assert_eq!(saved.as_deref(), Some("large"));
}

#[gpui::test]
async fn a_row_opens_beside_the_table_and_the_next_one_follows(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Notes", PropertyType::Text)],
        &[&[Some(text("Shed")), None], &[Some(text("Pond")), None]],
    )
    .await;
    window.click("cell-Shed-Name");
    window.keys("escape");
    window.click("open-row-Shed");
    let shown = |window: &Harness| {
        let note = window.note();
        note.read_with(&window.cx, |note, cx| {
            let peek = note.peek()?.read(cx).page()?;
            Some(note_title(&window.library(), peek, cx))
        })
    };
    assert_eq!(shown(&window).as_deref(), Some("Shed"));
    assert!(window.cx.debug_bounds("row-properties").is_some());

    // Text goes to the page of the row, and values to the database.
    window.cx.simulate_input("a page");
    window.click("name-Notes");
    window.keys("escape");
    window.keys("ctrl-shift-j");
    assert_eq!(shown(&window).as_deref(), Some("Pond"));
    let shed = window.saved_note("Shed").id;
    let blocks = window
        .store
        .run_blocking(move |stored| stored.blocks(shed))
        .unwrap();
    assert_eq!(tars_core::plain_text(&blocks), "a page");
    window.click("close-peek");
    assert_eq!(shown(&window), None);
    assert_eq!(window.saved_note("Pond").parent, Some(page));
}

fn note_title(library: &Entity<Library>, page: PageId, cx: &App) -> String {
    library.read(cx).note(page).unwrap().title.clone()
}

#[gpui::test]
async fn a_deleted_property_comes_back_with_its_values(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Notes", PropertyType::Text)],
        &[&[Some(text("Shed")), Some(text("old"))]],
    )
    .await;
    let notes = window.property("Notes");
    window.change(|view, _, cx| view.delete_property(notes, cx));
    assert!(window.cx.debug_bounds("column-Notes").is_none());
    window.change(|view, _, cx| view.change_schema(cx, |schema| schema.restore_property(notes)));
    assert!(window.cx.debug_bounds("column-Notes").is_some());
    let value = window.saved_cell(page, "Shed", "Notes");
    assert_eq!(value.as_deref(), Some("old"));
}

#[gpui::test]
async fn a_locked_database_keeps_its_properties_but_not_its_rows(cx: &mut TestAppContext) {
    let (mut window, page) = Harness::with_database(
        cx,
        Layout::Table,
        &[("Notes", PropertyType::Text)],
        &[&[Some(text("Shed")), None]],
    )
    .await;
    window.change(|view, _, cx| view.change_schema(cx, |schema| schema.locked = true));
    window.click("cell-Shed-Notes");
    window.cx.simulate_input("still works");
    window.keys("enter");
    let value = window.saved_cell(page, "Shed", "Notes");
    assert_eq!(value.as_deref(), Some("still works"));
    let access = window
        .database()
        .read_with(&window.cx, |view, cx| view.access(cx));
    assert!(access.rows && !access.properties && !access.views);
}

#[gpui::test]
async fn ten_thousand_rows_open_and_only_some_are_drawn(cx: &mut TestAppContext) {
    let (window, page) =
        Harness::with_database(cx, Layout::Table, &[("Price", PropertyType::Number)], &[]).await;
    let price = window.property("Price");
    let rows: Vec<_> = (0..10_000_u32)
        .map(|number| {
            let note = NoteSummary {
                title: format!("Row {number}"),
                parent: Some(page),
                ..NoteSummary::new(None)
            };
            let values = RowValues {
                is_template: false,
                number: u64::from(number) + 1,
                position: f64::from(number),
                cells: [(price, Value::Number(f64::from(number % 100)))].into(),
            };
            (note, values)
        })
        .collect();
    window
        .store
        .run_blocking(move |stored| stored.add_rows(page, &rows))
        .unwrap();
    let mut window = window.reopen(cx).await;
    window.open_note("Projects");
    assert_eq!(window.rows()[0].len(), 10_000);
    assert!(window.cx.debug_bounds("cell-Row 0-Price").is_some());
    assert!(window.cx.debug_bounds("cell-Row 500-Price").is_none());
    window.change(|view, _, cx| {
        view.change_view(cx, |view| {
            view.sorts.push(tars_data::Sort {
                property: price,
                descending: true,
            });
        });
    });
    assert_eq!(window.rows()[0][0], "Row 99");
}

#[gpui::test]
async fn cards_and_lines_show_their_properties(cx: &mut TestAppContext) {
    let (mut window, _) = Harness::with_database(
        cx,
        Layout::Table,
        &[
            ("Price", PropertyType::Number),
            ("Done", PropertyType::Checkbox),
            ("Status", PropertyType::Status),
        ],
        &[&[
            Some(text("Shed")),
            Some(Value::Number(30.)),
            Some(Value::Checked),
        ]],
    )
    .await;
    for (layout, name) in [
        (Layout::List, "row-Shed"),
        (Layout::Gallery, "card-Shed"),
        (Layout::Board, "card-Shed"),
    ] {
        window.change(|view, _, cx| {
            let id = view.view;
            view.change_schema(cx, |schema| schema.set_layout(id, layout));
        });
        for property in ["Price", "Done", "Status"] {
            let property = window.property(property);
            window.change(|view, _, cx| {
                let id = view.view;
                view.change_schema(cx, |schema| {
                    schema.change_column(id, property, |column| column.visible = true);
                });
            });
        }
        assert!(window.cx.debug_bounds(name).is_some());
    }
}

#[gpui::test]
async fn the_table_scrolls_sideways_to_the_selected_cell(cx: &mut TestAppContext) {
    let names = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let properties = names.map(|name| (name, PropertyType::Text));
    let rows: &[&[Option<Value>]] = &[&[Some(text("Shed"))]];
    let (mut window, _) = Harness::with_database(cx, Layout::Table, &properties, rows).await;
    let table = window.cx.debug_bounds("table").unwrap();
    assert!(window.cx.debug_bounds("cell-Shed-H").unwrap().right() > table.right());
    window.click("cell-Shed-A");
    window.keys("escape right right right right right right right");
    let cell = window.cx.debug_bounds("cell-Shed-H").unwrap();
    assert!(cell.right() <= table.right() && cell.left() >= table.left());
    window.keys("left left left left left left left");
    let cell = window.cx.debug_bounds("cell-Shed-A").unwrap();
    assert!(cell.left() >= table.left());
}

#[gpui::test]
async fn frozen_columns_stay_while_the_rest_scrolls(cx: &mut TestAppContext) {
    let names = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let properties = names.map(|name| (name, PropertyType::Text));
    let rows: &[&[Option<Value>]] = &[&[Some(text("Shed"))]];
    let (mut window, _) = Harness::with_database(cx, Layout::Table, &properties, rows).await;
    let title = window.property("Name");
    window.change(|view, _, cx| view.change_view(cx, |view| view.freeze = Some(title)));
    let place = |window: &mut Harness, name| window.cx.debug_bounds(name).unwrap();
    let before = place(&mut window, "cell-Shed-Name");
    window.click("cell-Shed-A");
    window.keys("escape right right right right right right right");
    assert_eq!(place(&mut window, "cell-Shed-Name"), before);
    assert_eq!(place(&mut window, "column-Name").left(), before.left());
    // Going back, the frozen column doesn't cover the selected cell.
    window.keys("left left left left left left left");
    assert!(place(&mut window, "cell-Shed-A").left() >= before.right());
}

#[gpui::test]
async fn a_table_with_text_fills_a_database(cx: &mut TestAppContext) {
    let mut window = Harness::new(cx).await;
    window.write_note("Projects", "");
    window.wait_for_autosave();
    let page = window.saved_note("Projects").id;
    let names = ["Job", "Price", "Price", ""].map(String::from);
    let lines = vec![["Shed", "12", "", "x"].map(String::from).to_vec()];
    window.update_library(|library, cx| library.fill_database(page, &names, lines, cx));
    let names: Vec<_> = window
        .schema()
        .live()
        .map(|one| one.name.to_string())
        .collect();
    assert_eq!(names[..3], ["Job", "Price", "Price 1"]);
    assert_eq!(window.rows(), [["Shed"]]);
    let price = window.saved_cell(page, "Shed", "Price");
    assert_eq!(price.as_deref(), Some("12"));
}

#[gpui::test]
async fn a_table_works_without_a_mouse(cx: &mut TestAppContext) {
    let rows: &[&[Option<Value>]] = &[&[Some(text("Shed"))], &[Some(text("Pond"))]];
    let properties = [("Job", PropertyType::Text)];
    let (mut window, _) = Harness::with_database(cx, Layout::Table, &properties, rows).await;
    // Enter in the list goes to the table, and the first arrow to its first cell.
    window.keys("shift-f6 enter down");
    let selected = |window: &mut Harness| window.change(|view, _, _| view.selected);
    let name = window.property("Name");
    let first = selected(&mut window).unwrap();
    assert_eq!(first.1, name);
    window.keys("down right");
    let second = selected(&mut window).unwrap();
    assert_ne!(second.0, first.0);
    assert_eq!(second.1, window.property("Job"));
}

#[gpui::test]
async fn a_board_works_without_a_mouse(cx: &mut TestAppContext) {
    let rows: &[&[Option<Value>]] = &[&[Some(text("Shed"))]];
    let properties = [("Job", PropertyType::Text)];
    let (mut window, _) = Harness::with_database(cx, Layout::Gallery, &properties, rows).await;
    // Some of what Tab stops at on the way opens a menu, so it starts over.
    for stops in 1..20 {
        window.keys("escape shift-f6 enter");
        for _ in 0..stops {
            window.keys("tab");
        }
        window.press_enter();
        if window.cx.debug_bounds("peek").is_some() {
            return;
        }
    }
    panic!("Tab never got to the card");
}
