//! Golden parity with the JavaScript phone sync client (tools/gen-sync-phone-golden.cjs). The host replays the
//! recorded desktop replies and checks that every request (route, token and exact JSON body) is the one the
//! JavaScript client sent; results, errors, events, the persisted state and the settings must match too.
use mihrab_core::config::{self, Platform};
use mihrab_core::sync_phone::{Host, PhoneSync, SyncError, Tick};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;

struct Replay {
    transcript: Vec<Value>,
    next: usize,
    mismatches: Vec<String>,
    persisted: Option<String>,
    fail_persist: usize,
    saved: Option<Value>,
    now: f64,
    byte_seed: u64,
    events: Vec<Value>,
}

impl Host for Replay {
    fn exchange(&mut self, host: &Value, pin: &Value, token: Option<&Value>, route: &str, body: &str) -> Result<(u16, String), String> {
        let Some(t) = self.transcript.get(self.next).cloned() else {
            self.mismatches.push(format!("extra request {route} {body}"));
            return Err("no recorded reply".into());
        };
        self.next += 1;
        let sent = json!({"host": host, "pin": pin, "token": token, "route": route, "body": body});
        let want = json!({"host": t["host"], "pin": t["pin"], "token": t["token"], "route": t["route"], "body": t["body"]});
        if sent != want {
            self.mismatches.push(format!("request #{}\n    js   {}\n    rust {}", self.next, want, sent));
        }
        if t["status"] == 0 && t["reply"] == "" {
            return Err("ECONNREFUSED".into());
        }
        Ok((t["status"].as_u64().unwrap() as u16, t["reply"].as_str().unwrap().to_string()))
    }
    fn save_state(&mut self, state: &str) -> Result<(), String> {
        if self.fail_persist > 0 {
            self.fail_persist -= 1;
            return Err("disk full".into());
        }
        self.persisted = Some(state.to_string());
        Ok(())
    }
    fn device_name(&mut self) -> Option<String> {
        Some("Infinix\u{7}  X6833B ".into())
    }
    fn permission_states(&mut self) -> (bool, bool) {
        (true, false)
    }
    fn prayer_location(&mut self) -> Value {
        json!({"city": "الرباط", "country": "المغرب", "countryCode": "MA", "lat": 34.0209, "lng": -6.8416, "timeZone": "Africa/Casablanca"})
    }
    fn config_for_sync(&mut self) -> Value {
        let mut c = config::get_config(Platform::Phone, self.saved.as_ref()).config;
        let shared = c.get("sharedSettings").cloned().unwrap_or(json!({"language": "ar", "theme": "emerald-sanctuary", "mode": "dark"}));
        c["sharedSettings"] = shared;
        c
    }
    fn save_settings(&mut self, patch: &Value) -> Result<(), String> {
        self.saved = Some(config::save_config(Platform::Phone, self.saved.as_ref(), patch, true, None, self.now as i64)?);
        Ok(())
    }
    fn now_ms(&mut self) -> f64 {
        self.now
    }
    fn random_bytes(&mut self) -> [u8; 24] {
        let mut out = [0u8; 24];
        for b in out.iter_mut() {
            self.byte_seed = (self.byte_seed * 69069 + 1) % 4_294_967_296;
            *b = (self.byte_seed >> 24) as u8;
        }
        out
    }
    fn emit(&mut self, event: &str, payload: Value) {
        self.events.push(json!({"name": event, "payload": payload}));
    }
}

fn sha(v: &Value) -> String {
    Sha256::digest(serde_json::to_string(v).unwrap().as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

fn err(e: SyncError) -> Value {
    json!({"error": e.to_json()})
}

#[test]
fn phone_sync_client_matches_javascript() {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/sync-phone-golden.json");
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap();
    let mut failures = Vec::new();
    for sc in golden["scenarios"].as_array().unwrap() {
        let name = sc["name"].as_str().unwrap();
        let mut host = Replay {
            transcript: sc["transcript"].as_array().unwrap().clone(),
            next: 0,
            mismatches: Vec::new(),
            persisted: sc["input"]["state"].as_str().map(String::from),
            fail_persist: 0,
            saved: sc["input"].get("saved").filter(|s| !s.is_null()).cloned(),
            now: 1_796_040_000_000.0,
            byte_seed: 5,
            events: Vec::new(),
        };
        let stored = host.persisted.clone();
        let mut sync = PhoneSync::load(&mut host, stored.as_deref(), false).unwrap();
        let mut results = Vec::new();
        for step in sc["input"]["steps"].as_array().unwrap() {
            if let Some(a) = step["advance"].as_f64() {
                host.now += a;
            }
            if let Some(f) = step["failPersist"].as_u64() {
                host.fail_persist = f as usize;
            }
            let args = step.get("args").and_then(Value::as_array).cloned().unwrap_or_default();
            let mut follow = Vec::new();
            let r: Value = match step["op"].as_str().unwrap() {
                "status" => json!({"output": sync.status()}),
                "cancel" => json!({"output": sync.cancel()}),
                "pair" => sync.pair(&mut host, args[0].as_str().unwrap(), &args[1], &args[2]).map(|v| json!({"output": v})).unwrap_or_else(err),
                "finish" => match sync.finish(&mut host) {
                    Ok((v, f)) => {
                        follow = f;
                        json!({"output": v})
                    }
                    Err(e) => err(e),
                },
                "setAutoSync" => match sync.set_auto_sync(&mut host, &args[0]) {
                    Ok((v, f)) => {
                        follow = f;
                        json!({"output": v})
                    }
                    Err(e) => err(e),
                },
                "configure" => sync.configure(&mut host, args[0].as_str().unwrap(), &args[1], &args[2]).map(|v| json!({"output": v})).unwrap_or_else(err),
                "dropLocation" => sync.drop_location(&mut host, args[0].as_str().unwrap()).map(|v| json!({"output": v})).unwrap_or_else(err),
                "unlink" => sync.unlink(&mut host, args[0].as_str().unwrap()).map(|v| json!({"output": v})).unwrap_or_else(err),
                "tick" => {
                    let o = args.first().cloned().unwrap_or(json!({}));
                    let t = Tick {
                        automatic: o["automatic"].as_bool().unwrap_or(false),
                        status_only: o["statusOnly"].as_bool().unwrap_or(false),
                        desktop_id: o["desktopId"].as_str().map(String::from),
                        resolution: o.get("resolution").cloned(),
                    };
                    sync.tick(&mut host, t).map(|v| json!({"output": v})).unwrap_or_else(err)
                }
                other => panic!("unknown op {other}"),
            };
            for t in follow {
                let _ = sync.tick(&mut host, t);
            }
            results.push(r);
        }
        let check = |what: &str, a: String, b: String, failures: &mut Vec<String>| {
            if a != b {
                failures.push(format!("{name}: {what}\n    js   {}\n    rust {}", b.chars().take(400).collect::<String>(), a.chars().take(400).collect::<String>()));
            }
        };
        for (k, (a, b)) in results.iter().zip(sc["results"].as_array().unwrap()).enumerate() {
            check(&format!("step {k}"), a.to_string(), b.to_string(), &mut failures);
        }
        check("events", json!(host.events).to_string(), sc["events"].to_string(), &mut failures);
        check("final state", host.persisted.clone().unwrap_or_default(), sc["finalState"].as_str().unwrap_or_default().to_string(), &mut failures);
        check("final status", sync.status().to_string(), sc["finalStatus"].to_string(), &mut failures);
        check("settings", sha(host.saved.as_ref().unwrap_or(&Value::Null)), sc["savedHash"].as_str().unwrap().to_string(), &mut failures);
        if host.next != host.transcript.len() {
            failures.push(format!("{name}: sent {} of {} recorded requests", host.next, host.transcript.len()));
        }
        for m in host.mismatches {
            failures.push(format!("{name}: {m}"));
        }
    }
    assert!(failures.is_empty(), "{} differences:\n{}", failures.len(), failures.join("\n"));
}
