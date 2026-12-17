//! Evaluation on JSON text (`JsonPath::matches_slice`, the `raw` feature).

#![cfg(feature = "raw")]

use rfc9535::{ErrorKind, JsonPath, Limits};
use serde_json::Value;

/// `matches_slice` on `text` gives what `matches` gives on its value.
fn same(q: &str, text: &str) -> bool {
    let path = JsonPath::compile(q).unwrap();
    let value: Value = serde_json::from_str(text).unwrap();
    let parsed = path.matches(&value).unwrap();
    let raw = path.matches_slice(text.as_bytes()).unwrap();
    assert_eq!(raw, parsed, "{q} on {text}");
    raw
}

#[test]
fn agrees_with_the_parsed_value() {
    let store = r#"{ "store": {
        "book": [
          { "category": "reference", "author": "Nigel Rees", "title": "Sayings", "price": 8.95 },
          { "category": "fiction", "author": "J. R. R. Tolkien", "isbn": "0-395-19395-8", "price": 22.99 }
        ],
        "bicycle": { "color": "red", "price": 399 } } }"#;
    for (q, expected) in [
        ("$.store.bicycle.color", true),
        ("$.store.book[?@.price < 10]", true),
        ("$.store.book[?@.price < 5]", false),
        ("$..isbn", true),
        ("$..[?@.color == 'red']", true),
        ("$.store.book[?search(@.author, 'Tolk')]", true),
        ("$.store.book[?length(@.title) == 7]", true),
        ("$.store.book[-1].price", true),
        ("$.store.book[5]", false),
        ("$.store.book[::-1]", true),
        ("$.store.book[1:]", true),
        ("$[?count(@.book[*]) == 2]", true),
        ("$.store[?@.color == $.store.bicycle.color]", true),
        ("$[?@.bicycle == $.store.bicycle]", true),
        ("$.store.book[?value(@..price) > 20]", true),
    ] {
        assert_eq!(same(q, store), expected, "{q}");
    }
}

#[test]
fn reads_names_numbers_and_strings_as_serde_json() {
    // The last of duplicate names, as serde_json keeps it.
    assert!(same("$[?@.a == 3]", r#"[{"a": 1, "a": 3}]"#));
    assert!(same("$[?count(@.*) == 1]", r#"[{"a": 1, "a": 3}]"#));
    // Escaped names and strings.
    assert!(same("$['é\\n']", r#"{"\u00e9\n": 1}"#));
    assert!(same("$[?@ == '😀']", r#"["\ud83d\ude00"]"#));
    // Numbers by value.
    assert!(same("$[?@ == 1]", "[1.0]"));
    assert!(same("$[?@ == 100]", "[1e2]"));
    assert!(same(
        "$[?@ > 18446744073709551615]",
        "[18446744073709551616]"
    ));
    assert!(same(
        "$[?@ == -9223372036854775808]",
        "[-9223372036854775808]"
    ));
    // Blank space anywhere JSON allows it.
    assert!(same("$.a[1]", " \n{ \"a\" :\t[ 1 , 2 ] } \r\n"));
}

#[test]
fn reads_only_what_it_needs() {
    let path = JsonPath::compile("$.header.type").unwrap();
    // The values skipped are not checked, but for their brackets and
    // quotes: an object is scanned to its end, since the last of members
    // with the same name is the one that counts.
    assert!(
        path.matches_slice(br#"{"header": {"type": "order"}, "body": [1, 2, oops]}"#)
            .unwrap()
    );
    assert!(
        path.matches_slice(br#"{"header": {"type": "order"}, "body": [1, 2"#)
            .is_err()
    );
    // What is read must be JSON.
    let err = path
        .matches_slice(br#"{"header": {"type" "order"}}"#)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::InvalidJson);
    assert!(err.message().contains("byte"));
    for text in [&b""[..], b"  ", b"{", b"\xff"] {
        assert!(path.matches_slice(text).is_err(), "{text:?}");
    }
    // An array has no member "header": nothing past its '[' is read.
    assert!(!path.matches_slice(b"[1,").unwrap());
}

#[test]
fn is_bounded() {
    // Reading the text costs steps.
    let big = format!("{{\"a\": [{}0], \"b\": 1}}", "1,".repeat(100_000));
    let path = JsonPath::compile_with("$.b", Limits::default().with_max_steps(100)).unwrap();
    assert_eq!(
        path.matches_slice(big.as_bytes()).unwrap_err().kind(),
        ErrorKind::LimitExceeded
    );
    assert!(
        JsonPath::compile("$.b")
            .unwrap()
            .matches_slice(big.as_bytes())
            .unwrap()
    );
    // Depth: a query that finds nothing walks all the way down.
    let deep = format!("{}1{}", "[".repeat(1000), "]".repeat(1000));
    let err = JsonPath::compile("$..[?@ == 2]")
        .unwrap()
        .matches_slice(deep.as_bytes())
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::DocumentTooDeep);
    // Skipping deeply nested values does not recurse.
    let deeper = format!("[{}1{}, 2]", "[".repeat(1_000_000), "]".repeat(1_000_000));
    assert!(
        JsonPath::compile("$[1]")
            .unwrap()
            .matches_slice(deeper.as_bytes())
            .unwrap()
    );
}
