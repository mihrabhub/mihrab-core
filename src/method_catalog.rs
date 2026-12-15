//! What the app tells the user about its prayer-time calculation: the automatic route for a place and the
//! documented methods a user may pick by hand, from the core's own rules only (calibrated rules and regional
//! profiles). Port of mihrab-desktop/src/engines/method-catalog.cjs, checked against
//! tests/golden/method-golden.json. Display fields of the calibration study live in data/method-meta.json.
use crate::config::{js_number, truthy};
use serde_json::{json, Map, Value};
use std::sync::OnceLock;

/// Manual choices: setting key -> regional profile.
pub const MANUAL_METHODS: [(&str, &str); 9] = [
    ("MuslimWorldLeague", "mwl"),
    ("UmmAlQura", "umm-al-qura"),
    ("Egyptian", "egypt"),
    ("NorthAmerica", "fcna-usa"),
    ("Karachi", "karachi"),
    ("Turkey", "turkey"),
    ("Dubai", "dubai"),
    ("Kuwait", "kuwait"),
    ("Qatar", "qatar"),
];

fn profile_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "mwl" => "رابطة العالم الإسلامي",
        "umm-al-qura" => "تقويم أم القرى",
        "egypt" => "الهيئة المصرية العامة للمساحة",
        "fcna-usa" => "الجمعية الإسلامية لأمريكا الشمالية (ISNA)",
        "fcna-canada" => "مجلس الفقه لأمريكا الشمالية (كندا)",
        "karachi" => "جامعة العلوم الإسلامية بكراتشي",
        "turkey" => "رئاسة الشؤون الدينية التركية",
        "dubai" => "دائرة الشؤون الإسلامية بدبي",
        "kuwait" => "وزارة الأوقاف الكويتية",
        "qatar" => "وزارة الأوقاف القطرية",
        "france-uoif" => "اتحاد المنظمات الإسلامية في فرنسا",
        "kazakhstan" => "الإدارة الدينية لمسلمي كازاخستان",
        "yemen" => "وزارة الأوقاف اليمنية",
        "iran" => "معهد الجيوفيزياء بجامعة طهران",
        "kyrgyzstan" => "الإدارة الدينية لمسلمي قيرغيزستان",
        "algeria" => "إعداد الجزائر",
        "malaysia" => "إعداد ماليزيا",
        "tunisia" => "إعداد تونس",
        "jordan-calibrated" => "وزارة الأوقاف الأردنية",
        "morocco" => "إعداد المغرب",
        "indonesia" => "وزارة الشؤون الدينية الإندونيسية",
        "singapore" => "المجلس الإسلامي السنغافوري",
        _ => return None,
    })
}

fn evidence(e: &str) -> Option<&'static str> {
    Some(match e {
        "institutional" => "منشورة من الجهة نفسها",
        "institutional-preset" => "طريقة مؤسسية معروفة",
        "documented-angles" => "زوايا موثقة من الجهة",
        "fajr-documented" => "زاوية الفجر موثقة من الجهة",
        "software-preset" => "الزوايا المعتمدة لهذه الطريقة في برامج المواقيت",
        "calibrated" => "مستخرجة بمطابقة جداول رسمية",
        "provisional-fit" => "مطابقة أولية لجداول رسمية",
        _ => return None,
    })
}

const PRAYER_NAMES: [(&str, &str); 6] =
    [("fajr", "الفجر"), ("sunrise", "الشروق"), ("dhuhr", "الظهر"), ("asr", "العصر"), ("maghrib", "المغرب"), ("isha", "العشاء")];

fn meta() -> &'static Value {
    static META: OnceLock<Value> = OnceLock::new();
    META.get_or_init(|| serde_json::from_str(include_str!("data/method-meta.json")).expect("method meta"))
}

/// `Number(v) + ''` for the numbers this data holds.
fn js_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 { format!("{}", n as i64) } else { format!("{n}") }
}
fn degrees(v: &Value) -> String {
    js_text(js_number(Some(v))) + "°"
}
fn madhab_label(m: &Value) -> &'static str {
    if m == "hanafi" { "الحنفي" } else { "الشافعي" }
}
fn isha_label(isha: &Value) -> String {
    if isha["angle"].as_f64().is_some_and(f64::is_finite) {
        return degrees(&isha["angle"]);
    }
    let base = format!("{} د", js_plain(&isha["minutes"]));
    if truthy(isha.get("ramadanMinutes")) { format!("{base} (رمضان {})", js_plain(&isha["ramadanMinutes"])) } else { base }
}
/// String concatenation of a JSON value the way JS prints it.
fn js_plain(v: &Value) -> String {
    match v {
        Value::Number(n) => js_text(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => s.clone(),
        Value::Null => "undefined".into(),
        other => other.to_string(),
    }
}

fn country_code(location: &Value) -> String {
    match location.get("countryCode").filter(|v| truthy(Some(v))) {
        Some(Value::String(s)) => s.trim().to_uppercase(),
        Some(v) => v.to_string().trim().to_uppercase(),
        None => String::new(),
    }
}

/// `resolveProfile({ countryCode, cityKey })` -> (profile, selection).
fn resolve_profile(cc: &str, dubai: bool) -> (&'static Value, &'static str) {
    let data = crate::solar::app::profiles();
    if cc == "AE" && dubai {
        return (&data["profiles"]["dubai"], "city-preset");
    }
    match data["countries"][cc].as_str() {
        Some(id) => (&data["profiles"][id], "country-preset"),
        None => (&data["profiles"]["mwl"], "fallback"),
    }
}

fn describe_profile(profile: &Value, override_: Option<&Value>) -> Map<String, Value> {
    let id = profile["id"].as_str().unwrap_or_default();
    let madhab = override_.cloned().unwrap_or_else(|| profile["madhab"].clone());
    let ev = profile["evidence"].as_str().unwrap_or_default();
    let mut o = Map::new();
    o.insert("profileId".into(), json!(id));
    o.insert("name".into(), json!(profile_name(id).unwrap_or(id)));
    o.insert("fajr".into(), json!(degrees(&profile["fajrAngle"])));
    o.insert("isha".into(), json!(isha_label(&profile["isha"])));
    o.insert("madhabLabel".into(), json!(madhab_label(&madhab)));
    o.insert("madhab".into(), madhab.clone());
    o.insert("madhabChanged".into(), json!(override_.is_some_and(|m| *m != profile["madhab"])));
    o.insert("evidence".into(), evidence(ev).map(|e| json!(e)).unwrap_or_else(|| profile["evidence"].clone()));
    o.insert("source".into(), profile["source"].clone());
    // JS object order: profileId, name, fajr, isha, madhab, madhabLabel, madhabChanged, evidence, source.
    let label = o.shift_remove("madhabLabel").unwrap();
    let changed = o.shift_remove("madhabChanged").unwrap();
    let ev = o.shift_remove("evidence").unwrap();
    let src = o.shift_remove("source").unwrap();
    o.insert("madhabLabel".into(), label);
    o.insert("madhabChanged".into(), changed);
    o.insert("evidence".into(), ev);
    o.insert("source".into(), src);
    o
}

/// `isManual(location)`: only a documented method counts as a manual choice.
pub fn is_manual(location: &Value) -> bool {
    location.get("calculationMethodSelection").and_then(Value::as_str) == Some("manual")
        && location.get("calculationMethod").and_then(Value::as_str).is_some_and(|m| MANUAL_METHODS.iter().any(|(k, _)| *k == m))
}

fn override_for<'a>(config: &'a Value, cc: &str) -> Option<&'a Value> {
    config.get("experimentalAsr").and_then(|a| a.get(cc)).filter(|v| truthy(Some(v)))
}

fn describe_auto(location: &Value, config: &Value) -> Value {
    let cc = country_code(location);
    let override_ = override_for(config, &cc);
    let mut notes = Vec::new();
    if js_number(location.get("lat")).abs() >= 48.0 {
        notes.push(json!("في العروض العليا يُقدّر الفجر والعشاء بنسبة الزاوية من الليل عند تعذر حسابهما."));
    }
    let rules = crate::solar::calibrated::rules();
    if let Some(country) = rules.get(&cc).filter(|c| c.is_object()) {
        let rule = &country["rule"];
        let m = &meta()[&cc];
        let madhab = override_.cloned().unwrap_or_else(|| rule["madhab"].clone());
        let (preset, _) = resolve_profile(&cc, false);
        let pid = preset["id"].as_str().unwrap_or_default();
        let ev = preset["evidence"].as_str().unwrap_or_default();
        let documented = (MANUAL_METHODS.iter().any(|(_, id)| *id == pid) || !matches!(ev, "software-preset" | "institutional-preset"))
            && js_number(Some(&preset["fajrAngle"])) == js_number(Some(&rule["fajrAngle"]))
            && isha_label(&preset["isha"]) == isha_label(&rule["ishaSpec"]);
        let offsets: Vec<Value> = PRAYER_NAMES
            .iter()
            .filter(|(k, _)| {
                let n = js_number(rule["offsets"].get(*k));
                n != 0.0 && !n.is_nan()
            })
            .map(|(k, name)| json!({ "prayer": name, "minutes": rule["offsets"][*k] }))
            .collect();
        let or_null = |v: &Value| if truthy(Some(v)) { v.clone() } else { Value::Null };
        return json!({
            "kind": "calibrated",
            "country": m["arabicName"],
            "name": if documented { profile_name(pid).unwrap_or(pid).to_string() } else { format!("قواعد مستخرجة من جداول {}", js_plain(&m["arabicName"])) },
            "authority": m["authority"],
            "summary": if documented {
                "طريقة موثقة بزواياها، وقد طوبقت مع الجداول الرسمية المنشورة لهذا البلد."
            } else {
                "لم تنشر الجهة طريقة حساب بزواياها؛ هذه قواعد استُخرجت بمطابقة جداولها الرسمية المنشورة."
            },
            "fajr": degrees(&rule["fajrAngle"]),
            "isha": if truthy(rule.get("ishaLabel")) { rule["ishaLabel"].clone() } else { json!(isha_label(&rule["ishaSpec"])) },
            "madhab": madhab,
            "madhabLabel": madhab_label(&madhab),
            "madhabChanged": override_.is_some_and(|o| *o != rule["madhab"]),
            "offsets": offsets,
            "horizon": or_null(&rule["elevLabelAr"]),
            "rounding": or_null(&rule["roundingLabelAr"]),
            "study": {
                "period": or_null(&m["dateRange"]),
                "cities": m["studyCitiesCount"],
                "within1": m["holdoutWithin1Pct"],
                "maxMinutes": m["maxAbs"],
                "localExceptions": m["exceptions"],
            },
            "notes": notes,
        });
    }
    let city = match location.get("city").filter(|v| truthy(Some(v))) {
        Some(Value::String(s)) => s.trim().to_lowercase(),
        Some(v) => v.to_string().trim().to_lowercase(),
        None => String::new(),
    };
    let (profile, selection) = resolve_profile(&cc, city == "دبي" || city == "dubai");
    let mut o = Map::new();
    o.insert("kind".into(), json!("profile"));
    o.insert("selection".into(), json!(selection));
    o.insert(
        "summary".into(),
        json!(if selection == "fallback" {
            "لا توجد لهذا البلد جداول رسمية مطابقة ولا طريقة خاصة، فتُستعمل رابطة العالم الإسلامي."
        } else {
            "الطريقة المعتمدة لهذا البلد في قواعد التطبيق."
        }),
    );
    o.extend(describe_profile(profile, override_));
    o.insert("offsets".into(), json!([]));
    o.insert("notes".into(), json!(notes));
    Value::Object(o)
}

/// `methodCatalog(location, config)`.
pub fn method_catalog(location: &Value, config: &Value) -> Value {
    let cc = country_code(location);
    let override_ = override_for(config, &cc);
    let manual = is_manual(location);
    let place: Vec<String> = ["city", "country"].iter().filter_map(|k| location.get(*k).filter(|v| truthy(Some(v))).map(js_plain)).collect();
    let list: Vec<Value> = MANUAL_METHODS
        .iter()
        .map(|(key, id)| {
            let mut o = Map::new();
            o.insert("key".into(), json!(key));
            o.extend(describe_profile(&crate::solar::app::profiles()["profiles"][*id], override_));
            Value::Object(o)
        })
        .collect();
    json!({
        "mode": if manual { "manual" } else { "auto" },
        "selected": if manual { location["calculationMethod"].clone() } else { Value::Null },
        "place": place.join("، "),
        "auto": describe_auto(location, config),
        "manual": list,
    })
}

/// `methodLabel(location, config)`: the text on the settings button.
pub fn method_label(location: &Value, config: &Value) -> String {
    let c = method_catalog(location, config);
    if c["mode"] == "manual" {
        let chosen = c["manual"].as_array().and_then(|l| l.iter().find(|m| m["key"] == c["selected"]));
        return chosen.and_then(|m| m["name"].as_str()).unwrap_or_default().to_string();
    }
    format!("تلقائي: {}", c["auto"]["name"].as_str().unwrap_or_default())
}
