use anyhow::Result;
use arco_core::Color;
use std::time::{Duration, Instant};

use crate::hid_io::enumerate_hid_paths_filtered;
use crate::hid_io::os::{open_hid_feature_device, HidHandle};

pub const RAZER_VENDOR_ID: u16 = 0x1532;
pub const RAZER_REPORT_SIZE: usize = 91;
pub const RAZER_NUM_LEDS: usize = 11; // 0=Logo, 1=Wheel, 2..10=Underglow

pub struct RazerDirectMouse {
    handle: Option<HidHandle>,
    last_probe: Instant,
    last_write: Instant,
    last_bright_push: Instant,
    last_bright_val: u8,
    last_sent: [Color; RAZER_NUM_LEDS],
    has_sent: bool,
}

impl RazerDirectMouse {
    pub fn new() -> Self {
        let old = Instant::now() - Duration::from_secs(10);
        let mut s = Self {
            handle: None,
            last_probe: old,
            last_write: old,
            last_bright_push: old,
            last_bright_val: 0xFF,
            last_sent: [Color::BLACK; RAZER_NUM_LEDS],
            has_sent: false,
        };
        s.try_connect();
        s
    }

    pub fn is_connected(&self) -> bool {
        self.handle.is_some()
    }

    pub fn try_connect(&mut self) -> bool {
        if self.handle.is_some() {
            return true;
        }
        if self.last_probe.elapsed() < Duration::from_secs(10) {
            return false;
        }
        self.last_probe = Instant::now();

        for path in enumerate_hid_paths_filtered(RAZER_VENDOR_ID, None) {
            if let Ok(mut h) = open_hid_feature_device(&path) {
                if h.info.vendor_id == RAZER_VENDOR_ID && (h.info.feature_len == RAZER_REPORT_SIZE || cfg!(unix)) {
                    if h.info.feature_len < RAZER_REPORT_SIZE {
                        h.info.feature_len = RAZER_REPORT_SIZE;
                    }
                    let pkt = build_razer_packet(0x1F, 0x0F, 0x04, 0x03, &[0x01, 0x00, 0xFF]);
                    if h.set_feature(&pkt).is_ok() {
                        self.handle = Some(h);
                        self.last_bright_push = Instant::now();
                        self.last_bright_val = 0xFF;
                        self.has_sent = false;
                        return true;
                    }
                }
            }
        }
        false
    }

    pub fn set_leds(&mut self, leds: &[Color], all_black: bool) -> Result<()> {
        if !self.try_connect() {
            return Ok(());
        }
        let mut frame = [Color::BLACK; RAZER_NUM_LEDS];
        for i in 0..RAZER_NUM_LEDS {
            if let Some(&c) = leds.get(i) {
                frame[i] = c;
            }
        }
        let target_bright: u8 = if all_black { 0x00 } else { 0xFF };
        let need_bright = self.last_bright_push.elapsed() >= Duration::from_secs(3) || self.last_bright_val != target_bright;
        if !need_bright && self.has_sent && self.last_sent == frame {
            return Ok(());
        }
        if !need_bright && self.last_write.elapsed() < Duration::from_millis(28) {
            return Ok(());
        }

        let Some(h) = self.handle.as_ref() else {
            return Ok(());
        };

        if need_bright {
            let b_pkt = build_razer_packet(0x1F, 0x0F, 0x04, 0x03, &[0x01, 0x00, target_bright]);
            if h.set_feature(&b_pkt).is_err() {
                self.handle = None;
                self.has_sent = false;
                return Ok(());
            }
            self.last_bright_push = Instant::now();
            self.last_bright_val = target_bright;
            std::thread::sleep(Duration::from_micros(800));
        }

        let mut args = [0u8; 38];
        args[4] = 0x0A; // stop_col = 10 (11 LEDs)
        for i in 0..RAZER_NUM_LEDS {
            let c = frame[i];
            let off = 5 + i * 3;
            args[off] = c.r;
            args[off + 1] = c.g;
            args[off + 2] = c.b;
        }
        let frame_pkt = build_razer_packet(0x1F, 0x0F, 0x03, 0x47, &args);
        if h.set_feature(&frame_pkt).is_err() {
            self.handle = None;
            self.has_sent = false;
            return Ok(());
        }
        std::thread::sleep(Duration::from_micros(600));

        let commit_pkt = build_razer_packet(0x1F, 0x0F, 0x02, 0x0C, &[0x00, 0x00, 0x08]);
        if h.set_feature(&commit_pkt).is_err() {
            self.handle = None;
            self.has_sent = false;
            return Ok(());
        }
        self.last_sent = frame;
        self.has_sent = true;
        self.last_write = Instant::now();
        Ok(())
    }
}

pub fn build_razer_packet(tx_id: u8, cmd_class: u8, cmd_id: u8, data_size: u8, args: &[u8]) -> [u8; RAZER_REPORT_SIZE] {
    let mut pkt = [0u8; RAZER_REPORT_SIZE];
    pkt[2] = tx_id;
    pkt[6] = data_size;
    pkt[7] = cmd_class;
    pkt[8] = cmd_id;
    let copy_len = args.len().min(80);
    pkt[9..9 + copy_len].copy_from_slice(&args[..copy_len]);
    let mut crc = 0u8;
    for b in &pkt[3..89] {
        crc ^= *b;
    }
    pkt[89] = crc;
    pkt
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn razer_packet_xor_crc_valid() {
        let pkt = build_razer_packet(0x1F, 0x0F, 0x04, 0x03, &[0x01, 0x00, 0xFF]);
        assert_eq!(pkt.len(), 91);
        assert_eq!(pkt[2], 0x1F);
        assert_eq!(pkt[8], 0x04);
        assert_eq!(pkt[89], 0x03 ^ 0x0F ^ 0x04 ^ 0x01 ^ 0x00 ^ 0xFF);
    }
}
