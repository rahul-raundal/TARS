//! Links between rows, which are seen from both sides.

use serde::{Deserialize, Serialize};
use tars_core::{PageId, PropertyId};

use crate::{CellChange, Property, Schema, Table, Value, View};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Relation {
    /// Where its rows are from. `None` until the user chooses a database.
    pub database: Option<PageId>,
    /// The property that shows the same links from the other side. It is the
    /// relation itself if rows of one database are simply connected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other: Option<PropertyId>,
    /// Whether a row has at most one link.
    pub one: bool,
}

/// Changes cells in some databases, and the other side of every relation with
/// them. Returns all the changes that were made, and how to undo them.
pub fn set_cells(
    tables: &mut [&mut Table],
    changes: &[CellChange],
) -> (Vec<CellChange>, Vec<CellChange>) {
    let mut cells = Cells {
        tables,
        done: Vec::with_capacity(changes.len()),
        undo: Vec::with_capacity(changes.len()),
    };
    for change in changes {
        cells.change(change);
    }
    // The same cell can change twice, so undo goes backwards.
    cells.undo.reverse();
    (cells.done, cells.undo)
}

struct Cells<'a, 'b> {
    tables: &'a mut [&'b mut Table],
    done: Vec<CellChange>,
    undo: Vec<CellChange>,
}

impl Cells<'_, '_> {
    fn relation(&self, id: PropertyId) -> Option<&Relation> {
        let property = |table: &&&mut Table| table.schema.property(id).is_some();
        let table = self.tables.iter().find(property)?;
        table.schema.property(id)?.kind.relation()
    }

    fn pages(&self, row: PageId, property: PropertyId) -> Vec<PageId> {
        let values = self.tables.iter().find_map(|table| table.rows.get(&row));
        match values.and_then(|values| values.cells.get(&property)) {
            Some(Value::Pages(pages)) => pages.clone(),
            _ => Vec::new(),
        }
    }

    fn set(&mut self, row: PageId, property: PropertyId, value: Option<Value>) {
        let table = self
            .tables
            .iter_mut()
            .find(|table| table.rows.contains_key(&row));
        // Rows that don't exist any more are skipped.
        if let Some(old) = table.and_then(|table| table.set_cell(row, property, value.clone())) {
            self.done.push(CellChange {
                row,
                property,
                value,
            });
            self.undo.push(CellChange {
                row,
                property,
                value: old,
            });
        }
    }

    fn set_pages(&mut self, row: PageId, property: PropertyId, pages: Vec<PageId>) {
        let value = (!pages.is_empty()).then_some(Value::Pages(pages));
        self.set(row, property, value);
    }

    fn unlink(&mut self, row: PageId, property: PropertyId, page: PageId) {
        let mut pages = self.pages(row, property);
        if pages.contains(&page) {
            pages.retain(|other| *other != page);
            self.set_pages(row, property, pages);
        }
    }

    fn change(&mut self, change: &CellChange) {
        let CellChange {
            row,
            property,
            ref value,
        } = *change;
        let Some(relation) = self.relation(property).cloned() else {
            return self.set(row, property, value.clone());
        };
        let old = self.pages(row, property);
        let mut new = match value {
            Some(Value::Pages(pages)) => pages.clone(),
            _ => Vec::new(),
        };
        if relation.one && new.len() > 1 {
            new.drain(..new.len() - 1);
        }
        self.set_pages(row, property, new.clone());
        let Some((other, other_side)) = relation
            .other
            .and_then(|other| Some((other, self.relation(other)?.clone())))
        else {
            return;
        };
        for page in old.iter().filter(|page| !new.contains(page)) {
            self.unlink(*page, other, row);
        }
        for page in new.iter().filter(|page| !old.contains(page)) {
            let mut linked = self.pages(*page, other);
            if linked.contains(&row) {
                continue;
            }
            if other_side.one {
                for left in linked.drain(..) {
                    self.unlink(left, property, *page);
                }
            }
            linked.push(row);
            self.set_pages(*page, other, linked);
        }
    }
}

impl Property {
    /// Whether a relation shows the same links as another property.
    pub fn is_two_way(&self) -> bool {
        self.kind
            .relation()
            .is_some_and(|relation| relation.other.is_some())
    }
}

/// The links of a relation as its other side has them. One side was deleted
/// for a while when they differ.
pub fn links_from_other_side(tables: &[&Table], property: PropertyId) -> Vec<CellChange> {
    let find = |id| {
        let mut found = tables.iter();
        found.find_map(|table| Some((*table, table.schema.property(id)?.kind.relation()?)))
    };
    let Some((table, relation)) = find(property) else {
        return Vec::new();
    };
    let Some((other_table, other)) = relation
        .other
        .filter(|other| *other != property)
        .and_then(|other| Some((find(other)?.0, other)))
    else {
        return Vec::new();
    };
    let mut links = std::collections::HashMap::<PageId, Vec<PageId>>::new();
    for (row, values) in &other_table.rows {
        if let Some(Value::Pages(pages)) = values.cells.get(&other) {
            for page in pages {
                links.entry(*page).or_default().push(*row);
            }
        }
    }
    let mut changes = Vec::new();
    for (row, values) in &table.rows {
        let old = match values.cells.get(&property) {
            Some(Value::Pages(pages)) => pages.as_slice(),
            _ => &[],
        };
        let mut new = links.remove(row).unwrap_or_default();
        // Links that are still there keep their order.
        new.sort_by_key(|page| {
            let place = old.iter().position(|old| old == page);
            (place.unwrap_or(usize::MAX), *page)
        });
        if new != old {
            changes.push(CellChange {
                row: *row,
                property,
                value: (!new.is_empty()).then_some(Value::Pages(new)),
            });
        }
    }
    changes
}

impl Schema {
    /// This schema with the views of a database that is linked to it.
    #[must_use]
    pub fn with_views(&self, views: &[View], views_locked: bool) -> Self {
        let mut schema = Self {
            views: views.to_vec(),
            views_locked,
            ..self.clone()
        };
        schema.refit();
        schema.repaired()
    }

    /// Removes settings of the views that don't fit the properties any more.
    pub fn refit(&mut self) {
        let ids: Vec<_> = self.live().map(|property| property.id).collect();
        for id in ids {
            self.refit_views(id, true);
        }
    }
}
