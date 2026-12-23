//! Golden parity with the JavaScript geography and prayer-day engine (tools/gen-prayer-golden.cjs) on the real
//! geography data. The times are mihrab-prayer's; after a library update, `MIHRAB_UPDATE_GOLDEN=1 cargo test` rewrites
//! the expected values; review the diff before keeping it.
use mihrab_core::geography::{self, Geography};
use mihrab_core::prayer_day::prayer_day;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;

fn read(p: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

#[test]
fn prayer_engine_matches_javascript() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let geo_dir = root.join("../mihrab-desktop/data/geography");
    let countries = read(&geo_dir.join("countries.json"));
    let mut cities = HashMap::new();
    for c in countries.as_array().unwrap() {
        let code = c["code"].as_str().unwrap();
        let f = geo_dir.join(format!("{code}.json"));
        if f.exists() {
            cities.insert(code.to_string(), read(&f));
        }
    }
    let geo = Geography::new(&countries, cities).unwrap();
    let path = root.join("tests/golden/prayer-golden.json");
    let mut golden = read(&path);
    let mut updates = Vec::new();
    let ms = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp_millis() as f64;
    // The generator ran in a UTC process: that is the device zone it fell back to.
    let device = "UTC";
    let mut failures = Vec::new();
    for (i, c) in golden["cases"].as_array().unwrap().iter().enumerate() {
        let input = &c["input"];
        let actual: Result<Value, String> = match c["fn"].as_str().unwrap() {
            "countries" => Ok(json!(geo.countries().iter().map(|x| json!([x["code"], x["method"]])).collect::<Vec<_>>())),
            "country" => Ok(geo.country(Some(input)).map(|x| x["code"].clone()).unwrap_or(Value::Null)),
            "method" => Ok(json!(geography::method_for_country(input.as_str().unwrap()))),
            "normalize" => geo.normalize_location(input, device, ms("2026-11-30T12:00:00Z")),
            "keys" => {
                let loc = &input["location"];
                let at = ms(input["date"].as_str().unwrap());
                let zone = loc["timeZone"].as_str().unwrap();
                let shift: Vec<String> = [-1i64, 0, 1, 2].iter().map(|d| {
                    let v = geography::shift_day(at, *d, zone);
                    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(v as i64).unwrap().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
                }).collect();
                Ok(json!({
                    "locationKey": geography::location_key(loc),
                    "dateKey": geography::date_key(at, zone),
                    "effective": geography::effective_zone(zone, at),
                    "time": geography::format_time(at, zone),
                    "shift": shift,
                }))
            }
            "day" => prayer_day(&geo, &input["config"], ms(input["date"].as_str().unwrap()), device),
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
        let (a, e) = (render(&actual), render(&expected));
        if a != e {
            if let Ok(v) = &actual {
                updates.push((i, v.clone()));
            }
            let at = a.chars().zip(e.chars()).position(|(x, y)| x != y).unwrap_or(0);
            let w = |s: &str| s.chars().skip(at.saturating_sub(80)).take(220).collect::<String>();
            failures.push(format!("#{i} {} {}\n    js   …{}\n    rust …{}", c["fn"], c.get("name").unwrap_or(&Value::Null), w(&e), w(&a)));
        }
    }
    if std::env::var_os("MIHRAB_UPDATE_GOLDEN").is_some() {
        for (i, v) in updates {
            golden["cases"][i]["output"] = v;
        }
        std::fs::write(&path, format!("{golden}\n")).unwrap();
        return;
    }
    assert!(failures.is_empty(), "{} of {} differ:\n{}", failures.len(), golden["cases"].as_array().unwrap().len(), failures.join("\n"));
}
