//! Performance profiles shared by the phone and the desktop: the recommended level from the hardware and live
//! signals, and the selected profile. A port of performance-engine.js (`PROFILES`, `recommend`, `resolve`);
//! detecting the hardware stays with the platform.
use serde_json::{json, Value};

/// `PROFILES[id]`.
pub fn profile(id: &str) -> Value {
    match id {
        "full" => json!({"id": "full", "title": "كامل", "targetFps": 120, "effects": "full", "batchSize": 8, "images": true, "paged": false, "animations": true, "requestAttempts": 3}),
        "balanced" => json!({"id": "balanced", "title": "متوازن", "targetFps": 60, "effects": "balanced", "batchSize": 24, "images": true, "paged": true, "animations": true, "requestAttempts": 2}),
        _ => json!({"id": "eco", "title": "اقتصادي", "targetFps": 60, "effects": "minimal", "batchSize": 12, "images": false, "paged": true, "animations": false, "requestAttempts": 1}),
    }
}

/// `recommend(hardware, signals)`.
pub fn recommend(hw: &Value, signals: &Value) -> &'static str {
    let mem = hw["memoryGB"].as_f64().unwrap_or(0.0);
    let cores = hw["logicalCores"].as_f64().unwrap_or(0.0);
    let low = |v: f64, t: f64| v > 0.0 && v <= t;
    let is = |k: &str, v: Value| signals.get(k) == Some(&v);
    if low(mem, 4.5) || low(cores, 2.0) || is("powerSaver", json!(true)) || is("framePacing", json!("poor")) || is("pressure", json!(2)) {
        return "eco";
    }
    let weak_graphics = matches!(signals["graphics"].as_str(), Some("software" | "unavailable"));
    if mem == 0.0
        || cores == 0.0
        || low(mem, 8.5)
        || low(cores, 4.0)
        || is("lowBattery", json!(true))
        || is("reducedMotion", json!(true))
        || (weak_graphics && (low(mem, 12.0) || low(cores, 6.0)))
        || is("framePacing", json!("mixed"))
        || is("pressure", json!(1))
    {
        return "balanced";
    }
    "full"
}

/// `resolve(config, hardware, signals)`.
pub fn resolve(config: &Value, hw: &Value, signals: &Value) -> Value {
    let selection = match config["performance"]["level"].as_str() {
        Some(l @ ("auto" | "full" | "balanced" | "eco")) => l,
        _ => "auto",
    };
    let recommended = recommend(hw, signals);
    json!({
        "selection": selection,
        "recommended": recommended,
        "hardware": hw,
        "profile": profile(if selection == "auto" { recommended } else { selection }),
    })
}
