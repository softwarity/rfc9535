//! The known differences between `rfc9535` and the other crates, each
//! checked against RFC 9535: the class of a difference found by the
//! differential tests, and a minimal witness of each class.

use std::sync::LazyLock;

use regex::Regex;

use crate::Engine;

/// A known way another crate departs from RFC 9535.
#[derive(Debug)]
pub struct Class {
    /// The crate.
    pub engine: Engine,
    /// A short name.
    pub name: &'static str,
    /// What the RFC says, and where.
    pub rfc: &'static str,
    /// A minimal witness: a query and a document on which the crate departs
    /// from the RFC, and what the RFC asks (`None`: the query is invalid).
    pub witness: (&'static str, &'static str, Option<&'static str>),
}

/// Every class: those of serde_json_path, then those of jsonpath-rust.
pub const CLASSES: &[Class] = &[
    Class {
        engine: Engine::SerdeJsonPath,
        name: "blanks inside the brackets of a singular query",
        rfc: "§2.3.5.1: a singular query is written `[name]` or `[index]` without blank space inside the brackets; `@[ 0 ] == 1` is invalid (CTS: whitespace, filter, space inside a singular index segment)",
        witness: ("$[?@[ 0 ] == 1]", "[[1]]", None),
    },
    Class {
        engine: Engine::SerdeJsonPath,
        name: "blank space between segments refused",
        rfc: "§2.5: `segments = *(S segment)`; `$ ..a` and `$.a ['b']` are valid",
        witness: ("$ ..a", r#"{"a": 1}"#, Some("[1]")),
    },
    Class {
        engine: Engine::SerdeJsonPath,
        name: "ordering of Nothing, arrays, objects and booleans",
        rfc: "§2.3.5.2.2: `<` is true only between two numbers or two strings; `<=` and `>=` are `<` or `==`, so Nothing `<=` Nothing is true (Table 11: `$.absent1 <= $.absent2`)",
        witness: ("$[?@.x >= @.y]", "[1]", Some("[1]")),
    },
    Class {
        engine: Engine::SerdeJsonPath,
        name: "negative index in a compared singular query",
        rfc: "§2.3.3.2: a negative index counts from the end, in a filter as anywhere; `@[-1] == 2` is true for `[1, 2]`",
        witness: ("$[?@[-1] == 2]", "[[1, 2]]", Some("[[1,2]]")),
    },
    Class {
        engine: Engine::SerdeJsonPath,
        name: "`^` and `$` as anchors in I-Regexp",
        rfc: "RFC 9485 §5: `^` and `$` are ordinary characters of an I-Regexp; `search(@, '^b')` looks for `^b` (CTS: functions, match/search with `^`)",
        witness: ("$[?search(@, '^a')]", r#"["ab", "^a"]"#, Some(r#"["^a"]"#)),
    },
    Class {
        engine: Engine::SerdeJsonPath,
        name: "patterns that are not I-Regexps",
        rfc: "§2.4.6, §2.4.7: if the pattern is not a valid I-Regexp (RFC 9485), `match` and `search` are false; `\\d` is not an I-Regexp escape",
        witness: ("$[?search(@, '\\\\d')]", r#"["1"]"#, Some("[]")),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "blanks inside the brackets of a singular query",
        rfc: "§2.3.5.1, as for serde_json_path",
        witness: ("$[?@[ 0 ] == 1]", "[[1]]", None),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "ill-typed function expressions accepted",
        rfc: "§2.4.3: `length` returns a value, which cannot stand alone as a test; a `ValueType` argument must be a singular query (`length(@.*)`, `match(@, @..a)` are invalid)",
        witness: ("$[?length(@)]", r#"["a"]"#, None),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "blank space after `.` in a compared query",
        rfc: "§2.5.1.1: `\".\" member-name-shorthand` has no blank space after the dot; `@. a == 1` is invalid",
        witness: ("$[?@. a == 1]", r#"[{"a": 1}]"#, None),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "`count()` of an empty nodelist",
        rfc: "§2.4.5: `count` returns the number of nodes, 0 for an empty nodelist",
        witness: ("$[?count(@.x) == 0]", "[1]", Some("[1]")),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "filter inside an existence test",
        rfc: "§2.3.5.2: a query is true as a test if it selects a node; `@[?@]` selects the children of an array or object",
        witness: ("$[?@[?@]]", r#"[[1], 2]"#, Some("[[1]]")),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "order of a segment with several selectors",
        rfc: "§2.5.1.2 and §2.5.2.2: for each input node in turn, the results of its selectors in order, concatenated; `$.*[1,0]` on `[[1,2],[3,4]]` is `[2,1,4,3]`",
        witness: ("$.*[1,0]", "[[1, 2], [3, 4]]", Some("[2,1,4,3]")),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "`^` and `$` as anchors in I-Regexp",
        rfc: "RFC 9485 §5, as for serde_json_path",
        witness: ("$[?search(@, '^a')]", r#"["ab", "^a"]"#, Some(r#"["^a"]"#)),
    },
    Class {
        engine: Engine::JsonpathRust,
        name: "patterns that are not I-Regexps",
        rfc: "§2.4.6, §2.4.7, as for serde_json_path",
        witness: ("$[?search(@, '\\\\d')]", r#"["1"]"#, Some("[]")),
    },
];

/// The classes both other crates fall into.
pub const SHARED: &[&str] = &[
    "blanks inside the brackets of a singular query",
    "`^` and `$` as anchors in I-Regexp",
    "patterns that are not I-Regexps",
];

macro_rules! re {
    ($name:ident, $re:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());
    };
}

// A singular query with blank space just inside a bracket.
re!(
    WS_IN_BRACKET,
    r"[@$](?:\.\w+|\[[^\]\s]*\])*\[\s|[@$](?:\.\w+|\[[^\]\s]*\])*\[[^\]\s?]+\s+\]"
);
// Blank space just inside a bracket.
re!(OPEN_BLANK, r"\[\s+");
re!(CLOSE_BLANK, r"\s+\]");
// Blank space before a segment.
re!(BLANK_BEFORE_SEGMENT, r"[\]\w$*'\x22]\s+(\.|\[)");
// `length(...)` alone as a test.
re!(
    LENGTH_TEST,
    r"[?!(&|]\s*length\([^()]*\)\s*[\])&|]|(length|count|value|match|search)\(\s*!"
);
// A non-singular argument of length, match or search.
re!(
    NON_SINGULAR_ARG,
    r"(length|match|search)\((\s*[@$](\.\w+|\[[^\]]*\])*(\.\.|\.\*|\[\*|\[[^\]]*[:,?])|[^)]*,\s*[@$][^)]*(\.\.|\.\*|\[\*|\[[^\]]*[:,?]))"
);
// Blank space after a dot.
re!(BLANK_AFTER_DOT, r"\.\s");
// An ordering operator.
re!(ORDERING, r"<|>");
// A negative index in a singular query of a filter.
re!(NEGATIVE_INDEX, r"[@$](\.\w+|\[[^\]]*\])*\[-\d");
// A pattern with `^` or `$`.
re!(ANCHOR, r#"(match|search)\([^)]*,\s*['"][^'"]*[\^$]"#);
// The string literal patterns of match and search.
re!(
    PATTERN,
    r#"(?:match|search)\([^,()]*,\s*('(?:[^'\\]|\\.)*'|"(?:[^"\\]|\\.)*")"#
);
// A filter inside a filter.
re!(NESTED_FILTER, r"\?[^\]]*\[\s*\?");

/// Whether a bracketed selection of `query` has several selectors: a comma
/// whose innermost enclosing bracket is `[`, outside string literals.
fn several_selectors(query: &str) -> bool {
    let mut stack = Vec::new();
    let mut chars = query.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                while let Some(d) = chars.next() {
                    if d == '\\' {
                        chars.next();
                    } else if d == c {
                        break;
                    }
                }
            }
            '[' | '(' => stack.push(c),
            ']' | ')' => {
                stack.pop();
            }
            ',' if stack.last() == Some(&'[') => return true,
            _ => {}
        }
    }
    false
}

/// Whether a literal pattern of `match` or `search` in `query` is not an
/// I-Regexp, as `rfc9535` decides it: for a valid pattern `P`, `(P)|`
/// matches the empty string, so `search` finds it in any string; for an
/// invalid one, it is false.
fn invalid_pattern(query: &str) -> bool {
    PATTERN.captures_iter(query).any(|c| {
        let literal = &c[1];
        let (quote, inner) = (&literal[..1], &literal[1..literal.len() - 1]);
        let probe = format!("$[?search(@, {quote}({inner})|{quote})]");
        rfc9535::JsonPath::compile(&probe)
            .and_then(|q| q.query(&serde_json::json!(["x"])).map(|n| n.is_empty()))
            .unwrap_or(false)
    })
}

/// The classes that may explain a difference between `rfc9535` and
/// `engine`, of `kind` (as the differential report names it), on `query`,
/// most likely first. Empty: unexplained.
pub fn classify(engine: Engine, kind: &str, query: &str) -> Vec<&'static str> {
    let ours_accepts_without_blanks = || {
        let stripped = OPEN_BLANK.replace_all(query, "[");
        let stripped = CLOSE_BLANK.replace_all(&stripped, "]");
        rfc9535::JsonPath::compile(&stripped).is_ok()
    };
    let candidates: Vec<(usize, bool)> = match (engine, kind) {
        (Engine::SerdeJsonPath, "accepts a query rfc9535 refuses") => {
            vec![(
                0,
                WS_IN_BRACKET.is_match(query) && ours_accepts_without_blanks(),
            )]
        }
        (Engine::SerdeJsonPath, "refuses a query rfc9535 accepts") => {
            let joined = BLANK_BEFORE_SEGMENT.replace_all(query, |c: &regex::Captures<'_>| {
                format!("{}{}", &c[0][..1], &c[1])
            });
            vec![(1, serde_json_path::JsonPath::parse(&joined).is_ok())]
        }
        (Engine::SerdeJsonPath, _) => vec![
            (2, ORDERING.is_match(query)),
            (3, NEGATIVE_INDEX.is_match(query)),
            (4, ANCHOR.is_match(query)),
            (5, invalid_pattern(query)),
        ],
        (Engine::JsonpathRust, "accepts a query rfc9535 refuses") => vec![
            (
                6,
                WS_IN_BRACKET.is_match(query) && ours_accepts_without_blanks(),
            ),
            (
                7,
                LENGTH_TEST.is_match(query) || NON_SINGULAR_ARG.is_match(query),
            ),
            (8, BLANK_AFTER_DOT.is_match(query)),
        ],
        (Engine::JsonpathRust, _) => vec![
            (9, query.contains("count(")),
            (10, NESTED_FILTER.is_match(query)),
            (11, several_selectors(query)),
            (12, ANCHOR.is_match(query)),
            (13, invalid_pattern(query)),
        ],
        (Engine::Rfc9535, _) => Vec::new(),
    };
    candidates
        .into_iter()
        .filter(|&(_, m)| m)
        .map(|(i, _)| CLASSES[i].name)
        .collect()
}
