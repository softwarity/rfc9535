import { Component } from '@angular/core';

type Row = readonly string[];

@Component({
  selector: 'app-performance',
  template: `
    <h2>Performance</h2>

    <p>
      Criterion benchmarks of the repository's <code>compare</code> crate
      (<code>cargo bench -p rfc9535-compare</code>), medians on an Apple M5 Max with Rust 1.100. Queries
      are compiled once before an evaluation is measured, and the three crates select the same nodes.
      The small document is RFC 9535's bookstore (600 bytes); the medium one is the same store with 1000
      books (150 KB). The fastest of each row is in bold.
    </p>

    @for (b of benches; track b.title) {
      <h3>{{ b.title }}</h3>
      <table>
        <thead><tr><th>Query</th><th>rfc9535</th><th>serde_json_path 0.7.2</th><th>jsonpath-rust 1.0.13</th></tr></thead>
        <tbody>
          @for (r of b.rows; track r[0]) {
            <tr><td><code>{{ r[0] }}</code></td><td><strong>{{ r[1] }}</strong></td><td>{{ r[2] }}</td><td>{{ r[3] }}</td></tr>
          }
        </tbody>
      </table>
    }

    <div class="callout">
      <strong>For a broker, the cost per message is parsing.</strong> Parsing the medium document into a
      <code>serde_json::Value</code> takes 375&nbsp;µs; deciding whether a filter matches it, 0.16&nbsp;µs.
      Parse each message once and evaluate every selector on the same <code>Value</code>. Only
      validating the text takes 112&nbsp;µs: evaluating straight on the bytes could save at most the
      difference, and is not implemented.
    </div>

    <h3>What makes it fast</h3>
    <ul>
      <li>Regular expressions written in the query are compiled with it, once, and shared by its clones; the others recompile patterns as they evaluate.</li>
      <li><code>matches</code> stops at the first node; existence tests in filters stop at the first node too, and <code>value()</code> at the second.</li>
      <li>Singular queries in comparisons walk straight to their node, without building a nodelist.</li>
      <li>Normalized paths are only built for <code>query_located</code>, from parent links kept during the evaluation.</li>
    </ul>
  `,
})
export class PerformanceComponent {
  private static readonly filter = "$.store.book[?@.price < 10 && @.category == 'fiction'].title";
  private static readonly functions = "$.store.book[?search(@.author, 'Tolk') || length(@.title) > 20].price";

  protected readonly benches: { title: string; rows: Row[] }[] = [
    {
      title: 'Compile',
      rows: [
        ['$.store.book[2].title', '141 ns', '586 ns', '2.55 µs'],
        ['$.store.book[*].author', '133 ns', '457 ns', '2.03 µs'],
        ['$..price', '67 ns', '183 ns', '882 ns'],
        [PerformanceComponent.filter, '395 ns', '2.16 µs', '7.19 µs'],
        [PerformanceComponent.functions, '1.81 µs', '4.12 µs', '8.11 µs'],
      ],
    },
    {
      title: 'Evaluate, small document',
      rows: [
        ['$.store.book[2].title', '52 ns', '147 ns', '614 ns'],
        ['$.store.book[*].author', '188 ns', '454 ns', '1.15 µs'],
        ['$..price', '270 ns', '402 ns', '3.88 µs'],
        [PerformanceComponent.filter, '277 ns', '316 ns', '1.27 µs'],
        [PerformanceComponent.functions, '403 ns', '44.8 µs', '16.2 µs'],
      ],
    },
    {
      title: 'Evaluate, medium document',
      rows: [
        ['$.store.book[2].title', '91 ns', '992 ns', '1.37 µs'],
        ['$.store.book[*].author', '59.5 µs', '94.7 µs', '657 µs'],
        ['$..price', '95.7 µs', '214 µs', '1.22 ms'],
        [PerformanceComponent.filter, '43.2 µs', '51.0 µs', '195 µs'],
        [PerformanceComponent.functions, '62.7 µs', '9.20 ms', '2.14 ms'],
      ],
    },
    {
      title: 'Does the filter select anything? (medium document)',
      rows: [["$.store.book[?@.price < 10 && @.category == 'fiction']", '162 ns', '32.6 µs', '195 µs']],
    },
  ];
}
