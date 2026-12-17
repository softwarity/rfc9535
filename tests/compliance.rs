//! The JSONPath Compliance Test Suite
//! (github.com/jsonpath-standard/jsonpath-compliance-test-suite, the
//! `tests/cts` submodule, BSD-2-Clause): every query compiles or is refused
//! as the suite says, and selects the values it lists, in its order (or in
//! one of the orders it allows), with their normalized paths.

use rfc9535::JsonPath;
use serde_json::Value;

#[test]
fn compliance_test_suite() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cts/cts.json");
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{path}: {e}; run `git submodule update --init`"));
    let cts: Value = serde_json::from_str(&text).unwrap();
    let tests = cts["tests"].as_array().unwrap();
    let mut failed = Vec::new();
    for t in tests {
        let name = t["name"].as_str().unwrap();
        let selector = t["selector"].as_str().unwrap();
        let invalid = t["invalid_selector"].as_bool().unwrap_or(false);
        let outcome = match JsonPath::compile(selector) {
            Err(e) if invalid => {
                // The position is within the query.
                assert!(
                    e.position().is_some_and(|p| p <= selector.len()),
                    "{name}: {e}"
                );
                Ok(())
            }
            Err(e) => Err(format!("refused: {e}")),
            Ok(_) if invalid => Err("accepted".to_owned()),
            Ok(q) => check(&q, t),
        };
        if let Err(why) = outcome {
            failed.push(format!("{name}: {selector}: {why}"));
        }
    }
    println!("{} of {} passed", tests.len() - failed.len(), tests.len());
    assert!(tests.len() >= 753, "the suite has {} tests", tests.len());
    assert!(
        failed.is_empty(),
        "{} failed:\n{}",
        failed.len(),
        failed.join("\n")
    );
}

fn check(q: &JsonPath, t: &Value) -> Result<(), String> {
    let doc = &t["document"];
    let values = Value::Array(
        q.query(doc)
            .map_err(|e| e.to_string())?
            .into_iter()
            .cloned()
            .collect(),
    );
    let located = q.query_located(doc).map_err(|e| e.to_string())?;
    let located_values = Value::Array(located.iter().map(|n| n.value().clone()).collect());
    let paths = Value::Array(
        located
            .iter()
            .map(|n| Value::String(n.path().to_string()))
            .collect(),
    );
    if values != located_values {
        return Err(format!("query {values} but query_located {located_values}"));
    }
    // Each normalized path selects its node.
    for n in &located {
        let again = JsonPath::compile(&n.path().to_string()).map_err(|e| e.to_string())?;
        if again.query(doc).map_err(|e| e.to_string())? != [n.value()] {
            return Err(format!("{} does not select its node", n.path()));
        }
        if n.path().get(doc) != Some(n.value()) {
            return Err(format!("{} does not resolve to its node", n.path()));
        }
    }
    if q.matches(doc).map_err(|e| e.to_string())? == located.is_empty() {
        return Err("matches() disagrees with query()".to_owned());
    }
    // The same answer on the JSON text, compact and indented.
    #[cfg(feature = "raw")]
    for text in [
        serde_json::to_vec(doc).unwrap(),
        serde_json::to_vec_pretty(doc).unwrap(),
    ] {
        if q.matches_slice(&text).map_err(|e| e.to_string())? == located.is_empty() {
            return Err("matches_slice() disagrees with query()".to_owned());
        }
    }
    match (t.get("result"), t.get("results")) {
        (Some(r), _) => {
            if &values != r {
                return Err(format!("selected {values}, expected {r}"));
            }
            if paths != t["result_paths"] {
                return Err(format!("paths {paths}, expected {}", t["result_paths"]));
            }
        }
        (None, Some(rs)) => {
            let rs = rs.as_array().unwrap();
            let Some(i) = rs.iter().position(|r| r == &values) else {
                return Err(format!("selected {values}, expected one of {rs:?}"));
            };
            if paths != t["results_paths"][i] {
                return Err(format!("paths {paths}, expected {}", t["results_paths"][i]));
            }
        }
        (None, None) => return Err("no result in the suite".to_owned()),
    }
    Ok(())
}
