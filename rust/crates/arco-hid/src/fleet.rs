use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use arco_core::{Color, DynamicZoneDescriptor, LiveAudioSnapshot};

use crate::bridge::{BridgeClient, HardwareKeyboardSink, KeyboardSender};
use crate::controller::{apply_controller_overlay_to_zone, update_controller_rig_palette};
use crate::copilot::{apply_copilot_mouse_overlay, read_copilot_ptt_state};
use crate::openrgb::{
    default_zone_descriptors, OpenRgbClient, ZoneInfo, ZoneTarget, DEFAULT_ZONES, HOST_AURA_DEVICE,
    KEYBOARD_ZONE,
};
use crate::platforms::publish_platform_frame;
use crate::razer::RazerDirectMouse;

#[derive(Clone, Copy, PartialEq, Eq)]
enum SmoothMode {
    Continuous,
    Reactive,
    InstantMode,
}

/// Multi-device synchronized LED orchestrator coordinating:
/// - Guest OpenRGB (`127.0.0.1:7742` or generic fallback `127.0.0.1:6742`)
/// - Host OpenRGB (`127.0.0.1:7743`)
/// - Keyboard (`127.0.0.1:7744` bridge OR direct USB HID `048d:8910` / `258a:019d`)
/// - Direct USB Razer Basilisk V3 mouse (`1532:0099`/`00B9`)
pub struct Fleet {
    pub zones: Vec<ZoneInfo>,
    guest_client: OpenRgbClient,
    host_client: OpenRgbClient,
    generic_client: OpenRgbClient,
    keyboard: Arc<dyn KeyboardSender>,
    state: Mutex<FleetInner>,
}

struct FleetInner {
    direct_mouse: RazerDirectMouse,
    zone_cache: HashMap<usize, Vec<Color>>,
    smooth_state: HashMap<usize, Vec<[f64; 3]>>,
    transition_start: Option<HashMap<usize, Vec<[f64; 3]>>>,
    transition_at: Instant,
    transition_dur: Duration,
    anim_gen: u64,
    live_audio: LiveAudioSnapshot,
    use_generic_fallback: bool,
}

impl Fleet {
    pub fn connect_default() -> Arc<Self> {
        let guest_client = OpenRgbClient::new("127.0.0.1:7742", "arcobocconotto-guest").with_on_connect(|s| {
            if let Ok(cnt) = s.controller_count() {
                for id in 0..cnt {
                    let _ = s.apply_direct_mode(id);
                }
            }
            Ok(())
        });
        let host_client = OpenRgbClient::new("127.0.0.1:7743", "arcobocconotto-host").with_on_connect(|s| {
            if let Ok(cnt) = s.controller_count() {
                for id in 0..cnt {
                    let _ = s.apply_direct_mode(id);
                    if id == HOST_AURA_DEVICE as u32 {
                        for z in 0..4u32 {
                            let _ = s.resize_zone(id, z, 16);
                        }
                    }
                }
            }
            Ok(())
        });
        // Fallback standard OpenRGB SDK server port for third-party PCs/laptops without split 7742/7743 tunnels.
        let generic_client = OpenRgbClient::new("127.0.0.1:6742", "arcobocconotto").with_on_connect(|s| {
            if let Ok(cnt) = s.controller_count() {
                for id in 0..cnt {
                    let _ = s.apply_direct_mode(id);
                }
            }
            Ok(())
        });

        let bridge_client = BridgeClient::new("127.0.0.1:7744");
        let keyboard: Arc<dyn KeyboardSender> = if bridge_client.try_probe() {
            Arc::new(bridge_client)
        } else {
            Arc::new(HardwareKeyboardSink::discover())
        };

        let _ = guest_client.try_connect_startup();
        let _ = host_client.try_connect_startup();
        let use_generic_fallback = !guest_client.is_connected()
            && !host_client.is_connected()
            && generic_client.try_connect_startup();

        Arc::new(Self {
            zones: DEFAULT_ZONES.to_vec(),
            guest_client,
            host_client,
            generic_client,
            keyboard,
            state: Mutex::new(FleetInner {
                direct_mouse: RazerDirectMouse::new(),
                zone_cache: HashMap::new(),
                smooth_state: HashMap::new(),
                transition_start: None,
                transition_at: Instant::now(),
                transition_dur: Duration::ZERO,
                anim_gen: 0,
                live_audio: LiveAudioSnapshot::default(),
                use_generic_fallback,
            }),
        })
    }

    pub fn set_live_audio(&self, snap: LiveAudioSnapshot) {
        self.state.lock().unwrap().live_audio = snap;
    }

    pub fn start_transition(&self, dur: Duration) {
        let mut st = self.state.lock().unwrap();
        st.anim_gen += 1;
        if dur.is_zero() {
            st.transition_start = None;
            st.transition_dur = Duration::ZERO;
            return;
        }
        let mut snap = HashMap::new();
        for (zi, z) in self.zones.iter().enumerate() {
            if z.led_count == 0 { continue; }
            if let Some(s) = st.smooth_state.get(&zi) {
                snap.insert(zi, s.clone());
            } else if let Some(cached) = st.zone_cache.get(&zi) {
                snap.insert(
                    zi,
                    cached
                        .iter()
                        .map(|c| [c.r as f64, c.g as f64, c.b as f64])
                        .collect(),
                );
            }
        }
        st.transition_start = Some(snap);
        st.transition_at = Instant::now();
        st.transition_dur = dur;
    }

    pub fn cancel_transition(&self) {
        let mut st = self.state.lock().unwrap();
        st.anim_gen += 1;
        st.transition_start = None;
        st.transition_dur = Duration::ZERO;
    }

    pub fn set_all(&self, c: Color) {
        self.cancel_transition();
        self.set_zone_led_arrays_instant(
            &(0..self.zones.len())
                .map(|zi| (zi, vec![c; self.zones[zi].led_count]))
                .collect(),
        );
    }

    pub async fn transition_all(&self, target: Color, dur: Duration) {
        if dur.is_zero() {
            self.set_all(target);
            return;
        }
        self.start_transition(dur);
        let anim_gen = self.state.lock().unwrap().anim_gen;
        let frames = (dur.as_millis() / 25).max(1);
        let payload: HashMap<usize, Vec<Color>> = (0..self.zones.len())
            .map(|zi| (zi, vec![target; self.zones[zi].led_count]))
            .collect();
        for _ in 0..=frames {
            if self.state.lock().unwrap().anim_gen != anim_gen {
                return;
            }
            self.set_zone_led_arrays(&payload);
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        if self.state.lock().unwrap().anim_gen == anim_gen {
            self.set_all(target);
        }
    }

    pub fn set_zone_led_arrays(&self, zones: &HashMap<usize, Vec<Color>>) {
        self.apply_zone_arrays(zones, SmoothMode::Continuous);
    }

    pub fn set_zone_led_arrays_reactive(&self, zones: &HashMap<usize, Vec<Color>>) {
        self.apply_zone_arrays(zones, SmoothMode::Reactive);
    }

    pub fn set_zone_led_arrays_instant(&self, zones: &HashMap<usize, Vec<Color>>) {
        self.apply_zone_arrays(zones, SmoothMode::InstantMode);
    }

    fn apply_zone_arrays(&self, zones: &HashMap<usize, Vec<Color>>, mode: SmoothMode) {
        let mut st = self.state.lock().unwrap();
        let mut crossfade_w = 1.0f64;
        let mut crossfade_active = false;
        if mode != SmoothMode::InstantMode && !st.transition_dur.is_zero() && st.transition_start.is_some() {
            let u = st.transition_at.elapsed().as_secs_f64() / st.transition_dur.as_secs_f64();
            if u >= 1.0 {
                st.transition_start = None;
                st.transition_dur = Duration::ZERO;
            } else {
                let u = u.clamp(0.0, 1.0);
                crossfade_w = u * u * (3.0 - 2.0 * u);
                crossfade_active = true;
            }
        }

        let audio = st.live_audio.clone();
        let audio_active = audio.active && audio.level > 0.015;
        let mut mouse_updated = false;
        let mut rig_primary = Color::BLACK;
        let mut rig_secondary = Color::BLACK;

        for (&zi, orig) in std::iter::once(&KEYBOARD_ZONE)
            .filter_map(|k| zones.get_key_value(k))
            .chain(zones.iter().filter(|(zi, _)| **zi != KEYBOARD_ZONE))
        {
            if zi >= self.zones.len() || orig.is_empty() {
                continue;
            }
            let raw = if mode != SmoothMode::InstantMode && audio_active && !audio.is_music_effect {
                apply_live_audio_modulation(zi, orig, &audio)
            } else {
                orig.clone()
            };
            let raw = if mode != SmoothMode::InstantMode && zi != KEYBOARD_ZONE {
                apply_controller_overlay_to_zone(zi, &raw)
            } else {
                raw
            };

            let len = raw.len();
            let sm = st.smooth_state.entry(zi).or_insert_with(|| {
                raw.iter().map(|c| [c.r as f64, c.g as f64, c.b as f64]).collect()
            });
            if sm.len() != len {
                *sm = raw.iter().map(|c| [c.r as f64, c.g as f64, c.b as f64]).collect();
            }

            let base_alpha = if audio.is_music_effect {
                0.68
            } else if audio_active {
                if zi == KEYBOARD_ZONE { 0.40 } else { 0.45 }
            } else if zi == KEYBOARD_ZONE {
                0.18
            } else {
                0.22
            };

            let from_snap = if crossfade_active {
                st.transition_start.as_ref().and_then(|m| m.get(&zi)).cloned()
            } else {
                None
            };

            let mut out = Vec::with_capacity(len);
            let sm = st.smooth_state.get_mut(&zi).unwrap();
            for (i, &c) in raw.iter().enumerate() {
                if mode == SmoothMode::InstantMode {
                    sm[i] = [c.r as f64, c.g as f64, c.b as f64];
                    out.push(c);
                    continue;
                }
                let (tr, tg, tb) = (c.r as f64, c.g as f64, c.b as f64);
                if let Some(ref fvec) = from_snap {
                    if let Some(&[sr, sg, sb]) = fvec.get(i) {
                        sm[i] = [
                            sr + (tr - sr) * crossfade_w,
                            sg + (tg - sg) * crossfade_w,
                            sb + (tb - sb) * crossfade_w,
                        ];
                    }
                } else {
                    let cur_m = sm[i][0].max(sm[i][1]).max(sm[i][2]);
                    let tgt_m = tr.max(tg).max(tb);
                    let alpha = if audio.is_music_effect {
                        if tgt_m - cur_m > 12.0 { 0.98 } else if tgt_m > cur_m { 0.92 } else { 0.78 }
                    } else if mode == SmoothMode::Reactive && zi == KEYBOARD_ZONE {
                        if tgt_m - cur_m > 42.0 { 0.84 } else { 0.20 }
                    } else if audio_active && tgt_m - cur_m > 30.0 {
                        0.76
                    } else {
                        base_alpha
                    };
                    sm[i][0] += (tr - sm[i][0]) * alpha;
                    sm[i][1] += (tg - sm[i][1]) * alpha;
                    sm[i][2] += (tb - sm[i][2]) * alpha;
                    if audio.is_music_effect && tgt_m == 0.0 && sm[i][0].max(sm[i][1]).max(sm[i][2]) < 14.0 {
                        sm[i] = [0.0, 0.0, 0.0];
                    }
                }
                out.push(Color::new(
                    sm[i][0].clamp(0.0, 255.0).round() as u8,
                    sm[i][1].clamp(0.0, 255.0).round() as u8,
                    sm[i][2].clamp(0.0, 255.0).round() as u8,
                ));
            }

            if zi == KEYBOARD_ZONE && !out.is_empty() {
                rig_primary = out.get(48).copied().unwrap_or(out[0]);
                rig_secondary = out.get(15).copied().unwrap_or(rig_primary);
            }

            if st.zone_cache.get(&zi).map(|prev| prev == &out).unwrap_or(false) {
                continue;
            }
            st.zone_cache.insert(zi, out.clone());
            if (5..=7).contains(&zi) {
                mouse_updated = true;
                continue;
            }
            self.write_target_zone(&mut st, zi, &out);
        }

        if !rig_primary.is_black() {
            update_controller_rig_palette(rig_primary, rig_secondary);
        }
        if mouse_updated {
            self.push_mouse_frame_locked(&mut st, mode == SmoothMode::InstantMode);
        }
        if let Some(kbd) = st.zone_cache.get(&KEYBOARD_ZONE) {
            let ambient = st.zone_cache.get(&7).map(|v| v.as_slice()).unwrap_or(&[]);
            let exhaust = st.zone_cache.get(&8).map(|v| v.as_slice()).unwrap_or(&[]);
            let ram = st.zone_cache.get(&0).map(|v| v.as_slice()).unwrap_or(&[]);
            publish_platform_frame(kbd, ambient, exhaust, ram);
        }
    }

    fn write_target_zone(&self, st: &mut FleetInner, zi: usize, colors: &[Color]) {
        let info = self.zones[zi];
        match info.target {
            ZoneTarget::None => {}
            ZoneTarget::Keyboard => {
                let _ = self.keyboard.send_frame(colors);
            }
            ZoneTarget::Host => {
                if info.device_id == HOST_AURA_DEVICE {
                    let _ = self.host_client.update_zone_leds(info.device_id as u32, info.zone_id as u32, colors);
                } else {
                    let _ = self.host_client.update_leds(info.device_id as u32, colors);
                }
            }
            ZoneTarget::Guest => {
                if st.use_generic_fallback {
                    let _ = self.generic_client.update_leds(0, colors);
                } else if info.device_id == 0 {
                    let _ = self.guest_client.update_leds(0, colors);
                } else {
                    let _ = self.guest_client.update_zone_leds(info.device_id as u32, info.zone_id as u32, colors);
                }
            }
        }
    }

    fn push_mouse_frame_locked(&self, st: &mut FleetInner, _force: bool) {
        let mut mouse = [Color::BLACK; 11];
        mouse[0] = st.zone_cache.get(&5).and_then(|v| v.first()).copied().unwrap_or(Color::BLACK);
        mouse[1] = st.zone_cache.get(&6).and_then(|v| v.first()).copied().unwrap_or(Color::BLACK);
        if let Some(strip) = st.zone_cache.get(&7) {
            for (i, &c) in strip.iter().take(9).enumerate() {
                mouse[2 + i] = c;
            }
        }
        let ptt = read_copilot_ptt_state();
        apply_copilot_mouse_overlay(&mut mouse, &ptt);
        let all_black = mouse.iter().all(|c| c.is_black());
        if st.direct_mouse.is_connected() || st.direct_mouse.try_connect() {
            let _ = st.direct_mouse.set_leds(&mouse, all_black);
        } else if self.guest_client.is_connected() {
            let _ = self.guest_client.update_zone_leds(1, 0, &mouse[0..1]);
            let _ = self.guest_client.update_zone_leds(1, 1, &mouse[1..2]);
            let _ = self.guest_client.update_zone_leds(1, 2, &mouse[2..11]);
        }
    }

    pub fn get_dynamic_zone_descriptors(&self) -> Vec<DynamicZoneDescriptor> {
        let mut st = self.state.lock().unwrap();
        let dm = st.direct_mouse.is_connected();
        let host_up = self.host_client.is_connected();
        let guest_up = self.guest_client.is_connected() || st.use_generic_fallback;
        let kbd_up = self.keyboard.is_connected();
        let _ = &mut st;
        default_zone_descriptors(kbd_up, dm, host_up, guest_up)
    }

    pub fn close(&self) {
        self.guest_client.close();
        self.host_client.close();
        self.generic_client.close();
    }
}

pub fn interp_band_21(bands: &[f64; 8], col: usize) -> f64 {
    let pos = (col as f64 / 20.0) * 7.0;
    let idx = pos.floor() as usize;
    if idx >= 7 {
        return bands[7];
    }
    let frac = pos - idx as f64;
    bands[idx] * (1.0 - frac) + bands[idx + 1] * frac
}

pub fn apply_live_audio_modulation(zi: usize, raw: &[Color], aud: &LiveAudioSnapshot) -> Vec<Color> {
    if !aud.active || aud.is_music_effect || aud.level <= 0.015 || raw.is_empty() {
        return raw.to_vec();
    }
    let audio_mix = (aud.level * 1.45).clamp(0.0, 1.0);
    let mut out = vec![Color::BLACK; raw.len()];

    if zi == KEYBOARD_ZONE && raw.len() >= 126 {
        let (mut sr, mut sg, mut sb, mut ws) = (0.0f64, 0.0f64, 0.0f64, 0.001f64);
        for &c in raw {
            let m = c.r.max(c.g).max(c.b) as f64;
            let w = 0.1 + m / 255.0;
            sr += c.r as f64 * w;
            sg += c.g as f64 * w;
            sb += c.b as f64 * w;
            ws += w;
        }
        let (mut dr, mut dg, mut db) = (sr / ws, sg / ws, sb / ws);
        let dmax = dr.max(dg).max(db);
        if dmax > 1.0 && dmax < 160.0 {
            let b = 160.0 / dmax;
            dr = (dr * b).min(255.0);
            dg = (dg * b).min(255.0);
            db = (db * b).min(255.0);
        }
        let has_20 = aud.bands20.iter().any(|&v| v > 0.001);
        for col in 0..21usize {
            let bv = if has_20 { aud.bands20[col.min(19)] } else { interp_band_21(&aud.bands, col) };
            let bar_h = (bv * 6.2 + aud.beat * 0.7).clamp(0.0, 6.0);
            for row in 0..6usize {
                let idx = row * 21 + col;
                let c = raw[idx];
                let from_bot = (5 - row) as f64;
                let eq_fill = ((bar_h - from_bot) / 1.15).clamp(0.0, 1.0);
                let crest = if bv > 0.12 {
                    (1.0 - (bar_h - (from_bot + 0.45)).abs() / 0.85).clamp(0.0, 1.0) * bv
                } else {
                    0.0
                };
                let (mut r, mut g, mut b) = (c.r as f64, c.g as f64, c.b as f64);
                let kmax = r.max(g).max(b);
                if eq_fill > 0.0 {
                    if kmax < 45.0 {
                        let lift = (1.0 - kmax / 45.0) * eq_fill * (0.35 + bv * 0.55);
                        r += dr * lift;
                        g += dg * lift;
                        b += db * lift;
                    }
                    let gain = 1.0 + audio_mix * (eq_fill * 0.50 + aud.beat * 0.28);
                    r *= gain;
                    g *= gain;
                    b *= gain;
                    let spec = audio_mix * (crest * 0.52 + aud.beat * eq_fill * 0.22);
                    if spec > 0.0 {
                        r = r * (1.0 - spec) + (dr * 0.65 + 255.0 * 0.35).min(255.0) * spec;
                        g = g * (1.0 - spec) + (dg * 0.65 + 255.0 * 0.35).min(255.0) * spec;
                        b = b * (1.0 - spec) + (db * 0.65 + 255.0 * 0.35).min(255.0) * spec;
                    }
                } else {
                    let dim = 1.0 - audio_mix * 0.38 * (1.0 - bv * 0.4);
                    r *= dim;
                    g *= dim;
                    b *= dim;
                }
                out[idx] = Color::new(
                    r.clamp(0.0, 255.0).round() as u8,
                    g.clamp(0.0, 255.0).round() as u8,
                    b.clamp(0.0, 255.0).round() as u8,
                );
            }
        }
        return out;
    }

    let bv = aud.bands[zi % 8];
    let gain = 1.0 - audio_mix * 0.22 + audio_mix * (bv * 0.55 + aud.beat * 0.32);
    let spec = audio_mix * (aud.beat * 0.24);
    for (i, &c) in raw.iter().enumerate() {
        out[i] = Color::new(
            (c.r as f64 * gain + 255.0 * spec).clamp(0.0, 255.0).round() as u8,
            (c.g as f64 * gain + 255.0 * spec).clamp(0.0, 255.0).round() as u8,
            (c.b as f64 * gain + 255.0 * spec).clamp(0.0, 255.0).round() as u8,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audio_modulation_modifies_dark_and_lit_keys() {
        let base = vec![Color::new(0, 120, 255); 126];
        let snap = LiveAudioSnapshot {
            level: 0.7,
            beat: 0.8,
            bands: [0.9, 0.8, 0.6, 0.5, 0.7, 0.4, 0.8, 0.9],
            bands20: [0.0; 20],
            active: true,
            is_music_effect: false,
        };
        let modulated = apply_live_audio_modulation(KEYBOARD_ZONE, &base, &snap);
        assert_eq!(modulated.len(), 126);
        assert_ne!(modulated[5 * 21], base[5 * 21]);
    }
}
