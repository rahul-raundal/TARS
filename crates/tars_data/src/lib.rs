//! Tars databases: properties, values, views, filters, sorts, groups and totals.
//!
//! A database is a page, and each of its rows is a page too. This crate holds
//! everything about them that needs neither a window nor a disk, so it must not
//! depend on GPUI or SQLite.

mod convert;
mod filter;
mod group;
mod number;
mod property;
mod query;
mod schema;
mod table;
#[cfg(test)]
mod tests;
mod total;
mod value;
mod view;

pub use convert::{Conversion, convert};
pub use filter::{Day, Filter, FilterValue, Operator, Period};
pub use group::{GroupKey, GroupUnit, Grouping};
pub use number::{Currency, NumberFormat, NumberShow, NumberStyle, parse_number};
pub use property::{
    Choice, DateFormat, OnPage, Property, PropertyKind, PropertyType, StatusGroup, new_choice,
};
pub use query::{Query, ShownGroup, ShownRows, new_row_values};
pub use schema::Schema;
pub use table::{CellChange, Edit, Row, RowValues, Table, position_between};
pub use total::Total;
pub use value::{CellFile, Clock, DateValue, Moment, Value, parse_moment};
pub use view::{
    CardPreview, CardSize, Cards, Column, DEFAULT_WIDTH, Layout, OpenIn, Sort, TITLE_WIDTH, View,
};
