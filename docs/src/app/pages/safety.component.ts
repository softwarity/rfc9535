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
      are safe for a server: whatever the query and the document, an evaluation ends within a fraction
      of a second, and a compiled query holds a few megabytes at most.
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
      The budget counts every piece of work in proportion to its time, so that a step is at most about a
      hundred nanoseconds:
    </p>
    <ul>
      <li>a selector applied to a node, a node added to a nodelist, a child examined by a descendant segment;</li>
      <li>each part of a filter's logical expression, each segment of a singular query;</li>
      <li>each element or member of arrays and objects compared deeply;</li>
      <li>64 bytes of a string compared, or whose characters <code>length</code> counts;</li>
      <li>a byte of a string matched by a regular expression;</li>
      <li>an element, or 8 bytes of a member name, of a normalized path;</li>
      <li>ten thousand for a regular expression compiled from a pattern of the document.</li>
    </ul>
    <p>
      Ordinary selectors use a few hundred or thousand steps; the default million stops queries such
      as <code>{{ quadratic }}</code> within a fraction of a second, where they would run for hours on
      a large document.
    </p>
    <div class="callout">
      <strong>A limit is an error, not an empty result.</strong> When an evaluation stops on a limit,
      <code>query</code> and <code>matches</code> return an error: a selector should treat it as no
      match, and log it.
    </div>

    <h3>The stack</h3>
    <p>
      Evaluation recurses only on the nesting of filters, which compilation bounds; never on the length
      of the query or the depth of the document: descendant segments and deep equality walk with stacks
      of their own. A 100,000-deep document is evaluated on a 2&nbsp;MiB thread stack. The nesting is at
      most 64 levels, whatever the limits ask, which keeps compilation and evaluation within a
      2&nbsp;MiB stack even in unoptimized builds.
    </p>

    <h3>Regular expressions</h3>
    <p>
      Patterns are checked against the I-Regexp grammar before reaching the <code>regex</code> crate,
      whose matching time is linear in the input. A query holds at most 16 distinct patterns, and an
      evaluation compiles at most 16 patterns read from the document. A pattern whose compiled program
      exceeds the size limit (512&nbsp;KiB), or that nests groups and repetitions more than 250 levels
      deep, counts as invalid: <code>match</code> and <code>search</code> are false. The lazy DFA of
      each regular expression keeps at most 64&nbsp;KiB of cache. Patterns written in the query are
      compiled once, with it; patterns read from the document, once per evaluation.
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
    ['nesting of filters, parentheses, function calls', '64, the most', 'ErrorKind::TooDeep, at compile time'],
    ['distinct regular expressions', '16 per query, 16 per evaluation', 'ErrorKind::TooManyRegexes at compile time, LimitExceeded when evaluating'],
    ['compiled regular expression', '512 KiB each', 'the pattern is invalid: match() and search() are false'],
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
