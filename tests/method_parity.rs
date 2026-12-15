//! Golden parity with the JavaScript calculation-method catalog (tools/gen-method-golden.cjs).
use mihrab_core::method_catalog::{method_catalog, method_label};
use serde_json::{json, Value};
use std::path::Path;

#[test]
fn method_catalog_matches_javascript() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/method-golden.json");
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut failures = Vec::new();
    for (i, c) in golden["cases"].as_array().unwrap().iter().enumerate() {
        let (loc, config) = (&c["input"]["location"], &c["input"]["config"]);
        let actual = json!({ "catalog": method_catalog(loc, config), "label": method_label(loc, config) });
        let (a, e) = (actual.to_string(), c["output"].to_string());
        if a != e {
            let at = a.chars().zip(e.chars()).position(|(x, y)| x != y).unwrap_or(0);
            let w = |s: &str| s.chars().skip(at.saturating_sub(60)).take(200).collect::<String>();
            failures.push(format!("#{i} {}\n    js   …{}\n    rust …{}", c["input"], w(&e), w(&a)));
        }
    }
    assert!(failures.is_empty(), "{} of {} differ:\n{}", failures.len(), golden["cases"].as_array().unwrap().len(), failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n"));
}
