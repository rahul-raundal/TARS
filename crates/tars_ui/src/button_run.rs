//! Does the steps of a button or an automation, one after the other.

use std::{rc::Rc, sync::Arc};

use gpui::{App, Entity, SharedString, Task, Window, div, prelude::*};
use gpui_component::{
    WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    notification::Notification,
};
use tars_core::{Block, PageId, from_markdown, is_safe_link, normalize_link};
use tars_data::{
    CellChange, Data, Edit, EditPages, InsertPlace, Kind, Open, Problem, Property, Row, SetCell,
    SetTo, Step, Value, World,
};

use crate::{
    desktop::{self, Notice},
    library::{
        Library, LibraryEvent,
        databases::{NewRow, Template},
    },
};

/// Adds blocks beside the button. Returns whether it could.
type Insert = Rc<dyn Fn(InsertPlace, Vec<Block>, &mut Window, &mut App) -> bool>;

type OpenPage = Rc<dyn Fn(PageId, &mut Window, &mut App)>;

pub(crate) struct Pressed {
    pub library: Entity<Library>,
    /// The row that the button belongs to, or the page if it is a row.
    pub row: Option<PageId>,
    /// Only for buttons between the blocks of a page.
    pub insert: Option<Insert>,
    pub open: OpenPage,
}

/// What the steps before have left for the next ones.
struct Run {
    pressed: Pressed,
    steps: Vec<Step>,
    next: usize,
    names: Vec<(Arc<str>, Kind, Data)>,
    added: Option<PageId>,
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("a page to open was not chosen or is deleted")]
    NoPage,
    #[error("the database was not chosen or is deleted")]
    NoDatabase,
    #[error("this is not a web address")]
    NoAddress,
    #[error("only a button in a row can edit “this page”")]
    NoRow,
    #[error("the blocks could not be added here")]
    NoPlace,
    #[error("the variable “{0}” has a mistake: {1}")]
    Variable(Arc<str>, String),
    #[error("the value for “{0}” has a mistake: {1}")]
    Value(Arc<str>, String),
}

/// The databases that the steps read or change.
fn databases(steps: &[Step], row: Option<PageId>, library: &Library) -> Vec<PageId> {
    let own = row.and_then(|row| library.database_of(row));
    let steps = steps.iter().filter_map(|step| match step {
        Step::Add { database, .. }
        | Step::Edit {
            pages: EditPages::In { database, .. },
            ..
        }
        | Step::Archive(EditPages::In { database, .. }) => *database,
        Step::Insert { .. }
        | Step::Edit {
            pages: EditPages::This,
            ..
        }
        | Step::Confirm { .. }
        | Step::Open(_)
        | Step::Archive(EditPages::This)
        | Step::Notify { .. }
        | Step::Define(_) => None,
    });
    own.into_iter().chain(steps).collect()
}

/// Starts once whoever calls this is done, as the steps can change it as well.
pub(crate) fn run(pressed: Pressed, steps: Vec<Step>, window: &Window, cx: &mut App) {
    window.defer(cx, move |window, cx| start(pressed, steps, window, cx));
}

fn start(pressed: Pressed, steps: Vec<Step>, window: &mut Window, cx: &mut App) {
    let library = pressed.library.clone();
    let reading = library.update(cx, |library, cx| {
        let needed = databases(&steps, pressed.row, library);
        library.read_rows(&needed, cx)
    });
    let run = Run {
        pressed,
        steps,
        next: 0,
        names: Vec::new(),
        added: None,
    };
    if reading.is_ready() {
        return run.go_on(window, cx);
    }
    window
        .spawn(cx, async move |cx| {
            reading.await;
            // An error here means the window was closed.
            cx.update(|window, cx| run.go_on(window, cx)).ok();
        })
        .detach();
}

/// Does the steps of an automation, which has no window. What it changes starts
/// no other automation.
pub(crate) fn run_automation(
    library: Entity<Library>,
    name: &str,
    row: Option<PageId>,
    steps: Vec<Step>,
    cx: &mut App,
) -> Task<()> {
    let reading = library.update(cx, |library, cx| {
        let needed = databases(&steps, row, library);
        library.read_rows(&needed, cx)
    });
    let name = name.to_owned();
    cx.spawn(async move |cx| {
        reading.await;
        cx.update(|cx| {
            let mut run = Run {
                pressed: Pressed {
                    library: library.clone(),
                    row,
                    insert: None,
                    open: Rc::new(|_, _, _| {}),
                },
                steps: Vec::new(),
                next: 0,
                names: Vec::new(),
                added: None,
            };
            library.update(cx, |library, _| library.set_automatic(true));
            for (index, step) in steps.into_iter().enumerate() {
                if let Err(problem) = run.step(step, None, cx) {
                    let step = index + 1;
                    let text =
                        format!("The automation “{name}” stopped at step {step}: {problem}.");
                    library.update(cx, |_, cx| cx.emit(LibraryEvent::Notice(text.into())));
                    break;
                }
            }
            library.update(cx, |library, _| library.set_automatic(false));
        });
    })
}

impl Run {
    fn go_on(mut self, window: &mut Window, cx: &mut App) {
        while let Some(step) = self.steps.get(self.next).cloned() {
            self.next += 1;
            if let Step::Confirm { text } = step {
                return self.confirm(&text, window, cx);
            }
            if let Err(problem) = self.step(step, Some(window), cx) {
                let text = format!("Step {} of the button failed: {problem}.", self.next);
                return window.push_notification(Notification::error(text), cx);
            }
        }
    }

    /// Goes on with the rest if the user says so.
    fn confirm(self, text: &str, window: &mut Window, cx: &mut App) {
        let text = SharedString::from(if text.trim().is_empty() {
            "Are you sure?".to_owned()
        } else {
            text.to_owned()
        });
        // The dialog is drawn many times, but goes on only once.
        let rest = Rc::new(std::cell::Cell::new(Some(self)));
        window.open_dialog(cx, move |dialog, _, _| {
            let rest = rest.clone();
            let go_on = Rc::new(move |window: &mut Window, cx: &mut App| {
                if let Some(run) = rest.take() {
                    run.go_on(window, cx);
                }
            });
            dialog
                .title("Continue?")
                .on_ok({
                    let go_on = go_on.clone();
                    move |_, window, cx| {
                        go_on(window, cx);
                        true
                    }
                })
                .child(div().text_sm().child(text.clone()))
                .footer(
                    h_flex()
                        .w_full()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("stop-button")
                                .label("Cancel")
                                .on_click(|_, window, cx| window.close_dialog(cx)),
                        )
                        .child(
                            Button::new("continue-button")
                                .primary()
                                .label("Continue")
                                .on_click(move |_, window, cx| {
                                    window.close_dialog(cx);
                                    go_on(window, cx);
                                }),
                        ),
                )
        });
    }

    fn step(
        &mut self,
        step: Step,
        window: Option<&mut Window>,
        cx: &mut App,
    ) -> Result<(), Failure> {
        match step {
            Step::Insert { place, text } => {
                let blocks = from_markdown(&text)
                    .unwrap_or_else(|| text.lines().map(Block::paragraph).collect());
                let insert = self.pressed.insert.as_ref().ok_or(Failure::NoPlace)?;
                if insert(place, blocks, window.ok_or(Failure::NoPlace)?, cx) {
                    Ok(())
                } else {
                    Err(Failure::NoPlace)
                }
            }
            Step::Add { database, set } => self.add(database, &set, cx),
            Step::Edit { pages, set } => self.edit(&pages, &set, cx),
            Step::Confirm { .. } => Ok(()),
            Step::Open(open) => self.open(&open, window.ok_or(Failure::NoPlace)?, cx),
            Step::Archive(pages) => {
                let (_, rows) = self.pages(&pages, cx)?;
                self.pressed
                    .library
                    .update(cx, |library, cx| library.archive_all(&rows, cx));
                Ok(())
            }
            Step::Notify { text } => {
                let library = self.pressed.library.clone();
                let page = self.pressed.row;
                let title = page.and_then(|page| library.read(cx).title(page));
                let notice = Notice {
                    title: title.map_or_else(|| "Tars".into(), Into::into),
                    text: text.to_string().into(),
                    page,
                };
                desktop::notify(&library, notice, cx);
                Ok(())
            }
            Step::Define(variables) => {
                let world = self.world(None, cx);
                for variable in variables {
                    let wrong = |why: String| Failure::Variable(variable.name.clone(), why);
                    let (kind, data) = self
                        .work_out(&world, &variable.formula, self.pressed.row, cx)
                        .map_err(wrong)?;
                    self.names.push((variable.name.clone(), kind, data));
                }
                Ok(())
            }
        }
    }

    /// Everything as it is now, as steps before may have changed it.
    fn world(&self, database: Option<PageId>, cx: &App) -> World {
        let library = self.pressed.library.read(cx);
        let own = self.pressed.row.and_then(|row| library.database_of(row));
        let pages: Vec<_> = own.into_iter().chain(database).collect();
        library.world_of(&pages)
    }

    fn work_out(
        &self,
        world: &World,
        formula: &str,
        page: Option<PageId>,
        cx: &App,
    ) -> Result<(Kind, Data), String> {
        let library = self.pressed.library.read(cx);
        let database = page.and_then(|page| library.database_of(page));
        // Names of another database are not known, but dates and text work.
        let database = database.unwrap_or_else(PageId::new);
        let names: Vec<_> = self
            .names
            .iter()
            .map(|(name, kind, _)| (name.clone(), kind.clone()))
            .collect();
        let shown = library.shown_formula(formula);
        let program = world
            .read(&shown, database, &names)
            .map_err(|mistake| mistake.message)?;
        let values = self.names.iter();
        let values = values.map(|(name, _, data)| (name.clone(), data.clone()));
        let page = page.filter(|page| library.database_of(*page).is_some());
        let data = world
            .run(&program, page, values.collect())
            .map_err(|problem: Problem| problem.to_string())?;
        Ok((program.kind().clone(), data))
    }

    /// The values that one page gets. `of` is the page that formulas are about.
    fn values(
        &self,
        world: &World,
        set: &[SetCell],
        properties: &[Property],
        of: Option<PageId>,
        cx: &App,
    ) -> Result<Vec<(Property, Option<Value>)>, Failure> {
        let mut values = Vec::new();
        for cell in set {
            // A property that is gone has nothing to be set to.
            let Some(property) = properties.iter().find(|one| one.id == cell.property) else {
                continue;
            };
            let value = match &cell.to {
                SetTo::Value(value) => value.clone(),
                SetTo::Formula(formula) => {
                    let wrong = |why| Failure::Value(property.name.clone(), why);
                    let (_, data) = self.work_out(world, formula, of, cx).map_err(wrong)?;
                    world.storable(&data, property)
                }
            };
            values.push((property.clone(), value));
        }
        Ok(values)
    }

    fn properties(&self, database: PageId, cx: &App) -> Vec<Property> {
        let library = self.pressed.library.read(cx);
        let schema = library.schema(database);
        schema.map_or_else(Vec::new, |schema| schema.live().cloned().collect())
    }

    /// A database that can still be changed.
    fn known(&self, database: Option<PageId>, cx: &App) -> Result<PageId, Failure> {
        let library = self.pressed.library.read(cx);
        database
            .filter(|page| library.is_database(*page))
            .filter(|page| {
                let source = library.note(library.source_of(*page));
                source.is_some_and(|note| note.deleted_at.is_none())
            })
            .ok_or(Failure::NoDatabase)
    }

    fn add(
        &mut self,
        database: Option<PageId>,
        set: &[SetCell],
        cx: &mut App,
    ) -> Result<(), Failure> {
        let database = self.known(database, cx)?;
        let world = self.world(Some(database), cx);
        let properties = self.properties(database, cx);
        let values = self.values(&world, set, &properties, self.pressed.row, cx)?;
        let mut new = NewRow {
            template: Template::Usual,
            ..NewRow::default()
        };
        for (property, value) in values {
            match value {
                Some(Value::Text(title)) if property.is_title() => new.title = title.to_string(),
                Some(value) if !property.is_title() => {
                    new.cells.insert(property.id, value);
                }
                Some(_) | None => {}
            }
        }
        let added = self.pressed.library.update(cx, |library, cx| {
            let view = library.schema(database)?.views.first()?.id;
            library.add_row(database, view, new, cx)
        });
        self.added = Some(added.ok_or(Failure::NoDatabase)?);
        Ok(())
    }

    /// The rows that a step is about, and their database.
    fn pages(&self, pages: &EditPages, cx: &App) -> Result<(PageId, Vec<PageId>), Failure> {
        let library = self.pressed.library.read(cx);
        Ok(match pages {
            EditPages::This => {
                let row = self.pressed.row.ok_or(Failure::NoRow)?;
                let database = library.database_of(row).ok_or(Failure::NoRow)?;
                (database, vec![row])
            }
            EditPages::In { database, filter } => {
                let database = library.source_of(self.known(*database, cx)?);
                let world = self.world(Some(database), cx);
                let rows: Vec<Row> = world.rows_of(database);
                let schema = library.schema(database).ok_or(Failure::NoDatabase)?;
                let fitting = filter.fitting(schema, world.clock(), rows.iter().collect());
                (database, fitting.iter().map(|row| row.page).collect())
            }
        })
    }

    fn edit(&self, pages: &EditPages, set: &[SetCell], cx: &mut App) -> Result<(), Failure> {
        let (database, rows) = self.pages(pages, cx)?;
        let world = self.world(Some(database), cx);
        let properties = self.properties(database, cx);
        let mut edit = Edit::default();
        for row in rows {
            // Here a formula is about the page that changes.
            for (property, value) in self.values(&world, set, &properties, Some(row), cx)? {
                if property.is_title() {
                    let title = match value {
                        Some(Value::Text(title)) => title,
                        _ => "".into(),
                    };
                    edit.titles.push((row, title));
                } else {
                    edit.cells.push(CellChange {
                        row,
                        property: property.id,
                        value,
                    });
                }
            }
        }
        // One edit, so that one undo takes all of it back.
        self.pressed.library.update(cx, |library, cx| {
            library.edit_database(database, edit, cx);
        });
        Ok(())
    }

    fn open(&self, open: &Open, window: &mut Window, cx: &mut App) -> Result<(), Failure> {
        let page = match open {
            Open::Page(page) => *page,
            Open::Added => self.added,
            Open::Url(url) => {
                let link = normalize_link(url)
                    .filter(|link| is_safe_link(link))
                    .ok_or(Failure::NoAddress)?;
                cx.open_url(&link);
                return Ok(());
            }
        };
        let library = self.pressed.library.read(cx);
        let page = page
            .filter(|page| {
                let note = library.note(*page);
                note.is_some_and(|note| note.deleted_at.is_none())
            })
            .ok_or(Failure::NoPage)?;
        (self.pressed.open)(page, window, cx);
        Ok(())
    }
}
