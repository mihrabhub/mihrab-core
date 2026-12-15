//! Network policy and usage accounting shared by the phone and the desktop: categories of a URL, whether a
//! category may connect, and the daily/hourly usage record kept for 35 days. A port of resource-engine.js
//! (the desktop adds the recitation and assistant categories; recitation follows the "other" switch).
use crate::config::Platform;
use serde_json::{json, Map, Value};

fn categories(platform: Platform) -> &'static [&'static str] {
    match platform {
        // The phone computes prayer times and the location on the device: no prayer-site or IP-location traffic.
        Platform::Phone => &["youtube", "hadith", "other"],
        Platform::Desktop => &["youtube", "hadith", "prayer", "location", "recitation", "assistant", "other"],
    }
}

/// `policy(config)`.
pub fn policy(platform: Platform, config: &Value) -> Value {
    let n = &config["network"];
    let mut cats = Map::new();
    for k in categories(platform) {
        cats.insert((*k).into(), json!(n["categories"].get(*k) != Some(&json!(false))));
    }
    json!({ "enabled": n.get("enabled") != Some(&json!(false)), "showChart": n.get("showChart") != Some(&json!(false)), "categories": cats })
}

/// `allowed(config, category)`.
pub fn allowed(platform: Platform, config: &Value, category: &str) -> bool {
    let p = policy(platform, config);
    let effective = if platform == Platform::Desktop && category == "recitation" { "other" } else { category };
    p["enabled"] == true && p["categories"].get(effective) != Some(&json!(false))
}

/// `categoryFor(url)`.
pub fn category_for(platform: Platform, url: &str) -> &'static str {
    let Ok(parsed) = url::Url::parse(url) else { return "other" };
    let h = parsed.host_str().unwrap_or_default().to_lowercase();
    let p = parsed.path().to_lowercase();
    let under = |d: &str| h == d || h.ends_with(&format!(".{d}"));
    if ["youtube.com", "youtu.be", "ytimg.com", "googlevideo.com", "youtube-nocookie.com", "ggpht.com"].iter().any(|d| under(d)) {
        return "youtube";
    }
    if under("hadeethenc.com") {
        return "hadith";
    }
    if platform == Platform::Desktop {
        if under("habous.gov.ma") || h == "api.aladhan.com" {
            return "prayer";
        }
        if ["ipwho.is", "ip-api.com", "freeipapi.com", "ipapi.co"].contains(&h.as_str()) {
            return "location";
        }
        let recitation = (h == "github.com" && p.contains("/mihrab-app/releases/download/") && (p.ends_with(".opus") || p.ends_with("fatiha.json")))
            || ((h == "objects.githubusercontent.com" || h == "release-assets.githubusercontent.com") && p.ends_with(".opus"));
        if recitation {
            return "recitation";
        }
        if ["api.openai.com", "openrouter.ai", "generativelanguage.googleapis.com", "api.groq.com", "api.deepseek.com", "api.anthropic.com"].contains(&h.as_str()) {
            return "assistant";
        }
    }
    "other"
}

fn js_bytes(v: &Value) -> f64 {
    let n = match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() { 0.0 } else { t.parse::<f64>().unwrap_or(f64::NAN) }
        }
        Value::Null => 0.0,
        Value::Bool(b) => f64::from(u8::from(*b)),
        _ => f64::NAN,
    };
    if n.is_nan() || n == 0.0 { 0.0 } else { n.max(0.0) }
}

/// `record(category, bytes, unknown)` on the usage document at `now` (ISO, UTC).
pub fn record(usage: &mut Value, category: &str, bytes: &Value, unknown: bool, now_iso: &str, now_ms: i64) {
    let amount = js_bytes(bytes);
    let add = |table: &mut Value, key: &str| {
        let row = table.as_object_mut().unwrap().entry(key.to_string()).or_insert_with(|| json!({}));
        let prev = row.get(category).and_then(Value::as_f64).unwrap_or(0.0);
        row[category] = crate::config::int_value(prev + amount);
    };
    for k in ["days", "hours"] {
        if !usage[k].is_object() {
            usage[k] = json!({});
        }
    }
    add(&mut usage["days"], &now_iso[..10]);
    add(&mut usage["hours"], &now_iso[..13]);
    if unknown {
        usage["unknownResponses"] = json!(usage["unknownResponses"].as_i64().unwrap_or(0) + 1);
    }
    let cutoff = chrono::DateTime::from_timestamp_millis(now_ms - 35 * 86_400_000).map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default();
    usage["days"].as_object_mut().unwrap().retain(|k, _| k.as_str() >= cutoff.as_str());
    usage["hours"].as_object_mut().unwrap().retain(|k, _| k.get(..10).unwrap_or(k) >= cutoff.as_str());
}
