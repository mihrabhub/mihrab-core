//! Application routing: which method a place gets. Every time is computed by mihrab-prayer.
use chrono::{NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use mihrab_prayer::{Asr, HighLatitudeRule, Location, MethodPreset, PrayerEngine, RoundingMode, Rules, Settings};
use serde_json::{json, Value};
use std::sync::OnceLock;
const MIN: f64 = 60000.;
const RAD: f64 = std::f64::consts::PI / 180.;
pub(crate) fn profiles() -> &'static Value {
    static V: OnceLock<Value> = OnceLock::new();
    V.get_or_init(|| serde_json::from_str(include_str!("profiles.json")).unwrap())
}
fn text<'a>(v: &'a Value, k: &str, d: &'a str) -> &'a str {
    v[k].as_str().unwrap_or(d)
}
fn num(v: &Value, k: &str, d: f64) -> f64 {
    v[k].as_f64().unwrap_or(d)
}
pub fn calculate_app_day(input: &Value) -> Result<Value, String> {
    let mut input = input.clone();
    let cc = text(&input, "countryCode", "").to_uppercase();
    let auto = text(&input, "calculationMethodSelection", "auto") != "manual";
    if auto && super::calibrated::is_calibrated_country(&cc) {
        let mut result = super::calibrated::calculate_calibrated_day(&input)?;
        let zone: Tz = result["timeZone"]
            .as_str()
            .unwrap()
            .parse()
            .map_err(|_| "Invalid zone")?;
        for p in ["fajr", "sunrise", "dhuhr", "asr", "maghrib", "isha"] {
            if let Some(ms) = result["prayers"][p]["timeMs"].as_f64() {
                let adj = num(&input["adjustments"], p, 0.);
                let t = ms + adj * MIN;
                result["prayers"][p]["timeMs"] = json!(t);
                result["prayers"][p]["time24"] = json!(Utc
                    .timestamp_millis_opt(t as i64)
                    .single()
                    .ok_or("Invalid instant")?
                    .with_timezone(&zone)
                    .format("%H:%M")
                    .to_string());
            }
        }
        return Ok(result);
    }
    let lat = input["lat"].as_f64().ok_or("lat required")?;
    let lng = input["lng"].as_f64().ok_or("lng required")?;
    if lat.abs() > 90. || lng.abs() > 180. || !lat.is_finite() || !lng.is_finite() {
        return Err("Invalid observer".into());
    }
    let date_str = text(&input, "dateStr", "").to_string();
    let date = NaiveDate::parse_from_str(&date_str, "%Y-%m-%d").map_err(|e| e.to_string())?;
    let zone = text(&input, "timeZone", "UTC").to_string();
    let tz: Tz = zone.parse().map_err(|_| "Unknown time zone")?;
    let manual = match text(&input, "calculationMethod", "") {
        "Habous" | "Morocco" => "morocco",
        "UmmAlQura" => "umm-al-qura",
        "Egyptian" => "egypt",
        "MuslimWorldLeague" => "mwl",
        "NorthAmerica" | "Isna" => "fcna-usa",
        "Karachi" => "karachi",
        "Turkey" => "turkey",
        "Dubai" => "dubai",
        "Kuwait" => "kuwait",
        "Qatar" => "qatar",
        _ => "mwl",
    };
    let default = profiles()["countries"][&cc].as_str().unwrap_or("mwl");
    let id = if let Some(id) = input["profileId"].as_str() {
        id
    } else if !auto {
        manual
    } else if cc == "AE"
        && ["دبي", "dubai"].contains(&text(&input, "city", "").trim().to_lowercase().as_str())
    {
        "dubai"
    } else {
        default
    };
    let id = id.to_string();
    let profile = &profiles()["profiles"][&id];
    if profile.is_null() {
        return Err(format!("Unknown profile {id}"));
    }
    let fangle = num(profile, "fajrAngle", 18.);
    let iangle = profile["isha"]["angle"].as_f64();
    let asr = if text(&input, "madhab", text(profile, "madhab", "shafi")) == "hanafi" {
        Asr::Hanafi
    } else {
        Asr::Shafii
    };
    let ramadan = if let Some(r) = input["ramadan"].as_bool() {
        r
    } else {
        let local_date = Utc
            .from_utc_datetime(&date.and_hms_opt(12, 0, 0).unwrap())
            .with_timezone(&tz)
            .date_naive()
            .to_string();
        super::ramadan::is_ramadan(&local_date).ok_or(
            "Ramadan date outside supported calendar 1900..2100; supply ramadan explicitly",
        )?
    };
    let height = num(&input, "horizonElevationMetres", 0.);
    if height < 0. || !height.is_finite() {
        return Err("Invalid elevation".into());
    }
    // The horizon of the app's own methods: 50' plus the geometric dip.
    let horizon = 0.833 + (6371000. / (6371000. + height)).acos() / RAD;
    let high = text(
        &input,
        "highLatitudeRule",
        if lat.abs() >= 48. { "angle" } else { "none" },
    );
    let high = match high {
        "none" => HighLatitudeRule::None,
        "angle" => HighLatitudeRule::AngleBased,
        "middle" => HighLatitudeRule::MiddleOfTheNight,
        "seventh" => HighLatitudeRule::OneSeventhOfTheNight,
        _ => return Err("Unknown high-latitude rule".into()),
    };
    // The method's own values, all of them given: the seconds are kept, and height is already in the horizon.
    let mut settings = Settings::new()
        .fajr_angle(fangle)
        .asr(asr)
        .high_latitude(high)
        .rounding(RoundingMode::None)
        .method_offsets(false)
        .elevation(false)
        .sunrise_dip(horizon)
        .sunset_dip(horizon);
    settings = if let Some(angle) = iangle {
        settings.isha_angle(angle)
    } else {
        let minutes = num(&profile["isha"], "minutes", 90.);
        settings.isha_interval(if ramadan { num(&profile["isha"], "ramadanMinutes", minutes) } else { minutes })
    };
    let rules = Rules::using([MethodPreset::Mwl.into()]).with(settings);
    let day = PrayerEngine::new(rules)
        .day(&Location::new(lat, lng, zone), date)
        .map_err(|e| e.to_string())?;
    let mut times = day.times().map(|t| t.timestamp_ms);
    // No shadow to measure while the sun is under the horizon (polar night), so no asr.
    times[3] = times[3].filter(|&t| mihrab_prayer::sun_horizontal(t as f64, lat, lng).0 > 0.);
    let keys = ["fajr", "sunrise", "dhuhr", "asr", "maghrib", "isha"];
    let mut prayers = serde_json::Map::new();
    for (i, p) in keys.iter().enumerate() {
        let value = if let Some(t) = times[i] {
            let ms = t as f64 + num(&input["adjustments"], p, 0.) * MIN;
            let instant = Utc
                .timestamp_millis_opt(ms as i64)
                .single()
                .ok_or("Invalid instant")?
                .with_timezone(&tz);
            json!({"timeMs":ms,"time24":instant.format("%H:%M").to_string()})
        } else {
            json!({"timeMs":null,"time24":"--:--"})
        };
        prayers.insert(p.to_string(), value);
    }
    input["prayers"] = Value::Object(prayers);
    input["profileId"] = json!(id);
    input["ramadan"] = json!(ramadan);
    Ok(input)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn golden_reference_world_cities() {
        let mut rows: Value = serde_json::from_str(include_str!("golden.json")).unwrap();
        // After a library update: rewrites the expected values; review the diff before keeping it.
        if std::env::var_os("MIHRAB_UPDATE_GOLDEN").is_some() {
            for row in rows.as_array_mut().unwrap() {
                let out = calculate_app_day(&row["input"]).unwrap();
                for p in ["fajr", "sunrise", "dhuhr", "asr", "maghrib", "isha"] {
                    row["expected"][p] = json!({ "timeMs": out["prayers"][p]["timeMs"], "time24": out["prayers"][p]["time24"] });
                }
            }
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/solar/golden.json");
            std::fs::write(path, format!("{rows}\n")).unwrap();
        }
        let mut failures = Vec::new();
        let mut n = 0;
        for row in rows.as_array().unwrap() {
            let out = calculate_app_day(&row["input"]).unwrap();
            for p in ["fajr", "sunrise", "dhuhr", "asr", "maghrib", "isha"] {
                n += 1;
                if out["prayers"][p]["time24"] != row["expected"][p]["time24"] {
                    failures.push(format!(
                        "{} {} {} {}: got {} expected {}",
                        row["input"]["countryCode"],
                        row["input"]["city"],
                        row["input"]["dateStr"],
                        p,
                        out["prayers"][p]["time24"],
                        row["expected"][p]["time24"]
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches / {} prayers:\n{}",
            failures.len(),
            n,
            failures
                .iter()
                .take(50)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
    }
    #[test]
    fn invalid_observer_rejected() {
        assert!(calculate_app_day(&json!({"lat":91,"lng":0})).is_err());
        assert!(calculate_app_day(&json!({"lat":0,"lng":181})).is_err());
    }
}
