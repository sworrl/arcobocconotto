use serde::{Deserialize, Serialize};

/// RGB LED color matching existing OpenRGB / Arcobocconotto JSON keys (`R`, `G`, `B`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Color {
    #[serde(rename = "R")]
    pub r: u8,
    #[serde(rename = "G")]
    pub g: u8,
    #[serde(rename = "B")]
    pub b: u8,
}

impl Color {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub const fn is_black(self) -> bool {
        self.r == 0 && self.g == 0 && self.b == 0
    }

    pub const BLACK: Self = Self { r: 0, g: 0, b: 0 };
    pub const WHITE: Self = Self {
        r: 255,
        g: 255,
        b: 255,
    };

    pub fn to_hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn to_hash_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
    }

    pub fn try_from_hex(s: &str) -> Option<Self> {
        let clean = s.trim().trim_start_matches('#');
        if clean.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&clean[0..2], 16).ok()?;
        let g = u8::from_str_radix(&clean[2..4], 16).ok()?;
        let b = u8::from_str_radix(&clean[4..6], 16).ok()?;
        Some(Self { r, g, b })
    }

    pub fn from_hex(s: &str, fallback: Self) -> Self {
        Self::try_from_hex(s).unwrap_or(fallback)
    }

    pub fn blend(self, other: Self, t: f64) -> Self {
        let t = t.clamp(0.0, 1.0);
        let inv = 1.0 - t;
        Self {
            r: (self.r as f64 * inv + other.r as f64 * t).round().clamp(0.0, 255.0) as u8,
            g: (self.g as f64 * inv + other.g as f64 * t).round().clamp(0.0, 255.0) as u8,
            b: (self.b as f64 * inv + other.b as f64 * t).round().clamp(0.0, 255.0) as u8,
        }
    }

    pub fn scale(self, factor: f64) -> Self {
        let f = factor.clamp(0.0, 4.0);
        Self {
            r: (self.r as f64 * f).round().clamp(0.0, 255.0) as u8,
            g: (self.g as f64 * f).round().clamp(0.0, 255.0) as u8,
            b: (self.b as f64 * f).round().clamp(0.0, 255.0) as u8,
        }
    }

    pub fn from_hsv(h_deg: f64, s: f64, v: f64) -> Self {
        let h = ((h_deg % 360.0) + 360.0) % 360.0;
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let c = v * s;
        let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
        let m = v - c;
        let (r1, g1, b1) = match h {
            h if h < 60.0 => (c, x, 0.0),
            h if h < 120.0 => (x, c, 0.0),
            h if h < 180.0 => (0.0, c, x),
            h if h < 240.0 => (0.0, x, c),
            h if h < 300.0 => (x, 0.0, c),
            _ => (c, 0.0, x),
        };
        Self {
            r: ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            g: ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
            b: ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        }
    }

    /// Converts unit HSV (`h_01`, `s`, `v` each in `0.0..=1.0`) to RGB `Color`.
    pub fn from_hsv_unit(h_01: f64, s: f64, v: f64) -> Self {
        let h_wrapped = ((h_01 % 1.0) + 1.0) % 1.0;
        Self::from_hsv(h_wrapped * 360.0, s, v)
    }

    /// Returns unit HSV (`(h_01, s, v)` in `0.0..=1.0`).
    pub fn to_hsv_unit(self) -> (f64, f64, f64) {
        let r = self.r as f64 / 255.0;
        let g = self.g as f64 / 255.0;
        let b = self.b as f64 / 255.0;
        let max_c = r.max(g).max(b);
        let min_c = r.min(g).min(b);
        let delta = max_c - min_c;
        let s = if max_c > 0.0 { delta / max_c } else { 0.0 };
        let h_deg = if delta <= 0.0 {
            0.0
        } else if (max_c - r).abs() < f64::EPSILON {
            60.0 * (((g - b) / delta).rem_euclid(6.0))
        } else if (max_c - g).abs() < f64::EPSILON {
            60.0 * (((b - r) / delta) + 2.0)
        } else {
            60.0 * (((r - g) / delta) + 4.0)
        };
        ((h_deg / 360.0).rem_euclid(1.0), s, max_c)
    }
}

pub fn is_transient_effect(name: &str) -> bool {
    name.is_empty()
        || name == "off"
        || name == "game_generative"
        || name == "controller_hud"
        || name.starts_with("notify_")
        || name.starts_with("game_")
}

pub fn is_dedicated_music_effect(name: &str) -> bool {
    name.starts_with("music_") || name == "album_art_ambient" || name == "audio_push"
}
