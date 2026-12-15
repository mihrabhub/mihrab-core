//! World geography and location rules shared by the phone and the desktop: countries (Arabic order), lookup by
//! code/name/alias, the default calculation method per country, cities, `normalizeLocation`, and the date/time
//! helpers of prayer-times-engine.js (`locationKey`, `dateKey`, `formatTime`, `effectiveTimeZone`, `shiftDay`).
//! Checked against tests/golden/prayer-golden.json. The country data is the platform's geography folder.
use crate::config::{js_number, truthy};
use crate::wird::local;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::OnceLock;

/// `effectiveTimeZone(zone, date)`: Morocco keeps UTC+0 from 2026-09-20 01:00 UTC.
pub fn effective_zone(zone: &str, at_ms: f64) -> String {
    if matches!(zone, "Africa/Casablanca" | "Africa/El_Aaiun") && at_ms >= 1_789_866_000_000.0 {
        return "Etc/UTC".into();
    }
    zone.to_string()
}

/// `dateKey(date, timeZone)`.
pub fn date_key(at_ms: f64, zone: &str) -> String {
    local(zone, at_ms as i64).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

/// `formatTime(date, timeZone)`.
pub fn format_time(at_ms: f64, zone: &str) -> String {
    if !at_ms.is_finite() {
        return "--:--".into();
    }
    local(zone, at_ms as i64).map(|d| d.format("%H:%M").to_string()).unwrap_or_else(|_| "--:--".into())
}

/// The civil date in `zone` at `at_ms` (`calendarDate`).
pub fn civil_date(at_ms: f64, zone: &str) -> Option<chrono::NaiveDate> {
    local(zone, at_ms as i64).ok().map(|d| d.date())
}

/// `locationKey(location)`.
pub fn location_key(loc: &Value) -> String {
    let n = |v: Option<&Value>| {
        let x = js_number(v);
        if x.is_finite() { crate::config::int_value(x) } else { Value::Null }
    };
    serde_json::to_string(&json!([n(loc.get("lat")), n(loc.get("lng")), loc.get("calculationMethod"), loc.get("timeZone")])).unwrap()
}

/// `shiftDay(date, days, timeZone)`: noon of the civil day `days` away, as an instant.
pub fn shift_day(at_ms: f64, days: i64, zone: &str) -> f64 {
    use chrono::{Datelike, Timelike};
    let Ok(p) = local(zone, at_ms as i64) else { return f64::NAN };
    let utc = |d: chrono::NaiveDate, h: u32, m: u32| d.and_hms_opt(h % 24, m, 0).unwrap().and_utc().timestamp_millis() as f64;
    let target = utc(p.date() + chrono::Duration::days(days), 12, 0);
    let mut instant = target;
    for _ in 0..3 {
        let Ok(a) = local(zone, instant as i64) else { break };
        let value = utc(chrono::NaiveDate::from_ymd_opt(a.year(), a.month(), a.day()).unwrap(), a.hour(), a.minute());
        instant += target - value;
    }
    instant
}

fn country_methods(code: &str) -> &'static str {
    match code {
        "MA" => "Habous",
        "SA" | "AE" | "KW" | "QA" | "BH" | "OM" | "YE" => "UmmAlQura",
        "EG" | "SD" | "SY" | "PS" | "JO" | "LB" | "DZ" | "TN" | "LY" | "MR" => "Egyptian",
        "TR" | "AL" | "BA" | "BG" | "GR" | "XK" | "ME" | "MK" | "RO" | "RS" | "HR" | "SI" => "Turkey",
        "US" | "CA" => "NorthAmerica",
        "PK" | "IN" | "BD" | "AF" => "Karachi",
        _ => "MuslimWorldLeague",
    }
}

/// `methodForCountry(code)`.
pub fn method_for_country(code: &str) -> &'static str {
    country_methods(&code.to_uppercase())
}

/// Methods `calculationParams` accepts.
pub fn method_supported(m: &str) -> bool {
    matches!(m, "Habous" | "Morocco" | "UmmAlQura" | "Egyptian" | "MuslimWorldLeague" | "NorthAmerica" | "Karachi" | "Turkey" | "Dubai" | "Kuwait" | "Qatar")
}

fn country_order() -> &'static HashMap<String, usize> {
    static ORDER: OnceLock<HashMap<String, usize>> = OnceLock::new();
    ORDER.get_or_init(|| {
        let v: Vec<String> = serde_json::from_str(include_str!("data/country-order.json")).expect("country order");
        v.into_iter().enumerate().map(|(i, c)| (c, i)).collect()
    })
}

pub struct Geography {
    countries: Vec<Value>,
    cities: HashMap<String, Vec<Value>>,
}

impl Geography {
    /// From `countries.json` and the per-country city files (`code -> [cities]`).
    pub fn new(countries: &Value, cities: HashMap<String, Value>) -> Result<Self, String> {
        let list = countries.as_array().filter(|l| l.len() >= 200).ok_or("تعذر تحميل قائمة الدول العالمية.")?;
        let order = country_order();
        let mut sorted: Vec<Value> = list
            .iter()
            .map(|c| {
                let mut o = c.as_object().cloned().unwrap_or_default();
                o.insert("method".into(), json!(method_for_country(c["code"].as_str().unwrap_or_default())));
                Value::Object(o)
            })
            .collect();
        // Intl Arabic collation of names, computed by Node (tools/gen-prayer-golden.cjs).
        sorted.sort_by_key(|c| order.get(c["code"].as_str().unwrap_or_default()).copied().unwrap_or(usize::MAX));
        let mut geo = Self { countries: sorted, cities: HashMap::new() };
        for (code, rows) in &cities {
            geo.add_cities(code, rows);
        }
        Ok(geo)
    }

    /// Adds (or replaces) one country's cities, decorated like `window.__MIHRAB_GEOGRAPHY_CITIES__`.
    pub fn add_cities(&mut self, code: &str, rows: &Value) -> bool {
        let Some(c) = self.countries.iter().find(|c| c["code"].as_str() == Some(code)).cloned() else { return false };
        let Value::Array(rows) = rows else { return false };
        let decorated = rows
            .iter()
            .map(|city| {
                let mut o = city.as_object().cloned().unwrap_or_default();
                o.insert("country".into(), c["name"].clone());
                o.insert("countryCode".into(), c["code"].clone());
                o.insert("method".into(), c["method"].clone());
                Value::Object(o)
            })
            .collect();
        self.cities.insert(code.to_string(), decorated);
        true
    }

    /// Whether a country's cities are loaded.
    pub fn has_cities(&self, code: &str) -> bool {
        self.cities.contains_key(code)
    }

    pub fn countries(&self) -> &[Value] {
        &self.countries
    }

    /// `country(value)`.
    pub fn country(&self, value: Option<&Value>) -> Option<&Value> {
        let raw = match value {
            None => String::new(),
            Some(Value::String(s)) => s.clone(),
            Some(Value::Null) => "null".into(),
            Some(v) => v.to_string(),
        };
        let raw = raw.trim();
        let input = if ["IL", "ISRAEL", "إسرائيل", "اسرائيل"].contains(&raw.to_uppercase().as_str()) { "PS".to_string() } else { raw.to_string() };
        let up = input.to_uppercase();
        let low = input.to_lowercase();
        self.countries.iter().find(|c| {
            c["code"].as_str() == Some(up.as_str())
                || c["name"].as_str() == Some(input.as_str())
                || c["aliases"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str().is_some_and(|s| s.to_lowercase() == low)))
        })
    }

    /// `cities(code)`.
    pub fn cities(&self, code: Option<&Value>) -> Result<&[Value], String> {
        let c = self.country(code).ok_or("يرجى اختيار دولة صحيحة من القائمة.")?;
        Ok(self.cities.get(c["code"].as_str().unwrap_or_default()).map(Vec::as_slice).unwrap_or(&[]))
    }

    /// `normalizeLocation(location)`; `device_zone` stands for the runtime's own zone.
    pub fn normalize_location(&self, location: &Value, device_zone: &str, now_ms: f64) -> Result<Value, String> {
        let country = self.country(location.get("country")).or_else(|| self.country(location.get("countryCode")));
        let coordinate = |v: Option<&Value>, fallback: f64, limit: f64| -> Result<f64, String> {
            let n = match v {
                None | Some(Value::Null) => fallback,
                Some(Value::String(s)) if s.is_empty() => fallback,
                v => js_number(v),
            };
            if !n.is_finite() || n.abs() > limit {
                return Err("يرجى إدخال إحداثيات صالحة للمدينة.".into());
            }
            Ok(n)
        };
        let lat = coordinate(location.get("lat"), 21.4225, 90.0)?;
        let lng = coordinate(location.get("lng"), 39.8262, 180.0)?;
        let mut zone = location.get("timeZone").filter(|z| truthy(Some(z))).map(|z| z.as_str().map(String::from).unwrap_or_else(|| z.to_string()));
        if zone.is_none() {
            if let Some(c) = country {
                let cities = self.cities.get(c["code"].as_str().unwrap_or_default()).map(Vec::as_slice).unwrap_or(&[]);
                let mut best: Option<(f64, &Value)> = None;
                for city in cities {
                    let d = (city["lat"].as_f64().unwrap_or(f64::NAN) - lat).powi(2)
                        + ((city["lng"].as_f64().unwrap_or(f64::NAN) - lng) * (lat * std::f64::consts::PI / 180.0).cos()).powi(2);
                    if best.is_none_or(|(b, _)| d < b) {
                        best = Some((d, city));
                    }
                }
                zone = best.and_then(|(_, c)| c["timeZone"].as_str().map(String::from)).filter(|z| !z.is_empty());
            }
        }
        let zone = zone.unwrap_or_else(|| device_zone.to_string());
        if effective_zone(&zone, now_ms).parse::<chrono_tz::Tz>().is_err() {
            return Err("يرجى اختيار منطقة زمنية صحيحة للمدينة.".into());
        }
        let mut out: Map<String, Value> = location.as_object().cloned().unwrap_or_default();
        out.insert(
            "countryCode".into(),
            country.map(|c| c["code"].clone()).filter(|v| truthy(Some(v))).or_else(|| location.get("countryCode").filter(|v| truthy(Some(v))).cloned()).unwrap_or(json!("")),
        );
        out.insert(
            "country".into(),
            country.map(|c| c["name"].clone()).filter(|v| truthy(Some(v))).or_else(|| location.get("country").filter(|v| truthy(Some(v))).cloned()).unwrap_or(json!("")),
        );
        out.insert("lat".into(), crate::config::int_value(lat));
        out.insert("lng".into(), crate::config::int_value(lng));
        out.insert("timeZone".into(), json!(zone));
        let method = match location.get("calculationMethod").filter(|m| truthy(Some(m))) {
            Some(m) => m.clone(),
            None => json!(method_for_country(country.and_then(|c| c["code"].as_str()).unwrap_or_default())),
        };
        if !method.as_str().is_some_and(method_supported) {
            return Err("طريقة حساب المواقيت غير مدعومة.".into());
        }
        out.insert("calculationMethod".into(), method);
        let mut v = Value::Object(out);
        crate::config::js_order(&mut v);
        Ok(v)
    }

    /// `resolveElevationFromGeo(location, cities)`: the nearest known station within 0.25° (phone data).
    pub fn elevation(&self, location: &Value, code: &str) -> f64 {
        if let Some(e) = location.get("elevationM").map(|v| js_number(Some(v))).filter(|e| e.is_finite()) {
            return e.max(0.0);
        }
        let (lat, lng) = (js_number(location.get("lat")), js_number(location.get("lng")));
        let Some(cities) = self.cities.get(code).filter(|c| !c.is_empty()) else { return 0.0 };
        if !lat.is_finite() || !lng.is_finite() {
            return 0.0;
        }
        let mut best: Option<(f64, f64)> = None;
        for c in cities {
            let Some(e) = c.get("elevationM").map(|v| js_number(Some(v))).filter(|e| e.is_finite()) else { continue };
            let d = (c["lat"].as_f64().unwrap_or(f64::NAN) - lat).hypot((c["lng"].as_f64().unwrap_or(f64::NAN) - lng) * (lat * std::f64::consts::PI / 180.0).cos());
            if d <= 0.25 && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, e));
            }
        }
        best.map(|(_, e)| e.max(0.0)).unwrap_or(0.0)
    }
}
