//! Local astronomical solar calculation, prayer times, regional calibration, and Qibla bearing.
//! Pure local math — zero network calls, zero GPS sharing.

use std::f64::consts::PI;

const KAABA_LAT: f64 = 21.422487;
const KAABA_LNG: f64 = 39.826206;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CalculationMethod {
    MuslimWorldLeague,
    Egyptian,
    MoroccoHabous,
    UmmAlQura,
    Isna,
    Karachi,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Madhab {
    Shafi,
    Hanafi,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PrayerAdjustments {
    pub fajr: f64,
    pub sunrise: f64,
    pub dhuhr: f64,
    pub asr: f64,
    pub maghrib: f64,
    pub isha: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PrayerTimes {
    pub fajr: f64,
    pub sunrise: f64,
    pub dhuhr: f64,
    pub asr: f64,
    pub maghrib: f64,
    pub isha: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NextPrayer {
    pub name: &'static str,
    pub time_minutes: f64,
    pub minutes_remaining: f64,
}

impl PrayerTimes {
    pub fn format_hhmm(minutes: f64) -> String {
        let total = minutes.round().rem_euclid(1440.0) as u32;
        format!("{:02}:{:02}", total / 60, total % 60)
    }

    pub fn with_adjustments(self, adj: PrayerAdjustments) -> Self {
        Self {
            fajr: self.fajr + adj.fajr,
            sunrise: self.sunrise + adj.sunrise,
            dhuhr: self.dhuhr + adj.dhuhr,
            asr: self.asr + adj.asr,
            maghrib: self.maghrib + adj.maghrib,
            isha: self.isha + adj.isha,
        }
    }

    /// Returns the next upcoming prayer relative to `now_minutes` (0..1440).
    pub fn next_prayer(&self, now_minutes: f64) -> NextPrayer {
        let schedule = [
            ("fajr", self.fajr),
            ("sunrise", self.sunrise),
            ("dhuhr", self.dhuhr),
            ("asr", self.asr),
            ("maghrib", self.maghrib),
            ("isha", self.isha),
        ];
        for (name, t) in schedule {
            if t > now_minutes {
                return NextPrayer {
                    name,
                    time_minutes: t,
                    minutes_remaining: t - now_minutes,
                };
            }
        }
        NextPrayer {
            name: "fajr",
            time_minutes: self.fajr,
            minutes_remaining: (1440.0 - now_minutes) + self.fajr,
        }
    }
}

fn deg2rad(d: f64) -> f64 {
    d * PI / 180.0
}

fn rad2deg(r: f64) -> f64 {
    r * 180.0 / PI
}

/// Computes Qibla bearing in degrees clockwise from True North (0..360).
pub fn qibla_bearing(lat_deg: f64, lng_deg: f64) -> f64 {
    let lat1 = deg2rad(lat_deg);
    let lat2 = deg2rad(KAABA_LAT);
    let dlng = deg2rad(KAABA_LNG - lng_deg);
    let y = dlng.sin();
    let x = lat1.cos() * lat2.tan() - lat1.sin() * dlng.cos();
    (rad2deg(y.atan2(x)) + 360.0) % 360.0
}

fn julian_day(year: i32, month: u32, day: u32) -> f64 {
    let (y, m) = if month <= 2 {
        (year - 1, month + 12)
    } else {
        (year, month)
    };
    let a = (y as f64 / 100.0).floor();
    let b = 2.0 - a + (a / 4.0).floor();
    (365.25 * (y as f64 + 4716.0)).floor() + (30.6001 * (m as f64 + 1.0)).floor() + day as f64 + b
        - 1524.5
}

fn solar_position(jd: f64) -> (f64, f64) {
    let d = jd - 2451545.0;
    let g = deg2rad((357.529 + 0.98560028 * d).rem_euclid(360.0));
    let q = (280.459 + 0.98564736 * d).rem_euclid(360.0);
    let l = deg2rad((q + 1.915 * g.sin() + 0.020 * (2.0 * g).sin()).rem_euclid(360.0));
    let e = deg2rad(23.439 - 0.00000036 * d);
    let decl = (e.sin() * l.sin()).asin();
    let ra = (rad2deg((e.cos() * l.sin()).atan2(l.cos())) / 15.0 + 24.0) % 24.0;
    let mut eqt = q / 15.0 - ra;
    if eqt > 12.0 {
        eqt -= 24.0;
    } else if eqt < -12.0 {
        eqt += 24.0;
    }
    (decl, eqt)
}

fn hour_angle_hours(lat_rad: f64, decl_rad: f64, angle_deg: f64) -> Option<f64> {
    let cos_h = (-deg2rad(angle_deg).sin() - lat_rad.sin() * decl_rad.sin())
        / (lat_rad.cos() * decl_rad.cos());
    if !(-1.0..=1.0).contains(&cos_h) {
        return None;
    }
    Some(rad2deg(cos_h.acos()) / 15.0)
}

pub fn compute_prayer_times(
    year: i32,
    month: u32,
    day: u32,
    lat_deg: f64,
    lng_deg: f64,
    tz_offset_hours: f64,
    method: CalculationMethod,
    madhab: Madhab,
) -> Option<PrayerTimes> {
    let jd = julian_day(year, month, day) + 0.5 - lng_deg / 360.0;
    let (decl, eqt) = solar_position(jd);
    let lat_rad = deg2rad(lat_deg);

    let dhuhr_h = 12.0 + tz_offset_hours - lng_deg / 15.0 - eqt;
    let sun_h = hour_angle_hours(lat_rad, decl, 0.833)?;
    let sunrise_h = dhuhr_h - sun_h;
    let maghrib_h = dhuhr_h + sun_h;

    let (fajr_angle, isha_angle, isha_minutes) = match method {
        CalculationMethod::MuslimWorldLeague => (18.0, Some(17.0), None),
        CalculationMethod::Egyptian => (19.5, Some(17.5), None),
        CalculationMethod::MoroccoHabous => (19.0, Some(17.0), None),
        CalculationMethod::UmmAlQura => (18.5, None, Some(90.0)),
        CalculationMethod::Isna => (15.0, Some(15.0), None),
        CalculationMethod::Karachi => (18.0, Some(18.0), None),
    };

    let fajr_h = dhuhr_h - hour_angle_hours(lat_rad, decl, fajr_angle)?;
    let isha_h = if let Some(ang) = isha_angle {
        dhuhr_h + hour_angle_hours(lat_rad, decl, ang)?
    } else {
        maghrib_h + isha_minutes.unwrap_or(90.0) / 60.0
    };

    let shadow = match madhab {
        Madhab::Shafi => 1.0,
        Madhab::Hanafi => 2.0,
    };
    let asr_alt = (1.0 / (shadow + (lat_rad - decl).abs().tan())).atan();
    let asr_h = dhuhr_h + hour_angle_hours(lat_rad, decl, -rad2deg(asr_alt))?;

    Some(PrayerTimes {
        fajr: fajr_h * 60.0,
        sunrise: sunrise_h * 60.0,
        dhuhr: dhuhr_h * 60.0,
        asr: asr_h * 60.0,
        maghrib: maghrib_h * 60.0,
        isha: isha_h * 60.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qibla_bearing_from_rabat_morocco() {
        let bearing = qibla_bearing(34.0209, -6.8416);
        assert!(bearing > 92.0 && bearing < 98.0, "bearing was {bearing}");
    }

    #[test]
    fn prayer_times_order_and_next_prayer() {
        let pt = compute_prayer_times(
            2026,
            11,
            29,
            34.0209,
            -6.8416,
            1.0,
            CalculationMethod::MoroccoHabous,
            Madhab::Shafi,
        )
        .expect("valid prayer times")
        .with_adjustments(PrayerAdjustments {
            dhuhr: 5.0,
            maghrib: 5.0,
            ..Default::default()
        });
        assert!(
            pt.fajr < pt.sunrise
                && pt.sunrise < pt.dhuhr
                && pt.dhuhr < pt.asr
                && pt.asr < pt.maghrib
                && pt.maghrib < pt.isha
        );
        let next = pt.next_prayer(pt.dhuhr - 15.0);
        assert_eq!(next.name, "dhuhr");
        assert!((next.minutes_remaining - 15.0).abs() < 0.001);
    }
}

pub(crate) mod calibrated;
mod ramadan;
pub use calibrated::calculate_calibrated_day;

pub(crate) mod app;
pub use app::calculate_app_day;
