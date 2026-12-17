import { Component } from '@angular/core';
import { RouterLink } from '@angular/router';
import { CodeComponent } from '../code/code.component';

@Component({
  selector: 'app-overview',
  imports: [CodeComponent, RouterLink],
  template: `
    <h2>Overview</h2>

    <p>
      <code>rfc9535</code> is a JSONPath query engine for Rust that implements
      <a href="https://www.rfc-editor.org/rfc/rfc9535" target="_blank" rel="noopener">RFC 9535</a>,
      <em>JSONPath: Query Expressions for JSON</em>, and only it, over <code>serde_json</code>. A query
      is compiled once, checked for well-typedness, and evaluated any number of times on
      <code>serde_json::Value</code> documents.
    </p>

    <app-code lang="rust" [code]="example" />

    <div class="callout">
      <strong>Why this crate.</strong> It was written for
      <a href="https://softwarity.github.io/kalahari/" target="_blank" rel="noopener">Kalahari</a>, a
      message broker in Rust whose consumers can filter messages with <code>JSONPATH '…'</code>
      selectors over JSON bodies. Kalahari needed the standard exactly, with the same answers as any
      conformant implementation, on queries and documents it cannot trust. The crate knows nothing
      about brokers: it is a general JSONPath engine, and Kalahari is its first user.
    </div>

    <h3>At a glance</h3>

    <table>
      <tbody>
        @for (r of facts; track r[0]) {
          <tr><th>{{ r[0] }}</th><td>{{ r[1] }}</td></tr>
        }
      </tbody>
    </table>

    <p>
      Start with the <a routerLink="/quick-start">quick start</a>, see what the language offers in
      <a routerLink="/jsonpath">JSONPath</a>, and how it is checked in
      <a routerLink="/conformance">Conformance</a>.
    </p>
  `,
})
export class OverviewComponent {
  protected readonly example = `use rfc9535::JsonPath;
use serde_json::json;

let path = JsonPath::compile("$.store.book[?@.price < 10].title")?;

let doc = json!({"store": {"book": [
    {"title": "Sayings of the Century", "price": 8.95},
    {"title": "Sword of Honour", "price": 12.99}
]}});

assert_eq!(path.query(&doc)?, [&json!("Sayings of the Century")]);
assert!(path.matches(&doc)?);
for node in path.query_located(&doc)? {
    println!("{} = {}", node.path(), node.value());   // $['store']['book'][0]['title'] = "Sayings of the Century"
}`;

  protected readonly facts: [string, string][] = [
    ['Standard', 'RFC 9535, with I-Regexp (RFC 9485) for match() and search()'],
    ['Compliance', 'all 753 tests of the JSONPath Compliance Test Suite, normalized paths included'],
    ['Results', 'values, values with normalized paths, or a match that stops at the first node'],
    ['Safety', 'no unsafe code, no panic, bounded query length, nesting, regex size, steps and depth'],
    ['Speed', 'faster than serde_json_path and jsonpath-rust on every benchmark'],
    ['Dependencies', 'serde_json and regex, nothing else'],
    ['Rust', '1.88 or later, edition 2024'],
    ['License', 'MIT OR Apache-2.0'],
  ];
}
