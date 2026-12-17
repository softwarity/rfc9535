import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';

type Row = readonly string[];

@Component({
  selector: 'app-api',
  imports: [CodeComponent],
  template: `
    <h2>API</h2>

    <p>
      Everything is in the crate root. The full reference, with an example for every item, is on
      <a href="https://docs.rs/rfc9535" target="_blank" rel="noopener">docs.rs</a>.
    </p>

    @for (t of tables; track t.title) {
      <h3>{{ t.title }}</h3>
      <table>
        <thead><tr><th>Item</th><th>What it does</th></tr></thead>
        <tbody>
          @for (r of t.rows; track r[0]) {
            <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td></tr>
          }
        </tbody>
      </table>
    }

    <h3>Sharing a compiled query</h3>
    <app-code lang="rust" [code]="sharing" />
  `,
})
export class ApiComponent {
  protected readonly tables: { title: string; rows: Row[] }[] = [
    {
      title: 'JsonPath',
      rows: [
        ['JsonPath::compile(&str) -> Result<JsonPath, Error>', 'parses and type-checks a query, with the default limits'],
        ['JsonPath::compile_with(&str, Limits)', 'the same, with other limits, kept for its evaluations'],
        ['query(&Value) -> Result<Vec<&Value>, Error>', 'the nodelist: the values, in order, duplicates included'],
        ['query_located(&Value) -> Result<Vec<LocatedNode>, Error>', 'the nodelist with the normalized path of each node'],
        ['matches(&Value) -> Result<bool, Error>', 'true if the nodelist is not empty; stops at the first node'],
        ['matches_slice(&[u8]) -> Result<bool, Error>', 'the same on JSON text, without parsing it (raw feature; see Two modes)'],
        ['prefers_raw() -> bool', 'whether the query suits matches_slice: no .., no $ inside a filter (raw feature)'],
        ['with_limits(Limits) -> JsonPath', 'the same compiled query, evaluated with other limits'],
        ['limits(), source(), is_singular()', 'its limits, its text, whether it is a singular query'],
        ['FromStr, Display, Debug, Clone, Eq', 'parse with "…".parse(), display the query as written'],
      ],
    },
    {
      title: 'Results',
      rows: [
        ['LocatedNode', 'path() -> &NormalizedPath, value() -> &Value, into_parts()'],
        ['NormalizedPath', "Display as $['a'][0]; elements(), iter(), len(), get(&Value), to_json_pointer()"],
        ['PathElement', 'Name(String) or Index(usize)'],
      ],
    },
    {
      title: 'Errors',
      rows: [
        ['Error', 'kind(), position() (byte offset in the query), message(); Display adds "at byte N"'],
        ['ErrorKind::Syntax', 'not the grammar of RFC 9535'],
        ['ErrorKind::UnknownFunction', 'a function other than the five of the RFC'],
        ['ErrorKind::ArgumentCount', 'a function called with the wrong number of arguments'],
        ['ErrorKind::Type', 'not well-typed (§2.4.3)'],
        ['ErrorKind::TooLong, TooDeep, TooManyRegexes', 'the query exceeds its length, nesting or regular expression limit'],
        ['ErrorKind::LimitExceeded, DocumentTooDeep', 'an evaluation exceeds its step budget or depth limit'],
        ['ErrorKind::InvalidJson', 'the part of a JSON text matches_slice reads is not JSON'],
      ],
    },
    {
      title: 'Limits',
      rows: [
        ['Limits::default(), Limits::new()', 'safe defaults for a server'],
        ['Limits::unlimited()', 'for trusted queries and documents'],
        ['with_max_query_length, with_max_nesting, with_max_regexes, with_max_regex_size', 'compilation bounds (the last two bound patterns read from the document too)'],
        ['with_max_steps, with_max_depth', 'evaluation bounds'],
      ],
    },
  ];

  protected readonly sharing = `use std::sync::Arc;
use rfc9535::JsonPath;

let selector = JsonPath::compile("$.order[?@.total > 100]")?;

// Cloning bumps a reference count; the regexes compiled with the query are shared too.
let for_worker = selector.clone();
std::thread::spawn(move || {
    let body = serde_json::json!({"order": [{"total": 120}]});
    assert!(for_worker.matches(&body).unwrap());
});`;
}
