use anyhow::{anyhow, Result};
use arco_core::Color;
use chrono::{Datelike, Local, Timelike};
use std::time::{Duration, Instant};

use crate::hid_io::os::{open_hid_feature_device, HidHandle};
use crate::hid_io::{enumerate_hid_paths_filtered, windows_hid_path_matches};
use crate::thermal::disable_clevo_ec_keyboard_sleep_timer;

pub const VENDOR_ID_ITE: u16 = 0x048D;
pub const PRODUCT_ID_ITE_8910: u16 = 0x8910;
pub const PRODUCT_ID_ITE_8911: u16 = 0x8911;

pub const ITE_REPORT_ID_8910: u8 = 0xCC;
pub const ITE_REPORT_ID_8911: u8 = 0xCD;
pub const ITE_CMD_ANIM: u8 = 0x00;
pub const ITE_CMD_SET_LED: u8 = 0x01;
pub const ITE_CMD_BRIGHTNESS: u8 = 0x09;
pub const ITE_CMD_CLEAR: u8 = 0x0C;
pub const ITE_BRIGHTNESS_MAX: u8 = 0x0A;
pub const ITE_CMD_LIGHTBAR: u8 = 0xE2;

pub const VENDOR_ID_REDRAGON: u16 = 0x258A;
pub const PRODUCT_ID_K762_USB: u16 = 0x019D;
pub const PRODUCT_ID_K762_24G: u16 = 0x0150;
pub const PRODUCT_ID_K762_BT: u16 = 0x0040;

pub const ITE_ROWS: usize = 6;
pub const ITE_COLS: usize = 20;
pub const MATRIX_COLS: usize = 21;
pub const NUM_LEDS: usize = 126;

const K762_AUTH_PASSWORD: [u8; 6] = [0x00, 0x00, 0x00, 0x00, 0x00, 0x7C];
const REDRAGON_MIN_INTERVAL: Duration = Duration::from_millis(14);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardBackendKind {
    Ite8910,
    RedragonK762,
}

pub struct RedragonDevice {
    handle: HidHandle,
    report_id: u8,
    authed: bool,
    last_write: Instant,
    last_clock_sync: Instant,
    last_clock_min: i64,
    last_sent: Vec<Color>,
    last_full_refresh: Instant,
}

impl RedragonDevice {
    pub fn discover() -> Option<Self> {
        let paths = enumerate_hid_paths_filtered(VENDOR_ID_REDRAGON, None);
        discover_redragon_k762(&paths)
    }

    fn authenticate(&mut self) -> Result<()> {
        let mut auth = [0u8; 520];
        auth[0] = self.report_id;
        auth[1] = 0x01; // CmdAuth
        auth[4] = 0x01;
        auth[6..8].copy_from_slice(&(K762_AUTH_PASSWORD.len() as u16).to_le_bytes());
        auth[8..14].copy_from_slice(&K762_AUTH_PASSWORD);
        self.handle.set_feature(&auth)?;
        std::thread::sleep(Duration::from_millis(20));
        self.authed = true;
        self.sync_clock(true);
        Ok(())
    }

    fn sync_clock(&mut self, force: bool) {
        let now = Local::now();
        let cur_min = (now.year() as i64) * 1_000_000
            + (now.month() as i64) * 10_000
            + (now.day() as i64) * 100
            + (now.hour() as i64) * 60
            + (now.minute() as i64);
        if !force && cur_min == self.last_clock_min {
            return;
        }
        let wd = now.weekday().number_from_monday() as u8; // Mon=1 .. Sun=7
        let yr = now.year() as u16;
        let mut data = [0u8; 14];
        data[0] = 100; // OLED brightness 100%
        data[3] = (yr & 0xFF) as u8;
        data[4] = ((yr >> 8) & 0xFF) as u8;
        data[5] = now.month() as u8;
        data[6] = now.day() as u8;
        data[7] = now.hour() as u8;
        data[8] = now.minute() as u8;
        data[9] = now.second() as u8;
        data[10] = wd;

        let mut pkt = [0u8; 520];
        pkt[0] = self.report_id;
        pkt[1] = 0x0B; // CmdSetScreenParam
        pkt[4] = 0x01;
        pkt[6..8].copy_from_slice(&(data.len() as u16).to_le_bytes());
        pkt[8..8 + data.len()].copy_from_slice(&data);
        if self.handle.set_feature(&pkt).is_ok() {
            self.last_clock_sync = Instant::now();
            self.last_clock_min = cur_min;
            if force {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }

    pub fn next_write_wait(&self) -> Duration {
        REDRAGON_MIN_INTERVAL.saturating_sub(self.last_write.elapsed())
    }

    pub fn send_frame(&mut self, colors: &[Color], force: bool) -> Result<bool> {
        let len = colors.len().min(NUM_LEDS);
        if !force
            && self.last_sent.len() == len
            && self.last_sent.as_slice() == &colors[..len]
            && self.last_full_refresh.elapsed() < Duration::from_secs(3)
        {
            return Ok(false);
        }
        if !force {
            let wait = self.next_write_wait();
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
        if !self.authed {
            self.authenticate()?;
        }
        self.sync_clock(false);

        let mut pkt = [0u8; 520];
        pkt[0] = self.report_id;
        pkt[1] = 0x08; // CmdSetLED
        pkt[4] = 0x01;
        let payload_len = (NUM_LEDS * 3) as u16;
        pkt[6..8].copy_from_slice(&payload_len.to_le_bytes());
        for (i, c) in colors.iter().take(NUM_LEDS).enumerate() {
            let off = 8 + i * 3;
            pkt[off] = c.r;
            pkt[off + 1] = c.g;
            pkt[off + 2] = c.b;
        }
        let frame_start = Instant::now();
        if let Err(e) = self.handle.set_feature(&pkt) {
            self.authed = false;
            return Err(e);
        }
        self.last_write = frame_start;
        self.last_sent.clear();
        self.last_sent.extend_from_slice(&colors[..len]);
        if force || self.last_full_refresh.elapsed() >= Duration::from_secs(3) {
            self.last_full_refresh = frame_start;
        }
        Ok(true)
    }
}

fn discover_redragon_k762(paths: &[String]) -> Option<RedragonDevice> {
    let pid_priority = [PRODUCT_ID_K762_USB, PRODUCT_ID_K762_24G, PRODUCT_ID_K762_BT];
    for target_pid in pid_priority {
        let rep_ids: [u8; 2] = if target_pid == PRODUCT_ID_K762_24G {
            [0x06, 0x09]
        } else {
            [0x09, 0x06]
        };
        for rid in rep_ids {
            for path in paths {
                if cfg!(windows) && !windows_hid_path_matches(path, VENDOR_ID_REDRAGON, Some(target_pid)) {
                    continue;
                }
                if let Ok(mut h) = open_hid_feature_device(path) {
                    if h.info.vendor_id == VENDOR_ID_REDRAGON
                        && h.info.product_id == target_pid
                        && (h.info.feature_len == 520 || cfg!(unix))
                    {
                        if h.info.feature_len < 520 {
                            h.info.feature_len = 520;
                        }
                        let mut rd = RedragonDevice {
                            handle: h,
                            report_id: rid,
                            authed: false,
                            last_write: Instant::now() - Duration::from_secs(1),
                            last_clock_sync: Instant::now() - Duration::from_secs(120),
                            last_clock_min: -1,
                            last_sent: Vec::new(),
                            last_full_refresh: Instant::now() - Duration::from_secs(10),
                        };
                        if rd.authenticate().is_ok() {
                            return Some(rd);
                        }
                    }
                }
            }
        }
    }
    None
}

#[cfg(windows)]
fn find_fnkey_pid() -> Option<u32> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return None;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut found = None;
        if Process32FirstW(snap, &mut pe).is_ok() {
            loop {
                let end = pe
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(pe.szExeFile.len());
                let exe = String::from_utf16_lossy(&pe.szExeFile[..end]);
                if exe.eq_ignore_ascii_case("fnkey.exe") {
                    found = Some(pe.th32ProcessID);
                    break;
                }
                if Process32NextW(snap, &mut pe).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        found
    }
}

#[cfg(not(windows))]
fn find_fnkey_pid() -> Option<u32> {
    None
}

/// Manages direct HID control of Clevo/ITE 829x per-key matrix (048d:8910) or standalone
/// Redragon K762 PRO (258a:019d/0150/0040) with adaptive USB pacing & self-heal.
pub struct KeyboardHidDevice {
    handle: HidHandle,
    kind: KeyboardBackendKind,
    report_id: u8,
    redragon_primary: Option<RedragonDevice>,
    last_frame: Vec<Color>,
    last_sent_count: usize,
    last_write: Instant,
    last_bright_write: Instant,
    last_full_refresh: Instant,
    last_tick: Instant,
    last_fnkey_pid: Option<u32>,
    last_fnkey_check: Instant,
    was_blackout: bool,
    initialized: bool,
}

impl KeyboardHidDevice {
    pub fn discover() -> Option<Self> {
        // 1. Prefer Clevo ITE 048d:8910 per-key keyboard (Redragon companion runs on its own thread)
        let mut ite_paths = enumerate_hid_paths_filtered(VENDOR_ID_ITE, Some(PRODUCT_ID_ITE_8910));
        // Prefer collection 0x00CC (per-key keyboard interface) before probing other collections.
        ite_paths.sort_by_key(|p| !p.to_ascii_lowercase().contains("col02"));
        let mut preferred_handles: Vec<HidHandle> = Vec::new();
        let mut fallback_handles: Vec<HidHandle> = Vec::new();
        for path in &ite_paths {
            if let Ok(h) = open_hid_feature_device(path) {
                if h.info.vendor_id == VENDOR_ID_ITE
                    && h.info.product_id == PRODUCT_ID_ITE_8910
                    && (h.info.feature_len >= 6 || cfg!(unix))
                {
                    if h.info.usage == 0x00CC {
                        preferred_handles.push(h);
                    } else {
                        fallback_handles.push(h);
                    }
                }
            }
        }
        for mut h in preferred_handles.into_iter().chain(fallback_handles.into_iter()) {
            if h.info.feature_len < 6 {
                h.info.feature_len = 6;
            }
            let probe = [ITE_REPORT_ID_8910, ITE_CMD_BRIGHTNESS, ITE_BRIGHTNESS_MAX, 0, 0, 0];
            if h.set_feature(&probe).is_ok() {
                let mut dev = Self {
                    handle: h,
                    kind: KeyboardBackendKind::Ite8910,
                    report_id: ITE_REPORT_ID_8910,
                    redragon_primary: None,
                    last_frame: Vec::new(),
                    last_sent_count: 120,
                    last_write: Instant::now() - Duration::from_secs(1),
                    last_bright_write: Instant::now() - Duration::from_secs(10),
                    last_full_refresh: Instant::now() - Duration::from_secs(10),
                    last_tick: Instant::now(),
                    last_fnkey_pid: find_fnkey_pid(),
                    last_fnkey_check: Instant::now(),
                    was_blackout: false,
                    initialized: false,
                };
                let _ = dev.init_ite_mode();
                return Some(dev);
            }
        }

        // 2. Fallback: Redragon K762 PRO standalone primary
        let rd_paths = enumerate_hid_paths_filtered(VENDOR_ID_REDRAGON, None);
        if let Some(rd) = discover_redragon_k762(&rd_paths) {
            let probe_handle = open_hid_feature_device(&rd.handle.info.path).ok()?;
            let rep = rd.report_id;
            return Some(Self {
                handle: probe_handle,
                kind: KeyboardBackendKind::RedragonK762,
                report_id: rep,
                redragon_primary: Some(rd),
                last_frame: Vec::new(),
                last_sent_count: 126,
                last_write: Instant::now() - Duration::from_secs(1),
                last_bright_write: Instant::now(),
                last_full_refresh: Instant::now(),
                last_tick: Instant::now(),
                last_fnkey_pid: None,
                last_fnkey_check: Instant::now(),
                was_blackout: false,
                initialized: true,
            });
        }
        None
    }

    pub fn kind(&self) -> KeyboardBackendKind {
        self.kind
    }

    fn init_ite_mode(&mut self) -> Result<()> {
        disable_clevo_ec_keyboard_sleep_timer(true);
        let clear = [ITE_REPORT_ID_8910, ITE_CMD_ANIM, ITE_CMD_CLEAR, 0, 0, 0];
        let _ = self.handle.set_feature(&clear);
        std::thread::sleep(Duration::from_millis(2));
        let bright = [ITE_REPORT_ID_8910, ITE_CMD_BRIGHTNESS, ITE_BRIGHTNESS_MAX, 0x02, 0, 0];
        self.handle.set_feature(&bright)?;
        std::thread::sleep(Duration::from_millis(2));
        self.last_bright_write = Instant::now();
        self.last_frame.clear();
        self.initialized = true;
        Ok(())
    }

    /// Writes the 126-element (6x21) color matrix with adaptive USB pacing,
    /// 1-LSB noise suppression, 2.5s self-healing refresh, and simultaneous Redragon K762 PRO sync.
    pub fn set_all_leds(&mut self, colors: &[Color], force: bool, bright_changing: bool) -> Result<()> {
        if colors.is_empty() {
            return Ok(());
        }
        let all_black = colors.iter().take(NUM_LEDS).all(|c| c.is_black());

        match self.kind {
            KeyboardBackendKind::Ite8910 => {
                // Adaptive pacing based on previous USB packet count (22ms sparse .. 44ms full matrix)
                let min_interval = if force {
                    Duration::ZERO
                } else {
                    Duration::from_micros((self.last_sent_count as u64).saturating_mul(320))
                        .clamp(Duration::from_millis(22), Duration::from_millis(44))
                };
                if self.last_write.elapsed() < min_interval {
                    std::thread::sleep(min_interval - self.last_write.elapsed());
                }
                let frame_start = Instant::now();

                let os_wake = self.last_tick.elapsed() > Duration::from_secs(4);
                self.last_tick = Instant::now();
                disable_clevo_ec_keyboard_sleep_timer(os_wake);

                let woke_from_blackout = self.was_blackout && !all_black;
                self.was_blackout = all_black;

                // Reclaim direct per-key mode if Clevo FnKey.exe started or restarted after us.
                if self.last_fnkey_check.elapsed() >= Duration::from_secs(30) {
                    self.last_fnkey_check = Instant::now();
                    let cur_fn = find_fnkey_pid();
                    if cur_fn.is_some() && cur_fn != self.last_fnkey_pid {
                        self.last_fnkey_pid = cur_fn;
                        self.initialized = false;
                        std::thread::sleep(Duration::from_millis(400));
                    } else if cur_fn.is_none() && self.last_fnkey_pid.is_some() {
                        self.last_fnkey_pid = None;
                    }
                }

                if !self.initialized || woke_from_blackout || os_wake {
                    self.init_ite_mode()?;
                }

                // Periodic self-healing brightness (every 20s) & full 120-key refresh (every 30s)
                if !all_black && (bright_changing || self.last_bright_write.elapsed() >= Duration::from_secs(20)) {
                    let bright = [ITE_REPORT_ID_8910, ITE_CMD_BRIGHTNESS, ITE_BRIGHTNESS_MAX, 0x02, 0, 0];
                    if let Err(e) = self.handle.set_feature(&bright) {
                        self.initialized = false;
                        return Err(e);
                    }
                    std::thread::sleep(Duration::from_micros(400));
                    self.last_bright_write = Instant::now();
                }

                let periodic_refresh = force
                    || bright_changing
                    || self.last_frame.len() != NUM_LEDS
                    || (!all_black && self.last_full_refresh.elapsed() >= Duration::from_secs(30));

                let mut next_frame = if self.last_frame.len() == NUM_LEDS {
                    self.last_frame.clone()
                } else {
                    vec![Color::BLACK; NUM_LEDS]
                };

                let mut sent_count = 0usize;
                for row in 0..ITE_ROWS {
                    for col in 0..ITE_COLS {
                        let idx = (row * MATRIX_COLS + col).min(colors.len() - 1);
                        let c = colors[idx];
                        let is_caps = row == 3 && (col == 0 || col == 1);
                        if !periodic_refresh {
                            let old = next_frame[idx];
                            if old == c {
                                continue;
                            }
                            let is_endpoint = (c.r == 0 && c.g == 0 && c.b == 0) || (c.r == 255 && c.g == 255 && c.b == 255);
                            if !is_caps
                                && !is_endpoint
                                && old.r.abs_diff(c.r) <= 4
                                && old.g.abs_diff(c.g) <= 4
                                && old.b.abs_diff(c.b) <= 4
                            {
                                continue;
                            }
                        }

                        let led_id = (((row as u8) & 0x07) << 5) | ((col as u8) & 0x1F);
                        let pkt = [ITE_REPORT_ID_8910, ITE_CMD_SET_LED, led_id, c.r, c.g, c.b];
                        if let Err(e) = self.handle.set_feature(&pkt) {
                            self.initialized = false;
                            self.last_frame.clear();
                            return Err(e);
                        }
                        next_frame[idx] = c;
                        sent_count += 1;
                        if is_caps {
                            std::thread::sleep(Duration::from_micros(200));
                        }
                    }
                }

                self.last_sent_count = sent_count;
                self.last_write = frame_start;
                self.last_frame = next_frame;
                if periodic_refresh && !all_black {
                    self.last_full_refresh = Instant::now();
                }
                Ok(())
            }
            KeyboardBackendKind::RedragonK762 => {
                if let Some(rd) = self.redragon_primary.as_mut() {
                    return rd.send_frame(colors, force).map(|_| ());
                }
                let mut pkt = [0u8; 520];
                pkt[0] = self.report_id;
                pkt[1] = 0x08;
                pkt[4] = 0x01;
                let payload_len = (NUM_LEDS * 3) as u16;
                pkt[6..8].copy_from_slice(&payload_len.to_le_bytes());
                for (i, c) in colors.iter().take(NUM_LEDS).enumerate() {
                    let off = 8 + i * 3;
                    pkt[off] = c.r;
                    pkt[off + 1] = c.g;
                    pkt[off + 2] = c.b;
                }
                self.handle.set_feature(&pkt)
            }
        }
    }

    pub fn set_single_ite_led(&self, led_id: u8, c: Color) -> Result<()> {
        if self.kind != KeyboardBackendKind::Ite8910 {
            return Err(anyhow!("single LED write unsupported on non-ITE keyboard"));
        }
        let pkt = [ITE_REPORT_ID_8910, ITE_CMD_SET_LED, led_id, c.r, c.g, c.b];
        self.handle.set_feature(&pkt)
    }
}

/// Rear Exhaust LightBar_X58 controller (048d:8911).
pub struct LightBar8911Device {
    handle: HidHandle,
}

impl LightBar8911Device {
    pub fn discover() -> Option<Self> {
        let mut preferred: Vec<HidHandle> = Vec::new();
        let mut fallback: Vec<HidHandle> = Vec::new();
        for path in enumerate_hid_paths_filtered(VENDOR_ID_ITE, Some(PRODUCT_ID_ITE_8911)) {
            if let Ok(h) = open_hid_feature_device(&path) {
                if h.info.vendor_id == VENDOR_ID_ITE
                    && h.info.product_id == PRODUCT_ID_ITE_8911
                    && (h.info.feature_len >= 4 || cfg!(unix))
                {
                    if h.info.usage == 0x00CD {
                        preferred.push(h);
                    } else {
                        fallback.push(h);
                    }
                }
            }
        }
        for mut h in preferred.into_iter().chain(fallback.into_iter()) {
            if h.info.feature_len < 17 {
                h.info.feature_len = 17;
            }
            let probe = [ITE_REPORT_ID_8911, ITE_CMD_LIGHTBAR, 0x01, 0x03];
            if h.set_feature(&probe).is_ok() {
                return Some(Self { handle: h });
            }
        }
        None
    }

    pub fn send_subcmd(&self, cmd: u8, d1: u8) -> Result<()> {
        let mut buf = [0u8; 17];
        buf[0] = ITE_REPORT_ID_8911;
        buf[1] = ITE_CMD_LIGHTBAR;
        buf[2] = cmd;
        buf[3] = d1;
        self.handle.set_feature(&buf)
    }

    pub fn set_state(&self, effect: u8, color_id: u8, brightness: u8, speed: u8) -> Result<()> {
        self.send_subcmd(0x01, speed.clamp(1, 4))?;
        self.send_subcmd(0x02, brightness.clamp(1, 5))?;
        if color_id > 0 {
            self.send_subcmd(0x03, color_id.clamp(1, 7))?;
        }
        self.send_subcmd(effect, 0)
    }
}

pub fn encode_ite_led_id(row: u8, col: u8) -> u8 {
    ((row & 0x07) << 5) | (col & 0x1F)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ite_led_id_encoding_matches_clevo_matrix() {
        // Copilot key Row 5, Col 11 -> 0xAB; Caps Left Row 3, Col 0 -> 0x60; NumLock Row 1, Col 16 -> 0x30
        assert_eq!(encode_ite_led_id(5, 11), 0xAB);
        assert_eq!(encode_ite_led_id(3, 0), 0x60);
        assert_eq!(encode_ite_led_id(1, 16), 0x30);
        assert_eq!(encode_ite_led_id(0, 13), 0x0D);
    }
}
