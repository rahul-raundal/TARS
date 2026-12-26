use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

use jiff::{Timestamp, civil::date, tz::TimeZone};
use tars_core::{PageId, PropertyId};

use super::*;
use crate::{
    Choice, Clock, Layout, NumberStyle, Property, PropertyKind, Relation, Rollup, RollupHow, Row,
    RowValues, StatusGroup, Table, Total, Value, World, WorldTable, new_choice, set_cells,
};

fn clock() -> Clock {
    Clock {
        now: "2026-12-26T10:30:20Z".parse().unwrap(),
        today: date(2026, 12, 26),
        zone: TimeZone::UTC,
    }
}

/// Projects with tasks: a relation from both sides.
struct Two {
    projects: PageId,
    tasks: PageId,
    tables: HashMap<PageId, Table>,
    titles: HashMap<PageId, Arc<str>>,
}

const PROJECT: usize = 0;
const TASK: usize = 1;

impl Two {
    fn new() -> Self {
        let (projects, tasks) = (PageId::new(), PageId::new());
        let mut schemas = [Schema::new(Layout::Table), Schema::new(Layout::Table)];
        for schema in &mut schemas {
            schema.properties.truncate(1);
        }
        let mut forward = Property::new("Tasks", PropertyKind::Text);
        let mut back = Property::new("Project", PropertyKind::Text);
        forward.kind = PropertyKind::Relation(Relation {
            database: Some(tasks),
            other: Some(back.id),
            one: false,
        });
        back.kind = PropertyKind::Relation(Relation {
            database: Some(projects),
            other: Some(forward.id),
            one: true,
        });
        let hours = Property::new("Hours", PropertyKind::Number(NumberFormat::default()));
        let done = Property::new("Done", PropertyKind::Checkbox);
        let kind = Property::new(
            "Kind",
            PropertyKind::Select(vec![new_choice("Idea", &[], StatusGroup::ToDo)]),
        );
        schemas[PROJECT].insert(forward);
        for property in [back, hours, done, kind] {
            schemas[TASK].insert(property);
        }
        let [a, b] = schemas.map(|schema| Table {
            schema: Arc::new(schema),
            ..Table::default()
        });
        Self {
            projects,
            tasks,
            tables: HashMap::from([(projects, a), (tasks, b)]),
            titles: HashMap::new(),
        }
    }

    fn database(&self, which: usize) -> PageId {
        [self.projects, self.tasks][which]
    }

    fn id(&self, which: usize, name: &str) -> PropertyId {
        let schema = &self.tables[&self.database(which)].schema;
        schema.property_called(name).unwrap().id
    }

    fn insert(&mut self, which: usize, name: &str, kind: PropertyKind) -> PropertyId {
        let database = self.database(which);
        let schema = &mut self.tables.get_mut(&database).unwrap().schema;
        Arc::make_mut(schema).insert(Property::new(name, kind))
    }

    fn formula(&mut self, which: usize, name: &str, source: &str) -> PropertyId {
        let formula = Formula {
            source: source.into(),
            ..Formula::default()
        };
        self.insert(which, name, PropertyKind::Formula(formula))
    }

    fn rollup(&mut self, name: &str, of: &str, how: RollupHow) -> PropertyId {
        let rollup = Rollup {
            relation: Some(self.id(PROJECT, "Tasks")),
            property: Some(self.id(TASK, of)),
            how,
            ..Rollup::default()
        };
        self.insert(PROJECT, name, PropertyKind::Rollup(rollup))
    }

    fn row(&mut self, which: usize, title: &str) -> PageId {
        let page = PageId::new();
        let database = self.database(which);
        let table = self.tables.get_mut(&database).unwrap();
        let number = table.rows.len() as u64 + 1;
        let values = RowValues {
            number,
            position: number as f64,
            ..RowValues::default()
        };
        table.rows.insert(page, Arc::new(values));
        self.titles.insert(page, title.into());
        page
    }

    fn set(&mut self, row: PageId, property: PropertyId, value: Option<Value>) {
        let mut tables: Vec<_> = self.tables.values_mut().collect();
        let change = crate::CellChange {
            row,
            property,
            value,
        };
        set_cells(&mut tables, &[change]);
    }

    /// A project with three tasks of 1, 2 and 4 hours, the last one done.
    fn filled() -> (Self, PageId, [PageId; 3]) {
        let mut two = Self::new();
        let project = two.row(PROJECT, "Shed");
        let tasks = ["Plan", "Buy wood", "Build"].map(|title| two.row(TASK, title));
        for (task, hours) in tasks.into_iter().zip([1., 2., 4.]) {
            two.set(task, two.id(TASK, "Hours"), Some(Value::Number(hours)));
            let link = Value::Pages(vec![project]);
            two.set(task, two.id(TASK, "Project"), Some(link));
        }
        two.set(tasks[2], two.id(TASK, "Done"), Some(Value::Checked));
        (two, project, tasks)
    }

    fn schemas(&self) -> HashMap<PageId, Arc<Schema>> {
        let mut schemas = self
            .tables
            .iter()
            .map(|(page, table)| (*page, table.schema.clone()))
            .collect();
        work_out_results(&mut schemas);
        schemas
    }

    fn world(&self) -> World {
        let schemas = self.schemas();
        let tables = self.tables.iter().map(|(database, table)| WorldTable {
            database: *database,
            schema: schemas[database].clone(),
            rows: table
                .rows
                .iter()
                .map(|(page, values)| Row {
                    page: *page,
                    title: self.titles[page].clone(),
                    created_at: Timestamp::UNIX_EPOCH,
                    edited_at: Timestamp::UNIX_EPOCH,
                    values: values.clone(),
                    worked_out: Arc::default(),
                })
                .collect(),
        });
        World::new(tables.collect(), clock())
    }

    fn cell(&self, row: PageId, property: PropertyId) -> Option<Value> {
        let row = self.world().row(row).unwrap();
        row.worked_out.get(&property).cloned()
    }

    /// What a cell shows as text.
    fn text(&self, row: PageId, property: PropertyId) -> String {
        let schemas = self.schemas();
        let mut schemas = schemas.values();
        let property = schemas.find_map(|schema| schema.property(property));
        let property = property.unwrap();
        let value = self.cell(row, property.id);
        value.map_or_else(String::new, |value| property.text(&value, clock().today))
    }

    fn run(&self, source: &str, row: Option<PageId>) -> String {
        let world = self.world();
        let database = row
            .filter(|row| self.tables[&self.tasks].rows.contains_key(row))
            .map_or(self.projects, |_| self.tasks);
        match world.read(source, database, &[]) {
            Ok(program) => match world.run(&program, row, Vec::new()) {
                Ok(data) => world.describe(&data),
                Err(problem) => format!("problem: {problem}"),
            },
            Err(mistake) => format!("mistake at {:?}: {mistake}", mistake.span),
        }
    }
}

#[test]
fn every_function_gives_what_its_examples_say() {
    let mut two = Two::new();
    let row = two.row(PROJECT, "Shed");
    for function in Function::ALL {
        for (source, result) in function.examples() {
            assert_eq!(two.run(source, Some(row)), *result, "{source}");
        }
    }
}

/// The names in the product spec, so none of them can go missing.
#[test]
fn every_function_of_the_spec_is_there() {
    let names = "if ifs empty equal unequal let lets \
        length substring contains test match replace replaceAll lower upper repeat trim link \
        style unstyle format split \
        add subtract multiply divide mod pow min max sum median mean abs round ceil floor sqrt \
        cbrt exp ln log10 log2 sign pi e toNumber formatNumber \
        now today timestamp fromTimestamp parseDate formatDate minute hour day date week month \
        year dateAdd dateSubtract dateBetween dateRange dateStart dateEnd \
        at first last slice concat sort reverse join unique includes find findIndex filter some \
        every map flat id";
    for name in names.split_whitespace() {
        assert!(Function::named(name).is_some(), "{name}");
    }
}

#[test]
fn operators_are_worked_out_in_the_usual_order() {
    let two = Two::new();
    for (source, result) in [
        ("1 + 2 * 3", "7"),
        ("(1 + 2) * 3", "9"),
        ("10 - 4 - 3", "3"),
        ("2 * 3 ^ 2", "18"),
        ("2 ^ -1", "0.5"),
        ("-3 + 5", "2"),
        ("1 + 1 == 2 and 3 > 2", "true"),
        ("true or false and false", "true"),
        ("not false and true", "true"),
        ("not 1 > 2", "true"),
        ("!true == false", "true"),
        ("1 > 2 ? \"a\" : 2 > 1 ? \"b\" : \"c\"", "\"b\""),
        ("1 < 2 == true", "true"),
        ("\"n: \" + 5 + 1", "\"n: 51\""),
        ("5 + 1 + \" items\"", "\"6 items\""),
        ("1.5 >= 1.5", "true"),
        ("\"b\" > \"a\"", "true"),
        (
            "parseDate(\"2026-01-02\") > parseDate(\"2026-01-01\")",
            "true",
        ),
        ("0.1 + 0.2 == 0.3", "true"),
        ("/* a note */ 1 + // one\n 2", "3"),
        ("[1, 2].map(current * 10).sum()", "30"),
        ("5.max(7)", "7"),
        ("[[1], [2, 3]].map(current.length()).last()", "2"),
        ("\"a\\\"b\"", "\"a\"b\""),
        ("empty() + 1", "1"),
        ("empty() + \"a\"", "\"a\""),
    ] {
        assert_eq!(two.run(source, None), result, "{source}");
    }
}

#[test]
fn properties_are_read_from_this_row_and_from_linked_ones() {
    let (two, project, tasks) = Two::filled();
    let run = |source| two.run(source, Some(project));
    assert_eq!(run("prop(\"Name\")"), "\"Shed\"");
    assert_eq!(run("prop(\"tasks\").length()"), "3");
    assert_eq!(
        run("prop(\"Tasks\").map(current.prop(\"Hours\")).sum()"),
        "7"
    );
    assert_eq!(
        run("prop(\"Tasks\").filter(!current.Done).map(current.Name).join(\", \")"),
        "\"Plan, Buy wood\""
    );
    assert_eq!(run("prop(\"Tasks\").first()"), "Plan");
    assert_eq!(
        run("prop(\"Tasks\").first().Project.first().prop(\"Name\")"),
        "\"Shed\""
    );
    assert_eq!(two.run("id()", Some(tasks[0])), format!("\"{}\"", tasks[0]));
}

#[test]
fn mistakes_say_what_is_wrong_and_where() {
    let (two, project, _) = Two::filled();
    for (source, place, message) in [
        ("", 0..0, "Write a formula"),
        ("1 +", 3..3, "Something is missing at the end"),
        ("(1 + 2", 6..6, "A ) is missing here"),
        ("1 2", 2..3, "An operator is missing before this"),
        ("\"open", 0..5, "This text has no end. Add \""),
        ("1 = 1", 2..3, "Use == to compare two values"),
        ("nope(1)", 0..4, "There is no function called “nope”"),
        (
            "round(\"a\")",
            6..9,
            "“round” needs a number here, but this is text. Use toNumber() to read it as a number",
        ),
        (
            "round()",
            0..7,
            "Write it like this: round(number, decimals)",
        ),
        (
            "prop(\"Nope\")",
            5..11,
            "There is no property called “Nope”",
        ),
        (
            "Hours",
            0..5,
            "“Hours” is not known. For a property, write prop(\"Hours\")",
        ),
        (
            "current + 1",
            0..7,
            "“current” only works inside functions such as map and filter",
        ),
        ("today", 0..5, "Add ( ) after “today”"),
        (
            "prop(\"Tasks\").prop(\"Hours\")",
            0..27,
            "This is a list of pages. Use .first() or .map(…) to look at one",
        ),
        ("1 > \"a\"", 4..7, "a number can't be compared with text"),
    ] {
        assert_eq!(
            two.run(source, Some(project)),
            format!("mistake at {place:?}: {message}"),
            "{source}"
        );
    }
    let deep = format!("{}1{}", "(".repeat(400), ")".repeat(400));
    assert!(two.run(&deep, None).contains("inside each other"));
    let long = "1 + ".repeat(3000) + "1";
    assert_eq!(two.run(&long, None), "3001");
}

#[test]
fn styles_and_links_are_kept_when_texts_are_joined() {
    let mut two = Two::new();
    let row = two.row(PROJECT, "Shed");
    let source = "style(\"Late\", \"b\", \"red\", \"gray_background\") + \" \" + link(\"Site\", \"https://a.example\")";
    let formula = two.formula(PROJECT, "Look", source);
    let Some(Value::Rich(pieces)) = two.cell(row, formula) else {
        panic!("not rich text");
    };
    assert_eq!(pieces.len(), 3);
    assert!(pieces[0].look.bold && !pieces[0].look.italic);
    assert_eq!(pieces[0].look.color, Some(tars_core::Color::Red));
    assert_eq!(pieces[0].look.background, Some(tars_core::Color::Grey));
    assert!(pieces[1].look.is_plain());
    assert_eq!(pieces[2].look.link.as_deref(), Some("https://a.example"));
    // Scripts are not links.
    assert_eq!(two.text(row, formula), "Late Site");
    let bad = two.formula(PROJECT, "Bad", "link(\"x\", \"javascript:alert(1)\")");
    assert_eq!(two.cell(row, bad), Some(Value::Text("x".into())));
}

#[test]
fn renaming_a_property_does_not_break_formulas() {
    let (mut two, project, tasks) = Two::filled();
    let source = "prop(\"Tasks\").map(current.Hours).sum() + length(prop(\"Tasks\"))";
    let schemas = two.schemas();
    let program = read_formula(source, two.projects, &schemas, &[]).unwrap();
    let stored = program.stored_source(source);
    assert!(!stored.contains("Hours"), "{stored}");
    let formula = two.formula(PROJECT, "Total", &stored);
    assert_eq!(two.text(project, formula), "10");

    let (hours, database) = (two.id(TASK, "Hours"), two.tasks);
    let schema = Arc::make_mut(&mut two.tables.get_mut(&database).unwrap().schema);
    schema.property_mut(hours).unwrap().name = "Time \"spent\"".into();
    assert_eq!(two.text(project, formula), "10");
    let shown = shown_source(&stored, &two.schemas());
    assert_eq!(
        shown,
        "prop(\"Tasks\").map(current.prop(\"Time \\\"spent\\\"\")).sum() + length(prop(\"Tasks\"))"
    );
    let read = read_formula(&shown, two.projects, &two.schemas(), &[]).unwrap();
    assert_eq!(read.stored_source(&shown), stored);

    // Without the property there is an error, not a wrong number.
    let schema = Arc::make_mut(&mut two.tables.get_mut(&database).unwrap().schema);
    schema.delete_property(hours, Timestamp::UNIX_EPOCH);
    assert_eq!(two.text(project, formula), "This property was deleted");
    let _ = tasks;
}

#[test]
fn rollups_count_and_add_up_what_a_relation_leads_to() {
    let (mut two, project, tasks) = Two::filled();
    let kind = two.id(TASK, "Kind");
    let schema = two.tables[&two.tasks].schema.clone();
    let idea: &Choice = &schema.property(kind).unwrap().kind.choices()[0];
    for task in &tasks[..2] {
        two.set(*task, kind, Some(Value::Choice(idea.id)));
    }
    let total = RollupHow::Total;
    for (of, how, expected) in [
        ("Hours", RollupHow::Original, "1, 2, 4"),
        ("Hours", total(Total::Sum), "7"),
        ("Hours", total(Total::Average), "2.3333"),
        ("Hours", total(Total::Median), "2"),
        ("Hours", total(Total::Min), "1"),
        ("Hours", total(Total::Max), "4"),
        ("Hours", total(Total::Range), "3"),
        ("Name", total(Total::CountAll), "3"),
        ("Done", total(Total::Checked), "1"),
        ("Done", total(Total::PercentChecked), "33%"),
        ("Kind", RollupHow::Original, "Idea, Idea"),
        ("Kind", RollupHow::Unique, "Idea"),
        ("Kind", total(Total::CountUnique), "1"),
        ("Kind", total(Total::PercentEmpty), "33%"),
    ] {
        let rollup = two.rollup("Rollup", of, how);
        assert_eq!(two.text(project, rollup), expected, "{of} {how:?}");
    }
    // Options keep their colours.
    let rollup = two.rollup("Colours", "Kind", RollupHow::Unique);
    let Some(Value::Rich(pieces)) = two.cell(project, rollup) else {
        panic!("not rich text");
    };
    assert_eq!(pieces[0].look.background, Some(idea.color));
    // A project without tasks.
    let empty = two.row(PROJECT, "Empty");
    let sum = two.rollup("Sum", "Hours", total(Total::Sum));
    let count = two.rollup("Count", "Hours", total(Total::CountAll));
    assert_eq!(two.text(empty, sum), "");
    assert_eq!(two.text(empty, count), "0");
}

#[test]
fn rollups_of_dates_give_dates() {
    let (mut two, project, tasks) = Two::filled();
    let due = two.insert(TASK, "Due", PropertyKind::Date(DateFormat::Short));
    for (task, day) in tasks.into_iter().zip([3, 20, 9]) {
        let day = crate::DateValue::on(date(2026, 5, day).into());
        two.set(task, due, Some(Value::Date(day)));
    }
    for (total, expected) in [
        (Total::Earliest, "3 May 2026"),
        (Total::Latest, "20 May 2026"),
        (Total::DateRange, "3 May 2026 → 20 May 2026"),
    ] {
        let rollup = two.rollup("Dates", "Due", RollupHow::Total(total));
        assert_eq!(two.text(project, rollup), expected);
    }
}

#[test]
fn values_know_how_they_are_filtered_and_shown() {
    let (mut two, _, _) = Two::filled();
    let sum = two.rollup("Sum", "Hours", RollupHow::Total(Total::Sum));
    let formulas = [
        ("1 + 1", PropertyType::Number),
        ("1 > 2", PropertyType::Checkbox),
        ("today()", PropertyType::Date),
        ("\"a\"", PropertyType::Text),
        ("[1, 2]", PropertyType::Text),
        ("prop(\"Tasks\")", PropertyType::Relation),
        ("prop(\"Tasks\").first()", PropertyType::Relation),
        ("prop(\"Sum\") * 2", PropertyType::Number),
        ("if(true, 1, \"a\")", PropertyType::Text),
        ("if(true, 1, empty())", PropertyType::Number),
        ("1 +", PropertyType::Text),
    ];
    let ids = formulas.map(|(source, _)| two.formula(PROJECT, source, source));
    let schemas = two.schemas();
    let schema = &schemas[&two.projects];
    let acts_as = |id| schema.property(id).unwrap().kind.acts_as();
    assert_eq!(acts_as(sum), PropertyType::Number);
    for (id, (source, expected)) in ids.into_iter().zip(formulas) {
        assert_eq!(acts_as(id), expected, "{source}");
    }
}

#[test]
fn circular_formulas_show_an_error() {
    let (mut two, project, tasks) = Two::filled();
    // To itself.
    let own = two.formula(PROJECT, "Own", "prop(\"Own\") + 1");
    // Through another formula.
    let a = two.formula(PROJECT, "A", "prop(\"B\") + 1");
    let b = two.formula(PROJECT, "B", "prop(\"A\") + 1");
    // Through a relation, a rollup and back.
    let back = two.formula(TASK, "Back", "prop(\"Project\").first().prop(\"Round\")");
    let round = two.rollup("Round", "Back", RollupHow::Total(Total::Sum));
    let fine = two.formula(PROJECT, "Fine", "prop(\"Tasks\").length()");
    let circular = Some(Value::Problem(Problem::Circular));
    for (row, id) in [
        (project, own),
        (project, a),
        (project, b),
        (project, round),
        (tasks[0], back),
    ] {
        let value = two.cell(row, id);
        assert_eq!(value, circular, "{id}");
        assert_eq!(two.text(row, id), "This depends on itself");
    }
    assert_eq!(two.text(project, fine), "3");
    // Nor can a formula be saved that would do it.
    let schemas = two.schemas();
    let mistake = read_formula("prop(\"A\")", two.projects, &schemas, &[]).unwrap_err();
    assert_eq!(mistake.to_string(), "This depends on itself");
}

#[test]
fn a_relation_that_goes_round_in_circles_never_hangs() {
    // Every task is before every other one, so there are endless paths.
    let mut two = Two::new();
    let tasks = two.tasks;
    let mut next = Property::new("Next", PropertyKind::Text);
    next.kind = PropertyKind::Relation(Relation {
        database: Some(tasks),
        other: Some(next.id),
        one: false,
    });
    let id = next.id;
    Arc::make_mut(&mut two.tables.get_mut(&tasks).unwrap().schema).insert(next);
    let rows: Vec<_> = (0..40)
        .map(|index| two.row(TASK, &index.to_string()))
        .collect();
    for row in &rows {
        let others = rows.iter().copied().filter(|other| other != row).collect();
        two.set(*row, id, Some(Value::Pages(others)));
    }
    let mut last = two.formula(TASK, "F0", "prop(\"Next\").length()");
    for depth in 1..25 {
        let source = format!("prop(\"Next\").map(current.prop(\"F{}\")).sum()", depth - 1);
        last = two.formula(TASK, &format!("F{depth}"), &source);
    }
    let started = Instant::now();
    let few = two.id(TASK, "F5");
    assert_eq!(two.text(rows[0], few), (39_u64.pow(6)).to_string());
    // More than fifteen formulas in a row are not worked out, as in Notion.
    assert_eq!(
        two.cell(rows[0], last),
        Some(Value::Problem(Problem::TooDeep))
    );
    // Whether the first or the last one is asked for first.
    for depth in 0..25 {
        let id = two.id(TASK, &format!("F{depth}"));
        let is_too_deep = two.cell(rows[0], id) == Some(Value::Problem(Problem::TooDeep));
        assert_eq!(is_too_deep, depth >= 15, "F{depth}");
    }
    assert!(started.elapsed() < Duration::from_secs(20));
}

#[test]
fn formulas_that_would_run_forever_are_stopped() {
    let mut two = Two::new();
    let row = two.row(PROJECT, "Shed");
    let started = Instant::now();
    for source in [
        "repeat(\"a\", 1000000000)",
        "repeat(repeat(\"a\", 90000), 90000)",
        "lets(l, repeat(\"a\", 900).split(\"\"), l.map(l.map(l.map(1).length())).length())",
        "lets(a, \"xxxxxxxxxx\", b, a+a+a+a+a+a+a+a+a+a, c, b+b+b+b+b+b+b+b+b+b, d, c+c+c+c+c+c+c+c+c+c, e, d+d+d+d+d+d+d+d+d+d, f, e+e+e, f)",
        "repeat(\"a,\", 40000).split(\",\").unique().length()",
    ] {
        assert_eq!(
            two.run(source, Some(row)),
            "problem: This takes too long to work out",
            "{source}"
        );
    }
    // A pattern that is slow for other engines.
    let slow = "test(repeat(\"a\", 5000), \"(a+)+$b\")";
    assert_eq!(two.run(slow, Some(row)), "false");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_deep_formula_fits_on_a_small_stack() {
    let mut two = Two::new();
    let row = two.row(PROJECT, "Shed");
    let nested = |inside: &str| (0..44).fold(inside.to_owned(), |text, _| format!("abs({text})"));
    two.formula(PROJECT, "F0", &nested("1"));
    for depth in 1..15 {
        two.formula(
            PROJECT,
            &format!("F{depth}"),
            &nested(&format!("prop(\"F{}\")", depth - 1)),
        );
    }
    let last = two.id(PROJECT, "F14");
    // Windows gives the first thread of a program one megabyte.
    let thread = std::thread::Builder::new().stack_size(1 << 20);
    let run = thread.spawn(move || two.text(row, last)).unwrap();
    assert_eq!(run.join().unwrap(), "1");
}

#[test]
fn formats_of_numbers_apply_to_formulas_and_rollups() {
    let (mut two, project, _) = Two::filled();
    let format = NumberFormat {
        style: NumberStyle::Commas,
        decimals: Some(1),
        ..NumberFormat::default()
    };
    let formula = Formula {
        source: "1234.56".into(),
        format,
        ..Formula::default()
    };
    let formula = two.insert(PROJECT, "Big", PropertyKind::Formula(formula));
    assert_eq!(two.text(project, formula), "1,234.6");
}
