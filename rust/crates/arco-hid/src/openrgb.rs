use anyhow::{anyhow, Result};
use arco_core::{Color, DynamicZoneDescriptor};
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};

pub const MAGIC: &[u8; 4] = b"ORGB";
pub const PACKET_REQUEST_CONTROLLER_COUNT: u32 = 0;
pub const PACKET_REQUEST_CONTROLLER_DATA: u32 = 1;
pub const PACKET_REQUEST_PROTOCOL_VERSION: u32 = 40;
pub const PACKET_SET_CLIENT_NAME: u32 = 50;
pub const PACKET_RESIZE_ZONE: u32 = 1000;
pub const PACKET_UPDATE_LEDS: u32 = 1050;
pub const PACKET_UPDATE_ZONE_LEDS: u32 = 1051;
pub const PACKET_SET_CUSTOM_MODE: u32 = 1100;
pub const PACKET_UPDATE_MODE: u32 = 1101;

pub const OPENRGB_MATRIX_INVALID: u32 = 0xFFFF_FFFF;
pub const HOST_AURA_DEVICE: usize = 4;
pub const KEYBOARD_ZONE: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenRgbDeviceType {
    Motherboard = 0,
    Gpu = 1,
    Cooler = 2,
    LedStrip = 3,
    Keyboard = 4,
    Mouse = 5,
    Mousemat = 6,
    Headset = 7,
    Headstand = 8,
    Gamepad = 9,
    Light = 10,
    Speaker = 11,
    Dram = 12,
    Unknown = 13,
}

impl OpenRgbDeviceType {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Motherboard,
            1 => Self::Gpu,
            2 => Self::Cooler,
            3 => Self::LedStrip,
            4 => Self::Keyboard,
            5 => Self::Mouse,
            6 => Self::Mousemat,
            7 => Self::Headset,
            8 => Self::Headstand,
            9 => Self::Gamepad,
            10 => Self::Light,
            11 => Self::Speaker,
            12 => Self::Dram,
            _ => Self::Unknown,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenRgbZoneType {
    Single = 0,
    Linear = 1,
    Matrix = 2,
}

impl OpenRgbZoneType {
    pub fn from_u32(v: u32) -> Self {
        match v {
            0 => Self::Single,
            1 => Self::Linear,
            _ => Self::Matrix,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenRgbZoneMeta {
    pub name: String,
    pub zone_type: OpenRgbZoneType,
    pub leds_count: u32,
    pub matrix_height: u32,
    pub matrix_width: u32,
    #[serde(skip_serializing)]
    pub matrix_map: Vec<u32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenRgbDeviceMeta {
    pub device_id: u32,
    pub device_type: OpenRgbDeviceType,
    pub name: String,
    pub vendor: String,
    pub led_count: usize,
    pub zones: Vec<OpenRgbZoneMeta>,
    pub has_direct_mode: bool,
}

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
    consecutive_failures: AtomicU32,
    protocol_version: Mutex<u32>,
    discovered: Mutex<Vec<OpenRgbDeviceMeta>>,
    on_connect: Mutex<Option<Arc<dyn Fn(&mut OpenRgbStream) -> Result<()> + Send + Sync>>>,
}

pub struct OpenRgbClient {
    inner: Arc<OpenRgbInner>,
}

pub struct OpenRgbStream<'a> {
    stream: &'a mut TcpStream,
    protocol_version: u32,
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

    let mut wrapper = OpenRgbStream { stream: &mut tcp, protocol_version: 0 };
    let mut name_payload = inner.client_name.as_bytes().to_vec();
    name_payload.push(0);
    if wrapper.send_packet(0, PACKET_SET_CLIENT_NAME, &name_payload).is_err() {
        return false;
    }
    // Negotiate protocol version (try v3, fall back gracefully to v0)
    let proto_ver = wrapper.negotiate_protocol_version(3).unwrap_or(0);
    wrapper.protocol_version = proto_ver;
    *inner.protocol_version.lock().unwrap() = proto_ver;

    let mut devices = Vec::new();
    if let Ok(cnt) = wrapper.controller_count() {
        for id in 0..cnt {
            if let Ok(meta) = wrapper.request_controller_meta(id) {
                devices.push(meta);
            }
        }
    }
    *inner.discovered.lock().unwrap() = devices;

    let cb_opt = inner.on_connect.lock().unwrap().clone();
    if let Some(cb) = cb_opt {
        let _ = cb(&mut wrapper);
    }
    *inner.stream.lock().unwrap() = Some(tcp);
    inner.consecutive_failures.store(0, Ordering::Relaxed);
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
                consecutive_failures: AtomicU32::new(0),
                protocol_version: Mutex::new(0),
                discovered: Mutex::new(Vec::new()),
                on_connect: Mutex::new(None),
            }),
        }
    }

    pub fn addr(&self) -> &str {
        &self.inner.addr
    }

    pub fn protocol_version(&self) -> u32 {
        *self.inner.protocol_version.lock().unwrap()
    }

    pub fn discovered_devices(&self) -> Vec<OpenRgbDeviceMeta> {
        self.inner.discovered.lock().unwrap().clone()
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
                let fails = self.inner.consecutive_failures.load(Ordering::Relaxed);
                let backoff_secs = (5u64 << fails.min(4)).min(60);
                if prev.elapsed() < Duration::from_secs(backoff_secs) {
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
                if !connect_once(&inner, Duration::from_millis(180)) {
                    let prev = inner.consecutive_failures.load(Ordering::Relaxed);
                    inner.consecutive_failures.store(prev.saturating_add(1).min(6), Ordering::Relaxed);
                }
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
        let proto = self.protocol_version();
        let mut guard = self.inner.stream.lock().unwrap();
        let Some(tcp) = guard.as_mut() else {
            return Err(anyhow!("openrgb stream lost"));
        };
        let mut s = OpenRgbStream { stream: tcp, protocol_version: proto };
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
        let proto = self.protocol_version();
        let mut guard = self.inner.stream.lock().unwrap();
        let Some(tcp) = guard.as_mut() else {
            return Err(anyhow!("openrgb stream lost"));
        };
        let mut s = OpenRgbStream { stream: tcp, protocol_version: proto };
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
        let proto = self.protocol_version();
        let mut guard = self.inner.stream.lock().unwrap();
        let Some(tcp) = guard.as_mut() else {
            return Err(anyhow!("openrgb stream lost"));
        };
        let mut s = OpenRgbStream { stream: tcp, protocol_version: proto };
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

    pub fn negotiate_protocol_version(&mut self, max_ver: u32) -> Result<u32> {
        let prev_timeout = self.stream.read_timeout().ok().flatten();
        let _ = self.stream.set_read_timeout(Some(Duration::from_millis(200)));
        let res = (|| {
            self.send_packet(0, PACKET_REQUEST_PROTOCOL_VERSION, &max_ver.to_le_bytes())?;
            let (_, pkt_id, body) = self.read_packet()?;
            if pkt_id == PACKET_REQUEST_PROTOCOL_VERSION && body.len() >= 4 {
                let server_ver = u32::from_le_bytes(body[0..4].try_into()?);
                Ok(server_ver.min(max_ver))
            } else {
                Ok(0)
            }
        })();
        let _ = self.stream.set_read_timeout(prev_timeout);
        res
    }

    pub fn request_controller_data(&mut self, device_id: u32) -> Result<Vec<u8>> {
        if self.protocol_version >= 1 {
            self.send_packet(
                device_id,
                PACKET_REQUEST_CONTROLLER_DATA,
                &self.protocol_version.to_le_bytes(),
            )?;
        } else {
            self.send_packet(device_id, PACKET_REQUEST_CONTROLLER_DATA, &[])?;
        }
        let (_, _, body) = self.read_packet()?;
        Ok(body)
    }

    pub fn request_controller_meta(&mut self, device_id: u32) -> Result<OpenRgbDeviceMeta> {
        let body = self.request_controller_data(device_id)?;
        parse_controller_data(device_id, self.protocol_version, &body)
            .ok_or_else(|| anyhow!("failed to parse OpenRGB ControllerData for device {device_id}"))
    }

    pub fn apply_direct_mode(&mut self, device_id: u32) -> Result<()> {
        let body = self.request_controller_data(device_id)?;
        if let Some((mode_idx, mode_bytes)) = extract_direct_mode_bytes(&body, self.protocol_version) {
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

fn read_u16_le(data: &[u8], off: &mut usize) -> Option<u16> {
    if *off + 2 > data.len() {
        return None;
    }
    let v = u16::from_le_bytes(data[*off..*off + 2].try_into().ok()?);
    *off += 2;
    Some(v)
}

fn read_u32_le(data: &[u8], off: &mut usize) -> Option<u32> {
    if *off + 4 > data.len() {
        return None;
    }
    let v = u32::from_le_bytes(data[*off..*off + 4].try_into().ok()?);
    *off += 4;
    Some(v)
}

fn read_orgb_string(data: &[u8], off: &mut usize) -> Option<String> {
    let slen = read_u16_le(data, off)? as usize;
    if *off + slen > data.len() {
        return None;
    }
    let s = String::from_utf8_lossy(&data[*off..*off + slen])
        .trim_end_matches('\0')
        .to_string();
    *off += slen;
    Some(s)
}

/// Parses OpenRGB ControllerData binary layout across protocol v0, v1, v2, and v3+.
/// Returns metadata including zones, 2D matrix maps, total LED count, and Direct mode availability.
pub fn parse_controller_data(device_id: u32, protocol_ver: u32, data: &[u8]) -> Option<OpenRgbDeviceMeta> {
    let mut off = 0usize;
    let _data_size = read_u32_le(data, &mut off)?;
    let device_type = OpenRgbDeviceType::from_u32(read_u32_le(data, &mut off)?);
    let name = read_orgb_string(data, &mut off)?;
    let vendor = if protocol_ver >= 1 {
        read_orgb_string(data, &mut off)?
    } else {
        String::new()
    };
    let _description = read_orgb_string(data, &mut off)?;
    let _version = read_orgb_string(data, &mut off)?;
    let _serial = read_orgb_string(data, &mut off)?;
    let _location = read_orgb_string(data, &mut off)?;

    let num_modes = read_u16_le(data, &mut off)? as usize;
    let _active_mode = read_u32_le(data, &mut off)?;
    let mode_fixed_u32s = if protocol_ver >= 3 { 12 } else { 9 };
    let mut has_direct_mode = false;
    for _ in 0..num_modes {
        let mname = read_orgb_string(data, &mut off)?;
        off = off.checked_add(mode_fixed_u32s * 4)?;
        let num_colors = read_u16_le(data, &mut off)? as usize;
        off = off.checked_add(num_colors * 4)?;
        if off > data.len() {
            return None;
        }
        if mname.eq_ignore_ascii_case("Direct") {
            has_direct_mode = true;
        }
    }

    let num_zones = read_u16_le(data, &mut off)? as usize;
    let mut zones = Vec::with_capacity(num_zones);
    let mut zone_led_total = 0usize;
    for _ in 0..num_zones {
        let zname = read_orgb_string(data, &mut off)?;
        let ztype = OpenRgbZoneType::from_u32(read_u32_le(data, &mut off)?);
        let _leds_min = read_u32_le(data, &mut off)?;
        let _leds_max = read_u32_le(data, &mut off)?;
        let leds_count = read_u32_le(data, &mut off)?;
        zone_led_total = zone_led_total.saturating_add(leds_count as usize);

        let matrix_len = read_u16_le(data, &mut off)? as usize;
        let (matrix_height, matrix_width, matrix_map) = if matrix_len > 0 {
            let mh = read_u32_le(data, &mut off)?;
            let mw = read_u32_le(data, &mut off)?;
            let map_count = (mh as usize).checked_mul(mw as usize)?;
            let mut m = Vec::with_capacity(map_count.min(4096));
            for _ in 0..map_count {
                m.push(read_u32_le(data, &mut off)?);
            }
            (mh, mw, m)
        } else {
            (0, 0, Vec::new())
        };
        zones.push(OpenRgbZoneMeta {
            name: zname,
            zone_type: ztype,
            leds_count,
            matrix_height,
            matrix_width,
            matrix_map,
        });
    }

    let led_count = if let Some(nleds) = read_u16_le(data, &mut off) {
        (nleds as usize).max(zone_led_total)
    } else {
        zone_led_total
    };

    Some(OpenRgbDeviceMeta {
        device_id,
        device_type,
        name,
        vendor,
        led_count,
        zones,
        has_direct_mode,
    })
}

/// Parses OpenRGB ControllerData binary layout to locate `"Direct"` mode bytes accurately.
fn extract_direct_mode_bytes(data: &[u8], protocol_ver: u32) -> Option<(u32, Vec<u8>)> {
    let mut off = 8; // skip data_size + controller_type
    let str_count = if protocol_ver >= 1 { 6 } else { 5 };
    for _ in 0..str_count {
        let _ = read_orgb_string(data, &mut off)?;
    }
    let num_modes = read_u16_le(data, &mut off)? as usize;
    let _active_mode = read_u32_le(data, &mut off)?;
    let mode_fixed_u32s = if protocol_ver >= 3 { 12 } else { 9 };

    for idx in 0..num_modes {
        let start = off;
        let name = read_orgb_string(data, &mut off)?;
        off = off.checked_add(mode_fixed_u32s * 4)?;
        let num_colors = read_u16_le(data, &mut off)? as usize;
        off = off.checked_add(num_colors * 4)?;
        if off > data.len() {
            return None;
        }
        if name.eq_ignore_ascii_case("Direct") {
            return Some((idx as u32, data[start..off].to_vec()));
        }
    }
    None
}

/// Maps the canonical 21x6 keyboard matrix onto any OpenRGB device (2D matrix maps,
/// linear LED strips, mice, RAM, headsets, or single-zone hardware).
pub fn map_keyboard_21x6_to_openrgb_device(dev: &OpenRgbDeviceMeta, kbd_21x6: &[Color]) -> Vec<Color> {
    let n = dev.led_count;
    if n == 0 || kbd_21x6.is_empty() {
        return Vec::new();
    }
    let mut out = vec![Color::BLACK; n];
    let mut written = vec![false; n];
    let src_rows = 6usize;
    let src_cols = 21usize;

    let sample_rc = |r: usize, c: usize| -> Color {
        let idx = r.min(src_rows - 1) * src_cols + c.min(src_cols - 1);
        kbd_21x6.get(idx).copied().unwrap_or(Color::BLACK)
    };

    // Horizontal average strip (21 cols) for linear/single fallback zones.
    let strip21: [Color; 21] = std::array::from_fn(|c| {
        let (mut sr, mut sg, mut sb, mut cnt) = (0u32, 0u32, 0u32, 0u32);
        for r in 0..src_rows {
            let idx = r * src_cols + c;
            if let Some(px) = kbd_21x6.get(idx) {
                sr += px.r as u32;
                sg += px.g as u32;
                sb += px.b as u32;
                cnt += 1;
            }
        }
        if cnt == 0 {
            Color::BLACK
        } else {
            Color::new((sr / cnt) as u8, (sg / cnt) as u8, (sb / cnt) as u8)
        }
    });

    let mut zone_led_offset = 0usize;
    for z in &dev.zones {
        if z.matrix_height > 0 && z.matrix_width > 0 && !z.matrix_map.is_empty() {
            let h = z.matrix_height as usize;
            let w = z.matrix_width as usize;
            for r in 0..h {
                let sr = if h <= 1 {
                    0
                } else {
                    ((r as f64 / (h - 1) as f64) * (src_rows - 1) as f64).round() as usize
                };
                for c in 0..w {
                    let sc = if w <= 1 {
                        0
                    } else {
                        ((c as f64 / (w - 1) as f64) * (src_cols - 1) as f64).round() as usize
                    };
                    if let Some(&led_id) = z.matrix_map.get(r * w + c) {
                        if led_id != OPENRGB_MATRIX_INVALID && (led_id as usize) < n {
                            out[led_id as usize] = sample_rc(sr, sc);
                            written[led_id as usize] = true;
                        }
                    }
                }
            }
        } else {
            let cnt = z.leds_count as usize;
            for i in 0..cnt {
                let li = zone_led_offset + i;
                if li >= n {
                    break;
                }
                if !written[li] {
                    let pos = if cnt <= 1 {
                        10.0
                    } else {
                        (i as f64 / (cnt - 1) as f64) * 20.0
                    };
                    let i0 = pos.floor() as usize;
                    let i1 = (i0 + 1).min(20);
                    out[li] = strip21[i0].blend(strip21[i1], pos - i0 as f64);
                    written[li] = true;
                }
            }
        }
        zone_led_offset = zone_led_offset.saturating_add(z.leds_count as usize);
    }

    for i in 0..n {
        if !written[i] {
            let pos = if n <= 1 {
                10.0
            } else {
                (i as f64 / (n - 1) as f64) * 20.0
            };
            let i0 = pos.floor() as usize;
            let i1 = (i0 + 1).min(20);
            out[i] = strip21[i0].blend(strip21[i1], pos - i0 as f64);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_str(buf: &mut Vec<u8>, s: &str) {
        let b = s.as_bytes();
        let len = (b.len() + 1) as u16;
        buf.extend_from_slice(&len.to_le_bytes());
        buf.extend_from_slice(b);
        buf.push(0);
    }

    #[test]
    fn zone_layout_and_descriptors_preserved() {
        assert_eq!(DEFAULT_ZONES.len(), 17);
        assert_eq!(DEFAULT_ZONES[KEYBOARD_ZONE].led_count, 126);
        let desc = default_zone_descriptors(true, true, true, true);
        assert_eq!(desc.len(), 17);
        assert_eq!(desc[5].target, "direct_hid");
        assert_eq!(desc[16].device_type, "keyboard");
    }

    #[test]
    fn parse_v3_controller_data_and_map_matrix_keyboard() {
        let mut pkt = Vec::new();
        pkt.extend_from_slice(&0u32.to_le_bytes()); // data_size placeholder
        pkt.extend_from_slice(&(OpenRgbDeviceType::Keyboard as u32).to_le_bytes());
        push_str(&mut pkt, "Mock TKL");
        push_str(&mut pkt, "Acme");
        push_str(&mut pkt, "Test RGB Keyboard");
        push_str(&mut pkt, "1.0");
        push_str(&mut pkt, "SER123");
        push_str(&mut pkt, "HID:/dev/test");

        // 1 mode: Direct (v3 has 12 u32 fields)
        pkt.extend_from_slice(&1u16.to_le_bytes());
        pkt.extend_from_slice(&0u32.to_le_bytes());
        push_str(&mut pkt, "Direct");
        for _ in 0..12 {
            pkt.extend_from_slice(&0u32.to_le_bytes());
        }
        pkt.extend_from_slice(&0u16.to_le_bytes());

        // 1 zone: 6x17 matrix with 2 active LEDs mapped at corners
        pkt.extend_from_slice(&1u16.to_le_bytes());
        push_str(&mut pkt, "Keyboard");
        pkt.extend_from_slice(&(OpenRgbZoneType::Matrix as u32).to_le_bytes());
        pkt.extend_from_slice(&102u32.to_le_bytes());
        pkt.extend_from_slice(&102u32.to_le_bytes());
        pkt.extend_from_slice(&102u32.to_le_bytes());
        let map_bytes = (4 + 4 + 6 * 17 * 4) as u16;
        pkt.extend_from_slice(&map_bytes.to_le_bytes());
        pkt.extend_from_slice(&6u32.to_le_bytes());
        pkt.extend_from_slice(&17u32.to_le_bytes());
        for r in 0..6u32 {
            for c in 0..17u32 {
                let idx = if r == 0 && c == 0 {
                    0
                } else if r == 5 && c == 16 {
                    101
                } else {
                    OPENRGB_MATRIX_INVALID
                };
                pkt.extend_from_slice(&idx.to_le_bytes());
            }
        }
        pkt.extend_from_slice(&102u16.to_le_bytes()); // num_leds

        let meta = parse_controller_data(0, 3, &pkt).expect("valid v3 controller data");
        assert_eq!(meta.name, "Mock TKL");
        assert_eq!(meta.vendor, "Acme");
        assert_eq!(meta.device_type, OpenRgbDeviceType::Keyboard);
        assert!(meta.has_direct_mode);
        assert_eq!(meta.led_count, 102);
        assert!(extract_direct_mode_bytes(&pkt, 3).is_some());

        let mut kbd = vec![Color::new(10, 20, 30); 126];
        kbd[0] = Color::new(255, 0, 0);
        kbd[5 * 21 + 20] = Color::new(0, 255, 128);
        let mapped = map_keyboard_21x6_to_openrgb_device(&meta, &kbd);
        assert_eq!(mapped.len(), 102);
        assert_eq!(mapped[0], Color::new(255, 0, 0));
        assert_eq!(mapped[101], Color::new(0, 255, 128));
    }
}
