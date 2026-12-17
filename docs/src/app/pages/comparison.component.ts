import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';

/** yes · partly · no. */
type Mark = 'yes' | 'part' | 'no';

interface Feature {
  name: string;
  /** rfc9535, serde_json_path, jsonpath-rust. */
  marks: [Mark, Mark, Mark];
  note?: string;
}

type Row = readonly string[];

@Component({
  selector: 'app-comparison',
  imports: [RouterLink],
  template: `
    <h2>rfc9535 and the other crates</h2>
    <p>
      The Rust crates that implement RFC 9535 besides this one are
      <a href="https://crates.io/crates/serde_json_path" target="_blank" rel="noopener">serde_json_path</a> 0.7.2 and
      <a href="https://crates.io/crates/jsonpath-rust" target="_blank" rel="noopener">jsonpath-rust</a> 1.0.13. What
      each covers of the standard, what it offers, how it behaves on hostile input, the memory it takes,
      and what it brings along. Every figure below is measured by the
      <code>compare</code> crate of the repository; the best of each row is in green.
    </p>

    <h3>The standard</h3>
    <table>
      <thead>
        <tr><th></th><th class="num">rfc9535</th><th class="num">serde_json_path</th><th class="num">jsonpath-rust</th></tr>
      </thead>
      <tbody>
        <tr>
          <td>Compliance test suite (753 tests)</td>
          <td class="num best">753 / 753</td><td class="num">745 / 753</td><td class="num">735 / 753</td>
        </tr>
        <tr>
          <td>Departures from RFC 9535 found by the differential tests</td>
          <td class="num best">0</td><td class="num">6 kinds</td><td class="num">8 kinds</td>
        </tr>
      </tbody>
    </table>
    <p>
      The kinds of departures, each checked against the RFC with a minimal example, are listed on the
      <a routerLink="/conformance">Conformance</a> page.
    </p>

    <h3>Features</h3>
    <table>
      <thead>
        <tr><th></th><th>rfc9535</th><th>serde_json_path</th><th>jsonpath-rust</th></tr>
      </thead>
      <tbody>
        @for (f of features; track f.name) {
          <tr>
            <td>{{ f.name }}@if (f.note) {<br /><small>{{ f.note }}</small>}</td>
            @for (m of f.marks; track $index) {
              <td [class]="'mark ' + m">{{ label[m] }}</td>
            }
          </tr>
        }
      </tbody>
    </table>

    <h3>Hostile input</h3>
    <p>
      A query and a document from a client, on a thread with the usual 2&nbsp;MiB stack, with each crate's
      defaults. Each case runs in a process of its own, stopped after 20&nbsp;s. A crash here is a stack
      overflow, which aborts the whole process: a server cannot catch it.
    </p>
    <table>
      <thead>
        <tr><th>Case</th><th>rfc9535</th><th>serde_json_path</th><th>jsonpath-rust</th></tr>
      </thead>
      <tbody>
        @for (r of hostile; track r[0]) {
          <tr>
            <td>{{ r[0] }}</td>
            @for (t of r.slice(1); track $index; let i = $index) {
              <td [class.best]="safest(r)[i]">{{ t }}</td>
            }
          </tr>
        }
      </tbody>
    </table>
    <p>
      rfc9535 stops each case on one of its <a routerLink="/safety">limits</a> and returns an error, or
      refuses the query. That is a choice: the 64&nbsp;KB query of distinct patterns is valid JSONPath,
      and rfc9535 refuses it by default (more than 16 regular expressions), where the others take
      seconds over it. The limits are settable.
    </p>

    <h3>Memory</h3>
    <p>Counted by a global allocator, for three queries on RFC 9535's bookstore with 1000 books:</p>
    <ul>
      @for (q of queries; track q[0]) {
        <li>{{ q[0] }}: <code>{{ q[1] }}</code></li>
      }
    </ul>
    <p>Bytes a compiled query keeps:</p>
    <table>
      <thead>
        <tr><th>Query</th><th class="num">rfc9535</th><th class="num">serde_json_path</th><th class="num">jsonpath-rust</th></tr>
      </thead>
      <tbody>
        @for (r of compiled; track r[0]) {
          <tr>
            <td>{{ r[0] }}</td>
            @for (t of r.slice(1); track $index; let i = $index) {
              <td class="num" [class.best]="smallest(r)[i]">{{ t }}</td>
            }
          </tr>
        }
      </tbody>
    </table>
    <p>
      rfc9535 keeps more: it compiles the regular expressions with the query, once, where the others
      compile them as they evaluate. Bytes allocated by one evaluation on the medium document (150&nbsp;KB,
      the query compiled before), and the number of allocations:
    </p>
    <table>
      <thead>
        <tr><th>Query</th><th class="num">rfc9535</th><th class="num">serde_json_path</th><th class="num">jsonpath-rust</th></tr>
      </thead>
      <tbody>
        @for (r of evaluated; track r[0]) {
          <tr>
            <td>{{ r[0] }}</td>
            @for (t of r.slice(1); track $index; let i = $index) {
              <td class="num" [class.best]="smallest(r)[i]">{{ t }}</td>
            }
          </tr>
        }
      </tbody>
    </table>
    <p>
      And on the JSON text of the same document, the selector case: parsing it into a
      <code>serde_json::Value</code> then <code>matches</code> allocates 739&nbsp;KB in 8,022 allocations;
      <code>matches_slice</code> 1.1&nbsp;KB in 10 (<a routerLink="/modes">Two modes</a>).
    </p>

    <h3>Speed</h3>
    <p>
      rfc9535 is the fastest on every query measured, to compile and to evaluate, on small and medium
      documents: see <a routerLink="/performance">Performance</a>.
    </p>

    <h3>What comes along</h3>
    <table>
      <thead>
        <tr><th></th><th>rfc9535</th><th>serde_json_path</th><th>jsonpath-rust</th></tr>
      </thead>
      <tbody>
        @for (r of project; track r[0]) {
          <tr>
            <td>{{ r[0] }}</td>
            @for (t of r.slice(1, 4); track $index; let i = $index) {
              <td [class.best]="r[4] === '' + i">{{ t }}</td>
            }
          </tr>
        }
      </tbody>
    </table>
  `,
})
export class ComparisonComponent {
  protected readonly label: Record<Mark, string> = { yes: '✓', part: 'partly', no: '—' };

  protected readonly features: Feature[] = [
    {
      name: 'The whole RFC 9535, its type rules included',
      marks: ['yes', 'part', 'part'],
      note: 'see the departures on the Conformance page',
    },
    { name: 'I-Regexp (RFC 9485) for match() and search()', marks: ['yes', 'no', 'no'], note: '^ and $ are characters; \\d and the like are not I-Regexp' },
    { name: 'Normalized paths of the nodes selected', marks: ['yes', 'yes', 'yes'] },
    { name: 'Compiled once, Send + Sync + Clone', marks: ['yes', 'yes', 'yes'] },
    { name: 'Errors with the position in the query', marks: ['yes', 'yes', 'yes'] },
    { name: 'A match that stops at the first node', marks: ['yes', 'no', 'no'] },
    { name: 'Evaluation straight on JSON text, without parsing it', marks: ['yes', 'no', 'no'] },
    { name: 'Bounds on time, memory, depth and nesting, settable', marks: ['yes', 'no', 'part'], note: 'jsonpath-rust: query nesting, at 128' },
    { name: 'Function extensions of your own', marks: ['no', 'yes', 'no'], note: 'beyond the five of the RFC' },
    { name: 'No unsafe code', marks: ['yes', 'yes', 'yes'], note: 'forbidden by rfc9535 and serde_json_path; none in jsonpath-rust' },
  ];

  protected readonly hostile: Row[] = [
    ['$[?$..a] on 20,000 elements (quadratic)', '2 ms: step limit', '2.3 s', 'still running after 20 s'],
    ['A 64 KB query of 2,000 distinct match() patterns', '34 ms: refused', '5.6 s', '5.2 s'],
    ['search() with [ab]*a[ab]{20}c on 20 strings of 1 MB', '0.1 ms: step limit', '2.5 s', '2.3 s'],
    ['A query of 20,000 nested parentheses', '0.02 ms: refused', 'crashes', '0.003 ms: refused'],
    ['$..a on a document 100,000 arrays deep', '0.02 ms: depth limit', 'crashes', 'crashes'],
  ];

  protected readonly queries: Row[] = [
    ['A path', '$.store.book[2].title'],
    ['A filter', "$.store.book[?@.price < 10 && @.category == 'fiction'].title"],
    ['Functions', "$.store.book[?search(@.author, 'Auth') && length(@.title) > 14].price"],
  ];

  protected readonly compiled: Row[] = [
    ['A path', '739 B', '398 B', '230 B'],
    ['A filter', '1.7 KB', '1.3 KB', '874 B'],
    ['Functions', '4.8 KB', '2.0 KB', '821 B'],
  ];

  protected readonly evaluated: Row[] = [
    ['A path', '0 B, 0', '272 B, 10', '200 B, 12'],
    ['A filter', '24 KB, 16', '17.6 KB, 371', '96 KB, 4,870'],
    ['Functions', '96 KB, 21', '22.5 MB, 192,015', '6.1 MB, 75,954'],
  ];

  /** The last column: the index of the best, if any. */
  protected readonly project: Row[] = [
    ['Runtime dependencies (crates)', '8', '24', '25', '0'],
    ['License', 'MIT OR Apache-2.0', 'MIT', 'MIT', ''],
    ['Minimum supported Rust version', '1.88, stated and tested', 'not stated', 'not stated', '0'],
    ['Edition', '2024', '2021', '2021', ''],
  ];

  /** The fastest of a row of outcomes: those that end within a second. */
  protected safest(r: Row): boolean[] {
    return r.slice(1).map((t) => /^[\d.]+ ms/.test(t));
  }

  /** The smallest of a row of sizes, read as numbers of bytes. */
  protected smallest(r: Row): boolean[] {
    const bytes = r.slice(1).map((t) => {
      const m = /([\d.,]+)\s*(B|KB|MB|GB)/.exec(t);
      if (!m) {
        return Number.POSITIVE_INFINITY;
      }
      const scale: Record<string, number> = { B: 1, KB: 1024, MB: 1 << 20, GB: 1 << 30 };
      return parseFloat(m[1].replace(',', '')) * scale[m[2]];
    });
    const best = Math.min(...bytes);
    return bytes.map((b) => b <= best * 1.05);
  }

}
