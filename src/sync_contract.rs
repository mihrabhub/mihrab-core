//! Local-sync wire contract shared by the desktop server and the phone client (moved from mihrab-tauri, where it
//! was ported from local-sync-contract.js and checked on 158 reference cases).
//! Protocol-4 allow-listed data and three-way reconciliation. No network or UI policy here.
use serde_json::{json, Map, Value};
use std::collections::HashSet;
pub const PROTOCOL: u64 = 5;
pub const GROUPS: [&str; 5] = ["channels", "reminders", "wird", "settings", "location"];
pub fn id(s: &str, min: usize, max: usize) -> bool {
    s.len() >= min
        && s.len() <= max
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
}
fn number(v: &Value, min: i64, max: i64) -> bool {
    v.as_i64().is_some_and(|n| n >= min && n <= max)
}
fn one(v: &Value, a: &[&str]) -> bool {
    v.as_str().is_some_and(|s| a.contains(&s))
}
fn text(v: &Value, max: usize) -> bool {
    v.as_str().is_some_and(|s| s.chars().count() <= max)
}
fn clock(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        let b = s.as_bytes();
        b.len() == 5
            && b[2] == b':'
            && b.iter()
                .enumerate()
                .all(|(i, c)| i == 2 || c.is_ascii_digit())
            && s[..2].parse::<u8>().unwrap_or(99) < 24
            && s[3..].parse::<u8>().unwrap_or(99) < 60
    })
}
pub fn pick(v: &Value, fields: &[&str]) -> Value {
    Value::Object(
        fields
            .iter()
            .filter_map(|k| v.get(k).map(|x| (k.to_string(), x.clone())))
            .collect(),
    )
}
fn valid(ok: bool) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err("invalid_sync_data".into())
    }
}
pub fn clean_name(v: &Value) -> Option<String> {
    v.as_str()
        .map(|s| {
            s.chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(64)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
}
fn block(v: &Value, hifz: bool) -> Result<Value, String> {
    valid(
        one(&v["unit"], &["juz", "hizb", "rub", "surah", "page"]) && number(&v["amount"], 1, 650),
    )?;
    let mut out = pick(
        v,
        &[
            "unit",
            "amount",
            "timingMode",
            "afterPrayer",
            "afterPrayerMinutes",
            "customTimeEnabled",
            "customTime",
        ],
    );
    for (k, ok) in [
        ("timingMode", one(&v["timingMode"], &["fixed", "prayer"])),
        (
            "afterPrayer",
            one(
                &v["afterPrayer"],
                &["fajr", "dhuhr", "asr", "maghrib", "isha"],
            ),
        ),
        (
            "afterPrayerMinutes",
            number(&v["afterPrayerMinutes"], 0, 240),
        ),
        ("customTimeEnabled", v["customTimeEnabled"].is_boolean()),
        ("customTime", clock(&v["customTime"])),
    ] {
        if v.get(k).is_some() {
            valid(ok)?
        }
    }
    if let Some(mark) = v.get("bookmark") {
        if !mark.is_null() {
            valid(
                one(&mark["riwaya"], &["hafs", "warsh"])
                    && number(&mark["surah"], 1, 114)
                    && number(&mark["ayah"], 1, 286),
            )?;
            for k in ["rangeStart", "rangeEnd", "spreadStart"] {
                if !mark[k].is_null() {
                    valid(number(&mark[k], 0, 6235))?
                }
            }
        }
        out["bookmark"] = if mark.is_null() {
            Value::Null
        } else {
            pick(
                mark,
                &[
                    "riwaya",
                    "surah",
                    "ayah",
                    "rangeStart",
                    "rangeEnd",
                    "spreadStart",
                ],
            )
        };
    }
    if let Some(c) = v.get("cycleId") {
        valid(c.is_null() || c.as_str().is_some_and(|s| id(s, 22, 64)))?;
        if !c.is_null() {
            out["cycleId"] = c.clone()
        }
    }
    if v.get("currentPosition").is_some_and(|x| x.is_object()) {
        let p = pick(
            &v["currentPosition"],
            &[
                "juzNumber",
                "hizbNumber",
                "rubNumber",
                "surahNumber",
                "pageNumber",
            ],
        );
        for (k, max) in [
            ("juzNumber", 30),
            ("hizbNumber", 60),
            ("rubNumber", 240),
            ("surahNumber", 114),
            ("pageNumber", 650),
        ] {
            if let Some(n) = p.get(k) {
                valid(number(n, 1, max))?
            }
        }
        out["currentPosition"] = p;
    }
    let keys = if hifz {
        valid(
            number(&v["rangeStart"], 1, 650)
                && number(&v["rangeEnd"], v["rangeStart"].as_i64().unwrap_or(1), 650),
        )?;
        ["rangeStart", "rangeEnd", "afterFajrMinutes"].as_slice()
    } else {
        valid(one(&v["mode"], &["sequential", "random"]))?;
        ["mode", "afterIshaMinutes"].as_slice()
    };
    for k in keys {
        if let Some(n) = v.get(*k) {
            if k.starts_with("after") {
                valid(number(n, 0, 240))?
            }
            out[*k] = n.clone()
        }
    }
    Ok(out)
}
pub fn sanitize(group: &str, v: &Value) -> Result<Value, String> {
    match group {
        "settings" => {
            valid(
                one(&v["language"], &["ar", "en", "id", "ur", "bn", "fr", "tr"])
                    && one(
                        &v["theme"],
                        &[
                            "amber-gold",
                            "andalusian-sand",
                            "copper-courtyard",
                            "dusk-atelier",
                            "emerald-sanctuary",
                            "royal-sapphire",
                            "classic-monochrome",
                        ],
                    )
                    && one(&v["mode"], &["light", "dark"]),
            )?;
            Ok(pick(v, &["language", "theme", "mode"]))
        }
        "channels" => {
            let rows = v.as_array().ok_or("invalid_channels")?;
            valid(rows.len() <= 300)?;
            let mut ids = HashSet::new();
            let mut out = vec![];
            for r in rows {
                let c = r["channelId"].as_str().unwrap_or("");
                valid(
                    c.starts_with("UC")
                        && id(c, 24, 24)
                        && ids.insert(c)
                        && text(&r["name"], 300)
                        && !r["name"].as_str().unwrap_or("").trim().is_empty(),
                )?;
                if r.get("category").is_some() {
                    valid(text(&r["category"], 120))?
                }
                out.push(pick(r, &["channelId", "name", "category"]));
            }
            Ok(json!(out))
        }
        "reminders" => {
            let rows = v.as_array().ok_or("invalid_reminders")?;
            valid(rows.len() <= 8 && rows.iter().filter(|r| r["mode"] == "interval").count() <= 5)?;
            let mut ids = HashSet::new();
            let mut schedules = HashSet::new();
            let mut out = vec![];
            for r in rows {
                let i = r["id"].as_str().unwrap_or("");
                valid(
                    id(i, 8, 64)
                        && ids.insert(i)
                        && one(&r["type"], &["hadith", "adhkar", "video"])
                        && r["start"].as_f64().is_some_and(|n| n.is_finite()),
                )?;
                if !r["durationSeconds"].is_null() {
                    valid(number(&r["durationSeconds"], 5, 60))?
                }
                match r["mode"].as_str() {
                    Some("interval") => valid(number(&r["hours"], 2, 168))?,
                    Some("fixed") => valid(clock(&r["clock"]))?,
                    Some("prayer") => valid(
                        one(&r["prayer"], &["fajr", "dhuhr", "asr", "maghrib", "isha"])
                            && number(&r["offset"], 0, 240),
                    )?,
                    _ => return Err("invalid_reminder_mode".into()),
                }
                let schedule = json!([
                    r["type"],
                    r["mode"],
                    match r["mode"].as_str() {
                        Some("interval") => r["hours"].clone(),
                        Some("fixed") => r["clock"].clone(),
                        _ => json!([r["prayer"], r["offset"]]),
                    }
                ])
                .to_string();
                if schedules.insert(schedule) {
                    out.push(pick(
                        r,
                        &[
                            "id",
                            "type",
                            "mode",
                            "start",
                            "hours",
                            "clock",
                            "prayer",
                            "offset",
                            "durationSeconds",
                        ],
                    ))
                }
            }
            Ok(json!(out))
        }
        "wird" => {
            valid(
                one(&v["riwaya"], &["hafs", "warsh"])
                    && one(
                        &v["notificationMode"],
                        &["both", "reading_only", "hifz_only", "none"],
                    ),
            )?;
            Ok(
                json!({"riwaya":v["riwaya"],"notificationMode":v["notificationMode"],"reading":block(&v["reading"],false)?,"hifz":block(&v["hifz"],true)?}),
            )
        }
        "location" => {
            if v.is_null() {
                return Ok(Value::Null);
            }
            valid(text(&v["city"], 160) && text(&v["country"], 160))?;
            let city = v["city"].as_str().unwrap().trim();
            let country = v["country"].as_str().unwrap().trim();
            valid(!city.is_empty() && !country.is_empty())?;
            let mut out = json!({"city":city,"country":country});
            if v["precise"] == true {
                for (k, min, max) in [("lat", -90., 90.), ("lng", -180., 180.)] {
                    let n = v[k].as_f64().ok_or("invalid_coordinate")?;
                    valid(n.is_finite() && n >= min && n <= max)?;
                    let n = (n * 1e6 + 0.5).floor() / 1e6;
                    out[k] = if n.fract() == 0. {
                        json!(n as i64)
                    } else {
                        json!(n)
                    }
                }
                out["precise"] = json!(true);
                if !v["countryCode"].is_null() && v["countryCode"] != "" {
                    valid(v["countryCode"].as_str().is_some_and(|s| {
                        s.len() == 2 && s.bytes().all(|b| b.is_ascii_uppercase())
                    }))?;
                    out["countryCode"] = v["countryCode"].clone()
                }
                if !v["timeZone"].is_null() && v["timeZone"] != "" {
                    valid(v["timeZone"].as_str().is_some_and(|s| {
                        !s.is_empty()
                            && s.len() <= 80
                            && s.bytes()
                                .all(|b| b.is_ascii_alphanumeric() || b"_+-/".contains(&b))
                    }))?;
                    out["timeZone"] = v["timeZone"].clone()
                }
                if !v["accuracy"].is_null() {
                    let n = v["accuracy"].as_f64().ok_or("invalid_accuracy")?;
                    valid(n.is_finite() && n >= 0. && n <= 500000.)?;
                    out["accuracy"] = json!((n + 0.5).floor() as i64)
                }
            }
            Ok(out)
        }
        _ => Err("unsupported_sync_group".into()),
    }
}
pub fn location_allowed(link: &Value) -> bool {
    link["groups"]
        .as_array()
        .is_some_and(|a| a.iter().any(|g| g == "location"))
        && one(&link["direction"], &["phone-to-desktop", "two-way"])
}
pub fn validate_link(link: &Value) -> Result<(), String> {
    valid(
        ["phoneId", "desktopId"]
            .iter()
            .all(|k| link[k].as_str().is_some_and(|s| id(s, 22, 64)))
            && link["phoneId"] != link["desktopId"]
            && one(
                &link["direction"],
                &["phone-to-desktop", "desktop-to-phone", "two-way"],
            ),
    )?;
    let groups = link["groups"].as_array().ok_or("invalid_groups")?;
    let mut seen = HashSet::new();
    valid(
        !groups.is_empty()
            && groups.iter().all(|g| {
                g.as_str()
                    .is_some_and(|s| GROUPS.contains(&s) && seen.insert(s))
            })
            && (!groups.iter().any(|g| g == "location") || location_allowed(link)),
    )
}
pub fn project(config: &Value, group: &str) -> Result<Value, String> {
    sanitize(
        group,
        match group {
            "channels" => &config["youtube"]["channels"],
            "reminders" => &config["notifications"]["customReminders"],
            "wird" => &config["quranWird"],
            "settings" => &config["sharedSettings"],
            "location" => &config["location"],
            _ => &Value::Null,
        },
    )
}
pub fn patch(group: &str, value: Value) -> Value {
    match group {
        "channels" => json!({"youtube":{"channels":value}}),
        "reminders" => json!({"notifications":{"customReminders":value}}),
        "wird" => {
            let mut v = value;
            for k in ["reading", "hifz"] {
                if v[k].get("cycleId").is_none() {
                    v[k]["cycleId"] = Value::Null;
                }
            }
            json!({"quranWird":v})
        }
        "settings" => json!({"sharedSettings":value}),
        "location" => json!({"location":value}),
        _ => Value::Null,
    }
}
pub fn merge_patch(target: &mut Value, patch: &Value) {
    if let Some(m) = patch.as_object() {
        if !target.is_object() {
            *target = json!({})
        }
        for (k, v) in m {
            merge_patch(&mut target[k], v)
        }
    } else {
        *target = patch.clone()
    }
}
fn latest(a: &Value, b: &Value) -> Option<&'static str> {
    let (a, b) = (a.as_u64()?, b.as_u64()?);
    if a == 0 || b == 0 || a > 9007199254740991 || b > 9007199254740991 {
        None
    } else {
        Some(if b > a { "phone" } else { "desktop" })
    }
}
pub fn reconcile(
    group: &str,
    base: Option<&Value>,
    desktop: &Value,
    phone: &Value,
    direction: &str,
    choices: &Value,
    dc: &Value,
    pc: &Value,
) -> Value {
    if direction == "two-way" && (group == "channels" || group == "reminders") {
        let key = if group == "channels" {
            "channelId"
        } else {
            "id"
        };
        let index = |v: Option<&Value>| -> Map<String, Value> {
            v.and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|r| (r[key].as_str().unwrap_or("").to_string(), r.clone()))
                        .collect()
                })
                .unwrap_or_default()
        };
        let old = index(base);
        let left = index(Some(desktop));
        let right = index(Some(phone));
        let mut keys = vec![];
        for row in desktop
            .as_array()
            .unwrap()
            .iter()
            .chain(phone.as_array().unwrap())
            .chain(base.and_then(Value::as_array).into_iter().flatten())
        {
            let k = row[key].as_str().unwrap().to_owned();
            if !keys.contains(&k) {
                keys.push(k)
            }
        }
        let (mut d, mut p, mut b, mut items) = (vec![], vec![], vec![], vec![]);
        for k in keys {
            let (a, c, o) = (left.get(&k), right.get(&k), old.get(&k));
            let side = choices[&k].as_str().or_else(|| {
                if base.is_some() {
                    latest(&dc[&k], &pc[&k])
                } else {
                    None
                }
            });
            let selected = if a == c {
                Some(a)
            } else if a == o {
                Some(c)
            } else if c == o {
                Some(a)
            } else if side == Some("desktop") {
                Some(a)
            } else if side == Some("phone") {
                Some(c)
            } else {
                None
            };
            if let Some(v) = selected {
                if let Some(v) = v {
                    d.push(v.clone());
                    p.push(v.clone());
                    b.push(v.clone())
                }
            } else {
                items.push(json!({"id":k,"desktop":a,"phone":c}));
                if let Some(v) = a {
                    d.push(v.clone())
                }
                if let Some(v) = c {
                    p.push(v.clone())
                }
                if let Some(v) = o {
                    b.push(v.clone())
                }
            }
        }
        return match (sanitize(group, &json!(d)), sanitize(group, &json!(p))) {
            (Ok(sd), Ok(sp))
                if sd.as_array().unwrap().len() == d.len()
                    && sp.as_array().unwrap().len() == p.len() =>
            {
                json!({"desktopValue":sd,"phoneValue":sp,"baseline":b,"items":items})
            }
            _ => json!({"conflict":true}),
        };
    }
    if desktop == phone {
        return json!({"value":desktop});
    }
    if base.is_none() && direction != "two-way" && (group == "channels" || group == "reminders") {
        let key = if group == "channels" {
            "channelId"
        } else {
            "id"
        };
        let (other, source) = if direction == "desktop-to-phone" {
            (phone, desktop)
        } else {
            (desktop, phone)
        };
        let mut rows: Vec<Value> = vec![];
        for row in other
            .as_array()
            .unwrap()
            .iter()
            .chain(source.as_array().unwrap())
        {
            if let Some(i) = rows.iter().position(|r| r[key] == row[key]) {
                rows[i] = row.clone()
            } else {
                rows.push(row.clone())
            }
        }
        return match sanitize(group, &json!(rows)) {
            Ok(v) => json!({"value":v}),
            Err(_) => json!({"conflict":true}),
        };
    }
    if direction == "phone-to-desktop" {
        return json!({"value":phone});
    }
    if direction == "desktop-to-phone" {
        return json!({"value":desktop});
    }
    if base == Some(desktop) {
        return json!({"value":phone});
    }
    if base == Some(phone) {
        return json!({"value":desktop});
    }
    if group == "settings" && base.is_some() {
        let mut out = json!({});
        for (k, a) in desktop.as_object().unwrap() {
            let b = &phone[k];
            let old = &base.unwrap()[k];
            let side = if a == old {
                Some("phone")
            } else if b == old || a == b {
                Some("desktop")
            } else {
                latest(&dc[k], &pc[k]).or(choices["all"].as_str())
            };
            match side {
                Some("phone") => out[k] = b.clone(),
                Some("desktop") => out[k] = a.clone(),
                _ => {
                    return json!({"conflict":true,"items":[{"id":"all","desktop":desktop,"phone":phone}]})
                }
            }
        }
        return json!({"value":out});
    }
    let side = if group == "wird" && base.is_some() && choices["all"].is_null() {
        latest(&dc["all"], &pc["all"])
    } else {
        choices["all"].as_str()
    };
    match side {
        Some("desktop") => json!({"value":desktop}),
        Some("phone") => json!({"value":phone}),
        _ => json!({"conflict":true,"items":[{"id":"all","desktop":desktop,"phone":phone}]}),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn strips_location_without_explicit_precise_consent() {
        assert_eq!(
            sanitize(
                "location",
                &json!({"city":"X","country":"Y","lat":1,"lng":2})
            )
            .unwrap(),
            json!({"city":"X","country":"Y"})
        );
    }
    #[test]
    fn prevents_location_to_phone_and_unknown_groups() {
        let x = json!({"desktopId":"aaaaaaaaaaaaaaaaaaaaaa","phoneId":"bbbbbbbbbbbbbbbbbbbbbb","direction":"desktop-to-phone","groups":["location"]});
        assert!(validate_link(&x).is_err());
    }
    #[test]
    fn concurrent_edits_require_choice_and_deletion_is_retained() {
        let a = json!([{"channelId":"UCaaaaaaaaaaaaaaaaaaaaaa","name":"a"}]);
        let b = json!([]);
        let r = reconcile(
            "channels",
            Some(&a),
            &a,
            &b,
            "two-way",
            &json!({}),
            &Value::Null,
            &Value::Null,
        );
        assert_eq!(r["desktopValue"], b);
    }
}

#[cfg(test)]
mod reference_parity {
    use super::*;
    #[test]
    fn reference_contract_golden_cases() {
        let cases: Vec<Value> = serde_json::from_str(include_str!("../tests/golden/sync-golden.json")).unwrap();
        for (index, row) in cases.iter().enumerate() {
            let group = row["group"].as_str().unwrap();
            if row["kind"] == "sanitize" {
                let result = sanitize(group, &row["input"]);
                if row["ok"] == true {
                    assert_eq!(result.unwrap(), row["value"], "case {index}");
                } else {
                    assert!(result.is_err(), "case {index}");
                }
            } else {
                assert_eq!(
                    reconcile(
                        group,
                        row.get("base"),
                        &row["desktop"],
                        &row["phone"],
                        row["direction"].as_str().unwrap(),
                        &row["choices"],
                        &row["dc"],
                        &row["pc"]
                    ),
                    row["result"],
                    "case {index}"
                );
            }
        }
    }
}
