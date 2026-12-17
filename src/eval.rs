//! Evaluation of a compiled query on a `serde_json::Value` (RFC 9535 §2.3,
//! §2.4, §2.5).
//!
//! Nodelists are built segment by segment, breadth first: the recursion
//! follows only the nesting of filters, parentheses and function calls,
//! which compilation bounds, never the length of the query or the depth of
//! the document (descendant segments and deep equality walk with stacks of
//! their own).
//!
//! Every piece of work costs steps of the budget, in proportion to its
//! time: see [`Limits`] for what a step is. The costs are paid before the
//! work, so that no evaluation runs far beyond its budget.

use std::collections::HashMap;

use regex::Regex;
use serde_json::{Map, Value};

use crate::ast::{Call, CmpOp, Func, Literal, Logical, Operand, Pattern, Query, Selector};
use crate::error::Error;
use crate::iregexp;
use crate::limits::Limits;
use crate::num::Num;
use crate::path::{LocatedNode, NormalizedPath, PathElement};

/// Steps a regular expression compiled during evaluation costs: a pattern
/// of the largest default size takes about a millisecond to compile.
const REGEX_STEPS: u64 = 10_000;
/// Bytes of a string per step, when comparing it or counting its
/// characters.
const BYTES_PER_STEP: usize = 64;
/// Bytes of a member name per step, when it is copied into a normalized
/// path: the budget bounds the memory paths take too.
const NAME_BYTES_PER_STEP: usize = 8;
/// The path of a node whose path is not kept.
const NO_PATH: usize = usize::MAX;

/// A node of the document: its value, its depth (the root at 0) and, when
/// paths are kept, the index of its last link in [`Eval::links`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Node<'v> {
    pub value: &'v Value,
    depth: usize,
    path: usize,
}

/// A link of a path: how a node is reached from its parent.
#[derive(Debug, Clone, Copy)]
enum Link<'v> {
    Name(&'v str),
    Index(usize),
}

/// The children of an array or an object, with their links, in order.
enum Children<'v> {
    Array(std::iter::Enumerate<std::slice::Iter<'v, Value>>),
    Object(serde_json::map::Iter<'v>),
    None,
}

impl<'v> Children<'v> {
    fn of(v: &'v Value) -> Self {
        match v {
            Value::Array(a) => Children::Array(a.iter().enumerate()),
            Value::Object(o) => Children::Object(o.iter()),
            _ => Children::None,
        }
    }

    fn len(&self) -> usize {
        match self {
            Children::Array(a) => a.len(),
            Children::Object(o) => o.len(),
            Children::None => 0,
        }
    }
}

impl<'v> Iterator for Children<'v> {
    type Item = (Link<'v>, &'v Value);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Children::Array(a) => a.next().map(|(i, v)| (Link::Index(i), v)),
            Children::Object(o) => o.next().map(|(k, v)| (Link::Name(k), v)),
            Children::None => None,
        }
    }
}

impl DoubleEndedIterator for Children<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        match self {
            Children::Array(a) => a.next_back().map(|(i, v)| (Link::Index(i), v)),
            Children::Object(o) => o.next_back().map(|(k, v)| (Link::Name(k), v)),
            Children::None => None,
        }
    }
}

pub(crate) struct Eval<'v> {
    root: &'v Value,
    limits: Limits,
    steps: u64,
    /// Whether to keep the paths of the nodes selected.
    located: bool,
    /// The links of the paths kept: each its parent's index and how the
    /// node is reached from it.
    links: Vec<(usize, Link<'v>)>,
    /// Patterns taken from the document, compiled once per evaluation: for
    /// `match`, then for `search`.
    dynamic: [HashMap<String, Option<Regex>>; 2],
    /// How many patterns taken from the document were compiled.
    compiled: usize,
}

/// A value to compare or to give to a function: from the document (with
/// its depth), from the query, or computed by `length` or `count`.
#[derive(Debug, Clone, Copy)]
enum Val<'a> {
    Json(&'a Value, usize),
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

fn prim(v: &Value) -> Prim<'_> {
    match v {
        Value::Null => Prim::Null,
        Value::Bool(b) => Prim::Bool(*b),
        Value::Number(n) => Prim::Num(Num::of(n)),
        Value::String(s) => Prim::Str(s),
        Value::Array(a) => Prim::Array(a),
        Value::Object(o) => Prim::Object(o),
    }
}

impl<'a> Val<'a> {
    fn prim(self) -> Prim<'a> {
        match self {
            Val::Json(v, _) => prim(v),
            Val::Literal(l) => match l {
                Literal::Null => Prim::Null,
                Literal::Bool(b) => Prim::Bool(*b),
                Literal::Number(n) => Prim::Num(*n),
                Literal::String(s) => Prim::Str(s),
            },
            Val::Count(n) => Prim::Num(Num::Int(n as i128)),
        }
    }

    fn depth(self) -> usize {
        match self {
            Val::Json(_, d) => d,
            _ => 0,
        }
    }

    fn as_str(self) -> Option<&'a str> {
        match self.prim() {
            Prim::Str(s) => Some(s),
            _ => None,
        }
    }
}

/// Steps for work on `bytes` bytes, at `per` bytes a step.
fn bytes_steps(bytes: usize, per: usize) -> u64 {
    1 + u64::try_from(bytes / per).unwrap_or(u64::MAX)
}

/// Steps for `n` units of work.
fn count_steps(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl<'v> Eval<'v> {
    pub fn new(root: &'v Value, limits: Limits, located: bool) -> Self {
        Eval {
            root,
            limits,
            steps: 0,
            located,
            links: Vec::new(),
            dynamic: [HashMap::new(), HashMap::new()],
            compiled: 0,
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

    /// The depth of the children of `parent`, if within the limit.
    fn child_depth(&self, parent: Node<'v>) -> Result<usize, Error> {
        let depth = parent.depth + 1;
        if depth > self.limits.max_depth() {
            return Err(Error::depth());
        }
        Ok(depth)
    }

    /// Keeps the link from `parent` to a child, when paths are kept.
    fn link(&mut self, parent: Node<'v>, link: Link<'v>) -> usize {
        if self.located {
            self.links.push((parent.path, link));
            self.links.len() - 1
        } else {
            NO_PATH
        }
    }

    /// The child `value` of `parent`, reached by `link`, added to `out`.
    fn push(
        &mut self,
        out: &mut Vec<Node<'v>>,
        parent: Node<'v>,
        value: &'v Value,
        link: Link<'v>,
    ) -> Result<(), Error> {
        self.tick(1)?;
        let depth = self.child_depth(parent)?;
        let path = self.link(parent, link);
        out.push(Node { value, depth, path });
        Ok(())
    }

    /// The nodes selected, with their normalized paths: each element of a
    /// path, and each 8 bytes of a member name, costs a step.
    pub fn located(&mut self, nodes: Vec<Node<'v>>) -> Result<Vec<LocatedNode<'v>>, Error> {
        let mut out = Vec::with_capacity(nodes.len());
        for node in nodes {
            let mut elements = Vec::new();
            let mut at = node.path;
            while at != NO_PATH {
                let (parent, link) = self.links[at];
                elements.push(match link {
                    Link::Name(n) => {
                        self.tick(bytes_steps(n.len(), NAME_BYTES_PER_STEP))?;
                        PathElement::Name(n.to_owned())
                    }
                    Link::Index(i) => {
                        self.tick(1)?;
                        PathElement::Index(i)
                    }
                });
                at = parent;
            }
            elements.reverse();
            out.push(LocatedNode::new(NormalizedPath::from(elements), node.value));
        }
        Ok(out)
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
            for &node in &nodes {
                if segment.descendant {
                    self.descendants(&segment.selectors, node, &mut next, cap)?;
                } else {
                    for s in &segment.selectors {
                        self.select(s, node, &mut next, cap)?;
                        if next.len() >= cap {
                            break;
                        }
                    }
                }
                if next.len() >= cap {
                    break;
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

    /// A descendant segment from `node`: the node, then its descendants,
    /// depth first, in document order, each given to all the selectors.
    fn descendants(
        &mut self,
        selectors: &[Selector],
        node: Node<'v>,
        out: &mut Vec<Node<'v>>,
        cap: usize,
    ) -> Result<(), Error> {
        let mut stack = vec![node];
        while let Some(d) = stack.pop() {
            for s in selectors {
                self.select(s, d, out, cap)?;
                if out.len() >= cap {
                    return Ok(());
                }
            }
            // Every child is examined, and costs a step; only arrays and
            // objects have selectable children.
            let children = Children::of(d.value);
            if children.len() == 0 {
                continue;
            }
            self.tick(count_steps(children.len()))?;
            let depth = self.child_depth(d)?;
            for (link, c) in children.rev() {
                if matches!(c, Value::Array(_) | Value::Object(_)) {
                    let path = self.link(d, link);
                    stack.push(Node {
                        value: c,
                        depth,
                        path,
                    });
                }
            }
        }
        Ok(())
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
        self.tick(1)?;
        match (s, node.value) {
            (Selector::Name(n), Value::Object(o)) => {
                if let Some((k, v)) = o.get_key_value(&**n) {
                    self.push(out, node, v, Link::Name(k))?;
                }
            }
            (Selector::Wildcard, _) => {
                for (link, v) in Children::of(node.value) {
                    if out.len() >= cap {
                        break;
                    }
                    self.push(out, node, v, link)?;
                }
            }
            (Selector::Index(i), Value::Array(a)) => {
                if let Some(i) = index(*i, a.len()) {
                    self.push(out, node, &a[i], Link::Index(i))?;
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
                let (mut i, end) = if step > 0 {
                    (
                        norm(start.unwrap_or(0)).clamp(0, len),
                        norm(end.unwrap_or(len)).clamp(0, len),
                    )
                } else {
                    (
                        norm(start.unwrap_or(len - 1)).clamp(-1, len - 1),
                        norm(end.unwrap_or(-len - 1)).clamp(-1, len - 1),
                    )
                };
                while (if step > 0 { i < end } else { end < i }) && out.len() < cap {
                    #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                    let u = i as usize;
                    self.push(out, node, &a[u], Link::Index(u))?;
                    i += step;
                }
            }
            (Selector::Filter(e), _) => {
                let children = Children::of(node.value);
                if children.len() == 0 {
                    return Ok(());
                }
                let depth = self.child_depth(node)?;
                for (link, v) in children {
                    if out.len() >= cap {
                        break;
                    }
                    let child = Node {
                        value: v,
                        depth,
                        path: NO_PATH,
                    };
                    if self.logical(e, child)? {
                        self.push(out, node, v, link)?;
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn logical(&mut self, e: &Logical, current: Node<'v>) -> Result<bool, Error> {
        self.tick(1)?;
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
            Logical::Exists(q) => !self.nodes_unlocated(q, current, 1)?.is_empty(),
            Logical::Test(c) => self.test(c, current)?,
            Logical::Compare(op, a, b) => {
                let a = self.operand(a, current)?;
                let b = self.operand(b, current)?;
                match op {
                    CmpOp::Eq => self.equal(a, b)?,
                    CmpOp::Ne => !self.equal(a, b)?,
                    CmpOp::Lt => self.less(a, b)?,
                    CmpOp::Le => self.less(a, b)? || self.equal(a, b)?,
                    CmpOp::Gt => self.less(b, a)?,
                    CmpOp::Ge => self.less(b, a)? || self.equal(a, b)?,
                }
            }
        })
    }

    /// The nodes of a query inside a filter, whose paths are never kept.
    fn nodes_unlocated(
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

    /// The value of a comparison operand or a `ValueType` argument: a
    /// literal, the node of a singular query, or a function's result.
    fn operand<'a>(&mut self, o: &'a Operand, current: Node<'v>) -> Result<Option<Val<'a>>, Error>
    where
        'v: 'a,
    {
        match o {
            Operand::Literal(l) => Ok(Some(Val::Literal(l))),
            Operand::Query(q) => {
                let start = if q.absolute { self.root() } else { current };
                Ok(self
                    .singular(q, start)?
                    .map(|n| Val::Json(n.value, n.depth)))
            }
            Operand::Call(c) => self.value(c, current),
        }
    }

    /// The result of a function returning `ValueType`; type checking leaves
    /// no other call, and no other argument, here.
    fn value<'a>(&mut self, c: &'a Call, current: Node<'v>) -> Result<Option<Val<'a>>, Error>
    where
        'v: 'a,
    {
        Ok(match (c.func, &c.args[0]) {
            (Func::Length, arg) => match self.operand(arg, current)?.map(Val::prim) {
                Some(Prim::Str(s)) => {
                    self.tick(bytes_steps(s.len(), BYTES_PER_STEP))?;
                    Some(Val::Count(s.chars().count()))
                }
                Some(Prim::Array(a)) => Some(Val::Count(a.len())),
                Some(Prim::Object(o)) => Some(Val::Count(o.len())),
                _ => None,
            },
            (Func::Count, Operand::Query(q)) => Some(Val::Count(
                self.nodes_unlocated(q, current, usize::MAX)?.len(),
            )),
            (Func::Value, Operand::Query(q)) => {
                match self.nodes_unlocated(q, current, 2)?.as_slice() {
                    [n] => Some(Val::Json(n.value, n.depth)),
                    _ => None,
                }
            }
            _ => None,
        })
    }

    /// The result of a function returning `LogicalType`: `match`, `search`.
    /// Matching costs a step per byte of the subject.
    fn test(&mut self, c: &Call, current: Node<'v>) -> Result<bool, Error> {
        let subject = self.operand(&c.args[0], current)?;
        let Some(subject) = subject.and_then(Val::as_str) else {
            return Ok(false);
        };
        let whole = c.func == Func::Match;
        match &c.pattern {
            Pattern::Compiled(re) => {
                self.tick(bytes_steps(subject.len(), 1))?;
                return Ok(re.is_match(subject));
            }
            Pattern::Invalid => return Ok(false),
            Pattern::Dynamic => {}
        }
        let pattern = self.operand(&c.args[1], current)?;
        let Some(pattern) = pattern.and_then(Val::as_str) else {
            return Ok(false);
        };
        let which = usize::from(!whole);
        if !self.dynamic[which].contains_key(pattern) {
            if self.compiled >= self.limits.max_regexes() {
                return Err(Error::regexes(self.limits.max_regexes()));
            }
            self.compiled += 1;
            self.tick(REGEX_STEPS)?;
            let re = iregexp::compile(pattern, whole, self.limits.max_regex_size());
            self.dynamic[which].insert(pattern.to_owned(), re);
        }
        self.tick(bytes_steps(subject.len(), 1))?;
        Ok(self.dynamic[which][pattern]
            .as_ref()
            .is_some_and(|re| re.is_match(subject)))
    }

    /// `==` of two comparables (RFC 9535 §2.3.5.2.2): Nothing equals only
    /// Nothing; arrays and objects are compared deeply, numbers by value.
    fn equal(&mut self, a: Option<Val<'_>>, b: Option<Val<'_>>) -> Result<bool, Error> {
        let (a, b) = match (a, b) {
            (None, None) => return Ok(true),
            (Some(a), Some(b)) => (a, b),
            _ => return Ok(false),
        };
        let depth = a.depth().max(b.depth());
        match (a, b) {
            (Val::Json(x, _), Val::Json(y, _))
                if matches!(
                    (x, y),
                    (Value::Array(_), Value::Array(_)) | (Value::Object(_), Value::Object(_))
                ) =>
            {
                self.deep_equal(x, y, depth)
            }
            _ => self.prim_equal(&a.prim(), &b.prim()),
        }
    }

    /// Whether `x` and `y`, nodes at `depth`, are equal, deeply, without
    /// recursion: each element or member compared costs a step, paid before
    /// it is set aside, and the pairs are compared in document order.
    fn deep_equal(&mut self, x: &Value, y: &Value, depth: usize) -> Result<bool, Error> {
        let mut pending: Vec<(&Value, &Value, usize)> = vec![(x, y, depth)];
        while let Some((a, b, depth)) = pending.pop() {
            match (a, b) {
                (Value::Array(x), Value::Array(y)) => {
                    if x.len() != y.len() {
                        return Ok(false);
                    }
                    if x.is_empty() {
                        continue;
                    }
                    self.tick(count_steps(x.len()))?;
                    if depth + 1 > self.limits.max_depth() {
                        return Err(Error::depth());
                    }
                    pending.extend(x.iter().zip(y).rev().map(|(a, b)| (a, b, depth + 1)));
                }
                (Value::Object(x), Value::Object(y)) => {
                    if x.len() != y.len() {
                        return Ok(false);
                    }
                    if x.is_empty() {
                        continue;
                    }
                    self.tick(count_steps(x.len()))?;
                    if depth + 1 > self.limits.max_depth() {
                        return Err(Error::depth());
                    }
                    let start = pending.len();
                    for (k, a) in x {
                        match y.get(k) {
                            Some(b) => pending.push((a, b, depth + 1)),
                            None => return Ok(false),
                        }
                    }
                    pending[start..].reverse();
                }
                (a, b) => {
                    if !self.prim_equal(&prim(a), &prim(b))? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    /// `==` of two values, arrays and objects excepted (never equal to
    /// anything here: those compared deeply do not come here).
    fn prim_equal(&mut self, a: &Prim<'_>, b: &Prim<'_>) -> Result<bool, Error> {
        Ok(match (a, b) {
            (Prim::Null, Prim::Null) => true,
            (Prim::Bool(x), Prim::Bool(y)) => x == y,
            (Prim::Num(x), Prim::Num(y)) => x.compare(*y) == Some(core::cmp::Ordering::Equal),
            (Prim::Str(x), Prim::Str(y)) => {
                self.tick(bytes_steps(x.len().min(y.len()), BYTES_PER_STEP))?;
                x == y
            }
            _ => false,
        })
    }

    /// `<`: of two numbers, or of two strings by their Unicode scalar
    /// values; false otherwise.
    fn less(&mut self, a: Option<Val<'_>>, b: Option<Val<'_>>) -> Result<bool, Error> {
        let (Some(a), Some(b)) = (a, b) else {
            return Ok(false);
        };
        Ok(match (a.prim(), b.prim()) {
            (Prim::Num(x), Prim::Num(y)) => x.compare(y) == Some(core::cmp::Ordering::Less),
            (Prim::Str(x), Prim::Str(y)) => {
                self.tick(bytes_steps(x.len().min(y.len()), BYTES_PER_STEP))?;
                // UTF-8 orders strings as their code points.
                x < y
            }
            _ => false,
        })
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
