//! Fast Arabic & multilingual text normalization for Surah search and filtering.

/// Normalizes Arabic & Latin text for accent/diacritic-insensitive search:
/// - Lowercases Latin characters
/// - Strips Arabic diacritics (tashkeel), Quranic annotation marks and tatweel
/// - Reads the dagger alef (U+0670) as a full alef, like the Mushaf search in the app (tabaraka with dagger alef -> تبارك)
/// - Unifies alef forms (أ إ آ ٱ -> ا), ta marbuta (ة -> ه), yaa/alef maqsura (ى ئ -> ي), waw hamza (ؤ -> و)
/// - Converts Arabic-Indic (٠-٩) and Persian (۰-۹) digits to ASCII (0-9)
/// - Collapses punctuation and whitespace
pub fn normalize_search(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_space = true;

    for ch in input.chars().flat_map(|c| c.to_lowercase()) {
        // Skip Arabic diacritics & tatweel
        if matches!(
            ch,
            '\u{0610}'..='\u{061A}'
                | '\u{064B}'..='\u{065F}'
                | '\u{06D6}'..='\u{06ED}'
                | '\u{0640}'
        ) {
            continue;
        }

        let mapped = match ch {
            'أ' | 'إ' | 'آ' | 'ٱ' | '\u{0670}' => 'ا',
            'ة' => 'ه',
            'ى' | 'ئ' => 'ي',
            'ؤ' => 'و',
            '٠'..='٩' => char::from_u32('0' as u32 + (ch as u32 - '٠' as u32)).unwrap_or(ch),
            '۰'..='۹' => char::from_u32('0' as u32 + (ch as u32 - '۰' as u32)).unwrap_or(ch),
            '-' | '_' | '\'' | '`' | 'ʿ' | 'ʾ' => ' ',
            _ => ch,
        };

        if mapped.is_whitespace() {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(mapped);
            last_space = false;
        }
    }

    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Checks whether a surah (number + localized/Arabic names) matches a user query.
pub fn matches_surah(chapter: u16, names: &[&str], query: &str) -> bool {
    let q = normalize_search(query);
    if q.is_empty() {
        return true;
    }
    if chapter.to_string().contains(&q) {
        return true;
    }
    names.iter().any(|name| normalize_search(name).contains(&q))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_arabic_diacritics_and_hamza() {
        assert_eq!(normalize_search("سُورَةُ الأَعْلَى"), "سوره الاعلي");
        assert_eq!(normalize_search("الإخلاص"), normalize_search("الاخلاص"));
        assert_eq!(normalize_search("١١٤"), "114");
    }

    #[test]
    fn dagger_alef_reads_as_alef_like_the_mushaf_search() {
        assert_eq!(normalize_search("تَبَٰرَكَ"), "تبارك");
        assert_eq!(normalize_search("مَٰلِكِ"), "مالك");
        assert_eq!(normalize_search("ٱلرَّحْمَٰنِ"), "الرحمان");
    }

    #[test]
    fn matches_surah_by_number_or_name() {
        assert!(matches_surah(112, &["الإخلاص", "Al-Ikhlas"], "الاخلاص"));
        assert!(matches_surah(112, &["الإخلاص", "Al-Ikhlas"], "ikhlas"));
        assert!(matches_surah(112, &["الإخلاص", "Al-Ikhlas"], "١١٢"));
        assert!(!matches_surah(112, &["الإخلاص", "Al-Ikhlas"], "الفلق"));
    }
}
