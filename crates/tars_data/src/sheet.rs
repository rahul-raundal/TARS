//! Tables from other apps, such as CSV files.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
};

use jiff::civil::Date;
use tars_core::{PropertyId, is_safe_link};

use crate::{
    FindPage, Layout, Property, PropertyKind, PropertyType, Schema, Value, grid::read_cell,
    parse_moment, parse_number, value::is_yes,
};

/// The most options that a column becomes. With more, it is probably text.
const MOST_CHOICES: usize = 30;
const LONGEST_CHOICE: usize = 40;

/// A new row for a database.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewCells {
    pub title: Arc<str>,
    pub cells: BTreeMap<PropertyId, Value>,
    /// How many cells had text that doesn't fit their property.
    pub misfits: usize,
}

/// What the values of a column look like.
fn guess(values: &[&str], today: Date) -> PropertyType {
    let all = |fits: &dyn Fn(&str) -> bool| values.iter().all(|value| fits(value));
    if values.is_empty() {
        return PropertyType::Text;
    }
    // 1 and 0 are more often numbers.
    if all(&|value| is_yes(value).is_some() && !value.chars().any(|char| char.is_ascii_digit())) {
        return PropertyType::Checkbox;
    }
    let is_number = |value: &str| {
        // Such as a phone number or an ID, whose zeros count.
        let is_code = value.len() > 1 && value.starts_with('0') && !value.starts_with("0.");
        !is_code && value.len() < 16 && parse_number(value).is_some()
    };
    if all(&is_number) {
        return PropertyType::Number;
    }
    let is_date = |value: &str| {
        let (start, end) = value.split_once('→').unwrap_or((value, ""));
        let is_moment = |text: &str| {
            text.contains(|char: char| char.is_ascii_digit()) && parse_moment(text, today).is_some()
        };
        value.len() > 5 && is_moment(start) && (end.is_empty() || is_moment(end))
    };
    if all(&is_date) {
        return PropertyType::Date;
    }
    let is_web = |value: &str| is_safe_link(value) && !value.contains(' ');
    if all(&|value| is_web(value) && !value.starts_with("mailto:")) {
        return PropertyType::Url;
    }
    let is_email = |value: &str| {
        let parts = value.split_once('@');
        !value.contains(char::is_whitespace)
            && parts.is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
    };
    if all(&is_email) {
        return PropertyType::Email;
    }
    let is_short = |value: &str| value.chars().count() <= LONGEST_CHOICE && !value.contains('\n');
    let is_choice = |names: &[&str]| {
        let different: HashSet<_> = names.iter().collect();
        names.iter().all(|name| is_short(name))
            && different.len() <= MOST_CHOICES
            && different.len() * 2 <= names.len()
    };
    if all(&|value| !value.contains(',')) {
        return if is_choice(values) {
            PropertyType::Select
        } else {
            PropertyType::Text
        };
    }
    let names: Vec<_> = values
        .iter()
        .flat_map(|value| value.split(','))
        .map(str::trim)
        .collect();
    if is_choice(&names) {
        PropertyType::MultiSelect
    } else {
        PropertyType::Text
    }
}

impl Schema {
    /// A database for a table, where the first column is the title. Gives the
    /// property of each column.
    pub fn for_table(
        header: &[String],
        rows: &[Vec<String>],
        today: Date,
    ) -> (Self, Vec<Option<PropertyId>>) {
        let mut schema = Self::new(Layout::Table);
        schema.properties.truncate(1);
        let mut columns = Vec::with_capacity(header.len());
        for (index, name) in header.iter().enumerate() {
            let name = name.trim();
            let id = if index == 0 {
                let title = schema.properties.first_mut();
                title.map(|title| {
                    if !name.is_empty() {
                        title.name = name.into();
                    }
                    title.id
                })
            } else {
                let values: Vec<_> = rows
                    .iter()
                    .filter_map(|row| row.get(index))
                    .map(|value| value.trim())
                    .filter(|value| !value.is_empty())
                    .collect();
                let kind = guess(&values, today);
                let wanted = if name.is_empty() { kind.label() } else { name };
                let name = schema.free_name(wanted);
                Some(schema.insert(Property::new(name, PropertyKind::new(kind))))
            };
            columns.push(id);
        }
        (schema, columns)
    }

    /// The property that each column of a table most likely belongs to, by its
    /// name. Those that Tars fills in itself are left out.
    pub fn match_columns(&self, header: &[String]) -> Vec<Option<PropertyId>> {
        let mut used = HashSet::new();
        let mut names = HashMap::new();
        for property in self.live().filter(|one| one.accepts_text()) {
            names
                .entry(property.name.to_lowercase())
                .or_insert(property.id);
        }
        let mut columns: Vec<_> = header
            .iter()
            .map(|name| {
                let id = names.get(&name.trim().to_lowercase()).copied()?;
                used.insert(id).then_some(id)
            })
            .collect();
        let title = self.title().map(|title| title.id);
        if let (Some(title), Some(first)) = (title, columns.first_mut())
            && first.is_none()
            && !used.contains(&title)
        {
            *first = Some(title);
        }
        columns
    }

    /// Reads the rows of a table. Options that are missing are added, unless the
    /// database is locked.
    pub fn read_rows(
        &mut self,
        columns: &[Option<PropertyId>],
        rows: &[Vec<String>],
        today: Date,
        find: FindPage<'_>,
    ) -> Vec<NewCells> {
        let is_locked = self.locked;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let mut new = NewCells::default();
            for (id, text) in columns.iter().zip(row) {
                let Some(property) = id.and_then(|id| self.property_mut(id)) else {
                    continue;
                };
                if property.is_title() {
                    new.title = text.trim().replace('\n', " ").into();
                    continue;
                }
                let mut copy = property.clone();
                let value = read_cell(&mut copy, text, today, find);
                if copy != *property && is_locked {
                    new.misfits += 1;
                    continue;
                }
                *property = copy;
                match value {
                    Some(Some(value)) => {
                        new.cells.insert(property.id, value);
                    }
                    Some(None) => {}
                    None => new.misfits += 1,
                }
            }
            out.push(new);
        }
        out
    }
}

impl Property {
    /// Whether text from another app can fill its cells.
    pub const fn accepts_text(&self) -> bool {
        match self.kind.kind() {
            PropertyType::Title
            | PropertyType::Text
            | PropertyType::Number
            | PropertyType::Select
            | PropertyType::MultiSelect
            | PropertyType::Status
            | PropertyType::Date
            | PropertyType::Checkbox
            | PropertyType::Url
            | PropertyType::Email
            | PropertyType::Phone
            | PropertyType::Relation
            | PropertyType::Place => true,
            PropertyType::Files
            | PropertyType::CreatedTime
            | PropertyType::EditedTime
            | PropertyType::UniqueId
            | PropertyType::Rollup
            | PropertyType::Formula
            | PropertyType::Button => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn lines(text: &str) -> Vec<Vec<String>> {
        let line = |line: &str| line.split('|').map(|cell| cell.trim().to_owned()).collect();
        text.lines().map(line).collect()
    }

    #[test]
    fn columns_get_the_type_that_their_values_have() {
        let table = lines(
            "Task|Cost|Due|Done|Stage|Tags|Site|Mail|Code|Note
             A|1,200.5|3 May 2026|Yes|Doing|red, blue|https://a.b|a@b.c|007|one
             B|3|2026-05-04 → 2026-05-06|No|Doing|red|https://c.d|d@e.f|012|two
             C||5 May 2026 09:30||Later|blue, red|||015|three
             D|7||Yes|Later||||021|four",
        );
        let today = date(2026, 5, 1);
        let (mut schema, columns) = Schema::for_table(&table[0], &table[1..], today);
        let kinds: Vec<_> = schema.live().map(|one| one.kind.kind()).collect();
        assert_eq!(
            kinds,
            [
                PropertyType::Title,
                PropertyType::Number,
                PropertyType::Date,
                PropertyType::Checkbox,
                PropertyType::Select,
                PropertyType::MultiSelect,
                PropertyType::Url,
                PropertyType::Email,
                PropertyType::Text,
                PropertyType::Text,
            ]
        );
        let rows = schema.read_rows(&columns, &table[1..], today, &|_, _| None);
        assert_eq!(rows.iter().map(|row| row.misfits).sum::<usize>(), 0);
        assert_eq!(&*rows[0].title, "A");
        let read = |row: usize, column: usize| {
            let id = columns[column].unwrap();
            let property = schema.property(id).unwrap();
            let value = rows[row].cells.get(&id)?;
            Some(property.text(value, today))
        };
        assert_eq!(read(0, 5).as_deref(), Some("red, blue"));
        assert_eq!(read(1, 4).as_deref(), Some("Doing"));
        assert_eq!(read(1, 3), None);
        assert_eq!(read(3, 1).as_deref(), Some("7"));
    }

    #[test]
    fn columns_find_the_properties_with_their_names() {
        let mut schema = Schema::new(Layout::Table);
        let price = schema.add_property(PropertyType::Number);
        schema.property_mut(price).unwrap().name = "Price".into();
        let automatic = schema.add_property(PropertyType::CreatedTime);
        schema.property_mut(automatic).unwrap().name = "Created".into();
        let title = schema.title().unwrap().id;
        let header = ["Item", "price", "Created", "Price"].map(str::to_owned);
        assert_eq!(
            schema.match_columns(&header),
            [Some(title), Some(price), None, None]
        );
        let rows = vec![vec!["Pen".to_owned(), "a lot".to_owned()]];
        let today = date(2026, 5, 1);
        let read = schema.read_rows(&[Some(title), Some(price)], &rows, today, &|_, _| None);
        assert_eq!((&*read[0].title, read[0].misfits), ("Pen", 1));
    }
}
