//! Turns the text of a formula into a tree.

use std::{ops::Range, sync::Arc};

use tars_core::PropertyId;

use super::{Function, Mistake};

/// A longer formula is not read, so that it can't take forever.
const LONGEST: usize = 20_000;
/// How many formulas can be inside each other.
const DEEPEST: usize = 48;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Node {
    pub expr: Expr,
    pub span: Range<usize>,
    /// How many are inside each other.
    pub height: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Expr {
    Number(f64),
    Text(Arc<str>),
    Truth(bool),
    List(Vec<Node>),
    /// A name from `let`, or `current` or `index`.
    Name(Arc<str>),
    /// A property of this row, or of another page.
    Prop {
        of: Option<Box<Node>>,
        name: Arc<str>,
        /// Where the name is in the text, with its quotes if it has them.
        at: Range<usize>,
        /// Found when the formula is checked.
        id: Option<PropertyId>,
    },
    Not(Box<Node>),
    Negate(Box<Node>),
    Pair(Box<Node>, Pair, Box<Node>),
    Call(Function, Vec<Node>),
}

/// An operator between two values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Pair {
    Or,
    And,
    Equal,
    Unequal,
    Greater,
    Less,
    AtLeast,
    AtMost,
    Add,
    Subtract,
    Multiply,
    Divide,
    Mod,
    Pow,
}

impl Pair {
    /// A higher one is worked out first.
    const fn strength(self) -> u8 {
        match self {
            Self::Or => 1,
            Self::And => 2,
            Self::Equal | Self::Unequal => 3,
            Self::Greater | Self::Less | Self::AtLeast | Self::AtMost => 4,
            Self::Add | Self::Subtract => 5,
            Self::Multiply | Self::Divide | Self::Mod => 6,
            Self::Pow => 8,
        }
    }
}

/// Stronger than multiplying, but -2 ^ 2 is -4.
const SIGN: u8 = 7;

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Number(f64),
    Text(Arc<str>),
    Name(Arc<str>),
    Pair(Pair),
    Not,
    Open,
    Close,
    OpenList,
    CloseList,
    Comma,
    Dot,
    Question,
    Colon,
    End,
}

fn mistake<T>(span: Range<usize>, message: impl Into<String>) -> Result<T, Mistake> {
    Err(Mistake::new(span, message))
}

fn tokens(source: &str) -> Result<Vec<(Token, Range<usize>)>, Mistake> {
    let mut tokens = Vec::new();
    let mut at = 0;
    while let Some(first) = source[at..].chars().next() {
        let rest = &source[at..];
        let start = at;
        if first.is_whitespace() {
            at += first.len_utf8();
            continue;
        }
        if rest.starts_with("/*") {
            let Some(end) = rest.find("*/") else {
                return mistake(start..source.len(), "This comment has no end. Add */");
            };
            at += end + 2;
            continue;
        }
        if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        let token = if first.is_ascii_digit()
            || (first == '.' && rest[1..].starts_with(|next: char| next.is_ascii_digit()))
        {
            let mut end = rest
                .find(|char: char| !char.is_ascii_digit())
                .unwrap_or(rest.len());
            if let Some(decimals) = rest[end..].strip_prefix('.')
                && decimals.starts_with(|next: char| next.is_ascii_digit())
            {
                let count = decimals.find(|char: char| !char.is_ascii_digit());
                end += 1 + count.unwrap_or(decimals.len());
            }
            at += end;
            let Ok(number) = rest[..end].parse() else {
                return mistake(start..at, "This is not a number");
            };
            Token::Number(number)
        } else if matches!(first, '"' | '“' | '”') {
            let mut text = String::new();
            let mut chars = rest.char_indices().skip(1);
            loop {
                let Some((offset, char)) = chars.next() else {
                    return mistake(start..source.len(), "This text has no end. Add \"");
                };
                match char {
                    '"' | '“' | '”' => {
                        at += offset + char.len_utf8();
                        break;
                    }
                    '\\' => match chars.next() {
                        Some((_, 'n')) => text.push('\n'),
                        Some((_, 't')) => text.push('\t'),
                        Some((_, escaped @ ('"' | '\\'))) => text.push(escaped),
                        // Such as \d in a pattern.
                        Some((_, other)) => text.extend(['\\', other]),
                        None => text.push('\\'),
                    },
                    char => text.push(char),
                }
            }
            Token::Text(text.into())
        } else if first.is_alphabetic() || first == '_' {
            let is_name = |char: char| char.is_alphanumeric() || char == '_' || !char.is_ascii();
            let end = rest.find(|char| !is_name(char)).unwrap_or(rest.len());
            at += end;
            match &rest[..end] {
                "and" => Token::Pair(Pair::And),
                "or" => Token::Pair(Pair::Or),
                "not" => Token::Not,
                name => Token::Name(name.into()),
            }
        } else {
            let known = [
                ("===", Token::Pair(Pair::Equal)),
                ("!==", Token::Pair(Pair::Unequal)),
                ("==", Token::Pair(Pair::Equal)),
                ("!=", Token::Pair(Pair::Unequal)),
                (">=", Token::Pair(Pair::AtLeast)),
                ("<=", Token::Pair(Pair::AtMost)),
                ("&&", Token::Pair(Pair::And)),
                ("||", Token::Pair(Pair::Or)),
                (">", Token::Pair(Pair::Greater)),
                ("<", Token::Pair(Pair::Less)),
                ("+", Token::Pair(Pair::Add)),
                ("-", Token::Pair(Pair::Subtract)),
                ("−", Token::Pair(Pair::Subtract)),
                ("*", Token::Pair(Pair::Multiply)),
                ("/", Token::Pair(Pair::Divide)),
                ("%", Token::Pair(Pair::Mod)),
                ("^", Token::Pair(Pair::Pow)),
                ("!", Token::Not),
                ("(", Token::Open),
                (")", Token::Close),
                ("[", Token::OpenList),
                ("]", Token::CloseList),
                (",", Token::Comma),
                (".", Token::Dot),
                ("?", Token::Question),
                (":", Token::Colon),
            ];
            let found = known.into_iter().find(|(text, _)| rest.starts_with(text));
            let Some((text, token)) = found else {
                let span = start..start + first.len_utf8();
                return if first == '=' {
                    mistake(span, "Use == to compare two values")
                } else {
                    mistake(span, format!("“{first}” can't be used here"))
                };
            };
            at += text.len();
            token
        };
        tokens.push((token, start..at));
    }
    tokens.push((Token::End, source.len()..source.len()));
    Ok(tokens)
}

struct Parser {
    tokens: Vec<(Token, Range<usize>)>,
    at: usize,
    depth: usize,
}

pub(super) fn parse(source: &str) -> Result<Node, Mistake> {
    if source.len() > LONGEST {
        return mistake(0..source.len(), "This formula is too long");
    }
    let mut parser = Parser {
        tokens: tokens(source)?,
        at: 0,
        depth: 0,
    };
    if *parser.token() == Token::End {
        return mistake(0..source.len(), "Write a formula");
    }
    let node = parser.formula()?;
    if *parser.token() != Token::End {
        return mistake(parser.span(), "An operator is missing before this");
    }
    Ok(node)
}

impl Parser {
    fn token(&self) -> &Token {
        &self.tokens[self.at].0
    }

    fn span(&self) -> Range<usize> {
        self.tokens[self.at].1.clone()
    }

    /// Goes to the next token. The end stays.
    fn next(&mut self) -> (Token, Range<usize>) {
        let token = self.tokens[self.at].clone();
        self.at = (self.at + 1).min(self.tokens.len() - 1);
        token
    }

    fn skip(&mut self, token: &Token) -> bool {
        let is_there = self.token() == token;
        if is_there {
            self.next();
        }
        is_there
    }

    fn expect(&mut self, token: &Token, message: &str) -> Result<usize, Mistake> {
        let span = self.span();
        if self.skip(token) {
            Ok(span.end)
        } else {
            mistake(span, message)
        }
    }

    fn node<'a>(
        expr: Expr,
        span: Range<usize>,
        inside: impl IntoIterator<Item = &'a Node>,
    ) -> Result<Node, Mistake> {
        let deepest = inside.into_iter().map(|node| node.height).max();
        let height = deepest.unwrap_or(0) + 1;
        if height > DEEPEST {
            return mistake(span, "Too many formulas are inside each other here");
        }
        Ok(Node { expr, span, height })
    }

    fn formula(&mut self) -> Result<Node, Mistake> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return mistake(self.span(), "Too many formulas are inside each other here");
        }
        let condition = self.pairs(0)?;
        let node = if self.skip(&Token::Question) {
            let then = self.formula()?;
            self.expect(&Token::Colon, "Add : and another value")?;
            let otherwise = self.formula()?;
            let span = condition.span.start..otherwise.span.end;
            let parts = vec![condition, then, otherwise];
            let height = parts.iter().map(|part| part.height).max().unwrap_or(0) + 1;
            if height > DEEPEST {
                return mistake(span, "Too many formulas are inside each other here");
            }
            Node {
                expr: Expr::Call(Function::If, parts),
                span,
                height,
            }
        } else {
            condition
        };
        self.depth -= 1;
        Ok(node)
    }

    /// Values with operators that are stronger than `weakest`.
    fn pairs(&mut self, weakest: u8) -> Result<Node, Mistake> {
        let mut left = self.sign()?;
        while let Token::Pair(pair) = *self.token() {
            let strength = pair.strength();
            if strength <= weakest {
                break;
            }
            self.next();
            // Powers start from the right: 2 ^ 3 ^ 2 is 2 ^ 9.
            let is_power = pair == Pair::Pow;
            let right = if is_power {
                self.power()?
            } else {
                self.pairs(strength)?
            };
            let span = left.span.start..right.span.end;
            // A long sum is a loop when it is worked out, not a deep tree.
            let height = left.height.max(right.height + 1);
            if height > DEEPEST {
                return mistake(span, "Too many formulas are inside each other here");
            }
            left = Node {
                expr: Expr::Pair(Box::new(left), pair, Box::new(right)),
                span,
                height,
            };
        }
        Ok(left)
    }

    /// The exponent of a power.
    fn power(&mut self) -> Result<Node, Mistake> {
        self.deeper(|parser| parser.pairs(Pair::Pow.strength() - 1))
    }

    fn deeper(
        &mut self,
        read: impl FnOnce(&mut Self) -> Result<Node, Mistake>,
    ) -> Result<Node, Mistake> {
        self.depth += 1;
        if self.depth > DEEPEST {
            return mistake(self.span(), "Too many formulas are inside each other here");
        }
        let node = read(self)?;
        self.depth -= 1;
        Ok(node)
    }

    fn sign(&mut self) -> Result<Node, Mistake> {
        let span = self.span();
        let is_function = matches!(self.tokens.get(self.at + 1), Some((Token::Open, _)));
        match self.token() {
            Token::Not => {
                self.next();
                let value = self.deeper(|parser| parser.pairs(Pair::Equal.strength()))?;
                let span = span.start..value.span.end;
                let height = value.height + 1;
                Ok(Node {
                    expr: Expr::Not(Box::new(value)),
                    span,
                    height,
                })
            }
            Token::Pair(Pair::Subtract) => {
                self.next();
                let value = self.deeper(|parser| parser.pairs(SIGN))?;
                let span = span.start..value.span.end;
                let height = value.height + 1;
                Ok(Node {
                    expr: Expr::Negate(Box::new(value)),
                    span,
                    height,
                })
            }
            Token::Pair(Pair::And) if is_function => {
                self.next();
                let value = self.call(Function::And, span, None)?;
                self.dots(value)
            }
            Token::Pair(Pair::Or) if is_function => {
                self.next();
                let value = self.call(Function::Or, span, None)?;
                self.dots(value)
            }
            _ => {
                let value = self.value()?;
                self.dots(value)
            }
        }
    }

    fn value(&mut self) -> Result<Node, Mistake> {
        let (token, span) = self.next();
        match token {
            Token::Number(number) => Self::node(Expr::Number(number), span, []),
            Token::Text(text) => Self::node(Expr::Text(text), span, []),
            Token::Open => {
                let inside = self.formula()?;
                let end = self.expect(&Token::Close, "A ) is missing here")?;
                Ok(Node {
                    span: span.start..end,
                    ..inside
                })
            }
            Token::OpenList => {
                let mut items = Vec::new();
                while *self.token() != Token::CloseList {
                    items.push(self.formula()?);
                    if !self.skip(&Token::Comma) {
                        break;
                    }
                }
                let end = self.expect(&Token::CloseList, "A ] is missing here")?;
                let height = items.iter().map(|item| item.height).max().unwrap_or(0) + 1;
                if height > DEEPEST {
                    return mistake(span, "Too many lists are inside each other here");
                }
                Ok(Node {
                    expr: Expr::List(items),
                    span: span.start..end,
                    height,
                })
            }
            Token::Name(name) => match &*name {
                "true" => Self::node(Expr::Truth(true), span, []),
                "false" => Self::node(Expr::Truth(false), span, []),
                "prop" if *self.token() == Token::Open => self.prop(None, span.start),
                name if *self.token() == Token::Open => match Function::named(name) {
                    Some(function) => self.call(function, span, None),
                    None => mistake(span, format!("There is no function called “{name}”")),
                },
                _ => Self::node(Expr::Name(name), span, []),
            },
            Token::End => mistake(span, "Something is missing at the end"),
            Token::Pair(_) => mistake(span, "A value is missing before this"),
            Token::Not
            | Token::Close
            | Token::CloseList
            | Token::Comma
            | Token::Dot
            | Token::Question
            | Token::Colon => mistake(span, "A value is missing here"),
        }
    }

    /// Reads `("Name")` after `prop`.
    fn prop(&mut self, of: Option<Box<Node>>, start: usize) -> Result<Node, Mistake> {
        self.expect(&Token::Open, "A ( is missing here")?;
        let (token, span) = self.next();
        let Token::Text(name) = token else {
            return mistake(span, "Write the name of a property in quotes");
        };
        let end = self.expect(&Token::Close, "A ) is missing here")?;
        let height = of.as_ref().map_or(0, |of| of.height) + 1;
        if height > DEEPEST {
            return mistake(start..end, "Too many formulas are inside each other here");
        }
        Ok(Node {
            expr: Expr::Prop {
                of,
                name,
                at: span,
                id: None,
            },
            span: start..end,
            height,
        })
    }

    /// Everything after a dot, such as `.trim()` or `.prop("Name")`.
    fn dots(&mut self, mut value: Node) -> Result<Node, Mistake> {
        while self.skip(&Token::Dot) {
            let start = value.span.start;
            let (token, span) = self.next();
            let name = match token {
                Token::Name(name) => name,
                Token::Pair(Pair::And) => "and".into(),
                Token::Pair(Pair::Or) => "or".into(),
                Token::Not => "not".into(),
                _ => return mistake(span, "Write a function after the dot"),
            };
            if &*name == "prop" && *self.token() == Token::Open {
                value = self.prop(Some(Box::new(value)), start)?;
                continue;
            }
            let has_arguments = *self.token() == Token::Open;
            value = match Function::named(&name) {
                Some(function) if has_arguments => {
                    self.call(function, start..span.end, Some(value))?
                }
                Some(function) => {
                    let height = value.height + 1;
                    let node = Node {
                        expr: Expr::Call(function, vec![value]),
                        span: start..span.end,
                        height,
                    };
                    Self::shallow(node)?
                }
                None if has_arguments => {
                    return mistake(span, format!("There is no function called “{name}”"));
                }
                None => {
                    let height = value.height + 1;
                    let node = Node {
                        expr: Expr::Prop {
                            of: Some(Box::new(value)),
                            name,
                            at: span.clone(),
                            id: None,
                        },
                        span: start..span.end,
                        height,
                    };
                    Self::shallow(node)?
                }
            };
        }
        Ok(value)
    }

    fn shallow(node: Node) -> Result<Node, Mistake> {
        if node.height > DEEPEST {
            return mistake(node.span, "Too many formulas are inside each other here");
        }
        Ok(node)
    }

    /// Reads the arguments in brackets. `first` was before the dot.
    fn call(
        &mut self,
        function: Function,
        span: Range<usize>,
        first: Option<Node>,
    ) -> Result<Node, Mistake> {
        self.expect(&Token::Open, "A ( is missing here")?;
        let mut arguments: Vec<_> = first.into_iter().collect();
        while *self.token() != Token::Close {
            arguments.push(self.formula()?);
            if !self.skip(&Token::Comma) {
                break;
            }
        }
        let end = self.expect(&Token::Close, "A ) is missing here")?;
        let height = arguments.iter().map(|one| one.height).max().unwrap_or(0) + 1;
        Self::shallow(Node {
            expr: Expr::Call(function, arguments),
            span: span.start..end,
            height,
        })
    }
}
