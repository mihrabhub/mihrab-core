//! The day's prayer data every screen uses (`calculateLocalPrayerTimes` in prayer-engine.js): the six times with
//! manual and verified official adjustments, Friday, the previous prayer (yesterday's Isha before Fajr), the next
//! prayer (tomorrow's Fajr after Isha), verification records and warnings. The astronomy is
//! [`crate::solar::calculate_app_day`] (`appPrayerTimes`). Checked against tests/golden/prayer-golden.json.
use crate::config::{js_number, truthy};
use crate::geography::{civil_date, date_key, effective_zone, format_time, location_key, Geography};
use chrono::Datelike;
use serde_json::{json, Map, Value};

const KEYS: [&str; 6] = ["fajr", "sunrise", "dhuhr", "asr", "maghrib", "isha"];

fn profile_id(method: &str) -> Option<&'static str> {
    Some(match method {
        "UmmAlQura" => "umm-al-qura",
        "Egyptian" => "egypt",
        "MuslimWorldLeague" => "mwl",
        "NorthAmerica" => "fcna-usa",
        "Karachi" => "karachi",
        "Turkey" => "turkey",
        "Dubai" => "dubai",
        "Kuwait" => "kuwait",
        "Qatar" => "qatar",
        _ => return None,
    })
}

/// `jordanHorizonElevation(location)`.
fn jordan_horizon(loc: &Value) -> Option<f64> {
    if loc["countryCode"] != "JO" || loc["calculationMethodSelection"] == "manual" {
        return None;
    }
    let name: String = loc["city"].as_str()?.chars().filter(|c| !matches!(*c as u32, 0x0300..=0x036F | 0x064B..=0x065F | 0x0670)).collect::<String>().trim().to_lowercase();
    [(780.0, &["عمان", "amman"][..]), (616.0, &["اربد", "irbid"][..]), (53.0, &["العقبة", "عقبة", "aqaba", "al aqaba"][..]), (521.0, &["الازرق", "ازرق", "azraq", "al azraq"][..])]
        .iter()
        .find(|(_, a)| a.contains(&name.as_str()))
        .map(|(m, _)| *m)
}

/// `appPrayerTimes` for one civil day: prayer -> instant (ms) or NaN.
fn engine_day(geo: &Geography, loc: &Value, config: &Value, day: chrono::NaiveDate, reference_ms: f64, adjustments: &Value) -> Result<Vec<(&'static str, f64)>, String> {
    let zone = effective_zone(loc["timeZone"].as_str().unwrap_or("UTC"), reference_ms);
    let cc = loc["countryCode"].as_str().unwrap_or_default().trim().to_uppercase();
    // method-catalog.cjs isManual(): only documented methods count as a manual choice; a saved Habous/Morocco one
    // falls back to the automatic route.
    let manual = loc["calculationMethodSelection"] == "manual" && loc["calculationMethod"].as_str().and_then(profile_id).is_some();
    let madhab = config["experimentalAsr"].get(&cc).cloned();
    let mut input = Map::new();
    input.insert("dateStr".into(), json!(day.format("%Y-%m-%d").to_string()));
    input.insert("lat".into(), loc["lat"].clone());
    input.insert("lng".into(), loc["lng"].clone());
    input.insert("timeZone".into(), json!(zone));
    input.insert("countryCode".into(), json!(cc));
    input.insert("city".into(), loc["city"].clone());
    input.insert("adjustments".into(), adjustments.clone());
    if let Some(m) = madhab.filter(|m| !m.is_null()) {
        input.insert("madhab".into(), m);
    }
    if crate::solar::calibrated::is_calibrated_country(&cc) && !manual {
        input.insert("calculationMethodSelection".into(), json!("auto"));
        input.insert("elevationM".into(), json!(geo.elevation(loc, &cc)));
        for (k, from) in [("cityId", "id"), ("studyCityId", "studyCityId"), ("asciiName", "asciiName"), ("nativeName", "nativeName")] {
            if let Some(v) = loc.get(from) {
                input.insert(k.into(), v.clone());
            }
        }
    } else {
        // prayerOptions(): an explicit profile only for a known manual method; otherwise the country preset.
        // A manual choice must not fall back to the calibrated route inside calculate_app_day.
        input.insert("calculationMethodSelection".into(), json!(if manual { "manual" } else { "auto" }));
        input.insert("calculationMethod".into(), loc["calculationMethod"].clone());
        if manual {
            if let Some(p) = loc["calculationMethod"].as_str().and_then(profile_id) {
                input.insert("profileId".into(), json!(p));
            }
        }
        if let Some(h) = jordan_horizon(loc) {
            input.insert("horizonElevationMetres".into(), json!(h));
        }
    }
    let result = crate::solar::calculate_app_day(&Value::Object(input))?;
    Ok(KEYS.iter().map(|k| (*k, result["prayers"][k]["timeMs"].as_f64().unwrap_or(f64::NAN))).collect())
}

fn iso(ms: f64) -> Value {
    if !ms.is_finite() {
        return Value::Null;
    }
    chrono::DateTime::<chrono::Utc>::from_timestamp_millis(ms as i64).map(|d| json!(d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string())).unwrap_or(Value::Null)
}

fn time12(clock: &str) -> String {
    if clock == "--:--" {
        return "غير متاح".into();
    }
    let h: u32 = clock[..2].parse().unwrap_or(0);
    let m = &clock[3..];
    format!("{}:{m}{}", if h % 12 == 0 { 12 } else { h % 12 }, if h >= 12 { " م" } else { " ص" })
}

/// `calculateLocalPrayerTimes(date)` for the stored settings `config` at `now_ms`.
pub fn prayer_day(geo: &Geography, config: &Value, now_ms: f64, device_zone: &str) -> Result<Value, String> {
    let empty = json!({});
    let loc = geo.normalize_location(config.get("location").filter(|l| truthy(Some(l))).unwrap_or(&empty), device_zone, now_ms)?;
    let zone = loc["timeZone"].as_str().unwrap_or("UTC").to_string();
    let lkey = location_key(&loc);
    let today = date_key(now_ms, &zone);
    let manual = config.get("prayerAdjustments").filter(|v| truthy(Some(v))).cloned().unwrap_or(json!({}));
    let sync = &config["officialSync"];
    let report = sync.get("lastSuccessfulReport").filter(|r| truthy(Some(r)));
    let n = |v: Option<&Value>| {
        let x = js_number(v.filter(|x| truthy(Some(x))));
        if x.is_nan() { 0.0 } else { x }
    };
    let legacy = !truthy(sync.get("adjustmentsSeparated"))
        && report.is_some_and(|r| truthy(r.get("autoApplied")))
        && KEYS.iter().all(|k| js_number(Some(&json!(n(manual.get(*k))))) == n(report.and_then(|r| r["discrepanciesInMinutes"].get(*k))));
    let mut adj: Map<String, Value> = if legacy { Map::new() } else { manual.as_object().cloned().unwrap_or_default() };
    if sync.get("autoApplyDiscrepancy") != Some(&json!(false))
        && report.is_some_and(|r| {
            truthy(r.get("autoApplied")) && r["engine"] == "mihrab-calibrated" && r["providerKind"] == "official" && r["locationKey"] == lkey.as_str() && r["dateKey"] == today.as_str()
        })
    {
        for k in KEYS {
            let sum = n(adj.get(k)) + n(report.unwrap()["discrepanciesInMinutes"].get(k));
            adj.insert(k.into(), crate::config::int_value(sum));
        }
    }
    let mut adjustments = Map::new();
    for k in KEYS {
        let x = js_number(adj.get(k));
        adjustments.insert(k.into(), crate::config::int_value(if x.is_nan() { 0.0 } else { x }));
    }
    let adjustments = Value::Object(adjustments);
    let calendar = civil_date(now_ms, &zone).ok_or("Invalid date")?;
    let floor = |ms: f64| if ms.is_finite() { (ms / 60000.0).floor() * 60000.0 } else { f64::NAN };
    let times: Vec<(&str, f64)> = engine_day(geo, &loc, config, calendar, now_ms, &adjustments)?.into_iter().map(|(k, t)| (k, floor(t))).collect();
    let is_friday = calendar.weekday() == chrono::Weekday::Fri;
    let t = |k: &str| times.iter().find(|(x, _)| *x == k).map(|(_, v)| *v).unwrap_or(f64::NAN);
    let entry = |id: &str, name: &str, short: &str, extra: (&str, Value)| {
        let at = t(id);
        let clock = format_time(at, &zone);
        let mut o = Map::new();
        o.insert("id".into(), json!(id));
        o.insert("name".into(), json!(name));
        o.insert("shortName".into(), json!(short));
        o.insert("time".into(), iso(at));
        o.insert("time24".into(), json!(clock));
        o.insert("time12".into(), json!(time12(&clock)));
        o.insert("adjustment".into(), adjustments[id].clone());
        if !extra.0.is_empty() {
            o.insert(extra.0.into(), extra.1);
        }
        Value::Object(o)
    };
    let prayers = vec![
        entry("fajr", "صلاة الفجر", "الفجر", ("isFastingCritical", json!(true))),
        entry("sunrise", "الشروق", "الشروق", ("isPrayer", json!(false))),
        entry("dhuhr", if is_friday { "صلاة الجمعة" } else { "صلاة الظهر" }, if is_friday { "الجمعة" } else { "الظهر" }, ("isFridaySpecial", json!(is_friday))),
        entry("asr", "صلاة العصر", "العصر", ("", Value::Null)),
        entry("maghrib", "صلاة المغرب", "المغرب", ("isFastingCritical", json!(true))),
        entry("isha", "صلاة العشاء", "العشاء", ("", Value::Null)),
    ];
    let mut previous = prayers.iter().rev().find(|p| p["id"] != "sunrise" && t(p["id"].as_str().unwrap()) <= now_ms).cloned();
    if previous.is_none() {
        let yesterday = calendar.pred_opt().ok_or("Invalid date")?;
        let last = floor(engine_day(geo, &loc, config, yesterday, now_ms, &adjustments)?.into_iter().find(|(k, _)| *k == "isha").map(|(_, v)| v).unwrap_or(f64::NAN));
        if last.is_finite() && last <= now_ms {
            let clock = format_time(last, &zone);
            previous = Some(json!({ "id": "isha", "name": "صلاة العشاء", "shortName": "العشاء", "time": iso(last), "time24": clock, "time12": time12(&clock) }));
        }
    }
    let next = match prayers.iter().find(|p| p["id"] != "sunrise" && t(p["id"].as_str().unwrap()) > now_ms) {
        Some(p) => {
            let diff = t(p["id"].as_str().unwrap()) - now_ms;
            let mut o = p.as_object().cloned().unwrap();
            o.insert("remainingSeconds".into(), json!((diff / 1000.0).floor() as i64));
            o.insert("remainingMinutes".into(), json!((diff / 60000.0).ceil() as i64));
            Value::Object(o)
        }
        None => {
            let tomorrow = civil_date(now_ms, &zone).and_then(|d| d.succ_opt()).ok_or("Invalid date")?;
            let fajr_adj = json!({ "fajr": crate::config::int_value({ let x = js_number(config["prayerAdjustments"].get("fajr")); if x.is_nan() { 0.0 } else { x } }) });
            let fajr = engine_day(geo, &loc, config, tomorrow, now_ms, &fajr_adj)?.into_iter().find(|(k, _)| *k == "fajr").map(|(_, v)| v).unwrap_or(f64::NAN);
            if !fajr.is_finite() {
                Value::Null
            } else {
                let fajr = floor(fajr);
                let diff = fajr - now_ms;
                json!({
                    "id": "fajr", "name": "صلاة الفجر (غداً)", "shortName": "الفجر", "time": iso(fajr),
                    "remainingSeconds": ((diff / 1000.0).floor() as i64).max(0),
                    "remainingMinutes": ((diff / 60000.0).ceil() as i64).max(0),
                })
            }
        }
    };
    let last_update = sync.get("lastSuccessfulReport").filter(|r| truthy(Some(r))).or(sync.get("lastDiscrepancyReport").filter(|r| truthy(Some(r))));
    let last_update = last_update.filter(|r| r["locationKey"] == lkey.as_str() && truthy(r.get("autoApplied"))).cloned().unwrap_or(Value::Null);
    let verification = sync
        .get("lastDiscrepancyReport")
        .filter(|r| r["locationKey"] == lkey.as_str() && r["dateKey"] == today.as_str())
        .cloned()
        .unwrap_or(Value::Null);
    let warning = if prayers.iter().any(|p| p["time"].is_null()) { json!("تعذر تحديد بعض المواقيت لهذا الموقع في هذا اليوم؛ يرجى مراجعة الجهة المحلية.") } else { Value::Null };
    Ok(json!({
        "dateIso": iso(now_ms),
        "isFriday": is_friday,
        "dateKey": today,
        "location": {
            "city": loc.get("city").filter(|c| truthy(Some(c))).cloned().unwrap_or(json!("مكة المكرمة")),
            "country": loc.get("country").filter(|c| truthy(Some(c))).cloned().unwrap_or(json!("")),
            "countryCode": loc["countryCode"],
            "lat": loc["lat"],
            "lng": loc["lng"],
            "calculationMethod": loc.get("calculationMethod").filter(|c| truthy(Some(c))).cloned().unwrap_or(json!("UmmAlQura")),
            "timeZone": loc["timeZone"],
            "effectiveTimeZone": effective_zone(&zone, now_ms),
        },
        "lastTimingUpdate": last_update,
        "verification": verification,
        "calculationWarning": warning,
        "prayers": prayers,
        "previousPrayer": previous.unwrap_or(Value::Null),
        "nextPrayer": next,
    }))
}
