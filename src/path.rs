use core::fmt;

use serde_json::Value;

/// One step of a [`NormalizedPath`]: a member name or an array index.
///
/// ```
/// use rfc9535::{JsonPath, PathElement};
/// use serde_json::json;
///
/// let doc = json!({"a": [10, 20]});
/// let located = JsonPath::compile("$.a[1]")?.query_located(&doc)?;
/// let elements: Vec<_> = located[0].path().iter().cloned().collect();
/// assert_eq!(elements, [PathElement::Name("a".into()), PathElement::Index(1)]);
/// # Ok::<(), rfc9535::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PathElement {
    /// The member of an object with this name.
    Name(String),
    /// The element of an array at this index, from 0.
    Index(usize),
}

impl fmt::Display for PathElement {
    /// The element as a normalized path writes it: `['name']` or `[0]`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PathElement::Index(i) => write!(f, "[{i}]"),
            PathElement::Name(name) => {
                f.write_str("['")?;
                for c in name.chars() {
                    match c {
                        '\u{8}' => f.write_str(r"\b")?,
                        '\u{c}' => f.write_str(r"\f")?,
                        '\n' => f.write_str(r"\n")?,
                        '\r' => f.write_str(r"\r")?,
                        '\t' => f.write_str(r"\t")?,
                        '\'' => f.write_str(r"\'")?,
                        '\\' => f.write_str(r"\\")?,
                        c if c < ' ' => write!(f, r"\u{:04x}", u32::from(c))?,
                        c => fmt::Write::write_char(f, c)?,
                    }
                }
                f.write_str("']")
            }
        }
    }
}

/// The location of a node in a document, written as RFC 9535 §2.7
/// normalizes it: `$['store']['book'][0]`.
///
/// [`JsonPath::query_located`](crate::JsonPath::query_located) gives the
/// path of each node it selects. Its [`Display`](fmt::Display) is the
/// normalized path, itself a JSONPath query that selects exactly that node.
///
/// ```
/// use rfc9535::JsonPath;
/// use serde_json::json;
///
/// let doc = json!({"store": {"book": [{"title": "Sayings"}]}});
/// let located = JsonPath::compile("$..title")?.query_located(&doc)?;
/// let path = located[0].path();
/// assert_eq!(path.to_string(), "$['store']['book'][0]['title']");
/// assert_eq!(path.to_json_pointer(), "/store/book/0/title");
/// assert_eq!(path.get(&doc), Some(&json!("Sayings")));
/// # Ok::<(), rfc9535::Error>(())
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NormalizedPath {
    elements: Vec<PathElement>,
}

impl NormalizedPath {
    /// The path of the root node, `$`.
    ///
    /// ```
    /// # use rfc9535::NormalizedPath;
    /// assert_eq!(NormalizedPath::root().to_string(), "$");
    /// ```
    pub fn root() -> Self {
        NormalizedPath::default()
    }

    /// The elements of the path, from the root.
    ///
    /// ```
    /// # use rfc9535::{NormalizedPath, PathElement};
    /// let path = NormalizedPath::from(vec![PathElement::Name("a".into()), PathElement::Index(2)]);
    /// assert_eq!(path.elements()[1], PathElement::Index(2));
    /// ```
    pub fn elements(&self) -> &[PathElement] {
        &self.elements
    }

    /// An iterator over the elements of the path, from the root.
    ///
    /// ```
    /// # use rfc9535::{NormalizedPath, PathElement};
    /// let path = NormalizedPath::from(vec![PathElement::Index(0), PathElement::Index(1)]);
    /// assert_eq!(path.iter().count(), 2);
    /// ```
    pub fn iter(&self) -> core::slice::Iter<'_, PathElement> {
        self.elements.iter()
    }

    /// The number of elements: the depth of the node, 0 for the root.
    ///
    /// ```
    /// # use rfc9535::NormalizedPath;
    /// assert_eq!(NormalizedPath::root().len(), 0);
    /// ```
    pub fn len(&self) -> usize {
        self.elements.len()
    }

    /// True for the path of the root node.
    ///
    /// ```
    /// # use rfc9535::NormalizedPath;
    /// assert!(NormalizedPath::root().is_empty());
    /// ```
    pub fn is_empty(&self) -> bool {
        self.elements.is_empty()
    }

    /// The node at this path in `doc`, if there is one.
    ///
    /// ```
    /// # use rfc9535::{NormalizedPath, PathElement};
    /// # use serde_json::json;
    /// let path = NormalizedPath::from(vec![PathElement::Name("a".into()), PathElement::Index(1)]);
    /// assert_eq!(path.get(&json!({"a": [1, 2]})), Some(&json!(2)));
    /// assert_eq!(path.get(&json!({"a": 1})), None);
    /// ```
    pub fn get<'v>(&self, doc: &'v Value) -> Option<&'v Value> {
        self.elements.iter().try_fold(doc, |v, e| match (e, v) {
            (PathElement::Name(n), Value::Object(o)) => o.get(n),
            (PathElement::Index(i), Value::Array(a)) => a.get(*i),
            _ => None,
        })
    }

    /// The same location as a JSON Pointer (RFC 6901).
    ///
    /// ```
    /// # use rfc9535::{NormalizedPath, PathElement};
    /// let path = NormalizedPath::from(vec![PathElement::Name("a/b~c".into()), PathElement::Index(0)]);
    /// assert_eq!(path.to_json_pointer(), "/a~1b~0c/0");
    /// assert_eq!(NormalizedPath::root().to_json_pointer(), "");
    /// ```
    pub fn to_json_pointer(&self) -> String {
        let mut out = String::new();
        for e in &self.elements {
            out.push('/');
            match e {
                PathElement::Index(i) => out.push_str(&i.to_string()),
                PathElement::Name(n) => {
                    for c in n.chars() {
                        match c {
                            '~' => out.push_str("~0"),
                            '/' => out.push_str("~1"),
                            c => out.push(c),
                        }
                    }
                }
            }
        }
        out
    }
}

impl fmt::Display for NormalizedPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("$")?;
        for e in &self.elements {
            fmt::Display::fmt(e, f)?;
        }
        Ok(())
    }
}

impl From<Vec<PathElement>> for NormalizedPath {
    fn from(elements: Vec<PathElement>) -> Self {
        NormalizedPath { elements }
    }
}

impl<'p> IntoIterator for &'p NormalizedPath {
    type Item = &'p PathElement;
    type IntoIter = core::slice::Iter<'p, PathElement>;

    fn into_iter(self) -> Self::IntoIter {
        self.elements.iter()
    }
}

/// A node selected by [`JsonPath::query_located`](crate::JsonPath::query_located):
/// its value and its normalized path.
///
/// ```
/// use rfc9535::JsonPath;
/// use serde_json::json;
///
/// let doc = json!({"a": {"b": 1}});
/// for node in JsonPath::compile("$.*.b")?.query_located(&doc)? {
///     assert_eq!(node.path().to_string(), "$['a']['b']");
///     assert_eq!(node.value(), &json!(1));
/// }
/// # Ok::<(), rfc9535::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct LocatedNode<'v> {
    path: NormalizedPath,
    value: &'v Value,
}

impl<'v> LocatedNode<'v> {
    pub(crate) fn new(path: NormalizedPath, value: &'v Value) -> Self {
        LocatedNode { path, value }
    }

    /// The normalized path of the node.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// # use serde_json::json;
    /// let doc = json!([0, 1]);
    /// let nodes = JsonPath::compile("$[1]")?.query_located(&doc)?;
    /// assert_eq!(nodes[0].path().to_string(), "$[1]");
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn path(&self) -> &NormalizedPath {
        &self.path
    }

    /// The value of the node, borrowed from the document.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// # use serde_json::json;
    /// let doc = json!([0, 1]);
    /// let nodes = JsonPath::compile("$[1]")?.query_located(&doc)?;
    /// assert_eq!(nodes[0].value(), &json!(1));
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn value(&self) -> &'v Value {
        self.value
    }

    /// The path and the value.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// # use serde_json::json;
    /// let doc = json!({"a": true});
    /// let mut nodes = JsonPath::compile("$.a")?.query_located(&doc)?;
    /// let (path, value) = nodes.remove(0).into_parts();
    /// assert_eq!((path.to_string(), value), ("$['a']".to_owned(), &json!(true)));
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    pub fn into_parts(self) -> (NormalizedPath, &'v Value) {
        (self.path, self.value)
    }
}
