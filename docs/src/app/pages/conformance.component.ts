import { Component } from '@angular/core';

type Row = readonly string[];

@Component({
  selector: 'app-conformance',
  template: `
    <h2>Conformance</h2>

    <p>
      The crate implements RFC 9535 as written. Correctness is established three ways: the official
      compliance test suite, differential tests against the other Rust implementations, and a fuzz
      target, all run in CI on every push.
    </p>

    <h3>JSONPath Compliance Test Suite</h3>
    <p>
      The <a href="https://github.com/jsonpath-standard/jsonpath-compliance-test-suite" target="_blank" rel="noopener">suite</a>
      of the IETF JSONPath working group, pinned as a git submodule (commit <code>9c3681e</code>). For
      each test, the query must be refused if the suite says it is invalid; otherwise it must select the
      suite's values, in its order, with its normalized paths.
    </p>
    <table>
      <thead><tr><th>Crate</th><th>Passed</th></tr></thead>
      <tbody>
        @for (r of cts; track r[0]) {
          <tr><td>{{ r[0] }}</td><td><strong>{{ r[1] }}</strong></td></tr>
        }
      </tbody>
    </table>

    <h3>Differential tests</h3>
    <p>
      Generated queries (valid ones, ill-typed ones and random edits) run on generated documents with
      the three crates; their acceptance, nodelists, order and normalized paths are compared. Every
      difference must fall into a class checked against the RFC, each with a minimal witness, or the
      test fails: 300,000 cases on every push. Over 400,000 cases run locally (about 86&nbsp;% valid queries), <code>rfc9535</code> never
      panicked, and in every class below the other crate departs from the RFC.
    </p>
    <table>
      <thead><tr><th>Crate</th><th>Difference</th><th>RFC 9535</th><th>Witness</th></tr></thead>
      <tbody>
        @for (r of classes; track r[0] + r[1]) {
          <tr><td>{{ r[0] }}</td><td>{{ r[1] }}</td><td>{{ r[2] }}</td><td><code>{{ r[3] }}</code></td></tr>
        }
      </tbody>
    </table>

    <h3>Where the RFC leaves a choice</h3>
    <ul>
      <li>The order of an object's members is the order of <code>serde_json::Map</code>: sorted by name, or insertion order with its <code>preserve_order</code> feature.</li>
      <li>A number literal beyond the range of a double, such as <code>1e400</code>, is infinite, and compares as such.</li>
    </ul>

    <h3>Fuzzing</h3>
    <p>
      A cargo-fuzz target compiles and evaluates arbitrary queries on arbitrary documents, checking that
      <code>query</code>, <code>query_located</code> and <code>matches</code> agree and that every
      normalized path selects its node. Its corpus is seeded with the compliance suite.
    </p>
  `,
})
export class ConformanceComponent {
  protected readonly cts: Row[] = [
    ['rfc9535 0.1.0', '753 of 753'],
    ['serde_json_path 0.7.2', '745 of 753'],
    ['jsonpath-rust 1.0.13', '735 of 753'],
  ];

  protected readonly classes: Row[] = [
    ['both', 'blanks inside the brackets of a singular query accepted', '§2.3.5.1', '$[?@[ 0 ] == 1] is invalid'],
    ['both', '^ and $ treated as anchors', 'RFC 9485 §5', "search(@, '^a') looks for ^a"],
    ['both', 'patterns that are not I-Regexps accepted', '§2.4.6, §2.4.7', "search(@, '\\\\d') is false"],
    ['serde_json_path', 'blank space between segments refused', '§2.5', '$ ..a is valid'],
    ['serde_json_path', 'ordering of Nothing, arrays, objects, booleans', '§2.3.5.2.2', '@.x >= @.y is true when both are absent'],
    ['serde_json_path', 'negative index in a compared singular query', '§2.3.3.2', '@[-1] == 2 is true on [1, 2]'],
    ['jsonpath-rust', 'ill-typed function expressions accepted', '§2.4.3', '$[?length(@)] is invalid'],
    ['jsonpath-rust', 'blank space after . in a compared query', '§2.5.1.1', '@. a == 1 is invalid'],
    ['jsonpath-rust', 'count() of an empty nodelist', '§2.4.5', 'count(@.x) == 0 is true'],
    ['jsonpath-rust', 'filter inside an existence test', '§2.3.5.2', '$[?@[?@]] keeps [1]'],
    ['jsonpath-rust', 'order of a segment with several selectors', '§2.5.1.2', '$.*[1,0] on [[1,2],[3,4]] is [2,1,4,3]'],
  ];
}
