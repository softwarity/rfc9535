/// Bounds on the work a query may cause, for queries and documents from
/// untrusted sources.
///
/// Four bound compilation: the length of the query, how deep its filters,
/// parentheses and function calls nest, how many distinct regular
/// expressions it holds, and the size of each. Evaluation is bounded by a
/// budget of steps and by the depth of the document it reaches; the size of
/// regular expressions and their number also bound the patterns an
/// evaluation takes from the document.
///
/// # Steps
///
/// A step is about a hundred nanoseconds of work at most, so that the
/// default budget of a million steps stops any evaluation within a fraction
/// of a second, whatever the query and the document, while selectors on
/// ordinary messages use a few hundred or thousand steps. Each of these
/// costs one step:
///
/// - a selector applied to a node, a node added to a nodelist, a child
///   examined by a descendant segment, a segment of a singular query;
/// - a filter test, and each part of its logical expression;
/// - a pair of values compared inside arrays or objects, an element or a
///   member of the arrays and objects compared;
/// - 64 bytes of a string compared, or whose characters `length` counts;
/// - a byte of a string a regular expression is matched against;
/// - an element, or 8 bytes of a member name, of a normalized path built
///   by [`JsonPath::query_located`](crate::JsonPath::query_located).
///
/// A regular expression compiled during evaluation, from a pattern taken
/// from the document, costs ten thousand.
///
/// # Changing the limits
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
    max_regexes: usize,
    max_regex_size: usize,
    max_depth: usize,
    max_steps: u64,
}

impl Limits {
    /// The default longest query, in bytes: 64 KiB.
    pub const DEFAULT_MAX_QUERY_LENGTH: usize = 64 * 1024;
    /// The default, and highest, nesting of filters, parentheses and
    /// function calls in a query.
    pub const DEFAULT_MAX_NESTING: u32 = 64;
    /// The highest nesting accepted, whatever [`with_max_nesting`](Self::with_max_nesting)
    /// asks: compilation and evaluation recurse on nesting, and this keeps
    /// them within a 2 MiB thread stack even in unoptimized builds.
    pub const MAX_NESTING: u32 = 64;
    /// The default number of distinct regular expressions: patterns written
    /// in a query, and patterns an evaluation takes from the document.
    pub const DEFAULT_MAX_REGEXES: usize = 16;
    /// The default largest compiled regular expression, in bytes of its
    /// program: 512 KiB. A Unicode category such as `\p{L}` takes about
    /// 43 KiB; most ASCII patterns take less than 4 KiB.
    pub const DEFAULT_MAX_REGEX_SIZE: usize = 512 * 1024;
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
            max_regexes: Self::DEFAULT_MAX_REGEXES,
            max_regex_size: Self::DEFAULT_MAX_REGEX_SIZE,
            max_depth: Self::DEFAULT_MAX_DEPTH,
            max_steps: Self::DEFAULT_MAX_STEPS,
        }
    }

    /// No limit at all, except [`MAX_NESTING`](Self::MAX_NESTING): for
    /// queries and documents from trusted sources only.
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
            max_regexes: usize::MAX,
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
    /// at most [`MAX_NESTING`](Self::MAX_NESTING). A negation counts as the
    /// parentheses or the call it applies to.
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath, Limits};
    /// let limits = Limits::default().with_max_nesting(2);
    /// assert!(JsonPath::compile_with("$[?@[?@ > 1]]", limits).is_ok());
    /// assert!(JsonPath::compile_with("$[?!(@.a)]", limits).is_ok());
    /// let err = JsonPath::compile_with("$[?@[?@[?@ > 1]]]", limits).unwrap_err();
    /// assert_eq!(err.kind(), ErrorKind::TooDeep);
    /// assert_eq!(Limits::default().with_max_nesting(1000).max_nesting(), Limits::MAX_NESTING);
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

    /// Sets how many distinct regular expressions a query may hold, and how
    /// many patterns taken from the document an evaluation may compile.
    ///
    /// ```
    /// # use rfc9535::{ErrorKind, JsonPath, Limits};
    /// let limits = Limits::default().with_max_regexes(1);
    /// // The same pattern twice is compiled once.
    /// assert!(JsonPath::compile_with("$[?match(@, 'a') || match(@, 'a')]", limits).is_ok());
    /// let err = JsonPath::compile_with("$[?match(@, 'a') || match(@, 'b')]", limits).unwrap_err();
    /// assert_eq!(err.kind(), ErrorKind::TooManyRegexes);
    /// ```
    #[must_use]
    pub const fn with_max_regexes(mut self, regexes: usize) -> Self {
        self.max_regexes = regexes;
        self
    }

    /// Sets the largest compiled regular expression, in bytes of its
    /// program, for the patterns written in the query and those taken from
    /// the document. A pattern beyond it is treated as an invalid I-Regexp:
    /// `match` and `search` are false. Patterns written in the query keep
    /// the size they were compiled with, whatever
    /// [`JsonPath::with_limits`](crate::JsonPath::with_limits) sets.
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
    /// depth 0: through segments, filters and comparisons of arrays and
    /// objects alike.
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

    /// How many distinct regular expressions a query holds, and an
    /// evaluation compiles, at most.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().max_regexes(), 16);
    /// ```
    pub const fn max_regexes(&self) -> usize {
        self.max_regexes
    }

    /// The largest compiled regular expression, in bytes.
    ///
    /// ```
    /// # use rfc9535::Limits;
    /// assert_eq!(Limits::default().max_regex_size(), 512 * 1024);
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
