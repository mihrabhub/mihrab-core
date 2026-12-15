//! Settings engine shared by the phone and the desktop: defaults, deep merge, notification-settings
//! normalisation and validation, and the local-sync edit clocks. A faithful port of
//! mihrab-phone/src/platform/mobile-storage.js, mihrab-desktop/src/engines/storage-engine.js,
//! notification-settings.js and local-sync-contract.js `recordEdits`, checked against
//! tests/golden/config-golden.json (generated from those files by tools/gen-config-golden.cjs).
//!
//! Persistence stays with the platform: these functions take the saved JSON and return what to write.
//! JavaScript semantics are kept on purpose (Number(), truthiness, `??`, object key order), because the
//! stored files and the sync comparisons must stay byte-compatible with the apps that use them today.
use serde_json::{Map, Value};
use std::sync::OnceLock;

const PRAYERS: [&str; 5] = ["fajr", "dhuhr", "asr", "maghrib", "isha"];
const IDS: [&str; 6] = ["fajr", "dhuhr", "asr", "maghrib", "isha", "friday"];
const SYNC_GROUPS: [&str; 5] = ["channels", "reminders", "wird", "settings", "location"];
const RETIRED_CHANNEL_ID: &str = "UC6vT9L5A1pD0vA-ZfOaQG6w";
const RETIRED_CHANNEL_NAME: &str = "قناة الدروس الإسلامية المختارة";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Phone,
    Desktop,
}

impl Platform {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "phone" => Some(Self::Phone),
            "desktop" => Some(Self::Desktop),
            _ => None,
        }
    }
}

/// Defaults exported from the JavaScript engines (src/data/config-defaults.json).
pub fn default_config(platform: Platform) -> Value {
    static DEFAULTS: OnceLock<Value> = OnceLock::new();
    let all = DEFAULTS.get_or_init(|| {
        serde_json::from_str(include_str!("data/config-defaults.json")).expect("valid config defaults")
    });
    all[match platform {
        Platform::Phone => "phone",
        Platform::Desktop => "desktop",
    }]
    .clone()
}

// ---------------------------------------------------------------------------------------------------------
// JavaScript value semantics
// ---------------------------------------------------------------------------------------------------------

fn js_string_of_number(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else if n == n.trunc() && n.abs() < 1e21 {
        format!("{}", n as i128)
    } else {
        format!("{n}")
    }
}

/// `String(v)` for the values JSON can hold (`undefined` is `None`).
fn js_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => js_string_of_number(n.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| if x.is_null() { String::new() } else { js_string(Some(x)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

fn js_number_of_string(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    for (prefix, radix) in [("0x", 16), ("0X", 16), ("0o", 8), ("0O", 8), ("0b", 2), ("0B", 2)] {
        if let Some(digits) = t.strip_prefix(prefix) {
            return u64::from_str_radix(digits, radix).map(|n| n as f64).unwrap_or(f64::NAN);
        }
    }
    // Rust accepts "inf"/"nan"; JavaScript does not.
    if t.chars().any(|c| c.is_ascii_alphabetic() && c != 'e' && c != 'E') {
        return f64::NAN;
    }
    t.parse::<f64>().unwrap_or(f64::NAN)
}

/// `Number(v)`.
pub(crate) fn js_number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => js_number_of_string(s),
        Some(Value::Array(_)) => js_number_of_string(&js_string(v)),
        Some(Value::Object(_)) => f64::NAN,
    }
}

pub(crate) fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

fn is_false(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(false)))
}

fn nullish(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null))
}

/// Property access on any value (`v?.[key]`): only objects have the properties we read.
fn get<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match v {
        Some(Value::Object(o)) => o.get(key),
        Some(Value::Array(a)) => key.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => None,
    }
}

pub(crate) fn int_value(n: f64) -> Value {
    if n == n.trunc() && n.abs() < 9.007_199_254_740_992e15 {
        Value::from(n as i64)
    } else {
        serde_json::Number::from_f64(n).map(Value::Number).unwrap_or(Value::Null)
    }
}

/// `number(value, fallback, min, max)` from notification-settings.js.
pub(crate) fn clamp_number(value: Option<&Value>, fallback: f64, min: f64, max: f64) -> Value {
    let n = js_number(value);
    let v = if n.is_finite() { n.trunc() } else { fallback };
    int_value(v.max(min).min(max))
}

/// A canonical array index key ("0", "1", … below 2^32 − 1), which JavaScript enumerates first.
fn is_index_key(k: &str) -> bool {
    !k.is_empty()
        && (k == "0" || !k.starts_with('0'))
        && k.bytes().all(|b| b.is_ascii_digit())
        && k.parse::<u64>().is_ok_and(|n| n < 4_294_967_295)
}

/// Reorders object keys the way a JavaScript engine enumerates them: index keys ascending, then the rest in
/// insertion order. Applied to every result so files and `JSON.stringify` comparisons match the apps.
pub fn js_order(v: &mut Value) {
    match v {
        Value::Object(o) => {
            for (_, x) in o.iter_mut() {
                js_order(x);
            }
            if o.keys().any(|k| is_index_key(k)) {
                let mut entries: Vec<(String, Value)> = std::mem::take(o).into_iter().collect();
                let (mut idx, rest): (Vec<_>, Vec<_>) = entries.drain(..).partition(|(k, _)| is_index_key(k));
                idx.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or(0));
                o.extend(idx);
                o.extend(rest);
            }
        }
        Value::Array(a) => a.iter_mut().for_each(js_order),
        _ => {}
    }
}

/// `JSON.stringify(v)` equality, with `undefined` as `None`.
fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => serde_json::to_string(x).ok() == serde_json::to_string(y).ok(),
        _ => false,
    }
}

// ---------------------------------------------------------------------------------------------------------
// Deep merge
// ---------------------------------------------------------------------------------------------------------

fn js_keys(v: &Value) -> Vec<String> {
    match v {
        Value::Object(o) => {
            let mut keys: Vec<String> = o.keys().cloned().collect();
            let (mut idx, rest): (Vec<_>, Vec<_>) = keys.drain(..).partition(|k| is_index_key(k));
            idx.sort_by_key(|k| k.parse::<u64>().unwrap_or(0));
            idx.into_iter().chain(rest).collect()
        }
        Value::Array(a) => (0..a.len()).map(|i| i.to_string()).collect(),
        _ => Vec::new(),
    }
}

fn has_key(v: &Value, key: &str) -> bool {
    match v {
        Value::Object(o) => o.contains_key(key),
        Value::Array(a) => key.parse::<usize>().is_ok_and(|i| i < a.len()) && is_index_key(key),
        _ => false,
    }
}

fn set_key(out: &mut Value, key: &str, value: Value) {
    match out {
        Value::Object(o) => {
            o.insert(key.to_string(), value);
        }
        Value::Array(a) => {
            // Non-index properties of an array are not serialised; index writes extend with holes (null).
            if is_index_key(key) {
                let i: usize = key.parse().unwrap_or(0);
                if i >= a.len() {
                    a.resize(i + 1, Value::Null);
                }
                a[i] = value;
            }
        }
        _ => {}
    }
}

/// `deepMerge(target, source)` from the storage engines (arrays replace, objects merge only when the key
/// exists in the target).
pub fn deep_merge(target: &Value, source: &Value) -> Value {
    let is_obj = |v: &Value| matches!(v, Value::Object(_) | Value::Array(_));
    if !is_obj(target) {
        return source.clone();
    }
    if !is_obj(source) {
        return target.clone();
    }
    let mut output = target.clone();
    for key in js_keys(source) {
        let s = get(Some(source), &key).cloned().unwrap_or(Value::Null);
        let value = match &s {
            Value::Array(_) => s.clone(),
            Value::Object(_) if has_key(target, &key) => {
                deep_merge(get(Some(target), &key).unwrap_or(&Value::Null), &s)
            }
            _ => s.clone(),
        };
        set_key(&mut output, &key, value);
    }
    js_order(&mut output);
    output
}

// ---------------------------------------------------------------------------------------------------------
// Notification settings (notification-settings.js)
// ---------------------------------------------------------------------------------------------------------

fn object_or_empty(v: Option<&Value>) -> Map<String, Value> {
    match v {
        Some(Value::Object(o)) if truthy(v) => o.clone(),
        _ => Map::new(),
    }
}

/// `normalizeConfig(config)`.
pub fn normalize_config(config: &Value) -> Value {
    let n_val = get(Some(config), "notifications").filter(|v| truthy(Some(v)));
    let mut n = object_or_empty(n_val);
    let n_ref = n_val;
    let lessons = get(n_ref, "lessons").filter(|v| truthy(Some(v)));
    let overrides_src = get(n_ref, "prePrayerOverrides");

    let mut overrides = Map::new();
    for id in PRAYERS {
        let o = get(overrides_src, id);
        let minutes = get(o, "minutes");
        let mut row = Map::new();
        row.insert("enabled".into(), Value::Bool(!is_false(get(o, "enabled"))));
        row.insert(
            "minutes".into(),
            if nullish(minutes) { Value::Null } else { clamp_number(minutes, 15.0, 1.0, 240.0) },
        );
        overrides.insert(id.into(), Value::Object(row));
    }
    let mut prayers = Map::new();
    for id in IDS {
        prayers.insert(id.into(), Value::Bool(!is_false(get(get(n_ref, "prayers"), id))));
    }
    let minutes_after = {
        let m = get(lessons, "minutesAfter");
        let source = if nullish(m) { get(n_ref, "dailyVideoAfterIshaMinutes") } else { m };
        clamp_number(source, 45.0, 0.0, 240.0)
    };
    let or_default = |v: Option<&Value>, d: &str| if truthy(v) { v.cloned().unwrap() } else { Value::String(d.into()) };
    let mut lesson = Map::new();
    lesson.insert("enabled".into(), Value::Bool(!is_false(get(lessons, "enabled"))));
    lesson.insert("timingMode".into(), or_default(get(lessons, "timingMode"), "prayer"));
    lesson.insert("prayer".into(), or_default(get(lessons, "prayer"), "isha"));
    lesson.insert("minutesAfter".into(), minutes_after);
    lesson.insert("customTime".into(), or_default(get(lessons, "customTime"), "20:45"));

    n.insert("prayerEnabled".into(), Value::Bool(!is_false(get(n_ref, "prayerEnabled"))));
    n.insert("prayers".into(), Value::Object(prayers));
    n.insert("prePrayerEnabled".into(), Value::Bool(!is_false(get(n_ref, "prePrayerEnabled"))));
    n.insert("prePrayerMinutes".into(), clamp_number(get(n_ref, "prePrayerMinutes"), 15.0, 1.0, 240.0));
    n.insert("prePrayerOverrides".into(), Value::Object(overrides));
    n.insert("fridayPrePrayerEnabled".into(), Value::Bool(!is_false(get(n_ref, "fridayPrePrayerEnabled"))));
    n.insert(
        "fridayPrePrayerMinutes".into(),
        clamp_number(get(n_ref, "fridayPrePrayerMinutes"), 60.0, 30.0, 240.0),
    );
    n.insert("lessons".into(), Value::Object(lesson));

    let mut out = match config {
        Value::Object(o) => o.clone(),
        _ => Map::new(),
    };
    out.insert("notifications".into(), Value::Object(n));
    let mut out = Value::Object(out);
    js_order(&mut out);
    out
}

fn valid_clock(v: Option<&Value>) -> bool {
    let s = js_string(v);
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && ((b[0] == b'0' || b[0] == b'1') && b[1].is_ascii_digit() || b[0] == b'2' && (b'0'..=b'3').contains(&b[1]))
        && (b'0'..=b'5').contains(&b[3])
        && b[4].is_ascii_digit()
}

/// `validateConfig(config)`; the error text is the app's own message.
pub fn validate_config(config: &Value) -> Result<(), String> {
    let check = |v: Option<&Value>, min: f64, max: f64, label: &str| -> Result<(), String> {
        let n = js_number(v);
        if !(n.is_finite() && n == n.trunc()) || n < min || n > max {
            return Err(format!("{label}: اختر قيمة بين {} و{}.", min as i64, max as i64));
        }
        Ok(())
    };
    let n = get(Some(config), "notifications").filter(|v| truthy(Some(v)));
    check(get(n, "prePrayerMinutes"), 1.0, 240.0, "تنبيه الصلاة")?;
    check(get(n, "fridayPrePrayerMinutes"), 30.0, 240.0, "تنبيه الجمعة")?;
    for id in PRAYERS {
        let m = get(get(get(n, "prePrayerOverrides"), id), "minutes");
        if !nullish(m) {
            check(m, 1.0, 240.0, "التنبيه المخصص")?;
        }
    }
    let lesson = get(n, "lessons");
    if truthy(lesson) {
        let mode = get(lesson, "timingMode").and_then(Value::as_str);
        if !matches!(mode, Some("prayer" | "fixed")) {
            return Err("اختر طريقة توقيت الدروس.".into());
        }
        let prayer = get(lesson, "prayer").and_then(Value::as_str);
        if !prayer.is_some_and(|p| PRAYERS.contains(&p)) {
            return Err("اختر صلاة صحيحة لموعد الدروس.".into());
        }
        if mode == Some("prayer") {
            check(get(lesson, "minutesAfter"), 0.0, 240.0, "موعد الدروس")?;
        }
        if mode == Some("fixed") && !valid_clock(get(lesson, "customTime")) {
            return Err("اختر ساعة صحيحة لموعد الدروس.".into());
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------
// Local-sync edit clocks (local-sync-contract.js recordEdits)
// ---------------------------------------------------------------------------------------------------------

fn raw_group<'a>(config: &'a Value, group: &str) -> Option<&'a Value> {
    match group {
        "channels" => get(get(Some(config), "youtube"), "channels"),
        "reminders" => get(get(Some(config), "notifications"), "customReminders"),
        "wird" => get(Some(config), "quranWird"),
        "settings" => get(Some(config), "sharedSettings"),
        _ => None,
    }
}

/// `entries(group, value)`: keyed rows of a group (`None` values stand for `undefined`).
fn entries(group: &str, value: Option<&Value>) -> Vec<(String, Option<Value>)> {
    let mut out: Vec<(String, Option<Value>)> = Vec::new();
    let mut put = |k: String, v: Option<Value>| {
        if let Some(slot) = out.iter_mut().find(|(key, _)| *key == k) {
            slot.1 = v;
        } else {
            out.push((k, v));
        }
    };
    match group {
        "channels" | "reminders" => {
            let key = if group == "channels" { "channelId" } else { "id" };
            let rows = if truthy(value) { value } else { None };
            if let Some(Value::Array(rows)) = rows {
                for row in rows {
                    put(js_string(get(Some(row), key)), Some(row.clone()));
                }
            }
        }
        "settings" => {
            if let Some(Value::Object(o)) = value.filter(|v| truthy(Some(v))) {
                for k in js_keys(&Value::Object(o.clone())) {
                    put(k.clone(), o.get(&k).cloned());
                }
            }
        }
        _ => put("all".into(), value.cloned()),
    }
    // Object.fromEntries then Object.keys: index keys first.
    let (mut idx, rest): (Vec<_>, Vec<_>) = out.into_iter().partition(|(k, _)| is_index_key(k));
    idx.sort_by_key(|(k, _)| k.parse::<u64>().unwrap_or(0));
    idx.into_iter().chain(rest).collect()
}

/// `recordEdits(previous, next, GROUPS, now)`; `now: None` is a sync write (clears the edited keys' clocks).
pub fn record_edits(previous: &Value, next: &Value, now: Option<i64>) -> Value {
    let mut clocks = match get(Some(previous), "syncClocks") {
        Some(v) if truthy(Some(v)) => v.clone(),
        _ => Value::Object(Map::new()),
    };
    for group in SYNC_GROUPS {
        if group == "location" {
            continue;
        }
        let a = entries(group, raw_group(previous, group));
        let b = entries(group, raw_group(next, group));
        let mut keys: Vec<String> = Vec::new();
        for (k, _) in a.iter().chain(b.iter()) {
            if !keys.contains(k) {
                keys.push(k.clone());
            }
        }
        for key in keys {
            let av = a.iter().find(|(k, _)| *k == key).and_then(|(_, v)| v.as_ref());
            let bv = b.iter().find(|(k, _)| *k == key).and_then(|(_, v)| v.as_ref());
            if same(av, bv) {
                continue;
            }
            let Value::Object(all) = &mut clocks else { break };
            if !truthy(all.get(group)) {
                all.insert(group.into(), Value::Object(Map::new()));
            }
            let Some(Value::Object(clock)) = all.get_mut(group) else { continue };
            match now {
                None => {
                    clock.remove(&key);
                }
                Some(now) => {
                    let old = clock.get(&key);
                    let prev = if truthy(old) { js_number(old) } else { 0.0 };
                    clock.insert(key.clone(), int_value((now as f64).max(prev + 1.0)));
                }
            }
        }
    }
    js_order(&mut clocks);
    clocks
}

// ---------------------------------------------------------------------------------------------------------
// Storage engines: getConfig / saveConfig
// ---------------------------------------------------------------------------------------------------------

/// What reading the settings gives: the effective config, and a value to write back when the engine
/// rewrites the stored file (first run on the desktop, a retired channel removed on the phone).
pub struct Loaded {
    pub config: Value,
    pub write: Option<Value>,
}

fn remove_keys(v: &mut Value, keys: &[&str]) {
    if let Value::Object(o) = v {
        for k in keys {
            o.shift_remove(*k);
        }
    }
}

/// `getConfig()`; `saved` is the stored settings file (`None` when there is none).
pub fn get_config(platform: Platform, saved: Option<&Value>) -> Loaded {
    let defaults = default_config(platform);
    match platform {
        Platform::Desktop => match saved {
            None => Loaded { config: normalize_config(&defaults), write: Some(defaults) },
            Some(s) => Loaded { config: normalize_config(&deep_merge(&defaults, s)), write: None },
        },
        Platform::Phone => {
            let empty = Value::Object(Map::new());
            let mut merged = deep_merge(&defaults, saved.unwrap_or(&empty));
            let mut write = None;
            if let Some(Value::Array(channels)) = get(get(Some(&merged), "youtube"), "channels") {
                let kept: Vec<Value> = channels
                    .iter()
                    .filter(|c| {
                        let title = get(Some(c), "channelTitle").filter(|v| truthy(Some(v))).or(get(Some(c), "name"));
                        !(get(Some(c), "channelId").and_then(Value::as_str) == Some(RETIRED_CHANNEL_ID)
                            && title.and_then(Value::as_str) == Some(RETIRED_CHANNEL_NAME))
                    })
                    .cloned()
                    .collect();
                if kept.len() != channels.len() {
                    if let Some(Value::Object(y)) = merged.get_mut("youtube") {
                        y.insert("channels".into(), Value::Array(kept));
                    }
                    write = Some(merged.clone());
                }
            }
            let mut config = normalize_config(&merged);
            remove_keys(&mut config, &["screenLock", "accessibility"]);
            Loaded { config, write }
        }
    }
}

/// `saveConfig(patch, fromSync, previousSettings)`: returns the settings to write (and to use).
pub fn save_config(
    platform: Platform,
    saved: Option<&Value>,
    patch: &Value,
    from_sync: bool,
    previous_settings: Option<&Value>,
    now: i64,
) -> Result<Value, String> {
    let current = get_config(platform, saved).config;
    let mut updated = deep_merge(&current, patch);
    let before = match previous_settings.filter(|v| truthy(Some(v))) {
        Some(prev) => {
            let mut c = current.clone();
            if let Value::Object(o) = &mut c {
                o.insert("sharedSettings".into(), prev.clone());
            }
            c
        }
        None => current.clone(),
    };
    let clocks = record_edits(&before, &updated, if from_sync { None } else { Some(now) });
    if let Value::Object(o) = &mut updated {
        o.insert("syncClocks".into(), clocks);
    }
    match platform {
        Platform::Phone => {
            if let Some(lock) = updated.get_mut("screenLock").filter(|v| truthy(Some(v))) {
                remove_keys(lock, &["lockDurationMinutes"]);
            }
            validate_config(&updated)?;
            remove_keys(&mut updated, &["screenLock", "accessibility"]);
        }
        Platform::Desktop => {
            match updated.get_mut("screenLock") {
                Some(lock @ Value::Object(_)) => remove_keys(lock, &["lockDurationMinutes"]),
                Some(Value::Null) | None => return Err("Cannot convert undefined or null to object".into()),
                Some(_) => {}
            }
            validate_config(&updated)?;
        }
    }
    js_order(&mut updated);
    Ok(updated)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_number_matches_javascript() {
        let n = |s: &str| js_number(Some(&serde_json::from_str::<Value>(s).unwrap()));
        assert_eq!(n("null"), 0.0);
        assert_eq!(n("\"20\""), 20.0);
        assert_eq!(n("\" 0x10 \""), 16.0);
        assert!(n("\"abc\"").is_nan());
        assert!(n("\"inf\"").is_nan());
        assert_eq!(n("[]"), 0.0);
        assert_eq!(n("[7]"), 7.0);
        assert!(n("[1,2]").is_nan());
        assert!(n("{}").is_nan());
        assert!(js_number(None).is_nan());
    }

    #[test]
    fn index_keys_enumerate_first() {
        let mut v: Value = serde_json::from_str(r#"{"b":1,"10":2,"a":3,"2":4,"01":5}"#).unwrap();
        js_order(&mut v);
        assert_eq!(serde_json::to_string(&v).unwrap(), r#"{"2":4,"10":2,"b":1,"a":3,"01":5}"#);
    }
}
