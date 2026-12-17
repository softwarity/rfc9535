use core::fmt;

/// The category of an [`Error`].
///
/// The first seven are raised by [`JsonPath::compile`](crate::JsonPath::compile),
/// the last three by evaluation.
///
/// ```
/// use rfc9535::{ErrorKind, JsonPath};
///
/// let kind = |q: &str| JsonPath::compile(q).unwrap_err().kind();
/// assert_eq!(kind("$.a["), ErrorKind::Syntax);
/// assert_eq!(kind("$[?upper(@) == 'A']"), ErrorKind::UnknownFunction);
/// assert_eq!(kind("$[?length(@, @) == 1]"), ErrorKind::ArgumentCount);
/// assert_eq!(kind("$[?@.* == 1]"), ErrorKind::Type);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The query does not follow the grammar of RFC 9535: unexpected or
    /// missing character, invalid escape, integer out of the I-JSON range,
    /// whitespace before `$` or after the query.
    Syntax,
    /// A function other than the five of RFC 9535 (`length`, `count`,
    /// `match`, `search`, `value`) was called.
    UnknownFunction,
    /// A function was called with the wrong number of arguments.
    ArgumentCount,
    /// The query is not well-typed (RFC 9535 §2.4.3): a non-singular query
    /// compared, an argument of the wrong type, a function result used where
    /// its type is not allowed, a literal standing alone as a test.
    Type,
    /// The query is longer than [`Limits::max_query_length`](crate::Limits::max_query_length).
    TooLong,
    /// Filters, parentheses and function calls nest deeper than
    /// [`Limits::max_nesting`](crate::Limits::max_nesting).
    TooDeep,
    /// The query holds more distinct `match` and `search` patterns than
    /// [`Limits::max_regexes`](crate::Limits::max_regexes).
    TooManyRegexes,
    /// The evaluation needed more steps than
    /// [`Limits::max_steps`](crate::Limits::max_steps), or compiled more
    /// patterns taken from the document than
    /// [`Limits::max_regexes`](crate::Limits::max_regexes).
    LimitExceeded,
    /// The evaluation reached a node nested deeper in the document than
    /// [`Limits::max_depth`](crate::Limits::max_depth).
    DocumentTooDeep,
    /// The part of a JSON text an evaluation read is not JSON. Raised only
    /// by evaluations on JSON text, such as `JsonPath::matches_slice` (the
    /// `raw` feature).
    InvalidJson,
}

/// An error raised while compiling or evaluating a JSONPath query.
///
/// An error caused by the query text carries the byte offset in that text
/// where the problem was found.
///
/// ```
/// use rfc9535::{ErrorKind, JsonPath};
///
/// let err = JsonPath::compile("$.store[?@.price < ]").unwrap_err();
/// assert_eq!(err.kind(), ErrorKind::Syntax);
/// assert_eq!(err.position(), Some(19));
/// assert_eq!(err.to_string(), "expected a query, a literal or a function at byte 19");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    kind: ErrorKind,
    position: Option<usize>,
    message: String,
}

impl Error {
    pub(crate) fn at(kind: ErrorKind, position: usize, message: impl Into<String>) -> Self {
        Error {
            kind,
            position: Some(position),
            message: message.into(),
        }
    }

    pub(crate) fn steps() -> Self {
        Error {
            kind: ErrorKind::LimitExceeded,
            position: None,
            message: "evaluation step limit exceeded".into(),
        }
    }

    pub(crate) fn regexes(max: usize) -> Self {
        Error {
            kind: ErrorKind::LimitExceeded,
            position: None,
            message: format!("evaluation compiled more than {max} regular expressions"),
        }
    }

    #[cfg_attr(not(feature = "raw"), allow(dead_code))]
    pub(crate) fn json(at: usize) -> Self {
        Error {
            kind: ErrorKind::InvalidJson,
            position: None,
            message: format!("invalid JSON at byte {at} of the document"),
        }
    }

    pub(crate) fn depth() -> Self {
        Error {
            kind: ErrorKind::DocumentTooDeep,
            position: None,
            message: "document nested deeper than the depth limit".into(),
        }
    }

    /// The category of the error.
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath};
    /// assert_eq!(JsonPath::compile("$[?foo()]").unwrap_err().kind(), ErrorKind::UnknownFunction);
    /// ```
    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// The byte offset in the query text where the error was found.
    ///
    /// It is `None` for the errors of evaluation, [`ErrorKind::LimitExceeded`],
    /// [`ErrorKind::DocumentTooDeep`] and [`ErrorKind::InvalidJson`], which
    /// are not tied to a place in the query (the message of `InvalidJson`
    /// gives the byte offset in the JSON text).
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// assert_eq!(JsonPath::compile("$[01]").unwrap_err().position(), Some(2));
    /// ```
    pub fn position(&self) -> Option<usize> {
        self.position
    }

    /// A human-readable description of the error, without the position.
    ///
    /// ```
    /// # use rfc9535::JsonPath;
    /// let err = JsonPath::compile("$[?count(@.a, 1) > 1]").unwrap_err();
    /// assert!(err.message().contains("count"));
    /// ```
    pub fn message(&self) -> &str {
        &self.message
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.position {
            Some(p) => write!(f, "{} at byte {p}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

impl std::error::Error for Error {}
