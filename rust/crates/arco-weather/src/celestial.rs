use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

const RAD2DEG: f64 = 180.0 / PI;
const DEG2RAD: f64 = PI / 180.0;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CelestialPosition {
    pub sun_altitude_deg: f64,
    pub sun_azimuth_deg: f64,
    pub sun_x: f64,
    pub sun_y: f64,
    pub is_sun_up: bool,
    pub solar_phase: String,
    pub moon_altitude_deg: f64,
    pub moon_azimuth_deg: f64,
    pub moon_x: f64,
    pub moon_y: f64,
    pub is_moon_up: bool,
    pub moon_phase_fraction: f64,
    pub moon_illumination: f64,
    pub moon_phase_name: String,
}

fn norm_deg(d: f64) -> f64 {
    let mut r = d % 360.0;
    if r < 0.0 {
        r += 360.0;
    }
    r
}

pub fn calculate_celestial_position(lat: f64, lon: f64, dt: DateTime<Utc>) -> CelestialPosition {
    let unix_sec = dt.timestamp() as f64 + (dt.timestamp_subsec_nanos() as f64 / 1e9);
    let jd = 2440587.5 + unix_sec / 86400.0;
    let t_cent = (jd - 2451545.0) / 36525.0;

    let l0 = norm_deg(280.46646 + t_cent * (36000.76983 + t_cent * 0.0003032));
    let m_sun = norm_deg(357.52911 + t_cent * (35999.05029 - t_cent * 0.0001537));
    let m_sun_rad = m_sun * DEG2RAD;
    let c_sun = m_sun_rad.sin() * (1.914602 - t_cent * (0.004817 + 0.000014 * t_cent))
        + (2.0 * m_sun_rad).sin() * (0.019993 - 0.000101 * t_cent)
        + (3.0 * m_sun_rad).sin() * 0.000289;
    let omega = 125.04 - 1934.136 * t_cent;
    let lambda_sun_rad = (l0 + c_sun - 0.00569 - 0.00478 * (omega * DEG2RAD).sin()) * DEG2RAD;
    let eps0 = 23.0 + (26.0 + (21.448 - t_cent * (46.815 + t_cent * (0.00059 - t_cent * 0.001813))) / 60.0) / 60.0;
    let eps = (eps0 + 0.00256 * (omega * DEG2RAD).cos()) * DEG2RAD;

    let sin_dec_sun = eps.sin() * lambda_sun_rad.sin();
    let dec_sun = sin_dec_sun.asin();
    let cos_dec_sun = dec_sun.cos();
    let ra_sun = (eps.cos() * lambda_sun_rad.sin()).atan2(lambda_sun_rad.cos());

    let gmst = norm_deg(
        280.46061837
            + 360.98564736629 * (jd - 2451545.0)
            + t_cent * t_cent * (0.000387933 - t_cent / 38710000.0),
    );
    let lmst = norm_deg(gmst + lon) * DEG2RAD;
    let h_sun = lmst - ra_sun;
    let lat_rad = lat * DEG2RAD;
    let (sin_lat, cos_lat) = (lat_rad.sin(), lat_rad.cos());

    let sin_alt_sun = (sin_lat * sin_dec_sun + cos_lat * cos_dec_sun * h_sun.cos()).clamp(-1.0, 1.0);
    let sun_alt_deg = sin_alt_sun.asin() * RAD2DEG;
    let sun_az_deg = norm_deg(
        (-h_sun.sin()).atan2(dec_sun.tan() * cos_lat - sin_lat * h_sun.cos()) * RAD2DEG,
    );

    let is_sun_up = sun_alt_deg > 0.0;
    let solar_phase = if sun_alt_deg > 6.0 {
        "Day"
    } else if sun_alt_deg > -0.833 {
        "Golden Hour / Sunrise-Sunset"
    } else if sun_alt_deg > -6.0 {
        "Civil Twilight"
    } else if sun_alt_deg > -12.0 {
        "Nautical Twilight"
    } else if sun_alt_deg > -18.0 {
        "Astronomical Twilight"
    } else {
        "Night"
    }
    .to_string();

    let sun_x = (((sun_az_deg - 60.0) / 240.0) * 20.0).clamp(0.0, 20.0);
    let sun_y = (5.0 - (sun_alt_deg.max(0.0) / 90.0) * 5.0).clamp(0.0, 5.0);

    // Lunar position & phase
    let l_moon = norm_deg(218.3164477 + 481267.88123421 * t_cent);
    let d_moon = norm_deg(297.8501921 + 445267.1114034 * t_cent);
    let m_moon = norm_deg(134.9633964 + 477198.8675055 * t_cent);
    let f_moon = norm_deg(93.2720950 + 483202.0175233 * t_cent);
    let (m_mr, d_mr, f_mr) = (m_sun_rad, d_moon * DEG2RAD, f_moon * DEG2RAD);
    let m_moon_rad = m_moon * DEG2RAD;
    let lambda_moon = l_moon
        + 6.289 * m_moon_rad.sin()
        - 1.274 * (m_moon_rad - 2.0 * d_mr).sin()
        + 0.658 * (2.0 * d_mr).sin()
        - 0.214 * (2.0 * m_moon_rad).sin()
        - 0.186 * m_mr.sin()
        - 0.114 * (2.0 * f_mr).sin();
    let lambda_moon_rad = lambda_moon * DEG2RAD;
    let beta_moon_rad = (5.128 * f_mr.sin()
        + 0.280 * (m_moon_rad + f_mr).sin()
        + 0.277 * (m_moon_rad - f_mr).sin()
        + 0.173 * (2.0 * d_mr - f_mr).sin())
        * DEG2RAD;

    let sin_dec_m = (beta_moon_rad.sin() * eps.cos()
        + beta_moon_rad.cos() * eps.sin() * lambda_moon_rad.sin())
        .clamp(-1.0, 1.0);
    let dec_m = sin_dec_m.asin();
    let ra_m = (lambda_moon_rad.sin() * eps.cos() - beta_moon_rad.tan() * eps.sin())
        .atan2(lambda_moon_rad.cos());
    let h_m = lmst - ra_m;
    let sin_alt_m = (sin_lat * sin_dec_m + cos_lat * dec_m.cos() * h_m.cos()).clamp(-1.0, 1.0);
    let moon_alt_deg = sin_alt_m.asin() * RAD2DEG;
    let moon_az_deg =
        norm_deg((-h_m.sin()).atan2(dec_m.tan() * cos_lat - sin_lat * h_m.cos()) * RAD2DEG);
    let moon_x = (((moon_az_deg - 60.0) / 240.0) * 20.0).clamp(0.0, 20.0);
    let moon_y = (5.0 - (moon_alt_deg.max(0.0) / 90.0) * 5.0).clamp(0.0, 5.0);

    let phase_frac = norm_deg(d_moon) / 360.0;
    let illumination = ((1.0 - (d_moon * DEG2RAD).cos()) / 2.0) * 100.0;
    let phase_name = if !(0.03..0.97).contains(&phase_frac) {
        "New Moon"
    } else if phase_frac < 0.22 {
        "Waxing Crescent"
    } else if phase_frac < 0.28 {
        "First Quarter"
    } else if phase_frac < 0.47 {
        "Waxing Gibbous"
    } else if phase_frac < 0.53 {
        "Full Moon"
    } else if phase_frac < 0.72 {
        "Waning Gibbous"
    } else if phase_frac < 0.78 {
        "Last Quarter"
    } else {
        "Waning Crescent"
    }
    .to_string();

    CelestialPosition {
        sun_altitude_deg: (sun_alt_deg * 100.0).round() / 100.0,
        sun_azimuth_deg: (sun_az_deg * 100.0).round() / 100.0,
        sun_x,
        sun_y,
        is_sun_up,
        solar_phase,
        moon_altitude_deg: (moon_alt_deg * 100.0).round() / 100.0,
        moon_azimuth_deg: (moon_az_deg * 100.0).round() / 100.0,
        moon_x,
        moon_y,
        is_moon_up: moon_alt_deg > 0.0,
        moon_phase_fraction: phase_frac,
        moon_illumination: illumination.round(),
        moon_phase_name: phase_name,
    }
}
