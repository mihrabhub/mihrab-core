//! Quran Wird range, unit bounds, and progress math (Hafs & Warsh).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirdUnit {
    Page,
    Rub,
    Hizb,
    Juz,
    Surah,
}

impl WirdUnit {
    pub fn total_units(self) -> u32 {
        match self {
            WirdUnit::Page => 604,
            WirdUnit::Rub => 240,
            WirdUnit::Hizb => 60,
            WirdUnit::Juz => 30,
            WirdUnit::Surah => 114,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WirdProgress {
    pub current_start: u32,
    pub current_end: u32,
    pub total_units: u32,
    pub completed_units: u32,
    pub percent: f64,
    pub wrapped_khatmah: bool,
}

/// Computes the inclusive `[start, end]` range for a daily Wird portion and progress percentage.
pub fn compute_wird_window(unit: WirdUnit, start: u32, amount: u32) -> WirdProgress {
    let total = unit.total_units();
    let clamped_start = start.clamp(1, total);
    let step = amount.clamp(1, total);
    let end = (clamped_start + step - 1).min(total);
    let completed = clamped_start.saturating_sub(1);
    let percent = (completed as f64 / total as f64) * 100.0;
    WirdProgress {
        current_start: clamped_start,
        current_end: end,
        total_units: total,
        completed_units: completed,
        percent,
        wrapped_khatmah: false,
    }
}

/// Advances the Wird to the next portion, wrapping cleanly to 1 upon completing a Khatmah.
pub fn advance_wird(unit: WirdUnit, start: u32, amount: u32) -> WirdProgress {
    let total = unit.total_units();
    let current = compute_wird_window(unit, start, amount);
    if current.current_end >= total {
        let mut next = compute_wird_window(unit, 1, amount);
        next.wrapped_khatmah = true;
        next
    } else {
        compute_wird_window(unit, current.current_end + 1, amount)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_and_advances_page_wird() {
        let w = compute_wird_window(WirdUnit::Page, 1, 20);
        assert_eq!((w.current_start, w.current_end), (1, 20));
        let next = advance_wird(WirdUnit::Page, 1, 20);
        assert_eq!((next.current_start, next.current_end), (21, 40));
        assert!(!next.wrapped_khatmah);
    }

    #[test]
    fn wraps_cleanly_at_khatmah_end() {
        let end = advance_wird(WirdUnit::Page, 600, 10);
        assert_eq!(end.current_start, 1);
        assert!(end.wrapped_khatmah);
    }
}

/// Source edition: Hafs has 6236 ayahs; Warsh has 6214. Never mix their indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edition {
    Hafs,
    Warsh,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Surah {
    pub number: u16,
    pub name: &'static str,
    pub first: u32,
    pub last: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reference {
    pub surah: u16,
    pub ayah: u16,
    pub index: u32,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnitIntersection {
    pub absolute: u32,
    pub relative: u32,
    pub first: u32,
    pub last: u32,
    pub partial: bool,
}
include!("quran_data.rs");
impl Edition {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "hafs" => Some(Self::Hafs),
            "warsh" => Some(Self::Warsh),
            _ => None,
        }
    }
    pub fn surahs(self) -> &'static [Surah] {
        match self {
            Self::Hafs => HAFS_SURAHS,
            Self::Warsh => WARSH_SURAHS,
        }
    }
    pub fn verse_count(self) -> u32 {
        match self {
            Self::Hafs => HAFS_VERSE_COUNT,
            Self::Warsh => WARSH_VERSE_COUNT,
        }
    }
    pub fn units(self, unit: WirdUnit) -> &'static [(u32, u32)] {
        match (self, unit) {
            (Self::Hafs, WirdUnit::Page) => HAFS_PAGE,
            (Self::Warsh, WirdUnit::Page) => WARSH_PAGE,
            (Self::Hafs, WirdUnit::Rub) => HAFS_RUB,
            (Self::Warsh, WirdUnit::Rub) => WARSH_RUB,
            (Self::Hafs, WirdUnit::Hizb) => HAFS_HIZB,
            (Self::Warsh, WirdUnit::Hizb) => WARSH_HIZB,
            (Self::Hafs, WirdUnit::Juz) => HAFS_JUZ,
            (Self::Warsh, WirdUnit::Juz) => WARSH_JUZ,
            (Self::Hafs, WirdUnit::Surah) => HAFS_SURAH,
            (Self::Warsh, WirdUnit::Surah) => WARSH_SURAH,
        }
    }
}
impl WirdUnit {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "page" => Some(Self::Page),
            "rub" => Some(Self::Rub),
            "hizb" => Some(Self::Hizb),
            "juz" => Some(Self::Juz),
            "surah" => Some(Self::Surah),
            _ => None,
        }
    }
}
/// Absolute unit number -> complete original inclusive bounds; invalid numbers are errors, never clamped.
pub fn unit_bounds(edition: Edition, unit: WirdUnit, number: u32) -> Option<(u32, u32)> {
    number
        .checked_sub(1)
        .and_then(|i| edition.units(unit).get(i as usize).copied())
}
pub fn wird_bounds(edition: Edition, unit: WirdUnit, start: u32, end: u32) -> Option<(u32, u32)> {
    if start > end {
        return None;
    }
    Some((
        unit_bounds(edition, unit, start)?.0,
        unit_bounds(edition, unit, end)?.1,
    ))
}
pub fn reference(edition: Edition, index: u32) -> Option<Reference> {
    let s = edition
        .surahs()
        .iter()
        .find(|s| s.first <= index && index <= s.last)?;
    Some(Reference {
        surah: s.number,
        ayah: (index - s.first + 1) as u16,
        index,
    })
}
pub fn verse_index(edition: Edition, surah: u16, ayah: u16) -> Option<u32> {
    if ayah == 0 {
        return None;
    }
    let s = edition.surahs().get(surah.checked_sub(1)? as usize)?;
    let i = s.first + u32::from(ayah) - 1;
    (i <= s.last).then_some(i)
}
/// Units intersecting a Wird. Explicitly report partial units instead of silently changing source bounds.
pub fn intersecting_units(
    edition: Edition,
    unit: WirdUnit,
    first: u32,
    last: u32,
) -> Vec<UnitIntersection> {
    if first > last || last >= edition.verse_count() {
        return Vec::new();
    }
    edition
        .units(unit)
        .iter()
        .enumerate()
        .filter(|(_, b)| b.0 <= last && b.1 >= first)
        .enumerate()
        .map(|(relative, (absolute, b))| UnitIntersection {
            absolute: absolute as u32 + 1,
            relative: relative as u32 + 1,
            first: b.0.max(first),
            last: b.1.min(last),
            partial: b.0 < first || b.1 > last,
        })
        .collect()
}
#[cfg(test)]
mod corpus_tests {
    use super::*;
    #[test]
    fn every_verse_round_trips_in_both_editions() {
        for e in [Edition::Hafs, Edition::Warsh] {
            for i in 0..e.verse_count() {
                let r = reference(e, i).unwrap();
                assert_eq!(verse_index(e, r.surah, r.ayah), Some(i));
            }
            assert!(reference(e, e.verse_count()).is_none());
            assert!(verse_index(e, 1, 0).is_none());
        }
    }
    #[test]
    fn every_unit_partitions_its_edition() {
        for e in [Edition::Hafs, Edition::Warsh] {
            for u in [
                WirdUnit::Page,
                WirdUnit::Rub,
                WirdUnit::Hizb,
                WirdUnit::Juz,
                WirdUnit::Surah,
            ] {
                let rows = e.units(u);
                assert_eq!(rows.len(), u.total_units() as usize);
                assert_eq!(rows[0].0, 0);
                assert_eq!(rows.last().unwrap().1, e.verse_count() - 1);
                for pair in rows.windows(2) {
                    assert_eq!(pair[0].1 + 1, pair[1].0);
                }
                for (i, b) in rows.iter().enumerate() {
                    assert_eq!(unit_bounds(e, u, i as u32 + 1), Some(*b));
                }
            }
        }
    }
    #[test]
    fn partial_units_do_not_lose_numbering() {
        let range = wird_bounds(Edition::Hafs, WirdUnit::Juz, 29, 29).unwrap();
        let s = intersecting_units(Edition::Hafs, WirdUnit::Surah, range.0, range.1);
        assert_eq!(s[0].absolute, 67);
        assert_eq!(s[0].relative, 1);
        assert_eq!(s.last().unwrap().absolute, 77);
        assert!(wird_bounds(Edition::Hafs, WirdUnit::Page, 2, 1).is_none());
    }
}
