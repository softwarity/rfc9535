import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';
import { CodeComponent } from '../code/code.component';

@Component({
  selector: 'app-quick-start',
  imports: [CodeComponent, RouterLink],
  template: `
    <h2>Quick start</h2>

    <app-code lang="toml" [code]="install" />

    <p>
      Two runtime dependencies, <code>serde_json</code> (re-exported as <code>rfc9535::serde_json</code>)
      and <code>regex</code>. Rust 1.88 or later.
    </p>

    <h3>Compile once, evaluate many times</h3>

    <p>
      <code>JsonPath::compile</code> parses the query and checks that it is well-typed. The compiled
      <code>JsonPath</code> is <code>Send + Sync + Clone</code>, and cloning it only bumps a reference
      count: compile a selector when it is registered, then evaluate it on every document.
    </p>

    <app-code lang="rust" [code]="selector" />

    <h3>Three ways to read the result</h3>

    <table>
      <thead><tr><th>Method</th><th>Returns</th><th>For</th></tr></thead>
      <tbody>
        @for (m of methods; track m[0]) {
          <tr><td><code>{{ m[0] }}</code></td><td><code>{{ m[1] }}</code></td><td>{{ m[2] }}</td></tr>
        }
      </tbody>
    </table>

    <app-code lang="rust" [code]="results" />

    <h3>Errors carry a byte position</h3>

    <p>
      An invalid query is never accepted. The error says what is wrong and where, as a byte offset in
      the query; evaluation fails only when a <a routerLink="/safety">limit</a> is reached.
    </p>

    <app-code lang="rust" [code]="errors" />
  `,
})
export class QuickStartComponent {
  protected readonly install = `[dependencies]
rfc9535 = "0.1"`;

  protected readonly selector = `use rfc9535::JsonPath;

// When the subscription is created:
let selector = JsonPath::compile("$.headers[?@.name == 'priority' && @.value > 5]")?;

// For each message:
let body: serde_json::Value = serde_json::from_slice(payload)?;
if selector.matches(&body)? {
    deliver(message);
}`;

  protected readonly methods: [string, string, string][] = [
    ['query(&doc)', 'Result<Vec<&Value>, Error>', 'the values selected, in order, duplicates included'],
    ['query_located(&doc)', 'Result<Vec<LocatedNode>, Error>', 'the values with their normalized paths'],
    ['matches(&doc)', 'Result<bool, Error>', 'selectors: true if anything is selected; stops at the first node'],
  ];

  protected readonly results = `let doc = json!({"a": [1, 2, 3, 4, 5]});
let odd = JsonPath::compile("$.a[::2]")?;

assert_eq!(odd.query(&doc)?, [&json!(1), &json!(3), &json!(5)]);

let paths: Vec<String> = odd.query_located(&doc)?
    .iter()
    .map(|n| n.path().to_string())
    .collect();
assert_eq!(paths, ["$['a'][0]", "$['a'][2]", "$['a'][4]"]);

let located = &odd.query_located(&doc)?[1];
assert_eq!(located.path().to_json_pointer(), "/a/2");
assert_eq!(located.path().get(&doc), Some(&json!(3)));`;

  protected readonly errors = `let err = JsonPath::compile("$.store[?@.price < ]").unwrap_err();
assert_eq!(err.kind(), ErrorKind::Syntax);
assert_eq!(err.position(), Some(19));
println!("{err}");   // expected a query, a literal or a function at byte 19

// Only a singular query can be compared (RFC 9535 §2.4.3).
let err = JsonPath::compile("$[?@.* == 1]").unwrap_err();
assert_eq!(err.kind(), ErrorKind::Type);`;
}
