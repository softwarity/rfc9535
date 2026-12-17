import { Component } from '@angular/core';
import { CodeComponent } from '../code/code.component';

type Row = readonly string[];

@Component({
  selector: 'app-jsonpath',
  imports: [CodeComponent],
  template: `
    <h2>JSONPath, as RFC 9535 defines it</h2>

    <p>
      A query starts at the root, <code>$</code>, and goes through segments; each segment applies its
      selectors to every node of the nodelist so far, and the results, concatenated in order, are the
      next nodelist. The examples run on RFC 9535's bookstore document.
    </p>

    <app-code lang="json" [code]="store" />

    <h3>Selectors and segments</h3>
    <table>
      <thead><tr><th>Query</th><th>Selects</th></tr></thead>
      <tbody>
        @for (r of selectors; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td></tr>
        }
      </tbody>
    </table>

    <h3>Filters</h3>
    <p>
      <code>[?…]</code> keeps the children for which the expression is true, with <code>&#64;</code>
      the child and <code>$</code> the root. A query alone is true if it selects something; comparisons
      take literals, singular queries (names and indices only) and functions that return a value.
    </p>
    <table>
      <thead><tr><th>Query</th><th>Selects</th></tr></thead>
      <tbody>
        @for (r of filters; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td></tr>
        }
      </tbody>
    </table>

    <h3>Comparisons</h3>
    <ul>
      <li>Numbers compare by value: <code>1 == 1.0</code>, and integers beyond 2<sup>53</sup> exactly.</li>
      <li>Strings compare by Unicode code points.</li>
      <li>Arrays and objects are equal when their elements or members are, deeply; they are never less or greater.</li>
      <li><code>&lt;</code> holds only between two numbers or two strings; booleans and <code>null</code> are only equal or not.</li>
      <li>A singular query that selects nothing gives <em>Nothing</em>, equal only to <em>Nothing</em>: <code>{{ absent }}</code> is true.</li>
    </ul>

    <h3>Functions</h3>
    <table>
      <thead><tr><th>Function</th><th>Argument</th><th>Result</th></tr></thead>
      <tbody>
        @for (r of functions; track r[0]) {
          <tr><td><code>{{ r[0] }}</code></td><td>{{ r[1] }}</td><td>{{ r[2] }}</td></tr>
        }
      </tbody>
    </table>
    <p>
      The type rules of §2.4.3 are checked when compiling: <code>length</code>, <code>count</code> and
      <code>value</code> must be compared or passed to another function; <code>match</code> and <code>search</code> must not; a
      value argument must be a literal, a singular query or a function returning a value.
    </p>

    <h3>I-Regexp</h3>
    <p>
      The patterns of <code>match</code> and <code>search</code> are I-Regexps (RFC 9485), a subset
      every regex engine agrees on. They are checked against its grammar, then translated:
    </p>
    <ul>
      <li><code>.</code> matches any character but <code>\\n</code> and <code>\\r</code>;</li>
      <li><code>^</code> and <code>$</code> are ordinary characters, not anchors;</li>
      <li>classes, <code>\\p&#123;Lu&#125;</code> categories, <code>*</code>, <code>+</code>, <code>?</code>, <code>&#123;n,m&#125;</code>, alternation and groups are supported;</li>
      <li><code>\\d</code>, <code>\\w</code>, back-references, lookarounds and lazy quantifiers are not I-Regexp: the function is then false, as the RFC requires.</li>
    </ul>

    <h3>Normalized paths</h3>
    <p>
      Each node selected has a normalized path (§2.7), itself a query that selects exactly that node:
      names in single quotes with escapes, indices as non-negative integers.
    </p>
    <app-code lang="text" [code]="paths" />
  `,
})
export class JsonPathComponent {
  protected readonly absent = '$[?@.missing == @.absent]';

  protected readonly store = `{ "store": {
    "book": [
      { "category": "reference", "author": "Nigel Rees",
        "title": "Sayings of the Century", "price": 8.95 },
      { "category": "fiction", "author": "Evelyn Waugh",
        "title": "Sword of Honour", "price": 12.99 },
      { "category": "fiction", "author": "Herman Melville",
        "title": "Moby Dick", "isbn": "0-553-21311-3", "price": 8.99 },
      { "category": "fiction", "author": "J. R. R. Tolkien",
        "title": "The Lord of the Rings", "isbn": "0-395-19395-8", "price": 22.99 }
    ],
    "bicycle": { "color": "red", "price": 399 }
} }`;

  protected readonly selectors: Row[] = [
    ['$.store.book[*].author', 'the authors of all books'],
    ["$['store']['bicycle']", 'name selectors, in brackets; any member name'],
    ['$..author', 'all authors: the descendant segment, the node and everything below it'],
    ['$.store.*', 'all members of store: the book array and the bicycle'],
    ['$.store..price', 'the price of everything in the store'],
    ['$..book[2]', 'the third book'],
    ['$..book[-1]', 'the last book'],
    ['$..book[0,1]', 'the first two books: several selectors in one segment'],
    ['$..book[:2]', 'the first two books: a slice start:end:step'],
    ['$..book[::-1]', 'the books in reverse order'],
    ['$..*', 'every member and element of the document'],
  ];

  protected readonly filters: Row[] = [
    ['$..book[?@.isbn]', 'the books with an ISBN'],
    ['$..book[?@.price < 10]', 'the books cheaper than 10'],
    ["$..book[?@.category == 'fiction' && @.price < 20]", 'logical operators && || ! and parentheses'],
    ['$..book[?@.price > $.store.bicycle.price]', 'comparisons with the root: none here'],
    ['$..[?@.color]', 'the members and elements, at any depth, that have a color'],
  ];

  protected readonly functions: Row[] = [
    ['length(v)', 'a value', 'characters of a string, elements of an array, members of an object; else Nothing'],
    ['count(q)', 'a query', 'the number of nodes it selects'],
    ['value(q)', 'a query', 'the value of its only node; Nothing if it selects none or several'],
    ["match(v, 'pattern')", 'two values', 'true if the whole string matches the I-Regexp'],
    ["search(v, 'pattern')", 'two values', 'true if part of the string matches the I-Regexp'],
  ];

  protected readonly paths = `$['store']['book'][0]['title']
$['a\\'b']          a name with a quote
$['\\u001f\\n']     control characters escaped, \\b \\f \\n \\r \\t or \\u00XX`;
}
