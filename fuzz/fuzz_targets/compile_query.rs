//! Compiles and evaluates arbitrary input: `query NUL document`, or a query
//! alone against a fixed document. The crate must never panic, accept only
//! what it can evaluate, and stay within its limits.

#![no_main]

use libfuzzer_sys::fuzz_target;
use rfc9535::{JsonPath, Limits};
use serde_json::Value;

const DEFAULT_DOC: &str = r#"{"a": [1, 2.5, -3, "x", "a\nb", true, null, {"b": [], "c": {}}],
  "s": "héllo", "p": "h.*o", "q": "[a-", "n": 9007199254740993, "e": 1e300,
  "o": {"a": {"a": [[{"a": 1}]]}, "": 0, "'": "\\"}, "d": [[[[[[1]]]]]]}"#;

fuzz_target!(|data: &[u8]| {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (query, json) = text.split_once('\0').unwrap_or((text, DEFAULT_DOC));
    let limits = Limits::default()
        .with_max_steps(100_000)
        .with_max_regex_size(64 * 1024);
    let Ok(path) = JsonPath::compile_with(query, limits) else {
        return;
    };
    // On any text, valid or not: no panic.
    let raw = path.matches_slice(json.as_bytes());
    let Ok(doc) = serde_json::from_str::<Value>(json) else {
        return;
    };
    let values = path.query(&doc);
    let located = path.query_located(&doc);
    let matches = path.matches(&doc);
    // On valid JSON, the text gives the value's answer, unless reading the
    // text needs more steps.
    match (&raw, &path.matches(&doc)) {
        (Ok(r), Ok(m)) => assert_eq!(r, m, "matches_slice and matches disagree"),
        (Err(e), _) if e.kind() == rfc9535::ErrorKind::LimitExceeded => {}
        (Err(e), Err(f)) if e.kind() == f.kind() => {}
        (r, m) => panic!("matches_slice {r:?}, matches {m:?}"),
    }
    // The three agree.
    if let (Ok(values), Ok(located)) = (&values, &located) {
        assert_eq!(values.len(), located.len());
        assert_eq!(matches.as_ref().ok(), Some(&!values.is_empty()));
        for (v, n) in values.iter().zip(located) {
            assert!(std::ptr::eq(*v, n.value()));
            // A normalized path selects its node.
            assert_eq!(
                n.path().get(&doc).map(std::ptr::from_ref),
                Some(std::ptr::from_ref(*v))
            );
            let again =
                JsonPath::compile(&n.path().to_string()).expect("a normalized path is a query");
            assert!(again.is_singular());
        }
    }
    // A query written back compiles to the same.
    assert_eq!(
        JsonPath::compile_with(path.source(), limits).as_ref().ok(),
        Some(&path)
    );
});
