# rfc9535

[![crates.io](https://img.shields.io/crates/v/rfc9535.svg)](https://crates.io/crates/rfc9535)
[![docs.rs](https://img.shields.io/docsrs/rfc9535)](https://docs.rs/rfc9535)
[![CI](https://github.com/softwarity/rfc9535/actions/workflows/ci.yml/badge.svg)](https://github.com/softwarity/rfc9535/actions/workflows/ci.yml)
![MSRV 1.88](https://img.shields.io/badge/MSRV-1.88-orange)
![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)

JSONPath (RFC 9535) query engine for Rust, over `serde_json`: the whole
standard, compiled once and evaluated many times, safe on untrusted queries
and documents.

```toml
[dependencies]
rfc9535 = "0.1"
```

```rust
use rfc9535::JsonPath;
use serde_json::json;

// Compile once; the compiled query is Send + Sync + Clone, and cheap to share.
let path = JsonPath::compile("$.store.book[?@.price < 10].title")?;

let doc = json!({"store": {"book": [
    {"title": "Sayings of the Century", "price": 8.95},
    {"title": "Sword of Honour", "price": 12.99}
]}});

// The values selected, in order.
assert_eq!(path.query(&doc)?, [&json!("Sayings of the Century")]);

// The selector use case: does the query select anything? Stops at the first node.
assert!(path.matches(&doc)?);

// The values with their normalized paths (RFC 9535 §2.7).
for node in path.query_located(&doc)? {
    println!("{} = {}", node.path(), node.value()); // $['store']['book'][0]['title'] = "Sayings of the Century"
}
```

## API

| Item | What it does |
|---|---|
| `JsonPath::compile(&str)` | Parses and type-checks a query, with the default limits. |
| `JsonPath::compile_with(&str, Limits)` | The same, with other limits. |
| `JsonPath::query(&Value)` | The nodelist's values: `Vec<&Value>`, in order, duplicates included. |
| `JsonPath::query_located(&Value)` | The nodelist with normalized paths: `Vec<LocatedNode>`. |
| `JsonPath::matches(&Value)` | `true` if the nodelist is not empty; stops at the first node. |
| `JsonPath::with_limits(Limits)` | The same compiled query with other evaluation limits. |
| `JsonPath::is_singular()`, `source()` | Whether the query is a singular query; its text. |
| `NormalizedPath` | `Display` as `$['a'][0]`, `elements()`, `get(&Value)`, `to_json_pointer()`. |
| `Error`, `ErrorKind` | `kind()`, `position()` (byte offset in the query), `message()`. |
| `Limits` | Query length, nesting, regex size; evaluation steps and document depth. |

`JsonPath` also implements `FromStr`, `Display` (the query as written),
`Debug`, `Eq`. The crate re-exports `serde_json`.

## Conformance

`rfc9535` implements RFC 9535 and only it:

- **selectors**: name, wildcard, index, slice, filter;
- **segments**: child and descendant;
- **filter expressions**: comparisons (`==`, `!=`, `<`, `<=`, `>`, `>=`,
  numbers by value, arrays and objects deeply), logical `&&`, `||`, `!`,
  parentheses, existence tests;
- **function extensions**: `length`, `count`, `match`, `search`, `value`,
  with the type system of §2.4: a query that is not well-typed is refused
  at compile time;
- **I-Regexp** (RFC 9485) for `match` and `search`: patterns are checked
  against its grammar and translated, so that `.` does not match a line
  break, `^` and `$` are ordinary characters, and `\d`, `\w`, back-references
  or lookarounds are not accepted. An invalid pattern makes the function
  false, as the RFC requires;
- **normalized paths** (§2.7) for every node selected.

It passes **all 753 tests** of the
[JSONPath Compliance Test Suite](https://github.com/jsonpath-standard/jsonpath-compliance-test-suite)
(commit `9c3681e`, a git submodule run by CI), checking the values, their
order, and their normalized paths. Invalid queries are rejected with the
byte position of the problem; no invalid query is accepted.

Where the RFC leaves a choice:

- the order of an object's members is the order of `serde_json::Map`:
  sorted by name, or insertion order with the `preserve_order` feature of
  `serde_json`;
- numbers compare by mathematical value: integers exactly (beyond 2^53 too),
  an integer and a double without rounding; a literal beyond the range of
  a double, such as `1e400`, is infinite.

## Untrusted input

No query and no document makes this crate panic; it has no `unsafe` code
(`#![forbid(unsafe_code)]`) and is fuzzed. Everything is bounded by
`Limits`, with defaults safe for a server:

| Limit | Default | When exceeded |
|---|---|---|
| query length | 64 KiB | `ErrorKind::TooLong` at compile time |
| nesting of filters, parentheses, function calls | 64 (at most 128) | `ErrorKind::TooDeep` at compile time |
| compiled regular expression | 1 MiB each | the pattern counts as invalid: `match`/`search` are false |
| evaluation steps | 1,000,000 | `ErrorKind::LimitExceeded` |
| document depth reached | 512 | `ErrorKind::DocumentTooDeep` |

A step is a node added to a nodelist, a node visited by a descendant
segment, a filter test, a pair of values compared inside arrays or objects,
or a thousand for a regular expression compiled during evaluation.
Regular expressions written in the query are compiled once, with the query,
and shared by its clones; patterns taken from the document are compiled
once per evaluation. Evaluation recurses only on the nesting of filters,
never on the length of the query or the depth of the document.

## Dependencies

`serde_json` and `regex` (without `aho-corasick`: only the `std`,
`unicode-gencat` and `perf-*` features but `perf-literal`), nothing else.

## Minimum supported Rust version

Rust 1.88, edition 2024. Raising it is not a breaking change.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.
