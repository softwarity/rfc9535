# rfc9535

[![crates.io](https://img.shields.io/crates/v/rfc9535.svg)](https://crates.io/crates/rfc9535)
[![docs.rs](https://img.shields.io/docsrs/rfc9535)](https://docs.rs/rfc9535)
[![CI](https://github.com/softwarity/rfc9535/actions/workflows/ci.yml/badge.svg)](https://github.com/softwarity/rfc9535/actions/workflows/ci.yml)
![MSRV 1.88](https://img.shields.io/badge/MSRV-1.88-orange)
![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue)

JSONPath (RFC 9535) query engine for Rust, over `serde_json`: the whole
standard, compiled once and evaluated many times, safe on untrusted queries
and documents.

Documentation: **[softwarity.github.io/rfc9535](https://softwarity.github.io/rfc9535/)**,
and the API reference on [docs.rs](https://docs.rs/rfc9535).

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
| `JsonPath::matches_slice(&[u8])` | The same on JSON text, without parsing it (`raw` feature). |
| `JsonPath::prefers_raw()` | Whether the query suits `matches_slice` (`raw` feature). |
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

## Differential tests

The `compare` crate of this repository runs generated queries on generated
documents with `rfc9535`, [`serde_json_path`](https://crates.io/crates/serde_json_path)
0.7.2 and [`jsonpath-rust`](https://crates.io/crates/jsonpath-rust) 1.0.13,
the other Rust crates that implement RFC 9535, and compares what they
accept and select, in order, with normalized paths. CI runs 300,000
cases on every push and fails on any difference that is not classified
below; each class has a minimal witness, checked too. Over 400,000 cases
run locally (four seeds, about 86 % valid queries), `rfc9535` never panicked, and every difference falls
into one of these classes, in each of which the other crate departs from
the RFC:

| Crate | Difference | RFC 9535 | Witness |
|---|---|---|---|
| both | blanks inside the brackets of a singular query accepted | §2.3.5.1, CTS | `$[?@[ 0 ] == 1]` is invalid |
| both | `^` and `$` treated as anchors | RFC 9485 §5, CTS | `search(@, '^a')` looks for `^a` |
| both | patterns that are not I-Regexps accepted (`\d`) | §2.4.6, §2.4.7 | `search(@, '\\d')` is false |
| serde_json_path | blank space between segments refused | §2.5 `*(S segment)` | `$ ..a` is valid |
| serde_json_path | ordering of Nothing, arrays, objects, booleans | §2.3.5.2.2, Table 11 | `@.x >= @.y` is true when both are absent; `[2] > [1]` is false |
| serde_json_path | negative index in a compared singular query | §2.3.3.2 | `@[-1] == 2` is true on `[1, 2]` |
| jsonpath-rust | ill-typed function expressions accepted | §2.4.3, CTS | `$[?length(@)]`, `length(@.*)` are invalid |
| jsonpath-rust | blank space after `.` in a compared query | §2.5.1.1 | `@. a == 1` is invalid |
| jsonpath-rust | `count()` of an empty nodelist | §2.4.5 | `count(@.x) == 0` is true |
| jsonpath-rust | filter inside an existence test | §2.3.5.2 | `$[?@[?@]]` keeps `[1]` |
| jsonpath-rust | order of a segment with several selectors | §2.5.1.2, §2.5.2.2, CTS | `$.*[1,0]` on `[[1,2],[3,4]]` is `[2,1,4,3]` |

On the compliance test suite, `serde_json_path` passes 745 of 753 tests and
`jsonpath-rust` 735 of 753, failing on the classes above.

## Performance

Criterion benchmarks of the `compare` crate (`cargo bench -p rfc9535-compare`),
on an Apple M5 Max, Rust 1.100, medians; queries are compiled once before
an evaluation is measured, and every crate selects the same nodes. The small
document is RFC 9535's Figure 1 (600 bytes), the medium one the same store
with 1000 books (150 KB).

| | rfc9535 | serde_json_path | jsonpath-rust |
|---|---|---|---|
| compile `$.store.book[2].title` | **138 ns** | 630 ns | 2.6 µs |
| compile `$.store.book[?@.price < 10 && @.category == 'fiction'].title` | **425 ns** | 2.2 µs | 6.5 µs |
| compile, with `search()` and `length()` | **1.8 µs** | 4.6 µs | 8.3 µs |
| small: `$.store.book[2].title` | **43 ns** | 161 ns | 296 ns |
| small: `$.store.book[*].author` | **124 ns** | 203 ns | 772 ns |
| small: `$..price` | **269 ns** | 356 ns | 3.9 µs |
| small: filter | **257 ns** | 316 ns | 1.1 µs |
| small: `search()` and `length()` | **354 ns** | 29.7 µs | 5.7 µs |
| medium: `$.store.book[2].title` | **46 ns** | 168 ns | 322 ns |
| medium: `$.store.book[*].author` | **11.9 µs** | 17.8 µs | 139 µs |
| medium: `$..price` | **31.1 µs** | 48.0 µs | 817 µs |
| medium: filter | **29.7 µs** | 34.8 µs | 179 µs |
| medium: `search()` and `length()` | **72.8 µs** | 7.53 ms | 1.86 ms |
| medium: does the filter select anything? | **163 ns** (`matches`) | 28.2 µs | 144 µs |

Regular expressions written in the query are compiled with it, once;
`matches` stops at the first node. Parsing the medium document into a
`serde_json::Value` takes 417 µs, more than any of these queries: hence the
second mode below.

### Hostile input and memory

Measured by `cargo run --release -p rfc9535-compare --bin comparison`, on a
thread with a 2 MiB stack, each crate with its defaults, each case in a
process of its own stopped after 20 s:

| Case | rfc9535 | serde_json_path | jsonpath-rust |
|---|---|---|---|
| `$[?$..a]` on 20,000 elements (quadratic) | **2 ms: step limit** | 2.3 s | still running after 20 s |
| a 64 KB query of 2,000 distinct `match()` patterns | **34 ms: refused** | 5.6 s | 5.2 s |
| `search()` with `[ab]*a[ab]{20}c` on 20 strings of 1 MB | **0.1 ms: step limit** | 2.5 s | 2.3 s |
| a query of 20,000 nested parentheses | **refused** | stack overflow | **refused** |
| `$..a` on a document 100,000 arrays deep | **depth limit** | stack overflow | stack overflow |

Memory, counted by a global allocator, for one evaluation on the medium
document: with `search()` and `length()`, rfc9535 allocates 96 KB in 21
allocations, serde_json_path 22.5 MB in 192,015 and jsonpath-rust 6.1 MB in
75,954; on the selector case, `matches_slice` allocates 1.1 KB where parsing
then matching allocates 739 KB. A compiled query of rfc9535 keeps a little
more (0.7 to 4.8 KB here), since it holds its regular expressions compiled.
The full comparison, features included, is on the
[documentation site](https://softwarity.github.io/rfc9535/#/comparison).

## Two modes: a parsed value, or the JSON text

`matches` evaluates a query on a `serde_json::Value`. With the `raw`
feature, `matches_slice` evaluates it straight on the JSON text, without
building the value: it reads only what the query needs, skips the rest, and
stops at the first node found.

```toml
rfc9535 = { version = "0.1", features = ["raw"] }
```

```rust
let selector = JsonPath::compile("$[?@.type == 'order']")?;
if selector.matches_slice(body)? { /* deliver */ }
```

For valid JSON, both give the same answer (the compliance suite and the
differential tests check it). For invalid JSON, `matches_slice` fails with
`ErrorKind::InvalidJson` when the part it reads is not JSON; it does not
check the values it skips beyond their brackets and quotes, so its answer on
an invalid text is otherwise unspecified. Validate the text elsewhere if
that matters.

Parse then `matches`, against `matches_slice`, on messages made of a header
and a list of items (same machine, medians):

| Query | 1 KB | 10 KB | 100 KB | 1 MB |
|---|---|---|---|---|
| the header, by a field: `$[?@.type == 'order']` | **0.75 µs** / 4.0 µs | **5.1 µs** / 34 µs | **49 µs** / 350 µs | **0.50 ms** / 3.5 ms |
| a filter on every item: `$.items[?@.qty > 1000]` | **2.5 µs** / 4.1 µs | **22 µs** / 36 µs | **215 µs** / 372 µs | **2.2 ms** / 3.7 ms |
| a descendant segment: `$..[?@.sku == 'none']` | 10.4 µs / **5.5 µs** | 89 µs / **46 µs** | 0.85 ms / **0.47 ms** | 8.6 ms / **4.7 ms** |

(`matches_slice` / parse then `matches`.) With several selectors on the
same 100 KB message, reading the text once per selector against parsing it
once: 1 selector 49 µs / 338 µs, 4 selectors 239 µs / 340 µs, 8 selectors
502 µs / 494 µs, 16 selectors 931 µs / 552 µs.

Strings skipped are scanned with SIMD (`memchr`), at several bytes per
cycle. On 64 KB bodies made of strings, after a small header: one long
string, `$[?@.type == 'order']` **1.2 µs** / 5.8 µs, and
`$..[?@ == 'none']`, which reads the string, **5.0 µs** / 5.6 µs; 6,000
short strings, **20 µs** / 131 µs and 240 µs / **207 µs**.

**Which to use:**

- **One selector, or a few (up to about six), on a text not parsed
  otherwise**: `matches_slice`. It is 5 to 7 times faster when the query
  looks at a few fields, about 1.7 times when it reads a whole array.
- **Many selectors on the same text**, or a text you parse anyway: parse it
  once and use `matches` for each; each `matches_slice` reads the text
  again.
- **Descendant segments (`..`), and filters that refer to the root (`$`)
  for each element**: `matches` on a parsed value. On text they read the
  same bytes again and again: descendants about 1.8 times slower, and
  `$.items[?@.qty > $.total]` on 100 KB 73 ms against 0.54 ms, beyond the
  default step budget. `JsonPath::prefers_raw()` tells, at compile time,
  whether a query is free of both.
- **Small messages (about 1 KB)**: either; the difference is a few
  microseconds.
- **The selected values themselves, or their paths**: `query` and
  `query_located`, on a parsed value.

Reading the text costs a step per 64 bytes scanned, so a query may need
more of its step budget with `matches_slice`.

A rule for a selector, per message:

```rust
let parse = body_is_parsed
    || body.len() <= 1024
    || selectors.len() > 6
    || !selectors.iter().all(JsonPath::prefers_raw);
```

then `matches` on the parsed value for each selector, or `matches_slice` on
the bytes for each.

## Untrusted input

No query and no document makes this crate panic; it has no `unsafe` code
(`#![forbid(unsafe_code)]`) and is fuzzed. Everything is bounded by
`Limits`, with defaults safe for a server: whatever the query and the
document, an evaluation ends within a fraction of a second, and a compiled
query holds a few megabytes at most.

| Limit | Default | When exceeded |
|---|---|---|
| query length | 64 KiB | `ErrorKind::TooLong` at compile time |
| nesting of filters, parentheses, function calls | 64, the most | `ErrorKind::TooDeep` at compile time |
| distinct regular expressions | 16 per query, 16 per evaluation from the document | `ErrorKind::TooManyRegexes` at compile time, `LimitExceeded` when evaluating |
| compiled regular expression | 512 KiB each | the pattern counts as invalid: `match`/`search` are false |
| evaluation steps | 1,000,000 | `ErrorKind::LimitExceeded` |
| document depth reached | 512 | `ErrorKind::DocumentTooDeep` |

The step budget counts every piece of work in proportion to its time, so
that a step is at most about a hundred nanoseconds: a selector applied, a
node added to a nodelist, a child examined by a descendant segment, each
part of a filter's expression, each element of arrays and objects compared
deeply, 64 bytes of a string compared or measured, a byte of a string
matched by a regular expression, the elements and member names of
normalized paths, and ten thousand for a regular expression compiled from
the document. The lazy DFA of each regular expression keeps at most 64 KiB
of cache. Evaluation recurses only on the nesting of filters, parentheses
and function calls, never on the length of the query or the depth of the
document, and fits a 2 MiB thread stack.

An evaluation stopped by a limit returns an error, not an empty nodelist:
a selector should treat it as no match, and log it.

## Dependencies

`serde_json` and `regex` (without `aho-corasick`: only the `std`,
`unicode-gencat` and `perf-*` features but `perf-literal`), and, with the
`raw` feature, `memchr`, which `serde_json` already depends on; nothing
else.

## Minimum supported Rust version

Rust 1.88, edition 2024. Raising it is not a breaking change.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT license](LICENSE-MIT) at your option.
