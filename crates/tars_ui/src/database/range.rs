//! Several selected cells: copying, pasting, filling and emptying them.

use std::{cell::RefCell, collections::HashMap};

use gpui::{App, ClipboardItem, Context, Window};
use gpui_component::{WindowExt as _, notification::Notification};
use tars_core::{PageId, PropertyId};
use tars_data::{Edit, Grid, Property, Row, Schema, Value, read_grid};

use super::DatabaseView;
use crate::{dates, library::Library, library::databases::clock};

/// The selected cells, in the order that they are shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Marked {
    pub rows: Vec<PageId>,
    pub columns: Vec<PropertyId>,
}

impl Marked {
    pub(super) fn has(&self, row: PageId, property: PropertyId) -> bool {
        self.columns.contains(&property) && self.rows.contains(&row)
    }
}

/// Finds rows of other databases by their titles.
pub(super) struct Titles<'a> {
    pub library: &'a Library,
    pub known: RefCell<HashMap<PageId, HashMap<String, PageId>>>,
}

impl Titles<'_> {
    pub(super) fn find(&self, property: &Property, title: &str) -> Option<PageId> {
        let database = property.kind.relation()?.database?;
        let mut known = self.known.borrow_mut();
        let titles = known.entry(database).or_insert_with(|| {
            let rows = self.library.rows(database).into_iter();
            rows.map(|row| (row.title.trim().to_lowercase(), row.page))
                .collect()
        });
        titles.get(&title.to_lowercase()).copied()
    }
}

impl DatabaseView {
    /// The cells between the selected one and the other corner. `None` if it is
    /// only one.
    pub(super) fn marked_cells(&self, cx: &App) -> Option<Marked> {
        let (from, to) = (self.anchor?, self.selected?);
        let (rows, columns) = self.grid(cx);
        fn between<T: Copy + PartialEq>(all: &[T], from: T, to: T) -> Option<Vec<T>> {
            let place = |one| all.iter().position(|other| *other == one);
            let (from, to) = (place(from)?, place(to)?);
            Some(all[from.min(to)..=from.max(to)].to_vec())
        }
        let marked = Marked {
            rows: between(&rows, from.0, to.0)?,
            columns: between(&columns, from.1, to.1)?,
        };
        (marked.rows.len() * marked.columns.len() > 1).then_some(marked)
    }

    fn marked_or_selected(&self, cx: &App) -> Option<Marked> {
        self.marked_cells(cx).or_else(|| {
            let (row, property) = self.selected?;
            Some(Marked {
                rows: vec![row],
                columns: vec![property],
            })
        })
    }

    pub(super) fn extend_selection(
        &mut self,
        across: isize,
        down: isize,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.anchor.is_none() {
            self.anchor = self.selected;
        }
        self.move_selected(across, down, window, cx);
    }

    /// Selects everything up to a cell.
    pub(super) fn extend_to(&mut self, row: PageId, property: PropertyId, cx: &mut Context<Self>) {
        if self.selected == Some((row, property)) {
            return;
        }
        if self.anchor.is_none() {
            self.anchor = self.selected;
        }
        self.selected = Some((row, property));
        cx.notify();
    }

    /// Calls back with the cells, in a form that `tars_data` can change.
    fn with_grid<R>(
        &self,
        marked: &Marked,
        cx: &App,
        work: impl FnOnce(&Grid<'_>, &Library) -> R,
    ) -> Option<R> {
        let schema = self.schema(cx)?;
        let rows: Vec<Row> = marked
            .rows
            .iter()
            .filter_map(|row| self.row(*row, cx))
            .collect();
        let zone = clock().zone;
        let grid = Grid {
            schema: &schema,
            rows: &rows,
            columns: &marked.columns,
            today: dates::today(),
            zone: &zone,
        };
        Some(work(&grid, self.library.read(cx)))
    }

    pub(super) fn copy_selected(&self, cx: &mut Context<Self>) {
        let text = self
            .marked_or_selected(cx)
            .and_then(|marked| self.with_grid(&marked, cx, |grid, _| grid.copy()));
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    pub(super) fn clear_selected(&self, cx: &mut Context<Self>) {
        if !self.access(cx).rows {
            return;
        }
        let edit = self
            .marked_or_selected(cx)
            .and_then(|marked| self.with_grid(&marked, cx, |grid, _| grid.clear()));
        if let Some(edit) = edit {
            self.edit(edit, cx);
        }
    }

    pub(super) fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text());
        let Some((text, selected)) = text
            .filter(|_| self.access(cx).rows)
            .zip(self.marked_or_selected(cx))
        else {
            return;
        };
        let copied = read_grid(&text);
        let (rows, columns) = self.grid(cx);
        // What was copied can be larger than what is selected.
        fn grown<T: Copy + PartialEq>(all: &[T], chosen: &[T], count: usize) -> Vec<T> {
            let start = chosen
                .first()
                .and_then(|first| all.iter().position(|one| one == first));
            let count = count.max(chosen.len());
            let rest = all.iter().skip(start.unwrap_or(all.len()));
            rest.take(count).copied().collect()
        }
        let widest = copied.iter().map(Vec::len).max().unwrap_or(1);
        let marked = Marked {
            rows: grown(&rows, &selected.rows, copied.len()),
            columns: grown(&columns, &selected.columns, widest),
        };
        let left_out = copied.len().saturating_sub(marked.rows.len());
        let done = self.with_grid(&marked, cx, |grid, library| {
            let titles = Titles {
                library,
                known: RefCell::default(),
            };
            grid.paste(&copied, &|property, title| titles.find(property, title))
        });
        let Some((edit, refused)) = done else {
            return;
        };
        self.edit(edit, cx);
        if let (Some(first), Some(last)) = (
            marked.rows.first().zip(marked.columns.first()),
            marked.rows.last().zip(marked.columns.last()),
        ) {
            self.anchor = (first != last).then_some((*first.0, *first.1));
            self.selected = Some((*last.0, *last.1));
        }
        let problem = match (refused, left_out) {
            (0, 0) => None,
            (0, _) => Some("There were not enough rows for everything that was copied.".into()),
            (1, _) => Some("One cell could not take what was copied.".to_owned()),
            (count, _) => Some(format!("{count} cells could not take what was copied.")),
        };
        if let Some(problem) = problem {
            window.push_notification(Notification::warning(problem), cx);
        }
        cx.notify();
    }

    /// Copies the first row down, or the first column to the right. A single
    /// cell takes what is above it or beside it, as in a spreadsheet.
    pub(super) fn fill(&self, is_down: bool, cx: &mut Context<Self>) {
        let Some(mut marked) = self.marked_or_selected(cx).filter(|_| self.access(cx).rows) else {
            return;
        };
        fn with_one_before<T: Copy + PartialEq>(all: &[T], chosen: &mut Vec<T>) {
            if let [only] = chosen[..]
                && let Some(place) = all.iter().position(|one| *one == only)
                && let Some(before) = place.checked_sub(1)
            {
                chosen.insert(0, all[before]);
            }
        }
        let (rows, columns) = self.grid(cx);
        if is_down {
            with_one_before(&rows, &mut marked.rows);
        } else {
            with_one_before(&columns, &mut marked.columns);
        }
        let edit = self.with_grid(&marked, cx, |grid, library| {
            if is_down {
                return grid.fill_down();
            }
            let titles = Titles {
                library,
                known: RefCell::default(),
            };
            grid.fill_right(&|property, title| titles.find(property, title))
        });
        if let Some(edit) = edit {
            self.edit(edit, cx);
        }
    }

    /// Sets a cell, and all selected cells of its column with it.
    pub(super) fn edit_marked(
        &self,
        row: PageId,
        property: PropertyId,
        value: Option<Value>,
        cx: &App,
    ) -> Edit {
        let marked = self
            .marked_cells(cx)
            .filter(|marked| marked.has(row, property));
        let rows = marked.map_or_else(|| vec![row], |marked| marked.rows);
        let cells = rows.into_iter().flat_map(|row| {
            let edit = Edit::cell(row, property, value.clone());
            edit.cells
        });
        Edit {
            cells: cells.collect(),
            ..Edit::default()
        }
    }

    /// Gives all selected cells of a column what was typed into one of them.
    pub(super) fn copy_to_marked(&self, row: PageId, property: PropertyId, cx: &mut Context<Self>) {
        let marked = self
            .marked_cells(cx)
            .filter(|marked| marked.has(row, property) && marked.rows.len() > 1);
        let (Some(marked), Some(source)) = (marked, self.row(row, cx)) else {
            return;
        };
        let is_title = |schema: &Schema| schema.property(property).is_some_and(Property::is_title);
        if self.schema(cx).is_some_and(|schema| is_title(&schema)) {
            let titles = marked.rows.iter().filter(|one| **one != row);
            let edit = Edit {
                titles: titles.map(|row| (*row, source.title.clone())).collect(),
                ..Edit::default()
            };
            return self.edit(edit, cx);
        }
        let value = source.values.cells.get(&property).cloned();
        self.edit(self.edit_marked(row, property, value, cx), cx);
    }
}
