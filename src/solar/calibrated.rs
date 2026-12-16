//! The calibrated engine is mihrab-prayer's: one source for the app and the published library.
//! This module only keeps the names the rest of the core already uses.
use serde_json::Value;
pub(crate) fn is_calibrated_country(cc: &str) -> bool {
    mihrab_prayer::is_calibrated_country(cc)
}
pub(crate) fn rules() -> &'static Value {
    mihrab_prayer::calibrated_rules()
}
pub(crate) fn horizontal(ms: f64, lat: f64, lng: f64) -> (f64, f64, f64) {
    mihrab_prayer::sun_horizontal(ms, lat, lng)
}
pub fn calculate_calibrated_day(input: &Value) -> Result<Value, String> {
    mihrab_prayer::calculate_calibrated_json(input).map_err(|e| match e {
        // The app shows the engine's own message, as before.
        mihrab_prayer::PrayerError::Internal(m) => m,
        other => other.to_string(),
    })
}
