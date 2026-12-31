use chrono::Utc;
use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::watch;

use arco_core::Color;
use arco_hid::{update_controller_rig_palette, Fleet, KEYBOARD_ZONE};
use arco_media::{
    current_audio_state_for_effects, get_global_track_metadata, get_rich_audio_snapshot, MUSIC_THEMES,
};

use crate::engine::current_engine_audio_merged;

const MUSIC_INTERVAL_MS: u64 = 16;
const WATERFALL_SUB: usize = 10;
const WATERFALL_ROWS: usize = 6 * WATERFALL_SUB + 12;

static SMOOTH_PAL: LazyLock<Mutex<(Vec<[f64; 3]>, Instant)>> =
    LazyLock::new(|| Mutex::new((Vec::new(), Instant::now())));
static SMOOTH_SPEC: LazyLock<Mutex<(Vec<[f64; 3]>, Instant)>> =
    LazyLock::new(|| Mutex::new((Vec::new(), Instant::now())));
static LAST_CTRL_PUSH: LazyLock<Mutex<Instant>> =
    LazyLock::new(|| Mutex::new(Instant::now() - Duration::from_secs(1)));

#[derive(Clone, Copy)]
pub struct SpectrumColorFrame {
    pub col_base: [Color; 20],
    pub col_top: [Color; 20],
    pub highlight: Color,
    pub pal: [Color; 4],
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

fn get_live_spectrum_colors(fallback: &[Color]) -> SpectrumColorFrame {
    let meta = get_global_track_metadata();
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

    // Smoothly crossfade 20 base + 20 top + 1 highlight + 4 palette colors over ~0.85s
    let mut raw_tgt: Vec<Color> = Vec::with_capacity(45);
    raw_tgt.extend_from_slice(&target_base);
    raw_tgt.extend_from_slice(&target_top);
    raw_tgt.push(highlight);
    raw_tgt.extend_from_slice(&pal);

    let smoothed: Vec<Color> = {
        let mut guard = SMOOTH_SPEC.lock().unwrap();
        let now = Instant::now();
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
    SpectrumColorFrame { col_base, col_top, highlight: hi, pal: sm_pal }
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

fn get_live_music_palette(fallback: &[Color]) -> Vec<Color> {
    let meta = get_global_track_metadata();
    let mut target = fallback.to_vec();
    if meta.palette.len() >= 2
        && meta.last_update.map(|u| (Utc::now() - u).num_hours() < 6).unwrap_or(false)
    {
        for (i, hex) in meta.palette.iter().enumerate() {
            if i >= target.len() {
                break;
            }
            target[i] = Color::from_hex(hex, fallback[i]);
        }
    }
    let mut guard = SMOOTH_PAL.lock().unwrap();
    let now = Instant::now();
    let dt = now.duration_since(guard.1).as_secs_f64();
    guard.1 = now;
    if guard.0.len() != target.len() || dt > 5.0 {
        guard.0 = target.iter().map(|c| [c.r as f64, c.g as f64, c.b as f64]).collect();
        return target;
    }
    let alpha = 1.0 - (-dt / 1.2).exp();
    target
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
                let pal = get_live_music_palette(&def_pal);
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
                let sc = get_live_spectrum_colors(&def_pal);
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
                let sc = get_live_spectrum_colors(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);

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
                let pal = get_live_music_palette(&def_pal);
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
                let pal = get_live_music_palette(&def_pal);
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
}
