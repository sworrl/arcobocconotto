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

fn default_color_motion() -> String {
    "reactive".to_string()
}

fn default_color_motion_speed() -> f64 {
    1.0
}

fn default_blend_theme_mix() -> f64 {
    0.35
}

fn default_underlying_theme_mix() -> f64 {
    0.72
}

fn default_game_music_fusion() -> String {
    "full".to_string()
}

fn default_game_music_trigger() -> String {
    "any_audio".to_string()
}

fn default_game_music_spectrum_mix() -> f64 {
    0.52
}

fn default_game_music_beat_mix() -> f64 {
    0.70
}

fn default_game_music_palette_mix() -> f64 {
    0.35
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
    #[serde(default)]
    pub extra_colors: Vec<String>,
    #[serde(default = "default_color_motion")]
    pub color_motion: String,
    #[serde(default = "default_color_motion_speed")]
    pub color_motion_speed: f64,
    #[serde(default = "default_true")]
    pub auto_expand_palette: bool,
    #[serde(default)]
    pub blend_theme: String,
    #[serde(default = "default_blend_theme_mix")]
    pub blend_theme_mix: f64,
    #[serde(default = "default_true")]
    pub auto_adopt_underlying_theme: bool,
    #[serde(default = "default_underlying_theme_mix")]
    pub underlying_theme_mix: f64,
    #[serde(default = "default_game_music_fusion")]
    pub game_music_fusion: String,
    #[serde(default = "default_game_music_trigger")]
    pub game_music_trigger: String,
    #[serde(default = "default_game_music_spectrum_mix")]
    pub game_music_spectrum_mix: f64,
    #[serde(default = "default_game_music_beat_mix")]
    pub game_music_beat_mix: f64,
    #[serde(default = "default_game_music_palette_mix")]
    pub game_music_palette_mix: f64,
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
            extra_colors: Vec::new(),
            color_motion: default_color_motion(),
            color_motion_speed: default_color_motion_speed(),
            auto_expand_palette: true,
            blend_theme: String::new(),
            blend_theme_mix: default_blend_theme_mix(),
            auto_adopt_underlying_theme: true,
            underlying_theme_mix: default_underlying_theme_mix(),
            game_music_fusion: default_game_music_fusion(),
            game_music_trigger: default_game_music_trigger(),
            game_music_spectrum_mix: default_game_music_spectrum_mix(),
            game_music_beat_mix: default_game_music_beat_mix(),
            game_music_palette_mix: default_game_music_palette_mix(),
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
        let mut norm_extra = Vec::with_capacity(self.extra_colors.len().min(12));
        for raw in &self.extra_colors {
            if let Some(c) = crate::Color::try_from_hex(raw) {
                let hx = c.to_hex();
                if !norm_extra.contains(&hx) {
                    norm_extra.push(hx);
                    if norm_extra.len() >= 12 {
                        break;
                    }
                }
            }
        }
        self.extra_colors = norm_extra;
        self.color_motion = match self.color_motion.trim().to_ascii_lowercase().as_str() {
            "static" | "drift" | "beat_shift" | "reactive" => {
                self.color_motion.trim().to_ascii_lowercase()
            }
            _ => "reactive".to_string(),
        };
        if !self.color_motion_speed.is_finite() || self.color_motion_speed <= 0.0 {
            self.color_motion_speed = 1.0;
        }
        self.color_motion_speed = self.color_motion_speed.clamp(0.1, 3.0);
        let bt = self.blend_theme.trim().to_ascii_lowercase();
        self.blend_theme = if bt == "none" || bt == "off" { String::new() } else { bt };
        if !self.blend_theme_mix.is_finite() {
            self.blend_theme_mix = 0.35;
        }
        self.blend_theme_mix = self.blend_theme_mix.clamp(0.0, 1.0);
        if !self.underlying_theme_mix.is_finite() {
            self.underlying_theme_mix = default_underlying_theme_mix();
        }
        self.underlying_theme_mix = self.underlying_theme_mix.clamp(0.0, 1.0);
        self.game_music_fusion = match self.game_music_fusion.trim().to_ascii_lowercase().as_str() {
            "full" | "spectrum_overlay" | "beat_mechanics" | "zone_split" | "off" => {
                self.game_music_fusion.trim().to_ascii_lowercase()
            }
            _ => "full".to_string(),
        };
        self.game_music_trigger = match self.game_music_trigger.trim().to_ascii_lowercase().as_str() {
            "any_audio" | "media_only" => self.game_music_trigger.trim().to_ascii_lowercase(),
            _ => "any_audio".to_string(),
        };
        if !self.game_music_spectrum_mix.is_finite() {
            self.game_music_spectrum_mix = default_game_music_spectrum_mix();
        }
        self.game_music_spectrum_mix = self.game_music_spectrum_mix.clamp(0.0, 1.0);
        if !self.game_music_beat_mix.is_finite() {
            self.game_music_beat_mix = default_game_music_beat_mix();
        }
        self.game_music_beat_mix = self.game_music_beat_mix.clamp(0.0, 1.0);
        if !self.game_music_palette_mix.is_finite() {
            self.game_music_palette_mix = default_game_music_palette_mix();
        }
        self.game_music_palette_mix = self.game_music_palette_mix.clamp(0.0, 1.0);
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

fn default_openrgb_servers() -> Vec<String> {
    vec!["127.0.0.1:6742".to_string()]
}

fn default_network_led_count() -> usize {
    60
}

fn default_source_zone() -> String {
    "keyboard".to_string()
}

pub fn default_port_for_protocol(protocol: &str) -> u16 {
    match protocol.trim().to_ascii_lowercase().as_str() {
        "wled_drgb" | "wled" | "drgb" => 21324,
        "ddp" => 4048,
        "artnet" | "art-net" | "dmx" => 6454,
        _ => 21324,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkLedTarget {
    pub name: String,
    pub protocol: String,
    pub host: String,
    #[serde(default)]
    pub port: u16,
    #[serde(default = "default_network_led_count")]
    pub led_count: usize,
    #[serde(default)]
    pub universe: u16,
    #[serde(default = "default_source_zone")]
    pub source_zone: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl NetworkLedTarget {
    pub fn sanitize(&mut self) {
        self.name = self.name.trim().to_string();
        self.host = self.host.trim().to_string();
        self.protocol = match self.protocol.trim().to_ascii_lowercase().as_str() {
            "wled_drgb" | "wled" | "drgb" => "wled_drgb".to_string(),
            "ddp" => "ddp".to_string(),
            "artnet" | "art-net" | "dmx" => "artnet".to_string(),
            _ => "wled_drgb".to_string(),
        };
        if self.port == 0 {
            self.port = default_port_for_protocol(&self.protocol);
        }
        self.led_count = self.led_count.clamp(1, 1024);
        self.source_zone = match self.source_zone.trim().to_ascii_lowercase().as_str() {
            "keyboard" | "ambient" | "exhaust" | "ram" => {
                self.source_zone.trim().to_ascii_lowercase()
            }
            _ => "keyboard".to_string(),
        };
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformIntegrationsConfig {
    #[serde(default = "default_openrgb_servers")]
    pub openrgb_servers: Vec<String>,
    #[serde(default = "default_true")]
    pub wooting_hid_enabled: bool,
    #[serde(default = "default_true")]
    pub qmk_openrgb_hid_enabled: bool,
    #[serde(default = "default_true")]
    pub linux_sysfs_kbd_enabled: bool,
    #[serde(default)]
    pub razer_chroma_sdk_enabled: bool,
    #[serde(default = "default_true")]
    pub steelseries_gamesense_enabled: bool,
    #[serde(default)]
    pub network_targets: Vec<NetworkLedTarget>,
}

impl Default for PlatformIntegrationsConfig {
    fn default() -> Self {
        Self {
            openrgb_servers: default_openrgb_servers(),
            wooting_hid_enabled: true,
            qmk_openrgb_hid_enabled: true,
            linux_sysfs_kbd_enabled: true,
            razer_chroma_sdk_enabled: false,
            steelseries_gamesense_enabled: true,
            network_targets: Vec::new(),
        }
    }
}

impl PlatformIntegrationsConfig {
    pub fn sanitize(&mut self) {
        let mut servers = Vec::with_capacity(self.openrgb_servers.len());
        for raw in &self.openrgb_servers {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let normalized = if trimmed.contains(':') {
                trimmed.to_string()
            } else {
                format!("{trimmed}:6742")
            };
            if !servers.iter().any(|s: &String| s.eq_ignore_ascii_case(&normalized)) {
                servers.push(normalized);
            }
        }
        self.openrgb_servers = servers;

        let mut cleaned_targets = Vec::with_capacity(self.network_targets.len());
        for mut t in self.network_targets.drain(..) {
            t.sanitize();
            if t.name.is_empty() || t.host.is_empty() {
                continue;
            }
            if let Some(pos) = cleaned_targets
                .iter()
                .position(|x: &NetworkLedTarget| x.name.eq_ignore_ascii_case(&t.name))
            {
                cleaned_targets[pos] = t;
            } else {
                cleaned_targets.push(t);
            }
        }
        self.network_targets = cleaned_targets;
    }

    pub fn load() -> Self {
        let path = config_file("platforms.json");
        let mut cfg = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str::<PlatformIntegrationsConfig>(&s).ok())
            .unwrap_or_default();
        cfg.sanitize();
        cfg
    }

    pub fn save(&self) -> Result<()> {
        let mut stored = self.clone();
        stored.sanitize();
        write_json_atomic(&config_file("platforms.json"), &stored, false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_integrations_config_defaults_and_sanitizes() {
        let mut cfg = PlatformIntegrationsConfig::default();
        assert_eq!(cfg.openrgb_servers, vec!["127.0.0.1:6742"]);
        assert!(cfg.wooting_hid_enabled);
        assert!(cfg.qmk_openrgb_hid_enabled);
        assert!(cfg.linux_sysfs_kbd_enabled);
        assert!(!cfg.razer_chroma_sdk_enabled);
        assert!(cfg.steelseries_gamesense_enabled);
        assert!(cfg.network_targets.is_empty());

        cfg.openrgb_servers = vec!["127.0.0.1".into(), "127.0.0.1:6742".into(), "  ".into(), "192.0.2.10:6743".into()];
        cfg.network_targets = vec![
            NetworkLedTarget {
                name: " Desk Strip ".into(),
                protocol: "wled".into(),
                host: "192.0.2.20".into(),
                port: 0,
                led_count: 9999,
                universe: 0,
                source_zone: "unknown".into(),
                enabled: true,
            },
            NetworkLedTarget {
                name: "Wall".into(),
                protocol: "dmx".into(),
                host: "192.0.2.30".into(),
                port: 0,
                led_count: 0,
                universe: 2,
                source_zone: "ambient".into(),
                enabled: true,
            },
            NetworkLedTarget {
                name: "".into(),
                protocol: "ddp".into(),
                host: "192.0.2.40".into(),
                port: 0,
                led_count: 60,
                universe: 0,
                source_zone: "ram".into(),
                enabled: true,
            },
            NetworkLedTarget {
                name: "Matrix".into(),
                protocol: "DDP".into(),
                host: "192.0.2.50".into(),
                port: 0,
                led_count: 144,
                universe: 0,
                source_zone: "exhaust".into(),
                enabled: true,
            },
        ];
        cfg.sanitize();
        assert_eq!(cfg.openrgb_servers, vec!["127.0.0.1:6742", "192.0.2.10:6743"]);
        assert_eq!(cfg.network_targets.len(), 3);
        assert_eq!(cfg.network_targets[0].protocol, "wled_drgb");
        assert_eq!(cfg.network_targets[0].port, 21324);
        assert_eq!(cfg.network_targets[0].led_count, 1024);
        assert_eq!(cfg.network_targets[0].source_zone, "keyboard");
        assert_eq!(cfg.network_targets[1].protocol, "artnet");
        assert_eq!(cfg.network_targets[1].port, 6454);
        assert_eq!(cfg.network_targets[1].led_count, 1);
        assert_eq!(cfg.network_targets[1].source_zone, "ambient");
        assert_eq!(cfg.network_targets[2].protocol, "ddp");
        assert_eq!(cfg.network_targets[2].port, 4048);
        assert_eq!(cfg.network_targets[2].source_zone, "exhaust");
    }

    #[test]
    fn audio_config_defaults_and_sanitizes_dynamic_palette_fields() {
        let legacy_json = r#"{
            "capture_source": "auto",
            "sensitivity": 1.2,
            "beat_boost": 1.3,
            "room_noise_gate": 0.01,
            "auto_music_mode": true,
            "trigger_mode": "play",
            "selected_theme": "music_spectrum"
        }"#;
        let mut cfg: AudioConfig = serde_json::from_str(legacy_json).expect("legacy parse");
        cfg.sanitize();
        assert!(cfg.extra_colors.is_empty());
        assert_eq!(cfg.color_motion, "reactive");
        assert!((cfg.color_motion_speed - 1.0).abs() < 1e-6);
        assert!(cfg.auto_expand_palette);
        assert_eq!(cfg.blend_theme, "");
        assert!((cfg.blend_theme_mix - 0.35).abs() < 1e-6);
        assert!(cfg.auto_adopt_underlying_theme);
        assert!((cfg.underlying_theme_mix - 0.72).abs() < 1e-6);
        assert_eq!(cfg.game_music_fusion, "full");
        assert_eq!(cfg.game_music_trigger, "any_audio");
        assert!((cfg.game_music_spectrum_mix - 0.52).abs() < 1e-6);
        assert!((cfg.game_music_beat_mix - 0.70).abs() < 1e-6);
        assert!((cfg.game_music_palette_mix - 0.35).abs() < 1e-6);

        cfg.game_music_fusion = "weird_mode".into();
        cfg.game_music_trigger = "nope".into();
        cfg.game_music_spectrum_mix = 2.5;
        cfg.game_music_beat_mix = -0.3;
        cfg.game_music_palette_mix = f64::NAN;
        cfg.sanitize();
        assert_eq!(cfg.game_music_fusion, "full");
        assert_eq!(cfg.game_music_trigger, "any_audio");
        assert!((cfg.game_music_spectrum_mix - 1.0).abs() < 1e-6);
        assert!((cfg.game_music_beat_mix - 0.0).abs() < 1e-6);
        assert!((cfg.game_music_palette_mix - 0.35).abs() < 1e-6);

        cfg.extra_colors = vec![
            "#00f0ff".into(),
            "not-a-hex".into(),
            "00F0FF".into(),
            "ff00aa".into(),
        ];
        for i in 0..15 {
            cfg.extra_colors.push(format!("{i:02X}2040"));
        }
        cfg.color_motion = "invalid_mode".into();
        cfg.color_motion_speed = 9.0;
        cfg.blend_theme = " OFF ".into();
        cfg.blend_theme_mix = 1.7;
        cfg.underlying_theme_mix = f64::NAN;
        cfg.sanitize();

        assert_eq!(cfg.extra_colors.len(), 12);
        assert_eq!(cfg.extra_colors[0], "00F0FF");
        assert_eq!(cfg.extra_colors[1], "FF00AA");
        assert_eq!(cfg.color_motion, "reactive");
        assert!((cfg.color_motion_speed - 3.0).abs() < 1e-6);
        assert_eq!(cfg.blend_theme, "");
        assert!((cfg.blend_theme_mix - 1.0).abs() < 1e-6);
        assert!((cfg.underlying_theme_mix - 0.72).abs() < 1e-6);
        cfg.underlying_theme_mix = 2.4;
        cfg.sanitize();
        assert!((cfg.underlying_theme_mix - 1.0).abs() < 1e-6);
    }
}
