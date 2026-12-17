import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';

type Row = readonly string[];

@Component({
  selector: 'app-safety',
  imports: [CodeComponent],
  template: `
    <h2>Untrusted input</h2>

    <p>
      Queries and documents may come from clients. The crate has no <code>unsafe</code> code
      (<code>#![forbid(unsafe_code)]</code>), never panics on any query or document (a fuzz target runs
      on every push), and bounds the work a query may cause with <code>Limits</code>, whose defaults
      are safe for a server.
    </p>

    <table>
      <thead><tr><th>Limit</th><th>Default</th><th>When exceeded</th></tr></thead>
      <tbody>
        @for (r of limits; track r[0]) {
          <tr><td>{{ r[0] }}</td><td>{{ r[1] }}</td><td>{{ r[2] }}</td></tr>
        }
      </tbody>
    </table>

    <app-code lang="rust" [code]="example" />

    <h3>What a step is</h3>
    <p>
      A node added to a nodelist, a node visited by a descendant segment, a filter test, a pair of
      values compared inside arrays or objects, and a thousand for a regular expression compiled during
      evaluation (a pattern taken from the document). The default million steps takes a few
      milliseconds, far more than a selector needs, and stops queries such as
      <code>{{ quadratic }}</code> from running for hours on a large document.
    </p>

    <h3>The stack</h3>
    <p>
      Evaluation recurses only on the nesting of filters, which compilation bounds; never on the length
      of the query or the depth of the document: descendant segments and deep equality walk with stacks
      of their own. A 100,000-deep document is evaluated on a 2&nbsp;MiB thread stack. The nesting is at
      most 128 levels, whatever the limits ask, which keeps compilation within a 2&nbsp;MiB stack even
      in unoptimized builds.
    </p>

    <h3>Regular expressions</h3>
    <p>
      Patterns are checked against the I-Regexp grammar before reaching the <code>regex</code> crate,
      whose matching time is linear in the input. A pattern whose compiled program exceeds the size
      limit, or that nests more than 250 groups, counts as invalid: <code>match</code> and
      <code>search</code> are false. Patterns written in the query are compiled once, with it; patterns
      read from the document are compiled once per evaluation.
    </p>

    <div class="callout">
      <strong>Parsing the document is the caller's.</strong> The crate evaluates a
      <code>serde_json::Value</code>; bound the size of what you parse, and note that
      <code>serde_json</code> refuses documents nested deeper than 128 by default.
    </div>
  `,
})
export class SafetyComponent {
  protected readonly quadratic = '$..[?$..[?$..*]]';

  protected readonly limits: Row[] = [
    ['query length', '64 KiB', 'ErrorKind::TooLong, at compile time'],
    ['nesting of filters, parentheses, function calls', '64 (at most 128)', 'ErrorKind::TooDeep, at compile time'],
    ['compiled regular expression', '1 MiB each', 'the pattern is invalid: match() and search() are false'],
    ['evaluation steps', '1,000,000', 'ErrorKind::LimitExceeded'],
    ['document depth reached', '512', 'ErrorKind::DocumentTooDeep'],
  ];

  protected readonly example = `use rfc9535::{ErrorKind, JsonPath, Limits};

let limits = Limits::default()
    .with_max_steps(100_000)
    .with_max_depth(64);
let path = JsonPath::compile_with(query_from_client, limits)?;

match path.matches(&body) {
    Ok(selected) => selected,
    Err(e) if e.kind() == ErrorKind::LimitExceeded => false,  // too costly: no match
    Err(e) => return Err(e.into()),
}`;
}
