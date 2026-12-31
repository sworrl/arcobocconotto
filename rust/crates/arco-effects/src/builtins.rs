use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

use arco_core::Color;
use arco_hid::Fleet;

use crate::modifiers::ModifierDriver;
use crate::themes::{
    ARGB_ZONES, GPU_ZONE, MOBO_ONBOARD_ZONE, PHYSICAL_ZONE_ORDER, RAM_ZONES, SMOOTH_ZONES,
};

pub async fn run_builtin_effect(
    name: &str,
    mut cancel: watch::Receiver<bool>,
    fleet: Arc<Fleet>,
    direct_rx: Option<mpsc::Receiver<Color>>,
    args: Vec<String>,
) -> bool {
    match name {
        "argb_runner" => run_runner(name, &mut cancel, &fleet, &ARGB_ZONES, 30, &args).await,
        "fleet_runner" => run_runner(name, &mut cancel, &fleet, &PHYSICAL_ZONE_ORDER, 25, &args).await,
        "cyberpunk" => run_cyberpunk(&mut cancel, &fleet).await,
        "matrix" => run_matrix(&mut cancel, &fleet).await,
        "synthwave" => run_synthwave(&mut cancel, &fleet).await,
        "aurora" => run_aurora(&mut cancel, &fleet).await,
        "supernova" => run_supernova(&mut cancel, &fleet).await,
        "abyss" => run_abyss(&mut cancel, &fleet).await,
        "magma" => run_magma(&mut cancel, &fleet).await,
        "ice_shard" => run_ice_shard(&mut cancel, &fleet).await,
        "tokyo_pastel" => run_tokyo_pastel(&mut cancel, &fleet).await,
        "candlelight" => run_candlelight(&mut cancel, &fleet).await,
        "rainbow_wave" => run_rainbow_wave(&mut cancel, &fleet).await,
        "glitch" => run_glitch(&mut cancel, &fleet).await,
        "hyper_strobe" => run_hyper_strobe(&mut cancel, &fleet, &args).await,
        "pulse" => run_pulse(&mut cancel, &fleet).await,
        "firefly_chase" => run_firefly_chase(&mut cancel, &fleet).await,
        "miku" | "miku_snake" => run_miku_snake(name, &mut cancel, &fleet, &args).await,
        "rainbow_chain" | "rainbow_chase" => run_rainbow_chain(name, &mut cancel, &fleet, &args, false).await,
        "rainbow_coarse" | "rainbow_stepped" => run_rainbow_chain(name, &mut cancel, &fleet, &args, true).await,
        "random_chase" | "rainbow_random" | "random_chain" => run_random_chase(name, &mut cancel, &fleet, &args).await,
        "miku_vocaloid" | "miku_diva" | "miku_concert" | "hatsune_miku" => run_miku_vocaloid(name, &mut cancel, &fleet, &args).await,
        "audio_push" => run_audio_push(&mut cancel, &fleet, direct_rx).await,
        "solid" => run_solid(&mut cancel, &fleet, &args).await,
        "off" => run_off(&mut cancel, &fleet).await,
        _ => return false,
    }
    true
}

async fn run_runner(
    theme_id: &str,
    cancel: &mut watch::Receiver<bool>,
    fleet: &Fleet,
    zone_order: &[usize],
    default_step_ms: u64,
    args: &[String],
) {
    let mut mods = ModifierDriver::new(theme_id);
    let color_arg = args.first().map(|s| s.as_str()).filter(|s| !s.is_empty()).unwrap_or("00F0FF");
    let step = args
        .get(1)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|&s| s > 0.0)
        .map(Duration::from_secs_f64)
        .unwrap_or_else(|| Duration::from_millis(default_step_ms));
    let tail_len = args.get(2).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);
    let bg_col = args.get(3).map(|s| Color::from_hex(s, Color::BLACK)).unwrap_or(Color::BLACK);
    let is_rainbow = color_arg.eq_ignore_ascii_case("rainbow");
    let dot_color = Color::from_hex(color_arg, Color::new(0, 240, 255));

    let mut seq = Vec::new();
    for &zi in zone_order {
        for idx in 0..fleet.zones[zi].led_count {
            seq.push((zi, idx));
        }
    }
    if seq.is_empty() {
        return;
    }
    let total = seq.len();
    let mut ticker = tokio::time::interval(step);
    let mut pos = 0isize;
    let mut hue = 0.0f64;
    let mut t = 0.0f64;
    let dt = step.as_secs_f64().clamp(0.005, 0.10);

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(dt);
                t += dt * mods.speed_mult();
                let mut arrays = HashMap::new();
                for &zi in zone_order {
                    arrays.insert(zi, vec![bg_col; fleet.zones[zi].led_count]);
                }
                let active_col = if is_rainbow {
                    let c = Color::from_hsv_unit(hue, 1.0, 1.0);
                    hue = (hue + 0.008 * mods.speed_mult()).rem_euclid(1.0);
                    c
                } else {
                    dot_color
                };
                let head_i = pos.rem_euclid(total as isize) as usize;
                let (hzi, hidx) = seq[head_i];
                if let Some(buf) = arrays.get_mut(&hzi) {
                    buf[hidx] = active_col;
                }
                for ti_off in 1..=tail_len {
                    let fade = (1.0 - (ti_off as f64 / (tail_len + 1) as f64)).powf(1.5);
                    let tidx = (pos - ti_off as isize).rem_euclid(total as isize) as usize;
                    let (tzi, ti) = seq[tidx];
                    if let Some(buf) = arrays.get_mut(&tzi) {
                        buf[ti] = bg_col.blend(active_col, fade);
                    }
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                pos += if mods.speed_mult() < 0.0 { -1 } else { 1 };
            }
        }
    }
}

async fn run_cyberpunk(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let neon_yellow = Color::new(255, 230, 0);
    let hot_magenta = Color::new(255, 0, 85);
    let electric_cyan = Color::new(0, 240, 255);
    let dark_navy = Color::new(5, 0, 15);
    let palette = [electric_cyan, hot_magenta, neon_yellow];

    let mut rng = StdRng::from_entropy();
    let mut strips: HashMap<usize, (f64, f64, Color)> = ARGB_ZONES
        .iter()
        .map(|&zi| {
            let n = fleet.zones[zi].led_count.max(1) as f64;
            (zi, (rng.r#gen::<f64>() * n, 0.7 + rng.r#gen::<f64>() * 0.6, palette[rng.gen_range(0..palette.len())]))
        })
        .collect();

    let mut mods = ModifierDriver::new("cyberpunk");
    let mut ticker = tokio::time::interval(Duration::from_millis(35));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.035);
                let mut arrays = HashMap::new();
                let phase = ((t * 0.8).sin() + 1.0) / 2.0;
                let ram_col = if phase < 0.5 {
                    hot_magenta.blend(neon_yellow, phase * 2.0)
                } else {
                    neon_yellow.blend(electric_cyan, (phase - 0.5) * 2.0)
                };
                for &zi in &SMOOTH_ZONES {
                    arrays.insert(zi, vec![ram_col; fleet.zones[zi].led_count]);
                }
                let mobo_col = neon_yellow.blend(electric_cyan, ((t * 1.2).cos() + 1.0) / 2.0);
                arrays.insert(MOBO_ONBOARD_ZONE, vec![mobo_col; fleet.zones[MOBO_ONBOARD_ZONE].led_count]);
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count;
                    let st = strips.get_mut(&zi).unwrap();
                    st.0 = (st.0 + st.1 * mods.speed_mult()).rem_euclid(n.max(1) as f64);
                    if rng.r#gen::<f64>() < 0.03 {
                        st.2 = palette[rng.gen_range(0..palette.len())];
                    }
                    let head = st.0 as usize;
                    let buf: Vec<Color> = (0..n).map(|i| {
                        let dist = (head + n - i) % n.max(1);
                        if dist < 4 {
                            dark_navy.blend(st.2, 1.0 - dist as f64 / 4.0)
                        } else {
                            dark_navy
                        }
                    }).collect();
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                t += 0.035 * mods.speed_mult();
            }
        }
    }
}

async fn run_matrix(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let phosphor = Color::new(0, 255, 65);
    let head_white = Color::new(220, 255, 220);
    let deep_green = Color::new(0, 30, 8);
    let mut rng = StdRng::from_entropy();
    #[derive(Clone)]
    struct Drop { pos: f64, speed: f64, tail_len: usize, max_len: usize }
    let new_drop = |max_len: usize, r: &mut StdRng| Drop {
        pos: -(r.gen_range(0..4) as f64),
        speed: 0.6 + r.r#gen::<f64>() * 0.6,
        tail_len: 3 + r.gen_range(0..4),
        max_len,
    };
    let mut drops: HashMap<usize, Vec<Drop>> = HashMap::new();
    for &zi in &ARGB_ZONES {
        let n = fleet.zones[zi].led_count;
        let cnt = if n > 32 { n / 16 } else { 2 };
        drops.insert(zi, (0..cnt).map(|_| new_drop(n, &mut rng)).collect());
    }
    for &zi in &RAM_ZONES {
        drops.insert(zi, vec![new_drop(5, &mut rng)]);
    }

    let mut mods = ModifierDriver::new("matrix");
    let mut t = 0.0f64;
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                t += 0.040 * mods.speed_mult();
                let mut arrays = HashMap::new();
                for &zi in ARGB_ZONES.iter().chain(RAM_ZONES.iter()) {
                    let n = fleet.zones[zi].led_count;
                    let mut buf = vec![Color::BLACK; n];
                    if let Some(dl) = drops.get_mut(&zi) {
                        for d in dl.iter_mut() {
                            d.pos += d.speed * mods.speed_mult().abs().clamp(0.35, 2.4);
                            if d.pos - d.tail_len as f64 > d.max_len as f64 {
                                d.pos = -(rng.gen_range(0..3) as f64);
                                d.speed = 0.55 + rng.r#gen::<f64>() * 0.6;
                            }
                            let head = d.pos as isize;
                            for i in 0..n as isize {
                                if i == head {
                                    buf[i as usize] = head_white;
                                } else if i < head && i >= head - d.tail_len as isize {
                                    let fade = 1.0 - (head - i) as f64 / d.tail_len as f64;
                                    if buf[i as usize] == Color::BLACK || buf[i as usize] == deep_green {
                                        buf[i as usize] = deep_green.blend(phosphor, fade);
                                    }
                                }
                            }
                        }
                    }
                    arrays.insert(zi, buf);
                }
                let glow = phosphor.scale(0.4);
                for &zi in &[GPU_ZONE, MOBO_ONBOARD_ZONE, 5, 6, 7] {
                    arrays.insert(zi, vec![glow; fleet.zones[zi].led_count]);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_palette_cycle_classic(
    theme_id: &str,
    cancel: &mut watch::Receiver<bool>,
    fleet: &Fleet,
    palette: &[Color],
    dt_offset: f64,
    z_step: f64,
) {
    let mut mods = ModifierDriver::new(theme_id);
    let sample = |pos: f64| -> Color {
        let p = pos.rem_euclid(1.0) * palette.len() as f64;
        let idx = p.floor() as usize;
        let frac = p - idx as f64;
        palette[idx % palette.len()].blend(palette[(idx + 1) % palette.len()], frac)
    };
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    let mut offset = 0.0f64;
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                t += 0.040 * mods.speed_mult();
                let mut arrays = HashMap::new();
                for &zi in &SMOOTH_ZONES {
                    arrays.insert(zi, vec![sample(offset + zi as f64 * z_step); fleet.zones[zi].led_count]);
                }
                arrays.insert(MOBO_ONBOARD_ZONE, vec![sample(offset + 0.3); fleet.zones[MOBO_ONBOARD_ZONE].led_count]);
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    arrays.insert(zi, (0..n).map(|i| sample(offset + zi as f64 * 0.1 + (i as f64 / n as f64) * 0.5)).collect());
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                offset = (offset + dt_offset * mods.speed_mult()).rem_euclid(1.0);
            }
        }
    }
}

async fn run_synthwave(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let pal = [
        Color::new(255, 20, 147),
        Color::new(121, 40, 202),
        Color::new(0, 255, 255),
        Color::new(255, 107, 0),
    ];
    run_palette_cycle_classic("synthwave", cancel, fleet, &pal, 0.015, 0.05).await;
}

async fn run_tokyo_pastel(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let pal = [
        Color::new(255, 117, 143),
        Color::new(199, 125, 255),
        Color::new(128, 255, 219),
        Color::new(255, 209, 102),
    ];
    run_palette_cycle_classic("tokyo_pastel", cancel, fleet, &pal, 0.012, 0.08).await;
}

async fn run_aurora(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let pal = [
        Color::new(0, 255, 135),
        Color::new(96, 239, 255),
        Color::new(123, 44, 191),
        Color::new(58, 12, 163),
        Color::new(0, 201, 167),
    ];
    let sample = |t: f64, coord: f64| -> Color {
        let w1 = (t * 0.7 + coord * 3.0).sin();
        let w2 = (t * 0.4 - coord * 2.0).cos();
        let norm = (w1 + w2 + 2.0) / 4.0;
        let p = norm * (pal.len() - 1) as f64;
        let idx = (p.floor() as usize).min(pal.len() - 1);
        let next = (idx + 1).min(pal.len() - 1);
        pal[idx].blend(pal[next], p - idx as f64)
    };
    let mut mods = ModifierDriver::new("aurora");
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                let mut arrays = HashMap::new();
                for &zi in &RAM_ZONES {
                    arrays.insert(zi, vec![sample(t, zi as f64 * 0.2); fleet.zones[zi].led_count]);
                }
                for &zi in &[GPU_ZONE, MOBO_ONBOARD_ZONE, 5, 6, 7] {
                    arrays.insert(zi, vec![sample(t + 0.4, zi as f64 * 0.1); fleet.zones[zi].led_count]);
                }
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    arrays.insert(zi, (0..n).map(|i| sample(t, zi as f64 * 0.15 + (i as f64 / n as f64) * 0.8)).collect());
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                t += 0.05 * mods.speed_mult();
            }
        }
    }
}

async fn run_supernova(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let stops = [
        (0.0, Color::new(15, 0, 2)),
        (0.25, Color::new(139, 0, 0)),
        (0.60, Color::new(255, 69, 0)),
        (0.85, Color::new(255, 170, 0)),
        (1.0, Color::new(255, 255, 255)),
    ];
    let mut mods = ModifierDriver::new("supernova");
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    let mut pulse = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                let mut arrays = HashMap::new();
                let ram_heat = ((pulse * 1.5).sin() + 1.0) * 0.35 + 0.30;
                for &zi in &RAM_ZONES {
                    arrays.insert(zi, vec![eval_stops(&stops, ram_heat); fleet.zones[zi].led_count]);
                }
                for &zi in &[GPU_ZONE, MOBO_ONBOARD_ZONE, 5, 6, 7] {
                    let h = ((pulse + zi as f64 * 0.3).sin() + 1.0) * 0.3 + 0.3;
                    arrays.insert(zi, vec![eval_stops(&stops, h); fleet.zones[zi].led_count]);
                }
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    arrays.insert(zi, (0..n).map(|i| {
                        let w = (pulse * 1.4 - (i as f64 / n as f64) * 3.5).sin();
                        eval_stops(&stops, ((w + 1.0) / 2.0).max(0.25))
                    }).collect());
                }
                mods.apply_to_zones(&mut arrays, pulse);
                fleet.set_zone_led_arrays(&arrays);
                pulse += 0.06 * mods.speed_mult();
            }
        }
    }
}

async fn run_abyss(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let abyss_black = Color::new(0, 4, 12);
    let midnight = Color::new(0, 20, 50);
    let bio_aqua = Color::new(0, 229, 255);
    let bio_seafoam = Color::new(0, 255, 198);
    let mut mods = ModifierDriver::new("abyss");
    let mut rng = StdRng::from_entropy();
    let mut flashes: HashMap<usize, HashMap<usize, i32>> = ARGB_ZONES.iter().map(|&z| (z, HashMap::new())).collect();
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                let mut arrays = HashMap::new();
                let swell = ((t * 0.6).sin() + 1.0) / 2.0;
                let ram_base = abyss_black.blend(midnight, swell);
                for &zi in &RAM_ZONES {
                    arrays.insert(zi, vec![ram_base; fleet.zones[zi].led_count]);
                }
                for &zi in &[GPU_ZONE, MOBO_ONBOARD_ZONE, 5, 6, 7] {
                    let col = midnight.blend(bio_aqua, ((t * 0.9).sin() + 1.0) * 0.25);
                    arrays.insert(zi, vec![col; fleet.zones[zi].led_count]);
                }
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    let f = flashes.get_mut(&zi).unwrap();
                    if rng.r#gen::<f64>() < 0.12 {
                        f.insert(rng.gen_range(0..n), 4 + rng.gen_range(0..5));
                    }
                    let mut buf = vec![Color::BLACK; n];
                    for (i, slot) in buf.iter_mut().enumerate() {
                        let base = abyss_black.blend(midnight, ((t + i as f64 * 0.3).sin() + 1.0) * 0.2);
                        if let Some(life) = f.get_mut(&i) {
                            let int = (*life as f64 / 8.0).powf(1.2);
                            let fc = if i % 2 == 0 { bio_seafoam } else { bio_aqua };
                            *slot = base.blend(fc, int);
                            *life -= 1;
                        } else {
                            *slot = base;
                        }
                    }
                    f.retain(|_, v| *v > 0);
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                t += 0.04 * mods.speed_mult();
            }
        }
    }
}

async fn run_magma(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let stops = [
        (0.0, Color::new(15, 2, 0)),
        (0.35, Color::new(140, 10, 0)),
        (0.75, Color::new(255, 35, 0)),
        (1.0, Color::new(255, 160, 0)),
    ];
    let mut mods = ModifierDriver::new("magma");
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                let mut arrays = HashMap::new();
                for &zi in &RAM_ZONES {
                    let h = ((t * 0.8 + zi as f64 * 0.4).sin() + 1.0) * 0.35 + 0.3;
                    arrays.insert(zi, vec![eval_stops(&stops, h); fleet.zones[zi].led_count]);
                }
                for &zi in &[GPU_ZONE, MOBO_ONBOARD_ZONE, 5, 6, 7] {
                    let h = ((t * 1.1 + zi as f64 * 0.2).sin() + 1.0) * 0.35 + 0.25;
                    arrays.insert(zi, vec![eval_stops(&stops, h); fleet.zones[zi].led_count]);
                }
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    arrays.insert(zi, (0..n).map(|i| {
                        let w = (t * 1.0 - (i as f64 / n as f64) * 3.0).sin();
                        eval_stops(&stops, 0.25 + 0.75 * (w + 1.0) / 2.0)
                    }).collect());
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                t += 0.05 * mods.speed_mult();
            }
        }
    }
}

async fn run_ice_shard(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let stops = [
        (0.0, Color::new(0, 15, 40)),
        (0.4, Color::new(0, 119, 182)),
        (0.8, Color::new(100, 223, 223)),
        (1.0, Color::new(245, 255, 255)),
    ];
    let mut mods = ModifierDriver::new("ice_shard");
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                let mut arrays = HashMap::new();
                for &zi in &RAM_ZONES {
                    let v = ((t * 0.7 + zi as f64 * 0.3).sin() + 1.0) * 0.35 + 0.2;
                    arrays.insert(zi, vec![eval_stops(&stops, v); fleet.zones[zi].led_count]);
                }
                for &zi in &[GPU_ZONE, MOBO_ONBOARD_ZONE, 5, 6, 7] {
                    let v = ((t * 0.9 + zi as f64 * 0.2).sin() + 1.0) * 0.35 + 0.25;
                    arrays.insert(zi, vec![eval_stops(&stops, v); fleet.zones[zi].led_count]);
                }
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    arrays.insert(zi, (0..n).map(|i| {
                        let v = ((t * 0.85 - (i as f64 / n as f64) * 2.5).sin() + 1.0) / 2.0 * 0.75 + 0.25;
                        eval_stops(&stops, v)
                    }).collect());
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                t += 0.04 * mods.speed_mult();
            }
        }
    }
}

async fn run_candlelight(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let stops = [
        (0.0, Color::new(160, 30, 0)),
        (0.5, Color::new(255, 120, 0)),
        (1.0, Color::new(255, 190, 30)),
    ];
    let mut mods = ModifierDriver::new("candlelight");
    let mut rng = StdRng::from_entropy();
    let mut flame: Vec<f64> = vec![0.5; fleet.zones.len()];
    let mut t = 0.0f64;
    let mut ticker = tokio::time::interval(Duration::from_millis(45));
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.045);
                t += 0.045 * mods.speed_mult();
                for f in flame.iter_mut() {
                    let target = 0.2 + rng.r#gen::<f64>() * 0.7;
                    *f += (target - *f) * 0.35;
                }
                let mut arrays = HashMap::new();
                for &zi in SMOOTH_ZONES.iter().chain(std::iter::once(&MOBO_ONBOARD_ZONE)) {
                    arrays.insert(zi, vec![eval_stops(&stops, flame[zi]); fleet.zones[zi].led_count]);
                }
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count;
                    arrays.insert(zi, (0..n).map(|_| eval_stops(&stops, (flame[zi] + (rng.r#gen::<f64>() - 0.5) * 0.3).clamp(0.1, 1.0))).collect());
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_rainbow_wave(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let mut mods = ModifierDriver::new("rainbow_wave");
    let mut ticker = tokio::time::interval(Duration::from_millis(35));
    let mut hue_offset = 0.0f64;
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.035);
                t += 0.035 * mods.speed_mult();
                let mut arrays = HashMap::new();
                for &zi in &RAM_ZONES {
                    let c = Color::from_hsv_unit(hue_offset + zi as f64 * 0.08, 1.0, 1.0);
                    arrays.insert(zi, vec![c; fleet.zones[zi].led_count]);
                }
                for &zi in &[GPU_ZONE, MOBO_ONBOARD_ZONE, 5, 6, 7] {
                    let c = Color::from_hsv_unit(hue_offset + 0.4 + zi as f64 * 0.05, 1.0, 1.0);
                    arrays.insert(zi, vec![c; fleet.zones[zi].led_count]);
                }
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    arrays.insert(zi, (0..n).map(|i| Color::from_hsv_unit(hue_offset + zi as f64 * 0.1 + (i as f64 / n as f64) * 0.4, 1.0, 1.0)).collect());
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                hue_offset = (hue_offset + 0.012 * mods.speed_mult()).rem_euclid(1.0);
            }
        }
    }
}

async fn run_glitch(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let dark = Color::new(5, 5, 10);
    let cols = [
        Color::new(0, 255, 255),
        Color::new(255, 0, 128),
        Color::WHITE,
        Color::new(57, 255, 20),
    ];
    let mut mods = ModifierDriver::new("glitch");
    let mut rng = StdRng::from_entropy();
    let mut t = 0.0f64;
    let mut ticker = tokio::time::interval(Duration::from_millis(35));
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.035);
                t += 0.035 * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate()
                    .map(|(zi, z)| (zi, vec![dark; z.led_count])).collect();
                let roll = rng.r#gen::<f64>();
                if roll < 0.15 {
                    let gc = cols[rng.gen_range(0..cols.len())];
                    for _ in 0..(2 + rng.gen_range(0..4)) {
                        let zi = rng.gen_range(0..fleet.zones.len());
                        if let Some(buf) = arrays.get_mut(&zi) {
                            buf.fill(gc);
                        }
                    }
                } else if roll < 0.40 {
                    for buf in arrays.values_mut() {
                        for c in buf.iter_mut() {
                            if rng.r#gen::<f64>() < 0.12 {
                                *c = cols[rng.gen_range(0..cols.len())];
                            }
                        }
                    }
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_hyper_strobe(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, args: &[String]) {
    let c1 = args.first().map(|s| Color::from_hex(s, Color::new(255, 0, 0))).unwrap_or(Color::new(255, 0, 0));
    let c2 = args.get(1).map(|s| Color::from_hex(s, Color::new(0, 30, 255))).unwrap_or(Color::new(0, 30, 255));
    let g1 = [0, 1, 4, 8, 9];
    let g2 = [2, 3, 5, 6, 7, 10, 11, 12];
    let mut mods = ModifierDriver::new("hyper_strobe");
    let mut t = 0.0f64;
    let set_groups = |cg1: Color, cg2: Color, mods: &mut ModifierDriver, t: &mut f64| {
        mods.step(0.050);
        *t += 0.050 * mods.speed_mult();
        let mut arrays = HashMap::new();
        for &zi in &g1 {
            arrays.insert(zi, vec![cg1; fleet.zones[zi].led_count]);
        }
        for &zi in &g2 {
            arrays.insert(zi, vec![cg2; fleet.zones[zi].led_count]);
        }
        mods.apply_to_zones(&mut arrays, *t);
        fleet.set_zone_led_arrays(&arrays);
    };
    let strobe_dt = Duration::from_millis(50);
    let pause_dt = Duration::from_millis(100);

    loop {
        if *cancel.borrow() { return; }
        for (a, b) in [(c1, Color::BLACK), (Color::BLACK, c2)] {
            for _ in 0..3 {
                set_groups(a, b, &mut mods, &mut t);
                tokio::select! { _ = cancel.changed() => return, _ = tokio::time::sleep(strobe_dt) => {} }
                set_groups(Color::BLACK, Color::BLACK, &mut mods, &mut t);
                tokio::select! { _ = cancel.changed() => return, _ = tokio::time::sleep(strobe_dt) => {} }
            }
            tokio::select! { _ = cancel.changed() => return, _ = tokio::time::sleep(pause_dt) => {} }
        }
    }
}

async fn run_pulse(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let purple = Color::new(121, 40, 202);
    let teal = Color::new(0, 240, 255);
    let mut mods = ModifierDriver::new("pulse");
    let mut ticker = tokio::time::interval(Duration::from_millis(35));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.035);
                let col = purple.blend(teal, (t.sin() + 1.0) / 2.0);
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate()
                    .map(|(zi, z)| (zi, vec![col; z.led_count])).collect();
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                t += 0.04 * mods.speed_mult();
            }
        }
    }
}

async fn run_firefly_chase(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    let purple = Color::new(148, 0, 211);
    let firefly = Color::new(0, 255, 220);
    let mut rng = StdRng::from_entropy();
    let mut strips: HashMap<usize, (f64, f64, HashMap<usize, i32>)> = ARGB_ZONES.iter().map(|&zi| {
        let n = fleet.zones[zi].led_count.max(1) as f64;
        (zi, (rng.r#gen::<f64>() * n, 0.6 + rng.r#gen::<f64>() * 0.4, HashMap::new()))
    }).collect();
    let mut mods = ModifierDriver::new("firefly_chase");
    let mut t = 0.0f64;
    let mut ticker = tokio::time::interval(Duration::from_millis(40));
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.040);
                t += 0.040 * mods.speed_mult();
                let mut arrays = HashMap::new();
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count.max(1);
                    let st = strips.get_mut(&zi).unwrap();
                    st.0 = (st.0 + st.1 * mods.speed_mult()).rem_euclid(n as f64);
                    if st.2.len() < 4 && rng.r#gen::<f64>() < 0.10 {
                        st.2.insert(rng.gen_range(0..n), 4);
                    }
                    let head = st.0 as usize;
                    let mut buf = (0..n).map(|i| {
                        let dist = (head + n - i) % n;
                        if dist < 4 { purple.scale(1.0 - dist as f64 / 4.0) } else { Color::BLACK }
                    }).collect::<Vec<_>>();
                    for (&idx, life) in st.2.iter_mut() {
                        if idx < n {
                            buf[idx] = firefly.scale(*life as f64 / 4.0);
                        }
                        *life -= 1;
                    }
                    st.2.retain(|_, v| *v > 0);
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_miku_snake(theme_id: &str, cancel: &mut watch::Receiver<bool>, fleet: &Fleet, args: &[String]) {
    let mut mods = ModifierDriver::new(theme_id);
    let purple = Color::new(170, 0, 255);
    let teal = Color::new(0x39, 0xC5, 0xBB);
    let step = args.first().and_then(|s| s.parse::<f64>().ok()).filter(|&s| s > 0.0).map(Duration::from_secs_f64).unwrap_or(Duration::from_millis(40));
    let snake_len = args.get(1).and_then(|s| s.parse::<usize>().ok()).filter(|&l| l > 0).unwrap_or(3);
    let mut seq = Vec::new();
    for &zi in &PHYSICAL_ZONE_ORDER {
        for idx in 0..fleet.zones[zi].led_count { seq.push((zi, idx)); }
    }
    if seq.is_empty() { return; }
    let total = seq.len();
    let mut ticker = tokio::time::interval(step);
    let mut pos = 0isize;
    let mut t = 0.0f64;
    let dt = step.as_secs_f64().clamp(0.005, 0.10);
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(dt);
                t += dt * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate()
                    .map(|(zi, z)| (zi, vec![purple; z.led_count])).collect();
                for ti_off in 0..snake_len {
                    let (zi, idx) = seq[(pos - ti_off as isize).rem_euclid(total as isize) as usize];
                    if let Some(buf) = arrays.get_mut(&zi) {
                        buf[idx] = if ti_off == 0 { teal } else { purple.blend(teal, 1.0 - ti_off as f64 / (snake_len + 1) as f64) };
                    }
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                pos += if mods.speed_mult() < 0.0 { -1 } else { 1 };
            }
        }
    }
}

async fn run_rainbow_chain(theme_id: &str, cancel: &mut watch::Receiver<bool>, fleet: &Fleet, args: &[String], coarse: bool) {
    let mut mods = ModifierDriver::new(theme_id);
    let mut speed = if coarse { 0.35 } else { 0.25 };
    let mut spread = if coarse { 4.5 } else { 1.0 };
    let mut steps = 0usize;
    let mut direction = 1.0f64;
    if let Some(Ok(v)) = args.first().map(|s| s.parse::<f64>()) { if v != 0.0 { speed = v; } }
    if let Some(Ok(v)) = args.get(1).map(|s| s.parse::<f64>()) { if v > 0.0 { spread = v; } }
    if coarse {
        if let Some(Ok(v)) = args.get(2).map(|s| s.parse::<usize>()) { steps = v; }
        if let Some(Ok(v)) = args.get(3).map(|s| s.parse::<f64>()) { if v == 1.0 || v == -1.0 { direction = v; } }
    } else if let Some(Ok(v)) = args.get(2).map(|s| s.parse::<f64>()) {
        if v == 1.0 || v == -1.0 { direction = v; }
    }

    let mut chain = Vec::new();
    for &zi in &PHYSICAL_ZONE_ORDER {
        for idx in 0..fleet.zones[zi].led_count { chain.push((zi, idx)); }
    }
    if chain.is_empty() { return; }
    let total = chain.len();
    let mut ticker = tokio::time::interval(Duration::from_millis(25));
    let mut hue_offset = 0.0f64;
    let mut t = 0.0f64;
    let step_delta = (speed / 40.0) * direction;

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.025);
                t += 0.025 * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate()
                    .map(|(zi, z)| (zi, vec![Color::BLACK; z.led_count])).collect();
                for (i, &(zi, idx)) in chain.iter().enumerate() {
                    let mut p = (hue_offset + (i as f64 / total as f64) * spread).rem_euclid(1.0);
                    if steps > 0 { p = (p * steps as f64).floor() / steps as f64; }
                    arrays.get_mut(&zi).unwrap()[idx] = Color::from_hsv_unit(p, 1.0, 1.0);
                }
                for &zi in &ARGB_ZONES {
                    if zi == 8 { continue; }
                    let n = fleet.zones[zi].led_count.max(1);
                    let buf = arrays.get_mut(&zi).unwrap();
                    for (i, slot) in buf.iter_mut().enumerate() {
                        let mut p = (hue_offset + zi as f64 * (if coarse { 0.2 } else { 0.1 }) + (i as f64 / n as f64) * spread).rem_euclid(1.0);
                        if steps > 0 { p = (p * steps as f64).floor() / steps as f64; }
                        *slot = Color::from_hsv_unit(p, 1.0, 1.0);
                    }
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                hue_offset = (hue_offset + step_delta * mods.speed_mult()).rem_euclid(1.0);
            }
        }
    }
}

async fn run_random_chase(theme_id: &str, cancel: &mut watch::Receiver<bool>, fleet: &Fleet, args: &[String]) {
    let mut mods = ModifierDriver::new(theme_id);
    let speed = args.first().and_then(|s| s.parse::<f64>().ok()).filter(|&s| s != 0.0).unwrap_or(0.35);
    let spread = args.get(1).and_then(|s| s.parse::<f64>().ok()).filter(|&s| s > 0.0).unwrap_or(4.5);
    let direction = args.get(2).and_then(|s| s.parse::<f64>().ok()).filter(|&d| d == 1.0 || d == -1.0).unwrap_or(1.0);

    let mut chain = Vec::new();
    for &zi in &PHYSICAL_ZONE_ORDER {
        for idx in 0..fleet.zones[zi].led_count { chain.push((zi, idx)); }
    }
    if chain.is_empty() { return; }
    let total = chain.len();
    let prng_color = |led_idx: i32, cycle: i32| -> Color {
        let mut h = (led_idx.wrapping_mul(73_856_093) ^ cycle.wrapping_mul(19_349_663) ^ 0x85eb_ca6bu32 as i32) as u32;
        h ^= h >> 16; h = h.wrapping_mul(0x45d_9f3b);
        h ^= h >> 16; h = h.wrapping_mul(0x45d_9f3b);
        h ^= h >> 16;
        Color::from_hsv_unit((h % 10_000) as f64 / 10_000.0, 1.0, 1.0)
    };
    let mut ticker = tokio::time::interval(Duration::from_millis(25));
    let mut phase = 0.0f64;
    let mut t = 0.0f64;
    let step_delta = (speed / 40.0) * direction;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.025);
                t += 0.025 * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate()
                    .map(|(zi, z)| (zi, vec![Color::BLACK; z.led_count])).collect();
                for (i, &(zi, idx)) in chain.iter().enumerate() {
                    let wc = phase + (i as f64 / total as f64) * spread;
                    let cyc = wc.floor() as i32;
                    let frac = wc - cyc as f64;
                    let sf = frac * frac * (3.0 - 2.0 * frac);
                    arrays.get_mut(&zi).unwrap()[idx] = prng_color(i as i32, cyc).blend(prng_color(i as i32, cyc + 1), sf);
                }
                for &zi in &ARGB_ZONES {
                    if zi == 8 { continue; }
                    let n = fleet.zones[zi].led_count.max(1);
                    let buf = arrays.get_mut(&zi).unwrap();
                    for (i, slot) in buf.iter_mut().enumerate() {
                        let wc = phase + zi as f64 * 0.2 + (i as f64 / n as f64) * spread;
                        let cyc = wc.floor() as i32;
                        let frac = wc - cyc as f64;
                        let sf = frac * frac * (3.0 - 2.0 * frac);
                        let g = 100 + (zi as i32) * 32 + i as i32;
                        *slot = prng_color(g, cyc).blend(prng_color(g, cyc + 1), sf);
                    }
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                phase += step_delta * mods.speed_mult();
            }
        }
    }
}

async fn run_miku_vocaloid(theme_id: &str, cancel: &mut watch::Receiver<bool>, fleet: &Fleet, args: &[String]) {
    let mut mods = ModifierDriver::new(theme_id);
    let miku_teal = Color::new(0x39, 0xC5, 0xBB);
    let miku_aqua = Color::new(0x00, 0xF5, 0xD4);
    let miku_magenta = Color::new(0xE0, 0x1D, 0x5A);
    let miku_pearl = Color::new(0xF0, 0xFF, 0xFC);
    let speed = args.first().and_then(|s| s.parse::<f64>().ok()).filter(|&s| s > 0.0).unwrap_or(0.12);

    let mut chain = Vec::new();
    for &zi in &PHYSICAL_ZONE_ORDER {
        for idx in 0..fleet.zones[zi].led_count { chain.push((zi, idx)); }
    }
    if chain.is_empty() { return; }
    let total = chain.len();
    let mut ticker = tokio::time::interval(Duration::from_millis(25));
    let mut t = 0.0f64;

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.025);
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate()
                    .map(|(zi, z)| (zi, vec![Color::BLACK; z.led_count])).collect();
                let ribbon_center = (t * speed).rem_euclid(1.0);
                let ribbon_width = 0.24;
                for (i, &(zi, idx)) in chain.iter().enumerate() {
                    let x = i as f64 / total as f64;
                    let w1 = (t * 0.6 + x * 2.0 * std::f64::consts::PI).sin();
                    let w2 = (t * 0.35 - x * 4.0 * std::f64::consts::PI).cos();
                    let mut col = miku_teal.blend(miku_aqua, (w1 + w2 + 2.0) / 4.0);
                    let mut dist = (x - ribbon_center).abs();
                    if dist > 0.5 { dist = 1.0 - dist; }
                    if dist < ribbon_width {
                        let frac = 1.0 - dist / ribbon_width;
                        let sf = frac * frac * (3.0 - 2.0 * frac);
                        col = col.blend(miku_magenta, sf * 0.88);
                        if dist < 0.06 {
                            col = col.blend(miku_pearl, (1.0 - dist / 0.06) * 0.45);
                        }
                    }
                    arrays.get_mut(&zi).unwrap()[idx] = col;
                }
                for &zi in &ARGB_ZONES {
                    if zi == 8 { continue; }
                    let n = fleet.zones[zi].led_count.max(1);
                    let buf = arrays.get_mut(&zi).unwrap();
                    for (i, slot) in buf.iter_mut().enumerate() {
                        let x = i as f64 / n as f64;
                        let w = ((t * 0.4 + zi as f64 * 0.3 + x * std::f64::consts::PI).sin() + 1.0) / 2.0;
                        *slot = miku_teal.blend(miku_aqua, w);
                    }
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
                t += 0.025 * mods.speed_mult();
            }
        }
    }
}

async fn run_audio_push(
    cancel: &mut watch::Receiver<bool>,
    fleet: &Fleet,
    direct_rx: Option<mpsc::Receiver<Color>>,
) {
    let Some(mut rx) = direct_rx else {
        let _ = cancel.changed().await;
        return;
    };
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            maybe_c = rx.recv() => {
                let Some(c) = maybe_c else { return; };
                let arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate()
                    .filter(|(_, z)| z.led_count > 0)
                    .map(|(zi, z)| (zi, vec![c; z.led_count]))
                    .collect();
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_solid(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, args: &[String]) {
    let c = args.first().filter(|s| !s.is_empty()).map(|s| Color::from_hex(s, Color::new(0, 240, 255))).unwrap_or(Color::new(0, 240, 255));
    tokio::select! {
        _ = cancel.changed() => return,
        _ = fleet.transition_all(c, Duration::from_millis(650)) => {}
    }
    let _ = cancel.changed().await;
}

async fn run_off(cancel: &mut watch::Receiver<bool>, fleet: &Fleet) {
    tokio::select! {
        _ = cancel.changed() => return,
        _ = fleet.transition_all(Color::BLACK, Duration::from_millis(480)) => {}
    }
    let _ = cancel.changed().await;
}

fn eval_stops(stops: &[(f64, Color)], v: f64) -> Color {
    let v = v.clamp(0.0, 1.0);
    if v <= stops[0].0 { return stops[0].1; }
    for w in stops.windows(2) {
        if v <= w[1].0 {
            let span = (w[1].0 - w[0].0).max(1e-9);
            return w[0].1.blend(w[1].1, (v - w[0].0) / span);
        }
    }
    stops.last().unwrap().1
}
