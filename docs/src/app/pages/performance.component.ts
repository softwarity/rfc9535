import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';
import { fastest } from '../best';

type Row = readonly string[];

@Component({
  selector: 'app-performance',
  imports: [RouterLink],
  template: `
    <h2>Performance</h2>

    <p>
      Criterion benchmarks of the repository's <code>compare</code> crate
      (<code>cargo bench -p rfc9535-compare</code>), medians on an Apple M5 Max with Rust 1.100. Queries
      are compiled once before an evaluation is measured, and the three crates select the same nodes.
      The small document is RFC 9535's bookstore (600 bytes); the medium one is the same store with 1000
      books (150 KB). The fastest of each row is in green, with any within 5&nbsp;% of it.
    </p>

    @for (b of benches; track b.title) {
      <h3>{{ b.title }}</h3>
      <table>
        <thead><tr><th>Query</th><th class="num">rfc9535</th><th class="num">serde_json_path 0.7.2</th><th class="num">jsonpath-rust 1.0.13</th></tr></thead>
        <tbody>
          @for (r of b.rows; track r[0]) {
            <tr>
              <td><code>{{ r[0] }}</code></td>
              @for (t of r.slice(1); track $index; let i = $index) {
                <td class="num" [class.best]="best(r)[i]">{{ t }}</td>
              }
            </tr>
          }
        </tbody>
      </table>
    }

    <div class="callout">
      <strong>For a broker, the cost per message is parsing.</strong> Parsing the medium document into a
      <code>serde_json::Value</code> takes 417&nbsp;µs; deciding whether a filter matches it, 0.16&nbsp;µs.
      With one selector or a few, <code>matches_slice</code> evaluates straight on the bytes and saves
      most of the parse; with many, parse once and evaluate every selector on the same
      <code>Value</code>: see <a routerLink="/modes">Two modes</a>.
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
  protected best(r: Row): boolean[] {
    return fastest(r.slice(1));
  }

  private static readonly filter = "$.store.book[?@.price < 10 && @.category == 'fiction'].title";
  private static readonly functions = "$.store.book[?search(@.author, 'Tolk') || length(@.title) > 20].price";

  protected readonly benches: { title: string; rows: Row[] }[] = [
    {
      title: 'Compile',
      rows: [
        ['$.store.book[2].title', '138 ns', '630 ns', '2.6 µs'],
        ['$.store.book[*].author', '146 ns', '508 ns', '2.8 µs'],
        ['$..price', '66 ns', '207 ns', '939 ns'],
        [PerformanceComponent.filter, '425 ns', '2.2 µs', '6.5 µs'],
        [PerformanceComponent.functions, '1.8 µs', '4.6 µs', '8.3 µs'],
      ],
    },
    {
      title: 'Evaluate, small document',
      rows: [
        ['$.store.book[2].title', '43 ns', '161 ns', '296 ns'],
        ['$.store.book[*].author', '124 ns', '203 ns', '772 ns'],
        ['$..price', '269 ns', '356 ns', '3.9 µs'],
        [PerformanceComponent.filter, '257 ns', '316 ns', '1.1 µs'],
        [PerformanceComponent.functions, '354 ns', '29.7 µs', '5.7 µs'],
      ],
    },
    {
      title: 'Evaluate, medium document',
      rows: [
        ['$.store.book[2].title', '46 ns', '168 ns', '322 ns'],
        ['$.store.book[*].author', '11.9 µs', '17.8 µs', '139 µs'],
        ['$..price', '31.1 µs', '48.0 µs', '817 µs'],
        [PerformanceComponent.filter, '29.7 µs', '34.8 µs', '179 µs'],
        [PerformanceComponent.functions, '72.8 µs', '7.53 ms', '1.86 ms'],
      ],
    },
    {
      title: 'Does the filter select anything? (medium document)',
      rows: [["$.store.book[?@.price < 10 && @.category == 'fiction']", '163 ns', '28.2 µs', '144 µs']],
    },
  ];
}
