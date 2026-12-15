//! Golden parity with the JavaScript settings engines the apps ship today (tools/gen-config-golden.cjs).
//! Outputs are compared as serialised JSON, so values, key order and error messages must all match.
use mihrab_core::config::{self, Platform};
use serde_json::Value;

fn golden() -> Value {
    serde_json::from_str(include_str!("golden/config-golden.json")).expect("golden file")
}

fn platform(v: &Value) -> Platform {
    Platform::parse(v.as_str().unwrap()).unwrap()
}

fn opt(v: &Value) -> Option<&Value> {
    (!v.is_null()).then_some(v)
}

#[test]
fn settings_engine_matches_javascript() {
    let g = golden();
    let mut failures = Vec::new();
    for (i, case) in g["cases"].as_array().unwrap().iter().enumerate() {
        let fun = case["fn"].as_str().unwrap();
        let input = &case["input"];
        let actual: Result<Value, String> = match fun {
            "normalize" => Ok(config::normalize_config(input)),
            "validate" => config::validate_config(input).map(|_| Value::Null),
            "deepMerge" => Ok(config::deep_merge(&input[0], &input[1])),
            "recordEdits" => Ok(config::record_edits(&input[0], &input[1], input[2].as_i64())),
            "getConfig" => Ok(config::get_config(platform(&input[0]), opt(&input[1])).config),
            "saveConfig" => config::save_config(
                platform(&input[0]),
                opt(&input[1]),
                &input[2],
                input[3].as_bool().unwrap(),
                opt(&input[4]),
                input[5].as_i64().unwrap(),
            ),
            other => panic!("unknown case {other}"),
        };
        let expected: Result<Value, String> = match case.get("error") {
            Some(e) => Err(e.as_str().unwrap().to_string()),
            None => Ok(case["output"].clone()),
        };
        let render = |r: &Result<Value, String>| match r {
            Ok(v) => serde_json::to_string(v).unwrap(),
            Err(e) => format!("ERROR {e}"),
        };
        if render(&actual) != render(&expected) {
            failures.push(format!(
                "#{i} {fun} {}\n  expected {}\n  actual   {}",
                serde_json::to_string(input).unwrap().chars().take(160).collect::<String>(),
                render(&expected).chars().take(400).collect::<String>(),
                render(&actual).chars().take(400).collect::<String>(),
            ));
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ:\n{}", failures.len(), g["cases"].as_array().unwrap().len(), failures.join("\n"));
}

#[test]
fn api_round_trip() {
    let saved = serde_json::json!({"notifications": {"prePrayerMinutes": 10}});
    let got = mihrab_core::api::dispatch(&serde_json::json!({"action": "config_get", "platform": "phone", "saved": saved})).unwrap();
    assert_eq!(got["config"]["notifications"]["prePrayerMinutes"], 10);
    let err = mihrab_core::api::dispatch(&serde_json::json!({
        "action": "config_save", "platform": "phone", "saved": saved,
        "patch": {"notifications": {"prePrayerMinutes": 0}}, "now": 1
    }))
    .unwrap_err();
    assert_eq!(err, "تنبيه الصلاة: اختر قيمة بين 1 و240.");
}
