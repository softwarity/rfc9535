# Release Notes

## NEXT RELEASE

### Documentation

- Differential tests against `serde_json_path` and `jsonpath-rust` on
  generated queries and documents (the `compare` crate, run in CI): every
  difference is classified and checked against RFC 9535; the summary is in
  the README.
- Benchmarks with criterion (compile time, evaluation on a small and a
  medium document, the selector case) against the same crates.
- Releases go through `softwarity/release-flow`, publishing with crates.io
  Trusted Publishing.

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
