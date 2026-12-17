//! The compiled form of a query.

use std::sync::Arc;

use regex::Regex;

use crate::num::Num;

/// A query: the whole query (`$...`) or one inside a filter (`@...`, `$...`).
#[derive(Debug)]
pub(crate) struct Query {
    /// Starts at `$` (else at `@`, the current node of a filter).
    pub absolute: bool,
    pub segments: Vec<Segment>,
    /// A singular query (RFC 9535 §2.3.5.1): only name and index segments,
    /// written without blanks inside their brackets.
    pub singular: bool,
}

#[derive(Debug)]
pub(crate) struct Segment {
    pub descendant: bool,
    pub selectors: Vec<Selector>,
}

#[derive(Debug)]
pub(crate) enum Selector {
    Name(Box<str>),
    Wildcard,
    Index(i64),
    Slice {
        start: Option<i64>,
        end: Option<i64>,
        step: Option<i64>,
    },
    Filter(Logical),
}

#[derive(Debug)]
pub(crate) enum Logical {
    Or(Vec<Logical>),
    And(Vec<Logical>),
    Not(Box<Logical>),
    Compare(CmpOp, Operand, Operand),
    /// A query as a test: true if it selects at least one node.
    Exists(Query),
    /// A function returning `LogicalType` (`match`, `search`) as a test.
    Test(Call),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// An operand of a comparison or an argument of a function: a literal, a
/// query (singular where a value is expected), or a function call.
#[derive(Debug)]
pub(crate) enum Operand {
    Literal(Literal),
    Query(Query),
    Call(Call),
}

/// A literal of the query: JSON's primitive values.
#[derive(Debug)]
pub(crate) enum Literal {
    Null,
    Bool(bool),
    Number(Num),
    String(Box<str>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Func {
    Length,
    Count,
    Match,
    Search,
    Value,
}

/// The declared types of RFC 9535 §2.4.1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Type {
    Value,
    Logical,
    Nodes,
}

impl Func {
    pub fn named(name: &str) -> Option<Func> {
        Some(match name {
            "length" => Func::Length,
            "count" => Func::Count,
            "match" => Func::Match,
            "search" => Func::Search,
            "value" => Func::Value,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Func::Length => "length",
            Func::Count => "count",
            Func::Match => "match",
            Func::Search => "search",
            Func::Value => "value",
        }
    }

    pub fn params(self) -> &'static [Type] {
        match self {
            Func::Length => &[Type::Value],
            Func::Count | Func::Value => &[Type::Nodes],
            Func::Match | Func::Search => &[Type::Value, Type::Value],
        }
    }

    pub fn result(self) -> Type {
        match self {
            Func::Length | Func::Count | Func::Value => Type::Value,
            Func::Match | Func::Search => Type::Logical,
        }
    }
}

#[derive(Debug)]
pub(crate) struct Call {
    pub func: Func,
    pub args: Vec<Operand>,
    /// For `match` and `search`: their pattern.
    pub pattern: Pattern,
}

/// The pattern of `match` and `search`.
#[derive(Debug, Clone)]
pub(crate) enum Pattern {
    /// Not a function with a pattern, or a pattern known only when
    /// evaluating (from the document, or the result of `value`).
    Dynamic,
    /// A string literal that is not a valid I-Regexp, or too large: the
    /// function is always false.
    Invalid,
    /// A string literal, compiled with the query. Behind an `Arc`: a pattern
    /// repeated in a query shares one regular expression, and with it one
    /// cache per thread (a cloned `Regex` would get caches of its own).
    Compiled(Arc<Regex>),
}
