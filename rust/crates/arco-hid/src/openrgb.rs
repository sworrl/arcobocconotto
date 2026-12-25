use anyhow::{anyhow, Result};
use arco_core::{Color, DynamicZoneDescriptor};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

pub const MAGIC: &[u8; 4] = b"ORGB";
pub const PACKET_REQUEST_CONTROLLER_COUNT: u32 = 0;
pub const PACKET_REQUEST_CONTROLLER_DATA: u32 = 1;
pub const PACKET_SET_CLIENT_NAME: u32 = 50;
pub const PACKET_RESIZE_ZONE: u32 = 1000;
pub const PACKET_UPDATE_LEDS: u32 = 1050;
pub const PACKET_UPDATE_ZONE_LEDS: u32 = 1051;
pub const PACKET_SET_CUSTOM_MODE: u32 = 1100;
pub const PACKET_UPDATE_MODE: u32 = 1101;

pub const HOST_AURA_DEVICE: usize = 4;
pub const KEYBOARD_ZONE: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ZoneTarget {
    Guest,
    Host,
    Keyboard,
    None,
}

#[derive(Debug, Clone, Copy)]
pub struct ZoneInfo {
    pub target: ZoneTarget,
    pub device_id: usize,
    pub zone_id: usize,
    pub led_count: usize,
}

/// Canonical 17-zone multi-device fleet layout preserving exact existing zone indices (0..16).
pub const DEFAULT_ZONES: [ZoneInfo; 17] = [
    ZoneInfo { target: ZoneTarget::Host, device_id: 0, zone_id: 0, led_count: 5 },      // 0: RAM Stick 1
    ZoneInfo { target: ZoneTarget::Host, device_id: 1, zone_id: 0, led_count: 5 },      // 1: RAM Stick 2
    ZoneInfo { target: ZoneTarget::Host, device_id: 2, zone_id: 0, led_count: 5 },      // 2: RAM Stick 3
    ZoneInfo { target: ZoneTarget::Host, device_id: 3, zone_id: 0, led_count: 5 },      // 3: RAM Stick 4
    ZoneInfo { target: ZoneTarget::Guest, device_id: 0, zone_id: 0, led_count: 1 },     // 4: ASUS Aura GPU
    ZoneInfo { target: ZoneTarget::Guest, device_id: 1, zone_id: 0, led_count: 1 },     // 5: Mouse Logo
    ZoneInfo { target: ZoneTarget::Guest, device_id: 1, zone_id: 1, led_count: 1 },     // 6: Mouse Wheel
    ZoneInfo { target: ZoneTarget::Guest, device_id: 1, zone_id: 2, led_count: 9 },     // 7: Mouse Underglow
    ZoneInfo { target: ZoneTarget::Host, device_id: 4, zone_id: 0, led_count: 16 },     // 8: Left Rear Exhaust / Header 1
    ZoneInfo { target: ZoneTarget::None, device_id: 0, zone_id: 0, led_count: 2 },      // 9: Mobo Onboard (disabled)
    ZoneInfo { target: ZoneTarget::Host, device_id: 4, zone_id: 1, led_count: 16 },     // 10: Right Rear Exhaust / Header 2
    ZoneInfo { target: ZoneTarget::Host, device_id: 4, zone_id: 2, led_count: 16 },     // 11: Mobo ARGB Header 3
    ZoneInfo { target: ZoneTarget::Host, device_id: 4, zone_id: 3, led_count: 16 },     // 12: Mobo ARGB Header 4
    ZoneInfo { target: ZoneTarget::None, device_id: 0, zone_id: 0, led_count: 16 },     // 13: Aura Box 2
    ZoneInfo { target: ZoneTarget::None, device_id: 0, zone_id: 0, led_count: 16 },     // 14: Aura Box 3
    ZoneInfo { target: ZoneTarget::None, device_id: 0, zone_id: 0, led_count: 16 },     // 15: Aura Box 4
    ZoneInfo { target: ZoneTarget::Keyboard, device_id: 0, zone_id: 0, led_count: 126 },// 16: Clevo/K762 21x6 Matrix
];

pub fn default_zone_descriptors(kbd_connected: bool, direct_mouse_connected: bool, host_up: bool, guest_up: bool) -> Vec<DynamicZoneDescriptor> {
    let names = [
        "Host RAM Stick 1 (ENE DRAM)",
        "Host RAM Stick 2 (ENE DRAM)",
        "Host RAM Stick 3 (ENE DRAM)",
        "Host RAM Stick 4 (ENE DRAM)",
        "ASUS Aura GPU",
        "Razer Basilisk V3 Logo",
        "Razer Basilisk V3 Scroll Wheel",
        "Razer Basilisk V3 Underglow Strip",
        "Clevo X580WNT-G Left Rear Exhaust Strip (048d:8911)",
        "Motherboard Onboard Aura",
        "Clevo X580WNT-G Right Rear Exhaust Strip (048d:8911)",
        "Mobo ARGB Header 3 (Aura Addressable 3)",
        "Mobo ARGB Header 4 (Aura Addressable 4)",
        "Aura Addressable Box Header 2",
        "Aura Addressable Box Header 3",
        "Aura Addressable Box Header 4",
        "Clevo X580WNT-G Per-Key RGB Keyboard (048d:8910, 20x6 Matrix)",
    ];
    let types = [
        "ram", "ram", "ram", "ram", "gpu", "mouse", "mouse", "mouse",
        "exhaust", "mobo", "exhaust", "fan", "fan", "fan", "fan", "fan", "keyboard",
    ];

    DEFAULT_ZONES
        .iter()
        .enumerate()
        .map(|(i, z)| {
            let (target_str, connected) = match z.target {
                ZoneTarget::Host => ("host", host_up),
                ZoneTarget::Guest => {
                    if (5..=7).contains(&i) && direct_mouse_connected {
                        ("direct_hid", true)
                    } else {
                        ("guest", guest_up)
                    }
                }
                ZoneTarget::Keyboard => ("keyboard", kbd_connected),
                ZoneTarget::None => ("none", false),
            };
            DynamicZoneDescriptor {
                index: i,
                name: names[i].to_string(),
                device_type: types[i].to_string(),
                target: target_str.to_string(),
                led_count: z.led_count,
                is_connected: connected,
                device_id: z.device_id,
                zone_id: z.zone_id,
            }
        })
        .collect()
}

struct OpenRgbInner {
    addr: String,
    client_name: String,
    stream: Mutex<Option<TcpStream>>,
    last_attempt: Mutex<Option<Instant>>,
    connecting: AtomicBool,
    on_connect: Mutex<Option<Arc<dyn Fn(&mut OpenRgbStream) -> Result<()> + Send + Sync>>>,
}

pub struct OpenRgbClient {
    inner: Arc<OpenRgbInner>,
}

pub struct OpenRgbStream<'a> {
    stream: &'a mut TcpStream,
}

fn connect_once(inner: &OpenRgbInner, timeout: Duration) -> bool {
    let Ok(sock_addr) = inner.addr.parse::<SocketAddr>() else {
        return false;
    };
    let Ok(mut tcp) = TcpStream::connect_timeout(&sock_addr, timeout) else {
        return false;
    };
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_millis(500)));
    let _ = tcp.set_write_timeout(Some(Duration::from_millis(500)));

    let mut wrapper = OpenRgbStream { stream: &mut tcp };
    let mut name_payload = inner.client_name.as_bytes().to_vec();
    name_payload.push(0);
    if wrapper.send_packet(0, PACKET_SET_CLIENT_NAME, &name_payload).is_err() {
        return false;
    }
    let cb_opt = inner.on_connect.lock().unwrap().clone();
    if let Some(cb) = cb_opt {
        let _ = cb(&mut wrapper);
    }
    *inner.stream.lock().unwrap() = Some(tcp);
    true
}

impl OpenRgbClient {
    pub fn new(addr: impl Into<String>, client_name: impl Into<String>) -> Self {
        Self {
            inner: Arc::new(OpenRgbInner {
                addr: addr.into(),
                client_name: client_name.into(),
                stream: Mutex::new(None),
                last_attempt: Mutex::new(None),
                connecting: AtomicBool::new(false),
                on_connect: Mutex::new(None),
            }),
        }
    }

    pub fn with_on_connect<F>(self, f: F) -> Self
    where
        F: Fn(&mut OpenRgbStream) -> Result<()> + Send + Sync + 'static,
    {
        *self.inner.on_connect.lock().unwrap() = Some(Arc::new(f));
        self
    }

    pub fn is_connected(&self) -> bool {
        self.inner.stream.lock().unwrap().is_some()
    }

    /// Synchronous fast probe at startup before animation loops start.
    pub fn try_connect_startup(&self) -> bool {
        if self.is_connected() {
            return true;
        }
        *self.inner.last_attempt.lock().unwrap() = Some(Instant::now());
        connect_once(&self.inner, Duration::from_millis(100))
    }

    /// Strictly non-blocking during live rendering; reconnects on a background thread.
    pub fn try_ensure_connected(&self) -> bool {
        if self.inner.stream.lock().unwrap().is_some() {
            return true;
        }
        {
            let mut last = self.inner.last_attempt.lock().unwrap();
            if let Some(prev) = *last {
                if prev.elapsed() < Duration::from_secs(5) {
                    return false;
                }
            }
            if self
                .inner
                .connecting
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
                .is_err()
            {
                return false;
            }
            *last = Some(Instant::now());
        }

        let inner = Arc::clone(&self.inner);
        if std::thread::Builder::new()
            .name("arco-openrgb-reconnect".to_string())
            .spawn(move || {
                let _ = connect_once(&inner, Duration::from_millis(180));
                inner.connecting.store(false, Ordering::Release);
            })
            .is_err()
        {
            self.inner.connecting.store(false, Ordering::Release);
        }
        false
    }

    pub fn update_zone_leds(&self, device_id: u32, zone_id: u32, colors: &[Color]) -> Result<()> {
        if !self.try_ensure_connected() {
            return Err(anyhow!("openrgb {} not connected", self.inner.addr));
        }
        let mut guard = self.inner.stream.lock().unwrap();
        let Some(tcp) = guard.as_mut() else {
            return Err(anyhow!("openrgb stream lost"));
        };
        let mut s = OpenRgbStream { stream: tcp };
        if let Err(e) = s.update_zone_leds(device_id, zone_id, colors) {
            *guard = None;
            return Err(e);
        }
        Ok(())
    }

    pub fn update_leds(&self, device_id: u32, colors: &[Color]) -> Result<()> {
        if !self.try_ensure_connected() {
            return Err(anyhow!("openrgb {} not connected", self.inner.addr));
        }
        let mut guard = self.inner.stream.lock().unwrap();
        let Some(tcp) = guard.as_mut() else {
            return Err(anyhow!("openrgb stream lost"));
        };
        let mut s = OpenRgbStream { stream: tcp };
        if let Err(e) = s.update_leds(device_id, colors) {
            *guard = None;
            return Err(e);
        }
        Ok(())
    }

    pub fn set_custom_mode(&self, device_id: u32) -> Result<()> {
        if !self.try_ensure_connected() {
            return Err(anyhow!("openrgb {} not connected", self.inner.addr));
        }
        let mut guard = self.inner.stream.lock().unwrap();
        let Some(tcp) = guard.as_mut() else {
            return Err(anyhow!("openrgb stream lost"));
        };
        let mut s = OpenRgbStream { stream: tcp };
        s.send_packet(device_id, PACKET_SET_CUSTOM_MODE, &[])
    }

    pub fn close(&self) {
        *self.inner.stream.lock().unwrap() = None;
    }
}

impl<'a> OpenRgbStream<'a> {
    pub fn send_packet(&mut self, device_id: u32, pkt_id: u32, payload: &[u8]) -> Result<()> {
        let mut hdr = [0u8; 16];
        hdr[0..4].copy_from_slice(MAGIC);
        hdr[4..8].copy_from_slice(&device_id.to_le_bytes());
        hdr[8..12].copy_from_slice(&pkt_id.to_le_bytes());
        hdr[12..16].copy_from_slice(&(payload.len() as u32).to_le_bytes());
        self.stream.write_all(&hdr)?;
        if !payload.is_empty() {
            self.stream.write_all(payload)?;
        }
        Ok(())
    }

    pub fn read_packet(&mut self) -> Result<(u32, u32, Vec<u8>)> {
        let mut hdr = [0u8; 16];
        self.stream.read_exact(&mut hdr)?;
        if &hdr[0..4] != MAGIC {
            return Err(anyhow!("invalid OpenRGB magic header"));
        }
        let dev_id = u32::from_le_bytes(hdr[4..8].try_into()?);
        let pkt_id = u32::from_le_bytes(hdr[8..12].try_into()?);
        let size = u32::from_le_bytes(hdr[12..16].try_into()?) as usize;
        if size > 1024 * 1024 {
            return Err(anyhow!("oversized OpenRGB packet: {size}"));
        }
        let mut body = vec![0u8; size];
        if size > 0 {
            self.stream.read_exact(&mut body)?;
        }
        Ok((dev_id, pkt_id, body))
    }

    pub fn controller_count(&mut self) -> Result<u32> {
        self.send_packet(0, PACKET_REQUEST_CONTROLLER_COUNT, &[])?;
        let (_, _, body) = self.read_packet()?;
        if body.len() < 4 {
            return Err(anyhow!("short controller count packet"));
        }
        Ok(u32::from_le_bytes(body[0..4].try_into()?))
    }

    pub fn resize_zone(&mut self, device_id: u32, zone_id: u32, new_size: u32) -> Result<()> {
        let mut payload = [0u8; 8];
        payload[0..4].copy_from_slice(&zone_id.to_le_bytes());
        payload[4..8].copy_from_slice(&new_size.to_le_bytes());
        self.send_packet(device_id, PACKET_RESIZE_ZONE, &payload)
    }

    pub fn apply_direct_mode(&mut self, device_id: u32) -> Result<()> {
        self.send_packet(device_id, PACKET_REQUEST_CONTROLLER_DATA, &[])?;
        let (_, _, body) = self.read_packet()?;
        if let Some((mode_idx, mode_bytes)) = extract_direct_mode_bytes(&body) {
            let payload_size = (4 + 4 + mode_bytes.len()) as u32;
            let mut pkt = Vec::with_capacity(payload_size as usize);
            pkt.extend_from_slice(&payload_size.to_le_bytes());
            pkt.extend_from_slice(&mode_idx.to_le_bytes());
            pkt.extend_from_slice(&mode_bytes);
            self.send_packet(device_id, PACKET_UPDATE_MODE, &pkt)?;
            return Ok(());
        }
        self.send_packet(device_id, PACKET_SET_CUSTOM_MODE, &[])
    }

    pub fn update_leds(&mut self, device_id: u32, colors: &[Color]) -> Result<()> {
        let count = colors.len() as u16;
        let payload_size = (4 + 2 + colors.len() * 4) as u32;
        let mut pkt = Vec::with_capacity(payload_size as usize);
        pkt.extend_from_slice(&payload_size.to_le_bytes());
        pkt.extend_from_slice(&count.to_le_bytes());
        for c in colors {
            pkt.extend_from_slice(&[c.r, c.g, c.b, 0]);
        }
        self.send_packet(device_id, PACKET_UPDATE_LEDS, &pkt)
    }

    pub fn update_zone_leds(&mut self, device_id: u32, zone_id: u32, colors: &[Color]) -> Result<()> {
        let count = colors.len() as u16;
        let payload_size = (4 + 4 + 2 + colors.len() * 4) as u32;
        let mut pkt = Vec::with_capacity(payload_size as usize);
        pkt.extend_from_slice(&payload_size.to_le_bytes());
        pkt.extend_from_slice(&zone_id.to_le_bytes());
        pkt.extend_from_slice(&count.to_le_bytes());
        for c in colors {
            pkt.extend_from_slice(&[c.r, c.g, c.b, 0]);
        }
        self.send_packet(device_id, PACKET_UPDATE_ZONE_LEDS, &pkt)
    }
}

/// Parses OpenRGB ControllerData binary layout to locate `"Direct"` mode bytes accurately.
fn extract_direct_mode_bytes(data: &[u8]) -> Option<(u32, Vec<u8>)> {
    if data.len() < 8 {
        return None;
    }
    let mut off = 8; // skip data_size + controller_type
    // 5 length-prefixed UTF-8 strings: name, vendor, description, version, serial, location? (OpenRGB: name, description, version, serial, location)
    for _ in 0..5 {
        if off + 2 > data.len() {
            return None;
        }
        let slen = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
        off = off.checked_add(2 + slen)?;
    }
    if off + 6 > data.len() {
        return None;
    }
    let num_modes = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
    off += 6; // skip num_modes (u16) + active_mode (u32)

    for idx in 0..num_modes {
        let start = off;
        if off + 2 > data.len() {
            return None;
        }
        let name_len = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
        off += 2;
        if off + name_len > data.len() {
            return None;
        }
        let name_bytes = &data[off..off + name_len];
        let name = String::from_utf8_lossy(name_bytes).trim_end_matches('\0').to_string();
        off += name_len;

        // 9 x u32 fields (mode_value..color_mode) + u16 num_colors
        off = off.checked_add(36)?;
        if off + 2 > data.len() {
            return None;
        }
        let num_colors = u16::from_le_bytes(data[off..off + 2].try_into().ok()?) as usize;
        off = off.checked_add(2 + num_colors * 4)?;
        if off > data.len() {
            return None;
        }
        if name.eq_ignore_ascii_case("Direct") {
            return Some((idx as u32, data[start..off].to_vec()));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zone_layout_and_descriptors_preserved() {
        assert_eq!(DEFAULT_ZONES.len(), 17);
        assert_eq!(DEFAULT_ZONES[KEYBOARD_ZONE].led_count, 126);
        let desc = default_zone_descriptors(true, true, true, true);
        assert_eq!(desc.len(), 17);
        assert_eq!(desc[5].target, "direct_hid");
        assert_eq!(desc[16].device_type, "keyboard");
    }
}
