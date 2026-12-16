//! Golden parity with the JavaScript hadith engine on the real seed and sharh data
//! (tools/gen-hadith-golden.cjs). Libraries are compared by the SHA-256 of their exact JSON text.
use mihrab_core::hadith::{normalize_sharh_text, Hadiths};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

fn read(path: &str) -> Value {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join(path);
    serde_json::from_str(&std::fs::read_to_string(p).expect("data file")).expect("json")
}

fn sha(v: &Value) -> String {
    Sha256::digest(serde_json::to_string(v).unwrap().as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn render(r: &Result<Value, String>) -> String {
    match r {
        Ok(v) => serde_json::to_string(v).unwrap(),
        Err(e) => format!("ERROR {e}"),
    }
}

fn expected(case: &Value) -> Result<Value, String> {
    match case.get("error") {
        Some(e) => Err(e.as_str().unwrap().to_string()),
        None => Ok(case["output"].clone()),
    }
}

/// Replays a fixed HadeethEnc response the way the JavaScript engine's fetch mock answered it.
fn respond(responses: &Value, url: &str) -> Result<Value, String> {
    match responses.as_array().unwrap().iter().find(|r| url.starts_with(r["url"].as_str().unwrap())) {
        None => Err("HTTP 404".into()),
        Some(r) if r["ok"] == false => Err("HTTP 500".into()),
        Some(r) => Ok(r["body"].clone()),
    }
}

#[test]
fn hadith_engine_matches_javascript() {
    let golden = read("tests/golden/hadith-golden.json");
    let seeds_v = read("../mihrab-legacy/mihrab-phone/data/seed-hadiths.json");
    let seeds = seeds_v.as_array().unwrap();
    let sharh = read("../mihrab-legacy/mihrab-phone/data/local-hadith-sharh.json");
    let now = golden["now"].as_str().unwrap();
    let open = |stored: Option<&Value>| Hadiths::open(stored, seeds, Some(&sharh), now).0;
    let base = open(None);

    let mut failures = Vec::new();
    let mut check = |label: String, actual: Result<Value, String>, want: Result<Value, String>| {
        if render(&actual) != render(&want) {
            failures.push(format!(
                "{label}\n  expected {}\n  actual   {}",
                render(&want).chars().take(500).collect::<String>(),
                render(&actual).chars().take(500).collect::<String>()
            ));
        }
    };

    for (i, case) in golden["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let label = format!("#{i} {} {}", case["fn"], case.get("name").map(|n| n.to_string()).unwrap_or_default());
        let key = input["key"].as_str();
        match case["fn"].as_str().unwrap() {
            "open" => {
                let lib = open(input.get("cached").filter(|c| !c.is_null()));
                let n = lib.db["hadiths"].as_array().map(Vec::len).unwrap_or(0);
                check(label, Ok(json!({"dbHash": sha(&lib.db), "count": n})), expected(case));
            }
            "state" => check(label, Ok(base.state()), expected(case)),
            "library" => check(label, Ok(base.library(&input["query"], &input["offset"], &input["limit"])), expected(case)),
            "detailsAll" => {
                let mut wrong = Vec::new();
                for (id, want) in case["output"].as_object().unwrap() {
                    let got = base.export_hadith(Some(id)).map(|v| sha(&v)).unwrap_or_default();
                    if got != want.as_str().unwrap() {
                        wrong.push(id.clone());
                    }
                }
                let total = case["output"].as_object().unwrap().len();
                check(format!("{label} ({} of {total} differ)", wrong.len()), Ok(json!(wrong.iter().take(8).collect::<Vec<_>>())), Ok(json!([])));
            }
            "details" => check(label, base.export_hadith(key), expected(case)),
            "markdown" => check(label, base.markdown(key, input["includeSharh"].as_bool().unwrap()).map(Value::String), expected(case)),
            "sourceUrl" => check(label, base.source_url(key).map(Value::String), expected(case)),
            "normalizeSharhText" => {
                check(label, Ok(Value::String(normalize_sharh_text(input["text"].as_str().unwrap()))), expected(case))
            }
            "select" => {
                let mut lib = open(None);
                let r = lib.select(key.unwrap()).map(|c| c.value);
                check(label.clone(), r, expected(case));
                check(format!("{label} db"), Ok(json!(sha(&lib.db))), Ok(case["dbHash"].clone()));
            }
            "rotation" => {
                let mut lib = open(None);
                let mut got = Vec::new();
                for step in input["steps"].as_array().unwrap() {
                    let mut draws: Vec<f64> = step["random"].as_array().unwrap().iter().map(|d| d.as_f64().unwrap()).collect();
                    draws.reverse();
                    let mut draw = || draws.pop().expect("JavaScript drew the same number of times");
                    let state = lib.for_prayer(step["key"].as_str().unwrap(), step["force"].as_bool().unwrap(), &mut draw).value;
                    got.push(json!({"id": state["hadith"]["id"], "shown": state["shownCount"], "remaining": state["remainingCount"]}));
                }
                check(label.clone(), Ok(Value::Array(got)), expected(case));
                check(format!("{label} db"), Ok(json!(sha(&lib.db))), Ok(case["dbHash"].clone()));
            }
            "fromHadeethEnc" => {
                check(label, Ok(Hadiths::from_hadeethenc(&input["row"]).unwrap_or(Value::Null)), expected(case))
            }
            "sync" => {
                let mut lib = open(None);
                let responses = &input["responses"];
                let query = input["query"].as_str().unwrap();
                let result = (|| {
                    let url = Hadiths::search_url(query)?;
                    let search = respond(responses, &url)?;
                    let (ids, details_url) = Hadiths::search_ids(&search)?;
                    let details = respond(responses, &details_url)?;
                    lib.apply_search(query, &ids, &details, now).map(|c| c.value)
                })();
                check(label.clone(), result, expected(case));
                check(format!("{label} db"), Ok(json!(sha(&lib.db))), Ok(case["dbHash"].clone()));
            }
            "enrich" => {
                let mut lib = open(None);
                let k = key.unwrap();
                let result = if input["force"] == true {
                    (|| {
                        let url = lib.enrich_url(k)?;
                        let payload = respond(&input["responses"], &url)?;
                        lib.apply_enrich(k, Some(&payload)).map(|c| c.value)
                    })()
                } else {
                    lib.apply_enrich(k, None).map(|c| c.value)
                };
                check(label.clone(), result, expected(case));
                check(format!("{label} db"), Ok(json!(sha(&lib.db))), Ok(case["dbHash"].clone()));
            }
            other => panic!("unknown case {other}"),
        }
    }
    assert!(failures.is_empty(), "{} differences:\n{}", failures.len(), failures.join("\n"));
}
