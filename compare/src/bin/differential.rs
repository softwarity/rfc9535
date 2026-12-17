//! Runs generated queries on generated documents with the three crates,
//! classifies every difference with `rfc9535`, and prints the unexplained
//! ones; then runs the compliance test suite with each crate.
//!
//! `cargo run --release -p rfc9535-compare --bin differential -- [cases] [seed]`

use rfc9535_compare::{Engine, Outcome, differential};
use serde_json::Value;

fn main() {
    let mut args = std::env::args().skip(1);
    let cases: usize = args.next().and_then(|a| a.parse().ok()).unwrap_or(20_000);
    let seed: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(1);
    std::panic::set_hook(Box::new(|_| {}));
    let mut report = differential(cases, seed);
    println!(
        "# {cases} generated cases (seed {seed}), {} valid for rfc9535\n",
        report.valid
    );
    println!("rfc9535 panics: {}", report.panics.len());
    for ((e, class), n) in &report.classified {
        println!("{:<22} {n:>6}  {class}", e.name());
    }
    report
        .unexplained
        .sort_by_key(|c| c.query.len() + c.document.to_string().len());
    println!(
        "\n## both others against rfc9535, through different classes: {}",
        report.both_against.len()
    );
    for q in report.both_against.iter().take(10) {
        println!("  {q}");
    }
    println!("\n## unexplained: {}", report.unexplained.len());
    for c in report.unexplained.iter().take(40) {
        println!(
            "  {} {}: {}\n      on {}\n      rfc9535: {:?}\n      theirs:  {:?}",
            c.engine.name(),
            c.kind,
            c.query,
            c.document,
            c.ours,
            c.theirs
        );
    }
    println!();
    cts();
}

fn cts() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../tests/cts/cts.json");
    let cts: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let tests = cts["tests"].as_array().unwrap();
    println!("# Compliance test suite ({} tests)\n", tests.len());
    for e in Engine::ALL {
        let mut failed = Vec::new();
        for t in tests {
            let q = t["selector"].as_str().unwrap();
            let ok = if t["invalid_selector"].as_bool().unwrap_or(false) {
                e.compiles(q) == Some(false)
            } else {
                match e.run(q, &t["document"]) {
                    Outcome::Nodes(n) => {
                        let got = Value::Array(n);
                        match t.get("result") {
                            Some(r) => &got == r,
                            None => t["results"].as_array().unwrap().contains(&got),
                        }
                    }
                    _ => false,
                }
            };
            if !ok {
                failed.push(format!("{}: {q}", t["name"].as_str().unwrap()));
            }
        }
        println!(
            "## {}: {} of {} passed",
            e.name(),
            tests.len() - failed.len(),
            tests.len()
        );
        for f in &failed {
            println!("  {f}");
        }
        println!();
    }
}
