//! What the evaluator reads of a document: a tree of JSON values, given as
//! a `serde_json::Value` or, with the `raw` feature, as JSON text read
//! lazily. Both read the same tree for the same valid JSON.

use std::borrow::Cow;

use serde_json::Value;

use crate::error::Error;
use crate::num::Num;

/// The kind of a value, and the value of a boolean.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Null,
    Bool(bool),
    Number,
    String,
    Array,
    Object,
}

impl Kind {
    pub fn is_container(self) -> bool {
        matches!(self, Kind::Array | Kind::Object)
    }
}

/// How a child is reached from its parent: a member name, or an index.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Link<N> {
    Name(N),
    Index(usize),
}

/// A document the evaluator reads.
///
/// An object's members are its distinct names: of members with the same
/// name, the last one, as `serde_json` keeps it.
pub(crate) trait Doc<'d> {
    /// A node of the document.
    type Node: Copy;
    /// A member name, as the document holds it.
    type Name: Copy;
    /// The children of an array or an object, in order.
    type Children: Iterator<Item = Result<(Link<Self::Name>, Self::Node), Error>>;

    fn root(&self) -> Result<Self::Node, Error>;
    fn kind(&self, n: Self::Node) -> Result<Kind, Error>;
    /// The number of a [`Kind::Number`] node.
    fn number(&self, n: Self::Node) -> Result<Num, Error>;
    /// The text of a [`Kind::String`] node.
    fn string(&self, n: Self::Node) -> Result<Cow<'d, str>, Error>;
    /// The text of a member name.
    fn name(&self, name: Self::Name) -> Result<Cow<'d, str>, Error>;
    /// The children of an array or an object; none for other values.
    fn children(&self, n: Self::Node) -> Result<Self::Children, Error>;
    /// The number of children of an array or an object.
    fn len(&self, n: Self::Node) -> Result<usize, Error>;
    /// The member `name` of an object, if it has one.
    #[allow(clippy::type_complexity)]
    fn member(&self, n: Self::Node, name: &str) -> Result<Option<(Self::Name, Self::Node)>, Error>;
    /// The element at `index` of an array (negative: from the end).
    fn element(&self, n: Self::Node, index: i64) -> Result<Option<(usize, Self::Node)>, Error>;
    /// The steps the reading of the document cost since the last call.
    fn cost(&self) -> u64 {
        0
    }
}

/// The position of index `i` (negative: from the end) in an array of `len`.
pub(crate) fn position(i: i64, len: usize) -> Option<usize> {
    if i >= 0 {
        let i = usize::try_from(i).ok()?;
        (i < len).then_some(i)
    } else {
        len.checked_sub(usize::try_from(i.unsigned_abs()).ok()?)
    }
}

/// A `serde_json::Value`, read in place.
#[derive(Clone, Copy)]
pub(crate) struct ValueDoc<'d>(pub &'d Value);

/// The children of a `Value`.
pub(crate) enum ValueChildren<'d> {
    Array(std::iter::Enumerate<std::slice::Iter<'d, Value>>),
    Object(serde_json::map::Iter<'d>),
    None,
}

impl<'d> Iterator for ValueChildren<'d> {
    type Item = Result<(Link<&'d str>, &'d Value), Error>;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        match self {
            ValueChildren::Array(a) => a.next().map(|(i, v)| Ok((Link::Index(i), v))),
            ValueChildren::Object(o) => o.next().map(|(k, v)| Ok((Link::Name(k.as_str()), v))),
            ValueChildren::None => None,
        }
    }
}

impl<'d> Doc<'d> for ValueDoc<'d> {
    type Node = &'d Value;
    type Name = &'d str;
    type Children = ValueChildren<'d>;

    fn root(&self) -> Result<&'d Value, Error> {
        Ok(self.0)
    }

    #[inline]
    fn kind(&self, n: &'d Value) -> Result<Kind, Error> {
        Ok(match n {
            Value::Null => Kind::Null,
            Value::Bool(b) => Kind::Bool(*b),
            Value::Number(_) => Kind::Number,
            Value::String(_) => Kind::String,
            Value::Array(_) => Kind::Array,
            Value::Object(_) => Kind::Object,
        })
    }

    fn number(&self, n: &'d Value) -> Result<Num, Error> {
        Ok(match n {
            Value::Number(n) => Num::of(n),
            _ => Num::Float(f64::NAN),
        })
    }

    fn string(&self, n: &'d Value) -> Result<Cow<'d, str>, Error> {
        Ok(Cow::Borrowed(n.as_str().unwrap_or_default()))
    }

    fn name(&self, name: &'d str) -> Result<Cow<'d, str>, Error> {
        Ok(Cow::Borrowed(name))
    }

    #[inline]
    fn children(&self, n: &'d Value) -> Result<ValueChildren<'d>, Error> {
        Ok(match n {
            Value::Array(a) => ValueChildren::Array(a.iter().enumerate()),
            Value::Object(o) => ValueChildren::Object(o.iter()),
            _ => ValueChildren::None,
        })
    }

    fn len(&self, n: &'d Value) -> Result<usize, Error> {
        Ok(match n {
            Value::Array(a) => a.len(),
            Value::Object(o) => o.len(),
            _ => 0,
        })
    }

    #[inline]
    fn member(&self, n: &'d Value, name: &str) -> Result<Option<(&'d str, &'d Value)>, Error> {
        Ok(match n {
            Value::Object(o) => o.get_key_value(name).map(|(k, v)| (k.as_str(), v)),
            _ => None,
        })
    }

    #[inline]
    fn element(&self, n: &'d Value, index: i64) -> Result<Option<(usize, &'d Value)>, Error> {
        Ok(match n {
            Value::Array(a) => position(index, a.len()).map(|i| (i, &a[i])),
            _ => None,
        })
    }
}
