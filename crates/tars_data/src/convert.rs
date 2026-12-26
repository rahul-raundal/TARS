//! Changing the kind of a property, and what is lost by it.

use std::sync::Arc;

use tars_core::{OptionId, PropertyId};

use crate::{
    CellChange, CellFile, Choice, Clock, Edit, NumberFormat, Property, PropertyKind, PropertyType,
    Row, Schema, StatusGroup, Value, new_choice, parse_number,
    value::{is_yes, parse_moment},
};

/// Longer text is not the name of an option.
const LONGEST_CHOICE: usize = 100;

/// A change of kind that has not been made yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Conversion {
    pub edit: Edit,
    /// How many cells have a value now.
    pub filled: usize,
    /// How many of them can't be kept as they are.
    pub lost: usize,
}

/// A value after the change, and whether part of it is gone.
struct Converted {
    value: Option<Value>,
    is_lost: bool,
}

impl Converted {
    const fn kept(value: Value) -> Self {
        Self {
            value: Some(value),
            is_lost: false,
        }
    }

    const fn cut(value: Value) -> Self {
        Self {
            value: Some(value),
            is_lost: true,
        }
    }

    const LOST: Self = Self {
        value: None,
        is_lost: true,
    };
}

/// Works out what changing a property's kind would do. `None` if the property
/// is the title or already of that kind.
pub fn convert(
    schema: &Schema,
    rows: &[Row],
    id: PropertyId,
    to: PropertyType,
    clock: &Clock,
) -> Option<Conversion> {
    let old = schema.property(id)?;
    let from = old.kind.kind();
    if from == to || from == PropertyType::Title || to == PropertyType::Title {
        return None;
    }
    let mut new = Property {
        kind: new_kind(old, to),
        ..old.clone()
    };
    let mut cells = Vec::new();
    let mut filled = 0;
    let mut lost = 0;
    for row in rows {
        // What the user set, or what Tars filled in and can now be edited.
        let value = if from.is_automatic() {
            row.cell(old, &clock.zone).map(|value| value.into_owned())
        } else {
            row.values.cells.get(&id).cloned()
        };
        let Some(value) = value else {
            continue;
        };
        filled += 1;
        let converted = convert_value(&value, old, &mut new, clock);
        // Values that Tars fills in come back by themselves.
        lost += usize::from(converted.is_lost && !from.is_automatic());
        if from.is_automatic() || converted.value.as_ref() != Some(&value) {
            cells.push(CellChange {
                row: row.page,
                property: id,
                value: converted.value,
            });
        }
    }
    if &*old.name == from.label() {
        new.name = schema.free_name(to.label());
    }
    let mut schema = schema.clone();
    *schema.property_mut(id)? = new;
    schema.refit_views(id, false);
    Some(Conversion {
        edit: Edit {
            schema: Some(Arc::new(schema)),
            cells,
            ..Edit::default()
        },
        filled,
        lost,
    })
}

/// The settings that a property starts with after the change.
fn new_kind(old: &Property, to: PropertyType) -> PropertyKind {
    let choices = old.kind.choices();
    let has_choices = !choices.is_empty();
    match to {
        PropertyType::Select if has_choices => PropertyKind::Select(choices.to_vec()),
        PropertyType::MultiSelect if has_choices => PropertyKind::MultiSelect(choices.to_vec()),
        PropertyType::Status if has_choices => {
            let grouped = choices.iter().map(|choice| Choice {
                group: usual_group(&choice.name),
                ..choice.clone()
            });
            PropertyKind::Status(grouped.collect())
        }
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
        | PropertyType::Files
        | PropertyType::CreatedTime
        | PropertyType::EditedTime
        | PropertyType::UniqueId
        | PropertyType::Relation
        | PropertyType::Rollup
        | PropertyType::Formula
        | PropertyType::Button
        | PropertyType::Place => {
            let mut kind = PropertyKind::new(to);
            if let Some(format) = old.kind.date_format() {
                kind.set_date_format(format);
            }
            kind
        }
    }
}

/// The status group that a name usually belongs to.
fn usual_group(name: &str) -> StatusGroup {
    match name.trim().to_lowercase().as_str() {
        "done" | "complete" | "completed" | "finished" | "closed" | "shipped" => {
            StatusGroup::Complete
        }
        "in progress" | "doing" | "started" | "in review" | "active" => StatusGroup::InProgress,
        _ => StatusGroup::ToDo,
    }
}

/// The text of a value without the looks of its property, so "$5.00" is "5".
fn plain_text(value: &Value, old: &Property, clock: &Clock) -> String {
    match (value, &old.kind) {
        (Value::Number(number), PropertyKind::Number(_)) => NumberFormat::default().text(*number),
        _ => old.text(value, clock.today),
    }
}

/// Finds an option by name and adds it if there is none.
fn find_or_add(kind: &mut PropertyKind, name: &str) -> Option<OptionId> {
    if let Some(choice) = kind.choice_named(name) {
        return Some(choice.id);
    }
    let choices = kind.choices_mut()?;
    let choice = new_choice(name, choices, usual_group(name));
    let id = choice.id;
    choices.push(choice);
    Some(id)
}

fn convert_value(value: &Value, old: &Property, new: &mut Property, clock: &Clock) -> Converted {
    let from = old.kind.kind();
    let to = new.kind.kind();
    let text = || plain_text(value, old, clock);
    let one_line = |text: &str| {
        let short: String = text.lines().next().unwrap_or_default().trim().into();
        let is_whole = short == text.trim() && short.chars().count() <= LONGEST_CHOICE;
        (
            short.chars().take(LONGEST_CHOICE).collect::<String>(),
            is_whole,
        )
    };
    let kept_if = |is_kept: bool, value: Value| {
        if is_kept {
            Converted::kept(value)
        } else {
            Converted::cut(value)
        }
    };
    match to {
        PropertyType::Text
        | PropertyType::Url
        | PropertyType::Email
        | PropertyType::Phone
        | PropertyType::Place => {
            let stored = matches!(value, Value::Files(files)
                if files.iter().any(|file| matches!(file, CellFile::Stored(_))));
            let text = text();
            if text.is_empty() {
                return Converted::LOST;
            }
            kept_if(!stored, Value::Text(text.into()))
        }
        PropertyType::Number => match value {
            Value::Number(number) => Converted::kept(Value::Number(*number)),
            Value::Checked => Converted::kept(Value::Number(1.)),
            Value::Text(_)
            | Value::Choice(_)
            | Value::Choices(_)
            | Value::Date(_)
            | Value::Files(_)
            | Value::Pages(_)
            | Value::Links(_)
            | Value::Rich(_)
            | Value::Problem(_) => parse_number(&text()).map_or(Converted::LOST, |number| {
                Converted::kept(Value::Number(number))
            }),
        },
        PropertyType::Checkbox => match (value, is_yes(&text())) {
            (Value::Choice(_), Some(true)) | (_, Some(true)) => Converted::kept(Value::Checked),
            (_, Some(false)) => Converted {
                value: None,
                is_lost: false,
            },
            (Value::Choice(id), None) => {
                let group = old.kind.choice(*id).map(|choice| choice.group);
                if from == PropertyType::Status && group == Some(StatusGroup::Complete) {
                    Converted::cut(Value::Checked)
                } else {
                    Converted::LOST
                }
            }
            (_, None) => Converted::LOST,
        },
        PropertyType::Select | PropertyType::Status => match value {
            Value::Choice(id) => Converted::kept(Value::Choice(*id)),
            Value::Choices(ids) => match ids[..] {
                [] => Converted::LOST,
                [id] => Converted::kept(Value::Choice(id)),
                [id, ..] => Converted::cut(Value::Choice(id)),
            },
            Value::Text(_)
            | Value::Number(_)
            | Value::Date(_)
            | Value::Checked
            | Value::Files(_)
            | Value::Pages(_)
            | Value::Links(_)
            | Value::Rich(_)
            | Value::Problem(_) => {
                let (name, is_whole) = one_line(&text());
                match find_or_add(&mut new.kind, &name) {
                    Some(id) if !name.is_empty() => kept_if(is_whole, Value::Choice(id)),
                    Some(_) | None => Converted::LOST,
                }
            }
        },
        PropertyType::MultiSelect => match value {
            Value::Choice(id) => Converted::kept(Value::Choices(vec![*id])),
            Value::Choices(ids) => Converted::kept(Value::Choices(ids.clone())),
            Value::Text(_)
            | Value::Number(_)
            | Value::Date(_)
            | Value::Checked
            | Value::Files(_)
            | Value::Pages(_)
            | Value::Links(_)
            | Value::Rich(_)
            | Value::Problem(_) => {
                let (names, is_whole) = one_line(&text().replace('\n', ","));
                let mut ids: Vec<OptionId> = Vec::new();
                for name in names.split(',').map(str::trim) {
                    let id = (!name.is_empty())
                        .then(|| find_or_add(&mut new.kind, name))
                        .flatten();
                    if let Some(id) = id.filter(|id| !ids.contains(id)) {
                        ids.push(id);
                    }
                }
                if ids.is_empty() {
                    return Converted::LOST;
                }
                kept_if(is_whole, Value::Choices(ids))
            }
        },
        PropertyType::Date => match value {
            Value::Date(date) => Converted::kept(Value::Date(*date)),
            Value::Text(_) | Value::Choice(_) | Value::Rich(_) => {
                let text = text();
                match new.parse(&text, clock.today) {
                    Some(value) => Converted::kept(value),
                    None => parse_moment(&text, clock.today).map_or(Converted::LOST, |start| {
                        Converted::kept(Value::Date(crate::DateValue::on(start)))
                    }),
                }
            }
            Value::Number(_)
            | Value::Choices(_)
            | Value::Checked
            | Value::Files(_)
            | Value::Pages(_)
            | Value::Links(_)
            | Value::Problem(_) => Converted::LOST,
        },
        PropertyType::Files => match value {
            Value::Text(url) if tars_core::is_safe_link(url) && url.starts_with("http") => {
                Converted::kept(Value::Files(vec![CellFile::Link(url.clone())]))
            }
            Value::Text(_)
            | Value::Number(_)
            | Value::Choice(_)
            | Value::Choices(_)
            | Value::Date(_)
            | Value::Checked
            | Value::Files(_)
            | Value::Pages(_)
            | Value::Links(_)
            | Value::Rich(_)
            | Value::Problem(_) => Converted::LOST,
        },
        // Tars fills these in, so nothing that was typed can stay.
        PropertyType::CreatedTime
        | PropertyType::EditedTime
        | PropertyType::UniqueId
        | PropertyType::Title
        | PropertyType::Relation
        | PropertyType::Rollup
        | PropertyType::Formula
        | PropertyType::Button => Converted::LOST,
    }
}
