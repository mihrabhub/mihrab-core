//! Golden parity with the JavaScript notification planner (tools/gen-notify-golden.cjs): the exact list of
//! notifications the phone hands to Android, custom-reminder planning on both platforms, validation and policy.
use mihrab_core::config::Platform;
use mihrab_core::notify;
use serde_json::{json, Value};
use std::path::Path;

#[test]
fn notification_planner_matches_javascript() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/notify-golden.json");
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut failures = Vec::new();
    let cases = golden["cases"].as_array().unwrap();
    for (i, case) in cases.iter().enumerate() {
        let input = &case["input"];
        let zone = "Africa/Casablanca";
        let actual: Result<Value, String> = match case["fn"].as_str().unwrap() {
            "plan" => notify::plan_alarms(
                &input["today"],
                &input["config"],
                &input["recommendation"],
                &input["days"],
                input["appNow"].as_f64().unwrap(),
                input["now"].as_f64().unwrap(),
                input["exact"].as_bool().unwrap(),
                zone,
            ),
            "validateReminders" => notify::validate_reminders(&input["rows"]).map(|_| Value::Null),
            "uniqueReminders" => Ok(notify::unique_reminders(&input["rows"])),
            "planReminders" => notify::plan_reminders(
                Platform::parse(input["platform"].as_str().unwrap()).unwrap(),
                &input["rows"],
                &input["config"],
                &input["days"],
                input["from"].as_f64().unwrap(),
                input["until"].as_f64().unwrap(),
                input["hasVideo"].as_bool().unwrap(),
                zone,
            ),
            "policy" => {
                let id = input["id"].as_str().unwrap();
                let friday = input["friday"].as_bool().unwrap();
                let (enabled, minutes) = notify::pre_prayer(&input["config"], id, friday);
                Ok(json!({"allowed": notify::prayer_allowed(&input["config"], id, friday), "pre": {"enabled": enabled, "minutes": minutes as i64}}))
            }
            other => panic!("unknown case {other}"),
        };
        let render = |r: &Result<Value, String>| match r {
            Ok(v) => serde_json::to_string(v).unwrap(),
            Err(e) => format!("ERROR {e}"),
        };
        let expected = match case.get("error") {
            Some(e) => Err(e.as_str().unwrap().to_string()),
            None => Ok(case["output"].clone()),
        };
        let (a, e) = (render(&actual), render(&expected));
        if a != e {
            let at = a.chars().zip(e.chars()).position(|(x, y)| x != y).unwrap_or(a.len().min(e.len()));
            let window = |s: &str| s.chars().skip(at.saturating_sub(120)).take(260).collect::<String>();
            failures.push(format!("#{i} {} {}\n  expected …{}\n  actual   …{}", case["fn"], case.get("name").unwrap_or(&Value::Null), window(&e), window(&a)));
        }
    }
    assert!(failures.is_empty(), "{} of {} cases differ:\n{}", failures.len(), cases.len(), failures.join("\n"));
}

#[test]
fn notification_ids_match_javascript_hash() {
    // hashNotificationId('prayer_dhuhr_2026-11-30') from the golden plan above.
    assert_eq!(notify::notification_id("prayer_dhuhr_2026-11-30"), 337153157);
}
