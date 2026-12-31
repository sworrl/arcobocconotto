use chrono::Utc;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, LazyLock, Mutex, RwLock,
};
use std::time::{Duration, Instant};

use crate::dsp::{
    get_audio_config, get_audio_telemetry, get_track_clock_snapshot, set_audio_telemetry,
    set_latest_dsp_frame, synthesize_track_dsp, Analyzer, AudioEndpointInfo, AudioTelemetry,
    DSPFrame, SOURCE_AUTO, SOURCE_LINE_IN, SOURCE_ROOM_MIC, SOURCE_SPOTIFY_CONNECT,
};
use arco_core::{AudioConfig, AudioState};

static LAST_ACTIVE_RENDER: LazyLock<Mutex<Option<Instant>>> = LazyLock::new(|| Mutex::new(None));
static LAST_PEAK_PROBE: LazyLock<Mutex<(Instant, f64)>> =
    LazyLock::new(|| Mutex::new((Instant::now() - Duration::from_secs(10), 0.0)));
static CAPTURE_AUDIO_STATE: LazyLock<RwLock<AudioState>> = LazyLock::new(|| RwLock::new(AudioState::default()));

pub fn get_capture_audio_state() -> AudioState {
    CAPTURE_AUDIO_STATE.read().unwrap().clone()
}

fn publish_audio_frame(
    frame: DSPFrame,
    cfg: &AudioConfig,
    backend: &str,
    dev_name: &str,
    sample_rate: i32,
    bpm: f64,
    devices: Vec<AudioEndpointInfo>,
    err_msg: &str,
) {
    set_latest_dsp_frame(frame.clone());
    set_audio_telemetry(AudioTelemetry {
        capture_source: cfg.capture_source.clone(),
        active_backend: backend.to_string(),
        device_name: dev_name.to_string(),
        sample_rate,
        signal_detected: frame.signal_detected,
        raw_peak: frame.raw_peak,
        level: frame.level,
        beat: frame.beat,
        kick: frame.kick,
        snare: frame.snare,
        hihat: frame.hihat,
        flux: frame.flux,
        auto_gain_db: frame.auto_gain_db,
        bpm,
        bands: frame.bands,
        bands20: frame.bands20,
        available_devices: devices,
        last_error: err_msg.to_string(),
        updated_at: frame.updated_at,
    });
    *CAPTURE_AUDIO_STATE.write().unwrap() = AudioState {
        level: frame.level,
        beat: frame.beat,
        bands: frame.bands,
        bands20: frame.bands20,
        kick: frame.kick,
        snare: frame.snare,
        hihat: frame.hihat,
        flux: frame.flux,
        raw_peak: frame.raw_peak,
        signal_detected: frame.signal_detected,
        source: frame.source,
        last_update: frame.updated_at,
    };
}

pub fn has_active_playback_stream() -> bool {
    let cfg = get_audio_config();
    match cfg.capture_source.as_str() {
        SOURCE_ROOM_MIC | SOURCE_LINE_IN => return true,
        SOURCE_SPOTIFY_CONNECT => return get_track_clock_snapshot().is_playing,
        _ => {}
    }
    let tel = get_audio_telemetry();
    if tel
        .updated_at
        .map(|u| (Utc::now() - u).num_milliseconds().abs() < 1200)
        .unwrap_or(false)
        && (tel.signal_detected || tel.raw_peak > 0.00025)
    {
        *LAST_ACTIVE_RENDER.lock().unwrap() = Some(Instant::now());
        return true;
    }
    if cfg.capture_source == SOURCE_AUTO && get_track_clock_snapshot().is_playing {
        return true;
    }
    let peak = {
        let mut guard = LAST_PEAK_PROBE.lock().unwrap();
        if guard.0.elapsed() >= Duration::from_millis(400) {
            let p = imp::probe_render_peak();
            *guard = (Instant::now(), p);
            p
        } else {
            guard.1
        }
    };
    let mut last = LAST_ACTIVE_RENDER.lock().unwrap();
    if peak > 0.0004 {
        *last = Some(Instant::now());
        return true;
    }
    last.map(|t| t.elapsed() < Duration::from_millis(1500)).unwrap_or(false)
}

pub fn list_audio_endpoints() -> Vec<AudioEndpointInfo> {
    imp::list_endpoints()
}

pub struct AudioCapture {
    analyzer: Arc<Analyzer>,
    running: AtomicBool,
    stop_flag: Arc<AtomicBool>,
}

impl AudioCapture {
    pub fn new() -> Self {
        Self {
            analyzer: Arc::new(Analyzer::new()),
            running: AtomicBool::new(false),
            stop_flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn start(&self) {
        if self.running.swap(true, Ordering::SeqCst) {
            return;
        }
        self.stop_flag.store(false, Ordering::SeqCst);
        let analyzer = Arc::clone(&self.analyzer);
        let stop = Arc::clone(&self.stop_flag);
        std::thread::spawn(move || imp::capture_loop(analyzer, stop));
    }

    pub fn stop(&self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        self.running.store(false, Ordering::SeqCst);
    }

    pub fn get_state(&self) -> AudioState {
        get_capture_audio_state()
    }
}

impl Default for AudioCapture {
    fn default() -> Self {
        Self::new()
    }
}

fn run_spotify_connect_tick(stop: &AtomicBool, last_ep_scan: &[AudioEndpointInfo]) {
    let cfg = get_audio_config();
    if cfg.capture_source != SOURCE_SPOTIFY_CONNECT {
        return;
    }
    let _ = stop;
    let snap = get_track_clock_snapshot();
    let (frame, backend) = if snap.is_playing {
        let mut pos = snap.position_ms;
        if pos > 0 || snap.duration_ms > 0 {
            if let Some(at) = snap.updated_at {
                pos += at.elapsed().as_millis() as i64;
            }
        }
        (
            synthesize_track_dsp(
                snap.bpm,
                snap.energy,
                pos,
                snap.duration_ms,
                &snap.style_hint,
                &snap.title,
                &snap.artist,
                cfg.sensitivity,
            ),
            "Spotify Connect BPM Clock",
        )
    } else {
        (
            DSPFrame {
                source: SOURCE_SPOTIFY_CONNECT.to_string(),
                updated_at: Some(Utc::now()),
                ..Default::default()
            },
            "Spotify Connect Idle (Waiting for Playback)",
        )
    };
    publish_audio_frame(
        frame,
        &cfg,
        backend,
        "Remote Spotify Connect Device",
        48000,
        snap.bpm,
        last_ep_scan.to_vec(),
        "",
    );
    std::thread::sleep(Duration::from_millis(16));
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eCapture, eConsole, eMultimedia, eRender, EDataFlow, IAudioCaptureClient, IAudioClient,
        IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT,
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, DEVICE_STATE_ACTIVE, WAVEFORMATEX,
        WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED, STGM_READ,
    };

    const PKEY_FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
        GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);
    const WAVE_FORMAT_PCM: u16 = 0x0001;
    const WAVE_FORMAT_IEEE_FLOAT: u16 = 0x0003;
    const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

    struct CoGuard(bool);
    impl Drop for CoGuard {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize(); }
            }
        }
    }

    fn co_init() -> CoGuard {
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        CoGuard(hr.is_ok())
    }

    unsafe fn pwstr_to_string(p: PCWSTR) -> String {
        if p.is_null() {
            return String::new();
        }
        unsafe { p.to_string().unwrap_or_default() }
    }

    unsafe fn read_device_info(dev: &IMMDevice, flow: &str, default_id: &str) -> AudioEndpointInfo {
        let id = unsafe {
            dev.GetId()
                .ok()
                .map(|p| {
                    let s = pwstr_to_string(PCWSTR(p.0));
                    CoTaskMemFree(Some(p.0 as _));
                    s
                })
                .unwrap_or_default()
        };
        let mut name = String::new();
        if let Ok(store) = unsafe { dev.OpenPropertyStore(STGM_READ) } {
            if let Ok(prop) = unsafe { store.GetValue(&PKEY_FRIENDLY_NAME) } {
                let s = prop.to_string();
                if !s.is_empty() {
                    name = s;
                }
            }
        }
        if name.is_empty() {
            name = format!("Windows {flow} endpoint");
        }
        let low = name.to_lowercase();
        let is_line_in = low.contains("line in") || low.contains("line-in") || low.contains("aux");
        AudioEndpointInfo {
            is_default: !id.is_empty() && id == default_id,
            id,
            name,
            flow: flow.to_string(),
            is_line_in,
        }
    }

    unsafe fn scan_endpoints(enumerator: &IMMDeviceEnumerator) -> Vec<AudioEndpointInfo> {
        let mut out = Vec::new();
        for (flow, flow_str) in [(eRender, "render"), (eCapture, "capture")] {
            let def_id = unsafe {
                enumerator
                    .GetDefaultAudioEndpoint(flow, eMultimedia)
                    .ok()
                    .and_then(|d| d.GetId().ok())
                    .map(|p| {
                        let s = pwstr_to_string(PCWSTR(p.0));
                        CoTaskMemFree(Some(p.0 as _));
                        s
                    })
                    .unwrap_or_default()
            };
            let Ok(col) = (unsafe { enumerator.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) }) else {
                continue;
            };
            let cnt = unsafe { col.GetCount().unwrap_or(0) };
            for i in 0..cnt {
                if let Ok(dev) = unsafe { col.Item(i) } {
                    let ep = unsafe { read_device_info(&dev, flow_str, &def_id) };
                    if !ep.name.is_empty() {
                        out.push(ep);
                    }
                }
            }
        }
        out
    }

    pub fn list_endpoints() -> Vec<AudioEndpointInfo> {
        let _cg = co_init();
        let Ok(enm): windows::core::Result<IMMDeviceEnumerator> =
            (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
        else {
            return Vec::new();
        };
        unsafe { scan_endpoints(&enm) }
    }

    pub fn probe_render_peak() -> f64 {
        let _cg = co_init();
        let Ok(enm): windows::core::Result<IMMDeviceEnumerator> =
            (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
        else {
            return 0.0;
        };
        let Ok(dev) = (unsafe { enm.GetDefaultAudioEndpoint(eRender, eMultimedia) }) else {
            return 0.0;
        };
        let Ok(meter): windows::core::Result<IAudioMeterInformation> =
            (unsafe { dev.Activate(CLSCTX_ALL, None) })
        else {
            return 0.0;
        };
        unsafe { meter.GetPeakValue().unwrap_or(0.0) as f64 }
    }

    unsafe fn select_endpoint(
        enm: &IMMDeviceEnumerator,
        want_flow: EDataFlow,
        want_line_in: bool,
        preferred_name: &str,
    ) -> anyhow::Result<(IMMDevice, AudioEndpointInfo)> {
        let flow_str = if want_flow == eRender { "render" } else { "capture" };
        let def_id = unsafe {
            enm.GetDefaultAudioEndpoint(want_flow, eConsole)
                .ok()
                .and_then(|d| d.GetId().ok())
                .map(|p| {
                    let s = pwstr_to_string(PCWSTR(p.0));
                    CoTaskMemFree(Some(p.0 as _));
                    s
                })
                .unwrap_or_default()
        };

        if !preferred_name.trim().is_empty() {
            let needle = preferred_name.trim().to_lowercase();
            if let Ok(col) = unsafe { enm.EnumAudioEndpoints(want_flow, DEVICE_STATE_ACTIVE) } {
                let cnt = unsafe { col.GetCount().unwrap_or(0) };
                for i in 0..cnt {
                    if let Ok(dev) = unsafe { col.Item(i) } {
                        let ep = unsafe { read_device_info(&dev, flow_str, &def_id) };
                        if ep.name.to_lowercase().contains(&needle) {
                            return Ok((dev, ep));
                        }
                    }
                }
            }
        }

        if want_line_in && want_flow == eCapture {
            if let Ok(col) = unsafe { enm.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE) } {
                let cnt = unsafe { col.GetCount().unwrap_or(0) };
                for i in 0..cnt {
                    if let Ok(dev) = unsafe { col.Item(i) } {
                        let ep = unsafe { read_device_info(&dev, flow_str, &def_id) };
                        if ep.is_line_in {
                            return Ok((dev, ep));
                        }
                    }
                }
            }
        }

        let dev = unsafe { enm.GetDefaultAudioEndpoint(want_flow, eMultimedia) }
            .or_else(|_| unsafe { enm.GetDefaultAudioEndpoint(want_flow, eConsole) })?;
        let ep = unsafe { read_device_info(&dev, flow_str, &def_id) };
        Ok((dev, ep))
    }

    struct WfxParsed {
        channels: usize,
        sample_rate: usize,
        block_align: usize,
        bits_per_sample: usize,
        is_float: bool,
    }

    unsafe fn parse_wfx(pwfx: *const WAVEFORMATEX) -> WfxParsed {
        let base = unsafe { *pwfx };
        let is_float = match base.wFormatTag {
            WAVE_FORMAT_IEEE_FLOAT => true,
            WAVE_FORMAT_PCM => false,
            WAVE_FORMAT_EXTENSIBLE => {
                let ext = unsafe { *(pwfx as *const WAVEFORMATEXTENSIBLE) };
                let sub = ext.SubFormat;
                if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                    true
                } else {
                    base.wBitsPerSample == 32 && base.wFormatTag != WAVE_FORMAT_PCM
                }
            }
            _ => base.wBitsPerSample == 32,
        };
        WfxParsed {
            channels: (base.nChannels as usize).max(1),
            sample_rate: (base.nSamplesPerSec as usize).max(8000),
            block_align: (base.nBlockAlign as usize).max(2),
            bits_per_sample: (base.wBitsPerSample as usize).max(8),
            is_float,
        }
    }

    fn downmix_append(dst: &mut Vec<f64>, raw: &[u8], num_frames: usize, wfx: &WfxParsed) {
        let ch = wfx.channels;
        let stride = wfx.block_align;
        let inv_ch = 1.0 / ch as f64;
        for f in 0..num_frames {
            let f_off = f * stride;
            let mut sum = 0.0f64;
            if wfx.is_float && wfx.bits_per_sample == 32 {
                for c in 0..ch {
                    let o = f_off + c * 4;
                    if o + 4 <= raw.len() {
                        let v = f32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]) as f64;
                        if v.is_finite() { sum += v; }
                    }
                }
            } else if !wfx.is_float && wfx.bits_per_sample == 16 {
                for c in 0..ch {
                    let o = f_off + c * 2;
                    if o + 2 <= raw.len() {
                        let v = i16::from_le_bytes([raw[o], raw[o + 1]]) as f64 / 32768.0;
                        sum += v;
                    }
                }
            } else if !wfx.is_float && wfx.bits_per_sample == 32 {
                for c in 0..ch {
                    let o = f_off + c * 4;
                    if o + 4 <= raw.len() {
                        let v = i32::from_le_bytes([raw[o], raw[o + 1], raw[o + 2], raw[o + 3]]) as f64 / 2147483648.0;
                        sum += v;
                    }
                }
            }
            dst.push(sum * inv_ch);
        }
    }

    pub fn capture_loop(analyzer: Arc<Analyzer>, stop: Arc<AtomicBool>) {
        let _cg = co_init();
        let mut last_signal_at = Instant::now() - Duration::from_secs(5);
        let mut cached_eps: Vec<AudioEndpointInfo> = Vec::new();
        let mut last_ep_scan = Instant::now() - Duration::from_secs(20);

        while !stop.load(Ordering::Relaxed) {
            let cfg = get_audio_config();
            if cfg.capture_source == SOURCE_SPOTIFY_CONNECT {
                run_spotify_connect_tick(&stop, &cached_eps);
                continue;
            }
            let (want_flow, stream_flags, want_line_in, is_mic, backend_label) =
                match cfg.capture_source.as_str() {
                    SOURCE_ROOM_MIC => (eCapture, 0u32, false, true, "WASAPI Room Mic (External Speaker)"),
                    SOURCE_LINE_IN => (eCapture, 0u32, true, true, "WASAPI Line-In (AUX)"),
                    _ => (eRender, AUDCLNT_STREAMFLAGS_LOOPBACK, false, false, "WASAPI Loopback (PC Audio)"),
                };

            let Ok(enm): windows::core::Result<IMMDeviceEnumerator> =
                (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) })
            else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            if last_ep_scan.elapsed() > Duration::from_secs(10) || cached_eps.is_empty() {
                cached_eps = unsafe { scan_endpoints(&enm) };
                last_ep_scan = Instant::now();
            }
            let Ok((dev, dev_info)) = (unsafe {
                select_endpoint(
                    &enm,
                    want_flow,
                    want_line_in,
                    cfg.preferred_device_name.as_deref().unwrap_or(""),
                )
            }) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };

            let Ok(client): windows::core::Result<IAudioClient> = (unsafe { dev.Activate(CLSCTX_ALL, None) }) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let Ok(pwfx) = (unsafe { client.GetMixFormat() }) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let wfx = unsafe { parse_wfx(pwfx) };
            let init_res = unsafe {
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, stream_flags, 1_000_000, 0, pwfx, None)
            };
            unsafe { CoTaskMemFree(Some(pwfx as _)); }
            if init_res.is_err() {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            }
            let Ok(capture): windows::core::Result<IAudioCaptureClient> = (unsafe { client.GetService() }) else {
                std::thread::sleep(Duration::from_secs(1));
                continue;
            };
            let _ = unsafe { client.Start() };
            analyzer.reset();

            let src_start = cfg.capture_source.clone();
            let pref_start = cfg.preferred_device_name.clone();
            let mut accum_mono = Vec::with_capacity(4096);
            let mut published_zero = false;

            while !stop.load(Ordering::Relaxed) {
                let idle_silent = last_signal_at.elapsed() > Duration::from_millis(1500);
                std::thread::sleep(if idle_silent {
                    Duration::from_millis(120)
                } else {
                    Duration::from_millis(10)
                });
                let live_cfg = get_audio_config();
                if live_cfg.capture_source != src_start || live_cfg.preferred_device_name != pref_start {
                    break;
                }
                accum_mono.clear();
                let mut packet_silent = true;
                let mut need_reinit = false;
                loop {
                    let Ok(pkt_frames) = (unsafe { capture.GetNextPacketSize() }) else {
                        need_reinit = true;
                        break;
                    };
                    if pkt_frames == 0 {
                        break;
                    }
                    let mut pdata = std::ptr::null_mut();
                    let mut num_frames = 0u32;
                    let mut flags = 0u32;
                    if unsafe { capture.GetBuffer(&mut pdata, &mut num_frames, &mut flags, None, None) }.is_err() {
                        need_reinit = true;
                        break;
                    }
                    if num_frames > 0 && !pdata.is_null() {
                        if (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0 {
                            accum_mono.resize(accum_mono.len() + num_frames as usize, 0.0);
                        } else {
                            packet_silent = false;
                            let bytes = num_frames as usize * wfx.block_align;
                            let slice = unsafe { std::slice::from_raw_parts(pdata, bytes) };
                            downmix_append(&mut accum_mono, slice, num_frames as usize, &wfx);
                        }
                    }
                    let _ = unsafe { capture.ReleaseBuffer(num_frames) };
                }
                if need_reinit {
                    break;
                }

                if !accum_mono.is_empty() && !packet_silent {
                    let f = analyzer.push_and_analyze(&accum_mono, wfx.sample_rate, is_mic, &live_cfg, backend_label);
                    if f.signal_detected || f.raw_peak >= 0.00025 {
                        last_signal_at = Instant::now();
                        published_zero = false;
                        publish_audio_frame(f, &live_cfg, backend_label, &dev_info.name, wfx.sample_rate as i32, analyzer.estimated_bpm(), cached_eps.clone(), "");
                        continue;
                    }
                }
                if live_cfg.capture_source == SOURCE_AUTO && last_signal_at.elapsed() > Duration::from_millis(1200) {
                    let snap = get_track_clock_snapshot();
                    if snap.is_playing {
                        published_zero = false;
                        let mut pos = snap.position_ms;
                        if pos > 0 || snap.duration_ms > 0 {
                            if let Some(at) = snap.updated_at {
                                pos += at.elapsed().as_millis() as i64;
                            }
                        }
                        let syn = synthesize_track_dsp(snap.bpm, snap.energy, pos, snap.duration_ms, &snap.style_hint, &snap.title, &snap.artist, live_cfg.sensitivity);
                        publish_audio_frame(syn, &live_cfg, "Spotify Connect BPM Clock (Remote Device)", &dev_info.name, wfx.sample_rate as i32, snap.bpm, cached_eps.clone(), "");
                        continue;
                    }
                }
                if !published_zero {
                    let decay = analyzer.push_and_analyze(&[], wfx.sample_rate, is_mic, &live_cfg, backend_label);
                    let settled_silent = decay.level <= 0.0001 && decay.raw_peak <= 0.0001;
                    publish_audio_frame(decay, &live_cfg, backend_label, &dev_info.name, wfx.sample_rate as i32, analyzer.estimated_bpm(), cached_eps.clone(), "");
                    if settled_silent {
                        published_zero = true;
                    }
                }
            }
            let _ = unsafe { client.Stop() };
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::io::Read;
    use std::process::{Command, Stdio};

    pub fn list_endpoints() -> Vec<AudioEndpointInfo> {
        vec![AudioEndpointInfo {
            id: "@DEFAULT_MONITOR@".to_string(),
            name: "PulseAudio/PipeWire Default Monitor".to_string(),
            flow: "render".to_string(),
            is_default: true,
            is_line_in: false,
        }]
    }

    pub fn probe_render_peak() -> f64 {
        0.0
    }

    pub fn capture_loop(analyzer: Arc<Analyzer>, stop: Arc<AtomicBool>) {
        while !stop.load(Ordering::Relaxed) {
            let cfg = get_audio_config();
            if cfg.capture_source == SOURCE_SPOTIFY_CONNECT {
                run_spotify_connect_tick(&stop, &[]);
                continue;
            }
            let src = match cfg.capture_source.as_str() {
                SOURCE_ROOM_MIC | SOURCE_LINE_IN => "@DEFAULT_SOURCE@",
                _ => "@DEFAULT_MONITOR@",
            };
            if let Ok(mut child) = Command::new("parec")
                .args(["-d", src, "--format=s16le", "--rate=48000", "--channels=1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(mut stdout) = child.stdout.take() {
                    let mut raw = [0u8; 1536];
                    while !stop.load(Ordering::Relaxed) {
                        match stdout.read_exact(&mut raw) {
                            Ok(()) => {
                                let mono: Vec<f64> = raw
                                    .chunks_exact(2)
                                    .map(|c| i16::from_le_bytes([c[0], c[1]]) as f64 / 32768.0)
                                    .collect();
                                let live_cfg = get_audio_config();
                                let f = analyzer.push_and_analyze(&mono, 48000, src == "@DEFAULT_SOURCE@", &live_cfg, "PulseAudio/PipeWire");
                                publish_audio_frame(f, &live_cfg, "PulseAudio/PipeWire", src, 48000, analyzer.estimated_bpm(), list_endpoints(), "");
                            }
                            Err(_) => break,
                        }
                    }
                }
                let _ = child.kill();
                let _ = child.wait();
            } else {
                // Graceful fallback to Spotify Connect BPM Clock when parec isn't installed
                run_spotify_connect_tick(&stop, &[]);
                std::thread::sleep(Duration::from_millis(50));
            }
        }
    }
}
