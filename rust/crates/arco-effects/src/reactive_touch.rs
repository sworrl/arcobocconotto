use std::sync::Arc;
use tokio::sync::watch;

use arco_core::Color;
use arco_hid::Fleet;

use crate::key_tracker::ReactiveSnapshot;
use crate::reactive::{add_color, run_reactive_loop};
use crate::themes::{MotionType, ThemeDef};

pub const EXTRA_REACTIVE_THEMES: &[ThemeDef] = &[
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

fn dist_to_segment(px: f64, py: f64, ax: f64, ay: f64, bx: f64, by: f64) -> (f64, f64) {
    let dx = bx - ax;
    let dy = by - ay;
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-6 {
        return ((px - ax).hypot(py - ay), 0.0);
    }
    let u = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
    let qx = ax + u * dx;
    let qy = ay + u * dy;
    ((px - qx).hypot(py - qy), u)
}

fn hash01(seed: u64) -> f64 {
    let mut x = seed.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    ((x & 0xFFFFFF) as f64) / (0x1000000 as f64)
}

fn eval_press_age(snap: &ReactiveSnapshot, row: usize, col: usize) -> Option<f64> {
    snap.last_press[row][col].map(|lp| snap.now.duration_since(lp).as_secs_f64())
}

pub fn render_extra_touch_cell(name: &str, row: usize, col: usize, t: f64, snap: &ReactiveSnapshot, sim_val: f64) -> Color {
    let rf = row as f64;
    let cf = col as f64;
    let wpm = (snap.keys_per_sec * 0.14).clamp(0.0, 1.0);

    match name {
        "key_tesla_arc" => {
            let mut out = Color::new(8, 16, 40);
            let trail = &snap.recent_trail;
            for pair in trail.windows(2) {
                let (r0, c0, _, h0) = pair[0];
                let (r1, c1, ts1, _) = pair[1];
                let age = snap.now.duration_since(ts1).as_secs_f64();
                if !(0.0..=0.85).contains(&age) { continue; }
                let (d_raw, u) = dist_to_segment(cf, rf * 1.45, c0, r0 * 1.45, c1, r1 * 1.45);
                let jag = ((u * 14.0 + t * 48.0 + c0 * 2.3).sin() * 0.85).abs();
                let d = (d_raw - jag * 0.55).abs();
                if d < 1.35 {
                    let fade = (1.0 - age / 0.85).powf(1.3);
                    let flicker = 0.6 + 0.4 * (t * 62.0 + u * 21.0).sin().abs();
                    let amp = (1.0 - d / 1.35) * fade * flicker;
                    let col_arc = Color::from_hsv_unit((0.55 + h0 * 0.22).rem_euclid(1.0), 0.72, 1.0).blend(Color::WHITE, amp * 0.75);
                    out = add_color(out, col_arc.scale(amp));
                }
            }
            if let Some(age) = eval_press_age(snap, row, col) {
                if age < 0.75 {
                    let f = (1.0 - age / 0.75).powf(1.5);
                    out = add_color(out, Color::new(140, 225, 255).blend(Color::WHITE, f * 0.85).scale(f));
                }
            }
            out
        }
        "key_constellation" => {
            let twinkle = 0.14 + 0.14 * (t * 1.8 + cf * 2.1 + rf * 3.7).sin().powi(2);
            let mut out = Color::new(8, 14, 34).blend(Color::new(110, 165, 255), twinkle * 0.35);
            let n = snap.recent_trail.len();
            for i in 0..n {
                let (r0, c0, ts0, _) = snap.recent_trail[i];
                let age0 = snap.now.duration_since(ts0).as_secs_f64();
                if age0 > 3.2 { continue; }
                let fade0 = (1.0 - age0 / 3.2).powf(1.1);
                let sd = (cf - c0).hypot((rf - r0) * 1.45);
                if sd < 1.3 {
                    let glow = (1.0 - sd / 1.3).powf(1.6) * fade0;
                    out = add_color(out, Color::new(255, 240, 195).scale(glow));
                }
                if i + 1 < n {
                    let (r1, c1, ts1, _) = snap.recent_trail[i + 1];
                    let age1 = snap.now.duration_since(ts1).as_secs_f64();
                    if age1 <= 3.0 {
                        let (ld, _) = dist_to_segment(cf, rf * 1.45, c0, r0 * 1.45, c1, r1 * 1.45);
                        if ld < 0.85 {
                            let line = (1.0 - ld / 0.85) * fade0 * 0.72;
                            out = add_color(out, Color::new(96, 175, 255).scale(line));
                        }
                    }
                }
            }
            out
        }
        "key_fluid_pond" => {
            let caustic = 0.5 + 0.5 * (cf * 0.42 + t * 0.9 + (rf * 0.7 - t * 0.7).sin()).cos();
            let mut out = Color::new(5, 32, 54).blend(Color::new(0, 170, 225), 0.16 + caustic * 0.16);
            if sim_val.abs() > 0.01 {
                let amp = sim_val.abs().clamp(0.0, 1.0);
                let crest = if sim_val > 0.0 {
                    Color::new(115, 250, 225).blend(Color::WHITE, amp * 0.65)
                } else {
                    Color::new(14, 120, 235)
                };
                out = out.blend(crest, amp * 0.92);
            }
            if let Some(age) = eval_press_age(snap, row, col) {
                if age < 0.45 {
                    out = out.blend(Color::WHITE, (1.0 - age / 0.45) * 0.85);
                }
            }
            out
        }
        "key_wildfire" => {
            let heat = sim_val.clamp(0.0, 1.0);
            let flicker = 0.82 + 0.18 * (t * 14.0 + cf * 1.9 + rf * 2.7).sin();
            let h = (heat * flicker).clamp(0.0, 1.0);
            if h < 0.04 {
                Color::new(22, 8, 5)
            } else if h < 0.35 {
                Color::new(110, 16, 4).blend(Color::new(255, 70, 0), (h - 0.04) / 0.31)
            } else if h < 0.72 {
                Color::new(255, 70, 0).blend(Color::new(255, 210, 35), (h - 0.35) / 0.37)
            } else {
                Color::new(255, 210, 35).blend(Color::new(255, 255, 230), (h - 0.72) / 0.28)
            }
        }
        "key_frost_shatter" => {
            let thaw = (snap.heat[row][col] * 0.95).clamp(0.0, 1.0);
            let mut out = Color::new(8, 28, 48).blend(Color::new(110, 210, 255), thaw * 0.55);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.45).contains(&age) { continue; }
                let manh = (cf - rp.col).abs() + (rf - rp.row).abs() * 1.55;
                let ring = (manh - age * 18.0).abs();
                if ring < 1.65 {
                    let amp = (1.0 - ring / 1.65) * (1.0 - age / 1.45).powf(1.25);
                    let ice = Color::new(140, 235, 255).blend(Color::WHITE, amp * 0.85);
                    out = add_color(out, ice.scale(amp));
                }
            }
            if let Some(age) = eval_press_age(snap, row, col) {
                if age < 0.9 {
                    out = out.blend(Color::WHITE, (1.0 - age / 0.9) * 0.85);
                }
            }
            out
        }
        "key_prism_refract" => {
            let (mut rr, mut gg, mut bb) = (10.0, 12.0, 20.0);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.55).contains(&age) { continue; }
                let dist = (cf - rp.col).hypot((rf - rp.row) * 1.55);
                let fade = (1.0 - age / 1.55).powf(1.25);
                let dr = (dist - age * 15.0).abs();
                let dg = (dist - age * 19.5).abs();
                let db = (dist - age * 24.0).abs();
                if dr < 1.45 { rr += 255.0 * (1.0 - dr / 1.45) * fade; }
                if dg < 1.45 { gg += 255.0 * (1.0 - dg / 1.45) * fade; }
                if db < 1.45 { bb += 255.0 * (1.0 - db / 1.45) * fade; }
            }
            if let Some(age) = eval_press_age(snap, row, col) {
                if age < 0.45 {
                    let f = (1.0 - age / 0.45) * 240.0;
                    rr += f; gg += f; bb += f;
                }
            }
            Color::new(rr.min(255.0) as u8, gg.min(255.0) as u8, bb.min(255.0) as u8)
        }
        "key_matrix_rain" => {
            let base_spd = 2.6 + hash01(col as u64 * 131 + 7) * 2.8 + wpm * 2.2;
            let phase = (t * base_spd + hash01(col as u64 * 97 + 3) * 14.0) % 10.0;
            let dy = (rf - phase).rem_euclid(10.0);
            let mut amp = if dy > 6.5 { ((dy - 6.5) / 3.5).powf(2.0) * 0.72 } else { 0.04 };
            let mut head = dy > 9.35;
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if (rp.col - cf).abs() < 0.9 && age < 1.4 {
                    let d = rf - (rp.row + age * 8.5);
                    if (-2.6..=0.6).contains(&d) {
                        let b = (1.0 - (d / 2.6).abs()).max(0.0) * (1.0 - age / 1.4);
                        amp = amp.max(b * 1.15);
                        if d > -0.35 { head = true; }
                    }
                }
            }
            let c = Color::new(0, (255.0 * amp.min(1.0)) as u8, (68.0 * amp.min(1.0)) as u8);
            if head && amp > 0.25 { c.blend(Color::new(210, 255, 220), 0.75) } else { c }
        }
        "key_sonar_ping" => {
            let mut out = Color::new(4, 22, 20);
            let ambient_r = (t * 6.5) % 24.0;
            let ad = ((cf - 10.0).hypot((rf - 2.5) * 1.55) - ambient_r).abs();
            if ad < 1.2 {
                out = add_color(out, Color::new(0, 120, 95).scale((1.0 - ad / 1.2) * 0.45));
            }
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.6).contains(&age) { continue; }
                let d = (cf - rp.col).hypot((rf - rp.row) * 1.5);
                let ring = (d - age * 15.0).abs();
                if ring < 1.3 {
                    let amp = (1.0 - ring / 1.3) * (1.0 - age / 1.6);
                    out = add_color(out, Color::new(0, 255, 165).blend(Color::new(190, 255, 110), 0.35).scale(amp));
                }
            }
            out
        }
        "key_portal_warp" => {
            let mut out = Color::new(10, 18, 34);
            let blue_c = Color::new(0, 175, 255);
            let orange_c = Color::new(255, 122, 0);
            let trail = &snap.recent_trail;
            let p_b = trail.iter().rev().nth(0);
            let p_o = trail.iter().rev().nth(1);
            if let (Some(&(r1, c1, ts1, _)), Some(&(r0, c0, _, _))) = (p_b, p_o) {
                let age = snap.now.duration_since(ts1).as_secs_f64();
                if age < 2.8 {
                    let fade = (1.0 - age / 2.8).max(0.0);
                    let (ld, u) = dist_to_segment(cf, rf * 1.4, c0, r0 * 1.4, c1, r1 * 1.4);
                    if ld < 0.75 {
                        out = add_color(out, orange_c.blend(blue_c, u).scale((1.0 - ld / 0.75) * fade * 0.48));
                    }
                }
            }
            for (idx, &(pr, pc, ts, _)) in trail.iter().rev().take(2).enumerate() {
                let age = snap.now.duration_since(ts).as_secs_f64();
                if age > 2.8 { continue; }
                let fade = (1.0 - age / 2.8).max(0.0);
                let col_p = if idx == 0 { blue_c } else { orange_c };
                let d = (cf - pc).hypot((rf - pr) * 1.45);
                let ring = (d - 1.55).abs();
                if ring < 1.15 {
                    let swirl = 0.7 + 0.3 * (t * 8.0 + (rf - pr).atan2(cf - pc) * 2.0).sin();
                    out = add_color(out, col_p.scale((1.0 - ring / 1.15) * fade * swirl));
                }
            }
            out
        }
        "key_fireworks" => {
            let mut out = Color::new(10, 8, 24);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.5).contains(&age) { continue; }
                let fade = (1.0 - age / 1.5).powf(1.3);
                let base_c = Color::from_hsv_unit(rp.hue, 0.92, 1.0);
                for ray in 0..8usize {
                    let ang = ray as f64 * (std::f64::consts::TAU / 8.0) + rp.col * 0.3;
                    let r_len = age * 9.5;
                    let sx = rp.col + ang.cos() * r_len;
                    let sy = rp.row + ang.sin() * r_len * 0.65 + age * age * 2.8;
                    let d = (cf - sx).hypot((rf - sy) * 1.3);
                    if d < 1.35 {
                        let spark = (1.0 - d / 1.35) * fade;
                        let glitter = if age > 0.55 { 0.55 + 0.45 * (t * 35.0 + ray as f64).sin().abs() } else { 1.0 };
                        out = add_color(out, base_c.blend(Color::new(255, 245, 200), 0.45).scale(spark * glitter));
                    }
                }
            }
            out
        }
        "key_gravity_well" => {
            let mut out = if snap.shift_held {
                Color::new(4, 14, 28)
            } else if snap.caps_lock {
                Color::new(18, 6, 4)
            } else {
                Color::new(10, 6, 22)
            };
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.6).contains(&age) { continue; }
                let d = (cf - rp.col).hypot((rf - rp.row) * 1.45);
                if snap.shift_held {
                    // Hawking White-Hole outward expulsion
                    let target_r = 0.4 + age * 5.8;
                    let ring = (d - target_r).abs();
                    if ring < 1.85 {
                        let ang = (rf - rp.row).atan2(cf - rp.col);
                        let spiral = 0.55 + 0.45 * (ang * 2.0 + t * 8.5 + d).sin();
                        let amp = (1.0 - ring / 1.85) * (1.0 - age / 1.6) * spiral;
                        let ac = Color::new(0, 240, 255).blend(Color::new(224, 176, 255), (target_r / 8.0).clamp(0.0, 1.0));
                        out = add_color(out, ac.scale(amp * 1.15));
                    }
                    if d < 1.3 && age < 0.45 {
                        let flash = (1.0 - age / 0.45).max(0.0);
                        out = add_color(out, Color::new(220, 250, 255).scale(flash * (1.0 - d / 1.3)));
                    }
                } else {
                    let target_r = (7.2 - age * 5.2).max(0.4);
                    let ring = (d - target_r).abs();
                    if ring < 1.75 {
                        let ang = (rf - rp.row).atan2(cf - rp.col);
                        let spiral = 0.55 + 0.45 * (ang * 2.0 + t * 7.5 - d).sin();
                        let amp = (1.0 - ring / 1.75) * (1.0 - age / 1.6) * spiral;
                        let ac = if snap.caps_lock {
                            Color::new(255, 45, 0).blend(Color::new(255, 220, 0), ((7.2 - target_r) / 7.2).clamp(0.0, 1.0))
                        } else {
                            Color::new(155, 93, 229).blend(Color::new(255, 165, 28), ((7.2 - target_r) / 7.2).clamp(0.0, 1.0))
                        };
                        out = add_color(out, ac.scale(amp));
                    }
                    if snap.caps_lock {
                        let inner_r = (4.0 - age * 3.2).max(0.35);
                        let inner_ring = (d - inner_r).abs();
                        if inner_ring < 1.05 {
                            let ia = (1.0 - inner_ring / 1.05) * (1.0 - age / 1.6);
                            out = add_color(out, Color::new(255, 230, 80).scale(ia * 0.9));
                        }
                    }
                    if d < 0.9 && age > 0.95 {
                        let flash = (1.0 - (age - 0.95) / 0.65).max(0.0);
                        out = add_color(out, Color::new(255, 235, 120).scale(flash * (1.0 - d / 0.9)));
                    }
                }
            }
            out
        }
        "key_aurora_ribbon" => {
            let wave = (cf * 0.24 + t * 0.85 + (rf * 0.35 - t * 0.6).sin() * 1.8).sin() * 0.5 + 0.5;
            let vert = 1.0 - (rf / 5.5) * 0.65;
            let mut out = Color::new(8, 18, 36).blend(
                Color::new(0, 245, 160).blend(Color::new(145, 90, 235), wave),
                (0.22 + wave * 0.34) * vert,
            );
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if age < 1.4 && (cf - rp.col).abs() < 3.2 {
                    let curtain = (1.0 - (cf - rp.col).abs() / 3.2) * (1.0 - age / 1.4);
                    let shimmer = 0.65 + 0.35 * (rf * 1.4 - t * 9.0).sin();
                    out = add_color(out, Color::new(0, 235, 255).blend(Color::new(0, 255, 160), shimmer).scale(curtain * 0.85));
                }
            }
            out
        }
        "key_cyber_glitch" => {
            let scan = ((t * 14.0 + rf * 3.1).sin() * 0.5 + 0.5).powf(4.0);
            let mut out = Color::new(16, 8, 36).blend(Color::new(255, 0, 127), scan * (0.14 + wpm * 0.25));
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=0.65).contains(&age) { continue; }
                let row_match = (rf - rp.row).abs() < 0.75;
                if row_match {
                    let jitter = ((t * 85.0 + cf * 5.0).sin() > 0.25) as i32 as f64;
                    let fade = (1.0 - age / 0.65) * (0.55 + 0.45 * jitter);
                    let gc = match (col as i64 + (t * 25.0).floor() as i64).rem_euclid(3) {
                        0 => Color::new(0, 240, 255),
                        1 => Color::new(255, 0, 127),
                        _ => Color::new(252, 232, 3),
                    };
                    out = out.blend(gc, fade * 0.90);
                }
            }
            out
        }
        "key_sakura_wind" => {
            let mut out = Color::new(24, 14, 44);
            let breeze = (cf * 0.22 + rf * 0.45 - t * 1.15).sin();
            if breeze > 0.65 {
                let p = ((breeze - 0.65) / 0.35).powf(1.6);
                out = out.blend(Color::new(255, 165, 195), p * 0.42);
            }
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.7).contains(&age) { continue; }
                let px = rp.col + age * 4.2 + (age * 5.5).sin() * 0.9;
                let py = rp.row + age * 1.8;
                let d = (cf - px).hypot((rf - py) * 1.35);
                if d < 2.2 {
                    let f = (1.0 - d / 2.2) * (1.0 - age / 1.7);
                    out = add_color(out, Color::new(255, 190, 212).blend(Color::WHITE, f * 0.55).scale(f * 0.95));
                }
            }
            out
        }
        "key_magma_fissure" => {
            let mut out = Color::new(24, 10, 8);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.5).contains(&age) { continue; }
                let d1 = ((cf - rp.col) - (rf - rp.row) * 1.6).abs();
                let d2 = ((cf - rp.col) + (rf - rp.row) * 1.6).abs();
                let dist = (cf - rp.col).hypot((rf - rp.row) * 1.3);
                if dist <= age * 18.0 + 1.0 && d1.min(d2) < 1.35 {
                    let f = (1.0 - d1.min(d2) / 1.35) * (1.0 - age / 1.5);
                    let lava = Color::new(255, 34, 0).blend(Color::new(255, 225, 80), f * 0.85);
                    out = add_color(out, lava.scale(f * 1.1));
                }
            }
            out
        }
        "key_biolum_tide" => {
            let tide = 0.5 + 0.5 * (cf * 0.28 - t * 1.1 + (rf * 0.55).cos()).sin();
            let mut out = Color::new(4, 18, 36).blend(Color::new(0, 140, 210), tide * 0.24);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.7).contains(&age) { continue; }
                let d = (cf - rp.col).hypot((rf - rp.row) * 1.35);
                let ring = (d - age * 10.5).abs();
                if ring < 2.2 {
                    let sparkle = 0.72 + 0.28 * (cf * 3.1 + rf * 4.7 + t * 9.0).sin().abs();
                    let amp = (1.0 - ring / 2.2) * (1.0 - age / 1.7) * sparkle;
                    out = add_color(out, Color::new(0, 245, 212).blend(Color::new(108, 99, 255), (d / 10.0).min(1.0)).scale(amp));
                }
            }
            out
        }
        "key_radar_sweep" => {
            let ang = (rf - 2.5).atan2((cf - 10.0) * 0.65);
            let beam = (t * 2.6).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            let diff = (beam - ang).rem_euclid(std::f64::consts::TAU);
            let sweep = if diff < 1.3 { (1.0 - diff / 1.3).powf(2.2) } else { 0.0 };
            let mut out = Color::new(4, 22, 10).blend(Color::new(0, 255, 102), sweep * 0.72);
            for &(pr, pc, ts, _) in &snap.recent_trail {
                let age = snap.now.duration_since(ts).as_secs_f64();
                if age > 3.4 { continue; }
                let d = (cf - pc).hypot((rf - pr) * 1.35);
                if d < 1.35 {
                    let blip = (1.0 - d / 1.35) * (1.0 - age / 3.4) * (0.45 + 0.55 * sweep);
                    out = add_color(out, Color::new(200, 255, 200).scale(blip));
                }
            }
            out
        }
        "key_plasma_coil" => {
            let f1 = (cf * 0.38 + t * 1.7 + snap.cursor_col * 0.12).sin();
            let f2 = (rf * 0.72 - t * 1.3 + snap.cursor_row * 0.25).cos();
            let f3 = ((cf - snap.cursor_col).hypot(rf - snap.cursor_row) * 0.65 - t * 3.2).sin();
            let v = ((f1 + f2 + f3) / 3.0 * 0.5 + 0.5).clamp(0.0, 1.0);
            let base = Color::from_hsv_unit((v * 0.75 + t * 0.08 + wpm * 0.15).rem_euclid(1.0), 0.90, 0.30 + wpm * 0.35 + v * 0.25);
            if let Some(age) = eval_press_age(snap, row, col) {
                if age < 0.7 {
                    return base.blend(Color::new(255, 240, 120), (1.0 - age / 0.7) * 0.9);
                }
            }
            base
        }
        "key_arcade_bomber" => {
            let mut out = Color::new(24, 12, 36);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=0.72).contains(&age) { continue; }
                let on_row = (rf - rp.row).abs() < 0.55;
                let on_col = (cf - rp.col).abs() < 0.65;
                if on_row || on_col {
                    let dist = if on_row { (cf - rp.col).abs() } else { (rf - rp.row).abs() * 1.5 };
                    let reach = age * 28.0;
                    if dist <= reach {
                        let f = (1.0 - age / 0.72) * (1.0 - (reach - dist) / 14.0).max(0.15);
                        let blast = if dist < 1.2 {
                            Color::new(255, 235, 80).blend(Color::WHITE, f * 0.5)
                        } else {
                            Color::new(255, 65, 0).blend(Color::new(255, 214, 0), f)
                        };
                        out = add_color(out, blast.scale(f));
                    }
                }
            }
            out
        }
        _ => {
            // key_zen_sand
            let ripple_bg = 0.5 + 0.5 * (rf * 1.9 + (cf * 0.28 + t * 0.35).sin()).sin();
            let mut out = Color::new(16, 22, 36).blend(Color::new(42, 54, 72), ripple_bg * 0.35);
            for rp in &snap.ripples {
                let age = snap.now.duration_since(rp.start).as_secs_f64();
                if !(0.0..=1.8).contains(&age) { continue; }
                let d = (cf - rp.col).hypot((rf - rp.row) * 1.4);
                let radius = age * 6.0;
                if d < radius + 1.8 {
                    let bloom = (1.0 - d / (radius + 1.8)).powf(1.3) * (1.0 - age / 1.8);
                    let ink = Color::new(94, 234, 212).blend(Color::new(252, 211, 77), ((rp.hue * 2.0) % 1.0).clamp(0.0, 1.0));
                    out = out.blend(ink, bloom * 0.85);
                }
            }
            out
        }
    }
}

pub(crate) fn is_extra_touch_theme(name: &str) -> bool {
    EXTRA_REACTIVE_THEMES.iter().any(|t| t.id == name)
}

pub(crate) struct FluidPondSim {
    h: [[f64; 21]; 6],
    prev: [[f64; 21]; 6],
    last_t: f64,
    seen_press: u64,
    wave_active: bool,
}

impl FluidPondSim {
    pub(crate) fn new() -> Self {
        Self {
            h: [[0.0; 21]; 6],
            prev: [[0.0; 21]; 6],
            last_t: -1.0,
            seen_press: 0,
            wave_active: false,
        }
    }

    pub(crate) fn step(&mut self, t: f64, snap: &ReactiveSnapshot) {
        if self.last_t >= 0.0 && (t - self.last_t).abs() <= 0.015 {
            return;
        }
        self.last_t = t;
        let impulse = if snap.shift_held { 1.85 } else { 1.15 };
        let damping = if snap.caps_lock { 0.972 } else { 0.945 };
        if snap.press_count != self.seen_press {
            self.seen_press = snap.press_count;
            for &(rr, rc, ts, _) in snap.recent_trail.iter().rev().take(3) {
                if snap.now.duration_since(ts).as_secs_f64() < 0.08 {
                    self.h[rr.round().clamp(0.0, 5.0) as usize][rc.round().clamp(0.0, 20.0) as usize] += impulse;
                    self.wave_active = true;
                }
            }
        }
        if self.wave_active {
            let mut next = [[0.0f64; 21]; 6];
            let mut any = false;
            for r in 0..6usize {
                for c in 0..21usize {
                    let up = self.h[r.saturating_sub(1)][c];
                    let dn = self.h[(r + 1).min(5)][c];
                    let lf = self.h[r][c.saturating_sub(1)];
                    let rt = self.h[r][(c + 1).min(20)];
                    let v = ((up + dn + lf + rt) * 0.5 - self.prev[r][c]) * damping;
                    if v.abs() < 0.002 {
                        next[r][c] = 0.0;
                    } else {
                        next[r][c] = v.clamp(-1.4, 1.4);
                        any = true;
                    }
                }
            }
            self.prev = self.h;
            self.h = next;
            self.wave_active = any;
        }
    }

    #[inline]
    pub(crate) fn cell(&self, r: usize, c: usize) -> f64 {
        self.h[r][c]
    }

    #[inline]
    pub(crate) fn is_active(&self) -> bool {
        self.wave_active
    }
}

pub(crate) struct WildfireSim {
    fire: [[f64; 21]; 6],
    last_t: f64,
    active: bool,
}

impl WildfireSim {
    pub(crate) fn new() -> Self {
        Self {
            fire: [[0.0; 21]; 6],
            last_t: -1.0,
            active: false,
        }
    }

    pub(crate) fn step(&mut self, t: f64, snap: &ReactiveSnapshot) {
        if self.last_t >= 0.0 && (t - self.last_t).abs() <= 0.020 {
            return;
        }
        self.last_t = t;
        let spread_gain = if snap.shift_held { 0.94 } else { 0.88 };
        let decay = if snap.caps_lock { 0.96 } else { 0.92 };
        let mut next = [[0.0f64; 21]; 6];
        let mut any = false;
        for r in 0..6usize {
            for c in 0..21usize {
                let nbr = self.fire[r.saturating_sub(1)][c]
                    .max(self.fire[(r + 1).min(5)][c])
                    .max(self.fire[r][c.saturating_sub(1)])
                    .max(self.fire[r][(c + 1).min(20)]);
                let spread = if nbr > 0.25 { nbr * spread_gain } else { 0.0 };
                let mut v = (self.fire[r][c] * decay).max(spread).clamp(0.0, 1.0);
                if let Some(age) = eval_press_age(snap, r, c) {
                    if age < 0.14 {
                        v = 1.0;
                    }
                }
                if v > 0.02 {
                    any = true;
                }
                next[r][c] = v;
            }
        }
        self.fire = next;
        self.active = any;
    }

    #[inline]
    pub(crate) fn cell(&self, r: usize, c: usize) -> f64 {
        self.fire[r][c]
    }

    #[inline]
    pub(crate) fn is_active(&self) -> bool {
        self.active
    }
}

pub async fn run_extra_reactive_touch(name: &str, cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) -> bool {
    if !EXTRA_REACTIVE_THEMES.iter().any(|t| t.id == name) {
        return false;
    }
    if name == "key_fluid_pond" {
        let mut sim = FluidPondSim::new();
        run_reactive_loop("key_fluid_pond", cancel, fleet, move |row, col, t, snap| {
            if row == 0 && col == 0 {
                sim.step(t, snap);
            }
            render_extra_touch_cell("key_fluid_pond", row, col, t, snap, sim.cell(row, col))
        }).await;
        return true;
    }
    if name == "key_wildfire" {
        let mut sim = WildfireSim::new();
        run_reactive_loop("key_wildfire", cancel, fleet, move |row, col, t, snap| {
            if row == 0 && col == 0 {
                sim.step(t, snap);
            }
            render_extra_touch_cell("key_wildfire", row, col, t, snap, sim.cell(row, col))
        }).await;
        return true;
    }
    let eff = name.to_string();
    let eff_id = name.to_string();
    run_reactive_loop(&eff_id, cancel, fleet, move |row, col, t, snap| {
        render_extra_touch_cell(&eff, row, col, t, snap, 0.0)
    }).await;
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::key_tracker::RippleEvent;
    use std::time::Instant;

    #[test]
    fn all_20_new_touch_themes_render_and_react() {
        assert_eq!(EXTRA_REACTIVE_THEMES.len(), 20);
        let now = Instant::now();
        let idle = ReactiveSnapshot {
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
        };
        let mut active = idle.clone();
        let ts = now - std::time::Duration::from_millis(120);
        active.last_press[2][5] = Some(ts);
        active.last_press[3][9] = Some(ts);
        active.heat[2][5] = 0.85;
        active.last_key_time = Some(ts);
        active.press_count = 2;
        active.cursor_row = 2.5;
        active.cursor_col = 7.0;
        active.keys_per_sec = 4.0;
        active.recent_trail = vec![(2.0, 5.0, ts, 0.52), (3.0, 9.0, ts, 0.82)];
        active.ripples = vec![RippleEvent { row: 2.0, col: 5.0, start: ts, hue: 0.52 }];

        for th in EXTRA_REACTIVE_THEMES {
            let mut changed = false;
            let mut any_lit = false;
            for r in 0..6 {
                for c in 0..21 {
                    let c_idle = render_extra_touch_cell(th.id, r, c, 1.2, &idle, 0.0);
                    let c_act = render_extra_touch_cell(th.id, r, c, 1.2, &active, 0.8);
                    if !c_act.is_black() {
                        any_lit = true;
                    }
                    if c_idle != c_act {
                        changed = true;
                    }
                }
            }
            assert!(any_lit, "theme {} produced all-black active frame", th.id);
            assert!(changed, "theme {} did not react to keypress/ripple/trail", th.id);
        }
    }
}
