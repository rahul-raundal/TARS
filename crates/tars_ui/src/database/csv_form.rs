//! Adds the lines of a CSV file to a database that is already there.

use std::cell::RefCell;

use gpui::{App, Context, Entity, PathPromptOptions, SharedString, Window, div, prelude::*, rems};
use gpui_component::{
    ActiveTheme as _, Disableable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::Notification,
    v_flex,
};
use tars_core::{PageId, PropertyId};
use tars_data::Schema;
use tars_transfer::read_table;

use super::{range::Titles, select};
use crate::{dates, library::Library};

/// Larger files are not tables that anyone looks at.
const LARGEST: u64 = 200 * 1024 * 1024;

struct CsvForm {
    library: Entity<Library>,
    database: PageId,
    header: Vec<String>,
    rows: Vec<Vec<String>>,
    /// Which property each column goes to.
    columns: Vec<Option<PropertyId>>,
}

/// The first line and the others.
type Table = (Vec<String>, Vec<Vec<String>>);

fn read_file(path: &std::path::Path) -> Result<Table, &'static str> {
    let size = std::fs::metadata(path).map(|data| data.len());
    if size.is_ok_and(|size| size > LARGEST) {
        return Err("This file is too large.");
    }
    let bytes = std::fs::read(path).map_err(|error| {
        tracing::error!(kind = ?error.kind(), "could not read a CSV file");
        "This file can't be read. Is it open in another app?"
    })?;
    let table = read_table(&bytes).map_err(|_| "This is not a CSV file.")?;
    if table.0.is_empty() || table.1.is_empty() {
        return Err("This file has no rows. Its first line must name the columns.");
    }
    Ok(table)
}

/// Asks for a CSV file, and then where each of its columns goes.
pub(super) fn open(library: Entity<Library>, database: PageId, window: &mut Window, cx: &mut App) {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("Import".into()),
    });
    window
        .spawn(cx, async move |cx| {
            // An error means that the dialog went away without an answer.
            let paths = paths.await.ok().and_then(Result::ok).flatten();
            let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else {
                return;
            };
            let table = cx.background_spawn(async move { read_file(&path) }).await;
            // An error here means that the window was closed.
            cx.update(|window, cx| match table {
                Ok(table) => show(library, database, table, window, cx),
                Err(why) => window.push_notification(Notification::error(why), cx),
            })
            .ok();
        })
        .detach();
}

/// Lets the user choose where the columns of a table go.
pub(crate) fn show(
    library: Entity<Library>,
    database: PageId,
    (header, rows): Table,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(schema) = library.read(cx).schema(database) else {
        return;
    };
    let columns = schema.match_columns(&header);
    let form = cx.new(|_| CsvForm {
        library,
        database,
        header,
        rows,
        columns,
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("Import CSV")
            .w(gpui::px(480.))
            // The form has buttons of its own.
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}

impl CsvForm {
    fn import(&self, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.read(cx);
        let Some(mut schema) = library.schema(self.database).map(|old| Schema::clone(old)) else {
            return window.close_dialog(cx);
        };
        let titles = Titles {
            library,
            known: RefCell::default(),
        };
        let find = |property: &_, title: &str| titles.find(property, title);
        let rows = schema.read_rows(&self.columns, &self.rows, dates::today(), &find);
        let misfits: usize = rows.iter().map(|row| row.misfits).sum();
        let count = rows.len();
        self.library.update(cx, |library, cx| {
            library.add_table_rows(self.database, schema, rows, cx);
        });
        window.close_dialog(cx);
        let added = match count {
            1 => "Added one row.".to_owned(),
            _ => format!("Added {count} rows."),
        };
        let notification = match misfits {
            0 => Notification::success(added),
            1 => Notification::warning(format!("{added} One cell did not fit its property.")),
            _ => Notification::warning(format!(
                "{added} {misfits} cells did not fit their property."
            )),
        };
        window.push_notification(notification, cx);
    }

    fn column(
        &self,
        index: usize,
        options: Vec<(SharedString, Option<PropertyId>)>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let name = self.header.get(index).map_or("", |name| name.trim());
        let sample = self.rows.iter().filter_map(|row| row.get(index));
        let sample = sample.map(|text| text.trim()).find(|text| !text.is_empty());
        let name = if name.is_empty() {
            format!("Column {}", index + 1)
        } else {
            name.to_owned()
        };
        h_flex()
            .gap_3()
            .py_1()
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(name))
                    .child(
                        div()
                            .text_xs()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .children(sample.map(str::to_owned)),
                    ),
            )
            .child(select(
                ("csv-column", index),
                &self.columns.get(index).copied().flatten(),
                options,
                cx,
                move |this: &mut Self, chosen, _, cx| {
                    // Two columns can't fill one property.
                    if chosen.is_some() {
                        for column in &mut this.columns {
                            if *column == chosen {
                                *column = None;
                            }
                        }
                    }
                    if let Some(column) = this.columns.get_mut(index) {
                        *column = chosen;
                    }
                    cx.notify();
                },
            ))
    }
}

impl Render for CsvForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let schema = self.library.read(cx).schema(self.database);
        let mut options: Vec<(SharedString, _)> = vec![("Leave out".into(), None)];
        for property in schema.iter().flat_map(|schema| schema.live()) {
            if property.accepts_text() {
                options.push((property.name.to_string().into(), Some(property.id)));
            }
        }
        let has_any = self.columns.iter().any(Option::is_some);
        let columns: Vec<_> = (0..self.columns.len())
            .map(|index| self.column(index, options.clone(), cx))
            .collect();
        let count = self.rows.len();
        v_flex()
            .gap_4()
            .child("Choose the property for each column. The rows are added below those that are there.")
            .child(
                v_flex()
                    .id("csv-columns")
                    .max_h(rems(20.))
                    .overflow_y_scroll()
                    .children(columns),
            )
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("cancel-csv")
                            .label("Cancel")
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                    )
                    .child(
                        Button::new("import-csv")
                            .primary()
                            .label(match count {
                                1 => "Add One Row".to_owned(),
                                _ => format!("Add {count} Rows"),
                            })
                            .disabled(!has_any)
                            .debug_selector(|| "import-csv".into())
                            .on_click(cx.listener(|this, _, window, cx| this.import(window, cx))),
                    ),
            )
    }
}
