//! Native port of calibrated-engine.cjs. Pure astronomy and bundled, public app calibration rules.
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serde_json::{json, Value};
use std::sync::OnceLock;
const RAD: f64 = std::f64::consts::PI / 180.;
const DAY: f64 = 86400000.;
const MIN: f64 = 60000.;
const PRAYERS: [&str; 6] = ["fajr", "sunrise", "dhuhr", "asr", "maghrib", "isha"];
pub(crate) fn is_calibrated_country(cc: &str) -> bool {
    !rules()[cc].is_null()
}
pub(crate) fn rules() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| {
        serde_json::from_str(include_str!("calibrated-rules.json"))
            .expect("bundled calibration JSON")
    })
}
fn num(v: &Value, key: &str, default: f64) -> f64 {
    v[key].as_f64().unwrap_or(default)
}
fn text<'a>(v: &'a Value, key: &str, default: &'a str) -> &'a str {
    v[key].as_str().unwrap_or(default)
}
fn round(v: f64) -> f64 {
    (v + 0.5).floor()
}
fn wrap(v: f64) -> f64 {
    v.rem_euclid(360.)
}
pub(crate) fn horizontal(ms: f64, lat: f64, lng: f64) -> (f64, f64, f64) {
    let d = (ms - 946728000000.) / DAY;
    let a = wrap(357.529 + 0.98560028 * d) * RAD;
    let q = wrap(280.459 + 0.98564736 * d);
    let l = wrap(q + 1.915 * a.sin() + 0.020 * (2. * a).sin()) * RAD;
    let e = (23.439 - 0.00000036 * d) * RAD;
    let ra = wrap((e.cos() * l.sin()).atan2(l.cos()) / RAD);
    let dec = (e.sin() * l.sin()).asin() / RAD;
    let eq = (q - ra + 180.).rem_euclid(360.) - 180.;
    let ha = (ms / MIN / 4. + eq + lng).rem_euclid(360.) - 180.;
    let up = (lat * RAD).sin() * (dec * RAD).sin()
        + (lat * RAD).cos() * (dec * RAD).cos() * (ha * RAD).cos();
    (up.clamp(-1., 1.).asin() / RAD, dec, ha)
}
fn crossing(mut a: f64, mut b: f64, lat: f64, lng: f64, target: f64) -> Option<f64> {
    let mut fa = horizontal(a, lat, lng).0 - target;
    let fb = horizontal(b, lat, lng).0 - target;
    if (fa > 0. && fb > 0.) || (fa < 0. && fb < 0.) {
        return None;
    }
    for _ in 0..24 {
        let m = (a + b) / 2.;
        let fm = horizontal(m, lat, lng).0 - target;
        if (fa <= 0. && fm <= 0.) || (fa >= 0. && fm >= 0.) {
            a = m;
            fa = fm
        } else {
            b = m
        }
    }
    Some((a + b) / 2.)
}
fn asr(
    mut a: f64,
    mut b: f64,
    lat: f64,
    lng: f64,
    factor: f64,
    bennett: bool,
    zawal: bool,
    signed: bool,
) -> f64 {
    let noon_dec = horizontal(a, lat, lng).1;
    let f = |t| {
        let (alt, dec, _) = horizontal(t, lat, lng);
        let z = lat - if zawal { noon_dec } else { dec };
        let z = if signed { z } else { z.abs() };
        let mut target = (1. / (factor + (z * RAD).tan())).atan() / RAD;
        if bennett && target > 5. {
            target -= (1.02 / ((target + 10.3 / (target + 5.11)) * RAD).tan()) / 60.;
        }
        alt - target
    };
    let mut fa = f(a);
    for _ in 0..24 {
        let m = (a + b) / 2.;
        let fm = f(m);
        if (fa <= 0. && fm <= 0.) || (fa >= 0. && fm >= 0.) {
            a = m;
            fa = fm
        } else {
            b = m
        }
    }
    (a + b) / 2.
}
fn dip(h: f64, mode: &str, p: &str) -> f64 {
    match mode {
        "eg_esa_horizon" => 0.0103,
        "jo_iac_horizon" => (10. + 2.20 * h.max(0.).sqrt()) / 60.,
        "id_kemenag_horizon" => {
            if h >= 600. {
                1.20
            } else {
                0.167
            }
        }
        "my_jakim_highland" => {
            if h >= 500. {
                (6371000. / (6371000. + h)).acos() / RAD
            } else {
                0.
            }
        }
        "usno_geom" | "geom_twilight" if h > 0. => (6371000. / (6371000. + h)).acos() / RAD,
        "refract" | "refract_twilight" if h > 0. => 0.0347 * h.sqrt(),
        "almanac" if h > 0. => (1.76 / 60.) * h.sqrt(),
        "uae_terrain_almanac" if h > 0. => {
            let k = if h >= 750. {
                1.76
            } else if h > 450. {
                0.88 + (h - 450.) / 300. * 0.88
            } else {
                0.88
            };
            k / 60. * h.sqrt()
        }
        "ma_horizon_asymmetric" if h > 0. => {
            let t = ((h - 1500.) / 200.).clamp(0., 1.);
            let k = match p {
                "sunrise" => 1.66 + t * 0.12,
                "maghrib" => 1.48 - t * 0.03,
                _ => 1.57,
            };
            k / 60. * h.sqrt()
        }
        _ => 0.,
    }
}
fn fold(s: &str) -> String {
    s.chars()
        .filter_map(|c| match c {
            '\u{064b}'..='\u{065f}' | '\u{0670}' | '\u{0300}'..='\u{036f}' => None,
            'أ' | 'إ' | 'آ' => Some('ا'),
            'ى' => Some('ي'),
            _ => Some(c),
        })
        .collect::<String>()
        .trim()
        .to_lowercase()
}
fn exception<'a>(country: &'a Value, input: &Value, lat: f64, lng: f64) -> Option<&'a Value> {
    let es = country["exceptions"].as_array()?;
    let id = input["studyCityId"].as_str().or_else(|| {
        input["cityId"]
            .as_str()
            .and_then(|s| s.strip_prefix("cal_"))
    });
    if let Some(id) = id {
        if let Some(e) = es.iter().find(|e| e["cityId"].as_str() == Some(id)) {
            return Some(e);
        }
    }
    let best = es
        .iter()
        .filter_map(|e| {
            let dy = e["lat"].as_f64()? - lat;
            let dx = (e["lng"].as_f64()? - lng) * (lat * RAD).cos();
            let d = dy.hypot(dx);
            if d <= num(e, "maxRadiusDeg", 0.08) {
                Some((e, d))
            } else {
                None
            }
        })
        .min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((e, _)) = best {
        return Some(e);
    }
    let names: [String; 3] = ["city", "asciiName", "nativeName"].map(|k| fold(text(input, k, "")));
    es.iter().find(|e| {
        names.iter().any(|n| {
            !n.is_empty()
                && [
                    fold(text(e, "officialName", "")),
                    fold(text(e, "geoCity", "")),
                ]
                .contains(n)
        })
    })
}
fn rounding(v: f64, mode: &str, p: &str) -> f64 {
    match mode {
        "nearest" => round(v),
        "ceil" => v.ceil(),
        "assabile_safe" => {
            if p == "sunrise" {
                v.floor()
            } else {
                v.ceil()
            }
        }
        "ma_safe_horizon" => match p {
            "sunrise" => (v + 0.20).floor(),
            "maghrib" => (v + 0.80).floor(),
            _ => round(v),
        },
        "bh_zubarah_floor" => {
            if p == "maghrib" {
                round(v)
            } else {
                v.floor()
            }
        }
        "kg_dhuhr_nearest" => {
            if p == "dhuhr" {
                round(v)
            } else {
                v.floor()
            }
        }
        _ => v.floor(),
    }
}
fn midnight(date: NaiveDate, zone: Tz) -> Result<f64, String> {
    // Match Intl's noon-probe offset, including dates on a DST transition.
    let probe = Utc.from_utc_datetime(&date.and_hms_opt(12, 0, 0).unwrap());
    let local = probe.with_timezone(&zone).naive_local();
    let offset = (local - probe.naive_utc()).num_milliseconds();
    Ok((date
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc()
        .timestamp_millis()
        - offset) as f64)
}
pub fn calculate_calibrated_day(input: &Value) -> Result<Value, String> {
    let cc = text(input, "countryCode", "").trim().to_uppercase();
    let country = &rules()[&cc];
    if country.is_null() {
        return Err(format!("Unsupported calibrated country: {cc}"));
    }
    let lat = input["lat"].as_f64().ok_or("lat required")?;
    let lng = input["lng"].as_f64().ok_or("lng required")?;
    if !lat.is_finite() || lat.abs() > 90. || !lng.is_finite() || lng.abs() > 180. {
        return Err("Invalid observer coordinates".into());
    }
    let date_str = text(input, "dateStr", "");
    let date = NaiveDate::parse_from_str(date_str, "%Y-%m-%d").map_err(|e| e.to_string())?;
    let base_zone = text(input, "timeZone", "UTC");
    let zone = if cc == "MA" && date_str >= "2026-09-20" {
        text(country, "fixedTimeZone", "Etc/UTC")
    } else if (cc == "KZ" || base_zone.is_empty()) && country["fixedTimeZone"].is_string() {
        country["fixedTimeZone"].as_str().unwrap()
    } else {
        base_zone
    };
    let tz: Tz = zone
        .parse()
        .map_err(|_| format!("Unknown time zone: {zone}"))?;
    let mid = midnight(date, tz)?;
    let local_date = Utc
        .from_utc_datetime(&date.and_hms_opt(12, 0, 0).unwrap())
        .with_timezone(&tz)
        .date_naive()
        .to_string();
    let ramadan = if let Some(r) = input["ramadan"].as_bool() {
        r
    } else {
        super::ramadan::is_ramadan(&local_date).ok_or(
            "Ramadan date outside supported calendar 1900..2100; supply ramadan explicitly",
        )?
    };
    let null = Value::Null;
    let exc = exception(country, input, lat, lng).unwrap_or(&null);
    let rule = &country["rule"];
    let mode = text(rule, "elevMode", "sea");
    let bh = mode == "bh_zubarah_twopoint";
    let obs = if bh {
        (26.22, 50.44)
    } else if exc["localAnchorCoords"].is_object() {
        (
            num(&exc["localAnchorCoords"], "lat", lat),
            num(&exc["localAnchorCoords"], "lng", lng),
        )
    } else {
        (lat, lng)
    };
    let east = if bh { (26.27, 50.68) } else { obs };
    let noon_for = |(y, x)| {
        let mut n = mid + 43200000.;
        for _ in 0..5 {
            n -= horizontal(n, y, x).2 * 4. * MIN;
        }
        n
    };
    let noon = noon_for(obs);
    let noon_e = noon_for(east);
    let elev = num(exc, "localElevationM", num(input, "elevationM", 0.)).max(0.);
    let ds = dip(elev, mode, "sunrise");
    let dm = dip(elev, mode, "maghrib");
    let tw = mode.ends_with("_twilight");
    let fa = num(exc, "localFajrAngle", num(rule, "fajrAngle", 18.));
    let ia = exc["localIshaAngle"]
        .as_f64()
        .or(rule["ishaSpec"]["angle"].as_f64());
    let f_alt = -fa - if tw { ds } else { 0. };
    let s_alt = -0.833 - ds;
    let m_alt = -0.833 - dm;
    let i_alt = ia.map(|a| -a - if tw { ds } else { 0. });
    let factor = if text(input, "madhab", text(rule, "madhab", "shafi")) == "hanafi" {
        2.
    } else {
        1.
    };
    let interval = if ramadan {
        rule["ishaSpec"]["ramadanMinutes"]
            .as_f64()
            .or(rule["ishaSpec"]["minutes"].as_f64())
    } else {
        rule["ishaSpec"]["minutes"].as_f64()
    };
    let fixed_interval = interval.is_some() && exc["localIshaAngle"].is_null();
    let ref_year = if exc.get("localEphemRefYear").is_some() {
        exc["localEphemRefYear"].as_i64()
    } else {
        rule["ephemRefYear"].as_i64()
    };
    let utc0 = rule["ephemUtc0h"].as_bool().unwrap_or(false);
    let mut raw: [Option<f64>; 6];
    if utc0 || ref_year.unwrap_or(0) != 0 {
        let ed = if utc0 {
            date
        } else {
            NaiveDate::from_ymd_opt(ref_year.unwrap() as i32, date.month(), date.day())
                .or_else(|| NaiveDate::from_ymd_opt(ref_year.unwrap() as i32, 3, 1))
                .ok_or("Invalid reference ephemeris date")?
        };
        let ephem = ed
            .and_hms_opt(if utc0 { 0 } else { 10 }, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis() as f64;
        let (_, dec, ha) = horizontal(ephem, obs.0, obs.1);
        let utc_mid = date
            .and_hms_opt(0, 0, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis() as f64;
        let offset = (utc_mid - mid) / 3600000.;
        let mut eot = ((ha / 15. + if utc0 { 12. } else { 2. }) - obs.1 / 15.) * 60.;
        while eot > 720. {
            eot -= 1440.
        }
        while eot < -720. {
            eot += 1440.
        }
        let nm = (12. + offset - obs.1 / 15.) * 60. - eot;
        let dr = dec * RAD;
        let lr = obs.0 * RAD;
        let angle = |alt: f64| {
            let v = ((alt * RAD).sin() - lr.sin() * dr.sin()) / (lr.cos() * dr.cos());
            if (-1.0..=1.0).contains(&v) {
                Some(v.acos() / RAD * 4.)
            } else {
                None
            }
        };
        let ah = angle((1. / (factor + (lr - dr).abs().tan())).atan() / RAD);
        let mh = angle(m_alt);
        let mut dh = 0.;
        let mut ash = 0.;
        if !utc0 && exc["tripoliSeasonalIhtiyat"].as_bool().unwrap_or(false) {
            let months = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
            let day = date.day() - 1 + months[..date.month0() as usize].iter().sum::<u32>();
            let harmonic = |c: [f64; 7]| {
                let mut v = c[0];
                for k in 1..=3 {
                    let t = 2. * std::f64::consts::PI * k as f64 * day as f64 / 366.;
                    v += c[2 * k - 1] * t.cos() + c[2 * k] * t.sin();
                }
                v
            };
            dh = harmonic([3.088, 2.385, 0.152, 0.234, -0.179, -0.450, 0.089]);
            ash = harmonic([3.538, 0.486, 0.374, 1.409, -0.773, 1.114, 0.146]);
        }
        let ish = if utc0 && fixed_interval {
            mh.map(|m| nm + m + interval.unwrap())
        } else {
            i_alt.and_then(angle).map(|h| nm + h)
        };
        raw = [
            angle(f_alt).map(|h| nm - h),
            angle(s_alt).map(|h| nm - h),
            Some(nm + dh),
            ah.map(|h| nm + h + ash),
            mh.map(|h| nm + h),
            ish,
        ];
    } else {
        let mb = noon_e - DAY / 2.;
        let ma = noon + DAY / 2.;
        let f = crossing(mb, noon_e, east.0, east.1, f_alt);
        let s = crossing(mb, noon_e, east.0, east.1, s_alt);
        let a = asr(
            noon,
            ma,
            obs.0,
            obs.1,
            factor,
            mode == "jo_iac_horizon",
            mode == "eg_esa_horizon",
            rule["asrSignedZenith"].as_bool().unwrap_or(false),
        );
        let m = crossing(noon, ma, obs.0, obs.1, m_alt);
        let i = if fixed_interval {
            m.map(|m| m + interval.unwrap() * MIN)
        } else {
            i_alt.and_then(|alt| crossing(noon, ma, obs.0, obs.1, alt))
        };
        raw = [f, s, Some(noon), Some(a), m, i].map(|v| v.map(|t| (t - mid) / MIN));
    }
    if text(rule, "highLatRule", "") == "angle_based" {
        if let (Some(s), Some(m)) = (raw[1], raw[4]) {
            let night = 1440. - (m - s);
            let fp = fa / 60. * night;
            if raw[0].map_or(true, |f| s - f > fp) {
                raw[0] = Some(s - fp)
            }
            if let Some(ia) = ia {
                let ip = ia / 60. * night;
                if raw[5].map_or(true, |i| i - m > ip) {
                    raw[5] = Some(m + ip)
                }
            }
        }
    }
    let offsets = if rule["northLatMin"].as_f64().is_some_and(|n| lat >= n)
        && rule["northOffsets"].is_object()
    {
        &rule["northOffsets"]
    } else {
        &rule["offsets"]
    };
    let mut prayers = serde_json::Map::new();
    for (idx, p) in PRAYERS.iter().enumerate() {
        let extra = if ramadan && (*p == "maghrib" || (*p == "isha" && interval.is_some())) {
            num(rule, "ramadanMaghribExtraMin", 0.)
        } else {
            0.
        };
        let off = num(offsets, p, 0.) + num(&exc["localDeltaOffsets"], p, 0.) + extra;
        let value = if let Some(v) = raw[idx] {
            let m = rounding(v + off, text(rule, "rounding", "floor"), p);
            let shown = round(m).rem_euclid(1440.) as i32;
            json!({"min":m,"timeMs":mid+m*MIN,"time24":format!("{:02}:{:02}",shown/60,shown%60),"offsetMin":off})
        } else {
            json!({"min":null,"timeMs":null,"time24":"--:--","offsetMin":0})
        };
        prayers.insert(p.to_string(), value);
    }
    Ok(
        json!({"dateStr":date_str,"countryCode":cc,"timeZone":zone,"elevationM":elev,"ramadan":ramadan,"isFriday":date.weekday().num_days_from_sunday()==5,"exceptionMatched":exc,"prayers":prayers}),
    )
}
