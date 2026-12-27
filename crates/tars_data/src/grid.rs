//! Changes to several cells at once: copying, pasting, filling and emptying.

use std::{borrow::Cow, sync::Arc};

use jiff::{civil::Date, tz::TimeZone};
use tars_core::{PageId, PropertyId};

use crate::{
    CellChange, Edit, Property, PropertyKind, PropertyType, Row, Schema, StatusGroup, Value,
    new_choice, value::is_yes,
};

/// Rows and columns that are next to each other on the screen.
#[derive(Debug, Clone, Copy)]
pub struct Grid<'a> {
    pub schema: &'a Schema,
    pub rows: &'a [Row],
    pub columns: &'a [PropertyId],
    pub today: Date,
    pub zone: &'a TimeZone,
}

/// Finds a row of the database that a relation leads to by its title.
pub type FindPage<'a> = &'a dyn Fn(&Property, &str) -> Option<PageId>;

/// The cells of a table that was copied as text, from Tars or another app.
pub fn read_grid(text: &str) -> Vec<Vec<String>> {
    let mut lines = vec![vec![String::new()]];
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    while let Some(char) = chars.next() {
        let Some(line) = lines.last_mut() else {
            break;
        };
        let Some(cell) = line.last_mut() else {
            break;
        };
        match char {
            '"' if in_quotes && chars.peek() == Some(&'"') => {
                chars.next();
                cell.push('"');
            }
            '"' if in_quotes => in_quotes = false,
            '"' if cell.is_empty() => in_quotes = true,
            '\r' if !in_quotes => {}
            '\t' if !in_quotes => line.push(String::new()),
            '\n' if !in_quotes => lines.push(vec![String::new()]),
            char => cell.push(char),
        }
    }
    // Spreadsheets end every line, also the last one.
    if lines.len() > 1 && lines.last().is_some_and(|line| *line == [""]) {
        lines.pop();
    }
    lines
}

fn quoted(text: String) -> String {
    if text.contains(['\t', '\n', '"']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text
    }
}

/// What text means in a cell. Options that don't exist yet are added.
/// `None` if it doesn't fit there, `Some(None)` if it empties the cell.
pub(crate) fn read_cell(
    property: &mut Property,
    text: &str,
    today: Date,
    find: FindPage<'_>,
) -> Option<Option<Value>> {
    let text = text.trim();
    if text.is_empty() {
        return Some(None);
    }
    let is_multiple = property.kind.kind() == PropertyType::MultiSelect;
    if is_multiple || property.kind.kind() == PropertyType::Select {
        let names: Vec<_> = if is_multiple {
            text.split(',').map(str::trim).collect()
        } else {
            vec![text]
        };
        for name in names {
            if !name.is_empty() && property.kind.choice_named(name).is_none() {
                let choice = new_choice(name, property.kind.choices(), StatusGroup::ToDo);
                property.kind.choices_mut()?.push(choice);
            }
        }
    }
    match &property.kind {
        PropertyKind::Checkbox => is_yes(text).map(|is_on| is_on.then_some(Value::Checked)),
        PropertyKind::Relation(relation) => {
            let mut pages: Vec<_> = text
                .split(',')
                .filter_map(|title| find(property, title.trim()))
                .collect();
            if relation.one {
                pages.truncate(1);
            }
            (!pages.is_empty()).then_some(Some(Value::Pages(pages)))
        }
        PropertyKind::Title
        | PropertyKind::Text
        | PropertyKind::Number(_)
        | PropertyKind::Select(_)
        | PropertyKind::MultiSelect(_)
        | PropertyKind::Status(_)
        | PropertyKind::Date(_)
        | PropertyKind::Url
        | PropertyKind::Email
        | PropertyKind::Phone
        | PropertyKind::Files
        | PropertyKind::CreatedTime(_)
        | PropertyKind::EditedTime(_)
        | PropertyKind::UniqueId { .. }
        | PropertyKind::Rollup(_)
        | PropertyKind::Formula(_)
        | PropertyKind::Button(_)
        | PropertyKind::Place => property.parse(text, today).map(Some),
    }
}

/// Collects changes of cells and of the options that they need.
struct Changes<'a> {
    old: &'a Schema,
    schema: Schema,
    edit: Edit,
}

impl<'a> Changes<'a> {
    fn new(schema: &'a Schema) -> Self {
        Self {
            old: schema,
            schema: schema.clone(),
            edit: Edit::default(),
        }
    }

    fn set(&mut self, row: &Row, property: PropertyId, value: Option<Value>) {
        let is_title = self.old.property(property).is_some_and(Property::is_title);
        if is_title {
            let title: Arc<str> = match value {
                Some(Value::Text(title)) => title,
                _ => "".into(),
            };
            if title != row.title {
                self.edit.titles.push((row.page, title));
            }
        } else if row.values.cells.get(&property) != value.as_ref() {
            self.edit.cells.push(CellChange {
                row: row.page,
                property,
                value,
            });
        }
    }

    /// `false` if the text doesn't fit the cell, which then stays as it is.
    fn set_text(
        &mut self,
        row: &Row,
        id: PropertyId,
        text: &str,
        today: Date,
        find: FindPage<'_>,
    ) -> bool {
        // Options can't be added to a database that is locked.
        let can_add = !self.old.locked;
        let Some(property) = self.schema.property_mut(id) else {
            return false;
        };
        let mut copy = property.clone();
        let Some(value) = read_cell(&mut copy, text, today, find) else {
            return false;
        };
        if copy != *property {
            if !can_add {
                return false;
            }
            *property = copy;
        }
        self.set(row, id, value);
        true
    }

    fn finish(mut self) -> Edit {
        if self.schema != *self.old {
            self.edit.schema = Some(Arc::new(self.schema));
        }
        self.edit
    }
}

impl Grid<'_> {
    fn can_change(&self, property: PropertyId) -> bool {
        self.schema
            .property(property)
            .is_some_and(|property| !property.kind.kind().is_automatic())
    }

    fn text(&self, row: &Row, property: PropertyId) -> String {
        let Some(property) = self.schema.property(property) else {
            return String::new();
        };
        let value = row.cell(property, self.zone);
        if property.kind.kind() == PropertyType::Checkbox {
            return if value.is_some() { "Yes" } else { "No" }.into();
        }
        value.map_or_else(String::new, |value| property.text(&value, self.today))
    }

    /// The cells as text that spreadsheets can read.
    pub fn copy(&self) -> String {
        if let ([row], [column]) = (self.rows, self.columns) {
            return self.text(row, *column);
        }
        let lines: Vec<_> = self
            .rows
            .iter()
            .map(|row| {
                let cells = self.columns.iter().map(|id| quoted(self.text(row, *id)));
                cells.collect::<Vec<_>>().join("\t")
            })
            .collect();
        lines.join("\n")
    }

    /// Empties every cell that can be edited.
    pub fn clear(&self) -> Edit {
        let mut changes = Changes::new(self.schema);
        for row in self.rows {
            for column in self.columns {
                if self.can_change(*column) {
                    changes.set(row, *column, None);
                }
            }
        }
        changes.finish()
    }

    /// Puts copied cells into these, again and again until they are full.
    /// Returns how many of them could not take what was copied as well.
    pub fn paste(&self, copied: &[Vec<String>], find: FindPage<'_>) -> (Edit, usize) {
        let mut changes = Changes::new(self.schema);
        let mut refused = 0;
        if copied.is_empty() {
            return (Edit::default(), 0);
        }
        for (row, line) in self.rows.iter().zip(copied.iter().cycle()) {
            for (column, text) in self.columns.iter().zip(line.iter().cycle()) {
                let fits = self.can_change(*column)
                    && changes.set_text(row, *column, text, self.today, find);
                refused += usize::from(!fits);
            }
        }
        (changes.finish(), refused)
    }

    /// Gives all rows the values of the first one.
    pub fn fill_down(&self) -> Edit {
        let mut changes = Changes::new(self.schema);
        let Some((first, rest)) = self.rows.split_first() else {
            return Edit::default();
        };
        for column in self.columns {
            let Some(property) = self.schema.property(*column) else {
                continue;
            };
            if !self.can_change(*column) {
                continue;
            }
            let value = if property.is_title() {
                let title = first.title.trim();
                (!title.is_empty()).then(|| Value::Text(title.into()))
            } else {
                first.values.cells.get(column).cloned()
            };
            for row in rest {
                changes.set(row, *column, value.clone());
            }
        }
        changes.finish()
    }

    /// Gives all columns the value of the first one, where it fits.
    pub fn fill_right(&self, find: FindPage<'_>) -> Edit {
        let mut changes = Changes::new(self.schema);
        let Some((first, rest)) = self.columns.split_first() else {
            return Edit::default();
        };
        for row in self.rows {
            let text = self.text(row, *first);
            let value = self
                .schema
                .property(*first)
                .and_then(|property| Some((property, row.cell(property, self.zone)?)));
            for column in rest {
                if !self.can_change(*column) {
                    continue;
                }
                let is_same_kind = |property: &Property| {
                    let to = self.schema.property(*column);
                    to.is_some_and(|to| to.kind.kind() == property.kind.kind())
                };
                match &value {
                    // Text would lose the seconds, digits or files.
                    Some((property, value))
                        if is_same_kind(property)
                            && matches!(
                                &**value,
                                Value::Date(_) | Value::Number(_) | Value::Files(_)
                            ) =>
                    {
                        changes.set(row, *column, Some(Cow::clone(value).into_owned()));
                    }
                    Some(_) | None => {
                        changes.set_text(row, *column, &text, self.today, find);
                    }
                }
            }
        }
        changes.finish()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use jiff::Timestamp;

    use super::*;
    use crate::{Layout, RowValues, View};

    fn row(title: &str) -> Row {
        Row {
            page: PageId::new(),
            title: title.into(),
            created_at: Timestamp::UNIX_EPOCH,
            edited_at: Timestamp::UNIX_EPOCH,
            values: Arc::new(RowValues::default()),
            worked_out: Arc::default(),
        }
    }

    fn nowhere(_: &Property, _: &str) -> Option<PageId> {
        None
    }

    /// A database with these kinds of properties after the title.
    fn schema(kinds: &[PropertyType]) -> (Schema, Vec<PropertyId>) {
        let title = Property::new("Name", PropertyKind::Title);
        let mut columns = vec![title.id];
        let mut schema = Schema {
            properties: vec![title],
            views: vec![View::new("Table", Layout::Table)],
            ..Schema::default()
        };
        columns.extend(kinds.iter().map(|kind| schema.add_property(*kind)));
        (schema, columns)
    }

    fn grid<'a>(
        schema: &'a Schema,
        rows: &'a [Row],
        columns: &'a [PropertyId],
        zone: &'a TimeZone,
    ) -> Grid<'a> {
        Grid {
            schema,
            rows,
            columns,
            today: jiff::civil::date(2026, 12, 26),
            zone,
        }
    }

    #[test]
    fn copied_text_is_split_into_cells() {
        for (text, cells) in [
            ("one", vec![vec!["one"]]),
            ("a\tb\r\nc\td\r\n", vec![vec!["a", "b"], vec!["c", "d"]]),
            (
                "\"x\ty\nz\"\t\"say \"\"hi\"\"\"",
                vec![vec!["x\ty\nz", "say \"hi\""]],
            ),
            ("", vec![vec![""]]),
            ("a\t\n\tb", vec![vec!["a", ""], vec!["", "b"]]),
        ] {
            assert_eq!(read_grid(text), cells, "{text:?}");
        }
    }

    #[test]
    fn copied_cells_can_be_pasted_elsewhere() {
        let (schema, columns) = schema(&[PropertyType::Number, PropertyType::Text]);
        let mut first = row("A\tB");
        first.values = Arc::new(RowValues {
            cells: BTreeMap::from([
                (columns[1], Value::Number(4.5)),
                (columns[2], Value::Text("two\nlines".into())),
            ]),
            ..RowValues::default()
        });
        let zone = TimeZone::UTC;
        let text = grid(&schema, &[first], &columns, &zone).copy();
        let rows = [row(""), row("")];
        let (edit, refused) =
            grid(&schema, &rows, &columns, &zone).paste(&read_grid(&text), &nowhere);
        assert_eq!(refused, 0);
        // One line fills both rows.
        assert_eq!(edit.titles.len(), 2);
        assert_eq!(&*edit.titles[1].1, "A\tB");
        assert_eq!(edit.cells.len(), 4);
        assert_eq!(edit.cells[0].value, Some(Value::Number(4.5)));
        assert_eq!(edit.cells[1].value, Some(Value::Text("two\nlines".into())));
        assert!(edit.schema.is_none());
    }

    #[test]
    fn pasting_adds_options_and_leaves_what_does_not_fit() {
        let (mut schema, columns) = schema(&[PropertyType::Select, PropertyType::Number]);
        let rows = [row("a"), row("b")];
        let zone = TimeZone::UTC;
        let copied = read_grid("x\tRed\tmany\ny\tred\t7");
        let (edit, refused) = grid(&schema, &rows, &columns, &zone).paste(&copied, &nowhere);
        assert_eq!(refused, 1);
        let new = edit.schema.unwrap();
        let choices = new.property(columns[1]).unwrap().kind.choices();
        assert_eq!(choices.len(), 1);
        let chosen = |cell: &CellChange| cell.value == Some(Value::Choice(choices[0].id));
        assert_eq!(edit.cells.iter().filter(|cell| chosen(cell)).count(), 2);

        schema.locked = true;
        let (edit, refused) = grid(&schema, &rows, &columns, &zone).paste(&copied, &nowhere);
        assert!(edit.schema.is_none());
        assert_eq!(refused, 3);
    }

    #[test]
    fn a_relation_takes_the_titles_of_pages() {
        let (mut schema, columns) = schema(&[PropertyType::Relation]);
        let target = PageId::new();
        let find = |_: &Property, title: &str| title.eq_ignore_ascii_case("plan").then_some(target);
        let rows = [row("a")];
        let zone = TimeZone::UTC;
        let paste = |schema: &Schema, text: &str| {
            let copied = [vec![text.to_owned()]];
            grid(schema, &rows, &columns[1..], &zone).paste(&copied, &find)
        };
        let (edit, _) = paste(&schema, "Plan, Other");
        assert_eq!(edit.cells[0].value, Some(Value::Pages(vec![target])));
        assert_eq!(paste(&schema, "Other").1, 1);
        if let Some(Property {
            kind: PropertyKind::Relation(relation),
            ..
        }) = schema.property_mut(columns[1])
        {
            relation.one = true;
        }
        let (edit, _) = paste(&schema, "plan, plan");
        assert_eq!(edit.cells[0].value, Some(Value::Pages(vec![target])));
    }

    #[test]
    fn filling_copies_the_first_row_or_column() {
        let (schema, columns) = schema(&[
            PropertyType::Number,
            PropertyType::Text,
            PropertyType::CreatedTime,
        ]);
        let mut rows = [row("one"), row("two"), row("three")];
        rows[0].values = Arc::new(RowValues {
            cells: BTreeMap::from([(columns[1], Value::Number(1.25))]),
            ..RowValues::default()
        });
        let zone = TimeZone::UTC;
        let edit = grid(&schema, &rows, &columns, &zone).fill_down();
        // The text is empty everywhere, and Tars fills in the time.
        assert_eq!(edit.cells.len(), 2);
        assert_eq!(edit.titles.len(), 2);
        let edit = grid(&schema, &rows[..1], &columns[1..], &zone).fill_right(&nowhere);
        assert_eq!(edit.cells.len(), 1);
        assert_eq!(edit.cells[0].value, Some(Value::Text("1.25".into())));
        let edit = grid(&schema, &rows, &columns, &zone).clear();
        assert_eq!((edit.cells.len(), edit.titles.len()), (1, 3));
    }
}
