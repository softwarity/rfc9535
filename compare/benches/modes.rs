//! Parsing then `matches`, against `matches_slice` on the bytes: which
//! mode to use, by document size, query shape and number of selectors.

use std::hint::black_box;
use std::time::Duration;

use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use rfc9535::JsonPath;
use serde_json::Value;

/// A message of about `bytes` bytes: a header, then a list of items.
fn message(bytes: usize) -> Vec<u8> {
    let mut items = Vec::new();
    let mut size = 0;
    let mut i = 0;
    while size < bytes {
        let item = format!(
            r#"{{"sku": "SKU-{i:06}", "name": "Item number {i}", "qty": {}, "price": {}.99, "tags": ["a", "b"]}}"#,
            i % 100,
            i % 500
        );
        size += item.len() + 1;
        items.push(item);
        i += 1;
    }
    format!(
        r#"{{"header": {{"type": "order", "priority": 7, "region": "EU"}}, "items": [{}], "total": 1234.5}}"#,
        items.join(",")
    )
    .into_bytes()
}

const SIZES: [(&str, usize); 4] = [
    ("1KB", 1 << 10),
    ("10KB", 10 << 10),
    ("100KB", 100 << 10),
    ("1MB", 1 << 20),
];

const SHAPES: [(&str, &str); 3] = [
    // A field near the start: the rest is skipped.
    ("selective", "$[?@.type == 'order']"),
    // A filter that reads every item, and finds nothing.
    ("filter", "$.items[?@.qty > 1000]"),
    // A descendant segment: everything is walked, nothing found.
    ("descendant", "$..[?@.sku == 'none']"),
];

fn shapes(c: &mut Criterion) {
    let mut g = c.benchmark_group("mode");
    for (size_name, size) in SIZES {
        let text = message(size);
        for (shape, q) in SHAPES {
            let path = JsonPath::compile(q).unwrap();
            let value: Value = serde_json::from_slice(&text).unwrap();
            let found = path.matches(&value).unwrap();
            assert_eq!(found, path.matches_slice(&text).unwrap());
            // The selective query finds the header; the others find nothing.
            assert_eq!(found, shape == "selective", "{q}");
            g.bench_with_input(
                BenchmarkId::new(format!("{shape}/parse+matches"), size_name),
                &text,
                |b, t| {
                    b.iter(|| {
                        let v: Value = serde_json::from_slice(black_box(t)).unwrap();
                        path.matches(&v).unwrap()
                    });
                },
            );
            g.bench_with_input(
                BenchmarkId::new(format!("{shape}/matches_slice"), size_name),
                &text,
                |b, t| {
                    b.iter(|| path.matches_slice(black_box(t)).unwrap());
                },
            );
        }
    }
    g.finish();
}

/// k selective selectors on the same 100 KB message: one parse for all,
/// or one read of the bytes for each.
fn selectors(c: &mut Criterion) {
    let text = message(100 << 10);
    let mut g = c.benchmark_group("selectors 100KB");
    for k in [1_usize, 2, 4, 8, 16] {
        let paths: Vec<JsonPath> = (0..k)
            .map(|i| JsonPath::compile(&format!("$[?@.priority > {i}]")).unwrap())
            .collect();
        g.bench_with_input(BenchmarkId::new("parse+matches", k), &text, |b, t| {
            b.iter(|| {
                let v: Value = serde_json::from_slice(black_box(t)).unwrap();
                paths.iter().filter(|p| p.matches(&v).unwrap()).count()
            });
        });
        g.bench_with_input(BenchmarkId::new("matches_slice", k), &text, |b, t| {
            b.iter(|| {
                paths
                    .iter()
                    .filter(|p| p.matches_slice(black_box(t)).unwrap())
                    .count()
            });
        });
    }
    g.finish();
}

/// 64 KiB bodies made of strings: one long string, or many short ones,
/// after a small header. The selective query skips them; the comparison
/// reads each one.
fn strings(c: &mut Criterion) {
    const SIZE: usize = 64 << 10;
    let sentence = "The quick brown fox jumps over the lazy dog. ";
    let long = sentence.repeat(SIZE / sentence.len());
    let mut short = Vec::new();
    let mut size = 0;
    let mut i = 0;
    while size < SIZE {
        let s = format!("\"tag-{i}\"");
        size += s.len() + 1;
        short.push(s);
        i += 1;
    }
    let bodies = [
        (
            "one long string",
            format!(r#"{{"header": {{"type": "order"}}, "payload": "{long}"}}"#),
        ),
        (
            "many short strings",
            format!(
                r#"{{"header": {{"type": "order"}}, "payload": [{}]}}"#,
                short.join(",")
            ),
        ),
    ];
    let queries = [
        ("selective", "$[?@.type == 'order']"),
        ("compare", "$..[?@ == 'none']"),
    ];
    let mut g = c.benchmark_group("strings 64KB");
    for (body, text) in &bodies {
        let text = text.as_bytes();
        for (shape, q) in queries {
            let path = JsonPath::compile(q).unwrap();
            let value: Value = serde_json::from_slice(text).unwrap();
            assert_eq!(
                path.matches(&value).unwrap(),
                path.matches_slice(text).unwrap()
            );
            g.bench_with_input(
                BenchmarkId::new(format!("{shape}/parse+matches"), body),
                text,
                |b, t| {
                    b.iter(|| {
                        let v: Value = serde_json::from_slice(black_box(t)).unwrap();
                        path.matches(&v).unwrap()
                    });
                },
            );
            g.bench_with_input(
                BenchmarkId::new(format!("{shape}/matches_slice"), body),
                text,
                |b, t| {
                    b.iter(|| path.matches_slice(black_box(t)).unwrap());
                },
            );
        }
    }
    g.finish();
}

fn config() -> Criterion {
    Criterion::default()
        .warm_up_time(Duration::from_millis(300))
        .measurement_time(Duration::from_secs(1))
        .sample_size(20)
}

criterion_group! {
    name = benches;
    config = config();
    targets = shapes, selectors, strings
}
criterion_main!(benches);
