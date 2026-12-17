//! Differential tests and benchmarks of `rfc9535` against the other
//! JSONPath crates that implement RFC 9535: `serde_json_path` and
//! `jsonpath-rust`.
//!
//! [`Engine`] runs a query with each crate the same way; [`Gen`] generates
//! documents and queries, valid and invalid, from a seed.

pub mod classes;

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use serde_json::{Map, Value, json};

/// What a crate makes of a query on a document.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// The query is refused.
    Invalid,
    /// The values selected, in order.
    Nodes(Vec<Value>),
    /// An error while evaluating.
    Error(String),
    /// The crate panicked.
    Panic,
}

/// A JSONPath crate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Engine {
    /// This crate.
    Rfc9535,
    /// `serde_json_path`.
    SerdeJsonPath,
    /// `jsonpath-rust`.
    JsonpathRust,
}

impl Engine {
    /// The three crates.
    pub const ALL: [Engine; 3] = [Engine::Rfc9535, Engine::SerdeJsonPath, Engine::JsonpathRust];

    /// The crate's name and version.
    pub fn name(self) -> &'static str {
        match self {
            Engine::Rfc9535 => "rfc9535 0.1.0",
            Engine::SerdeJsonPath => "serde_json_path 0.7.2",
            Engine::JsonpathRust => "jsonpath-rust 1.0.13",
        }
    }

    /// Whether the crate accepts the query.
    pub fn compiles(self, query: &str) -> Option<bool> {
        catch_unwind(|| match self {
            Engine::Rfc9535 => rfc9535::JsonPath::compile(query).is_ok(),
            Engine::SerdeJsonPath => serde_json_path::JsonPath::parse(query).is_ok(),
            Engine::JsonpathRust => jsonpath_rust::parser::parse_json_path(query).is_ok(),
        })
        .ok()
    }

    /// Runs `query` on `doc`.
    pub fn run(self, query: &str, doc: &Value) -> Outcome {
        catch_unwind(AssertUnwindSafe(|| self.run_unguarded(query, doc))).unwrap_or(Outcome::Panic)
    }

    /// Runs `query` on `doc`, with the normalized paths.
    pub fn run_located(self, query: &str, doc: &Value) -> Option<Vec<String>> {
        catch_unwind(AssertUnwindSafe(|| match self {
            Engine::Rfc9535 => Some(
                rfc9535::JsonPath::compile(query)
                    .ok()?
                    .query_located(doc)
                    .ok()?
                    .iter()
                    .map(|n| n.path().to_string())
                    .collect(),
            ),
            Engine::SerdeJsonPath => Some(
                serde_json_path::JsonPath::parse(query)
                    .ok()?
                    .query_located(doc)
                    .all()
                    .iter()
                    .map(|n| n.location().to_string())
                    .collect(),
            ),
            Engine::JsonpathRust => {
                let q = jsonpath_rust::parser::parse_json_path(query).ok()?;
                Some(
                    jsonpath_rust::query::js_path_process(&q, doc)
                        .ok()?
                        .into_iter()
                        .map(|r| r.path)
                        .collect(),
                )
            }
        }))
        .ok()
        .flatten()
    }

    fn run_unguarded(self, query: &str, doc: &Value) -> Outcome {
        match self {
            Engine::Rfc9535 => match rfc9535::JsonPath::compile(query) {
                Err(_) => Outcome::Invalid,
                Ok(q) => match q.query(doc) {
                    Ok(nodes) => Outcome::Nodes(nodes.into_iter().cloned().collect()),
                    Err(e) => Outcome::Error(e.to_string()),
                },
            },
            Engine::SerdeJsonPath => match serde_json_path::JsonPath::parse(query) {
                Err(_) => Outcome::Invalid,
                Ok(q) => Outcome::Nodes(q.query(doc).all().into_iter().cloned().collect()),
            },
            Engine::JsonpathRust => match jsonpath_rust::parser::parse_json_path(query) {
                Err(_) => Outcome::Invalid,
                Ok(q) => match jsonpath_rust::query::js_path_process(&q, doc) {
                    Ok(nodes) => Outcome::Nodes(nodes.into_iter().map(|r| r.val.clone()).collect()),
                    Err(e) => Outcome::Error(e.to_string()),
                },
            },
        }
    }
}

/// A deterministic generator (SplitMix64) of documents and queries.
#[derive(Debug, Clone)]
pub struct Gen {
    state: u64,
}

const KEYS: [&str; 5] = ["a", "b", "c", "d", "é"];
const STRINGS: [&str; 8] = ["", "a", "ab", "abc", "b\nc", "A1", "é", "a.c"];
const PATTERNS: [&str; 14] = [
    "a",
    "a.*",
    "^a",
    "[a-c]+",
    "b.c",
    "\\\\d",
    "(a|b)c?",
    ".",
    "a{2}",
    "[^a]",
    "\\\\p{Lu}.*",
    "",
    "[",
    "a|",
];

impl Gen {
    /// A generator from a seed.
    pub fn new(seed: u64) -> Self {
        Gen { state: seed }
    }

    fn next(&mut self) -> u64 {
        self.state = self.state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number in `0..n`.
    pub fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % n as u64).unwrap_or(0)
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }

    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + i64::try_from(self.below(usize::try_from(hi - lo + 1).unwrap_or(1))).unwrap_or(0)
    }

    /// A document at most `depth` deep.
    pub fn document(&mut self, depth: usize) -> Value {
        let leaf = depth == 0 || self.chance(35);
        if leaf {
            return match self.below(7) {
                0 => json!(self.int(-2, 4)),
                1 => json!([0.5, 1.0, -1.5, 2.0, 1e3][self.below(5)]),
                2 | 3 => json!(self.pick(&STRINGS)),
                4 => json!(self.chance(50)),
                5 => Value::Null,
                _ => json!(self.int(0, 3)),
            };
        }
        if self.chance(50) {
            let n = self.below(5);
            Value::Array((0..n).map(|_| self.document(depth - 1)).collect())
        } else {
            let n = self.below(5);
            let mut m = Map::new();
            for _ in 0..n {
                let k = self.pick(&KEYS).to_owned();
                let v = self.document(depth - 1);
                m.insert(k, v);
            }
            Value::Object(m)
        }
    }

    fn blank(&mut self) -> &'static str {
        if self.chance(10) { " " } else { "" }
    }

    fn name(&mut self) -> String {
        let k = self.pick(&KEYS);
        match self.below(3) {
            0 => format!("'{k}'"),
            1 => format!("\"{k}\""),
            _ => format!("'{k}'"),
        }
    }

    fn slice(&mut self) -> String {
        let part = |g: &mut Gen| {
            if g.chance(40) {
                String::new()
            } else {
                g.int(-4, 4).to_string()
            }
        };
        let (a, b) = (part(self), part(self));
        if self.chance(50) {
            let c = part(self);
            format!("{a}:{b}:{c}")
        } else {
            format!("{a}:{b}")
        }
    }

    fn selector(&mut self, depth: usize) -> String {
        match self.below(10) {
            0..=2 => self.name(),
            3 => "*".to_owned(),
            4 | 5 => self.int(-3, 3).to_string(),
            6 => self.slice(),
            _ if depth > 0 => format!("?{}{}", self.blank(), self.logical(depth - 1)),
            _ => self.name(),
        }
    }

    fn segment(&mut self, depth: usize) -> String {
        let descendant = self.chance(20);
        let body = match self.below(6) {
            0 | 1 if !descendant || self.chance(50) => {
                let k = self.pick(&KEYS);
                return format!("{}{k}", if descendant { ".." } else { "." });
            }
            2 => {
                return (if descendant { "..*" } else { ".*" }).to_owned();
            }
            3 => {
                let n = 2 + self.below(2);
                (0..n)
                    .map(|_| self.selector(depth))
                    .collect::<Vec<_>>()
                    .join(&format!(",{}", self.blank()))
            }
            _ => self.selector(depth),
        };
        let b = self.blank();
        format!("{}[{b}{body}{b}]", if descendant { ".." } else { "" })
    }

    fn singular(&mut self, root: &str) -> String {
        let mut q = root.to_owned();
        for _ in 0..self.below(3) {
            if self.chance(60) {
                q.push('.');
                q.push_str(self.pick(&KEYS));
            } else {
                q.push_str(&format!("[{}]", self.int(-2, 2)));
            }
        }
        q
    }

    fn query_in_filter(&mut self, depth: usize) -> String {
        let root = if self.chance(85) { "@" } else { "$" };
        if self.chance(60) {
            return self.singular(root);
        }
        let mut q = root.to_owned();
        for _ in 0..1 + self.below(2) {
            q.push_str(&self.segment(depth));
        }
        q
    }

    fn literal(&mut self) -> String {
        match self.below(6) {
            0 => self.int(-2, 4).to_string(),
            1 => ["0.5", "1.0", "-1.5", "2", "1e3", "-0"][self.below(6)].to_owned(),
            2 => format!("'{}'", self.pick(&["", "a", "ab", "abc", "A1", "é"])),
            3 => self.pick(&["true", "false"]).to_owned(),
            4 => "null".to_owned(),
            _ => self.int(0, 3).to_string(),
        }
    }

    fn comparable(&mut self, depth: usize) -> String {
        match self.below(10) {
            0..=3 => {
                let root = if self.chance(85) { "@" } else { "$" };
                self.singular(root)
            }
            4..=6 => self.literal(),
            7 => format!("length({})", self.singular("@")),
            8 => format!("count({})", self.query_in_filter(depth)),
            _ => format!("value({})", self.query_in_filter(depth)),
        }
    }

    fn logical(&mut self, depth: usize) -> String {
        let b = self.blank();
        match self.below(12) {
            0 if depth > 0 => format!(
                "{}{b}||{b}{}",
                self.logical(depth - 1),
                self.logical(depth - 1)
            ),
            1 if depth > 0 => format!(
                "{}{b}&&{b}{}",
                self.logical(depth - 1),
                self.logical(depth - 1)
            ),
            2 if depth > 0 => format!("!({})", self.logical(depth - 1)),
            3 if depth > 0 => format!("({})", self.logical(depth - 1)),
            4 | 5 => {
                let neg = if self.chance(20) { "!" } else { "" };
                format!("{neg}{}", self.query_in_filter(depth))
            }
            6 => {
                let f = self.pick(&["match", "search"]);
                let s = self.singular("@");
                let p = if self.chance(80) {
                    format!("'{}'", self.pick(&PATTERNS))
                } else {
                    self.singular("@")
                };
                format!("{f}({s},{b}{p})")
            }
            _ => {
                let op = self.pick(&["==", "!=", "<", "<=", ">", ">="]);
                format!(
                    "{}{b}{op}{b}{}",
                    self.comparable(depth),
                    self.comparable(depth)
                )
            }
        }
    }

    /// A query: most are valid, some are not (ill-typed constructs, and
    /// random edits of a valid query).
    pub fn query(&mut self) -> String {
        let mut q = String::from("$");
        for _ in 0..1 + self.below(3) {
            q.push_str(&self.segment(2));
        }
        if self.chance(8) {
            // Ill-typed on purpose.
            let bad = self.pick(&[
                "[?@.* == 1]",
                "[?length(@.*) == 1]",
                "[?match(@, 'a') == true]",
                "[?1]",
                "[?count(1) > 0]",
                "[?@..a == 1]",
                "[?length(@)]",
                "[?value(@) == 1]",
                "[?@[ 0 ] == 1]",
                "[01]",
                "[-0]",
                "[?foo(@)]",
            ]);
            q.push_str(bad);
        }
        if self.chance(8) && !q.is_empty() {
            // A random edit.
            let chars: Vec<char> = q.chars().collect();
            let i = self.below(chars.len());
            let mut edited: String = chars[..i].iter().collect();
            if self.chance(50) {
                edited.push(
                    self.pick(&[
                        "$", "@", "[", "]", "(", ")", "'", ".", ",", "?", " ", "=", "!", "-", "0",
                    ])
                    .chars()
                    .next()
                    .unwrap_or(' '),
                );
                edited.extend(&chars[i..]);
            } else {
                edited.extend(&chars[i + 1..]);
            }
            q = edited;
        }
        q
    }
}

/// The kind of a difference between `ours` and `theirs`, `None` if there
/// is none.
pub fn difference(ours: &Outcome, theirs: &Outcome) -> Option<&'static str> {
    Some(match (ours, theirs) {
        (a, b) if a == b => return None,
        (_, Outcome::Panic) => "panics",
        (Outcome::Invalid, _) => "accepts a query rfc9535 refuses",
        (_, Outcome::Invalid) => "refuses a query rfc9535 accepts",
        (_, Outcome::Error(_)) => "fails to evaluate",
        (Outcome::Error(_), _) => "evaluates where rfc9535 hits a limit",
        _ => "selects other nodes",
    })
}

/// One difference found.
#[derive(Debug, Clone)]
pub struct Case {
    /// The other crate.
    pub engine: Engine,
    /// The kind of difference.
    pub kind: &'static str,
    /// The query.
    pub query: String,
    /// The document.
    pub document: Value,
    /// What `rfc9535` makes of it.
    pub ours: Outcome,
    /// What the other crate makes of it.
    pub theirs: Outcome,
}

/// What a differential run found.
#[derive(Debug, Default)]
pub struct Report {
    /// Cases generated.
    pub cases: usize,
    /// Queries `rfc9535` accepted.
    pub valid: usize,
    /// Differences explained, by crate and class.
    pub classified: BTreeMap<(Engine, &'static str), usize>,
    /// Differences no class explains.
    pub unexplained: Vec<Case>,
    /// Queries on which both other crates agree against `rfc9535`, each
    /// through a class of its own: to review.
    pub both_against: Vec<String>,
    /// Queries on which `rfc9535` panicked: none, ever.
    pub panics: Vec<String>,
    /// Cases where `matches_slice` on the document's text disagrees with
    /// `matches` on the document: none, ever.
    pub raw_disagreements: Vec<(String, String)>,
}

/// Generates `cases` queries and documents from `seed`, runs them with the
/// three crates, and classifies every difference with `rfc9535`.
pub fn differential(cases: usize, seed: u64) -> Report {
    let mut g = Gen::new(seed);
    let mut report = Report {
        cases,
        ..Report::default()
    };
    for _ in 0..cases {
        let document = g.document(3);
        let query = g.query();
        let ours = Engine::Rfc9535.run(&query, &document);
        match ours {
            Outcome::Panic => {
                report.panics.push(query);
                continue;
            }
            Outcome::Nodes(_) => {
                report.valid += 1;
                if let Some(text) = raw_disagreement(&query, &document) {
                    report.raw_disagreements.push((query.clone(), text));
                }
            }
            _ => {}
        }
        let all: Vec<(Engine, Outcome)> = [Engine::SerdeJsonPath, Engine::JsonpathRust]
            .into_iter()
            .map(|e| (e, e.run(&query, &document)))
            .collect();
        // When both other crates agree against rfc9535, the difference must
        // be one they share: otherwise it is more likely ours.
        let both_against = all[0].1 == all[1].1 && all[0].1 != ours;
        for (engine, theirs) in all {
            let mut kind = difference(&ours, &theirs);
            if kind.is_none()
                && matches!(ours, Outcome::Nodes(_))
                && Engine::Rfc9535.run_located(&query, &document)
                    != engine.run_located(&query, &document)
            {
                kind = Some("writes other normalized paths");
            }
            let Some(kind) = kind else { continue };
            let candidates = classes::classify(engine, kind, &query);
            if both_against
                && !candidates.iter().any(|c| classes::SHARED.contains(c))
                && engine == Engine::SerdeJsonPath
            {
                report.both_against.push(query.clone());
            }
            let class = candidates.first().copied();
            match class {
                Some(class) => *report.classified.entry((engine, class)).or_default() += 1,
                None => report.unexplained.push(Case {
                    engine,
                    kind,
                    query: query.clone(),
                    document: document.clone(),
                    ours: ours.clone(),
                    theirs,
                }),
            }
        }
    }
    report
}

/// The text of `doc`, compact or indented, on which `matches_slice`
/// disagrees with `matches` on `doc`, if any.
fn raw_disagreement(query: &str, doc: &Value) -> Option<String> {
    let path = rfc9535::JsonPath::compile(query).ok()?;
    let parsed = path.matches(doc).ok()?;
    for text in [
        serde_json::to_string(doc).ok()?,
        serde_json::to_string_pretty(doc).ok()?,
    ] {
        match path.matches_slice(text.as_bytes()) {
            Ok(raw) if raw == parsed => {}
            // More steps reading text: not a disagreement on the answer.
            Err(e) if e.kind() == rfc9535::ErrorKind::LimitExceeded => {}
            _ => return Some(text),
        }
    }
    None
}
