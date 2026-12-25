use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::celestial::CelestialPosition;
use crate::weather::CurrentWeather;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AtmosphericOptics {
    pub has_solar_halo_22deg: bool,
    pub has_sundogs_parhelia: bool,
    pub has_rainbow_42deg: bool,
    pub rainbow_azimuth_deg: f64,
    pub rainbow_intensity: f64,
    pub turbidity_index: f64,
    pub sky_reddening_factor: f64,
    pub crepuscular_ray_power: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SpaceWeather {
    pub kp_index: f64,
    pub geomagnetic_scale: String,
    pub aurora_active: bool,
    pub aurora_green_oxygen: f64,
    pub aurora_crimson_nitro: f64,
    pub solar_wind_speed_kms: f64,
    pub solar_flare_class: String,
    pub radio_blackout_active: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SemaphorePose {
    pub letter: String,
    pub left_angle: f64,
    pub right_angle: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ICSFlag {
    pub code: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub colors_hex: Vec<String>,
    pub description: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StormglassState {
    pub morphology: String,
    pub crystallinity: f64,
    pub forecast: String,
    pub color_hex: String,
}

pub fn compute_atmospheric_optics(cur: &CurrentWeather, cel: &CelestialPosition, aqi: i32, pm25: f64) -> AtmosphericOptics {
    let mut opt = AtmosphericOptics {
        turbidity_index: 1.0,
        ..Default::default()
    };
    if aqi > 0 {
        opt.turbidity_index = (1.0 + aqi as f64 / 50.0).clamp(1.0, 5.0);
        opt.sky_reddening_factor = ((aqi - 35) as f64 / 100.0).clamp(0.0, 1.0);
    } else if pm25 > 0.0 {
        opt.turbidity_index = (1.0 + pm25 / 15.0).clamp(1.0, 5.0);
        opt.sky_reddening_factor = (pm25 / 35.0).clamp(0.0, 1.0);
    }
    if cel.is_sun_up && (10.0..=60.0).contains(&cel.sun_altitude_deg) && cur.cloud_cover_high >= 15 && cur.cloud_cover_low < 50 {
        opt.has_solar_halo_22deg = true;
        if cel.sun_altitude_deg <= 40.0 {
            opt.has_sundogs_parhelia = true;
        }
    }
    if cel.is_sun_up && cel.sun_altitude_deg > 0.0 && cel.sun_altitude_deg < 42.0
        && (cur.precipitation_mm > 0.0 || matches!(cur.condition_cat.as_str(), "rain" | "drizzle" | "storm"))
    {
        opt.has_rainbow_42deg = true;
        opt.rainbow_azimuth_deg = (cel.sun_azimuth_deg + 180.0) % 360.0;
        opt.rainbow_intensity = ((42.0 - cel.sun_altitude_deg) / 35.0).clamp(0.25, 1.0);
    }
    if cel.is_sun_up && (20..=75).contains(&cur.cloud_cover) {
        opt.crepuscular_ray_power = ((cur.cloud_cover as f64 / 100.0) * std::f64::consts::PI).sin();
    }
    opt
}

pub fn compute_space_weather_scale(kp: f64) -> SpaceWeather {
    let (scale, aurora, flare, blackout) = if kp >= 9.0 {
        ("G5 (Extreme)", true, "X-Class", true)
    } else if kp >= 8.0 {
        ("G4 (Severe)", true, "M-Class", false)
    } else if kp >= 7.0 {
        ("G3 (Strong)", true, "Normal", false)
    } else if kp >= 6.0 {
        ("G2 (Moderate)", true, "Normal", false)
    } else if kp >= 5.0 {
        ("G1 (Minor)", true, "Normal", false)
    } else if kp >= 4.0 {
        ("G0 (Unsettled)", false, "Normal", false)
    } else {
        ("G0 (Quiet)", false, "Normal", false)
    };
    SpaceWeather {
        kp_index: kp,
        geomagnetic_scale: scale.to_string(),
        aurora_active: aurora,
        aurora_green_oxygen: if aurora { ((kp - 4.0) / 4.0).min(1.0) } else { 0.0 },
        aurora_crimson_nitro: if aurora { ((kp - 6.0) / 3.0).clamp(0.0, 1.0) } else { 0.0 },
        solar_wind_speed_kms: 350.0 + kp * 45.0,
        solar_flare_class: flare.to_string(),
        radio_blackout_active: blackout,
    }
}

pub fn compute_stormglass(temp_f: f64, pressure_hpa: f64, humidity_pct: f64, wind_mph: f64) -> StormglassState {
    if pressure_hpa >= 1020.0 && temp_f >= 65.0 {
        StormglassState { morphology: "Clear Liquid".into(), crystallinity: 0.05, forecast: "Fair, settled weather and dry atmosphere".into(), color_hex: "00F0FF".into() }
    } else if temp_f <= 35.0 {
        StormglassState { morphology: "Needle Ferning".into(), crystallinity: 0.60 + ((35.0 - temp_f) / 30.0).min(1.0) * 0.40, forecast: "Frost, snow, and freezing winter gales".into(), color_hex: "E0FFFF".into() }
    } else if pressure_hpa <= 1005.0 || wind_mph >= 25.0 {
        StormglassState { morphology: "Rising Crystals".into(), crystallinity: 0.85, forecast: "Storm, gale, and heavy precipitation approaching".into(), color_hex: "FF3366".into() }
    } else if humidity_pct >= 80.0 {
        StormglassState { morphology: "Floating Spots".into(), crystallinity: 0.45, forecast: "Dense marine fog, drizzle, and humid cloud cover".into(), color_hex: "B0C4DE".into() }
    } else if pressure_hpa < 1013.25 {
        StormglassState { morphology: "Bottom Sediment".into(), crystallinity: 0.30, forecast: "Unsettled atmospheric front developing".into(), color_hex: "87CEEB".into() }
    } else {
        StormglassState { morphology: "Clear Solution".into(), crystallinity: 0.10, forecast: "Moderate barometric stability".into(), color_hex: "00BFFF".into() }
    }
}

pub static ICS_FLAGS: LazyLock<HashMap<&'static str, ICSFlag>> = LazyLock::new(|| {
    let mut m = HashMap::new();
    let entries = [
        ("A", "Alpha", "alphabet", &["FFFFFF", "0055FF"][..], "Diver down; keep well clear at slow speed"),
        ("B", "Bravo", "alphabet", &["FF0000"], "Taking in, discharging, or carrying dangerous cargo"),
        ("D", "Delta", "alphabet", &["FFE600", "0055FF", "FFE600"], "Keep clear; maneuvering with difficulty"),
        ("U", "Uniform", "alphabet", &["FF0000", "FFFFFF"], "You are running into danger"),
        ("UW", "Uniform-Whiskey", "phrase", &["FF0000", "FFFFFF", "0055FF"], "I wish you a pleasant voyage"),
        ("NC", "November-Charlie", "phrase", &["0055FF", "FFFFFF", "FF0000"], "In distress; require immediate assistance"),
        ("CRAFT", "Small Craft Advisory", "warning", &["FF0000"], "Sustained winds 18-33 knots"),
        ("GALE", "Gale Warning", "warning", &["FF0000", "FF0000"], "Gale force winds 34-47 knots"),
        ("STORM", "Storm Warning", "warning", &["FF0000", "000000", "FF0000"], "Storm force winds 48-63 knots"),
        ("HURRICANE", "Hurricane Warning", "warning", &["FF0000", "000000", "FF0000", "000000"], "Tropical cyclone winds 64+ knots"),
    ];
    for (c, n, k, cols, d) in entries {
        m.insert(c, ICSFlag {
            code: c.into(),
            name: n.into(),
            kind: k.into(),
            colors_hex: cols.iter().map(|s| (*s).to_string()).collect(),
            description: d.into(),
        });
    }
    m
});

pub fn get_semaphore_pose(ch: char) -> SemaphorePose {
    let up = ch.to_ascii_uppercase();
    let (l, r) = match up {
        'A' => (225.0, 180.0), 'B' => (270.0, 180.0), 'C' => (315.0, 180.0), 'D' => (0.0, 180.0),
        'E' => (180.0, 45.0),  'F' => (180.0, 90.0),  'G' => (180.0, 135.0), 'H' => (270.0, 225.0),
        'I' => (315.0, 225.0), 'J' => (0.0, 90.0),    'K' => (0.0, 225.0),   'L' => (45.0, 225.0),
        'M' => (90.0, 225.0),  'N' => (135.0, 225.0), 'O' => (315.0, 45.0),  'P' => (0.0, 270.0),
        'Q' => (45.0, 270.0),  'R' => (90.0, 270.0),  'S' => (135.0, 270.0), 'T' => (0.0, 315.0),
        'U' => (45.0, 315.0),  'V' => (0.0, 135.0),   'W' => (90.0, 45.0),   'X' => (135.0, 45.0),
        'Y' => (90.0, 0.0),    'Z' => (90.0, 135.0),  _ => (180.0, 180.0),
    };
    SemaphorePose {
        letter: up.to_string(),
        left_angle: l,
        right_angle: r,
    }
}
