//! Golden parity with the small JavaScript engines (tools/gen-small-golden.cjs): performance profiles, network
//! policy and usage, bug-report links, support links.
use mihrab_core::config::Platform;
use mihrab_core::{feedback, performance, resource};
use serde_json::{json, Value};
use std::path::Path;

#[test]
fn small_engines_match_javascript() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/small-golden.json");
    let g: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let now = g["now"].as_str().unwrap();
    let now_ms = chrono::DateTime::parse_from_rfc3339(now).unwrap().timestamp_millis();
    let mut failures = Vec::new();
    for (i, c) in g["cases"].as_array().unwrap().iter().enumerate() {
        let input = &c["input"];
        let plat = || Platform::parse(input["platform"].as_str().unwrap()).unwrap();
        let actual: Result<Value, String> = match c["fn"].as_str().unwrap() {
            "performance" => Ok(performance::resolve(&input["config"], &input["hw"], &input["signals"])),
            "category" => Ok(json!(resource::category_for(plat(), input["url"].as_str().unwrap()))),
            "policy" => Ok(resource::policy(plat(), &input["config"])),
            "allowed" => Ok(json!(resource::allowed(plat(), &input["config"], input["category"].as_str().unwrap()))),
            "record" => {
                let mut usage = input["start"].clone();
                let mut after = Vec::new();
                for s in input["steps"].as_array().unwrap() {
                    resource::record(&mut usage, s[0].as_str().unwrap(), &s[1], s[2].as_bool().unwrap(), now, now_ms);
                    after.push(usage.clone());
                }
                Ok(json!(after))
            }
            "report" => feedback::build_report(plat(), &input["report"], input["issues"].as_str(), &input["context"]),
            "links" => Ok(feedback::sanitize_links(input)),
            other => panic!("unknown case {other}"),
        };
        let render = |r: &Result<Value, String>| match r {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERROR {e}"),
        };
        let expected = match c.get("error") {
            Some(e) => Err(e.as_str().unwrap().to_string()),
            None => Ok(c["output"].clone()),
        };
        if render(&actual) != render(&expected) {
            failures.push(format!("#{i} {} {}\n    js   {}\n    rust {}", c["fn"], input, render(&expected).chars().take(300).collect::<String>(), render(&actual).chars().take(300).collect::<String>()));
        }
    }
    assert!(failures.is_empty(), "{} differences:\n{}", failures.len(), failures.join("\n"));
}
