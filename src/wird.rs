//! Quran wird engine shared by the phone and the desktop: reading and hifz assignments over juz/hizb/rub/surah/
//! page, random daily wird, progress and cycles, bookmarks, conversion between units and between Hafs and
//! Warsh, and the wird notification times. A faithful port of mihrab-phone/src/engines/quran-engine.js,
//! checked against tests/golden/wird-golden.json (tools/gen-wird-golden.cjs, on the real Hafs/Warsh metadata).
//!
//! Like the JavaScript engine, operations read and save the settings through the settings engine
//! ([`crate::config`]); the [`Session`] holds the stored settings file and returns it for persisting.
use crate::config::{self, int_value, js_number, js_order, truthy, Platform};
use chrono::{DateTime, TimeZone, Utc};
use serde_json::{json, Map, Value};
use std::collections::HashMap;

const UNITS: [&str; 5] = ["juz", "hizb", "rub", "surah", "page"];

fn field(unit: &str) -> Option<&'static str> {
    Some(match unit {
        "juz" => "juzNumber",
        "hizb" => "hizbNumber",
        "rub" => "rubNumber",
        "surah" => "surahNumber",
        "page" => "pageNumber",
        _ => return None,
    })
}

fn label(unit: &str) -> Option<&'static str> {
    Some(match unit {
        "juz" => "الجزء",
        "hizb" => "الحزب",
        "rub" => "الربع",
        "surah" => "سورة",
        "page" => "صفحة",
        _ => return None,
    })
}

// ---------------------------------------------------------------------------------------------------------
// JavaScript helpers
// ---------------------------------------------------------------------------------------------------------

fn get<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match v {
        Some(Value::Object(o)) => o.get(key),
        Some(Value::Array(a)) => key.parse::<usize>().ok().and_then(|i| a.get(i)),
        _ => None,
    }
}

fn key_of(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => match n.as_i64() {
            Some(i) => i.to_string(),
            None => n.to_string(),
        },
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Null) => "null".into(),
        Some(_) => "[object Object]".into(),
    }
}

/// `===` for JSON values (objects and arrays are only ever equal to themselves, which never happens here).
fn strict_eq(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(Value::Null), Some(Value::Null)) => true,
        (Some(Value::Bool(x)), Some(Value::Bool(y))) => x == y,
        (Some(Value::String(x)), Some(Value::String(y))) => x == y,
        (Some(Value::Number(x)), Some(Value::Number(y))) => x.as_f64() == y.as_f64(),
        _ => false,
    }
}

fn is_integer(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Number(n)) if n.as_f64().is_some_and(|f| f.is_finite() && f == f.trunc()))
}

/// `Math.min(max, Math.max(min, Math.trunc(Number(n)) || min))`.
fn clamp(n: Option<&Value>, min: f64, max: f64) -> i64 {
    let t = js_number(n).trunc();
    let t = if t.is_nan() || t == 0.0 { min } else { t };
    t.max(min).min(max) as i64
}

fn num(n: f64) -> Value {
    int_value(n)
}

fn obj(v: Option<&Value>) -> Map<String, Value> {
    match v {
        Some(Value::Object(o)) => o.clone(),
        _ => Map::new(),
    }
}

fn valid_clock(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && ((b[0] == b'0' || b[0] == b'1') && b[1].is_ascii_digit() || b[0] == b'2' && (b'0'..=b'3').contains(&b[1]))
        && (b'0'..=b'5').contains(&b[3])
        && b[4].is_ascii_digit()
}

// ---------------------------------------------------------------------------------------------------------
// Time zones (prayer-times-engine.js effectiveTimeZone / dateKey / formatTime)
// ---------------------------------------------------------------------------------------------------------

fn effective_zone(zone: &str, at_ms: i64) -> String {
    // Morocco keeps UTC+0 from 2026-09-20 01:00 UTC (official notice, as in the JavaScript engine).
    if matches!(zone, "Africa/Casablanca" | "Africa/El_Aaiun") && at_ms >= 1_789_866_000_000 {
        return "Etc/UTC".into();
    }
    zone.to_string()
}

pub(crate) fn local(zone: &str, at_ms: i64) -> Result<chrono::NaiveDateTime, String> {
    let tz: chrono_tz::Tz = effective_zone(zone, at_ms).parse().map_err(|_| "يرجى اختيار منطقة زمنية صحيحة للمدينة.".to_string())?;
    let utc: DateTime<Utc> = Utc.timestamp_millis_opt(at_ms).single().ok_or("Invalid time")?;
    Ok(utc.with_timezone(&tz).naive_local())
}

/// `dateKey(date, timeZone)`.
pub fn date_key(at_ms: i64, zone: &str) -> Result<String, String> {
    Ok(local(zone, at_ms)?.format("%Y-%m-%d").to_string())
}

/// `formatTime(date, timeZone)` (24-hour, two digits).
pub fn format_time(at_ms: i64, zone: &str) -> Result<String, String> {
    Ok(local(zone, at_ms)?.format("%H:%M").to_string())
}

// ---------------------------------------------------------------------------------------------------------
// Session: the stored settings, the riwaya datasets, time and randomness
// ---------------------------------------------------------------------------------------------------------

/// Random sources the JavaScript engine reads: `Math.random()` and 16 bytes for a new cycle id.
pub struct Random<'a> {
    pub number: &'a mut dyn FnMut() -> f64,
    pub bytes: &'a mut dyn FnMut() -> [u8; 16],
}

/// The validated riwaya datasets (`quran-meta-hafs.json`, `quran-meta-warsh.json`).
#[derive(Default)]
pub struct Datasets {
    by_riwaya: HashMap<String, Value>,
}

impl Datasets {
    /// Adds a dataset after the same checks as `getMetadata`.
    pub fn insert(&mut self, riwaya: &str, data: Value) -> Result<(), String> {
        let ok = data["schemaVersion"] == 2
            && data["riwaya"].as_str() == Some(riwaya)
            && data["surahs"].as_array().is_some_and(|s| s.len() == 114);
        if !ok {
            return Err("بيانات الرواية غير مكتملة؛ لم تُستخدم رواية أخرى بدلاً منها.".into());
        }
        for (unit, total) in [("juz", 30), ("hizb", 60), ("rub", 240), ("surah", 114)] {
            let rows = data["units"][unit].as_array().filter(|r| r.len() == total).ok_or(format!("حدود {unit} غير مكتملة."))?;
            for (i, row) in rows.iter().enumerate() {
                let bad = row["number"].as_u64() != Some(i as u64 + 1)
                    || !truthy(row["start"].get("text"))
                    || !truthy(row["end"].get("text"))
                    || row["start"]["verseIndex"].as_f64() > row["end"]["verseIndex"].as_f64()
                    || (i > 0 && row["start"]["verseIndex"].as_f64() != rows[i - 1]["end"]["verseIndex"].as_f64().map(|v| v + 1.0));
                if bad {
                    return Err("تعارض في حدود الورد؛ يرجى مراجعة ملف الرواية.".into());
                }
            }
        }
        self.by_riwaya.insert(riwaya.into(), data);
        Ok(())
    }

    /// `getMetadata(riwaya)`.
    pub fn get(&self, riwaya: Option<&Value>) -> Result<&Value, String> {
        let r = riwaya.and_then(Value::as_str).filter(|r| matches!(*r, "hafs" | "warsh")).ok_or("الرواية المختارة غير مدعومة.")?;
        self.by_riwaya.get(r).ok_or_else(|| format!("تعذر العثور على بيانات رواية {r}"))
    }
}

/// One operation's world: the stored settings file and how to read/save it, like `storage` in JavaScript.
pub struct Session<'a> {
    pub platform: Platform,
    pub saved: Option<Value>,
    pub now_ms: i64,
    /// Time zone when the location has none (the platform's city lookup or the device zone).
    pub fallback_zone: String,
    pub data: &'a Datasets,
    pub saves: usize,
}

impl<'a> Session<'a> {
    pub fn config(&self) -> Value {
        config::get_config(self.platform, self.saved.as_ref()).config
    }

    fn save(&mut self, patch: Value) -> Result<(), String> {
        let updated = config::save_config(self.platform, self.saved.as_ref(), &patch, false, None, self.now_ms)?;
        self.saved = Some(updated);
        self.saves += 1;
        Ok(())
    }

    fn zone(&self) -> String {
        let c = self.config();
        match c["location"]["timeZone"].as_str().filter(|z| !z.is_empty()) {
            Some(z) => z.to_string(),
            None => self.fallback_zone.clone(),
        }
    }

    fn today(&self) -> Result<String, String> {
        date_key(self.now_ms, &self.zone())
    }

    fn quran_wird(&self) -> Value {
        let c = self.config();
        match c.get("quranWird") {
            Some(v) if truthy(Some(v)) => v.clone(),
            _ => Value::Object(Map::new()),
        }
    }

    /// `getSettings()` on the stored settings.
    fn settings(&self) -> Result<Value, String> {
        get_settings(&self.quran_wird())
    }

    /// `this.metadata`: the dataset of the stored riwaya.
    fn metadata(&self) -> Result<&'a Value, String> {
        let s = self.settings()?;
        self.data.get(s.get("riwaya"))
    }
}

// ---------------------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------------------

/// `getSettings(raw)`.
pub fn get_settings(raw: &Value) -> Result<Value, String> {
    let normalize = |block: Option<&Value>| -> Result<Value, String> {
        let timing = match get(block, "timingMode") {
            v if truthy(v) => v.unwrap().clone(),
            _ => Value::String(if truthy(get(block, "customTimeEnabled")) { "fixed" } else { "prayer" }.into()),
        };
        let mode = timing.as_str().filter(|m| matches!(*m, "fixed" | "prayer")).ok_or("طريقة توقيت ورد القرآن غير صالحة.")?;
        if mode == "fixed" {
            let time = match get(block, "customTime") {
                v if truthy(v) => crate::config::truthy(v).then(|| key_of(v)).unwrap_or_default(),
                _ => String::new(),
            };
            if !valid_clock(&time) {
                return Err("يرجى اختيار ساعة صحيحة لإشعار الورد.".into());
            }
        }
        let mut out = obj(block);
        out.insert("timingMode".into(), Value::String(mode.into()));
        out.insert("customTimeEnabled".into(), Value::Bool(mode == "fixed"));
        Ok(Value::Object(out))
    };
    let mut out = obj(Some(raw));
    let riwaya = match raw.get("riwaya") {
        v if truthy(v) => v.unwrap().clone(),
        _ => Value::String("hafs".into()),
    };
    out.insert("riwaya".into(), riwaya);
    let reading = normalize(raw.get("reading"))?;
    let hifz = normalize(raw.get("hifz"))?;
    out.insert("reading".into(), reading);
    out.insert("hifz".into(), hifz);
    Ok(Value::Object(out))
}

/// `validateSettings(raw)`.
pub fn validate_settings(raw: &Value, data: &Datasets) -> Result<Value, String> {
    let mut settings = get_settings(raw)?;
    let metadata = data.get(settings.get("riwaya"))?;
    for kind in ["reading", "hifz"] {
        let block = settings.get_mut(kind).unwrap();
        let unit = match block.get("unit") {
            v if truthy(v) => key_of(v),
            _ => "juz".into(),
        };
        let total = metadata["units"].get(&unit).and_then(Value::as_array).map(Vec::len).filter(|n| *n > 0).ok_or("وحدة الورد غير مدعومة.")?;
        let amount = block.get("amount");
        if !matches!(amount, None | Some(Value::Null)) {
            let n = js_number(amount);
            if !(n.is_finite() && n == n.trunc()) || n < 1.0 || n > total as f64 {
                return Err("مقدار الورد خارج الحدود المتاحة.".into());
            }
        }
        if kind == "hifz" {
            let o = block.as_object_mut().unwrap();
            o.insert("rangeStart".into(), json!(1));
            o.insert("rangeEnd".into(), json!(total));
        }
        let minutes = match block.get("afterPrayerMinutes") {
            None | Some(Value::Null) => block.get(if kind == "reading" { "afterIshaMinutes" } else { "afterFajrMinutes" }),
            v => v,
        };
        let after = block.get("afterPrayer");
        if truthy(after) && !after.and_then(Value::as_str).is_some_and(|p| matches!(p, "fajr" | "dhuhr" | "asr" | "maghrib" | "isha")) {
            return Err("اختر صلاة صحيحة لموعد الورد.".into());
        }
        if block.get("timingMode").and_then(Value::as_str) == Some("prayer") && !matches!(minutes, None | Some(Value::Null)) {
            let n = js_number(minutes);
            if !(n.is_finite() && n == n.trunc()) || n < 0.0 || n > 240.0 {
                return Err("اختر مدة صحيحة بين صفر و240 دقيقة.".into());
            }
        }
    }
    let mode = settings.get("notificationMode");
    if truthy(mode) && !mode.and_then(Value::as_str).is_some_and(|m| matches!(m, "both" | "reading_only" | "hifz_only" | "none")) {
        return Err("خيار إشعارات الورد غير صالح.".into());
    }
    js_order(&mut settings);
    Ok(settings)
}

// ---------------------------------------------------------------------------------------------------------
// Assignments
// ---------------------------------------------------------------------------------------------------------

struct Limits {
    min: f64,
    max: f64,
    total: f64,
}

fn limits(unit: &str, metadata: &Value) -> Result<Limits, String> {
    let total = metadata["units"].get(unit).and_then(Value::as_array).map(Vec::len).filter(|n| *n > 0).ok_or("وحدة الورد غير مدعومة.")?;
    Ok(Limits { min: 1.0, max: total as f64, total: total as f64 })
}

fn rows<'m>(metadata: &'m Value, unit: &str) -> &'m [Value] {
    metadata["units"].get(unit).and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn assignment(unit: &str, start: i64, end: i64, metadata: &Value) -> String {
    if unit == "surah" {
        let name = |n: i64| key_of(metadata["surahs"].get((n - 1) as usize).and_then(|s| s.get("name")));
        return if start == end { format!("سورة {}", name(start)) } else { format!("من سورة {} إلى سورة {}", name(start), name(end)) };
    }
    let l = label(unit).unwrap_or("undefined");
    if start == end {
        if unit == "page" { format!("صفحة رقم {start}") } else { format!("{l} رقم {start}") }
    } else {
        format!("من {l} {start} إلى {l} {end}")
    }
}

/// `unitAt(metadata, unit, verseIndex)`.
fn unit_at(metadata: &Value, unit: &str, verse: f64) -> Option<Value> {
    rows(metadata, unit)
        .iter()
        .find(|r| r["start"]["verseIndex"].as_f64().is_some_and(|s| s <= verse) && r["end"]["verseIndex"].as_f64().is_some_and(|e| e >= verse))
        .map(|r| r["number"].clone())
}

/// `bookmarkPoint(metadata, bookmark)`.
fn bookmark_point(metadata: &Value, bookmark: Option<&Value>) -> Option<Value> {
    if !strict_eq(get(bookmark, "riwaya"), metadata.get("riwaya")) {
        return None;
    }
    let s = js_number(get(bookmark, "surah")) - 1.0;
    let surah = if s.is_finite() && s == s.trunc() && s >= 0.0 { rows(metadata, "surah").get(s as usize) } else { None }?;
    let ayah = get(bookmark, "ayah");
    if !is_integer(ayah) || js_number(ayah) < 1.0 {
        return None;
    }
    let verse = surah["start"]["verseIndex"].as_f64()? + js_number(ayah) - 1.0;
    if verse > surah["end"]["verseIndex"].as_f64()? {
        return None;
    }
    let mut out = obj(bookmark);
    out.insert("verseIndex".into(), num(verse));
    out.insert("surahName".into(), surah["start"]["surahName"].clone());
    Some(Value::Object(out))
}

fn random_assignment(unit: &str, amount: i64, start: i64, metadata: &Value, s: &Session) -> Result<Value, String> {
    let end = start + amount - 1;
    Ok(json!({
        "date": s.today()?,
        "riwaya": metadata["riwaya"],
        "unit": unit,
        "amount": amount,
        "startNumber": start,
        "endNumber": end,
        "unitLabel": label(unit),
        "assignment": assignment(unit, start, end, metadata),
    }))
}

fn generate_random(unit: &str, amount: Option<&Value>, metadata: &Value, s: &Session, rnd: &mut Random) -> Result<Value, String> {
    let l = limits(unit, metadata)?;
    let amount = clamp(amount, 1.0, l.total);
    let start = ((rnd.number)() * (l.total - amount as f64 + 1.0)).floor() as i64 + 1;
    random_assignment(unit, amount, start, metadata, s)
}

fn new_cycle_id(rnd: &mut Random) -> String {
    (rnd.bytes)().iter().map(|b| format!("{b:02x}")).collect()
}

/// `formatWirdAssignment(block, isHifz, metadata)`. May save a newly drawn random daily wird, like JavaScript.
fn format_assignment(block: &Value, is_hifz: bool, metadata: &Value, s: &mut Session, rnd: &mut Random) -> Result<Value, String> {
    let unit = match block.get("unit") {
        v if truthy(v) => key_of(v),
        _ => "juz".into(),
    };
    let l = limits(&unit, metadata)?;
    let amount_src = match block.get("amount") {
        v if truthy(v) => v.cloned(),
        _ => Some(json!(1)),
    };
    let amount = clamp(amount_src.as_ref(), 1.0, l.max - l.min + 1.0);
    let max_start = l.max as i64 - amount + 1;
    let fld = field(&unit);
    let pos = fld.and_then(|f| get(block.get("currentPosition"), f)).filter(|v| !v.is_null());
    let mut start = match pos {
        Some(p) => clamp(Some(p), l.min, l.max),
        None => clamp(Some(&json!(l.min)), l.min, l.max),
    };
    let mut random: Option<Value> = None;
    if !is_hifz && block.get("mode").and_then(Value::as_str) == Some("random") {
        let old = block.get("randomDailyWird");
        let reuse = truthy(old)
            && strict_eq(get(old, "date"), Some(&Value::String(s.today()?)))
            && strict_eq(get(old, "unit"), Some(&Value::String(unit.clone())))
            && strict_eq(get(old, "amount"), Some(&json!(amount)))
            && strict_eq(get(old, "riwaya"), metadata.get("riwaya"))
            && is_integer(get(old, "startNumber"))
            && js_number(get(old, "startNumber")) >= 1.0
            && js_number(get(old, "startNumber")) <= (l.total - amount as f64 + 1.0).max(1.0);
        let chosen = if reuse { old.unwrap().clone() } else { generate_random(&unit, Some(&json!(amount)), metadata, s, rnd)? };
        start = js_number(chosen.get("startNumber")) as i64;
        if !reuse && strict_eq(metadata.get("riwaya"), s.settings()?.get("riwaya")) {
            let qw = s.quran_wird();
            let mut reading = obj(qw.get("reading"));
            reading.insert("randomDailyWird".into(), chosen.clone());
            let mut qw2 = obj(Some(&qw));
            qw2.insert("reading".into(), Value::Object(reading));
            s.save(json!({ "quranWird": qw2 }))?;
        }
        random = Some(chosen);
    }
    let end = (l.max as i64).min(start + amount - 1);
    let rws = rows(metadata, &unit);
    let rsv = rws[(start - 1) as usize]["start"]["verseIndex"].as_f64().unwrap_or(0.0);
    let rev = rws[(end - 1) as usize]["end"]["verseIndex"].as_f64().unwrap_or(0.0);
    let mark = bookmark_point(metadata, block.get("bookmark"));
    let bookmark = mark.filter(|m| {
        let v = m["verseIndex"].as_f64().unwrap_or(-1.0);
        v >= rsv && v <= rev
    });
    let start_pct = (start - 1) as f64 * 100.0 / l.total;
    let end_pct = end as f64 * 100.0 / l.total;
    let description = if is_hifz {
        "ورد الحفظ والمراجعة (القرآن الكريم كاملاً)"
    } else if random.is_some() {
        "نمط تجديد يومي عشوائي"
    } else {
        "ختمة تلاوة مستمرة (القرآن الكريم كاملاً)"
    };
    let mut position = obj(block.get("currentPosition"));
    if let Some(f) = fld {
        position.insert(f.into(), json!(start));
    }
    let bookmark_pct = bookmark.as_ref().map(|b| {
        let v = b["verseIndex"].as_f64().unwrap();
        num(start_pct + ((v - rsv + 0.5) / (rev - rsv + 1.0).max(1.0)) * (end_pct - start_pct))
    });
    let mode = match block.get("mode") {
        v if truthy(v) => v.unwrap().clone(),
        _ => Value::String("sequential".into()),
    };
    let mut out = json!({
        "unit": unit,
        "amount": amount,
        "mode": mode,
        "unitLabel": label(&unit),
        "currentAssignment": assignment(&unit, start, end, metadata),
        "maxStart": max_start,
        "bookmark": bookmark,
        "rangeDescription": description,
        "position": position,
        "startNumber": start,
        "endNumber": end,
        "boundaries": { "start": rws[(start - 1) as usize]["start"], "end": rws[(end - 1) as usize]["end"] },
        "riwaya": metadata["riwaya"],
        "progress": {
            "current": start,
            "min": num(l.min),
            "max": num(l.max),
            "startPercentage": num(start_pct),
            "endPercentage": num(end_pct),
            "bookmarkPercentage": bookmark_pct,
        },
    });
    js_order(&mut out);
    Ok(out)
}

// ---------------------------------------------------------------------------------------------------------
// Operations
// ---------------------------------------------------------------------------------------------------------

/// `computeNotificationSchedules(prayerData)`.
pub fn notification_schedules(prayer_data: Option<&Value>, s: &Session) -> Result<Value, String> {
    let config = s.config();
    let qw = s.settings()?;
    let mode = match qw.get("notificationMode") {
        v if truthy(v) => key_of(v),
        _ => "both".into(),
    };
    let mut result = Map::new();
    result.insert("mode".into(), Value::String(mode.clone()));
    for kind in ["reading", "hifz"] {
        let block = &qw[kind];
        let fixed = block["timingMode"].as_str() == Some("fixed");
        let prayer_id = match block.get("afterPrayer") {
            v if truthy(v) => key_of(v),
            _ => if kind == "reading" { "isha" } else { "fajr" }.into(),
        };
        let prayer = get(prayer_data, "prayers")
            .and_then(Value::as_array)
            .and_then(|ps| ps.iter().find(|p| p.get("id").and_then(Value::as_str) == Some(prayer_id.as_str())));
        let minutes = [block.get("afterPrayerMinutes"), block.get(if kind == "reading" { "afterIshaMinutes" } else { "afterFajrMinutes" })]
            .into_iter()
            .find(|v| !matches!(v, None | Some(Value::Null)))
            .flatten()
            .cloned()
            .unwrap_or(json!(30));
        let offset = js_number(Some(&minutes));
        let time = get(prayer, "time").filter(|t| truthy(Some(t)));
        let due = match (fixed, time) {
            (false, Some(t)) => {
                let ms = DateTime::parse_from_rfc3339(&key_of(Some(t))).map(|d| d.timestamp_millis() as f64).map_err(|e| e.to_string())?;
                Some((ms / 60000.0).floor() * 60000.0 + offset * 60000.0)
            }
            _ => None,
        };
        let zone = get(get(prayer_data, "location"), "timeZone")
            .filter(|z| truthy(Some(z)))
            .or(config["location"].get("timeZone").filter(|z| truthy(Some(z))))
            .map(|z| key_of(Some(z)))
            .unwrap_or_else(|| s.fallback_zone.clone());
        let clock: Value = if fixed {
            block.get("customTime").cloned().unwrap_or(Value::Null)
        } else if let Some(d) = due {
            Value::String(format_time(d as i64, &zone)?)
        } else {
            Value::Null
        };
        let enabled = (mode == "both" || mode == format!("{kind}_only")) && (fixed || due.is_some());
        let clock_text = key_of(Some(&clock));
        let names = |id: &str| match id {
            "fajr" => "الفجر",
            "dhuhr" => "الظهر",
            "asr" => "العصر",
            "maghrib" => "المغرب",
            "isha" => "العشاء",
            _ => "undefined",
        };
        let offset_v = num(offset);
        let description = if !enabled {
            "إشعار الورد متوقف".to_string()
        } else if fixed {
            format!("موعد مخصص ({clock_text})")
        } else {
            format!("بعد صلاة {} بـ {} دقيقة ({clock_text})", names(&prayer_id), key_of(Some(&offset_v)))
        };
        result.insert(format!("{kind}Enabled"), Value::Bool(enabled));
        result.insert(format!("{kind}Timing"), json!({ "fixed": fixed, "prayerId": prayer_id, "offset": offset_v }));
        result.insert(format!("{kind}NotificationTime"), clock);
        result.insert(format!("{kind}NotificationAt"), due.map(num).unwrap_or(Value::Null));
        result.insert(format!("{kind}TimingDescription"), Value::String(description));
    }
    Ok(Value::Object(result))
}

/// `getFullStatus(prayerData)`.
pub fn full_status(prayer_data: Option<&Value>, s: &mut Session, rnd: &mut Random) -> Result<Value, String> {
    let settings = s.settings()?;
    let metadata = s.metadata()?;
    let reading = format_assignment(&settings["reading"], false, metadata, s, rnd)?;
    let hifz = format_assignment(&settings["hifz"], true, metadata, s, rnd)?;
    let mut settings_out = settings.clone();
    let mut reading_settings = obj(settings.get("reading"));
    match s.config()["quranWird"]["reading"].get("randomDailyWird") {
        Some(v) => {
            reading_settings.insert("randomDailyWird".into(), v.clone());
        }
        None => {
            reading_settings.shift_remove("randomDailyWird");
        }
    }
    settings_out["reading"] = Value::Object(reading_settings);
    let mut out = json!({
        "settings": settings_out,
        "riwaya": metadata["riwaya"],
        "riwayaTitle": metadata["title"],
        "readingSummary": reading,
        "hifzSummary": hifz,
        "schedules": notification_schedules(prayer_data, s)?,
        "surahs": metadata["surahs"],
        "totalJuzs": 30,
        "totalHizbs": 60,
        "totalRubs": 240,
        "totalPages": metadata["totalPages"],
    });
    js_order(&mut out);
    Ok(out)
}

/// `rollRandomReadingWird()`.
pub fn roll_random(s: &mut Session, rnd: &mut Random) -> Result<Value, String> {
    let qw = s.quran_wird();
    let reading = obj(qw.get("reading"));
    let unit = match reading.get("unit") {
        v if truthy(v) => key_of(v),
        _ => "juz".into(),
    };
    let amount = match reading.get("amount") {
        v if truthy(v) => v.cloned().unwrap(),
        _ => json!(1),
    };
    let metadata = s.metadata()?;
    let random = generate_random(&unit, Some(&amount), metadata, s, rnd)?;
    let mut reading2 = reading.clone();
    reading2.insert("mode".into(), json!("random"));
    reading2.insert("randomDailyWird".into(), random);
    let mut qw2 = obj(Some(&qw));
    qw2.insert("reading".into(), Value::Object(reading2));
    s.save(json!({ "quranWird": qw2 }))?;
    full_status(None, s, rnd)
}

/// `advanceWirdProgress(type, expected)`.
pub fn advance(kind: &str, expected: Option<&Value>, s: &mut Session, rnd: &mut Random) -> Result<Value, String> {
    if !matches!(kind, "reading" | "hifz") {
        return Err("نوع الورد غير صالح.".into());
    }
    let mut qw = obj(Some(&s.quran_wird()));
    let target = match qw.get(kind) {
        Some(v) if truthy(Some(v)) => v.clone(),
        _ => Value::Object(Map::new()),
    };
    let metadata = s.metadata()?;
    let summary = format_assignment(&target, kind == "hifz", metadata, s, rnd)?;
    if let Some(exp) = expected.filter(|e| truthy(Some(e))) {
        if ["unit", "startNumber", "endNumber", "riwaya"].iter().any(|k| !strict_eq(exp.get(*k), summary.get(*k))) {
            return Err("تغيّر نطاق الورد. أغلق المصحف وافتح الورد الحالي من جديد.".into());
        }
    }
    let unit = summary["unit"].as_str().unwrap_or("juz").to_string();
    if kind == "reading" && target.get("mode").and_then(Value::as_str) == Some("random") {
        let metadata = s.metadata()?;
        let random = generate_random(&unit, summary.get("amount"), metadata, s, rnd)?;
        s.save(json!({ "quranWird": { "reading": { "bookmark": null, "randomDailyWird": random } } }))?;
        return full_status(None, s, rnd);
    }
    let l = limits(&unit, s.metadata()?)?;
    let end = summary["endNumber"].as_i64().unwrap_or(0);
    let next = if end as f64 >= l.max { l.min as i64 } else { end + 1 };
    let mut block = obj(Some(&target));
    if end as f64 >= l.max {
        block.insert("cycleId".into(), Value::String(new_cycle_id(rnd)));
    }
    block.insert("bookmark".into(), Value::Null);
    let mut position = obj(target.get("currentPosition"));
    if let Some(f) = field(&unit) {
        position.insert(f.into(), json!(next));
    }
    block.insert("currentPosition".into(), Value::Object(position));
    qw.insert(kind.into(), Value::Object(block));
    s.save(json!({ "quranWird": qw }))?;
    full_status(None, s, rnd)
}

/// `saveBookmark(kind, bookmark, migrate)`.
pub fn save_bookmark(kind: &str, bookmark: Option<&Value>, migrate: bool, s: &mut Session) -> Result<(), String> {
    if !matches!(kind, "reading" | "hifz") {
        return Err("نوع الورد غير صالح.".into());
    }
    let settings = s.settings()?;
    if migrate && settings[kind].get("bookmark").is_some() {
        return Ok(());
    }
    if matches!(bookmark, Some(Value::Null)) {
        return s.save(json!({ "quranWird": { kind: { "bookmark": null } } }));
    }
    let b = bookmark.filter(|b| truthy(Some(b)));
    let riwaya = get(b, "riwaya");
    let metadata = match riwaya {
        None => s.metadata()?,
        r => s.data.get(r)?,
    };
    let point = json!({ "riwaya": riwaya, "surah": get(b, "surah"), "ayah": get(b, "ayah") });
    let ok_riwaya = riwaya.and_then(Value::as_str).is_some_and(|r| matches!(r, "hafs" | "warsh"));
    if !ok_riwaya || bookmark_point(metadata, Some(&point)).is_none() {
        return Err("موضع الآية غير صالح.".into());
    }
    let number = |v: Option<&Value>| {
        if is_integer(v) && (0.0..6236.0).contains(&js_number(v)) { v.cloned().unwrap() } else { Value::Null }
    };
    let mut mark = Map::new();
    mark.insert("riwaya".into(), riwaya.cloned().unwrap());
    mark.insert("surah".into(), num(js_number(get(b, "surah"))));
    if let Some(a) = get(b, "ayah") {
        mark.insert("ayah".into(), a.clone());
    }
    mark.insert("rangeStart".into(), number(get(b, "rangeStart")));
    mark.insert("rangeEnd".into(), number(get(b, "rangeEnd")));
    mark.insert("spreadStart".into(), number(get(b, "spreadStart")));
    s.save(json!({ "quranWird": { kind: { "bookmark": mark } } }))
}

/// `setPosition(kind, requested)`: the message for the user ("" when the start was taken as asked).
pub fn set_position(kind: &str, requested: &Value, s: &mut Session, rnd: &mut Random) -> Result<String, String> {
    if !matches!(kind, "reading" | "hifz") {
        return Err("نوع الورد غير صالح.".into());
    }
    let settings = s.settings()?;
    let block = settings[kind].clone();
    let metadata = s.metadata()?;
    let summary = format_assignment(&block, kind == "hifz", metadata, s, rnd)?;
    let min = summary["progress"]["min"].as_f64().unwrap_or(1.0);
    let max = summary["progress"]["max"].as_f64().unwrap_or(1.0);
    let r = js_number(Some(requested));
    if !is_integer(Some(requested)) || r < min || r > max {
        return Err(format!("أدخل رقمًا صحيحًا بين {} و{}.", min as i64, max as i64));
    }
    let requested = r as i64;
    let start = requested.min(summary["maxStart"].as_i64().unwrap_or(requested));
    let amount = summary["amount"].as_i64().unwrap_or(1);
    let end = (max as i64).min(start + amount - 1);
    let unit = summary["unit"].as_str().unwrap_or("juz").to_string();
    let metadata = s.metadata()?;
    let rws = rows(metadata, &unit);
    let mark = bookmark_point(metadata, block.get("bookmark"));
    let keep = mark.is_some_and(|m| {
        let v = m["verseIndex"].as_f64().unwrap_or(-1.0);
        v >= rws[(start - 1) as usize]["start"]["verseIndex"].as_f64().unwrap_or(0.0)
            && v <= rws[(end - 1) as usize]["end"]["verseIndex"].as_f64().unwrap_or(0.0)
    });
    let mut patch = Map::new();
    patch.insert("cycleId".into(), Value::String(new_cycle_id(rnd)));
    patch.insert("currentPosition".into(), json!({ field(&unit).unwrap_or("undefined"): start }));
    if !keep {
        patch.insert("bookmark".into(), Value::Null);
    }
    if kind == "reading" && block.get("mode").and_then(Value::as_str) == Some("random") {
        patch.insert("randomDailyWird".into(), random_assignment(&unit, amount, start, metadata, s)?);
    }
    s.save(json!({ "quranWird": { kind: patch } }))?;
    Ok(if start != requested { format!("الحد الأعلى للبداية هو {start}. قلّل مقدار الورد لتبدأ بعده.") } else { String::new() })
}

/// `convertSettings(previous, next)`: keeps the reader at the same place when the unit or riwaya changes.
pub fn convert_settings(previous: &Value, next: &Value, s: &mut Session, rnd: &mut Random) -> Result<Value, String> {
    let before = get_settings(previous)?;
    let mut after = get_settings(next)?;
    let source = s.data.get(before.get("riwaya"))?;
    let target = s.data.get(after.get("riwaya"))?;
    let changed = !std::ptr::eq(source, target);
    let rank = |u: &str| match u {
        "juz" => Some(0),
        "hizb" => Some(1),
        "rub" => Some(2),
        "page" => Some(3),
        _ => None,
    };
    let translate = |index: f64| -> f64 {
        if !changed {
            return index;
        }
        let n = unit_at(source, "surah", index).and_then(|v| v.as_i64()).unwrap_or(1);
        let old = &rows(source, "surah")[(n - 1) as usize];
        let new = &rows(target, "surah")[(n - 1) as usize];
        let ns = new["start"]["verseIndex"].as_f64().unwrap_or(0.0);
        new["end"]["verseIndex"].as_f64().unwrap_or(0.0).min(ns + index - old["start"]["verseIndex"].as_f64().unwrap_or(0.0))
    };
    for kind in ["reading", "hifz"] {
        let old = before[kind].clone();
        let old_unit = match old.get("unit") {
            v if truthy(v) => key_of(v),
            _ => "juz".into(),
        };
        let new_unit = match after[kind].get("unit") {
            v if truthy(v) => key_of(v),
            _ => "juz".into(),
        };
        if target["units"].get(&new_unit).filter(|v| truthy(Some(v))).is_none() {
            return Err("وحدة الورد غير مدعومة.".into());
        }
        let is_hifz = kind == "hifz";
        if changed && truthy(after[kind].get("bookmark")) {
            let translated = (|| {
                let p = bookmark_point(source, after[kind].get("bookmark"))?;
                let surah = js_number(p.get("surah"));
                let ns = rows(target, "surah").get((surah - 1.0) as usize)?;
                let max_ayah = ns["end"]["verseIndex"].as_f64()? - ns["start"]["verseIndex"].as_f64()? + 1.0;
                Some(json!({
                    "riwaya": target["riwaya"],
                    "surah": p["surah"],
                    "ayah": num(js_number(p.get("ayah")).min(max_ayah)),
                    "rangeStart": null,
                    "rangeEnd": null,
                    "spreadStart": null,
                }))
            })();
            after[kind]["bookmark"] = translated.unwrap_or(Value::Null);
        }
        if old_unit == new_unit && !changed {
            if !strict_eq(after[kind].get("amount"), old.get("amount")) {
                let l = limits(&new_unit, target)?;
                let amount = clamp(after[kind].get("amount"), 1.0, l.max - l.min + 1.0);
                let f = field(&new_unit).unwrap_or("undefined");
                let current = get(after[kind].get("currentPosition"), f).filter(|v| !v.is_null()).cloned().unwrap_or(json!(l.min));
                let start = clamp(Some(&current), l.min, l.max - amount as f64 + 1.0);
                let mut pos = obj(after[kind].get("currentPosition"));
                pos.insert(f.into(), json!(start));
                after[kind]["currentPosition"] = Value::Object(pos);
            }
            continue;
        }
        let summary = format_assignment(&old, is_hifz, source, s, rnd)?;
        let use_bookmark = changed
            || old_unit == "surah"
            || new_unit == "surah"
            || matches!((rank(&new_unit), rank(&old_unit)), (Some(a), Some(b)) if a > b);
        let anchor = match summary.get("bookmark").filter(|b| truthy(Some(b))) {
            Some(b) if use_bookmark => b["verseIndex"].as_f64().unwrap_or(0.0),
            _ => summary["boundaries"]["start"]["verseIndex"].as_f64().unwrap_or(0.0),
        };
        let l = limits(&new_unit, target)?;
        let amount = clamp(after[kind].get("amount"), 1.0, l.max - l.min + 1.0);
        after[kind]["amount"] = json!(amount);
        let at = unit_at(target, &new_unit, translate(anchor));
        let start = clamp(at.as_ref(), l.min, l.max - amount as f64 + 1.0);
        let f = field(&new_unit).unwrap_or("undefined");
        let mut pos = obj(after[kind].get("currentPosition"));
        pos.insert(f.into(), json!(start));
        after[kind]["currentPosition"] = Value::Object(pos);
        if kind == "reading" && after[kind].get("mode").and_then(Value::as_str) == Some("random") {
            after[kind]["randomDailyWird"] = random_assignment(&new_unit, amount, start, target, s)?;
        }
    }
    js_order(&mut after);
    Ok(after)
}

/// Units the reader may choose.
pub fn units() -> &'static [&'static str] {
    &UNITS
}
