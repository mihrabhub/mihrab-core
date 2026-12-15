//! The phone side of local sync: pairing with a desktop by its QR invitation, the link list, configuring and
//! unlinking, and the exchange round (outbox, applying the desktop's changes, conflicts, revocation,
//! protocol mismatch). A faithful port of mihrab-phone/src/platform/local-sync-phone.js, checked against
//! tests/golden/sync-phone-golden.json: the client must send byte-identical requests and reach the same
//! results, events and persisted state.
//!
//! I/O stays with the platform through [`Host`]: the TLS exchange with the pinned desktop, the encrypted state
//! store, the settings, device facts, time and randomness. Calls are sequential (the platform serialises them).
use crate::sync_contract::{self as contract, location_allowed};
use serde_json::{json, Map, Value};

pub const LINK_VERSION: u64 = 1;
pub const PROTOCOL_VERSION: u64 = 5;
const INVALID: &str = "بيانات المزامنة غير صالحة.";

/// What the platform provides.
pub trait Host {
    /// One request to the desktop: `(status, body)`, or the transport's error text.
    fn exchange(&mut self, host: &Value, pin: &Value, token: Option<&Value>, route: &str, body: &str) -> Result<(u16, String), String>;
    fn save_state(&mut self, state: &str) -> Result<(), String>;
    /// Raw device name or model (cleaned here).
    fn device_name(&mut self) -> Option<String>;
    /// `(location, preciseLocation)` permission states.
    fn permission_states(&mut self) -> (bool, bool);
    /// The prayer engine's current location.
    fn prayer_location(&mut self) -> Value;
    /// Settings as seen by sync (`{...config, sharedSettings}`).
    fn config_for_sync(&mut self) -> Value;
    /// `saveSettings(patch, true)`.
    fn save_settings(&mut self, patch: &Value) -> Result<(), String>;
    fn now_ms(&mut self) -> f64;
    /// 24 random bytes.
    fn random_bytes(&mut self) -> [u8; 24];
    fn emit(&mut self, event: &str, payload: Value);
}

/// A client error as the UI sees it.
#[derive(Debug, Clone, PartialEq)]
pub struct SyncError {
    pub message: String,
    pub status: Option<u16>,
    pub code: Option<String>,
    pub retryable: Option<bool>,
}

impl SyncError {
    fn msg(m: impl Into<String>) -> Self {
        Self { message: m.into(), status: None, code: None, retryable: None }
    }
    pub fn to_json(&self) -> Value {
        json!({ "message": self.message, "status": self.status, "code": self.code, "retryable": self.retryable })
    }
}

fn protocol_mismatch() -> SyncError {
    SyncError {
        message: "أُوقفت المزامنة بسبب عدم توافق إصدار البروتوكول. حدّث محراب على الهاتف والحاسوب ثم أعد المحاولة.".into(),
        status: Some(409),
        code: Some("protocol_version".into()),
        retryable: None,
    }
}

/// Contract errors carry codes in Rust; the phone shows the JavaScript contract's message.
fn contract_error(e: String) -> SyncError {
    SyncError::msg(match e.as_str() {
        "invalid_sync_data" | "invalid_groups" => INVALID.to_string(),
        _ => e,
    })
}

fn same(a: &Value, b: &Value) -> bool {
    serde_json::to_string(a).ok() == serde_json::to_string(b).ok()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn id_ok(v: Option<&Value>, min: usize, max: usize) -> bool {
    let s = match v {
        Some(Value::String(s)) => s.as_str(),
        _ => "",
    };
    contract::id(s, min, max)
}

fn validate_link(link: &Value) -> Result<(), SyncError> {
    contract::validate_link(link).map_err(contract_error)
}

/// `cleanDeviceName(value)`.
fn clean_name(v: Option<&Value>) -> Option<String> {
    v.and_then(|v| contract::clean_name(v))
}

/// `Contract.patch(group, value)`: sanitised, with `cycleId: null` first in the wird blocks.
fn js_patch(group: &str, value: &Value) -> Result<Value, SyncError> {
    let safe = contract::sanitize(group, value).map_err(contract_error)?;
    Ok(match group {
        "settings" => json!({ "sharedSettings": safe }),
        "channels" => json!({ "youtube": { "channels": safe } }),
        "reminders" => json!({ "notifications": { "customReminders": safe } }),
        "wird" => {
            let mut out = safe.as_object().cloned().unwrap_or_default();
            for k in ["reading", "hifz"] {
                let mut block = Map::new();
                block.insert("cycleId".into(), Value::Null);
                if let Some(Value::Object(b)) = safe.get(k) {
                    for (kk, vv) in b {
                        block.insert(kk.clone(), vv.clone());
                    }
                }
                out.insert(k.into(), Value::Object(block));
            }
            json!({ "quranWird": out })
        }
        _ => return Err(SyncError::msg("تُحل أسماء المدن محلياً على الحاسوب.")),
    })
}

/// `Contract.phoneLocation(config, gpsAuthorized, preciseAuthorized)`.
pub fn phone_location(config: &Value, gps: bool, precise: bool) -> Result<Value, SyncError> {
    let loc = &config["location"];
    let source = loc["source"].as_str();
    if !loc.is_object() || (source != Some("manual") && !(source == Some("device") && gps)) {
        return Ok(Value::Null);
    }
    let trimmed = |k: &str| loc[k].as_str().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    let finite = |k: &str| loc[k].as_f64().filter(|f| f.is_finite());
    if source == Some("device") && precise && finite("lat").is_some() && finite("lng").is_some() {
        let mut v = Map::new();
        v.insert("city".into(), json!(trimmed("city").unwrap_or_else(|| "موقعي الحالي".into())));
        let country = trimmed("country").or_else(|| loc["countryCode"].as_str().filter(|s| !s.is_empty()).map(String::from)).unwrap_or_else(|| "Unknown".into());
        v.insert("country".into(), json!(country));
        v.insert("lat".into(), loc["lat"].clone());
        v.insert("lng".into(), loc["lng"].clone());
        v.insert("precise".into(), json!(true));
        if let Some(cc) = loc["countryCode"].as_str().filter(|c| c.len() == 2 && c.bytes().all(|b| b.is_ascii_uppercase())) {
            v.insert("countryCode".into(), json!(cc));
        }
        if let Some(tz) = loc["timeZone"].as_str().filter(|t| !t.is_empty()) {
            v.insert("timeZone".into(), json!(tz));
        }
        if let Some(a) = finite("accuracy") {
            v.insert("accuracy".into(), loc["accuracy"].clone());
            let _ = a;
        }
        return contract::sanitize("location", &Value::Object(v)).map_err(contract_error);
    }
    match (trimmed("country"), trimmed("city")) {
        (Some(_), Some(_)) if loc["city"].as_str() != Some("موقعي الحالي") => {
            contract::sanitize("location", &json!({ "city": loc["city"], "country": loc["country"] })).map_err(contract_error)
        }
        _ => Ok(Value::Null),
    }
}

/// Tick options (`tick({automatic, statusOnly, desktopId, resolution})`).
#[derive(Default, Clone)]
pub struct Tick {
    pub automatic: bool,
    pub status_only: bool,
    pub desktop_id: Option<String>,
    pub resolution: Option<Value>,
}

/// Follow-up ticks the JavaScript client starts in the background after a step; the platform runs them next.
pub type FollowUps = Vec<Tick>;

#[derive(Clone)]
pub struct PhoneSync {
    pub state: Value,
    candidate: Option<Value>,
    incompatible: Vec<String>,
    recovered: bool,
    device_name: Option<Option<String>>,
    /// Developer-mode runtime protocol version override (defaults to `PROTOCOL_VERSION`).
    pub protocol_override: Option<u64>,
}

impl PhoneSync {
    pub fn effective_protocol(&self) -> u64 {
        self.protocol_override.unwrap_or(PROTOCOL_VERSION)
    }

    /// `load()`: the stored state (JSON text) or a fresh phone id; always persisted once.
    pub fn load(host: &mut dyn Host, stored: Option<&str>, recovered: bool) -> Result<Self, SyncError> {
        let state = match stored {
            Some(s) => serde_json::from_str(s).map_err(|e| SyncError::msg(e.to_string()))?,
            None => json!({ "phoneId": hex(&host.random_bytes()), "links": [] }),
        };
        let me = Self {
            state,
            candidate: None,
            incompatible: Vec::new(),
            recovered,
            device_name: None,
            protocol_override: None,
        };
        me.persist(host)?;
        Ok(me)
    }

    fn persist(&self, host: &mut dyn Host) -> Result<(), SyncError> {
        host.save_state(&serde_json::to_string(&self.state).unwrap()).map_err(SyncError::msg)
    }

    fn links(&self) -> &Vec<Value> {
        self.state["links"].as_array().expect("links")
    }

    fn links_mut(&mut self) -> &mut Vec<Value> {
        self.state["links"].as_array_mut().expect("links")
    }

    fn peer_index(&self, desktop_id: &str) -> Option<usize> {
        self.links().iter().position(|p| p["link"]["desktopId"].as_str() == Some(desktop_id))
    }

    /// `status()`.
    pub fn status(&self) -> Value {
        let links: Vec<Value> = self
            .links()
            .iter()
            .map(|p| {
                let mut out = Map::new();
                out.insert("host".into(), p["host"].clone());
                out.insert("desktopName".into(), p.get("desktopName").filter(|n| n.as_str().is_some_and(|s| !s.is_empty())).cloned().unwrap_or(Value::Null));
                let mut link = p["link"].as_object().cloned().unwrap_or_default();
                link.shift_remove("token");
                out.insert("link".into(), Value::Object(link));
                for k in ["last", "conflicts", "details"] {
                    if let Some(v) = p.get(k) {
                        out.insert(k.into(), v.clone());
                    }
                }
                let did = p["link"]["desktopId"].as_str().unwrap_or_default().to_string();
                out.insert("protocolMismatch".into(), json!(self.incompatible.contains(&did)));
                Value::Object(out)
            })
            .collect();
        let mut out = Map::new();
        out.insert("recoveredStore".into(), json!(self.recovered));
        out.insert("autoSync".into(), json!(self.state.get("autoSync") != Some(&json!(false))));
        out.insert("links".into(), Value::Array(links));
        if let Some(code) = self.candidate.as_ref().and_then(|c| c.get("code")) {
            out.insert("candidate".into(), code.clone());
        }
        out.insert(
            "candidateName".into(),
            self.candidate.as_ref().and_then(|c| c.get("desktopName")).filter(|n| n.as_str().is_some_and(|s| !s.is_empty())).cloned().unwrap_or(Value::Null),
        );
        Value::Object(out)
    }

    fn request(&mut self, host: &mut dyn Host, peer: &Value, route: &str, body: Value) -> Result<Value, SyncError> {
        if self.device_name.is_none() {
            let raw = host.device_name();
            self.device_name = Some(raw.as_ref().and_then(|n| clean_name(Some(&Value::String(n.clone())))));
        }
        let mut b = body.as_object().cloned().unwrap_or_default();
        if let Some(Some(name)) = &self.device_name {
            b.insert("deviceName".into(), json!(name));
        }
        let proto = self.effective_protocol();
        b.insert("version".into(), json!(LINK_VERSION));
        b.insert("protocolVersion".into(), json!(proto));
        let text = serde_json::to_string(&Value::Object(b)).unwrap();
        let token = peer.get("link").and_then(|l| l.get("token"));
        let (status, reply_text) = host.exchange(&peer["host"], &peer["pin"], token, route, &text).map_err(SyncError::msg)?;
        let reply: Option<Value> = serde_json::from_str(&reply_text).ok();
        let error = reply.as_ref().and_then(|r| r.get("error"));
        let version_ok = reply.as_ref().and_then(|r| r.get("protocolVersion")).and_then(Value::as_u64) == Some(proto);
        if error.and_then(Value::as_str) == Some("protocol_version") || ((route == "/exchange" || (route == "/status" && status == 200)) && !version_ok) {
            return Err(protocol_mismatch());
        }
        if status != 200 {
            return Err(SyncError {
                message: if status == 403 { "انتهى الرمز أو أُلغي الربط." } else { "رفض الحاسوب طلب المزامنة." }.into(),
                status: Some(status),
                code: error.and_then(Value::as_str).map(String::from),
                retryable: None,
            });
        }
        Ok(reply.unwrap_or(Value::Null))
    }

    /// `pair(raw, direction, groups)`: the desktop's QR invitation; returns the status with a pairing code.
    pub fn pair(&mut self, host: &mut dyn Host, raw: &str, direction: &Value, groups: &Value) -> Result<Value, SyncError> {
        let now = host.now_ms();
        if self.candidate.as_ref().and_then(|c| c["until"].as_f64()).is_some_and(|u| u > now) {
            return Err(SyncError::msg("أكمل طلب الربط الحالي أو ألغِه."));
        }
        let offer: Value = serde_json::from_str(raw).map_err(|_| SyncError::msg("هذا الرمز ليس دعوة ربط من محراب."))?;
        let pin_ok = offer["pin"].as_str().is_some_and(|p| p.len() == 64 && p.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        let inv_ok = offer["invitation"].as_str().is_some_and(|s| s.len() == 43 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
        if offer["version"].as_u64() != Some(LINK_VERSION) || offer["port"].as_u64() != Some(17777) || !id_ok(offer.get("desktopId"), 22, 64) || !pin_ok || !inv_ok {
            return Err(SyncError::msg("هذا الرمز ليس دعوة ربط من محراب."));
        }
        let phone_id = self.state["phoneId"].clone();
        validate_link(&json!({ "phoneId": phone_id, "desktopId": offer["desktopId"], "direction": direction, "groups": groups }))?;
        if self.links().iter().any(|p| p["link"]["desktopId"] == offer["desktopId"]) {
            return Err(SyncError::msg("هذا الحاسوب مرتبط بالفعل."));
        }
        let n = self.links().len();
        if n >= 4 || (n > 0 && (direction.as_str() != Some("phone-to-desktop") || self.links().iter().any(|p| p["link"]["direction"] != "phone-to-desktop"))) {
            return Err(SyncError::msg("يمكن ربط عدة حواسيب فقط عند الإرسال من الهاتف."));
        }
        let response = self.request(host, &offer, "/pair", json!({ "invitation": offer["invitation"], "phoneId": phone_id, "direction": direction, "groups": groups }))?;
        let name = clean_name(response.get("desktopName").filter(|v| truthy(v)).or(offer.get("desktopName")));
        let mut candidate = offer.as_object().cloned().unwrap_or_default();
        if let Some(n) = name {
            candidate.insert("desktopName".into(), json!(n));
        }
        candidate.insert("code".into(), response.get("code").cloned().unwrap_or(Value::Null));
        candidate.insert("until".into(), json!(host.now_ms() + 120000.0));
        candidate.insert("direction".into(), direction.clone());
        candidate.insert("groups".into(), groups.clone());
        self.candidate = Some(Value::Object(candidate));
        Ok(self.status())
    }

    /// `finish()`: polls the desktop's approval; on success stores the link and asks for two follow-up ticks.
    pub fn finish(&mut self, host: &mut dyn Host) -> Result<(Value, FollowUps), SyncError> {
        let offer = self.candidate.clone().ok_or_else(|| SyncError::msg("انتهت مهلة الاقتران."))?;
        let phone_id = self.state["phoneId"].clone();
        let response = self
            .request(host, &offer, "/pair-status", json!({ "invitation": offer["invitation"], "phoneId": phone_id }))
            .map_err(|mut e| {
                e.retryable = Some(e.status.is_none_or(|s| s >= 500));
                e
            })?;
        if response.get("waiting").is_some_and(truthy) {
            return Ok((json!({ "waiting": true }), Vec::new()));
        }
        let link = response.get("link").cloned().unwrap_or(Value::Null);
        validate_link(&link)?;
        let token_ok = link["token"].as_str().is_some_and(|s| s.len() == 43 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
        if link["desktopId"] != offer["desktopId"] || link["phoneId"] != phone_id || link["direction"] != offer["direction"] || !same(&link["groups"], &offer["groups"]) || !token_ok {
            return Err(SyncError::msg("تغيّرت صلاحيات الدعوة."));
        }
        let name = clean_name(response.get("desktopName").filter(|v| truthy(v)).or(offer.get("desktopName")));
        let mut peer = Map::new();
        peer.insert("host".into(), offer["host"].clone());
        if let Some(n) = name {
            peer.insert("desktopName".into(), json!(n));
        }
        peer.insert("pin".into(), offer["pin"].clone());
        peer.insert("link".into(), link);
        peer.insert("sequence".into(), json!(0));
        self.links_mut().push(Value::Object(peer));
        if let Err(mut e) = self.persist(host) {
            self.links_mut().pop();
            e.retryable = Some(true);
            return Err(e);
        }
        self.candidate = None;
        Ok((self.status(), vec![Tick { status_only: true, ..Tick::default() }, Tick { automatic: true, ..Tick::default() }]))
    }

    /// `cancel()`.
    pub fn cancel(&mut self) -> Value {
        self.candidate = None;
        self.status()
    }

    /// `setAutoSync(enabled)`.
    pub fn set_auto_sync(&mut self, host: &mut dyn Host, enabled: &Value) -> Result<(Value, FollowUps), SyncError> {
        let Some(on) = enabled.as_bool() else { return Err(SyncError::msg("قيمة المزامنة التلقائية غير صالحة.")) };
        let previous = self.state.get("autoSync").cloned();
        self.state["autoSync"] = json!(on);
        if let Err(e) = self.persist(host) {
            match previous {
                Some(p) => self.state["autoSync"] = p,
                None => {
                    self.state.as_object_mut().unwrap().shift_remove("autoSync");
                }
            }
            return Err(e);
        }
        Ok((self.status(), if on { vec![Tick { automatic: true, ..Tick::default() }] } else { Vec::new() }))
    }

    /// `configure(desktopId, direction, groups)`, then a manual tick of that desktop.
    pub fn configure(&mut self, host: &mut dyn Host, desktop_id: &str, direction: &Value, groups: &Value) -> Result<Value, SyncError> {
        let i = self.peer_index(desktop_id).ok_or_else(|| SyncError::msg("الحاسوب غير مرتبط."))?;
        if self.links().len() > 1 && direction.as_str() != Some("phone-to-desktop") {
            return Err(SyncError::msg("مع عدة حواسيب، الاتجاه المتاح من الهاتف فقط."));
        }
        let peer = self.links()[i].clone();
        let mut candidate = peer["link"].clone();
        candidate["direction"] = direction.clone();
        candidate["groups"] = groups.clone();
        validate_link(&candidate)?;
        let previous = json!({ "direction": peer["link"]["direction"], "groups": peer["link"]["groups"] });
        let result = self.request(host, &peer, "/configure", json!({ "previous": previous, "direction": direction, "groups": groups }))?;
        if !same(&result, &json!({ "direction": direction, "groups": groups })) {
            return Err(SyncError::msg("رد إعدادات غير صالح."));
        }
        let p = &mut self.links_mut()[i];
        if let (Some(link), Some(r)) = (p["link"].as_object_mut(), result.as_object()) {
            for (k, v) in r {
                link.insert(k.clone(), v.clone());
            }
        }
        for k in ["outbox", "applied", "details", "conflicts", "resolution"] {
            p.as_object_mut().unwrap().shift_remove(k);
        }
        self.persist(host)?;
        self.tick(host, Tick { desktop_id: Some(desktop_id.into()), ..Tick::default() })
    }

    /// `dropLocation(desktopId)`.
    pub fn drop_location(&mut self, host: &mut dyn Host, desktop_id: &str) -> Result<Value, SyncError> {
        let i = self.peer_index(desktop_id);
        let ok = i.is_some_and(|i| {
            let g = self.links()[i]["link"]["groups"].as_array().cloned().unwrap_or_default();
            g.iter().any(|x| x == "location") && g.len() > 1
        });
        if !ok {
            return Err(SyncError::msg("افصل الربط لإيقاف مشاركة الموقع."));
        }
        let i = i.unwrap();
        let peer = self.links()[i].clone();
        let result = self.request(host, &peer, "/drop-location", json!({}))?;
        let expected: Vec<Value> = peer["link"]["groups"].as_array().unwrap().iter().filter(|g| *g != "location").cloned().collect();
        if !same(&Value::Array(expected.clone()), result.get("groups").unwrap_or(&Value::Null)) {
            return Err(SyncError::msg("رد صلاحيات غير صالح."));
        }
        self.links_mut()[i]["link"]["groups"] = Value::Array(expected);
        self.persist(host)?;
        Ok(self.status())
    }

    /// `unlink(desktopId)`: removed at once, the desktop told now or on a later tick.
    pub fn unlink(&mut self, host: &mut dyn Host, desktop_id: &str) -> Result<Value, SyncError> {
        let Some(i) = self.peer_index(desktop_id) else { return Ok(self.status()) };
        let previous = self.state.clone();
        let peer = self.links()[i].clone();
        self.links_mut().remove(i);
        let mut pending = previous.get("pendingUnlinks").and_then(Value::as_array).cloned().unwrap_or_default();
        pending.push(json!({ "host": peer["host"], "pin": peer["pin"], "link": peer["link"] }));
        self.state["pendingUnlinks"] = Value::Array(pending);
        if let Err(e) = self.persist(host) {
            self.state = previous;
            return Err(e);
        }
        self.incompatible.retain(|d| d != desktop_id);
        self.flush_unlinks(host);
        Ok(self.status())
    }

    fn flush_unlinks(&mut self, host: &mut dyn Host) {
        let list = self.state.get("pendingUnlinks").and_then(Value::as_array).cloned().unwrap_or_default();
        for peer in list {
            if let Err(e) = self.request(host, &peer, "/unlink", json!({})) {
                if !(e.status == Some(403) && e.code.as_deref() == Some("unpaired")) {
                    continue;
                }
            }
            let previous = self.state["pendingUnlinks"].clone();
            let remaining: Vec<Value> = previous.as_array().cloned().unwrap_or_default().into_iter().filter(|p| *p != peer).collect();
            self.state["pendingUnlinks"] = Value::Array(remaining);
            if self.persist(host).is_err() {
                self.state["pendingUnlinks"] = previous;
            }
        }
    }

    fn config_for_sync(host: &mut dyn Host) -> Value {
        host.config_for_sync()
    }

    /// `tick(options)`: one sync round with every linked desktop (or one), then the conflicts event.
    pub fn tick(&mut self, host: &mut dyn Host, t: Tick) -> Result<Value, SyncError> {
        if let Some(res) = &t.resolution {
            if let Some(i) = t.desktop_id.as_deref().and_then(|d| self.peer_index(d)) {
                self.links_mut()[i]["resolution"] = res.clone();
                self.persist(host)?;
            }
        }
        let no_pending = self.state.get("pendingUnlinks").and_then(Value::as_array).is_none_or(|p| p.is_empty());
        if self.links().is_empty() && no_pending {
            return Ok(self.status());
        }
        let state = self.round(host, &t)?;
        if !t.status_only {
            host.emit("app:sync-conflicts", state.clone());
        }
        Ok(state)
    }

    fn round(&mut self, host: &mut dyn Host, t: &Tick) -> Result<Value, SyncError> {
        if !t.status_only {
            self.flush_unlinks(host);
        }
        let mut revoked: Vec<String> = Vec::new();
        let mut compatibility_changed = false;
        let count = self.links().len();
        for i in 0..count {
            let desktop_id = self.links()[i]["link"]["desktopId"].as_str().unwrap_or_default().to_string();
            if t.desktop_id.as_deref().is_some_and(|d| d != desktop_id) {
                continue;
            }
            let outcome = self.sync_peer(host, i, t, &mut compatibility_changed);
            if let Err(e) = outcome {
                if e.status == Some(403) && e.code.as_deref() == Some("unpaired") {
                    revoked.push(desktop_id);
                } else if e.code.as_deref() == Some("protocol_version") {
                    if !self.incompatible.contains(&desktop_id) {
                        self.incompatible.push(desktop_id);
                        compatibility_changed = true;
                    }
                } else {
                    self.links_mut()[i]["last"] = Value::Null;
                }
            }
        }
        if compatibility_changed {
            host.emit("app:sync-compatibility-changed", self.status());
        }
        if t.status_only && revoked.is_empty() {
            return Ok(self.status());
        }
        let previous = self.state["links"].clone();
        if !revoked.is_empty() {
            self.links_mut().retain(|p| !revoked.iter().any(|r| p["link"]["desktopId"].as_str() == Some(r.as_str())));
        }
        if let Err(e) = self.persist(host) {
            self.state["links"] = previous;
            return Err(e);
        }
        if !revoked.is_empty() {
            host.emit("app:sync-link-revoked", Value::Null);
        }
        Ok(self.status())
    }

    fn sync_peer(&mut self, host: &mut dyn Host, i: usize, t: &Tick, compatibility_changed: &mut bool) -> Result<(), SyncError> {
        let peer = self.links()[i].clone();
        let desktop_id = peer["link"]["desktopId"].as_str().unwrap_or_default().to_string();
        // Verify the pinned peer before sending an outbox or reading local data.
        let status_reply = self.request(host, &peer, "/status", json!({}))?;
        let remote = clean_name(status_reply.get("desktopName"));
        let mut name_updated = false;
        if let Some(r) = remote {
            if peer.get("desktopName").and_then(Value::as_str) != Some(r.as_str()) {
                self.links_mut()[i]["desktopName"] = json!(r);
                name_updated = true;
            }
        }
        if let Some(pos) = self.incompatible.iter().position(|d| *d == desktop_id) {
            self.incompatible.remove(pos);
            *compatibility_changed = true;
        }
        if t.status_only {
            if name_updated {
                let _ = self.persist(host);
            }
            return Ok(());
        }
        let config = Self::config_for_sync(host);
        let link = peer["link"].clone();
        let share_location = location_allowed(&link);
        let scope = if peer.get("resolution").is_none_or(|r| !truthy(r)) && t.automatic && self.state.get("autoSync") == Some(&json!(false)) {
            "location"
        } else {
            "all"
        };
        let selected: Vec<String> = if scope == "location" {
            if share_location { vec!["location".into()] } else { Vec::new() }
        } else {
            link["groups"].as_array().cloned().unwrap_or_default().iter().filter_map(Value::as_str).filter(|g| *g != "location" || share_location).map(String::from).collect()
        };
        if selected.is_empty() {
            return Ok(());
        }
        let system = if share_location { Some(host.permission_states()) } else { None };
        let mut groups = Map::new();
        for group in &selected {
            let value = if group == "location" {
                let mut loc = host.prayer_location().as_object().cloned().unwrap_or_default();
                if let Some(Value::Object(c)) = config.get("location") {
                    for (k, v) in c {
                        loc.insert(k.clone(), v.clone());
                    }
                }
                let src = config["location"].get("source").filter(|s| truthy(s)).cloned().unwrap_or_else(|| {
                    if config["location"].get("autoDetect") == Some(&json!(false)) { json!("manual") } else { Value::Null }
                });
                loc.insert("source".into(), src);
                let mut cfg = config.clone();
                cfg["location"] = Value::Object(loc);
                phone_location(&cfg, system.is_some_and(|s| s.0), system.is_some_and(|s| s.1))?
            } else {
                contract::project(&config, group).map_err(contract_error)?
            };
            groups.insert(group.clone(), value);
        }
        if scope == "location" && !groups.get("location").is_some_and(truthy) {
            return Ok(());
        }
        let proto = self.effective_protocol();
        {
            let p = &mut self.links_mut()[i];
            let drop = p.get("outbox").is_some_and(|o| {
                o["protocolVersion"].as_u64() != Some(proto) || (o["groups"].get("location").is_some_and(truthy) && !share_location)
            });
            if drop {
                p.as_object_mut().unwrap().shift_remove("outbox");
            }
        }
        if self.links()[i].get("outbox").is_none() {
            let sequence = self.links()[i]["sequence"].as_i64().unwrap_or(0) + 1;
            self.links_mut()[i]["sequence"] = json!(sequence);
            let clocks: Map<String, Value> =
                selected.iter().filter(|g| config["syncClocks"].get(g.as_str()).is_some_and(truthy)).map(|g| (g.clone(), config["syncClocks"][g.as_str()].clone())).collect();
            let p = &self.links()[i];
            let mut outbox = Map::new();
            outbox.insert("protocolVersion".into(), json!(proto));
            outbox.insert("sequence".into(), json!(sequence));
            outbox.insert("scope".into(), json!(scope));
            outbox.insert("groups".into(), Value::Object(groups));
            outbox.insert("clocks".into(), Value::Object(clocks));
            outbox.insert("applied".into(), p.get("applied").filter(|a| truthy(a)).cloned().unwrap_or(json!({})));
            if let Some(r) = p.get("resolution").filter(|r| truthy(r)) {
                outbox.insert("resolution".into(), r.clone());
            }
            self.links_mut()[i]["outbox"] = Value::Object(outbox);
            if let Err(e) = self.persist(host) {
                self.links_mut()[i].as_object_mut().unwrap().shift_remove("outbox");
                return Err(e);
            }
        }
        let peer = self.links()[i].clone();
        let sent = peer["outbox"].clone();
        let sequence = sent["sequence"].clone();
        let mut result = self.request(host, &peer, "/exchange", sent.clone())?;
        if result.get("ack") != Some(&sequence) {
            return Err(SyncError::msg("wrong_ack"));
        }
        let mut patch = Map::new();
        let changes: Vec<(String, Value)> = result.get("changes").and_then(Value::as_object).map(|c| c.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        for (group, value) in &changes {
            if sent["scope"] == "location" || sent["groups"].get(group).is_none() || !peer["link"]["groups"].as_array().is_some_and(|g| g.iter().any(|x| x == group)) || group == "location" {
                return Err(SyncError::msg("unauthorized_change"));
            }
            let current = contract::project(&Self::config_for_sync(host), group).map_err(contract_error)?;
            if same(&current, value) {
                self.mark_applied(i, group, &sequence);
                continue;
            }
            if !same(&current, &sent["groups"][group]) {
                let list = result.as_object_mut().unwrap().entry("conflicts").or_insert_with(|| json!([]));
                if !truthy(list) {
                    *list = json!([]);
                }
                list.as_array_mut().unwrap().push(json!(group));
                continue;
            }
            if let Value::Object(p) = js_patch(group, value)? {
                for (k, v) in p {
                    patch.insert(k, v);
                }
            }
        }
        if !patch.is_empty() {
            host.save_settings(&Value::Object(patch)).map_err(SyncError::msg)?;
            for (group, value) in &changes {
                if same(&contract::project(&Self::config_for_sync(host), group).map_err(contract_error)?, value) {
                    self.mark_applied(i, group, &sequence);
                }
            }
        }
        let p = self.links_mut()[i].as_object_mut().unwrap();
        p.shift_remove("outbox");
        if sent.get("resolution").is_some_and(truthy) && p.get("resolution").is_some_and(|r| same(r, &sent["resolution"])) {
            p.shift_remove("resolution");
        }
        let now = host.now_ms();
        let p = self.links_mut()[i].as_object_mut().unwrap();
        p.insert("last".into(), crate::config::int_value(now));
        if sent["scope"] == "all" {
            let mut conflicts: Vec<Value> = Vec::new();
            for c in result.get("conflicts").and_then(Value::as_array).cloned().unwrap_or_default() {
                if !conflicts.contains(&c) {
                    conflicts.push(c);
                }
            }
            p.insert("conflicts".into(), Value::Array(conflicts));
            p.insert("details".into(), result.get("details").filter(|d| truthy(d)).cloned().unwrap_or(json!([])));
        }
        Ok(())
    }

    fn mark_applied(&mut self, i: usize, group: &str, sequence: &Value) {
        let p = self.links_mut()[i].as_object_mut().unwrap();
        let applied = p.entry("applied").or_insert_with(|| json!({}));
        if !truthy(applied) {
            *applied = json!({});
        }
        applied[group] = sequence.clone();
    }
}

fn truthy(v: &Value) -> bool {
    crate::config::truthy(Some(v))
}
