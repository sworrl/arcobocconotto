use rand::{rngs::StdRng, Rng, SeedableRng};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

use arco_core::Color;
use arco_hid::{Fleet, KEYBOARD_ZONE};
use arco_weather::{get_global_weather_data, get_semaphore_pose, CelestialPosition};

use crate::modifiers::ModifierDriver;
use crate::themes::{blend_palette, ARGB_ZONES, GPU_ZONE, MOBO_ONBOARD_ZONE, RAM_ZONES};

const DEG2RAD: f64 = std::f64::consts::PI / 180.0;

pub fn interpolate_thermal_spectrum(temp_f: f64) -> Color {
    let stops = [
        (0.0, Color::new(140, 160, 255)),
        (20.0, Color::new(0, 240, 255)),
        (32.0, Color::new(0, 200, 255)),
        (45.0, Color::new(0, 140, 255)),
        (58.0, Color::new(0, 230, 180)),
        (68.0, Color::new(40, 240, 90)),
        (75.0, Color::new(140, 255, 0)),
        (82.0, Color::new(255, 215, 0)),
        (90.0, Color::new(255, 110, 0)),
        (100.0, Color::new(255, 30, 40)),
        (115.0, Color::new(255, 0, 120)),
    ];
    if temp_f <= stops[0].0 { return stops[0].1; }
    for w in stops.windows(2) {
        if temp_f <= w[1].0 {
            let t = (temp_f - w[0].0) / (w[1].0 - w[0].0);
            return w[0].1.blend(w[1].1, t * t * (3.0 - 2.0 * t));
        }
    }
    stops.last().unwrap().1
}

pub fn temperature_to_color(temp_f: f64) -> Color {
    interpolate_thermal_spectrum(temp_f)
}

pub async fn run_weather_effect(name: &str, cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) -> bool {
    match name {
        "weather_live" | "weather_metrics" | "weather_ambient" | "weather_continuous" => {
            run_weather_metrics_engine(name, cancel, &fleet).await;
        }
        "weather_thunderstorm" => run_weather_thunderstorm(name, cancel, &fleet).await,
        "weather_blizzard" => run_weather_blizzard(name, cancel, &fleet).await,
        "weather_rain" => run_weather_rain(name, cancel, &fleet).await,
        "weather_semaphore" => run_weather_semaphore(name, cancel, &fleet).await,
        "weather_aurora_solar" => run_weather_aurora(name, cancel, &fleet).await,
        _ => return false,
    }
    true
}

#[derive(Clone)]
struct WeatherParticle { x: f64, y: f64, speed: f64, col: Color, is_splash: bool, splash_age: f64 }
struct StarTwinkle { idx: usize, phase: f64, speed: f64, col: Color }

const RAINBOW_SPECTRAL: [Color; 7] = [
    Color::new(255, 0, 0), Color::new(255, 127, 0), Color::new(255, 255, 0),
    Color::new(0, 255, 0), Color::new(0, 200, 255), Color::new(0, 65, 255), Color::new(148, 0, 211),
];

async fn run_weather_metrics_engine(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: &Fleet) {
    let mut mods = ModifierDriver::new(theme_id);
    let mut ticker = tokio::time::interval(Duration::from_millis(50));
    let mut rng = StdRng::from_entropy();
    let init = get_global_weather_data();
    let mut sm_temp = init.current.temperature_f;
    let mut sm_hum = init.current.humidity as f64;
    let mut sm_press = init.current.pressure_hpa;
    let mut sm_wind = init.current.wind_speed_mph;
    let mut sm_cloud = init.current.cloud_cover as f64;
    let mut sm_cape = init.current.cape;

    let mut particles: Vec<WeatherParticle> = Vec::with_capacity(48);
    let mut last_spawn = Instant::now();
    let star_cols = [Color::new(255, 255, 255), Color::new(215, 238, 255), Color::new(225, 250, 255), Color::new(255, 242, 210)];
    let mut stars: Vec<StarTwinkle> = (0..28).map(|_| StarTwinkle {
        idx: rng.gen_range(0..126),
        phase: rng.r#gen::<f64>() * std::f64::consts::TAU,
        speed: rng.r#gen::<f64>() * 0.45 + 0.20,
        col: star_cols[rng.gen_range(0..star_cols.len())],
    }).collect();

    let (mut lightning_active, mut lightning_dur) = (false, 0i32);
    let (mut df_active, mut df_age, mut df_dur) = (false, 0.0f64, 0.35f64);
    let mut last_df_check = Instant::now();
    let (mut dd_active, mut dd_x, mut dd_speed) = (false, 0.0f64, 0.15f64);
    let mut last_dd_spawn = Instant::now();
    let (mut _sig_l, mut _sig_r, mut sig_idx) = (180.0f64, 180.0f64, 0usize);
    let mut last_pose_change = Instant::now();
    let mut t = 0.0f64;

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.050);
                t += 0.050 * mods.speed_mult();
                let wdata = get_global_weather_data();
                let (raw, cel, opt, sw, sg) = (&wdata.current, &wdata.celestial, &wdata.optics, &wdata.space, &wdata.stormglass);
                let lr = 0.06;
                sm_temp += (raw.temperature_f - sm_temp) * lr;
                sm_hum += (raw.humidity as f64 - sm_hum) * lr;
                sm_press += (raw.pressure_hpa - sm_press) * lr;
                sm_wind += (raw.wind_speed_mph - sm_wind) * lr;
                sm_cloud += (raw.cloud_cover as f64 - sm_cloud) * lr;
                sm_cape += (raw.cape - sm_cape) * lr;

                let thermal_col = interpolate_thermal_spectrum(sm_temp);
                let heat_sizzle = ((sm_temp - 78.0) / 25.0).clamp(0.0, 1.0);
                let frost_freeze = ((36.0 - sm_temp) / 36.0).clamp(0.0, 1.0);
                let humid_r = (sm_hum / 100.0).clamp(0.0, 1.0);
                let dewpoint_col = if humid_r > 0.5 {
                    thermal_col.blend(Color::new(0, 245, 195), (humid_r - 0.5) * 1.8)
                } else {
                    thermal_col.blend(Color::new(255, 200, 80), (0.5 - humid_r) * 1.2)
                };

                let press_delta = ((sm_press - 1013.25) / 30.0).clamp(-1.0, 1.0);
                let press_period = 10.0 + press_delta * 2.5;
                let press_breath = ((t * std::f64::consts::TAU / press_period).sin() + 1.0) / 2.0;
                let ambient_lum = 0.68 + 0.22 * press_breath + 0.08 * press_delta;

                let cloud_r = (sm_cloud / 100.0).clamp(0.0, 1.0);
                let sky_base_col = if cel.is_sun_up {
                    if cel.sun_altitude_deg <= 6.0 {
                        let g = Color::new(255, 120, 50).blend(Color::new(255, 40, 20), if opt.sky_reddening_factor > 0.1 { opt.sky_reddening_factor * 0.6 } else { 0.0 });
                        g.blend(Color::new(180, 120, 110), cloud_r)
                    } else {
                        let c = Color::new(0, 170, 255).blend(Color::new(210, 225, 240), if opt.turbidity_index > 1.5 { (opt.turbidity_index - 1.0) / 4.0 * 0.4 } else { 0.0 });
                        c.blend(Color::new(160, 180, 205), cloud_r)
                    }
                } else if cel.sun_altitude_deg > -12.0 {
                    let tw = Color::new(40, 25, 85).blend(Color::new(85, 20, 65), if opt.sky_reddening_factor > 0.1 { opt.sky_reddening_factor * 0.5 } else { 0.0 });
                    tw.blend(Color::new(25, 30, 55), cloud_r)
                } else {
                    Color::new(10, 12, 45).blend(Color::new(30, 35, 55), cloud_r)
                };

                let wind_ratio = (sm_wind / 35.0).clamp(0.0, 1.0);
                let wind_freq = 0.18 + wind_ratio * 0.32;
                let wind_turb = (t * wind_freq * 1.5).sin() * 0.10 + (t * wind_freq * 0.9).cos() * 0.08;
                let has_alerts = !wdata.alerts.is_empty();
                let has_dist_storm = raw.distant_storm_active || sm_cape > 300.0;
                if has_dist_storm && !df_active {
                    let interval = Duration::from_secs_f64((14.0 - sm_cape / 150.0).max(4.0));
                    if last_df_check.elapsed() > interval && rng.r#gen::<f64>() < 0.24 {
                        df_active = true; df_age = 0.0; df_dur = rng.r#gen::<f64>() * 0.25 + 0.25; last_df_check = Instant::now();
                    }
                }
                let df_int = if df_active {
                    df_age += 0.050;
                    if df_age >= df_dur { df_active = false; 0.0 } else { (df_age / df_dur * std::f64::consts::PI).sin() }
                } else { 0.0 };

                if heat_sizzle > 0.40 && humid_r < 0.28 && !dd_active && last_dd_spawn.elapsed() > Duration::from_secs(18) && rng.r#gen::<f64>() < 0.12 {
                    dd_active = true; dd_x = 0.0; dd_speed = rng.r#gen::<f64>() * 0.12 + 0.08; last_dd_spawn = Instant::now();
                }
                if dd_active { dd_x += dd_speed * 2.0; if dd_x > 22.0 { dd_active = false; } }

                let word = match raw.condition_cat.as_str() { "storm" => "STORM", "rain" => "RAIN", _ if raw.wind_speed_mph >= 34.0 => "GALE", _ => "FAIR" };
                if last_pose_change.elapsed() > Duration::from_millis(2200) {
                    sig_idx = (sig_idx + 1) % word.len();
                    last_pose_change = Instant::now();
                }
                let pose = get_semaphore_pose(word.as_bytes()[sig_idx] as char);
                _sig_l += (pose.left_angle - _sig_l) * 0.28;
                _sig_r += (pose.right_angle - _sig_r) * 0.28;

                let mut arrays = HashMap::new();
                let sg_col = Color::from_hex(&sg.color_hex, Color::new(0, 240, 255));
                for (i, &zi) in RAM_ZONES.iter().enumerate() {
                    let stick_phase = i as f64 * 0.35 + t * wind_freq * 0.4;
                    let buf: Vec<Color> = (0..5usize).map(|led| {
                        let wave = ((t * 0.35 - led as f64 * 0.5 + stick_phase).sin() + 1.0) / 2.0;
                        let mut col = thermal_col.blend(dewpoint_col, (led as f64 / 4.0) * 0.7);
                        if sg.crystallinity > 0.15 {
                            match sg.morphology.as_str() {
                                "Needle Ferning" if led >= 2 => { col = col.blend(sg_col, sg.crystallinity * ((t * 1.2 + i as f64 * 0.8 + led as f64 * 1.2).sin() * 0.2 + 0.8)); }
                                "Rising Crystals" => { col = col.blend(sg_col, sg.crystallinity * ((t * 1.5 - led as f64 + i as f64 * 0.5).sin() * 0.5 + 0.5)); }
                                "Floating Spots" if (1..=3).contains(&led) => { col = col.blend(sg_col, sg.crystallinity * 0.6); }
                                "Bottom Sediment" if led <= 1 => { col = col.blend(sg_col, sg.crystallinity * 0.7); }
                                _ => {}
                            }
                        }
                        if has_dist_storm && i == 3 && led >= 2 && df_active {
                            col = col.blend(Color::new(120, 90, 180).blend(Color::new(240, 230, 255), df_int), df_int * 0.7);
                        }
                        if cel.is_sun_up && i == 0 && led >= 3 {
                            col = col.blend(Color::new(255, 220, 130), 0.35);
                        }
                        let shimmer = (t * 0.60 + (i * 5 + led) as f64 * 0.4).sin() * (humid_r * 0.12);
                        col.scale(((ambient_lum + shimmer + wave * 0.18) * 0.85).clamp(0.1, 1.0))
                    }).collect();
                    arrays.insert(zi, buf);
                }

                let gpu_breathe = ((t * 0.30 + wind_turb * 0.3).sin() + 1.0) * 0.15 + 0.70;
                let gpu_col = if cel.is_sun_up {
                    if cel.sun_altitude_deg <= 6.0 {
                        Color::new(255, 69, 0).blend(Color::new(255, 165, 0), ((t * 0.4).sin() + 1.0) / 2.0)
                    } else if cel.sun_altitude_deg <= 25.0 {
                        Color::new(255, 215, 0)
                    } else if heat_sizzle > 0.2 {
                        let cb = ((t * 0.8).sin() + 1.0) / 2.0;
                        Color::new(255, 215, 0).blend(Color::new(255, 60, 20), cb * heat_sizzle * 0.6).blend(Color::WHITE, 0.25)
                    } else {
                        Color::new(255, 245, 180).blend(Color::WHITE, 0.4)
                    }
                } else if cel.is_moon_up {
                    Color::new(180, 210, 255).scale(0.3 + 0.7 * (cel.moon_illumination / 100.0))
                } else {
                    Color::new(20, 25, 75)
                };
                arrays.insert(GPU_ZONE, vec![gpu_col.scale(gpu_breathe * ambient_lum)]);

                if raw.condition_cat == "storm" && !lightning_active && rng.r#gen::<f64>() < 0.030 {
                    lightning_active = true; lightning_dur = rng.gen_range(1..4);
                }
                let cel_az_rad = (if cel.is_sun_up { cel.sun_azimuth_deg } else { cel.moon_azimuth_deg }) * DEG2RAD;
                let alert_col = Color::new(255, 0, 50);

                for (fan_idx, &zi) in ARGB_ZONES.iter().enumerate() {
                    let n = fleet.zones[zi].led_count.max(1);
                    let buf: Vec<Color> = (0..n).map(|j| {
                        if lightning_active { return Color::WHITE; }
                        if has_alerts {
                            return alert_col.scale(0.2).blend(alert_col, ((t * 4.0).sin() + 1.0) / 2.0);
                        }
                        let ang = j as f64 / n as f64 * std::f64::consts::TAU;
                        let vp = ang + t * wind_freq + fan_idx as f64 * 0.4;
                        let vw = (vp.sin() + (vp * 0.5).cos() + 2.0) / 4.0;
                        let cel_beam = (ang - cel_az_rad).cos().max(0.0) * 0.30;
                        let cloud_mist = ((t * 0.15 + ang * 1.5).sin() + 1.0) / 2.0;
                        let mut c = sky_base_col.blend(thermal_col, vw * 0.4);
                        if sw.aurora_active && (2..=4).contains(&fan_idx) {
                            let aw = ((t * 0.4 + ang * 2.0).sin() + 1.0) / 2.0;
                            c = c.blend(Color::new(0, 255, 128).blend(Color::new(240, 0, 130), sw.aurora_crimson_nitro * aw), sw.aurora_green_oxygen * 0.65);
                        }
                        if (fan_idx == 0 || fan_idx == 1) && has_dist_storm {
                            c = c.blend(Color::new(35, 22, 55), 0.55);
                            if df_active { c = c.blend(Color::new(130, 95, 190).blend(Color::new(240, 230, 255), df_int), df_int * 0.75); }
                        }
                        if cel.is_sun_up && cel_beam > 0.05 {
                            c = c.blend(Color::new(255, 220, 120), cel_beam * (1.0 - cloud_r * 0.7));
                        } else if cel.is_moon_up && cel_beam > 0.05 {
                            c = c.blend(Color::new(190, 220, 255), cel_beam * (cel.moon_illumination / 100.0));
                        }
                        if cloud_r > 0.1 { c = c.blend(Color::new(190, 205, 220), cloud_mist * cloud_r * 0.4); }
                        c.scale(((ambient_lum + vw * 0.22 + cel_beam * 0.15) * 0.85).clamp(0.1, 1.0))
                    }).collect();
                    arrays.insert(zi, buf);
                }
                if lightning_active { lightning_dur -= 1; if lightning_dur <= 0 { lightning_active = false; } }

                let mb = ((t * 0.35).sin() + 1.0) * 0.12 + 0.76;
                arrays.insert(MOBO_ONBOARD_ZONE, vec![
                    thermal_col.blend(dewpoint_col, 0.4).scale(mb * ambient_lum),
                    sky_base_col.blend(thermal_col, 0.5).scale(mb * ambient_lum),
                ]);
                arrays.insert(5, vec![thermal_col]);
                let hp = ((t * 1.8).sin() + 1.0) / 2.0;
                arrays.insert(6, vec![if has_alerts { alert_col.scale(0.35 + 0.65 * hp) } else { dewpoint_col.scale(0.45 + 0.55 * hp) }]);
                arrays.insert(7, (0..9usize).map(|j| {
                    let w = ((t * wind_freq * 0.8 + j as f64 * 0.35).sin() + 1.0) / 2.0;
                    dewpoint_col.blend(thermal_col, w).scale((0.40 + 0.60 * w) * ambient_lum)
                }).collect());

                let mut kbuf = vec![Color::BLACK; 126];
                if matches!(raw.condition_cat.as_str(), "storm" | "rain" | "heavy_rain" | "drizzle") {
                    let spawn_iv = Duration::from_millis((120.0 - raw.precipitation_mm * 15.0).max(35.0) as u64);
                    if last_spawn.elapsed() > spawn_iv && particles.len() < 32 {
                        particles.push(WeatherParticle {
                            x: rng.gen_range(0..21) as f64, y: 0.0,
                            speed: rng.r#gen::<f64>() * 0.25 + 0.15 + raw.precipitation_mm * 0.03,
                            col: Color::new(180, 225, 255).blend(thermal_col, 0.25), is_splash: false, splash_age: 0.0,
                        });
                        last_spawn = Instant::now();
                    }
                    kbuf.fill(if lightning_active { Color::WHITE } else { sky_base_col.scale(0.45) });
                    let mut next_p = Vec::with_capacity(particles.len());
                    for mut p in particles.drain(..) {
                        if p.is_splash {
                            p.splash_age += 0.08;
                            if p.splash_age < 0.45 {
                                let cx = p.x as usize;
                                if cx < 21 { kbuf[5 * 21 + cx] = kbuf[5 * 21 + cx].blend(Color::new(220, 245, 255), 1.0 - p.splash_age / 0.45); }
                                if cx > 0 { kbuf[5 * 21 + cx - 1] = kbuf[5 * 21 + cx - 1].blend(Color::new(140, 210, 255), 0.5 * (1.0 - p.splash_age / 0.45)); }
                                if cx < 20 { kbuf[5 * 21 + cx + 1] = kbuf[5 * 21 + cx + 1].blend(Color::new(140, 210, 255), 0.5 * (1.0 - p.splash_age / 0.45)); }
                                next_p.push(p);
                            }
                        } else {
                            p.y += p.speed * 2.0;
                            if p.y >= 5.0 { p.is_splash = true; p.splash_age = 0.0; }
                            else { kbuf[(p.y as usize) * 21 + (p.x as usize) % 21] = p.col; }
                            next_p.push(p);
                        }
                    }
                    particles = next_p;
                } else {
                    for col in 0..21usize {
                        let tc = col as f64 / 20.0;
                        let ws = ((t * wind_freq * 0.5 + tc * 2.0).sin() + 1.0) / 2.0;
                        for row in 0..6usize {
                            let tr = row as f64 / 5.0;
                            let conv = ((t * 0.25 - tr * 1.5 + tc).sin() + 1.0) / 2.0;
                            let mut cc = sky_base_col.blend(thermal_col, conv * 0.4 + ws * 0.25)
                                .blend(dewpoint_col, (1.0 - tr) * humid_r * 0.35);
                            if has_dist_storm && col <= 5 {
                                let d = col as f64 / 5.0;
                                let ah = 1.0 - (row as f64 - 1.0) / 4.0;
                                let den = ((1.0 - d) * 0.85 * ah).max(0.0);
                                let mut sc = if row <= 2 { Color::new(44, 30, 66).blend(Color::new(90, 80, 120), 0.6) } else { Color::new(22, 14, 38).blend(Color::new(44, 30, 66), 0.4) };
                                if df_active { sc = sc.blend(Color::new(140, 110, 210).blend(Color::new(255, 250, 255), df_int), df_int * 0.80); }
                                cc = cc.blend(sc, den);
                            }
                            if raw.cloud_cover_high > 5 && row <= 1 {
                                let cw = ((t * 0.08 + tc * 3.0).sin() + 1.0) / 2.0;
                                cc = cc.blend(Color::new(220, 235, 255), cw * (raw.cloud_cover_high as f64 / 100.0) * 0.40);
                            }
                            if opt.has_rainbow_42deg {
                                let bd = (col as f64 - 5.0).hypot((row as f64 - 1.5) * 1.8);
                                if (4.2..=6.8).contains(&bd) {
                                    let bn = (bd - 4.2) / 2.6;
                                    let bi = ((bn * 6.0) as usize).min(6);
                                    cc = cc.blend(RAINBOW_SPECTRAL[bi], (bn * std::f64::consts::PI).sin() * opt.rainbow_intensity * 0.70);
                                }
                            }
                            if opt.has_solar_halo_22deg && cel.is_sun_up {
                                let (dx, dy) = (col as f64 - cel.sun_x, (row as f64 - cel.sun_y) * 1.8);
                                let hd = dx.hypot(dy);
                                if (hd - 3.8).abs() < 0.6 { cc = cc.blend(Color::new(255, 240, 210), (1.0 - (hd - 3.8).abs() / 0.6) * 0.45); }
                                if opt.has_sundogs_parhelia && dy.abs() < 0.8 && ((dx - 3.8).abs() < 0.7 || (dx + 3.8).abs() < 0.7) {
                                    cc = cc.blend(Color::new(255, 215, 150), (((t * 1.5).sin() + 1.0) * 0.15 + 0.70) * 0.65);
                                }
                            }
                            if heat_sizzle > 0.15 && row >= 4 {
                                let md = (t * 5.0 + col as f64 * 0.8 + row as f64 * 1.2).sin() * heat_sizzle * 0.22;
                                if md > 0.0 { cc = cc.blend(Color::new(255, 80, 20), md); }
                            }
                            if dd_active && row == 5 && (col as f64 - dd_x).abs() < 1.8 {
                                cc = cc.blend(Color::new(245, 190, 110), (1.0 - (col as f64 - dd_x).abs() / 1.8) * 0.65);
                            }
                            if frost_freeze > 0.20 {
                                let fw = ((t * 1.1 + col as f64 * 0.5 + row as f64 * 0.8).sin() + 1.0) / 2.0;
                                if fw > 0.75 { cc = cc.blend(Color::new(235, 250, 255), (fw - 0.75) / 0.25 * frost_freeze * 0.5); }
                            }
                            kbuf[row * 21 + col] = cc.scale(((ambient_lum + ws * 0.12 + conv * 0.12) * 0.85).clamp(0.08, 1.0));
                        }
                    }
                    if !cel.is_sun_up && cloud_r < 0.65 {
                        for st in stars.iter_mut() {
                            st.phase += 0.016 * st.speed;
                            let tw = ((st.phase.sin() + 1.0) / 2.0).powf(2.5);
                            if tw > 0.25 {
                                kbuf[st.idx] = kbuf[st.idx].blend(st.col, ((tw - 0.25) / 0.75) * 0.75);
                            }
                        }
                    }
                }
                render_celestial_orb(&mut kbuf, cel, cloud_r, t);
                arrays.insert(KEYBOARD_ZONE, kbuf);
                mods.apply_to_zones(&mut arrays, t);
                if lightning_active { fleet.set_zone_led_arrays_instant(&arrays); } else { fleet.set_zone_led_arrays(&arrays); }
            }
        }
    }
}

fn render_celestial_orb(kbuf: &mut [Color], cel: &CelestialPosition, cloud_r: f64, t: f64) {
    let diffuse = (1.0 - cloud_r * 0.85).max(0.15);
    if cel.is_sun_up {
        let alt = cel.sun_altitude_deg;
        let (core, corona) = if alt <= 6.0 {
            (Color::new(255, 80, 0), Color::new(255, 160, 30))
        } else if alt <= 25.0 {
            (Color::new(255, 215, 0), Color::new(255, 240, 100))
        } else {
            (Color::new(255, 255, 240), Color::new(255, 235, 150))
        };
        let pulse = ((t * 0.40).sin() + 1.0) * 0.10 + 0.90;
        for r in 0..6usize {
            for c in 0..21usize {
                let (dx, dy) = (c as f64 - cel.sun_x, (r as f64 - cel.sun_y) * 1.8);
                let dist = dx.hypot(dy);
                if dist < 1.3 {
                    kbuf[r * 21 + c] = kbuf[r * 21 + c].blend(core, ((1.0 - dist / 1.3) * pulse * diffuse * 1.15).min(1.0));
                } else if dist < 4.8 {
                    let ray = (dy.atan2(dx) * 4.0 + t * 0.50).sin() * 0.18 + 0.82;
                    kbuf[r * 21 + c] = kbuf[r * 21 + c].blend(corona, ((1.0 - dist / 4.8) * ray * 0.55 * pulse * diffuse).min(1.0));
                }
            }
        }
        if (-4.0..=8.0).contains(&alt) {
            let ai = (1.0 - (alt - 2.0).abs() / 6.0) * pulse * diffuse;
            for c in 0..21usize {
                kbuf[5 * 21 + c] = kbuf[5 * 21 + c].blend(Color::new(255, 60, 50), ai * 0.65);
                kbuf[4 * 21 + c] = kbuf[4 * 21 + c].blend(Color::new(255, 140, 0), ai * 0.35);
            }
        }
    } else if cel.is_moon_up {
        let ir = cel.moon_illumination / 100.0;
        let pulse = ((t * 0.25).sin() + 1.0) * 0.08 + 0.92;
        for r in 0..6usize {
            for c in 0..21usize {
                let dist = (c as f64 - cel.moon_x).hypot((r as f64 - cel.moon_y) * 1.8);
                if dist < 1.2 {
                    kbuf[r * 21 + c] = kbuf[r * 21 + c].blend(Color::new(220, 235, 255), ((1.0 - dist / 1.2) * (0.3 + 0.7 * ir) * pulse * diffuse * 1.05).min(1.0));
                } else if dist < 3.5 && ir > 0.15 {
                    kbuf[r * 21 + c] = kbuf[r * 21 + c].blend(Color::new(120, 170, 255), ((1.0 - dist / 3.5) * ir * 0.40 * pulse * diffuse).min(1.0));
                }
            }
        }
    }
}

async fn run_weather_thunderstorm(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: &Fleet) {
    let mut mods = ModifierDriver::new(theme_id);
    let mut ticker = tokio::time::interval(Duration::from_millis(20));
    let mut rng = StdRng::from_entropy();
    let (mut t, mut flash_dur, mut flash_zone) = (0.0f64, 0i32, 0usize);
    let (c_dark, c_cloud) = (Color::new(8, 4, 24), Color::new(35, 15, 65));
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.020);
                t += 0.02 * mods.speed_mult();
                if flash_dur <= 0 && rng.r#gen::<f64>() < 0.025 {
                    flash_dur = rng.gen_range(3..8);
                    flash_zone = rng.gen_range(0..fleet.zones.len());
                }
                let flashing = flash_dur > 0;
                if flashing { flash_dur -= 1; }
                let mut arrays = HashMap::new();
                for &zi in &ARGB_ZONES {
                    let n = fleet.zones[zi].led_count;
                    arrays.insert(zi, (0..n).map(|j| {
                        if flashing && (flash_zone == zi || rng.r#gen::<f64>() < 0.25) { Color::WHITE }
                        else { c_dark.blend(c_cloud, ((t * 0.4 + j as f64 * 0.3).sin() + 1.0) / 2.0) }
                    }).collect());
                }
                for &zi in &RAM_ZONES {
                    arrays.insert(zi, vec![if flashing && flash_zone == zi { Color::WHITE } else { c_cloud }; 5]);
                }
                arrays.insert(GPU_ZONE, vec![if flashing && flash_zone == GPU_ZONE { Color::WHITE } else { c_dark }]);
                let mut kbuf = vec![c_dark; 126];
                if flashing {
                    let bc = rng.gen_range(0..21isize);
                    for row in 0..6usize {
                        let c = (bc + rng.gen_range(-1..=1)).clamp(0, 20) as usize;
                        kbuf[row * 21 + c] = Color::WHITE;
                    }
                }
                arrays.insert(KEYBOARD_ZONE, kbuf);
                mods.apply_to_zones(&mut arrays, t);
                if flashing { fleet.set_zone_led_arrays_instant(&arrays); } else { fleet.set_zone_led_arrays(&arrays); }
            }
        }
    }
}

async fn run_weather_blizzard(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: &Fleet) {
    let mut mods = ModifierDriver::new(theme_id);
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let (c_ice, c_white, c_deep) = (Color::new(0, 240, 255), Color::new(235, 250, 255), Color::new(15, 55, 110));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.02 * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate().map(|(zi, z)| {
                    (zi, (0..z.led_count).map(|j| {
                        let gale = (t * 0.85 + (zi * 5 + j) as f64 * 0.22).sin() * (t * 0.55 + j as f64 * 0.12).cos();
                        let w = (gale + 1.0) / 2.0;
                        if w > 0.72 { c_ice.blend(c_white, (w - 0.72) / 0.28) } else { c_deep.blend(c_ice, w / 0.72) }
                    }).collect())
                }).collect();
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_weather_rain(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: &Fleet) {
    let mut mods = ModifierDriver::new(theme_id);
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let (c_rain, c_splash, c_dark) = (Color::new(0, 136, 255), Color::new(120, 235, 255), Color::new(10, 35, 85));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.022 * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate().map(|(zi, z)| {
                    (zi, (0..z.led_count).map(|j| {
                        let w = ((t * 1.1 - j as f64 * 0.30 + zi as f64 * 0.4).sin() + 1.0) / 2.0;
                        if w > 0.70 { c_rain.blend(c_splash, (w - 0.70) / 0.30) } else { c_dark.blend(c_rain, w / 0.70) }
                    }).collect())
                }).collect();
                let mut kbuf = vec![Color::BLACK; 126];
                for col in 0..21usize {
                    let cf = col.min(19) as f64;
                    let spd1 = 3.8 + 1.4 * (cf * 1.91).sin();
                    let off1 = (cf * 2.71 + (cf * 1.13).cos() * 2.1).rem_euclid(9.0);
                    let spd2 = 2.9 + 1.1 * (cf * 2.33 + 0.7).cos();
                    let off2 = (cf * 4.83 + 3.9).rem_euclid(9.0);
                    let head1 = (t * spd1 + off1).rem_euclid(9.0) - 1.5;
                    let head2 = (t * spd2 + off2).rem_euclid(9.0) - 1.5;
                    let splash_p = ((5.0 - head1).abs() < 0.65 || (5.0 - head2).abs() < 0.65) as u8 as f64 * 0.55;
                    for row in 0..6usize {
                        let rf = row as f64;
                        let mut sval = 0.0f64;
                        let mut tip = 0.0f64;
                        for head_y in [head1, head2] {
                            let dy = rf - head_y;
                            if dy.abs() < 0.70 {
                                let g = (-((dy * dy) / 0.16)).exp();
                                tip = tip.max(g);
                                sval = sval.max(g);
                            } else if dy < 0.0 && dy > -3.4 {
                                sval = sval.max((dy * 1.0).exp() * 0.85);
                            }
                        }
                        let mut c = c_dark.scale(0.20).blend(c_rain, sval.clamp(0.0, 1.0));
                        if tip > 0.25 {
                            c = c.blend(c_splash, ((tip - 0.25) / 0.75).clamp(0.0, 1.0));
                        }
                        if row == 5 && splash_p > 0.0 {
                            c = c.blend(c_splash, splash_p);
                        }
                        kbuf[row * 21 + col] = c;
                    }
                }
                arrays.insert(KEYBOARD_ZONE, kbuf);
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_weather_semaphore(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: &Fleet) {
    let mut mods = ModifierDriver::new(theme_id);
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let pal = [Color::new(255, 30, 30), Color::new(245, 250, 255), Color::new(0, 110, 255), Color::new(255, 214, 0)];
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.015 * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate().map(|(zi, z)| {
                    (zi, (0..z.led_count).map(|j| blend_palette(&pal, t * 0.4 + zi as f64 * 0.35 + j as f64 * 0.12)).collect())
                }).collect();
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_weather_aurora(theme_id: &str, mut cancel: watch::Receiver<bool>, fleet: &Fleet) {
    let mut mods = ModifierDriver::new(theme_id);
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let pal = [Color::new(0, 255, 128), Color::new(0, 240, 255), Color::new(180, 0, 255), Color::new(255, 0, 85), Color::new(0, 17, 40)];
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.03 * mods.speed_mult();
                let mut arrays: HashMap<usize, Vec<Color>> = fleet.zones.iter().enumerate().map(|(zi, z)| {
                    (zi, (0..z.led_count).map(|j| {
                        let c1 = (t * 0.15 + zi as f64 * 0.4 + j as f64 * 0.08).sin();
                        let c2 = (t * 0.10 - zi as f64 * 0.25 + j as f64 * 0.04).cos();
                        let val = (c1 + c2 + 2.0) / 4.0;
                        blend_palette(&pal, t * 0.06 + val * pal.len() as f64)
                    }).collect())
                }).collect();
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}
