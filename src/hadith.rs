//! Hadith library engine shared by the phone and the desktop: the stored library, rotation per prayer without
//! repeats, search, details with the local HadeethEnc sharh, Markdown export, and parsing/merging HadeethEnc
//! API results. A faithful port of mihrab-phone/src/engines/hadith-engine.js, checked against
//! tests/golden/hadith-golden.json (tools/gen-hadith-golden.cjs, generated on the real seed and sharh data).
//!
//! The core does no network access: the platform fetches the HadeethEnc URLs this module builds and hands
//! the responses back. The library is held in memory; operations that change it return it for persisting.
use crate::config::js_order;
use regex::Regex;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::OnceLock;

const NOT_FOUND: &str = "الحديث المطلوب غير موجود في المكتبة.";
const SHARH_URL: &str = "https://hadeethenc.com/ar/browse/hadith/";
const API: &str = "https://hadeethenc.com/api/v1/hadeeths/";

// ---------------------------------------------------------------------------------------------------------
// Text helpers (JavaScript semantics)
// ---------------------------------------------------------------------------------------------------------

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid pattern"))
}

fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// `String(v)` (JSON values; `None` is `undefined`).
fn js_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => match (n.as_i64(), n.as_f64()) {
            (Some(i), _) => i.to_string(),
            (_, Some(f)) if f == f.trunc() && f.abs() < 1e21 => format!("{}", f as i128),
            (_, Some(f)) => format!("{f}"),
            _ => String::new(),
        },
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| if x.is_null() { String::new() } else { js_string(Some(x)) })
            .collect::<Vec<_>>()
            .join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// `String(a || b || '')`.
fn or_text(values: &[Option<&Value>]) -> String {
    values.iter().find(|v| truthy(**v)).map(|v| js_string(*v)).unwrap_or_default()
}

fn get<'a>(v: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    match v {
        Some(Value::Object(o)) => o.get(key),
        _ => None,
    }
}

/// JavaScript `String.prototype.trim` (also strips U+FEFF).
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}')
}

fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

fn nfkc_map() -> &'static HashMap<u32, String> {
    static MAP: OnceLock<HashMap<u32, String>> = OnceLock::new();
    MAP.get_or_init(|| {
        let v: Value = serde_json::from_str(include_str!("data/nfkc-kept.json")).expect("nfkc table");
        v["map"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| (e[0].as_u64().unwrap() as u32, e[1].as_str().unwrap().to_string()))
            .collect()
    })
}

/// NFKC as far as the normaliser can observe it: compatibility mappings of characters that yield kept
/// letters (generated from Node, tools/gen-nfkc-table.cjs) and the Arabic canonical compositions
/// (alef/waw/yeh/heh/yeh barree with madda or hamza).
fn nfkc_kept(s: &str) -> String {
    let map = nfkc_map();
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match map.get(&(c as u32)) {
            Some(m) => out.push_str(m),
            None => out.push(c),
        }
    }
    let mut composed = String::with_capacity(out.len());
    let mut chars = out.chars().peekable();
    while let Some(c) = chars.next() {
        let next = chars.peek().copied();
        let joined = match (c, next) {
            ('\u{0627}', Some('\u{0653}')) => Some('\u{0622}'),
            ('\u{0627}', Some('\u{0654}')) => Some('\u{0623}'),
            ('\u{0648}', Some('\u{0654}')) => Some('\u{0624}'),
            ('\u{0627}', Some('\u{0655}')) => Some('\u{0625}'),
            ('\u{064A}', Some('\u{0654}')) => Some('\u{0626}'),
            ('\u{06D5}', Some('\u{0654}')) => Some('\u{06C0}'),
            ('\u{06C1}', Some('\u{0654}')) => Some('\u{06C2}'),
            ('\u{06D2}', Some('\u{0654}')) => Some('\u{06D3}'),
            _ => None,
        };
        match joined {
            Some(j) => {
                composed.push(j);
                chars.next();
            }
            None => composed.push(c),
        }
    }
    composed
}

fn decode_entity(code: &str) -> String {
    let n = if code.starts_with(['x', 'X']) {
        u64::from_str_radix(&code[1..], 16).ok()
    } else {
        code.parse::<u64>().ok()
    };
    match n.filter(|n| *n > 0 && *n <= 0x10ffff).and_then(|n| char::from_u32(n as u32)) {
        Some(c) => c.to_string(),
        None => " ".into(),
    }
}

/// `normalizeSharhText(value)`: the matching key used between stored hadiths and the sharh database.
pub fn normalize_sharh_text(value: &str) -> String {
    static TAGS: OnceLock<Regex> = OnceLock::new();
    static ENT: OnceLock<Regex> = OnceLock::new();
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    let s = re(&TAGS, r"<[^>]*>").replace_all(value, " ");
    let s = re(&ENT, r"(?i)&#(x[0-9a-f]+|\d+);").replace_all(&s, |c: &regex::Captures| decode_entity(&c[1]));
    let s = s.replace("&nbsp;", " ").replace("&quot;", "\"").replace("&laquo;", " ").replace("&raquo;", " ");
    let s = s.replace("&amp;", "&");
    let s = re(&PREFIX, r"^\s*قال\s+(?:رسول\s+الله|النبي)\s*(?:ﷺ|صلى الله عليه وسلم)?\s*[:：]?\s*")
        .replacen(&s, 1, "");
    let s = nfkc_kept(&s).to_lowercase();
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let c = match c {
            '\u{0610}'..='\u{061a}' | '\u{064b}'..='\u{065f}' | '\u{0670}' | '\u{06d6}'..='\u{06ed}' | '\u{0640}' => continue,
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ى' => 'ي',
            'ة' => 'ه',
            c => c,
        };
        // A character outside the 16-bit range is two UTF-16 units in JavaScript, so two spaces.
        let keep = matches!(c, '\u{0621}'..='\u{064a}' | '0'..='9' | 'a'..='z' | ' ');
        if keep {
            out.push(c);
        } else {
            out.push(' ');
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Developer mode lifts the 200-word display limit (set through `hadith_dev_long`).
static DEV_LONG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_dev_long(enabled: bool) {
    DEV_LONG.store(enabled, std::sync::atomic::Ordering::Relaxed);
}

/// `isDisplayLength(text)`: fewer than 200 words once diacritics are dropped (any length in developer mode).
pub fn is_display_length(text: Option<&Value>) -> bool {
    let words = word_count(text);
    words > 0 && (DEV_LONG.load(std::sync::atomic::Ordering::Relaxed) || words < 200)
}

/// Words in a hadith text once diacritics and tatweel are dropped.
pub fn word_count(text: Option<&Value>) -> usize {
    let t = match text {
        None | Some(Value::Null) => String::new(),
        v => js_string(v),
    };
    let mut words = 0usize;
    let mut in_word = false;
    for c in t.chars() {
        if matches!(c, '\u{064B}'..='\u{0670}' | '\u{06D6}'..='\u{06ED}' | '\u{0640}') {
            continue; // removed before matching, so it never splits a word
        }
        if c.is_alphanumeric() {
            if !in_word {
                words += 1;
                in_word = true;
            }
        } else {
            in_word = false;
        }
    }
    words
}

/// `computeFingerprint(text)`: 24 hex digits of SHA-256 over the plain text.
pub fn fingerprint(text: Option<&Value>) -> String {
    let raw = or_text(&[text]);
    let mut plain = String::with_capacity(raw.len());
    for c in raw.chars() {
        if matches!(c, '\u{064B}'..='\u{065F}') {
            continue;
        }
        plain.push(if matches!(c, '\u{0621}'..='\u{064A}' | '0'..='9' | 'a'..='z' | 'A'..='Z') { c } else { ' ' });
    }
    let normalized = plain.split_whitespace().collect::<Vec<_>>().join(" ");
    let digest = Sha256::digest(normalized.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect::<String>()[..24].to_string()
}

fn clean(text: Option<&Value>) -> String {
    static TAGS: OnceLock<Regex> = OnceLock::new();
    let s = or_text(&[text]);
    let s = re(&TAGS, r"<[^>]*>").replace_all(&s, " ");
    js_trim(&s.replace("&nbsp;", " ").replace("&amp;", "&")).to_string()
}

/// `cleanSharh(value, source, sourceUrl)`.
pub fn clean_sharh(value: Option<&Value>, source: &Value, source_url: &str) -> Option<Value> {
    let owned;
    let value = match value {
        Some(Value::String(s)) => {
            owned = json!({ "explanation": s });
            Some(&owned)
        }
        v => v,
    };
    let obj = match value {
        Some(v @ (Value::Object(_) | Value::Array(_))) => v,
        _ => return None,
    };
    let explanation = clean(
        [get(Some(obj), "explanation"), get(Some(obj), "text"), get(Some(obj), "sharh")]
            .into_iter()
            .find(|v| truthy(*v))
            .flatten(),
    );
    let list = |a: &str, b: &str| -> Vec<Value> {
        let first = get(Some(obj), a);
        let chosen = if truthy(first) { first } else { get(Some(obj), b) };
        match chosen {
            Some(Value::Array(rows)) => rows.clone(),
            _ => Vec::new(),
        }
    };
    let vocabulary: Vec<Value> = list("vocabulary", "words_meanings")
        .iter()
        .filter(|item| matches!(item, Value::Object(_) | Value::Array(_)))
        .map(|item| (clean(get(Some(item), "word")), clean(get(Some(item), "meaning"))))
        .filter(|(w, m)| !w.is_empty() && !m.is_empty())
        .map(|(w, m)| json!({ "word": w, "meaning": m }))
        .collect();
    let benefits: Vec<Value> = list("benefits", "hints")
        .iter()
        .filter_map(|v| v.as_str())
        .map(|s| clean(Some(&Value::String(s.into()))))
        .filter(|s| !s.is_empty())
        .map(Value::String)
        .collect();
    if explanation.is_empty() && vocabulary.is_empty() && benefits.is_empty() {
        return None;
    }
    let url = {
        let own = get(Some(obj), "source_url");
        if truthy(own) {
            js_string(own)
        } else {
            source_url.to_string()
        }
    };
    let mut out = Map::new();
    out.insert("explanation".into(), Value::String(explanation));
    out.insert("vocabulary".into(), Value::Array(vocabulary));
    out.insert("benefits".into(), Value::Array(benefits));
    out.insert("source".into(), source.clone());
    out.insert(
        "sourceUrl".into(),
        Value::String(if url.starts_with("https://hadeethenc.com/") { url } else { String::new() }),
    );
    out.insert("related".into(), Value::Bool(get(Some(obj), "related") == Some(&Value::Bool(true))));
    out.insert("explainedText".into(), Value::String(clean(get(Some(obj), "explainedText"))));
    Some(Value::Object(out))
}

/// `sharhKeys(hadith)`: the full text and, when there is exactly one, the quoted matn.
pub fn sharh_keys(hadith: &Value) -> Vec<String> {
    static QUOTED: OnceLock<Regex> = OnceLock::new();
    static PREFIX_OK: OnceLock<Regex> = OnceLock::new();
    let mut keys: Vec<String> = Vec::new();
    let mut add = |k: String| {
        if !keys.contains(&k) {
            keys.push(k);
        }
    };
    for field in ["text", "hadith_text", "hadeeth", "matn"] {
        let Some(value) = get(Some(hadith), field).and_then(Value::as_str) else { continue };
        if js_trim(value).is_empty() {
            continue;
        }
        let normalized = normalize_sharh_text(value);
        if !normalized.is_empty() {
            add(normalized);
        }
        let quoted: Vec<regex::Captures> = re(&QUOTED, "«([^»]+)»").captures_iter(value).collect();
        if quoted.len() == 1 {
            let whole = quoted[0].get(0).unwrap();
            let inner = quoted[0].get(1).unwrap().as_str();
            let prefix = normalize_sharh_text(&value[..whole.start()]);
            let matn = normalize_sharh_text(inner);
            if (prefix.is_empty() || re(&PREFIX_OK, r"^(?:عن |قال |قالت |سمعت |ان |أن )").is_match(&prefix))
                && utf16_len(&matn) >= 24
                && matn.split(' ').count() >= 4
                && !(inner.contains("...") || inner.contains('…'))
            {
                add(matn);
            }
        }
    }
    keys
}

// ---------------------------------------------------------------------------------------------------------
// Sharh index
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone)]
enum Entry {
    Ambiguous,
    One { id: String, sharh: Value, row: Value },
}

/// The local sharh database indexed by normalised text.
#[derive(Default)]
pub struct SharhIndex {
    by_key: HashMap<String, Entry>,
    pub warning: Option<String>,
}

impl SharhIndex {
    /// `loadSharhIndex()` over the bundled `local-hadith-sharh.json` content (`None` when there is none).
    pub fn build(data: Option<&Value>) -> Self {
        let Some(data) = data.filter(|d| truthy(Some(d))) else { return Self::default() };
        let invalid = !matches!(data, Value::Object(_) | Value::Array(_))
            || (truthy(get(Some(data), "schemaVersion"))
                && !matches!(get(Some(data), "hadiths"), Some(v @ (Value::Object(_) | Value::Array(_))) if truthy(Some(v))));
        if invalid {
            return Self {
                by_key: HashMap::new(),
                warning: Some("تعذر قراءة قاعدة الشروح المحلية: بنية قاعدة الشروح غير صالحة.".into()),
            };
        }
        let records: Vec<&Value> = match data {
            Value::Array(a) => a.iter().collect(),
            _ => {
                let h = get(Some(data), "hadiths");
                let src = if truthy(h) { h.unwrap() } else { data };
                match src {
                    Value::Object(o) => o.values().collect(),
                    Value::Array(a) => a.iter().collect(),
                    _ => Vec::new(),
                }
            }
        };
        let mut by_key: HashMap<String, Entry> = HashMap::new();
        for row in records {
            if !matches!(row, Value::Object(_)) || !truthy(get(Some(row), "id")) {
                continue;
            }
            let id = js_string(get(Some(row), "id"));
            let Some(sharh) = clean_sharh(Some(row), &Value::String("HadeethEnc".into()), &format!("{SHARH_URL}{id}"))
            else {
                continue;
            };
            for key in sharh_keys(row) {
                match by_key.get(&key) {
                    Some(Entry::One { id: prior, .. }) if *prior != id => {
                        by_key.insert(key, Entry::Ambiguous);
                    }
                    Some(Entry::Ambiguous) => {}
                    Some(_) => {}
                    None => {
                        by_key.insert(key, Entry::One { id: id.clone(), sharh: sharh.clone(), row: row.clone() });
                    }
                }
            }
        }
        Self { by_key, warning: None }
    }

    /// `findLocalHadith(hadith)`: the single unambiguous match, if any.
    fn find(&self, hadith: &Value) -> Option<(&Value, &Value)> {
        let mut matches: Vec<(&str, &Value, &Value)> = Vec::new();
        for key in sharh_keys(hadith) {
            match self.by_key.get(&key) {
                Some(Entry::Ambiguous) => return None,
                Some(Entry::One { id, sharh, row }) => {
                    if !matches.iter().any(|(m, _, _)| *m == id) {
                        matches.push((id, sharh, row));
                    }
                }
                None => {}
            }
        }
        (matches.len() == 1).then(|| (matches[0].1, matches[0].2))
    }

    /// `resolveHadithSharh(hadith)`.
    pub fn resolve(&self, hadith: &Value) -> Option<Value> {
        if !truthy(Some(hadith)) {
            return None;
        }
        let inline = json!({
            "explanation": get(Some(hadith), "explanation"),
            "vocabulary": get(Some(hadith), "vocabulary"),
            "benefits": get(Some(hadith), "benefits"),
        });
        let inline = strip_undefined(inline, hadith, &["explanation", "vocabulary", "benefits"]);
        for value in [get(Some(hadith), "sharh"), get(Some(hadith), "explanationData"), Some(&inline)] {
            let source = [get(Some(hadith), "sharhSource"), get(value, "source")]
                .into_iter()
                .find(|v| truthy(*v))
                .flatten()
                .cloned()
                .unwrap_or_else(|| Value::String("HadeethEnc".into()));
            let url = [get(value, "sourceUrl"), get(Some(hadith), "sourceUrl")]
                .into_iter()
                .find(|v| truthy(*v))
                .flatten();
            let url = url.map(|u| js_string(Some(u))).unwrap_or_default();
            if let Some(direct) = clean_sharh(value, &source, &url) {
                return Some(direct);
            }
        }
        self.find(hadith).map(|(sharh, _)| sharh.clone())
    }
}

/// Keys whose source value is absent stay absent (JavaScript `undefined`), not `null`.
fn strip_undefined(mut v: Value, source: &Value, keys: &[&str]) -> Value {
    if let Value::Object(o) = &mut v {
        for k in keys {
            if get(Some(source), k).is_none() {
                o.shift_remove(*k);
            }
        }
    }
    v
}

fn is_missing_detail(v: Option<&Value>) -> bool {
    if !truthy(v) {
        return true;
    }
    let s = js_string(v);
    matches!(js_trim(&s), "-" | "غير مسجل" | "غير مسجلة" | "غير مذكور في المصدر" | "لم يذكره المصدر")
}

// ---------------------------------------------------------------------------------------------------------
// The library
// ---------------------------------------------------------------------------------------------------------

/// The stored library with its sharh index. `db` is the stored `hadith-cache` object.
pub struct Hadiths {
    pub index: SharhIndex,
    pub db: Value,
}

/// Result of an operation that may change the library: what to return, and whether to persist `db`.
pub struct Changed {
    pub value: Value,
    pub changed: bool,
}

fn hadiths(db: &Value) -> &[Value] {
    get(Some(db), "hadiths").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn find_index(db: &Value, key: &str) -> Option<usize> {
    hadiths(db).iter().position(|h| {
        get(Some(h), "fingerprint").and_then(Value::as_str) == Some(key) || get(Some(h), "id").and_then(Value::as_str) == Some(key)
    })
}

/// One pass of `initializeLocalDatabase()`; returns the stored value after it (or `None` if unchanged).
fn initialize_once(stored: Option<&Value>, seeds: &[Value], now_iso: &str) -> Option<Value> {
    let eligible: Vec<Value> = seeds.iter().filter(|r| is_display_length(get(Some(r), "text"))).cloned().collect();
    let mut cached = stored.cloned();
    let mut changed = false;
    if let Some(Value::Object(c)) = cached.as_mut() {
        if let Some(Value::Array(rows)) = c.get("hadiths") {
            let kept: Vec<Value> = rows.iter().filter(|r| is_display_length(get(Some(r), "text"))).cloned().collect();
            let current = c.get("currentHadith");
            let current_is_long = truthy(current) && !is_display_length(get(current, "text"));
            if kept.len() != rows.len() || current_is_long {
                c.insert("hadiths".into(), Value::Array(kept));
                if current_is_long {
                    c.insert("currentHadith".into(), Value::Null);
                    c.insert("lastPrayerKey".into(), Value::Null);
                }
                changed = true;
            }
        }
    }
    let foreign = cached
        .as_ref()
        .and_then(|c| get(Some(c), "hadiths"))
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|r| get(Some(r), "sourceType").and_then(Value::as_str) != Some("hadeethenc")));
    if foreign {
        cached = Some(json!({
            "hadiths": eligible,
            "shownFingerprints": [],
            "currentHadith": eligible.first().cloned().unwrap_or(Value::Null),
            "lastPrayerKey": null,
            "lastSyncedAt": null,
        }));
        changed = true;
    }
    let empty = cached
        .as_ref()
        .and_then(|c| get(Some(c), "hadiths"))
        .and_then(Value::as_array)
        .is_none_or(|rows| rows.is_empty());
    if empty {
        let enriched: Vec<Value> = eligible
            .iter()
            .map(|h| {
                let mut h = h.clone();
                if let Value::Object(o) = &mut h {
                    o.insert("fingerprint".into(), Value::String(fingerprint(o.get("text"))));
                    o.insert("sourceType".into(), Value::String("seed_bundled".into()));
                    o.insert("addedAt".into(), Value::String(now_iso.into()));
                }
                h
            })
            .collect();
        cached = Some(json!({
            "hadiths": enriched,
            "shownFingerprints": [],
            "currentHadith": enriched.first().cloned().unwrap_or(Value::Null),
            "lastPrayerKey": null,
            "lastSyncedAt": null,
        }));
        changed = true;
    }
    changed.then(|| {
        let mut v = cached.unwrap();
        js_order(&mut v);
        v
    })
}

impl Hadiths {
    /// Opens the library as the app sees it after its first `getDatabase()` (initialisation settles in at
    /// most a few passes: a first run writes bundled seeds, then the HadeethEnc-only check replaces them).
    pub fn open(stored: Option<&Value>, seeds: &[Value], sharh: Option<&Value>, now_iso: &str) -> (Self, bool) {
        let mut db = stored.cloned();
        let mut changed = false;
        for _ in 0..4 {
            match initialize_once(db.as_ref(), seeds, now_iso) {
                Some(next) => {
                    db = Some(next);
                    changed = true;
                }
                None => break,
            }
        }
        let db = db.unwrap_or_else(|| json!({"hadiths": [], "shownFingerprints": [], "currentHadith": null, "lastPrayerKey": null}));
        (Self { index: SharhIndex::build(sharh), db }, changed)
    }

    /// `getHadithDetails(hadith)`.
    pub fn details(&self, hadith: Option<&Value>) -> Value {
        let Some(hadith) = hadith.filter(|h| truthy(Some(h))) else { return Value::Null };
        let mut result = match hadith {
            Value::Object(o) => o.clone(),
            _ => Map::new(),
        };
        if let Some((_, row)) = self.index.find(hadith) {
            let row = Some(row);
            if is_missing_detail(result.get("grade")) && truthy(get(row, "grade")) {
                result.insert("grade".into(), get(row, "grade").unwrap().clone());
                result.insert("gradeSource".into(), Value::String("موسوعة الأحاديث النبوية — HadeethEnc".into()));
            }
            if is_missing_detail(result.get("book")) && truthy(get(row, "attribution")) {
                result.insert("book".into(), get(row, "attribution").unwrap().clone());
            }
            for field in ["rawi", "mohdith"] {
                if is_missing_detail(result.get(field)) && truthy(get(row, field)) {
                    result.insert(field.into(), get(row, field).unwrap().clone());
                }
            }
        }
        result.insert("sharh".into(), self.index.resolve(hadith).unwrap_or(Value::Null));
        let mut v = Value::Object(result);
        js_order(&mut v);
        v
    }

    /// `buildState(db)`.
    pub fn state(&self) -> Value {
        let valid: Vec<&str> = hadiths(&self.db).iter().filter_map(|h| get(Some(h), "fingerprint").and_then(Value::as_str)).collect();
        let mut shown: Vec<&str> = Vec::new();
        if let Some(Value::Array(rows)) = get(Some(&self.db), "shownFingerprints") {
            for f in rows.iter().filter_map(Value::as_str) {
                if valid.contains(&f) && !shown.contains(&f) {
                    shown.push(f);
                }
            }
        }
        let total = hadiths(&self.db).len();
        json!({
            "hadith": self.details(get(Some(&self.db), "currentHadith")),
            "totalStored": total,
            "shownCount": shown.len(),
            "remainingCount": total.saturating_sub(shown.len()),
            "sharhWarning": self.index.warning,
        })
    }

    /// `getHadithLibrary({ query, offset, limit })`.
    pub fn library(&self, query: &Value, offset: &Value, limit: &Value) -> Value {
        let q: String = js_string(Some(query)).encode_utf16().take(300).collect::<Vec<u16>>().pipe(|u| String::from_utf16_lossy(&u));
        let needle = normalize_sharh_text(&q);
        let join = |h: &Value| {
            ["text", "rawi", "book", "topic"]
                .iter()
                .map(|k| match get(Some(h), k) {
                    None | Some(Value::Null) => String::new(),
                    v => js_string(v),
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let filtered: Vec<&Value> =
            hadiths(&self.db).iter().filter(|h| needle.is_empty() || normalize_sharh_text(&join(h)).contains(&needle)).collect();
        let num = |v: &Value| {
            let n = match v {
                Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
                Value::String(s) => js_trim(s).parse::<f64>().unwrap_or(if js_trim(s).is_empty() { 0.0 } else { f64::NAN }),
                Value::Null => 0.0,
                Value::Bool(b) => f64::from(u8::from(*b)),
                _ => f64::NAN,
            };
            let t = n.trunc();
            if t.is_nan() || t == 0.0 { 0.0 } else { t }
        };
        let offset = num(offset).max(0.0) as usize;
        let limit = {
            let l = num(limit);
            (if l == 0.0 { 24.0 } else { l }).min(48.0).max(1.0) as usize
        };
        let items: Vec<Value> = filtered
            .iter()
            .skip(offset)
            .take(limit)
            .map(|h| {
                let mut item = Map::new();
                for k in ["id", "fingerprint", "text", "grade", "book", "topic"] {
                    if let Some(v) = get(Some(h), k) {
                        item.insert(k.into(), v.clone());
                    }
                }
                item.insert("hasSharh".into(), Value::Bool(self.index.resolve(h).is_some()));
                Value::Object(item)
            })
            .collect();
        json!({
            "items": items,
            "total": filtered.len(),
            "offset": offset,
            "nextOffset": if offset + limit < filtered.len() { json!(offset + limit) } else { Value::Null },
        })
    }

    fn export(&self, key: Option<&str>) -> Result<Value, String> {
        let hadith = match key.filter(|k| !k.is_empty()) {
            Some(k) => find_index(&self.db, k).map(|i| &hadiths(&self.db)[i]),
            None => get(Some(&self.db), "currentHadith").filter(|v| truthy(Some(v))),
        };
        hadith.map(|h| self.details(Some(h))).ok_or_else(|| NOT_FOUND.to_string())
    }

    /// `getExportHadith(key)`.
    pub fn export_hadith(&self, key: Option<&str>) -> Result<Value, String> {
        self.export(key)
    }

    /// `getHadithSourceUrl(key)`.
    pub fn source_url(&self, key: Option<&str>) -> Result<String, String> {
        let hadith = self.export(key)?;
        let id = js_string(get(Some(&hadith), "id"));
        match id.strip_prefix("hadeethenc_").filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            Some(n) => Ok(format!("{SHARH_URL}{n}")),
            None => Err("معرّف مصدر الحديث غير صالح.".into()),
        }
    }

    /// `formatHadithMarkdown(key, includeSharh)` with the Arabic labels (the UI localises them).
    pub fn markdown(&self, key: Option<&str>, include_sharh: bool) -> Result<String, String> {
        let hadith = self.export(key)?;
        let sharh = if include_sharh { self.index.resolve(&hadith) } else { None };
        let field = |k: &str, missing: &str| {
            let v = get(Some(&hadith), k);
            if truthy(v) { js_string(v) } else { missing.to_string() }
        };
        let id = js_string(get(Some(&hadith), "id"));
        let mut lines = vec![
            "# حديث نبوي".to_string(),
            String::new(),
            js_string(get(Some(&hadith), "text")),
            String::new(),
            format!("- الراوي: {}", field("rawi", "غير مسجل")),
            format!("- الدرجة: {}", field("grade", "غير مسجلة")),
            format!("- المصدر: {}", field("book", "غير مسجل")),
            format!("- المحدث: {}", field("mohdith", "غير مسجل")),
            String::new(),
            "الناشر والمصدر: موسوعة الأحاديث النبوية — HadeethEnc.com".to_string(),
            self.source_url(Some(&id))?,
        ];
        if let Some(s) = sharh {
            let vocab = s["vocabulary"].as_array().cloned().unwrap_or_default();
            if !vocab.is_empty() {
                lines.extend(["".into(), "## معاني الكلمات".into(), "".into()]);
                for item in vocab {
                    lines.push(format!("- {}: {}", js_string(item.get("word")), js_string(item.get("meaning"))));
                }
            }
            let explanation = s["explanation"].as_str().unwrap_or_default();
            if !explanation.is_empty() {
                lines.extend(["".into(), "## الشرح والمعنى الإجمالي".into(), "".into(), explanation.to_string()]);
            }
            let benefits = s["benefits"].as_array().cloned().unwrap_or_default();
            if !benefits.is_empty() {
                lines.extend(["".into(), "## الفوائد".into(), "".into()]);
                lines.extend(benefits.iter().map(|b| format!("- {}", js_string(Some(b)))));
            }
            lines.push(String::new());
            lines.push(format!("مصدر الشرح: {}", js_string(s.get("source"))));
            let url = s["sourceUrl"].as_str().unwrap_or_default();
            if !url.is_empty() {
                lines.push(url.to_string());
            }
        }
        Ok(lines.join("\n") + "\n")
    }

    /// `selectStoredHadith(key)`.
    /// Developer tool: the hadith whose word count is closest to `target` → `{key, words}` (or null).
    pub fn near_length(&self, target: usize) -> Value {
        hadiths(&self.db)
            .iter()
            .map(|h| (h, word_count(get(Some(h), "text"))))
            .min_by_key(|(_, w)| w.abs_diff(target))
            .map(|(h, w)| {
                let key = get(Some(h), "fingerprint").or_else(|| get(Some(h), "id")).cloned().unwrap_or(Value::Null);
                json!({"key": key, "words": w})
            })
            .unwrap_or(Value::Null)
    }

    pub fn select(&mut self, key: &str) -> Result<Changed, String> {
        let i = find_index(&self.db, key).ok_or_else(|| NOT_FOUND.to_string())?;
        let selected = hadiths(&self.db)[i].clone();
        let fp = get(Some(&selected), "fingerprint").cloned().unwrap_or(Value::Null);
        let db = self.db.as_object_mut().expect("library object");
        db.insert("currentHadith".into(), selected);
        let shown = db.entry("shownFingerprints").or_insert_with(|| Value::Array(Vec::new()));
        if !truthy(Some(shown)) {
            *shown = Value::Array(Vec::new());
        }
        if let Value::Array(list) = shown {
            if !list.contains(&fp) {
                list.push(fp);
            }
        }
        Ok(Changed { value: self.state(), changed: true })
    }

    /// `getHadithForPrayer(prayerKey, forceRotate)`. `random` supplies `Math.random()` (in [0, 1)); it is
    /// only called when a new hadith is drawn.
    pub fn for_prayer(&mut self, prayer_key: &str, force_rotate: bool, random: &mut dyn FnMut() -> f64) -> Changed {
        let current = get(Some(&self.db), "currentHadith").filter(|v| truthy(Some(v))).cloned();
        if !force_rotate && current.is_some() && get(Some(&self.db), "lastPrayerKey").and_then(Value::as_str) == Some(prayer_key) {
            return Changed { value: self.state(), changed: false };
        }
        let shown: Vec<Value> = get(Some(&self.db), "shownFingerprints").and_then(Value::as_array).cloned().unwrap_or_default();
        let all = hadiths(&self.db).to_vec();
        let mut unshown: Vec<&Value> = all.iter().filter(|h| !shown.contains(get(Some(h), "fingerprint").unwrap_or(&Value::Null))).collect();
        let db = self.db.as_object_mut().expect("library object");
        if unshown.is_empty() {
            db.insert("shownFingerprints".into(), Value::Array(Vec::new()));
            let current_fp = current.as_ref().and_then(|c| get(Some(c), "fingerprint")).cloned();
            unshown = all
                .iter()
                .filter(|h| current_fp.is_none() || get(Some(h), "fingerprint") != current_fp.as_ref())
                .collect();
            if unshown.is_empty() {
                unshown = all.iter().collect();
            }
        }
        let r = random();
        let pick = if unshown.is_empty() { None } else { unshown.get((r * unshown.len() as f64).floor() as usize).copied() };
        let changed = if let Some(selected) = pick.cloned() {
            if let Some(Value::Array(list)) = db.get_mut("shownFingerprints") {
                list.push(get(Some(&selected), "fingerprint").cloned().unwrap_or(Value::Null));
            }
            db.insert("currentHadith".into(), selected);
            db.insert("lastPrayerKey".into(), Value::String(prayer_key.into()));
            true
        } else {
            false
        };
        Changed { value: self.state(), changed }
    }

    // ---- HadeethEnc --------------------------------------------------------------------------------------

    /// `fromHadeethEnc(row)`: a stored hadith from an API row, or `None` when the row is incomplete.
    pub fn from_hadeethenc(row: &Value) -> Option<Value> {
        let text_raw = or_text(&[get(Some(row), "hadeeth"), get(Some(row), "hadith_text")]);
        let text = js_trim(&text_raw).to_string();
        let text_v = Value::String(text.clone());
        if !truthy(get(Some(row), "id"))
            || !is_display_length(Some(&text_v))
            || !truthy(get(Some(row), "grade"))
            || !truthy(get(Some(row), "explanation"))
        {
            return None;
        }
        let plain: String = text.chars().filter(|c| !matches!(c, '\u{064b}'..='\u{065f}' | '\u{0670}')).collect();
        let rawi = narrator(&plain).unwrap_or_else(|| "غير مذكور على استقلال في المصدر".into());
        let id = js_string(get(Some(row), "id"));
        let source_url = format!("{SHARH_URL}{id}");
        let pick = |k: &str, d: &str| {
            let v = get(Some(row), k);
            if truthy(v) { v.unwrap().clone() } else { Value::String(d.into()) }
        };
        let mut out = Map::new();
        out.insert("id".into(), Value::String(format!("hadeethenc_{id}")));
        out.insert("text".into(), Value::String(text.clone()));
        out.insert("rawi".into(), Value::String(rawi));
        out.insert("mohdith".into(), pick("muhaddith", "غير مذكور في المصدر"));
        out.insert("book".into(), pick("attribution", "موسوعة الأحاديث النبوية"));
        out.insert("grade".into(), get(Some(row), "grade").unwrap().clone());
        out.insert("gradeSource".into(), Value::String("HadeethEnc — موسوعة الأحاديث النبوية".into()));
        out.insert("sourceUrl".into(), Value::String(source_url.clone()));
        out.insert("topic".into(), Value::String("أحاديث مشروحة".into()));
        out.insert("sourceType".into(), Value::String("hadeethenc".into()));
        out.insert("sharhSource".into(), Value::String("HadeethEnc".into()));
        out.insert(
            "sharh".into(),
            clean_sharh(Some(row), &Value::String("HadeethEnc".into()), &source_url).unwrap_or(Value::Null),
        );
        out.insert("fingerprint".into(), Value::String(fingerprint(Some(&text_v))));
        Some(Value::Object(out))
    }

    /// The search URL for a phrase (`syncFromHadeethEncApi`, step 1).
    pub fn search_url(query: &str) -> Result<String, String> {
        let q = js_trim(query);
        if q.is_empty() {
            return Err("اكتب عبارة للبحث في موسوعة الأحاديث النبوية.".into());
        }
        Ok(format!("{API}search/?language=ar&phrase={}", encode_uri_component(q)))
    }

    /// The ids to fetch from a search response and their details URL (step 2).
    pub fn search_ids(response: &Value) -> Result<(Vec<Value>, String), String> {
        let rows: Vec<Value> = match response {
            Value::Array(a) => a.clone(),
            r if get(get(Some(r), "suggestions"), "id") == Some(&Value::Null) => Vec::new(),
            _ => return Err("استجابة البحث غير صالحة.".into()),
        };
        let mut ids: Vec<Value> = Vec::new();
        for r in &rows {
            let id = get(Some(r), "id");
            if truthy(id) && !ids.contains(id.unwrap()) {
                ids.push(id.unwrap().clone());
            }
        }
        ids.truncate(40);
        if ids.is_empty() {
            return Err("لم يُعثر على أحاديث لهذه العبارة.".into());
        }
        let list = ids.iter().map(|i| js_string(Some(i))).collect::<Vec<_>>().join(",");
        Ok((ids, format!("{API}multiple/?language=ar&ids={list}")))
    }

    /// Merges the details of a search into the library (step 3).
    pub fn apply_search(&mut self, query: &str, ids: &[Value], details: &Value, now_iso: &str) -> Result<Changed, String> {
        let Value::Array(details) = details else { return Err("استجابة تفاصيل الأحاديث غير صالحة.".into()) };
        let normalized: Vec<Value> = details.iter().filter_map(Self::from_hadeethenc).collect();
        let has = |id: &Value| {
            let want = format!("hadeethenc_{}", js_string(Some(id)));
            normalized.iter().any(|r| r["id"].as_str() == Some(want.as_str()))
        };
        if ids.iter().any(|id| !has(id)) {
            return Err("تفاصيل بعض النتائج ناقصة؛ لم تُحدّث المكتبة.".into());
        }
        if normalized.is_empty() {
            return Err("لم يتوفر متن ودرجة وشرح صالح لهذه النتائج.".into());
        }
        let db = self.db.as_object_mut().expect("library object");
        let rows = db.entry("hadiths").or_insert_with(|| Value::Array(Vec::new()));
        let Value::Array(rows) = rows else { return Err(NOT_FOUND.into()) };
        let mut added = 0;
        for row in &normalized {
            match rows.iter_mut().find(|h| h.get("id") == row.get("id")) {
                Some(existing) => assign(existing, row),
                None => {
                    rows.push(row.clone());
                    added += 1;
                }
            }
        }
        let current = rows.iter().find(|h| h.get("id") == normalized[0].get("id")).cloned().unwrap_or(Value::Null);
        let total = rows.len();
        db.insert("currentHadith".into(), current.clone());
        db.insert("lastSyncedAt".into(), Value::String(now_iso.into()));
        js_order(&mut self.db);
        Ok(Changed {
            value: json!({
                "success": true,
                "addedCount": added,
                "totalStored": total,
                "parsedCount": normalized.len(),
                "topic": js_trim(query),
                "sampleHadith": current,
                "message": "تم تحديث المكتبة من موسوعة الأحاديث النبوية.",
            }),
            changed: true,
        })
    }

    /// The details URL to refresh one stored hadith (`enrichStoredHadith(key, { force: true })`).
    pub fn enrich_url(&self, key: &str) -> Result<String, String> {
        let previous = self.export(Some(key))?;
        let id = js_string(get(Some(&previous), "id"));
        let num = id.strip_prefix("hadeethenc_").unwrap_or(&id);
        Ok(format!("{API}multiple/?language=ar&ids={}", encode_uri_component(num)))
    }

    /// Applies the refreshed details of one hadith; without a payload (`force: false`) only the state.
    pub fn apply_enrich(&mut self, key: &str, payload: Option<&Value>) -> Result<Changed, String> {
        let previous = self.export(Some(key))?;
        let Some(payload) = payload else { return Ok(Changed { value: self.state(), changed: false }) };
        let prev_id = js_string(get(Some(&previous), "id"));
        let num = prev_id.strip_prefix("hadeethenc_").unwrap_or(&prev_id).to_string();
        let row = match payload {
            Value::Array(rows) => rows.iter().find(|r| js_string(get(Some(r), "id")) == num),
            _ => None,
        };
        let mut fresh = row.and_then(Self::from_hadeethenc).ok_or("لم تتوفر تفاصيل مكتملة للحديث.")?;
        let db = self.db.as_object_mut().expect("library object");
        let Some(Value::Array(rows)) = db.get_mut("hadiths") else { return Err("الحديث غير موجود.".into()) };
        let stored = rows
            .iter_mut()
            .find(|h| h.get("id").and_then(Value::as_str) == Some(prev_id.as_str()))
            .ok_or("الحديث غير موجود.")?;
        fresh["fingerprint"] = stored.get("fingerprint").cloned().unwrap_or(Value::Null);
        assign(stored, &fresh);
        let stored = stored.clone();
        if db.get("currentHadith").and_then(|c| c.get("id")) == stored.get("id") {
            db.insert("currentHadith".into(), stored);
        }
        js_order(&mut self.db);
        Ok(Changed { value: self.state(), changed: true })
    }
}

/// `Object.assign(target, source)`.
fn assign(target: &mut Value, source: &Value) {
    if let (Value::Object(t), Value::Object(s)) = (target, source) {
        for (k, v) in s {
            t.insert(k.clone(), v.clone());
        }
    }
}

/// The narrator from `^عن\s+(.{2,100}?)(?=\s+رضي الله|\s+قال[:\s]|\s+قالت[:\s])` (no look-ahead in Rust regex).
fn narrator(plain: &str) -> Option<String> {
    let rest = plain.strip_prefix("عن")?;
    let lead = rest.len() - rest.trim_start().len();
    if lead == 0 {
        return None;
    }
    let body = &rest[lead..];
    let follows = |tail: &str| {
        let t = tail.trim_start();
        if t.len() == tail.len() {
            return false;
        }
        t.starts_with("رضي الله")
            || ["قال", "قالت"].iter().any(|w| t.strip_prefix(w).is_some_and(|x| x.starts_with(':') || x.starts_with(char::is_whitespace)))
    };
    let mut count = 0;
    for (i, c) in body.char_indices() {
        if matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}') {
            return None;
        }
        count += 1;
        if count > 100 {
            return None;
        }
        let end = i + c.len_utf8();
        if count >= 2 && follows(&body[end..]) {
            return Some(body[..end].to_string());
        }
    }
    None
}

/// `encodeURIComponent`.
fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

trait Pipe: Sized {
    fn pipe<R>(self, f: impl FnOnce(Self) -> R) -> R {
        f(self)
    }
}
impl<T> Pipe for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrator_follows_the_lookahead() {
        assert_eq!(narrator("عن أبي هريرة رضي الله عنه قال").as_deref(), Some("أبي هريرة"));
        assert_eq!(narrator("عن عائشة قالت: كان").as_deref(), Some("عائشة"));
        assert_eq!(narrator("قال عمر"), None);
        assert_eq!(narrator("عن أنس قال نص"), Some("أنس".into()));
    }

    #[test]
    fn nfkc_folds_ligatures_and_composes_hamza() {
        assert_eq!(normalize_sharh_text("ﷺ"), "صلي الله عليه وسلم");
        assert_eq!(normalize_sharh_text("ﻻ"), "لا");
        assert_eq!(normalize_sharh_text("و\u{0654}"), "ؤ");
    }
}
