//! Feedback and support links shared by the phone and the desktop: the GitHub/Google Forms bug-report link and
//! text, and the cleaned project contact links. A port of bug-report-engine.js and project-info-engine.js
//! (`sanitize`, `safeUrl`); the report taxonomy is ui/report-taxonomy.js (src/data/report-sections.json).
use crate::config::Platform;
use serde_json::{json, Map, Value};
use std::sync::OnceLock;
use url::form_urlencoded;

const FORM: &str = "https://docs.google.com/forms/d/e/1FAIpQLSdaBg_HnhuzQAMz-E_PLfp2Io2efGXx6LbB60tcystxRpr9Ow/viewform";

fn sections() -> &'static Value {
    static S: OnceLock<Value> = OnceLock::new();
    S.get_or_init(|| serde_json::from_str(include_str!("data/report-sections.json")).expect("report sections"))
}

fn issue_base(value: &str) -> Result<String, String> {
    let url = url::Url::parse(value).map_err(|_| "Invalid URL".to_string())?;
    let path = url.path();
    let segs: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    let path_ok = path.starts_with('/')
        && segs.len() >= 3
        && !segs[0].is_empty()
        && !segs[1].is_empty()
        && segs[2] == "issues"
        && match segs.len() {
            3 => true,
            4 => segs[3].is_empty() || segs[3] == "new",
            5 => segs[3] == "new" && segs[4].is_empty(),
            _ => false,
        };
    if url.origin().ascii_serialization() != "https://github.com" || !url.username().is_empty() || url.password().is_some() || !path_ok {
        return Err("Invalid GitHub Issues URL".into());
    }
    let p = path.strip_suffix('/').unwrap_or(path);
    let p = p.strip_suffix("/new").unwrap_or(p);
    Ok(format!("https://github.com{p}"))
}

/// `buildReport(report, issues, context)`: the prefilled link and the plain text of a report.
pub fn build_report(platform: Platform, r: &Value, issues: Option<&str>, context: &Value) -> Result<Value, String> {
    let default_issues = match platform {
        Platform::Phone => "https://github.com/Mohamed2006-Dev/mihrab-phone/issues",
        Platform::Desktop => "https://github.com/Mohamed2006-Dev/mihrab-app/issues",
    };
    let channel = r["channel"].as_str().unwrap_or_default();
    let kind = r["type"].as_str().unwrap_or_default();
    let section = r["section"].as_str().unwrap_or_default();
    let ok = matches!(channel, "github" | "google")
        && sections().get(kind).and_then(Value::as_array).is_some_and(|s| s.iter().any(|x| x == section))
        && r["description"].as_str().is_some_and(|d| !d.trim().is_empty() && d.encode_utf16().count() <= 8000)
        && r["note"].as_str().is_some_and(|n| n.encode_utf16().count() <= 300);
    if !ok {
        return Err("Invalid feedback".into());
    }
    let description = r["description"].as_str().unwrap();
    let note = r["note"].as_str().unwrap();
    let technical = if r["includeContext"] == true && crate::config::truthy(Some(context)) {
        context
            .as_object()
            .map(|o| {
                o.iter()
                    .filter(|(_, v)| crate::config::truthy(Some(v)))
                    .map(|(k, v)| format!("{k}: {}", v.as_str().map(String::from).unwrap_or_else(|| v.to_string())))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .unwrap_or_default()
    } else {
        String::new()
    };
    let title = format!("[Mihrab] {kind} — {section}");
    let mut parts = vec![format!("Report Type: {kind}"), format!("Affected Section: {section}"), format!("Report Details:\n{description}")];
    if !technical.is_empty() {
        parts.push(format!("Technical Context:\n{technical}"));
    }
    if !note.trim().is_empty() {
        parts.push(format!("Additional Note:\n{note}"));
    }
    let body = parts.join("\n\n");
    let mut q = form_urlencoded::Serializer::new(String::new());
    let base = if channel == "github" {
        let b = issue_base(issues.unwrap_or(default_issues))?;
        q.append_pair("title", &title).append_pair("labels", &format!("{kind},{section}")).append_pair("body", &body);
        format!("{b}/new")
    } else {
        q.append_pair("usp", "pp_url").append_pair("entry.1660817971", kind).append_pair("entry.1255775619", section).append_pair("entry.2019314870", description);
        if !technical.is_empty() {
            q.append_pair("entry.1786272504", &technical);
        }
        if !note.trim().is_empty() {
            q.append_pair("entry.639829357", note);
        }
        FORM.to_string()
    };
    let query = q.finish();
    Ok(json!({ "url": format!("{base}?{query}"), "text": format!("{title}\n\n{body}") }))
}

/// `safeUrl(value, kind)`.
pub fn safe_url(value: Option<&Value>, kind: &str) -> Option<String> {
    let raw = value?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let mut raw = if raw.len() >= 7 && raw[..7].eq_ignore_ascii_case("https//") {
        format!("https://{}", &raw[7..])
    } else if raw.len() >= 6 && raw[..6].eq_ignore_ascii_case("http//") {
        format!("https://{}", &raw[6..])
    } else {
        raw.to_string()
    };
    if kind == "gmail" {
        let email = if raw.len() >= 7 && raw[..7].eq_ignore_ascii_case("mailto:") { &raw[7..] } else { raw.as_str() };
        let bad = |c: char| c.is_whitespace() || "@?&#".contains(c);
        let (user, domain) = email.split_once('@')?;
        let (name, tld) = domain.rsplit_once('.')?;
        let ok = !user.is_empty() && !user.chars().any(bad) && !name.is_empty() && !name.chars().any(bad) && !tld.is_empty() && !tld.chars().any(bad);
        return ok.then(|| format!("mailto:{email}"));
    }
    let hosts: &[&str] = match kind {
        "gitHub" => &["github.com", "www.github.com"],
        "instagram" => &["instagram.com", "www.instagram.com"],
        "paypal" => &["paypal.me", "www.paypal.me", "paypal.com", "www.paypal.com"],
        _ => &[],
    };
    let has_scheme = raw.find(':').is_some_and(|i| {
        let s = &raw[..i];
        !s.is_empty() && s.chars().next().unwrap().is_ascii_alphabetic() && s.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    if !has_scheme {
        let lower = raw.to_lowercase();
        let bare = lower.strip_prefix("www.").unwrap_or(&lower);
        if ["github.com/", "instagram.com/", "paypal.me/"].iter().any(|d| bare.starts_with(d)) {
            raw = format!("https://{raw}");
        } else if !raw.is_empty() && raw.trim_start_matches('@').chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c)) && raw.chars().filter(|c| *c == '@').count() <= 1 && (raw.starts_with('@') || !raw.contains('@')) {
            let domain = match kind {
                "gitHub" => "github.com",
                "instagram" => "instagram.com",
                "paypal" => "paypal.me",
                _ => return None,
            };
            raw = format!("https://{domain}/{}", raw.trim_start_matches('@'));
        } else {
            return None;
        }
    }
    let url = url::Url::parse(&raw).ok()?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return None;
    }
    if !hosts.contains(&url.host_str().unwrap_or_default().to_lowercase().as_str()) {
        return None;
    }
    if url.path().is_empty() || url.path() == "/" {
        return None;
    }
    Some(url.to_string())
}

/// `sanitize(source)`: the four support links, each cleaned or `null`.
pub fn sanitize_links(source: &Value) -> Value {
    let values = source.as_object().cloned().unwrap_or_default();
    let mut out = Map::new();
    for kind in ["gitHub", "instagram", "gmail", "paypal"] {
        let key = values.keys().find(|k| k.to_lowercase() == kind.to_lowercase());
        out.insert(kind.into(), json!(safe_url(key.and_then(|k| values.get(k)), kind)));
    }
    Value::Object(out)
}
