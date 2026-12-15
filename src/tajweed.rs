//! Source-backed Hafs Tajweed knowledge and positions. No guessed rule classification.
use crate::quran::{verse_index, Edition};
use crate::search::normalize_search;
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TajweedRule {
    pub id: &'static str,
    pub family: &'static str,
    pub name_ar: &'static str,
    pub name_en: &'static str,
    pub aliases: &'static [&'static str],
    pub letters: Option<&'static str>,
    pub harakat: Option<&'static str>,
    pub definition_ar: &'static str,
    pub definition_en: &'static str,
    pub data_names: &'static [&'static str],
    pub refs: &'static [(u16, u16)],
}
include!("tajweed_data.rs");
pub fn rule_by_id(id: &str) -> Option<&'static TajweedRule> {
    TAJWEED_RULES.iter().find(|r| r.id == id)
}
pub fn lookup_rule(query: &str) -> Option<&'static TajweedRule> {
    let q = normalize_search(query);
    if q.is_empty() {
        return None;
    }
    TAJWEED_RULES.iter().find(|r| {
        [r.id, r.name_ar, r.name_en]
            .into_iter()
            .chain(r.aliases.iter().copied())
            .any(|a| normalize_search(a) == q)
    })
}
pub fn concept_of_data_rule(name: &str) -> Option<&'static TajweedRule> {
    TAJWEED_RULES
        .iter()
        .find(|r| r.data_names.iter().any(|p| name.starts_with(p)))
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AyahRule {
    pub id: &'static str,
    pub word: Option<String>,
    pub letters: Option<String>,
    pub start_utf16: Option<u16>,
    pub end_utf16: Option<u16>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TajweedError {
    UnsupportedEdition,
    InvalidAyah,
    InvalidTextOffsets,
}
fn byte_at_utf16(text: &str, target: usize) -> Option<usize> {
    let mut offset = 0;
    for (i, c) in text.char_indices() {
        if offset == target {
            return Some(i);
        }
        offset += c.len_utf16();
    }
    if offset == target {
        Some(text.len())
    } else {
        None
    }
}
fn word_around(text: &str, start: usize, end: usize) -> String {
    let a = text[..start]
        .char_indices()
        .rev()
        .find(|(_, c)| c.is_whitespace())
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    let b = text[end..]
        .char_indices()
        .find(|(_, c)| c.is_whitespace())
        .map(|(i, _)| end + i)
        .unwrap_or(text.len());
    text[a..b].split('۝').next().unwrap_or("").trim().to_owned()
}
/// Positions are UTF-16 offsets, exactly as in the JS assets. Supply the original unchanged Hafs ayah.
/// Warsh is explicitly unavailable: Hafs rules must never be applied to its different verse numbering/text.
pub fn ayah_rules(
    edition: Edition,
    surah: u16,
    ayah: u16,
    text: &str,
) -> Result<Vec<AyahRule>, TajweedError> {
    if edition != Edition::Hafs {
        return Err(TajweedError::UnsupportedEdition);
    }
    let i = verse_index(edition, surah, ayah).ok_or(TajweedError::InvalidAyah)? as usize;
    let mut out = Vec::new();
    for &(a, b, r) in &MARKS[OFFSETS[i] as usize..OFFSETS[i + 1] as usize] {
        let Some(c) = concept_of_data_rule(DATA_RULE_NAMES[r as usize]) else {
            continue;
        };
        let start = byte_at_utf16(text, a as usize).ok_or(TajweedError::InvalidTextOffsets)?;
        let end = byte_at_utf16(text, b as usize).ok_or(TajweedError::InvalidTextOffsets)?;
        out.push(AyahRule {
            id: c.id,
            word: Some(word_around(text, start, end)),
            letters: Some(text[start..end].to_owned()),
            start_utf16: Some(a),
            end_utf16: Some(b),
        });
    }
    for c in TAJWEED_RULES
        .iter()
        .filter(|c| c.refs.contains(&(surah, ayah)))
    {
        out.push(AyahRule {
            id: c.id,
            word: None,
            letters: None,
            start_utf16: None,
            end_utf16: None,
        });
    }
    Ok(out)
}
/// Compatibility helper: only unambiguous glyph markers. A generic madd glyph does NOT identify a madd category.
/// Use ayah_rules for authoritative Tajweed classification, not this helper.
pub fn detect_basic_markers(text: &str) -> Vec<&'static str> {
    let chars: Vec<_> = text.chars().collect();
    let mut out = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        let n = chars.get(i + 1);
        let n2 = chars.get(i + 2);
        if matches!(c, 'ن' | 'م')
            && (n == Some(&'ّ') || n2 == Some(&'ّ'))
            && !out.contains(&"ghunnah_mushaddadah")
        {
            out.push("ghunnah_mushaddadah");
        }
        if matches!(c, 'ق' | 'ط' | 'ب' | 'ج' | 'د')
            && matches!(n, Some('ْ' | 'ۡ'))
            && !out.contains(&"qalqalah")
        {
            out.push("qalqalah");
        }
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_knowledge_base() {
        assert_eq!(TAJWEED_RULES.len(), 32);
        for r in TAJWEED_RULES {
            assert_eq!(lookup_rule(r.id), Some(r));
            assert!(!r.definition_ar.is_empty());
            assert!(!r.definition_en.is_empty());
        }
        assert!(lookup_rule("قاعدة غير موجودة").is_none());
    }
    #[test]
    fn never_guess_madd_from_generic_marker() {
        assert!(detect_basic_markers("مَدٓ").is_empty());
    }
    #[test]
    fn reject_warsh_and_invalid_ayah() {
        assert_eq!(
            ayah_rules(Edition::Warsh, 1, 1, ""),
            Err(TajweedError::UnsupportedEdition)
        );
        assert_eq!(
            ayah_rules(Edition::Hafs, 1, 0, ""),
            Err(TajweedError::InvalidAyah)
        );
    }
    #[test]
    fn offsets_match_verse_count() {
        assert_eq!(OFFSETS.len(), 6237);
        assert_eq!(OFFSETS[6236] as usize, MARKS.len());
        for p in OFFSETS.windows(2) {
            assert!(p[0] <= p[1]);
        }
    }
}
