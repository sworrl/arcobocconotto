use anyhow::{anyhow, Result};
use arco_core::Color;
use serde::Serialize;
use std::time::{Duration, Instant};

use crate::hid_io::os::{self, open_hid_device, open_hid_device_overlapped, open_hid_feature_device, HidHandle};
use crate::hid_io::{enumerate_hid_by_usage_page, windows_hid_path_matches, HidCapsInfo};

pub const WOOTING_VID_LEGACY: u16 = 0x03EB;
pub const WOOTING_VID_MODERN: u16 = 0x31E3;
pub const WOOTING_USAGE_PAGE_V2: u16 = 0x1337;
pub const WOOTING_USAGE_PAGE_V3: u16 = 0xFF55;
pub const WOOTING_RAW_COLORS_REPORT: u8 = 0x0B;

pub const QMK_RAW_USAGE_PAGE: u16 = 0xFF60;
pub const QMK_RAW_USAGE: u16 = 0x61;
pub const QMK_OPENRGB_GET_PROTOCOL_VERSION: u8 = 0x01;
pub const QMK_OPENRGB_GET_DEVICE_INFO: u8 = 0x03;
pub const QMK_OPENRGB_GET_LED_INFO: u8 = 0x05;
pub const QMK_OPENRGB_SET_MODE: u8 = 0x07;
pub const QMK_OPENRGB_DIRECT_MODE_SET_LEDS: u8 = 0x09;
pub const QMK_OPENRGB_MODE_OPENRGB_DIRECT: u8 = 0x01;
pub const QMK_OPENRGB_FAILURE: u8 = 25;

pub const HID_LAMPARRAY_USAGE_PAGE: u16 = 0x59;
pub const HID_LAMPARRAY_USAGE: u16 = 0x01;

#[derive(Debug, Clone, Serialize)]
pub struct DetectedHidDevice {
    pub name: String,
    pub vendor_id: String,
    pub product_id: String,
    pub protocol: String,
    pub led_count: usize,
}

pub fn wooting_model_name(vid: u16, pid: u16) -> Option<&'static str> {
    if vid == WOOTING_VID_LEGACY {
        return match pid {
            0xFF01 => Some("Wooting One"),
            0xFF02 => Some("Wooting Two"),
            _ => None,
        };
    }
    if vid != WOOTING_VID_MODERN {
        return None;
    }
    match pid {
        0x1100..=0x1102 => Some("Wooting One V2"),
        0x1200..=0x1202 => Some("Wooting Two V2"),
        0x1210..=0x1212 => Some("Wooting Two LE"),
        0x1220..=0x1222 => Some("Wooting Two HE"),
        0x1230..=0x1232 => Some("Wooting Two HE ARM"),
        0x1300..=0x1302 => Some("Wooting 60HE"),
        0x1310..=0x1312 => Some("Wooting 60HE ARM"),
        0x1320..=0x1322 => Some("Wooting 60HE+"),
        0x1340..=0x1342 => Some("Wooting 60HE v2"),
        0x1400..=0x1402 => Some("Wooting 80HE"),
        0x1410..=0x1412 => Some("Wooting 80HE+"),
        0x1510..=0x1512 => Some("Wooting UwU RGB"),
        _ => None,
    }
}

/// Encodes a 21x6 RGB frame into Wooting's V2 raw color buffer report (257 bytes:
/// `[0x00, 0xD0, 0xDA, 0x0B, <126 x u16 LE RGB565>]`).
pub fn encode_wooting_v2_report(kbd_21x6: &[Color]) -> [u8; 257] {
    let mut report = [0u8; 257];
    report[0] = 0x00;
    report[1] = 0xD0;
    report[2] = 0xDA;
    report[3] = WOOTING_RAW_COLORS_REPORT;

    for i in 0..126 {
        let c = kbd_21x6.get(i).copied().unwrap_or(Color::BLACK);
        let rgb565: u16 = (((c.r as u16) & 0xF8) << 8)
            | (((c.g as u16) & 0xFC) << 3)
            | (((c.b as u16) & 0xF8) >> 3);
        let off = 4 + i * 2;
        report[off..off + 2].copy_from_slice(&rgb565.to_le_bytes());
    }
    report
}

/// Splits a 257-byte Wooting V2 report into four 65-byte small packets for devices
/// whose HID output report length is <= 65 bytes.
pub fn split_wooting_small_packets(report: &[u8; 257]) -> [[u8; 65]; 4] {
    let mut out = [[0u8; 65]; 4];
    for i in 0..4 {
        out[i][0] = 0x00;
        let src_start = 1 + i * 64;
        out[i][1..65].copy_from_slice(&report[src_start..src_start + 64]);
    }
    out
}

pub struct WootingHidDriver {
    handle: HidHandle,
    pub model: String,
    small_packets: bool,
    last_write: Instant,
}

impl WootingHidDriver {
    pub fn discover() -> Option<Self> {
        let mut cands: Vec<HidCapsInfo> = enumerate_hid_by_usage_page(WOOTING_USAGE_PAGE_V2, None);
        cands.extend(enumerate_hid_by_usage_page(WOOTING_USAGE_PAGE_V3, None));
        for info in cands {
            let Some(model) = wooting_model_name(info.vendor_id, info.product_id) else {
                continue;
            };
            if let Ok(handle) = open_hid_device(&info.path, false) {
                let small_packets = info.output_len > 0 && info.output_len <= 65;
                return Some(Self {
                    handle,
                    model: model.to_string(),
                    small_packets,
                    last_write: Instant::now() - Duration::from_secs(1),
                });
            }
        }
        None
    }

    pub fn descriptor(&self) -> DetectedHidDevice {
        DetectedHidDevice {
            name: self.model.clone(),
            vendor_id: format!("0x{:04X}", self.handle.info.vendor_id),
            product_id: format!("0x{:04X}", self.handle.info.product_id),
            protocol: "wooting_hid_v2".to_string(),
            led_count: 126,
        }
    }

    pub fn send_frame(&mut self, kbd_21x6: &[Color]) -> Result<()> {
        if self.last_write.elapsed() < Duration::from_millis(16) {
            return Ok(());
        }
        let report = encode_wooting_v2_report(kbd_21x6);
        if self.small_packets {
            for pkt in split_wooting_small_packets(&report) {
                self.handle.write_file_report(&pkt)?;
            }
        } else {
            self.handle.write_file_report(&report)?;
        }
        self.last_write = Instant::now();
        Ok(())
    }
}

/// Encodes an arbitrary LED color slice into 65-byte QMK OpenRGB Raw HID direct packets
/// (max 20 LEDs per packet: `[0x00, 0x09, start_idx, count, R0, G0, B0, ...]`).
pub fn encode_qmk_direct_packets(led_colors: &[Color]) -> Vec<[u8; 65]> {
    let mut packets = Vec::with_capacity(led_colors.len().div_ceil(20));
    let mut sent = 0usize;
    while sent < led_colors.len() && sent < 255 {
        let count = (led_colors.len() - sent).min(20).min(255 - sent);
        let mut pkt = [0u8; 65];
        pkt[0] = 0x00;
        pkt[1] = QMK_OPENRGB_DIRECT_MODE_SET_LEDS;
        pkt[2] = sent as u8;
        pkt[3] = count as u8;
        for i in 0..count {
            let c = led_colors[sent + i];
            let off = 4 + i * 3;
            pkt[off] = c.r;
            pkt[off + 1] = c.g;
            pkt[off + 2] = c.b;
        }
        packets.push(pkt);
        sent += count;
    }
    packets
}

pub struct QmkOpenRgbDriver {
    handle: HidHandle,
    pub name: String,
    pub vendor: String,
    pub protocol_version: u8,
    led_coords: Vec<(usize, usize)>,
    last_write: Instant,
}

impl QmkOpenRgbDriver {
    pub fn discover() -> Option<Self> {
        let cands = enumerate_hid_by_usage_page(QMK_RAW_USAGE_PAGE, Some(QMK_RAW_USAGE));
        Self::probe_candidates(&cands)
    }

    pub(crate) fn probe_candidates(cands: &[HidCapsInfo]) -> Option<Self> {
        for info in cands {
            // Skip if not 32/64 byte raw HID endpoint
            if info.output_len > 0 && info.output_len < 32 {
                continue;
            }
            let Ok(handle) = open_hid_device_overlapped(&info.path) else {
                continue;
            };
            let mut req = [0u8; 65];
            req[1] = QMK_OPENRGB_GET_PROTOCOL_VERSION;
            if handle.write_file_report(&req).is_err() {
                continue;
            }
            let mut resp = [0u8; 65];
            let n = match handle.read_report_timeout(&mut resp, 60) {
                Ok(n) if n >= 2 => n,
                _ => continue,
            };
            let proto = if resp[0] == 0 { resp[1] } else { resp[0] };
            if !(1..64).contains(&proto) || n < 2 {
                continue;
            }

            // Query device info
            let mut info_req = [0u8; 65];
            info_req[1] = QMK_OPENRGB_GET_DEVICE_INFO;
            let _ = handle.write_file_report(&info_req);
            let mut info_resp = [0u8; 65];
            let n_info = handle.read_report_timeout(&mut info_resp, 80).unwrap_or(0);
            if n_info < 4 {
                continue;
            }
            let base_off = usize::from(info_resp[0] == 0);
            let total_leds = info_resp.get(base_off).copied().unwrap_or(0) as usize;
            if total_leds == 0 || total_leds > 200 {
                continue;
            }
            let mut idx = base_off + 2;
            let mut name = String::new();
            while idx < n_info && info_resp[idx] != 0 {
                name.push(info_resp[idx] as char);
                idx += 1;
            }
            idx += 1;
            let mut vendor = String::new();
            while idx < n_info && info_resp[idx] != 0 {
                vendor.push(info_resp[idx] as char);
                idx += 1;
            }
            if name.trim().is_empty() {
                name = format!("QMK OpenRGB ({:04X}:{:04X})", info.vendor_id, info.product_id);
            }

            // Query physical LED coordinates (0..224 x 0..64) and map to 21x6 grid
            let mut led_coords = Vec::with_capacity(total_leds);
            for led in 0..total_leds {
                let mut lreq = [0u8; 65];
                lreq[1] = QMK_OPENRGB_GET_LED_INFO;
                lreq[2] = led as u8;
                let _ = handle.write_file_report(&lreq);
                let mut lresp = [0u8; 65];
                let ln = handle.read_report_timeout(&mut lresp, 40).unwrap_or(0);
                let fail_idx = if ln >= 63 { 62 } else { 0 };
                if ln >= 6 && lresp.get(fail_idx).copied().unwrap_or(0) != QMK_OPENRGB_FAILURE {
                    let lo = usize::from(lresp[0] == 0);
                    let x = lresp.get(lo).copied().unwrap_or(0) as f64;
                    let y = lresp.get(lo + 1).copied().unwrap_or(0) as f64;
                    let col = ((x / 224.0) * 20.0).round().clamp(0.0, 20.0) as usize;
                    let row = ((y / 64.0) * 5.0).round().clamp(0.0, 5.0) as usize;
                    led_coords.push((row, col));
                } else {
                    let col = ((led as f64 / total_leds.max(1) as f64) * 20.0).round() as usize;
                    led_coords.push((2, col.min(20)));
                }
            }

            // Switch keyboard into OpenRGB Direct mode
            let mut mreq = [0u8; 65];
            mreq[1] = QMK_OPENRGB_SET_MODE;
            mreq[2] = 0; // hue
            mreq[3] = 255; // sat
            mreq[4] = 255; // val
            mreq[5] = QMK_OPENRGB_MODE_OPENRGB_DIRECT;
            mreq[6] = 0x7F; // normal speed
            mreq[7] = 0; // don't persist to EEPROM
            let _ = handle.write_file_report(&mreq);
            let mut mresp = [0u8; 65];
            let _ = handle.read_report_timeout(&mut mresp, 40);

            return Some(Self {
                handle,
                name,
                vendor,
                protocol_version: proto,
                led_coords,
                last_write: Instant::now() - Duration::from_secs(1),
            });
        }
        None
    }

    pub fn descriptor(&self) -> DetectedHidDevice {
        DetectedHidDevice {
            name: self.name.clone(),
            vendor_id: format!("0x{:04X}", self.handle.info.vendor_id),
            product_id: format!("0x{:04X}", self.handle.info.product_id),
            protocol: format!("qmk_openrgb_v{}", self.protocol_version),
            led_count: self.led_coords.len(),
        }
    }

    pub fn send_frame(&mut self, kbd_21x6: &[Color]) -> Result<()> {
        if self.last_write.elapsed() < Duration::from_millis(20) {
            return Ok(());
        }
        let mapped: Vec<Color> = self
            .led_coords
            .iter()
            .map(|&(r, c)| {
                kbd_21x6
                    .get(r.min(5) * 21 + c.min(20))
                    .copied()
                    .unwrap_or(Color::BLACK)
            })
            .collect();
        for pkt in encode_qmk_direct_packets(&mapped) {
            self.handle.write_file_report(&pkt)?;
        }
        self.last_write = Instant::now();
        Ok(())
    }
}

/// Scans connected Windows Dynamic Lighting / USB HID LampArray devices (Usage Page 0x59).
pub fn detect_hid_lamparray_devices() -> Vec<DetectedHidDevice> {
    enumerate_hid_by_usage_page(HID_LAMPARRAY_USAGE_PAGE, Some(HID_LAMPARRAY_USAGE))
        .into_iter()
        .map(|info| DetectedHidDevice {
            name: format!("HID LampArray ({:04X}:{:04X})", info.vendor_id, info.product_id),
            vendor_id: format!("0x{:04X}", info.vendor_id),
            product_id: format!("0x{:04X}", info.product_id),
            protocol: "hid_lamparray_0x59".to_string(),
            led_count: 0,
        })
        .collect()
}

/// Single-pass HID platform discovery avoiding 4 separate SetupAPI/hidraw enumerations.
pub fn discover_all_hid_platforms(
    want_wooting: bool,
    want_qmk: bool,
) -> (Option<WootingHidDriver>, Option<QmkOpenRgbDriver>, Vec<DetectedHidDevice>) {
    let paths = os::enumerate_hid_paths();
    let mut wooting: Option<WootingHidDriver> = None;
    let mut qmk_cands: Vec<HidCapsInfo> = Vec::new();
    let mut lamparrays: Vec<DetectedHidDevice> = Vec::new();

    for path in &paths {
        // Pre-filter Wooting by VID on Windows before opening handles unnecessarily.
        let maybe_wooting = want_wooting
            && wooting.is_none()
            && (!cfg!(windows)
                || windows_hid_path_matches(path, WOOTING_VID_MODERN, None)
                || windows_hid_path_matches(path, WOOTING_VID_LEGACY, None));
        let Ok(probe) = open_hid_feature_device(path) else {
            continue;
        };
        let info = probe.info.clone();
        drop(probe);

        if maybe_wooting
            && (info.usage_page == WOOTING_USAGE_PAGE_V2 || info.usage_page == WOOTING_USAGE_PAGE_V3)
        {
            if let Some(model) = wooting_model_name(info.vendor_id, info.product_id) {
                if let Ok(handle) = open_hid_device(&info.path, false) {
                    let small_packets = info.output_len > 0 && info.output_len <= 65;
                    wooting = Some(WootingHidDriver {
                        handle,
                        model: model.to_string(),
                        small_packets,
                        last_write: Instant::now() - Duration::from_secs(1),
                    });
                }
            }
        }
        if want_qmk
            && info.usage_page == QMK_RAW_USAGE_PAGE
            && info.usage == QMK_RAW_USAGE
            && (info.output_len == 0 || info.output_len >= 32)
        {
            qmk_cands.push(info.clone());
        }
        if info.usage_page == HID_LAMPARRAY_USAGE_PAGE && info.usage == HID_LAMPARRAY_USAGE {
            lamparrays.push(DetectedHidDevice {
                name: format!("HID LampArray ({:04X}:{:04X})", info.vendor_id, info.product_id),
                vendor_id: format!("0x{:04X}", info.vendor_id),
                product_id: format!("0x{:04X}", info.product_id),
                protocol: "hid_lamparray_0x59".to_string(),
                led_count: 0,
            });
        }
    }

    let qmk = if want_qmk {
        QmkOpenRgbDriver::probe_candidates(&qmk_cands)
    } else {
        None
    };
    (wooting, qmk, lamparrays)
}

/// Reduces a 21x6 keyboard matrix into left, center, and right zone colors
/// (cols 0..7, 7..14, and 14..21).
pub fn sample_3zone_from_21x6(kbd_21x6: &[Color]) -> (Color, Color, Color) {
    let avg_range = |c_start: usize, c_end: usize| -> Color {
        let (mut sr, mut sg, mut sb, mut cnt) = (0u32, 0u32, 0u32, 0u32);
        for r in 0..6usize {
            for c in c_start..c_end {
                if let Some(px) = kbd_21x6.get(r * 21 + c) {
                    sr += px.r as u32;
                    sg += px.g as u32;
                    sb += px.b as u32;
                    cnt += 1;
                }
            }
        }
        if cnt == 0 {
            Color::BLACK
        } else {
            Color::new((sr / cnt) as u8, (sg / cnt) as u8, (sb / cnt) as u8)
        }
    };
    (avg_range(0, 7), avg_range(7, 14), avg_range(14, 21))
}

#[cfg(unix)]
#[derive(Debug, Clone)]
enum SysfsKbdKind {
    Multicolor { base: std::path::PathBuf, max_val: u32 },
    Zoned { base: std::path::PathBuf, has_extra: bool },
}

#[cfg(unix)]
pub struct LinuxSysfsKeyboardDriver {
    kind: SysfsKbdKind,
    name: String,
    last_write: Instant,
}

#[cfg(unix)]
impl LinuxSysfsKeyboardDriver {
    pub fn discover() -> Option<Self> {
        let entries = std::fs::read_dir("/sys/class/leds").ok()?;
        for ent in entries.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            let low = name.to_ascii_lowercase();
            if !low.contains("kbd_backlight") && !low.contains("keyboard") {
                continue;
            }
            let base = ent.path();
            if base.join("multi_intensity").exists() {
                let max_val = std::fs::read_to_string(base.join("multi_max_intensity"))
                    .ok()
                    .and_then(|s| s.split_whitespace().next()?.parse::<u32>().ok())
                    .filter(|&v| v > 0)
                    .unwrap_or(255);
                return Some(Self {
                    kind: SysfsKbdKind::Multicolor { base, max_val },
                    name,
                    last_write: Instant::now() - Duration::from_secs(1),
                });
            }
            if base.join("color_left").exists() && base.join("color_center").exists() && base.join("color_right").exists() {
                let has_extra = base.join("color_extra").exists();
                return Some(Self {
                    kind: SysfsKbdKind::Zoned { base, has_extra },
                    name,
                    last_write: Instant::now() - Duration::from_secs(1),
                });
            }
        }
        None
    }

    pub fn descriptor(&self) -> DetectedHidDevice {
        let (protocol, leds) = match &self.kind {
            SysfsKbdKind::Multicolor { .. } => ("linux_sysfs_multicolor", 1),
            SysfsKbdKind::Zoned { has_extra: true, .. } => ("linux_sysfs_zoned", 4),
            SysfsKbdKind::Zoned { has_extra: false, .. } => ("linux_sysfs_zoned", 3),
        };
        DetectedHidDevice {
            name: self.name.clone(),
            vendor_id: "sysfs".to_string(),
            product_id: "kbd".to_string(),
            protocol: protocol.to_string(),
            led_count: leds,
        }
    }

    pub fn send_frame(&mut self, kbd_21x6: &[Color]) -> Result<()> {
        if self.last_write.elapsed() < Duration::from_millis(50) {
            return Ok(());
        }
        let (left, center, right) = sample_3zone_from_21x6(kbd_21x6);
        match &self.kind {
            SysfsKbdKind::Multicolor { base, max_val } => {
                let r = (((left.r as u32 + center.r as u32 + right.r as u32) / 3) * *max_val) / 255;
                let g = (((left.g as u32 + center.g as u32 + right.g as u32) / 3) * *max_val) / 255;
                let b = (((left.b as u32 + center.b as u32 + right.b as u32) / 3) * *max_val) / 255;
                std::fs::write(base.join("multi_intensity"), format!("{r} {g} {b}\n"))
                    .map_err(|e| anyhow!("sysfs multi_intensity write failed: {e}"))?;
            }
            SysfsKbdKind::Zoned { base, has_extra } => {
                std::fs::write(base.join("color_left"), format!("{}\n", left.to_hex()))?;
                std::fs::write(base.join("color_center"), format!("{}\n", center.to_hex()))?;
                std::fs::write(base.join("color_right"), format!("{}\n", right.to_hex()))?;
                if *has_extra {
                    std::fs::write(base.join("color_extra"), format!("{}\n", right.to_hex()))?;
                }
            }
        }
        self.last_write = Instant::now();
        Ok(())
    }
}

#[cfg(not(unix))]
pub struct LinuxSysfsKeyboardDriver;

#[cfg(not(unix))]
impl LinuxSysfsKeyboardDriver {
    pub fn discover() -> Option<Self> {
        None
    }
    pub fn descriptor(&self) -> DetectedHidDevice {
        DetectedHidDevice {
            name: String::new(),
            vendor_id: String::new(),
            product_id: String::new(),
            protocol: "linux_sysfs".to_string(),
            led_count: 0,
        }
    }
    pub fn send_frame(&mut self, _kbd_21x6: &[Color]) -> Result<()> {
        Err(anyhow!("linux sysfs unsupported on this OS"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wooting_v2_rgb565_encoding_and_small_packet_split() {
        let mut kbd = vec![Color::BLACK; 126];
        kbd[0] = Color::new(255, 0, 0);
        kbd[1] = Color::new(0, 255, 0);
        kbd[2] = Color::new(0, 0, 255);
        let rep = encode_wooting_v2_report(&kbd);
        assert_eq!(&rep[0..4], &[0x00, 0xD0, 0xDA, 0x0B]);
        assert_eq!(u16::from_le_bytes([rep[4], rep[5]]), 0xF800);
        assert_eq!(u16::from_le_bytes([rep[6], rep[7]]), 0x07E0);
        assert_eq!(u16::from_le_bytes([rep[8], rep[9]]), 0x001F);

        let chunks = split_wooting_small_packets(&rep);
        assert_eq!(chunks[0][0], 0x00);
        assert_eq!(&chunks[0][1..4], &[0xD0, 0xDA, 0x0B]);
        assert_eq!(wooting_model_name(0x31E3, 0x1320), Some("Wooting 60HE+"));
        assert_eq!(wooting_model_name(0x03EB, 0xFF01), Some("Wooting One"));
    }

    #[test]
    fn qmk_direct_packets_chunk_20_leds_per_report() {
        let leds: Vec<Color> = (0..45)
            .map(|i| Color::new(i as u8 * 4, 128, 255 - i as u8 * 4))
            .collect();
        let pkts = encode_qmk_direct_packets(&leds);
        assert_eq!(pkts.len(), 3);
        assert_eq!(&pkts[0][0..4], &[0x00, 0x09, 0, 20]);
        assert_eq!(&pkts[1][0..4], &[0x00, 0x09, 20, 20]);
        assert_eq!(&pkts[2][0..4], &[0x00, 0x09, 40, 5]);
        assert_eq!(&pkts[2][4..7], &[160, 128, 95]);
    }

    #[test]
    fn sample_3zone_averages_left_center_and_right_sections() {
        let mut kbd = vec![Color::BLACK; 126];
        for r in 0..6 {
            for c in 0..7 {
                kbd[r * 21 + c] = Color::new(255, 0, 0);
            }
            for c in 7..14 {
                kbd[r * 21 + c] = Color::new(0, 255, 0);
            }
            for c in 14..21 {
                kbd[r * 21 + c] = Color::new(0, 0, 255);
            }
        }
        let (l, m, r) = sample_3zone_from_21x6(&kbd);
        assert_eq!(l, Color::new(255, 0, 0));
        assert_eq!(m, Color::new(0, 255, 0));
        assert_eq!(r, Color::new(0, 0, 255));
    }
}
