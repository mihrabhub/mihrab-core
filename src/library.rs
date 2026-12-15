//! Lessons library ("مكتبة السماع"): curated scholar audio from the IslamHouse public API.
//! The core decides everything except the network and the audio player: catalogue, regional scholar
//! filtering, request URLs, parsing/cleaning titles and classifying API items into series/chapters,
//! search/filtering, listening progress, favorites, faidah bookmarks, the "continue" row, the daily
//! pick and the "how much time do you have" pick.
//! Source licence: IslamHouse allows republishing in apps with attribution and unaltered content
//! (see THIRD_PARTY_LICENSES_POLICY.md); every series keeps its IslamHouse id, original title, and author.
use serde_json::{json, Value};

pub const API_BASE: &str = "https://api3.islamhouse.com/v3/paV29H2gm56kvLPy/main";
pub const PAGE_SIZE: u32 = 50;

/// Scholars automatically hidden in Moroccan regions to avoid unintended offence from a dialect homonym
/// (unless developer override `includeRestricted: true` is explicitly passed).
const MOROCCO_HIDDEN_SCHOLARS: &[u64] = &[583186];

/// Curated lecturers (IslamHouse author ids). `field` is the main field used for ordering only.
const SCHOLARS: &[(u64, &str, &str, &str)] = &[
    (6829, "صالح بن فوزان الفوزان", "الفوزان", "aqeedah"),
    (6865, "عبد العزيز بن باز", "ابن باز", "aqeedah"),
    (6842, "محمد بن صالح العثيمين", "ابن عثيمين", "fiqh"),
    (7799, "صالح بن عبد العزيز آل الشيخ", "صالح آل الشيخ", "aqeedah"),
    (8036, "عبد الرحمن بن ناصر البراك", "البراك", "aqeedah"),
    (8033, "عبد العزيز بن عبد الله الراجحي", "الراجحي", "aqeedah"),
    (8318, "عبد الكريم بن عبد الله الخضير", "الخضير", "hadith"),
    (8403, "صالح بن عبد الله العصيمي", "العصيمي", "aqeedah"),
    (7737, "عبد الرزاق بن عبد المحسن البدر", "عبد الرزاق البدر", "aqeedah"),
    (7668, "عبد المحسن بن حمد العباد", "العباد", "hadith"),
    (57806, "عبد الله بن محمد الغنيمان", "الغنيمان", "aqeedah"),
    (582879, "يوسف بن محمد الغفيص", "الغفيص", "aqeedah"),
    (57786, "خالد بن علي المشيقح", "المشيقح", "fiqh"),
    (583186, "عبد المحسن بن عبد الله الزامل", "الزامل", "fiqh"),
    (288948, "سليمان بن محمد الشويهي", "الشويهي", "fiqh"),
    (2800997, "سعد بن تركي الخثلان", "الخثلان", "fiqh"),
    (8339, "محمد بن محمد المختار الشنقيطي", "الشنقيطي", "fiqh"),
    (2803613, "إبراهيم الأنصاري", "الأنصاري", "quran"),
];

/// Fields in display order with the keywords that place a title in them (first match wins).
const FIELDS: &[(&str, &str, &str, &[&str])] = &[
    ("hadith", "الحديث", "Hadith", &["حديث", "الأربعين", "الاربعين", "النووية", "بلوغ المرام", "عمدة الأحكام", "عمدة الاحكام", "صحيح", "سنن", "البخاري", "مسلم", "المصطلح", "نخبة", "البيقونية", "رياض الصالحين", "الموطأ", "مشكاة"]),
    ("aqeedah", "العقيدة", "Creed", &["توحيد", "التوحيد", "عقيدة", "العقيدة", "الأصول الثلاثة", "ثلاثة الأصول", "القواعد الأربع", "كشف الشبهات", "الواسطية", "الطحاوية", "التدمرية", "الحموية", "نواقض", "الإيمان", "السنة", "لمعة الاعتقاد", "الصفات", "شروط الصلاة"]),
    ("quran", "القرآن وعلومه", "Quran sciences", &["تفسير", "سورة", "علوم القرآن", "تجويد", "الجزرية", "تحفة الأطفال", "القرآن"]),
    ("arabic", "العربية", "Arabic", &["نحو", "الآجرومية", "الآجروميه", "الأجرومية", "ألفية", "قطر الندى", "بلاغة", "البلاغة", "الصرف", "إعراب", "اللغة العربية", "ملحة"]),
    ("fiqh", "الفقه وأصوله", "Fiqh", &["فقه", "الفقه", "الصلاة", "الصيام", "الصوم", "الزكاة", "الحج", "الطهارة", "البيوع", "زاد المستقنع", "منهج السالكين", "أحكام", "احكام", "النكاح", "المواريث", "الفرائض", "أصول الفقه", "الورقات", "قواعد", "آداب المشي"]),
    ("seerah", "السيرة والرقائق", "Seerah & hearts", &["سيرة", "السيرة", "غزوة", "رقائق", "الأخلاق", "الآداب", "تزكية", "القلوب", "الصبر", "التوبة", "الموت"]),
];
const GENERAL: (&str, &str, &str) = ("general", "محاضرات عامة", "General lectures");

/// Checks whether a location (country code from saved location / IP / GPS lookup, or raw lat/lng)
/// falls inside Moroccan territory.
pub fn is_morocco_region(country_code: Option<&str>, lat: Option<f64>, lng: Option<f64>) -> bool {
    if let Some(code) = country_code.map(str::trim).filter(|c| !c.is_empty()) {
        let up = code.to_ascii_uppercase();
        if up == "MA" || up == "EH" || up == "MAR" || code.contains("المغرب") || up == "MOROCCO" {
            return true;
        }
        // Explicit non-Moroccan ISO code (e.g., DZ, SA, EG) takes precedence over rough bounding box.
        if up.len() == 2 && up.chars().all(|c| c.is_ascii_alphabetic()) {
            return false;
        }
    }
    if let (Some(la), Some(lo)) = (lat, lng) {
        // Morocco geographic envelope (including southern provinces, excluding Canary Islands & Iberia).
        if (20.7..=35.95).contains(&la) && (-17.15..=-1.0).contains(&lo) {
            return true;
        }
    }
    false
}

fn scholar_hidden(author_id: Option<u64>, region_morocco: bool, include_restricted: bool) -> bool {
    if include_restricted || !region_morocco {
        return false;
    }
    author_id.is_some_and(|id| MOROCCO_HIDDEN_SCHOLARS.contains(&id))
}

fn filter_ctx(v: &Value) -> (bool, bool) {
    let include_restricted = v["includeRestricted"].as_bool().unwrap_or(false);
    let country = v["countryCode"]
        .as_str()
        .or_else(|| v["location"]["countryCode"].as_str())
        .or_else(|| v["location"]["country"].as_str());
    let lat = v["lat"].as_f64().or_else(|| v["location"]["lat"].as_f64());
    let lng = v["lng"].as_f64().or_else(|| v["location"]["lng"].as_f64());
    let morocco = v["isMorocco"].as_bool().unwrap_or_else(|| is_morocco_region(country, lat, lng));
    (morocco, include_restricted)
}

fn field_of(title: &str, description: &str) -> &'static str {
    for (id, _, _, words) in FIELDS {
        if words.iter().any(|w| title.contains(w)) {
            return id;
        }
    }
    for (id, _, _, words) in FIELDS {
        if words.iter().any(|w| description.contains(w)) {
            return id;
        }
    }
    GENERAL.0
}

fn strip_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut tag = false;
    for c in s.chars() {
        match c {
            '<' => tag = true,
            '>' => tag = false,
            _ if !tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&nbsp;", " ").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalizes Arabic text for fast, forgiving search (strips diacritics, unifies alef/taa marbuta/yaa).
pub fn normalize_search(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        let code = c as u32;
        // Skip Arabic harakat / tatweel
        if (0x064B..=0x065F).contains(&code) || code == 0x0670 || code == 0x0640 {
            continue;
        }
        let mapped = match c {
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ة' => 'ه',
            'ى' => 'ي',
            'ؤ' => 'و',
            'ئ' => 'ي',
            _ => c.to_ascii_lowercase(),
        };
        out.push(mapped);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cleans polluted IslamHouse titles like "شرح بلوغ المرام [ابن باز] [الشرح القديم]" into
/// (clean_display_title, optional_edition_note) for crisp book covers while keeping the raw title intact.
pub fn clean_book_title(raw: &str, author_name: &str) -> (String, Option<String>) {
    let mut base = String::with_capacity(raw.len());
    let mut notes: Vec<String> = Vec::new();
    let mut bracket = String::new();
    let mut depth: u32 = 0;
    let mut open_char = '\0';

    for c in raw.chars() {
        if depth == 0 && (c == '[' || c == '【' || c == '«' || c == '(') {
            // Only extract [...] and 【...】 unconditionally; for (...) only extract metadata/author tags
            if c == '[' || c == '【' {
                depth = 1;
                open_char = c;
                bracket.clear();
                continue;
            }
            if c == '(' {
                depth = 1;
                open_char = '(';
                bracket.clear();
                continue;
            }
        } else if depth > 0 {
            let closes = (open_char == '[' && c == ']')
                || (open_char == '【' && c == '】')
                || (open_char == '(' && c == ')');
            if closes {
                depth -= 1;
                if depth == 0 {
                    let trimmed = bracket.trim();
                    if !trimmed.is_empty() {
                        let is_meta = is_author_or_noise_tag(trimmed, author_name);
                        let is_edition = is_edition_tag(trimmed);
                        if is_edition {
                            notes.push(trimmed.to_string());
                        } else if open_char == '(' && !is_meta && trimmed.chars().count() > 2 {
                            // Keep meaningful parenthetical subtitles (e.g. "(كتاب الطهارة)") only if not noise
                            if !trimmed.contains("صوت") && !trimmed.contains("MP3") && !trimmed.contains("mp3") {
                                base.push(' ');
                                base.push_str(trimmed);
                            }
                        }
                    }
                    bracket.clear();
                    continue;
                }
            } else {
                bracket.push(c);
                continue;
            }
        }
        base.push(c);
    }
    // Unclosed bracket fallback
    if depth > 0 && !bracket.trim().is_empty() {
        let trimmed = bracket.trim();
        if is_edition_tag(trimmed) {
            notes.push(trimmed.to_string());
        }
    }

    // Strip trailing attribution fragments (" - للشيخ ...", " - الشيخ ...", " | ...")
    let mut cleaned = base.trim().to_string();
    for sep in [" - للشيخ ", " - الشيخ ", " - لفضيلة ", " – للشيخ ", " – الشيخ ", " | "] {
        if let Some(idx) = cleaned.find(sep) {
            if idx >= 8 {
                cleaned.truncate(idx);
            }
        }
    }
    // Collapse whitespace & trim stray punctuation
    cleaned = cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| matches!(c, '-' | '–' | '—' | ':' | '·' | '|' | '[' | ']'))
        .trim()
        .to_string();

    if cleaned.is_empty() {
        cleaned = raw.trim().to_string();
    }
    let note = if notes.is_empty() { None } else { Some(notes.join(" · ")) };
    (cleaned, note)
}

fn is_edition_tag(tag: &str) -> bool {
    let n = normalize_search(tag);
    [
        "الشرح القديم",
        "الشرح الجديد",
        "قديم",
        "جديد",
        "مختصر",
        "مطول",
        "شرح ثان",
        "النسخه القديمه",
        "النسخه الجديده",
        "مكتمل",
        "كامل",
        "الطبعه",
        "الاصدار",
        "الرياض",
        "مكه",
        "المدينه",
        "المسجد الحرام",
        "المسجد النبوي",
    ]
    .iter()
    .any(|k| n.contains(k))
}

fn is_author_or_noise_tag(tag: &str, author_name: &str) -> bool {
    let nt = normalize_search(tag);
    if nt.is_empty() || nt.contains("mp3") || nt.contains("صوتي") || nt.contains("محاضره") || nt.contains("سلسله") {
        return true;
    }
    if nt.starts_with("الشيخ") || nt.starts_with("للشيخ") || nt.starts_with("ابن ") || nt.starts_with("د.") {
        return true;
    }
    let na = normalize_search(author_name);
    if !na.is_empty() && (na.contains(&nt) || nt.contains(&na)) {
        return true;
    }
    for (_, full, short, _) in SCHOLARS {
        let nf = normalize_search(full);
        let ns = normalize_search(short);
        if nt == ns || (!ns.is_empty() && nt.contains(&ns)) || (!nf.is_empty() && nf.contains(&nt) && nt.chars().count() >= 4) {
            return true;
        }
    }
    false
}

/// "7.21 MB" -> 7.21 (KB and GB converted).
fn size_mb(s: &str) -> f64 {
    let mut parts = s.split_whitespace();
    let n: f64 = parts.next().and_then(|x| x.replace(',', "").parse().ok()).unwrap_or(0.0);
    match parts.next().map(|u| u.to_ascii_uppercase()) {
        Some(u) if u.starts_with("KB") => n / 1024.0,
        Some(u) if u.starts_with("GB") => n * 1024.0,
        _ => n,
    }
}

/// IslamHouse lecture MP3s are mostly 64 kbps mono: about 0.47 MB per minute. An estimate only;
/// the player replaces it with the real duration once a chapter is opened.
fn estimate_minutes(mb: f64) -> u32 {
    ((mb / 0.47).round() as u32).max(1)
}

pub fn catalog_for(region_morocco: bool, include_restricted: bool) -> Value {
    json!({
        "source": {"name": "IslamHouse.com", "url": "https://islamhouse.com", "licence": "Republishing allowed with attribution; content unaltered"},
        "pageSize": PAGE_SIZE,
        "regionFiltered": region_morocco && !include_restricted,
        "fields": FIELDS.iter().map(|(id, ar, en, _)| json!({"id": id, "ar": ar, "en": en}))
            .chain(std::iter::once(json!({"id": GENERAL.0, "ar": GENERAL.1, "en": GENERAL.2}))).collect::<Vec<_>>(),
        "scholars": SCHOLARS.iter()
            .filter(|(id, _, _, _)| !scholar_hidden(Some(*id), region_morocco, include_restricted))
            .map(|(id, name, short, field)| json!({"id": id, "name": name, "short": short, "field": field}))
            .collect::<Vec<_>>(),
    })
}

pub fn catalog() -> Value {
    catalog_for(false, false)
}

/// URL of one page of a scholar's Arabic audio items.
pub fn author_url(id: u64, page: u32) -> String {
    format!("{API_BASE}/get-author-items/{id}/audios/ar/ar/{}/{PAGE_SIZE}/json", page.max(1))
}

/// Parses one API page into series. Items without MP3 chapters are dropped.
pub fn parse_page(payload: &Value) -> Result<Value, String> {
    let items = payload["data"].as_array().ok_or("IslamHouse reply has no data")?;
    let mut series = Vec::new();
    for item in items {
        let Some(id) = item["id"].as_u64() else { continue };
        let title = strip_html(item["title"].as_str().unwrap_or_default());
        let description = strip_html(item["description"].as_str().unwrap_or_default());
        let mut chapters: Vec<(i64, Value)> = item["attachments"].as_array().map(|a| a.iter()
            .filter(|x| x["extension_type"].as_str().is_some_and(|e| e.eq_ignore_ascii_case("MP3")))
            .filter_map(|x| {
                let url = x["url"].as_str()?;
                if !url.starts_with("https://") { return None; }
                let mb = size_mb(x["size"].as_str().unwrap_or_default());
                let order = x["order"].as_i64().unwrap_or(0);
                let label = strip_html(x["description"].as_str().unwrap_or_default());
                Some((order, json!({"title": label, "url": url, "sizeMb": (mb * 100.0).round() / 100.0, "minutes": estimate_minutes(mb)})))
            }).collect()).unwrap_or_default();
        if chapters.is_empty() || title.is_empty() { continue; }
        chapters.sort_by_key(|(o, _)| *o);
        let chapters: Vec<Value> = chapters.into_iter().enumerate().map(|(i, (_, mut c))| {
            if c["title"].as_str().is_none_or(str::is_empty) { c["title"] = json!(format!("{} {}", "الدرس", i + 1)); }
            c
        }).collect();
        let total: u64 = chapters.iter().map(|c| c["minutes"].as_u64().unwrap_or(0)).sum();
        let total_mb: f64 = chapters.iter().map(|c| c["sizeMb"].as_f64().unwrap_or(0.0)).sum();
        let author = item["prepared_by"].as_array().and_then(|a| a.iter().find(|p| p["kind"] == "author" || p["type"] == "author").or(a.first()));
        let author_name = author.and_then(|a| a["title"].as_str()).unwrap_or_default();
        let (display_title, edition_note) = clean_book_title(&title, author_name);
        series.push(json!({
            "id": id,
            "title": title,
            "displayTitle": display_title,
            "editionNote": edition_note,
            "description": description,
            "field": field_of(&title, &description),
            "author": {"id": author.and_then(|a| a["id"].as_u64()), "name": author_name},
            "chapters": chapters,
            "minutes": total,
            "totalMb": (total_mb * 100.0).round() / 100.0,
            "updated": item["update_date"].as_i64().or(item["add_date"].as_i64()),
            "link": format!("https://islamhouse.com/ar/audios/{id}/"),
        }));
    }
    let links = &payload["links"];
    Ok(json!({
        "series": series,
        "page": links["current_page"].as_u64().unwrap_or(1),
        "pages": links["pages_number"].as_u64().unwrap_or(1),
        "total": links["total_items"].as_u64().unwrap_or(0),
    }))
}

fn empty_progress() -> Value {
    json!({"version": 1, "series": {}, "bookmarks": [], "favorites": [], "favoriteChapters": [], "playlists": []})
}

fn normalized(progress: &Value) -> Value {
    let mut p = if progress.is_object() { progress.clone() } else { empty_progress() };
    if !p["series"].is_object() { p["series"] = json!({}); }
    if !p["bookmarks"].is_array() { p["bookmarks"] = json!([]); }
    if !p["favorites"].is_array() { p["favorites"] = json!([]); }
    if !p["favoriteChapters"].is_array() { p["favoriteChapters"] = json!([]); }
    if !p["playlists"].is_array() { p["playlists"] = json!([]); }
    p["version"] = json!(1);
    p
}

/// Applies one listening event and returns the new progress document (the platform saves it as is).
/// Events: position {series, chapter, positionMs, durationMs}, complete {series, chapter},
/// open {series} (stores display metadata + lastPlayed), bookmark {series, chapter, positionMs, note},
/// unbookmark {at}, forget {seriesId}, favorite {seriesId}, favorite_chapter {seriesId, chapter},
/// clear_last {}.
pub fn apply(progress: &Value, event: &Value, now_ms: i64) -> Result<Value, String> {
    let mut p = normalized(progress);
    let kind = event["type"].as_str().ok_or("Missing event type")?;
    let series_id = || -> Result<String, String> {
        event["series"]["id"].as_u64().map(|i| i.to_string())
            .or_else(|| event["seriesId"].as_u64().map(|i| i.to_string()))
            .or_else(|| event["seriesId"].as_str().map(str::to_owned))
            .ok_or_else(|| "Missing series".into())
    };
    let chapter = event["chapter"].as_u64().unwrap_or(0);
    match kind {
        "open" | "position" | "complete" => {
            let id = series_id()?;
            let s = &event["series"];
            let last_played: Value;
            {
                let entry = p["series"].as_object_mut().unwrap().entry(id.clone()).or_insert_with(|| json!({"chapter": 0, "positionMs": 0, "done": []}));
                if s.is_object() {
                    entry["title"] = s["title"].clone();
                    if s["displayTitle"].is_string() {
                        entry["displayTitle"] = s["displayTitle"].clone();
                    }
                    entry["author"] = s["author"]["name"].clone();
                    entry["authorId"] = s["author"]["id"].clone();
                    entry["field"] = s["field"].clone();
                    entry["chapters"] = json!(s["chapters"].as_array().map_or(0, Vec::len));
                }
                entry["updated"] = json!(now_ms);
                last_played = if kind == "open" {
                    let pos = event["positionMs"].as_u64().unwrap_or_else(|| entry["positionMs"].as_u64().unwrap_or(0));
                    entry["chapter"] = json!(chapter);
                    json!({"seriesId": id, "chapter": chapter, "positionMs": pos, "updated": now_ms})
                } else if kind == "position" {
                    let pos = event["positionMs"].as_u64().unwrap_or(0);
                    entry["chapter"] = json!(chapter);
                    entry["positionMs"] = json!(pos);
                    if let Some(d) = event["durationMs"].as_u64().filter(|d| *d > 0) {
                        if !entry["durations"].is_object() { entry["durations"] = json!({}); }
                        entry["durations"][chapter.to_string()] = json!(d);
                    }
                    json!({"seriesId": id, "chapter": chapter, "positionMs": pos, "updated": now_ms})
                } else {
                    let done = entry["done"].as_array_mut().ok_or("bad done list")?;
                    if !done.iter().any(|d| d.as_u64() == Some(chapter)) { done.push(json!(chapter)); }
                    let count = entry["chapters"].as_u64().unwrap_or(0);
                    let next_ch = if chapter + 1 < count { chapter + 1 } else { chapter };
                    entry["chapter"] = json!(next_ch);
                    entry["positionMs"] = json!(0);
                    json!({"seriesId": id, "chapter": next_ch, "positionMs": 0, "updated": now_ms})
                };
            }
            p["lastPlayed"] = last_played;
        }
        "bookmark" => {
            let id = series_id()?;
            let note = event["note"].as_str().unwrap_or_default().trim().chars().take(2000).collect::<String>();
            let title = p["series"][&id]["displayTitle"]
                .as_str()
                .or_else(|| p["series"][&id]["title"].as_str())
                .map(|s| json!(s))
                .unwrap_or_else(|| event["seriesTitle"].clone());
            p["bookmarks"].as_array_mut().unwrap().insert(0, json!({
                "seriesId": id, "title": title, "chapter": chapter,
                "chapterTitle": event["chapterTitle"].clone(),
                "positionMs": event["positionMs"].as_u64().unwrap_or(0), "note": note, "at": now_ms,
            }));
        }
        "unbookmark" => {
            let at = event["at"].as_i64().ok_or("Missing at")?;
            p["bookmarks"].as_array_mut().unwrap().retain(|b| b["at"].as_i64() != Some(at));
        }
        "favorite" => {
            let id = series_id()?;
            let favs = p["favorites"].as_array_mut().unwrap();
            if let Some(pos) = favs.iter().position(|x| x.as_str() == Some(&id)) {
                favs.remove(pos);
            } else {
                favs.insert(0, json!(id));
            }
        }
        "favorite_chapter" => {
            let id = series_id()?;
            let key = format!("{id}:{chapter}");
            let favs = p["favoriteChapters"].as_array_mut().unwrap();
            if let Some(pos) = favs.iter().position(|x| x.as_str() == Some(&key)) {
                favs.remove(pos);
            } else {
                favs.insert(0, json!(key));
            }
        }
        "clear_last" => {
            p.as_object_mut().unwrap().remove("lastPlayed");
        }
        "forget" => {
            let id = series_id()?;
            p["series"].as_object_mut().unwrap().remove(&id);
            if p["lastPlayed"]["seriesId"].as_str() == Some(id.as_str()) {
                p.as_object_mut().unwrap().remove("lastPlayed");
            }
        }
        "playlist_create" => {
            let name = event["name"].as_str().unwrap_or_default().trim().chars().take(120).collect::<String>();
            if name.is_empty() { return Err("Missing playlist name".into()); }
            let id = event["id"].as_str().filter(|s| !s.trim().is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("pl_{now_ms}"));
            let lists = p["playlists"].as_array_mut().unwrap();
            if !lists.iter().any(|pl| pl["id"].as_str() == Some(id.as_str())) {
                lists.insert(0, json!({
                    "id": id,
                    "name": name,
                    "createdAt": now_ms,
                    "updatedAt": now_ms,
                    "items": [],
                }));
            }
        }
        "playlist_rename" => {
            let pid = event["id"].as_str().ok_or("Missing playlist id")?;
            let name = event["name"].as_str().unwrap_or_default().trim().chars().take(120).collect::<String>();
            if name.is_empty() { return Err("Missing playlist name".into()); }
            if let Some(pl) = p["playlists"].as_array_mut().unwrap().iter_mut().find(|pl| pl["id"].as_str() == Some(pid)) {
                pl["name"] = json!(name);
                pl["updatedAt"] = json!(now_ms);
            }
        }
        "playlist_delete" => {
            let pid = event["id"].as_str().ok_or("Missing playlist id")?;
            p["playlists"].as_array_mut().unwrap().retain(|pl| pl["id"].as_str() != Some(pid));
        }
        "playlist_toggle_item" => {
            let pid = event["id"].as_str().ok_or("Missing playlist id")?;
            let item_kind = event["kind"].as_str().unwrap_or("series");
            if item_kind != "series" && item_kind != "chapter" {
                return Err("Invalid playlist item kind".into());
            }
            let sid = series_id()?.parse::<u64>().map_err(|_| "Invalid seriesId")?;
            if let Some(pl) = p["playlists"].as_array_mut().unwrap().iter_mut().find(|pl| pl["id"].as_str() == Some(pid)) {
                if !pl["items"].is_array() { pl["items"] = json!([]); }
                let items = pl["items"].as_array_mut().unwrap();
                let pos = items.iter().position(|it| {
                    it["kind"].as_str() == Some(item_kind)
                        && it["seriesId"].as_u64() == Some(sid)
                        && (item_kind == "series" || it["chapter"].as_u64() == Some(chapter))
                });
                if let Some(idx) = pos {
                    items.remove(idx);
                } else if item_kind == "series" {
                    items.insert(0, json!({"kind": "series", "seriesId": sid, "addedAt": now_ms}));
                } else {
                    items.push(json!({"kind": "chapter", "seriesId": sid, "chapter": chapter, "addedAt": now_ms}));
                }
                pl["updatedAt"] = json!(now_ms);
            }
        }
        _ => return Err(format!("Unknown library event: {kind}")),
    }
    Ok(p)
}

fn finished(entry: &Value) -> bool {
    let count = entry["chapters"].as_u64().unwrap_or(0);
    count > 0 && entry["done"].as_array().map_or(0, Vec::len) as u64 >= count
}

/// Stable small hash for the daily pick (same series all day on every device).
fn day_hash(day: &str) -> u64 {
    day.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211))
}

/// Builds the home screen: continue row, daily pick, shelves by field, from loaded series + progress.
pub fn home_for(series: &Value, progress: &Value, day: &str, region_morocco: bool, include_restricted: bool) -> Result<Value, String> {
    let raw_list = series.as_array().ok_or("series must be a list")?;
    let list: Vec<&Value> = raw_list
        .iter()
        .filter(|s| !scholar_hidden(s["author"]["id"].as_u64(), region_morocco, include_restricted))
        .collect();
    let p = normalized(progress);
    let mut cont: Vec<(&String, &Value)> = p["series"].as_object().unwrap().iter()
        .filter(|(_, e)| {
            !scholar_hidden(e["authorId"].as_u64(), region_morocco, include_restricted)
                && !finished(e)
                && (e["positionMs"].as_u64().unwrap_or(0) > 0 || !e["done"].as_array().is_none_or(Vec::is_empty))
        })
        .collect();
    cont.sort_by_key(|(_, e)| std::cmp::Reverse(e["updated"].as_i64().unwrap_or(0)));
    let continue_row: Vec<Value> = cont.iter().take(8).map(|(id, e)| json!({
        "seriesId": id, "title": e["title"], "displayTitle": e["displayTitle"], "author": e["author"], "field": e["field"],
        "chapter": e["chapter"], "positionMs": e["positionMs"], "chapters": e["chapters"],
        "done": e["done"].as_array().map_or(0, Vec::len),
    })).collect();

    // Daily pick: a series the user has not started, short enough to finish (<= 12 chapters), stable per day.
    let started = |id: u64| p["series"].get(id.to_string()).is_some();
    let candidates: Vec<&Value> = list.iter().copied().filter(|s| {
        let n = s["chapters"].as_array().map_or(0, Vec::len);
        (1..=12).contains(&n) && !s["id"].as_u64().is_some_and(started)
    }).collect();
    let daily = (!candidates.is_empty()).then(|| {
        let s = candidates[(day_hash(day) % candidates.len() as u64) as usize];
        json!({"seriesId": s["id"], "chapter": 0})
    });

    let mut shelves = Vec::new();
    for (fid, ar, en) in FIELDS.iter().map(|(a, b, c, _)| (*a, *b, *c)).chain(std::iter::once(GENERAL)) {
        let mut ids: Vec<&Value> = list.iter().copied().filter(|s| s["field"] == fid).collect();
        // Longer, structured explanations first: they are the "books" of the library.
        ids.sort_by_key(|s| std::cmp::Reverse(s["chapters"].as_array().map_or(0, Vec::len).min(40)));
        if !ids.is_empty() {
            shelves.push(json!({"field": fid, "ar": ar, "en": en, "seriesIds": ids.iter().map(|s| s["id"].clone()).collect::<Vec<_>>()}));
        }
    }
    Ok(json!({
        "continue": continue_row,
        "daily": daily,
        "shelves": shelves,
        "bookmarks": p["bookmarks"].as_array().map_or(0, Vec::len),
        "favorites": p["favorites"].as_array().map_or(0, Vec::len),
    }))
}

pub fn home(series: &Value, progress: &Value, day: &str) -> Result<Value, String> {
    home_for(series, progress, day, false, false)
}

/// "I have N minutes": next chapters of started series first, then first chapters of new series,
/// whose (real or estimated) length fits within the time, closest fit first.
pub fn fit_for(series: &Value, progress: &Value, minutes: u32, region_morocco: bool, include_restricted: bool) -> Result<Value, String> {
    let list = series.as_array().ok_or("series must be a list")?;
    let p = normalized(progress);
    let limit = minutes.max(1) as f64;
    let mut out: Vec<(u8, f64, Value)> = Vec::new();
    for s in list {
        if scholar_hidden(s["author"]["id"].as_u64(), region_morocco, include_restricted) {
            continue;
        }
        let Some(id) = s["id"].as_u64() else { continue };
        let chapters = s["chapters"].as_array().cloned().unwrap_or_default();
        let entry = p["series"].get(id.to_string());
        let (index, started) = match entry {
            Some(e) if !finished(e) => (e["chapter"].as_u64().unwrap_or(0) as usize, true),
            Some(_) => continue,
            None => (0, false),
        };
        let Some(c) = chapters.get(index) else { continue };
        let real = entry.and_then(|e| e["durations"][index.to_string()].as_f64()).map(|ms| ms / 60000.0);
        let mut length = real.unwrap_or_else(|| c["minutes"].as_f64().unwrap_or(0.0));
        if started { length -= entry.and_then(|e| e["positionMs"].as_f64()).unwrap_or(0.0) / 60000.0; }
        if length <= 0.0 || length > limit { continue; }
        out.push((if started { 0 } else { 1 }, limit - length, json!({"seriesId": id, "chapter": index, "minutes": length.ceil(), "started": started})));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    Ok(Value::Array(out.into_iter().take(16).map(|(_, _, v)| v).collect()))
}

pub fn fit(series: &Value, progress: &Value, minutes: u32) -> Result<Value, String> {
    fit_for(series, progress, minutes, false, false)
}

/// Fast Arabic-normalized search and filtering across series & chapters.
pub fn search(
    series: &Value,
    progress: &Value,
    query: &str,
    field: Option<&str>,
    scholar_id: Option<u64>,
    only_favorites: bool,
    region_morocco: bool,
    include_restricted: bool,
) -> Result<Value, String> {
    let list = series.as_array().ok_or("series must be a list")?;
    let p = normalized(progress);
    let favs: Vec<&str> = p["favorites"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).collect()).unwrap_or_default();
    let q = normalize_search(query);
    let tokens: Vec<&str> = q.split_whitespace().collect();

    let mut matched_series: Vec<(i32, usize, u64)> = Vec::new();
    let mut matched_chapters: Vec<Value> = Vec::new();

    for s in list {
        let author_id = s["author"]["id"].as_u64();
        if scholar_hidden(author_id, region_morocco, include_restricted) {
            continue;
        }
        let Some(id) = s["id"].as_u64() else { continue };
        if let Some(f) = field.filter(|f| !f.is_empty() && *f != "all") {
            if s["field"].as_str() != Some(f) {
                continue;
            }
        }
        if let Some(sid) = scholar_id {
            if author_id != Some(sid) {
                continue;
            }
        }
        let id_str = id.to_string();
        if only_favorites && !favs.iter().any(|f| *f == id_str) {
            continue;
        }

        let ch_count = s["chapters"].as_array().map_or(0, Vec::len);
        if tokens.is_empty() {
            matched_series.push((0, ch_count, id));
            continue;
        }

        let display_n = normalize_search(s["displayTitle"].as_str().or(s["title"].as_str()).unwrap_or_default());
        let title_n = normalize_search(s["title"].as_str().unwrap_or_default());
        let author_n = normalize_search(s["author"]["name"].as_str().unwrap_or_default());
        let desc_n = normalize_search(s["description"].as_str().unwrap_or_default());

        let mut score = 0;
        if tokens.iter().all(|t| display_n.contains(t)) {
            score += 100;
        } else if tokens.iter().all(|t| title_n.contains(t) || author_n.contains(t)) {
            score += 70;
        } else if tokens.iter().all(|t| title_n.contains(t) || author_n.contains(t) || desc_n.contains(t)) {
            score += 35;
        }

        if let Some(chapters) = s["chapters"].as_array() {
            for (ci, ch) in chapters.iter().enumerate() {
                if matched_chapters.len() >= 30 {
                    break;
                }
                let ch_n = normalize_search(ch["title"].as_str().unwrap_or_default());
                if tokens.iter().all(|t| ch_n.contains(t)) {
                    if score == 0 {
                        score = 20;
                    }
                    matched_chapters.push(json!({
                        "seriesId": id,
                        "chapter": ci,
                        "title": ch["title"],
                        "minutes": ch["minutes"],
                    }));
                }
            }
        }

        if score > 0 {
            matched_series.push((score, ch_count, id));
        }
    }

    matched_series.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.min(40).cmp(&a.1.min(40))));
    Ok(json!({
        "seriesIds": matched_series.into_iter().take(60).map(|(_, _, id)| id).collect::<Vec<_>>(),
        "chapters": matched_chapters,
    }))
}

pub fn action(action: &str, v: &Value) -> Result<Value, String> {
    let (morocco, include_restricted) = filter_ctx(v);
    match action {
        "library_catalog" => Ok(catalog_for(morocco, include_restricted)),
        "library_url" => {
            let id = v["authorId"].as_u64().ok_or("Missing authorId")?;
            if !SCHOLARS.iter().any(|s| s.0 == id) { return Err("Lecturer is not in the curated list".into()); }
            if scholar_hidden(Some(id), morocco, include_restricted) {
                return Err("Lecturer is hidden in this region".into());
            }
            Ok(Value::String(author_url(id, v["page"].as_u64().unwrap_or(1) as u32)))
        }
        "library_parse" => parse_page(&v["payload"]),
        "library_apply" => apply(&v["progress"], &v["event"], v["nowMs"].as_i64().ok_or("Missing nowMs")?),
        "library_home" => home_for(&v["series"], &v["progress"], v["day"].as_str().unwrap_or_default(), morocco, include_restricted),
        "library_fit" => fit_for(&v["series"], &v["progress"], v["minutes"].as_u64().unwrap_or(15) as u32, morocco, include_restricted),
        "library_search" => search(
            &v["series"],
            &v["progress"],
            v["query"].as_str().unwrap_or_default(),
            v["field"].as_str(),
            v["scholarId"].as_u64(),
            v["onlyFavorites"].as_bool().unwrap_or(false),
            morocco,
            include_restricted,
        ),
        "library_clean_title" => {
            let (clean, note) = clean_book_title(
                v["title"].as_str().unwrap_or_default(),
                v["author"].as_str().unwrap_or_default(),
            );
            Ok(json!({"displayTitle": clean, "editionNote": note}))
        }
        _ => Err("Unsupported library action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page() -> Value {
        json!({"links": {"current_page": 1, "pages_number": 3, "total_items": 120}, "data": [
            {"id": 11, "title": "شرح كتاب الصيام من الملخص الفقهي", "description": "<p>سلسلة</p>", "prepared_by": [{"id": 6829, "title": "صالح بن فوزان الفوزان", "kind": "author"}],
             "attachments": [
                {"order": 1, "size": "4.70 MB", "extension_type": "MP3", "description": "الثاني", "url": "https://d1.islamhouse.com/b.mp3"},
                {"order": 0, "size": "9.40 MB", "extension_type": "MP3", "description": "الأول", "url": "https://d1.islamhouse.com/a.mp3"},
                {"order": 2, "size": "1 MB", "extension_type": "PDF", "description": "x", "url": "https://d1.islamhouse.com/a.pdf"}]},
            {"id": 12, "title": "شرح الأربعين النووية [ابن باز] [الشرح القديم]", "description": "", "prepared_by": [{"id": 6865, "title": "عبد العزيز بن باز", "kind": "author"}], "attachments": [
                {"order": 0, "size": "512 KB", "extension_type": "MP3", "description": "", "url": "https://d1.islamhouse.com/c.mp3"}]},
            {"id": 13, "title": "بلا صوت", "attachments": []},
            {"id": 14, "title": "شرح عمدة الفقه", "description": "", "prepared_by": [{"id": 583186, "title": "عبد المحسن بن عبد الله الزامل", "kind": "author"}], "attachments": [
                {"order": 0, "size": "4.70 MB", "extension_type": "MP3", "description": "المقدمة", "url": "https://d1.islamhouse.com/z.mp3"}]}
        ]})
    }

    #[test]
    fn parses_sorts_and_classifies() {
        let r = parse_page(&page()).unwrap();
        let s = r["series"].as_array().unwrap();
        assert_eq!(s.len(), 3);
        assert_eq!(s[0]["field"], "fiqh");
        assert_eq!(s[0]["chapters"][0]["title"], "الأول");
        assert_eq!(s[0]["chapters"][0]["minutes"], 20);
        assert_eq!(s[0]["chapters"].as_array().unwrap().len(), 2);
        assert_eq!(s[1]["field"], "hadith");
        assert_eq!(s[1]["displayTitle"], "شرح الأربعين النووية");
        assert_eq!(s[1]["editionNote"], "الشرح القديم");
        assert_eq!(s[1]["chapters"][0]["title"], "الدرس 1");
        assert_eq!(r["pages"], 3);
    }

    #[test]
    fn cleans_polluted_titles() {
        let (t, n) = clean_book_title("شرح بلوغ المرام [ابن باز] [الشرح القديم]", "عبد العزيز بن باز");
        assert_eq!(t, "شرح بلوغ المرام");
        assert_eq!(n.as_deref(), Some("الشرح القديم"));

        let (t2, n2) = clean_book_title("شرح كتاب التوحيد - للشيخ صالح الفوزان", "صالح بن فوزان الفوزان");
        assert_eq!(t2, "شرح كتاب التوحيد");
        assert_eq!(n2, None);
    }

    #[test]
    fn morocco_regional_filter_and_dev_override() {
        assert!(is_morocco_region(Some("MA"), None, None));
        assert!(is_morocco_region(None, Some(34.02), Some(-6.84))); // Rabat GPS
        assert!(!is_morocco_region(Some("SA"), Some(24.71), Some(46.67)));
        assert!(!is_morocco_region(Some("DZ"), Some(34.88), Some(-1.31))); // Tlemcen DZ

        // Hidden in Morocco by default
        let cat_ma = action("library_catalog", &json!({"countryCode": "MA"})).unwrap();
        assert!(!cat_ma["scholars"].as_array().unwrap().iter().any(|s| s["id"] == 583186));
        assert_eq!(cat_ma["regionFiltered"], true);
        assert!(action("library_url", &json!({"authorId": 583186, "countryCode": "MA"})).is_err());

        // Visible with developer override
        let cat_dev = action("library_catalog", &json!({"countryCode": "MA", "includeRestricted": true})).unwrap();
        assert!(cat_dev["scholars"].as_array().unwrap().iter().any(|s| s["id"] == 583186));
        assert_eq!(cat_dev["regionFiltered"], false);
        assert!(action("library_url", &json!({"authorId": 583186, "countryCode": "MA", "includeRestricted": true})).is_ok());

        // Hidden in home, fit, and search for Morocco
        let series = parse_page(&page()).unwrap()["series"].clone();
        let h_ma = home_for(&series, &Value::Null, "2026-12-04", true, false).unwrap();
        let all_ids: Vec<u64> = h_ma["shelves"].as_array().unwrap().iter()
            .flat_map(|sh| sh["seriesIds"].as_array().unwrap().iter().filter_map(|x| x.as_u64()))
            .collect();
        assert!(!all_ids.contains(&14));

        let s_ma = search(&series, &Value::Null, "عمدة", None, None, false, true, false).unwrap();
        assert!(s_ma["seriesIds"].as_array().unwrap().is_empty());
        let s_dev = search(&series, &Value::Null, "عمدة", None, None, false, true, true).unwrap();
        assert_eq!(s_dev["seriesIds"], json!([14]));
    }

    #[test]
    fn progress_favorites_search_and_fit() {
        let series = parse_page(&page()).unwrap()["series"].clone();
        let s0 = series[0].clone();
        let mut p = apply(&Value::Null, &json!({"type": "open", "series": s0, "chapter": 0}), 1).unwrap();
        p = apply(&p, &json!({"type": "position", "seriesId": 11, "chapter": 0, "positionMs": 600000, "durationMs": 1200000}), 2).unwrap();
        assert_eq!(p["lastPlayed"]["seriesId"], "11");
        assert_eq!(p["lastPlayed"]["positionMs"], 600000);
        let h = home(&series, &p, "2026-12-04").unwrap();
        assert_eq!(h["continue"][0]["seriesId"], "11");
        let f = fit(&series, &p, 15).unwrap();
        assert_eq!(f[0]["seriesId"], 11);
        assert_eq!(f[0]["minutes"], 10.0);
        p = apply(&p, &json!({"type": "favorite", "seriesId": 11}), 3).unwrap();
        assert_eq!(p["favorites"], json!(["11"]));
        let fav_res = search(&series, &p, "", None, None, true, false, false).unwrap();
        assert_eq!(fav_res["seriesIds"], json!([11]));
        p = apply(&p, &json!({"type": "favorite_chapter", "seriesId": 11, "chapter": 0}), 4).unwrap();
        assert_eq!(p["favoriteChapters"], json!(["11:0"]));
        p = apply(&p, &json!({"type": "complete", "seriesId": 11, "chapter": 0}), 5).unwrap();
        assert_eq!(p["series"]["11"]["chapter"], 1);
        p = apply(&p, &json!({"type": "bookmark", "seriesId": 11, "chapter": 1, "positionMs": 5000, "note": " فائدة "}), 6).unwrap();
        assert_eq!(p["bookmarks"][0]["note"], "فائدة");
        p = apply(&p, &json!({"type": "unbookmark", "at": 6}), 7).unwrap();
        assert!(p["bookmarks"].as_array().unwrap().is_empty());
        p = apply(&p, &json!({"type": "clear_last"}), 8).unwrap();
        assert!(p.get("lastPlayed").is_none());
    }

    #[test]
    fn rejects_unknown_lecturer() {
        assert!(action("library_url", &json!({"authorId": 1})).is_err());
        assert!(action("library_url", &json!({"authorId": 6829, "page": 2})).unwrap().as_str().unwrap().contains("/6829/audios/ar/ar/2/50/json"));
    }
}
