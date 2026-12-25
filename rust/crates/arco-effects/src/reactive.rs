use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

use arco_core::{Color, GameGenerativeTheme};
use arco_hid::{
    ensure_controller_tracker_started, get_active_game_theme, get_controller_status,
    get_exhaust_status, continuous_thermal_rgb, Fleet, KEYBOARD_ZONE,
};

use crate::key_tracker::{ensure_key_tracker_started, snapshot_reactive_keys, ReactiveSnapshot};
use crate::themes::{blend_palette, ThemeDef, MotionType};

pub static REACTIVE_THEMES: &[ThemeDef] = &[
    ThemeDef { id: "type_follow", name: "Type Follow (Comet Trail)", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Gliding cursor halo and white-to-cyan-to-magenta comet trails on every keypress", palette_hex: &["00F0FF", "FF007F", "FFFFFF", "112244"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_ripple", name: "Press & Ripple (Shockwave)", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "2D circular shockwaves expanding outward across the keyboard matrix from each key strike", palette_hex: &["00FFFF", "8A2BE2", "FF1493", "0A1E3C"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_crosshair", name: "Laser Crosshair (Row & Col)", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "High-speed horizontal and vertical laser beams firing across the pressed row and column", palette_hex: &["FF0055", "00F0FF", "FFFFFF", "220033"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_supernova", name: "Key Supernova & Ember Rain", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "3x3 starburst bloom on impact with cascading digital embers down adjacent columns", palette_hex: &["FFD700", "FF4500", "00FF88", "08241C"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_heatmap", name: "Typing Heatmap & Overdrive", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Live thermal key map warming from ice blue to emerald, gold, and magma red as you type", palette_hex: &["00A8FF", "00FF66", "FFD700", "FF2200"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_synth_wave", name: "Reactive Synthwave Horizon", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Flowing Outrun sunset backdrop with inverted electric cyan shockwaves on keypress", palette_hex: &["FF007F", "7A00FF", "00FFFF", "FFE600"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "controller_hud", name: "8BitDo Ultimate 2 Controller HUD", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Dual Fire Ring thumbstick vector fields, LT/RT trigger afterburners, and A/B/X/Y color ripples", palette_hex: &["00F0FF", "FF00D0", "00FF3C", "FF1928"], motion: MotionType::Wave, speed: 1.0 },
];

fn add_color(a: Color, b: Color) -> Color {
    Color::new(
        a.r.saturating_add(b.r),
        a.g.saturating_add(b.g),
        a.b.saturating_add(b.b),
    )
}

async fn run_reactive_loop<F>(mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>, mut render_key: F)
where
    F: FnMut(usize, usize, f64, &ReactiveSnapshot) -> Color,
{
    ensure_key_tracker_started();
    let mut ticker = tokio::time::interval(Duration::from_millis(25));
    let start = std::time::Instant::now();
    let mut kbd = vec![Color::BLACK; 126];

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let t = start.elapsed().as_secs_f64();
                let snap = snapshot_reactive_keys();
                for row in 0..6usize {
                    for col in 0..21usize {
                        kbd[row * 21 + col] = render_key(row, col, t, &snap);
                    }
                }
                let mouse_flash = snap.last_mouse_click.and_then(|(ts, hue)| {
                    let age = snap.now.duration_since(ts).as_secs_f64();
                    if (0.0..0.45).contains(&age) {
                        let intensity = (1.0 - age / 0.45).powf(1.5);
                        let burst = if age < 0.08 {
                            Color::WHITE.blend(Color::from_hsv_unit(hue, 0.9, 1.0), age / 0.08)
                        } else {
                            Color::from_hsv_unit(hue, 0.95, 1.0)
                        };
                        Some(burst.scale(intensity))
                    } else {
                        None
                    }
                });
                let mut arrays = HashMap::new();
                for (zi, z) in fleet.zones.iter().enumerate() {
                    if zi == KEYBOARD_ZONE {
                        arrays.insert(zi, kbd.clone());
                    } else if z.led_count > 0 {
                        let denom = z.led_count.max(1);
                        let mut buf: Vec<Color> = (0..z.led_count)
                            .map(|i| kbd[2 * 21 + ((i * 20) / denom).min(20)])
                            .collect();
                        if (5..=7).contains(&zi) {
                            if let Some(flash) = mouse_flash {
                                for c in &mut buf {
                                    *c = add_color(*c, flash);
                                }
                            }
                        }
                        arrays.insert(zi, buf);
                    }
                }
                fleet.set_zone_led_arrays_reactive(&arrays);
            }
        }
    }
}

pub async fn run_reactive_effect(name: &str, cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) -> bool {
    match name {
        "type_follow" => run_type_follow(cancel, fleet).await,
        "key_ripple" => run_key_ripple(cancel, fleet).await,
        "key_crosshair" => run_key_crosshair(cancel, fleet).await,
        "key_supernova" => run_key_supernova(cancel, fleet).await,
        "key_heatmap" => run_key_heatmap(cancel, fleet).await,
        "key_synth_wave" => run_key_synth_wave(cancel, fleet).await,
        "controller_hud" | "game_generative" => run_controller_hud(cancel, fleet).await,
        _ => return false,
    }
    true
}

async fn run_type_follow(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop(cancel, fleet, |row, col, t, snap| {
        let ambient_h = (0.58 + col as f64 * 0.008 + (t * 0.7 + row as f64 * 0.4).sin() * 0.03).rem_euclid(1.0);
        let mut base = Color::from_hsv_unit(ambient_h, 0.82, 0.24);
        if let Some(lk) = snap.last_key_time {
            let idle_age = snap.now.duration_since(lk).as_secs_f64();
            if idle_age < 4.0 {
                let dr = (row as f64 - snap.cursor_row) * 1.35;
                let dc = col as f64 - snap.cursor_col;
                let dist = dr.hypot(dc);
                if dist < 2.8 {
                    let fade = (1.0 - idle_age / 4.0).max(0.0);
                    let halo = (1.0 - dist / 2.8).powf(2.0) * fade;
                    base = add_color(base, Color::from_hsv_unit((t * 0.35).rem_euclid(1.0), 0.75, 0.85 * halo));
                }
            }
        }
        if let Some(lp) = snap.last_press[row][col] {
            let age = snap.now.duration_since(lp).as_secs_f64();
            if age >= 0.0 && age < 2.8 {
                let norm = age / 2.8;
                let intensity = (1.0 - norm).powf(1.65);
                let trail = if age < 0.14 {
                    Color::WHITE.blend(Color::new(0, 255, 230), age / 0.14)
                } else {
                    Color::from_hsv_unit((snap.key_hue[row][col] + age * 0.28).rem_euclid(1.0), 0.95, intensity)
                };
                base = add_color(base, trail);
            }
        }
        base
    }).await;
}

async fn run_key_ripple(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop(cancel, fleet, |row, col, t, snap| {
        let ambient_h = (0.62 + col as f64 * 0.006 + (t * 0.5).sin() * 0.02).rem_euclid(1.0);
        let mut out = Color::from_hsv_unit(ambient_h, 0.85, 0.22);
        for rp in &snap.ripples {
            let age = snap.now.duration_since(rp.start).as_secs_f64();
            if !(0.0..=1.5).contains(&age) { continue; }
            let dist = ((row as f64 - rp.row) * 1.65).hypot(col as f64 - rp.col);
            let ring_dist = (dist - age * 21.0).abs();
            if ring_dist < 1.85 {
                let env = ((ring_dist / 1.85) * (std::f64::consts::PI / 2.0)).cos();
                let amp = env * env * (1.0 - age / 1.5).powf(1.35);
                let s = if dist < 1.2 && age < 0.15 { 0.25 } else { 0.92 };
                out = add_color(out, Color::from_hsv_unit((rp.hue + dist * 0.035).rem_euclid(1.0), s, amp));
            }
        }
        if let Some(lp) = snap.last_press[row][col] {
            let age = snap.now.duration_since(lp).as_secs_f64();
            if age >= 0.0 && age < 0.65 {
                out = add_color(out, Color::from_hsv_unit(snap.key_hue[row][col], 0.5, (1.0 - age / 0.65) * 0.9));
            }
        }
        out
    }).await;
}

async fn run_key_crosshair(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop(cancel, fleet, |row, col, _t, snap| {
        let mut out = Color::from_hsv_unit((0.76 + row as f64 * 0.02).rem_euclid(1.0), 0.85, 0.22);
        for rp in &snap.ripples {
            let age = snap.now.duration_since(rp.start).as_secs_f64();
            if !(0.0..=0.75).contains(&age) { continue; }
            let r_idx = rp.row.round() as usize;
            let c_idx = rp.col.round() as usize;
            if row != r_idx && col != c_idx { continue; }
            let dist = if row == r_idx { (col as f64 - rp.col).abs() } else { (row as f64 - rp.row).abs() * 2.2 };
            let beam_pos = age * 34.0;
            if dist <= beam_pos + 1.5 {
                let tf = (1.0 - (beam_pos - dist) / 10.0).max(0.0) * (1.0 - age / 0.75);
                if tf > 0.0 {
                    out = add_color(out, Color::from_hsv_unit((rp.hue + 0.12).rem_euclid(1.0), 0.85, (tf * 1.2).min(1.0)));
                }
            }
        }
        if let Some(lp) = snap.last_press[row][col] {
            let age = snap.now.duration_since(lp).as_secs_f64();
            if age >= 0.0 && age < 0.9 {
                let f = 1.0 - age / 0.9;
                out = add_color(out, Color::new((255.0 * f) as u8, (240.0 * f) as u8, (255.0 * f) as u8));
            }
        }
        out
    }).await;
}

async fn run_key_supernova(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop(cancel, fleet, |row, col, _t, snap| {
        let mut out = Color::from_hsv_unit(0.45 + row as f64 * 0.015, 0.85, 0.22);
        for rp in &snap.ripples {
            let age = snap.now.duration_since(rp.start).as_secs_f64();
            if !(0.0..=1.4).contains(&age) { continue; }
            let dr = row as f64 - rp.row;
            let dc = col as f64 - rp.col;
            let dist = dr.hypot(dc);
            if dist < 2.3 && age < 0.55 {
                let burst = (1.0 - dist / 2.3) * (1.0 - age / 0.55);
                out = add_color(out, Color::from_hsv_unit(rp.hue, 0.65, burst));
            }
            if dc.abs() <= 1.0 && row as f64 >= rp.row {
                let drop_dist = (row as f64 - (rp.row + age * 7.5)).abs();
                if drop_dist < 1.6 {
                    let mut ember = (1.0 - drop_dist / 1.6) * (1.0 - age / 1.4);
                    if dc.abs() > 0.5 { ember *= 0.55; }
                    out = add_color(out, Color::from_hsv_unit((rp.hue + 0.08).rem_euclid(1.0), 0.9, ember));
                }
            }
        }
        out
    }).await;
}

async fn run_key_heatmap(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let mut seeded = false;
    let mut last_poll_t = -10.0f64;
    let (mut target_cpu, mut target_gpu) = (50.0f64, 46.0f64);
    let (mut smooth_cpu, mut smooth_gpu) = (50.0f64, 46.0f64);

    run_reactive_loop(cancel, fleet, move |row, col, t, snap| {
        if row == 0 && col == 0 {
            if !seeded || t - last_poll_t >= 0.10 {
                let ex = get_exhaust_status();
                if ex.cpu_temp_c > 0.0 { target_cpu = ex.cpu_temp_c; }
                if ex.gpu_temp_c > 0.0 { target_gpu = ex.gpu_temp_c; }
                last_poll_t = t;
                if !seeded {
                    smooth_cpu = target_cpu;
                    smooth_gpu = target_gpu;
                    seeded = true;
                }
            }
            smooth_cpu += (target_cpu - smooth_cpu) * 0.08;
            smooth_gpu += (target_gpu - smooth_gpu) * 0.08;
        }
        let u = col as f64 / 20.0;
        let col_mix = u * u * (3.0 - 2.0 * u);
        let row_warmth = (1.0 - row as f64 / 5.0) * 1.6;
        let shimmer = (t * 1.4 + col as f64 * 0.28 + row as f64 * 0.45).sin() * 0.75;
        let base_temp = smooth_cpu * (1.0 - col_mix) + smooth_gpu * col_mix + row_warmth + shimmer;

        let kh = snap.heat[row][col];
        let sb = (snap.keys_per_sec * 0.08).min(1.0);
        let eff_temp = base_temp + kh * 34.0 + sb * 6.0;
        let (base_col, _) = continuous_thermal_rgb(eff_temp);
        let hw_norm = ((base_temp - 36.0) / 48.0).clamp(0.0, 1.0);
        if kh < 0.015 {
            base_col.scale((0.50 + hw_norm * 0.32 + sb * 0.12).min(1.0))
        } else {
            let mut out = base_col.scale((0.62 + hw_norm * 0.20 + kh * 0.38).min(1.0));
            if kh > 0.65 {
                let glow = (((kh - 0.65) / 0.35) * 0.70).min(0.70);
                out = out.blend(Color::new(255, 240, 195), glow);
            }
            out
        }
    }).await;
}

async fn run_key_synth_wave(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop(cancel, fleet, |row, col, t, snap| {
        let wave = (col as f64 * 0.22 - t * 1.8 + row as f64 * 0.35).sin();
        let mut out = Color::from_hsv_unit((0.82 + wave * 0.10).rem_euclid(1.0), 0.88, 0.42);
        for rp in &snap.ripples {
            let age = snap.now.duration_since(rp.start).as_secs_f64();
            if !(0.0..=1.2).contains(&age) { continue; }
            let dist = ((row as f64 - rp.row) * 1.6).hypot(col as f64 - rp.col);
            let ring_diff = (dist - age * 19.0).abs();
            if ring_diff < 1.7 {
                let env = 1.0 - ring_diff / 1.7;
                let fade = 1.0 - age / 1.2;
                let inv_col = Color::from_hsv_unit(0.50 + dist * 0.02, 0.9, env * fade);
                out = out.blend(Color::new(0, 255, 255), env * fade * 0.85);
                out = add_color(out, inv_col.scale(0.5));
            }
        }
        if let Some(lp) = snap.last_press[row][col] {
            let age = snap.now.duration_since(lp).as_secs_f64();
            if age >= 0.0 && age < 0.8 {
                out = out.blend(Color::new(255, 255, 180), (1.0 - age / 0.8).powf(1.5));
            }
        }
        out
    }).await;
}

async fn run_controller_hud(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    ensure_controller_tracker_started();
    let mut wave_h = [[0.0f64; 21]; 6];
    let mut wave_prev = [[0.0f64; 21]; 6];
    let mut wave_hue = [[0.0f64; 21]; 6];
    let mut last_sim_t = 0.0f64;

    run_reactive_loop(cancel, fleet, move |row, col, t, snap| {
        if row == 0 && col == 0 && (last_sim_t == 0.0 || t - last_sim_t > 0.005) {
            last_sim_t = t;
            let ctl_st = get_controller_status();
            let g_theme = &ctl_st.active_game_theme;
            let sig_hue = |key: &str, fallback_idx: usize| -> f64 {
                g_theme
                    .event_map
                    .get(key)
                    .map(|s| s.crest_color.to_hsv_unit().0)
                    .unwrap_or_else(|| g_theme.ambient_palette[fallback_idx].to_hsv_unit().0)
            };
            let l_hue = sig_hue("LStick", 0);
            let r_hue = sig_hue("RStick", 1);
            let lt_hue = sig_hue("LT", 2);
            let rt_hue = sig_hue("RT", 3);

            let l_mag = ctl_st.input.left_stick_x.hypot(ctl_st.input.left_stick_y);
            let r_mag = ctl_st.input.right_stick_x.hypot(ctl_st.input.right_stick_y);
            if l_mag > 0.08 {
                let lr = (2.8 - ctl_st.input.left_stick_y * 2.1).clamp(0.0, 5.0).round() as usize;
                let lc = (4.5 + ctl_st.input.left_stick_x * 4.2).clamp(0.0, 20.0).round() as usize;
                wave_h[lr][lc] += l_mag * 0.55;
                wave_hue[lr][lc] = (l_hue + 0.04 * (t * 3.0).sin()).rem_euclid(1.0);
            }
            if r_mag > 0.08 {
                let rr = (2.8 - ctl_st.input.right_stick_y * 2.1).clamp(0.0, 5.0).round() as usize;
                let rc = (15.5 + ctl_st.input.right_stick_x * 4.2).clamp(0.0, 20.0).round() as usize;
                wave_h[rr][rc] += r_mag * 0.55;
                wave_hue[rr][rc] = (r_hue + 0.04 * (t * 3.0).cos()).rem_euclid(1.0);
            }
            if ctl_st.input.left_trigger > 0.08 {
                let tc = (ctl_st.input.left_trigger * 10.0).min(10.0).round() as usize;
                wave_h[0][tc] += ctl_st.input.left_trigger * 0.65;
                wave_hue[0][tc] = lt_hue;
            }
            if ctl_st.input.right_trigger > 0.08 {
                let tc = (20.0 - ctl_st.input.right_trigger * 10.0).max(10.0).round() as usize;
                wave_h[0][tc] += ctl_st.input.right_trigger * 0.65;
                wave_hue[0][tc] = rt_hue;
            }

            let mut next_h = [[0.0f64; 21]; 6];
            let mut next_hue = [[0.0f64; 21]; 6];
            for r in 0..6usize {
                for c in 0..21usize {
                    let up = wave_h[r.saturating_sub(1)][c];
                    let dn = wave_h[(r + 1).min(5)][c];
                    let lf = wave_h[r][c.saturating_sub(1)];
                    let rt = wave_h[r][(c + 1).min(20)];
                    let lap = (up + dn + lf + rt) * 0.25;
                    let mut v = (lap * 2.0 - wave_prev[r][c]) * 0.915;
                    if v.abs() < 0.002 { v = 0.0; }
                    next_h[r][c] = v.clamp(-1.5, 1.5);
                    next_hue[r][c] = wave_hue[r][c] * 0.82 + 0.18 * (wave_hue[r][c.saturating_sub(1)] + wave_hue[r][(c + 1).min(20)]) * 0.5;
                }
            }
            wave_prev = wave_h;
            wave_h = next_h;
            wave_hue = next_hue;
        }

        let rf = row as f64;
        let cf = col as f64;
        let g_theme = get_active_game_theme();
        let pal = g_theme.ambient_palette;
        let spd = if g_theme.wave_speed_scale > 0.0 { g_theme.wave_speed_scale } else { 1.0 };

        let (ocean, pal_pos) = match g_theme.motion_hint.as_str() {
            "tactical_scan" => {
                let beam = ((cf - (t * 4.2 * spd) % 21.0) * 0.45).cos();
                let o = 0.65 * beam + 0.35 * (rf * 0.75 - t * 1.1 * spd).sin();
                (o, t * 0.34 * spd + cf * 0.11 + o * 0.45)
            }
            "neon_stream" => {
                let o = ((cf * 0.30 - t * 2.0 * spd + rf * 0.25).sin() + (cf * 0.14 - t * 1.3 * spd - rf * 0.35).cos()) * 0.5;
                (o, t * 0.42 * spd + cf * 0.12 + rf * 0.10 + o * 0.55)
            }
            "ember_hearth" => {
                let o = ((cf * 0.28 + t * 1.1 * spd + rf * 0.55).sin() + (cf * 0.36 - t * 0.9 * spd + rf * 0.42).cos()) * 0.5;
                (o, t * 0.24 * spd + (5.0 - rf) * 0.16 + o * 0.60)
            }
            "aurora_curtain" => {
                let o = ((cf * 0.18 + t * 0.95 * spd + (rf * 0.5 + t * 0.5).sin()).sin() + (cf * 0.24 - t * 0.75 * spd + rf * 0.30).cos()) * 0.5;
                (o, t * 0.26 * spd + cf * 0.08 + o * 0.70)
            }
            "phosphor_rain" => {
                let drop = (rf * 0.95 - t * 2.4 * spd + (cf * 1.7).sin() * 2.2).sin();
                (drop * 0.85, t * 0.28 * spd + cf * 0.07 + rf * 0.12 + drop * 0.45)
            }
            _ => {
                let o = ((cf * 0.24 - t * 1.25 * spd + rf * 0.42).sin() + (cf * 0.17 + t * 0.90 * spd - rf * 0.52).cos()) * 0.5;
                (o, t * 0.30 * spd + cf * 0.09 + rf * 0.14 + o * 0.65)
            }
        };
        let mut out = blend_palette(&pal, pal_pos).scale(0.28 + 0.16 * (0.5 + 0.5 * ocean));

        let (hl_col, hl_mix) = eval_context_key_highlight(&g_theme, row, col, t);
        if hl_mix > 0.0 {
            out = out.blend(hl_col, hl_mix);
        }

        let h_val = wave_h[row][col];
        if h_val.abs() > 0.015 {
            let mut ce = (h_val.abs() * 1.15).min(1.0);
            let mut hue = wave_hue[row][col];
            if h_val < 0.0 {
                hue = (hue + 0.12).rem_euclid(1.0);
                ce *= 0.55;
            }
            out = out.blend(Color::from_hsv_unit(hue, 0.92 - ce * 0.25, 1.0), ce * 0.88);
        }

        for rp in &snap.ripples {
            let age = snap.now.duration_since(rp.start).as_secs_f64();
            if !(0.0..=1.25).contains(&age) { continue; }
            let dist = (cf - rp.col).hypot((rf - rp.row) * 1.38);
            let delta = dist - age * (17.5 * spd);
            if delta < 1.8 && delta > -4.8 {
                let env = (-(delta * delta) / 3.2).exp() * (1.0 - age / 1.25).powf(1.45);
                let osc = 0.5 + 0.5 * (delta * 2.1).cos();
                let anchor = (rp.col.round() as isize * 7 + rp.row.round() as isize * 13).rem_euclid(4) as usize;
                let rp_col = g_theme.ambient_palette[anchor].blend(g_theme.ambient_palette[(anchor + 1) % 4], (-delta / 3.6).clamp(0.0, 1.0));
                out = out.blend(rp_col, env * (0.35 + 0.65 * osc) * 0.92);
            }
        }
        out
    }).await;
}

pub fn eval_context_key_highlight(th: &GameGenerativeTheme, row: usize, col: usize, t: f64) -> (Color, f64) {
    let (p0, p1, p2) = (th.ambient_palette[0], th.ambient_palette[1], th.ambient_palette[2]);
    let breath = 0.42 + 0.14 * ((t * 1.6 + col as f64 * 0.15).sin() + 1.0) * 0.5;
    let is_wasd = (row == 2 && col == 3) || (row == 3 && (2..=4).contains(&col));
    let is_arrows = (row == 4 && col == 15) || (row == 5 && (14..=16).contains(&col));
    let is_space = row == 5 && (5..=9).contains(&col);
    let is_enter = row == 3 && (13..=15).contains(&col);
    let is_esc = row == 0 && col == 0;
    let is_mods = ((row == 4 || row == 5) && col <= 1) || (row == 5 && (col == 4 || col == 12 || col == 13));
    let is_f1_f12 = row == 0 && (1..=12).contains(&col);
    let is_num = row == 1 && (1..=10).contains(&col);

    match th.key_profile.as_str() {
        "fps_wasd" => {
            if is_wasd { return (p0, breath * 1.15); }
            if (row == 2 && matches!(col, 2 | 4 | 5)) || (row == 3 && matches!(col, 5 | 6)) || is_space { return (p1, breath * 0.90); }
            if is_num && col <= 5 { return (p2, breath * 0.72); }
        }
        "rpg_spellbar" => {
            if is_num { return (p1, breath * 1.05); }
            if is_f1_f12 && col <= 4 { return (p2, breath * 0.85); }
            if is_wasd || (row == 2 && col == 9) || (row == 4 && col == 9) { return (p0, breath * 0.95); }
        }
        "rts_grid" => {
            if is_num || is_arrows { return (p1, breath * 1.00); }
            if is_mods || (row == 3 && (col == 2 || col == 3)) || (row == 4 && col == 7) { return (p0, breath * 0.88); }
        }
        "racing_sim" => {
            if is_wasd || is_arrows || is_space { return (p0, breath * 1.15); }
            if row == 2 && matches!(col, 2 | 4 | 5) { return (p1, breath * 0.85); }
        }
        "arcade_pad" | "retro_dos" => {
            if is_wasd || is_arrows || is_space || is_enter { return (p0, breath * 1.05); }
            if (row == 4 && (3..=5).contains(&col)) || (is_f1_f12 && col <= 4) { return (p1, breath * 0.90); }
        }
        "ide_code" | "terminal_shell" => {
            if (row == 2 && col <= 1) || is_enter || is_mods || (row == 0 && matches!(col, 5 | 10 | 11 | 12)) { return (p0, breath * 0.95); }
            if is_arrows || (row == 4 && col == 12) || (row == 3 && (col == 11 || col == 12)) { return (p1, breath * 0.80); }
        }
        "browser_nav" => {
            if is_mods || (row == 0 && matches!(col, 5 | 11 | 12)) || (row == 2 && (col == 6 || col == 10)) || is_arrows { return (p0, breath * 0.88); }
            if is_space || is_enter { return (p1, breath * 0.72); }
        }
        "cad_3d_gis" | "creative_studio" => {
            if is_num || is_wasd || is_arrows || is_mods { return (p0, breath * 0.92); }
            if (row == 2 && (col == 4 || col == 5)) || (row == 3 && (col == 3 || col == 6)) || is_space { return (p1, breath * 0.86); }
        }
        "comms_chat" | "media_music" => {
            if is_space || is_enter || is_arrows || (row == 1 && (1..=6).contains(&col)) { return (p0, breath * 0.92); }
        }
        "system_ops" | "productivity" => {
            if (row == 0 && (col == 5 || col == 12)) || is_enter || is_arrows || is_mods { return (p0, breath * 0.84); }
        }
        _ => {}
    }
    if is_esc { return (p2, breath * 0.70); }
    (Color::BLACK, 0.0)
}
