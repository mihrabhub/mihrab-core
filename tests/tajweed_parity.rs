use mihrab_core::{quran::Edition, tajweed::ayah_rules};
#[test]
fn all_hafs_ayahs_match_official_js_position_engine() {
    let verses: Vec<String> =
        serde_json::from_str(include_str!("fixtures/hafs-verses.json")).unwrap();
    let golden: Vec<(u16, u16, Vec<(String, String, String)>)> =
        serde_json::from_str(include_str!("fixtures/tajweed-golden.json")).unwrap();
    assert_eq!(golden.len(), 6236);
    for (i, (surah, ayah, expected)) in golden.into_iter().enumerate() {
        let actual = ayah_rules(Edition::Hafs, surah, ayah, &verses[i])
            .unwrap()
            .into_iter()
            .map(|r| {
                (
                    r.id.to_owned(),
                    r.word.unwrap_or_default(),
                    r.letters.unwrap_or_default(),
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(actual, expected, "Hafs {}:{}", surah, ayah);
    }
}
