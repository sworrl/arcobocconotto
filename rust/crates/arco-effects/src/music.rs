use chrono::Utc;
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

use arco_core::Color;
use arco_hid::{update_controller_rig_palette, Fleet, KEYBOARD_ZONE};
use arco_media::{
    current_audio_state_for_effects, get_global_track_metadata, get_music_audio_config,
    get_rich_audio_snapshot, MUSIC_THEMES,
};

use crate::engine::current_engine_audio_merged;
use crate::themes::ALL_THEMES;

const MUSIC_INTERVAL_MS: u64 = 16;
const WATERFALL_SUB: usize = 10;
const WATERFALL_ROWS: usize = 6 * WATERFALL_SUB + 12;

static SMOOTH_SPEC: LazyLock<Mutex<(Vec<[f64; 3]>, Instant)>> =
    LazyLock::new(|| Mutex::new((Vec::new(), Instant::now())));
static COLOR_MOTION_STATE: LazyLock<Mutex<DynamicColorState>> =
    LazyLock::new(|| Mutex::new(DynamicColorState::new()));
static LAST_CTRL_PUSH: LazyLock<Mutex<Instant>> =
    LazyLock::new(|| Mutex::new(Instant::now() - Duration::from_secs(1)));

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

fn resolve_theme_palette_colors(theme_id: &str) -> Option<Vec<Color>> {
    let id = theme_id.trim().to_ascii_lowercase();
    if id.is_empty() || id == "none" || id == "off" {
        return None;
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
        })?;
    let all_cols: Vec<Color> = hex_slice
        .iter()
        .filter_map(|h| Color::try_from_hex(h))
        .collect();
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

fn get_live_spectrum_colors(fallback: &[Color], s: MusicSample, now: Instant) -> SpectrumColorFrame {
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
    let theme_cols = resolve_theme_palette_colors(&cfg.blend_theme);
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
    let smoothed_frame = SpectrumColorFrame { col_base, col_top, highlight: hi, pal: sm_pal };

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
                    kbuf[idx] = col_base.scale(0.08 + 0.06 * (0.5 + 0.5 * (standby - col_ratio * 3.5).sin()));
                }
                continue;
            }
            let mut c = if row == 5 {
                col_base.scale(0.06 + s.level * 0.05 + kick_rip * 0.07)
            } else {
                Color::BLACK
            };
            if bar_h > from_bot {
                let fill = clamp01(bar_h - from_bot).powf(1.30);
                // Vertical gradient from cover column base up to bright cover column top (never dark pal[3]).
                let mut bar_c = col_base.blend(col_top, (from_bot / 5.0).powf(1.15));
                if bar_h - from_bot < 0.85 {
                    bar_c = bar_c.blend(sc.highlight, (0.45 + s.beat * 0.35) * fill);
                }
                c = c.blend(bar_c, fill);
            }
            if peaks[col] > 0.35 {
                let cd = (peaks[col] - (from_bot + 0.5)).abs();
                if cd < 0.50 {
                    let w = (-(cd * cd) / 0.08).exp().max(1.0 - cd / 0.50);
                    let cap_c = sc.highlight.blend(col_top, 0.30).blend(Color::WHITE, 0.25);
                    c = c.blend(cap_c, w * 0.96);
                }
            }
            kbuf[idx] = c;
        }
    }
    kbuf
}

#[derive(Clone, Copy)]
struct MusicSample {
    level: f64,
    beat: f64,
    kick: f64,
    snare: f64,
    hihat: f64,
    bass: f64,
    mid: f64,
    high: f64,
    bands: [f64; 8],
    bands20: [f64; 20],
    active: bool,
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

fn sample_music_frame() -> MusicSample {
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
fn sample_col_band(s: &MusicSample, col: usize) -> f64 {
    if col < 20 {
        s.bands20[col]
    } else {
        clamp01(s.bands20[19] * 0.90 + s.hihat * 0.18)
    }
}

fn step_gravity_peaks<const N: usize>(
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

fn sync_peripherals_with_highlight(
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
                    let bv = s.bands[(zi * 2) % 8];
                    let fill = clamp01((bv * 1.25 + s.beat * 0.35) - u * 0.78);
                    let (c1, c2) = (pal[zi % pal.len()], pal[(zi + 1) % pal.len()]);
                    if s.active {
                        let mut col = c1.scale(0.10).blend(c1.blend(c2, u), clamp01(fill * 1.35));
                        if s.kick > 0.45 && u < 0.35 {
                            col = col.blend(highlight, s.kick * 0.55);
                        }
                        col
                    } else {
                        c1.blend(c2, u).scale(0.16)
                    }
                } else if zi == 8 || zi == 10 {
                    let (bval, hit) = if zi == 10 {
                        (s.snare.max(s.high), s.snare.max(s.hihat * 0.8))
                    } else {
                        (s.bass, s.kick)
                    };
                    let c_base = if zi == 10 && pal.len() >= 2 { pal[1] } else { pal[0] };
                    if s.active {
                        let amp = clamp01(0.12 + bval * 0.88 + hit * 0.45);
                        c_base.scale(amp).blend(highlight, clamp01(hit * 0.75 * (1.0 - u * 0.4)))
                    } else {
                        c_base.scale(0.16)
                    }
                } else if zi == 4 {
                    let (c0, c1) = (pal[0], pal[1.min(pal.len() - 1)]);
                    let wave = 0.5 + 0.5 * (u * 5.0 - now_s * 3.33).sin();
                    let bri = if s.active {
                        clamp01(0.18 + s.level * 0.70 + s.kick * 0.35)
                    } else {
                        0.16
                    };
                    c0.blend(c1, wave).scale(bri)
                } else if (5..=7).contains(&zi) {
                    let c = pal[(zi - 5) % pal.len()];
                    if s.active {
                        let amp = clamp01(0.18 + s.level * 0.68 + s.snare * 0.45 + s.beat * 0.25);
                        c.scale(amp).blend(highlight, clamp01(s.beat * 0.35))
                    } else {
                        c.scale(0.16)
                    }
                } else {
                    let (c, c2) = (pal[zi % pal.len()], pal[(zi + 1) % pal.len()]);
                    let bv = s.bands[(zi + 2) % 8];
                    let phase = 0.5 + 0.5 * (u * std::f64::consts::PI * 2.0 + now_s * 4.54).sin();
                    if s.active {
                        let bri = clamp01(0.14 + bv * 0.75 + s.beat * 0.35);
                        c.blend(c2, phase)
                            .scale(bri)
                            .blend(highlight, clamp01(s.hihat * 0.42 * phase))
                    } else {
                        c.blend(c2, phase).scale(0.14)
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
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += 0.025 + s.level * 0.095 + s.kick * 0.05;
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let rf = row as f64 / 5.0;
                    for col in 0..21usize {
                        let cf = col.min(19) as f64 / 19.0;
                        let band = sample_col_band(&s, col);
                        let dist_c = ((cf - 0.5) * 1.8).hypot((rf - 0.5) * 1.2);
                        let w1 = 0.5 + 0.5 * (cf * 3.4 - t * 0.95 + rf * 1.8).sin();
                        let w2 = 0.5 + 0.5 * (dist_c * 5.5 - t * 1.3 - s.kick * 2.1).cos();
                        let mut c = pal[0].blend(pal[1], w1).blend(pal[2], w2 * 0.62);
                        if s.active {
                            let ripple = (-((dist_c * 4.0) - (t * 2.4) % 3.8).powi(2) * 4.0).exp() * s.kick;
                            let bri = clamp01(0.18 + band * 0.68 + s.level * 0.30 + ripple * 0.50);
                            c = pal[3].scale(0.18).blend(c.scale(bri), clamp01(0.45 + band * 0.65 + s.beat * 0.35));
                            if s.hihat > 0.45 && row == 0 {
                                c = c.blend(Color::WHITE, s.hihat * 0.38);
                            }
                        } else {
                            c = c.scale(0.18 + 0.10 * w2);
                        }
                        kbuf[row * 21 + col] = c;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays(&zones);
            }
        }
    }
}

async fn run_music_spectrum(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(0);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut peaks = [0.0f64; 21];
    let mut peak_vel = [0.0f64; 21];
    let mut peak_hold = [Instant::now(); 21];
    let mut standby = 0.0f64;
    let dt = MUSIC_INTERVAL_MS as f64 / 1000.0;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let sc = get_live_spectrum_colors(&def_pal, s, now);
                standby += 0.045;
                let mut bar_heights = [0.0f64; 21];
                for col in 0..21usize {
                    let bv = sample_col_band(&s, col);
                    bar_heights[col] = if s.active {
                        (bv * 6.0).clamp(0.0, 6.0)
                    } else {
                        0.0
                    };
                }
                step_gravity_peaks(&bar_heights, &mut peaks, &mut peak_vel, &mut peak_hold, now, dt, 170, 12.5);

                let kbuf = render_music_spectrum_frame(s, &bar_heights, &peaks, &sc, standby);
                let zones = sync_peripherals_with_highlight(&fleet, kbuf, &sc.pal, sc.highlight, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

/// 10x sub-pixel oversampled 20-band spectral audio waterfall cascading cleanly down all 6 rows.
async fn run_music_waterfall(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(11);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut energy = [[0.0f64; WATERFALL_ROWS]; 21];
    let mut crest = [[0.0f64; WATERFALL_ROWS]; 21];
    let mut prev_b = [0.0f64; 21];
    let mut splash = [0.0f64; 21];
    let mut scroll_acc = 0.0f64;
    let mut t = 0.0f64;

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let sc = get_live_spectrum_colors(&def_pal, s, now);
                t += MUSIC_INTERVAL_MS as f64 / 1000.0;

                let step_rate = if s.active {
                    (0.095 + s.level * 0.085 + s.beat * 0.070) * WATERFALL_SUB as f64
                } else {
                    0.045 * WATERFALL_SUB as f64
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
                            s.kick * 0.35
                        } else if col < 14 {
                            s.snare * 0.30
                        } else {
                            s.hihat * 0.38
                        };
                        col_raw[col] = clamp01(bv * 0.92 + flux * 0.55 + drum_boost * 0.40);
                        col_crest[col] = clamp01(flux * 2.4 + drum_boost * 0.72);
                    } else {
                        let idle = (0.5 + 0.5 * (t * 1.4 - col as f64 * 0.35).sin()).powf(3.0);
                        col_raw[col] = idle * 0.16;
                        col_crest[col] = 0.0;
                    }
                }

                for sp in splash.iter_mut() {
                    *sp *= 0.84;
                }

                while scroll_acc >= 1.0 {
                    scroll_acc -= 1.0;
                    let impact_y = 5 * WATERFALL_SUB;
                    for col in 0..21usize {
                        let crossing = crest[col][impact_y] * 0.65 + energy[col][impact_y] * 0.35;
                        if crossing > 0.38 {
                            let bump = clamp01((crossing - 0.30) * 1.15);
                            splash[col] = splash[col].max(bump);
                            if col > 0 {
                                splash[col - 1] = splash[col - 1].max(bump * 0.42);
                            }
                            if col < 20 {
                                splash[col + 1] = splash[col + 1].max(bump * 0.42);
                            }
                        }
                        for y in (1..WATERFALL_ROWS).rev() {
                            energy[col][y] = energy[col][y - 1] * 0.992;
                            crest[col][y] = crest[col][y - 1] * 0.985;
                        }
                        let left = col_raw[col.saturating_sub(1)];
                        let right = col_raw[(col + 1).min(20)];
                        energy[col][0] = clamp01(col_raw[col] * 0.82 + (left + right) * 0.09);
                        crest[col][0] = col_crest[col];
                    }
                }

                let mut kbuf = vec![Color::BLACK; 126];
                for col in 0..21usize {
                    let ci = col.min(19);
                    let base_c = sc.col_base[ci];
                    let foam_c = sc.col_top[ci].blend(sc.highlight, 0.50);

                    for row in 0..6usize {
                        let center = row * WATERFALL_SUB + 4;
                        let (mut e_sum, mut c_sum, mut w_sum) = (0.0, 0.0, 0.0);
                        let lo = center.saturating_sub(5);
                        let hi = (center + 5).min(WATERFALL_ROWS - 1);
                        for y in lo..=hi {
                            let d = (y as f64 - center as f64) / 3.2;
                            let w = (-d * d).exp();
                            e_sum += energy[col][y] * w;
                            c_sum += crest[col][y] * w;
                            w_sum += w;
                        }
                        let val = (e_sum / w_sum).clamp(0.0, 1.0);
                        let cr = (c_sum / w_sum).clamp(0.0, 1.0);

                        let mut px = if val < 0.055 {
                            Color::BLACK
                        } else {
                            let norm = ((val - 0.055) / 0.945).clamp(0.0, 1.0).powf(0.85);
                            let mut c = base_c.scale(norm);
                            if val > 0.62 {
                                c = c.blend(foam_c, ((val - 0.62) / 0.38) * 0.55);
                            }
                            if cr > 0.25 {
                                c = c.blend(Color::WHITE, ((cr - 0.25) / 0.75) * 0.78);
                            }
                            c
                        };

                        if row == 5 && splash[col] > 0.05 {
                            let mist = foam_c.blend(Color::WHITE, 0.45);
                            px = px.blend(mist, clamp01(splash[col] * 0.75));
                        }
                        kbuf[row * 21 + col] = px;
                    }
                }
                let zones = sync_peripherals_with_highlight(&fleet, kbuf, &sc.pal, sc.highlight, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

async fn run_music_bass_pulse(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(1);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut rings: Vec<(Instant, f64, usize)> = Vec::new();
    let mut last_kick = Instant::now() - Duration::from_secs(1);
    let mut prev_kick = 0.0f64;
    let mut ring_idx = 0usize;
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += 0.03 + s.level * 0.08;
                if (s.kick - prev_kick > 0.14 || s.beat > 0.58) && now.duration_since(last_kick) > Duration::from_millis(135) {
                    rings.push((now, clamp01(s.kick.max(s.beat)), ring_idx % 3));
                    ring_idx += 1;
                    last_kick = now;
                }
                prev_kick = s.kick;
                rings.retain(|r| now.duration_since(r.0) < Duration::from_millis(750));
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    for col in 0..21usize {
                        let dist = ((col as f64 - 9.5) * 0.78).hypot((row as f64 - 2.5) * 1.35);
                        let idx = row * 21 + col;
                        if !s.active {
                            kbuf[idx] = pal[3].scale(0.18).blend(pal[0], (-dist * 0.28).exp() * (0.10 + 0.08 * (t * 2.0).sin()));
                            continue;
                        }
                        let core_r = 1.4 + s.bass * 7.0 + s.kick * 2.8;
                        let core_w = (-(dist / core_r).powf(1.9)).exp();
                        let mut c = pal[3].scale(0.10).blend(pal[1].blend(pal[0], core_w), core_w * (0.45 + s.level * 0.75));
                        for &(born, power, ci) in &rings {
                            let age = now.duration_since(born).as_secs_f64();
                            let bd = (dist - age * 21.0).abs();
                            if bd < 2.2 {
                                let crest = (1.0 - bd / 2.2) * power * (1.0 - age / 0.75).max(0.0);
                                let mut rc = pal[ci % pal.len()];
                                if bd < 0.7 { rc = rc.blend(Color::WHITE, 0.58); }
                                c = c.blend(rc, clamp01(crest * 1.15));
                            }
                        }
                        if s.hihat > 0.45 && (col == 0 || col == 19 || col == 20 || row == 0) {
                            c = c.blend(pal[2], s.hihat * 0.60);
                        }
                        kbuf[idx] = c;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

async fn run_music_neon_equalizer(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(2);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut col_peaks = [0.0f64; 21];
    let mut peak_vel = [0.0f64; 21];
    let mut peak_hold = [Instant::now(); 21];
    let mut t = 0.0f64;
    let dt = MUSIC_INTERVAL_MS as f64 / 1000.0;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += 0.04;
                let mut heights = [0.0f64; 21];
                for col in 0..21usize {
                    let mirror_col = if col >= 20 { 19 } else { col };
                    let pair_idx = if mirror_col >= 10 { (19 - mirror_col) * 2 + 1 } else { mirror_col * 2 };
                    let bv = s.bands20[pair_idx.min(19)];
                    let center_dist = (mirror_col as f64 - 9.5).abs();
                    heights[col] = if s.active {
                        (bv.powf(0.84) * 5.85 + s.snare * 0.72 * (1.0 - center_dist / 4.5).max(0.0)).clamp(0.0, 6.0)
                    } else {
                        0.0
                    };
                }
                step_gravity_peaks(&heights, &mut col_peaks, &mut peak_vel, &mut peak_hold, now, dt, 140, 13.5);

                let mut kbuf = vec![Color::BLACK; 126];
                for col in 0..21usize {
                    let mirror_col = if col >= 20 { 19 } else { col };
                    let mut bar_base = pal[0].blend(pal[1], (mirror_col as f64 * 0.075 + t * 0.25) % 1.0);
                    if (mirror_col as f64 - 9.5).abs() <= 2.6 {
                        bar_base = bar_base.blend(pal[2], 0.55);
                    }
                    let bar_h = heights[col];
                    for row in 0..6usize {
                        let from_bot = (5 - row) as f64;
                        let idx = row * 21 + col;
                        if !s.active {
                            if row == 5 {
                                kbuf[idx] = pal[3].scale(0.18 + 0.14 * (t + col as f64 * 0.3).sin());
                            }
                            continue;
                        }
                        let mut c = if row == 5 {
                            pal[3].scale(0.08 + s.level * 0.10)
                        } else {
                            Color::BLACK
                        };
                        if bar_h > from_bot {
                            let fill = clamp01((bar_h - from_bot) / 0.76);
                            let mut cbar = bar_base.blend(pal[2], (from_bot / 5.0).powf(1.15) * 0.72);
                            if s.beat > 0.45 {
                                cbar = cbar.blend(Color::WHITE, s.beat * 0.28);
                            }
                            c = c.blend(cbar, fill);
                        }
                        if col_peaks[col] > 0.35 && (col_peaks[col] - (from_bot + 0.5)).abs() < 0.52 {
                            c = c.blend(Color::WHITE, 0.90);
                        }
                        kbuf[idx] = c;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

async fn run_music_vu_meter(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(3);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let (mut ph_l, mut ph_r) = (0.0f64, 0.0f64);
    let (mut vel_l, mut vel_r) = (0.0f64, 0.0f64);
    let (mut at_l, mut at_r) = (Instant::now(), Instant::now());
    let dt = MUSIC_INTERVAL_MS as f64 / 1000.0;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                let col_low = clamp01(s.level * 0.75 + s.bass * 0.45 + s.kick * 0.28) * 20.0;
                let col_high = clamp01(s.level * 0.75 + (s.mid + s.high) * 0.32 + s.snare * 0.26) * 20.0;
                let mut cur = [col_low, col_high];
                let mut pks = [ph_l, ph_r];
                let mut vels = [vel_l, vel_r];
                let mut holds = [at_l, at_r];
                step_gravity_peaks(&cur, &mut pks, &mut vels, &mut holds, now, dt, 240, 26.0);
                let _ = &mut cur;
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
                        if !s.active {
                            kbuf[idx] = seg.scale(0.06);
                            continue;
                        }
                        let cf = mapped_col as f64;
                        let mut c = pal[3].scale(0.12);
                        if bar_c > cf {
                            c = c.blend(seg, clamp01((bar_c - cf) / 0.80));
                        }
                        if hold > 0.8 && (hold - (cf + 0.5)).abs() < 0.7 {
                            c = c.blend(Color::WHITE, 0.92);
                        }
                        kbuf[idx] = c;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

async fn run_music_concert_rhythm(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(4);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut rng = StdRng::from_entropy();
    let mut sparkles = [0.0f64; 126];
    let mut sweep = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                sweep += 0.045 + s.level * 0.14 + s.beat * 0.09;
                for v in sparkles.iter_mut() { *v *= 0.78; }
                if s.hihat > 0.35 {
                    for _ in 0..(2 + (s.hihat * 7.0) as usize) {
                        sparkles[rng.gen_range(0..42)] = 0.65 + 0.35 * s.hihat;
                    }
                }
                let beam1_x = 9.5 + 8.8 * sweep.sin();
                let beam2_x = 9.5 + 8.8 * (sweep * 1.17 + 1.5).cos();
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let rf = row as f64;
                    for col in 0..21usize {
                        let cf = col as f64;
                        let band = sample_col_band(&s, col);
                        let idx = row * 21 + col;
                        if !s.active {
                            kbuf[idx] = pal[3].scale(0.14).blend(pal[0], (-((cf - beam1_x).powi(2)) * 0.12).exp() * 0.20);
                            continue;
                        }
                        let cw = 1.4 + rf * 0.6;
                        let b1 = (-((cf - beam1_x).powi(2)) / (cw * cw)).exp();
                        let b2 = (-((cf - beam2_x).powi(2)) / (cw * cw)).exp();
                        let mut c = pal[3].scale(0.08 + band * 0.18)
                            .blend(pal[0], clamp01(b1 * (0.45 + s.mid * 0.65)))
                            .blend(pal[1], clamp01(b2 * (0.45 + s.bass * 0.65)));
                        if row >= 4 && s.kick > 0.25 {
                            c = c.blend(pal[1], s.kick * 0.85 * ((row - 3) as f64 * 0.5));
                        }
                        let cdist = (cf - 9.5).hypot((rf - 2.5) * 2.0);
                        if s.snare > 0.30 && cdist < 6.2 {
                            c = c.blend(pal[2], s.snare * (1.0 - cdist / 6.2) * 0.95);
                        }
                        if sparkles[idx] > 0.03 {
                            c = c.blend(pal[2], clamp01(sparkles[idx]));
                        }
                        kbuf[idx] = c;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

async fn run_music_synthwave(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(5);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut scroll_z = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                scroll_z += 0.04 + s.level * 0.18 + s.kick * 0.12;
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    for col in 0..21usize {
                        let cf = col as f64;
                        let band = sample_col_band(&s, col);
                        kbuf[row * 21 + col] = if row <= 2 {
                            let sun_d = (cf - 9.5).hypot(row as f64 - 1.4);
                            let sun_r = 2.4 + s.kick * 2.6 + s.level * 1.2;
                            if sun_d < sun_r {
                                let scan = if row == 2 && (scroll_z * 2.0) % 2.0 > 1.2 { 0.65 } else { 1.0 };
                                pal[2].blend(pal[0], clamp01(row as f64 / 2.5)).scale(scan * (0.55 + s.level * 0.45 + s.beat * 0.25))
                            } else {
                                let mut sky = pal[3].scale(0.12 + band * 0.72);
                                if s.hihat > 0.45 && col % 4 == 0 && row == 0 {
                                    sky = sky.blend(pal[1], s.hihat * 0.75);
                                }
                                sky
                            }
                        } else {
                            let pz = (row - 2) as f64 * 1.4;
                            let gp = 0.5 + 0.5 * (pz * 2.8 - scroll_z * 2.2).sin();
                            let vl = (((cf - 9.5).abs() * 0.75 / (pz * 0.5 + 0.4)) % 1.0 - 0.5).abs();
                            let lm = clamp01(1.0 - vl * 3.0);
                            let mut c = pal[3].scale(0.10);
                            if s.active {
                                c = c.blend(pal[1], clamp01((gp * 0.55 + lm * 0.45) * (0.35 + band * 0.78 + s.kick * 0.45)));
                                if s.snare > 0.35 && row == 5 {
                                    c = c.blend(pal[0], s.snare * 0.75);
                                }
                            }
                            c
                        };
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

async fn run_music_subwoofer(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(6);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += 0.05 + s.level * 0.14 + s.kick * 0.10;
                let mut kbuf = vec![Color::BLACK; 126];
                for col in 0..21usize {
                    let cf = col as f64;
                    let cb = sample_col_band(&s, col / 2);
                    let flame_h = clamp01(s.kick * 0.55 + s.bass * 0.45 + cb * 0.35) * 5.8 + 0.6 * (cf * 0.6 - t * 2.4).sin() * s.level;
                    for row in 0..6usize {
                        let fb = (5 - row) as f64;
                        let idx = row * 21 + col;
                        if !s.active {
                            kbuf[idx] = pal[3].scale(0.18).blend(pal[0], 0.05 + 0.07 * (1.0 - fb * 0.25).max(0.0) * (0.5 + 0.5 * (t * 0.7 + cf * 0.2).sin()));
                            continue;
                        }
                        let heat = clamp01((flame_h - fb + 0.8) / 3.2);
                        let mut c = pal[3].scale(0.08);
                        if heat > 0.78 {
                            c = pal[2].blend(Color::new(255, 255, 230), (heat - 0.78) / 0.22 * clamp01(0.4 + s.beat * 0.6));
                        } else if heat > 0.35 {
                            c = pal[1].blend(pal[2], (heat - 0.35) / 0.43);
                        } else if heat > 0.05 {
                            c = pal[0].blend(pal[1], heat / 0.35);
                        }
                        if s.snare > 0.45 && row == 0 {
                            c = c.blend(pal[2], s.snare * 0.72);
                        }
                        kbuf[idx] = c;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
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
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut drops: [Vec<RainDrop>; 21] = std::array::from_fn(|_| Vec::with_capacity(4));
    let mut splash = [0.0f64; 21];
    let mut cooldown = [0.0f64; 21];
    let mut prev_b = [0.0f64; 21];
    let mut idle_cd = 0.0f64;
    let mut rng = StdRng::from_entropy();
    let dt = MUSIC_INTERVAL_MS as f64 / 1000.0;

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);

                for sp in splash.iter_mut() {
                    *sp *= 0.80;
                }
                idle_cd = (idle_cd - dt).max(0.0);

                if !s.active && idle_cd <= 0.0 {
                    let rc = rng.gen_range(0..21usize);
                    if drops[rc].len() < 2 {
                        drops[rc].push(RainDrop {
                            y: -0.4,
                            vy: 3.0 + rng.r#gen::<f64>() * 1.6,
                            energy: 0.45,
                            flash: 0.15,
                        });
                    }
                    idle_cd = 0.14;
                }

                for col in 0..21usize {
                    let bv = sample_col_band(&s, col);
                    let flux = (bv - prev_b[col]).max(0.0);
                    prev_b[col] = bv;
                    cooldown[col] = (cooldown[col] - dt).max(0.0);

                    let role_hit = if col < 6 {
                        s.kick * 0.85
                    } else if col < 14 {
                        s.snare * 0.85
                    } else {
                        s.hihat * 0.90
                    };
                    let fire_cond = s.active
                        && cooldown[col] <= 0.0
                        && drops[col].len() < 4
                        && (flux > 0.055
                            || (bv > 0.58 && rng.r#gen::<f64>() < bv * 0.35)
                            || (role_hit > 0.55 && rng.r#gen::<f64>() < 0.55));
                    if fire_cond {
                        let e = clamp01(0.55 + bv * 0.55 + flux * 1.5 + role_hit * 0.25);
                        drops[col].push(RainDrop {
                            y: -0.35,
                            vy: 4.8 + e * 4.2 + s.beat * 1.8,
                            energy: e,
                            flash: clamp01(flux * 2.2 + s.beat * 0.5),
                        });
                        cooldown[col] = 0.11;
                    }

                    let mut landed = false;
                    let mut peak_e = 0.0f64;
                    for d in drops[col].iter_mut() {
                        let prev_y = d.y;
                        d.y += d.vy * dt;
                        d.flash *= 0.90;
                        if prev_y < 5.15 && d.y >= 5.15 {
                            landed = true;
                            peak_e = peak_e.max(d.energy);
                        }
                    }
                    if landed {
                        splash[col] = splash[col].max(peak_e);
                        if col > 0 { splash[col - 1] = splash[col - 1].max(peak_e * 0.40); }
                        if col < 20 { splash[col + 1] = splash[col + 1].max(peak_e * 0.40); }
                    }
                    drops[col].retain(|d| d.y <= 8.2);
                }

                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let rf = row as f64;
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
                            let head = (-((dy * dy) / 0.22)).exp();
                            let tail = if dy < 0.0 && dy > -2.8 {
                                (dy * 1.15).exp() * 0.78
                            } else {
                                0.0
                            };
                            let contrib = head.max(tail) * d.energy;
                            val = val.max(contrib);
                            head_hot = head_hot.max(head * (0.65 + d.flash * 0.35));
                        }

                        let mut px = if val > 0.03 {
                            let c = cp.scale(clamp01(val));
                            if head_hot > 0.45 {
                                c.blend(pal[3], clamp01((head_hot - 0.45) / 0.55) * 0.90)
                            } else {
                                c
                            }
                        } else {
                            Color::BLACK
                        };

                        if row == 5 && splash[col] > 0.04 {
                            px = px.blend(pal[3], clamp01(splash[col] * 0.72));
                        }
                        kbuf[row * 21 + col] = px;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
            }
        }
    }
}

async fn run_music_ambient_swell(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(8);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                t += 0.022 + s.level * 0.065;
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    let rf = row as f64 / 5.0;
                    for col in 0..21usize {
                        let cf = col.min(19) as f64 / 19.0;
                        let band = sample_col_band(&s, col);
                        let aurora = 0.5 + 0.5 * (cf * 4.2 + t * 1.1 + (rf * 3.0 - t * 0.7).cos() * 1.4).sin();
                        let c = pal[0].blend(pal[1], aurora).blend(pal[2], clamp01(s.high * 0.75 * (1.0 - rf * 0.5)));
                        kbuf[row * 21 + col] = if s.active {
                            pal[3].scale(0.16).blend(c, clamp01(0.20 + band * 0.68 + s.level * 0.30 + s.kick * 0.25 * (1.0 - (cf - 0.5).abs() * 1.4)))
                        } else {
                            c.scale(0.14 + 0.08 * aurora)
                        };
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays(&zones);
            }
        }
    }
}

async fn run_music_strobe_rave(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let def_pal = theme_palette(9);
    let mut ticker = tokio::time::interval(Duration::from_millis(MUSIC_INTERVAL_MS));
    let mut color_step = 0usize;
    let mut last_kick = Instant::now() - Duration::from_secs(1);
    let mut last_snare = Instant::now() - Duration::from_secs(1);
    let (mut kick_flash, mut snare_flash) = (0.0f64, 0.0f64);
    let mut rng = StdRng::from_entropy();
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let now = Instant::now();
                let s = sample_music_frame();
                let pal = get_live_music_palette(&def_pal, s, now);
                kick_flash *= 0.72;
                snare_flash *= 0.70;
                if s.kick > 0.42 && now.duration_since(last_kick) > Duration::from_millis(130) {
                    kick_flash = clamp01(0.55 + s.kick * 0.55);
                    color_step = (color_step + 1) % pal.len();
                    last_kick = now;
                }
                if s.snare > 0.42 && now.duration_since(last_snare) > Duration::from_millis(140) {
                    snare_flash = clamp01(0.60 + s.snare * 0.50);
                    last_snare = now;
                }
                let primary = pal[color_step % pal.len()];
                let secondary = pal[(color_step + 1) % pal.len()];
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    for col in 0..21usize {
                        let idx = row * 21 + col;
                        if !s.active {
                            kbuf[idx] = primary.scale(0.08);
                            continue;
                        }
                        let band = sample_col_band(&s, col);
                        let mut c = pal[(color_step + 3) % pal.len()].scale(0.04 + band * 0.42);
                        if kick_flash > 0.05 && (col < 6 || col > 13 || row >= 4) {
                            c = c.blend(primary, kick_flash * 0.95);
                        }
                        if snare_flash > 0.05 && (5..=14).contains(&col) {
                            c = c.blend(Color::new(255, 250, 230), snare_flash * 0.88);
                        }
                        if s.hihat > 0.40 && rng.r#gen::<f64>() < s.hihat * 0.32 {
                            c = c.blend(secondary, 0.90);
                        }
                        kbuf[idx] = c;
                    }
                }
                let zones = sync_peripherals(&fleet, kbuf, &pal, s, now);
                fleet.set_zone_led_arrays_reactive(&zones);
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
}
