//! Validated JSON API shared by Tauri and Android JNI. No network access.
use crate::{
    quran::{self, Edition, WirdUnit},
    tajweed,
};
use serde_json::{json, Value};
fn number(v: &Value, key: &str) -> Result<u32, String> {
    v[key]
        .as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .ok_or_else(|| format!("Invalid unsigned integer: {key}"))
}
fn short(v: &Value, key: &str) -> Result<u16, String> {
    u16::try_from(number(v, key)?).map_err(|_| format!("Invalid verse reference: {key}"))
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    v[key]
        .as_str()
        .ok_or_else(|| format!("Missing string: {key}"))
}
fn edition(v: &Value) -> Result<Edition, String> {
    Edition::parse(v["edition"].as_str().unwrap_or("hafs"))
        .ok_or_else(|| "Unsupported Quran edition".into())
}
fn platform(v: &Value) -> Result<crate::config::Platform, String> {
    crate::config::Platform::parse(text(v, "platform")?).ok_or_else(|| "Unsupported platform".into())
}
static HADITHS: std::sync::Mutex<Option<crate::hadith::Hadiths>> = std::sync::Mutex::new(None);
// Geography: the platform hands over countries.json once, then each country's cities when first needed.
static GEOGRAPHY: std::sync::Mutex<Option<crate::geography::Geography>> = std::sync::Mutex::new(None);

fn geo_action(action: &str, v: &Value) -> Result<Value, String> {
    let mut guard = GEOGRAPHY.lock().map_err(|_| "geography lock poisoned")?;
    if action == "geo_init" {
        *guard = Some(crate::geography::Geography::new(&v["countries"], Default::default())?);
        return Ok(json!({"countries": guard.as_ref().map(|g| g.countries().len())}));
    }
    let geo = guard.as_mut().ok_or("Geography is not loaded")?;
    let code = || v["code"].as_str().unwrap_or_default().trim().to_uppercase();
    let now = v["nowMs"].as_f64().ok_or("Missing nowMs");
    let zone = v["deviceZone"].as_str().unwrap_or("UTC");
    match action {
        "geo_add_cities" => Ok(json!(geo.add_cities(&code(), &v["cities"]))),
        "geo_has_cities" => Ok(json!(geo.has_cities(&code()))),
        "geo_countries" => Ok(json!(geo.countries())),
        "geo_country" => Ok(geo.country(v.get("value")).cloned().unwrap_or(Value::Null)),
        "geo_cities" => geo.cities(v.get("code")).map(|c| json!(c)),
        "geo_normalize" => geo.normalize_location(&v["location"], zone, now?),
        "prayer_day" => crate::prayer_day::prayer_day(geo, &v["config"], now?, zone),
        _ => Err("Unsupported native-core action".into()),
    }
}

/// Changed library: the platform persists `write` as the new `hadith-cache`.
fn with_write(value: Value, changed: bool, db: &Value) -> Value {
    json!({"value": value, "write": if changed { db.clone() } else { Value::Null }})
}

fn hadith_action(action: &str, v: &Value) -> Result<Value, String> {
    use crate::hadith::Hadiths;
    let key = v["key"].as_str();
    let mut guard = HADITHS.lock().map_err(|e| e.to_string())?;
    if action == "hadith_open" {
        let seeds = v["seeds"].as_array().ok_or("Missing seeds")?;
        let (lib, changed) = Hadiths::open(
            v.get("stored").filter(|s| !s.is_null()),
            seeds,
            v.get("sharh").filter(|s| !s.is_null()),
            text(v, "now")?,
        );
        let out = with_write(lib.state(), changed, &lib.db);
        *guard = Some(lib);
        return Ok(out);
    }
    match action {
        "hadith_search_url" => return Hadiths::search_url(text(v, "query")?).map(Value::String),
        "hadith_search_ids" => {
            return Hadiths::search_ids(&v["response"]).map(|(ids, url)| json!({"ids": ids, "url": url}))
        }
        "hadith_from_api" => return Ok(Hadiths::from_hadeethenc(&v["row"]).unwrap_or(Value::Null)),
        "hadith_dev_long" => {
            crate::hadith::set_dev_long(v["enabled"].as_bool().unwrap_or(false));
            return Ok(Value::Null);
        }
        _ => {}
    }
    let lib = guard.as_mut().ok_or("Hadith library is not open")?;
    match action {
        "hadith_state" => Ok(lib.state()),
        "hadith_near_length" => Ok(lib.near_length(v["words"].as_u64().unwrap_or(200) as usize)),
        "hadith_library" => Ok(lib.library(&v["query"], &v["offset"], &v["limit"])),
        "hadith_details" => lib.export_hadith(key),
        "hadith_markdown" => lib.markdown(key, v["includeSharh"].as_bool().unwrap_or(true)).map(Value::String),
        "hadith_source_url" => lib.source_url(key).map(Value::String),
        "hadith_select" => lib.select(key.ok_or("Missing key")?).map(|c| with_write(c.value, c.changed, &lib.db)),
        "hadith_for_prayer" => {
            let mut draw = || v["random"].as_f64().unwrap_or_else(|| {
                use std::time::{SystemTime, UNIX_EPOCH};
                let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
                f64::from(n % 1_000_000) / 1_000_000.0
            });
            let c = lib.for_prayer(v["prayerKey"].as_str().unwrap_or("general"), v["forceRotate"].as_bool().unwrap_or(false), &mut draw);
            Ok(with_write(c.value, c.changed, &lib.db))
        }
        "hadith_apply_search" => {
            let ids = v["ids"].as_array().cloned().unwrap_or_default();
            lib.apply_search(text(v, "query")?, &ids, &v["details"], text(v, "now")?).map(|c| with_write(c.value, c.changed, &lib.db))
        }
        "hadith_enrich_url" => lib.enrich_url(key.ok_or("Missing key")?).map(Value::String),
        "hadith_apply_enrich" => lib
            .apply_enrich(key.ok_or("Missing key")?, v.get("payload").filter(|p| !p.is_null()))
            .map(|c| with_write(c.value, c.changed, &lib.db)),
        _ => Err("Unsupported native-core action".into()),
    }
}

static ADHKAR: std::sync::Mutex<Option<crate::adhkar::Adhkar>> = std::sync::Mutex::new(None);

fn adhkar_action(action: &str, v: &Value) -> Result<Value, String> {
    let mut guard = ADHKAR.lock().map_err(|e| e.to_string())?;
    if action == "adhkar_load" {
        *guard = Some(crate::adhkar::Adhkar::load(&v["data"])?);
        return Ok(Value::Null);
    }
    let a = guard.as_ref().ok_or("Adhkar are not loaded")?;
    match action {
        "adhkar_groups" => Ok(a.groups()),
        "adhkar_chapter" => a.chapter(v["id"].as_u64().ok_or("Missing id")? as usize),
        "adhkar_search" => Ok(a.search(text(v, "query")?, v["limit"].as_u64().unwrap_or(50) as usize)),
        _ => Err("Unsupported native-core action".into()),
    }
}

static WIRD_DATA: std::sync::Mutex<Option<crate::wird::Datasets>> = std::sync::Mutex::new(None);

/// Wird operations: `wird_load` once per riwaya with its metadata file, then each call carries the stored
/// settings (`saved`), `now` (ms) and the fallback time zone; changed settings come back as `write`.
fn wird_action(action: &str, v: &Value) -> Result<Value, String> {
    use crate::wird;
    let mut guard = WIRD_DATA.lock().map_err(|e| e.to_string())?;
    if action == "wird_load" {
        let data = guard.get_or_insert_with(wird::Datasets::default);
        data.insert(text(v, "riwaya")?, v.get("data").cloned().ok_or("Missing data")?)?;
        return Ok(json!(true));
    }
    let data = guard.as_ref().ok_or("Quran metadata is not loaded")?;
    let mut s = wird::Session {
        platform: platform(v)?,
        saved: v.get("saved").filter(|s| !s.is_null()).cloned(),
        now_ms: v["now"].as_i64().ok_or("Missing now")?,
        fallback_zone: v["fallbackZone"].as_str().unwrap_or("Etc/UTC").to_string(),
        data,
        saves: 0,
    };
    let mut seed = (s.now_ms as u64) ^ 0x9e37_79b9_7f4a_7c15;
    let mut step = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let mut number = || (step() >> 11) as f64 / (1u64 << 53) as f64;
    let mut seed2 = (v["now"].as_i64().unwrap_or(0) as u64).rotate_left(17) ^ 0xa076_1d64_78bd_642f;
    let mut bytes = move || {
        let mut out = [0u8; 16];
        for b in out.iter_mut() {
            seed2 ^= seed2 << 13;
            seed2 ^= seed2 >> 7;
            seed2 ^= seed2 << 17;
            *b = (seed2 >> 56) as u8;
        }
        out
    };
    let mut rnd = wird::Random { number: &mut number, bytes: &mut bytes };
    let pd = v.get("prayerData").filter(|p| !p.is_null());
    let value = match action {
        "wird_status" => wird::full_status(pd, &mut s, &mut rnd)?,
        "wird_advance" => wird::advance(text(v, "kind")?, v.get("expected").filter(|e| !e.is_null()), &mut s, &mut rnd)?,
        "wird_roll" => wird::roll_random(&mut s, &mut rnd)?,
        "wird_set_position" => Value::String(wird::set_position(text(v, "kind")?, &v["requested"], &mut s, &mut rnd)?),
        "wird_save_bookmark" => {
            wird::save_bookmark(text(v, "kind")?, v.get("bookmark"), v["migrate"].as_bool().unwrap_or(false), &mut s)?;
            Value::Null
        }
        "wird_convert" => wird::convert_settings(&v["previous"], &v["next"], &mut s, &mut rnd)?,
        "wird_validate" => wird::validate_settings(&v["raw"], data)?,
        "wird_schedules" => wird::notification_schedules(pd, &s)?,
        _ => return Err("Unsupported native-core action".into()),
    };
    Ok(json!({"value": value, "write": if s.saves > 0 { s.saved.clone() } else { None }}))
}

pub fn dispatch(v: &Value) -> Result<Value, String> {
    match text(v, "action")? {
        "core_info" => Ok(
            json!({"version":1,"native":true,"networkAccess":false,"editions":["hafs","warsh"],"positionalTajweed":["hafs"],"actions":["prayer_times","dsl_compile","normalize","quran_bounds","quran_reference","tajweed_rule","tajweed_at"]}),
        ),
        "prayer_times" => crate::solar::calculate_app_day(v.get("request").unwrap_or(v)),
        "dsl_compile" => crate::dsl::compile_json(v.get("request").unwrap_or(v)),
        "normalize" => Ok(json!({"text":crate::search::normalize_search(text(v,"text")?)})),
        "quran_bounds" => {
            let e = edition(v)?;
            let unit = WirdUnit::parse(text(v, "unit")?).ok_or("Unknown Quran unit")?;
            let start = number(v, "start")?;
            let end = number(v, "end")?;
            let (a, b) = quran::wird_bounds(e, unit, start, end).ok_or("Invalid Wird bounds")?;
            Ok(
                json!({"first":a,"last":b,"indexing":"zero_based_inclusive","units":quran::intersecting_units(e,unit,a,b).iter().map(|u|json!({"absolute":u.absolute,"relative":u.relative,"first":u.first,"last":u.last,"partial":u.partial})).collect::<Vec<_>>()}),
            )
        }
        "quran_reference" => {
            let e = edition(v)?;
            let r = if v.get("index").is_some() {
                quran::reference(e, number(v, "index")?)
            } else {
                quran::verse_index(e, short(v, "surah")?, short(v, "ayah")?)
                    .and_then(|i| quran::reference(e, i))
            }
            .ok_or("Invalid ayah reference")?;
            Ok(json!({"surah":r.surah,"ayah":r.ayah,"index":r.index}))
        }
        "tajweed_rule" => {
            let r = tajweed::lookup_rule(text(v, "query")?).ok_or("Unknown tajweed rule")?;
            Ok(
                json!({"id":r.id,"family":r.family,"names":{"ar":r.name_ar,"en":r.name_en},"definitions":{"ar":r.definition_ar,"en":r.definition_en},"letters":r.letters,"length":r.harakat}),
            )
        }
        "tajweed_at" => {
            let surah = short(v, "surah")?;
            let ayah = short(v, "ayah")?;
            let rules = tajweed::ayah_rules(edition(v)?, surah, ayah, text(v, "text")?)
                .map_err(|e| format!("{e:?}"))?;
            Ok(
                json!({"surah":surah,"ayah":ayah,"rules":rules.into_iter().map(|r|json!({"id":r.id,"word":r.word,"letters":r.letters,"startUtf16":r.start_utf16,"endUtf16":r.end_utf16})).collect::<Vec<_>>()}),
            )
        }
        // Settings engine: the platform reads/writes the file, the core decides its content.
        "method_catalog" => Ok(crate::method_catalog::method_catalog(&v["location"], &v["config"])),
        "method_label" => Ok(Value::String(crate::method_catalog::method_label(&v["location"], &v["config"]))),
        "config_defaults" => Ok(crate::config::default_config(platform(v)?)),
        "config_get" => {
            let loaded = crate::config::get_config(platform(v)?, v.get("saved").filter(|s| !s.is_null()));
            Ok(json!({"config": loaded.config, "write": loaded.write}))
        }
        "config_save" => crate::config::save_config(
            platform(v)?,
            v.get("saved").filter(|s| !s.is_null()),
            v.get("patch").ok_or("Missing patch")?,
            v["fromSync"].as_bool().unwrap_or(false),
            v.get("previousSettings").filter(|s| !s.is_null()),
            v["now"].as_i64().ok_or("Missing now")?,
        )
        .map(|config| json!({"config": config})),
        // Hadith library: opened once with the bundled seeds and sharh; held in memory by the core.
        a if a.starts_with("geo_") || a == "prayer_day" => geo_action(a, v),
        a if a.starts_with("hadith_") => hadith_action(a, v),
        a if a.starts_with("wird_") => wird_action(a, v),
        a if a.starts_with("adhkar_") => adhkar_action(a, v),
        a if a.starts_with("library_") => crate::library::action(a, v),
        a if a.starts_with("dev_auth_") => crate::dev_auth::action(a, v),
        // Notification planning: the list to hand to the system (texts in Arabic; the UI localises them).
        "notify_plan" => crate::notify::plan_alarms(
            &v["today"],
            &v["config"],
            &v["recommendation"],
            &v["days"],
            v["appNow"].as_f64().ok_or("Missing appNow")?,
            v["now"].as_f64().ok_or("Missing now")?,
            v["exact"].as_bool().unwrap_or(true),
            v["fallbackZone"].as_str().unwrap_or("Etc/UTC"),
        ),
        "notify_validate_reminders" => crate::notify::validate_reminders(&v["rows"]).map(|_| Value::Null),
        "notify_unique_reminders" => Ok(crate::notify::unique_reminders(&v["rows"])),
        "notify_plan_reminders" => crate::notify::plan_reminders(
            platform(v)?,
            &v["rows"],
            &v["config"],
            &v["days"],
            v["from"].as_f64().ok_or("Missing from")?,
            v["until"].as_f64().ok_or("Missing until")?,
            v["hasVideo"].as_bool().unwrap_or(false),
            v["fallbackZone"].as_str().unwrap_or("Etc/UTC"),
        ),
        "notify_policy" => {
            let id = text(v, "id")?;
            let friday = v["friday"].as_bool().unwrap_or(false);
            let (enabled, minutes) = crate::notify::pre_prayer(&v["config"], id, friday);
            Ok(json!({"allowed": crate::notify::prayer_allowed(&v["config"], id, friday), "pre": {"enabled": enabled, "minutes": minutes}}))
        }
        _ => Err("Unsupported native-core action".into()),
    }
}
