/// Bounds on the work a query may cause, for queries and documents from
/// untrusted sources.
///
/// Three bound compilation: the length of the query, how deep its filters,
/// parentheses and function calls nest, and the size of each compiled
/// regular expression. Two bound each evaluation: the number of steps and
/// the depth of the document reached.
///
/// A step is one node added to a nodelist, one node visited by a
/// descendant segment, one filter test, one pair of values compared inside
/// arrays and objects, and a thousand for a regular expression compiled
/// during evaluation (a pattern taken from the document). The default budget
/// of a million steps takes a few milliseconds and is far beyond what a
/// selector needs; it stops queries such as `$..[?$..[?$..*]]` from running
/// for hours on a large document.
///
/// The limits are given to [`JsonPath::compile_with`](crate::JsonPath::compile_with)
/// and kept with the compiled query, which applies the evaluation bounds on
/// every evaluation; [`JsonPath::with_limits`](crate::JsonPath::with_limits)
/// changes them without compiling again.
///
/// ```
/// use rfc9535::{ErrorKind, JsonPath, Limits};
/// use serde_json::json;
///
/// let limits = Limits::default().with_max_steps(10);
/// let path = JsonPath::compile_with("$..*", limits)?;
/// let err = path.query(&json!([[1, 2, 3], [4, 5, 6], [7, 8, 9]])).unwrap_err();
/// assert_eq!(err.kind(), ErrorKind::LimitExceeded);
/// # Ok::<(), rfc9535::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[allow(clippy::struct_field_names)]
pub struct Limits {
    max_query_length: usize,
    max_nesting: u32,
    max_regex_size: usize,
    max_depth: usize,
    max_steps: u64,
}

impl Limits {
    /// The default longest query, in bytes: 64 KiB.
    pub const DEFAULT_MAX_QUERY_LENGTH: usize = 64 * 1024;
    /// The default deepest nesting of filters, parentheses and function
    /// calls in a query.
    pub const DEFAULT_MAX_NESTING: u32 = 64;
    /// The highest nesting accepted, whatever [`with_max_nesting`](Self::with_max_nesting)
    /// asks: compilation and evaluation recurse on nesting, and this keeps
    /// them within a 2 MiB thread stack even in unoptimized builds.
    pub const MAX_NESTING: u32 = 128;
    /// The default largest compiled regular expression, in bytes of its
    /// program: 1 MiB.
    pub const DEFAULT_MAX_REGEX_SIZE: usize = 1024 * 1024;
    /// The default deepest node of a document an evaluation reaches.
    pub const DEFAULT_MAX_DEPTH: usize = 512;
    /// The default step budget of one evaluation.
    pub const DEFAULT_MAX_STEPS: u64 = 1_000_000;

    /// The default limits.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::new(), Limits::default());
    /// assert_eq!(Limits::new().max_steps(), 1_000_000);
    /// ```
    pub const fn new() -> Self {
        Limits {
            max_query_length: Self::DEFAULT_MAX_QUERY_LENGTH,
            max_nesting: Self::DEFAULT_MAX_NESTING,
            max_regex_size: Self::DEFAULT_MAX_REGEX_SIZE,
            max_depth: Self::DEFAULT_MAX_DEPTH,
            max_steps: Self::DEFAULT_MAX_STEPS,
        }
    }

    /// No limit at all, except [`MAX_NESTING`](Self::MAX_NESTING): for
    /// queries and documents from trusted sources.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::unlimited().max_steps(), u64::MAX);
    /// assert_eq!(Limits::unlimited().max_nesting(), Limits::MAX_NESTING);
    /// ```
    pub const fn unlimited() -> Self {
        Limits {
            max_query_length: usize::MAX,
            max_nesting: Self::MAX_NESTING,
            max_regex_size: usize::MAX,
            max_depth: usize::MAX,
            max_steps: u64::MAX,
        }
    }

    /// Sets the longest query, in bytes.
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath, Limits};
    /// let limits = Limits::default().with_max_query_length(8);
    /// assert!(JsonPath::compile_with("$.a.b", limits).is_ok());
    /// let err = JsonPath::compile_with("$.a.b.c.d", limits).unwrap_err();
    /// assert_eq!(err.kind(), ErrorKind::TooLong);
    /// ```
    #[must_use]
    pub const fn with_max_query_length(mut self, bytes: usize) -> Self {
        self.max_query_length = bytes;
        self
    }

    /// Sets the deepest nesting of filters, parentheses and function calls,
    /// at most [`MAX_NESTING`](Self::MAX_NESTING).
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath, Limits};
    /// let limits = Limits::default().with_max_nesting(2);
    /// assert!(JsonPath::compile_with("$[?@[?@ > 1]]", limits).is_ok());
    /// let err = JsonPath::compile_with("$[?@[?@[?@ > 1]]]", limits).unwrap_err();
    /// assert_eq!(err.kind(), ErrorKind::TooDeep);
    /// ```
    #[must_use]
    pub const fn with_max_nesting(mut self, depth: u32) -> Self {
        self.max_nesting = if depth > Self::MAX_NESTING {
            Self::MAX_NESTING
        } else {
            depth
        };
        self
    }

    /// Sets the largest compiled regular expression, in bytes of its
    /// program. A pattern beyond it is treated as an invalid I-Regexp:
    /// `match` and `search` are false.
    ///
    /// ```
    /// # use rfc9535::{JsonPath, Limits};
    /// # use serde_json::json;
    /// let doc = json!(["aaaa"]);
    /// let small = Limits::default().with_max_regex_size(100);
    /// assert!(!JsonPath::compile_with("$[?match(@, 'a{4}')]", small)?.matches(&doc)?);
    /// assert!(JsonPath::compile("$[?match(@, 'a{4}')]")?.matches(&doc)?);
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    #[must_use]
    pub const fn with_max_regex_size(mut self, bytes: usize) -> Self {
        self.max_regex_size = bytes;
        self
    }

    /// Sets the deepest node an evaluation may reach, the root being at
    /// depth 0.
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath, Limits};
    /// # use serde_json::json;
    /// let path = JsonPath::compile_with("$..x", Limits::default().with_max_depth(2))?;
    /// assert!(path.query(&json!({"a": {"x": 1}})).is_ok());
    /// let err = path.query(&json!({"a": {"b": {"x": 1}}})).unwrap_err();
    /// assert_eq!(err.kind(), ErrorKind::DocumentTooDeep);
    /// # Ok::<(), rfc9535::Error>(())
    /// ```
    #[must_use]
    pub const fn with_max_depth(mut self, depth: usize) -> Self {
        self.max_depth = depth;
        self
    }

    /// Sets the step budget of one evaluation.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().with_max_steps(5).max_steps(), 5);
    /// ```
    #[must_use]
    pub const fn with_max_steps(mut self, steps: u64) -> Self {
        self.max_steps = steps;
        self
    }

    /// The longest query, in bytes.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().max_query_length(), 64 * 1024);
    /// ```
    pub const fn max_query_length(&self) -> usize {
        self.max_query_length
    }

    /// The deepest nesting of filters, parentheses and function calls.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().max_nesting(), 64);
    /// ```
    pub const fn max_nesting(&self) -> u32 {
        self.max_nesting
    }

    /// The largest compiled regular expression, in bytes.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().max_regex_size(), 1024 * 1024);
    /// ```
    pub const fn max_regex_size(&self) -> usize {
        self.max_regex_size
    }

    /// The deepest node an evaluation may reach.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().max_depth(), 512);
    /// ```
    pub const fn max_depth(&self) -> usize {
        self.max_depth
    }

    /// The step budget of one evaluation.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().max_steps(), Limits::DEFAULT_MAX_STEPS);
    /// ```
    pub const fn max_steps(&self) -> u64 {
        self.max_steps
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self::new()
    }
}
