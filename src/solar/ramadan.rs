//! Ramadan dates come from mihrab-prayer, like the calibrated engine.
pub fn is_ramadan(date: &str) -> Option<bool> {
    mihrab_prayer::is_ramadan(date)
}
