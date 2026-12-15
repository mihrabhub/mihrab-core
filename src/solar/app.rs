//! Reference-compatible USNO event solver and application routing.
use chrono::{NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::{json, Value};
use std::sync::OnceLock;
const DAY: f64 = 86400000.;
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
fn eot(ms: f64) -> f64 {
    let d = (ms - 946728000000.) / DAY;
    let a = (357.529 + 0.98560028 * d).rem_euclid(360.) * RAD;
    let q = (280.459 + 0.98564736 * d).rem_euclid(360.);
    let l = (q + 1.915 * a.sin() + 0.020 * (2. * a).sin()).rem_euclid(360.) * RAD;
    let e = (23.439 - 0.00000036 * d) * RAD;
    let ra = ((e.cos() * l.sin()).atan2(l.cos()) / RAD).rem_euclid(360.);
    ((q - ra + 180.).rem_euclid(360.) - 180.) * 4.
}
fn transit(mean: f64) -> f64 {
    let mut t = mean;
    for _ in 0..4 {
        t = mean - eot(t) * MIN;
    }
    t
}
fn root(mut a: f64, mut b: f64, f: impl Fn(f64) -> f64, rising: bool) -> Option<f64> {
    let s = if rising { 1. } else { -1. };
    if s * f(a) >= 0. || s * f(b) <= 0. {
        return None;
    }
    while b - a > 50. {
        let m = (a + b) / 2.;
        if s * f(m) < 0. {
            a = m
        } else {
            b = m
        }
    }
    Some((a + b) / 2.)
}
fn turning(center: f64, lat: f64, lng: f64, max: bool) -> f64 {
    let mut a = center - DAY / 6.;
    let mut b = center + DAY / 6.;
    let s = if max { 1. } else { -1. };
    while b - a > 1000. {
        let f = (2. * a + b) / 3.;
        let g = (a + 2. * b) / 3.;
        if s * super::calibrated::horizontal(f, lat, lng).0
            < s * super::calibrated::horizontal(g, lat, lng).0
        {
            a = f
        } else {
            b = g
        }
    }
    (a + b) / 2.
}
fn solar(mean: f64, lat: f64, lng: f64, alt: f64, rising: bool) -> Option<f64> {
    let noon = transit(mean);
    let refine = lat.abs() >= 60. && lat.abs() < 90.;
    let before = transit(mean - DAY / 2.);
    let after = transit(mean + DAY / 2.);
    let peak = if refine {
        turning(noon, lat, lng, true)
    } else {
        noon
    };
    let a = if rising {
        if refine {
            turning(before, lat, lng, false)
        } else {
            before
        }
    } else {
        peak
    };
    let b = if rising {
        peak
    } else if refine {
        turning(after, lat, lng, false)
    } else {
        after
    };
    root(
        a,
        b,
        |t| super::calibrated::horizontal(t, lat, lng).0 - alt,
        rising,
    )
}
fn midday(date: NaiveDate, tz: Tz, lng: f64) -> Result<f64, String> {
    let mean = date
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis() as f64
        + (720. - lng * 4.) * MIN;
    for d in [0., -1., 1.] {
        let candidate = mean + d * DAY;
        let t = Utc
            .timestamp_millis_opt(transit(candidate) as i64)
            .single()
            .ok_or("Invalid instant")?
            .with_timezone(&tz)
            .date_naive();
        if t == date {
            return Ok(candidate);
        }
    }
    Err("No solar noon on the selected civil date".into())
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
    let factor = if text(&input, "madhab", text(profile, "madhab", "shafi")) == "hanafi" {
        2.
    } else {
        1.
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
    let mean = midday(date, tz, lng)?;
    let noon = transit(mean);
    let height = num(&input, "horizonElevationMetres", 0.);
    if height < 0. || !height.is_finite() {
        return Err("Invalid elevation".into());
    }
    let horizon = -0.833 - (6371000. / (6371000. + height)).acos() / RAD;
    let sunrise = solar(mean, lat, lng, horizon, true);
    let sunset = solar(mean, lat, lng, horizon, false);
    let mut fajr = solar(mean, lat, lng, -fangle, true);
    let mut isha = if let Some(i) = iangle {
        solar(mean, lat, lng, -i, false)
    } else {
        let n = if ramadan {
            num(
                &profile["isha"],
                "ramadanMinutes",
                num(&profile["isha"], "minutes", 90.),
            )
        } else {
            num(&profile["isha"], "minutes", 90.)
        };
        sunset.map(|s| s + n * MIN)
    };
    let high = text(
        &input,
        "highLatitudeRule",
        if lat.abs() >= 48. { "angle" } else { "none" },
    );
    if !["none", "angle", "middle", "seventh"].contains(&high) {
        return Err("Unknown high-latitude rule".into());
    }
    if high != "none" {
        let portion = |a| match high {
            "middle" => 0.5,
            "seventh" => 1. / 7.,
            _ => a / 60.,
        };
        if fajr.is_none() {
            if let (Some(s), Some(prev)) = (sunrise, solar(mean - DAY, lat, lng, horizon, false)) {
                if prev < s {
                    fajr = Some(s - (s - prev) * portion(fangle))
                }
            }
        }
        if isha.is_none() {
            if let (Some(s), Some(next), Some(i)) =
                (sunset, solar(mean + DAY, lat, lng, horizon, true), iangle)
            {
                if next > s {
                    isha = Some(s + (next - s) * portion(i))
                }
            }
        }
    }
    let after = transit(mean + DAY / 2.);
    let after = if lat.abs() >= 60. && lat.abs() < 90. {
        turning(after, lat, lng, false)
    } else {
        after
    };
    let asr = root(
        noon,
        after,
        |t| {
            let (alt, dec, _) = super::calibrated::horizontal(t, lat, lng);
            if alt <= 0. {
                return alt - 1.;
            }
            let shadow = ((lat - dec).abs() * RAD).tan();
            alt - (1. / (factor + shadow)).atan() / RAD
        },
        false,
    );
    let times = [fajr, sunrise, Some(noon), asr, sunset, isha];
    let keys = ["fajr", "sunrise", "dhuhr", "asr", "maghrib", "isha"];
    let mut prayers = serde_json::Map::new();
    for (i, p) in keys.iter().enumerate() {
        let value = if let Some(t) = times[i] {
            let ms = (t + 0.5).floor() + num(&input["adjustments"], p, 0.) * MIN;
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
        let rows: Value = serde_json::from_str(include_str!("golden.json")).unwrap();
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
