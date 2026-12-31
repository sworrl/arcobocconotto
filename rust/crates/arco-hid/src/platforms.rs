use anyhow::{anyhow, Result};
use arco_core::{Color, NetworkLedTarget, PlatformIntegrationsConfig};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::keyboards::{
    discover_all_hid_platforms, DetectedHidDevice, LinuxSysfsKeyboardDriver, QmkOpenRgbDriver,
    WootingHidDriver,
};
use crate::openrgb::{map_keyboard_21x6_to_openrgb_device, OpenRgbClient, OpenRgbDeviceMeta};

pub const RAZER_CHROMA_PORT: u16 = 54235;
pub const WLED_DRGB_PORT: u16 = 21324;
pub const DDP_PORT: u16 = 4048;
pub const ARTNET_PORT: u16 = 6454;

#[derive(Debug, Clone, Default, Deserialize)]
pub struct PlatformConfigPatch {
    pub openrgb_servers: Option<Vec<String>>,
    pub wooting_hid_enabled: Option<bool>,
    pub qmk_openrgb_hid_enabled: Option<bool>,
    pub linux_sysfs_kbd_enabled: Option<bool>,
    pub razer_chroma_sdk_enabled: Option<bool>,
    pub steelseries_gamesense_enabled: Option<bool>,
    pub network_targets: Option<Vec<NetworkLedTarget>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct OpenRgbServerStatus {
    pub addr: String,
    pub connected: bool,
    pub protocol_version: u32,
    pub devices: Vec<OpenRgbDeviceMeta>,
}

#[derive(Debug, Clone, Serialize)]
pub struct EcosystemSinkStatus {
    pub enabled: bool,
    pub connected: bool,
    pub detail: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PlatformHubStatus {
    pub config: PlatformIntegrationsConfig,
    pub wooting: Option<DetectedHidDevice>,
    pub qmk_openrgb: Option<DetectedHidDevice>,
    pub linux_sysfs: Option<DetectedHidDevice>,
    pub lamparray_devices: Vec<DetectedHidDevice>,
    pub openrgb_servers: Vec<OpenRgbServerStatus>,
    pub razer_chroma: EcosystemSinkStatus,
    pub steelseries_gamesense: EcosystemSinkStatus,
    pub network_sent_frames: u64,
    pub last_rescan_age_ms: u64,
}

#[derive(Clone)]
struct PlatformFrame {
    kbd: Vec<Color>,
    ambient: Vec<Color>,
    exhaust: Vec<Color>,
    ram: Vec<Color>,
}

struct SharedState {
    config: PlatformIntegrationsConfig,
    wooting: Option<DetectedHidDevice>,
    qmk_openrgb: Option<DetectedHidDevice>,
    linux_sysfs: Option<DetectedHidDevice>,
    lamparray_devices: Vec<DetectedHidDevice>,
    openrgb_servers: Vec<OpenRgbServerStatus>,
    razer_chroma: EcosystemSinkStatus,
    steelseries_gamesense: EcosystemSinkStatus,
    network_sent_frames: u64,
    last_rescan: Instant,
    rescan_requested: bool,
    config_dirty: bool,
}

impl Default for SharedState {
    fn default() -> Self {
        let cfg = PlatformIntegrationsConfig::load();
        Self {
            razer_chroma: EcosystemSinkStatus {
                enabled: cfg.razer_chroma_sdk_enabled,
                connected: false,
                detail: if cfg.razer_chroma_sdk_enabled {
                    "Waiting for Razer Synapse Chroma SDK".to_string()
                } else {
                    "Disabled (using direct HID when available)".to_string()
                },
            },
            steelseries_gamesense: EcosystemSinkStatus {
                enabled: cfg.steelseries_gamesense_enabled,
                connected: false,
                detail: "Waiting for SteelSeries GG coreProps.json".to_string(),
            },
            config: cfg,
            wooting: None,
            qmk_openrgb: None,
            linux_sysfs: None,
            lamparray_devices: Vec::new(),
            openrgb_servers: Vec::new(),
            network_sent_frames: 0,
            last_rescan: Instant::now() - Duration::from_secs(60),
            rescan_requested: true,
            config_dirty: true,
        }
    }
}

struct HubHandle {
    state: Mutex<SharedState>,
    frame_slot: (Mutex<Option<PlatformFrame>>, Condvar),
    started: AtomicBool,
    has_active_sinks: AtomicBool,
}

static HUB: LazyLock<Arc<HubHandle>> = LazyLock::new(|| {
    Arc::new(HubHandle {
        state: Mutex::new(SharedState::default()),
        frame_slot: (Mutex::new(None), Condvar::new()),
        started: AtomicBool::new(false),
        has_active_sinks: AtomicBool::new(false),
    })
});

fn rgb_to_bgr_u32(c: Color) -> u32 {
    (c.r as u32) | ((c.g as u32) << 8) | ((c.b as u32) << 16)
}

/// Encodes the 21x6 matrix into Razer Chroma REST API `CHROMA_CUSTOM2` JSON format:
/// `color` is 8x24 BGR integers and `key` is 6x22 BGR integers OR'd with `0x01000000`.
pub fn encode_razer_chroma_custom2(kbd_21x6: &[Color]) -> Value {
    let sample = |r: usize, c: usize, max_r: usize, max_c: usize| -> Color {
        let sr = ((r as f64 / max_r.max(1) as f64) * 5.0).round().clamp(0.0, 5.0) as usize;
        let sc = ((c as f64 / max_c.max(1) as f64) * 20.0).round().clamp(0.0, 20.0) as usize;
        kbd_21x6.get(sr * 21 + sc).copied().unwrap_or(Color::BLACK)
    };
    let color_grid: Vec<Vec<u32>> = (0..8)
        .map(|r| {
            (0..24)
                .map(|c| rgb_to_bgr_u32(sample(r, c, 7, 23)))
                .collect()
        })
        .collect();
    let key_grid: Vec<Vec<u32>> = (0..6)
        .map(|r| {
            (0..22)
                .map(|c| {
                    let bgr = rgb_to_bgr_u32(sample(r, c, 5, 21));
                    0x0100_0000 | bgr
                })
                .collect()
        })
        .collect();
    json!({
        "effect": "CHROMA_CUSTOM2",
        "param": {
            "color": color_grid,
            "key": key_grid
        }
    })
}

/// Encodes the 21x6 matrix into SteelSeries GameSense 132-element (22x6) RGB bitmap array.
pub fn encode_steelseries_bitmap_22x6(kbd_21x6: &[Color]) -> Vec<[u8; 3]> {
    let mut out = Vec::with_capacity(132);
    for r in 0..6usize {
        for c in 0..22usize {
            let sc = c.min(20);
            let px = kbd_21x6.get(r * 21 + sc).copied().unwrap_or(Color::BLACK);
            out.push([px.r, px.g, px.b]);
        }
    }
    out
}

/// Encodes colors as WLED UDP Realtime DRGB packet (port 21324, protocol byte `2`).
pub fn encode_wled_drgb(colors: &[Color], timeout_sec: u8) -> Vec<u8> {
    let n = colors.len().min(490);
    let mut pkt = Vec::with_capacity(2 + n * 3);
    pkt.push(2u8); // DRGB
    pkt.push(timeout_sec);
    for c in &colors[..n] {
        pkt.push(c.r);
        pkt.push(c.g);
        pkt.push(c.b);
    }
    pkt
}

/// Encodes colors into Distributed Display Protocol (DDP) UDP packets (port 4048).
/// Chunks at 480 RGB LEDs (1440 bytes) per datagram; sets PUSH flag `0x01` on final packet.
pub fn encode_ddp_packets(colors: &[Color], seq: u8) -> Vec<Vec<u8>> {
    const MAX_LEDS_PER_PKT: usize = 480;
    if colors.is_empty() {
        return Vec::new();
    }
    let chunks = colors.len().div_ceil(MAX_LEDS_PER_PKT);
    let mut out = Vec::with_capacity(chunks);
    for (ci, slice) in colors.chunks(MAX_LEDS_PER_PKT).enumerate() {
        let is_last = ci + 1 == chunks;
        let offset_bytes = (ci * MAX_LEDS_PER_PKT * 3) as u32;
        let len_bytes = (slice.len() * 3) as u16;
        let mut pkt = Vec::with_capacity(10 + slice.len() * 3);
        pkt.push(if is_last { 0x41 } else { 0x40 }); // VER1 + optional PUSH
        pkt.push(seq & 0x0F);
        pkt.push(0x01); // RGB data type
        pkt.push(0x01); // destination ID
        pkt.extend_from_slice(&offset_bytes.to_be_bytes());
        pkt.extend_from_slice(&len_bytes.to_be_bytes());
        for c in slice {
            pkt.push(c.r);
            pkt.push(c.g);
            pkt.push(c.b);
        }
        out.push(pkt);
    }
    out
}

/// Encodes colors into Art-Net 4 `OpOutput` (0x5000) DMX UDP packets (port 6454).
/// Chunks at 170 RGB LEDs (510 DMX channels) per universe.
pub fn encode_artnet_packets(colors: &[Color], base_universe: u16, seq: u8) -> Vec<Vec<u8>> {
    const MAX_LEDS_PER_UNI: usize = 170;
    if colors.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(colors.len().div_ceil(MAX_LEDS_PER_UNI));
    for (ui, slice) in colors.chunks(MAX_LEDS_PER_UNI).enumerate() {
        let uni = base_universe.wrapping_add(ui as u16);
        let dmx_len = (slice.len() * 3) as u16;
        let mut pkt = Vec::with_capacity(18 + slice.len() * 3);
        pkt.extend_from_slice(b"Art-Net\0");
        pkt.extend_from_slice(&[0x00, 0x50]); // OpOutput little-endian (0x5000)
        pkt.extend_from_slice(&[0x00, 14]); // ProtVer 14 big-endian
        pkt.push(seq);
        pkt.push(0x00); // physical
        pkt.extend_from_slice(&uni.to_le_bytes());
        pkt.extend_from_slice(&dmx_len.to_be_bytes());
        for c in slice {
            pkt.push(c.r);
            pkt.push(c.g);
            pkt.push(c.b);
        }
        out.push(pkt);
    }
    out
}

fn resample_strip(src: &[Color], target_len: usize) -> Vec<Color> {
    if target_len == 0 {
        return Vec::new();
    }
    if src.is_empty() {
        return vec![Color::BLACK; target_len];
    }
    if src.len() == 1 {
        return vec![src[0]; target_len];
    }
    let max_src = (src.len() - 1) as f64;
    let max_dst = target_len.saturating_sub(1).max(1) as f64;
    (0..target_len)
        .map(|i| {
            let pos = (i as f64 / max_dst) * max_src;
            let lo = pos.floor() as usize;
            let hi = (lo + 1).min(src.len() - 1);
            src[lo].blend(src[hi], pos - lo as f64)
        })
        .collect()
}

fn strip_from_21x6(kbd: &[Color]) -> Vec<Color> {
    if kbd.is_empty() {
        return Vec::new();
    }
    (0..21usize)
        .map(|c| {
            let (mut sr, mut sg, mut sb, mut cnt) = (0u32, 0u32, 0u32, 0u32);
            for r in 0..6usize {
                if let Some(px) = kbd.get(r * 21 + c) {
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
        })
        .collect()
}

fn http_localhost_json(addr: &str, method: &str, path: &str, body: Option<&str>) -> Result<(u16, String)> {
    let sock_addr: SocketAddr = addr
        .parse()
        .or_else(|_| {
            addr.to_socket_addrs()?
                .next()
                .ok_or_else(|| anyhow!("failed to resolve {addr}"))
        })?;
    let mut tcp = TcpStream::connect_timeout(&sock_addr, Duration::from_millis(80))?;
    let _ = tcp.set_nodelay(true);
    let _ = tcp.set_read_timeout(Some(Duration::from_millis(180)));
    let _ = tcp.set_write_timeout(Some(Duration::from_millis(180)));

    let payload = body.unwrap_or("");
    let req = if body.is_some() {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
            payload.len()
        )
    } else {
        format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n")
    };
    tcp.write_all(req.as_bytes())?;

    let mut raw = Vec::new();
    let _ = tcp.read_to_end(&mut raw);
    let text = String::from_utf8_lossy(&raw).to_string();
    let status = text
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let body_part = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .unwrap_or_default();
    Ok((status, body_part))
}

struct RazerChromaSink {
    session_path: Option<String>,
    last_attempt: Instant,
    last_heartbeat: Instant,
    last_send: Instant,
}

impl RazerChromaSink {
    fn new() -> Self {
        let old = Instant::now() - Duration::from_secs(60);
        Self {
            session_path: None,
            last_attempt: old,
            last_heartbeat: old,
            last_send: old,
        }
    }

    fn disconnect(&mut self) {
        if let Some(path) = self.session_path.take() {
            let _ = http_localhost_json(&format!("127.0.0.1:{RAZER_CHROMA_PORT}"), "DELETE", &path, None);
        }
    }

    fn send(&mut self, kbd: &[Color], enabled: bool) -> EcosystemSinkStatus {
        if !enabled {
            self.disconnect();
            return EcosystemSinkStatus {
                enabled: false,
                connected: false,
                detail: "Disabled (using direct HID when available)".to_string(),
            };
        }
        let addr = format!("127.0.0.1:{RAZER_CHROMA_PORT}");
        if self.session_path.is_none() {
            if self.last_attempt.elapsed() < Duration::from_secs(8) {
                return EcosystemSinkStatus {
                    enabled: true,
                    connected: false,
                    detail: "Waiting for Razer Chroma SDK on :54235".to_string(),
                };
            }
            self.last_attempt = Instant::now();
            let init_body = json!({
                "title": "arcobocconotto",
                "description": "Multi-device RGB lighting daemon",
                "author": { "name": "arcobocconotto", "contact": "https://github.com/sworrl/arcobocconotto" },
                "device_supported": ["keyboard"],
                "category": "application"
            })
            .to_string();
            match http_localhost_json(&addr, "POST", "/razer/chromasdk", Some(&init_body)) {
                Ok((200, resp)) => {
                    let parsed = serde_json::from_str::<Value>(&resp).ok();
                    let uri = parsed
                        .as_ref()
                        .and_then(|v| v.get("uri"))
                        .and_then(|u| u.as_str())
                        .unwrap_or("");
                    if let Some(idx) = uri.find("/chromasdk") {
                        self.session_path = Some(uri[idx..].to_string());
                        self.last_heartbeat = Instant::now();
                    }
                }
                _ => {
                    return EcosystemSinkStatus {
                        enabled: true,
                        connected: false,
                        detail: "Razer Chroma SDK not reachable on :54235".to_string(),
                    };
                }
            }
        }
        let Some(ref path) = self.session_path.clone() else {
            return EcosystemSinkStatus {
                enabled: true,
                connected: false,
                detail: "Chroma session init failed".to_string(),
            };
        };
        if self.last_heartbeat.elapsed() >= Duration::from_secs(8) {
            if http_localhost_json(&addr, "PUT", &format!("{path}/heartbeat"), Some("{}")).is_err() {
                self.session_path = None;
                return EcosystemSinkStatus {
                    enabled: true,
                    connected: false,
                    detail: "Chroma heartbeat lost".to_string(),
                };
            }
            self.last_heartbeat = Instant::now();
        }
        if self.last_send.elapsed() >= Duration::from_millis(33) {
            let payload = encode_razer_chroma_custom2(kbd).to_string();
            match http_localhost_json(&addr, "PUT", &format!("{path}/keyboard"), Some(&payload)) {
                Ok((200, _)) => self.last_send = Instant::now(),
                _ => {
                    self.session_path = None;
                    return EcosystemSinkStatus {
                        enabled: true,
                        connected: false,
                        detail: "Chroma frame send failed".to_string(),
                    };
                }
            }
        }
        EcosystemSinkStatus {
            enabled: true,
            connected: true,
            detail: "Streaming CHROMA_CUSTOM2 (6x22 + 8x24)".to_string(),
        }
    }
}

impl Drop for RazerChromaSink {
    fn drop(&mut self) {
        self.disconnect();
    }
}

struct SteelSeriesSink {
    addr: Option<String>,
    bound: bool,
    last_attempt: Instant,
    last_heartbeat: Instant,
    last_send: Instant,
}

impl SteelSeriesSink {
    fn new() -> Self {
        let old = Instant::now() - Duration::from_secs(60);
        Self {
            addr: None,
            bound: false,
            last_attempt: old,
            last_heartbeat: old,
            last_send: old,
        }
    }

    fn read_core_props_addr() -> Option<String> {
        let candidates: &[&str] = if cfg!(windows) {
            &[
                r"C:\ProgramData\SteelSeries\SteelSeries Engine 3\coreProps.json",
                r"C:\ProgramData\SteelSeries\GG\coreProps.json",
            ]
        } else if cfg!(target_os = "macos") {
            &["/Library/Application Support/SteelSeries/SteelSeries Engine 3/coreProps.json"]
        } else {
            &[]
        };
        for path in candidates {
            if let Ok(raw) = std::fs::read_to_string(path) {
                if let Ok(v) = serde_json::from_str::<Value>(&raw) {
                    if let Some(a) = v.get("address").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                        return Some(a.to_string());
                    }
                }
            }
        }
        None
    }

    fn send(&mut self, kbd: &[Color], enabled: bool) -> EcosystemSinkStatus {
        if !enabled {
            self.addr = None;
            self.bound = false;
            return EcosystemSinkStatus {
                enabled: false,
                connected: false,
                detail: "Disabled".to_string(),
            };
        }
        if self.addr.is_none() || !self.bound {
            if self.last_attempt.elapsed() < Duration::from_secs(10) {
                return EcosystemSinkStatus {
                    enabled: true,
                    connected: false,
                    detail: "Waiting for SteelSeries GG coreProps.json".to_string(),
                };
            }
            self.last_attempt = Instant::now();
            let Some(addr) = Self::read_core_props_addr() else {
                return EcosystemSinkStatus {
                    enabled: true,
                    connected: false,
                    detail: "SteelSeries GG coreProps.json not found".to_string(),
                };
            };
            let meta = json!({
                "game": "ARCOBOCCONOTTO",
                "game_display_name": "arcobocconotto",
                "developer": "arcobocconotto"
            })
            .to_string();
            let bind = json!({
                "game": "ARCOBOCCONOTTO",
                "event": "FRAME",
                "min_value": 0,
                "max_value": 100,
                "value_optional": true,
                "handlers": [{
                    "device-type": "rgb-per-key-zones",
                    "zone": "all",
                    "mode": "bitmap"
                }]
            })
            .to_string();
            if http_localhost_json(&addr, "POST", "/game_metadata", Some(&meta)).is_ok()
                && http_localhost_json(&addr, "POST", "/bind_game_event", Some(&bind)).is_ok()
            {
                self.addr = Some(addr);
                self.bound = true;
                self.last_heartbeat = Instant::now();
            } else {
                return EcosystemSinkStatus {
                    enabled: true,
                    connected: false,
                    detail: "SteelSeries GG API unreachable".to_string(),
                };
            }
        }
        let Some(ref addr) = self.addr.clone() else {
            return EcosystemSinkStatus {
                enabled: true,
                connected: false,
                detail: "Not connected".to_string(),
            };
        };
        if self.last_heartbeat.elapsed() >= Duration::from_secs(10) {
            let hb = json!({ "game": "ARCOBOCCONOTTO" }).to_string();
            if http_localhost_json(addr, "POST", "/game_heartbeat", Some(&hb)).is_err() {
                self.bound = false;
                return EcosystemSinkStatus {
                    enabled: true,
                    connected: false,
                    detail: "GameSense heartbeat lost".to_string(),
                };
            }
            self.last_heartbeat = Instant::now();
        }
        if self.last_send.elapsed() >= Duration::from_millis(33) {
            let ev = json!({
                "game": "ARCOBOCCONOTTO",
                "event": "FRAME",
                "data": {
                    "frame": {
                        "bitmap": encode_steelseries_bitmap_22x6(kbd)
                    }
                }
            })
            .to_string();
            match http_localhost_json(addr, "POST", "/game_event", Some(&ev)) {
                Ok((code, _)) if (200..300).contains(&code) => self.last_send = Instant::now(),
                _ => {
                    self.bound = false;
                    return EcosystemSinkStatus {
                        enabled: true,
                        connected: false,
                        detail: "GameSense event send failed".to_string(),
                    };
                }
            }
        }
        EcosystemSinkStatus {
            enabled: true,
            connected: true,
            detail: format!("Streaming 22x6 bitmap via {addr}"),
        }
    }
}

pub fn ensure_platforms_started() {
    if HUB
        .started
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    let hub = Arc::clone(&HUB);
    let _ = std::thread::Builder::new()
        .name("arco-platform-hub".to_string())
        .spawn(move || run_platform_hub(hub));
}

fn run_platform_hub(hub: Arc<HubHandle>) {
    let mut wooting: Option<WootingHidDriver> = None;
    let mut qmk: Option<QmkOpenRgbDriver> = None;
    let mut sysfs: Option<LinuxSysfsKeyboardDriver> = None;
    let mut orgb_clients: Vec<OpenRgbClient> = Vec::new();
    let mut razer = RazerChromaSink::new();
    let mut steelseries = SteelSeriesSink::new();
    let udp = UdpSocket::bind("0.0.0.0:0").ok();
    if let Some(ref s) = udp {
        let _ = s.set_nonblocking(true);
    }
    let mut seq: u8 = 0;
    let mut last_net_send = Instant::now() - Duration::from_secs(1);
    let mut last_orgb_send = Instant::now() - Duration::from_secs(1);
    let mut last_auto_rescan = Instant::now() - Duration::from_secs(60);

    loop {
        let (cfg, do_rescan, rebuild_orgb) = {
            let mut st = hub.state.lock().unwrap();
            let rescan = st.rescan_requested || last_auto_rescan.elapsed() >= Duration::from_secs(60);
            let rebuild = st.config_dirty;
            st.rescan_requested = false;
            st.config_dirty = false;
            (st.config.clone(), rescan, rebuild)
        };

        if rebuild_orgb {
            orgb_clients = cfg
                .openrgb_servers
                .iter()
                .map(|addr| {
                    OpenRgbClient::new(addr.clone(), "arcobocconotto-platforms").with_on_connect(|s| {
                        if let Ok(cnt) = s.controller_count() {
                            for id in 0..cnt {
                                let _ = s.apply_direct_mode(id);
                            }
                        }
                        Ok(())
                    })
                })
                .collect();
        }

        if do_rescan {
            last_auto_rescan = Instant::now();
            let want_wooting = cfg.wooting_hid_enabled && wooting.is_none();
            let want_qmk = cfg.qmk_openrgb_hid_enabled && qmk.is_none();
            if !cfg.wooting_hid_enabled {
                wooting = None;
            }
            if !cfg.qmk_openrgb_hid_enabled {
                qmk = None;
            }
            let (found_w, found_q, lamparrays) = discover_all_hid_platforms(want_wooting, want_qmk);
            if found_w.is_some() {
                wooting = found_w;
            }
            if found_q.is_some() {
                qmk = found_q;
            }
            if cfg.linux_sysfs_kbd_enabled && sysfs.is_none() {
                sysfs = LinuxSysfsKeyboardDriver::discover();
            } else if !cfg.linux_sysfs_kbd_enabled {
                sysfs = None;
            }
            for c in &orgb_clients {
                let _ = c.try_ensure_connected();
            }
            let orgb_status: Vec<OpenRgbServerStatus> = orgb_clients
                .iter()
                .map(|c| OpenRgbServerStatus {
                    addr: c.addr().to_string(),
                    connected: c.is_connected(),
                    protocol_version: c.protocol_version(),
                    devices: c.discovered_devices(),
                })
                .collect();

            let ss_active = (steelseries.addr.is_some() && steelseries.bound)
                || (cfg.steelseries_gamesense_enabled && SteelSeriesSink::read_core_props_addr().is_some());
            let any_active = wooting.is_some()
                || qmk.is_some()
                || sysfs.is_some()
                || orgb_clients.iter().any(|c| c.is_connected())
                || cfg.razer_chroma_sdk_enabled
                || ss_active
                || !cfg.network_targets.is_empty();
            hub.has_active_sinks.store(any_active, Ordering::Relaxed);

            let mut st = hub.state.lock().unwrap();
            st.wooting = wooting.as_ref().map(|d| d.descriptor());
            st.qmk_openrgb = qmk.as_ref().map(|d| d.descriptor());
            st.linux_sysfs = sysfs.as_ref().map(|d| d.descriptor());
            st.lamparray_devices = lamparrays;
            st.openrgb_servers = orgb_status;
            st.last_rescan = Instant::now();
        }

        let idle_wait = if hub.has_active_sinks.load(Ordering::Relaxed) {
            Duration::from_millis(250)
        } else {
            Duration::from_secs(5)
        };
        let frame_opt = {
            let (lock, cvar) = &hub.frame_slot;
            let mut g = lock.lock().unwrap();
            if g.is_none() {
                let (ng, _) = cvar.wait_timeout(g, idle_wait).unwrap();
                g = ng;
            }
            g.take()
        };

        let Some(frame) = frame_opt else {
            continue;
        };

        // 1. Direct USB HID keyboards (Wooting, QMK OpenRGB, Linux sysfs)
        if let Some(dev) = wooting.as_mut() {
            if dev.send_frame(&frame.kbd).is_err() {
                wooting = None;
                hub.state.lock().unwrap().wooting = None;
            }
        }
        if let Some(dev) = qmk.as_mut() {
            if dev.send_frame(&frame.kbd).is_err() {
                qmk = None;
                hub.state.lock().unwrap().qmk_openrgb = None;
            }
        }
        if let Some(dev) = sysfs.as_mut() {
            if dev.send_frame(&frame.kbd).is_err() {
                sysfs = None;
                hub.state.lock().unwrap().linux_sysfs = None;
            }
        }

        // 2. Dynamic OpenRGB SDK server pool (~30 Hz max)
        if last_orgb_send.elapsed() >= Duration::from_millis(32) {
            last_orgb_send = Instant::now();
            for client in &orgb_clients {
                if !client.is_connected() {
                    let _ = client.try_ensure_connected();
                    continue;
                }
                for dev in client.discovered_devices() {
                    if dev.led_count == 0 {
                        continue;
                    }
                    let colors = map_keyboard_21x6_to_openrgb_device(&dev, &frame.kbd);
                    if !colors.is_empty() {
                        let _ = client.update_leds(dev.device_id, &colors);
                    }
                }
            }
        }

        // 3. Ecosystem HTTP SDKs (Razer Chroma REST + SteelSeries GameSense)
        let rc_st = razer.send(&frame.kbd, cfg.razer_chroma_sdk_enabled);
        let ss_st = steelseries.send(&frame.kbd, cfg.steelseries_gamesense_enabled);

        // 4. Network UDP LED targets (WLED DRGB, DDP, Art-Net 4)
        let mut net_sent = 0u64;
        if let Some(ref sock) = udp {
            if !cfg.network_targets.is_empty() && last_net_send.elapsed() >= Duration::from_millis(25) {
                last_net_send = Instant::now();
                seq = seq.wrapping_add(1);
                let strip21 = strip_from_21x6(&frame.kbd);
                for tgt in &cfg.network_targets {
                    if !tgt.enabled {
                        continue;
                    }
                    let src = match tgt.source_zone.as_str() {
                        "ambient" if !frame.ambient.is_empty() => &frame.ambient,
                        "exhaust" if !frame.exhaust.is_empty() => &frame.exhaust,
                        "ram" if !frame.ram.is_empty() => &frame.ram,
                        _ => &strip21,
                    };
                    let colors = resample_strip(src, tgt.led_count);
                    let dest = format!("{}:{}", tgt.host, tgt.port);
                    let pkts = match tgt.protocol.as_str() {
                        "ddp" => encode_ddp_packets(&colors, seq),
                        "artnet" => encode_artnet_packets(&colors, tgt.universe, seq),
                        _ => vec![encode_wled_drgb(&colors, 2)],
                    };
                    let mut ok = false;
                    for p in pkts {
                        if sock.send_to(&p, &dest).is_ok() {
                            ok = true;
                        }
                    }
                    if ok {
                        net_sent = net_sent.saturating_add(1);
                    }
                }
            }
        }

        let mut st = hub.state.lock().unwrap();
        st.razer_chroma = rc_st;
        st.steelseries_gamesense = ss_st;
        if net_sent > 0 {
            st.network_sent_frames = st.network_sent_frames.saturating_add(net_sent);
        }
    }
}

/// Non-blocking single-frame publish called by `Fleet` after updating the primary rig.
pub fn publish_platform_frame(kbd_21x6: &[Color], ambient: &[Color], exhaust: &[Color], ram: &[Color]) {
    if kbd_21x6.is_empty() {
        return;
    }
    ensure_platforms_started();
    if !HUB.has_active_sinks.load(Ordering::Relaxed) {
        return;
    }
    let (lock, cvar) = &HUB.frame_slot;
    if let Ok(mut g) = lock.try_lock() {
        *g = Some(PlatformFrame {
            kbd: kbd_21x6.to_vec(),
            ambient: ambient.to_vec(),
            exhaust: exhaust.to_vec(),
            ram: ram.to_vec(),
        });
        cvar.notify_one();
    }
}

pub fn get_platforms_status() -> PlatformHubStatus {
    ensure_platforms_started();
    let st = HUB.state.lock().unwrap();
    PlatformHubStatus {
        config: st.config.clone(),
        wooting: st.wooting.clone(),
        qmk_openrgb: st.qmk_openrgb.clone(),
        linux_sysfs: st.linux_sysfs.clone(),
        lamparray_devices: st.lamparray_devices.clone(),
        openrgb_servers: st.openrgb_servers.clone(),
        razer_chroma: st.razer_chroma.clone(),
        steelseries_gamesense: st.steelseries_gamesense.clone(),
        network_sent_frames: st.network_sent_frames,
        last_rescan_age_ms: st.last_rescan.elapsed().as_millis() as u64,
    }
}

pub fn update_platforms_config(patch: PlatformConfigPatch) -> Result<PlatformHubStatus> {
    ensure_platforms_started();
    let mut st = HUB.state.lock().unwrap();
    if let Some(v) = patch.openrgb_servers {
        st.config.openrgb_servers = v;
    }
    if let Some(v) = patch.wooting_hid_enabled {
        st.config.wooting_hid_enabled = v;
    }
    if let Some(v) = patch.qmk_openrgb_hid_enabled {
        st.config.qmk_openrgb_hid_enabled = v;
    }
    if let Some(v) = patch.linux_sysfs_kbd_enabled {
        st.config.linux_sysfs_kbd_enabled = v;
    }
    if let Some(v) = patch.razer_chroma_sdk_enabled {
        st.config.razer_chroma_sdk_enabled = v;
    }
    if let Some(v) = patch.steelseries_gamesense_enabled {
        st.config.steelseries_gamesense_enabled = v;
    }
    if let Some(v) = patch.network_targets {
        st.config.network_targets = v;
    }
    st.config.sanitize();
    st.config.save()?;
    st.config_dirty = true;
    st.rescan_requested = true;
    drop(st);
    HUB.frame_slot.1.notify_one();
    Ok(get_platforms_status())
}

pub fn upsert_network_target(mut target: NetworkLedTarget) -> Result<PlatformHubStatus> {
    target.sanitize();
    if target.name.is_empty() || target.host.is_empty() {
        return Err(anyhow!("network target requires non-empty name and host"));
    }
    let mut cfg = HUB.state.lock().unwrap().config.clone();
    if let Some(pos) = cfg
        .network_targets
        .iter()
        .position(|t| t.name.eq_ignore_ascii_case(&target.name))
    {
        cfg.network_targets[pos] = target;
    } else {
        cfg.network_targets.push(target);
    }
    update_platforms_config(PlatformConfigPatch {
        network_targets: Some(cfg.network_targets),
        ..Default::default()
    })
}

pub fn delete_network_target(name: &str) -> Result<PlatformHubStatus> {
    let mut cfg = HUB.state.lock().unwrap().config.clone();
    let needle = name.trim();
    cfg.network_targets.retain(|t| !t.name.eq_ignore_ascii_case(needle));
    update_platforms_config(PlatformConfigPatch {
        network_targets: Some(cfg.network_targets),
        ..Default::default()
    })
}

pub fn trigger_platforms_rescan() -> PlatformHubStatus {
    ensure_platforms_started();
    {
        let mut st = HUB.state.lock().unwrap();
        st.rescan_requested = true;
    }
    HUB.frame_slot.1.notify_one();
    get_platforms_status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wled_drgb_packet_format() {
        let cols = [Color::new(255, 0, 128), Color::new(0, 240, 255)];
        let pkt = encode_wled_drgb(&cols, 3);
        assert_eq!(pkt, vec![2, 3, 255, 0, 128, 0, 240, 255]);
    }

    #[test]
    fn ddp_packets_chunk_and_set_push_flag_on_last() {
        let cols = vec![Color::new(10, 20, 30); 500];
        let pkts = encode_ddp_packets(&cols, 7);
        assert_eq!(pkts.len(), 2);
        assert_eq!(pkts[0][0], 0x40); // no PUSH yet
        assert_eq!(pkts[0][1], 7);
        assert_eq!(u32::from_be_bytes(pkts[0][4..8].try_into().unwrap()), 0);
        assert_eq!(u16::from_be_bytes(pkts[0][8..10].try_into().unwrap()), 480 * 3);
        assert_eq!(pkts[1][0], 0x41); // VER1 + PUSH
        assert_eq!(u32::from_be_bytes(pkts[1][4..8].try_into().unwrap()), 480 * 3);
        assert_eq!(u16::from_be_bytes(pkts[1][8..10].try_into().unwrap()), 20 * 3);
    }

    #[test]
    fn artnet_packets_chunk_per_170_leds() {
        let cols = vec![Color::new(255, 100, 50); 200];
        let pkts = encode_artnet_packets(&cols, 4, 9);
        assert_eq!(pkts.len(), 2);
        assert_eq!(&pkts[0][0..8], b"Art-Net\0");
        assert_eq!(&pkts[0][8..10], &[0x00, 0x50]);
        assert_eq!(&pkts[0][10..12], &[0x00, 14]);
        assert_eq!(pkts[0][12], 9);
        assert_eq!(u16::from_le_bytes(pkts[0][14..16].try_into().unwrap()), 4);
        assert_eq!(u16::from_be_bytes(pkts[0][16..18].try_into().unwrap()), 170 * 3);
        assert_eq!(u16::from_le_bytes(pkts[1][14..16].try_into().unwrap()), 5);
        assert_eq!(u16::from_be_bytes(pkts[1][16..18].try_into().unwrap()), 30 * 3);
    }

    #[test]
    fn razer_chroma_and_steelseries_encoders_match_specs() {
        let mut kbd = vec![Color::BLACK; 126];
        kbd[0] = Color::new(255, 0, 0); // pure red -> BGR 255
        let razer = encode_razer_chroma_custom2(&kbd);
        assert_eq!(razer["effect"], "CHROMA_CUSTOM2");
        assert_eq!(razer["param"]["color"].as_array().unwrap().len(), 8);
        assert_eq!(razer["param"]["color"][0].as_array().unwrap().len(), 24);
        assert_eq!(razer["param"]["color"][0][0], 255);
        assert_eq!(razer["param"]["key"].as_array().unwrap().len(), 6);
        assert_eq!(razer["param"]["key"][0].as_array().unwrap().len(), 22);
        assert_eq!(razer["param"]["key"][0][0], 0x0100_0000 | 255);

        let ss = encode_steelseries_bitmap_22x6(&kbd);
        assert_eq!(ss.len(), 132);
        assert_eq!(ss[0], [255, 0, 0]);
    }
}
