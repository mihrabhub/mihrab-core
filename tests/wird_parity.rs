//! Golden parity with the JavaScript Quran wird engine on the real Hafs and Warsh metadata
//! (tools/gen-wird-golden.cjs). Each case replays the same random draws and cycle-id bytes, and compares the
//! result and the stored settings file afterwards (by the SHA-256 of their exact JSON text).
use mihrab_core::config::{self, Platform};
use mihrab_core::wird::{self, Datasets, Random, Session};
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

#[test]
fn wird_engine_matches_javascript() {
    let golden = read("tests/golden/wird-golden.json");
    let mut data = Datasets::default();
    data.insert("hafs", read("../mihrab-legacy/mihrab-phone/data/quran-meta-hafs.json")).unwrap();
    data.insert("warsh", read("../mihrab-legacy/mihrab-phone/data/quran-meta-warsh.json")).unwrap();

    let mut failures = Vec::new();
    for case in golden["cases"].as_array().unwrap() {
        let input = &case["input"];
        let saved = input.get("saved").filter(|s| !s.is_null()).cloned();
        let mut draws: Vec<f64> = input["draws"].as_array().unwrap().iter().map(|d| d.as_f64().unwrap()).collect();
        draws.reverse();
        let mut bytes: Vec<[u8; 16]> = input["bytes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| {
                let v: Vec<u8> = b.as_array().unwrap().iter().map(|x| x.as_u64().unwrap() as u8).collect();
                v.try_into().unwrap()
            })
            .collect();
        bytes.reverse();
        let mut number = || draws.pop().expect("JavaScript drew the same number of times");
        let mut next_bytes = || bytes.pop().expect("JavaScript drew the same cycle ids");
        let mut rnd = Random { number: &mut number, bytes: &mut next_bytes };
        let mut s = Session {
            platform: Platform::Phone,
            saved,
            now_ms: input["now"].as_i64().unwrap(),
            fallback_zone: "Africa/Casablanca".into(),
            data: &data,
            saves: 0,
        };
        let op = &case["op"];
        let pd = op.get("prayerData").filter(|p| !p.is_null());
        let result: Result<Value, String> = match op["fn"].as_str().unwrap() {
            "status" => wird::full_status(pd, &mut s, &mut rnd),
            "advance" => wird::advance(op["type"].as_str().unwrap(), op.get("expected").filter(|e| !e.is_null()), &mut s, &mut rnd),
            "roll" => wird::roll_random(&mut s, &mut rnd),
            "setPosition" => wird::set_position(op["kind"].as_str().unwrap(), &op["requested"], &mut s, &mut rnd).map(Value::String),
            "saveBookmark" => wird::save_bookmark(op["kind"].as_str().unwrap(), op.get("bookmark"), op["migrate"].as_bool().unwrap(), &mut s)
                .map(|_| Value::Null),
            "convert" => {
                let previous = s.config()["quranWird"].clone();
                let next = config::deep_merge(&previous, &op["change"]);
                wird::convert_settings(&previous, &next, &mut s, &mut rnd)
            }
            "validate" => wird::validate_settings(&op["raw"], &data),
            other => panic!("unknown op {other}"),
        };
        let name = case["name"].as_str().unwrap();
        let got = match &result {
            Ok(v) if case.get("output").is_some() => serde_json::to_string(v).unwrap(),
            Ok(v) => sha(v),
            Err(e) => format!("ERROR {e}"),
        };
        let want = match (case.get("error"), case.get("output")) {
            (Some(e), _) => format!("ERROR {}", e.as_str().unwrap()),
            (None, Some(o)) => serde_json::to_string(o).unwrap(),
            (None, None) => case["outputHash"].as_str().unwrap().to_string(),
        };
        if got != want {
            failures.push(format!(
                "{name}: result\n  expected {}\n  actual   {}",
                want.chars().take(300).collect::<String>(),
                got.chars().take(300).collect::<String>()
            ));
        }
        let saved_hash = sha(s.saved.as_ref().unwrap_or(&Value::Null));
        if saved_hash != case["savedHash"].as_str().unwrap() {
            failures.push(format!("{name}: stored settings differ ({} saves)", s.saves));
        }
    }
    let total = golden["cases"].as_array().unwrap().len();
    assert!(failures.is_empty(), "{} differences in {total} cases:\n{}", failures.len(), failures.join("\n"));
    let _ = json!(null);
}

