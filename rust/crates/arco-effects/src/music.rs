use chrono::Utc;
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

use arco_core::{is_dedicated_music_effect, AudioConfig, Color};
use arco_hid::{get_active_game_theme, get_exhaust_status, update_controller_rig_palette, Fleet, KEYBOARD_ZONE};
use arco_media::{
    current_audio_state_for_effects, get_auto_music_underlying_theme, get_global_track_metadata,
    get_music_audio_config, get_rich_audio_snapshot, MUSIC_THEMES,
};
use arco_weather::get_global_weather_data;

use crate::engine::{current_engine_audio_merged, current_last_non_music_effect};
use crate::game_profiles::GAME_TACTICAL_THEMES;
use crate::key_tracker::{ensure_key_tracker_started, snapshot_reactive_keys, ReactiveSnapshot};
use crate::modifiers::ModifierDriver;
use crate::reactive::{
    add_color, is_classic_reactive_theme, render_classic_reactive_cell, REACTIVE_THEMES,
};
use crate::reactive_touch::{
    is_extra_touch_theme, render_extra_touch_cell, FluidPondSim, WildfireSim,
};
use crate::themes::{blend_palette, MotionType, ALL_THEMES};
use crate::weather::interpolate_thermal_spectrum;

const MUSIC_INTERVAL_MS: u64 = 16;
const MUSIC_IDLE_INTERVAL_MS: u64 = 65;
const WATERFALL_SUB: usize = 10;
const WATERFALL_ROWS: usize = 6 * WATERFALL_SUB + 12;

#[inline]
fn contrast_curve(v: f64, floor: f64, gamma: f64) -> f64 {
    if v <= floor {
        0.0
    } else {
        ((v - floor) / (1.0 - floor)).clamp(0.0, 1.0).powf(gamma)
    }
}

#[inline]
fn black_gate(c: Color, min_ch: u8) -> Color {
    if c.r.max(c.g).max(c.b) < min_ch {
        Color::BLACK
    } else {
        c
    }
}

fn next_music_wait(active: bool, last_active: &mut Instant, now: Instant, tail_active: bool) -> Duration {
    if active {
        *last_active = now;
    }
    if active || tail_active || now.duration_since(*last_active) < Duration::from_millis(1500) {
        Duration::from_millis(MUSIC_INTERVAL_MS)
    } else {
        Duration::from_millis(MUSIC_IDLE_INTERVAL_MS)
    }
}

static SMOOTH_SPEC: LazyLock<Mutex<(Vec<[f64; 3]>, Instant)>> =
    LazyLock::new(|| Mutex::new((Vec::new(), Instant::now())));
static COLOR_MOTION_STATE: LazyLock<Mutex<DynamicColorState>> =
    LazyLock::new(|| Mutex::new(DynamicColorState::new()));
static LAST_CTRL_PUSH: LazyLock<Mutex<Instant>> =
    LazyLock::new(|| Mutex::new(Instant::now() - Duration::from_secs(1)));
static MUSIC_EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
static ADOPT_BLEND_WEIGHT: LazyLock<Mutex<(f64, Instant)>> =
    LazyLock::new(|| Mutex::new((0.0, Instant::now())));

struct DynamicColorState {
    drift_phase: f64,
    hue_offset: f64,
    hue_target: f64,
    beat_step: usize,
    last_beat: Instant,
    last_tick: Instant,
}

impl DynamicColorState {
    fn new() -> Self {
        let now = Instant::now();
        Self {
            drift_phase: 0.0,
            hue_offset: 0.0,
            hue_target: 0.0,
            beat_step: 0,
            last_beat: now - Duration::from_secs(1),
            last_tick: now,
        }
    }
}

#[derive(Clone, Copy)]
pub struct SpectrumColorFrame {
    pub col_base: [Color; 20],
    pub col_top: [Color; 20],
    pub highlight: Color,
    pub pal: [Color; 4],
}

fn circular_hue_dist(a: f64, b: f64) -> f64 {
    let d = (a - b).abs().rem_euclid(1.0);
    d.min(1.0 - d)
}

fn sample_color_strip(colors: &[Color], pos01: f64) -> Color {
    if colors.is_empty() {
        return Color::WHITE;
    }
    if colors.len() == 1 {
        return colors[0];
    }
    let u = pos01.rem_euclid(1.0);
    let scaled = u * colors.len() as f64;
    let i0 = scaled.floor() as usize % colors.len();
    let i1 = (i0 + 1) % colors.len();
    colors[i0].blend(colors[i1], scaled - scaled.floor())
}

fn sample_ring_20(cols: &[Color; 20], pos: f64) -> Color {
    let p = pos.rem_euclid(20.0);
    let i0 = p.floor() as usize % 20;
    let i1 = (i0 + 1) % 20;
    cols[i0].blend(cols[i1], p - p.floor())
}

fn is_underlying_keyword(id: &str) -> bool {
    let low = id.trim().to_ascii_lowercase();
    low == "underlying" || low == "auto"
}

fn resolve_active_underlying_theme(cfg: &AudioConfig) -> Option<String> {
    if is_underlying_keyword(&cfg.blend_theme) {
        return get_auto_music_underlying_theme().or_else(|| {
            let prev = current_last_non_music_effect();
            (!prev.is_empty() && !is_dedicated_music_effect(&prev) && prev != "off").then_some(prev)
        });
    }
    if cfg.auto_adopt_underlying_theme {
        return get_auto_music_underlying_theme();
    }
    None
}

fn builtin_theme_palette_hex(id: &str) -> Option<&'static [&'static str]> {
    let pal: &'static [&'static str] = match id {
        "cyberpunk" => &["FFE600", "FF0055", "00F0FF", "05000F"],
        "matrix" => &["00FF41", "DCFFDC", "008F11", "001A07"],
        "synthwave" => &["FF007F", "00F0FF", "7A00FF", "FFE600"],
        "aurora" => &["00FF7F", "00E5FF", "8A2BE2", "001A33"],
        "supernova" => &["FFFFFF", "FF4500", "9900FF", "FF0066"],
        "abyss" => &["00558F", "00FFCC", "002244", "000B29"],
        "magma" => &["FF2200", "FF7700", "FFAA00", "220000"],
        "ice_shard" => &["E0FFFF", "00BFFF", "87CEEB", "071A2B"],
        "tokyo_pastel" => &["FF85A1", "A0E7E5", "B967FF", "FFF5B8"],
        "candlelight" => &["FFAA33", "FF6600", "FFE088", "2E1404"],
        "rainbow_wave" | "rainbow_chain" | "rainbow_chase" | "rainbow_coarse"
        | "rainbow_stepped" | "rainbow_random" | "random_chase" | "random_chain" => {
            &["FF0040", "FFAA00", "00FF66", "00BFFF", "9933FF"]
        }
        "glitch" | "hyper_strobe" => &["00F0FF", "FF0055", "FFE600", "FFFFFF"],
        "pulse" => &["00F0FF", "8A2BE2", "FF007F"],
        "firefly_chase" => &["FFD700", "ADFF2F", "00FFAA", "0B2018"],
        "miku" | "miku_snake" | "miku_vocaloid" | "miku_diva" | "miku_concert"
        | "hatsune_miku" => &["39C5BB", "FF69B4", "00F0FF", "FFFFFF"],
        "argb_runner" | "fleet_runner" => &["00F0FF", "FF007F", "FFE600"],
        _ => return None,
    };
    Some(pal)
}

fn resolve_weather_palette_colors(id: &str) -> Option<Vec<Color>> {
    match id {
        "weather_thunderstorm" => Some(vec![
            Color::from_hex("3B82F6", Color::WHITE),
            Color::from_hex("00F0FF", Color::WHITE),
            Color::from_hex("E0F2FE", Color::WHITE),
            Color::from_hex("1E1B4B", Color::BLACK),
        ]),
        "weather_blizzard" => Some(vec![
            Color::from_hex("E0F7FF", Color::WHITE),
            Color::from_hex("38BDF8", Color::WHITE),
            Color::WHITE,
            Color::from_hex("0C4A6E", Color::BLACK),
        ]),
        "weather_rain" => Some(vec![
            Color::from_hex("00B4D8", Color::WHITE),
            Color::from_hex("0077B6", Color::WHITE),
            Color::from_hex("90E0EF", Color::WHITE),
            Color::from_hex("03045E", Color::BLACK),
        ]),
        "weather_aurora_solar" => Some(vec![
            Color::from_hex("00FF7F", Color::WHITE),
            Color::from_hex("00E5FF", Color::WHITE),
            Color::from_hex("9B5DE5", Color::WHITE),
            Color::from_hex("FF00AA", Color::WHITE),
        ]),
        "weather_live" | "weather_metrics" | "weather_ambient" | "weather_continuous"
        | "weather_semaphore" => {
            let w = get_global_weather_data();
            let thermal = interpolate_thermal_spectrum(w.current.temperature_f);
            let sky = if w.celestial.is_sun_up {
                if w.celestial.sun_altitude_deg <= 6.0 {
                    Color::new(255, 120, 50)
                } else {
                    Color::new(0, 175, 255)
                }
            } else if w.celestial.sun_altitude_deg > -12.0 {
                Color::new(95, 55, 195)
            } else {
                Color::new(50, 85, 210)
            };
            let humid_r = (w.current.humidity as f64 / 100.0).clamp(0.0, 1.0);
            let accent = if humid_r > 0.5 {
                thermal.blend(Color::new(0, 245, 195), (humid_r - 0.5) * 1.4)
            } else {
                thermal.blend(Color::new(255, 200, 80), (0.5 - humid_r) * 1.1)
            };
            let sg_col = Color::from_hex(&w.stormglass.color_hex, Color::new(0, 240, 255));
            Some(vec![thermal, sky, accent, sg_col])
        }
        _ => None,
    }
}

fn filter_bright_palette(all_cols: Vec<Color>) -> Option<Vec<Color>> {
    if all_cols.is_empty() {
        return None;
    }
    let bright: Vec<Color> = all_cols
        .iter()
        .copied()
        .filter(|c| c.to_hsv_unit().2 >= 0.22)
        .collect();
    if bright.len() >= 2 {
        Some(bright)
    } else {
        Some(all_cols)
    }
}

fn resolve_theme_palette_colors(theme_id: &str) -> Option<Vec<Color>> {
    let id = theme_id.trim().to_ascii_lowercase();
    if id.is_empty() || id == "none" || id == "off" || is_underlying_keyword(&id) {
        return None;
    }
    if id == "game_generative" {
        let gt = get_active_game_theme();
        let art_cols: Vec<Color> = gt
            .artwork_palette
            .iter()
            .filter_map(|h| Color::try_from_hex(h))
            .collect();
        let cols = if art_cols.len() >= 2 {
            art_cols
        } else if !gt.game_id.is_empty() {
            gt.ambient_palette.to_vec()
        } else {
            Vec::new()
        };
        if let Some(res) = filter_bright_palette(cols) {
            return Some(res);
        }
    }
    if let Some(wcols) = resolve_weather_palette_colors(&id) {
        return filter_bright_palette(wcols);
    }
    let hex_slice = MUSIC_THEMES
        .iter()
        .find(|m| m.id.eq_ignore_ascii_case(&id))
        .map(|m| m.palette_hex)
        .or_else(|| {
            ALL_THEMES
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(&id))
                .map(|t| t.palette_hex)
        })
        .or_else(|| {
            REACTIVE_THEMES
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(&id))
                .map(|t| t.palette_hex)
        })
        .or_else(|| {
            GAME_TACTICAL_THEMES
                .iter()
                .find(|t| t.id.eq_ignore_ascii_case(&id))
                .map(|t| t.palette_hex)
        })
        .or_else(|| builtin_theme_palette_hex(&id))?;
    let all_cols: Vec<Color> = hex_slice
        .iter()
        .filter_map(|h| Color::try_from_hex(h))
        .collect();
    filter_bright_palette(all_cols)
}

fn resolve_theme_motion(theme_id: &str) -> (MotionType, f64) {
    let id = theme_id.trim().to_ascii_lowercase();
    if let Some(t) = ALL_THEMES
        .iter()
        .chain(GAME_TACTICAL_THEMES.iter())
        .find(|t| t.id.eq_ignore_ascii_case(&id))
    {
        return (t.motion, t.speed);
    }
    match id.as_str() {
        "key_gravity_well" | "key_portal_warp" => (MotionType::Comet, 1.0),
        "key_fluid_pond" | "key_biolum_tide" | "key_sakura_wind" | "key_zen_sand" => {
            (MotionType::Wave, 0.85)
        }
        "key_wildfire" | "key_magma_fissure" | "key_supernova" | "key_heatmap" => {
            (MotionType::Ember, 1.1)
        }
        "key_aurora_ribbon" | "aurora" | "weather_aurora_solar" => (MotionType::Aurora, 0.85),
        "key_cyber_glitch" | "glitch" | "hyper_strobe" | "weather_thunderstorm" => {
            (MotionType::StrobeGlitch, 1.2)
        }
        "key_matrix_rain" | "matrix" | "weather_rain" | "weather_blizzard" => {
            (MotionType::Rain, 1.1)
        }
        "key_tesla_arc" | "key_radar_sweep" | "key_arcade_bomber" | "cyberpunk" => {
            (MotionType::Chaser, 1.25)
        }
        "key_constellation" | "key_frost_shatter" | "key_fireworks" => (MotionType::Shimmer, 0.85),
        "key_plasma_coil" | "key_sonar_ping" | "pulse" => (MotionType::Pulse, 1.0),
        "candlelight" | "magma" => (MotionType::Ember, 0.85),
        "weather_live" | "weather_metrics" | "weather_ambient" | "weather_continuous"
        | "weather_semaphore" => (MotionType::Wave, 0.75),
        _ => (MotionType::Wave, 0.95),
    }
}

fn sample_dynamic_underlying_spectrum(
    theme_id: &str,
    t: f64,
    s: MusicSample,
) -> Option<SpectrumColorFrame> {
    let pal_cols = resolve_theme_palette_colors(theme_id)?;
    if pal_cols.is_empty() {
        return None;
    }
    let (motion, speed) = resolve_theme_motion(theme_id);
    let mt = t * speed * (0.85 + s.level * 0.65);
    let hi_seed = derive_bright_highlight(&pal_cols);

    let mut col_base = [Color::BLACK; 20];
    let mut col_top = [Color::BLACK; 20];
    let n = pal_cols.len() as f64;
    for c in 0..20usize {
        let u = c as f64 / 19.0;
        let (phase, top_phase, top_boost) = match motion {
            MotionType::Wave => (
                mt * 0.65 + u * n * 1.1,
                mt * 0.78 + u * n * 1.1 + 0.55,
                0.38,
            ),
            MotionType::Chaser => (
                mt * 1.45 - u * n * 1.4,
                mt * 1.65 - u * n * 1.4 + 0.45,
                0.48,
            ),
            MotionType::Breathing => (
                mt * 0.40 + 0.35 * (mt * 0.7 + u * 2.4).sin() + u * n * 0.5,
                mt * 0.48 + u * n * 0.6 + 0.4,
                0.32,
            ),
            MotionType::Rain => (
                mt * 1.10 + ((c as f64 * 1.73).sin() * 0.8 + 0.8) + u * n * 0.7,
                mt * 1.35 + ((c as f64 * 1.73).cos() * 0.7 + 0.7),
                0.52,
            ),
            MotionType::Comet => {
                let d = ((u * 2.0 - 1.0).abs() * n * 1.2) - mt * 1.25;
                (d, d + 0.55, 0.46)
            }
            MotionType::Shimmer => {
                let tw = 0.5 + 0.5 * (mt * 1.9 + c as f64 * 1.3).sin();
                (mt * 0.55 + u * n + tw * 0.6, mt * 0.65 + u * n + tw * 0.9, 0.42 + tw * 0.25)
            }
            MotionType::StrobeGlitch => {
                let step = (mt * 2.6 + (c / 4) as f64 * 0.9).floor() * 0.65;
                (step + u * n, step + u * n + 0.7, 0.56)
            }
            MotionType::Aurora => {
                let cur = 0.5 + 0.5 * (mt * 0.55 + u * 4.5 + (mt * 0.3 + u * 2.2).cos()).sin();
                (mt * 0.38 + cur * n, mt * 0.45 + cur * n + 0.65, 0.40)
            }
            MotionType::Ember => {
                let heat = (0.5 + 0.5 * (mt * 1.1 + c as f64 * 0.7).sin()).powf(1.3);
                (mt * 0.42 + (1.0 - heat) * n * 0.85, mt * 0.55 + heat * n * 0.5, 0.36 + heat * 0.28)
            }
            MotionType::Pulse => {
                let sw = (0.5 + 0.5 * (mt * 1.35 - (u - 0.5).abs() * 3.8).sin()).powf(1.2);
                (mt * 0.50 + u * n * 0.75 + sw * 0.55, mt * 0.62 + u * n * 0.75 + 0.6, 0.34 + sw * 0.30)
            }
        };
        let b = blend_palette(&pal_cols, phase);
        let t_raw = blend_palette(&pal_cols, top_phase);
        col_base[c] = b;
        col_top[c] = t_raw.blend(hi_seed, clamp01(top_boost + s.beat * 0.22));
    }

    let pal = [
        col_base[0],
        col_base[7],
        col_base[14],
        col_base[19].scale(0.28),
    ];
    let highlight = hi_seed.blend(Color::WHITE, clamp01(0.18 + s.kick * 0.28 + s.snare * 0.20));
    Some(SpectrumColorFrame {
        col_base,
        col_top,
        highlight,
        pal,
    })
}

fn step_adopt_blend_weight(active: bool, now: Instant) -> f64 {
    let mut g = ADOPT_BLEND_WEIGHT.lock().unwrap();
    let dt = now.duration_since(g.1).as_secs_f64().clamp(0.0, 1.0);
    g.1 = now;
    let target = if active { 1.0 } else { 0.0 };
    let alpha = 1.0 - (-dt / 0.45).exp();
    g.0 += (target - g.0) * alpha;
    if !active && g.0 < 0.004 {
        g.0 = 0.0;
    } else if active && g.0 > 0.996 {
        g.0 = 1.0;
    }
    g.0
}

fn build_idle_reactive_snapshot(now: Instant) -> ReactiveSnapshot {
    ReactiveSnapshot {
        now,
        last_press: [[None; 21]; 6],
        key_hue: [[0.0; 21]; 6],
        heat: [[0.0; 21]; 6],
        ripples: Vec::new(),
        recent_trail: Vec::new(),
        press_count: 0,
        cursor_row: 2.5,
        cursor_col: 9.5,
        last_key_time: None,
        last_mouse_click: None,
        keys_per_sec: 0.0,
        shift_held: false,
        shift_side: 0,
        caps_lock: false,
    }
}

#[allow(clippy::too_many_arguments)]
fn composite_reactive_layer_onto_kbd(
    theme_id: &str,
    kbuf: &mut [Color],
    t: f64,
    snap: &ReactiveSnapshot,
    music_active: bool,
    fluid_sim: &FluidPondSim,
    wildfire_sim: &WildfireSim,
    smooth_cpu: f64,
    smooth_gpu: f64,
) {
    if kbuf.len() < 126 {
        return;
    }
    let idle_snap = build_idle_reactive_snapshot(snap.now);
    let classic = is_classic_reactive_theme(theme_id);
    let extra = !classic && is_extra_touch_theme(theme_id);
    if !classic && !extra {
        return;
    }
    for row in 0..6usize {
        for col in 0..21usize {
            let idx = row * 21 + col;
            let sim_val = match theme_id {
                "key_fluid_pond" => fluid_sim.cell(row, col),
                "key_wildfire" => wildfire_sim.cell(row, col),
                _ => 0.0,
            };
            let (c_act, c_idle) = if classic {
                let a = render_classic_reactive_cell(theme_id, row, col, t, snap, smooth_cpu, smooth_gpu)
                    .unwrap_or(Color::BLACK);
                let i = render_classic_reactive_cell(theme_id, row, col, t, &idle_snap, smooth_cpu, smooth_gpu)
                    .unwrap_or(Color::BLACK);
                (a, i)
            } else {
                let a = render_extra_touch_cell(theme_id, row, col, t, snap, sim_val);
                let i = render_extra_touch_cell(theme_id, row, col, t, &idle_snap, 0.0);
                (a, i)
            };
            if music_active {
                let delta = black_gate(
                    Color::new(
                        c_act.r.saturating_sub(c_idle.r),
                        c_act.g.saturating_sub(c_idle.g),
                        c_act.b.saturating_sub(c_idle.b),
                    ),
                    14,
                );
                if !delta.is_black() {
                    kbuf[idx] = add_color(kbuf[idx], delta);
                }
            } else {
                kbuf[idx] = kbuf[idx].blend(c_act.scale(0.82), 0.72);
            }
        }
    }
}

struct UnderlyingDynamicLayer {
    base_music_id: &'static str,
    active_theme: Option<String>,
    fluid_sim: FluidPondSim,
    wildfire_sim: WildfireSim,
    last_temp_poll: Instant,
    smooth_cpu: f64,
    smooth_gpu: f64,
    last_reactive_active: bool,
}

impl UnderlyingDynamicLayer {
    fn new(base_music_id: &'static str) -> Self {
        Self {
            base_music_id,
            active_theme: None,
            fluid_sim: FluidPondSim::new(),
            wildfire_sim: WildfireSim::new(),
            last_temp_poll: Instant::now() - Duration::from_secs(5),
            smooth_cpu: 50.0,
            smooth_gpu: 46.0,
            last_reactive_active: false,
        }
    }

    fn sync_theme(&mut self, mods: &mut ModifierDriver) {
        let cfg = get_music_audio_config();
        let next = resolve_active_underlying_theme(&cfg);
        if next != self.active_theme {
            self.active_theme = next;
        }
        mods.set_theme(self.active_theme.as_deref().unwrap_or(self.base_music_id));
        if let Some(id) = self.active_theme.as_deref() {
            if is_classic_reactive_theme(id) || is_extra_touch_theme(id) {
                ensure_key_tracker_started();
            }
        }
    }

    fn has_active_tail(&self) -> bool {
        self.last_reactive_active || self.fluid_sim.is_active() || self.wildfire_sim.is_active()
    }

    fn composite_onto_zones(&mut self, zones: &mut HashMap<usize, Vec<Color>>, t: f64, s: MusicSample) {
        let Some(ref id_owned) = self.active_theme else {
            self.last_reactive_active = false;
            return;
        };
        let id = id_owned.as_str();
        if is_classic_reactive_theme(id) || is_extra_touch_theme(id) {
            let snap = snapshot_reactive_keys();
            if id == "key_fluid_pond" {
                self.fluid_sim.step(t, &snap);
            } else if id == "key_wildfire" {
                self.wildfire_sim.step(t, &snap);
            } else if id == "key_heatmap" && self.last_temp_poll.elapsed() >= Duration::from_millis(250) {
                let ex = get_exhaust_status();
                if ex.cpu_temp_c > 0.0 {
                    self.smooth_cpu += (ex.cpu_temp_c - self.smooth_cpu) * 0.25;
                }
                if ex.gpu_temp_c > 0.0 {
                    self.smooth_gpu += (ex.gpu_temp_c - self.smooth_gpu) * 0.25;
                }
                self.last_temp_poll = Instant::now();
            }
            if let Some(kbuf) = zones.get_mut(&KEYBOARD_ZONE) {
                composite_reactive_layer_onto_kbd(
                    id,
                    kbuf,
                    t,
                    &snap,
                    s.active,
                    &self.fluid_sim,
                    &self.wildfire_sim,
                    self.smooth_cpu,
                    self.smooth_gpu,
                );
            }
            if let Some((ts, hue)) = snap.last_mouse_click {
                let age = snap.now.duration_since(ts).as_secs_f64();
                if (0.0..0.45).contains(&age) {
                    let intensity = (1.0 - age / 0.45).powf(1.5);
                    let burst = if age < 0.08 {
                        Color::WHITE.blend(Color::from_hsv_unit(hue, 0.9, 1.0), age / 0.08)
                    } else {
                        Color::from_hsv_unit(hue, 0.95, 1.0)
                    }
                    .scale(intensity);
                    for zi in 5..=7usize {
                        if let Some(buf) = zones.get_mut(&zi) {
                            for px in buf.iter_mut() {
                                *px = add_color(*px, burst);
                            }
                        }
                    }
                }
            }
            self.last_reactive_active = !snap.ripples.is_empty()
                || !snap.recent_trail.is_empty()
                || snap
                    .last_key_time
                    .map(|ts| snap.now.duration_since(ts).as_secs_f64() < 3.5)
                    .unwrap_or(false)
                || snap
                    .last_mouse_click
                    .map(|(ts, _)| snap.now.duration_since(ts).as_secs_f64() < 3.5)
                    .unwrap_or(false);
        } else {
            self.last_reactive_active = false;
            if !s.active {
                if let (Some(kbuf), Some(uf)) = (
                    zones.get_mut(&KEYBOARD_ZONE),
                    sample_dynamic_underlying_spectrum(id, t, s),
                ) {
                    for row in 0..6usize {
                        for col in 0..21usize {
                            let idx = row * 21 + col;
                            if idx < kbuf.len() {
                                let ambient = uf.col_base[col.min(19)].scale(0.38);
                                kbuf[idx] = kbuf[idx].blend(ambient, 0.65);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn expand_narrow_spectrum_frame(frame: &mut SpectrumColorFrame) {
    let mut sum_x = 0.0f64;
    let mut sum_y = 0.0f64;
    let mut sum_w = 0.0f64;
    let mut sum_s = 0.0f64;
    let mut hsvs = [(0.0f64, 0.0f64, 0.0f64); 20];
    for c in 0..20 {
        let (h, s, v) = frame.col_base[c].to_hsv_unit();
        hsvs[c] = (h, s, v);
        let w = 0.15 + s * s * v;
        let ang = h * std::f64::consts::TAU;
        sum_x += ang.cos() * w;
        sum_y += ang.sin() * w;
        sum_w += w;
        sum_s += s;
    }
    let avg_s = sum_s / 20.0;
    let r_len = if sum_w > 1e-6 {
        (sum_x * sum_x + sum_y * sum_y).sqrt() / sum_w
    } else {
        1.0
    };
    let spread = (1.0 - r_len).clamp(0.0, 1.0);
    if spread >= 0.44 && avg_s >= 0.56 {
        return;
    }
    let need = ((0.46 - spread) / 0.46)
        .clamp(0.0, 1.0)
        .max(((0.58 - avg_s) / 0.58).clamp(0.0, 1.0) * 0.80);
    let h0 = if sum_w > 1e-6 {
        (sum_y.atan2(sum_x) / std::f64::consts::TAU).rem_euclid(1.0)
    } else {
        frame.pal[0].to_hsv_unit().0
    };
    let acc_warm = Color::from_hsv_unit((h0 + 0.14) % 1.0, 0.88, 0.96);
    let acc_a = Color::from_hsv_unit((h0 + 0.42) % 1.0, 0.90, 0.96);
    let acc_b = Color::from_hsv_unit((h0 + 0.64) % 1.0, 0.88, 0.95);
    let ribbon = [acc_warm, acc_a, acc_b];

    for c in 0..20 {
        let u = c as f64 / 19.0;
        let (h, s, v) = hsvs[c];
        let new_s = (s * (1.0 + need * 0.45)).max(0.42 * need).clamp(0.0, 1.0);
        let new_v = v.max(0.76 + 0.14 * need).clamp(0.0, 1.0);
        let mut base = Color::from_hsv_unit(h, new_s, new_v);
        if circular_hue_dist(h, h0) < 0.14 {
            let acc = sample_color_strip(&ribbon, u);
            let wave = 0.5 + 0.5 * (u * std::f64::consts::TAU + 0.4).sin();
            let mix = (need * (0.34 + 0.36 * wave)).clamp(0.0, 0.72);
            base = base.blend(acc, mix);
        }
        frame.col_base[c] = base;

        let (th, ts, tv) = frame.col_top[c].to_hsv_unit();
        let lifted_top = Color::from_hsv_unit(
            (th + 0.09 * need).rem_euclid(1.0),
            (ts * (1.0 + need * 0.30)).max(0.48 * need).clamp(0.0, 1.0),
            tv.max(0.92).clamp(0.0, 1.0),
        );
        let top_acc = sample_color_strip(&ribbon, u + 0.33);
        frame.col_top[c] = lifted_top.blend(top_acc, (need * 0.28).clamp(0.0, 0.45));
    }

    let p0h = frame.pal[0].to_hsv_unit().0;
    if circular_hue_dist(frame.pal[1].to_hsv_unit().0, p0h) < 0.15 {
        frame.pal[1] = frame.pal[1].blend(acc_a, (0.55 + 0.35 * need).clamp(0.0, 0.90));
    }
    if circular_hue_dist(frame.pal[2].to_hsv_unit().0, p0h) < 0.15 {
        frame.pal[2] = frame.pal[2].blend(acc_b, (0.55 + 0.35 * need).clamp(0.0, 0.90));
    }
    let (hh, hs, hv) = frame.highlight.to_hsv_unit();
    frame.highlight = Color::from_hsv_unit(hh, hs.max(0.65), hv.max(0.95));
}

fn apply_extra_colors_and_theme(
    frame: &mut SpectrumColorFrame,
    extra: &[Color],
    theme_cols: Option<&[Color]>,
    theme_mix: f64,
) {
    if !extra.is_empty() {
        for c in 0..20 {
            let u = c as f64 / 19.0;
            let ec_base = sample_color_strip(extra, u);
            let wave = 0.5 + 0.5 * (u * std::f64::consts::TAU * (extra.len().min(3) as f64 * 0.5 + 0.5)).sin();
            let w_base = 0.38 + 0.24 * wave;
            frame.col_base[c] = frame.col_base[c].blend(ec_base, w_base);

            let ec_top = sample_color_strip(extra, u + 0.35);
            let w_top = 0.38 + 0.24 * (1.0 - wave);
            frame.col_top[c] = frame.col_top[c].blend(ec_top, w_top);
        }
        match extra.len() {
            1 => {
                frame.pal[2] = frame.pal[2].blend(extra[0], 0.78);
                frame.highlight = frame.highlight.blend(extra[0], 0.55);
            }
            2 => {
                frame.pal[1] = frame.pal[1].blend(extra[0], 0.65);
                frame.pal[2] = frame.pal[2].blend(extra[1], 0.78);
                frame.highlight = frame.highlight.blend(extra[0], 0.55);
            }
            _ => {
                frame.pal[0] = frame.pal[0].blend(extra[0], 0.55);
                frame.pal[1] = frame.pal[1].blend(extra[1], 0.65);
                frame.pal[2] = frame.pal[2].blend(extra[2], 0.75);
                frame.highlight = frame.highlight.blend(extra[0], 0.55);
            }
        }
    }

    let mix = theme_mix.clamp(0.0, 1.0);
    if let Some(tcols) = theme_cols {
        if !tcols.is_empty() && mix > 0.001 {
            for c in 0..20 {
                let u = c as f64 / 19.0;
                let tb = sample_color_strip(tcols, u);
                let tt = sample_color_strip(tcols, u + 0.22);
                frame.col_base[c] = frame.col_base[c].blend(tb, mix);
                frame.col_top[c] = frame.col_top[c].blend(tt, mix);
            }
            for i in 0..3 {
                frame.pal[i] = frame.pal[i].blend(tcols[i % tcols.len()], mix);
            }
            let t_hi = derive_bright_highlight(tcols);
            frame.highlight = frame.highlight.blend(t_hi, mix * 0.75);
        }
    }
}

fn transform_spectrum_motion(
    frame: SpectrumColorFrame,
    mode: &str,
    drift_phase: f64,
    hue_offset: f64,
    s: MusicSample,
) -> SpectrumColorFrame {
    let m = mode.trim().to_ascii_lowercase();
    if m == "static" {
        return frame;
    }

    let mut out = frame;
    let shift_hue = |c: Color, dh: f64, ds: f64, min_v: f64| -> Color {
        let (h, sat, val) = c.to_hsv_unit();
        Color::from_hsv_unit(
            (h + dh).rem_euclid(1.0),
            (sat + ds).clamp(0.0, 1.0),
            val.max(min_v).clamp(0.0, 1.0),
        )
    };

    match m.as_str() {
        "drift" => {
            let breathe = 0.045 * (drift_phase * 0.45).sin();
            for c in 0..20 {
                let pos = c as f64 + drift_phase;
                let b = sample_ring_20(&frame.col_base, pos);
                let t = sample_ring_20(&frame.col_top, pos + 0.5);
                let local_dh = breathe + 0.025 * ((c as f64 * 0.35 + drift_phase * 0.3).cos());
                out.col_base[c] = shift_hue(b, local_dh, 0.0, 0.0);
                out.col_top[c] = shift_hue(t, local_dh * 1.2, 0.04, 0.0);
            }
            out.pal[0] = out.col_base[0];
            out.pal[1] = out.col_base[7];
            out.pal[2] = out.col_base[14];
            out.highlight = shift_hue(frame.highlight, breathe, 0.04, 0.90);
        }
        "beat_shift" => {
            for c in 0..20 {
                let pos = c as f64 + drift_phase;
                let b = sample_ring_20(&frame.col_base, pos);
                let t = sample_ring_20(&frame.col_top, pos);
                let flash = (s.snare * 0.30 + s.kick * 0.22).clamp(0.0, 0.55);
                out.col_base[c] = shift_hue(b, hue_offset, s.kick * 0.08, 0.0);
                out.col_top[c] = shift_hue(t, hue_offset * 1.15, 0.05, 0.0)
                    .blend(frame.highlight, flash * 0.55);
            }
            out.pal[0] = shift_hue(frame.pal[0], hue_offset, 0.06, 0.0);
            out.pal[1] = shift_hue(frame.pal[1], hue_offset, 0.06, 0.0);
            out.pal[2] = shift_hue(frame.pal[2], hue_offset, 0.06, 0.0);
            out.highlight = shift_hue(
                frame.highlight,
                hue_offset,
                0.08,
                0.92 + (s.snare.max(s.kick) * 0.08).min(0.08),
            );
        }
        _ => {
            // "reactive" (default): energy/BPM ribbon drift + bounded beat step + band nuance
            let energy_sat = (s.level - 0.35) * 0.22;
            for c in 0..20 {
                let pos = c as f64 + drift_phase;
                let mut b = sample_ring_20(&frame.col_base, pos);
                let mut t = sample_ring_20(&frame.col_top, pos + 0.35);
                let mut dh = hue_offset;
                let mut ds = energy_sat;
                let mut top_dh = hue_offset * 1.1;
                let mut top_min_v = 0.0;

                if c < 7 {
                    // Bass/kick warms and saturates lower columns
                    let w = 1.0 - c as f64 / 7.0;
                    dh -= 0.04 * s.kick * w;
                    ds += 0.16 * (s.bass * 0.5 + s.kick * 0.5) * w;
                }
                if (5..=14).contains(&c) {
                    // Snare pulses warm highlight across mid columns
                    let w = 1.0 - ((c as f64 - 9.5).abs() / 5.0).clamp(0.0, 1.0);
                    let pulse = (s.snare * 0.42 * w).clamp(0.0, 0.48);
                    b = b.blend(frame.highlight, pulse * 0.65);
                    t = t.blend(frame.highlight, pulse);
                }
                if c >= 12 {
                    // Hi-hat shimmers upper bar tops
                    let w = (c - 11) as f64 / 8.0;
                    top_dh += 0.07 * s.hihat * w;
                    top_min_v = 0.88 * s.hihat * w;
                }

                out.col_base[c] = shift_hue(b, dh, ds, 0.0);
                out.col_top[c] = shift_hue(t, top_dh, ds.max(0.0) + 0.04, top_min_v);
            }
            out.pal[0] = out.col_base[0];
            out.pal[1] = out.col_base[7];
            out.pal[2] = out.col_base[14];
            out.highlight = shift_hue(
                frame.highlight,
                hue_offset + s.snare * 0.05,
                0.08,
                (0.92 + s.snare * 0.08).min(1.0),
            );
        }
    }
    out
}

fn apply_dynamic_color_motion(
    frame: SpectrumColorFrame,
    mode: &str,
    speed: f64,
    track_bpm: f64,
    s: MusicSample,
    now: Instant,
) -> SpectrumColorFrame {
    let m = mode.trim().to_ascii_lowercase();
    if m == "static" {
        return frame;
    }
    let (drift_phase, hue_offset) = {
        let mut st = COLOR_MOTION_STATE.lock().unwrap();
        let dt = now.duration_since(st.last_tick).as_secs_f64().clamp(0.0, 0.25);
        st.last_tick = now;

        let bpm = if track_bpm > 40.0 && track_bpm < 240.0 { track_bpm } else { 118.0 };
        let bpm_scale = (bpm / 120.0).clamp(0.6, 1.8);
        let spd = speed.clamp(0.1, 3.0);

        match m.as_str() {
            "drift" => {
                let rate = if s.active {
                    0.9 + s.level * 2.5 + s.kick * 1.5
                } else {
                    0.35
                };
                st.drift_phase = (st.drift_phase + dt * spd * bpm_scale * rate).rem_euclid(20.0);
                st.hue_offset += (0.0 - st.hue_offset) * (1.0 - (-dt / 0.35).exp());
            }
            "beat_shift" => {
                const OFFSETS: [f64; 6] = [0.0, 0.09, -0.08, 0.17, 0.31, -0.15];
                let rate = if s.active { 0.35 * (0.8 + s.level * 1.4) } else { 0.15 };
                st.drift_phase = (st.drift_phase + dt * spd * bpm_scale * rate).rem_euclid(20.0);
                if (s.kick > 0.48 || s.snare > 0.48)
                    && now.duration_since(st.last_beat) > Duration::from_millis(240)
                {
                    st.beat_step = (st.beat_step + 1) % OFFSETS.len();
                    st.hue_target = OFFSETS[st.beat_step];
                    st.last_beat = now;
                }
                let alpha = 1.0 - (-dt / 0.22).exp();
                st.hue_offset += (st.hue_target - st.hue_offset) * alpha;
            }
            _ => {
                const OFFSETS: [f64; 6] = [0.0, 0.06, -0.06, 0.12, 0.22, -0.11];
                let rate = if s.active {
                    0.55 * (0.75 + s.level * 2.1 + s.kick * 1.0)
                } else {
                    0.22
                };
                st.drift_phase = (st.drift_phase + dt * spd * bpm_scale * rate).rem_euclid(20.0);
                if (s.kick > 0.48 || s.snare > 0.48)
                    && now.duration_since(st.last_beat) > Duration::from_millis(280)
                {
                    st.beat_step = (st.beat_step + 1) % OFFSETS.len();
                    st.hue_target = OFFSETS[st.beat_step];
                    st.last_beat = now;
                }
                let alpha = 1.0 - (-dt / 0.25).exp();
                st.hue_offset += (st.hue_target - st.hue_offset) * alpha;
            }
        }
        (st.drift_phase, st.hue_offset)
    };
    transform_spectrum_motion(frame, &m, drift_phase, hue_offset, s)
}

fn derive_bright_highlight(pal: &[Color]) -> Color {
    let mut best = (0.0f64, Color::new(255, 230, 120));
    for c in pal.iter().take(3) {
        let (_, s, v) = c.to_hsv_unit();
        let score = s * 0.65 + v * 0.35;
        if score > best.0 {
            best = (score, *c);
        }
    }
    let (h, s, v) = best.1.to_hsv_unit();
    Color::from_hsv_unit(h, s.clamp(0.45, 1.0), v.max(0.94))
}

pub(crate) fn get_live_spectrum_colors(fallback: &[Color], s: MusicSample, now: Instant) -> SpectrumColorFrame {
    let meta = get_global_track_metadata();
    let cfg = get_music_audio_config();
    let fresh = meta.last_update.map(|u| (Utc::now() - u).num_hours() < 6).unwrap_or(false);

    let mut pal_vec = fallback.to_vec();
    if fresh && meta.palette.len() >= 2 {
        for (i, hex) in meta.palette.iter().enumerate() {
            if i >= pal_vec.len() { break; }
            pal_vec[i] = Color::from_hex(hex, fallback[i]);
        }
    }
    let pal: [Color; 4] = std::array::from_fn(|i| pal_vec.get(i).copied().unwrap_or(fallback[i % fallback.len()]));
    let highlight = if fresh && !meta.highlight_hex.is_empty() {
        Color::from_hex(&meta.highlight_hex, derive_bright_highlight(&pal))
    } else {
        derive_bright_highlight(&pal)
    };

    let mut target_base = [Color::BLACK; 20];
    let mut target_top = [Color::BLACK; 20];
    if fresh && meta.spectrum_cols.len() == 20 {
        for c in 0..20 {
            let b = Color::from_hex(&meta.spectrum_cols[c], pal[(c * 3) / 20]);
            let t = meta
                .spectrum_top_cols
                .get(c)
                .map(|h| Color::from_hex(h, b.blend(highlight, 0.45)))
                .unwrap_or_else(|| b.blend(highlight, 0.45));
            target_base[c] = b;
            target_top[c] = t;
        }
    } else {
        for c in 0..20 {
            let u = c as f64 / 19.0;
            let b = if u < 0.5 {
                pal[0].blend(pal[1], u * 2.0)
            } else {
                pal[1].blend(pal[2], (u - 0.5) * 2.0)
            };
            target_base[c] = b;
            target_top[c] = b.blend(highlight, 0.55);
        }
    }

    let mut target_frame = SpectrumColorFrame {
        col_base: target_base,
        col_top: target_top,
        highlight,
        pal,
    };

    if cfg.auto_expand_palette {
        expand_narrow_spectrum_frame(&mut target_frame);
    }

    let extra_cols: Vec<Color> = cfg
        .extra_colors
        .iter()
        .filter_map(|h| Color::try_from_hex(h))
        .collect();
    let theme_cols = if is_underlying_keyword(&cfg.blend_theme) {
        None
    } else {
        resolve_theme_palette_colors(&cfg.blend_theme)
    };
    apply_extra_colors_and_theme(
        &mut target_frame,
        &extra_cols,
        theme_cols.as_deref(),
        cfg.blend_theme_mix,
    );

    target_base = target_frame.col_base;
    target_top = target_frame.col_top;
    let target_hi = target_frame.highlight;
    let target_pal = target_frame.pal;

    // Smoothly crossfade 20 base + 20 top + 1 highlight + 4 palette colors over ~0.85s
    let mut raw_tgt: Vec<Color> = Vec::with_capacity(45);
    raw_tgt.extend_from_slice(&target_base);
    raw_tgt.extend_from_slice(&target_top);
    raw_tgt.push(target_hi);
    raw_tgt.extend_from_slice(&target_pal);

    let smoothed: Vec<Color> = {
        let mut guard = SMOOTH_SPEC.lock().unwrap();
        let dt = now.duration_since(guard.1).as_secs_f64();
        guard.1 = now;
        if guard.0.len() != raw_tgt.len() || dt > 5.0 {
            guard.0 = raw_tgt.iter().map(|c| [c.r as f64, c.g as f64, c.b as f64]).collect();
            raw_tgt
        } else {
            let alpha = 1.0 - (-dt / 0.85).exp();
            raw_tgt
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    guard.0[i][0] += (c.r as f64 - guard.0[i][0]) * alpha;
                    guard.0[i][1] += (c.g as f64 - guard.0[i][1]) * alpha;
                    guard.0[i][2] += (c.b as f64 - guard.0[i][2]) * alpha;
                    Color::new(
                        guard.0[i][0].round().clamp(0.0, 255.0) as u8,
                        guard.0[i][1].round().clamp(0.0, 255.0) as u8,
                        guard.0[i][2].round().clamp(0.0, 255.0) as u8,
                    )
                })
                .collect()
        }
    };

    let mut col_base = [Color::BLACK; 20];
    let mut col_top = [Color::BLACK; 20];
    col_base.copy_from_slice(&smoothed[0..20]);
    col_top.copy_from_slice(&smoothed[20..40]);
    let hi = smoothed[40];
    let sm_pal = [smoothed[41], smoothed[42], smoothed[43], smoothed[44]];
    let mut smoothed_frame = SpectrumColorFrame { col_base, col_top, highlight: hi, pal: sm_pal };

    let underlying_id = resolve_active_underlying_theme(&cfg);
    let adopt_w = step_adopt_blend_weight(underlying_id.is_some(), now);
    if let Some(ref uid) = underlying_id {
        let base_mix = if is_underlying_keyword(&cfg.blend_theme) {
            cfg.blend_theme_mix.max(cfg.underlying_theme_mix)
        } else {
            cfg.underlying_theme_mix
        };
        let eff_mix = (base_mix * adopt_w).clamp(0.0, 1.0);
        if eff_mix > 0.005 {
            if let Some(uf) = sample_dynamic_underlying_spectrum(uid, MUSIC_EPOCH.elapsed().as_secs_f64(), s) {
                for c in 0..20 {
                    smoothed_frame.col_base[c] = smoothed_frame.col_base[c].blend(uf.col_base[c], eff_mix);
                    smoothed_frame.col_top[c] = smoothed_frame.col_top[c].blend(uf.col_top[c], eff_mix);
                }
                for i in 0..4 {
                    smoothed_frame.pal[i] = smoothed_frame.pal[i].blend(uf.pal[i], eff_mix);
                }
                smoothed_frame.highlight = smoothed_frame.highlight.blend(uf.highlight, eff_mix * 0.85);
            }
        }
    }

    apply_dynamic_color_motion(
        smoothed_frame,
        &cfg.color_motion,
        cfg.color_motion_speed,
        meta.bpm,
        s,
        now,
    )
}

fn render_music_spectrum_frame(
    s: MusicSample,
    bar_heights: &[f64; 21],
    peaks: &[f64; 21],
    sc: &SpectrumColorFrame,
    standby: f64,
) -> Vec<Color> {
    let mut kbuf = vec![Color::BLACK; 126];
    for col in 0..21usize {
        let ci = col.min(19);
        let col_ratio = ci as f64 / 19.0;
        let col_base = sc.col_base[ci];
        let col_top = sc.col_top[ci];
        let bar_h = bar_heights[col];
        let kick_rip = (0.5 + 0.5 * (col_ratio * std::f64::consts::PI * 2.0 - standby * 1.4).sin()) * s.kick;
        for row in 0..6usize {
            let from_bot = (5 - row) as f64;
            let idx = row * 21 + col;
            if !s.active {
                if row == 5 {
                    let sweep = (0.5 + 0.5 * (standby - col_ratio * 3.5).sin()).powf(5.0);
                    if sweep > 0.35 {
                        kbuf[idx] = black_gate(col_base.scale(sweep * 0.42), 12);
                    }
                }
                continue;
            }
            let mut c = if row == 5 && bar_h <= 0.08 && s.kick > 0.48 {
                col_base.scale(contrast_curve(kick_rip, 0.25, 1.4) * 0.45)
            } else {
                Color::BLACK
            };
            if bar_h > from_bot {
                let fill = clamp01(bar_h - from_bot).powf(1.52);
                let mut bar_c = col_base.scale(0.75).blend(col_top, (from_bot / 5.0).powf(1.10));
                if bar_h - from_bot < 0.85 {
                    bar_c = bar_c.blend(
                        sc.highlight.blend(Color::WHITE, clamp01(0.18 + s.beat * 0.42)),
                        clamp01((0.62 + s.beat * 0.35) * fill),
                    );
                }
                c = c.blend(bar_c, fill);
            }
            if peaks[col] > 0.35 {
                let peak_y = peaks[col].min(5.55);
                let cd = (peak_y - (from_bot + 0.5)).abs();
                if cd < 0.42 {
                    let w = (-(cd * cd) / 0.055).exp().max(1.0 - cd / 0.42);
                    let cap_c = col_top.blend(sc.highlight, 0.25).blend(Color::WHITE, 0.38);
                    c = c.blend(cap_c, w * 0.92);
                }
            }
            kbuf[idx] = black_gate(c, 12);
        }
    }
    kbuf
}

#[derive(Clone, Copy)]
pub struct MusicSample {
    pub level: f64,
    pub beat: f64,
    pub kick: f64,
    pub snare: f64,
    pub hihat: f64,
    pub bass: f64,
    pub mid: f64,
    pub high: f64,
    pub bands: [f64; 8],
    pub bands20: [f64; 20],
    pub active: bool,
}

fn clamp01(v: f64) -> f64 {
    v.clamp(0.0, 1.0)
}

fn interp_bands8(bands: &[f64; 8], pos01: f64) -> f64 {
    let pos = clamp01(pos01) * 7.0;
    let idx = pos.floor() as usize;
    if idx >= 7 {
        return bands[7];
    }
    let frac = pos - idx as f64;
    bands[idx] * (1.0 - frac) + bands[idx + 1] * frac
}

pub(crate) fn sample_music_frame() -> MusicSample {
    let a = current_engine_audio_merged(current_audio_state_for_effects);
    let r = get_rich_audio_snapshot();
    let lvl = a.level.max(r.level);
    let beat = a.beat.max(r.beat);
    let mut bands = a.bands;
    let mut sum_rich = 0.0;
    for i in 0..8usize {
        if r.bands[i] > bands[i] {
            bands[i] = r.bands[i];
        }
        sum_rich += bands[i];
    }

    let mut bands20 = a.bands20;
    let mut sum_20 = 0.0;
    for i in 0..20usize {
        if r.bands20[i] > bands20[i] {
            bands20[i] = r.bands20[i];
        }
        sum_20 += bands20[i];
    }
    if sum_20 < 1e-6 && sum_rich > 0.0 {
        for (i, slot) in bands20.iter_mut().enumerate() {
            *slot = interp_bands8(&bands, i as f64 / 19.0);
        }
        sum_20 = bands20.iter().sum();
    }

    let mut kick = r.kick;
    if kick == 0.0 {
        kick = clamp01(bands[0] * 0.65 + bands[1] * 0.55 - 0.12);
        if beat > kick {
            kick = beat * 0.9;
        }
    }
    let snare = if r.snare == 0.0 {
        clamp01((bands[3] + bands[4]) * 0.65 - 0.10)
    } else {
        r.snare
    };
    let hihat = if r.hihat == 0.0 {
        clamp01((bands[6] + bands[7]) * 0.70 - 0.08)
    } else {
        r.hihat
    };
    let bass = clamp01(bands[0] * 0.45 + bands[1] * 0.40 + bands[2] * 0.25);
    let mid = clamp01(bands[3] * 0.38 + bands[4] * 0.38 + bands[5] * 0.30);
    let high = clamp01(bands[6] * 0.52 + bands[7] * 0.58);
    let active = lvl > 0.015 || beat > 0.05 || sum_rich > 0.06 || sum_20 > 0.10;
    MusicSample {
        level: clamp01(lvl),
        beat: clamp01(beat),
        kick: clamp01(kick),
        snare: clamp01(snare),
        hihat: clamp01(hihat),
        bass,
        mid,
        high,
        bands,
        bands20,
        active,
    }
}

/// Maps keyboard column `0..=20` onto the 20-band log FFT spectrum.
/// Clevo uses columns `0..=19` (full bass-to-treble span without clipping hi-hats),
/// while Redragon K762 PRO col 20 cleanly extends the top shimmer band.
pub(crate) fn sample_col_band(s: &MusicSample, col: usize) -> f64 {
    if col < 20 {
        s.bands20[col]
    } else {
        clamp01(s.bands20[19] * 0.90 + s.hihat * 0.18)
    }
}

pub(crate) fn step_gravity_peaks<const N: usize>(
    targets: &[f64; N],
    peaks: &mut [f64; N],
    vel: &mut [f64; N],
    hold_at: &mut [Instant; N],
    now: Instant,
    dt: f64,
    hold_ms: u64,
    gravity: f64,
) {
    for i in 0..N {
        if targets[i] >= peaks[i] {
            peaks[i] = targets[i];
            vel[i] = 0.0;
            hold_at[i] = now;
        } else if now.duration_since(hold_at[i]) > Duration::from_millis(hold_ms) {
            vel[i] += gravity * dt;
            peaks[i] = (peaks[i] - vel[i] * dt).max(0.0);
        }
    }
}

fn get_live_music_palette(fallback: &[Color], s: MusicSample, now: Instant) -> Vec<Color> {
    get_live_spectrum_colors(fallback, s, now).pal.to_vec()
}

pub(crate) fn sync_peripherals_with_highlight(
    fleet: &Fleet,
    kbuf: Vec<Color>,
    pal: &[Color],
    highlight: Color,
    s: MusicSample,
    now: Instant,
) -> HashMap<usize, Vec<Color>> {
    {
        let mut last = LAST_CTRL_PUSH.lock().unwrap();
        if now.duration_since(*last) > Duration::from_millis(110) || s.beat > 0.55 {
            *last = now;
            let (mut primary, mut secondary) = (pal[0], pal[1.min(pal.len() - 1)]);
            if s.kick > 0.45 {
                primary = pal[0].blend(highlight, clamp01(s.kick * 0.85));
            }
            if !s.active {
                primary = primary.scale(0.35);
                secondary = secondary.scale(0.25);
            }
            update_controller_rig_palette(primary, secondary);
        }
    }

    let now_s = Utc::now().timestamp_millis() as f64 / 1000.0;
    let mut zone_arrays = HashMap::with_capacity(fleet.zones.len());
    for (zi, z) in fleet.zones.iter().enumerate() {
        if zi == KEYBOARD_ZONE {
            zone_arrays.insert(zi, kbuf.clone());
            continue;
        }
        let n = z.led_count;
        if n == 0 {
            continue;
        }
        let denom = n.saturating_sub(1).max(1) as f64;
        let buf: Vec<Color> = (0..n)
            .map(|i| {
                let u = i as f64 / denom;
                if zi <= 3 {
                    let bv = contrast_curve(s.bands[(zi * 2) % 8], 0.06, 1.32);
                    let fill = contrast_curve(bv * 1.25 + s.beat * 0.42 - u * 0.82, 0.06, 1.25);
                    let (c1, c2) = (pal[zi % pal.len()], pal[(zi + 1) % pal.len()]);
                    if s.active {
                        let mut col = Color::BLACK.blend(c1.blend(c2, u), clamp01(fill * 1.35));
                        if s.kick > 0.42 && u < 0.38 {
                            col = col.blend(highlight, clamp01(s.kick * 0.72));
                        }
                        black_gate(col, 12)
                    } else {
                        c1.blend(c2, u).scale(0.10)
                    }
                } else if zi == 8 || zi == 10 {
                    let (bval, hit) = if zi == 10 {
                        (contrast_curve(s.snare.max(s.high), 0.06, 1.30), s.snare.max(s.hihat * 0.85))
                    } else {
                        (contrast_curve(s.bass, 0.06, 1.30), s.kick)
                    };
                    let c_base = if zi == 10 && pal.len() >= 2 { pal[1] } else { pal[0] };
                    if s.active {
                        let amp = clamp01(bval * 1.05 + hit * 0.55);
                        let col = c_base.scale(amp).blend(highlight, clamp01(hit * 0.82 * (1.0 - u * 0.4)));
                        black_gate(col, 12)
                    } else {
                        c_base.scale(0.10)
                    }
                } else if zi == 4 {
                    let (c0, c1) = (pal[0], pal[1.min(pal.len() - 1)]);
                    let wave = (0.5 + 0.5 * (u * 5.0 - now_s * 3.33).sin()).powf(1.6);
                    let bri = if s.active {
                        clamp01(0.04 + contrast_curve(s.level, 0.05, 1.25) * 0.85 + s.kick * 0.45)
                    } else {
                        0.10
                    };
                    black_gate(c0.blend(c1, wave).scale(bri), 12)
                } else if (5..=7).contains(&zi) {
                    let c = pal[(zi - 5) % pal.len()];
                    if s.active {
                        let amp = clamp01(0.02 + contrast_curve(s.level, 0.05, 1.25) * 0.82 + s.snare * 0.55 + s.beat * 0.32);
                        black_gate(c.scale(amp).blend(highlight, clamp01(s.beat * 0.48)), 12)
                    } else {
                        c.scale(0.10)
                    }
                } else {
                    let (c, c2) = (pal[zi % pal.len()], pal[(zi + 1) % pal.len()]);
                    let bv = contrast_curve(s.bands[(zi + 2) % 8], 0.06, 1.32);
                    let phase = (0.5 + 0.5 * (u * std::f64::consts::PI * 2.0 + now_s * 4.54).sin()).powf(1.5);
                    if s.active {
                        let bri = clamp01(0.03 + bv * 0.90 + s.beat * 0.42);
                        let col = c.blend(c2, phase)
                            .scale(bri)
                            .blend(highlight, clamp01(s.hihat * 0.58 * phase));
                        black_gate(col, 12)
                    } else {
                        c.blend(c2, phase).scale(0.10)
                    }
                }
            })
            .collect();
        zone_arrays.insert(zi, buf);
    }
    zone_arrays
}

fn sync_peripherals(fleet: &Fleet, kbuf: Vec<Color>, pal: &[Color], s: MusicSample, now: Instant) -> HashMap<usize, Vec<Color>> {
    let hi = derive_bright_highlight(pal);
    sync_peripherals_with_highlight(fleet, kbuf, pal, hi, s, now)
}

fn theme_palette(idx: usize) -> Vec<Color> {
    MUSIC_THEMES[idx]
        .palette_hex
        .iter()
        .map(|h| Color::from_hex(h, Color::WHITE))
        .collect()
}

pub async fn run_music_effect(name: &str, cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) -> bool {
    match name {
        "music_spectrum" => run_music_spectrum(cancel, fleet).await,
        "music_bass_pulse" => run_music_bass_pulse(cancel, fleet).await,
        "music_neon_equalizer" => run_music_neon_equalizer(cancel, fleet).await,
        "music_vu_meter" => run_music_vu_meter(cancel, fleet).await,
        "music_concert_rhythm" => run_music_concert_rhythm(cancel, fleet).await,
        "music_synthwave_audio" => run_music_synthwave(cancel, fleet).await,
        "music_subwoofer_heat" => run_music_subwoofer(cancel, fleet).await,
        "music_frequency_rain" => run_music_freq_rain(cancel, fleet).await,
        "music_ambient_swell" => run_music_ambient_swell(cancel, fleet).await,
        "music_strobe_rave" => run_music_strobe_rave(cancel, fleet).await,
        "album_art_ambient" => run_album_art_ambient(cancel, fleet).await,
        "music_waterfall" => run_music_waterfall(cancel, fleet).await,
        _ => return false,
    }
    true
}

async fn run_album_art_ambient(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(10);
    let mut mods = ModifierDriver::new("album_art_ambient");
    let mut underlying = UnderlyingDynamicLayer::new("album_art_ambient");
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += (1.5 + s.level * 5.8 + s.kick * 3.2) * dt * mods.speed_mult();
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let rf = row as f64 / 5.0;
                    for col in 0..21usize {
                        let cf = col.min(19) as f64 / 19.0;
                        let band = contrast_curve(sample_col_band(&s, col), 0.08, 1.32);
                        let dist_c = ((cf - 0.5) * 1.8).hypot((rf - 0.5) * 1.2);
                        let w1 = 0.5 + 0.5 * (cf * 3.4 - t * 0.95 + rf * 1.8).sin();
                        let w2 = (0.5 + 0.5 * (dist_c * 5.5 - t * 1.3 - s.kick * 2.4).cos()).powf(1.8);
                        let mut c = pal[0].blend(pal[1], w1).blend(pal[2], w2 * 0.68);
                        if s.active {
                            let ripple = (-((dist_c * 4.0) - (t * 2.4).rem_euclid(3.8)).powi(2) * 5.5).exp() * s.kick;
                            let energy = contrast_curve(band * 0.72 + w2 * 0.40 + ripple * 0.65, 0.14, 1.40);
                            c = Color::BLACK.blend(c, energy);
                            if ripple > 0.25 {
                                c = c.blend(Color::WHITE, clamp01(ripple * 0.55));
                            }
                            if s.hihat > 0.36 && row == 0 {
                                c = c.blend(Color::WHITE, clamp01(s.hihat * 0.68));
                            }
                        } else {
                            let idle = contrast_curve(w2 * 0.55, 0.26, 2.0);
                            c = c.scale(idle * 0.48);
                        }
                        kbuf[row * 21 + col] = black_gate(c, 12);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays(&zones);
                wait = next_music_wait(s.active, &mut last_active, now, mods.is_active() || underlying.has_active_tail());
            }
        }
    }
}

async fn run_music_spectrum(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(0);
    let mut mods = ModifierDriver::new("music_spectrum");
    let mut underlying = UnderlyingDynamicLayer::new("music_spectrum");
    let mut peaks = [0.0f64; 21];
    let mut peak_vel = [0.0f64; 21];
    let mut peak_hold = [Instant::now(); 21];
    let mut prev_b = [0.0f64; 21];
    let mut standby = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let sc = get_live_spectrum_colors(&def_pal, s, now);
                standby += 2.8 * dt * mods.speed_mult();
                let mut bar_heights = [0.0f64; 21];
                for col in 0..21usize {
                    let bv = sample_col_band(&s, col);
                    let flux = (bv - prev_b[col]).max(0.0);
                    prev_b[col] = bv;
                    bar_heights[col] = if s.active {
                        (contrast_curve(bv, 0.05, 1.25) * 6.0 + flux * 1.4).clamp(0.0, 6.0)
                    } else {
                        0.0
                    };
                }
                step_gravity_peaks(&bar_heights, &mut peaks, &mut peak_vel, &mut peak_hold, now, dt, 135, 15.5);

                let kbuf = render_music_spectrum_frame(s, &bar_heights, &peaks, &sc, standby);
                let mut zones = sync_peripherals_with_highlight(&fleet, kbuf, &sc.pal, sc.highlight, s, now);
                underlying.composite_onto_zones(&mut zones, standby, s);
                mods.apply_to_zones(&mut zones, standby);
                fleet.set_zone_led_arrays_reactive(&zones);
                let tail = peaks.iter().any(|&p| p > 0.05) || mods.is_active() || underlying.has_active_tail();
                wait = next_music_wait(s.active, &mut last_active, now, tail);
            }
        }
    }
}

/// 10x sub-pixel oversampled 20-band spectral audio waterfall cascading cleanly down all 6 rows.
async fn run_music_waterfall(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(11);
    let mut mods = ModifierDriver::new("music_waterfall");
    let mut underlying = UnderlyingDynamicLayer::new("music_waterfall");
    let mut energy = [[0.0f64; WATERFALL_ROWS]; 21];
    let mut crest = [[0.0f64; WATERFALL_ROWS]; 21];
    let mut prev_b = [0.0f64; 21];
    let mut splash = [0.0f64; 21];
    let mut scroll_acc = 0.0f64;
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let sc = get_live_spectrum_colors(&def_pal, s, now);
                t += dt * mods.speed_mult();

                let step_scale = (dt / (MUSIC_INTERVAL_MS as f64 / 1000.0)) * mods.speed_mult().abs().clamp(0.35, 2.4);
                let step_rate = if s.active {
                    (0.105 + s.level * 0.095 + s.beat * 0.085) * WATERFALL_SUB as f64 * step_scale
                } else {
                    0.045 * WATERFALL_SUB as f64 * step_scale
                };
                scroll_acc += step_rate;

                let mut col_raw = [0.0f64; 21];
                let mut col_crest = [0.0f64; 21];
                for col in 0..21usize {
                    let bv = sample_col_band(&s, col);
                    let flux = (bv - prev_b[col]).max(0.0);
                    prev_b[col] = bv;
                    if s.active {
                        let drum_boost = if col < 6 {
                            s.kick * 0.42
                        } else if col < 14 {
                            s.snare * 0.38
                        } else {
                            s.hihat * 0.45
                        };
                        col_raw[col] = clamp01(contrast_curve(bv, 0.07, 1.35) + flux * 0.80 + drum_boost * 0.42);
                        col_crest[col] = clamp01(flux * 3.0 + drum_boost * 0.90);
                    } else {
                        let idle = (0.5 + 0.5 * (t * 1.4 - col as f64 * 0.35).sin()).powf(5.0);
                        col_raw[col] = if idle > 0.40 { idle * 0.28 } else { 0.0 };
                        col_crest[col] = 0.0;
                    }
                }

                let splash_decay = 0.80f64.powf(step_scale);
                for sp in splash.iter_mut() {
                    *sp *= splash_decay;
                }

                while scroll_acc >= 1.0 {
                    scroll_acc -= 1.0;
                    let impact_y = 5 * WATERFALL_SUB;
                    for col in 0..21usize {
                        let crossing = crest[col][impact_y] * 0.65 + energy[col][impact_y] * 0.35;
                        if crossing > 0.36 {
                            let bump = clamp01((crossing - 0.28) * 1.25);
                            splash[col] = splash[col].max(bump);
                            if col > 0 {
                                splash[col - 1] = splash[col - 1].max(bump * 0.42);
                            }
                            if col < 20 {
                                splash[col + 1] = splash[col + 1].max(bump * 0.42);
                            }
                        }
                        for y in (1..WATERFALL_ROWS).rev() {
                            energy[col][y] = energy[col][y - 1] * 0.990;
                            crest[col][y] = crest[col][y - 1] * 0.980;
                        }
                        let left = col_raw[col.saturating_sub(1)];
                        let right = col_raw[(col + 1).min(20)];
                        energy[col][0] = clamp01(col_raw[col] * 0.86 + (left + right) * 0.07);
                        crest[col][0] = col_crest[col];
                    }
                }

                let mut kbuf = vec![Color::BLACK; 126];
                for col in 0..21usize {
                    let ci = col.min(19);
                    let base_c = sc.col_base[ci];
                    let foam_c = sc.col_top[ci].blend(sc.highlight, 0.55);

                    for row in 0..6usize {
                        let draw_row = if mods.speed_mult() < 0.0 { 5 - row } else { row };
                        let center = draw_row * WATERFALL_SUB + 4;
                        let (mut e_sum, mut c_sum, mut w_sum) = (0.0, 0.0, 0.0);
                        let lo = center.saturating_sub(5);
                        let hi = (center + 5).min(WATERFALL_ROWS - 1);
                        for y in lo..=hi {
                            let d = (y as f64 - center as f64) / 3.0;
                            let w = (-d * d).exp();
                            e_sum += energy[col][y] * w;
                            c_sum += crest[col][y] * w;
                            w_sum += w;
                        }
                        let val = (e_sum / w_sum).clamp(0.0, 1.0);
                        let cr = (c_sum / w_sum).clamp(0.0, 1.0);

                        let mut px = if val < 0.13 {
                            Color::BLACK
                        } else {
                            let norm = ((val - 0.13) / 0.87).clamp(0.0, 1.0).powf(1.38);
                            let mut c = base_c.scale(norm);
                            if val > 0.56 {
                                c = c.blend(foam_c, ((val - 0.56) / 0.44) * 0.68);
                            }
                            if cr > 0.20 {
                                c = c.blend(Color::WHITE, clamp01(((cr - 0.20) / 0.80) * 0.92));
                            }
                            c
                        };

                        if draw_row == 5 && splash[col] > 0.08 {
                            let mist = foam_c.blend(Color::WHITE, 0.55);
                            px = px.blend(mist, clamp01(splash[col] * 0.86));
                        }
                        kbuf[row * 21 + col] = black_gate(px, 12);
                    }
                }
                let mut zones = sync_peripherals_with_highlight(&fleet, kbuf, &sc.pal, sc.highlight, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays_reactive(&zones);
                let tail = splash.iter().any(|&v| v > 0.06) || mods.is_active() || underlying.has_active_tail();
                wait = next_music_wait(s.active, &mut last_active, now, tail);
            }
        }
    }
}

async fn run_music_bass_pulse(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(1);
    let mut mods = ModifierDriver::new("music_bass_pulse");
    let mut underlying = UnderlyingDynamicLayer::new("music_bass_pulse");
    let mut rings: Vec<(Instant, f64, usize)> = Vec::new();
    let mut last_kick = Instant::now() - Duration::from_secs(1);
    let mut prev_kick = 0.0f64;
    let mut ring_idx = 0usize;
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += (1.8 + s.level * 5.0) * dt * mods.speed_mult();
                if (s.kick - prev_kick > 0.12 || s.beat > 0.54) && now.duration_since(last_kick) > Duration::from_millis(120) {
                    rings.push((now, clamp01(s.kick.max(s.beat)), ring_idx % 3));
                    ring_idx += 1;
                    last_kick = now;
                }
                prev_kick = s.kick;
                rings.retain(|r| now.duration_since(r.0) < Duration::from_millis(680));
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    for col in 0..21usize {
                        let dist = ((col as f64 - 9.5) * 0.78).hypot((row as f64 - 2.5) * 1.35);
                        let idx = row * 21 + col;
                        if !s.active && rings.is_empty() {
                            let pulse = (-(dist * 0.55).powi(2)).exp() * (0.5 + 0.5 * (t * 2.0).sin()).powf(3.0);
                            kbuf[idx] = if pulse > 0.25 { black_gate(pal[0].scale(pulse * 0.45), 14) } else { Color::BLACK };
                            continue;
                        }
                        let core_r = 1.2 + s.bass.powf(1.35) * 6.8 + s.kick * 3.4;
                        let core_w = (-(dist / core_r).powf(2.4)).exp();
                        let core_amp = contrast_curve(core_w * (0.35 + s.bass * 0.75 + s.kick * 0.55), 0.12, 1.35);
                        let mut c = Color::BLACK.blend(pal[1].blend(pal[0], core_w), core_amp);
                        if s.snare > 0.32 && dist < 3.4 {
                            let sw = (1.0 - dist / 3.4).powf(1.6) * s.snare;
                            c = c.blend(Color::WHITE, clamp01(sw * 0.90));
                        }
                        for &(born, power, ci) in &rings {
                            let age = now.duration_since(born).as_secs_f64();
                            let bd = (dist - age * 23.0).abs();
                            if bd < 1.65 {
                                let crest = (1.0 - bd / 1.65).powf(1.3) * power * (1.0 - age / 0.68).max(0.0);
                                let mut rc = pal[ci % pal.len()];
                                if bd < 0.55 { rc = rc.blend(Color::WHITE, 0.78); }
                                c = c.blend(rc, clamp01(crest * 1.25));
                            }
                        }
                        if s.hihat > 0.38 && (col == 0 || col == 19 || col == 20 || row == 0) {
                            c = c.blend(pal[2].blend(Color::WHITE, 0.35), clamp01(s.hihat * 0.80));
                        }
                        kbuf[idx] = black_gate(c, 14);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays_reactive(&zones);
                wait = next_music_wait(s.active, &mut last_active, now, !rings.is_empty() || mods.is_active() || underlying.has_active_tail());
            }
        }
    }
}

async fn run_music_neon_equalizer(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(2);
    let mut mods = ModifierDriver::new("music_neon_equalizer");
    let mut underlying = UnderlyingDynamicLayer::new("music_neon_equalizer");
    let mut col_peaks = [0.0f64; 21];
    let mut peak_vel = [0.0f64; 21];
    let mut peak_hold = [Instant::now(); 21];
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += 2.5 * dt * mods.speed_mult();
                let mut heights = [0.0f64; 21];
                for col in 0..21usize {
                    let mirror_col = if col >= 20 { 19 } else { col };
                    let pair_idx = if mirror_col >= 10 { (19 - mirror_col) * 2 + 1 } else { mirror_col * 2 };
                    let bv = s.bands20[pair_idx.min(19)];
                    let center_dist = (mirror_col as f64 - 9.5).abs();
                    heights[col] = if s.active {
                        (contrast_curve(bv, 0.06, 1.32) * 6.0 + s.snare.powf(1.1) * 1.15 * (1.0 - center_dist / 4.2).max(0.0)).clamp(0.0, 6.0)
                    } else {
                        0.0
                    };
                }
                step_gravity_peaks(&heights, &mut col_peaks, &mut peak_vel, &mut peak_hold, now, dt, 120, 16.0);

                let mut kbuf = vec![Color::BLACK; 126];
                for col in 0..21usize {
                    let mirror_col = if col >= 20 { 19 } else { col };
                    let mut bar_base = pal[0].blend(pal[1], (mirror_col as f64 * 0.075 + t * 0.25).rem_euclid(1.0));
                    if (mirror_col as f64 - 9.5).abs() <= 2.6 {
                        bar_base = bar_base.blend(pal[2], 0.62);
                    }
                    let bar_h = heights[col];
                    for row in 0..6usize {
                        let from_bot = (5 - row) as f64;
                        let idx = row * 21 + col;
                        if !s.active {
                            if row == 5 {
                                let sweep = (0.5 + 0.5 * (t + col as f64 * 0.35).sin()).powf(5.0);
                                if sweep > 0.35 {
                                    kbuf[idx] = black_gate(pal[0].scale(sweep * 0.42), 12);
                                }
                            }
                            continue;
                        }
                        let mut c = Color::BLACK;
                        if bar_h > from_bot {
                            let fill = clamp01(bar_h - from_bot).powf(1.50);
                            let mut cbar = bar_base.scale(0.75).blend(pal[2], (from_bot / 5.0).powf(1.15) * 0.80);
                            if bar_h - from_bot < 0.85 {
                                cbar = cbar.blend(Color::WHITE, clamp01((0.35 + s.beat * 0.48) * fill));
                            }
                            c = c.blend(cbar, fill);
                        }
                        if col_peaks[col] > 0.35 && (col_peaks[col].min(5.55) - (from_bot + 0.5)).abs() < 0.44 {
                            c = c.blend(Color::WHITE, 0.96);
                        }
                        kbuf[idx] = black_gate(c, 12);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays_reactive(&zones);
                let tail = col_peaks.iter().any(|&p| p > 0.05) || mods.is_active() || underlying.has_active_tail();
                wait = next_music_wait(s.active, &mut last_active, now, tail);
            }
        }
    }
}

async fn run_music_vu_meter(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(3);
    let mut mods = ModifierDriver::new("music_vu_meter");
    let mut underlying = UnderlyingDynamicLayer::new("music_vu_meter");
    let (mut ph_l, mut ph_r) = (0.0f64, 0.0f64);
    let (mut vel_l, mut vel_r) = (0.0f64, 0.0f64);
    let (mut at_l, mut at_r) = (Instant::now(), Instant::now());
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                t += dt * mods.speed_mult();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                let col_low = if s.active {
                    contrast_curve(s.level * 0.72 + s.bass * 0.48 + s.kick * 0.35, 0.06, 1.25) * 20.0
                } else {
                    0.0
                };
                let col_high = if s.active {
                    contrast_curve(s.level * 0.72 + (s.mid + s.high) * 0.35 + s.snare * 0.32, 0.06, 1.25) * 20.0
                } else {
                    0.0
                };
                let cur = [col_low, col_high];
                let mut pks = [ph_l, ph_r];
                let mut vels = [vel_l, vel_r];
                let mut holds = [at_l, at_r];
                step_gravity_peaks(&cur, &mut pks, &mut vels, &mut holds, now, dt, 180, 32.0);
                ph_l = pks[0]; ph_r = pks[1];
                vel_l = vels[0]; vel_r = vels[1];
                at_l = holds[0]; at_r = holds[1];

                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let (bar_c, hold) = if row >= 3 { (col_high, ph_r) } else { (col_low, ph_l) };
                    for col in 0..21usize {
                        let mapped_col = col.min(19);
                        let seg = if mapped_col < 12 { pal[0] } else if mapped_col < 16 { pal[1] } else { pal[2] };
                        let idx = row * 21 + col;
                        if !s.active && hold <= 0.8 {
                            continue;
                        }
                        let cf = mapped_col as f64;
                        let mut c = Color::BLACK;
                        if bar_c > cf {
                            let fill = clamp01(bar_c - cf).powf(1.45);
                            let mut sc = seg;
                            if mapped_col >= 16 {
                                sc = sc.blend(Color::WHITE, clamp01(0.28 + s.beat * 0.42));
                            }
                            c = c.blend(sc, fill);
                        }
                        if hold > 0.8 && (hold - (cf + 0.5)).abs() < 0.62 {
                            c = c.blend(Color::WHITE, 0.96);
                        }
                        kbuf[idx] = black_gate(c, 12);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays_reactive(&zones);
                let tail = ph_l > 0.2 || ph_r > 0.2 || mods.is_active() || underlying.has_active_tail();
                wait = next_music_wait(s.active, &mut last_active, now, tail);
            }
        }
    }
}

async fn run_music_concert_rhythm(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(4);
    let mut mods = ModifierDriver::new("music_concert_rhythm");
    let mut underlying = UnderlyingDynamicLayer::new("music_concert_rhythm");
    let mut rng = StdRng::from_entropy();
    let mut sparkles = [0.0f64; 126];
    let mut sweep = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                let step_scale = dt / (MUSIC_INTERVAL_MS as f64 / 1000.0);
                sweep += (2.8 + s.level * 9.0 + s.beat * 5.8) * dt * mods.speed_mult();
                let sp_decay = 0.72f64.powf(step_scale);
                for v in sparkles.iter_mut() { *v *= sp_decay; }
                if s.hihat > 0.30 {
                    for _ in 0..(2 + (s.hihat * 8.0) as usize) {
                        sparkles[rng.gen_range(0..42)] = clamp01(0.75 + 0.35 * s.hihat);
                    }
                }
                let beam1_x = 9.5 + 8.8 * sweep.sin();
                let beam2_x = 9.5 + 8.8 * (sweep * 1.17 + 1.5).cos();
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let rf = row as f64;
                    for col in 0..21usize {
                        let cf = col as f64;
                        let idx = row * 21 + col;
                        if !s.active {
                            let cw = 1.05 + rf * 0.42;
                            let b1 = (-((cf - beam1_x).powi(2)) / (cw * cw)).exp().powf(2.0);
                            kbuf[idx] = if b1 > 0.25 { black_gate(pal[0].scale(b1 * 0.38), 14) } else { Color::BLACK };
                            continue;
                        }
                        let cw = 1.05 + rf * 0.42;
                        let b1 = (-((cf - beam1_x).powi(2)) / (cw * cw)).exp().powf(1.4);
                        let b2 = (-((cf - beam2_x).powi(2)) / (cw * cw)).exp().powf(1.4);
                        let mut c = Color::BLACK
                            .blend(pal[0], clamp01(b1 * (0.45 + s.mid * 0.75)))
                            .blend(pal[1], clamp01(b2 * (0.45 + s.bass * 0.75)));
                        if row >= 4 && s.kick > 0.22 {
                            c = c.blend(pal[1].blend(Color::WHITE, 0.25), clamp01(s.kick * 0.98 * ((row - 3) as f64 * 0.52)));
                        }
                        let cdist = (cf - 9.5).hypot((rf - 2.5) * 2.0);
                        if s.snare > 0.26 && cdist < 6.0 {
                            let blind = (1.0 - cdist / 6.0).powf(1.4) * s.snare;
                            c = c.blend(pal[2].blend(Color::WHITE, 0.55), clamp01(blind * 1.10));
                        }
                        if sparkles[idx] > 0.08 {
                            c = c.blend(pal[2].blend(Color::WHITE, 0.65), clamp01(sparkles[idx]));
                        }
                        kbuf[idx] = black_gate(c, 14);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, sweep, s);
                mods.apply_to_zones(&mut zones, sweep);
                fleet.set_zone_led_arrays_reactive(&zones);
                let tail = sparkles.iter().any(|&v| v > 0.08) || mods.is_active() || underlying.has_active_tail();
                wait = next_music_wait(s.active, &mut last_active, now, tail);
            }
        }
    }
}

async fn run_music_synthwave(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(5);
    let mut mods = ModifierDriver::new("music_synthwave_audio");
    let mut underlying = UnderlyingDynamicLayer::new("music_synthwave_audio");
    let mut scroll_z = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                scroll_z += (2.2 + s.level * 11.2 + s.kick * 7.8) * dt * mods.speed_mult();
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    for col in 0..21usize {
                        let cf = col as f64;
                        let band = contrast_curve(sample_col_band(&s, col), 0.08, 1.30);
                        let px = if row <= 2 {
                            let sun_d = (cf - 9.5).hypot(row as f64 - 1.4);
                            let sun_r = 1.8 + s.kick.powf(1.2) * 3.0 + s.bass * 1.4;
                            if sun_d < sun_r {
                                if row == 2 && (scroll_z * 2.0).rem_euclid(2.0) > 1.05 {
                                    Color::BLACK
                                } else {
                                    let edge = clamp01(1.0 - sun_d / sun_r).powf(0.6);
                                    let sc = pal[2].blend(pal[0], clamp01(row as f64 / 2.2));
                                    sc.blend(Color::WHITE, clamp01(s.kick * 0.45 * edge)).scale(clamp01(0.50 + s.level * 0.50 + s.beat * 0.30))
                                }
                            } else {
                                let mut sky = Color::BLACK;
                                if s.active && band > 0.10 {
                                    sky = pal[3].blend(pal[0], 0.35).scale(band);
                                }
                                if s.hihat > 0.36 && col % 3 == 0 && row == 0 {
                                    sky = sky.blend(pal[1].blend(Color::WHITE, 0.45), clamp01(s.hihat * 0.88));
                                }
                                sky
                            }
                        } else {
                            let pz = (row - 2) as f64 * 1.4;
                            let gp = (0.5 + 0.5 * (pz * 2.8 - scroll_z * 2.2).sin()).powf(2.5);
                            let vl = (((cf - 9.5).abs() * 0.75 / (pz * 0.5 + 0.4)).rem_euclid(1.0) - 0.5).abs();
                            let lm = clamp01(1.0 - vl * 3.4).powf(2.2);
                            let mut c = Color::BLACK;
                            if s.active {
                                let grid_e = contrast_curve((gp * 0.58 + lm * 0.55) * (0.25 + band * 0.88 + s.kick * 0.55), 0.14, 1.30);
                                c = c.blend(pal[1], grid_e);
                                if s.snare > 0.30 && row == 5 {
                                    c = c.blend(pal[0].blend(Color::WHITE, 0.45), clamp01(s.snare * 0.90));
                                }
                            }
                            c
                        };
                        kbuf[row * 21 + col] = black_gate(px, 14);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, scroll_z, s);
                mods.apply_to_zones(&mut zones, scroll_z);
                fleet.set_zone_led_arrays_reactive(&zones);
                wait = next_music_wait(s.active, &mut last_active, now, mods.is_active() || underlying.has_active_tail());
            }
        }
    }
}

async fn run_music_subwoofer(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(6);
    let mut mods = ModifierDriver::new("music_subwoofer_heat");
    let mut underlying = UnderlyingDynamicLayer::new("music_subwoofer_heat");
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += (3.0 + s.level * 9.0 + s.kick * 6.5) * dt * mods.speed_mult();
                let mut kbuf = vec![Color::BLACK; 126];
                for col in 0..21usize {
                    let cf = col as f64;
                    let cb = sample_col_band(&s, col / 2);
                    let flame_h = contrast_curve(s.kick * 0.60 + s.bass * 0.45 + cb * 0.35, 0.08, 1.35) * 6.4
                        + 0.75 * (cf * 0.6 - t * 2.4).sin() * s.level;
                    for row in 0..6usize {
                        let fb = (5 - row) as f64;
                        let idx = row * 21 + col;
                        if !s.active {
                            let ember = (1.0 - fb * 0.38).max(0.0) * (0.5 + 0.5 * (t * 0.7 + cf * 0.25).sin()).powf(3.0);
                            kbuf[idx] = if ember > 0.28 { black_gate(pal[0].scale(ember * 0.42), 14) } else { Color::BLACK };
                            continue;
                        }
                        let raw_heat = clamp01((flame_h - fb + 0.55) / 2.8);
                        let heat = raw_heat.powf(1.35);
                        let mut c = Color::BLACK;
                        if heat > 0.72 {
                            c = pal[2].blend(Color::new(255, 255, 240), ((heat - 0.72) / 0.28) * clamp01(0.55 + s.beat * 0.45));
                        } else if heat > 0.34 {
                            c = pal[1].blend(pal[2], (heat - 0.34) / 0.38);
                        } else if heat > 0.08 {
                            c = pal[0].blend(pal[1], (heat - 0.08) / 0.26).scale(((heat - 0.08) / 0.26).max(0.25));
                        }
                        if s.snare > 0.38 && row == 0 {
                            c = c.blend(pal[2].blend(Color::WHITE, 0.55), clamp01(s.snare * 0.88));
                        }
                        kbuf[idx] = black_gate(c, 14);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays_reactive(&zones);
                wait = next_music_wait(s.active, &mut last_active, now, mods.is_active() || underlying.has_active_tail());
            }
        }
    }
}

#[derive(Clone, Copy)]
struct RainDrop {
    y: f64,
    vy: f64,
    energy: f64,
    flash: f64,
}

async fn run_music_freq_rain(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(7);
    let mut mods = ModifierDriver::new("music_frequency_rain");
    let mut underlying = UnderlyingDynamicLayer::new("music_frequency_rain");
    let mut drops: [Vec<RainDrop>; 21] = std::array::from_fn(|_| Vec::with_capacity(4));
    let mut splash = [0.0f64; 21];
    let mut cooldown = [0.0f64; 21];
    let mut prev_b = [0.0f64; 21];
    let mut idle_cd = 0.0f64;
    let mut rng = StdRng::from_entropy();
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                t += dt * mods.speed_mult();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);

                let step_scale = dt / (MUSIC_INTERVAL_MS as f64 / 1000.0);
                let sp_decay = 0.76f64.powf(step_scale);
                for sp in splash.iter_mut() {
                    *sp *= sp_decay;
                }
                idle_cd = (idle_cd - dt).max(0.0);

                if !s.active && idle_cd <= 0.0 {
                    let rc = rng.gen_range(0..21usize);
                    if drops[rc].len() < 2 {
                        drops[rc].push(RainDrop {
                            y: -0.4,
                            vy: 3.2 + rng.r#gen::<f64>() * 1.8,
                            energy: 0.48,
                            flash: 0.25,
                        });
                    }
                    idle_cd = 0.22;
                }

                let mut any_drops = false;
                for col in 0..21usize {
                    let bv = sample_col_band(&s, col);
                    let flux = (bv - prev_b[col]).max(0.0);
                    prev_b[col] = bv;
                    cooldown[col] = (cooldown[col] - dt).max(0.0);

                    let role_hit = if col < 6 {
                        s.kick * 0.90
                    } else if col < 14 {
                        s.snare * 0.90
                    } else {
                        s.hihat * 0.95
                    };
                    let fire_cond = s.active
                        && cooldown[col] <= 0.0
                        && drops[col].len() < 4
                        && (flux > 0.04
                            || (bv > 0.50 && rng.r#gen::<f64>() < bv * 0.38)
                            || (role_hit > 0.42 && rng.r#gen::<f64>() < 0.62));
                    if fire_cond {
                        let e = clamp01(0.60 + contrast_curve(bv, 0.05, 1.2) * 0.50 + flux * 1.8 + role_hit * 0.30);
                        drops[col].push(RainDrop {
                            y: -0.35,
                            vy: 5.5 + e * 5.8 + s.beat * 2.5,
                            energy: e,
                            flash: clamp01(flux * 2.8 + s.beat * 0.6),
                        });
                        cooldown[col] = 0.095;
                    }

                    let mut landed = false;
                    let mut peak_e = 0.0f64;
                    let fl_decay = 0.88f64.powf(step_scale);
                    for d in drops[col].iter_mut() {
                        let prev_y = d.y;
                        d.y += d.vy * dt * mods.speed_mult().abs().clamp(0.35, 2.4);
                        d.flash *= fl_decay;
                        if prev_y < 5.15 && d.y >= 5.15 {
                            landed = true;
                            peak_e = peak_e.max(d.energy);
                        }
                    }
                    if landed {
                        splash[col] = splash[col].max(peak_e);
                        if col > 0 { splash[col - 1] = splash[col - 1].max(peak_e * 0.42); }
                        if col < 20 { splash[col + 1] = splash[col + 1].max(peak_e * 0.42); }
                    }
                    drops[col].retain(|d| d.y <= 7.8);
                    if !drops[col].is_empty() {
                        any_drops = true;
                    }
                }

                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let draw_row = if mods.speed_mult() < 0.0 { 5 - row } else { row };
                    let rf = draw_row as f64;
                    for col in 0..21usize {
                        let cf = col.min(19) as f64 / 19.0;
                        let mut cp = pal[2].blend(pal[0], cf);
                        if (7..14).contains(&col) {
                            cp = cp.blend(pal[1], 0.58);
                        }
                        let mut val = 0.0f64;
                        let mut head_hot = 0.0f64;
                        for d in &drops[col] {
                            let dy = rf - d.y;
                            let head = (-((dy * dy) / 0.18)).exp();
                            let tail = if dy < 0.0 && dy > -2.5 {
                                (dy * 1.55).exp() * 0.70
                            } else {
                                0.0
                            };
                            let contrib = head.max(tail) * d.energy;
                            val = val.max(contrib);
                            head_hot = head_hot.max(head * (0.72 + d.flash * 0.40));
                        }

                        let mut px = if val > 0.08 {
                            let c = cp.scale(clamp01(val).powf(1.20));
                            if head_hot > 0.32 {
                                c.blend(Color::WHITE, clamp01(((head_hot - 0.32) / 0.68) * 0.94))
                            } else {
                                c
                            }
                        } else {
                            Color::BLACK
                        };

                        if draw_row == 5 && splash[col] > 0.08 {
                            px = px.blend(pal[3].blend(Color::WHITE, 0.55), clamp01(splash[col] * 0.88));
                        }
                        kbuf[row * 21 + col] = black_gate(px, 12);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays_reactive(&zones);
                wait = next_music_wait(s.active, &mut last_active, now, (any_drops && s.active) || mods.is_active() || underlying.has_active_tail());
            }
        }
    }
}

async fn run_music_ambient_swell(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(8);
    let mut mods = ModifierDriver::new("music_ambient_swell");
    let mut underlying = UnderlyingDynamicLayer::new("music_ambient_swell");
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += (1.3 + s.level * 4.2) * dt * mods.speed_mult();
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let rf = row as f64 / 5.0;
                    for col in 0..21usize {
                        let cf = col.min(19) as f64 / 19.0;
                        let band = contrast_curve(sample_col_band(&s, col), 0.08, 1.32);
                        let aurora = (0.5 + 0.5 * (cf * 4.2 + t * 1.1 + (rf * 3.0 - t * 0.7).cos() * 1.4).sin()).powf(1.6);
                        let mut c = pal[0].blend(pal[1], aurora).blend(pal[2], clamp01(s.high * 0.85 * (1.0 - rf * 0.5)));
                        let px = if s.active {
                            let mix = contrast_curve(aurora * (0.35 + band * 0.85) + s.kick * 0.22 * (1.0 - (cf - 0.5).abs() * 1.4), 0.16, 1.45);
                            if s.hihat > 0.38 && row <= 1 {
                                c = c.blend(Color::WHITE, clamp01(s.hihat * 0.65 * (1.0 - rf)));
                            }
                            Color::BLACK.blend(c, mix)
                        } else {
                            let idle = contrast_curve(aurora * 0.60, 0.28, 2.0);
                            c.scale(idle * 0.44)
                        };
                        kbuf[row * 21 + col] = black_gate(px, 12);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays(&zones);
                wait = next_music_wait(s.active, &mut last_active, now, mods.is_active() || underlying.has_active_tail());
            }
        }
    }
}

async fn run_music_strobe_rave(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(9);
    let mut mods = ModifierDriver::new("music_strobe_rave");
    let mut underlying = UnderlyingDynamicLayer::new("music_strobe_rave");
    let mut color_step = 0usize;
    let mut last_kick = Instant::now() - Duration::from_secs(1);
    let mut last_snare = Instant::now() - Duration::from_secs(1);
    let (mut kick_flash, mut snare_flash) = (0.0f64, 0.0f64);
    let mut rng = StdRng::from_entropy();
    let mut t = 0.0f64;
    let mut last_tick = Instant::now();
    let mut last_active = Instant::now() - Duration::from_secs(5);
    let mut wait = Duration::from_millis(MUSIC_IDLE_INTERVAL_MS);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(wait) => {
                let now = Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                underlying.sync_theme(&mut mods);
                mods.step(dt);
                t += dt * mods.speed_mult();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                let step_scale = dt / (MUSIC_INTERVAL_MS as f64 / 1000.0);
                kick_flash *= 0.62f64.powf(step_scale);
                snare_flash *= 0.58f64.powf(step_scale);
                if s.kick > 0.36 && now.duration_since(last_kick) > Duration::from_millis(120) {
                    kick_flash = clamp01(0.68 + s.kick * 0.48);
                    color_step = (color_step + 1) % pal.len();
                    last_kick = now;
                }
                if s.snare > 0.36 && now.duration_since(last_snare) > Duration::from_millis(130) {
                    snare_flash = clamp01(0.75 + s.snare * 0.45);
                    last_snare = now;
                }
                let primary = pal[color_step % pal.len()];
                let secondary = pal[(color_step + 1) % pal.len()];
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    for col in 0..21usize {
                        let idx = row * 21 + col;
                        if !s.active && kick_flash < 0.05 && snare_flash < 0.05 {
                            continue;
                        }
                        let band = contrast_curve(sample_col_band(&s, col), 0.16, 1.55);
                        let mut c = if band > 0.0 {
                            pal[(color_step + 3) % pal.len()].blend(primary, 0.35).scale(band * 0.58)
                        } else {
                            Color::BLACK
                        };
                        if kick_flash > 0.06 && (col < 6 || col > 13 || row >= 4) {
                            c = c.blend(primary, clamp01(kick_flash));
                        }
                        if snare_flash > 0.06 && (5..=14).contains(&col) {
                            c = c.blend(Color::new(255, 252, 240), clamp01(snare_flash));
                        }
                        if s.hihat > 0.38 && rng.r#gen::<f64>() < s.hihat * 0.28 {
                            c = c.blend(secondary.blend(Color::WHITE, 0.35), 0.96);
                        }
                        kbuf[idx] = black_gate(c, 14);
                    }
                }
                let mut zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                underlying.composite_onto_zones(&mut zones, t, s);
                mods.apply_to_zones(&mut zones, t);
                fleet.set_zone_led_arrays_reactive(&zones);
                let tail = kick_flash > 0.05 || snare_flash > 0.05 || mods.is_active() || underlying.has_active_tail();
                wait = next_music_wait(s.active, &mut last_active, now, tail);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn music_spectrum_uses_20_column_album_art_without_dark_top_fade() {
        let mut col_base = [Color::BLACK; 20];
        let mut col_top = [Color::BLACK; 20];
        for c in 0..20 {
            if c < 10 {
                col_base[c] = Color::new(250, 40, 40);
                col_top[c] = Color::new(255, 190, 40);
            } else {
                col_base[c] = Color::new(25, 190, 255);
                col_top[c] = Color::new(140, 240, 255);
            }
        }
        let sc = SpectrumColorFrame {
            col_base,
            col_top,
            highlight: Color::new(255, 220, 60),
            pal: [Color::new(250, 40, 40), Color::new(25, 190, 255), Color::new(255, 220, 60), Color::new(16, 24, 40)],
        };
        let s = MusicSample {
            level: 0.9,
            beat: 0.7,
            kick: 0.6,
            snare: 0.4,
            hihat: 0.3,
            bass: 0.8,
            mid: 0.7,
            high: 0.6,
            bands: [0.9; 8],
            bands20: [0.95; 20],
            active: true,
        };
        let heights = [6.0; 21];
        let peaks = [5.8; 21];
        let frame = render_music_spectrum_frame(s, &heights, &peaks, &sc, 0.5);
        assert_eq!(frame.len(), 126);
        let left_top = frame[0];
        let right_top = frame[19];
        assert!(left_top.r > 180 && left_top.g > 120, "left top must stay bright warm cover hue: {:?}", left_top);
        assert!(right_top.b > 180 && right_top.g > 160, "right top must stay bright cyan cover hue: {:?}", right_top);
        assert_ne!(frame[5 * 21], frame[5 * 21 + 19], "bottom row must keep distinct 20-col cover hues");
    }

    #[test]
    fn expand_narrow_spectrum_diversifies_flat_two_tone_cover_and_preserves_rainbow() {
        let mut flat = SpectrumColorFrame {
            col_base: std::array::from_fn(|c| {
                if c < 3 { Color::from_hex("3A41AF", Color::BLACK) } else { Color::from_hex("AF433D", Color::BLACK) }
            }),
            col_top: std::array::from_fn(|_| Color::from_hex("D7747E", Color::BLACK)),
            highlight: Color::from_hex("AF524F", Color::BLACK),
            pal: [
                Color::from_hex("AF433D", Color::BLACK),
                Color::from_hex("B03B38", Color::BLACK),
                Color::from_hex("AF524F", Color::BLACK),
                Color::from_hex("08080A", Color::BLACK),
            ],
        };
        let hue_spread = |cols: &[Color; 20]| -> f64 {
            let (mut sx, mut sy, mut sw) = (0.0, 0.0, 0.0);
            for col in cols {
                let (h, s, v) = col.to_hsv_unit();
                let w = 0.15 + s * s * v;
                let a = h * std::f64::consts::TAU;
                sx += a.cos() * w;
                sy += a.sin() * w;
                sw += w;
            }
            1.0 - ((sx * sx + sy * sy).sqrt() / sw)
        };
        let before = hue_spread(&flat.col_base);
        expand_narrow_spectrum_frame(&mut flat);
        let after = hue_spread(&flat.col_base);
        assert!(after > before + 0.10, "expected hue spread increase: before={before:.3}, after={after:.3}");
        assert!(flat.highlight.to_hsv_unit().2 >= 0.94);

        let mut rainbow = SpectrumColorFrame {
            col_base: std::array::from_fn(|c| Color::from_hsv_unit(c as f64 / 20.0, 0.95, 0.95)),
            col_top: std::array::from_fn(|c| Color::from_hsv_unit(c as f64 / 20.0, 0.85, 1.0)),
            highlight: Color::new(255, 255, 120),
            pal: [
                Color::from_hsv_unit(0.0, 0.95, 0.95),
                Color::from_hsv_unit(0.33, 0.95, 0.95),
                Color::from_hsv_unit(0.66, 0.95, 0.95),
                Color::BLACK,
            ],
        };
        let orig = rainbow.col_base;
        expand_narrow_spectrum_frame(&mut rainbow);
        assert_eq!(rainbow.col_base, orig, "vivid rainbow cover should stay untouched");
    }

    #[test]
    fn extra_colors_and_theme_blend_modify_spectrum_and_palette() {
        let base_frame = SpectrumColorFrame {
            col_base: [Color::new(180, 40, 40); 20],
            col_top: [Color::new(220, 80, 60); 20],
            highlight: Color::new(255, 120, 60),
            pal: [Color::new(180, 40, 40), Color::new(200, 60, 50), Color::new(160, 30, 30), Color::BLACK],
        };
        let mut with_extra = base_frame;
        let extras = [Color::new(0, 240, 255)];
        apply_extra_colors_and_theme(&mut with_extra, &extras, None, 0.0);
        assert!(with_extra.col_base.iter().any(|c| c.b > 90 && c.g > 80));
        assert!(with_extra.pal[2].b > 150);

        let mut with_theme = base_frame;
        let theme_cols = resolve_theme_palette_colors("cyberpunk_city").expect("cyberpunk theme");
        apply_extra_colors_and_theme(&mut with_theme, &[], Some(&theme_cols), 0.75);
        assert_ne!(with_theme.col_base[0], base_frame.col_base[0]);
        assert_ne!(with_theme.pal[1], base_frame.pal[1]);
    }

    #[test]
    fn transform_spectrum_motion_modes_behave_as_expected() {
        let frame = SpectrumColorFrame {
            col_base: std::array::from_fn(|c| Color::from_hsv_unit(c as f64 / 20.0, 0.9, 0.9)),
            col_top: std::array::from_fn(|c| Color::from_hsv_unit((c as f64 + 1.5) / 20.0, 0.85, 0.98)),
            highlight: Color::new(255, 220, 80),
            pal: [Color::new(255, 40, 40), Color::new(40, 255, 120), Color::new(40, 120, 255), Color::BLACK],
        };
        let s = MusicSample {
            level: 0.85,
            beat: 0.7,
            kick: 0.8,
            snare: 0.75,
            hihat: 0.9,
            bass: 0.8,
            mid: 0.65,
            high: 0.85,
            bands: [0.8; 8],
            bands20: [0.8; 20],
            active: true,
        };
        let st = transform_spectrum_motion(frame, "static", 5.0, 0.2, s);
        assert_eq!(st.col_base, frame.col_base);
        assert_eq!(st.pal, frame.pal);

        let dr = transform_spectrum_motion(frame, "drift", 5.0, 0.0, s);
        assert_ne!(dr.col_base[0], frame.col_base[0]);
        assert_ne!(dr.pal[0], frame.pal[0]);

        let bs = transform_spectrum_motion(frame, "beat_shift", 1.5, 0.17, s);
        assert_ne!(bs.col_base[0], frame.col_base[0]);
        assert_ne!(bs.highlight, frame.highlight);

        let rx = transform_spectrum_motion(frame, "reactive", 2.0, 0.12, s);
        assert_ne!(rx.col_base[0], frame.col_base[0]);
        assert_ne!(rx.col_top[19], frame.col_top[19]);
        assert_ne!(rx.pal[1], frame.pal[1]);
    }

    #[test]
    fn music_spectrum_preserves_true_black_troughs_and_bright_peaks() {
        let sc = SpectrumColorFrame {
            col_base: [Color::new(0, 220, 255); 20],
            col_top: [Color::new(180, 255, 255); 20],
            highlight: Color::new(255, 255, 255),
            pal: [Color::new(0, 220, 255), Color::new(255, 0, 140), Color::new(255, 230, 0), Color::new(10, 16, 30)],
        };
        let mut bands20 = [0.0f64; 20];
        bands20[2] = 0.98;
        bands20[15] = 0.92;
        let s = MusicSample {
            level: 0.55,
            beat: 0.65,
            kick: 0.25,
            snare: 0.20,
            hihat: 0.10,
            bass: 0.65,
            mid: 0.10,
            high: 0.50,
            bands: [0.65, 0.2, 0.0, 0.0, 0.0, 0.0, 0.5, 0.2],
            bands20,
            active: true,
        };
        let mut heights = [0.0f64; 21];
        let mut peaks = [0.0f64; 21];
        heights[2] = 5.9;
        peaks[2] = 5.9;
        heights[15] = 5.2;
        peaks[15] = 5.2;
        let frame = render_music_spectrum_frame(s, &heights, &peaks, &sc, 0.4);
        assert_eq!(frame.len(), 126);
        for quiet_col in [0usize, 8, 9, 10, 19] {
            for row in 0..6usize {
                assert_eq!(frame[row * 21 + quiet_col], Color::BLACK, "quiet col {quiet_col} row {row} must be true black");
            }
        }
        let peak_px = frame[0 * 21 + 2];
        assert!(peak_px.r.max(peak_px.g).max(peak_px.b) > 220, "peak pixel must stay bright: {:?}", peak_px);
    }

    #[test]
    fn resolve_theme_palette_colors_covers_all_catalogs() {
        for id in [
            "key_gravity_well",
            "key_fluid_pond",
            "cyberpunk_city",
            "game_bg3_tactical",
            "weather_metrics",
            "cyberpunk",
            "music_spectrum",
        ] {
            let cols = resolve_theme_palette_colors(id);
            assert!(cols.is_some(), "missing palette resolution for {id}");
            assert!(!cols.unwrap().is_empty(), "empty palette for {id}");
        }
    }

    #[test]
    fn sample_dynamic_underlying_spectrum_evolves_over_time() {
        let s = MusicSample {
            level: 0.72,
            beat: 0.45,
            kick: 0.40,
            snare: 0.25,
            hihat: 0.30,
            bass: 0.65,
            mid: 0.50,
            high: 0.45,
            bands: [0.6; 8],
            bands20: [0.6; 20],
            active: true,
        };
        for id in ["key_gravity_well", "cyberpunk_city"] {
            let f0 = sample_dynamic_underlying_spectrum(id, 0.2, s).expect("frame at t=0.2");
            let f1 = sample_dynamic_underlying_spectrum(id, 1.8, s).expect("frame at t=1.8");
            assert_ne!(f0.col_base, f1.col_base, "{id} spectrum should evolve over time");
            assert!(f0.col_base.iter().any(|c| !c.is_black()), "{id} spectrum must contain lit colors");
        }
    }

    #[test]
    fn underlying_reactive_layer_composites_keypress_while_preserving_black_troughs() {
        let now = Instant::now();
        let mut snap = build_idle_reactive_snapshot(now);
        let ts = now - Duration::from_millis(80);
        snap.last_press[2][8] = Some(ts);
        snap.last_key_time = Some(ts);
        snap.press_count = 1;
        snap.recent_trail.push((2.0, 8.0, ts, 0.08));
        snap.ripples.push(crate::key_tracker::RippleEvent {
            row: 2.0,
            col: 8.0,
            start: ts,
            hue: 0.08,
        });

        let mut kbuf = vec![Color::BLACK; 126];
        let fluid = FluidPondSim::new();
        let wildfire = WildfireSim::new();
        composite_reactive_layer_onto_kbd(
            "key_gravity_well",
            &mut kbuf,
            0.5,
            &snap,
            true,
            &fluid,
            &wildfire,
            50.0,
            46.0,
        );
        let ring_peak = (0..6usize)
            .flat_map(|r| (0..21usize).map(move |c| (r, c)))
            .filter(|&(r, c)| {
                let d = (c as f64 - 8.0).hypot((r as f64 - 2.0) * 1.45);
                (5.2..=8.4).contains(&d)
            })
            .map(|(r, c)| {
                let px = kbuf[r * 21 + c];
                px.r.max(px.g).max(px.b)
            })
            .max()
            .unwrap_or(0);
        assert!(
            ring_peak > 40,
            "accretion ring around pressed key should glow with gravity well delta: max={ring_peak}"
        );
        assert_eq!(kbuf[0 * 21 + 19], Color::BLACK, "distant untouched trough must stay pure black");

        let mut mods = ModifierDriver::new("music_spectrum");
        let base_shift = mods.spec().shift.name;
        mods.set_theme("key_gravity_well");
        assert_eq!(mods.theme_id(), "key_gravity_well");
        assert_ne!(mods.spec().shift.name, base_shift, "modifier spec should switch to key_gravity_well");
    }
}
