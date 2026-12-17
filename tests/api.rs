//! The public API: results, normalized paths, errors and limits.

use rfc9535::{ErrorKind, JsonPath, Limits, NormalizedPath, PathElement};
use serde_json::{Value, json};

fn store() -> Value {
    // RFC 9535, Figure 1.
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

fn values(q: &str, doc: &Value) -> Vec<Value> {
    JsonPath::compile(q)
        .unwrap_or_else(|e| panic!("{q}: {e}"))
        .query(doc)
        .unwrap()
        .into_iter()
        .cloned()
        .collect()
}

fn paths(q: &str, doc: &Value) -> Vec<String> {
    JsonPath::compile(q)
        .unwrap()
        .query_located(doc)
        .unwrap()
        .iter()
        .map(|n| n.path().to_string())
        .collect()
}

#[test]
fn rfc_examples() {
    // RFC 9535, Table 2.
    let doc = store();
    assert_eq!(
        values("$.store.book[*].author", &doc),
        [
            "Nigel Rees",
            "Evelyn Waugh",
            "Herman Melville",
            "J. R. R. Tolkien"
        ]
    );
    assert_eq!(values("$..author", &doc).len(), 4);
    assert_eq!(values("$.store.*", &doc).len(), 2);
    assert_eq!(values("$.store..price", &doc).len(), 5);
    assert_eq!(values("$..book[2]", &doc)[0]["title"], "Moby Dick");
    assert_eq!(values("$..book[2].author", &doc), ["Herman Melville"]);
    assert_eq!(
        values("$..book[2].publisher", &doc),
        [] as [serde_json::Value; 0]
    );
    assert_eq!(
        values("$..book[-1]", &doc)[0]["title"],
        "The Lord of the Rings"
    );
    assert_eq!(values("$..book[0,1]", &doc).len(), 2);
    assert_eq!(values("$..book[:2]", &doc).len(), 2);
    assert_eq!(
        paths("$..book[?@.isbn]", &doc),
        ["$['store']['book'][2]", "$['store']['book'][3]"]
    );
    assert_eq!(
        values("$..book[?@.price<10].title", &doc),
        ["Sayings of the Century", "Moby Dick"]
    );
    assert_eq!(values("$..*", &doc).len(), 27);
    assert_eq!(
        values("$.store.book[?search(@.author, 'Tolk')].price", &doc),
        [22.99]
    );
    assert_eq!(
        values("$.store.book[?match(@.title, 'M.*')].isbn", &doc),
        ["0-553-21311-3"]
    );
    assert_eq!(
        values("$.store.book[?length(@.title) > 20].price", &doc),
        [8.95, 22.99]
    );
    assert_eq!(values("$.store[?count(@.*) == 2]", &doc).len(), 1);
    assert_eq!(values("$..[?value(@.color) == 'red'].price", &doc), [399]);
}

#[test]
fn nodelists_keep_order_and_duplicates() {
    let doc = json!(["a", "b", "c"]);
    assert_eq!(values("$[0, 0, -1]", &doc), ["a", "a", "c"]);
    assert_eq!(values("$[::-1]", &doc), ["c", "b", "a"]);
    assert_eq!(values("$[1:]", &doc), ["b", "c"]);
    assert_eq!(values("$[5:1:-2]", &doc), ["c"]);
    assert_eq!(values("$[::0]", &doc), [] as [serde_json::Value; 0]);
    assert_eq!(paths("$[*, 1]", &doc), ["$[0]", "$[1]", "$[2]", "$[1]"]);
    // Descendants: the node before its children, in document order.
    let doc = json!({"a": [{"a": 1}, {"b": {"a": 2}}]});
    assert_eq!(
        paths("$..a", &doc),
        ["$['a']", "$['a'][0]['a']", "$['a'][1]['b']['a']"]
    );
}

#[test]
fn compares_as_the_rfc() {
    let doc = json!([
        {"n": 1}, {"n": 1.0}, {"n": 2}, {"n": "1"}, {"n": null}, {"n": [1]},
        {"n": {"a": 1}}, {"n": true}, {}
    ]);
    let count = |q: &str| values(q, &doc).len();
    assert_eq!(count("$[?@.n == 1]"), 2);
    assert_eq!(count("$[?@.n == 1e0]"), 2);
    assert_eq!(count("$[?@.n < 2]"), 2);
    assert_eq!(count("$[?@.n <= 2]"), 3);
    assert_eq!(count("$[?@.n != 1]"), 7);
    assert_eq!(count("$[?@.n == null]"), 1);
    assert_eq!(count("$[?@.n == $[0].n]"), 2);
    // Nothing equals only Nothing.
    assert_eq!(count("$[?@.m == @.x]"), 9);
    assert_eq!(count("$[?@.n == @.x]"), 1);
    assert_eq!(count("$[?@.m <= @.x]"), 9);
    assert_eq!(count("$[?@.m < @.x]"), 0);
    // Arrays and objects equal deeply, numbers by value.
    let doc = json!({"a": [1, {"b": [2.0]}], "c": [1.0, {"b": [2]}], "d": [1, {"b": [3]}]});
    assert_eq!(values("$[?@ == $.a]", &doc).len(), 2);
    // Strings by code point.
    let doc = json!(["a", "b", "é", "z", "😀"]);
    assert_eq!(values("$[?@ > 'z']", &doc), ["é", "😀"]);
    // Integers beyond 2^53 exactly.
    let doc = json!([9_007_199_254_740_993_u64]);
    assert_eq!(
        values("$[?@ == 9007199254740992]", &doc),
        [] as [serde_json::Value; 0]
    );
    assert_eq!(values("$[?@ == 9007199254740993]", &doc).len(), 1);
    assert_eq!(values("$[?@ < 1e400]", &doc).len(), 1);
}

#[test]
fn functions() {
    let doc = json!([
        {"s": "héllo", "a": [1, 2], "o": {"x": 1}},
        {"s": "ab\ncd", "p": "b.c"},
        {"s": "abxc", "p": "b.c"},
        {"s": "abc", "p": "(", "a": []}
    ]);
    assert_eq!(values("$[?length(@.s) == 5].s", &doc), ["héllo", "ab\ncd"]);
    assert_eq!(values("$[?length(@.a) == 2].s", &doc), ["héllo"]);
    assert_eq!(values("$[?length(@.o) == 1].s", &doc), ["héllo"]);
    assert_eq!(values("$[?length(@.x) == 0]", &doc).len(), 0);
    assert_eq!(values("$[?count(@.*) == 2].s", &doc), ["ab\ncd", "abxc"]);
    // Patterns from the document; '.' is not a line break; an invalid
    // pattern is false.
    assert_eq!(values("$[?search(@.s, @.p)].s", &doc), ["abxc"]);
    assert_eq!(
        values("$[?match(@.s, @.p)]", &doc),
        [] as [serde_json::Value; 0]
    );
    assert_eq!(
        values("$[?!search(@.s, @.p)].s", &doc),
        ["héllo", "ab\ncd", "abc"]
    );
    assert_eq!(values("$[?match(@.s, 'a.*')].s", &doc), ["abxc", "abc"]);
    assert_eq!(
        values("$[?match(@.s, '\\\\d+')]", &doc),
        [] as [serde_json::Value; 0]
    );
    assert_eq!(values("$[?value(@..x) == 1].s", &doc), ["héllo"]);
    assert_eq!(
        values("$[?value(@.*) == 'abc'].s", &doc),
        Vec::<Value>::new()
    );
    assert_eq!(values("$[?length(value(@.s)) == 3].s", &doc), ["abc"]);
}

#[test]
fn normalized_paths_escape_names() {
    let doc = json!({"a'b": 1, "c\\d": 2, "\u{1}\u{1f}\n": 3, "é": 4, "\u{7f}": 5});
    let mut got = paths("$.*", &doc);
    got.sort();
    let mut want = vec![
        r"$['a\'b']",
        r"$['c\\d']",
        r"$['\u0001\u001f\n']",
        "$['é']",
        "$['\u{7f}']",
    ];
    want.sort_unstable();
    assert_eq!(got, want);
    let path = NormalizedPath::from(vec![PathElement::Name("\u{8}\u{c}\r\t".into())]);
    assert_eq!(path.to_string(), r"$['\b\f\r\t']");
}

#[test]
fn refuses_invalid_queries() {
    for (q, kind, at) in [
        ("", ErrorKind::Syntax, 0),
        ("$ ", ErrorKind::Syntax, 1),
        (" $", ErrorKind::Syntax, 0),
        ("$.", ErrorKind::Syntax, 2),
        ("$..", ErrorKind::Syntax, 3),
        ("$[01]", ErrorKind::Syntax, 2),
        ("$[-0]", ErrorKind::Syntax, 2),
        ("$[9007199254740992]", ErrorKind::Syntax, 2),
        ("$[?@.a]x", ErrorKind::Syntax, 7),
        ("$['\\x']", ErrorKind::Syntax, 4),
        ("$[\"\\'\"]", ErrorKind::Syntax, 4),
        ("$['\\uD800']", ErrorKind::Syntax, 9),
        ("$['\\uDC00']", ErrorKind::Syntax, 5),
        ("$[?(@.a]", ErrorKind::Syntax, 7),
        ("$[?@.a == 01]", ErrorKind::Syntax, 10),
        ("$[?@.a == 1.]", ErrorKind::Syntax, 12),
        ("$[?@.a == truex]", ErrorKind::Syntax, 10),
        ("$[?foo(@)]", ErrorKind::UnknownFunction, 3),
        ("$[?true(@)]", ErrorKind::UnknownFunction, 3),
        ("$[?length(@, 1) == 1]", ErrorKind::ArgumentCount, 3),
        ("$[?match(@) == 1]", ErrorKind::ArgumentCount, 3),
        ("$[?length(@.a)]", ErrorKind::Type, 3),
        ("$[?@.* == 1]", ErrorKind::Type, 3),
        ("$[?1 == @..a]", ErrorKind::Type, 8),
        ("$[?@[ 0 ] == 1]", ErrorKind::Type, 3),
        ("$[?count(1) == 1]", ErrorKind::Type, 9),
        ("$[?length(@.*) == 1]", ErrorKind::Type, 10),
        ("$[?match(@.a, 'a') == true]", ErrorKind::Type, 3),
        ("$[?1]", ErrorKind::Type, 3),
        ("$[?!1]", ErrorKind::Type, 4),
        ("$[?!length(@)]", ErrorKind::Type, 4),
        ("$[?count(@.a == 1) > 0]", ErrorKind::Type, 9),
        ("$[?length(!@.a) > 0]", ErrorKind::Type, 10),
    ] {
        let err = JsonPath::compile(q).expect_err(q);
        assert_eq!((err.kind(), err.position()), (kind, Some(at)), "{q}: {err}");
    }
}

#[test]
fn accepts_what_the_grammar_allows() {
    for q in [
        "$",
        "$ .a",
        "$\t[ 'a' ,\"b\" ]",
        "$[?@.a==-0]",
        "$[?@.a==1E+2]",
        "$[?@.a==1.5e-3]",
        "$[ 1 : 2 : 3 ]",
        "$[::]",
        "$[?!(@.a)]",
        "$[?! @.a]",
        "$[? @ ]",
        "$..[?@]",
        "$.true.null.false",
        "$[?@.a == null]",
        "$[?value(@.a) == value($.b)]",
        "$[?search(@, value(@.p))]",
        "$.a_b1.☺.😀._",
    ] {
        assert!(JsonPath::compile(q).is_ok(), "{q}");
    }
}

#[test]
fn limits() {
    // Query length and nesting.
    let long = format!("${}", ".a".repeat(40_000));
    assert!(JsonPath::compile(&long).is_err());
    let err = JsonPath::compile(&long).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TooLong);
    let nested = |n: usize| format!("$[?{}@.a{}]", "(".repeat(n), ")".repeat(n));
    assert!(JsonPath::compile(&nested(62)).is_ok());
    assert_eq!(
        JsonPath::compile(&nested(100)).unwrap_err().kind(),
        ErrorKind::TooDeep
    );
    // Steps: the whole nodelist exceeds the budget, its first node does not.
    let wide = Value::Array((0..100).map(|i| json!({"a": i})).collect());
    let path = JsonPath::compile_with("$[*]", Limits::default().with_max_steps(5)).unwrap();
    assert_eq!(
        path.query(&wide).unwrap_err().kind(),
        ErrorKind::LimitExceeded
    );
    assert!(path.matches(&wide).unwrap());
    // A quadratic query on a large document stops.
    let big = json!({"x": Value::Array((0..3000).map(|i| json!({"a": i})).collect())});
    let err = JsonPath::compile("$..[?$..[?@ == -1]]")
        .unwrap()
        .query(&big)
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    assert!(err.position().is_none());
    // Unlimited, it runs.
    let small = json!({"x": [{"a": 1}, {"a": -1}]});
    let path = JsonPath::compile_with("$..[?$..[?@ == -1]]", Limits::unlimited()).unwrap();
    // Every child of every node, since -1 is somewhere in the document.
    assert_eq!(path.query(&small).unwrap().len(), 5);
}

/// A document `depth` arrays deep, around `{"a": 1}`.
fn deep(depth: usize) -> Value {
    let mut v = json!({"a": 1});
    for _ in 0..depth {
        v = Value::Array(vec![v]);
    }
    v
}

/// Runs `f` on a thread with the usual 2 MiB stack.
fn small_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn deep_documents_stay_on_the_stack() {
    small_stack(|| {
        let doc = deep(100_000);
        let unlimited = Limits::unlimited();
        let path = JsonPath::compile_with("$..a", unlimited).unwrap();
        assert_eq!(path.query(&doc).unwrap(), [&json!(1)]);
        let located = path.query_located(&doc).unwrap();
        assert_eq!(located[0].path().len(), 100_001);
        // Deep equality.
        let eq = JsonPath::compile_with("$[?@ == $[0]]", unlimited).unwrap();
        assert_eq!(eq.query(&doc).unwrap().len(), 1);
        // Bounded by default.
        let err = JsonPath::compile("$..a").unwrap().query(&doc).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::DocumentTooDeep);
        let err = JsonPath::compile("$[?@ == $[0]]")
            .unwrap()
            .query(&doc)
            .unwrap_err();
        assert_eq!(err.kind(), ErrorKind::DocumentTooDeep);
        // serde_json drops a value recursively: too deep for this stack.
        std::mem::forget(doc);
    });
}

#[test]
fn long_queries_stay_on_the_stack() {
    small_stack(|| {
        let long = format!("${}", "[0]".repeat(21_000));
        let path = JsonPath::compile(&long).unwrap();
        assert_eq!(
            path.query(&json!([[1]])).unwrap(),
            [] as [&serde_json::Value; 0]
        );
    });
}

#[test]
fn nested_filters_stay_on_the_stack() {
    small_stack(|| {
        let unlimited = Limits::unlimited();
        let max = Limits::MAX_NESTING as usize;
        let nested = format!(
            "$..[?{}@..*{}]",
            "@..[?".repeat(max - 1),
            "]".repeat(max - 1)
        );
        let path = JsonPath::compile_with(&nested, unlimited).unwrap();
        assert!(path.query(&json!([[[1]]])).is_ok());
    });
}

#[test]
fn nested_parentheses_stay_on_the_stack() {
    small_stack(|| {
        let unlimited = Limits::unlimited();
        let max = Limits::MAX_NESTING as usize;
        let parens = format!(
            "$[?{}@{}]",
            "!(".repeat(max / 2 - 1),
            ")".repeat(max / 2 - 1)
        );
        let path = JsonPath::compile_with(&parens, unlimited).unwrap();
        assert!(path.query(&json!([1])).is_ok());
        let calls = format!(
            "$[?{}@{} == 1]",
            "length(value(".repeat(30),
            "))".repeat(30)
        );
        assert!(JsonPath::compile_with(&calls, unlimited).is_err());
    });
}

#[test]
fn nested_patterns_stay_on_the_stack() {
    small_stack(|| {
        // A pattern from the document nested beyond what regex compiles.
        let pattern = format!("{}a{}", "(".repeat(50_000), ")".repeat(50_000));
        let doc = json!([{"s": "a", "p": pattern}]);
        let path = JsonPath::compile("$[?match(@.s, @.p)]").unwrap();
        assert_eq!(path.query(&doc).unwrap(), [] as [&serde_json::Value; 0]);
    });
}

#[test]
fn regex_literals_are_compiled_once() {
    let path = JsonPath::compile("$[?match(@, '[a-z]+') || match(@, '[a-z]+')]").unwrap();
    let doc = Value::Array((0..1000).map(|i| json!(format!("x{i}"))).collect());
    assert_eq!(path.query(&doc).unwrap(), [] as [&serde_json::Value; 0]);
    let doc = Value::Array((0..1000).map(|_| json!("abc")).collect());
    assert_eq!(path.query(&doc).unwrap().len(), 1000);
}

#[test]
fn display_and_equality() {
    let a = JsonPath::compile("$.a").unwrap();
    assert_eq!(a.to_string(), "$.a");
    assert_eq!(format!("{a:?}"), "JsonPath(\"$.a\")");
    assert_eq!(a, "$.a".parse().unwrap());
    assert_ne!(a, a.with_limits(Limits::unlimited()));
}

/// The evaluation steps of the security audit's denial-of-service cases:
/// each stops on the budget, quickly, instead of running for seconds.
#[test]
fn work_is_counted_in_steps() {
    let limited = |q: &str, doc: &Value| {
        let start = std::time::Instant::now();
        let err = JsonPath::compile(q).unwrap().query(doc).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::LimitExceeded, "{q}");
        assert!(
            start.elapsed().as_secs() < 2,
            "{q} took {:?}",
            start.elapsed()
        );
    };
    // Every child examined by a descendant segment, per item: quadratic.
    let zeros = Value::Array(vec![json!(0); 20_000]);
    limited("$[?$..a]", &zeros);
    // Every part of a logical expression.
    let wide = format!("$[?{}@ == 2]", "@ == 1 || ".repeat(2000));
    limited(&wide, &zeros);
    // Strings compared, counted, matched, by their length.
    let long = json!({"s": "a".repeat(1 << 20), "t": "a".repeat(1 << 20), "a": vec![0; 1000]});
    limited("$.a[?length($.s) > 0]", &long);
    limited("$.a[?$.s == $.t]", &long);
    limited("$.a[?search($.s, 'b')]", &long);
    // Deep equality, element by element.
    let arrays = json!({"x": vec![0; 100_000], "y": vec![0; 100_000], "a": vec![0; 100]});
    limited("$.a[?$.x == $.y]", &arrays);
    // Normalized paths, by their length.
    let mut key = serde_json::Map::new();
    key.insert("k".repeat(100_000), Value::Array(vec![json!(0); 1000]));
    let err = JsonPath::compile("$.*.*")
        .unwrap()
        .query_located(&Value::Object(key))
        .unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
}

#[test]
fn regular_expressions_are_bounded() {
    // Distinct patterns in a query.
    let many = (0..17)
        .map(|i| format!("match(@, 'a{i}')"))
        .collect::<Vec<_>>()
        .join(" || ");
    let err = JsonPath::compile(&format!("$[?{many}]")).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::TooManyRegexes);
    assert!(err.position().is_some());
    let sixteen = (0..16)
        .map(|i| format!("match(@, 'a{i}')"))
        .collect::<Vec<_>>()
        .join(" || ");
    assert!(JsonPath::compile(&format!("$[?{sixteen}]")).is_ok());
    // Patterns taken from the document, per evaluation.
    let doc = Value::Array(
        (0..20)
            .map(|i| json!({"s": "a", "p": format!("a{{{i}}}")}))
            .collect(),
    );
    let path = JsonPath::compile("$[?match(@.s, @.p)]").unwrap();
    let err = path.query(&doc).unwrap_err();
    assert_eq!(err.kind(), ErrorKind::LimitExceeded);
    // The same pattern again is compiled once.
    let same = Value::Array(vec![json!({"s": "a", "p": "a"}); 100]);
    assert_eq!(path.query(&same).unwrap().len(), 100);
    // A pattern too large for the size limit is false.
    let doc = json!(["a"]);
    assert_eq!(
        JsonPath::compile("$[?match(@, '\\\\p{L}{1000}')]")
            .unwrap()
            .query(&doc)
            .unwrap()
            .len(),
        0
    );
}

#[test]
fn deep_equality() {
    let doc = json!({
        "a": [1, 2], "b": [1], "c": {"x": 1}, "d": {"y": 1}, "e": {"x": 1},
        "f": [[1, {"x": [2]}]], "g": [[1, {"x": [3]}]], "h": [[1, {"x": [2]}]],
        "i": [[1, {"x": [2, 3]}]], "j": {"x": {"y": 1}}, "k": {"x": {"z": 1}}
    });
    let eq = |a: &str, b: &str| {
        JsonPath::compile(&format!("$[?$.{a} == $.{b}]"))
            .unwrap()
            .matches(&doc)
            .unwrap()
    };
    assert!(!eq("a", "b"));
    assert!(!eq("c", "d"));
    assert!(eq("c", "e"));
    assert!(!eq("f", "g"));
    assert!(eq("f", "h"));
    assert!(!eq("f", "i"));
    assert!(!eq("j", "k"));
    assert!(!eq("a", "c"));
    // The depth reached through a comparison counts from the root.
    let doc = json!({"a": {"b": [[1]]}});
    let path =
        JsonPath::compile_with("$[?@.b == @.b]", Limits::default().with_max_depth(3)).unwrap();
    assert_eq!(
        path.query(&doc).unwrap_err().kind(),
        ErrorKind::DocumentTooDeep
    );
    let path =
        JsonPath::compile_with("$[?@.b == @.b]", Limits::default().with_max_depth(4)).unwrap();
    assert_eq!(path.query(&doc).unwrap().len(), 1);
}

#[test]
fn depth_is_checked_alike() {
    // An empty array at the deepest level: no child is reached.
    let doc = json!({"a": []});
    let limits = Limits::default().with_max_depth(1);
    for q in ["$.a[*]", "$.a..*", "$.a[?@]", "$.a[0]"] {
        let path = JsonPath::compile_with(q, limits).unwrap();
        assert_eq!(path.query(&doc).unwrap().len(), 0, "{q}");
    }
}

#[test]
fn absolute_nested_filters_stay_on_the_stack() {
    // Absolute queries in filters evaluate at every level, whatever the
    // document: the deepest recursion of evaluation.
    small_stack(|| {
        let n = Limits::MAX_NESTING as usize;
        let q = format!("${}{}", "[?$".repeat(n), " && @ || @]".repeat(n));
        let path = JsonPath::compile_with(&q, Limits::unlimited()).unwrap();
        assert!(path.query(&json!([1])).is_ok());
        let q = format!("${}{}", "[?count($".repeat(n / 2), ") > 0]".repeat(n / 2));
        let path = JsonPath::compile_with(&q, Limits::unlimited()).unwrap();
        assert!(path.query(&json!([1])).is_ok());
    });
}

#[test]
fn error_positions() {
    for (q, kind, at) in [
        ("$[?@.a == 'x]", ErrorKind::Syntax, 10),
        ("$['a\\", ErrorKind::Syntax, 2),
        ("$[?!(@.a)]", ErrorKind::Syntax, usize::MAX),
    ] {
        match JsonPath::compile(q) {
            Ok(_) => assert_eq!(at, usize::MAX, "{q} compiled"),
            Err(e) => assert_eq!((e.kind(), e.position()), (kind, Some(at)), "{q}: {e}"),
        }
    }
}
