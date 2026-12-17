import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';

type Row = readonly string[];

@Component({
  selector: 'app-modes',
  imports: [CodeComponent],
  template: `
    <h2>Two modes: a parsed value, or the JSON text</h2>

    <p>
      <code>matches</code>, <code>query</code> and <code>query_located</code> evaluate a query on a
      <code>serde_json::Value</code>. With the <code>raw</code> feature, <code>matches_slice</code>
      evaluates it straight on the JSON text, without building the value: it reads only what the query
      needs, skips the rest, and stops at the first node found.
    </p>

    <app-code lang="toml" [code]="install" />
    <app-code lang="rust" [code]="example" />

    <h3>Which to use</h3>
    <table>
      <thead><tr><th>Situation</th><th>Use</th><th>Why</th></tr></thead>
      <tbody>
        @for (r of rules; track r[0]) {
          <tr><td>{{ r[0] }}</td><td><code>{{ r[1] }}</code></td><td>{{ r[2] }}</td></tr>
        }
      </tbody>
    </table>

    <div class="callout">
      <strong>A rule for a broker.</strong> If the body is parsed anyway, or about 1 KB or less, use
      <code>matches</code>. Otherwise, when at most about six selectors apply and all of them
      <code>prefers_raw()</code>, use <code>matches_slice</code> on the bytes for each; else parse once
      and use <code>matches</code> for each.
    </div>
    <app-code lang="rust" [code]="rule" />
    <p>
      <code>JsonPath::prefers_raw()</code>, computed when the query is compiled, is true when the query
      has no descendant segment and no query from the root (<code>$</code>) inside a filter: those read
      the text again and again. On 100&nbsp;KB, <code>{{ rootQuery }}</code> takes 73&nbsp;ms with
      <code>matches_slice</code>, beyond the default step budget, against 0.54&nbsp;ms parsed.
    </p>

    <h3>Measured</h3>
    <p>
      Parse then <code>matches</code>, against <code>matches_slice</code>, on messages made of a header and
      a list of items. Criterion medians on an Apple M5 Max; the faster of each pair in bold.
    </p>
    <table>
      <thead><tr><th>Query</th><th>1 KB</th><th>10 KB</th><th>100 KB</th><th>1 MB</th></tr></thead>
      <tbody>
        @for (r of measures; track r[0]) {
          <tr>
            <td><code>{{ r[0] }}</code></td>
            @for (cell of r.slice(1); track $index) {
              <td [innerHTML]="cell"></td>
            }
          </tr>
        }
      </tbody>
    </table>
    <p>
      Several selectors on the same 100 KB message: reading the text once per selector, against parsing
      it once.
    </p>
    <table>
      <thead><tr><th>Selectors</th><th>matches_slice</th><th>parse + matches</th></tr></thead>
      <tbody>
        @for (r of selectors; track r[0]) {
          <tr><td>{{ r[0] }}</td><td [innerHTML]="r[1]"></td><td [innerHTML]="r[2]"></td></tr>
        }
      </tbody>
    </table>

    <h3>Invalid JSON</h3>
    <p>
      For valid JSON, both modes give the same answer: the compliance suite and the differential tests run
      both, compact and indented. For invalid JSON, <code>matches_slice</code> fails with
      <code>ErrorKind::InvalidJson</code> when the part it reads is not JSON (strings, numbers, literals,
      and the punctuation of the arrays and objects it walks through). The values it skips are scanned for
      their brackets and quotes only, so its answer on an invalid text is otherwise unspecified: validate
      the text elsewhere if that matters. An object is scanned to its end, since of members with the same
      name the last counts, as in <code>serde_json</code>.
    </p>
    <p>
      Reading the text costs a step per 64 bytes scanned: a query may need more of its step budget with
      <code>matches_slice</code>.
    </p>
  `,
})
export class ModesComponent {
  protected readonly install = `[dependencies]
rfc9535 = { version = "0.1", features = ["raw"] }`;

  protected readonly example = `let selector = JsonPath::compile("$[?@.type == 'order']")?;

// On the bytes of the message, without parsing it.
if selector.matches_slice(body)? {
    deliver(message);
}`;

  protected readonly rootQuery = '$.items[?@.qty > $.total]';

  protected readonly rule = `let parse = body_is_parsed
    || body.len() <= 1024
    || selectors.len() > 6
    || !selectors.iter().all(JsonPath::prefers_raw);

for selector in &selectors {
    let selected = if parse { selector.matches(&value)? } else { selector.matches_slice(body)? };
    // ...
}`;

  protected readonly rules: Row[] = [
    ['One selector, or a few (up to about six), on a text not parsed otherwise', 'matches_slice', '5 to 7 times faster when the query reads a few fields, about 1.7 times when it reads a whole array'],
    ['Many selectors on the same text', 'matches', 'parse once; each matches_slice reads the text again'],
    ['A text you parse anyway', 'matches', 'the parse is already paid'],
    ['Descendant segments (..), filters referring to the root ($) for each element', 'matches', 'on text they read the same bytes again and again: about 1.8 times slower'],
    ['Small messages (about 1 KB)', 'either', 'a few microseconds apart'],
    ['The selected values or their paths', 'query, query_located', 'on a parsed value'],
  ];

  protected readonly measures: Row[] = [
    ["$[?@.type == 'order']", '<strong>0.75 µs</strong> / 4.0 µs', '<strong>5.1 µs</strong> / 34 µs', '<strong>49 µs</strong> / 350 µs', '<strong>0.50 ms</strong> / 3.5 ms'],
    ['$.items[?@.qty > 1000]', '<strong>2.5 µs</strong> / 4.1 µs', '<strong>22 µs</strong> / 36 µs', '<strong>215 µs</strong> / 372 µs', '<strong>2.2 ms</strong> / 3.7 ms'],
    ["$..[?@.sku == 'none']", '10.4 µs / <strong>5.5 µs</strong>', '89 µs / <strong>46 µs</strong>', '0.85 ms / <strong>0.47 ms</strong>', '8.6 ms / <strong>4.7 ms</strong>'],
  ];

  protected readonly selectors: Row[] = [
    ['1', '<strong>49 µs</strong>', '338 µs'],
    ['2', '<strong>98 µs</strong>', '339 µs'],
    ['4', '<strong>239 µs</strong>', '340 µs'],
    ['8', '502 µs', '<strong>494 µs</strong>'],
    ['16', '931 µs', '<strong>552 µs</strong>'],
  ];
}
