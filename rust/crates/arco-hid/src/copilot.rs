use serde::Deserialize;
use std::fs;
use std::net::UdpSocket;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use arco_core::{config_file, write_json_atomic, Color, CopilotControlConfig, CopilotPTTState};

use crate::exhaust::get_live_keyboard_ceiling_scale;

pub const COPILOT_ROW: usize = 5;
pub const COPILOT_COL: usize = 11;
pub const COPILOT_MATRIX_IDX: usize = COPILOT_ROW * 21 + COPILOT_COL; // 116 -> 0xAB
pub const COPILOT_SERVICE_STATE_UDP: &str = "127.0.0.1:47833";
pub const COPILOT_SERVICE_CONTROL_UDP: &str = "127.0.0.1:47832";
pub const STALWART_CONTROL_UDP: &str = "127.0.0.1:47831";

#[derive(Clone, Copy)]
pub struct CopilotWheelPalette {
    pub index: i32,
    pub title: &'static str,
    pub primary: Color,
    pub primary_hex: &'static str,
    pub secondary: Color,
    pub secondary_hex: &'static str,
    pub lightbar_id: u8,
}

pub const COPILOT_WHEEL_PALETTES: [CopilotWheelPalette; 3] = [
    CopilotWheelPalette {
        index: 0,
        title: "Google Gemini",
        primary: Color::new(56, 189, 248),
        primary_hex: "#38BDF8",
        secondary: Color::new(59, 130, 246),
        secondary_hex: "#3B82F6",
        lightbar_id: 5,
    },
    CopilotWheelPalette {
        index: 1,
        title: "Antigravity",
        primary: Color::new(16, 185, 129),
        primary_hex: "#10B981",
        secondary: Color::new(45, 212, 191),
        secondary_hex: "#2DD4BF",
        lightbar_id: 4,
    },
    CopilotWheelPalette {
        index: 2,
        title: "Antigravity IDE",
        primary: Color::new(192, 132, 252),
        primary_hex: "#C084FC",
        secondary: Color::new(232, 121, 249),
        secondary_hex: "#E879F9",
        lightbar_id: 7,
    },
];

pub fn wheel_palette(idx: i32) -> CopilotWheelPalette {
    let i = idx.rem_euclid(3) as usize;
    COPILOT_WHEEL_PALETTES[i]
}

#[derive(Deserialize, Default)]
struct CopilotServiceUdpMsg {
    #[serde(default)]
    service_live: bool,
    #[serde(default)]
    held: bool,
    #[serde(default)]
    wheel_open: bool,
    #[serde(default)]
    wheel_index: i32,
    #[serde(default)]
    hold_progress: f64,
    #[serde(default)]
    short_press: bool,
    #[serde(default)]
    launched: bool,
    #[serde(default)]
    launched_index: i32,
}

#[derive(Deserialize, Default)]
struct StalwartChatState {
    #[serde(default)]
    chat_enabled: bool,
    #[serde(default)]
    running_mode: String,
    #[serde(default)]
    show_nebula_orb: Option<bool>,
    #[serde(default)]
    state_mode: i32,
    #[serde(default)]
    recording: bool,
    #[serde(default)]
    tap_latched: bool,
    #[serde(default)]
    copilot_btn_color: String,
    #[serde(default)]
    copilot_halo_enabled: Option<bool>,
    #[serde(default)]
    updated_at: f64,
}

struct CopilotTracker {
    started: bool,
    cfg: CopilotControlConfig,
    service_live: bool,
    service_held: bool,
    service_wheel_open: bool,
    service_wheel_index: i32,
    service_hold_prog: f64,
    service_updated_at: Option<Instant>,
    short_press_at: Option<Instant>,
    launch_at: Option<Instant>,
    launched_index: i32,
    stalwart_live: bool,
    stalwart_updated_at: Option<Instant>,
    chat_enabled: bool,
    nebula_enabled: bool,
    state_mode: i32,
    tap_latched: bool,
    halo_enabled: bool,
    button_color: Color,
    last_state_check: Instant,
}

static COPILOT: LazyLock<Mutex<CopilotTracker>> = LazyLock::new(|| {
    let cfg_path = config_file("copilot_control.json");
    let cfg = fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|s| serde_json::from_str::<CopilotControlConfig>(&s).ok())
        .unwrap_or_default();
    let btn = Color::from_hex(&cfg.custom_color_hex, Color::new(255, 171, 46));
    Mutex::new(CopilotTracker {
        started: false,
        cfg: cfg.clone(),
        service_live: false,
        service_held: false,
        service_wheel_open: false,
        service_wheel_index: cfg.wheel_index,
        service_hold_prog: 0.0,
        service_updated_at: None,
        short_press_at: None,
        launch_at: None,
        launched_index: 0,
        stalwart_live: false,
        stalwart_updated_at: None,
        chat_enabled: cfg.chat_enabled,
        nebula_enabled: true,
        state_mode: 0,
        tap_latched: false,
        halo_enabled: cfg.halo_enabled,
        button_color: btn,
        last_state_check: Instant::now() - Duration::from_secs(10),
    })
});

pub fn ensure_copilot_started() {
    let mut g = COPILOT.lock().unwrap();
    if g.started {
        return;
    }
    g.started = true;
    drop(g);

    std::thread::spawn(|| {
        let Ok(sock) = UdpSocket::bind(COPILOT_SERVICE_STATE_UDP) else { return };
        let mut buf = [0u8; 2048];
        while let Ok((n, _)) = sock.recv_from(&mut buf) {
            if let Ok(msg) = serde_json::from_slice::<CopilotServiceUdpMsg>(&buf[..n]) {
                let mut g = COPILOT.lock().unwrap();
                let now = Instant::now();
                g.service_live = msg.service_live || msg.held || msg.wheel_open;
                g.service_held = msg.held;
                g.service_wheel_open = msg.wheel_open;
                g.service_wheel_index = msg.wheel_index.rem_euclid(3);
                g.service_hold_prog = msg.hold_progress.clamp(0.0, 1.0);
                g.service_updated_at = Some(now);
                if msg.short_press {
                    g.short_press_at = Some(now);
                }
                if msg.launched {
                    g.launch_at = Some(now);
                    g.launched_index = msg.launched_index.rem_euclid(3);
                }
            }
        }
    });
}

fn send_udp_cmd(addr: &str, cmd: &str) {
    if let Ok(sock) = UdpSocket::bind("127.0.0.1:0") {
        let _ = sock.send_to(cmd.as_bytes(), addr);
    }
}

pub fn set_copilot_control_config(
    controller_mode: Option<&str>,
    color_scheme_mode: Option<&str>,
    custom_color_hex: Option<&str>,
    chat_enabled: Option<bool>,
    halo_enabled: Option<bool>,
    wheel_index: Option<i32>,
) -> CopilotControlConfig {
    ensure_copilot_started();
    let cfg = {
        let mut g = COPILOT.lock().unwrap();
        if let Some(m) = controller_mode.filter(|s| !s.trim().is_empty()) {
            let m = m.trim().to_lowercase();
            if matches!(m.as_str(), "auto" | "copilot_service" | "stalwart") {
                g.cfg.controller_mode = m;
            }
        }
        if let Some(cs) = color_scheme_mode.filter(|s| !s.trim().is_empty()) {
            let cs = cs.trim().to_lowercase();
            if matches!(cs.as_str(), "auto" | "prism" | "custom") {
                g.cfg.color_scheme_mode = cs;
            }
        }
        if let Some(hex) = custom_color_hex.filter(|s| !s.trim().is_empty()) {
            if let Some(c) = Color::try_from_hex(hex) {
                g.cfg.custom_color_hex = c.to_hash_hex();
                g.button_color = c;
            }
        }
        if let Some(en) = chat_enabled {
            g.cfg.chat_enabled = en;
            g.chat_enabled = en;
        }
        if let Some(h) = halo_enabled {
            g.cfg.halo_enabled = h;
            g.halo_enabled = h;
        }
        if let Some(idx) = wheel_index {
            g.cfg.wheel_index = idx.rem_euclid(3);
            g.service_wheel_index = g.cfg.wheel_index;
        }
        g.cfg.updated_unix_ms = chrono::Utc::now().timestamp_millis();
        g.cfg.clone()
    };
    let _ = write_json_atomic(&config_file("copilot_control.json"), &cfg, false);
    if let Some(idx) = wheel_index {
        send_udp_cmd(COPILOT_SERVICE_CONTROL_UDP, &format!("wheel_index:{}", idx.rem_euclid(3)));
    }
    if let Some(en) = chat_enabled {
        send_udp_cmd(STALWART_CONTROL_UDP, if en { "enable" } else { "pause" });
    }
    cfg
}

pub fn send_copilot_service_action(action: &str) {
    let act = action.trim().to_lowercase();
    if !act.is_empty() {
        send_udp_cmd(COPILOT_SERVICE_CONTROL_UDP, &act);
    }
}

#[derive(Debug, Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct LatchState {
    pub caps_lock: bool,
    pub num_lock: bool,
}

pub fn read_latch_state() -> LatchState {
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
        let caps = (unsafe { GetKeyState(0x14) } & 0x0001) != 0;
        let num = (unsafe { GetKeyState(0x90) } & 0x0001) != 0;
        LatchState { caps_lock: caps, num_lock: num }
    }
    #[cfg(not(windows))]
    {
        LatchState::default()
    }
}

pub fn read_copilot_ptt_state() -> CopilotPTTState {
    ensure_copilot_started();
    let mut g = COPILOT.lock().unwrap();
    if g.last_state_check.elapsed() >= Duration::from_millis(80) {
        g.last_state_check = Instant::now();
        for candidate in [
            "/tmp/stalwart-chat-state.json",
            &std::env::temp_dir().join("stalwart-chat-state.json").to_string_lossy(),
        ] {
            if let Ok(raw) = fs::read_to_string(candidate) {
                if let Ok(st) = serde_json::from_str::<StalwartChatState>(&raw) {
                    let now_s = chrono::Utc::now().timestamp_millis() as f64 / 1000.0;
                    if st.updated_at > 0.0 && (now_s - st.updated_at).abs() <= 15.0 {
                        g.stalwart_live = true;
                        g.stalwart_updated_at = Some(Instant::now());
                    }
                    g.chat_enabled = st.chat_enabled && !matches!(st.running_mode.as_str(), "off" | "paused" | "deep_sleep");
                    if let Some(n) = st.show_nebula_orb { g.nebula_enabled = n; }
                    g.state_mode = if !g.chat_enabled { -1 } else { st.state_mode };
                    g.tap_latched = st.tap_latched || (st.recording && g.chat_enabled);
                    if let Some(c) = Color::try_from_hex(&st.copilot_btn_color) { g.button_color = c; }
                    if let Some(h) = st.copilot_halo_enabled { g.halo_enabled = h; }
                    break;
                }
            }
        }
        if g.stalwart_live && g.stalwart_updated_at.map(|t| t.elapsed() > Duration::from_secs(15)).unwrap_or(true) {
            g.stalwart_live = false;
        }
        if g.service_held && g.service_updated_at.map(|t| t.elapsed() > Duration::from_secs(3)).unwrap_or(true) {
            g.service_held = false;
            g.service_hold_prog = 0.0;
        }
    }

    let controller = match g.cfg.controller_mode.as_str() {
        "copilot_service" => "copilot_service".to_string(),
        "stalwart" => "stalwart".to_string(),
        _ => {
            if g.stalwart_live && g.chat_enabled && (g.state_mode >= 1 || g.tap_latched) && !g.service_held && !g.service_wheel_open {
                "stalwart".to_string()
            } else if g.service_live {
                "copilot_service".to_string()
            } else if g.stalwart_live {
                "stalwart".to_string()
            } else if cfg!(windows) {
                "copilot_service".to_string()
            } else {
                "stalwart".to_string()
            }
        }
    };

    let pal = wheel_palette(g.service_wheel_index);
    let mut btn_col = g.button_color;
    let mut sec_col = Color::new(142, 197, 255);
    if controller == "copilot_service" {
        match g.cfg.color_scheme_mode.as_str() {
            "prism" => {
                let t = (chrono::Utc::now().timestamp_millis().rem_euclid(9000) as f64) / 3000.0;
                let a = (t as usize) % 3;
                let b = (a + 1) % 3;
                let f = t.fract();
                btn_col = Color::blend(COPILOT_WHEEL_PALETTES[a].primary, COPILOT_WHEEL_PALETTES[b].primary, f);
                sec_col = Color::blend(COPILOT_WHEEL_PALETTES[a].secondary, COPILOT_WHEEL_PALETTES[b].secondary, f);
            }
            "custom" => {
                btn_col = Color::from_hex(&g.cfg.custom_color_hex, pal.primary);
                sec_col = btn_col;
            }
            _ => {
                btn_col = pal.primary;
                sec_col = pal.secondary;
            }
        }
    }

    let short_active = g.short_press_at.map(|t| t.elapsed() < Duration::from_millis(480)).unwrap_or(false);
    let launch_active = g.launch_at.map(|t| t.elapsed() < Duration::from_millis(750)).unwrap_or(false);

    CopilotPTTState {
        controller,
        controller_mode: g.cfg.controller_mode.clone(),
        color_scheme_mode: g.cfg.color_scheme_mode.clone(),
        copilot_service_live: g.service_live,
        stalwart_live: g.stalwart_live,
        chat_enabled: g.chat_enabled,
        nebula_enabled: g.nebula_enabled,
        state_mode: g.state_mode,
        held: g.service_held,
        hold_progress: g.service_hold_prog,
        wheel_open: g.service_wheel_open,
        wheel_index: g.service_wheel_index,
        wheel_target: pal.title.to_string(),
        short_press_active: short_active,
        launch_active,
        launched_index: g.launched_index,
        tap_latched: g.tap_latched,
        halo_enabled: g.halo_enabled,
        button_color: btn_col,
        secondary_color: sec_col,
    }
}

pub fn apply_copilot_keyboard_overlay(frame: &mut [Color], ptt: &CopilotPTTState) {
    if frame.len() <= COPILOT_MATRIX_IDX {
        return;
    }
    let scale = get_live_keyboard_ceiling_scale();
    if !ptt.chat_enabled {
        return;
    }
    let scaled_btn = ptt.button_color.scale(scale);
    if !ptt.held && !ptt.wheel_open && !ptt.short_press_active && !ptt.launch_active && !ptt.tap_latched && ptt.state_mode <= 0 {
        frame[COPILOT_MATRIX_IDX] = scaled_btn;
        return;
    }

    let t_sec = (chrono::Utc::now().timestamp_millis().rem_euclid(60_000) as f64) / 1000.0;
    let spec_white = Color::new(250, 253, 255);
    let pal = wheel_palette(if ptt.launch_active { ptt.launched_index } else { ptt.wheel_index });

    if ptt.launch_active {
        let wave = 0.5 + 0.5 * (t_sec * 16.0).sin();
        frame[COPILOT_MATRIX_IDX] = Color::blend(pal.primary, spec_white, wave * 0.85);
    } else if ptt.held || ptt.tap_latched {
        let wave = 0.5 + 0.5 * (t_sec * 11.0).sin();
        frame[COPILOT_MATRIX_IDX] = Color::blend(ptt.button_color, Color::new(0, 242, 255), wave * 0.72);
        if ptt.halo_enabled {
            let max_r = 1.4 + ptt.hold_progress * 2.1;
            for r in 4..=5usize {
                for c in 8..=15usize {
                    if r == COPILOT_ROW && c == COPILOT_COL { continue; }
                    let dr = (r as f64 - COPILOT_ROW as f64) * 1.15;
                    let dc = c as f64 - COPILOT_COL as f64;
                    let d = dr.hypot(dc);
                    if d <= max_r {
                        let fall = (1.0 - d / (max_r + 0.1)).powf(1.35);
                        let alpha = (fall * 0.76).clamp(0.0, 0.88);
                        let idx = r * 21 + c;
                        frame[idx] = Color::blend(frame[idx], Color::blend(ptt.button_color, ptt.secondary_color, 0.5), alpha);
                    }
                }
            }
        }
    } else if ptt.state_mode == 2 {
        let w = 0.5 + 0.5 * (t_sec * 4.2 * std::f64::consts::TAU).sin();
        frame[COPILOT_MATRIX_IDX] = Color::blend(Color::new(142, 197, 255), Color::new(138, 52, 255), w);
    } else if ptt.state_mode == 3 {
        let w = 0.5 + 0.5 * (t_sec * 3.2 * std::f64::consts::TAU).sin();
        frame[COPILOT_MATRIX_IDX] = Color::blend(ptt.button_color, Color::new(244, 239, 230), w * 0.65);
    } else {
        frame[COPILOT_MATRIX_IDX] = scaled_btn;
    }
}

pub fn apply_copilot_mouse_overlay(mouse_leds: &mut [Color], ptt: &CopilotPTTState) {
    if mouse_leds.len() < 11 {
        return;
    }
    if ptt.controller == "copilot_service" && !ptt.held && !ptt.short_press_active && !ptt.launch_active {
        return;
    }
    if !ptt.held && !ptt.short_press_active && !ptt.launch_active && !ptt.tap_latched {
        return;
    }
    let pal = wheel_palette(if ptt.launch_active { ptt.launched_index } else { ptt.wheel_index });
    let t_sec = (chrono::Utc::now().timestamp_millis().rem_euclid(60_000) as f64) / 1000.0;
    let spec_white = Color::new(250, 253, 255);
    let hi = Color::blend(pal.primary, spec_white, 0.45);
    let pulse = 0.5 + 0.5 * (t_sec * 5.0 * std::f64::consts::TAU).sin();
    mouse_leds[0] = Color::blend(pal.primary, hi, pulse * 0.65);
    mouse_leds[1] = Color::blend(hi, spec_white, pulse.max(ptt.hold_progress) * 0.7);
    for i in 0..9usize {
        let orbit = 0.5 + 0.5 * (t_sec * 6.5 - i as f64 * 0.7).sin();
        let sc = Color::blend(pal.secondary, pal.primary, orbit);
        mouse_leds[2 + i] = Color::blend(mouse_leds[2 + i], sc, 0.75);
    }
}
