//! Evaluation of a compiled query on a document (RFC 9535 §2.3, §2.4,
//! §2.5), whichever way the document is read ([`Doc`]).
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

use std::borrow::Cow;
use std::collections::HashMap;

use regex::Regex;

use crate::ast::{Call, CmpOp, Func, Literal, Logical, Operand, Pattern, Query, Selector};
use crate::doc::{Doc, Kind, Link};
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

/// A node of the document: the document's node, its depth (the root at 0)
/// and, when paths are kept, the index of its last link in
/// [`Eval::links`].
#[derive(Debug, Clone, Copy)]
pub(crate) struct Node<N> {
    pub value: N,
    depth: usize,
    path: usize,
}

pub(crate) struct Eval<'d, D: Doc<'d>> {
    doc: D,
    root: D::Node,
    limits: Limits,
    steps: u64,
    /// Whether to keep the paths of the nodes selected.
    located: bool,
    /// The links of the paths kept: each its parent's index and how the
    /// node is reached from it.
    links: Vec<(usize, Link<D::Name>)>,
    /// Patterns taken from the document, compiled once per evaluation: for
    /// `match`, then for `search`.
    dynamic: [HashMap<String, Option<Regex>>; 2],
    /// How many patterns taken from the document were compiled.
    compiled: usize,
    /// The children of a node, set aside by a descendant segment.
    children: Vec<(Link<D::Name>, D::Node)>,
}

/// A value to compare or to give to a function: from the document (with
/// its depth), from the query, or computed by `length` or `count`.
#[derive(Debug, Clone, Copy)]
enum Val<'q, N> {
    Json(N, usize),
    Literal(&'q Literal),
    Count(usize),
}

/// What a comparison sees of a value.
enum Scalar<'a> {
    Null,
    Bool(bool),
    Num(Num),
    Str(Cow<'a, str>),
    /// An array or an object: compared deeply, never ordered.
    Container,
}

/// Steps for work on `bytes` bytes, at `per` bytes a step.
fn bytes_steps(bytes: usize, per: usize) -> u64 {
    1 + u64::try_from(bytes / per).unwrap_or(u64::MAX)
}

/// Steps for `n` units of work.
fn count_steps(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

impl<'d, D: Doc<'d>> Eval<'d, D> {
    pub fn new(doc: D, limits: Limits, located: bool) -> Result<Self, Error> {
        let root = doc.root()?;
        Ok(Eval {
            doc,
            root,
            limits,
            steps: 0,
            located,
            links: Vec::new(),
            dynamic: [HashMap::new(), HashMap::new()],
            compiled: 0,
            children: Vec::new(),
        })
    }

    pub fn root(&self) -> Node<D::Node> {
        Node {
            value: self.root,
            depth: 0,
            path: NO_PATH,
        }
    }

    #[inline]
    fn tick(&mut self, n: u64) -> Result<(), Error> {
        self.steps = self.steps.saturating_add(n).saturating_add(self.doc.cost());
        if self.steps > self.limits.max_steps() {
            return Err(Error::steps());
        }
        Ok(())
    }

    /// Counts the cost of what was read since the last step: once the
    /// evaluation is done, its last reads are counted too.
    #[cfg_attr(not(feature = "raw"), allow(dead_code))]
    pub fn finish(&mut self) -> Result<(), Error> {
        self.tick(0)
    }

    /// The depth of the children of `parent`, if within the limit.
    fn child_depth(&self, parent: Node<D::Node>) -> Result<usize, Error> {
        let depth = parent.depth + 1;
        if depth > self.limits.max_depth() {
            return Err(Error::depth());
        }
        Ok(depth)
    }

    /// Keeps the link from `parent` to a child, when paths are kept.
    fn link(&mut self, parent: Node<D::Node>, link: Link<D::Name>) -> usize {
        if self.located {
            self.links.push((parent.path, link));
            self.links.len() - 1
        } else {
            NO_PATH
        }
    }

    /// The child `node` of `parent`, reached by `link`, added to `out`.
    fn push(
        &mut self,
        out: &mut Vec<Node<D::Node>>,
        parent: Node<D::Node>,
        node: D::Node,
        link: Link<D::Name>,
    ) -> Result<(), Error> {
        self.tick(1)?;
        let depth = self.child_depth(parent)?;
        let path = self.link(parent, link);
        out.push(Node {
            value: node,
            depth,
            path,
        });
        Ok(())
    }

    /// The nodes selected, with their normalized paths: each element of a
    /// path, and each 8 bytes of a member name, costs a step.
    pub fn located(
        &mut self,
        nodes: Vec<Node<D::Node>>,
    ) -> Result<Vec<(NormalizedPath, D::Node)>, Error> {
        let mut out = Vec::with_capacity(nodes.len());
        for node in nodes {
            let mut elements = Vec::new();
            let mut at = node.path;
            while at != NO_PATH {
                let (parent, link) = self.links[at];
                elements.push(match link {
                    Link::Name(n) => {
                        let name = self.doc.name(n)?;
                        self.tick(bytes_steps(name.len(), NAME_BYTES_PER_STEP))?;
                        PathElement::Name(name.into_owned())
                    }
                    Link::Index(i) => {
                        self.tick(1)?;
                        PathElement::Index(i)
                    }
                });
                at = parent;
            }
            elements.reverse();
            out.push((NormalizedPath::from(elements), node.value));
        }
        Ok(out)
    }

    /// The nodes `q` selects from `current`, at most `cap` of them: the
    /// first `cap` of its nodelist.
    pub fn nodes(
        &mut self,
        q: &Query,
        current: Node<D::Node>,
        cap: usize,
    ) -> Result<Vec<Node<D::Node>>, Error> {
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
        node: Node<D::Node>,
        out: &mut Vec<Node<D::Node>>,
        cap: usize,
    ) -> Result<(), Error> {
        let mut stack = vec![node];
        let mut children = std::mem::take(&mut self.children);
        while let Some(d) = stack.pop() {
            for s in selectors {
                self.select(s, d, out, cap)?;
                if out.len() >= cap {
                    self.children = children;
                    return Ok(());
                }
            }
            // Every child is examined, and costs a step; only arrays and
            // objects have selectable children.
            if !self.doc.kind(d.value)?.is_container() {
                continue;
            }
            children.clear();
            for child in self.doc.children(d.value)? {
                children.push(child?);
            }
            if children.is_empty() {
                continue;
            }
            self.tick(count_steps(children.len()))?;
            let depth = self.child_depth(d)?;
            for &(link, c) in children.iter().rev() {
                if self.doc.kind(c)?.is_container() {
                    let path = self.link(d, link);
                    stack.push(Node {
                        value: c,
                        depth,
                        path,
                    });
                }
            }
        }
        self.children = children;
        Ok(())
    }

    /// The node a singular query selects, if any.
    fn singular(
        &mut self,
        q: &Query,
        start: Node<D::Node>,
    ) -> Result<Option<Node<D::Node>>, Error> {
        let mut node = start;
        for segment in &q.segments {
            self.tick(1)?;
            let next = match &segment.selectors[0] {
                Selector::Name(n) => self.doc.member(node.value, n)?.map(|(_, v)| v),
                Selector::Index(i) => self.doc.element(node.value, *i)?.map(|(_, v)| v),
                _ => None,
            };
            let Some(next) = next else {
                return Ok(None);
            };
            node = Node {
                value: next,
                depth: self.child_depth(node)?,
                path: NO_PATH,
            };
        }
        Ok(Some(node))
    }

    fn select(
        &mut self,
        s: &Selector,
        node: Node<D::Node>,
        out: &mut Vec<Node<D::Node>>,
        cap: usize,
    ) -> Result<(), Error> {
        self.tick(1)?;
        match s {
            Selector::Name(n) => {
                if let Some((name, v)) = self.doc.member(node.value, n)? {
                    self.push(out, node, v, Link::Name(name))?;
                }
            }
            Selector::Wildcard => {
                for child in self.doc.children(node.value)? {
                    if out.len() >= cap {
                        break;
                    }
                    let (link, v) = child?;
                    self.push(out, node, v, link)?;
                }
            }
            Selector::Index(i) => {
                if let Some((i, v)) = self.doc.element(node.value, *i)? {
                    self.push(out, node, v, Link::Index(i))?;
                }
            }
            Selector::Slice { start, end, step } => {
                self.slice(node, (*start, *end, step.unwrap_or(1)), out, cap)?;
            }
            Selector::Filter(e) => {
                // The depth of the children, checked when there is one.
                let mut depth = None;
                for child in self.doc.children(node.value)? {
                    if out.len() >= cap {
                        break;
                    }
                    let (link, v) = child?;
                    let depth = match depth {
                        Some(d) => d,
                        None => *depth.insert(self.child_depth(node)?),
                    };
                    let current = Node {
                        value: v,
                        depth,
                        path: NO_PATH,
                    };
                    if self.logical(e, current)? {
                        self.push(out, node, v, link)?;
                    }
                }
            }
        }
        Ok(())
    }

    /// A slice selector (RFC 9535 §2.3.4.2) on an array.
    fn slice(
        &mut self,
        node: Node<D::Node>,
        (start, end, step): (Option<i64>, Option<i64>, i64),
        out: &mut Vec<Node<D::Node>>,
        cap: usize,
    ) -> Result<(), Error> {
        if step == 0 || self.doc.kind(node.value)? != Kind::Array {
            return Ok(());
        }
        // Lengths and bounds stay far within i64: arrays are smaller than
        // 2^62 elements, bounds within ±2^53.
        #[allow(clippy::cast_possible_wrap)]
        let len = self.doc.len(node.value)? as i64;
        let norm = |i: i64| if i >= 0 { i } else { len + i };
        if step > 0 {
            let lower = norm(start.unwrap_or(0)).clamp(0, len);
            let upper = norm(end.unwrap_or(len)).clamp(0, len);
            for child in self.doc.children(node.value)? {
                let (link, v) = child?;
                let Link::Index(i) = link else { continue };
                #[allow(clippy::cast_possible_wrap)]
                let i = i as i64;
                if i >= upper || out.len() >= cap {
                    break;
                }
                if i >= lower && (i - lower) % step == 0 {
                    self.push(out, node, v, link)?;
                }
            }
        } else {
            let upper = norm(start.unwrap_or(len - 1)).clamp(-1, len - 1);
            let lower = norm(end.unwrap_or(-len - 1)).clamp(-1, len - 1);
            if lower >= upper {
                return Ok(());
            }
            let mut elements = Vec::new();
            for child in self.doc.children(node.value)? {
                let (_, v) = child?;
                elements.push(v);
            }
            let mut i = upper;
            while lower < i && out.len() < cap {
                #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                let u = i as usize;
                self.push(out, node, elements[u], Link::Index(u))?;
                i += step;
            }
        }
        Ok(())
    }

    fn logical(&mut self, e: &Logical, current: Node<D::Node>) -> Result<bool, Error> {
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
        current: Node<D::Node>,
        cap: usize,
    ) -> Result<Vec<Node<D::Node>>, Error> {
        let located = std::mem::replace(&mut self.located, false);
        let r = self.nodes(q, current, cap);
        self.located = located;
        r
    }

    /// The value of a comparison operand or a `ValueType` argument: a
    /// literal, the node of a singular query, or a function's result.
    fn operand<'q>(
        &mut self,
        o: &'q Operand,
        current: Node<D::Node>,
    ) -> Result<Option<Val<'q, D::Node>>, Error> {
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
    fn value<'q>(
        &mut self,
        c: &'q Call,
        current: Node<D::Node>,
    ) -> Result<Option<Val<'q, D::Node>>, Error> {
        Ok(match (c.func, &c.args[0]) {
            (Func::Length, arg) => match self.operand(arg, current)? {
                Some(Val::Json(n, _)) => match self.doc.kind(n)? {
                    Kind::String => {
                        let s = self.doc.string(n)?;
                        self.tick(bytes_steps(s.len(), BYTES_PER_STEP))?;
                        Some(Val::Count(s.chars().count()))
                    }
                    Kind::Array | Kind::Object => Some(Val::Count(self.doc.len(n)?)),
                    _ => None,
                },
                Some(Val::Literal(Literal::String(s))) => {
                    self.tick(bytes_steps(s.len(), BYTES_PER_STEP))?;
                    Some(Val::Count(s.chars().count()))
                }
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

    /// The text of a value that is a string.
    fn text<'q>(&self, v: Option<Val<'q, D::Node>>) -> Result<Option<Cow<'q, str>>, Error>
    where
        'd: 'q,
    {
        Ok(match v {
            Some(Val::Json(n, _)) if self.doc.kind(n)? == Kind::String => Some(self.doc.string(n)?),
            Some(Val::Literal(Literal::String(s))) => Some(Cow::Borrowed(s)),
            _ => None,
        })
    }

    /// The result of a function returning `LogicalType`: `match`, `search`.
    /// Matching costs a step per byte of the subject.
    fn test(&mut self, c: &Call, current: Node<D::Node>) -> Result<bool, Error> {
        let subject = self.operand(&c.args[0], current)?;
        let Some(subject) = self.text(subject)? else {
            return Ok(false);
        };
        let whole = c.func == Func::Match;
        match &c.pattern {
            Pattern::Compiled(re) => {
                self.tick(bytes_steps(subject.len(), 1))?;
                return Ok(re.is_match(&subject));
            }
            Pattern::Invalid => return Ok(false),
            Pattern::Dynamic => {}
        }
        let pattern = self.operand(&c.args[1], current)?;
        let Some(pattern) = self.text(pattern)? else {
            return Ok(false);
        };
        let which = usize::from(!whole);
        if !self.dynamic[which].contains_key(pattern.as_ref()) {
            if self.compiled >= self.limits.max_regexes() {
                return Err(Error::regexes(self.limits.max_regexes()));
            }
            self.compiled += 1;
            self.tick(REGEX_STEPS)?;
            let re = iregexp::compile(&pattern, whole, self.limits.max_regex_size());
            self.dynamic[which].insert(pattern.clone().into_owned(), re);
        }
        self.tick(bytes_steps(subject.len(), 1))?;
        Ok(self.dynamic[which][pattern.as_ref()]
            .as_ref()
            .is_some_and(|re| re.is_match(&subject)))
    }

    /// What a comparison sees of a value.
    fn scalar<'q>(&self, v: Val<'q, D::Node>) -> Result<Scalar<'q>, Error>
    where
        'd: 'q,
    {
        Ok(match v {
            Val::Json(n, _) => match self.doc.kind(n)? {
                Kind::Null => Scalar::Null,
                Kind::Bool(b) => Scalar::Bool(b),
                Kind::Number => Scalar::Num(self.doc.number(n)?),
                Kind::String => Scalar::Str(self.doc.string(n)?),
                Kind::Array | Kind::Object => Scalar::Container,
            },
            Val::Literal(l) => match l {
                Literal::Null => Scalar::Null,
                Literal::Bool(b) => Scalar::Bool(*b),
                Literal::Number(n) => Scalar::Num(*n),
                Literal::String(s) => Scalar::Str(Cow::Borrowed(s)),
            },
            Val::Count(n) => Scalar::Num(Num::Int(n as i128)),
        })
    }

    /// `==` of two comparables (RFC 9535 §2.3.5.2.2): Nothing equals only
    /// Nothing; arrays and objects are compared deeply, numbers by value.
    fn equal(
        &mut self,
        a: Option<Val<'_, D::Node>>,
        b: Option<Val<'_, D::Node>>,
    ) -> Result<bool, Error> {
        let (a, b) = match (a, b) {
            (None, None) => return Ok(true),
            (Some(a), Some(b)) => (a, b),
            _ => return Ok(false),
        };
        if let (Val::Json(x, dx), Val::Json(y, dy)) = (a, b) {
            let (kx, ky) = (self.doc.kind(x)?, self.doc.kind(y)?);
            if kx.is_container() || ky.is_container() {
                return if kx == ky {
                    self.deep_equal(x, y, dx.max(dy))
                } else {
                    Ok(false)
                };
            }
        }
        let (x, y) = (self.scalar(a)?, self.scalar(b)?);
        self.scalar_equal(&x, &y)
    }

    /// Whether `x` and `y`, arrays or objects of the same kind at `depth`,
    /// are equal, deeply, without recursion: each element or member
    /// compared costs a step, paid before it is set aside, and the pairs
    /// are compared in document order.
    fn deep_equal(&mut self, x: D::Node, y: D::Node, depth: usize) -> Result<bool, Error> {
        let mut pending = vec![(x, y, depth)];
        while let Some((a, b, depth)) = pending.pop() {
            let (ka, kb) = (self.doc.kind(a)?, self.doc.kind(b)?);
            match (ka, kb) {
                (Kind::Array, Kind::Array) | (Kind::Object, Kind::Object) => {
                    let len = self.doc.len(a)?;
                    if len != self.doc.len(b)? {
                        return Ok(false);
                    }
                    if len == 0 {
                        continue;
                    }
                    self.tick(count_steps(len))?;
                    if depth + 1 > self.limits.max_depth() {
                        return Err(Error::depth());
                    }
                    let start = pending.len();
                    if ka == Kind::Array {
                        let mut right = self.doc.children(b)?;
                        for left in self.doc.children(a)? {
                            let (_, l) = left?;
                            let Some(r) = right.next() else {
                                return Ok(false);
                            };
                            pending.push((l, r?.1, depth + 1));
                        }
                    } else {
                        for left in self.doc.children(a)? {
                            let (link, l) = left?;
                            let Link::Name(name) = link else { continue };
                            let name = self.doc.name(name)?;
                            match self.doc.member(b, &name)? {
                                Some((_, r)) => pending.push((l, r, depth + 1)),
                                None => return Ok(false),
                            }
                        }
                    }
                    pending[start..].reverse();
                }
                (ka, kb) if ka.is_container() || kb.is_container() => return Ok(false),
                _ => {
                    let x = self.scalar(Val::Json(a, depth))?;
                    let y = self.scalar(Val::Json(b, depth))?;
                    if !self.scalar_equal(&x, &y)? {
                        return Ok(false);
                    }
                }
            }
        }
        Ok(true)
    }

    /// `==` of two values that are not both arrays or objects.
    fn scalar_equal(&mut self, a: &Scalar<'_>, b: &Scalar<'_>) -> Result<bool, Error> {
        Ok(match (a, b) {
            (Scalar::Null, Scalar::Null) => true,
            (Scalar::Bool(x), Scalar::Bool(y)) => x == y,
            (Scalar::Num(x), Scalar::Num(y)) => x.compare(*y) == Some(core::cmp::Ordering::Equal),
            (Scalar::Str(x), Scalar::Str(y)) => {
                self.tick(bytes_steps(x.len().min(y.len()), BYTES_PER_STEP))?;
                x == y
            }
            _ => false,
        })
    }

    /// `<`: of two numbers, or of two strings by their Unicode scalar
    /// values; false otherwise.
    fn less(
        &mut self,
        a: Option<Val<'_, D::Node>>,
        b: Option<Val<'_, D::Node>>,
    ) -> Result<bool, Error> {
        let (Some(a), Some(b)) = (a, b) else {
            return Ok(false);
        };
        Ok(match (self.scalar(a)?, self.scalar(b)?) {
            (Scalar::Num(x), Scalar::Num(y)) => x.compare(y) == Some(core::cmp::Ordering::Less),
            (Scalar::Str(x), Scalar::Str(y)) => {
                self.tick(bytes_steps(x.len().min(y.len()), BYTES_PER_STEP))?;
                // UTF-8 orders strings as their code points.
                x < y
            }
            _ => false,
        })
    }
}

/// The nodes selected, with their normalized paths, as the API gives them.
pub(crate) fn located_nodes(
    nodes: Vec<(NormalizedPath, &serde_json::Value)>,
) -> Vec<LocatedNode<'_>> {
    nodes
        .into_iter()
        .map(|(path, value)| LocatedNode::new(path, value))
        .collect()
}
