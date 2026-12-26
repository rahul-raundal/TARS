//! Finds mistakes in a formula and what kind of value it gives, before any
//! row is looked at.

use std::{collections::HashMap, ops::Range, sync::Arc};

use tars_core::{PageId, PropertyId};

use super::{
    Function, Mistake, Problem, Program,
    functions::{Give, Last, Want},
    parse::{Expr, Node, Pair, parse},
};
use crate::{Property, PropertyKind, PropertyType, RollupHow, Schema, Total};

/// What a formula, or a part of one, gives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// Not known, such as the items of an empty list.
    Any,
    Text,
    Number,
    /// True or false.
    Truth,
    Date,
    /// A page, which is a row of this database.
    Page(PageId),
    List(Box<Self>),
}

impl Kind {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Any => "a value",
            Self::Text => "text",
            Self::Number => "a number",
            Self::Truth => "true or false",
            Self::Date => "a date",
            Self::Page(_) => "a page",
            Self::List(_) => "a list",
        }
    }

    /// The kind of property that shows such values.
    pub fn acts_as(&self) -> PropertyType {
        match self {
            Self::Any | Self::Text => PropertyType::Text,
            Self::Number => PropertyType::Number,
            Self::Truth => PropertyType::Checkbox,
            Self::Date => PropertyType::Date,
            Self::Page(_) => PropertyType::Relation,
            Self::List(item) => match &**item {
                Self::Page(_) => PropertyType::Relation,
                Self::Any
                | Self::Text
                | Self::Number
                | Self::Truth
                | Self::Date
                | Self::List(_) => PropertyType::Text,
            },
        }
    }

    fn list(item: Self) -> Self {
        Self::List(Box::new(item))
    }

    /// The kind that fits both.
    fn or(self, other: Self) -> Self {
        match (self, other) {
            (Self::Any, other) => other,
            (one, Self::Any) => one,
            (Self::List(a), Self::List(b)) => Self::list(a.or(*b)),
            (one, other) if one == other => one,
            _ => Self::Any,
        }
    }

    fn fits(&self, want: Want) -> bool {
        match want {
            Want::Any | Want::Each | Want::Name => true,
            Want::Text => !matches!(self, Self::List(_) | Self::Page(_)),
            Want::Number => matches!(self, Self::Any | Self::Number | Self::Truth),
            Want::Numbers => match self {
                Self::List(item) => item.fits(Want::Number),
                Self::Any | Self::Number | Self::Truth => true,
                Self::Text | Self::Date | Self::Page(_) => false,
            },
            Want::Date => matches!(self, Self::Any | Self::Date),
            Want::List => matches!(self, Self::Any | Self::List(_)),
            Want::Long => !matches!(self, Self::Page(_)),
            Want::Page => matches!(self, Self::Any | Self::Page(_)),
        }
    }
}

const fn wanted(want: Want) -> &'static str {
    match want {
        Want::Any | Want::Each | Want::Name => "a value",
        Want::Text => "text",
        Want::Number => "a number",
        Want::Numbers => "numbers",
        Want::Date => "a date",
        Want::List => "a list",
        Want::Long => "text or a list",
        Want::Page => "a page",
    }
}

/// How many properties can depend on each other in a row, as in Notion.
pub(crate) const DEEPEST: usize = 15;

type Compiled = Result<Arc<Program>, Problem>;

/// Reads the formulas and rollups of some databases. Each is read once.
pub(crate) struct Compiler<'a> {
    schemas: &'a HashMap<PageId, Arc<Schema>>,
    programs: HashMap<PropertyId, Compiled>,
    kinds: HashMap<PropertyId, Result<Kind, Problem>>,
    /// The properties that are being worked out. Meeting one of them again
    /// means that it depends on itself. Also how many properties the longest
    /// chain below it has so far.
    busy: Vec<(PropertyId, usize)>,
    chains: HashMap<PropertyId, usize>,
}

impl<'a> Compiler<'a> {
    pub(crate) fn new(schemas: &'a HashMap<PageId, Arc<Schema>>) -> Self {
        Self {
            schemas,
            programs: HashMap::new(),
            kinds: HashMap::new(),
            busy: Vec::new(),
            chains: HashMap::new(),
        }
    }

    pub(crate) fn into_programs(self) -> HashMap<PropertyId, Compiled> {
        self.programs
    }

    /// The kind of value that a property has in a formula.
    pub(crate) fn kind_of(
        &mut self,
        database: PageId,
        property: &Property,
    ) -> Result<Kind, Problem> {
        match &property.kind {
            PropertyKind::Title
            | PropertyKind::Text
            | PropertyKind::Select(_)
            | PropertyKind::Status(_)
            | PropertyKind::Url
            | PropertyKind::Email
            | PropertyKind::Phone
            | PropertyKind::UniqueId { .. }
            | PropertyKind::Place => return Ok(Kind::Text),
            PropertyKind::Number(_) => return Ok(Kind::Number),
            PropertyKind::MultiSelect(_) | PropertyKind::Files => {
                return Ok(Kind::list(Kind::Text));
            }
            PropertyKind::Date(_) | PropertyKind::CreatedTime(_) | PropertyKind::EditedTime(_) => {
                return Ok(Kind::Date);
            }
            PropertyKind::Checkbox => return Ok(Kind::Truth),
            PropertyKind::Relation(relation) => {
                let Some(target) = relation.database.filter(|id| self.schemas.contains_key(id))
                else {
                    return Err(Problem::NoDatabase);
                };
                return Ok(Kind::list(Kind::Page(target)));
            }
            PropertyKind::Button(_) => return Err(Problem::HasNoValue),
            PropertyKind::Rollup(_) | PropertyKind::Formula(_) => {}
        }
        if let Some(known) = self.kinds.get(&property.id) {
            let chain = self.chains.get(&property.id).copied().unwrap_or(0);
            if let Some((_, longest)) = self.busy.last_mut() {
                *longest = chain.max(*longest);
            }
            return known.clone();
        }
        if self.busy.iter().any(|(busy, _)| *busy == property.id) {
            return Err(Problem::Circular);
        }
        if self.busy.len() >= DEEPEST {
            return Err(Problem::TooDeep);
        }
        self.busy.push((property.id, 0));
        let kind = if let PropertyKind::Formula(formula) = &property.kind {
            let program = self.compile(&formula.source, database, &[]);
            let program = program.map(Arc::new).map_err(|mistake| {
                mistake
                    .problem
                    .unwrap_or(Problem::Mistake(mistake.message.into()))
            });
            let kind = program.as_ref().map(|program| program.kind.clone());
            let kind = kind.map_err(Clone::clone);
            self.programs.insert(property.id, program);
            kind
        } else {
            self.kind_of_rollup(database, property)
        };
        let chain = 1 + self.busy.pop().map_or(0, |(_, longest)| longest);
        let kind = if chain > DEEPEST {
            Err(Problem::TooDeep)
        } else {
            kind
        };
        if let Err(problem) = &kind {
            self.programs.insert(property.id, Err(problem.clone()));
        } else if property.kind.kind() == PropertyType::Rollup {
            self.programs.remove(&property.id);
        }
        // Being too deep can depend on where this started, so it isn't kept.
        if kind != Err(Problem::TooDeep) {
            if let Some((_, longest)) = self.busy.last_mut() {
                *longest = chain.max(*longest);
            }
            self.chains.insert(property.id, chain);
            self.kinds.insert(property.id, kind.clone());
        }
        kind
    }

    fn kind_of_rollup(&mut self, database: PageId, property: &Property) -> Result<Kind, Problem> {
        let PropertyKind::Rollup(rollup) = &property.kind else {
            return Ok(Kind::Any);
        };
        let (Some(relation), Some(target)) = (rollup.relation, rollup.property) else {
            return Err(Problem::NotSetUp);
        };
        let schemas = self.schemas;
        let schema = schemas.get(&database).ok_or(Problem::NoDatabase)?;
        let relation = schema.property(relation).ok_or(Problem::Deleted)?;
        let relation = relation.kind.relation().ok_or(Problem::Deleted)?;
        let other = relation.database.ok_or(Problem::NotSetUp)?;
        let schema = schemas.get(&other).ok_or(Problem::NoDatabase)?;
        let target = schema.property(target).ok_or(Problem::Deleted)?;
        if target.kind.kind() == PropertyType::Rollup {
            return Err(Problem::RollupOfRollup);
        }
        let kind = self.kind_of(other, target)?;
        Ok(match rollup.how {
            RollupHow::Original | RollupHow::Unique => match kind {
                Kind::List(item) => Kind::List(item),
                kind => Kind::list(kind),
            },
            RollupHow::Total(Total::Earliest | Total::Latest | Total::DateRange) => Kind::Date,
            RollupHow::Total(_) => Kind::Number,
        })
    }

    /// Reads a formula. `names` are values that it can use besides properties.
    pub(crate) fn compile(
        &mut self,
        source: &str,
        database: PageId,
        names: &[(Arc<str>, Kind)],
    ) -> Result<Program, Mistake> {
        let mut root = parse(source)?;
        let mut checker = Checker {
            compiler: self,
            database,
            names: names.to_vec(),
            props: Vec::new(),
        };
        let kind = checker.check(&mut root)?;
        let props = checker.props;
        Ok(Program { root, kind, props })
    }
}

struct Checker<'a, 'b> {
    compiler: &'a mut Compiler<'b>,
    database: PageId,
    names: Vec<(Arc<str>, Kind)>,
    props: Vec<(Range<usize>, PropertyId)>,
}

fn mistake<T>(node: &Node, message: impl Into<String>) -> Result<T, Mistake> {
    Err(Mistake::new(node.span.clone(), message))
}

impl Checker<'_, '_> {
    fn check(&mut self, node: &mut Node) -> Result<Kind, Mistake> {
        let span = node.span.clone();
        match &mut node.expr {
            Expr::Number(_) => Ok(Kind::Number),
            Expr::Text(_) => Ok(Kind::Text),
            Expr::Truth(_) => Ok(Kind::Truth),
            Expr::List(items) => {
                let mut kind = Kind::Any;
                for (index, item) in items.iter_mut().enumerate() {
                    let item = self.check(item)?;
                    kind = if index == 0 { item } else { kind.or(item) };
                }
                Ok(Kind::list(kind))
            }
            Expr::Name(name) => {
                let known = self.names.iter().rev().find(|(known, _)| known == name);
                match known {
                    Some((_, kind)) => Ok(kind.clone()),
                    None if Function::named(name).is_some() => {
                        Err(Mistake::new(span, format!("Add ( ) after “{name}”")))
                    }
                    None if matches!(&**name, "current" | "index") => Err(Mistake::new(
                        span,
                        format!("“{name}” only works inside functions such as map and filter"),
                    )),
                    None => Err(Mistake::new(
                        span,
                        format!("“{name}” is not known. For a property, write prop(\"{name}\")"),
                    )),
                }
            }
            Expr::Prop { of, name, at, id } => {
                let database = match of {
                    None => self.database,
                    Some(of) => match self.check(of)? {
                        Kind::Page(database) => database,
                        Kind::List(item) if matches!(*item, Kind::Page(_)) => {
                            return Err(Mistake::new(
                                span,
                                "This is a list of pages. Use .first() or .map(…) to look at one",
                            ));
                        }
                        other => {
                            return Err(Mistake::new(
                                span,
                                format!(
                                    "“{name}” needs a page before it, but this is {}",
                                    other.label()
                                ),
                            ));
                        }
                    },
                };
                let schemas = self.compiler.schemas;
                let schema = schemas.get(&database);
                let Some(property) = schema.and_then(|schema| schema.property_called(name)) else {
                    let message = if name.parse::<PropertyId>().is_ok() {
                        "This property was deleted".into()
                    } else {
                        format!("There is no property called “{name}”")
                    };
                    return Err(Mistake::new(at.clone(), message));
                };
                *id = Some(property.id);
                self.props.push((at.clone(), property.id));
                self.compiler
                    .kind_of(database, property)
                    .map_err(|problem| Mistake {
                        span,
                        message: match problem {
                            Problem::Circular => problem.to_string(),
                            _ => format!("“{}” has a problem: {problem}", property.name),
                        },
                        problem: Some(problem),
                    })
            }
            Expr::Not(value) => {
                self.check(value)?;
                Ok(Kind::Truth)
            }
            Expr::Negate(value) => {
                let kind = self.check(value)?;
                self.expect(value, &kind, Want::Number, "-")?;
                Ok(Kind::Number)
            }
            Expr::Pair(..) => self.check_pairs(node),
            Expr::Call(function, arguments) => {
                let function = *function;
                self.check_call(function, arguments, span)
            }
        }
    }

    fn expect(&self, node: &Node, kind: &Kind, want: Want, user: &str) -> Result<(), Mistake> {
        if kind.fits(want) {
            return Ok(());
        }
        let hint = match (want, kind) {
            (Want::Text | Want::Number | Want::Date | Want::Page, Kind::List(_)) => {
                ". Use .first() for one item"
            }
            (Want::Number, Kind::Text) => ". Use toNumber() to read it as a number",
            _ => "",
        };
        mistake(
            node,
            format!(
                "“{user}” needs {} here, but this is {}{hint}",
                wanted(want),
                kind.label()
            ),
        )
    }

    /// Goes through a long sum in a loop, as it may have hundreds of parts.
    fn check_pairs(&mut self, node: &mut Node) -> Result<Kind, Mistake> {
        let mut rest = Vec::new();
        let mut left = std::mem::replace(
            node,
            Node {
                expr: Expr::Truth(false),
                span: 0..0,
                height: 0,
            },
        );
        loop {
            match left.expr {
                Expr::Pair(first, pair, right) => {
                    rest.push((pair, right, left.span, left.height));
                    left = *first;
                }
                expr => {
                    left.expr = expr;
                    break;
                }
            }
        }
        let mut kind = self.check(&mut left)?;
        for (pair, mut right, span, height) in rest.into_iter().rev() {
            let other = self.check(&mut right)?;
            kind = match pair {
                Pair::Or | Pair::And | Pair::Equal | Pair::Unequal => Kind::Truth,
                Pair::Greater | Pair::Less | Pair::AtLeast | Pair::AtMost => {
                    let both = kind.clone().or(other.clone());
                    if both == Kind::Any && kind != Kind::Any && other != Kind::Any {
                        return mistake(
                            &right,
                            format!("{} can't be compared with {}", kind.label(), other.label()),
                        );
                    }
                    Kind::Truth
                }
                Pair::Add => self.sum(&left, &kind, &right, &other)?,
                Pair::Subtract | Pair::Multiply | Pair::Divide | Pair::Mod | Pair::Pow => {
                    let sign = match pair {
                        Pair::Subtract => "-",
                        Pair::Multiply => "*",
                        Pair::Divide => "/",
                        Pair::Mod => "%",
                        Pair::Pow
                        | Pair::Or
                        | Pair::And
                        | Pair::Equal
                        | Pair::Unequal
                        | Pair::Greater
                        | Pair::Less
                        | Pair::AtLeast
                        | Pair::AtMost
                        | Pair::Add => "^",
                    };
                    self.expect(&left, &kind, Want::Number, sign)?;
                    self.expect(&right, &other, Want::Number, sign)?;
                    Kind::Number
                }
            };
            left = Node {
                expr: Expr::Pair(Box::new(left), pair, right),
                span,
                height,
            };
        }
        *node = left;
        Ok(kind)
    }

    /// Two numbers are added, and anything is joined to a text.
    fn sum(&self, a: &Node, kind: &Kind, b: &Node, other: &Kind) -> Result<Kind, Mistake> {
        let is_text = |kind: &Kind| *kind == Kind::Text;
        if is_text(kind) || is_text(other) {
            self.expect(a, kind, Want::Text, "+")?;
            self.expect(b, other, Want::Text, "+")?;
            return Ok(Kind::Text);
        }
        if *kind == Kind::Any || *other == Kind::Any {
            return Ok(Kind::Any);
        }
        self.expect(a, kind, Want::Number, "+")?;
        self.expect(b, other, Want::Number, "+")?;
        Ok(Kind::Number)
    }

    fn check_call(
        &mut self,
        function: Function,
        arguments: &mut [Node],
        span: Range<usize>,
    ) -> Result<Kind, Mistake> {
        let name = function.name();
        let wants = function.wants();
        let least = match function.last() {
            Last::Once => wants.len(),
            Last::MayMiss => wants.len() - 1,
            Last::Many => match function {
                // At least one condition with its value.
                Function::Ifs => 2,
                Function::Unstyle => 1,
                Function::Lets => 3,
                _ => wants.len(),
            },
        };
        let is_too_many = function.last() != Last::Many && arguments.len() > wants.len();
        if arguments.len() < least || is_too_many {
            return Err(Mistake::new(
                span,
                format!("Write it like this: {}", function.signature()),
            ));
        }
        if matches!(function, Function::Let | Function::Lets) {
            return self.check_let(arguments, span);
        }
        let mut kinds: Vec<Kind> = Vec::with_capacity(arguments.len());
        for (index, argument) in arguments.iter_mut().enumerate() {
            let want = wants[index.min(wants.len() - 1)];
            let kind = if want == Want::Each {
                let item = match kinds.first() {
                    Some(Kind::List(item)) => (**item).clone(),
                    _ => Kind::Any,
                };
                self.names.push(("current".into(), item));
                self.names.push(("index".into(), Kind::Number));
                let kind = self.check(argument);
                self.names.truncate(self.names.len() - 2);
                kind?
            } else {
                self.check(argument)?
            };
            self.expect(argument, &kind, want, name)?;
            kinds.push(kind);
        }
        let first = || kinds.first().cloned().unwrap_or(Kind::Any);
        Ok(match function.gives() {
            Give::Text => Kind::Text,
            Give::Number => Kind::Number,
            Give::Truth => Kind::Truth,
            Give::Date => Kind::Date,
            Give::Texts => Kind::list(Kind::Text),
            Give::Same => first(),
            Give::Item => match first() {
                Kind::List(item) => *item,
                _ => Kind::Any,
            },
            Give::Special => match function {
                Function::If => kinds.into_iter().skip(1).fold(Kind::Any, mixed()),
                Function::Ifs => {
                    let count = kinds.len();
                    let is_value = |index: usize| index % 2 == 1 || index + 1 == count;
                    let values = kinds.into_iter().enumerate();
                    values
                        .filter(|(index, _)| is_value(*index))
                        .map(|(_, kind)| kind)
                        .fold(Kind::Any, mixed())
                }
                Function::Empty if arguments.is_empty() => Kind::Any,
                Function::Empty => Kind::Truth,
                Function::Add => {
                    let [a, b] = arguments else {
                        return Ok(Kind::Any);
                    };
                    self.sum(a, &kinds[0], b, &kinds[1])?
                }
                Function::Concat => kinds.into_iter().fold(Kind::Any, Kind::or),
                Function::Map => Kind::list(kinds.pop().unwrap_or(Kind::Any)),
                Function::Flat => match first() {
                    Kind::List(item) => match *item {
                        Kind::List(item) => Kind::List(item),
                        item => Kind::list(item),
                    },
                    _ => Kind::list(Kind::Any),
                },
                _ => Kind::Any,
            },
        })
    }

    fn check_let(&mut self, arguments: &mut [Node], span: Range<usize>) -> Result<Kind, Mistake> {
        let before = self.names.len();
        let Some((last, pairs)) = arguments
            .split_last_mut()
            .filter(|(_, pairs)| pairs.len() % 2 == 0)
        else {
            return Err(Mistake::new(
                span,
                "Every name needs a value, and a formula comes last",
            ));
        };
        for [name, value] in pairs.as_chunks_mut().0 {
            let Expr::Name(new) = &name.expr else {
                return mistake(name, "Write a new name here, without quotes");
            };
            let new = new.clone();
            let kind = self.check(value)?;
            self.names.push((new, kind));
        }
        let kind = self.check(last);
        self.names.truncate(before);
        kind
    }
}

/// Puts the kinds of several branches together. Values that differ are shown
/// as text.
fn mixed() -> impl FnMut(Kind, Kind) -> Kind {
    let mut is_mixed = false;
    move |kind, other| {
        let both = kind.clone().or(other.clone());
        is_mixed |= both == Kind::Any && kind != Kind::Any && other != Kind::Any;
        if is_mixed { Kind::Any } else { both }
    }
}

impl Schema {
    /// The property with a name, or with an ID as text.
    pub(crate) fn property_called(&self, name: &str) -> Option<&Property> {
        if let Ok(id) = name.parse()
            && let Some(property) = self.property(id)
        {
            return Some(property);
        }
        let exact = self.live().find(|property| *property.name == *name);
        exact.or_else(|| {
            let name = name.trim().to_lowercase();
            self.live()
                .find(|property| property.name.trim().to_lowercase() == name)
        })
    }
}
