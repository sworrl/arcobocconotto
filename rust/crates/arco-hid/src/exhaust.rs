use chrono::Utc;
use std::fs;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant, SystemTime};

use arco_core::{
    config_file, runtime_temp_file, write_json_atomic, Color, ExhaustConfig, ExhaustStatus,
    KeyboardBrightnessConfig,
};

use crate::live_state::LiveStatePublisher;
use crate::thermal::{get_user_idle_duration, note_user_activity, read_thermal};

pub const ITE_LB_STATIC: u8 = 0x05;
pub const ITE_LB_WAVE: u8 = 0x06;
pub const ITE_LB_CYCLE: u8 = 0x07;
pub const ITE_LB_BREATHE: u8 = 0x08;
pub const ITE_LB_MOVE_RL: u8 = 0x09;

#[derive(Clone, Copy)]
struct ThermalStage {
    hw_id: u8,
    name: &'static str,
    col: Color,
}

const CLEVO_STAGES: [ThermalStage; 5] = [
    ThermalStage { hw_id: 5, name: "Cool Cyan", col: Color::new(0, 255, 255) },
    ThermalStage { hw_id: 4, name: "Cool Green", col: Color::new(0, 255, 0) },
    ThermalStage { hw_id: 3, name: "Lime Green", col: Color::new(128, 255, 0) },
    ThermalStage { hw_id: 2, name: "Warm Yellow", col: Color::new(255, 255, 0) },
    ThermalStage { hw_id: 1, name: "Hot Red", col: Color::new(255, 0, 0) },
];

const STAGE_CENTERS: [f64; 4] = [47.0, 58.0, 69.0, 80.0];
const STAGE_DEADBAND: f64 = 2.5;
const THERMAL_SPECTRUM: &[(f64, Color, &str)] = &[
    (38.0, Color::new(0, 255, 210), "Cool Cyan"),
    (48.0, Color::new(0, 255, 0), "Cool Green"),
    (59.0, Color::new(128, 255, 0), "Lime Green"),
    (68.0, Color::new(225, 250, 0), "Yellow-Lime"),
    (74.0, Color::new(255, 200, 0), "Warm Yellow"),
    (79.0, Color::new(255, 105, 0), "Orange"),
    (85.0, Color::new(255, 0, 0), "Hot Red"),
];

pub fn continuous_thermal_rgb(temp_c: f64) -> (Color, &'static str) {
    if temp_c <= THERMAL_SPECTRUM[0].0 {
        return (THERMAL_SPECTRUM[0].1, THERMAL_SPECTRUM[0].2);
    }
    let last = THERMAL_SPECTRUM.len() - 1;
    if temp_c >= THERMAL_SPECTRUM[last].0 {
        return (THERMAL_SPECTRUM[last].1, THERMAL_SPECTRUM[last].2);
    }
    for win in THERMAL_SPECTRUM.windows(2) {
        let (t0, c0, n0) = win[0];
        let (t1, c1, n1) = win[1];
        if temp_c >= t0 && temp_c <= t1 {
            let u = (temp_c - t0) / (t1 - t0);
            let s = u * u * (3.0 - 2.0 * u);
            let col = Color::blend(c0, c1, s);
            return (col, if u >= 0.5 { n1 } else { n0 });
        }
    }
    (THERMAL_SPECTRUM[last].1, THERMAL_SPECTRUM[last].2)
}

pub fn lookup_named_color(name: &str) -> Option<(u8, Color, &'static str)> {
    match name.trim().to_lowercase().as_str() {
        "red" => Some((1, Color::new(255, 0, 0), "Red")),
        "orange" => Some((2, Color::new(255, 110, 0), "Orange")),
        "amber" => Some((2, Color::new(255, 160, 0), "Amber")),
        "yellow" => Some((2, Color::new(255, 255, 0), "Yellow")),
        "lime" => Some((3, Color::new(128, 255, 0), "Lime")),
        "green" => Some((4, Color::new(0, 255, 0), "Green")),
        "cyan" | "sky" => Some((5, Color::new(0, 255, 255), "Cyan")),
        "white" => Some((5, Color::new(255, 255, 255), "White")),
        "blue" => Some((6, Color::new(0, 0, 255), "Blue")),
        "purple" | "violet" => Some((7, Color::new(128, 0, 255), "Purple")),
        "pink" | "magenta" => Some((7, Color::new(255, 40, 157), "Pink")),
        _ => None,
    }
}

pub fn nearest_lightbar_hw_id(c: Color, prev: u8) -> u8 {
    let mut best_id = 5u8;
    let mut best_d = u32::MAX;
    for &(id, ref_c, _) in &[
        (1, Color::new(255, 0, 0), "Red"),
        (2, Color::new(255, 255, 0), "Yellow"),
        (3, Color::new(128, 255, 0), "Lime"),
        (4, Color::new(0, 255, 0), "Green"),
        (5, Color::new(0, 255, 255), "Cyan"),
        (6, Color::new(0, 0, 255), "Blue"),
        (7, Color::new(128, 0, 255), "Purple"),
    ] {
        let dr = c.r as i32 - ref_c.r as i32;
        let dg = c.g as i32 - ref_c.g as i32;
        let db = c.b as i32 - ref_c.b as i32;
        let mut d = (dr * dr + dg * dg + db * db) as u32;
        if id == prev {
            d = d.saturating_sub(1800);
        }
        if d < best_d {
            best_d = d;
            best_id = id;
        }
    }
    best_id
}

pub fn normalize_exhaust_config(cfg: &mut ExhaustConfig) {
    cfg.mode = match cfg.mode.trim().to_lowercase().as_str() {
        "temp_mean" | "temp_cpu" | "temp_gpu" | "temp_max" | "exhaust_afterburner"
        | "exhaust_scanner" | "exhaust_wave" | "exhaust_breathe" | "exhaust_cycle" | "static"
        | "sync_keyboard" | "off" => cfg.mode.trim().to_lowercase(),
        "afterburner" => "exhaust_afterburner".to_string(),
        "scanner" => "exhaust_scanner".to_string(),
        "wave" => "exhaust_wave".to_string(),
        "breathe" => "exhaust_breathe".to_string(),
        "cycle" => "exhaust_cycle".to_string(),
        _ => "temp_mean".to_string(),
    };
    let cn = cfg.color_name.trim().to_lowercase();
    if cn.is_empty() {
        cfg.color_name = if cfg.mode.starts_with("temp_") || cfg.mode == "exhaust_afterburner" {
            "thermal".to_string()
        } else {
            "cyan".to_string()
        };
    } else {
        cfg.color_name = cn;
    }
    cfg.brightness = cfg.brightness.clamp(1, 5);
    cfg.speed = cfg.speed.clamp(1, 4);
}

struct ExhaustTracker {
    started: bool,
    is_bridge_owner: bool,
    cfg: ExhaustConfig,
    last_cfg_check: Instant,
    last_cfg_mod: Option<SystemTime>,
    cpu_ring: [f64; 5],
    gpu_ring: [f64; 5],
    ring_count: usize,
    ring_idx: usize,
    median_cpu: f64,
    median_gpu: f64,
    cpu_temp: f64,
    gpu_temp: f64,
    mean_temp: f64,
    max_temp: f64,
    raw_load: f64,
    cpu_load: f64,
    thermal_stage: usize,
    stage_init: bool,
    last_stage_change: Instant,
    last_stage_dir: i32,
    active_hw_id: u8,
    active_bright: u8,
}

static EXHAUST: LazyLock<Mutex<ExhaustTracker>> = LazyLock::new(|| {
    Mutex::new(ExhaustTracker {
        started: false,
        is_bridge_owner: false,
        cfg: ExhaustConfig::default(),
        last_cfg_check: Instant::now() - Duration::from_secs(10),
        last_cfg_mod: None,
        cpu_ring: [47.5; 5],
        gpu_ring: [47.5; 5],
        ring_count: 0,
        ring_idx: 0,
        median_cpu: 47.5,
        median_gpu: 47.5,
        cpu_temp: 0.0,
        gpu_temp: 0.0,
        mean_temp: 47.5,
        max_temp: 50.0,
        raw_load: 10.0,
        cpu_load: 10.0,
        thermal_stage: 1,
        stage_init: false,
        last_stage_change: Instant::now(),
        last_stage_dir: 0,
        active_hw_id: 4,
        active_bright: 4,
    })
});

fn exhaust_cfg_path() -> PathBuf {
    config_file("exhaust.json")
}

fn exhaust_live_path() -> PathBuf {
    runtime_temp_file("arcobocconotto-exhaust-state.json")
}

fn median_slice(buf: &[f64]) -> f64 {
    let mut tmp = buf.to_vec();
    tmp.sort_by(|a, b| a.total_cmp(b));
    tmp[tmp.len() / 2]
}

impl ExhaustTracker {
    fn load_cfg_disk(&mut self, force: bool) {
        if !force && self.last_cfg_check.elapsed() < Duration::from_millis(800) {
            return;
        }
        self.last_cfg_check = Instant::now();
        let path = exhaust_cfg_path();
        if let Ok(meta) = fs::metadata(&path) {
            let mtime = meta.modified().ok();
            if !force && mtime == self.last_cfg_mod && self.last_cfg_mod.is_some() {
                return;
            }
            if let Ok(raw) = fs::read_to_string(&path) {
                if let Ok(mut parsed) = serde_json::from_str::<ExhaustConfig>(&raw) {
                    normalize_exhaust_config(&mut parsed);
                    self.cfg = parsed;
                    self.last_cfg_mod = mtime;
                }
            }
        }
    }

    fn advance_stage(&mut self, temp_c: f64) -> ThermalStage {
        let now = Instant::now();
        if !self.stage_init {
            let mut s = 0usize;
            for (idx, &center) in STAGE_CENTERS.iter().enumerate() {
                if temp_c >= center {
                    s = idx + 1;
                }
            }
            self.thermal_stage = s;
            self.stage_init = true;
            self.last_stage_change = now;
            self.last_stage_dir = 0;
            return CLEVO_STAGES[s];
        }
        let s = self.thermal_stage.min(CLEVO_STAGES.len() - 1);
        let mut want_dir = 0i32;
        if s < CLEVO_STAGES.len() - 1 && temp_c >= STAGE_CENTERS[s] + STAGE_DEADBAND {
            want_dir = 1;
        } else if s > 0 && temp_c <= STAGE_CENTERS[s - 1] - STAGE_DEADBAND {
            want_dir = -1;
        }
        if want_dir != 0 {
            let min_dwell = if self.last_stage_dir != 0 && want_dir != self.last_stage_dir {
                Duration::from_secs(12)
            } else {
                Duration::from_secs(6)
            };
            if now.duration_since(self.last_stage_change) >= min_dwell {
                let ns = (s as i32 + want_dir) as usize;
                self.thermal_stage = ns;
                self.last_stage_change = now;
                self.last_stage_dir = want_dir;
            }
        }
        CLEVO_STAGES[self.thermal_stage]
    }

    fn compute_status(&mut self) -> ExhaustStatus {
        let cfg = self.cfg.clone();
        let sel_temp = match cfg.mode.as_str() {
            "temp_cpu" => self.cpu_temp,
            "temp_gpu" => self.gpu_temp,
            "temp_max" => self.max_temp,
            _ => self.mean_temp,
        };
        let stage = self.advance_stage(sel_temp);

        let mut effect = ITE_LB_STATIC;
        let mut hw_id = stage.hw_id;
        let mut active_col = stage.col;
        let mut active_name = stage.name.to_string();
        let mut bright = (cfg.brightness.max(2) as u8).clamp(1, 5);

        if !cfg.color_name.is_empty() && cfg.color_name != "thermal" {
            if let Some((id, c, n)) = lookup_named_color(&cfg.color_name) {
                hw_id = id;
                active_col = c;
                active_name = n.to_string();
            } else if let Some(c) = Color::try_from_hex(&cfg.color_name) {
                hw_id = nearest_lightbar_hw_id(c, self.active_hw_id);
                active_col = c;
                active_name = c.to_hash_hex();
            }
        }

        match cfg.mode.as_str() {
            "off" => {
                effect = ITE_LB_STATIC;
                bright = 1;
                active_name = "Off".to_string();
            }
            "temp_mean" | "temp_cpu" | "temp_gpu" | "temp_max" | "static" => {
                effect = ITE_LB_STATIC;
                if cfg.color_name.is_empty() || cfg.color_name == "thermal" {
                    hw_id = stage.hw_id;
                    active_col = stage.col;
                    active_name = stage.name.to_string();
                }
            }
            "exhaust_afterburner" => {
                hw_id = stage.hw_id;
                active_col = stage.col;
                active_name = stage.name.to_string();
                if sel_temp >= 83.0 && self.cpu_load >= 80.0 {
                    effect = ITE_LB_BREATHE;
                    bright = 5;
                } else {
                    effect = ITE_LB_STATIC;
                }
            }
            "exhaust_scanner" => {
                effect = ITE_LB_MOVE_RL;
            }
            "exhaust_wave" => {
                effect = ITE_LB_WAVE;
                active_name = "Rainbow Wave".to_string();
            }
            "exhaust_breathe" => {
                effect = ITE_LB_BREATHE;
            }
            "exhaust_cycle" => {
                effect = ITE_LB_CYCLE;
                active_name = "Spectrum Cycle".to_string();
            }
            "sync_keyboard" => {
                effect = ITE_LB_STATIC;
                active_name = "Keyboard Sync".to_string();
            }
            _ => {}
        }

        self.active_hw_id = hw_id;
        self.active_bright = bright;

        let active_hex = if bright <= 1 { "#000000".to_string() } else { active_col.to_hash_hex() };
        let bright_pct = match bright {
            2 => 25,
            3 => 50,
            4 => 75,
            5 => 100,
            _ => 0,
        };

        ExhaustStatus {
            config: cfg,
            cpu_temp_c: (self.cpu_temp * 100.0).round() / 100.0,
            gpu_temp_c: (self.gpu_temp * 100.0).round() / 100.0,
            mean_temp_c: (self.mean_temp * 100.0).round() / 100.0,
            max_temp_c: (self.max_temp * 100.0).round() / 100.0,
            selected_temp_c: (sel_temp * 100.0).round() / 100.0,
            cpu_load_pct: (self.cpu_load * 10.0).round() / 10.0,
            active_color_id: hw_id,
            active_color_name: active_name,
            active_color_hex: active_hex,
            active_color_rgb: active_col,
            active_brightness: bright,
            active_brightness_pct: bright_pct,
            active_effect: effect,
            updated_at: Some(Utc::now()),
        }
    }
}

pub fn ensure_exhaust_started(is_owner: bool) {
    let mut need_spawn = false;
    {
        let mut g = EXHAUST.lock().unwrap();
        if is_owner {
            g.is_bridge_owner = true;
        }
        if !g.started {
            g.started = true;
            g.load_cfg_disk(true);
            let reading = read_thermal();
            g.cpu_temp = reading.cpu_temp_c;
            g.gpu_temp = reading.gpu_temp_c;
            g.median_cpu = reading.cpu_temp_c;
            g.median_gpu = reading.gpu_temp_c;
            g.mean_temp = (reading.cpu_temp_c + reading.gpu_temp_c) * 0.5;
            g.max_temp = reading.cpu_temp_c.max(reading.gpu_temp_c);
            g.raw_load = reading.cpu_load_pct;
            g.cpu_load = reading.cpu_load_pct;
            need_spawn = true;
        }
    }
    if need_spawn {
        let _ = std::thread::Builder::new()
            .name("arco-thermal-poll".to_string())
            .spawn(|| loop {
                let thermal_active = {
                    let g = EXHAUST.lock().unwrap();
                    let mode = g.cfg.mode.as_str();
                    mode.starts_with("temp_") || mode == "exhaust_afterburner"
                };
                std::thread::sleep(Duration::from_millis(if thermal_active {
                    12000
                } else {
                    20000
                }));
                let reading = read_thermal();
                let mut g = EXHAUST.lock().unwrap();
                let idx = g.ring_idx;
                g.cpu_ring[idx] = reading.cpu_temp_c;
                g.gpu_ring[idx] = reading.gpu_temp_c;
                g.ring_idx = (idx + 1) % 5;
                if g.ring_count < 5 {
                    g.ring_count += 1;
                }
                let n = g.ring_count;
                g.median_cpu = median_slice(&g.cpu_ring[..n]);
                g.median_gpu = median_slice(&g.gpu_ring[..n]);
                g.raw_load = reading.cpu_load_pct;
            });

        let _ = std::thread::Builder::new()
            .name("arco-exhaust-smooth".to_string())
            .spawn(|| {
                const ALPHA_UP: f64 = 0.50 / 16.0;
                const ALPHA_DOWN: f64 = 0.50 / 22.0;
                // Sensor values jitter continuously (especially CPU load), so writing on every
                // 500ms tick was mostly telemetry noise. Hardware-visible state changes
                // (color/effect/brightness/config) are published promptly; temperature/load
                // only refreshes via the ~1.5-2s heartbeat.
                let mut live_state = LiveStatePublisher::new(
                    Duration::from_millis(1500),
                    Duration::from_millis(250),
                );
                loop {
                    std::thread::sleep(Duration::from_millis(500));
                    let maybe_pub = {
                        let mut g = EXHAUST.lock().unwrap();
                        g.load_cfg_disk(false);
                        if g.median_cpu > 1.0 {
                            let d = g.median_cpu - g.cpu_temp;
                            g.cpu_temp += d * if d >= 0.0 { ALPHA_UP } else { ALPHA_DOWN };
                        }
                        if g.median_gpu > 1.0 {
                            let d = g.median_gpu - g.gpu_temp;
                            g.gpu_temp += d * if d >= 0.0 { ALPHA_UP } else { ALPHA_DOWN };
                        }
                        g.mean_temp = (g.cpu_temp + g.gpu_temp) * 0.5;
                        g.max_temp = g.cpu_temp.max(g.gpu_temp);
                        g.cpu_load += (g.raw_load - g.cpu_load) * 0.35;
                        if g.is_bridge_owner {
                            Some(g.compute_status())
                        } else {
                            None
                        }
                    };
                    if let Some(st) = maybe_pub {
                        let mut semantic = st.clone();
                        semantic.updated_at = None;
                        semantic.cpu_temp_c = 0.0;
                        semantic.gpu_temp_c = 0.0;
                        semantic.mean_temp_c = 0.0;
                        semantic.max_temp_c = 0.0;
                        semantic.selected_temp_c = 0.0;
                        semantic.cpu_load_pct = 0.0;
                        if let Ok(bytes) = serde_json::to_vec(&semantic) {
                            let _ = live_state.publish_if_needed(
                                &exhaust_live_path(),
                                &bytes,
                                &st,
                            );
                        }
                    }
                }
            });
    }
}

pub fn get_exhaust_status() -> ExhaustStatus {
    ensure_exhaust_started(false);
    {
        let mut g = EXHAUST.lock().unwrap();
        if g.is_bridge_owner {
            g.load_cfg_disk(false);
            return g.compute_status();
        }
    }
    if let Ok(raw) = fs::read_to_string(exhaust_live_path()) {
        if let Ok(live) = serde_json::from_str::<ExhaustStatus>(&raw) {
            if let Some(ts) = live.updated_at {
                if (Utc::now() - ts).num_milliseconds().abs() < 2500 {
                    return live;
                }
            }
        }
    }
    let mut g = EXHAUST.lock().unwrap();
    g.load_cfg_disk(false);
    g.compute_status()
}

pub fn set_exhaust_config(mut update: ExhaustConfig) -> ExhaustStatus {
    ensure_exhaust_started(false);
    normalize_exhaust_config(&mut update);
    let _ = write_json_atomic(&exhaust_cfg_path(), &update, false);
    let mut g = EXHAUST.lock().unwrap();
    if update.mode != g.cfg.mode || update.color_name != g.cfg.color_name {
        g.stage_init = false;
        g.active_hw_id = 0;
        g.active_bright = 0;
    }
    g.cfg = update;
    g.last_cfg_mod = fs::metadata(exhaust_cfg_path()).ok().and_then(|m| m.modified().ok());
    let st = g.compute_status();
    let _ = write_json_atomic(&exhaust_live_path(), &st, false);
    st
}

pub fn update_exhaust_partial(
    mode: Option<&str>,
    color_name: Option<&str>,
    brightness: Option<i32>,
    speed: Option<i32>,
    respect_blackout: Option<bool>,
) -> ExhaustStatus {
    let mut cur = {
        let mut g = EXHAUST.lock().unwrap();
        g.load_cfg_disk(true);
        g.cfg.clone()
    };
    if let Some(m) = mode.filter(|s| !s.is_empty()) {
        cur.mode = m.to_string();
        if cur.mode.starts_with("temp_") || cur.mode == "exhaust_afterburner" {
            cur.color_name = "thermal".to_string();
        } else if cur.mode == "static" && cur.color_name == "thermal" {
            cur.color_name = "cyan".to_string();
        }
    }
    if let Some(c) = color_name.filter(|s| !s.is_empty()) {
        cur.color_name = c.to_string();
    }
    if let Some(b) = brightness.filter(|&v| v > 0) {
        cur.brightness = b;
    }
    if let Some(s) = speed.filter(|&v| v > 0) {
        cur.speed = s;
    }
    if let Some(r) = respect_blackout {
        cur.respect_blackout = r;
    }
    set_exhaust_config(cur)
}

// ---------- Keyboard Brightness & Idle Sleep Smoothstep Fade ----------

struct KbdBrightState {
    loaded: bool,
    cfg: KeyboardBrightnessConfig,
    last_check: Instant,
    last_mod: Option<SystemTime>,
    has_smooth: bool,
    smooth_min: f64,
    smooth_max: f64,
    fade_start_min: f64,
    fade_start_max: f64,
    goal_min: f64,
    goal_max: f64,
    fade_start: Instant,
    fade_dur: Duration,
    was_sleeping: bool,
}

static KBD_BRIGHT: LazyLock<Mutex<KbdBrightState>> = LazyLock::new(|| {
    Mutex::new(KbdBrightState {
        loaded: false,
        cfg: KeyboardBrightnessConfig::default(),
        last_check: Instant::now() - Duration::from_secs(10),
        last_mod: None,
        has_smooth: false,
        smooth_min: 65.0,
        smooth_max: 100.0,
        fade_start_min: 65.0,
        fade_start_max: 100.0,
        goal_min: 65.0,
        goal_max: 100.0,
        fade_start: Instant::now(),
        fade_dur: Duration::ZERO,
        was_sleeping: false,
    })
});

pub fn normalize_keyboard_brightness(cfg: &mut KeyboardBrightnessConfig) {
    match cfg.preset.trim().to_lowercase().as_str() {
        "max" | "full" | "lock_100" => { cfg.min_pct = 100; cfg.max_pct = 100; }
        "high" | "vivid_high" => { cfg.min_pct = 80; cfg.max_pct = 100; }
        "vibrant" | "default" => { cfg.min_pct = 65; cfg.max_pct = 100; }
        "dynamic" | "full_range" => { cfg.min_pct = 35; cfg.max_pct = 100; }
        "reactive_dark" | "dark_base" | "zero_floor" => { cfg.min_pct = 0; cfg.max_pct = 100; }
        "balanced" | "medium" => { cfg.min_pct = 30; cfg.max_pct = 70; }
        "dim" | "night" | "low" => { cfg.min_pct = 10; cfg.max_pct = 35; }
        _ => {}
    }
    cfg.min_pct = cfg.min_pct.clamp(0, 100);
    cfg.max_pct = cfg.max_pct.clamp(0, 100);
    if cfg.min_pct > cfg.max_pct {
        cfg.min_pct = cfg.max_pct;
    }
    cfg.preset = match (cfg.min_pct, cfg.max_pct) {
        (100, 100) => "max",
        (80, 100) => "high",
        (65, 100) => "vibrant",
        (35, 100) => "dynamic",
        (0, 100) => "reactive_dark",
        (30, 70) => "balanced",
        (10, 35) => "dim",
        _ => "custom",
    }
    .to_string();
    cfg.hardware_level = if cfg.max_pct <= 0 { 0 } else { ((cfg.max_pct + 9) / 10).min(10) as u8 };
    cfg.sleep_timeout_sec = cfg.sleep_timeout_sec.clamp(0, 86400);
    if cfg.sleep_timeout_sec == 0 && cfg.sleep_enabled {
        cfg.sleep_timeout_sec = 30;
    }
    cfg.sleep_dim_pct = cfg.sleep_dim_pct.clamp(0, 100);
    if cfg.sleep_fade_ms < 200 || cfg.sleep_fade_ms > 15000 {
        cfg.sleep_fade_ms = 2500;
    }
    cfg.effective_min_v = cfg.min_pct as f64 / 100.0;
    cfg.effective_max_v = cfg.max_pct as f64 / 100.0;
}

pub fn get_keyboard_brightness() -> KeyboardBrightnessConfig {
    let mut g = KBD_BRIGHT.lock().unwrap();
    if !g.loaded || g.last_check.elapsed() >= Duration::from_millis(250) {
        g.last_check = Instant::now();
        let path = config_file("keyboard_brightness.json");
        if let Ok(meta) = fs::metadata(&path) {
            let mtime = meta.modified().ok();
            if !g.loaded || mtime != g.last_mod {
                if let Ok(raw) = fs::read_to_string(&path) {
                    if let Ok(mut parsed) = serde_json::from_str::<KeyboardBrightnessConfig>(&raw) {
                        let orig_preset = parsed.preset.clone();
                        parsed.preset.clear();
                        normalize_keyboard_brightness(&mut parsed);
                        if !orig_preset.is_empty() && parsed.preset == "custom" {
                            parsed.preset = orig_preset;
                        }
                        g.cfg = parsed;
                        g.last_mod = mtime;
                        g.loaded = true;
                    }
                }
            }
        } else if !g.loaded {
            g.cfg = KeyboardBrightnessConfig::default();
            normalize_keyboard_brightness(&mut g.cfg);
            g.loaded = true;
            let _ = write_json_atomic(&path, &g.cfg, false);
        }
    }
    let mut out = g.cfg.clone();
    let idle = get_user_idle_duration();
    out.idle_seconds = idle.as_secs() as i32;
    out.is_sleeping = out.sleep_enabled
        && out.sleep_timeout_sec > 0
        && idle >= Duration::from_secs(out.sleep_timeout_sec as u64);
    out
}

pub fn set_keyboard_brightness_full(
    min_pct: Option<i32>,
    max_pct: Option<i32>,
    preset: Option<&str>,
    sleep_enabled: Option<bool>,
    sleep_timeout_sec: Option<i32>,
    sleep_dim_pct: Option<i32>,
    sleep_fade_ms: Option<i32>,
) -> KeyboardBrightnessConfig {
    note_user_activity();
    let mut cur = get_keyboard_brightness();
    if let Some(p) = preset.filter(|s| !s.trim().is_empty()) {
        cur.preset = p.trim().to_string();
        normalize_keyboard_brightness(&mut cur);
    }
    if min_pct.is_some() || max_pct.is_some() {
        cur.preset.clear();
        if let Some(m) = min_pct { cur.min_pct = m; }
        if let Some(m) = max_pct {
            cur.max_pct = m;
            if min_pct.is_none() && cur.min_pct > cur.max_pct {
                cur.min_pct = cur.max_pct;
            }
        }
        normalize_keyboard_brightness(&mut cur);
    }
    if let Some(se) = sleep_enabled { cur.sleep_enabled = se; }
    if let Some(st) = sleep_timeout_sec {
        if st <= 0 {
            cur.sleep_enabled = false;
        } else {
            cur.sleep_timeout_sec = st;
            if sleep_enabled.is_none() {
                cur.sleep_enabled = true;
            }
        }
    }
    if let Some(sd) = sleep_dim_pct { cur.sleep_dim_pct = sd; }
    if let Some(sf) = sleep_fade_ms { cur.sleep_fade_ms = sf; }
    normalize_keyboard_brightness(&mut cur);

    let path = config_file("keyboard_brightness.json");
    let _ = write_json_atomic(&path, &cur, false);
    let mut g = KBD_BRIGHT.lock().unwrap();
    g.cfg = cur.clone();
    g.loaded = true;
    g.last_mod = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
    cur
}

pub fn get_live_keyboard_ceiling_scale() -> f64 {
    let g = KBD_BRIGHT.lock().unwrap();
    if !g.has_smooth {
        return (g.cfg.max_pct as f64 / 100.0).clamp(0.0, 1.0);
    }
    (g.smooth_max / 100.0).clamp(0.0, 1.0)
}

pub fn get_smoothed_keyboard_brightness() -> (KeyboardBrightnessConfig, bool) {
    let mut target = get_keyboard_brightness();
    let mut g = KBD_BRIGHT.lock().unwrap();
    let now = Instant::now();
    let mut t_min = target.min_pct as f64;
    let mut t_max = target.max_pct as f64;

    if target.is_sleeping {
        let dim = target.sleep_dim_pct as f64;
        if dim <= 0.0 {
            t_min = 0.0;
            t_max = 0.0;
        } else if dim < t_max {
            if t_max > 0.0 {
                t_min *= dim / t_max;
            }
            t_max = dim;
            if t_min > t_max {
                t_min = t_max;
            }
        }
    }

    if !g.has_smooth {
        g.has_smooth = true;
        g.smooth_min = t_min;
        g.smooth_max = t_max;
        g.fade_start_min = t_min;
        g.fade_start_max = t_max;
        g.goal_min = t_min;
        g.goal_max = t_max;
        g.fade_start = now;
        g.fade_dur = Duration::ZERO;
        g.was_sleeping = target.is_sleeping;
        target.effective_min_v = t_min / 100.0;
        target.effective_max_v = t_max / 100.0;
        return (target, false);
    }

    if (t_min - g.goal_min).abs() > 0.05 || (t_max - g.goal_max).abs() > 0.05 {
        g.fade_start_min = g.smooth_min;
        g.fade_start_max = g.smooth_max;
        g.goal_min = t_min;
        g.goal_max = t_max;
        g.fade_start = now;
        if target.is_sleeping && t_max < g.fade_start_max {
            g.fade_dur = Duration::from_millis(target.sleep_fade_ms.max(300) as u64);
        } else if !target.is_sleeping && g.was_sleeping {
            g.fade_dur = Duration::from_millis(500);
        } else {
            g.fade_dur = Duration::from_millis(400);
        }
    }
    g.was_sleeping = target.is_sleeping;

    let mut animating = false;
    if g.fade_dur.is_zero() {
        g.smooth_min = t_min;
        g.smooth_max = t_max;
    } else {
        let u = now.duration_since(g.fade_start).as_secs_f64() / g.fade_dur.as_secs_f64();
        if u >= 1.0 {
            g.smooth_min = t_min;
            g.smooth_max = t_max;
        } else {
            let u = u.clamp(0.0, 1.0);
            let s = u * u * (3.0 - 2.0 * u);
            g.smooth_min = g.fade_start_min + (t_min - g.fade_start_min) * s;
            g.smooth_max = g.fade_start_max + (t_max - g.fade_start_max) * s;
            animating = true;
        }
    }

    target.min_pct = g.smooth_min.round() as i32;
    target.max_pct = g.smooth_max.round() as i32;
    target.effective_min_v = (g.smooth_min / 100.0).clamp(0.0, 1.0);
    target.effective_max_v = (g.smooth_max / 100.0).clamp(0.0, 1.0);
    (target, animating)
}

pub fn apply_keyboard_brightness(c: Color, cfg: &KeyboardBrightnessConfig) -> Color {
    if c.is_black() {
        return c;
    }
    let mut min_v = cfg.effective_min_v;
    let mut max_v = cfg.effective_max_v;
    if max_v == 0.0 && cfg.max_pct > 0 && !cfg.is_sleeping {
        min_v = cfg.min_pct as f64 / 100.0;
        max_v = cfg.max_pct as f64 / 100.0;
    }
    if max_v <= 0.001 {
        return Color::BLACK;
    }
    let (h, s, v) = c.to_hsv_unit();
    min_v = min_v.min(max_v);
    let floor_mix = ((min_v * 100.0) / 25.0).clamp(0.0, 1.0);
    let effect_floor = 0.26 - 0.08 * floor_mix;
    let v_out = if v <= effect_floor {
        if effect_floor > 0.0 { (v / effect_floor) * min_v } else { min_v }
    } else {
        let t = ((v - effect_floor) / (1.0 - effect_floor)).clamp(0.0, 1.0).powf(0.80);
        min_v + (max_v - min_v) * t
    };
    if v_out <= 0.004 {
        Color::BLACK
    } else {
        Color::from_hsv_unit(h, s, v_out.clamp(0.0, 1.0))
    }
}
