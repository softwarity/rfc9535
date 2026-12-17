//! Compile time, and evaluation on a small and a medium document, of
//! rfc9535, serde_json_path and jsonpath-rust. Queries are compiled once
//! before an evaluation is measured.

use std::hint::black_box;
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use serde_json::{Value, json};

const QUERIES: [(&str, &str); 5] = [
    ("path", "$.store.book[2].title"),
    ("wildcard", "$.store.book[*].author"),
    ("descendant", "$..price"),
    (
        "filter",
        "$.store.book[?@.price < 10 && @.category == 'fiction'].title",
    ),
    (
        "functions",
        "$.store.book[?search(@.author, 'Tolk') || length(@.title) > 20].price",
    ),
];

/// RFC 9535, Figure 1: about 600 bytes.
fn small() -> Value {
    json!({ "store": {
        "book": [
          { "category": "reference", "author": "Nigel Rees",
            "title": "Sayings of the Century", "price": 8.95 },
          { "category": "fiction", "author": "Evelyn Waugh",
            "title": "Sword of Honour", "price": 12.99 },
          { "category": "fiction", "author": "Herman Melville",
            "title": "Moby Dick", "isbn": "0-553-21311-3", "price": 8.99 },
          { "category": "fiction", "author": "J. R. R. Tolkien",
            "title": "The Lord of the Rings", "isbn": "0-395-19395-8",
            "price": 22.99 }
        ],
        "bicycle": { "color": "red", "price": 399 }
    }})
}

/// The same store with 1000 books: about 150 KB.
fn medium() -> Value {
    let mut doc = small();
    let books: Vec<Value> = (0..1000)
        .map(|i| {
            let mut b = doc["store"]["book"][i % 4].clone();
            b["price"] = json!(f64::from(u32::try_from(i % 50).unwrap()) + 0.99);
            b["tags"] = json!(["a", "b", "c"].iter().take(i % 4).collect::<Vec<_>>());
            b
        })
        .collect();
    doc["store"]["book"] = Value::Array(books);
    doc
}

fn compile(c: &mut Criterion) {
    let mut g = c.benchmark_group("compile");
    for (name, q) in QUERIES {
        g.bench_with_input(BenchmarkId::new("rfc9535", name), q, |b, q| {
            b.iter(|| rfc9535::JsonPath::compile(black_box(q)).unwrap());
        });
        g.bench_with_input(BenchmarkId::new("serde_json_path", name), q, |b, q| {
            b.iter(|| serde_json_path::JsonPath::parse(black_box(q)).unwrap());
        });
        g.bench_with_input(BenchmarkId::new("jsonpath-rust", name), q, |b, q| {
            b.iter(|| jsonpath_rust::parser::parse_json_path(black_box(q)).unwrap());
        });
    }
    g.finish();
}

fn evaluate(c: &mut Criterion, group: &str, doc: &Value) {
    let mut g = c.benchmark_group(group);
    for (name, q) in QUERIES {
        let ours = rfc9535::JsonPath::compile(q).unwrap();
        let sjp = serde_json_path::JsonPath::parse(q).unwrap();
        let jpr = jsonpath_rust::parser::parse_json_path(q).unwrap();
        // The same nodes, so that the work is the same.
        let n = ours.query(doc).unwrap().len();
        assert_eq!(sjp.query(doc).len(), n, "{q}");
        assert_eq!(
            jsonpath_rust::query::js_path_process(&jpr, doc)
                .unwrap()
                .len(),
            n,
            "{q}"
        );
        g.bench_with_input(BenchmarkId::new("rfc9535", name), doc, |b, doc| {
            b.iter(|| ours.query(black_box(doc)).unwrap());
        });
        g.bench_with_input(BenchmarkId::new("serde_json_path", name), doc, |b, doc| {
            b.iter(|| sjp.query(black_box(doc)).all());
        });
        g.bench_with_input(BenchmarkId::new("jsonpath-rust", name), doc, |b, doc| {
            b.iter(|| jsonpath_rust::query::js_path_process(&jpr, black_box(doc)).unwrap());
        });
    }
    g.finish();
}

fn evaluate_small(c: &mut Criterion) {
    evaluate(c, "evaluate small", &small());
}

fn evaluate_medium(c: &mut Criterion) {
    evaluate(c, "evaluate medium", &medium());
}

/// The selector use case: does the query select anything? rfc9535 stops at
/// the first node; the others build the nodelist.
fn matches(c: &mut Criterion) {
    let doc = medium();
    let q = "$.store.book[?@.price < 10 && @.category == 'fiction']";
    let ours = rfc9535::JsonPath::compile(q).unwrap();
    let sjp = serde_json_path::JsonPath::parse(q).unwrap();
    let jpr = jsonpath_rust::parser::parse_json_path(q).unwrap();
    let mut g = c.benchmark_group("matches medium");
    g.bench_function("rfc9535", |b| {
        b.iter(|| ours.matches(black_box(&doc)).unwrap())
    });
    g.bench_function("serde_json_path", |b| {
        b.iter(|| !sjp.query(black_box(&doc)).is_empty());
    });
    g.bench_function("jsonpath-rust", |b| {
        b.iter(|| {
            !jsonpath_rust::query::js_path_process(&jpr, black_box(&doc))
                .unwrap()
                .is_empty()
        });
    });
    g.finish();
}

/// What evaluating on raw bytes could save: building the tree against only
/// validating the text (`IgnoredAny`), next to a selector on the tree.
fn parse(c: &mut Criterion) {
    let text = serde_json::to_vec(&medium()).unwrap();
    let selector =
        rfc9535::JsonPath::compile("$.store.book[?@.price < 10 && @.category == 'fiction']")
            .unwrap();
    let mut g = c.benchmark_group("parse medium");
    g.bench_function("serde_json Value", |b| {
        b.iter(|| serde_json::from_slice::<Value>(black_box(&text)).unwrap());
    });
    g.bench_function("serde_json IgnoredAny", |b| {
        b.iter(|| serde_json::from_slice::<serde::de::IgnoredAny>(black_box(&text)).unwrap());
    });
    g.bench_function("Value then rfc9535 matches", |b| {
        b.iter(|| {
            let v: Value = serde_json::from_slice(black_box(&text)).unwrap();
            selector.matches(&v).unwrap()
        });
    });
    g.finish();
}

fn config() -> Criterion {
    Criterion::default()
        .warm_up_time(Duration::from_millis(500))
        .measurement_time(Duration::from_secs(2))
        .sample_size(30)
}

criterion_group! {
    name = benches;
    config = config();
    targets = compile, evaluate_small, evaluate_medium, matches, parse
}
criterion_main!(benches);
