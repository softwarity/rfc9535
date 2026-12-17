//! Memory, and behaviour on hostile input, of rfc9535, serde_json_path and
//! jsonpath-rust, for the comparison page.
//!
//! `cargo run --release -p rfc9535-compare --bin comparison`
//!
//! Memory is counted by a global allocator: the bytes a compiled query
//! keeps, and the bytes and allocations of one evaluation. Each hostile
//! case runs in a process of its own, with a time limit, so that a crash or
//! a runaway does not stop the others.

use std::alloc::{GlobalAlloc, Layout, System};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use rfc9535_compare::Engine;
use serde_json::{Value, json};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static COUNT: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is forwarded to the system allocator unchanged; the
// counters only observe the sizes.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Relaxed) + layout.size();
        PEAK.fetch_max(live, Relaxed);
        TOTAL.fetch_add(layout.size(), Relaxed);
        COUNT.fetch_add(1, Relaxed);
        // SAFETY: as the caller of `alloc` guarantees.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        // SAFETY: as the caller of `dealloc` guarantees.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// What `f` allocates: bytes still held when it returns (its result kept),
/// total bytes, number of allocations, and the peak above the start.
fn measure<T>(f: impl FnOnce() -> T) -> (T, usize, usize, usize, usize) {
    let live = LIVE.load(Relaxed);
    let total = TOTAL.load(Relaxed);
    let count = COUNT.load(Relaxed);
    PEAK.store(live, Relaxed);
    let r = f();
    (
        r,
        LIVE.load(Relaxed).saturating_sub(live),
        TOTAL.load(Relaxed) - total,
        COUNT.load(Relaxed) - count,
        PEAK.load(Relaxed) - live,
    )
}

fn human(bytes: usize) -> String {
    match bytes {
        b if b < 1024 => format!("{b} B"),
        b if b < 1 << 20 => format!("{:.1} KB", b as f64 / 1024.0),
        b if b < 1 << 30 => format!("{:.1} MB", b as f64 / f64::from(1 << 20)),
        b => format!("{:.2} GB", b as f64 / f64::from(1 << 30)),
    }
}

/// RFC 9535's store with 1000 books, about 150 KB.
fn medium() -> Value {
    let books: Vec<Value> = (0..1000)
        .map(|i| {
            json!({"category": if i % 4 == 0 { "reference" } else { "fiction" },
                   "author": format!("Author {i}"), "title": format!("Title number {i}"),
                   "price": f64::from(u32::try_from(i % 50).unwrap()) + 0.99})
        })
        .collect();
    json!({"store": {"book": books, "bicycle": {"color": "red", "price": 399}}})
}

const QUERIES: [(&str, &str); 3] = [
    ("path", "$.store.book[2].title"),
    (
        "filter",
        "$.store.book[?@.price < 10 && @.category == 'fiction'].title",
    ),
    (
        "functions",
        "$.store.book[?search(@.author, 'Auth') && length(@.title) > 14].price",
    ),
];

fn compile(engine: Engine, q: &str) -> Box<dyn std::any::Any> {
    match engine {
        Engine::Rfc9535 => Box::new(rfc9535::JsonPath::compile(q).unwrap()),
        Engine::SerdeJsonPath => Box::new(serde_json_path::JsonPath::parse(q).unwrap()),
        Engine::JsonpathRust => Box::new(jsonpath_rust::parser::parse_json_path(q).unwrap()),
    }
}

fn evaluate(engine: Engine, q: &str, doc: &Value) -> usize {
    match engine {
        Engine::Rfc9535 => rfc9535::JsonPath::compile(q)
            .unwrap()
            .query(doc)
            .unwrap()
            .len(),
        Engine::SerdeJsonPath => serde_json_path::JsonPath::parse(q)
            .unwrap()
            .query(doc)
            .len(),
        Engine::JsonpathRust => {
            let p = jsonpath_rust::parser::parse_json_path(q).unwrap();
            jsonpath_rust::query::js_path_process(&p, doc)
                .unwrap()
                .len()
        }
    }
}

fn memory() {
    println!("## Memory\n");
    println!("Bytes a compiled query keeps:");
    for (name, q) in QUERIES {
        let row: Vec<String> = Engine::ALL
            .iter()
            .map(|&e| {
                let (kept, held, ..) = measure(|| compile(e, q));
                drop(kept);
                human(held)
            })
            .collect();
        println!("  {name:<10} {}", row.join(" | "));
    }
    let doc = medium();
    println!(
        "One evaluation on the medium document (compiled before): bytes allocated, allocations, peak:"
    );
    for (name, q) in QUERIES {
        let row: Vec<String> = Engine::ALL
            .iter()
            .map(|&e| {
                // Compile outside the measure: evaluate() compiles again,
                // so measure the compilation alone and subtract it.
                let (_, _, ctotal, ccount, _) = measure(|| compile(e, q));
                let (n, _, total, count, peak) = measure(|| evaluate(e, q, &doc));
                let _ = n;
                format!(
                    "{} in {} allocations (peak {})",
                    human(total.saturating_sub(ctotal)),
                    count.saturating_sub(ccount),
                    human(peak)
                )
            })
            .collect();
        println!("  {name:<10} {}", row.join(" | "));
    }
    let text = serde_json::to_vec(&doc).unwrap();
    let path = rfc9535::JsonPath::compile("$.store.book[?@.price < 10 && @.category == 'fiction']")
        .unwrap();
    let (_, _, total, count, peak) = measure(|| {
        let v: Value = serde_json::from_slice(&text).unwrap();
        path.matches(&v).unwrap()
    });
    println!(
        "Parse then matches: {} in {count} allocations (peak {})",
        human(total),
        human(peak)
    );
    let (_, _, total, count, peak) = measure(|| path.matches_slice(&text).unwrap());
    println!(
        "matches_slice:      {} in {count} allocations (peak {})",
        human(total),
        human(peak)
    );
    println!();
}

/// The hostile cases: a name, a query and a document.
fn case(name: &str) -> (String, Value) {
    match name {
        "quadratic" => ("$[?$..a]".to_owned(), Value::Array(vec![json!(0); 20_000])),
        "regexes" => {
            let mut q = String::from("$[?");
            let mut i = 1;
            while q.len() < 64 * 1024 - 40 {
                q.push_str(&format!("match(@, '\\\\p{{L}}{{22}}{i}') || "));
                i += 1;
            }
            q.push_str("@.x]");
            (q, json!(["a"]))
        }
        "long-regex" => {
            let mut x: u64 = 88_172_645_463_325_252;
            let s: String = (0..1_000_000)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 7;
                    x ^= x << 17;
                    if x & 1 == 0 { 'a' } else { 'b' }
                })
                .collect();
            (
                "$[?search(@, '[ab]*a[ab]{20}c')]".to_owned(),
                Value::Array(vec![json!(s); 20]),
            )
        }
        "deep-query" => (
            format!("$[?{}@.a{}]", "(".repeat(20_000), ")".repeat(20_000)),
            json!([{"a": 1}]),
        ),
        "deep-document" => {
            let mut v = json!({"a": 1});
            for _ in 0..100_000 {
                v = Value::Array(vec![v]);
            }
            ("$..a".to_owned(), v)
        }
        _ => unreachable!(),
    }
}

const CASES: [(&str, &str); 5] = [
    ("quadratic", "`$[?$..a]` on 20,000 elements"),
    ("regexes", "a 64 KB query of distinct `match` patterns"),
    (
        "long-regex",
        "`search` with a backtracking-prone pattern on 20 strings of 1 MB",
    ),
    ("deep-query", "20,000 nested parentheses"),
    ("deep-document", "`$..a` on a document 100,000 arrays deep"),
];

/// Runs one hostile case, in this process: prints the time, the outcome
/// and the peak of allocated memory.
fn child(engine: &str, name: &str) {
    let engine = match engine {
        "rfc9535" => Engine::Rfc9535,
        "serde_json_path" => Engine::SerdeJsonPath,
        _ => Engine::JsonpathRust,
    };
    let (q, doc) = case(name);
    // A thread with the usual 2 MiB stack, as a server's worker.
    let r = std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let start = Instant::now();
            let ((outcome, doc), _, _, _, peak) = measure(|| {
                let o =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.run(&q, &doc)));
                (o, doc)
            });
            let elapsed = start.elapsed();
            // serde_json drops a deep value recursively.
            std::mem::forget(doc);
            let outcome = match outcome {
                Ok(o) => format!("{o:?}").chars().take(60).collect::<String>(),
                Err(_) => "panic".to_owned(),
            };
            println!("{elapsed:?}\t{}\t{outcome}", human(peak));
        })
        .unwrap()
        .join();
    if r.is_err() {
        println!("-\t-\tpanic");
    }
}

fn hostile() {
    println!("## Hostile input (limit 20 s per case, 2 MiB stack)\n");
    for (name, what) in CASES {
        println!("{name}: {what}");
        for engine in ["rfc9535", "serde_json_path", "jsonpath-rust"] {
            let mut child = Command::new(std::env::current_exe().unwrap())
                .args(["--case", engine, name])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            let start = Instant::now();
            let status = loop {
                if let Some(status) = child.try_wait().unwrap() {
                    break Some(status);
                }
                if start.elapsed() > Duration::from_secs(20) {
                    child.kill().ok();
                    child.wait().ok();
                    break None;
                }
                std::thread::sleep(Duration::from_millis(20));
            };
            let out = std::io::read_to_string(child.stdout.take().unwrap()).unwrap_or_default();
            let line = match status {
                None => "still running after 20 s: stopped".to_owned(),
                Some(s) if !s.success() => format!("crashed ({s}) {}", out.trim()),
                Some(_) => out.trim().to_owned(),
            };
            println!("  {engine:<16} {line}");
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() == 4 && args[1] == "--case" {
        child(&args[2], &args[3]);
        return;
    }
    memory();
    hostile();
}
