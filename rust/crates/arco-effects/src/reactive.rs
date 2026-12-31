use chrono::Utc;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

use arco_core::{Color, ControllerInputState, GameGenerativeTheme};
use arco_hid::{
    apply_controller_overlay_to_zone, continuous_thermal_rgb, ensure_controller_tracker_started,
    get_active_game_theme, get_controller_status, get_exhaust_status, get_screen_color_snapshot,
    mark_screen_sampler_active, update_controller_rig_palette, Fleet, ScreenColorSnapshot,
    KEYBOARD_ZONE,
};

use crate::key_tracker::{ensure_key_tracker_started, snapshot_reactive_keys, ReactiveSnapshot};
use crate::modifiers::ModifierDriver;
use crate::reactive_touch::run_extra_reactive_touch;
use crate::themes::{blend_palette, MotionType, ThemeDef};

pub static REACTIVE_THEMES: &[ThemeDef] = &[
    ThemeDef { id: "type_follow", name: "Type Follow (Comet Trail)", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Gliding cursor halo and multi-node comet ribbons linking recent keystrokes", palette_hex: &["00F0FF", "FF007F", "FFFFFF", "112244"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_ripple", name: "Press & Ripple (Shockwave)", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "2D circular shockwaves with constructive multi-ring interference blooms", palette_hex: &["00FFFF", "8A2BE2", "FF1493", "0A1E3C"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_crosshair", name: "Laser Crosshair (Row & Col)", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Row and column laser beams with bright bloom flares at beam intersections", palette_hex: &["FF0055", "00F0FF", "FFFFFF", "220033"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_supernova", name: "Key Supernova & Ember Rain", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Starburst bloom with cascading digital embers splashing off the bottom row", palette_hex: &["FFD700", "FF4500", "00FF88", "08241C"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_heatmap", name: "Typing Heatmap & Overdrive", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Live CPU/GPU thermal map with WPM convection glow and white-hot overdrive", palette_hex: &["00A8FF", "00FF66", "FFD700", "FF2200"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_synth_wave", name: "Reactive Synthwave Horizon", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Scrolling Outrun horizon with pulsing sunset sun and inverted cyan shockwaves", palette_hex: &["FF007F", "7A00FF", "00FFFF", "FFE600"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "controller_hud", name: "8BitDo Ultimate 2 Controller HUD", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Dual Fire Ring thumbstick vector fields, LT/RT trigger afterburners, and A/B/X/Y color ripples", palette_hex: &["00F0FF", "FF00D0", "00FF3C", "FF1928"], motion: MotionType::Wave, speed: 1.0 },
    // 20 new reactive touch themes
    ThemeDef { id: "key_tesla_arc", name: "Tesla Arc & Chain Lightning", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Jagged ionized lightning bolts jumping between consecutive pressed keys", palette_hex: &["00E5FF", "8B5CF6", "FFFFFF", "071026"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_constellation", name: "Starlight Constellation Web", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Pressed keys ignite starlight nodes linked by glowing celestial lines", palette_hex: &["E2F1FF", "60A5FA", "FDE68A", "060C1E"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_fluid_pond", name: "Koi Pond 2D Wave Pool", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Real 2D wave-equation pool with edge reflections and shimmering water caustics", palette_hex: &["00D4FF", "0EA5E9", "7CF9D8", "041828"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_wildfire", name: "Wildfire Ember Spread", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Cellular wildfire spreading organically across neighboring keys from every strike", palette_hex: &["FF1E00", "FF7A00", "FFE033", "1A0602"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_frost_shatter", name: "Cryo Frost Shatter", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Diamond ice-fracture shockwaves leaving slow-thawing crystalline frost trails", palette_hex: &["B8F2FF", "38BDF8", "FFFFFF", "071A2B"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_prism_refract", name: "Chromatic Prism Refraction", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "RGB dispersion rings splitting at different speeds for chromatic prism separation", palette_hex: &["FF1744", "00E676", "2979FF", "FFFFFF"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_matrix_rain", name: "Digital Matrix Rain", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Cascading phosphor-green code streams spawned and accelerated by keystrokes", palette_hex: &["00FF41", "008F11", "CCFFCC", "021406"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_sonar_ping", name: "Deep Abyss Sonar Ping", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Sweeping nautical sonar rings with phosphor echoes and edge rebounds", palette_hex: &["00FF9D", "00B8D4", "B2FF59", "031514"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_portal_warp", name: "Dual Portal Singularity", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Alternating blue and orange portals with swirling rims and live energy tether", palette_hex: &["00A8FF", "FF7A00", "E6F7FF", "0B1220"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_fireworks", name: "Festival Fireworks Burst", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Radial starburst rockets detonating into multi-ray gravity-drooping glitter", palette_hex: &["FF2E63", "FFD93D", "00F0FF", "0D0820"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_gravity_well", name: "Black Hole Gravity Well", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Inward-pulling amber and violet accretion vortices around pressed keys", palette_hex: &["FF9F1C", "9B5DE5", "FEE440", "080414"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_aurora_ribbon", name: "Polar Aurora Ribbon", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Vertical northern-lights curtains perturbed by keystrokes and typing speed", palette_hex: &["00F5A0", "00D9F5", "9B5DE5", "061322"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_cyber_glitch", name: "Cyberpunk Glitch Matrix", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Horizontal scanline tears, RGB channel jitter, and WPM-scaled neon data bursts", palette_hex: &["FF007F", "00F0FF", "FCE803", "100824"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_sakura_wind", name: "Sakura Petal Breeze", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Drifting pink and ivory blossom petals blown diagonally across twilight indigo", palette_hex: &["FF85A1", "FFC2D1", "FFFFFF", "1A1030"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_magma_fissure", name: "Volcanic Magma Fissure", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Diagonal glowing lava cracks splitting dark basalt crust on every impact", palette_hex: &["FF2200", "FF8800", "FFE85A", "180A08"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_biolum_tide", name: "Bioluminescent Ocean Tide", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Electric turquoise plankton swirls lighting up wherever fingers touch", palette_hex: &["00F5D4", "00BBF9", "6C63FF", "041224"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_radar_sweep", name: "Tactical Radar Lock", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Sweeping radar beam illuminating persistent target blips dropped by keypresses", palette_hex: &["22FF66", "00C853", "E8FFE8", "04140A"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_plasma_coil", name: "Harmonic Plasma Interference", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Standing sine plasma interference warped live by pressed key coordinates", palette_hex: &["FF00CC", "00F0FF", "8A2BE2", "FFE600"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_arcade_bomber", name: "Retro Arcade Blast Grid", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Cardinal 8-bit cross-axis blast waves with gold-crimson core flashes", palette_hex: &["FFD600", "FF3D00", "00E5FF", "180C24"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "key_zen_sand", name: "Zen Garden Ink Drop", category: "\u{2328}\u{fe0f} Reactive Keyboard", description: "Soft diffusing jade and sumi-gold watercolor blooms over calm indigo slate", palette_hex: &["5EEAD4", "FCD34D", "CBD5E1", "111827"], motion: MotionType::Wave, speed: 1.0 },
];

pub(crate) fn add_color(a: Color, b: Color) -> Color {
    Color::new(
        a.r.saturating_add(b.r),
        a.g.saturating_add(b.g),
        a.b.saturating_add(b.b),
    )
}

pub(crate) async fn run_reactive_loop<F>(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>, mut render_key: F)
where
    F: FnMut(usize, usize, f64, &ReactiveSnapshot) -> Color,
{
    ensure_key_tracker_started();
    let mut mods = ModifierDriver::new(theme_id);
    let mut anim_t = 0.0f64;
    let mut last_tick = std::time::Instant::now();
    let mut kbd = vec![Color::BLACK; 126];
    let mut prev_kbd: Vec<Color> = Vec::new();
    let mut next_wait = Duration::from_millis(62);

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = tokio::time::sleep(next_wait) => {
                let now = std::time::Instant::now();
                let dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                mods.step(dt);
                anim_t += mods.effective_dt(dt);

                let snap = snapshot_reactive_keys();
                let recently_active = mods.is_active()
                    || !snap.ripples.is_empty()
                    || !snap.recent_trail.is_empty()
                    || snap.last_key_time.map(|ts| snap.now.duration_since(ts).as_secs_f64() < 4.0).unwrap_or(false)
                    || snap.last_mouse_click.map(|(ts, _)| snap.now.duration_since(ts).as_secs_f64() < 4.0).unwrap_or(false);
                next_wait = Duration::from_millis(if recently_active { 25 } else { 62 });

                for row in 0..6usize {
                    for col in 0..21usize {
                        kbd[row * 21 + col] = render_key(row, col, anim_t, &snap);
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
                mods.apply_to_zones(&mut arrays, anim_t);
                let out_kbd = arrays.get(&KEYBOARD_ZONE).map(|v| v.as_slice()).unwrap_or(&kbd);
                if prev_kbd == out_kbd && mouse_flash.is_none() {
                    continue;
                }
                prev_kbd.clear();
                prev_kbd.extend_from_slice(out_kbd);

                fleet.set_zone_led_arrays_reactive(&arrays);
                let acc1 = out_kbd[2 * 21 + 5];
                let acc2 = out_kbd[2 * 21 + 15];
                if !acc1.is_black() {
                    update_controller_rig_palette(acc1, acc2);
                }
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
        "controller_hud" | "game_generative" => run_controller_hud(name, cancel, fleet).await,
        other => return run_extra_reactive_touch(other, cancel, fleet).await,
    }
    true
}

pub(crate) fn is_classic_reactive_theme(name: &str) -> bool {
    matches!(
        name,
        "type_follow"
            | "key_ripple"
            | "key_crosshair"
            | "key_supernova"
            | "key_heatmap"
            | "key_synth_wave"
    )
}

pub(crate) fn render_classic_reactive_cell(
    name: &str,
    row: usize,
    col: usize,
    t: f64,
    snap: &ReactiveSnapshot,
    smooth_cpu: f64,
    smooth_gpu: f64,
) -> Option<Color> {
    let out = match name {
        "type_follow" => {
            let wpm = (snap.keys_per_sec * 0.10).clamp(0.0, 0.35);
            let ambient_h = (0.58 + col as f64 * 0.008 + (t * 0.7 + row as f64 * 0.4).sin() * 0.03).rem_euclid(1.0);
            let mut base = Color::from_hsv_unit(ambient_h, 0.84, 0.22 + wpm * 0.25);
            let rf = row as f64 * 1.35;
            let cf = col as f64;
            for pair in snap.recent_trail.windows(2) {
                let (r0, c0, _, h0) = pair[0];
                let (r1, c1, ts1, h1) = pair[1];
                let age = snap.now.duration_since(ts1).as_secs_f64();
                if age > 1.35 { continue; }
                let dx = c1 - c0;
                let dy = (r1 - r0) * 1.35;
                let len2 = dx * dx + dy * dy;
                if len2 < 0.05 { continue; }
                let u = (((cf - c0) * dx + (rf - r0 * 1.35) * dy) / len2).clamp(0.0, 1.0);
                let dist = (cf - (c0 + u * dx)).hypot(rf - (r0 * 1.35 + u * dy));
                if dist < 1.15 {
                    let fade = (1.0 - age / 1.35).powf(1.4) * (1.0 - dist / 1.15);
                    let rh = (h0 * (1.0 - u) + h1 * u + age * 0.2).rem_euclid(1.0);
                    base = add_color(base, Color::from_hsv_unit(rh, 0.88, fade * 0.72));
                }
            }
            if let Some(lk) = snap.last_key_time {
                let idle_age = snap.now.duration_since(lk).as_secs_f64();
                if idle_age < 4.0 {
                    let dr = rf - snap.cursor_row * 1.35;
                    let dc = cf - snap.cursor_col;
                    let dist = dr.hypot(dc);
                    if dist < 3.0 {
                        let fade = (1.0 - idle_age / 4.0).max(0.0);
                        let halo = (1.0 - dist / 3.0).powf(1.9) * fade;
                        base = add_color(base, Color::from_hsv_unit((t * 0.35).rem_euclid(1.0), 0.75, 0.90 * halo));
                    }
                }
            }
            if let Some(lp) = snap.last_press[row][col] {
                let age = snap.now.duration_since(lp).as_secs_f64();
                if (0.0..2.8).contains(&age) {
                    let norm = age / 2.8;
                    let intensity = (1.0 - norm).powf(1.55);
                    let trail = if age < 0.14 {
                        Color::WHITE.blend(Color::new(0, 255, 230), age / 0.14)
                    } else {
                        Color::from_hsv_unit((snap.key_hue[row][col] + age * 0.28).rem_euclid(1.0), 0.95, intensity)
                    };
                    base = add_color(base, trail);
                }
            }
            base
        }
        "key_ripple" => {
            let ambient_h = (0.62 + col as f64 * 0.006 + (t * 0.5).sin() * 0.02).rem_euclid(1.0);
            let mut out = Color::from_hsv_unit(ambient_h, 0.85, 0.20);
            let mut overlap = 0.0f64;
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.65).contains(&age) { continue; }
                let dist = ((row as f64 - rp.row) * 1.65).hypot(col as f64 - rp.col);
                let ring_dist = (dist - age * 21.0).abs();
                if ring_dist < 1.95 {
                    let env = ((ring_dist / 1.95) * (std::f64::consts::PI / 2.0)).cos();
                    let amp = env * env * (1.0 - age / 1.65).powf(1.30);
                    overlap += amp;
                    let s = if dist < 1.2 && age < 0.15 { 0.22 } else { 0.92 };
                    out = add_color(out, Color::from_hsv_unit((rp.hue + dist * 0.035).rem_euclid(1.0), s, amp));
                }
            }
            if overlap > 0.72 {
                out = add_color(out, Color::WHITE.scale(((overlap - 0.72) * 0.65).clamp(0.0, 0.65)));
            }
            if let Some(lp) = snap.last_press[row][col] {
                let age = snap.now.duration_since(lp).as_secs_f64();
                if (0.0..0.65).contains(&age) {
                    out = add_color(out, Color::from_hsv_unit(snap.key_hue[row][col], 0.45, (1.0 - age / 0.65) * 0.92));
                }
            }
            out
        }
        "key_crosshair" => {
            let mut out = Color::from_hsv_unit((0.76 + row as f64 * 0.02).rem_euclid(1.0), 0.85, 0.20);
            let mut beam_hits = 0u8;
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=0.80).contains(&age) { continue; }
                let r_idx = rp.row.round() as usize;
                let c_idx = rp.col.round() as usize;
                if row != r_idx && col != c_idx { continue; }
                let dist = if row == r_idx { (col as f64 - rp.col).abs() } else { (row as f64 - rp.row).abs() * 2.2 };
                let beam_pos = age * 34.0;
                if dist <= beam_pos + 1.5 {
                    let tf = (1.0 - (beam_pos - dist) / 10.5).max(0.0) * (1.0 - age / 0.80);
                    if tf > 0.0 {
                        beam_hits = beam_hits.saturating_add(1);
                        out = add_color(out, Color::from_hsv_unit((rp.hue + 0.12).rem_euclid(1.0), 0.85, (tf * 1.25).min(1.0)));
                    }
                }
            }
            if beam_hits >= 2 {
                out = add_color(out, Color::new(255, 250, 225).scale(0.65));
            }
            if let Some(lp) = snap.last_press[row][col] {
                let age = snap.now.duration_since(lp).as_secs_f64();
                if (0.0..0.9).contains(&age) {
                    let f = 1.0 - age / 0.9;
                    out = add_color(out, Color::new((255.0 * f) as u8, (240.0 * f) as u8, (255.0 * f) as u8));
                }
            }
            out
        }
        "key_supernova" => {
            let mut out = Color::from_hsv_unit(0.45 + row as f64 * 0.015, 0.85, 0.20);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.55).contains(&age) { continue; }
                let dr = row as f64 - rp.row;
                let dc = col as f64 - rp.col;
                let dist = dr.hypot(dc);
                if dist < 2.6 && age < 0.60 {
                    let burst = (1.0 - dist / 2.6) * (1.0 - age / 0.60);
                    out = add_color(out, Color::from_hsv_unit(rp.hue, 0.55, burst * 1.1));
                }
                if dc.abs() <= 1.0 && row as f64 >= rp.row {
                    let drop_dist = (row as f64 - (rp.row + age * 7.8)).abs();
                    if drop_dist < 1.6 {
                        let mut ember = (1.0 - drop_dist / 1.6) * (1.0 - age / 1.55);
                        if dc.abs() > 0.5 { ember *= 0.58; }
                        out = add_color(out, Color::from_hsv_unit((rp.hue + 0.08).rem_euclid(1.0), 0.9, ember));
                    }
                }
                if row == 5 && (0.45..=1.45).contains(&age) && dc.abs() < 2.6 {
                    let splash = (1.0 - dc.abs() / 2.6) * (1.0 - (age - 0.45) / 1.0);
                    out = add_color(out, Color::from_hsv_unit((rp.hue + 0.05).rem_euclid(1.0), 0.72, splash * 0.75));
                }
            }
            out
        }
        "key_heatmap" => {
            let u = col as f64 / 20.0;
            let col_mix = u * u * (3.0 - 2.0 * u);
            let row_warmth = (1.0 - row as f64 / 5.0) * 1.8;
            let shimmer = (t * 1.4 + col as f64 * 0.28 + row as f64 * 0.45).sin() * 0.75;
            let base_temp = smooth_cpu * (1.0 - col_mix) + smooth_gpu * col_mix + row_warmth + shimmer;

            let below_heat = if row < 5 { snap.heat[row + 1][col] * 0.42 } else { 0.0 };
            let kh = (snap.heat[row][col] + below_heat).clamp(0.0, 1.0);
            let sb = (snap.keys_per_sec * 0.11).min(1.0);
            let eff_temp = base_temp + kh * 36.0 + sb * 8.0;
            let (base_col, _) = continuous_thermal_rgb(eff_temp);
            let hw_norm = ((base_temp - 36.0) / 48.0).clamp(0.0, 1.0);
            if kh < 0.015 {
                base_col.scale((0.50 + hw_norm * 0.32 + sb * 0.14).min(1.0))
            } else {
                let mut out = base_col.scale((0.62 + hw_norm * 0.20 + kh * 0.38).min(1.0));
                if kh > 0.60 {
                    let glow = (((kh - 0.60) / 0.40) * 0.78).min(0.78);
                    out = out.blend(Color::new(255, 245, 210), glow);
                }
                out
            }
        }
        "key_synth_wave" => {
            let cf = col as f64;
            let rf = row as f64;
            let wpm = (snap.keys_per_sec * 0.12).clamp(0.0, 1.0);
            let mut out = if row <= 2 {
                let sun_d = (cf - 10.0).hypot(rf - 1.5);
                if sun_d < 3.2 + wpm * 0.9 {
                    let stripe = if row == 2 && ((t * 2.5).sin() > 0.3) { 0.68 } else { 1.0 };
                    Color::new(255, 225, 45).blend(Color::new(255, 0, 128), (rf / 2.2).clamp(0.0, 1.0)).scale(0.62 * stripe + wpm * 0.22)
                } else {
                    let wave = (cf * 0.22 - t * 1.8 + rf * 0.35).sin();
                    Color::from_hsv_unit((0.82 + wave * 0.08).rem_euclid(1.0), 0.90, 0.32)
                }
            } else {
                let grid_z = (rf - 2.0) * 1.6 - t * (2.2 + wpm * 3.0);
                let h_line = (0.5 + 0.5 * (grid_z * 2.4).sin()).powf(3.0);
                Color::new(22, 6, 48).blend(Color::new(255, 0, 165), h_line * 0.55)
            };
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.3).contains(&age) { continue; }
                let dist = ((rf - rp.row) * 1.6).hypot(cf - rp.col);
                let ring_diff = (dist - age * 19.5).abs();
                if ring_diff < 1.8 {
                    let env = 1.0 - ring_diff / 1.8;
                    let fade = 1.0 - age / 1.3;
                    let inv_col = Color::from_hsv_unit(0.50 + dist * 0.02, 0.9, env * fade);
                    out = out.blend(Color::new(0, 255, 255), env * fade * 0.88);
                    out = add_color(out, inv_col.scale(0.5));
                }
            }
            if let Some(lp) = snap.last_press[row][col] {
                let age = snap.now.duration_since(lp).as_secs_f64();
                if (0.0..0.8).contains(&age) {
                    out = out.blend(Color::new(255, 255, 180), (1.0 - age / 0.8).powf(1.5));
                }
            }
            out
        }
        _ => return None,
    };
    Some(out)
}

async fn run_type_follow(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop("type_follow", cancel, fleet, |row, col, t, snap| {
        render_classic_reactive_cell("type_follow", row, col, t, snap, 50.0, 46.0).unwrap_or(Color::BLACK)
    }).await;
}

async fn run_key_ripple(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop("key_ripple", cancel, fleet, |row, col, t, snap| {
        render_classic_reactive_cell("key_ripple", row, col, t, snap, 50.0, 46.0).unwrap_or(Color::BLACK)
    }).await;
}

async fn run_key_crosshair(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop("key_crosshair", cancel, fleet, |row, col, t, snap| {
        render_classic_reactive_cell("key_crosshair", row, col, t, snap, 50.0, 46.0).unwrap_or(Color::BLACK)
    }).await;
}

async fn run_key_supernova(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop("key_supernova", cancel, fleet, |row, col, t, snap| {
        render_classic_reactive_cell("key_supernova", row, col, t, snap, 50.0, 46.0).unwrap_or(Color::BLACK)
    }).await;
}

async fn run_key_heatmap(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    let mut seeded = false;
    let mut last_poll_t = -10.0f64;
    let (mut target_cpu, mut target_gpu) = (50.0f64, 46.0f64);
    let (mut smooth_cpu, mut smooth_gpu) = (50.0f64, 46.0f64);

    run_reactive_loop("key_heatmap", cancel, fleet, move |row, col, t, snap| {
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
        render_classic_reactive_cell("key_heatmap", row, col, t, snap, smooth_cpu, smooth_gpu).unwrap_or(Color::BLACK)
    }).await;
}

async fn run_key_synth_wave(cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    run_reactive_loop("key_synth_wave", cancel, fleet, |row, col, t, snap| {
        render_classic_reactive_cell("key_synth_wave", row, col, t, snap, 50.0, 46.0).unwrap_or(Color::BLACK)
    }).await;
}

pub fn compute_pad_weight(
    input_mode: &str,
    inp: &ControllerInputState,
    snap: &ReactiveSnapshot,
) -> f64 {
    let kbm_age = [
        snap.last_key_time.map(|ts| snap.now.duration_since(ts).as_secs_f64()),
        snap.last_mouse_click.map(|(ts, _)| snap.now.duration_since(ts).as_secs_f64()),
    ]
    .into_iter()
    .flatten()
    .fold(999.0f64, f64::min);

    let live_analog = inp.left_stick_x.hypot(inp.left_stick_y) > 0.08
        || inp.right_stick_x.hypot(inp.right_stick_y) > 0.08
        || inp.left_trigger > 0.08
        || inp.right_trigger > 0.08
        || inp.buttons_mask != 0;
    let pad_age = if live_analog {
        0.0
    } else if let Some(last) = inp.last_input_at {
        (Utc::now() - last).num_milliseconds().max(0) as f64 / 1000.0
    } else {
        999.0
    };

    match input_mode {
        "pad" => {
            if kbm_age < 2.5 && pad_age > 1.0 {
                0.60
            } else {
                0.95
            }
        }
        "kbm" => {
            if pad_age < 4.0 && pad_age < kbm_age {
                0.70
            } else {
                0.05
            }
        }
        _ => {
            // "hybrid"
            if pad_age < 8.0 && pad_age <= kbm_age {
                1.0
            } else if kbm_age < 8.0 && kbm_age < pad_age {
                0.0
            } else {
                0.5
            }
        }
    }
}

#[derive(Clone)]
pub struct GameMusicFusionInput {
    pub mode: String,
    pub spectrum_mix: f64,
    pub beat_mix: f64,
    pub palette_mix: f64,
    pub sample: crate::music::MusicSample,
    pub colors: crate::music::SpectrumColorFrame,
    pub bar_heights: [f64; 21],
    pub peaks: [f64; 21],
    pub active: bool,
}

pub fn render_game_mechanics_frame(
    theme: &GameGenerativeTheme,
    inp: &ControllerInputState,
    snap: &ReactiveSnapshot,
    screen: &ScreenColorSnapshot,
    wave_h: &[[f64; 21]; 6],
    wave_hue: &[[f64; 21]; 6],
    audio_level: f64,
    t: f64,
) -> (Vec<Color>, Color, Color) {
    render_game_mechanics_frame_with_fusion(theme, inp, snap, screen, wave_h, wave_hue, audio_level, t, None)
}

#[allow(clippy::too_many_arguments)]
pub fn render_game_mechanics_frame_with_fusion(
    theme: &GameGenerativeTheme,
    inp: &ControllerInputState,
    snap: &ReactiveSnapshot,
    screen: &ScreenColorSnapshot,
    wave_h: &[[f64; 21]; 6],
    wave_hue: &[[f64; 21]; 6],
    audio_level: f64,
    t: f64,
    fusion: Option<&GameMusicFusionInput>,
) -> (Vec<Color>, Color, Color) {
    let sb = if screen.enabled && screen.valid {
        (screen.blend * screen.validity).clamp(0.0, 0.88)
    } else {
        0.0
    };
    let fuse = fusion.filter(|f| f.active && f.mode != "off");
    let fuse_mode = fuse.map(|f| f.mode.as_str()).unwrap_or("off");
    let do_spectrum = matches!(fuse_mode, "full" | "spectrum_overlay");
    let do_beats = matches!(fuse_mode, "full" | "beat_mechanics");
    let do_zone_split = fuse_mode == "zone_split";
    let pal_mix = fuse.map(|f| f.palette_mix.clamp(0.0, 1.0)).unwrap_or(0.0);
    let spec_mix = fuse.map(|f| f.spectrum_mix.clamp(0.0, 1.0)).unwrap_or(0.0);
    let bm = if do_beats {
        fuse.map(|f| f.beat_mix.clamp(0.0, 1.0)).unwrap_or(0.0)
    } else {
        0.0
    };
    let ms = fuse.map(|f| f.sample);
    let kick = ms.map(|s| s.kick).unwrap_or(0.0) * bm;
    let snare = ms.map(|s| s.snare).unwrap_or(0.0) * bm;
    let hihat = ms.map(|s| s.hihat).unwrap_or(0.0) * bm;
    let beat = ms.map(|s| s.beat).unwrap_or(0.0);

    let pal: [Color; 4] = std::array::from_fn(|i| {
        let mut base = theme.ambient_palette[i];
        if sb > 0.01 {
            base = base.blend(screen.palette[i], sb * 0.75);
        }
        if let Some(f) = fuse {
            if pal_mix > 0.01 {
                base = base.blend(f.colors.pal[i], pal_mix);
            }
        }
        base
    });
    let spd = if theme.wave_speed_scale > 0.0 {
        theme.wave_speed_scale
    } else {
        1.0
    };
    let mech = if theme.mechanics_profile.is_empty() {
        "open_world_hybrid"
    } else {
        theme.mechanics_profile.as_str()
    };
    let pad_w = compute_pad_weight(&theme.input_mode, inp, snap);
    let kbm_w = (1.0 - pad_w).clamp(0.0, 1.0);

    let lt = inp.left_trigger.clamp(0.0, 1.0);
    let rt = inp.right_trigger.clamp(0.0, 1.0);
    let lx = inp.left_stick_x.clamp(-1.0, 1.0);
    let ly = inp.left_stick_y.clamp(-1.0, 1.0);
    let rx = inp.right_stick_x.clamp(-1.0, 1.0);
    let ry = inp.right_stick_y.clamp(-1.0, 1.0);
    let l_mag = lx.hypot(ly).min(1.0);
    let r_mag = rx.hypot(ry).min(1.0);
    let w_held = snap.last_press[2][3].map(|ts| snap.now.duration_since(ts).as_secs_f64() < 0.22).unwrap_or(false);
    let s_held = snap.last_press[3][3].map(|ts| snap.now.duration_since(ts).as_secs_f64() < 0.22).unwrap_or(false);
    let beat_throttle = if matches!(mech, "podracer" | "arena_racer" | "space_flight" | "mecha") {
        kick * 0.45
    } else {
        0.0
    };
    let eff_throttle = rt.max(if w_held { 0.75 } else { 0.0 }).max(beat_throttle).clamp(0.0, 1.0);
    let eff_brake = lt.max(if s_held { 0.70 } else { 0.0 });

    let lmb_age = snap
        .last_mouse_click
        .map(|(ts, _)| snap.now.duration_since(ts).as_secs_f64())
        .unwrap_or(99.0);
    let mouse_burst = if (0.0..0.24).contains(&lmb_age) {
        (1.0 - lmb_age / 0.24).powf(1.5)
    } else {
        0.0
    };

    let mut kbd = vec![Color::BLACK; 126];
    let audio_glow = (audio_level * 0.45).clamp(0.0, 0.45);

    for row in 0..6usize {
        let rf = row as f64;
        for col in 0..21usize {
            let cf = col as f64;
            let (ocean, pal_pos) = match theme.motion_hint.as_str() {
                "tactical_scan" => {
                    let beam = ((cf - (t * 4.2 * spd) % 21.0) * 0.45).cos();
                    let o = 0.65 * beam + 0.35 * (rf * 0.75 - t * 1.1 * spd).sin();
                    (o, t * 0.34 * spd + cf * 0.11 + o * 0.45)
                }
                "neon_stream" => {
                    let flow = t * (2.0 + eff_throttle * 3.8) * spd;
                    let tilt = lx * (rf - 2.5) * 0.55;
                    let o = ((cf * 0.30 - flow + tilt).sin() + (cf * 0.14 - flow * 0.65 - rf * 0.35).cos()) * 0.5;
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

            let base_gain = 0.28 + 0.18 * (0.5 + 0.5 * ocean);
            let mut out = blend_palette(&pal, pal_pos).scale(base_gain);

            // Live direct screen ambient color sync (smooth crossfade toward real level biome)
            if sb > 0.01 {
                let sc = screen.grid[row][col];
                out = out.blend(sc, sb * 0.82);
            }

            // Music spectrum underlay (rendered under game mechanics, highlights, and ripples)
            if let Some(f) = fuse {
                let ci = col.min(19);
                let col_mix = (pal_mix + 0.15).clamp(0.0, 1.0);
                let bar_base = pal[ci % 3].blend(f.colors.col_base[ci], col_mix);
                let bar_top = pal[(ci + 1) % 3].blend(f.colors.col_top[ci], col_mix);
                if do_spectrum && spec_mix > 0.01 {
                    let from_bot = (5 - row) as f64;
                    let bar_h = f.bar_heights[col];
                    if bar_h > from_bot {
                        let fill = (bar_h - from_bot).clamp(0.0, 1.0).powf(1.25);
                        let mut bar_c = bar_base.blend(bar_top, (from_bot / 5.0).powf(1.1));
                        if bar_h - from_bot < 0.85 {
                            bar_c = bar_c.blend(f.colors.highlight, (0.35 + beat * 0.40) * fill);
                        }
                        out = out.blend(bar_c, (fill * spec_mix).clamp(0.0, 0.92));
                    }
                    let pk = f.peaks[col];
                    if pk > 0.35 {
                        let cd = (pk - (from_bot + 0.5)).abs();
                        if cd < 0.50 {
                            let w = (-(cd * cd) / 0.08).exp().max(1.0 - cd / 0.50);
                            let cap_c = f.colors.highlight.blend(bar_top, 0.30).blend(Color::WHITE, 0.22);
                            out = out.blend(cap_c, (w * spec_mix * 0.92).clamp(0.0, 0.92));
                        }
                    }
                } else if do_zone_split && row == 0 && spec_mix > 0.01 {
                    let bv = (f.bar_heights[col] / 6.0).clamp(0.0, 1.0);
                    if bv > 0.05 {
                        let strip_c = bar_base.blend(bar_top, bv).blend(f.colors.highlight, beat * 0.35);
                        out = out.blend(strip_c, (bv * spec_mix * 0.45).clamp(0.0, 0.65));
                    }
                }
            }

            // Mechanics-specific telemetry & reactive layer
            match mech {
                "podracer" => {
                    // Dual pod-engine afterburner rails on left/right outer columns
                    let edge_dist = (cf.min(20.0 - cf)).max(0.0);
                    let slip = (t * (4.5 + eff_throttle * 9.0) * spd - (cf - 10.0 - lx * 4.5).abs() * 0.55).cos() * 0.5 + 0.5;
                    if edge_dist <= 3.0 {
                        let rail = (1.0 - edge_dist / 3.2).powf(1.25);
                        let burner = pal[1].blend(pal[0], (eff_throttle * 0.85).clamp(0.0, 1.0));
                        let power = rail * (0.28 + eff_throttle * 0.72 * (0.65 + 0.35 * slip));
                        out = out.blend(burner, power.clamp(0.0, 0.95));
                    }
                    // Lateral steering slipstream sweep
                    if lx.abs() > 0.08 {
                        let side = if lx > 0.0 { cf / 20.0 } else { (20.0 - cf) / 20.0 };
                        out = out.blend(pal[1], (side * lx.abs() * 0.62).clamp(0.0, 0.68));
                    }
                    // Airbrake / drift crimson wash inward from edges
                    if eff_brake > 0.06 {
                        let brake_w = (1.0 - (cf - 10.0).abs() / 12.0).max(0.15) * eff_brake;
                        out = out.blend(pal[2], (brake_w * 0.82).clamp(0.0, 0.90));
                    }
                    // Top/bottom cockpit speed trim
                    if row == 0 || row == 5 {
                        out = add_color(out, pal[0].scale(eff_throttle * 0.24 * slip + audio_glow * 0.15));
                    }
                }
                "sim_racer" => {
                    // Row 0 progressive RPM shift-light tach
                    if row == 0 && (1..=19).contains(&col) {
                        let u = (col - 1) as f64 / 18.0;
                        let rpm = eff_throttle.max(0.12);
                        if u <= rpm {
                            let tach = if u < 0.55 {
                                Color::new(20, 240, 100)
                            } else if u < 0.82 {
                                Color::new(255, 195, 20)
                            } else {
                                Color::new(255, 30, 35)
                            };
                            let strobe = if rpm > 0.90 && (t * 16.0).sin() > 0.0 { 1.0 } else { 0.82 };
                            out = out.blend(tach, strobe);
                        }
                    }
                    if row == 5 && eff_brake > 0.08 {
                        out = out.blend(Color::new(255, 22, 22), eff_brake * 0.88);
                    }
                    if do_beats && bm > 0.01 {
                        if (col == 0 || col == 20) && kick > 0.10 {
                            out = add_color(out, pal[1].scale(kick * 0.55));
                        }
                        if row == 5 && snare > 0.12 {
                            out = add_color(out, pal[0].scale(snare * 0.45));
                        }
                    }
                    if lx.abs() > 0.08 {
                        let side = if lx > 0.0 { cf / 20.0 } else { (20.0 - cf) / 20.0 };
                        out = out.blend(pal[0], side * lx.abs() * 0.45);
                    }
                }
                "arena_racer" => {
                    let diag = ((cf * 0.35 + rf * 0.7 - t * (5.0 + eff_throttle * 7.0)).sin() * 0.5 + 0.5).powf(2.0);
                    let team = if col < 10 { pal[0] } else { pal[1] };
                    out = out.blend(team, 0.25 + eff_throttle * 0.45 * diag);
                    if eff_brake > 0.1 {
                        out = out.blend(pal[2], eff_brake * 0.55);
                    }
                }
                "fps_tactical" | "fps_arena" => {
                    if mouse_burst > 0.01 && col >= 12 {
                        let falloff = ((col as f64 - 12.0) / 8.0).clamp(0.0, 1.0);
                        out = add_color(out, Color::WHITE.blend(pal[0], 0.45).scale(mouse_burst * (0.4 + 0.6 * falloff)));
                    }
                }
                "mecha" => {
                    if col < 10 && eff_brake > 0.08 {
                        out = out.blend(pal[1], eff_brake * 0.75);
                    }
                    if col >= 10 && eff_throttle > 0.08 {
                        out = out.blend(pal[0], eff_throttle * 0.80);
                    }
                    if (col as f64 - 10.0).abs() < 3.0 {
                        let core = eff_throttle.max(eff_brake);
                        out = add_color(out, pal[0].scale(core * 0.45));
                    }
                }
                "souls_action" => {
                    let ember = ((cf * 0.45 + (t * 0.8 + rf * 0.9).sin()).sin() * 0.5 + 0.5).powf(3.0);
                    out = add_color(out, pal[0].scale(ember * 0.22 * (1.0 - rf / 6.0)));
                }
                "space_flight" => {
                    let horizon_r = 2.5 + ly * 1.8 + (cf - 10.0) * (lx * 0.18);
                    let hdist = (rf - horizon_r).abs();
                    if hdist < 1.1 {
                        let hline = (1.0 - hdist / 1.1) * (0.28 + 0.35 * l_mag.max(r_mag));
                        out = out.blend(pal[1], hline);
                    }
                    if eff_throttle > 0.1 {
                        let warp = ((cf - 10.0).abs() / 10.0) * eff_throttle;
                        out = add_color(out, pal[0].scale(warp * 0.42));
                    }
                }
                "builder_tactical" => {
                    if mouse_burst > 0.01 && row >= 1 && row <= 4 && col >= 14 {
                        out = add_color(out, pal[1].scale(mouse_burst * 0.55));
                    }
                }
                "trick_arcade" => {
                    if r_mag > 0.12 {
                        let dist = ((cf - (14.5 + rx * 4.0)).hypot(rf - (2.8 - ry * 2.0))).max(0.0);
                        if dist < 5.5 {
                            out = out.blend(pal[1], (1.0 - dist / 5.5) * r_mag * 0.72);
                        }
                    }
                    if l_mag > 0.12 {
                        let dist = ((cf - (4.5 + lx * 4.0)).hypot(rf - (2.8 - ly * 2.0))).max(0.0);
                        if dist < 5.5 {
                            out = out.blend(pal[0], (1.0 - dist / 5.5) * l_mag * 0.65);
                        }
                    }
                }
                "chill_audio_table" => {
                    out = out.scale(0.88 + audio_glow * 0.85);
                }
                _ => {
                    // open_world_hybrid
                    if pad_w > 0.6 && eff_throttle > 0.1 {
                        let side = (cf - 10.0).abs() / 10.0;
                        out = out.blend(pal[1], side * eff_throttle * 0.42);
                    } else if mouse_burst > 0.01 && col >= 14 {
                        out = add_color(out, pal[0].scale(mouse_burst * 0.45));
                    }
                }
            }

            // Universal beat accents (kick perimeter shock, snare row-0/edge flash, hi-hat shimmer)
            if do_beats && bm > 0.01 && mech != "sim_racer" {
                let hi_col = fuse.map(|f| f.colors.highlight).unwrap_or(pal[1]);
                if kick > 0.12 && (col <= 1 || col >= 19 || row == 5) {
                    out = add_color(out, pal[0].blend(hi_col, 0.35).scale(kick * 0.52));
                }
                if snare > 0.12 && (row == 0 || col <= 2 || col >= 18) {
                    out = add_color(out, hi_col.scale(snare * 0.42));
                }
                if hihat > 0.15 && row == 0 && (col % 2 == 0) {
                    out = add_color(out, Color::WHITE.blend(hi_col, 0.55).scale(hihat * 0.38));
                }
            }

            // Key highlights: clean on pad-primary games (zero WASD clutter!), crisp on KBM/hybrid
            let (hl_col, hl_mix) = eval_context_key_highlight_with_mode(theme, &pal, row, col, t, pad_w, kbm_w);
            if hl_mix > 0.0 {
                out = out.blend(hl_col, hl_mix);
            }

            // Ripple wave equation overlay from controller analogs/triggers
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

            // Keyboard / mouse click ripples
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.25).contains(&age) {
                    continue;
                }
                let dist = (cf - rp.col).hypot((rf - rp.row) * 1.38);
                let delta = dist - age * (17.5 * spd);
                if delta < 1.8 && delta > -4.8 {
                    let env = (-(delta * delta) / 3.2).exp() * (1.0 - age / 1.25).powf(1.45);
                    let osc = 0.5 + 0.5 * (delta * 2.1).cos();
                    let anchor = (rp.col.round() as isize * 7 + rp.row.round() as isize * 13).rem_euclid(4) as usize;
                    let rp_col = pal[anchor].blend(pal[(anchor + 1) % 4], (-delta / 3.6).clamp(0.0, 1.0));
                    out = out.blend(rp_col, env * (0.35 + 0.65 * osc) * 0.92);
                }
            }

            kbd[row * 21 + col] = out;
        }
    }

    let live_primary = pal[0].blend(pal[1], eff_throttle * 0.45 + mouse_burst * 0.3);
    let live_secondary = pal[1].blend(pal[2], eff_brake * 0.65);
    (kbd, live_primary, live_secondary)
}

async fn run_controller_hud(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) {
    ensure_controller_tracker_started();
    ensure_key_tracker_started();
    let mut mods = ModifierDriver::new(theme_id);
    let mut anim_t = 0.0f64;
    let mut last_tick = std::time::Instant::now();
    let mut wave_h = [[0.0f64; 21]; 6];
    let mut wave_prev = [[0.0f64; 21]; 6];
    let mut wave_hue = [[0.0f64; 21]; 6];
    let mut spec_peaks = [0.0f64; 21];
    let mut spec_vel = [0.0f64; 21];
    let mut spec_hold = [std::time::Instant::now(); 21];
    let mut media_idle_since: Option<std::time::Instant> = None;
    let mut ticker = tokio::time::interval(Duration::from_millis(25));
    let dt = 0.025;

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mark_screen_sampler_active();
                let now = std::time::Instant::now();
                let real_dt = now.duration_since(last_tick).as_secs_f64().clamp(0.005, 0.10);
                last_tick = now;
                mods.step(real_dt);
                anim_t += mods.effective_dt(real_dt);
                let t = anim_t;
                let ctl_st = get_controller_status();
                let g_theme = get_active_game_theme();
                let snap = snapshot_reactive_keys();
                let screen = get_screen_color_snapshot();
                let cfg = arco_media::get_music_audio_config();
                let media = arco_media::get_media_playback_state();
                let ms = crate::music::sample_music_frame();

                let fusion_active = if cfg.game_music_fusion == "off" {
                    media_idle_since = None;
                    false
                } else if cfg.game_music_trigger == "media_only" {
                    if media.is_playing {
                        media_idle_since = None;
                        true
                    } else {
                        let since = *media_idle_since.get_or_insert(now);
                        now.duration_since(since).as_secs_f64() < cfg.pause_deadband_sec && ms.active
                    }
                } else {
                    media_idle_since = None;
                    ms.active || media.is_playing
                };

                let mut bar_heights = [0.0f64; 21];
                let fusion_input = if fusion_active {
                    for col in 0..21usize {
                        let bv = crate::music::sample_col_band(&ms, col);
                        bar_heights[col] = if ms.active { (bv * 6.0).clamp(0.0, 6.0) } else { 0.0 };
                    }
                    crate::music::step_gravity_peaks(
                        &bar_heights,
                        &mut spec_peaks,
                        &mut spec_vel,
                        &mut spec_hold,
                        now,
                        dt,
                        160,
                        13.0,
                    );
                    let sc = crate::music::get_live_spectrum_colors(&g_theme.ambient_palette, ms, now);
                    if (cfg.game_music_fusion == "full" || cfg.game_music_fusion == "beat_mechanics") && ms.kick > 0.45 {
                        wave_h[5][10] += ms.kick * cfg.game_music_beat_mix * 0.42;
                        wave_hue[5][10] = sc.highlight.to_hsv_unit().0;
                    }
                    Some(GameMusicFusionInput {
                        mode: cfg.game_music_fusion.clone(),
                        spectrum_mix: cfg.game_music_spectrum_mix,
                        beat_mix: cfg.game_music_beat_mix,
                        palette_mix: cfg.game_music_palette_mix,
                        sample: ms,
                        colors: sc,
                        bar_heights,
                        peaks: spec_peaks,
                        active: true,
                    })
                } else {
                    for i in 0..21 {
                        spec_peaks[i] = (spec_peaks[i] - 0.15).max(0.0);
                    }
                    None
                };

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
                        next_hue[r][c] = wave_hue[r][c] * 0.82
                            + 0.18 * (wave_hue[r][c.saturating_sub(1)] + wave_hue[r][(c + 1).min(20)]) * 0.5;
                    }
                }
                wave_prev = wave_h;
                wave_h = next_h;
                wave_hue = next_hue;

                let (base_kbd, live_primary, live_secondary) = render_game_mechanics_frame_with_fusion(
                    &g_theme,
                    &ctl_st.input,
                    &snap,
                    &screen,
                    &wave_h,
                    &wave_hue,
                    ms.level,
                    t,
                    fusion_input.as_ref(),
                );
                // Layer 8BitDo button kinetic wave morphologies (BowWake, TidalBore, DiamondShock, SpiralVortex, CrossBeam)
                let kbd = apply_controller_overlay_to_zone(KEYBOARD_ZONE, &base_kbd);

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

                let mut arrays = if let Some(ref f) = fusion_input {
                    if f.mode == "zone_split" || f.mode == "full" {
                        let pm = if f.mode == "zone_split" {
                            f.palette_mix.max(0.45)
                        } else {
                            f.palette_mix
                        };
                        let periph_pal: Vec<Color> = (0..4)
                            .map(|i| g_theme.ambient_palette[i].blend(f.colors.pal[i], pm))
                            .collect();
                        let mut zmap = crate::music::sync_peripherals_with_highlight(
                            &fleet,
                            kbd.clone(),
                            &periph_pal,
                            f.colors.highlight,
                            ms,
                            now,
                        );
                        if let Some(flash) = mouse_flash {
                            for zi in 5..=7 {
                                if let Some(buf) = zmap.get_mut(&zi) {
                                    for c in buf.iter_mut() {
                                        *c = add_color(*c, flash);
                                    }
                                }
                            }
                        }
                        zmap
                    } else {
                        HashMap::new()
                    }
                } else {
                    HashMap::new()
                };

                if arrays.is_empty() {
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
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays_reactive(&arrays);
                let out_primary = if let Some(ref f) = fusion_input {
                    live_primary.blend(f.colors.highlight, (ms.kick * f.beat_mix * 0.45).clamp(0.0, 0.55))
                } else {
                    live_primary
                };
                update_controller_rig_palette(out_primary, live_secondary);
            }
        }
    }
}

pub fn eval_context_key_highlight(th: &GameGenerativeTheme, row: usize, col: usize, t: f64) -> (Color, f64) {
    let kbm_w = if th.input_mode == "pad" { 0.0 } else { 1.0 };
    eval_context_key_highlight_with_mode(th, &th.ambient_palette, row, col, t, 1.0 - kbm_w, kbm_w)
}

fn eval_context_key_highlight_with_mode(
    th: &GameGenerativeTheme,
    pal: &[Color; 4],
    row: usize,
    col: usize,
    t: f64,
    pad_w: f64,
    kbm_w: f64,
) -> (Color, f64) {
    let (p0, p1, p2) = (pal[0], pal[1], pal[2]);
    let breath = 0.42 + 0.14 * ((t * 1.6 + col as f64 * 0.15).sin() + 1.0) * 0.5;
    let is_esc = row == 0 && col == 0;
    let is_enter = row == 3 && (13..=15).contains(&col);

    // Pad-primary games keep the matrix clean (only subtle ESC/Enter utility anchors)
    if pad_w >= 0.75 && th.kind == "game" {
        if is_esc {
            return (p2, breath * 0.42);
        }
        if is_enter {
            return (p0, breath * 0.25);
        }
        return (Color::BLACK, 0.0);
    }

    let is_wasd = (row == 2 && col == 3) || (row == 3 && (2..=4).contains(&col));
    let is_arrows = (row == 4 && col == 15) || (row == 5 && (14..=16).contains(&col));
    let is_space = row == 5 && (5..=9).contains(&col);
    let is_mods = ((row == 4 || row == 5) && col <= 1) || (row == 5 && (col == 4 || col == 12 || col == 13));
    let is_f1_f12 = row == 0 && (1..=12).contains(&col);
    let is_num = row == 1 && (1..=10).contains(&col);
    let w_scale = if th.kind == "game" { kbm_w.max(0.20) } else { 1.0 };

    match th.key_profile.as_str() {
        "fps_wasd" => {
            if is_wasd { return (p0, breath * 1.15 * w_scale); }
            if (row == 2 && matches!(col, 2 | 4 | 5)) || (row == 3 && matches!(col, 5 | 6)) || is_space { return (p1, breath * 0.90 * w_scale); }
            if is_num && col <= 5 { return (p2, breath * 0.72 * w_scale); }
        }
        "rpg_spellbar" => {
            if is_num { return (p1, breath * 1.05 * w_scale); }
            if is_f1_f12 && col <= 4 { return (p2, breath * 0.85 * w_scale); }
            if is_wasd || (row == 2 && col == 9) || (row == 4 && col == 9) { return (p0, breath * 0.95 * w_scale); }
        }
        "rts_grid" => {
            if is_num || is_arrows { return (p1, breath * 1.00 * w_scale); }
            if is_mods || (row == 3 && (col == 2 || col == 3)) || (row == 4 && col == 7) { return (p0, breath * 0.88 * w_scale); }
        }
        "racing_sim" => {
            if is_wasd || is_arrows || is_space { return (p0, breath * 1.15 * w_scale); }
            if row == 2 && matches!(col, 2 | 4 | 5) { return (p1, breath * 0.85 * w_scale); }
        }
        "arcade_pad" | "retro_dos" => {
            if is_wasd || is_arrows || is_space || is_enter { return (p0, breath * 1.05 * w_scale); }
            if (row == 4 && (3..=5).contains(&col)) || (is_f1_f12 && col <= 4) { return (p1, breath * 0.90 * w_scale); }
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

#[cfg(test)]
mod tests {
    use super::*;
    use arco_hid::synthesize_context_theme;

    fn empty_snap() -> ReactiveSnapshot {
        let now = std::time::Instant::now();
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

    #[test]
    fn podracer_pad_mode_skips_wasd_clutter_and_reacts_to_triggers() {
        let th = synthesize_context_theme("steam_4078430", "STAR WARS: Galactic Racer™", "steam", "game", "");
        let snap = empty_snap();
        let screen = ScreenColorSnapshot::default();
        let wh = [[0.0f64; 21]; 6];
        let whue = [[0.0f64; 21]; 6];

        // Idle W key should NOT receive bright WASD highlight on pad-primary podracer
        let (_, hl_w) = eval_context_key_highlight(&th, 2, 3, 1.0);
        assert_eq!(hl_w, 0.0, "pad-primary podracer should not clutter WASD keys");

        let idle_inp = ControllerInputState::default();
        let (kbd_idle, _, _) = render_game_mechanics_frame(&th, &idle_inp, &snap, &screen, &wh, &whue, 0.0, 1.0);

        let boost_inp = ControllerInputState {
            active: true,
            right_trigger: 1.0,
            ..Default::default()
        };
        let (kbd_boost, p1, _) = render_game_mechanics_frame(&th, &boost_inp, &snap, &screen, &wh, &whue, 0.2, 1.0);
        assert_ne!(kbd_idle[2 * 21], kbd_boost[2 * 21], "RT throttle must flare outer pod-engine rail");
        assert!(!p1.is_black());

        let brake_inp = ControllerInputState {
            active: true,
            left_trigger: 1.0,
            ..Default::default()
        };
        let (kbd_brake, _, p2) = render_game_mechanics_frame(&th, &brake_inp, &snap, &screen, &wh, &whue, 0.0, 1.0);
        assert_ne!(kbd_idle[2 * 21 + 10], kbd_brake[2 * 21 + 10], "LT brake must wash crimson inward");
        assert!(p2.r > p2.g, "brake secondary palette should pull crimson");
    }

    #[test]
    fn screen_color_snapshot_blends_live_level_colors() {
        let th = synthesize_context_theme("steam_4078430", "STAR WARS: Galactic Racer™", "steam", "game", "");
        let snap = empty_snap();
        let wh = [[0.0f64; 21]; 6];
        let whue = [[0.0f64; 21]; 6];
        let inp = ControllerInputState::default();

        let screen_off = ScreenColorSnapshot::default();
        let (kbd_off, _, _) = render_game_mechanics_frame(&th, &inp, &snap, &screen_off, &wh, &whue, 0.0, 1.0);

        let emerald = Color::new(10, 245, 90);
        let screen_on = ScreenColorSnapshot {
            enabled: true,
            blend: 0.85,
            valid: true,
            validity: 1.0,
            grid: [[emerald; 21]; 6],
            palette: [emerald; 4],
            avg_color: emerald,
            last_sample_ms: 0.7,
        };
        let (kbd_on, _, _) = render_game_mechanics_frame(&th, &inp, &snap, &screen_on, &wh, &whue, 0.0, 1.0);
        assert!(kbd_on[2 * 21 + 10].g > kbd_off[2 * 21 + 10].g + 60, "live emerald screen should shift mid-matrix green strongly");
    }

    #[test]
    fn reactive_themes_includes_all_27_entries() {
        assert_eq!(REACTIVE_THEMES.len(), 27);
        assert!(REACTIVE_THEMES.iter().any(|t| t.id == "key_tesla_arc"));
        assert!(REACTIVE_THEMES.iter().any(|t| t.id == "key_zen_sand"));
    }

    #[test]
    fn game_music_fusion_layers_spectrum_beats_and_palette_mix() {
        let th = synthesize_context_theme("steam_4078430", "STAR WARS: Galactic Racer™", "steam", "game", "");
        let snap = empty_snap();
        let screen = ScreenColorSnapshot::default();
        let wh = [[0.0f64; 21]; 6];
        let whue = [[0.0f64; 21]; 6];
        let inp = ControllerInputState::default();

        let (base_kbd, _, _) = render_game_mechanics_frame(&th, &inp, &snap, &screen, &wh, &whue, 0.0, 1.0);

        let loud_ms = crate::music::MusicSample {
            level: 0.9,
            beat: 0.85,
            kick: 0.95,
            snare: 0.85,
            hihat: 0.90,
            bass: 0.9,
            mid: 0.8,
            high: 0.85,
            bands: [0.85; 8],
            bands20: [0.85; 20],
            active: true,
        };
        let magenta = Color::new(255, 0, 180);
        let cyan = Color::new(0, 240, 255);
        let sc = crate::music::SpectrumColorFrame {
            col_base: [magenta; 20],
            col_top: [cyan; 20],
            highlight: Color::new(255, 250, 90),
            pal: [magenta, cyan, Color::new(255, 200, 0), Color::new(12, 8, 24)],
        };
        let fusion_full = GameMusicFusionInput {
            mode: "full".to_string(),
            spectrum_mix: 0.75,
            beat_mix: 0.9,
            palette_mix: 0.65,
            sample: loud_ms,
            colors: sc,
            bar_heights: [5.2; 21],
            peaks: [5.5; 21],
            active: true,
        };

        let (fused_kbd, _, _) = render_game_mechanics_frame_with_fusion(
            &th, &inp, &snap, &screen, &wh, &whue, loud_ms.level, 1.0, Some(&fusion_full),
        );
        assert_ne!(fused_kbd[5 * 21 + 10], base_kbd[5 * 21 + 10], "spectrum underlay + palette mix must color bottom row");
        assert_ne!(fused_kbd[0 * 21 + 10], base_kbd[0 * 21 + 10], "peak caps/snare/hihat must light top row");

        // Beat mechanics alone should differ strongly from silent base
        let fusion_beats = GameMusicFusionInput {
            mode: "beat_mechanics".to_string(),
            spectrum_mix: 0.0,
            beat_mix: 1.0,
            palette_mix: 0.0,
            ..fusion_full.clone()
        };
        let (beats_kbd, _, _) = render_game_mechanics_frame_with_fusion(
            &th, &inp, &snap, &screen, &wh, &whue, loud_ms.level, 1.0, Some(&fusion_beats),
        );
        assert_ne!(beats_kbd[2 * 21], base_kbd[2 * 21], "kick beat must drive podracer outer rail");

        // Off mode stays identical to pure game frame at the same audio_level
        let (base_loud, _, _) = render_game_mechanics_frame(&th, &inp, &snap, &screen, &wh, &whue, loud_ms.level, 1.0);
        let fusion_off = GameMusicFusionInput {
            mode: "off".to_string(),
            ..fusion_full
        };
        let (off_kbd, _, _) = render_game_mechanics_frame_with_fusion(
            &th, &inp, &snap, &screen, &wh, &whue, loud_ms.level, 1.0, Some(&fusion_off),
        );
        assert_eq!(off_kbd, base_loud, "off fusion must leave game frame unchanged");
    }
}
