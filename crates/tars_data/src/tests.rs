use std::{sync::Arc, time::Instant};

use jiff::{Timestamp, civil::date, tz::TimeZone};
use tars_core::{PageId, PropertyId, ViewId};

use super::*;

fn clock() -> Clock {
    Clock {
        today: date(2026, 12, 26),
        zone: TimeZone::UTC,
    }
}

/// A database whose rows are made from text.
struct Base {
    table: Table,
    rows: Vec<Row>,
}

impl Base {
    fn new(kinds: &[PropertyType]) -> Self {
        let mut schema = Schema::new(Layout::Table);
        schema.properties.truncate(1);
        for kind in kinds {
            schema.add_property(*kind);
        }
        let table = Table {
            schema: Arc::new(schema),
            ..Table::default()
        };
        Self {
            table,
            rows: Vec::new(),
        }
    }

    fn id(&self, index: usize) -> PropertyId {
        self.table.schema.properties[index].id
    }

    fn view(&self) -> ViewId {
        self.table.schema.views[0].id
    }

    fn change(&mut self, change: impl FnOnce(&mut Schema)) {
        change(Arc::make_mut(&mut self.table.schema));
    }

    fn change_view(&mut self, change: impl FnOnce(&mut View)) {
        self.change(|schema| change(&mut schema.views[0]));
    }

    /// Adds a row. Options that don't exist are made first.
    fn row(&mut self, title: &str, cells: &[&str]) -> PageId {
        let number = self.rows.len() as u64 + 1;
        let mut values = RowValues {
            number,
            position: number as f64,
            ..RowValues::default()
        };
        for (index, text) in (1..).zip(cells) {
            let schema = Arc::make_mut(&mut self.table.schema);
            let property = &mut schema.properties[index];
            if let Some(choices) = property.kind.choices_mut() {
                for name in text.split(',').filter(|name| !name.is_empty()) {
                    if !choices.iter().any(|choice| &*choice.name == name) {
                        choices.push(new_choice(name, choices, StatusGroup::ToDo));
                    }
                }
            }
            if let Some(value) = property.parse(text, clock().today) {
                values.cells.insert(property.id, value);
            }
        }
        let page = PageId::new();
        self.rows.push(Row {
            page,
            title: title.into(),
            created_at: Timestamp::from_second(number as i64).unwrap(),
            edited_at: Timestamp::from_second(1000 - number as i64).unwrap(),
            values: Arc::new(values),
        });
        page
    }

    fn query(&self, search: &str) -> ShownRows {
        let query = Query {
            schema: self.table.schema.clone(),
            view: self.view(),
            search: search.into(),
            clock: clock(),
        };
        query.run(&self.rows)
    }

    fn title(&self, page: PageId) -> &str {
        let row = self.rows.iter().find(|row| row.page == page).unwrap();
        &row.title
    }

    /// The titles that are shown, with the groups in front of theirs.
    fn shown(&self) -> String {
        self.describe(&self.query(""))
    }

    fn describe(&self, shown: &ShownRows) -> String {
        let schema = &self.table.schema;
        let grouping = schema.views[0].grouping.as_ref();
        let groups: Vec<String> = shown
            .groups
            .iter()
            .map(|group| {
                let titles: Vec<_> = group.rows.iter().map(|row| self.title(*row)).collect();
                let titles = titles.join(" ");
                match (&group.key, grouping) {
                    (Some(key), Some(grouping)) => {
                        let property = schema.property(grouping.property).unwrap();
                        let label = grouping.label(key, property, clock().today);
                        format!("{label}: {titles}")
                    }
                    _ => titles,
                }
            })
            .collect();
        groups.join(" | ")
    }

    fn filter(&mut self, index: usize, operator: Operator, value: FilterValue) {
        let property = self.id(index);
        self.change_view(|view| {
            view.filters = vec![Filter {
                property,
                operator,
                value,
            }];
        });
    }

    fn convert(&self, index: usize, to: PropertyType) -> Conversion {
        convert(&self.table.schema, &self.rows, self.id(index), to, &clock()).unwrap()
    }

    /// The text of a column after a conversion.
    fn after(&self, index: usize, conversion: &Conversion) -> Vec<String> {
        let mut table = self.table.clone();
        for row in &self.rows {
            table.rows.insert(row.page, row.values.clone());
        }
        let before = table.rows.clone();
        let undo = table.apply(&conversion.edit);
        let property = table.schema.properties[index].clone();
        let texts = self
            .rows
            .iter()
            .map(|row| {
                let row = Row {
                    values: table.rows[&row.page].clone(),
                    ..row.clone()
                };
                let value = row.cell(&property, &TimeZone::UTC);
                value.map_or_else(String::new, |value| property.text(&value, clock().today))
            })
            .collect();
        table.apply(&undo);
        assert_eq!(table.rows, before, "undo brings every value back");
        assert_eq!(table.schema, self.table.schema);
        texts
    }
}

#[test]
fn text_filters_ignore_capital_letters() {
    let mut base = Base::new(&[PropertyType::Text]);
    base.row("a", &["Red apple"]);
    base.row("b", &["green"]);
    base.row("c", &[""]);
    let text = |text: &str| FilterValue::Text(text.into());
    for (operator, value, expected) in [
        (Operator::Contains, text("RED"), "a"),
        (Operator::DoesNotContain, text("red"), "b c"),
        (Operator::Is, text("Green"), "b"),
        (Operator::IsNot, text("green"), "a c"),
        (Operator::StartsWith, text("red"), "a"),
        (Operator::EndsWith, text("n"), "b"),
        (Operator::IsEmpty, FilterValue::None, "c"),
        (Operator::IsNotEmpty, FilterValue::None, "a b"),
        // Nothing to compare with yet.
        (Operator::Contains, FilterValue::None, "a b c"),
        (Operator::Contains, text(" "), "a b c"),
    ] {
        base.filter(1, operator, value);
        assert_eq!(base.shown(), expected, "{operator:?}");
    }
}

#[test]
fn number_date_and_checkbox_filters() {
    let mut base = Base::new(&[
        PropertyType::Number,
        PropertyType::Date,
        PropertyType::Checkbox,
    ]);
    base.row("a", &["1", "2026-12-26", "yes"]);
    base.row("b", &["2.5", "2026-12-20 10:00", ""]);
    base.row("c", &["", "", ""]);
    base.row("d", &["-3", "2027-03-01", "yes"]);
    let number = FilterValue::Number;
    let day = FilterValue::Day;
    for (index, operator, value, expected) in [
        (1, Operator::Is, number(2.5), "b"),
        (1, Operator::IsNot, number(2.5), "a c d"),
        (1, Operator::Greater, number(1.), "b"),
        (1, Operator::AtMost, number(1.), "a d"),
        (1, Operator::IsEmpty, FilterValue::None, "c"),
        (2, Operator::Is, day(Day::Today), "a"),
        (2, Operator::Less, day(Day::Today), "b"),
        (
            2,
            Operator::AtLeast,
            day(Day::Exact(date(2026, 12, 26))),
            "a d",
        ),
        (
            2,
            Operator::Within,
            FilterValue::Period(Period::PastWeek),
            "a b",
        ),
        (
            2,
            Operator::Within,
            FilterValue::Period(Period::NextYear),
            "a d",
        ),
        (3, Operator::Is, FilterValue::Checked(true), "a d"),
        (3, Operator::Is, FilterValue::Checked(false), "b c"),
    ] {
        base.filter(index, operator, value);
        assert_eq!(base.shown(), expected, "{index} {operator:?}");
    }
}

#[test]
fn choices_are_filtered_by_any_of_several() {
    let mut base = Base::new(&[PropertyType::MultiSelect, PropertyType::Status]);
    base.row("a", &["x,y", "Done"]);
    base.row("b", &["z", "In progress"]);
    base.row("c", &["", ""]);
    let ids = |base: &Base, index: usize, names: &[&str]| {
        let kind = &base.table.schema.properties[index].kind;
        let ids = names.iter().map(|name| kind.choice_named(name).unwrap().id);
        FilterValue::Choices(ids.collect())
    };
    let value = ids(&base, 1, &["y", "z"]);
    base.filter(1, Operator::Contains, value.clone());
    assert_eq!(base.shown(), "a b");
    base.filter(1, Operator::DoesNotContain, value);
    assert_eq!(base.shown(), "c");
    // A row without a status has the first one.
    let value = ids(&base, 2, &["Not started"]);
    base.filter(2, Operator::Is, value);
    assert_eq!(base.shown(), "c");
    base.filter(2, Operator::IsEmpty, FilterValue::None);
    assert_eq!(base.shown(), "");
}

#[test]
fn several_sorts_work_in_order_and_empty_cells_come_last() {
    let mut base = Base::new(&[PropertyType::Select, PropertyType::Number]);
    base.row("a", &["low", "2"]);
    base.row("b", &["high", "1"]);
    base.row("c", &["low", "10"]);
    base.row("d", &["", "5"]);
    base.row("e", &["high", ""]);
    let (first, second) = (base.id(1), base.id(2));
    let sort = |property, descending| Sort {
        property,
        descending,
    };
    base.change_view(|view| view.sorts = vec![sort(first, false), sort(second, true)]);
    // Options sort in the order of their list: low, then high.
    assert_eq!(base.shown(), "c a b e d");
    base.change_view(|view| view.sorts = vec![sort(first, true), sort(second, false)]);
    assert_eq!(base.shown(), "b e a c d");
    base.change_view(|view| view.sorts = Vec::new());
    assert_eq!(base.shown(), "a b c d e");
    let title = base.id(0);
    base.change_view(|view| view.sorts = vec![sort(title, true)]);
    assert_eq!(base.shown(), "e d c b a");
}

#[test]
fn rows_are_grouped_and_groups_can_be_hidden_and_moved() {
    let mut base = Base::new(&[PropertyType::MultiSelect]);
    base.row("a", &["x,y"]);
    base.row("b", &["y"]);
    base.row("c", &[""]);
    base.row("d", &["z"]);
    let property = base.table.schema.properties[1].clone();
    base.change_view(|view| view.grouping = Grouping::new(&property));
    assert_eq!(base.shown(), "No Multi-select: c | x: a | y: a b | z: d");
    assert_eq!(base.query("").count, 4);
    let key = |name: &str| GroupKey::Choice(property.kind.choice_named(name).unwrap().id);
    base.change_view(|view| {
        let grouping = view.grouping.as_mut().unwrap();
        grouping.toggle_hidden(&key("x"));
        grouping.order = vec![key("z"), key("y")];
    });
    let shown = base.query("");
    assert_eq!(base.describe(&shown), "z: d | y: a b | No Multi-select: c");
    assert_eq!(shown.hidden, [(key("x"), 1)]);
    base.change(|schema| {
        schema.properties[1]
            .kind
            .choices_mut()
            .unwrap()
            .push(new_choice("unused", &[], StatusGroup::ToDo))
    });
    assert!(base.shown().contains("unused"));
    base.change_view(|view| view.grouping.as_mut().unwrap().hide_empty = true);
    assert!(!base.shown().contains("unused"));
}

#[test]
fn dates_and_statuses_have_wider_groups() {
    let mut base = Base::new(&[PropertyType::Date, PropertyType::Status]);
    base.row("a", &["2026-12-26", "Done"]);
    base.row("b", &["2026-12-01", ""]);
    base.row("c", &["2027-01-04", "In progress"]);
    base.row("d", &["", ""]);
    let properties = base.table.schema.properties.clone();
    for (index, unit, expected) in [
        (
            1,
            GroupUnit::Month,
            "No Date: d | December 2026: a b | January 2027: c",
        ),
        (1, GroupUnit::Year, "No Date: d | 2026: a b | 2027: c"),
        (
            1,
            GroupUnit::Week,
            "No Date: d | Week of 30 Nov 2026: b | Week of 21 Dec 2026: a | Week of 4 Jan 2027: c",
        ),
        (
            2,
            GroupUnit::StatusGroup,
            "To-do: b d | In progress: c | Complete: a",
        ),
    ] {
        base.change_view(|view| {
            let grouping = Grouping::new(&properties[index]).unwrap();
            view.grouping = Some(Grouping { unit, ..grouping });
        });
        assert_eq!(base.shown(), expected);
    }
}

#[test]
fn moving_a_card_changes_only_the_option_it_came_from() {
    let mut base = Base::new(&[PropertyType::MultiSelect]);
    base.row("a", &["x,y"]);
    base.row("b", &["z"]);
    let property = &base.table.schema.properties[1];
    let grouping = Grouping::new(property).unwrap();
    let id = |name: &str| property.kind.choice_named(name).unwrap().id;
    let old = base.rows[0].values.cells.get(&property.id);
    let moved = |to: &GroupKey| {
        let from = GroupKey::Choice(id("x"));
        grouping.value_in(to, property, old, Some(&from)).unwrap()
    };
    assert_eq!(
        moved(&GroupKey::Choice(id("z"))),
        Some(Value::Choices(vec![id("y"), id("z")]))
    );
    assert_eq!(moved(&GroupKey::Empty), None);
}

#[test]
fn totals_are_worked_out_for_each_kind() {
    let mut base = Base::new(&[
        PropertyType::Number,
        PropertyType::Date,
        PropertyType::Checkbox,
        PropertyType::MultiSelect,
    ]);
    base.row("a", &["1", "2026-01-01", "yes", "x,y"]);
    base.row("b", &["2", "2026-01-11", "", "x"]);
    base.row("c", &["6", "", "", ""]);
    base.row("d", &["", "", "", ""]);
    for (index, total, expected) in [
        (1, Total::Sum, "9"),
        (1, Total::Average, "3"),
        (1, Total::Median, "2"),
        (1, Total::Min, "1"),
        (1, Total::Max, "6"),
        (1, Total::Range, "5"),
        (1, Total::CountEmpty, "1"),
        (1, Total::PercentNotEmpty, "75%"),
        (2, Total::Earliest, "1 January 2026"),
        (2, Total::Latest, "11 January 2026"),
        (2, Total::DateRange, "10 days"),
        (3, Total::Checked, "1"),
        (3, Total::PercentUnchecked, "75%"),
        (4, Total::CountAll, "4"),
        (4, Total::CountValues, "3"),
        (4, Total::CountUnique, "2"),
        (4, Total::CountNotEmpty, "2"),
    ] {
        let id = base.id(index);
        base.change_view(|view| view.totals = [(id, total)].into());
        assert_eq!(
            base.query("").totals,
            [(id, expected.to_owned())],
            "{total:?}"
        );
    }
    let id = base.id(1);
    base.change_view(|view| view.totals = [(id, Total::Average)].into());
    base.rows.clear();
    assert_eq!(base.query("").totals, [(id, String::new())]);
}

#[test]
fn search_looks_in_titles_and_values() {
    let mut base = Base::new(&[PropertyType::Select, PropertyType::Date]);
    base.row("Alpha", &["blue", "2026-03-04"]);
    base.row("Beta", &["red", ""]);
    for (search, expected) in [
        ("ALPH", "Alpha"),
        ("red", "Beta"),
        ("march", "Alpha"),
        ("nothing", ""),
        (" ", "Alpha Beta"),
    ] {
        let shown = base.query(search);
        assert_eq!(base.describe(&shown), expected, "{search}");
    }
}

#[test]
fn a_new_row_fits_the_view_it_was_made_in() {
    let mut base = Base::new(&[
        PropertyType::Select,
        PropertyType::Checkbox,
        PropertyType::Number,
    ]);
    base.row("a", &["x"]);
    base.row("b", &["y"]);
    let properties = base.table.schema.properties.clone();
    let x = properties[1].kind.choice_named("x").unwrap().id;
    let y = properties[1].kind.choice_named("y").unwrap().id;
    let filter = |index: usize, operator, value| Filter {
        property: properties[index].id,
        operator,
        value,
    };
    base.change_view(|view| {
        view.filters = vec![
            filter(0, Operator::Is, FilterValue::Text("New".into())),
            filter(1, Operator::Is, FilterValue::Choices(vec![x, y])),
            filter(2, Operator::Is, FilterValue::Checked(true)),
            filter(3, Operator::Greater, FilterValue::Number(5.)),
        ];
        view.grouping = Grouping::new(&properties[1]);
    });
    let schema = &base.table.schema;
    let (title, cells) = new_row_values(schema, base.view(), None, &clock());
    assert_eq!(title.as_deref(), Some("New"));
    assert_eq!(
        cells,
        [
            (properties[1].id, Value::Choice(x)),
            (properties[2].id, Value::Checked)
        ]
        .into()
    );
    let key = GroupKey::Choice(y);
    let (_, cells) = new_row_values(schema, base.view(), Some(&key), &clock());
    assert_eq!(cells[&properties[1].id], Value::Choice(y));
}

#[test]
fn changing_a_kind_counts_what_is_lost() {
    let mut base = Base::new(&[PropertyType::Text]);
    for text in ["5", "$1,200", "apples", "", "tomorrow", "a, b"] {
        base.row("row", &[text]);
    }
    for (to, lost, expected) in [
        (PropertyType::Number, 3, ["5", "1200", "", "", "", ""]),
        (
            PropertyType::Date,
            4,
            ["", "", "", "", "27 December 2026", ""],
        ),
        (
            PropertyType::Select,
            0,
            ["5", "$1,200", "apples", "", "tomorrow", "a, b"],
        ),
        (
            PropertyType::MultiSelect,
            0,
            ["5", "$1, 200", "apples", "", "tomorrow", "a, b"],
        ),
        (
            PropertyType::Url,
            0,
            ["5", "$1,200", "apples", "", "tomorrow", "a, b"],
        ),
        (PropertyType::Checkbox, 5, [""; 6]),
        (PropertyType::Files, 5, [""; 6]),
        (PropertyType::UniqueId, 5, ["1", "2", "3", "4", "5", "6"]),
    ] {
        let conversion = base.convert(1, to);
        assert_eq!(base.after(1, &conversion), expected, "{to:?}");
        assert_eq!((conversion.filled, conversion.lost), (5, lost), "{to:?}");
    }
}

#[test]
fn options_keep_their_colours_when_the_kind_changes() {
    let mut base = Base::new(&[PropertyType::MultiSelect]);
    base.row("a", &["doing,done"]);
    base.row("b", &["done"]);
    let old = base.table.schema.properties[1].kind.choices().to_vec();
    let conversion = base.convert(1, PropertyType::Status);
    assert_eq!((conversion.filled, conversion.lost), (2, 1));
    assert_eq!(base.after(1, &conversion), ["doing", "done"]);
    let schema = conversion.edit.schema.unwrap();
    let new = schema.properties[1].kind.choices();
    let looks = |choices: &[Choice]| -> Vec<_> {
        choices
            .iter()
            .map(|choice| (choice.id, choice.color))
            .collect()
    };
    assert_eq!(looks(new), looks(&old));
    let groups: Vec<_> = new.iter().map(|choice| choice.group).collect();
    assert_eq!(groups, [StatusGroup::InProgress, StatusGroup::Complete]);
}

#[test]
fn views_forget_what_no_longer_fits_a_changed_kind() {
    let mut base = Base::new(&[PropertyType::Number]);
    base.row("a", &["1"]);
    let id = base.id(1);
    base.filter(1, Operator::Greater, FilterValue::Number(0.));
    base.change_view(|view| {
        view.totals.insert(id, Total::Sum);
        view.sorts = vec![Sort {
            property: id,
            descending: false,
        }];
    });
    let schema = base.convert(1, PropertyType::Text).edit.schema.unwrap();
    let view = &schema.views[0];
    assert!(view.filters.is_empty() && view.totals.is_empty());
    assert_eq!(view.sorts.len(), 1);
}

#[test]
fn deleted_properties_come_back_where_they_were() {
    let mut schema = Schema::new(Layout::Table);
    let number = schema.add_property(PropertyType::Number);
    let text = schema.add_property(PropertyType::Text);
    let view = schema.views[0].id;
    let title = schema.title().unwrap().id;
    schema.move_column(view, number, title);
    let order = |schema: &Schema| -> Vec<PropertyId> {
        let columns = schema.columns(&schema.views[0]);
        columns
            .into_iter()
            .map(|(column, _)| column.property)
            .collect()
    };
    let before = order(&schema);
    assert_eq!(before[0], number);
    schema.delete_property(title, Timestamp::UNIX_EPOCH);
    assert_eq!(order(&schema), before, "the title can't be deleted");
    schema.delete_property(number, Timestamp::UNIX_EPOCH);
    assert_eq!(schema.deleted().count(), 1);
    // Changing the view meanwhile must not forget it.
    schema.change_column(view, text, |column| column.width = Some(300));
    let again = schema.add_property(PropertyType::Number);
    schema.restore_property(number);
    assert_eq!(order(&schema)[0], number);
    let names = [number, again].map(|id| schema.property(id).unwrap().name.clone());
    assert_ne!(names[0], names[1]);
}

#[test]
fn a_board_always_has_something_to_group_by() {
    let mut schema = Schema::new(Layout::Table);
    schema.properties.truncate(1);
    let view = schema.views[0].id;
    schema.set_layout(view, Layout::Board);
    let grouping = schema.views[0].grouping.as_ref().unwrap();
    let property = schema.property(grouping.property).unwrap();
    assert_eq!(property.kind.kind(), PropertyType::Status);
    assert_eq!(&*schema.views[0].name, "Board");
    schema.delete_view(view);
    assert_eq!(schema.views.len(), 1, "the last view stays");
}

#[test]
fn moved_rows_fit_between_others_even_without_room() {
    let pages: Vec<_> = (0..4).map(|_| PageId::new()).collect();
    let order = [(pages[0], 1.), (pages[1], 2.)];
    let place = |index| position_between(&order, index, &pages[2..3])[0].1;
    assert!(place(0) < 1.);
    assert!(place(1) > 1. && place(1) < 2.);
    assert!(place(2) > 2.);
    let two = position_between(&order, 1, &pages[2..]);
    assert!(1. < two[0].1 && two[0].1 < two[1].1 && two[1].1 < 2.);
    // No number is between these, so every row gets a new position.
    let tight = [(pages[0], 1.), (pages[1], 1_f64.next_up())];
    let new = position_between(&tight, 1, &pages[2..3]);
    let rows: Vec<_> = new.iter().map(|(row, _)| *row).collect();
    assert_eq!(rows, [pages[0], pages[2], pages[1]]);
    assert!(new.is_sorted_by(|a, b| a.1 < b.1));
}

#[test]
fn every_edit_can_be_undone() {
    let mut base = Base::new(&[PropertyType::Text]);
    let row = base.row("a", &["old"]);
    let id = base.id(1);
    let mut table = base.table.clone();
    table.rows.insert(row, base.rows[0].values.clone());
    let before = table.clone();
    let mut schema = (*table.schema).clone();
    schema.add_property(PropertyType::Date);
    let change = |value: Option<&str>| CellChange {
        row,
        property: id,
        value: value.map(|text| Value::Text(text.into())),
    };
    let edit = Edit {
        schema: Some(Arc::new(schema)),
        // The same cell twice, and a row that is gone.
        cells: vec![
            change(Some("new")),
            change(None),
            CellChange {
                row: PageId::new(),
                ..change(None)
            },
        ],
        positions: vec![(row, 9.)],
        ..Edit::default()
    };
    let undo = table.apply(&edit);
    assert_eq!(table.rows[&row].cells.len(), 0);
    let redo = table.apply(&undo);
    assert_eq!(table.rows, before.rows);
    assert_eq!(table.schema, before.schema);
    table.apply(&redo);
    assert_eq!(table.rows[&row].cells.len(), 0);
    assert!((table.rows[&row].position - 9.).abs() < f64::EPSILON);
}

#[test]
fn undoing_a_new_property_keeps_what_was_typed_into_it() {
    let mut base = Base::new(&[]);
    let row = base.row("a", &[]);
    let mut table = base.table.clone();
    table.rows.insert(row, base.rows[0].values.clone());
    let mut schema = (*table.schema).clone();
    let id = schema.add_property(PropertyType::Text);
    let undo = table.apply(&Edit {
        schema: Some(Arc::new(schema)),
        ..Edit::default()
    });
    table.apply(&Edit::cell(row, id, Some(Value::Text("typed".into()))));
    table.apply(&undo);
    assert!(table.schema.property(id).is_none());
    assert_eq!(table.schema.deleted().next().unwrap().id, id);
    assert_eq!(table.rows[&row].cells.len(), 1);
}

#[test]
fn settings_survive_being_stored() {
    for kind in PropertyType::NEW {
        let kind = PropertyKind::new(kind);
        let json = serde_json::to_string(&kind).unwrap();
        assert_eq!(serde_json::from_str::<PropertyKind>(&json).unwrap(), kind);
    }
    let mut schema = Schema::new(Layout::Board);
    let status = schema.properties[1].clone();
    let view = &mut schema.views[0];
    view.filters = vec![Filter::new(&status)];
    view.totals.insert(status.id, Total::CountAll);
    view.freeze = Some(status.id);
    let grouping = view.grouping.as_mut().unwrap();
    grouping.order = vec![
        GroupKey::Empty,
        GroupKey::Number(group::ExactNumber(0.5)),
        GroupKey::Day(date(2026, 1, 1)),
    ];
    let json = serde_json::to_string(view).unwrap();
    let mut back: View = serde_json::from_str(&json).unwrap();
    back.id = view.id;
    back.name = view.name.clone();
    back.layout = view.layout;
    assert_eq!(&back, view);
    // Settings that are added later must not stop old ones from opening.
    let old: View = serde_json::from_str("{}").unwrap();
    assert!(old.filters.is_empty());
}

/// The exit check of Phase 7, without the window: 10,000 rows with ten
/// properties, filtered, sorted, grouped and added up.
#[test]
fn ten_thousand_rows_take_a_moment() {
    let mut base = Base::new(&[
        PropertyType::Number,
        PropertyType::Select,
        PropertyType::Date,
        PropertyType::Text,
        PropertyType::Checkbox,
    ]);
    for index in 0..10_000 {
        let number = (index * 7919 % 10_007).to_string();
        let day = format!("2026-{:02}-{:02}", index % 12 + 1, index % 28 + 1);
        let option = ["red", "green", "blue"][index % 3];
        let check = if index % 2 == 0 { "yes" } else { "" };
        base.row(
            &format!("Row {index}"),
            &[&number, option, &day, "some text", check],
        );
    }
    let properties = base.table.schema.properties.clone();
    base.filter(1, Operator::Greater, FilterValue::Number(100.));
    base.change_view(|view| {
        view.sorts = vec![
            Sort {
                property: properties[3].id,
                descending: true,
            },
            Sort {
                property: properties[0].id,
                descending: false,
            },
        ];
        view.grouping = Grouping::new(&properties[2]);
        view.totals.insert(properties[1].id, Total::Median);
    });
    let start = Instant::now();
    let shown = base.query("");
    let time = start.elapsed();
    assert_eq!(shown.groups.len(), 4);
    assert!(shown.count > 9_800);
    // Around 10 ms when optimised. This only catches something far slower.
    assert!(time.as_millis() < 1_000, "{time:?}");
}
