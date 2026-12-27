//! Works out the value of a formula for one row.

use std::{cmp::Ordering, sync::Arc};

use jiff::{
    Timestamp, Unit,
    civil::{Date, DateTime, Time},
};
use tars_core::PageId;

use super::{
    Function, Problem, Program,
    parse::{Expr, Node, Pair},
};
use crate::{
    Currency, DateFormat, DateValue, Moment, NumberFormat, NumberStyle, Piece, World, parse_number,
    rich::plain,
};

/// No text or list gets longer than this.
const LONGEST: usize = 100_000;

/// A value while a formula is worked out.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Data {
    #[default]
    Empty,
    Text(Arc<[Piece]>),
    Number(f64),
    Truth(bool),
    Date(DateValue),
    Page(PageId),
    List(Arc<[Self]>),
}

impl From<&str> for Data {
    fn from(text: &str) -> Self {
        Self::text(text)
    }
}

impl Data {
    pub fn text(text: impl Into<Arc<str>>) -> Self {
        let text = text.into();
        let piece = Piece {
            text,
            ..Piece::default()
        };
        Self::Text([piece].into())
    }

    fn texts(texts: impl IntoIterator<Item = String>) -> Self {
        Self::List(texts.into_iter().map(Self::text).collect())
    }

    /// Whether there is nothing in it.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Empty => true,
            Self::Text(pieces) => pieces.iter().all(|piece| piece.text.is_empty()),
            Self::Number(number) => !number.is_finite(),
            Self::List(items) => items.is_empty(),
            Self::Truth(_) | Self::Date(_) | Self::Page(_) => false,
        }
    }

    pub(crate) fn is_true(&self) -> bool {
        match self {
            Self::Truth(truth) => *truth,
            Self::Number(number) => *number != 0. && !number.is_nan(),
            Self::Empty | Self::Text(_) | Self::Date(_) | Self::Page(_) | Self::List(_) => {
                !self.is_empty()
            }
        }
    }

    fn items(&self) -> &[Self] {
        match self {
            Self::List(items) => items,
            Self::Empty => &[],
            Self::Text(_) | Self::Number(_) | Self::Truth(_) | Self::Date(_) | Self::Page(_) => {
                std::slice::from_ref(self)
            }
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Truth(truth) => Some(f64::from(u8::from(*truth))),
            Self::Empty | Self::Text(_) | Self::Date(_) | Self::Page(_) | Self::List(_) => None,
        }
    }

    const fn date(&self) -> Option<DateValue> {
        if let Self::Date(date) = self {
            Some(*date)
        } else {
            None
        }
    }

    fn compare(&self, other: &Self, world: &World) -> Ordering {
        match (self, other) {
            (Self::Date(a), Self::Date(b)) => a.start.at().cmp(&b.start.at()),
            (Self::Empty, Self::Empty) => Ordering::Equal,
            // Nothing comes last.
            (Self::Empty, _) => Ordering::Greater,
            (_, Self::Empty) => Ordering::Less,
            (a, b) => match (a.number(), b.number()) {
                (Some(a), Some(b)) => a.total_cmp(&b),
                _ => {
                    let text = |data: &Self| world.describe(data).to_lowercase();
                    text(a).cmp(&text(b))
                }
            },
        }
    }

    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Text(a), Self::Text(b)) => plain(a) == plain(b),
            (Self::Text(text), Self::Empty) | (Self::Empty, Self::Text(text)) => {
                plain(text).is_empty()
            }
            (Self::Number(a), Self::Number(b)) => (a - b).abs() <= 1e-12 * a.abs().max(b.abs()),
            (Self::List(a), Self::List(b)) => {
                a.len() == b.len() && a.iter().zip(&**b).all(|(a, b)| a.is_same(b))
            }
            (a, b) => a == b,
        }
    }
}

type Answer = Result<Data, Problem>;

pub(crate) struct Evaluator<'a> {
    world: &'a World,
    /// The page that the formula is about.
    page: Option<PageId>,
    names: Vec<(Arc<str>, Data)>,
}

fn unique(items: &[Data]) -> Vec<Data> {
    let mut found: Vec<Data> = Vec::new();
    for item in items {
        if !found.iter().any(|other| other.is_same(item)) {
            found.push(item.clone());
        }
    }
    found
}

fn time_unit(name: &str) -> Option<(Unit, i64)> {
    Some(match name.trim().to_lowercase().trim_end_matches('s') {
        "year" => (Unit::Year, 1),
        "quarter" => (Unit::Month, 3),
        "month" => (Unit::Month, 1),
        "week" => (Unit::Week, 1),
        "day" => (Unit::Day, 1),
        "hour" => (Unit::Hour, 1),
        "minute" => (Unit::Minute, 1),
        _ => return None,
    })
}

fn moved(moment: Moment, count: f64, unit: &str) -> Option<Moment> {
    let (unit, times) = time_unit(unit)?;
    if count.abs() > 1e9 {
        return None;
    }
    let count = (count as i64).checked_mul(times)?;
    let span = match unit {
        Unit::Year => jiff::Span::new().try_years(count),
        Unit::Month => jiff::Span::new().try_months(count),
        Unit::Week => jiff::Span::new().try_weeks(count),
        Unit::Day => jiff::Span::new().try_days(count),
        Unit::Hour => jiff::Span::new().try_hours(count),
        _ => jiff::Span::new().try_minutes(count),
    }
    .ok()?;
    let has_time = moment.time.is_some() || matches!(unit, Unit::Hour | Unit::Minute);
    let moved = moment.at().checked_add(span).ok()?;
    Some(Moment {
        date: moved.date(),
        time: has_time.then(|| moved.time()),
    })
}

/// Reads a date as computers write it.
fn iso_date(text: &str, zone: &jiff::tz::TimeZone) -> Option<Moment> {
    let text = text.trim();
    if let Ok(time) = text.parse::<Timestamp>() {
        return Some(DateValue::of_time(time, zone).start);
    }
    if text.len() <= 10 {
        return text.parse::<Date>().ok().map(Moment::from);
    }
    let time: DateTime = text.trim_end_matches('Z').parse().ok()?;
    Some(Moment {
        date: time.date(),
        time: Some(time.time()),
    })
}

/// Writes a date in a pattern such as "D MMMM YYYY".
fn format_date(moment: Moment, pattern: &str) -> String {
    let date = moment.date;
    let time = moment.time.unwrap_or(Time::midnight());
    let half = |hour: i8| if hour % 12 == 0 { 12 } else { hour % 12 };
    let week = || date.iso_week_date().week();
    let mut text = String::new();
    let mut rest = pattern;
    while let Some(first) = rest.chars().next() {
        if first == '['
            && let Some(end) = rest.find(']')
        {
            text.push_str(&rest[1..end]);
            rest = &rest[end + 1..];
            continue;
        }
        let count = rest.chars().take_while(|char| *char == first).count();
        let part = match (first, count) {
            ('Y' | 'y', 2) => format!("{:02}", date.year().rem_euclid(100)),
            ('Y' | 'y', _) => date.year().to_string(),
            ('Q', _) => ((date.month() - 1) / 3 + 1).to_string(),
            ('M' | 'L', 1) => date.month().to_string(),
            ('M' | 'L', 2) => format!("{:02}", date.month()),
            ('M' | 'L', 3) => date.strftime("%b").to_string(),
            ('M' | 'L', _) => date.strftime("%B").to_string(),
            ('D', 1) if rest[1..].starts_with('o') => {
                rest = &rest[1..];
                let day = date.day();
                let ending = match (day % 10, day) {
                    (_, 11..=13) => "th",
                    (1, _) => "st",
                    (2, _) => "nd",
                    (3, _) => "rd",
                    _ => "th",
                };
                format!("{day}{ending}")
            }
            ('D', 1) => date.day().to_string(),
            ('D', 2) => format!("{:02}", date.day()),
            ('D', _) => date.day_of_year().to_string(),
            ('d', 1 | 2) => date.weekday().to_sunday_zero_offset().to_string(),
            ('d', 3) | ('E', 1..=3) => date.strftime("%a").to_string(),
            ('d' | 'E', _) => date.strftime("%A").to_string(),
            ('W' | 'w', 1) => week().to_string(),
            ('W' | 'w', _) => format!("{:02}", week()),
            ('H', 1) => time.hour().to_string(),
            ('H', _) => format!("{:02}", time.hour()),
            ('h', 1) => half(time.hour()).to_string(),
            ('h', _) => format!("{:02}", half(time.hour())),
            ('m', 1) => time.minute().to_string(),
            ('m', _) => format!("{:02}", time.minute()),
            ('s', 1) => time.second().to_string(),
            ('s', _) => format!("{:02}", time.second()),
            ('A', _) => if time.hour() < 12 { "AM" } else { "PM" }.into(),
            ('a', _) => if time.hour() < 12 { "am" } else { "pm" }.into(),
            _ => rest.chars().take(count).collect(),
        };
        text.push_str(&part);
        rest = &rest[count * first.len_utf8()..];
    }
    text
}

/// A number in the style that `formatNumber` was asked for.
fn format_number(number: f64, style: &str, decimals: Option<f64>) -> Option<String> {
    let style = match style.trim().to_lowercase().as_str() {
        "" | "number" | "plain" => NumberStyle::Plain,
        "commas" | "comma" | "number_with_commas" => NumberStyle::Commas,
        "percent" | "%" => NumberStyle::Percent,
        other => NumberStyle::Currency(Currency::named(other)?),
    };
    let format = NumberFormat {
        style,
        decimals: decimals.map(|decimals| decimals.clamp(0., 10.) as u8),
        ..NumberFormat::default()
    };
    Some(format.text(number))
}

impl<'a> Evaluator<'a> {
    pub(crate) const fn new(
        world: &'a World,
        page: Option<PageId>,
        names: Vec<(Arc<str>, Data)>,
    ) -> Self {
        Self { world, page, names }
    }

    pub(crate) fn run(&mut self, program: &Program) -> Answer {
        self.eval(&program.root)
    }

    fn eval(&mut self, node: &Node) -> Answer {
        self.world.spend(1)?;
        match &node.expr {
            Expr::Number(number) => Ok(Data::Number(*number)),
            Expr::Text(text) => Ok(Data::text(text.clone())),
            Expr::Truth(truth) => Ok(Data::Truth(*truth)),
            Expr::List(items) => {
                let items = items.iter().map(|item| self.eval(item));
                Ok(Data::List(items.collect::<Result<_, _>>()?))
            }
            Expr::Name(name) => {
                let known = self.names.iter().rev().find(|(known, _)| known == name);
                Ok(known.map(|(_, data)| data.clone()).unwrap_or_default())
            }
            Expr::Prop { of, id, .. } => {
                let page = match of {
                    None => self.page,
                    Some(of) => match self.eval(of)? {
                        Data::Page(page) => Some(page),
                        _ => None,
                    },
                };
                match (page, id) {
                    (Some(page), Some(id)) => self.world.data(page, *id),
                    _ => Ok(Data::Empty),
                }
            }
            Expr::Not(value) => Ok(Data::Truth(!self.eval(value)?.is_true())),
            Expr::Negate(value) => {
                let number = self.eval(value)?.number();
                Ok(number.map_or(Data::Empty, |number| Data::Number(-number)))
            }
            Expr::Pair(..) => self.pairs(node),
            Expr::Call(function, arguments) => self.call(*function, arguments),
        }
    }

    /// Goes through a long sum in a loop, as it may have hundreds of parts.
    fn pairs(&mut self, node: &Node) -> Answer {
        let mut rest = Vec::new();
        let mut left = node;
        while let Expr::Pair(first, pair, right) = &left.expr {
            rest.push((*pair, right));
            left = first;
        }
        let mut answer = self.eval(left)?;
        for (pair, right) in rest.into_iter().rev() {
            answer = match pair {
                Pair::Or => Data::Truth(answer.is_true() || self.eval(right)?.is_true()),
                Pair::And => Data::Truth(answer.is_true() && self.eval(right)?.is_true()),
                Pair::Equal
                | Pair::Unequal
                | Pair::Greater
                | Pair::Less
                | Pair::AtLeast
                | Pair::AtMost
                | Pair::Add
                | Pair::Subtract
                | Pair::Multiply
                | Pair::Divide
                | Pair::Mod
                | Pair::Pow => {
                    let other = self.eval(right)?;
                    self.pair(&answer, pair, &other)?
                }
            };
        }
        Ok(answer)
    }

    fn pair(&self, a: &Data, pair: Pair, b: &Data) -> Answer {
        let order = |fits: fn(Ordering) -> bool| {
            // Nothing is neither more nor less than anything.
            let is_known = !a.is_empty() && !b.is_empty();
            Ok(Data::Truth(is_known && fits(a.compare(b, self.world))))
        };
        let numbers = |work_out: fn(f64, f64) -> f64| {
            let (a, b) = (a.number(), b.number());
            if a.is_none() && b.is_none() {
                return Ok(Data::Empty);
            }
            let number = work_out(a.unwrap_or(0.), b.unwrap_or(0.));
            Ok(finite(number))
        };
        match pair {
            Pair::Or => Ok(Data::Truth(a.is_true() || b.is_true())),
            Pair::And => Ok(Data::Truth(a.is_true() && b.is_true())),
            Pair::Equal => Ok(Data::Truth(a.is_same(b))),
            Pair::Unequal => Ok(Data::Truth(!a.is_same(b))),
            Pair::Greater => order(Ordering::is_gt),
            Pair::Less => order(Ordering::is_lt),
            Pair::AtLeast => order(Ordering::is_ge),
            Pair::AtMost => order(Ordering::is_le),
            Pair::Add => {
                let is_number =
                    |data: &Data| matches!(data, Data::Empty | Data::Number(_) | Data::Truth(_));
                if is_number(a) && is_number(b) {
                    return numbers(|a, b| a + b);
                }
                let pieces = [a, b].into_iter().flat_map(|data| self.pieces(data));
                self.text(pieces.collect())
            }
            Pair::Subtract => numbers(|a, b| a - b),
            Pair::Multiply => numbers(|a, b| a * b),
            Pair::Divide => numbers(|a, b| a / b),
            Pair::Mod => numbers(|a, b| a % b),
            Pair::Pow => numbers(f64::powf),
        }
    }

    fn pieces(&self, data: &Data) -> Vec<Piece> {
        match data {
            Data::Text(pieces) => pieces.to_vec(),
            Data::Empty
            | Data::Number(_)
            | Data::Truth(_)
            | Data::Date(_)
            | Data::Page(_)
            | Data::List(_) => vec![Piece {
                text: self.world.text_of(data).into(),
                ..Piece::default()
            }],
        }
    }

    /// Text that is not too long.
    fn text(&self, pieces: Vec<Piece>) -> Answer {
        let length: usize = pieces.iter().map(|piece| piece.text.len()).sum();
        self.limit(length)?;
        Ok(Data::Text(pieces.into()))
    }

    fn limit(&self, length: usize) -> Result<(), Problem> {
        if length > LONGEST {
            return Err(Problem::TooLong);
        }
        self.world.spend(length / 16)
    }

    fn list(&self, items: Vec<Data>) -> Answer {
        self.limit(items.len().saturating_mul(16))?;
        Ok(Data::List(items.into()))
    }

    /// Functions that don't need all their arguments, or work with each item.
    fn call(&mut self, function: Function, arguments: &[Node]) -> Answer {
        match function {
            Function::If | Function::Ifs => {
                let mut rest = arguments;
                while let [condition, value, others @ ..] = rest {
                    if self.eval(condition)?.is_true() {
                        return self.eval(value);
                    }
                    rest = others;
                }
                rest.first().map_or(Ok(Data::Empty), |last| self.eval(last))
            }
            Function::And => {
                for argument in arguments {
                    if !self.eval(argument)?.is_true() {
                        return Ok(Data::Truth(false));
                    }
                }
                Ok(Data::Truth(true))
            }
            Function::Or => {
                for argument in arguments {
                    if self.eval(argument)?.is_true() {
                        return Ok(Data::Truth(true));
                    }
                }
                Ok(Data::Truth(false))
            }
            Function::Let | Function::Lets => {
                let before = self.names.len();
                let answer = self.with_names(arguments);
                self.names.truncate(before);
                answer
            }
            Function::Map
            | Function::Filter
            | Function::Find
            | Function::FindIndex
            | Function::Some
            | Function::Every => {
                let [list, each] = arguments else {
                    return Ok(Data::Empty);
                };
                let list = self.eval(list)?;
                self.each(function, list.items(), each)
            }
            Function::Sort => {
                let [list, by @ ..] = arguments else {
                    return Ok(Data::Empty);
                };
                let list = self.eval(list)?;
                let mut keyed = Vec::with_capacity(list.items().len());
                for (index, item) in list.items().iter().enumerate() {
                    let key = match by.first() {
                        Some(by) => self.for_item(item, index, by)?,
                        None => item.clone(),
                    };
                    keyed.push((key, item.clone()));
                }
                let world = self.world;
                keyed.sort_by(|(a, _), (b, _)| a.compare(b, world));
                self.list(keyed.into_iter().map(|(_, item)| item).collect())
            }
            function => {
                let mut values = Vec::with_capacity(arguments.len());
                for argument in arguments {
                    values.push(self.eval(argument)?);
                }
                self.simple(function, &values)
            }
        }
    }

    fn with_names(&mut self, arguments: &[Node]) -> Answer {
        let Some((last, pairs)) = arguments.split_last() else {
            return Ok(Data::Empty);
        };
        for [name, value] in pairs.as_chunks().0 {
            if let Expr::Name(name) = &name.expr {
                let value = self.eval(value)?;
                self.names.push((name.clone(), value));
            }
        }
        self.eval(last)
    }

    fn for_item(&mut self, item: &Data, index: usize, each: &Node) -> Answer {
        self.names.push(("current".into(), item.clone()));
        self.names
            .push(("index".into(), Data::Number(index as f64)));
        let answer = self.eval(each);
        self.names.truncate(self.names.len() - 2);
        answer
    }

    fn each(&mut self, function: Function, items: &[Data], each: &Node) -> Answer {
        let mut kept = Vec::new();
        for (index, item) in items.iter().enumerate() {
            let answer = self.for_item(item, index, each)?;
            match function {
                Function::Map => kept.push(answer),
                Function::Filter if answer.is_true() => kept.push(item.clone()),
                Function::Find if answer.is_true() => return Ok(item.clone()),
                Function::FindIndex if answer.is_true() => return Ok(Data::Number(index as f64)),
                Function::Some if answer.is_true() => return Ok(Data::Truth(true)),
                Function::Every if !answer.is_true() => return Ok(Data::Truth(false)),
                _ => {}
            }
        }
        match function {
            Function::Find => Ok(Data::Empty),
            Function::FindIndex => Ok(Data::Number(-1.)),
            Function::Some => Ok(Data::Truth(false)),
            Function::Every => Ok(Data::Truth(true)),
            _ => self.list(kept),
        }
    }

    /// Functions of values that are already known.
    fn simple(&self, function: Function, values: &[Data]) -> Answer {
        let value = |index: usize| values.get(index).unwrap_or(&Data::Empty);
        let first = value(0);
        let text = |index: usize| self.world.text_of(value(index));
        let number = |work_out: fn(f64) -> f64| {
            Ok(first
                .number()
                .map_or(Data::Empty, |one| finite(work_out(one))))
        };
        let time = |part: fn(DateTime) -> f64| {
            let date = first.date();
            Ok(date.map_or(Data::Empty, |date| Data::Number(part(date.start.at()))))
        };
        let place = |index: usize| value(index).number().map(|place| place.max(0.) as usize);
        match function {
            Function::Not => Ok(Data::Truth(!first.is_true())),
            Function::Empty if values.is_empty() => Ok(Data::Empty),
            Function::Empty => Ok(Data::Truth(!first.is_true())),
            Function::Equal => self.pair(first, Pair::Equal, value(1)),
            Function::Unequal => self.pair(first, Pair::Unequal, value(1)),
            Function::Add => self.pair(first, Pair::Add, value(1)),
            Function::Subtract => self.pair(first, Pair::Subtract, value(1)),
            Function::Multiply => self.pair(first, Pair::Multiply, value(1)),
            Function::Divide => self.pair(first, Pair::Divide, value(1)),
            Function::Mod => self.pair(first, Pair::Mod, value(1)),
            Function::Pow => self.pair(first, Pair::Pow, value(1)),

            Function::Length => Ok(Data::Number(match first {
                Data::List(items) => items.len(),
                _ => text(0).chars().count(),
            } as f64)),
            Function::Substring => {
                let start = place(1).unwrap_or(0);
                let end = place(2).unwrap_or(usize::MAX);
                let part = text(0)
                    .chars()
                    .skip(start)
                    .take(end.saturating_sub(start))
                    .collect();
                self.plain(part)
            }
            Function::Contains => Ok(Data::Truth(text(0).contains(&text(1)))),
            Function::Test => Ok(Data::Truth(
                self.world.pattern(&text(1))?.is_match(&text(0)),
            )),
            Function::Match => {
                let text = text(0);
                self.world.spend(text.len() / 16)?;
                let pattern = self.world.pattern(&self.world.text_of(value(1)))?;
                let found = pattern
                    .find_iter(&text)
                    .map(|found| found.as_str().to_owned());
                Ok(Data::texts(found))
            }
            Function::Replace | Function::ReplaceAll => {
                let count = usize::from(function == Function::Replace);
                let whole = text(0);
                self.world.spend(whole.len() / 16)?;
                let pattern = self.world.pattern(&text(1))?;
                self.plain(
                    pattern
                        .replacen(&whole, count, text(2).as_str())
                        .into_owned(),
                )
            }
            Function::Lower => self.changed(first, |text| text.to_lowercase()),
            Function::Upper => self.changed(first, |text| text.to_uppercase()),
            Function::Repeat => {
                let count = place(1).unwrap_or(0);
                let text = text(0);
                self.limit(text.len().saturating_mul(count))?;
                self.plain(text.repeat(count))
            }
            Function::Trim => self.plain(text(0).trim().to_owned()),
            Function::Link => {
                let url: Arc<str> = text(1).into();
                let mut pieces = self.pieces(first);
                if tars_core::is_safe_link(&url) {
                    for piece in &mut pieces {
                        piece.look.link = Some(url.clone());
                    }
                }
                self.text(pieces)
            }
            Function::Style | Function::Unstyle => {
                let on = function == Function::Style;
                let mut pieces = self.pieces(first);
                for piece in &mut pieces {
                    if !on && values.len() == 1 {
                        piece.look = crate::Look::default();
                    }
                    for style in &values[1..] {
                        let style = self.world.text_of(style);
                        if !piece.look.set(&style, on) {
                            let message = format!("There is no style called “{style}”");
                            return Err(Problem::Mistake(message.into()));
                        }
                    }
                }
                self.text(pieces)
            }
            Function::Format => self.plain(text(0)),
            Function::Split => {
                let separator = text(1);
                let text = text(0);
                self.limit(text.len())?;
                if separator.is_empty() {
                    return Ok(Data::texts(text.chars().map(String::from)));
                }
                Ok(Data::texts(text.split(&separator).map(str::to_owned)))
            }

            Function::Min | Function::Max | Function::Sum | Function::Median | Function::Mean => {
                Ok(many_numbers(function, values))
            }
            Function::Abs => number(f64::abs),
            Function::Round => {
                let Some(one) = first.number() else {
                    return Ok(Data::Empty);
                };
                let decimals = value(1).number().unwrap_or(0.).clamp(-15., 15.) as i32;
                // Going through text keeps 1.005 from being rounded down.
                let rounded = if decimals >= 0 {
                    let scale = 10_f64.powi(decimals);
                    let scaled = one * scale;
                    let near = (scaled.abs() + 1e-9 * scaled.abs().max(1e-3)).floor();
                    let up = scaled.abs() - scaled.abs().floor() >= 0.5 - 1e-9;
                    let whole = if up {
                        scaled.abs().floor() + 1.
                    } else {
                        near.min(scaled.abs().floor())
                    };
                    whole.copysign(scaled) / scale
                } else {
                    let scale = 10_f64.powi(-decimals);
                    (one / scale).round() * scale
                };
                Ok(finite(rounded))
            }
            Function::Ceil => number(f64::ceil),
            Function::Floor => number(f64::floor),
            Function::Sqrt => number(f64::sqrt),
            Function::Cbrt => number(f64::cbrt),
            Function::Exp => number(f64::exp),
            Function::Ln => number(f64::ln),
            Function::Log10 => number(f64::log10),
            Function::Log2 => number(f64::log2),
            Function::Sign => number(|one| if one == 0. { 0. } else { one.signum() }),
            Function::Pi => Ok(Data::Number(std::f64::consts::PI)),
            Function::E => Ok(Data::Number(std::f64::consts::E)),
            Function::ToNumber => Ok(match first {
                Data::Text(_) => parse_number(&text(0)).map_or(Data::Empty, Data::Number),
                Data::Date(date) => self.world.milliseconds(date.start),
                Data::Empty | Data::Number(_) | Data::Truth(_) => {
                    first.number().map_or(Data::Empty, Data::Number)
                }
                Data::Page(_) | Data::List(_) => Data::Empty,
            }),
            Function::FormatNumber => {
                let Some(one) = first.number() else {
                    return Ok(Data::Empty);
                };
                let style = text(1);
                match format_number(one, &style, value(2).number()) {
                    Some(text) => self.plain(text),
                    None => {
                        let message = format!("There is no number format called “{style}”");
                        Err(Problem::Mistake(message.into()))
                    }
                }
            }

            Function::Now => Ok(Data::Date(DateValue::on(self.world.now()))),
            Function::Today => Ok(Data::Date(DateValue::on(self.world.clock().today.into()))),
            Function::Timestamp => Ok(first
                .date()
                .map_or(Data::Empty, |date| self.world.milliseconds(date.start))),
            Function::FromTimestamp => {
                let time = first
                    .number()
                    .and_then(|number| Timestamp::from_millisecond(number as i64).ok());
                Ok(time.map_or(Data::Empty, |time| Data::Date(self.world.moment(time))))
            }
            Function::ParseDate => {
                let date = iso_date(&text(0), &self.world.clock().zone);
                Ok(date.map_or(Data::Empty, |date| Data::Date(DateValue::on(date))))
            }
            Function::FormatDate => match first.date() {
                Some(date) => self.plain(format_date(date.start, &text(1))),
                None => Ok(Data::Empty),
            },
            Function::Minute => time(|time| f64::from(time.minute())),
            Function::Hour => time(|time| f64::from(time.hour())),
            Function::Day => time(|time| f64::from(time.weekday().to_monday_one_offset())),
            Function::DayOfMonth => time(|time| f64::from(time.day())),
            Function::Week => time(|time| f64::from(time.date().iso_week_date().week())),
            Function::Month => time(|time| f64::from(time.month())),
            Function::Year => time(|time| f64::from(time.year())),
            Function::DateAdd | Function::DateSubtract => {
                let (Some(date), Some(count)) = (first.date(), value(1).number()) else {
                    return Ok(Data::Empty);
                };
                let sign = if function == Function::DateAdd {
                    1.
                } else {
                    -1.
                };
                let unit = text(2);
                known_unit(&unit)?;
                let to = |moment| moved(moment, count * sign, &unit);
                let Some(start) = to(date.start) else {
                    return Ok(Data::Empty);
                };
                let end = date.end.and_then(to);
                Ok(Data::Date(DateValue {
                    end,
                    ..DateValue::on(start)
                }))
            }
            Function::DateBetween => {
                let unit = text(2);
                let (unit, times) = known_unit(&unit)?;
                let (Some(a), Some(b)) = (first.date(), value(1).date()) else {
                    return Ok(Data::Empty);
                };
                let count = b.start.at().until((unit, a.start.at())).ok().map(|span| {
                    let count = match unit {
                        Unit::Year => i64::from(span.get_years()),
                        Unit::Month => i64::from(span.get_months()),
                        Unit::Week => i64::from(span.get_weeks()),
                        Unit::Day => i64::from(span.get_days()),
                        Unit::Hour => i64::from(span.get_hours()),
                        _ => span.get_minutes(),
                    };
                    (count / times) as f64
                });
                Ok(count.map_or(Data::Empty, Data::Number))
            }
            Function::DateRange => Ok(match (first.date(), value(1).date()) {
                (Some(start), Some(end)) => {
                    let range = DateValue {
                        start: start.start,
                        end: Some(end.last()),
                        remind: None,
                    };
                    Data::Date(range.in_order())
                }
                (Some(date), None) | (None, Some(date)) => Data::Date(date),
                (None, None) => Data::Empty,
            }),
            Function::DateStart => Ok(first
                .date()
                .map_or(Data::Empty, |date| Data::Date(DateValue::on(date.start)))),
            Function::DateEnd => Ok(first
                .date()
                .map_or(Data::Empty, |date| Data::Date(DateValue::on(date.last())))),

            Function::At => {
                let item = place(1).and_then(|place| first.items().get(place));
                Ok(item.cloned().unwrap_or_default())
            }
            Function::First => Ok(first.items().first().cloned().unwrap_or_default()),
            Function::Last => Ok(first.items().last().cloned().unwrap_or_default()),
            Function::Slice => {
                let start = place(1).unwrap_or(0);
                let end = place(2).unwrap_or(usize::MAX);
                let items = first.items().iter().skip(start);
                self.list(items.take(end.saturating_sub(start)).cloned().collect())
            }
            Function::Concat => self.list(values.iter().flat_map(Data::items).cloned().collect()),
            Function::Reverse => self.list(first.items().iter().rev().cloned().collect()),
            Function::Join => {
                let separator = Piece {
                    text: text(1).into(),
                    ..Piece::default()
                };
                let mut pieces = Vec::new();
                for (index, item) in first.items().iter().enumerate() {
                    if index > 0 {
                        pieces.push(separator.clone());
                    }
                    pieces.extend(self.pieces(item));
                }
                self.text(pieces)
            }
            Function::Unique => {
                // Each item is compared with every other.
                let count = first.items().len();
                self.world.spend(count.saturating_mul(count) / 64)?;
                self.list(unique(first.items()))
            }
            Function::Includes => {
                let wanted = value(1);
                let is_there = first.items().iter().any(|item| item.is_same(wanted));
                Ok(Data::Truth(is_there))
            }
            Function::Flat => {
                let mut items = Vec::new();
                for item in first.items() {
                    match item {
                        Data::List(inside) => items.extend(inside.iter().cloned()),
                        item => items.push(item.clone()),
                    }
                }
                self.list(items)
            }
            Function::Id => {
                let page = match first {
                    Data::Page(page) => Some(*page),
                    _ if values.is_empty() => self.page,
                    _ => None,
                };
                Ok(page.map_or(Data::Empty, |page| Data::text(page.to_string())))
            }
            // These don't need all their arguments, so `call` has them.
            Function::If
            | Function::Ifs
            | Function::And
            | Function::Or
            | Function::Let
            | Function::Lets
            | Function::Map
            | Function::Filter
            | Function::Find
            | Function::FindIndex
            | Function::Some
            | Function::Every
            | Function::Sort => Ok(Data::Empty),
        }
    }

    fn plain(&self, text: String) -> Answer {
        self.limit(text.len())?;
        Ok(Data::text(text))
    }

    /// Changes the letters and keeps the look.
    fn changed(&self, data: &Data, change: fn(&str) -> String) -> Answer {
        let mut pieces = self.pieces(data);
        for piece in &mut pieces {
            piece.text = change(&piece.text).into();
        }
        self.text(pieces)
    }
}

fn known_unit(name: &str) -> Result<(Unit, i64), Problem> {
    time_unit(name).ok_or_else(|| {
        let message = format!("“{name}” is not a unit of time. Use days, weeks, months or years");
        Problem::Mistake(message.into())
    })
}

/// Dividing by zero and the like give nothing.
const fn finite(number: f64) -> Data {
    if number.is_finite() {
        Data::Number(number)
    } else {
        Data::Empty
    }
}

fn many_numbers(function: Function, values: &[Data]) -> Data {
    let mut numbers: Vec<f64> = values
        .iter()
        .flat_map(Data::items)
        .filter_map(Data::number)
        .collect();
    if numbers.is_empty() {
        return if function == Function::Sum {
            Data::Number(0.)
        } else {
            Data::Empty
        };
    }
    numbers.sort_unstable_by(f64::total_cmp);
    let sum: f64 = numbers.iter().sum();
    let count = numbers.len();
    finite(match function {
        Function::Min => numbers[0],
        Function::Max => numbers[count - 1],
        Function::Median => f64::midpoint(numbers[(count - 1) / 2], numbers[count / 2]),
        Function::Mean => sum / count as f64,
        _ => sum,
    })
}

/// How a date is written in a formula's text.
pub(crate) const DATES: DateFormat = DateFormat::Full;
