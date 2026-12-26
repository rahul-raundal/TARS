//! Formulas: a small language that works out a value from other properties.

mod check;
mod eval;
mod functions;
mod parse;
#[cfg(test)]
mod tests;

use std::{collections::HashMap, ops::Range, sync::Arc};

use serde::{Deserialize, Serialize};
use tars_core::{PageId, PropertyId};

pub use self::{
    check::Kind,
    eval::Data,
    functions::{Function, FunctionGroup},
};
pub(crate) use self::{
    check::{Compiler, DEEPEST},
    eval::{DATES, Evaluator},
};
use crate::{DateFormat, NumberFormat, PropertyType, Schema};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Formula {
    /// Properties are written with their IDs, so that they can be renamed. See
    /// [`shown_source`].
    pub source: Arc<str>,
    pub format: NumberFormat,
    pub dates: DateFormat,
    /// What its values are, which depends on other properties. See
    /// [`crate::work_out_results`].
    #[serde(skip)]
    pub result: Option<PropertyType>,
}

impl Default for Formula {
    fn default() -> Self {
        Self {
            source: "".into(),
            format: NumberFormat::default(),
            dates: DateFormat::default(),
            result: None,
        }
    }
}

/// Why a rollup or formula has no value.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("This depends on itself")]
    Circular,
    #[error("This takes too long to work out")]
    TooLong,
    #[error("Too many formulas depend on each other")]
    TooDeep,
    #[error("Not set up yet")]
    NotSetUp,
    #[error("Choose a database for this relation")]
    NoDatabase,
    #[error("A property it needs was deleted")]
    Deleted,
    #[error("A rollup of a rollup is not possible")]
    RollupOfRollup,
    #[error("A button has no value")]
    HasNoValue,
    #[error("{0}")]
    Mistake(Arc<str>),
}

/// Something wrong in the text of a formula.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct Mistake {
    /// Where it is, in bytes.
    pub span: Range<usize>,
    pub message: String,
    /// If the mistake is in another property.
    problem: Option<Problem>,
}

impl Mistake {
    fn new(span: Range<usize>, message: impl Into<String>) -> Self {
        Self {
            span,
            message: message.into(),
            problem: None,
        }
    }
}

/// A formula that was read and has no mistakes.
#[derive(Debug, Clone, PartialEq)]
pub struct Program {
    root: parse::Node,
    kind: Kind,
    /// Where properties are named, and which they are.
    props: Vec<(Range<usize>, PropertyId)>,
}

impl Program {
    pub const fn kind(&self) -> &Kind {
        &self.kind
    }

    /// The text of the formula with IDs in place of the names of properties.
    pub fn stored_source(&self, source: &str) -> Arc<str> {
        let mut props: Vec<_> = self.props.iter().collect();
        props.sort_by_key(|(span, _)| span.start);
        props.dedup_by_key(|(span, _)| span.start);
        let mut stored = String::with_capacity(source.len());
        let mut at = 0;
        for (span, id) in props {
            stored.push_str(&source[at..span.start]);
            // A name after a dot has no quotes.
            if source[span.clone()].starts_with(['"', '“', '”']) {
                stored.push_str(&format!("\"{id}\""));
            } else {
                stored.push_str(&format!("prop(\"{id}\")"));
            }
            at = span.end;
        }
        stored.push_str(&source[at..]);
        stored.into()
    }
}

/// Reads a formula of a database. `names` are other values that it can use.
pub fn read_formula(
    source: &str,
    database: PageId,
    schemas: &HashMap<PageId, Arc<Schema>>,
    names: &[(Arc<str>, Kind)],
) -> Result<Program, Mistake> {
    Compiler::new(schemas).compile(source, database, names)
}

/// The text of a stored formula with the names of properties, as people write
/// it.
pub fn shown_source(stored: &str, schemas: &HashMap<PageId, Arc<Schema>>) -> String {
    const LENGTH: usize = 36;
    let mut shown = String::with_capacity(stored.len());
    let mut rest = stored;
    while let Some(start) = rest.find("prop(\"") {
        let (before, name) = rest.split_at(start + 6);
        shown.push_str(before);
        rest = name;
        let id = name
            .get(..LENGTH)
            .and_then(|id| id.parse::<PropertyId>().ok());
        let name = id.and_then(|id| {
            let mut properties = schemas.values().flat_map(|schema| &schema.properties);
            properties.find(|property| property.id == id)
        });
        if let Some(property) = name {
            shown.push_str(&property.name.replace('\\', "\\\\").replace('"', "\\\""));
            rest = &rest[LENGTH..];
        }
    }
    shown.push_str(rest);
    shown
}

/// Works out what kind of values every rollup and formula gives. This has to
/// happen again after any property changed.
pub fn work_out_results(schemas: &mut HashMap<PageId, Arc<Schema>>) {
    let mut results = HashMap::new();
    let mut compiler = Compiler::new(schemas);
    for (database, schema) in &*schemas {
        for property in schema.live() {
            if matches!(
                property.kind.kind(),
                PropertyType::Rollup | PropertyType::Formula
            ) {
                let kind = compiler.kind_of(*database, property);
                results.insert(property.id, kind.ok().map(|kind| kind.acts_as()));
            }
        }
    }
    for schema in schemas.values_mut() {
        let is_new = |property: &crate::Property| {
            let result = results.get(&property.id);
            result.is_some_and(|result| property.kind.result() != Some(*result))
        };
        if !schema.properties.iter().any(is_new) {
            continue;
        }
        let schema = Arc::make_mut(schema);
        for property in &mut schema.properties {
            if let Some(result) = results.get(&property.id) {
                property.kind.set_result(*result);
            }
        }
    }
}
