use anyhow::Result;
use chrono::Utc;
use std::fs;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use arco_core::{
    config_file, runtime_temp_file, write_json_atomic, Color, ControllerButtonEvent,
    ControllerConfig, ControllerInputState, ControllerStatus, EventWaveMorphology,
    GameEventSignature,
};

use crate::exhaust::lookup_named_color;
use crate::game_theme::get_active_game_theme;
use crate::hid_io::enumerate_hid_paths_filtered;
use crate::hid_io::os::{open_hid_device, open_hid_feature_device};
use crate::live_state::LiveStatePublisher;
use crate::thermal::note_user_activity;

pub const VENDOR_ID_8BITDO: u16 = 0x2DC8;
pub const PID_ULTIMATE2_DOCK: u16 = 0x6013;
pub const PID_ULTIMATE2_XIN: u16 = 0x310B;
pub const PID_ULTIMATE2_USB: u16 = 0x6012;
pub const PID_ULTIMATE2_BT: u16 = 0x600F;
pub const PID_ULTIMATE2_BTRR: u16 = 0x6011;
pub const PID_ULTIMATE2_24G: u16 = 0x3012;
pub const PID_ULTIMATE2_24GRR: u16 = 0x3013;
pub const PID_ULTIMATE_BT: u16 = 0x6006;
pub const PID_ULTIMATE_2C: u16 = 0x310A;
pub const PID_PRO3: u16 = 0x6009;

pub const U2_STRUCT_TOTAL_SIZE: u16 = 0x0638;
pub const U2_ENABLE_MODIFY_FLAG: u32 = 0x20200911;

pub const XINPUT_BTN_DPAD_UP: u16 = 0x0001;
pub const XINPUT_BTN_DPAD_DOWN: u16 = 0x0002;
pub const XINPUT_BTN_DPAD_LEFT: u16 = 0x0004;
pub const XINPUT_BTN_DPAD_RIGHT: u16 = 0x0008;
pub const XINPUT_BTN_START: u16 = 0x0010;
pub const XINPUT_BTN_BACK: u16 = 0x0020;
pub const XINPUT_BTN_LEFT_THUMB: u16 = 0x0040;
pub const XINPUT_BTN_RIGHT_THUMB: u16 = 0x0080;
pub const XINPUT_BTN_LEFT_SHOULDER: u16 = 0x0100;
pub const XINPUT_BTN_RIGHT_SHOULDER: u16 = 0x0200;
pub const XINPUT_BTN_GUIDE: u16 = 0x0400;
pub const XINPUT_BTN_A: u16 = 0x1000;
pub const XINPUT_BTN_B: u16 = 0x2000;
pub const XINPUT_BTN_X: u16 = 0x4000;
pub const XINPUT_BTN_Y: u16 = 0x8000;

struct ButtonSpec {
    mask: u16,
    name: &'static str,
    row: f64,
    col: f64,
    hue: f64,
    col_rgb: Color,
}

const BUTTON_SPECS: &[ButtonSpec] = &[
    ButtonSpec { mask: XINPUT_BTN_A, name: "A", row: 4.0, col: 15.0, hue: 0.36, col_rgb: Color::new(0, 255, 110) },
    ButtonSpec { mask: XINPUT_BTN_B, name: "B", row: 3.0, col: 16.5, hue: 0.99, col_rgb: Color::new(255, 35, 65) },
    ButtonSpec { mask: XINPUT_BTN_X, name: "X", row: 3.0, col: 13.5, hue: 0.56, col_rgb: Color::new(35, 150, 255) },
    ButtonSpec { mask: XINPUT_BTN_Y, name: "Y", row: 2.0, col: 15.0, hue: 0.14, col_rgb: Color::new(255, 210, 0) },
    ButtonSpec { mask: XINPUT_BTN_DPAD_UP, name: "DPad-Up", row: 2.0, col: 4.0, hue: 0.50, col_rgb: Color::new(0, 240, 255) },
    ButtonSpec { mask: XINPUT_BTN_DPAD_DOWN, name: "DPad-Down", row: 4.0, col: 4.0, hue: 0.52, col_rgb: Color::new(0, 180, 255) },
    ButtonSpec { mask: XINPUT_BTN_DPAD_LEFT, name: "DPad-Left", row: 3.0, col: 2.5, hue: 0.72, col_rgb: Color::new(150, 75, 255) },
    ButtonSpec { mask: XINPUT_BTN_DPAD_RIGHT, name: "DPad-Right", row: 3.0, col: 5.5, hue: 0.45, col_rgb: Color::new(0, 255, 190) },
    ButtonSpec { mask: XINPUT_BTN_LEFT_SHOULDER, name: "LB", row: 1.0, col: 3.0, hue: 0.55, col_rgb: Color::new(0, 225, 255) },
    ButtonSpec { mask: XINPUT_BTN_RIGHT_SHOULDER, name: "RB", row: 1.0, col: 16.0, hue: 0.85, col_rgb: Color::new(255, 65, 225) },
    ButtonSpec { mask: XINPUT_BTN_LEFT_THUMB, name: "L3", row: 3.0, col: 5.0, hue: 0.50, col_rgb: Color::new(80, 255, 255) },
    ButtonSpec { mask: XINPUT_BTN_RIGHT_THUMB, name: "R3", row: 3.5, col: 13.0, hue: 0.80, col_rgb: Color::new(220, 80, 255) },
    ButtonSpec { mask: XINPUT_BTN_START, name: "Start", row: 2.0, col: 10.5, hue: 0.16, col_rgb: Color::new(255, 240, 180) },
    ButtonSpec { mask: XINPUT_BTN_BACK, name: "Select", row: 2.0, col: 8.5, hue: 0.60, col_rgb: Color::new(120, 180, 255) },
    ButtonSpec { mask: XINPUT_BTN_GUIDE, name: "Home", row: 1.0, col: 9.5, hue: 0.11, col_rgb: Color::new(255, 165, 30) },
];

#[derive(Clone)]
pub struct KineticWave {
    pub origin_row: f64,
    pub origin_col: f64,
    pub dir_row: f64,
    pub dir_col: f64,
    pub morphology: EventWaveMorphology,
    pub speed: f64,
    pub width: f64,
    pub energy: f64,
    pub duration: f64,
    pub wavelen: f64,
    pub damping: f64,
    pub color: Color,
    pub tail_color: Color,
    pub born_at: Instant,
}

pub fn crc16_ibm_8bitdo(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in data {
        crc ^= b as u16;
        for _ in 0..8 {
            if (crc & 0x0001) != 0 {
                crc = (crc >> 1) ^ 0xA001;
            } else {
                crc >>= 1;
            }
        }
    }
    crc
}

pub fn build_8bitdo_framed_packet(pid: u16, inner: &[u8]) -> [u8; 64] {
    let _ = pid;
    let mut pkt = [0u8; 64];
    let n = inner.len().min(0x3D);
    // Every Ultimate 2 transport that exposes the config channel uses output report
    // 0x81 with a 0x04 payload header: DInput cable (PID 6012), XInput cable / 2.4G
    // dongle (PID 310B), and the 2.4G dongle itself (PID 6013). The length-prefixed
    // `81 <n+1> 04` variant belongs to the 1st-gen Ultimate Bluetooth, not this pad.
    pkt[0] = 0x81;
    pkt[1] = 0x04;
    pkt[2..2 + n].copy_from_slice(&inner[..n]);
    pkt
}

pub fn build_ultimate2_chunk_packet(
    pid: u16,
    cmd_lo: u16,
    cmd_hi: u16,
    struct_offset: u16,
    total_size: u16,
    payload: &[u8],
) -> [u8; 64] {
    let chunk_len = payload.len().min(0x2D);
    let mut inner = vec![0u8; 16 + chunk_len];
    inner[0..2].copy_from_slice(&cmd_lo.to_le_bytes());
    inner[2..4].copy_from_slice(&cmd_hi.to_le_bytes());
    let crc = if chunk_len > 0 {
        inner[16..16 + chunk_len].copy_from_slice(&payload[..chunk_len]);
        crc16_ibm_8bitdo(&payload[..chunk_len])
    } else {
        0
    };
    inner[4..6].copy_from_slice(&(chunk_len as u16).to_le_bytes());
    inner[6..8].copy_from_slice(&crc.to_le_bytes());
    inner[8..12].copy_from_slice(&(total_size as u32).to_le_bytes());
    inner[12..16].copy_from_slice(&(struct_offset as u32).to_le_bytes());
    build_8bitdo_framed_packet(pid, &inner)
}

pub fn build_ultimate2_short_cmd(pid: u16, cmd_lo: u16, cmd_hi: u16) -> [u8; 64] {
    let mut inner = [0u8; 16];
    inner[0..2].copy_from_slice(&cmd_lo.to_le_bytes());
    inner[2..4].copy_from_slice(&cmd_hi.to_le_bytes());
    build_8bitdo_framed_packet(pid, &inner)
}

pub fn build_ultimate2_theme_select_packet(pid: u16, theme_val: u16) -> [u8; 64] {
    build_ultimate2_short_cmd(pid, 0x0040, theme_val)
}

fn pack_rgb24(c: Color) -> [u8; 4] {
    [c.b, c.g, c.r, 0x00]
}

pub fn build_ultimate2_dynamic_packets(pid: u16, slot: i32, fg: Color, bg: Color) -> Vec<[u8; 64]> {
    debug_assert!((0..3).contains(&slot), "Ultimate 2 slots are zero-based (0..=2)");
    let mut payload = [0u8; 12];
    payload[0..4].copy_from_slice(&U2_ENABLE_MODIFY_FLAG.to_le_bytes());
    payload[4..8].copy_from_slice(&pack_rgb24(fg));
    payload[8..12].copy_from_slice(&pack_rgb24(bg));
    let off = (0x04B8 + slot * 12) as u16;
    vec![
        build_ultimate2_chunk_packet(pid, 0x0001, 0x0000, off, U2_STRUCT_TOTAL_SIZE, &payload),
        build_ultimate2_short_cmd(pid, 0x0006, 0x0123),
    ]
}

pub fn build_ultimate2_hotwheel_packets(pid: u16, slot: i32, fg: Color, bg: Color, speed: i32) -> Vec<[u8; 64]> {
    debug_assert!((0..3).contains(&slot), "Ultimate 2 slots are zero-based (0..=2)");
    let mut payload = [0u8; 16];
    payload[0..4].copy_from_slice(&U2_ENABLE_MODIFY_FLAG.to_le_bytes());
    payload[4..8].copy_from_slice(&pack_rgb24(fg));
    payload[8..12].copy_from_slice(&pack_rgb24(bg));
    payload[12] = speed.clamp(1, 15) as u8;
    let off = (0x04DC + slot * 16) as u16;
    vec![
        build_ultimate2_chunk_packet(pid, 0x0001, 0x0000, off, U2_STRUCT_TOTAL_SIZE, &payload),
        build_ultimate2_short_cmd(pid, 0x0006, 0x0123),
    ]
}

pub fn build_ultimate2_single_packets(pid: u16, slot: i32, ring_colors: &[Color; 24]) -> Vec<[u8; 64]> {
    debug_assert!((0..3).contains(&slot), "Ultimate 2 slots are zero-based (0..=2)");
    let mut payload = [0u8; 100];
    payload[0..4].copy_from_slice(&U2_ENABLE_MODIFY_FLAG.to_le_bytes());
    for (i, &c) in ring_colors.iter().enumerate() {
        payload[4 + i * 4..8 + i * 4].copy_from_slice(&pack_rgb24(c));
    }
    let base = (0x050C + slot * 100) as u16;
    vec![
        build_ultimate2_chunk_packet(pid, 0x0001, 0x0000, base, U2_STRUCT_TOTAL_SIZE, &payload[0..45]),
        build_ultimate2_chunk_packet(pid, 0x0001, 0x0000, base + 45, U2_STRUCT_TOTAL_SIZE, &payload[45..90]),
        build_ultimate2_chunk_packet(pid, 0x0001, 0x0000, base + 90, U2_STRUCT_TOTAL_SIZE, &payload[90..100]),
        build_ultimate2_short_cmd(pid, 0x0006, 0x0123),
    ]
}

fn normalize_cfg(cfg: &mut ControllerConfig) {
    let im = cfg.influence_mode.trim().to_lowercase();
    cfg.influence_mode = match im.as_str() {
        "overlay" | "dedicated" | "wake_only" | "off" => im,
        _ => "overlay".to_string(),
    };
    cfg.influence_pct = cfg.influence_pct.clamp(20, 100);
    let lm = cfg.led_mode.trim().to_lowercase();
    cfg.led_mode = match lm.as_str() {
        "sync_rig" | "fire_ring" | "tracing" | "ring" | "off" => lm,
        _ => "sync_rig".to_string(),
    };
    let cn = cfg.led_color_name.trim().to_lowercase();
    cfg.led_color_name = if cn.is_empty() { "rig".to_string() } else { cn };
    cfg.led_speed = cfg.led_speed.clamp(1, 5);
    cfg.profile_slot = cfg.profile_slot.clamp(0, 3);
}

struct Tracker {
    started: bool,
    cfg: ControllerConfig,
    last_cfg_check: Instant,
    last_cfg_mod: Option<SystemTime>,
    connected: bool,
    conn_type: String,
    device_name: String,
    active_pid: u16,
    vendor_hid_path: String,
    vendor_hid_ready: bool,
    ble_gamepad_ready: bool,
    gamepad_ready: bool,
    hw_led_synced: bool,
    last_hw_write: Option<Instant>,
    last_hw_mode: String,
    last_hw_color: Color,
    last_hw_speed: i32,
    force_hw_sync: bool,
    rig_accent: Color,
    rig_secondary: Color,
    input: ControllerInputState,
    last_input_instant: Option<Instant>,
    smooth_lx: f64,
    smooth_ly: f64,
    smooth_rx: f64,
    smooth_ry: f64,
    smooth_lt: f64,
    smooth_rt: f64,
    vel_lx: f64,
    vel_ly: f64,
    vel_rx: f64,
    vel_ry: f64,
    prev_buttons: u16,
    event_seq: u64,
    recent_events: Vec<ControllerButtonEvent>,
    kinetic_waves: Vec<KineticWave>,
}

static CONTROLLER: LazyLock<Mutex<Tracker>> = LazyLock::new(|| {
    let mut cfg = fs::read_to_string(config_file("controller_8bitdo.json"))
        .ok()
        .and_then(|s| serde_json::from_str::<ControllerConfig>(&s).ok())
        .unwrap_or_default();
    normalize_cfg(&mut cfg);
    Mutex::new(Tracker {
        started: false,
        cfg,
        last_cfg_check: Instant::now() - Duration::from_secs(10),
        last_cfg_mod: None,
        connected: false,
        conn_type: "Disconnected".to_string(),
        device_name: "8BitDo Ultimate 2 Wireless".to_string(),
        active_pid: 0,
        vendor_hid_path: String::new(),
        vendor_hid_ready: false,
        ble_gamepad_ready: false,
        gamepad_ready: false,
        hw_led_synced: false,
        last_hw_write: None,
        last_hw_mode: String::new(),
        last_hw_color: Color::BLACK,
        last_hw_speed: 0,
        force_hw_sync: true,
        rig_accent: Color::new(0, 240, 255),
        rig_secondary: Color::new(155, 0, 255),
        input: ControllerInputState::default(),
        last_input_instant: None,
        smooth_lx: 0.0,
        smooth_ly: 0.0,
        smooth_rx: 0.0,
        smooth_ry: 0.0,
        smooth_lt: 0.0,
        smooth_rt: 0.0,
        vel_lx: 0.0,
        vel_ly: 0.0,
        vel_rx: 0.0,
        vel_ry: 0.0,
        prev_buttons: 0,
        event_seq: 0,
        recent_events: Vec::new(),
        kinetic_waves: Vec::new(),
    })
});

impl Tracker {
    fn resolve_target_led_color(&self) -> (Color, Color) {
        if self.cfg.led_color_name == "rig" || self.cfg.led_mode == "sync_rig" {
            return (self.rig_accent, self.rig_secondary);
        }
        if let Some(c) = Color::try_from_hex(&self.cfg.led_color_name) {
            return (c, Color::new(c.r / 4, c.g / 4, c.b / 4));
        }
        if let Some((_, c, _)) = lookup_named_color(&self.cfg.led_color_name) {
            return (c, Color::new(c.r / 4, c.g / 4, c.b / 4));
        }
        (self.rig_accent, self.rig_secondary)
    }

    fn reload_cfg(&mut self) {
        if self.last_cfg_check.elapsed() < Duration::from_millis(750) {
            return;
        }
        self.last_cfg_check = Instant::now();
        let path = config_file("controller_8bitdo.json");
        if let Ok(meta) = fs::metadata(&path) {
            let mt = meta.modified().ok();
            if mt != self.last_cfg_mod {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(mut parsed) = serde_json::from_str::<ControllerConfig>(&raw) {
                        normalize_cfg(&mut parsed);
                        self.force_hw_sync = true;
                        self.cfg = parsed;
                        self.last_cfg_mod = mt;
                    }
                }
            }
        }
    }

    fn push_gamepad_sample(&mut self, mask: u16, lt: f64, rt: f64, lx: f64, ly: f64, rx: f64, ry: f64) {
        let now = Instant::now();
        self.vel_lx = lx - self.smooth_lx;
        self.vel_ly = ly - self.smooth_ly;
        self.vel_rx = rx - self.smooth_rx;
        self.vel_ry = ry - self.smooth_ry;
        self.smooth_lx += (lx - self.smooth_lx) * 0.45;
        self.smooth_ly += (ly - self.smooth_ly) * 0.45;
        self.smooth_rx += (rx - self.smooth_rx) * 0.45;
        self.smooth_ry += (ry - self.smooth_ry) * 0.45;
        self.smooth_lt += (lt - self.smooth_lt) * 0.45;
        self.smooth_rt += (rt - self.smooth_rt) * 0.45;

        let newly_pressed = mask & !self.prev_buttons;
        self.prev_buttons = mask;

        let any_input = mask != 0
            || lt > 0.08
            || rt > 0.08
            || lx.hypot(ly) > 0.18
            || rx.hypot(ry) > 0.18;

        let theme = get_active_game_theme();
        let mut held = Vec::new();
        for spec in BUTTON_SPECS {
            if (mask & spec.mask) != 0 {
                held.push(spec.name.to_string());
            }
            if (newly_pressed & spec.mask) != 0 {
                self.event_seq += 1;
                let sig = theme.event_map.get(spec.name).cloned().unwrap_or(GameEventSignature {
                    event_name: spec.name.to_string(),
                    crest_color: spec.col_rgb,
                    crest_hex: spec.col_rgb.to_hash_hex(),
                    wake_color: theme.ambient_palette[1],
                    wake_hex: theme.ambient_palette[1].to_hash_hex(),
                    morphology: EventWaveMorphology::RadialRing,
                    speed: 18.5,
                    wavelength: 2.65,
                    width: 2.2,
                    damping: 1.55,
                });
                self.recent_events.push(ControllerButtonEvent {
                    seq: self.event_seq,
                    button: spec.name.to_string(),
                    row: spec.row,
                    col: spec.col,
                    hue: spec.hue,
                    color: sig.crest_color,
                    wake_color: sig.wake_color,
                    morphology: sig.morphology,
                    at: Utc::now(),
                });
                self.kinetic_waves.push(KineticWave {
                    origin_row: spec.row,
                    origin_col: spec.col,
                    dir_row: 0.0,
                    dir_col: 0.0,
                    morphology: sig.morphology,
                    speed: sig.speed,
                    width: sig.width,
                    energy: 1.10,
                    duration: 1.45,
                    wavelen: sig.wavelength,
                    damping: sig.damping,
                    color: sig.crest_color,
                    tail_color: sig.wake_color,
                    born_at: now,
                });
            }
        }
        if self.recent_events.len() > 32 {
            let drain = self.recent_events.len() - 32;
            self.recent_events.drain(0..drain);
        }
        self.kinetic_waves.retain(|w| w.born_at.elapsed() < Duration::from_millis(2400));

        self.input.buttons_mask = mask;
        self.input.button_names = held;
        self.input.left_trigger = lt;
        self.input.right_trigger = rt;
        self.input.left_stick_x = lx;
        self.input.left_stick_y = ly;
        self.input.right_stick_x = rx;
        self.input.right_stick_y = ry;
        if any_input {
            self.last_input_instant = Some(now);
            self.input.last_input_at = Some(Utc::now());
            self.input.active = true;
            if self.cfg.wake_on_input && self.cfg.influence_mode != "off" {
                note_user_activity();
            }
        } else {
            self.input.active = self
                .last_input_instant
                .map(|t| t.elapsed() < Duration::from_secs(4))
                .unwrap_or(false);
        }
    }
}

#[cfg(windows)]
fn poll_xinput() -> Option<(u16, f64, f64, f64, f64, f64, f64)> {
    use windows::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
    for idx in 0..4u32 {
        let mut st = XINPUT_STATE::default();
        if unsafe { XInputGetState(idx, &mut st) } == 0 {
            let g = st.Gamepad;
            let norm_axis = |v: i16, dz: f64| -> f64 {
                let fv = v as f64 / 32767.0;
                if fv.abs() < dz { 0.0 } else { ((fv.abs() - dz) / (1.0 - dz)).copysign(fv).clamp(-1.0, 1.0) }
            };
            return Some((
                g.wButtons.0,
                g.bLeftTrigger as f64 / 255.0,
                g.bRightTrigger as f64 / 255.0,
                norm_axis(g.sThumbLX, 0.14),
                norm_axis(g.sThumbLY, 0.14),
                norm_axis(g.sThumbRX, 0.14),
                norm_axis(g.sThumbRY, 0.14),
            ));
        }
    }
    None
}

#[cfg(not(windows))]
fn poll_xinput() -> Option<(u16, f64, f64, f64, f64, f64, f64)> {
    None
}

fn discover_8bitdo_vendor_hid() -> Option<(String, u16)> {
    for path in enumerate_hid_paths_filtered(VENDOR_ID_8BITDO, None) {
        if let Ok(h) = open_hid_device(&path, true).or_else(|_| open_hid_device(&path, false)) {
            if h.info.vendor_id == VENDOR_ID_8BITDO
                && matches!(
                    h.info.product_id,
                    PID_ULTIMATE2_DOCK
                        | PID_ULTIMATE2_XIN
                        | PID_ULTIMATE2_USB
                        | PID_ULTIMATE2_BT
                        | PID_ULTIMATE2_BTRR
                        | PID_ULTIMATE2_24G
                        | PID_ULTIMATE2_24GRR
                        | PID_ULTIMATE_BT
                        | PID_ULTIMATE_2C
                        | PID_PRO3
                )
                && (h.info.usage_page == 0xFFA0
                    || (h.info.usage_page >= 0xFF00 && h.info.output_len >= 32)
                    || path.to_lowercase().contains("mi_02"))
            {
                return Some((path, h.info.product_id));
            }
        }
    }
    None
}

/// Detects the Ultimate 2 Wireless gamepad interface exposed over Bluetooth LE.
///
/// Its Windows path is `HID#{00001812-...}_DEV_VID&122DC8_PID&6012...`: the 0x12
/// prefix is the Bluetooth SIG vendor-id source, so it does not match the classic
/// `VID_2DC8&PID_xxxx` pattern. In this mode Windows exposes only the standard HID
/// gamepad collection (usage page 0x0001, 5-byte output reports); the 0xFFA0/0xFF7A
/// LED configuration collection is not exposed at all, so this cannot be used for
/// Fire Ring writes. The old matcher missed the path entirely and reported
/// "Disconnected" even though the controller was connected and awake.
fn discover_8bitdo_ble_gamepad() -> Option<(String, u16)> {
    for path in enumerate_hid_paths_filtered(VENDOR_ID_8BITDO, None) {
        let lower = path.to_ascii_lowercase();
        if !lower.contains("dev_vid&") {
            continue;
        }
        let Ok(h) = open_hid_feature_device(&path) else { continue };
        if h.info.vendor_id == VENDOR_ID_8BITDO
            && matches!(
                h.info.product_id,
                PID_ULTIMATE2_USB | PID_ULTIMATE2_BT | PID_ULTIMATE2_BTRR | PID_PRO3
            )
            && h.info.usage_page == 0x0001
            && matches!(h.info.usage, 0x0004 | 0x0005)
        {
            return Some((path, h.info.product_id));
        }
    }
    None
}

/// Active LED theme values for command 0x40, as used by Ultimate Software V2:
/// 2 = dynamic / light-tracing, 3 = hotwheel / Fire Ring, 4 = custom per-LED, 5 = off.
fn ultimate2_theme_value(led_mode: &str) -> u16 {
    match led_mode {
        "off" => 5,
        "tracing" => 2,
        "fire_ring" => 3,
        "ring" | "sync_rig" => 4,
        _ => 4,
    }
}

/// 24 per-LED colours for the two 12-LED Fire Rings: a smooth dual-tone gradient
/// around each ring, matching the old Go `sync_rig` implementation.
fn fire_ring_gradient(fg: Color, bg: Color) -> [Color; 24] {
    std::array::from_fn(|i| {
        let angle = (i % 12) as f64 / 12.0 * std::f64::consts::TAU;
        let w = 0.5 + 0.5 * angle.cos();
        let mix = |a: u8, b: u8| -> u8 {
            ((a as f64 * w + b as f64 * (1.0 - w)).round()).clamp(0.0, 255.0) as u8
        };
        Color::new(mix(fg.r, bg.r), mix(fg.g, bg.g), mix(fg.b, bg.b))
    })
}

fn sync_fire_ring_hardware(path: &str, pid: u16, cfg: &ControllerConfig, fg: Color, bg: Color) -> Result<()> {
    let h = open_hid_device(path, true)?;
    let _ = h.write_file_report(&build_ultimate2_short_cmd(pid, 0x0007, 0x0001));
    std::thread::sleep(Duration::from_millis(8));
    // `profile_slot` is user-facing 0 = all profiles, 1..=3 = one profile.
    // The controller's LED records are zero-based, so slot 1 lives at index 0.
    let slots: Vec<i32> = if (1..=3).contains(&cfg.profile_slot) {
        vec![cfg.profile_slot - 1]
    } else {
        vec![0, 1, 2]
    };
    let theme_val = ultimate2_theme_value(cfg.led_mode.as_str());
    if cfg.led_mode != "off" {
        let solid_ring = [fg; 24];
        let gradient_ring = fire_ring_gradient(fg, bg);
        for slot in slots {
            let pkts = match cfg.led_mode.as_str() {
                "tracing" => build_ultimate2_dynamic_packets(pid, slot, fg, bg),
                "fire_ring" => build_ultimate2_hotwheel_packets(pid, slot, fg, bg, cfg.led_speed),
                "ring" => build_ultimate2_single_packets(pid, slot, &solid_ring),
                "sync_rig" => build_ultimate2_single_packets(pid, slot, &gradient_ring),
                _ => Vec::new(),
            };
            for pkt in pkts {
                h.write_file_report(&pkt)?;
                std::thread::sleep(Duration::from_millis(4));
            }
        }
    }
    h.write_file_report(&build_ultimate2_theme_select_packet(pid, theme_val))?;
    std::thread::sleep(Duration::from_millis(6));
    let _ = h.write_file_report(&build_ultimate2_short_cmd(pid, 0x0007, 0x0000));
    Ok(())
}

pub fn ensure_controller_tracker_started() {
    let mut g = CONTROLLER.lock().unwrap();
    if g.started {
        return;
    }
    g.started = true;
    drop(g);

    std::thread::spawn(|| {
        let mut last_hid_scan = Instant::now() - Duration::from_secs(10);
        let mut last_state_save = Instant::now();
        // The controller's observed state is usually identical between polls while idle.
        // Publish immediately (sub-seconds) for real changes, but let `updated_at`
        // heartbeats refresh the temp file only every ~2s instead of every 400ms.
        let mut live_state =
            LiveStatePublisher::new(Duration::from_secs(2), Duration::from_millis(250));
        let mut active_gamepad = false;
        loop {
            std::thread::sleep(Duration::from_millis(if active_gamepad { 16 } else { 250 }));
            let x_sample = poll_xinput();
            let scan_interval = if active_gamepad {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(5)
            };
            let scan_hid = last_hid_scan.elapsed() >= scan_interval;
            let hid_found = if scan_hid {
                last_hid_scan = Instant::now();
                discover_8bitdo_vendor_hid()
            } else {
                None
            };
            let ble_found = if scan_hid {
                discover_8bitdo_ble_gamepad()
            } else {
                None
            };

            let maybe_hw_sync = {
                let mut g = CONTROLLER.lock().unwrap();
                g.reload_cfg();
                let vendor_present = hid_found.is_some();
                if let Some((path, pid)) = hid_found {
                    if g.vendor_hid_path != path || g.active_pid != pid {
                        g.force_hw_sync = true;
                    }
                    g.vendor_hid_path = path;
                    g.active_pid = pid;
                    g.vendor_hid_ready = true;
                } else if scan_hid {
                    // The configuration interface disappeared (unplugged, asleep,
                    // or switched to Bluetooth LE). Never leave a stale "ready".
                    g.vendor_hid_ready = false;
                    g.vendor_hid_path.clear();
                    g.hw_led_synced = false;
                }
                if scan_hid {
                    g.ble_gamepad_ready = ble_found.is_some();
                    if let Some((_path, pid)) = ble_found {
                        if !vendor_present {
                            g.active_pid = pid;
                        }
                    } else {
                        if !vendor_present && x_sample.is_none() {
                            g.active_pid = 0;
                        }
                    }
                }
                if let Some((mask, lt, rt, lx, ly, rx, ry)) = x_sample {
                    g.gamepad_ready = true;
                    g.connected = true;
                    g.conn_type = if g.vendor_hid_ready { "2.4G Wireless Active".to_string() } else { "Gamepad Ready".to_string() };
                    g.push_gamepad_sample(mask, lt, rt, lx, ly, rx, ry);
                } else if g.ble_gamepad_ready {
                    // Bluetooth LE firmware exposes the gamepad but no configurable
                    // LED collection; keep that distinction visible in the status.
                    g.gamepad_ready = true;
                    g.connected = true;
                    g.conn_type = "Bluetooth LE (RGB control unavailable)".to_string();
                } else {
                    g.gamepad_ready = false;
                    g.connected = g.vendor_hid_ready;
                    if !g.connected {
                        g.conn_type = "Disconnected".to_string();
                    }
                }
                active_gamepad = x_sample.is_some() || g.connected || g.vendor_hid_ready || g.ble_gamepad_ready;
                let (fg, bg) = g.resolve_target_led_color();
                let changed = g.force_hw_sync
                    || g.last_hw_mode != g.cfg.led_mode
                    || g.last_hw_color != fg
                    || g.last_hw_speed != g.cfg.led_speed;
                if g.vendor_hid_ready && !g.vendor_hid_path.is_empty() && (changed || g.last_hw_write.map(|t| t.elapsed() >= Duration::from_secs(10)).unwrap_or(true)) {
                    g.force_hw_sync = false;
                    g.last_hw_mode = g.cfg.led_mode.clone();
                    g.last_hw_color = fg;
                    g.last_hw_speed = g.cfg.led_speed;
                    g.last_hw_write = Some(Instant::now());
                    Some((g.vendor_hid_path.clone(), g.active_pid, g.cfg.clone(), fg, bg))
                } else {
                    None
                }
            };

            if let Some((path, pid, cfg, fg, bg)) = maybe_hw_sync {
                let ok = sync_fire_ring_hardware(&path, pid, &cfg, fg, bg).is_ok();
                CONTROLLER.lock().unwrap().hw_led_synced = ok;
            }
            if last_state_save.elapsed() >= Duration::from_millis(400) {
                last_state_save = Instant::now();
                let st = get_controller_status();
                let mut semantic = st.clone();
                semantic.updated_at = None;
                if let Ok(bytes) = serde_json::to_vec(&semantic) {
                    let _ = live_state.publish_if_needed(
                        &runtime_temp_file("arcobocconotto-controller-state.json"),
                        &bytes,
                        &st,
                    );
                }
            }
        }
    });
}

pub fn update_controller_rig_palette(primary: Color, secondary: Color) {
    if primary.is_black() {
        return;
    }
    let mut g = CONTROLLER.lock().unwrap();
    g.rig_accent = primary;
    g.rig_secondary = if !secondary.is_black() {
        secondary
    } else {
        Color::new(primary.b, primary.r, primary.g)
    };
}

pub fn get_controller_config() -> ControllerConfig {
    let mut g = CONTROLLER.lock().unwrap();
    g.reload_cfg();
    g.cfg.clone()
}

pub fn save_controller_config(mut cfg: ControllerConfig) -> Result<ControllerConfig> {
    normalize_cfg(&mut cfg);
    write_json_atomic(&config_file("controller_8bitdo.json"), &cfg, false)?;
    let mut g = CONTROLLER.lock().unwrap();
    g.cfg = cfg.clone();
    g.force_hw_sync = true;
    Ok(cfg)
}

pub fn is_controller_connected() -> bool {
    CONTROLLER
        .try_lock()
        .map(|g| g.connected)
        .unwrap_or(false)
}

pub fn get_controller_status() -> ControllerStatus {
    ensure_controller_tracker_started();
    let mut g = CONTROLLER.lock().unwrap();
    g.reload_cfg();
    let (fg, _) = g.resolve_target_led_color();
    let active_col = if g.cfg.led_mode == "off" { Color::BLACK } else { fg };
    let mut inp = g.input.clone();
    inp.left_stick_x = g.smooth_lx;
    inp.left_stick_y = g.smooth_ly;
    inp.right_stick_x = g.smooth_rx;
    inp.right_stick_y = g.smooth_ry;
    inp.left_trigger = g.smooth_lt;
    inp.right_trigger = g.smooth_rt;
    inp.active = g.last_input_instant.map(|t| t.elapsed() < Duration::from_secs(4)).unwrap_or(false);

    ControllerStatus {
        config: g.cfg.clone(),
        connected: g.connected,
        connection_type: g.conn_type.clone(),
        device_name: g.device_name.clone(),
        active_pid: if g.active_pid != 0 { format!("2DC8:{:04X}", g.active_pid) } else { String::new() },
        vendor_hid_ready: g.vendor_hid_ready,
        gamepad_ready: g.gamepad_ready,
        hardware_led_synced: g.hw_led_synced,
        active_led_color_hex: active_col.to_hash_hex(),
        active_led_color_rgb: active_col,
        active_game_theme: get_active_game_theme(),
        input: inp,
        recent_events: g.recent_events.clone(),
        updated_at: Some(Utc::now()),
    }
}

pub fn consume_controller_button_events(after_seq: u64) -> (Vec<ControllerButtonEvent>, u64) {
    ensure_controller_tracker_started();
    let g = CONTROLLER.lock().unwrap();
    let mut max_seq = after_seq;
    let mut out = Vec::new();
    for ev in &g.recent_events {
        if ev.seq > after_seq {
            max_seq = max_seq.max(ev.seq);
            out.push(ev.clone());
        }
    }
    (out, max_seq)
}

pub fn simulate_controller_event(event_name: &str) -> Option<GameEventSignature> {
    ensure_controller_tracker_started();
    let theme = get_active_game_theme();
    let target = event_name.trim();
    let (matched_key, sig) = theme
        .event_map
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(target))
        .map(|(k, v)| (k.clone(), v.clone()))?;

    let mut orig_row = 3.0;
    let mut orig_col = 10.0;
    for spec in BUTTON_SPECS {
        if spec.name.eq_ignore_ascii_case(&matched_key) {
            orig_row = spec.row;
            orig_col = spec.col;
            break;
        }
    }
    let (dir_row, dir_col) = match matched_key.as_str() {
        "LT" => { orig_row = 2.5; orig_col = 0.0; (0.0, 1.0) }
        "RT" => { orig_row = 2.5; orig_col = 20.0; (0.0, -1.0) }
        "LStick" => { orig_row = 2.7; orig_col = 3.6; (-0.35, 0.93) }
        "RStick" => { orig_row = 3.0; orig_col = 14.2; (-0.35, -0.93) }
        _ => (0.0, 0.0),
    };

    let mut g = CONTROLLER.lock().unwrap();
    let now = Instant::now();
    g.event_seq += 1;
    let seq = g.event_seq;
    g.last_input_instant = Some(now);
    g.input.last_input_at = Some(Utc::now());
    g.input.active = true;
    g.recent_events.push(ControllerButtonEvent {
        seq,
        button: matched_key,
        row: orig_row,
        col: orig_col,
        hue: 0.0,
        color: sig.crest_color,
        wake_color: sig.wake_color,
        morphology: sig.morphology,
        at: Utc::now(),
    });
    if g.recent_events.len() > 32 {
        let d = g.recent_events.len() - 32;
        g.recent_events.drain(0..d);
    }
    g.kinetic_waves.push(KineticWave {
        origin_row: orig_row,
        origin_col: orig_col,
        dir_row,
        dir_col,
        morphology: sig.morphology,
        speed: sig.speed,
        width: sig.width,
        energy: 1.15,
        duration: 1.45,
        wavelen: sig.wavelength,
        damping: sig.damping,
        color: sig.crest_color,
        tail_color: sig.wake_color,
        born_at: now,
    });
    if g.cfg.wake_on_input && g.cfg.influence_mode != "off" {
        note_user_activity();
    }
    Some(sig)
}

pub fn get_controller_exhaust_override() -> Option<(Color, f64)> {
    let g = CONTROLLER.lock().unwrap();
    if !g.cfg.exhaust_boost || g.cfg.influence_mode == "off" {
        return None;
    }
    let lt_rt = g.smooth_lt.max(g.smooth_rt);
    if lt_rt > 0.15 {
        let theme = get_active_game_theme();
        let col = if g.smooth_rt >= g.smooth_lt {
            theme.event_map.get("RT").map(|s| s.crest_color).unwrap_or(Color::new(255, 65, 20))
        } else {
            theme.event_map.get("LT").map(|s| s.crest_color).unwrap_or(Color::new(255, 165, 20))
        };
        return Some((col, lt_rt.clamp(0.0, 1.0)));
    }
    None
}

fn eval_wave_at(rf: f64, cf: f64, w: &KineticWave, age: f64) -> (Color, f64) {
    let life = age / w.duration;
    if !(0.0..1.0).contains(&life) {
        return (Color::BLACK, 0.0);
    }
    let damp = if w.damping < 1.1 { 1.55 } else { w.damping };
    let env = ((life * 5.5).min(1.0) * std::f64::consts::FRAC_PI_2).sin()
        * (1.0 - life).powf(damp)
        * w.energy;
    if env <= 0.01 {
        return (Color::BLACK, 0.0);
    }
    let dr = (rf - w.origin_row) * 1.35;
    let dc = cf - w.origin_col;
    let front = age * w.speed;
    let mix_color = |tail_mix: f64| Color::blend(w.color, w.tail_color, tail_mix.clamp(0.0, 1.0));

    match w.morphology {
        EventWaveMorphology::SpiralVortex => {
            let dist = dc.hypot(dr);
            let delta = dist - front;
            if delta > w.width * 0.95 || delta < -w.wavelen * 2.1 {
                return (Color::BLACK, 0.0);
            }
            let theta = dr.atan2(dc);
            let gauss = (-(delta * delta) / (2.0 * w.width * w.width * 0.60)).exp();
            let osc = 0.5 + 0.5 * ((delta / w.wavelen) * std::f64::consts::TAU + theta * 2.0).cos();
            (mix_color(-delta / (w.wavelen * 1.6)), env * gauss * (0.32 + 0.68 * osc))
        }
        EventWaveMorphology::DiamondShock => {
            let manh = (dc.abs() + dr.abs()) * 0.78 + dc.hypot(dr) * 0.28;
            let delta = manh - front;
            if delta > w.width * 0.85 || delta < -w.wavelen * 1.85 {
                return (Color::BLACK, 0.0);
            }
            let gauss = (-(delta * delta) / (2.0 * w.width * w.width * 0.52)).exp();
            let osc = 0.5 + 0.5 * ((delta / w.wavelen) * std::f64::consts::TAU).cos();
            (mix_color(-delta / (w.wavelen * 1.5)), env * gauss * (0.38 + 0.62 * osc))
        }
        EventWaveMorphology::CrossBeam => {
            let axis = (dc.abs() * 0.85).min(dr.abs());
            let delta = dc.hypot(dr) - front;
            if axis > 2.4 || delta > w.width || delta < -w.wavelen * 2.2 {
                return (Color::BLACK, 0.0);
            }
            let beam = (-(axis * axis) / 2.2).exp();
            let long = (-(delta * delta) / (2.0 * w.width * w.width * 0.70)).exp();
            let osc = 0.5 + 0.5 * ((delta / w.wavelen) * std::f64::consts::TAU).cos();
            (mix_color(-delta / (w.wavelen * 1.7)), env * beam * long * (0.40 + 0.60 * osc))
        }
        EventWaveMorphology::BowWake | EventWaveMorphology::TidalBore if w.dir_col != 0.0 || w.dir_row != 0.0 => {
            let along = dc * w.dir_col + dr * w.dir_row;
            let perp = -dc * w.dir_row + dr * w.dir_col;
            let (curv, spread) = if w.morphology == EventWaveMorphology::TidalBore {
                (0.025, 75.0)
            } else {
                (0.085, 28.0)
            };
            let delta = along - (front - curv * perp * perp);
            if delta > w.width * 0.95 || delta < -w.wavelen * 2.2 || perp.abs() > 12.0 {
                return (Color::BLACK, 0.0);
            }
            let lat = (-(perp * perp) / spread).exp();
            let long = (-(delta * delta) / (2.0 * w.width * w.width * 0.68)).exp();
            let osc = 0.5 + 0.5 * ((delta / w.wavelen) * std::f64::consts::TAU).cos();
            (mix_color((-delta + w.width * 0.3) / (w.wavelen * 1.6)), env * lat * long * (0.38 + 0.62 * osc))
        }
        _ => {
            let delta = dc.hypot(dr) - front;
            if delta > w.width * 0.85 || delta < -w.wavelen * 1.85 {
                return (Color::BLACK, 0.0);
            }
            let gauss = (-(delta * delta) / (2.0 * w.width * w.width * 0.55)).exp();
            let osc = 0.5 + 0.5 * ((delta / w.wavelen) * std::f64::consts::TAU).cos();
            (mix_color(-delta / (w.wavelen * 1.5)), env * gauss * (0.35 + 0.65 * osc))
        }
    }
}

fn blend_wave(base: Color, crest: Color, weight: f64) -> Color {
    if weight <= 0.004 {
        return base;
    }
    let w = weight.clamp(0.0, 1.0);
    let (br, bg, bb) = (base.r as f64 / 255.0, base.g as f64 / 255.0, base.b as f64 / 255.0);
    let (cr, cg, cb) = (crest.r as f64 / 255.0, crest.g as f64 / 255.0, crest.b as f64 / 255.0);
    let sr = 1.0 - (1.0 - br) * (1.0 - cr * w);
    let sg = 1.0 - (1.0 - bg) * (1.0 - cg * w);
    let sb = 1.0 - (1.0 - bb) * (1.0 - cb * w);
    let spec = w.powf(2.4) * 0.28;
    let r = (sr * 0.62 + (br * (1.0 - w * 0.72) + cr * w * 0.72) * 0.38 + spec) * 255.0;
    let g = (sg * 0.62 + (bg * (1.0 - w * 0.72) + cg * w * 0.72) * 0.38 + spec) * 255.0;
    let b = (sb * 0.62 + (bb * (1.0 - w * 0.72) + cb * w * 0.72) * 0.38 + spec) * 255.0;
    Color::new(
        r.clamp(0.0, 255.0).round() as u8,
        g.clamp(0.0, 255.0).round() as u8,
        b.clamp(0.0, 255.0).round() as u8,
    )
}

pub fn apply_controller_overlay_to_zone(zi: usize, raw: &[Color]) -> Vec<Color> {
    if raw.is_empty() {
        return Vec::new();
    }
    let (cfg, lx, ly, rx, ry, lt, rt, waves, mix, has_activity) = {
        let g = CONTROLLER.lock().unwrap();
        if g.cfg.influence_mode != "overlay" && g.cfg.influence_mode != "dedicated" {
            return raw.to_vec();
        }
        let idle_ok = g.last_input_instant.map(|t| t.elapsed() <= Duration::from_millis(2600)).unwrap_or(false);
        if !idle_ok && g.kinetic_waves.is_empty() {
            return raw.to_vec();
        }
        let waves: Vec<KineticWave> = g.kinetic_waves.clone();
        (
            g.cfg.clone(),
            g.smooth_lx, g.smooth_ly, g.smooth_rx, g.smooth_ry, g.smooth_lt, g.smooth_rt,
            waves,
            g.cfg.influence_pct as f64 / 100.0,
            idle_ok,
        )
    };
    let _ = (cfg, has_activity);
    let l_mag = lx.hypot(ly).min(1.0);
    let r_mag = rx.hypot(ry).min(1.0);
    if l_mag < 0.02 && r_mag < 0.02 && lt < 0.02 && rt < 0.02 && waves.is_empty() {
        return raw.to_vec();
    }

    let mut out = raw.to_vec();
    let now = Instant::now();
    let t_sec = (chrono::Utc::now().timestamp_millis().rem_euclid(60_000) as f64) / 1000.0;
    let theme = get_active_game_theme();

    if zi == 16 && out.len() >= 126 {
        let l_c = 4.5 + lx * 4.5;
        let l_r = 2.8 - ly * 2.2;
        let r_c = 15.5 + rx * 4.5;
        let r_r = 2.8 - ry * 2.2;
        for row in 0..6usize {
            let rf = row as f64;
            for col in 0..21usize {
                let idx = row * 21 + col;
                let cf = col as f64;
                let mut c = out[idx];
                for w in &waves {
                    let age = now.saturating_duration_since(w.born_at).as_secs_f64();
                    let (wc, amp) = eval_wave_at(rf, cf, w, age);
                    if amp > 0.01 {
                        c = blend_wave(c, wc, amp * mix);
                    }
                }
                if l_mag > 0.06 {
                    let dist = ((cf - l_c) * 0.82).hypot(rf - l_r);
                    if dist < 6.8 {
                        let rip = 0.5 + 0.5 * (dist * 2.3 - t_sec * 11.5).sin();
                        let env = (1.0 - dist / 6.8).powf(1.7) * l_mag * (0.35 + 0.65 * rip);
                        let sig = theme.event_map.get("LStick");
                        let wc = Color::blend(
                            sig.map(|s| s.wake_color).unwrap_or(Color::new(25, 115, 255)),
                            sig.map(|s| s.crest_color).unwrap_or(Color::new(0, 245, 255)),
                            rip,
                        );
                        c = blend_wave(c, wc, env * mix * 0.78);
                    }
                }
                if r_mag > 0.06 {
                    let dist = ((cf - r_c) * 0.82).hypot(rf - r_r);
                    if dist < 6.8 {
                        let rip = 0.5 + 0.5 * (dist * 2.3 - t_sec * 11.5).sin();
                        let env = (1.0 - dist / 6.8).powf(1.7) * r_mag * (0.35 + 0.65 * rip);
                        let sig = theme.event_map.get("RStick");
                        let wc = Color::blend(
                            sig.map(|s| s.wake_color).unwrap_or(Color::new(135, 0, 255)),
                            sig.map(|s| s.crest_color).unwrap_or(Color::new(255, 35, 215)),
                            rip,
                        );
                        c = blend_wave(c, wc, env * mix * 0.78);
                    }
                }
                out[idx] = c;
            }
        }
        return out;
    }

    let n = out.len();
    for (i, slot) in out.iter_mut().enumerate() {
        let u = i as f64 / (n.saturating_sub(1).max(1)) as f64;
        let (virt_col, virt_row) = match zi {
            5..=7 => (15.0 + u * 5.0, 2.0 + u * 3.0),
            8 => (u * 9.5, 0.0),
            10 => (10.5 + u * 9.5, 0.0),
            0..=3 => (zi as f64 * 5.0 + u * 4.0, 0.5),
            _ => (u * 20.0, 2.5),
        };
        let mut c = *slot;
        for w in &waves {
            let age = now.saturating_duration_since(w.born_at).as_secs_f64();
            let (wc, amp) = eval_wave_at(virt_row, virt_col, w, age);
            if amp > 0.01 {
                c = blend_wave(c, wc, amp * mix * 0.90);
            }
        }
        *slot = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc16_and_8bitdo_packet_layout() {
        assert_ne!(crc16_ibm_8bitdo(b"hello"), 0);
        for pid in [PID_ULTIMATE2_XIN, PID_ULTIMATE2_DOCK, PID_ULTIMATE2_USB] {
            let pkts = build_ultimate2_hotwheel_packets(
                pid,
                0,
                Color::new(0, 240, 255),
                Color::new(155, 0, 255),
                3,
            );
            assert_eq!(pkts.len(), 2);
            assert_eq!(&pkts[0][0..2], &[0x81, 0x04], "Ultimate 2 frame header");
            assert_eq!(&pkts[0][2..4], &[0x01, 0x00]); // cmd = 0x0001 write
            assert_eq!(&pkts[0][14..18], &[0xdc, 0x04, 0x00, 0x00]); // hotwheel slot 0
            assert_eq!(&pkts[1][2..6], &[0x06, 0x00, 0x23, 0x01]); // commit
        }
        let pkts_usb = build_ultimate2_single_packets(PID_ULTIMATE2_USB, 2, &[Color::WHITE; 24]);
        assert_eq!(pkts_usb.len(), 4);
        assert_eq!(&pkts_usb[0][0..2], &[0x81, 0x04]);
        assert_eq!(&pkts_usb[0][14..18], &[0xd4, 0x05, 0x00, 0x00]); // custom slot 2
        let pkts_dynamic = build_ultimate2_dynamic_packets(PID_ULTIMATE2_XIN, 1, Color::BLACK, Color::WHITE);
        assert_eq!(&pkts_dynamic[0][14..18], &[0xc4, 0x04, 0x00, 0x00]); // dynamic slot 1
    }

    #[test]
    fn ultimate2_theme_values_match_firmware_protocol() {
        assert_eq!(ultimate2_theme_value("tracing"), 2);
        assert_eq!(ultimate2_theme_value("fire_ring"), 3);
        assert_eq!(ultimate2_theme_value("ring"), 4);
        assert_eq!(ultimate2_theme_value("sync_rig"), 4);
        assert_eq!(ultimate2_theme_value("off"), 5);
        let select = build_ultimate2_theme_select_packet(PID_ULTIMATE2_DOCK, 3);
        assert_eq!(&select[0..2], &[0x81, 0x04]);
        assert_eq!(&select[2..4], &[0x40, 0x00]);
        assert_eq!(&select[4..6], &[3, 0]);
        let ring = fire_ring_gradient(Color::new(255, 0, 0), Color::new(0, 0, 255));
        assert_eq!(ring.len(), 24);
        assert_eq!(ring[0], ring[12]);
        assert_ne!(ring[0], ring[6]);
    }

    #[test]
    fn simulated_controller_wave_renders() {
        let sig = simulate_controller_event("A").expect("A event mapped");
        assert!(!sig.crest_hex.is_empty());
        // Advance past the initial soft-attack window (~18ms) so wave front > 0.01 threshold
        std::thread::sleep(Duration::from_millis(30));
        let canvas = vec![Color::BLACK; 126];
        let after = apply_controller_overlay_to_zone(16, &canvas);
        assert_eq!(after.len(), 126);
        assert!(after.iter().any(|c| !c.is_black()));
    }
}
