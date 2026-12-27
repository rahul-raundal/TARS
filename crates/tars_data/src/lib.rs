//! Tars databases: properties, values, views, filters, sorts, groups and totals.
//!
//! A database is a page, and each of its rows is a page too. This crate holds
//! everything about them that needs neither a window nor a disk, so it must not
//! depend on GPUI or SQLite.

mod automation;
mod button;
mod calendar;
mod chart;
mod convert;
mod filter;
mod form;
mod formula;
mod grid;
mod group;
mod number;
mod property;
mod query;
mod relation;
mod rich;
mod rollup;
mod rules;
mod schema;
mod sheet;
mod table;
mod tasks;
#[cfg(test)]
mod tests;
mod total;
mod value;
mod view;
mod world;

pub use automation::{Automation, Happened, Repeat, RepeatUnit, RepeatingTemplate, Trigger, When};
pub use button::{Button, EditPages, InsertPlace, Open, SetCell, SetTo, Step, StepType, Variable};
pub use calendar::{
    Calendar, CalendarSpan, Lane, Mark, Scale, Timeline, days_after, days_between, lanes, monday,
    time_of_row,
};
pub use chart::{
    Chart, ChartAxis, ChartBox, ChartColors, ChartData, ChartDrawing, ChartGrid, ChartHeight,
    ChartInk, ChartKind, ChartPart, ChartSort, ChartSplit, ChartSpot, ChartStyle,
};
pub use convert::{Conversion, convert};
pub use filter::{Day, Filter, FilterValue, Operator, Period};
pub use form::{AnswerProblem, Answers, Condition, Form, Question, ShowOptions};
pub use formula::{
    Data, Formula, Function, FunctionGroup, Kind, Mistake, Problem, Program, read_formula,
    shown_source, work_out_results,
};
pub use grid::{FindPage, Grid, read_grid};
pub use group::{GroupKey, GroupUnit, Grouping};
pub use number::{Currency, NumberFormat, NumberShow, NumberStyle, parse_number};
pub use property::{
    Choice, DateFormat, OnPage, Property, PropertyKind, PropertyType, StatusGroup, new_choice,
};
pub use query::{Query, ShownGroup, ShownRows, new_row_values};
pub use relation::{Relation, links_from_other_side, set_cells};
pub use rich::{Look, Piece};
pub use rollup::{Rollup, RollupHow};
pub use rules::{ColorRule, FilterGroup, RowColors, Rule};
pub use schema::Schema;
pub use sheet::NewCells;
pub use table::{CellChange, Edit, LinkedEdit, Row, RowValues, Table, position_between};
pub use tasks::{Dependencies, Nesting, Shift, SubItems, shift_blocked, with_sub_items};
pub use total::Total;
pub use value::{CellFile, Clock, DateValue, Moment, PageLink, Value, parse_moment};
pub use view::{
    CardPreview, CardSize, Cards, Column, DEFAULT_WIDTH, Layout, OpenIn, Sort, TITLE_WIDTH, View,
};
pub use world::{World, WorldTable, needed_databases};
