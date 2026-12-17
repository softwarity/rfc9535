//! Differential tests against serde_json_path and jsonpath-rust: every
//! difference with rfc9535 on generated queries and documents must belong
//! to a known class, checked against RFC 9535, and each class has a
//! minimal witness.
//!
//! `DIFF_CASES` (default 20000) cases per seed, `DIFF_SEEDS` (default
//! `1,2`) seeds.

use rfc9535_compare::classes::CLASSES;
use rfc9535_compare::{Engine, Outcome, differential};
use serde_json::Value;

#[test]
fn every_difference_is_classified() {
    let cases: usize = std::env::var("DIFF_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_000);
    let seeds: Vec<u64> = std::env::var("DIFF_SEEDS")
        .unwrap_or_else(|_| "1,2".to_owned())
        .split(',')
        .filter_map(|s| s.trim().parse().ok())
        .collect();
    std::panic::set_hook(Box::new(|_| {}));
    for seed in seeds {
        let report = differential(cases, seed);
        let _ = std::panic::take_hook();
        println!(
            "seed {seed}: {cases} cases, {} valid for rfc9535",
            report.valid
        );
        for ((e, class), n) in &report.classified {
            println!("  {:<22} {n:>6}  {class}", e.name());
        }
        println!(
            "  both others against rfc9535 through different classes: {}",
            report.both_against.len()
        );
        for q in report.both_against.iter().take(8) {
            println!("    {q}");
        }
        assert!(
            report.raw_disagreements.is_empty(),
            "matches_slice disagrees with matches: {:?}",
            report.raw_disagreements.first()
        );
        assert!(
            report.panics.is_empty(),
            "rfc9535 panicked on {:?}",
            report.panics
        );
        assert!(
            report.unexplained.is_empty(),
            "{} unexplained differences, first: {:#?}",
            report.unexplained.len(),
            report.unexplained.iter().min_by_key(|c| c.query.len())
        );
        // Most generated queries are valid, and differences are found.
        assert!(report.valid > cases / 2);
        assert!(!report.classified.is_empty());
        std::panic::set_hook(Box::new(|_| {}));
    }
}

#[test]
fn witnesses() {
    for class in CLASSES {
        let (query, doc, expected) = class.witness;
        let doc: Value = serde_json::from_str(doc).unwrap();
        let rfc = match expected {
            None => Outcome::Invalid,
            Some(nodes) => match serde_json::from_str(nodes).unwrap() {
                Value::Array(a) => Outcome::Nodes(a),
                _ => unreachable!(),
            },
        };
        assert_eq!(
            Engine::Rfc9535.run(query, &doc),
            rfc,
            "{}: rfc9535 on {query}",
            class.name
        );
        assert_ne!(
            class.engine.run(query, &doc),
            rfc,
            "{}: {} on {query}",
            class.name,
            class.engine.name()
        );
    }
}
