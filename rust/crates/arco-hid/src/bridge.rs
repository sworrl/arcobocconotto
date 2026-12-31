use anyhow::{anyhow, Result};
use arco_core::Color;
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::controller::{apply_controller_overlay_to_zone, get_controller_exhaust_override};
use crate::copilot::{apply_copilot_keyboard_overlay, read_copilot_ptt_state};
use crate::exhaust::{
    apply_keyboard_brightness, ensure_exhaust_started, get_exhaust_status,
    get_live_keyboard_ceiling_scale, get_smoothed_keyboard_brightness,
};
use crate::ite::{KeyboardBackendKind, KeyboardHidDevice, LightBar8911Device, RedragonDevice, NUM_LEDS};
use crate::thermal::{disable_clevo_ec_keyboard_sleep_timer, read_latch_keys};

pub const DEFAULT_BRIDGE_PORT: u16 = 7744;
pub const LED_PAYLOAD_LEN: usize = NUM_LEDS * 3; // 378 bytes

pub const CAPS_LEFT_IDX: usize = 3 * 21;       // 63 -> 0x60
pub const CAPS_RIGHT_IDX: usize = 3 * 21 + 1;  // 64 -> 0x61
pub const NUM_LOCK_IDX: usize = 1 * 21 + 16;   // 37 -> 0x30
pub const SCROLL_LOCK_IDX: usize = 13;         // 13 -> 0x0D

pub trait KeyboardSender: Send + Sync {
    fn send_frame(&self, colors: &[Color]) -> Result<()>;
    fn is_connected(&self) -> bool;
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BridgeHealth {
    pub keyboard_hid_ready: bool,
    pub redragon_hid_ready: bool,
    pub lightbar_hid_ready: bool,
    pub writer_alive: bool,
    pub last_write_age_ms: u64,
    pub frames_received: u64,
    pub frames_written: u64,
    pub redragon_frames_written: u64,
    pub last_error: String,
}

static BRIDGE_HEALTH: LazyLock<Mutex<BridgeHealth>> =
    LazyLock::new(|| Mutex::new(BridgeHealth::default()));
static START_MONOTONIC: LazyLock<Instant> = LazyLock::new(Instant::now);
static WRITER_HEARTBEAT_MS: AtomicU64 = AtomicU64::new(0);

fn monotonic_ms() -> u64 {
    (START_MONOTONIC.elapsed().as_millis() as u64).max(1)
}

pub fn get_bridge_health() -> BridgeHealth {
    let mut h = BRIDGE_HEALTH.lock().unwrap().clone();
    let hb = WRITER_HEARTBEAT_MS.load(Ordering::Relaxed);
    if hb == 0 {
        h.writer_alive = false;
        h.last_write_age_ms = 0;
    } else {
        let age = monotonic_ms().saturating_sub(hb);
        h.writer_alive = age < 5000;
        h.last_write_age_ms = age;
    }
    h
}

struct LightBarBlenderState {
    applied_effect: u8,
    applied_speed: u8,
    applied_bright: u8,
    applied_color_id: u8,
    sync_locked_id: u8,
    sync_has_smooth: bool,
    sync_r: f64,
    sync_g: f64,
    sync_b: f64,
    last_sync_switch: Instant,
    last_bright_step: Instant,
    last_color_step: Instant,
    last_heal_sync: Instant,
    last_tick: Instant,
}

impl Default for LightBarBlenderState {
    fn default() -> Self {
        let old = Instant::now() - Duration::from_secs(10);
        Self {
            applied_effect: 0,
            applied_speed: 0,
            applied_bright: 0,
            applied_color_id: 0,
            sync_locked_id: 0,
            sync_has_smooth: false,
            sync_r: 0.0,
            sync_g: 0.0,
            sync_b: 0.0,
            last_sync_switch: old,
            last_bright_step: old,
            last_color_step: old,
            last_heal_sync: old,
            last_tick: Instant::now(),
        }
    }
}

fn next_lightbar_ring_color(cur: u8, target: u8) -> u8 {
    if !(1..=7).contains(&cur) || cur == target {
        return target;
    }
    let fwd = (target as i32 - cur as i32 + 7) % 7;
    if fwd == 0 {
        target
    } else if fwd <= 3 {
        ((cur as i32 % 7) + 1) as u8
    } else {
        (((cur as i32 + 5) % 7) + 1) as u8
    }
}

fn step_lightbar_brightness(cur: u8, target: u8) -> u8 {
    if cur == 0 {
        return if target <= 1 { 1 } else { 2 };
    }
    if cur < target {
        cur + 1
    } else if cur > target {
        cur - 1
    } else {
        target
    }
}

/// Complete physical hardware keyboard + rear exhaust sink.
/// Applies brightness scaling, 8BitDo controller kinetic overlays, physical Copilot PTT halo,
/// Caps/Num/Scroll latch key indicators, and Clevo LightBar_X58 rear exhaust state with deduplicated pacing.
pub struct HardwareKeyboardSink {
    kbd: Mutex<Option<KeyboardHidDevice>>,
    lb: Mutex<Option<LightBar8911Device>>,
    lb_blender: Mutex<LightBarBlenderState>,
    last_base: Mutex<Vec<Color>>,
    last_latch: Mutex<(bool, bool, bool)>,
    last_refresh_at: Mutex<Instant>,
    redragon_slot: Arc<(Mutex<Option<Vec<Color>>>, Condvar)>,
    redragon_stop: Arc<std::sync::atomic::AtomicBool>,
    redragon_connected: Arc<std::sync::atomic::AtomicBool>,
    primary_is_redragon: Arc<std::sync::atomic::AtomicBool>,
}

impl Drop for HardwareKeyboardSink {
    fn drop(&mut self) {
        self.redragon_stop.store(true, std::sync::atomic::Ordering::Relaxed);
        self.redragon_slot.1.notify_all();
    }
}

impl HardwareKeyboardSink {
    pub fn discover() -> Self {
        ensure_exhaust_started(true);
        let kbd = KeyboardHidDevice::discover();
        let lb = LightBar8911Device::discover();
        let is_redragon = kbd.as_ref().is_some_and(|d| d.kind() == KeyboardBackendKind::RedragonK762);
        let redragon_slot: Arc<(Mutex<Option<Vec<Color>>>, Condvar)> =
            Arc::new((Mutex::new(None), Condvar::new()));
        let redragon_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let redragon_connected = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let primary_is_redragon = Arc::new(std::sync::atomic::AtomicBool::new(is_redragon));

        {
            let mut h = BRIDGE_HEALTH.lock().unwrap();
            h.keyboard_hid_ready = kbd.is_some();
            h.lightbar_hid_ready = lb.is_some();
        }

        // Dedicated non-blocking Redragon K762 PRO companion writer thread (~70 FPS independent of Clevo ITE)
        {
            let slot = Arc::clone(&redragon_slot);
            let stop = Arc::clone(&redragon_stop);
            let connected = Arc::clone(&redragon_connected);
            let primary_rd = Arc::clone(&primary_is_redragon);
            let _ = std::thread::Builder::new()
                .name("arco-redragon-writer".to_string())
                .spawn(move || {
                    let mut rd = if primary_rd.load(std::sync::atomic::Ordering::Relaxed) {
                        None
                    } else {
                        RedragonDevice::discover()
                    };
                    let mut last_probe = Instant::now();
                    connected.store(rd.is_some(), Ordering::Relaxed);
                    BRIDGE_HEALTH.lock().unwrap().redragon_hid_ready = rd.is_some();
                    while !stop.load(Ordering::Relaxed) {
                        let step_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            if primary_rd.load(Ordering::Relaxed) {
                                if rd.is_some() {
                                    rd = None;
                                    connected.store(false, Ordering::Relaxed);
                                    BRIDGE_HEALTH.lock().unwrap().redragon_hid_ready = false;
                                }
                                std::thread::sleep(Duration::from_secs(5));
                                return;
                            }
                            if rd.is_none() && last_probe.elapsed() >= Duration::from_secs(30) {
                                last_probe = Instant::now();
                                rd = RedragonDevice::discover();
                                connected.store(rd.is_some(), Ordering::Relaxed);
                                BRIDGE_HEALTH.lock().unwrap().redragon_hid_ready = rd.is_some();
                            }
                            if let Some(dev) = rd.as_ref() {
                                let wait = dev.next_write_wait();
                                if !wait.is_zero() {
                                    std::thread::sleep(wait);
                                }
                            }
                            let wait_timeout = if rd.is_some() {
                                Duration::from_millis(250)
                            } else {
                                Duration::from_secs(5)
                            };
                            let frame = {
                                let (lock, cvar) = &*slot;
                                let mut g = lock.lock().unwrap();
                                if g.is_none() {
                                    let (ng, _) = cvar.wait_timeout(g, wait_timeout).unwrap();
                                    g = ng;
                                }
                                g.take()
                            };
                            if let Some(raw_f) = frame {
                                if let Some(dev) = rd.as_mut() {
                                    let (processed, _, _, _) = build_keyboard_frame(&raw_f);
                                    match dev.send_frame(&processed, false) {
                                        Ok(wrote) => {
                                            connected.store(true, Ordering::Relaxed);
                                            let mut h = BRIDGE_HEALTH.lock().unwrap();
                                            h.redragon_hid_ready = true;
                                            if wrote {
                                                h.redragon_frames_written = h.redragon_frames_written.saturating_add(1);
                                            }
                                        }
                                        Err(_) => {
                                            rd = None;
                                            connected.store(false, Ordering::Relaxed);
                                            BRIDGE_HEALTH.lock().unwrap().redragon_hid_ready = false;
                                        }
                                    }
                                }
                            }
                        }));
                        if let Err(payload) = step_res {
                            let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                                (*s).to_string()
                            } else if let Some(s) = payload.downcast_ref::<String>() {
                                s.clone()
                            } else {
                                "unknown panic".to_string()
                            };
                            BRIDGE_HEALTH.lock().unwrap().last_error = format!("redragon writer panic: {msg}");
                            std::thread::sleep(Duration::from_millis(250));
                        }
                    }
                });
        }

        Self {
            kbd: Mutex::new(kbd),
            lb: Mutex::new(lb),
            lb_blender: Mutex::new(LightBarBlenderState::default()),
            last_base: Mutex::new(vec![Color::BLACK; NUM_LEDS]),
            last_latch: Mutex::new((false, false, false)),
            last_refresh_at: Mutex::new(Instant::now() - Duration::from_secs(10)),
            redragon_slot,
            redragon_stop,
            redragon_connected,
            primary_is_redragon,
        }
    }

    pub fn try_reconnect(&self) {
        let mut kg = self.kbd.lock().unwrap();
        if kg.is_none() {
            *kg = KeyboardHidDevice::discover();
        }
        let kbd_ready = kg.is_some();
        let is_redragon = kg.as_ref().is_some_and(|d| d.kind() == KeyboardBackendKind::RedragonK762);
        drop(kg);
        self.primary_is_redragon.store(is_redragon, std::sync::atomic::Ordering::Relaxed);
        let mut lg = self.lb.lock().unwrap();
        if lg.is_none() {
            if let Some(new_lb) = LightBar8911Device::discover() {
                *lg = Some(new_lb);
                let mut bs = self.lb_blender.lock().unwrap();
                *bs = LightBarBlenderState::default();
            }
        }
        let lb_ready = lg.is_some();
        drop(lg);
        let mut h = BRIDGE_HEALTH.lock().unwrap();
        h.keyboard_hid_ready = kbd_ready;
        h.lightbar_hid_ready = lb_ready;
    }

    pub fn is_keyboard_ready(&self) -> bool {
        self.kbd.lock().unwrap().is_some()
    }

    fn apply_frame_pipeline(&self, raw: &[Color]) -> (Vec<Color>, bool, bool) {
        let (frame, is_blackout, bright_animating, latches) = build_keyboard_frame(raw);
        *self.last_latch.lock().unwrap() = latches;
        (frame, is_blackout, bright_animating)
    }

    fn sync_exhaust(&self, is_blackout: bool, raw_kbd: &[Color]) {
        let mut lg = self.lb.lock().unwrap();
        let Some(lb) = lg.as_ref() else { return };
        let mut bs = self.lb_blender.lock().unwrap();

        let now = Instant::now();
        if now.duration_since(bs.last_tick) > Duration::from_secs(6) {
            bs.applied_effect = 0;
            bs.applied_speed = 0;
            bs.applied_bright = 0;
            bs.applied_color_id = 0;
        }
        bs.last_tick = now;

        let st = get_exhaust_status();
        let (mut t_eff, mut t_col, t_bright, mut t_spd) = if is_blackout && st.config.respect_blackout {
            (5u8, bs.applied_color_id.max(5), 1u8, 2u8)
        } else if let Some((col, _w)) = get_controller_exhaust_override().filter(|&(_, w)| w >= 0.35 && st.config.mode != "off") {
            let cid = crate::exhaust::nearest_lightbar_hw_id(col, bs.applied_color_id.max(5));
            (5, cid, 5, 4)
        } else if st.config.mode == "sync_keyboard" && !raw_kbd.is_empty() {
            let (mut sr, mut sg, mut sb, mut tw, mut maxv) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0u8);
            for (i, c) in raw_kbd.iter().take(NUM_LEDS).enumerate() {
                maxv = maxv.max(c.r).max(c.g).max(c.b);
                let row = i / 21;
                let lum = c.r.max(c.g).max(c.b) as f64 / 255.0;
                let w = if row <= 1 { 2.5 } else { 1.0 } * (0.2 + lum * 0.8);
                sr += c.r as f64 * w;
                sg += c.g as f64 * w;
                sb += c.b as f64 * w;
                tw += w;
            }
            if maxv == 0 || tw <= 0.0 {
                bs.sync_has_smooth = false;
                bs.sync_locked_id = 0;
                (5, 5, 1, 2)
            } else {
                let (rr, gg, bb) = (sr / tw, sg / tw, sb / tw);
                if !bs.sync_has_smooth {
                    bs.sync_r = rr;
                    bs.sync_g = gg;
                    bs.sync_b = bb;
                    bs.sync_has_smooth = true;
                } else {
                    bs.sync_r += (rr - bs.sync_r) * 0.06;
                    bs.sync_g += (gg - bs.sync_g) * 0.06;
                    bs.sync_b += (bb - bs.sync_b) * 0.06;
                }
                let avg = Color::new(
                    bs.sync_r.clamp(0.0, 255.0).round() as u8,
                    bs.sync_g.clamp(0.0, 255.0).round() as u8,
                    bs.sync_b.clamp(0.0, 255.0).round() as u8,
                );
                let cand = crate::exhaust::nearest_lightbar_hw_id(avg, bs.sync_locked_id);
                if bs.sync_locked_id == 0 || (cand != bs.sync_locked_id && bs.last_sync_switch.elapsed() >= Duration::from_secs(2)) {
                    bs.sync_locked_id = cand;
                    bs.last_sync_switch = now;
                }
                (5, bs.sync_locked_id.clamp(1, 7), 4, 2)
            }
        } else {
            let spd = if st.config.mode == "exhaust_afterburner" && st.cpu_load_pct >= 60.0 {
                4
            } else {
                st.config.speed.clamp(1, 4) as u8
            };
            (st.active_effect, st.active_color_id, st.active_brightness, spd)
        };

        t_spd = t_spd.clamp(1, 4);
        t_col = t_col.clamp(1, 7);
        t_eff = t_eff.clamp(5, 9);

        let reset_applied = |bs: &mut LightBarBlenderState| {
            bs.applied_effect = 0;
            bs.applied_bright = 0;
            bs.applied_color_id = 0;
            bs.applied_speed = 0;
        };

        if t_bright <= 1 {
            if bs.applied_bright != 1 {
                if bs.applied_bright == 0 {
                    if lb.send_subcmd(0x02, 1).is_err() {
                        *lg = None;
                        reset_applied(&mut bs);
                        return;
                    }
                    bs.applied_bright = 1;
                    bs.applied_effect = 0;
                    bs.applied_color_id = 0;
                } else if bs.last_bright_step.elapsed() >= Duration::from_millis(80) {
                    let nb = step_lightbar_brightness(bs.applied_bright, 1);
                    if lb.send_subcmd(0x02, nb).is_err() {
                        *lg = None;
                        reset_applied(&mut bs);
                        return;
                    }
                    bs.applied_bright = nb;
                    bs.last_bright_step = now;
                    if nb == 1 {
                        bs.applied_effect = 0;
                    }
                }
            }
            return;
        }

        let waking = bs.applied_bright <= 1 || bs.applied_effect != t_eff;
        let was_off = bs.applied_bright == 1;

        if bs.applied_speed != t_spd || waking {
            if lb.send_subcmd(0x01, t_spd).is_err() {
                *lg = None;
                reset_applied(&mut bs);
                return;
            }
            bs.applied_speed = t_spd;
        }
        if waking {
            if lb.send_subcmd(t_eff, 0).is_err() {
                *lg = None;
                reset_applied(&mut bs);
                return;
            }
            bs.applied_effect = t_eff;
        }
        if t_eff != 6 && t_eff != 7 {
            if waking || bs.applied_color_id == 0 {
                if lb.send_subcmd(0x03, t_col).is_err() {
                    *lg = None;
                    reset_applied(&mut bs);
                    return;
                }
                bs.applied_color_id = t_col;
                bs.last_color_step = now;
            } else if bs.applied_color_id != t_col && bs.last_color_step.elapsed() >= Duration::from_millis(130) {
                let nc = next_lightbar_ring_color(bs.applied_color_id, t_col);
                if lb.send_subcmd(0x03, nc).is_err() {
                    *lg = None;
                    reset_applied(&mut bs);
                    return;
                }
                bs.applied_color_id = nc;
                bs.last_color_step = now;
            }
        }
        if waking {
            let start_b = if was_off { step_lightbar_brightness(0, t_bright) } else { t_bright };
            if lb.send_subcmd(0x02, start_b).is_err() {
                *lg = None;
                reset_applied(&mut bs);
                return;
            }
            bs.applied_bright = start_b;
            bs.last_bright_step = now;
            bs.last_heal_sync = now;
        } else if bs.applied_bright != t_bright && bs.last_bright_step.elapsed() >= Duration::from_millis(80) {
            let nb = step_lightbar_brightness(bs.applied_bright, t_bright);
            if lb.send_subcmd(0x02, nb).is_err() {
                *lg = None;
                reset_applied(&mut bs);
                return;
            }
            bs.applied_bright = nb;
            bs.last_bright_step = now;
            bs.last_heal_sync = now;
        } else if bs.applied_bright == t_bright
            && bs.applied_effect == t_eff
            && (t_eff == 6 || t_eff == 7 || bs.applied_color_id == t_col)
            && bs.last_heal_sync.elapsed() >= Duration::from_secs(30)
        {
            if lb.set_state(bs.applied_effect, if t_eff == 6 || t_eff == 7 { 0 } else { bs.applied_color_id }, bs.applied_bright, bs.applied_speed).is_err() {
                *lg = None;
                reset_applied(&mut bs);
                return;
            }
            bs.last_heal_sync = now;
        }
    }

    pub fn publish_redragon_raw(&self, raw: &[Color]) {
        if raw.is_empty() || !self.redragon_connected.load(Ordering::Relaxed) {
            return;
        }
        let (lock, cvar) = &*self.redragon_slot;
        *lock.lock().unwrap() = Some(raw.to_vec());
        cvar.notify_one();
    }

    fn push_frame_internal(&self, raw: &[Color], force: bool) -> Result<()> {
        if raw.is_empty() {
            return Ok(());
        }
        {
            let mut base = self.last_base.lock().unwrap();
            let n = raw.len().min(NUM_LEDS);
            base[..n].copy_from_slice(&raw[..n]);
        }
        let (frame, is_blackout, bright_changing) = self.apply_frame_pipeline(raw);
        let mut kg = self.kbd.lock().unwrap();
        let mut wrote_kbd = false;
        if let Some(dev) = kg.as_mut() {
            disable_clevo_ec_keyboard_sleep_timer(false);
            if let Err(e) = dev.set_all_leds(&frame, force, bright_changing) {
                *kg = None;
                {
                    let mut h = BRIDGE_HEALTH.lock().unwrap();
                    h.keyboard_hid_ready = false;
                    h.last_error = format!("kbd HID write error: {e}");
                }
                return Err(e);
            }
            wrote_kbd = true;
        }
        drop(kg);
        {
            let mut h = BRIDGE_HEALTH.lock().unwrap();
            h.keyboard_hid_ready = wrote_kbd;
            if wrote_kbd {
                h.frames_written = h.frames_written.saturating_add(1);
                h.last_error.clear();
            }
        }
        *self.last_refresh_at.lock().unwrap() = Instant::now();
        self.sync_exhaust(is_blackout, raw);
        let lb_ready = self.lb.lock().unwrap().is_some();
        BRIDGE_HEALTH.lock().unwrap().lightbar_hid_ready = lb_ready;
        Ok(())
    }

    pub fn push_raw_frame(&self, raw: &[Color]) -> Result<()> {
        self.push_frame_internal(raw, false)
    }

    pub fn refresh_idle_and_latches(&self) {
        let cur_latch = read_latch_keys();
        let prev_latch = *self.last_latch.lock().unwrap();
        let ptt = read_copilot_ptt_state();
        let (_, bright_animating) = get_smoothed_keyboard_brightness();
        let elapsed = self.last_refresh_at.lock().unwrap().elapsed();

        let base = self.last_base.lock().unwrap().clone();
        let is_blackout = base.iter().all(|c| c.is_black());

        let need_refresh = elapsed >= Duration::from_secs(45);
        if cur_latch != prev_latch || bright_animating || ptt.held || ptt.short_press_active || ptt.launch_active || need_refresh {
            let _ = self.push_frame_internal(&base, need_refresh);
        } else {
            self.sync_exhaust(is_blackout, &base);
        }
    }
}

impl KeyboardSender for HardwareKeyboardSink {
    fn send_frame(&self, colors: &[Color]) -> Result<()> {
        self.publish_redragon_raw(colors);
        self.push_raw_frame(colors)
    }

    fn is_connected(&self) -> bool {
        self.is_keyboard_ready()
    }
}

fn build_keyboard_frame(raw: &[Color]) -> (Vec<Color>, bool, bool, (bool, bool, bool)) {
    let is_blackout = raw.iter().all(|c| c.is_black());
    let with_ctl = apply_controller_overlay_to_zone(16, raw);
    let (bright_cfg, bright_animating) = get_smoothed_keyboard_brightness();
    let mut frame = vec![Color::BLACK; NUM_LEDS];
    for i in 0..NUM_LEDS {
        let c = with_ctl.get(i).copied().unwrap_or(Color::BLACK);
        frame[i] = apply_keyboard_brightness(c, &bright_cfg);
    }
    let ptt = read_copilot_ptt_state();
    apply_copilot_keyboard_overlay(&mut frame, &ptt);

    let latches = read_latch_keys();
    let (caps, num, scroll) = latches;
    let scale = get_live_keyboard_ceiling_scale();
    let on_col = Color::new(0, 255, 110).scale(scale);
    let caps_off = Color::from_hsv_unit(0.06, 0.88, 0.75 * scale);
    frame[CAPS_LEFT_IDX] = if caps { on_col } else { caps_off };
    frame[CAPS_RIGHT_IDX] = if caps { on_col } else { caps_off };
    frame[NUM_LOCK_IDX] = if num { on_col } else { caps_off };
    if scroll {
        frame[SCROLL_LOCK_IDX] = on_col;
    }
    (frame, is_blackout, bright_animating, latches)
}

/// Non-blocking latest-frame TCP bridge server on port `7744` matching `redragon-bridge`.
pub struct BridgeServer {
    sink: Arc<HardwareKeyboardSink>,
    stop: Arc<std::sync::atomic::AtomicBool>,
}

impl BridgeServer {
    pub fn start(tcp_addr: &str) -> Result<Self> {
        let listener = TcpListener::bind(tcp_addr)?;
        let _ = listener.set_nonblocking(true);
        let sink = Arc::new(HardwareKeyboardSink::discover());
        let latest: Arc<(Mutex<Option<Vec<Color>>>, Condvar)> = Arc::new((Mutex::new(None), Condvar::new()));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));

        // Hardware writer + immediate Condvar wakeup / 25ms idle tick
        {
            let sink_w = Arc::clone(&sink);
            let latest_w = Arc::clone(&latest);
            let stop_w = Arc::clone(&stop);
            let _ = std::thread::Builder::new()
                .name("arco-bridge-writer".to_string())
                .spawn(move || {
                let mut need_fast_reconnect = false;
                let mut last_fast_reconnect = Instant::now() - Duration::from_secs(5);
                let mut last_reconnect = Instant::now();
                while !stop_w.load(Ordering::Relaxed) {
                    WRITER_HEARTBEAT_MS.store(monotonic_ms(), Ordering::Relaxed);
                    let step_res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        if need_fast_reconnect && last_fast_reconnect.elapsed() >= Duration::from_secs(1) {
                            last_fast_reconnect = Instant::now();
                            last_reconnect = Instant::now();
                            need_fast_reconnect = false;
                            sink_w.try_reconnect();
                        }
                        let frame = {
                            let (lock, cvar) = &*latest_w;
                            let mut g = lock.lock().unwrap();
                            if g.is_none() {
                                let (ng, _) = cvar.wait_timeout(g, Duration::from_millis(250)).unwrap();
                                g = ng;
                            }
                            g.take()
                        };
                        if let Some(f) = frame {
                            if sink_w.push_raw_frame(&f).is_err() {
                                need_fast_reconnect = true;
                            }
                        } else {
                            sink_w.refresh_idle_and_latches();
                        }
                        if last_reconnect.elapsed() >= Duration::from_secs(20) {
                            last_reconnect = Instant::now();
                            sink_w.try_reconnect();
                        }
                    }));
                    if let Err(payload) = step_res {
                        let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                            (*s).to_string()
                        } else if let Some(s) = payload.downcast_ref::<String>() {
                            s.clone()
                        } else {
                            "unknown panic".to_string()
                        };
                        BRIDGE_HEALTH.lock().unwrap().last_error = format!("bridge writer panic: {msg}");
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    WRITER_HEARTBEAT_MS.store(monotonic_ms(), Ordering::Relaxed);
                }
            });
        }

        // TCP accept loop
        {
            let latest_a = Arc::clone(&latest);
            let sink_a = Arc::clone(&sink);
            let stop_a = Arc::clone(&stop);
            std::thread::spawn(move || {
                while !stop_a.load(std::sync::atomic::Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let latest_c = Arc::clone(&latest_a);
                            let sink_c = Arc::clone(&sink_a);
                            let stop_c = Arc::clone(&stop_a);
                            std::thread::spawn(move || {
                                // Accepted socket on Windows inherits non-blocking from listener; restore blocking + timeout
                                // so `read_exact` does not busy-spin at 100% CPU or drop split TCP frames.
                                let _ = stream.set_nonblocking(false);
                                let _ = stream.set_nodelay(true);
                                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                                let mut stream = stream;
                                let mut buf = [0u8; LED_PAYLOAD_LEN];
                                while !stop_c.load(std::sync::atomic::Ordering::Relaxed) {
                                    match stream.read_exact(&mut buf) {
                                        Ok(()) => {
                                            let mut cols = Vec::with_capacity(NUM_LEDS);
                                            for chunk in buf.chunks_exact(3) {
                                                cols.push(Color::new(chunk[0], chunk[1], chunk[2]));
                                            }
                                            sink_c.publish_redragon_raw(&cols);
                                            {
                                                let (lock, cvar) = &*latest_c;
                                                *lock.lock().unwrap() = Some(cols);
                                                cvar.notify_one();
                                            }
                                            let mut h = BRIDGE_HEALTH.lock().unwrap();
                                            h.frames_received = h.frames_received.saturating_add(1);
                                        }
                                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock || e.kind() == std::io::ErrorKind::TimedOut => continue,
                                        Err(_) => break,
                                    }
                                }
                            });
                        }
                        Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(100));
                        }
                        Err(_) => break,
                    }
                }
            });
        }

        Ok(Self { sink, stop })
    }

    pub fn sink(&self) -> Arc<HardwareKeyboardSink> {
        Arc::clone(&self.sink)
    }

    pub fn close(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// TCP client connecting to a standalone Redragon/Clevo Keyboard Bridge on `127.0.0.1:7744`.
pub struct BridgeClient {
    addr: String,
    stream: Mutex<Option<TcpStream>>,
    last_attempt: Mutex<Option<Instant>>,
}

impl BridgeClient {
    pub fn new(addr: impl Into<String>) -> Self {
        Self {
            addr: addr.into(),
            stream: Mutex::new(None),
            last_attempt: Mutex::new(None),
        }
    }

    pub fn try_probe(&self) -> bool {
        let mut g = self.stream.lock().unwrap();
        if g.is_some() {
            return true;
        }
        {
            let mut last = self.last_attempt.lock().unwrap();
            if let Some(t) = *last {
                if t.elapsed() < Duration::from_secs(2) {
                    return false;
                }
            }
            *last = Some(Instant::now());
        }
        let Ok(sa) = self.addr.parse::<SocketAddr>() else { return false };
        let Ok(tcp) = TcpStream::connect_timeout(&sa, Duration::from_millis(250)) else { return false };
        let _ = tcp.set_nodelay(true);
        let _ = tcp.set_write_timeout(Some(Duration::from_millis(400)));
        *g = Some(tcp);
        true
    }
}

impl KeyboardSender for BridgeClient {
    fn send_frame(&self, colors: &[Color]) -> Result<()> {
        if !self.try_probe() {
            return Err(anyhow!("bridge {} not reachable", self.addr));
        }
        let mut payload = [0u8; LED_PAYLOAD_LEN];
        for (i, c) in colors.iter().take(NUM_LEDS).enumerate() {
            payload[i * 3] = c.r;
            payload[i * 3 + 1] = c.g;
            payload[i * 3 + 2] = c.b;
        }
        let mut g = self.stream.lock().unwrap();
        if let Some(s) = g.as_mut() {
            if let Err(e) = s.write_all(&payload) {
                *g = None;
                return Err(e.into());
            }
        }
        Ok(())
    }

    fn is_connected(&self) -> bool {
        self.stream.lock().unwrap().is_some()
    }
}
