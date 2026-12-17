# Changelog

All notable changes to this crate are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the crate
follows [Semantic Versioning](https://semver.org/).

## Unreleased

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
