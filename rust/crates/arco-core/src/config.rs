use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

use crate::security::{seal_secret, unseal_secret};

/// Resolves `~/.config/arcobocconotto` cleanly for the active user on both Windows and Linux.
pub fn config_dir() -> PathBuf {
    if let Some(custom) = std::env::var_os("ARCOBOCCONOTTO_CONFIG_DIR") {
        let p = PathBuf::from(custom);
        if !p.as_os_str().is_empty() {
            return p;
        }
    }
    let home = directories::BaseDirs::new()
        .map(|d| d.home_dir().to_path_buf())
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    home.join(".config").join("arcobocconotto")
}

pub fn config_file(name: &str) -> PathBuf {
    config_dir().join(name)
}

pub fn runtime_temp_file(name: &str) -> PathBuf {
    std::env::temp_dir().join(name)
}

/// Ensures restrictive file permissions (`0600` on Unix) when writing sensitive configs.
pub fn write_json_atomic<T: Serialize>(path: &std::path::Path, value: &T, restricted: bool) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).with_context(|| format!("create dir {:?}", parent))?;
    }
    let data = serde_json::to_vec_pretty(value)?;
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, &data)?;
    #[cfg(unix)]
    if restricted {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tmp, fs::Permissions::from_mode(0o600));
    }
    let _ = restricted;
    fs::rename(&tmp, path).or_else(|_| {
        let _ = fs::remove_file(path);
        fs::rename(&tmp, path)
    })?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EngineState {
    pub active_effect: String,
    #[serde(default)]
    pub args: Option<Vec<String>>,
    #[serde(default)]
    pub previous_effect: Option<String>,
    #[serde(default)]
    pub previous_args: Option<Vec<String>>,
    #[serde(default)]
    pub last_updated: String,
}

impl Default for EngineState {
    fn default() -> Self {
        Self {
            active_effect: "weather_metrics".to_string(),
            args: None,
            previous_effect: Some("weather_metrics".to_string()),
            previous_args: None,
            last_updated: Utc::now().to_rfc3339(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyboardBrightnessConfig {
    pub min_pct: i32,
    pub max_pct: i32,
    pub preset: String,
    pub hardware_level: u8,
    #[serde(default = "default_true")]
    pub sleep_enabled: bool,
    #[serde(default = "default_sleep_timeout")]
    pub sleep_timeout_sec: i32,
    #[serde(default = "default_sleep_dim")]
    pub sleep_dim_pct: i32,
    #[serde(default = "default_sleep_fade")]
    pub sleep_fade_ms: i32,
    #[serde(default)]
    pub is_sleeping: bool,
    #[serde(default)]
    pub idle_seconds: i32,
    #[serde(skip)]
    pub effective_min_v: f64,
    #[serde(skip)]
    pub effective_max_v: f64,
}

fn default_true() -> bool {
    true
}
fn default_sleep_timeout() -> i32 {
    30
}
fn default_sleep_dim() -> i32 {
    10
}
fn default_sleep_fade() -> i32 {
    2500
}

impl Default for KeyboardBrightnessConfig {
    fn default() -> Self {
        Self {
            min_pct: 65,
            max_pct: 100,
            preset: "vibrant".to_string(),
            hardware_level: 10,
            sleep_enabled: true,
            sleep_timeout_sec: 30,
            sleep_dim_pct: 10,
            sleep_fade_ms: 2500,
            is_sleeping: false,
            idle_seconds: 0,
            effective_min_v: 0.65,
            effective_max_v: 1.00,
        }
    }
}

fn default_pause_deadband_sec() -> f64 {
    4.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AudioConfig {
    pub capture_source: String,
    pub sensitivity: f64,
    pub beat_boost: f64,
    pub room_noise_gate: f64,
    pub auto_music_mode: bool,
    #[serde(default = "default_true")]
    pub auto_gain: bool,
    #[serde(default = "default_pause_deadband_sec")]
    pub pause_deadband_sec: f64,
    pub trigger_mode: String,
    pub selected_theme: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preferred_device_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify_client_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify_client_secret: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify_refresh_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spotify_access_token: Option<String>,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            capture_source: "auto".to_string(),
            sensitivity: 1.25,
            beat_boost: 1.35,
            room_noise_gate: 0.012,
            auto_music_mode: true,
            auto_gain: true,
            pause_deadband_sec: 4.0,
            trigger_mode: "play".to_string(),
            selected_theme: "music_spectrum".to_string(),
            preferred_device_name: None,
            spotify_client_id: None,
            spotify_client_secret: None,
            spotify_refresh_token: None,
            spotify_access_token: None,
        }
    }
}

impl AudioConfig {
    pub fn sanitize(&mut self) {
        self.capture_source = match self.capture_source.trim().to_ascii_lowercase().as_str() {
            "auto" | "loopback" | "room_mic" | "line_in" | "spotify_connect" => {
                self.capture_source.trim().to_ascii_lowercase()
            }
            _ => "auto".to_string(),
        };
        if !self.sensitivity.is_finite() || self.sensitivity <= 0.0 {
            self.sensitivity = 1.25;
        }
        self.sensitivity = self.sensitivity.clamp(0.35, 3.0);
        if !self.beat_boost.is_finite() || self.beat_boost <= 0.0 {
            self.beat_boost = 1.35;
        }
        self.beat_boost = self.beat_boost.clamp(0.5, 2.5);
        if !self.room_noise_gate.is_finite() || self.room_noise_gate < 0.0 {
            self.room_noise_gate = 0.012;
        }
        self.room_noise_gate = self.room_noise_gate.clamp(0.0, 0.20);
        if !self.pause_deadband_sec.is_finite() || self.pause_deadband_sec < 0.0 {
            self.pause_deadband_sec = 4.0;
        }
        self.pause_deadband_sec = self.pause_deadband_sec.clamp(0.0, 60.0);
        if self.trigger_mode != "open" && self.trigger_mode != "play" {
            self.trigger_mode = "play".to_string();
        }
        if self.selected_theme.trim().is_empty() {
            self.selected_theme = "music_spectrum".to_string();
        }
    }

    pub fn load() -> Self {
        let path = config_file("audio_music.json");
        let mut cfg = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<AudioConfig>(&s).ok())
            .unwrap_or_default();
        cfg.spotify_client_secret = cfg.spotify_client_secret.take().and_then(|s| unseal_secret(&s).ok());
        cfg.spotify_refresh_token = cfg.spotify_refresh_token.take().and_then(|s| unseal_secret(&s).ok());
        cfg.spotify_access_token = cfg.spotify_access_token.take().and_then(|s| unseal_secret(&s).ok());
        cfg.sanitize();
        cfg
    }

    pub fn save(&self) -> Result<()> {
        let mut stored = self.clone();
        stored.sanitize();
        if let Some(sec) = stored.spotify_client_secret.as_deref().filter(|s| !s.is_empty()) {
            stored.spotify_client_secret = Some(seal_secret(sec)?);
        }
        if let Some(tok) = stored.spotify_refresh_token.as_deref().filter(|s| !s.is_empty()) {
            stored.spotify_refresh_token = Some(seal_secret(tok)?);
        }
        if let Some(acc) = stored.spotify_access_token.as_deref().filter(|s| !s.is_empty()) {
            stored.spotify_access_token = Some(seal_secret(acc)?);
        }
        write_json_atomic(&config_file("audio_music.json"), &stored, true)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AudioState {
    pub level: f64,
    pub beat: f64,
    pub bands: [f64; 8],
    #[serde(default)]
    pub bands20: [f64; 20],
    pub kick: f64,
    pub snare: f64,
    pub hihat: f64,
    pub flux: f64,
    pub raw_peak: f64,
    pub signal_detected: bool,
    pub source: String,
    pub last_update: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrackMetadata {
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub genre: String,
    #[serde(default)]
    pub bpm: f64,
    #[serde(default)]
    pub energy: f64,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub album_art_url: String,
    #[serde(default)]
    pub palette: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub highlight_hex: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_cols: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_top_cols: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub art_source: String,
    #[serde(default)]
    pub style_hint: String,
    #[serde(default)]
    pub is_playing: bool,
    #[serde(default)]
    pub source: String,
    #[serde(default)]
    pub last_update: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DynamicZoneDescriptor {
    pub index: usize,
    pub name: String,
    pub device_type: String,
    pub target: String,
    pub led_count: usize,
    pub is_connected: bool,
    pub device_id: usize,
    pub zone_id: usize,
}
