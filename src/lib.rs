//! JSONPath (RFC 9535) query engine over [`serde_json`].
//!
//! This crate implements [RFC 9535], *JSONPath: Query Expressions for JSON*,
//! and only it: the name, wildcard, index, slice and filter selectors, child
//! and descendant segments, comparison, logical and existence filter
//! expressions, and the five function extensions `length`, `count`,
//! `match`, `search` and `value` with their type rules. The patterns of
//! `match` and `search` are I-Regexps ([RFC 9485]). It passes all 753 tests
//! of the [JSONPath Compliance Test Suite].
//!
//! ```
//! use rfc9535::JsonPath;
//! use serde_json::json;
//!
//! // Compile once; the compiled query is cheap to clone and share.
//! let path = JsonPath::compile("$.store.book[?@.price < 10].title")?;
//!
//! let doc = json!({"store": {"book": [
//!     {"title": "Sayings of the Century", "price": 8.95},
//!     {"title": "Sword of Honour", "price": 12.99}
//! ]}});
//! assert_eq!(path.query(&doc)?, [&json!("Sayings of the Century")]);
//! assert!(path.matches(&doc)?);
//!
//! // With the normalized path of each node.
//! let located = path.query_located(&doc)?;
//! assert_eq!(located[0].path().to_string(), "$['store']['book'][0]['title']");
//! # Ok::<(), rfc9535::Error>(())
//! ```
//!
//! # A parsed value, or the JSON text
//!
//! [`JsonPath::matches`], [`query`](JsonPath::query) and
//! [`query_located`](JsonPath::query_located) evaluate a query on a
//! [`serde_json::Value`]. With the `raw` feature, `JsonPath::matches_slice`
//! evaluates it straight on JSON text, reading only what the query needs:
//! for one selector, or a few, on a message not parsed otherwise, it is
//! several times faster than parsing then matching. Its documentation says
//! when to use which.
//!
//! # Untrusted input
//!
//! Queries and documents may come from untrusted sources. Compiling never
//! accepts an invalid query and reports the byte position of the problem;
//! no query and no document makes this crate panic. [`Limits`] bound the
//! length and nesting of a query, the number and size of its regular
//! expressions, and for each evaluation a budget of steps, which counts
//! every piece of work in proportion to its time, and the depth of the
//! document reached. The defaults are safe for a server: whatever the query
//! and the document, an evaluation ends within a fraction of a second, and
//! a compiled query holds a few megabytes at most. Regular expressions
//! written in the query are compiled once, with the query.
//!
//! An evaluation stopped by a limit is an error, not an empty nodelist: a
//! selector should treat it as no match, and log it.
//!
//! # Conformance notes
//!
//! - **Member order.** RFC 9535 leaves the order of an object's members
//!   unspecified; it is the order of [`serde_json::Map`]: sorted by name, or
//!   insertion order with the `preserve_order` feature of `serde_json`.
//! - **Numbers** are compared by their mathematical value: integers
//!   exactly, an integer and a double without rounding.
//!   A number literal beyond the range of a double (`1e400`) is infinite.
//! - **Invalid I-Regexp.** A pattern that is not an I-Regexp makes `match`
//!   and `search` false, as RFC 9535 §2.4.6 and §2.4.7 require; so does a
//!   pattern whose compiled program exceeds [`Limits::max_regex_size`], or
//!   that nests groups and repetitions more than 250 levels deep.
//!
//! [RFC 9535]: https://www.rfc-editor.org/rfc/rfc9535
//! [RFC 9485]: https://www.rfc-editor.org/rfc/rfc9485
//! [JSONPath Compliance Test Suite]: https://github.com/jsonpath-standard/jsonpath-compliance-test-suite

#![forbid(unsafe_code)]

mod ast;
mod doc;
mod error;
mod eval;
mod iregexp;
mod limits;
mod num;
mod parser;
mod path;
#[cfg(feature = "raw")]
mod raw;

use core::fmt;
use core::str::FromStr;
use std::sync::Arc;

use serde_json::Value;

pub use crate::error::{Error, ErrorKind};
pub use crate::limits::Limits;
pub use crate::path::{LocatedNode, NormalizedPath, PathElement};
pub use serde_json;

use crate::ast::Query;
use crate::doc::ValueDoc;
use crate::eval::{Eval, located_nodes};

struct Inner {
    source: Box<str>,
    query: Query,
    /// Whether the query reads JSON text well ([`JsonPath::prefers_raw`]).
    #[cfg(feature = "raw")]
    prefers_raw: bool,
}

/// A compiled JSONPath query.
///
/// Compilation parses the query and checks that it is well-typed, so that it
/// can then be evaluated any number of times. `JsonPath` is
/// `Send + Sync`, and cloning it only bumps a reference count.
///
/// ```
/// use rfc9535::JsonPath;
/// use serde_json::json;
///
/// let path = JsonPath::compile("$..author")?;
/// let doc = json!({"book": [{"author": "Nigel Rees"}, {"author": "Evelyn Waugh"}]});
/// assert_eq!(path.query(&doc)?.len(), 2);
///
/// // Share it between threads.
/// let shared = path.clone();
/// let count = std::thread::spawn(move || shared.query(&doc).map(|n| n.len()))
///     .join()
///     .unwrap()?;
/// assert_eq!(count, 2);
/// # Ok::<(), rfc9535::Error>(())
/// ```
#[derive(Clone)]
pub struct JsonPath {
    inner: Arc<Inner>,
    limits: Limits,
}

impl JsonPath {
    /// Compiles a query with the default [`Limits`].
    ///
    /// # Errors
    ///
    /// An [`Error`] with the byte position of the problem if the query is
    /// not valid RFC 9535 JSONPath ([`ErrorKind::Syntax`]), calls an unknown
    /// function ([`ErrorKind::UnknownFunction`]) or a function with the
    /// wrong number of arguments ([`ErrorKind::ArgumentCount`]), is not
    /// well-typed ([`ErrorKind::Type`]), or exceeds the limits on its length
    /// ([`ErrorKind::TooLong`]) or its nesting ([`ErrorKind::TooDeep`]).
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath};
    /// assert!(JsonPath::compile("$.a[?@.b == 'c']").is_ok());
    /// let err = JsonPath::compile("$.a[?@.b == ]").unwrap_err();
    /// assert_eq!((err.kind(), err.position()), (ErrorKind::Syntax, Some(12)));
    /// // Only a singular query can be compared.
    /// assert_eq!(JsonPath::compile("$[?@..b == 1]").unwrap_err().kind(), ErrorKind::Type);
    /// ```
    pub fn compile(query: &str) -> Result<JsonPath, Error> {
        Self::compile_with(query, Limits::default())
    }

    /// Compiles a query with the given [`Limits`], which its evaluations
    /// then apply.
    ///
    /// # Errors
    ///
    /// As [`compile`](Self::compile).
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath, Limits};
    /// let limits = Limits::default().with_max_nesting(1);
    /// let err = JsonPath::compile_with("$[?@[?@.a]]", limits).unwrap_err();
    /// assert_eq!(err.kind(), ErrorKind::TooDeep);
    /// ```
    pub fn compile_with(query: &str, limits: Limits) -> Result<JsonPath, Error> {
        let parsed = parser::parse(query, &limits)?;
        Ok(JsonPath {
            inner: Arc::new(Inner {
                source: query.into(),
                #[cfg(feature = "raw")]
                prefers_raw: parsed.reads_text_well(false),
                query: parsed,
            }),
            limits,
        })
    }

    /// The same query, evaluated with other limits; compilation limits no
    /// longer matter.
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath, Limits};
    /// # use serde_json::json;
    /// let path = JsonPath::compile("$.*")?;
    /// let strict = path.with_limits(Limits::default().with_max_steps(1));
    /// assert_eq!(path.query(&json!([1, 2]))?.len(), 2);
    /// assert_eq!(strict.query(&json!([1, 2])).unwrap_err().kind(), ErrorKind::LimitExceeded);
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    #[must_use]
    pub fn with_limits(&self, limits: Limits) -> JsonPath {
        JsonPath {
            inner: Arc::clone(&self.inner),
            limits,
        }
    }

    /// The limits applied to evaluations.
    ///
    /// ```
    /// # use rfc9535::{JsonPath, Limits};
    /// assert_eq!(JsonPath::compile("$")?.limits(), Limits::default());
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn limits(&self) -> Limits {
        self.limits
    }

    /// The query text this was compiled from.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// assert_eq!(JsonPath::compile("$.a")?.source(), "$.a");
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn source(&self) -> &str {
        &self.inner.source
    }

    /// True if [`matches_slice`](Self::matches_slice) suits this query: it
    /// has no descendant segment (`..`) and no query from the root (`$`)
    /// inside a filter. Computed when the query is compiled. Requires the
    /// `raw` feature.
    ///
    /// The others read the text again and again: a descendant segment
    /// reads each subtree once per level above it, and a root query inside
    /// a filter reads the text from the start for each element. Measured on
    /// a 100 KB message, against parsing then [`matches`](Self::matches):
    ///
    /// | Query | `matches_slice` | parse, `matches` |
    /// |---|---|---|
    /// | `$[?@.type == 'order']` (a field near the start) | 49 µs | 350 µs |
    /// | `$.items[?@.qty > 1000]` (every element read) | 215 µs | 372 µs |
    /// | `$..[?@.sku == 'none']` (descendants) | 850 µs | 470 µs |
    /// | `$.items[?@.qty > $.total]` (the root, for each element) | 73 ms, beyond the default step budget | 540 µs |
    ///
    /// A rule for a selector on a message not parsed otherwise: above
    /// about 1 KB, use `matches_slice` when at most about six selectors
    /// apply and all of them prefer it; otherwise parse once and use
    /// [`matches`](Self::matches) for each.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// assert!(JsonPath::compile("$.header[?@.priority > 5].type")?.prefers_raw());
    /// assert!(JsonPath::compile("$[?@.type == 'order' && count(@.items[*]) > 2]")?.prefers_raw());
    /// assert!(!JsonPath::compile("$..sku")?.prefers_raw());
    /// assert!(!JsonPath::compile("$.items[?@.qty > $.limit]")?.prefers_raw());
    /// assert!(!JsonPath::compile("$[?@..sku]")?.prefers_raw());
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    #[cfg(feature = "raw")]
    pub fn prefers_raw(&self) -> bool {
        self.inner.prefers_raw
    }

    /// True if the query is a singular query (RFC 9535 §2.3.5.1): names and
    /// indices only, so that it selects at most one node.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// assert!(JsonPath::compile("$.a[0]['b']")?.is_singular());
    /// assert!(!JsonPath::compile("$.a[*]")?.is_singular());
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn is_singular(&self) -> bool {
        self.inner.query.singular
    }

    /// The values of the nodes the query selects from `doc`: its nodelist,
    /// in order, duplicates included.
    ///
    /// # Errors
    ///
    /// [`ErrorKind::LimitExceeded`] when the evaluation needs more steps
    /// than [`Limits::max_steps`], [`ErrorKind::DocumentTooDeep`] when it
    /// reaches a node deeper than [`Limits::max_depth`].
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// # use serde_json::json;
    /// let doc = json!({"a": [1, 2, 3, 4, 5]});
    /// let odd = JsonPath::compile("$.a[::2]")?.query(&doc)?;
    /// assert_eq!(odd, [&json!(1), &json!(3), &json!(5)]);
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn query<'v>(&self, doc: &'v Value) -> Result<Vec<&'v Value>, Error> {
        let mut eval = Eval::new(ValueDoc(doc), self.limits, false)?;
        let root = eval.root();
        let nodes = eval.nodes(&self.inner.query, root, usize::MAX)?;
        Ok(nodes.into_iter().map(|n| n.value).collect())
    }

    /// The nodes the query selects from `doc`, each with its normalized
    /// path (RFC 9535 §2.7), in the order of the nodelist.
    ///
    /// # Errors
    ///
    /// As [`query`](Self::query).
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// # use serde_json::json;
    /// let doc = json!({"a": {"b'c": [true]}});
    /// let paths: Vec<String> = JsonPath::compile("$..[0]")?
    ///     .query_located(&doc)?
    ///     .iter()
    ///     .map(|n| n.path().to_string())
    ///     .collect();
    /// assert_eq!(paths, [r"$['a']['b\'c'][0]"]);
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn query_located<'v>(&self, doc: &'v Value) -> Result<Vec<LocatedNode<'v>>, Error> {
        let mut eval = Eval::new(ValueDoc(doc), self.limits, true)?;
        let root = eval.root();
        let nodes = eval.nodes(&self.inner.query, root, usize::MAX)?;
        Ok(located_nodes(eval.located(nodes)?))
    }

    /// True if the query selects at least one node from `doc`: the selector
    /// use case. The evaluation stops at the first node found.
    ///
    /// # Errors
    ///
    /// As [`query`](Self::query).
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// # use serde_json::json;
    /// let selector = JsonPath::compile("$.headers[?@.name == 'priority' && @.value > 5]")?;
    /// let message = json!({"headers": [{"name": "priority", "value": 7}]});
    /// assert!(selector.matches(&message)?);
    /// assert!(!selector.matches(&json!({"headers": []}))?);
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn matches(&self, doc: &Value) -> Result<bool, Error> {
        let mut eval = Eval::new(ValueDoc(doc), self.limits, false)?;
        let root = eval.root();
        Ok(!eval.nodes(&self.inner.query, root, 1)?.is_empty())
    }

    /// True if the query selects at least one node from the JSON text
    /// `json`, read straight from its bytes, without building a
    /// `serde_json::Value`: only what the query needs is read, the rest is
    /// skipped, and the evaluation stops at the first node found. Requires
    /// the `raw` feature.
    ///
    /// For valid JSON, the answer is the one [`matches`](Self::matches)
    /// gives on the parsed value. Invalid JSON is not detected beyond what
    /// the query reads: the part it reads must be valid
    /// ([`ErrorKind::InvalidJson`] otherwise), the rest is not checked, and
    /// the answer is then unspecified. Validate the text elsewhere if that
    /// matters.
    ///
    /// # Which to use
    ///
    /// Parsing the text into a `serde_json::Value` usually costs far more
    /// than evaluating a query on it, so:
    ///
    /// - **one query, or a few (up to about six), on a text not parsed
    ///   otherwise**: `matches_slice` saves the parse. On a 100 KB message,
    ///   a query on a few fields takes 49 µs, against 350 µs to parse and
    ///   match; a filter on a whole array, 215 µs against 372 µs;
    /// - **many queries on the same text**, or a text parsed anyway: parse
    ///   it once and use [`matches`](Self::matches) for each query, since
    ///   each `matches_slice` reads the text again;
    /// - **queries that read everything**: descendant segments (`..`), and
    ///   filters that refer to the root (`$`) for each element, read the
    ///   same bytes again and again, about 1.8 times slower than parsing;
    ///   use [`matches`](Self::matches) on a parsed value.
    ///
    /// The values skipped are scanned for their brackets and quotes only;
    /// an object is scanned to its end, since of members with the same name
    /// the last counts, as in `serde_json`.
    ///
    /// Reading the text costs a step per 64 bytes scanned, so a query may
    /// need more steps here than on a parsed value.
    ///
    /// # Errors
    ///
    /// As [`query`](Self::query), and [`ErrorKind::InvalidJson`] when the
    /// part of the text the query reads is not JSON.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// let selector = JsonPath::compile("$[?@.priority > 5]")?;
    /// let body = br#"{"header": {"priority": 7}, "payload": "... large ..."}"#;
    /// assert!(selector.matches_slice(body)?);
    /// assert!(!selector.matches_slice(br#"{"header": {"priority": 1}}"#)?);
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    #[cfg(feature = "raw")]
    pub fn matches_slice(&self, json: &[u8]) -> Result<bool, Error> {
        let doc = raw::RawDoc::new(json);
        let mut eval = Eval::new(&doc, self.limits, false)?;
        let root = eval.root();
        let found = !eval.nodes(&self.inner.query, root, 1)?.is_empty();
        eval.finish()?;
        Ok(found)
    }
}

impl fmt::Debug for JsonPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("JsonPath").field(&self.inner.source).finish()
    }
}

impl fmt::Display for JsonPath {
    /// The query as written.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.inner.source)
    }
}

impl PartialEq for JsonPath {
    /// Two queries are equal if they are written the same and have the
    /// same limits.
    fn eq(&self, other: &Self) -> bool {
        self.inner.source == other.inner.source && self.limits == other.limits
    }
}

impl Eq for JsonPath {}

impl core::hash::Hash for JsonPath {
    fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
        self.inner.source.hash(state);
        self.limits.hash(state);
    }
}

impl FromStr for JsonPath {
    type Err = Error;

    /// As [`JsonPath::compile`].
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// let path: JsonPath = "$.a".parse()?;
    /// assert_eq!(path.source(), "$.a");
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        JsonPath::compile(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_send_sync_clone<T: Send + Sync + Clone + 'static>() {}

    #[test]
    fn is_send_sync_clone() {
        assert_send_sync_clone::<JsonPath>();
        assert_send_sync_clone::<Error>();
        assert_send_sync_clone::<Limits>();
        assert_send_sync_clone::<NormalizedPath>();
    }
}
