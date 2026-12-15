//! Adhkar (Hisn al-Muslim): the groups and categories the app shows, a chapter's entries with their counts,
//! and diacritic-insensitive search across all chapters. The data is the apps' `adhkar-data.js`
//! (`{groups, chapters}`), handed over once as JSON; counting a reading is a session matter for the screen.
use serde_json::{json, Value};

use crate::search::normalize_search;

pub struct Adhkar {
    groups: Vec<Value>,
    chapters: Vec<Value>,
    /// Normalised text of every entry, by chapter, for search.
    index: Vec<Vec<String>>,
}

fn entry(e: &Value) -> Value {
    let text = |k: &str| e.get(k).and_then(Value::as_str).unwrap_or_default().replace("\r\n", "\n");
    let count = e.get("Count").and_then(Value::as_u64).filter(|c| *c > 0).unwrap_or(1);
    json!({"text": text("Text"), "count": count, "reference": text("Reference")})
}

impl Adhkar {
    pub fn load(data: &Value) -> Result<Self, String> {
        let groups = data.get("groups").and_then(Value::as_array).cloned().ok_or("Missing adhkar groups")?;
        let chapters = data.get("chapters").and_then(Value::as_array).cloned().ok_or("Missing adhkar chapters")?;
        let index = chapters
            .iter()
            .map(|c| {
                c.get("entries")
                    .and_then(Value::as_array)
                    .map(|es| es.iter().map(|e| normalize_search(e.get("Text").and_then(Value::as_str).unwrap_or_default())).collect())
                    .unwrap_or_default()
            })
            .collect();
        Ok(Self { groups, chapters, index })
    }

    fn chapter_title(&self, id: usize) -> Value {
        self.chapters.get(id).and_then(|c| c.get("title")).cloned().unwrap_or(Value::Null)
    }

    /// Groups -> categories -> chapters (id, title, number of entries), in the app's order.
    pub fn groups(&self) -> Value {
        let groups: Vec<Value> = self
            .groups
            .iter()
            .map(|g| {
                let categories: Vec<Value> = g
                    .get("categories")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|c| {
                        let chapters: Vec<Value> = c
                            .get("chapters")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_u64)
                            .map(|id| id as usize)
                            .filter(|id| *id < self.chapters.len())
                            .map(|id| json!({"id": id, "title": self.chapter_title(id), "entries": self.index[id].len()}))
                            .collect();
                        json!({"title": c["title"], "icon": c["icon"], "weight": c["weight"], "chapters": chapters})
                    })
                    .collect();
                json!({"title": g["title"], "icon": g["icon"], "weight": g["weight"], "categories": categories})
            })
            .collect();
        Value::Array(groups)
    }

    /// One chapter with its entries; `total` is the number of repetitions the whole chapter asks for.
    pub fn chapter(&self, id: usize) -> Result<Value, String> {
        let c = self.chapters.get(id).ok_or("Unknown adhkar chapter")?;
        let entries: Vec<Value> = c.get("entries").and_then(Value::as_array).into_iter().flatten().map(entry).collect();
        let total: u64 = entries.iter().filter_map(|e| e["count"].as_u64()).sum();
        Ok(json!({"id": id, "title": c["title"], "entries": entries, "total": total}))
    }

    /// Entries whose text holds every word of `query` (diacritics, alef forms and ta marbuta ignored).
    pub fn search(&self, query: &str, limit: usize) -> Value {
        let words: Vec<String> = normalize_search(query).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
        if words.is_empty() {
            return json!([]);
        }
        let mut hits = Vec::new();
        'outer: for (cid, texts) in self.index.iter().enumerate() {
            for (eid, t) in texts.iter().enumerate() {
                if words.iter().all(|w| t.contains(w.as_str())) {
                    let e = &self.chapters[cid]["entries"][eid];
                    let mut found = entry(e);
                    found["chapter"] = json!(cid);
                    found["chapterTitle"] = self.chapter_title(cid);
                    found["index"] = json!(eid);
                    hits.push(found);
                    if hits.len() >= limit {
                        break 'outer;
                    }
                }
            }
        }
        Value::Array(hits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Adhkar {
        Adhkar::load(&json!({
            "groups": [{"title": "اليومية", "icon": "daily", "weight": "primary",
                "categories": [{"title": "الصباح", "icon": "morning", "weight": "primary", "chapters": [0, 9]}]}],
            "chapters": [{"title": "أَذْكَارُ الصَّبَاحِ", "entries": [
                {"Text": "أَصْبَحْنَا وَأَصْبَحَ الْمُلْكُ لِلَّهِ", "Count": 1, "Reference": "مسلم"},
                {"Text": "سُبْحَانَ اللَّهِ وَبِحَمْدِهِ", "Count": 100, "Reference": "مسلم"}]}]
        }))
        .unwrap()
    }

    #[test]
    fn groups_skip_unknown_chapters_and_count_entries() {
        let g = sample().groups();
        let chapters = &g[0]["categories"][0]["chapters"];
        assert_eq!(chapters.as_array().unwrap().len(), 1);
        assert_eq!(chapters[0]["entries"], 2);
    }

    #[test]
    fn chapter_totals_and_search_ignore_diacritics() {
        let a = sample();
        assert_eq!(a.chapter(0).unwrap()["total"], 101);
        let hits = a.search("سبحان الله", 10);
        assert_eq!(hits.as_array().unwrap().len(), 1);
        assert_eq!(hits[0]["count"], 100);
        assert!(a.search("  ", 10).as_array().unwrap().is_empty());
    }
}
