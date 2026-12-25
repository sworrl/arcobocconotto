use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

use crate::Color;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LiveAudioSnapshot {
    pub level: f64,
    pub beat: f64,
    pub bands: [f64; 8],
    #[serde(default)]
    pub bands20: [f64; 20],
    pub active: bool,
    pub is_music_effect: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExhaustConfig {
    pub mode: String,
    pub color_name: String,
    pub brightness: i32,
    pub speed: i32,
    #[serde(default = "default_true")]
    pub respect_blackout: bool,
}

fn default_true() -> bool {
    true
}

impl Default for ExhaustConfig {
    fn default() -> Self {
        Self {
            mode: "temp_cpu".to_string(),
            color_name: "thermal".to_string(),
            brightness: 4,
            speed: 2,
            respect_blackout: true,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ExhaustStatus {
    pub config: ExhaustConfig,
    pub cpu_temp_c: f64,
    pub gpu_temp_c: f64,
    pub mean_temp_c: f64,
    pub max_temp_c: f64,
    pub selected_temp_c: f64,
    pub cpu_load_pct: f64,
    pub active_color_id: u8,
    pub active_color_name: String,
    pub active_color_hex: String,
    pub active_color_rgb: Color,
    pub active_brightness: u8,
    pub active_brightness_pct: i32,
    pub active_effect: u8,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventWaveMorphology {
    RadialRing,
    SpiralVortex,
    DiamondShock,
    CrossBeam,
    BowWake,
    TidalBore,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameEventSignature {
    pub event_name: String,
    pub crest_color: Color,
    pub crest_hex: String,
    pub wake_color: Color,
    pub wake_hex: String,
    pub morphology: EventWaveMorphology,
    pub speed: f64,
    pub wavelength: f64,
    pub width: f64,
    pub damping: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GameGenerativeTheme {
    pub game_id: String,
    pub game_name: String,
    pub platform: String,
    pub kind: String,
    pub category: String,
    pub seed: u64,
    pub archetype: String,
    pub recommended_effect: String,
    pub key_profile: String,
    pub motion_hint: String,
    pub ambient_palette: [Color; 4],
    pub ambient_hex: [String; 4],
    pub wave_turbulence: f64,
    pub wave_speed_scale: f64,
    #[serde(default)]
    pub input_mode: String,
    #[serde(default)]
    pub mechanics_profile: String,
    #[serde(default)]
    pub palette_source: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub artwork_palette: Vec<String>,
    #[serde(default)]
    pub event_map: HashMap<String, GameEventSignature>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerConfig {
    pub influence_mode: String,
    pub influence_pct: i32,
    pub wake_on_input: bool,
    pub exhaust_boost: bool,
    pub led_mode: String,
    pub led_color_name: String,
    pub led_speed: i32,
    pub profile_slot: i32,
}

impl Default for ControllerConfig {
    fn default() -> Self {
        Self {
            influence_mode: "overlay".to_string(),
            influence_pct: 85,
            wake_on_input: true,
            exhaust_boost: true,
            led_mode: "sync_rig".to_string(),
            led_color_name: "rig".to_string(),
            led_speed: 3,
            profile_slot: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ControllerInputState {
    pub active: bool,
    pub buttons_mask: u16,
    #[serde(default)]
    pub button_names: Vec<String>,
    pub left_trigger: f64,
    pub right_trigger: f64,
    pub left_stick_x: f64,
    pub left_stick_y: f64,
    pub right_stick_x: f64,
    pub right_stick_y: f64,
    #[serde(default)]
    pub last_input_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ControllerButtonEvent {
    pub seq: u64,
    pub button: String,
    pub row: f64,
    pub col: f64,
    pub hue: f64,
    pub color: Color,
    pub wake_color: Color,
    pub morphology: EventWaveMorphology,
    pub at: DateTime<Utc>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ControllerStatus {
    pub config: ControllerConfig,
    pub connected: bool,
    pub connection_type: String,
    pub device_name: String,
    pub active_pid: String,
    pub vendor_hid_ready: bool,
    pub gamepad_ready: bool,
    pub hardware_led_synced: bool,
    pub active_led_color_hex: String,
    pub active_led_color_rgb: Color,
    pub active_game_theme: GameGenerativeTheme,
    pub input: ControllerInputState,
    #[serde(default)]
    pub recent_events: Vec<ControllerButtonEvent>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CopilotControlConfig {
    pub controller_mode: String,
    pub color_scheme_mode: String,
    pub custom_color_hex: String,
    pub halo_enabled: bool,
    pub chat_enabled: bool,
    pub wheel_index: i32,
    #[serde(default)]
    pub updated_unix_ms: i64,
}

impl Default for CopilotControlConfig {
    fn default() -> Self {
        Self {
            controller_mode: "auto".to_string(),
            color_scheme_mode: "auto".to_string(),
            custom_color_hex: "#FFAB2E".to_string(),
            halo_enabled: true,
            chat_enabled: true,
            wheel_index: 0,
            updated_unix_ms: 0,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CopilotPTTState {
    pub controller: String,
    pub controller_mode: String,
    pub color_scheme_mode: String,
    pub copilot_service_live: bool,
    pub stalwart_live: bool,
    pub chat_enabled: bool,
    pub nebula_enabled: bool,
    pub state_mode: i32,
    pub held: bool,
    pub hold_progress: f64,
    pub wheel_open: bool,
    pub wheel_index: i32,
    pub wheel_target: String,
    pub short_press_active: bool,
    pub launch_active: bool,
    pub launched_index: i32,
    pub tap_latched: bool,
    pub halo_enabled: bool,
    pub button_color: Color,
    pub secondary_color: Color,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub key_id: String,
    pub auth_token: String,
    pub paired_at: DateTime<Utc>,
    pub last_seen: DateTime<Utc>,
    #[serde(default)]
    pub last_ip: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingSession {
    pub session_id: String,
    pub client_id: String,
    pub device_name: String,
    pub platform: String,
    #[serde(default)]
    pub app_version: String,
    pub code: String,
    pub display_code: String,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
    #[serde(default)]
    pub client_ip: String,
}
