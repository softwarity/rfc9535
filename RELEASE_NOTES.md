# Release Notes

## NEXT RELEASE

---

## 0.1.4

Maintenance release: no change in the crate, only in its CI and its site.

---

## 0.1.3

Maintenance release: no change in the crate. It is now published by the run that tested the code, once the release is approved.

---

## 0.1.2

### Performance

- `matches_slice` skips strings much faster: past their first 16 bytes,
  the next quote or backslash is found with `memchr2`, with SIMD, and the
  control characters of a string read are checked 64 bytes at a time. On a
  64 KB body that is one long string, a query that skips it takes 1.2 µs
  instead of 15.2 µs (parse then `matches`: 5.8 µs), and a query that reads
  it 5.0 µs instead of 62 µs (5.6 µs). Bodies of short strings and of
  structured values take the same time as before. The results and the step
  count, a step per 64 bytes scanned, are unchanged.
- The `raw` feature depends on `memchr`, which `serde_json` already
  depends on: no crate is added.

---

## 0.1.1

### Security

A security audit found that the step budget did not bound all the work of
an evaluation, nor the memory of a compiled query. With the default limits,
a query and a document from an attacker could take seconds of CPU per
evaluation, or a 64 KiB query several gigabytes of memory. Fixed:

- The step budget now counts every piece of work in proportion to its
  time: each selector applied, each child examined by a descendant segment,
  each part of a filter's expression, each element of arrays and objects
  compared deeply (counted before they are set aside), strings compared or
  measured by their length, the subject of a regular expression byte by
  byte, and the elements and member names of normalized paths. A step is at
  most about a hundred nanoseconds: a million steps end within a fraction
  of a second.
- A query holds at most `Limits::max_regexes` distinct regular expressions
  (16 by default; beyond, `ErrorKind::TooManyRegexes`), and an evaluation
  compiles at most as many patterns taken from the document
  (`ErrorKind::LimitExceeded`), each costing ten thousand steps.
- The default `Limits::max_regex_size` goes from 1 MiB to 512 KiB, and the
  lazy DFA cache of each regular expression is capped at 64 KiB.
- `Limits::MAX_NESTING` goes from 128 to 64, the default: evaluation at the
  deepest nesting now fits a 2 MiB stack in unoptimized builds too.

### Fixed

- The depth of the nodes reached by comparing arrays and objects counts from
  the root, as for every other node, against `Limits::max_depth`.
- A filter on an empty array or object at the deepest allowed level no
  longer fails with `DocumentTooDeep`.
- A negation is no longer a level of nesting of its own: the parentheses or
  the function call it applies to count.
- An unterminated string is reported at its opening quote.

### Added

- Evaluation straight on JSON text, without building a `serde_json::Value`:
  `JsonPath::matches_slice`, with the `raw` feature. It reads only what the
  query needs and stops at the first node found: for one selector or a few
  on a message not parsed otherwise, 5 to 7 times faster than parsing then
  matching when the query reads a few fields. Same answers as `matches` on
  valid JSON; `ErrorKind::InvalidJson` when the part read is not JSON. The
  README and the documentation site say when to use which mode, and
  `JsonPath::prefers_raw` tells whether a query suits it: no descendant
  segment, no query from the root inside a filter.
- `Limits::with_max_regexes`, `Limits::max_regexes`,
  `Limits::DEFAULT_MAX_REGEXES`, `ErrorKind::TooManyRegexes`.
- `JsonPath` implements `Hash`.

### Tests

- Differential tests against `serde_json_path` and `jsonpath-rust` on
  generated queries and documents (the `compare` crate, run in CI): every
  difference is classified and checked against RFC 9535; the summary is in
  the README.
- Regression tests for the cases of the security audit.
- Benchmarks with criterion against the same crates.

### Build

- Releases go through `softwarity/release-flow`, publishing with crates.io
  Trusted Publishing; every GitHub Action is pinned by commit, and nothing
  is compiled in the job that holds the publishing credentials.

## 0.1.0

### Added

- JSONPath (RFC 9535) parser: the whole grammar, the well-typedness rules
  of the function extensions, errors with a kind and a byte position.
- Evaluator over `serde_json::Value`: name, wildcard, index, slice and
  filter selectors, child and descendant segments, comparisons, logical
  operators, existence tests, and the functions `length`, `count`, `match`,
  `search` and `value`.
- I-Regexp (RFC 9485) checked against its grammar and translated for the
  `regex` crate; literal patterns compiled once, with the query.
- `JsonPath::compile`, `compile_with`, `query`, `query_located`, `matches`,
  `with_limits`, `is_singular`; `NormalizedPath`, `PathElement`,
  `LocatedNode`; `Error`, `ErrorKind`; `Limits` on the query length, its
  nesting, the size of regular expressions, the steps of an evaluation and
  the depth of the document it reaches.
- The JSONPath Compliance Test Suite (all 753 tests, normalized paths
  included) and a fuzz target, run by CI.
