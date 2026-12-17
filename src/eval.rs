//! Evaluation of a compiled query on a `serde_json::Value` (RFC 9535 §2.3,
//! §2.4, §2.5).
//!
//! Nodelists are built segment by segment, breadth first: the recursion
//! follows only the nesting of filters, which compilation bounds, never the
//! length of the query or the depth of the document (descendant segments
//! walk with a stack of their own). Every node added to a nodelist, every
//! node a descendant segment visits, every filter test and every pair of
//! values compared deeply costs a step.

use std::collections::HashMap;

use regex::Regex;
use serde_json::{Map, Value};

use crate::ast::{Arg, Call, CmpOp, Comparable, Func, Literal, Logical, Pattern, Query, Selector};
use crate::error::Error;
use crate::iregexp;
use crate::limits::Limits;
use crate::num::Num;
use crate::path::{LocatedNode, NormalizedPath, PathElement};

/// Steps a regular expression compiled during evaluation costs.
const REGEX_STEPS: u64 = 1000;
/// The path of a node whose path is not kept.
const NO_PATH: usize = usize::MAX;

/// A node of the document: its value, its depth (the root at 0) and, when
/// paths are kept, the index of its last step in [`Eval::steps_to`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Node<'v> {
    pub value: &'v Value,
    depth: usize,
    path: usize,
}

#[derive(Debug, Clone, Copy)]
enum Step<'v> {
    Name(&'v str),
    Index(usize),
}

pub(crate) struct Eval<'v> {
    root: &'v Value,
    limits: Limits,
    steps: u64,
    /// Whether to keep the paths of the nodes selected.
    located: bool,
    /// The steps of the paths kept: each its parent's index and its own
    /// member name or array index.
    steps_to: Vec<(usize, Step<'v>)>,
    /// Patterns taken from the document, compiled once per evaluation: for
    /// `match`, then for `search`.
    dynamic: [HashMap<String, Option<Regex>>; 2],
}

/// A value to compare or to give to a function: from the document, from
/// the query, or computed by `length` or `count`.
#[derive(Debug, Clone, Copy)]
enum Val<'a> {
    Json(&'a Value),
    Literal(&'a Literal),
    Count(usize),
}

/// A [`Val`] seen as JSON.
enum Prim<'a> {
    Null,
    Bool(bool),
    Num(Num),
    Str(&'a str),
    Array(&'a [Value]),
    Object(&'a Map<String, Value>),
}

impl<'a> Val<'a> {
    fn prim(self) -> Prim<'a> {
        match self {
            Val::Json(v) => match v {
                Value::Null => Prim::Null,
                Value::Bool(b) => Prim::Bool(*b),
                Value::Number(n) => Prim::Num(Num::of(n)),
                Value::String(s) => Prim::Str(s),
                Value::Array(a) => Prim::Array(a),
                Value::Object(o) => Prim::Object(o),
            },
            Val::Literal(l) => match l {
                Literal::Null => Prim::Null,
                Literal::Bool(b) => Prim::Bool(*b),
                Literal::Number(n) => Prim::Num(*n),
                Literal::String(s) => Prim::Str(s),
            },
            Val::Count(n) => Prim::Num(Num::Int(n as i128)),
        }
    }

    fn as_str(self) -> Option<&'a str> {
        match self.prim() {
            Prim::Str(s) => Some(s),
            _ => None,
        }
    }
}

impl<'v> Eval<'v> {
    pub fn new(root: &'v Value, limits: Limits, located: bool) -> Self {
        Eval {
            root,
            limits,
            steps: 0,
            located,
            steps_to: Vec::new(),
            dynamic: [HashMap::new(), HashMap::new()],
        }
    }

    pub fn root(&self) -> Node<'v> {
        Node {
            value: self.root,
            depth: 0,
            path: NO_PATH,
        }
    }

    fn tick(&mut self, n: u64) -> Result<(), Error> {
        self.steps = self.steps.saturating_add(n);
        if self.steps > self.limits.max_steps() {
            return Err(Error::steps());
        }
        Ok(())
    }

    /// The child `value` of `parent`, reached by `step`, added to `out`.
    fn push(
        &mut self,
        out: &mut Vec<Node<'v>>,
        parent: Node<'v>,
        value: &'v Value,
        step: Step<'v>,
    ) -> Result<(), Error> {
        self.tick(1)?;
        let depth = self.child_depth(parent)?;
        let path = if self.located {
            self.steps_to.push((parent.path, step));
            self.steps_to.len() - 1
        } else {
            NO_PATH
        };
        out.push(Node { value, depth, path });
        Ok(())
    }

    fn child_depth(&self, parent: Node<'v>) -> Result<usize, Error> {
        let depth = parent.depth + 1;
        if depth > self.limits.max_depth() {
            return Err(Error::depth());
        }
        Ok(depth)
    }

    /// The normalized path of a node selected with paths kept.
    pub fn path_of(&self, node: Node<'v>) -> NormalizedPath {
        let mut elements = Vec::with_capacity(node.depth);
        let mut at = node.path;
        while at != NO_PATH {
            let (parent, step) = self.steps_to[at];
            elements.push(match step {
                Step::Name(n) => PathElement::Name(n.to_owned()),
                Step::Index(i) => PathElement::Index(i),
            });
            at = parent;
        }
        elements.reverse();
        NormalizedPath::from(elements)
    }

    pub fn located(&self, nodes: Vec<Node<'v>>) -> Vec<LocatedNode<'v>> {
        nodes
            .into_iter()
            .map(|n| LocatedNode::new(self.path_of(n), n.value))
            .collect()
    }

    /// The nodes `q` selects from `current`, at most `cap` of them: the
    /// first `cap` of its nodelist.
    pub fn nodes(
        &mut self,
        q: &Query,
        current: Node<'v>,
        cap: usize,
    ) -> Result<Vec<Node<'v>>, Error> {
        let start = if q.absolute { self.root() } else { current };
        if q.singular && !self.located {
            return Ok(self.singular(q, start)?.into_iter().take(cap).collect());
        }
        let mut nodes = vec![start];
        let count = q.segments.len();
        for (k, segment) in q.segments.iter().enumerate() {
            let cap = if k + 1 == count { cap } else { usize::MAX };
            let mut next = Vec::new();
            'nodes: for &node in &nodes {
                if segment.descendant {
                    // The node, then its descendants, depth first, in
                    // document order.
                    let mut stack = vec![node];
                    while let Some(d) = stack.pop() {
                        self.tick(1)?;
                        for s in &segment.selectors {
                            self.select(s, d, &mut next, cap)?;
                            if next.len() >= cap {
                                break 'nodes;
                            }
                        }
                        self.children(d, &mut stack)?;
                    }
                } else {
                    for s in &segment.selectors {
                        self.select(s, node, &mut next, cap)?;
                        if next.len() >= cap {
                            break 'nodes;
                        }
                    }
                }
            }
            nodes = next;
            if nodes.is_empty() {
                break;
            }
        }
        nodes.truncate(cap);
        Ok(nodes)
    }

    /// Pushes the children of `d` that are arrays or objects on `stack`,
    /// last first: the only ones a selector can select from.
    fn children(&mut self, d: Node<'v>, stack: &mut Vec<Node<'v>>) -> Result<(), Error> {
        let container = |v: &Value| matches!(v, Value::Array(_) | Value::Object(_));
        match d.value {
            Value::Array(a) if !a.is_empty() => {
                let depth = self.child_depth(d)?;
                for (i, c) in a.iter().enumerate().rev() {
                    if container(c) {
                        let path = self.link(d, Step::Index(i));
                        stack.push(Node {
                            value: c,
                            depth,
                            path,
                        });
                    }
                }
            }
            Value::Object(o) if !o.is_empty() => {
                let depth = self.child_depth(d)?;
                for (k, c) in o.iter().rev() {
                    if container(c) {
                        let path = self.link(d, Step::Name(k));
                        stack.push(Node {
                            value: c,
                            depth,
                            path,
                        });
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn link(&mut self, parent: Node<'v>, step: Step<'v>) -> usize {
        if self.located {
            self.steps_to.push((parent.path, step));
            self.steps_to.len() - 1
        } else {
            NO_PATH
        }
    }

    /// The node a singular query selects, if any.
    fn singular(&mut self, q: &Query, start: Node<'v>) -> Result<Option<Node<'v>>, Error> {
        let mut node = start;
        for segment in &q.segments {
            self.tick(1)?;
            let next = match (&segment.selectors[0], node.value) {
                (Selector::Name(n), Value::Object(o)) => o.get(&**n),
                (Selector::Index(i), Value::Array(a)) => index(*i, a.len()).map(|i| &a[i]),
                _ => None,
            };
            let Some(value) = next else {
                return Ok(None);
            };
            node = Node {
                value,
                depth: self.child_depth(node)?,
                path: NO_PATH,
            };
        }
        Ok(Some(node))
    }

    fn select(
        &mut self,
        s: &Selector,
        node: Node<'v>,
        out: &mut Vec<Node<'v>>,
        cap: usize,
    ) -> Result<(), Error> {
        match (s, node.value) {
            (Selector::Name(n), Value::Object(o)) => {
                if let Some((k, v)) = o.get_key_value(&**n) {
                    self.push(out, node, v, Step::Name(k))?;
                }
            }
            (Selector::Wildcard, Value::Array(a)) => {
                for (i, v) in a.iter().enumerate() {
                    if out.len() >= cap {
                        break;
                    }
                    self.push(out, node, v, Step::Index(i))?;
                }
            }
            (Selector::Wildcard, Value::Object(o)) => {
                for (k, v) in o {
                    if out.len() >= cap {
                        break;
                    }
                    self.push(out, node, v, Step::Name(k))?;
                }
            }
            (Selector::Index(i), Value::Array(a)) => {
                if let Some(i) = index(*i, a.len()) {
                    self.push(out, node, &a[i], Step::Index(i))?;
                }
            }
            (Selector::Slice { start, end, step }, Value::Array(a)) => {
                let step = step.unwrap_or(1);
                if step == 0 {
                    return Ok(());
                }
                // Lengths and bounds stay far within i64: arrays are
                // smaller than 2^62 elements, bounds within ±2^53.
                #[allow(clippy::cast_possible_wrap)]
                let len = a.len() as i64;
                let norm = |i: i64| if i >= 0 { i } else { len + i };
                if step > 0 {
                    let lower = norm(start.unwrap_or(0)).clamp(0, len);
                    let upper = norm(end.unwrap_or(len)).clamp(0, len);
                    let mut i = lower;
                    while i < upper && out.len() < cap {
                        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                        let u = i as usize;
                        self.push(out, node, &a[u], Step::Index(u))?;
                        i += step;
                    }
                } else {
                    let upper = norm(start.unwrap_or(len - 1)).clamp(-1, len - 1);
                    let lower = norm(end.unwrap_or(-len - 1)).clamp(-1, len - 1);
                    let mut i = upper;
                    while lower < i && out.len() < cap {
                        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                        let u = i as usize;
                        self.push(out, node, &a[u], Step::Index(u))?;
                        i += step;
                    }
                }
            }
            (Selector::Filter(e), Value::Array(a)) => {
                let depth = self.child_depth(node)?;
                for (i, v) in a.iter().enumerate() {
                    if out.len() >= cap {
                        break;
                    }
                    self.tick(1)?;
                    let child = Node {
                        value: v,
                        depth,
                        path: NO_PATH,
                    };
                    if self.logical(e, child)? {
                        self.push(out, node, v, Step::Index(i))?;
                    }
                }
            }
            (Selector::Filter(e), Value::Object(o)) => {
                let depth = self.child_depth(node)?;
                for (k, v) in o {
                    if out.len() >= cap {
                        break;
                    }
                    self.tick(1)?;
                    let child = Node {
                        value: v,
                        depth,
                        path: NO_PATH,
                    };
                    if self.logical(e, child)? {
                        self.push(out, node, v, Step::Name(k))?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn logical(&mut self, e: &Logical, current: Node<'v>) -> Result<bool, Error> {
        Ok(match e {
            Logical::Or(items) => {
                for e in items {
                    if self.logical(e, current)? {
                        return Ok(true);
                    }
                }
                false
            }
            Logical::And(items) => {
                for e in items {
                    if !self.logical(e, current)? {
                        return Ok(false);
                    }
                }
                true
            }
            Logical::Not(e) => !self.logical(e, current)?,
            Logical::Exists(q) => self.exists(q, current)?,
            Logical::Test(c) => self.test(c, current)?,
            Logical::Compare(op, a, b) => {
                let a = self.comparable(a, current)?;
                let b = self.comparable(b, current)?;
                match op {
                    CmpOp::Eq => self.equal(a, b)?,
                    CmpOp::Ne => !self.equal(a, b)?,
                    CmpOp::Lt => less(a, b),
                    CmpOp::Le => less(a, b) || self.equal(a, b)?,
                    CmpOp::Gt => less(b, a),
                    CmpOp::Ge => less(b, a) || self.equal(a, b)?,
                }
            }
        })
    }

    /// Whether `q` selects at least one node; paths are not kept.
    fn exists(&mut self, q: &Query, current: Node<'v>) -> Result<bool, Error> {
        let located = std::mem::replace(&mut self.located, false);
        let r = self.nodes(q, current, 1);
        self.located = located;
        Ok(!r?.is_empty())
    }

    /// The nodes of a function argument, paths not kept.
    fn arg_nodes(
        &mut self,
        q: &Query,
        current: Node<'v>,
        cap: usize,
    ) -> Result<Vec<Node<'v>>, Error> {
        let located = std::mem::replace(&mut self.located, false);
        let r = self.nodes(q, current, cap);
        self.located = located;
        r
    }

    fn comparable<'a>(
        &mut self,
        c: &'a Comparable,
        current: Node<'v>,
    ) -> Result<Option<Val<'a>>, Error>
    where
        'v: 'a,
    {
        match c {
            Comparable::Literal(l) => Ok(Some(Val::Literal(l))),
            Comparable::Query(q) => {
                let start = if q.absolute { self.root() } else { current };
                Ok(self.singular(q, start)?.map(|n| Val::Json(n.value)))
            }
            Comparable::Call(c) => self.value(c, current),
        }
    }

    fn value_arg<'a>(&mut self, a: &'a Arg, current: Node<'v>) -> Result<Option<Val<'a>>, Error>
    where
        'v: 'a,
    {
        match a {
            Arg::Literal(l) => Ok(Some(Val::Literal(l))),
            Arg::Query(q) => {
                let start = if q.absolute { self.root() } else { current };
                Ok(self.singular(q, start)?.map(|n| Val::Json(n.value)))
            }
            Arg::Call(c) => self.value(c, current),
        }
    }

    /// The result of a function returning `ValueType`.
    fn value<'a>(&mut self, c: &'a Call, current: Node<'v>) -> Result<Option<Val<'a>>, Error>
    where
        'v: 'a,
    {
        Ok(match c.func {
            Func::Length => match self.value_arg(&c.args[0], current)?.map(Val::prim) {
                Some(Prim::Str(s)) => Some(Val::Count(s.chars().count())),
                Some(Prim::Array(a)) => Some(Val::Count(a.len())),
                Some(Prim::Object(o)) => Some(Val::Count(o.len())),
                _ => None,
            },
            Func::Count => match &c.args[0] {
                Arg::Query(q) => Some(Val::Count(self.arg_nodes(q, current, usize::MAX)?.len())),
                _ => None,
            },
            Func::Value => match &c.args[0] {
                Arg::Query(q) => match self.arg_nodes(q, current, 2)?.as_slice() {
                    [n] => Some(Val::Json(n.value)),
                    _ => None,
                },
                _ => None,
            },
            Func::Match | Func::Search => None,
        })
    }

    /// The result of a function returning `LogicalType`: `match`, `search`.
    fn test(&mut self, c: &Call, current: Node<'v>) -> Result<bool, Error> {
        let subject = self.value_arg(&c.args[0], current)?;
        let Some(subject) = subject.and_then(Val::as_str) else {
            return Ok(false);
        };
        let whole = c.func == Func::Match;
        match &c.pattern {
            Pattern::Compiled(re) => return Ok(re.is_match(subject)),
            Pattern::Invalid => return Ok(false),
            Pattern::Dynamic => {}
        }
        let pattern = self.value_arg(&c.args[1], current)?;
        let Some(pattern) = pattern.and_then(Val::as_str) else {
            return Ok(false);
        };
        let size = self.limits.max_regex_size();
        let cache = &mut self.dynamic[usize::from(!whole)];
        if let Some(re) = cache.get(pattern) {
            return Ok(re.as_ref().is_some_and(|re| re.is_match(subject)));
        }
        self.tick(REGEX_STEPS)?;
        let re = iregexp::compile(pattern, whole, size);
        let found = re.as_ref().is_some_and(|re| re.is_match(subject));
        self.dynamic[usize::from(!whole)].insert(pattern.to_owned(), re);
        Ok(found)
    }

    /// `==` of two comparables (RFC 9535 §2.3.5.2.2): Nothing equals only
    /// Nothing; arrays and objects are compared deeply, numbers by value.
    fn equal(&mut self, a: Option<Val<'_>>, b: Option<Val<'_>>) -> Result<bool, Error> {
        let (a, b) = match (a, b) {
            (None, None) => return Ok(true),
            (Some(a), Some(b)) => (a, b),
            _ => return Ok(false),
        };
        match (a.prim(), b.prim()) {
            (Prim::Array(x), Prim::Array(y)) => self.deep_equal_arrays(x, y),
            (Prim::Object(x), Prim::Object(y)) => self.deep_equal_objects(x, y),
            (x, y) => Ok(prim_equal(&x, &y)),
        }
    }

    fn deep_equal_arrays(&mut self, x: &[Value], y: &[Value]) -> Result<bool, Error> {
        if x.len() != y.len() {
            return Ok(false);
        }
        let mut pending: Vec<(&Value, &Value, usize)> =
            x.iter().zip(y).map(|(a, b)| (a, b, 1)).collect();
        self.deep_equal(&mut pending)
    }

    fn deep_equal_objects(
        &mut self,
        x: &Map<String, Value>,
        y: &Map<String, Value>,
    ) -> Result<bool, Error> {
        if x.len() != y.len() {
            return Ok(false);
        }
        let mut pending = Vec::with_capacity(x.len());
        for (k, a) in x {
            match y.get(k) {
                Some(b) => pending.push((a, b, 1)),
                None => return Ok(false),
            }
        }
        self.deep_equal(&mut pending)
    }

    /// Whether every pair of `pending` is equal, without recursion.
    fn deep_equal<'a>(
        &mut self,
        pending: &mut Vec<(&'a Value, &'a Value, usize)>,
    ) -> Result<bool, Error> {
        while let Some((a, b, depth)) = pending.pop() {
            self.tick(1)?;
            if depth > self.limits.max_depth() {
                return Err(Error::depth());
            }
            match (a, b) {
                (Value::Array(x), Value::Array(y)) => {
                    if x.len() != y.len() {
                        return Ok(false);
                    }
                    pending.extend(x.iter().zip(y).map(|(a, b)| (a, b, depth + 1)));
                }
                (Value::Object(x), Value::Object(y)) => {
                    if x.len() != y.len() {
                        return Ok(false);
                    }
                    for (k, a) in x {
                        match y.get(k) {
                            Some(b) => pending.push((a, b, depth + 1)),
                            None => return Ok(false),
                        }
                    }
                }
                (a, b) => {
                    if !prim_equal(&Val::Json(a).prim(), &Val::Json(b).prim()) {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }
}

/// `==` of two values, arrays and objects excepted.
fn prim_equal(a: &Prim<'_>, b: &Prim<'_>) -> bool {
    match (a, b) {
        (Prim::Null, Prim::Null) => true,
        (Prim::Bool(x), Prim::Bool(y)) => x == y,
        (Prim::Num(x), Prim::Num(y)) => x.cmp(*y) == Some(core::cmp::Ordering::Equal),
        (Prim::Str(x), Prim::Str(y)) => x == y,
        _ => false,
    }
}

/// `<`: of two numbers, or of two strings by their Unicode scalar values;
/// false otherwise.
fn less(a: Option<Val<'_>>, b: Option<Val<'_>>) -> bool {
    let (Some(a), Some(b)) = (a, b) else {
        return false;
    };
    match (a.prim(), b.prim()) {
        (Prim::Num(x), Prim::Num(y)) => x.cmp(y) == Some(core::cmp::Ordering::Less),
        // UTF-8 orders strings as their code points.
        (Prim::Str(x), Prim::Str(y)) => x < y,
        _ => false,
    }
}

/// The position of index `i` (negative: from the end) in an array of `len`.
fn index(i: i64, len: usize) -> Option<usize> {
    if i >= 0 {
        let i = usize::try_from(i).ok()?;
        (i < len).then_some(i)
    } else {
        len.checked_sub(usize::try_from(i.unsigned_abs()).ok()?)
    }
}
