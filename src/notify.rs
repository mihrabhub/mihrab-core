//! Notification planning shared by the phone and the desktop: which prayer, pre-prayer, wird, lesson and custom
//! reminders to schedule, when, with which text, channel and id. A faithful port of
//! mihrab-phone/src/platform/mobile-notifications.js (`schedulePrayerAlarms`), custom-reminders.js (phone and
//! desktop) and the prayer policy of notification-settings.js, checked against tests/golden/notify-golden.json.
//!
//! The result is the list handed to the system (Android alarms, the desktop's native queue); permissions,
//! channels and localisation of the Arabic texts stay with the platform.
use crate::config::{clamp_number, js_number, normalize_config, truthy, Platform};
use crate::wird::local;
use chrono::{DateTime, Datelike, NaiveDate, Timelike, Utc};
use serde_json::{json, Map, Value};

const MINUTE: f64 = 60_000.0;
const PRAYERS: [&str; 5] = ["fajr", "dhuhr", "asr", "maghrib", "isha"];
const ADHAN_CHANNEL: &str = "mihrab-adhan-v2";
const VISIBLE_CHANNEL: &str = "mihrab-visible-v2";

fn get<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match v {
        Some(Value::Object(o)) => o.get(key),
        _ => None,
    }
}

fn nullish(v: Option<&Value>) -> bool {
    matches!(v, None | Some(Value::Null))
}

fn is_false(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Bool(false)))
}

fn is_integer(v: Option<&Value>) -> bool {
    matches!(v, Some(Value::Number(n)) if n.as_f64().is_some_and(|f| f.is_finite() && f == f.trunc()))
}

fn text_of(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.as_i64().map(|i| i.to_string()).unwrap_or_else(|| n.to_string()),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(_) => "[object Object]".into(),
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

fn iso(ms: f64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms as i64).map(|d| d.format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()).unwrap_or_default()
}

/// `new Date(value).getTime()` for the ISO strings and numbers the apps store.
fn time_ms(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => DateTime::parse_from_rfc3339(s).map(|d| d.timestamp_millis() as f64).unwrap_or(f64::NAN),
        _ => f64::NAN,
    }
}

/// `hashNotificationId(tag)`: the 32-bit Java-style string hash, made non-negative.
pub fn notification_id(tag: &str) -> i64 {
    let mut h: i32 = 0;
    for unit in tag.encode_utf16() {
        h = (h << 5).wrapping_sub(h).wrapping_add(i32::from(unit));
    }
    i64::from(h).abs()
}

// ---------------------------------------------------------------------------------------------------------
// Policy (notification-settings.js)
// ---------------------------------------------------------------------------------------------------------

fn prayer_key(id: &str, friday: bool) -> &str {
    if id == "dhuhr" && friday { "friday" } else { id }
}

/// `prayerAllowed(config, id, isFriday)`.
pub fn prayer_allowed(config: &Value, id: &str, friday: bool) -> bool {
    let n = get(Some(config), "notifications");
    !is_false(get(n, "prayerEnabled")) && !is_false(get(get(n, "prayers"), prayer_key(id, friday)))
}

/// `prePrayer(config, id, isFriday)`: whether the pre-adhan notice is on and how many minutes before.
pub fn pre_prayer(config: &Value, id: &str, friday: bool) -> (bool, f64) {
    let n = get(Some(config), "notifications");
    let is_friday = prayer_key(id, friday) == "friday";
    let over = get(get(n, "prePrayerOverrides"), id);
    let enabled = !is_false(get(n, "prePrayerEnabled"))
        && if is_friday { !is_false(get(n, "fridayPrePrayerEnabled")) } else { !is_false(get(over, "enabled")) };
    let minutes = if is_friday {
        clamp_number(get(n, "fridayPrePrayerMinutes"), 60.0, 30.0, 240.0)
    } else {
        let m = get(over, "minutes");
        clamp_number(if nullish(m) { get(n, "prePrayerMinutes") } else { m }, 15.0, 1.0, 240.0)
    };
    (enabled, minutes.as_f64().unwrap_or(15.0))
}

// ---------------------------------------------------------------------------------------------------------
// Local wall-clock times
// ---------------------------------------------------------------------------------------------------------

fn utc_wall(y: i32, m: u32, d: u32, h: u32, min: u32) -> f64 {
    NaiveDate::from_ymd_opt(y, m, d)
        .and_then(|date| date.and_hms_opt(h % 24, min, 0))
        .map(|t| t.and_utc().timestamp_millis() as f64)
        .unwrap_or(f64::NAN)
}

/// `fixedTime(date, zone, clock)`: the instant the wall clock in `zone` shows `clock` on the local day of
/// `date` (three correction passes, like JavaScript, so DST edges land the same way).
fn fixed_time(date_ms: f64, zone: &str, clock: Option<&Value>) -> f64 {
    let c = match clock {
        Some(v) if truthy(Some(v)) => text_of(Some(v)),
        _ => String::new(),
    };
    if !valid_clock(&c) || !date_ms.is_finite() {
        return f64::NAN;
    }
    let (hour, minute): (u32, u32) = (c[..2].parse().unwrap(), c[3..].parse().unwrap());
    let Ok(day) = local(zone, date_ms as i64) else { return f64::NAN };
    let wall = utc_wall(day.year(), day.month(), day.day(), hour, minute);
    let mut at = wall;
    for _ in 0..3 {
        let Ok(p) = local(zone, at as i64) else { return f64::NAN };
        at += wall - utc_wall(p.year(), p.month(), p.day(), p.hour(), p.minute());
    }
    at
}

struct Day {
    date_ms: f64,
    data: Value,
}

fn days_of(v: &Value) -> Vec<Day> {
    v.as_array()
        .map(|days| days.iter().map(|d| Day { date_ms: time_ms(d.get("date")), data: d.get("data").cloned().unwrap_or(Value::Null) }).collect())
        .unwrap_or_default()
}

/// Prayer id -> minute-floored instant (`times` in custom-reminders.js).
fn prayer_times(data: &Value) -> Vec<(String, f64)> {
    let mut out: Vec<(String, f64)> = Vec::new();
    for p in data.get("prayers").and_then(Value::as_array).into_iter().flatten() {
        if !truthy(p.get("time")) {
            continue;
        }
        let id = text_of(p.get("id"));
        let at = (time_ms(p.get("time")) / MINUTE).floor() * MINUTE;
        match out.iter_mut().find(|(k, _)| *k == id) {
            Some(slot) => slot.1 = at,
            None => out.push((id, at)),
        }
    }
    out
}

fn time_of(times: &[(String, f64)], id: &str) -> f64 {
    times.iter().find(|(k, _)| k == id).map(|(_, t)| *t).unwrap_or(f64::NAN)
}

// ---------------------------------------------------------------------------------------------------------
// Custom reminders (custom-reminders.js)
// ---------------------------------------------------------------------------------------------------------

fn reminder_type(t: &str) -> Option<(&'static str, &'static str, &'static str)> {
    Some(match t {
        "hadith" => ("تذكير بالحديث", "حان موعد قراءة حديث.", "tab-hadith"),
        "adhkar" => ("تذكير بالأذكار", "حان موعد أذكارك.", "tab-adhkar"),
        "video" => ("تذكير بالدرس", "حان موعد متابعة درس.", "tab-youtube"),
        // Phone: the daily wird is a custom reminder the user schedules.
        "quran" => ("موعد وردك", "حان موعد وردك من القرآن.", "tab-quran"),
        _ => return None,
    })
}

fn valid_reminder_id(id: Option<&Value>) -> bool {
    let s = match id {
        Some(v) if truthy(Some(v)) => text_of(Some(v)),
        _ => String::new(),
    };
    (8..=64).contains(&s.chars().count()) && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `validate(rows)`.
pub fn validate_reminders(rows: &Value) -> Result<(), String> {
    let Value::Array(rows) = rows else { return Err("يمكن حفظ ثمانية تذكيرات مخصّصة.".into()) };
    if rows.len() > 8 {
        return Err("يمكن حفظ ثمانية تذكيرات مخصّصة.".into());
    }
    if rows.iter().filter(|r| get(Some(r), "mode").and_then(Value::as_str) == Some("interval")).count() > 5 {
        return Err("يمكن حفظ خمسة تذكيرات تكرارية.".into());
    }
    let mut ids: Vec<String> = Vec::new();
    for row in rows {
        let id = get(Some(row), "id");
        let id_text = text_of(id);
        let start_ok = matches!(get(Some(row), "start"), Some(Value::Number(n)) if n.as_f64().is_some_and(f64::is_finite));
        if !matches!(row, Value::Object(_))
            || !valid_reminder_id(id)
            || ids.contains(&id_text)
            || get(Some(row), "type").and_then(Value::as_str).and_then(reminder_type).is_none()
            || !start_ok
        {
            return Err("بيانات التذكير غير صالحة.".into());
        }
        ids.push(id_text);
        let dur = get(Some(row), "durationSeconds");
        if !nullish(dur) && (!is_integer(dur) || js_number(dur) < 5.0 || js_number(dur) > 60.0) {
            return Err("اختر مدة عرض من 5 إلى 60 ثانية.".into());
        }
        match get(Some(row), "mode").and_then(Value::as_str) {
            Some("interval") => {
                let h = get(Some(row), "hours");
                if !is_integer(h) || js_number(h) < 2.0 || js_number(h) > 168.0 {
                    return Err("اختر مدة من ساعتين إلى 168 ساعة.".into());
                }
            }
            Some("fixed") => {
                if !valid_clock(&text_of(get(Some(row), "clock"))) {
                    return Err("اختر ساعة صحيحة.".into());
                }
            }
            Some("prayer") => {
                let p = get(Some(row), "prayer").and_then(Value::as_str);
                let o = get(Some(row), "offset");
                if !p.is_some_and(|p| PRAYERS.contains(&p)) || !is_integer(o) || js_number(o) < 0.0 || js_number(o) > 240.0 {
                    return Err("اختر صلاة ومدة من صفر إلى 240 دقيقة.".into());
                }
            }
            _ => return Err("اختر نمط تذكير صحيحاً.".into()),
        }
    }
    Ok(())
}

/// `unique(rows)`: one reminder per (type, mode, timing).
pub fn unique_reminders(rows: &Value) -> Value {
    let mut seen: Vec<String> = Vec::new();
    let kept: Vec<Value> = rows
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| {
            let mode = get(Some(row), "mode");
            let timing = match mode.and_then(Value::as_str) {
                Some("interval") => get(Some(row), "hours").cloned().unwrap_or(Value::Null),
                Some("fixed") => get(Some(row), "clock").cloned().unwrap_or(Value::Null),
                _ => json!([get(Some(row), "prayer"), get(Some(row), "offset")]),
            };
            let sig = serde_json::to_string(&json!([get(Some(row), "type"), mode, timing])).unwrap_or_default();
            if seen.contains(&sig) {
                false
            } else {
                seen.push(sig);
                true
            }
        })
        .cloned()
        .collect();
    Value::Array(kept)
}

/// ICU-like ordering of reminder ids for equal instants (`localeCompare` on `[\w-]` ids): punctuation, then
/// digits, then letters case-insensitively with lower case first.
fn id_order(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| -> Vec<(u8, char, bool)> {
        s.chars()
            .map(|c| {
                let class = if c == '_' { 0 } else if c == '-' { 1 } else if c.is_ascii_digit() { 2 } else { 3 };
                (class, c.to_ascii_lowercase(), c.is_ascii_uppercase())
            })
            .collect()
    };
    let (ka, kb) = (key(a), key(b));
    let primary = |k: &Vec<(u8, char, bool)>| k.iter().map(|(c, l, _)| (*c, *l)).collect::<Vec<_>>();
    primary(&ka).cmp(&primary(&kb)).then_with(|| ka.iter().map(|x| x.2).cmp(kb.iter().map(|x| x.2)))
}

/// `plan(rows, config, days, from, until, hasVideo)`: custom reminders placed without colliding (±1 minute)
/// with any enabled prayer, pre-prayer, preparation, wird or lesson notice.
pub fn plan_reminders(
    platform: Platform,
    rows: &Value,
    config: &Value,
    days: &Value,
    from: f64,
    until: f64,
    has_video: bool,
    fallback_zone: &str,
) -> Result<Value, String> {
    let days = days_of(days);
    let list = rows.as_array().cloned().unwrap_or_default();
    if list.is_empty() || days.is_empty() {
        return Ok(json!([]));
    }
    validate_reminders(rows)?;
    let mut occupied: std::collections::HashSet<i64> = std::collections::HashSet::new();
    let reserve = |occ: &mut std::collections::HashSet<i64>, at: f64| {
        if at.is_finite() {
            occ.insert((at / MINUTE).floor() as i64);
        }
    };
    let normalized = normalize_config(config);
    let mut candidates: Vec<(Value, f64)> = Vec::new();
    for d in &days {
        let loc = d.data.get("location");
        let zone = [get(loc, "effectiveTimeZone"), get(loc, "timeZone"), get(get(Some(config), "location"), "timeZone")]
            .into_iter()
            .find(|z| truthy(*z))
            .flatten()
            .map(|z| text_of(Some(z)))
            .unwrap_or_else(|| fallback_zone.to_string());
        let times = prayer_times(&d.data);
        let friday = truthy(d.data.get("isFriday"));
        for id in PRAYERS {
            let at = time_of(&times, id);
            if prayer_allowed(config, id, friday) {
                reserve(&mut occupied, at);
            }
            let (on, minutes) = pre_prayer(config, id, friday);
            if on {
                reserve(&mut occupied, at - minutes * MINUTE);
            }
            if truthy(get(get(Some(config), "screenLock"), "enabled")) {
                let lock = get(Some(&normalized), "screenLock");
                let span = js_number(get(lock, "minutesBeforeAdhan")) + js_number(get(lock, "warningMinutes"));
                let mut m = 0.0;
                while m <= span {
                    reserve(&mut occupied, at - m * MINUTE);
                    m += 1.0;
                }
            }
        }
        let due = |block: Option<&Value>, prayer: &str, minutes: f64| -> f64 {
            let tm = get(block, "timingMode");
            if tm.and_then(Value::as_str) == Some("fixed") || (nullish(tm) && truthy(get(block, "customTimeEnabled"))) {
                return fixed_time(d.date_ms, &zone, get(block, "customTime"));
            }
            let pid = [get(block, "afterPrayer"), get(block, "prayer")].into_iter().find(|v| truthy(*v)).flatten();
            let pid = pid.map(|p| text_of(Some(p))).unwrap_or_else(|| prayer.to_string());
            let m = [get(block, "afterPrayerMinutes"), get(block, "minutesAfter")].into_iter().find(|v| !nullish(*v)).flatten();
            let mins = m.map(|m| js_number(Some(m))).unwrap_or(minutes);
            time_of(&times, &pid) + mins * MINUTE
        };
        let quran = get(Some(config), "quranWird").filter(|q| truthy(Some(q)));
        let mode = get(quran, "notificationMode").filter(|m| truthy(Some(m))).map(|m| text_of(Some(m))).unwrap_or_else(|| "both".into());
        let block_or_empty = |k: &str| get(quran, k).filter(|b| truthy(Some(b))).cloned().unwrap_or(json!({}));
        if mode == "both" || mode == "reading_only" {
            let r = block_or_empty("reading");
            let m = get(Some(&r), "afterIshaMinutes").filter(|v| !nullish(Some(v))).map(|v| js_number(Some(v))).unwrap_or(30.0);
            reserve(&mut occupied, due(Some(&r), "isha", m));
        }
        if mode == "both" || mode == "hifz_only" {
            let h = block_or_empty("hifz");
            let m = get(Some(&h), "afterFajrMinutes").filter(|v| !nullish(Some(v))).map(|v| js_number(Some(v))).unwrap_or(30.0);
            reserve(&mut occupied, due(Some(&h), "fajr", m));
        }
        let lesson = &normalized["notifications"]["lessons"];
        if lesson["enabled"] == true && has_video {
            reserve(&mut occupied, due(Some(lesson), "isha", 45.0));
        }
        for row in &list {
            let mode = get(Some(row), "mode").and_then(Value::as_str);
            if mode == Some("interval") || (get(Some(row), "type").and_then(Value::as_str) == Some("video") && !has_video) {
                continue;
            }
            let at = if mode == Some("fixed") {
                fixed_time(d.date_ms, &zone, get(Some(row), "clock"))
            } else {
                time_of(&times, &text_of(get(Some(row), "prayer"))) + js_number(get(Some(row), "offset")) * MINUTE
            };
            let start = js_number(get(Some(row), "start"));
            if at >= start && at >= from - 180.0 * MINUTE && at < until {
                candidates.push((row.clone(), at));
            }
        }
    }
    for row in &list {
        if get(Some(row), "mode").and_then(Value::as_str) != Some("interval")
            || (get(Some(row), "type").and_then(Value::as_str) == Some("video") && !has_video)
        {
            continue;
        }
        let step = js_number(get(Some(row), "hours")) * 60.0 * MINUTE;
        let anchor = (js_number(get(Some(row), "start")) / MINUTE).ceil() * MINUTE;
        let first = 1f64.max(((from - 180.0 * MINUTE - anchor) / step).ceil());
        let mut at = anchor + first * step;
        while at < until {
            candidates.push((row.clone(), at));
            at += step;
        }
    }
    candidates.sort_by(|a, b| {
        a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| id_order(&text_of(a.0.get("id")), &text_of(b.0.get("id"))))
    });
    let mut result = Vec::new();
    for (row, at) in candidates {
        let mut slot = (at / MINUTE).floor() as i64;
        while occupied.contains(&slot) || occupied.contains(&(slot - 1)) || occupied.contains(&(slot + 1)) {
            slot += 1;
        }
        occupied.insert(slot);
        let time = slot as f64 * MINUTE;
        if time >= from && time < until {
            let t = row.get("type").and_then(Value::as_str).unwrap_or_default();
            let (title, body, tab) = reminder_type(t).unwrap();
            let mut item = Map::new();
            item.insert("id".into(), row.get("id").cloned().unwrap_or(Value::Null));
            item.insert("type".into(), Value::String(t.into()));
            item.insert("time".into(), json!(time as i64));
            if platform == Platform::Desktop {
                if let Some(d) = row.get("durationSeconds") {
                    item.insert("durationSeconds".into(), d.clone());
                }
            }
            item.insert("title".into(), json!(title));
            item.insert("body".into(), json!(body));
            item.insert("tabId".into(), json!(tab));
            result.push(Value::Object(item));
        }
    }
    Ok(Value::Array(result))
}

// ---------------------------------------------------------------------------------------------------------
// Full plan (schedulePrayerAlarms)
// ---------------------------------------------------------------------------------------------------------

fn has_video(config: &Value, recommendation: &Value) -> bool {
    if recommendation.get("audioLesson") == Some(&json!(true))
        || recommendation.get("seriesId").is_some_and(|v| !nullish(Some(v)))
    {
        return true;
    }
    let vid = recommendation.get("videoId").filter(|v| truthy(Some(v))).map(|v| text_of(Some(v))).unwrap_or_default();
    vid.len() == 11
        && vid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        && config["youtube"]["channels"]
            .as_array()
            .is_some_and(|cs| cs.iter().any(|c| c.get("channelId") == recommendation.get("channelId")))
}

/// Everything `schedulePrayerAlarms(prayerData, config, _, recommendation, days, appNow)` hands to the system,
/// before localisation. `exact` is whether exact alarms are allowed; `now` is `Date.now()`.
pub fn plan_alarms(
    today: &Value,
    config: &Value,
    recommendation: &Value,
    days: &Value,
    app_now: f64,
    now: f64,
    exact: bool,
    fallback_zone: &str,
) -> Result<Value, String> {
    if !truthy(Some(today)) || (!truthy(today.get("prayers")) && !truthy(today.get("schedule"))) {
        return Ok(json!([]));
    }
    let n = get(Some(config), "notifications").filter(|v| truthy(Some(v))).cloned().unwrap_or(json!({}));
    let audio = !is_false(n.get("playAdhanAudio"));
    let all_days = days_of(days);
    let chosen: Vec<&Day> = if all_days.is_empty() { Vec::new() } else { all_days.iter().skip(1).take(3).collect() };
    let single = [Day { date_ms: app_now, data: today.clone() }];
    let chosen: Vec<&Day> = if all_days.is_empty() { single.iter().collect() } else { chosen };
    let video = has_video(config, recommendation);
    let mut items: Vec<Value> = Vec::new();
    for d in chosen {
        let friday = truthy(d.data.get("isFriday"));
        let list: Vec<Value> = d.data.get("prayers").and_then(Value::as_array).cloned().unwrap_or_default();
        let name = |id: &str| match id {
            "fajr" => "الفجر",
            "dhuhr" if friday => "الجمعة",
            "dhuhr" => "الظهر",
            "asr" => "العصر",
            "maghrib" => "المغرب",
            _ => "العشاء",
        };
        for id in PRAYERS {
            let scheduled = get(d.data.get("schedule"), id).filter(|v| truthy(Some(v)));
            let raw = scheduled.or_else(|| list.iter().find(|p| p.get("id").and_then(Value::as_str) == Some(id)).and_then(|p| p.get("time")));
            if !truthy(raw) {
                continue;
            }
            let epoch = time_ms(raw);
            let day_tag = iso(epoch).get(..10).unwrap_or_default().to_string();
            if epoch > now && prayer_allowed(config, id, friday) {
                let mut item = Map::new();
                item.insert("id".into(), json!(notification_id(&format!("prayer_{id}_{day_tag}"))));
                item.insert("title".into(), json!(format!("حان موعد صلاة {}", name(id))));
                item.insert("body".into(), json!(format!("حان الآن موعد أذان {} حسب توقيت مدينتك.", name(id))));
                item.insert("schedule".into(), json!({ "at": iso(epoch), "allowWhileIdle": true }));
                item.insert("isExactNotification".into(), json!(exact));
                item.insert("channelId".into(), json!(if audio { ADHAN_CHANNEL } else { VISIBLE_CHANNEL }));
                if audio {
                    item.insert("sound".into(), json!("adhan.flac"));
                }
                item.insert("extra".into(), json!({ "type": "prayer", "prayerId": id, "tabId": "tab-prayers" }));
                items.push(Value::Object(item));
            }
            let (on, minutes) = pre_prayer(config, id, friday);
            if on {
                let pre = epoch - minutes * 60000.0;
                if pre > now {
                    items.push(json!({
                        "id": notification_id(&format!("pre_{id}_{day_tag}")),
                        "channelId": VISIBLE_CHANNEL,
                        "title": format!("اقترب موعد صلاة {}", name(id)),
                        "body": format!("بقي {} دقيقة على موعد أذان {}.", minutes as i64, name(id)),
                        "schedule": { "at": iso(pre) },
                        "isExactNotification": false,
                        "extra": { "type": "pre_prayer", "prayerId": id, "tabId": "tab-prayers" },
                    }));
                }
            }
        }
        let zone = [get(d.data.get("location"), "timeZone"), get(get(Some(config), "location"), "timeZone")]
            .into_iter()
            .find(|z| truthy(*z))
            .flatten()
            .map(|z| text_of(Some(z)))
            .unwrap_or_else(|| fallback_zone.to_string());
        let mut reminder = |kind: &str, title: &str, block: &Value, default_prayer: &str, offset: Option<&Value>| {
            let pid = [block.get("afterPrayer"), block.get("prayer")].into_iter().find(|v| truthy(*v)).flatten();
            let pid = pid.map(|p| text_of(Some(p))).unwrap_or_else(|| default_prayer.to_string());
            let prayer = list.iter().find(|p| text_of(p.get("id")) == pid);
            let tm = block.get("timingMode");
            let fixed = tm.and_then(Value::as_str) == Some("fixed") || (nullish(tm) && truthy(block.get("customTimeEnabled")));
            let due = if fixed {
                fixed_time(d.date_ms, &zone, block.get("customTime"))
            } else if truthy(prayer.and_then(|p| p.get("time"))) {
                let m = [block.get("afterPrayerMinutes"), block.get("minutesAfter"), offset].into_iter().find(|v| !nullish(*v)).flatten();
                (time_ms(prayer.and_then(|p| p.get("time"))) / 60000.0).floor() * 60000.0 + js_number(m) * 60000.0
            } else {
                f64::NAN
            };
            if due > now {
                let body = match kind {
                    "lesson" => recommendation
                        .get("title")
                        .filter(|v| truthy(Some(v)))
                        .cloned()
                        .unwrap_or_else(|| json!("حان موعد سماع درس نافع في مكتبة السماع.")),
                    "quran_hifz" => json!("حان موعد ورد الحفظ والمراجعة. افتح محراب لمتابعة وردك."),
                    _ => json!("حان موعد القراءة والتلاوة. افتح محراب لمتابعة وردك."),
                };
                let extra = if kind == "lesson" {
                    if recommendation.get("audioLesson") == Some(&json!(true))
                        || recommendation.get("seriesId").is_some_and(|v| !nullish(Some(v)))
                    {
                        json!({
                            "type": kind,
                            "tabId": "tab-youtube",
                            "audioLesson": true,
                            "seriesId": recommendation.get("seriesId"),
                            "chapter": recommendation.get("chapter"),
                        })
                    } else {
                        json!({ "type": kind, "tabId": "tab-youtube", "videoId": recommendation.get("videoId"), "channelId": recommendation.get("channelId") })
                    }
                } else {
                    json!({ "type": kind, "tabId": "tab-quran" })
                };
                items.push(json!({
                    "id": notification_id(&format!("{kind}_{}", due as i64)),
                    "title": title,
                    "body": body,
                    "channelId": VISIBLE_CHANNEL,
                    "schedule": { "at": iso(due) },
                    "isExactNotification": false,
                    "extra": extra,
                }));
            }
        };
        let qw = get(Some(config), "quranWird").filter(|q| truthy(Some(q))).cloned().unwrap_or(json!({}));
        let mode = qw.get("notificationMode").filter(|m| truthy(Some(m))).map(|m| text_of(Some(m))).unwrap_or_else(|| "both".into());
        let block = |k: &str| qw.get(k).filter(|b| truthy(Some(b))).cloned().unwrap_or(json!({}));
        if mode == "both" || mode == "reading_only" {
            let b = block("reading");
            let off = b.get("afterIshaMinutes").filter(|v| !nullish(Some(v))).cloned().unwrap_or(json!(30));
            reminder("quran_reading", "موعد ورد القراءة", &b, "isha", Some(&off));
        }
        if mode == "both" || mode == "hifz_only" {
            let b = block("hifz");
            let off = b.get("afterFajrMinutes").filter(|v| !nullish(Some(v))).cloned().unwrap_or(json!(30));
            reminder("quran_hifz", "موعد الحفظ والمراجعة", &b, "fajr", Some(&off));
        }
        let lesson = normalize_config(config)["notifications"]["lessons"].clone();
        if lesson["enabled"] == true && video {
            reminder("lesson", "موعد الدرس اليومي", &lesson, "isha", Some(&json!(45)));
        }
    }
    let custom = plan_reminders(
        Platform::Phone,
        n.get("customReminders").unwrap_or(&Value::Null),
        config,
        days,
        app_now + 1000.0,
        app_now + 7.0 * 86_400_000.0,
        video,
        fallback_zone,
    )?;
    for item in custom.as_array().into_iter().flatten() {
        let is_video = item["type"] == "video";
        items.push(json!({
            "id": notification_id(&format!("custom_{}_{}", text_of(item.get("id")), item["time"].as_i64().unwrap_or(0))),
            "title": item["title"],
            "body": if is_video { recommendation.get("title").cloned().unwrap_or(Value::Null) } else { item["body"].clone() },
            "schedule": { "at": iso(item["time"].as_f64().unwrap_or(f64::NAN)) },
            "isExactNotification": false,
            "channelId": VISIBLE_CHANNEL,
            "extra": if is_video {
                json!({ "type": "lesson", "tabId": item["tabId"], "videoId": recommendation.get("videoId") })
            } else {
                json!({ "tabId": item["tabId"] })
            },
        }));
    }
    // `new Map(items.map(i => [i.id, i]))`: first position, last value.
    let mut unique: Vec<Value> = Vec::new();
    for item in items {
        match unique.iter_mut().find(|u| u["id"] == item["id"]) {
            Some(slot) => *slot = item,
            None => unique.push(item),
        }
    }
    let mut out = Value::Array(unique);
    strip_undefined(&mut out);
    Ok(out)
}

/// Object keys whose JavaScript value was `undefined` are absent from what JSON carries; our `null`s for
/// a missing recommendation field mirror them, so drop those inside `extra`.
fn strip_undefined(v: &mut Value) {
    if let Value::Array(items) = v {
        for item in items {
            if let Some(Value::Object(extra)) = item.get_mut("extra") {
                extra.retain(|_, x| !x.is_null());
            }
        }
    }
}
