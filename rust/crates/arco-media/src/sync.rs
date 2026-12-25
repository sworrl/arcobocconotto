use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, LazyLock, Mutex, RwLock,
};
use std::time::{Duration, Instant};

use arco_audio::{
    get_audio_config, get_audio_telemetry, get_capture_audio_state, get_latest_dsp_frame,
    list_audio_endpoints, save_audio_config, update_track_clock_snapshot, AudioEndpointInfo,
    AudioTelemetry, TrackClockSnapshot,
};
use arco_core::{is_dedicated_music_effect, is_transient_effect, AudioConfig, TrackMetadata};

#[cfg(not(windows))]
use crate::media_linux::spawn_linux_mpris_watcher;
use crate::media_windows::{spawn_platform_watcher, ObservedMedia};

#[derive(Debug, Clone, Serialize)]
pub struct MusicThemeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub palette_hex: &'static [&'static str],
}

pub const MUSIC_THEMES: &[MusicThemeDef] = &[
    MusicThemeDef { id: "music_spectrum", name: "Audio Spectrum Bars", description: "21-column 55Hz FFT spectrum with falling peak-hold caps and peripheral beat waves", palette_hex: &["00F0FF", "00FF66", "FF007F", "FFE600"] },
    MusicThemeDef { id: "music_bass_pulse", name: "Bass Drop Shockwave", description: "Radial shockwaves erupting from WASD on every kick drum with sub-bass afterglow", palette_hex: &["FF0055", "7B1FA2", "00F0FF", "140028"] },
    MusicThemeDef { id: "music_neon_equalizer", name: "Neon Club Equalizer", description: "Club stereo EQ with white peak markers, snare center flashes, and vivid track hues", palette_hex: &["39FF14", "00FFFF", "FF00FF", "0E0520"] },
    MusicThemeDef { id: "music_vu_meter", name: "Studio Mastering VU Meter", description: "Horizontal console VU dB bar across 21 columns with orange/red clip peaks and RAM stereos", palette_hex: &["00FF55", "FFE600", "FF1E00", "08140C"] },
    MusicThemeDef { id: "music_concert_rhythm", name: "Live Concert Lightshow", description: "Sweeping stage trusses, kick floor cannons, center snare blinders, and hi-hat laser sparkles", palette_hex: &["39C5BB", "FF69B4", "FFFFFF", "120028"] },
    MusicThemeDef { id: "music_synthwave_audio", name: "Outrun Retrowave Sync", description: "Beat-accelerated synthwave grid scrolling over an audio-throbbing cyber horizon sun", palette_hex: &["FF007F", "00F0FF", "FFE600", "240046"] },
    MusicThemeDef { id: "music_subwoofer_heat", name: "Subwoofer Thermal Slam", description: "Molten bass plasma erupting upward from spacebar on kick impacts with snare flares", palette_hex: &["FF1100", "FF6D00", "FFD600", "1A0000"] },
    MusicThemeDef { id: "music_frequency_rain", name: "Harmonic Beat Rain", description: "Spectral droplets cascading down columns fired strictly by bass, vocal, and hi-hat peaks", palette_hex: &["00E5FF", "7C4DFF", "FF4081", "FFFFFF"] },
    MusicThemeDef { id: "music_ambient_swell", name: "Ambient Velvet Swell", description: "Warm silk spectral aurora blooming across all zones with song energy and builds", palette_hex: &["8E6BFF", "38BDF8", "F472B6", "140E26"] },
    MusicThemeDef { id: "music_strobe_rave", name: "Festival Rave Strobe", description: "Sharp kick/snare/hi-hat transient cannons triggering full-rig strobe contrast and exhaust flashes", palette_hex: &["00FFCC", "FF0055", "FFFF00", "8A2BE2"] },
    MusicThemeDef { id: "album_art_ambient", name: "Spotify Album Art Ambient", description: "Real cover-art palette flowing smoothly across every zone while breathing with live beat energy", palette_hex: &["1DB954", "00F0FF", "FF007F", "0B1914"] },
    MusicThemeDef { id: "music_waterfall", name: "Spectral Audio Waterfall", description: "Sub-pixel 20-band cascading audio spectrogram flowing down every key with beat splashes", palette_hex: &["00F0FF", "7C4DFF", "FF007F", "FFE600"] },
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RichAudioSnapshot {
    pub level: f64,
    pub beat: f64,
    pub kick: f64,
    pub snare: f64,
    pub hihat: f64,
    pub flux: f64,
    pub raw_peak: f64,
    pub bpm: f64,
    pub bands: [f64; 8],
    #[serde(default)]
    pub bands20: [f64; 20],
    pub signal_detected: bool,
    pub backend: String,
    pub device_name: String,
    pub last_update: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaPlaybackState {
    pub active: bool,
    pub is_playing: bool,
    pub app: String,
    pub device_name: String,
    pub is_remote_device: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub bpm: f64,
    pub energy: f64,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub album_art_url: String,
    pub palette: Vec<String>,
    pub style_hint: String,
    pub source: String,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MusicConfigPatch {
    pub capture_source: Option<String>,
    pub sensitivity: Option<f64>,
    pub beat_boost: Option<f64>,
    pub room_noise_gate: Option<f64>,
    pub auto_music_mode: Option<bool>,
    pub auto_gain: Option<bool>,
    pub pause_deadband_sec: Option<f64>,
    pub trigger_mode: Option<String>,
    pub selected_theme: Option<String>,
    pub preferred_device_name: Option<String>,
    pub spotify_client_id: Option<String>,
    pub spotify_client_secret: Option<String>,
    pub spotify_refresh_token: Option<String>,
    pub spotify_access_token: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MusicFullStatus {
    pub config: AudioConfig,
    pub telemetry: AudioTelemetry,
    pub rich_audio: RichAudioSnapshot,
    pub media: MediaPlaybackState,
    pub track: TrackMetadata,
    pub audio_endpoints: Vec<AudioEndpointInfo>,
    pub music_themes: &'static [MusicThemeDef],
}

#[derive(Clone)]
struct EnrichResult {
    bpm: f64,
    energy: f64,
    genre: String,
    duration_ms: i64,
    album_art_url: String,
    palette: Vec<String>,
}

static MEDIA_STATE: LazyLock<RwLock<MediaPlaybackState>> = LazyLock::new(|| RwLock::new(MediaPlaybackState::default()));
static TRACK_META: LazyLock<RwLock<TrackMetadata>> = LazyLock::new(|| RwLock::new(TrackMetadata::default()));
static ENRICH_CACHE: LazyLock<Mutex<HashMap<String, EnrichResult>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static ENRICH_IN_FLIGHT: LazyLock<Mutex<HashSet<String>>> = LazyLock::new(|| Mutex::new(HashSet::new()));
static SPOTIFY_TOKEN: LazyLock<Mutex<(String, Option<Instant>)>> = LazyLock::new(|| Mutex::new((String::new(), None)));

#[derive(Debug, Default)]
struct AutoMusicState {
    active: bool,
    return_effect: String,
    idle_since: Option<Instant>,
    suppressed_until_idle: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AutoMusicAction {
    StartAutoMusic(String),
    RestoreTheme(String),
}

static AUTO_MUSIC: LazyLock<Mutex<AutoMusicState>> = LazyLock::new(|| Mutex::new(AutoMusicState::default()));

fn pick_restore_effect(saved: &str, fallback: &str) -> String {
    if !saved.is_empty() && !is_transient_effect(saved) && !is_dedicated_music_effect(saved) {
        saved.to_string()
    } else if !fallback.is_empty() && !is_transient_effect(fallback) && !is_dedicated_music_effect(fallback) {
        fallback.to_string()
    } else {
        "weather_metrics".to_string()
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_auto_music(
    now: Instant,
    is_open: bool,
    is_playing: bool,
    audio_active: bool,
    style_hint: &str,
    cfg: &AudioConfig,
    cur_eff: &str,
    restore_fallback: &str,
    state: &mut AutoMusicState,
) -> Option<AutoMusicAction> {
    if cur_eff == "off" {
        state.idle_since = None;
        return None;
    }
    if cur_eff.starts_with("notify_") {
        return None;
    }
    if !cfg.auto_music_mode {
        state.suppressed_until_idle = false;
        state.idle_since = None;
        if state.active {
            state.active = false;
            let ret = pick_restore_effect(&state.return_effect, restore_fallback);
            state.return_effect.clear();
            if is_dedicated_music_effect(cur_eff) {
                return Some(AutoMusicAction::RestoreTheme(ret));
            }
        }
        return None;
    }

    let should_music = if cfg.trigger_mode == "open" {
        is_open || is_playing
    } else {
        is_playing
    };

    if should_music {
        state.idle_since = None;
        if state.suppressed_until_idle {
            if is_dedicated_music_effect(cur_eff) {
                state.suppressed_until_idle = false;
                state.active = true;
            } else if !is_transient_effect(cur_eff) {
                state.return_effect = cur_eff.to_string();
            }
            return None;
        }
        if state.active && !is_dedicated_music_effect(cur_eff) {
            state.active = false;
            state.suppressed_until_idle = true;
            if !is_transient_effect(cur_eff) {
                state.return_effect = cur_eff.to_string();
            }
            return None;
        }
        if !state.active {
            if is_dedicated_music_effect(cur_eff) {
                state.active = true;
                state.return_effect = pick_restore_effect(&state.return_effect, restore_fallback);
                return None;
            }
            state.return_effect = if is_transient_effect(cur_eff) {
                pick_restore_effect(&state.return_effect, restore_fallback)
            } else {
                cur_eff.to_string()
            };
            state.active = true;
            let mut tgt = cfg.selected_theme.clone();
            if tgt.is_empty() || tgt == "auto" {
                tgt = style_hint.to_string();
            }
            if !is_dedicated_music_effect(&tgt) {
                tgt = "music_spectrum".to_string();
            }
            return Some(AutoMusicAction::StartAutoMusic(tgt));
        }
        None
    } else {
        state.suppressed_until_idle = false;
        if !is_dedicated_music_effect(cur_eff) {
            state.active = false;
            state.idle_since = None;
            return None;
        }
        if !state.active {
            if audio_active {
                state.idle_since = None;
                return None;
            }
            state.active = true;
            state.return_effect = pick_restore_effect(&state.return_effect, restore_fallback);
        }
        let deadband = Duration::from_secs_f64(cfg.pause_deadband_sec.clamp(0.0, 60.0));
        let since = *state.idle_since.get_or_insert(now);
        if now.duration_since(since) >= deadband {
            state.active = false;
            state.idle_since = None;
            let ret = pick_restore_effect(&state.return_effect, restore_fallback);
            state.return_effect.clear();
            return Some(AutoMusicAction::RestoreTheme(ret));
        }
        None
    }
}

fn apply_auto_music_tick(is_open: bool, is_playing: bool, style_hint: &str, coord: &Arc<dyn EffectCoordinator>) {
    let cfg = get_audio_config();
    let tel = get_audio_telemetry();
    let audio_active = tel.signal_detected || tel.raw_peak >= 0.00025;
    let cur_eff = coord.current_effect();
    let fallback = coord.previous_non_music_effect();
    let action = {
        let mut am = AUTO_MUSIC.lock().unwrap();
        evaluate_auto_music(
            Instant::now(),
            is_open,
            is_playing,
            audio_active,
            style_hint,
            &cfg,
            &cur_eff,
            &fallback,
            &mut am,
        )
    };
    match action {
        Some(AutoMusicAction::StartAutoMusic(tgt)) => coord.start_auto_music_effect(&tgt),
        Some(AutoMusicAction::RestoreTheme(ret)) => coord.start_effect(&ret),
        None => {}
    }
}

pub fn get_media_playback_state() -> MediaPlaybackState {
    MEDIA_STATE.read().unwrap().clone()
}

pub fn get_global_track_metadata() -> TrackMetadata {
    TRACK_META.read().unwrap().clone()
}

pub fn get_rich_audio_snapshot() -> RichAudioSnapshot {
    let tel = get_audio_telemetry();
    let f = get_latest_dsp_frame();
    RichAudioSnapshot {
        level: f.level.max(tel.level),
        beat: f.beat.max(tel.beat),
        kick: f.kick.max(tel.kick),
        snare: f.snare.max(tel.snare),
        hihat: f.hihat.max(tel.hihat),
        flux: f.flux.max(tel.flux),
        raw_peak: f.raw_peak.max(tel.raw_peak),
        bpm: tel.bpm,
        bands: f.bands,
        bands20: f.bands20,
        signal_detected: f.signal_detected || tel.signal_detected,
        backend: tel.active_backend,
        device_name: tel.device_name,
        last_update: f.updated_at.or(tel.updated_at),
    }
}

pub fn classify_music_style_and_palette(meta: &mut TrackMetadata) {
    let text = format!("{} {} {} {}", meta.genre, meta.artist, meta.title, meta.album).to_lowercase();
    if meta.palette.is_empty() {
        let (pal, hint) = if text.contains("synthwave") || text.contains("retrowave") || text.contains("outrun")
            || text.contains("kavinsky") || text.contains("carpenter brut") || text.contains("weeknd")
            || text.contains("gunship") || text.contains("daft punk")
        {
            (vec!["FF007F", "00F0FF", "7B1FA2", "FFE600"], "music_synthwave_audio")
        } else if text.contains("metal") || text.contains("rock") || text.contains("deathcore")
            || text.contains("mick gordon") || text.contains("doom") || text.contains("slipknot")
            || text.contains("phonk") || text.contains("rammstein")
        {
            (vec!["FF1100", "FF4500", "FFCC00", "110000"], "music_subwoofer_heat")
        } else if text.contains("vocaloid") || text.contains("miku") || text.contains("yoasobi")
            || text.contains("ado") || text.contains("anime") || text.contains("city pop")
            || text.contains("future funk") || text.contains("j-pop")
        {
            (vec!["39C5BB", "FF69B4", "00BFFF", "FFFFFF"], "music_concert_rhythm")
        } else if text.contains("edm") || text.contains("techno") || text.contains("house")
            || text.contains("dubstep") || text.contains("trance") || text.contains("rave")
            || text.contains("skrillex") || text.contains("deadmau5") || text.contains("subtronics")
        {
            (vec!["00FFCC", "FF0055", "FFFF00", "8A2BE2"], "music_strobe_rave")
        } else if text.contains("lofi") || text.contains("chill") || text.contains("study")
            || text.contains("jazz") || text.contains("ambient") || text.contains("classical")
            || text.contains("acoustic")
        {
            (vec!["9C7A5B", "6A5ACD", "4682B4", "2E1F18"], "music_ambient_swell")
        } else {
            (vec!["00F0FF", "FF007F", "FFE600", "001133"], "music_spectrum")
        };
        meta.palette = pal.into_iter().map(String::from).collect();
        if meta.style_hint.is_empty() {
            meta.style_hint = hint.to_string();
        }
    } else if meta.style_hint.is_empty() {
        meta.style_hint = "music_spectrum".to_string();
    }
}

pub fn get_music_full_status() -> MusicFullStatus {
    let cfg = get_audio_config();
    let mut tel = get_audio_telemetry();
    let eps = if tel.available_devices.is_empty() {
        list_audio_endpoints()
    } else {
        tel.available_devices.clone()
    };
    let mut media = get_media_playback_state();
    let mut track = get_global_track_metadata();
    if media.is_playing && media.bpm <= 0.0 {
        media.bpm = arco_audio::resolve_track_bpm(track.bpm, &media.style_hint, &media.title, &media.artist);
    }
    if track.bpm <= 0.0 && media.bpm > 0.0 {
        track.bpm = media.bpm;
    }
    if tel.active_backend.contains("Spotify Connect BPM Clock") {
        media.is_remote_device = true;
        if media.source != "spotify_api_connect" {
            media.device_name = "External Spotify Connect Device".to_string();
        }
        if tel.bpm <= 0.0 {
            tel.bpm = media.bpm;
        }
    }
    MusicFullStatus {
        config: cfg,
        telemetry: tel,
        rich_audio: get_rich_audio_snapshot(),
        media,
        track,
        audio_endpoints: eps,
        music_themes: MUSIC_THEMES,
    }
}

pub fn update_music_config(patch: MusicConfigPatch) -> anyhow::Result<MusicFullStatus> {
    let mut cfg = get_audio_config();
    if let Some(v) = patch.capture_source { cfg.capture_source = v; }
    if let Some(v) = patch.sensitivity { cfg.sensitivity = v; }
    if let Some(v) = patch.beat_boost { cfg.beat_boost = v; }
    if let Some(v) = patch.room_noise_gate { cfg.room_noise_gate = v; }
    if let Some(v) = patch.auto_music_mode { cfg.auto_music_mode = v; }
    if let Some(v) = patch.auto_gain { cfg.auto_gain = v; }
    if let Some(v) = patch.pause_deadband_sec { cfg.pause_deadband_sec = v; }
    if let Some(v) = patch.trigger_mode { cfg.trigger_mode = v; }
    if let Some(v) = patch.selected_theme { cfg.selected_theme = v; }
    if let Some(v) = patch.preferred_device_name { cfg.preferred_device_name = Some(v); }
    if let Some(v) = patch.spotify_client_id { cfg.spotify_client_id = Some(v.trim().to_string()); }
    if let Some(v) = patch.spotify_client_secret { cfg.spotify_client_secret = Some(v.trim().to_string()); }
    if let Some(v) = patch.spotify_refresh_token { cfg.spotify_refresh_token = Some(v.trim().to_string()); }
    if let Some(v) = patch.spotify_access_token { cfg.spotify_access_token = Some(v.trim().to_string()); }
    let _ = save_audio_config(cfg)?;
    Ok(get_music_full_status())
}

pub fn extract_palette_from_image_bytes(bytes: &[u8]) -> Option<Vec<String>> {
    let img = image::load_from_memory(bytes).ok()?.to_rgb8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return None;
    }
    let mut bins = vec![(0.0f64, 0.0f64, 0.0f64, 0.0f64, 0usize); 36];
    let mut neutral = (0.0f64, 0.0f64, 0.0f64, 0usize);
    let sx = (w / 32).max(1);
    let sy = (h / 32).max(1);
    for y in (0..h).step_by(sy as usize) {
        for x in (0..w).step_by(sx as usize) {
            let p = img.get_pixel(x, y);
            let (rf, gf, bf) = (p[0] as f64 / 255.0, p[1] as f64 / 255.0, p[2] as f64 / 255.0);
            let max_c = rf.max(gf).max(bf);
            let min_c = rf.min(gf).min(bf);
            let d = max_c - min_c;
            let sat = if max_c > 0.0 { d / max_c } else { 0.0 };
            if sat < 0.16 || max_c < 0.14 {
                neutral.0 += rf * 255.0;
                neutral.1 += gf * 255.0;
                neutral.2 += bf * 255.0;
                neutral.3 += 1;
                continue;
            }
            let hue = if d > 0.0 {
                let h = if (max_c - rf).abs() < f64::EPSILON {
                    60.0 * ((gf - bf) / d).rem_euclid(6.0)
                } else if (max_c - gf).abs() < f64::EPSILON {
                    60.0 * (((bf - rf) / d) + 2.0)
                } else {
                    60.0 * (((rf - gf) / d) + 4.0)
                };
                h.rem_euclid(360.0)
            } else {
                0.0
            };
            let bin = ((hue / 10.0) as usize) % 36;
            let wt = sat * sat * 1.6 + (1.0 - (max_c - 0.65).abs()) * 0.6;
            let slot = &mut bins[bin];
            slot.0 += rf * 255.0 * wt;
            slot.1 += gf * 255.0 * wt;
            slot.2 += bf * 255.0 * wt;
            slot.3 += wt;
            slot.4 += 1;
        }
    }
    let mut cands: Vec<(f64, f64, f64, f64)> = bins
        .into_iter()
        .filter(|b| b.4 > 0 && b.3 > 0.0)
        .map(|b| {
            let (mut r, mut g, mut bl) = (b.0 / b.3, b.1 / b.3, b.2 / b.3);
            let m = r.max(g).max(bl);
            if m > 5.0 && m < 190.0 {
                let gain = (220.0 / m).min(2.2);
                r = (r * gain).min(255.0);
                g = (g * gain).min(255.0);
                bl = (bl * gain).min(255.0);
            }
            (r, g, bl, b.3 * (1.0 + 0.05 * b.4 as f64))
        })
        .collect();
    cands.sort_by(|a, b| b.3.total_cmp(&a.3));

    let mut picked: Vec<(f64, f64, f64)> = Vec::new();
    for (r, g, b, _) in cands {
        if picked.iter().all(|&(pr, pg, pb)| ((r - pr).powi(2) + (g - pg).powi(2) + (b - pb).powi(2)).sqrt() >= 68.0) {
            picked.push((r, g, b));
            if picked.len() == 3 { break; }
        }
    }
    if picked.is_empty() {
        return Some(vec!["E8F0FF".into(), "64B5F6".into(), "FFD54F".into(), "101828".into()]);
    }
    while picked.len() < 3 {
        let (r, g, b) = *picked.last().unwrap();
        picked.push(((b * 0.7 + 40.0).min(255.0), (r * 0.7 + 40.0).min(255.0), (g * 0.8 + 60.0).min(255.0)));
    }
    let bg = if neutral.3 > 0 && (neutral.0 + neutral.1 + neutral.2) / (neutral.3 as f64) < 95.0 {
        let inv = 0.45 / neutral.3 as f64;
        ((neutral.0 * inv).max(8.0), (neutral.1 * inv).max(8.0), (neutral.2 * inv).max(10.0))
    } else {
        ((picked[0].0 * 0.14).max(6.0), (picked[0].1 * 0.14).max(6.0), (picked[0].2 * 0.16).max(12.0))
    };
    picked.push(bg);
    Some(
        picked
            .into_iter()
            .map(|(r, g, b)| format!("{:02X}{:02X}{:02X}", r.clamp(0.0, 255.0).round() as u8, g.clamp(0.0, 255.0).round() as u8, b.clamp(0.0, 255.0).round() as u8))
            .collect(),
    )
}

fn clean_query_token(s: &str) -> String {
    let mut t = s.trim();
    if let Some(i) = t.find(" (feat.") { t = &t[..i]; }
    if let Some(i) = t.find(" [") { t = &t[..i]; }
    if let Some((first, _)) = t.split_once(',') { t = first.trim(); }
    t.to_string()
}

async fn fetch_enrichment(client: &reqwest::Client, title: &str, artist: &str, existing_art: &str) -> EnrichResult {
    let mut res = EnrichResult {
        bpm: 0.0,
        energy: 0.75,
        genre: String::new(),
        duration_ms: 0,
        album_art_url: existing_art.to_string(),
        palette: Vec::new(),
    };
    let mut parts = Vec::new();
    if !artist.is_empty() { parts.push(format!("artist:\"{}\"", clean_query_token(artist))); }
    if !title.is_empty() { parts.push(format!("track:\"{}\"", clean_query_token(title))); }

    if !parts.is_empty() {
        let q = url::form_urlencoded::byte_serialize(parts.join(" ").as_bytes()).collect::<String>();
        let url_str = format!("https://api.deezer.com/search?limit=1&q={q}");
        if let Ok(resp) = client.get(&url_str).send().await {
            if let Ok(val) = resp.json::<serde_json::Value>().await {
                if let Some(hit) = val.get("data").and_then(|d| d.as_array()).and_then(|a| a.first()) {
                    if let Some(dur) = hit.get("duration").and_then(|v| v.as_i64()) {
                        res.duration_ms = dur * 1000;
                    }
                    if res.album_art_url.is_empty() {
                        if let Some(u) = hit.pointer("/album/cover_medium").and_then(|v| v.as_str()) {
                            res.album_art_url = u.to_string();
                        }
                    }
                    if let Some(tid) = hit.get("id").and_then(|v| v.as_i64()) {
                        if let Ok(tr) = client.get(format!("https://api.deezer.com/track/{tid}")).send().await {
                            if let Ok(tv) = tr.json::<serde_json::Value>().await {
                                if let Some(b) = tv.get("bpm").and_then(|v| v.as_f64()) {
                                    if (35.0..=240.0).contains(&b) {
                                        res.bpm = b;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if res.album_art_url.is_empty() || res.genre.is_empty() {
        let term = format!("{} {}", clean_query_token(artist), clean_query_token(title)).trim().to_string();
        if !term.is_empty() {
            let q = url::form_urlencoded::byte_serialize(term.as_bytes()).collect::<String>();
            if let Ok(resp) = client.get(format!("https://itunes.apple.com/search?media=music&entity=song&limit=1&term={q}")).send().await {
                if let Ok(v) = resp.json::<serde_json::Value>().await {
                    if let Some(hit) = v.get("results").and_then(|r| r.as_array()).and_then(|a| a.first()) {
                        if res.genre.is_empty() {
                            res.genre = hit.get("primaryGenreName").and_then(|s| s.as_str()).unwrap_or("").to_string();
                        }
                        if res.album_art_url.is_empty() {
                            if let Some(art) = hit.get("artworkUrl100").and_then(|s| s.as_str()) {
                                res.album_art_url = art.replace("100x100bb", "250x250bb");
                            }
                        }
                        if res.duration_ms <= 0 {
                            res.duration_ms = hit.get("trackTimeMillis").and_then(|d| d.as_i64()).unwrap_or(0);
                        }
                    }
                }
            }
        }
    }

    if res.album_art_url.starts_with("http") {
        if let Ok(resp) = client.get(&res.album_art_url).send().await {
            if let Ok(bytes) = resp.bytes().await {
                if let Some(pal) = extract_palette_from_image_bytes(&bytes) {
                    res.palette = pal;
                }
            }
        }
    }
    res
}

pub trait EffectCoordinator: Send + Sync + 'static {
    fn current_effect(&self) -> String;
    fn start_effect(&self, effect: &str);
    fn start_auto_music_effect(&self, effect: &str) {
        self.start_effect(effect);
    }
    fn previous_non_music_effect(&self) -> String {
        "weather_metrics".to_string()
    }
    fn on_track_changed(&self, track: TrackMetadata);
}

fn process_observed_media(
    obs: ObservedMedia,
    coord: &Arc<dyn EffectCoordinator>,
    http_client: &reqwest::Client,
    rt_handle: &tokio::runtime::Handle,
) {
    let now = Utc::now();
    let cfg = get_audio_config();
    let tel = get_audio_telemetry();
    let mut is_remote = obs.source.contains("spotify_api");
    if !is_remote && obs.is_playing && !obs.app.is_empty() && tel.raw_peak < 0.0005 {
        is_remote = true;
    }
    let dev_name = if !obs.device_name.is_empty() {
        obs.device_name.clone()
    } else if is_remote {
        "Remote Spotify Connect Device".to_string()
    } else if !obs.app.is_empty() {
        format!("This PC ({})", obs.app)
    } else {
        String::new()
    };

    let key = format!("{} - {}", obs.artist.trim(), obs.title.trim()).to_lowercase();
    let enriched = if !obs.title.is_empty() {
        let cached = ENRICH_CACHE.lock().unwrap().get(&key).cloned();
        if cached.is_none() {
            let mut inf = ENRICH_IN_FLIGHT.lock().unwrap();
            if !inf.contains(&key) {
                inf.insert(key.clone());
                drop(inf);
                let c = http_client.clone();
                let k = key.clone();
                let t = obs.title.clone();
                let a = obs.artist.clone();
                let art = obs.art_url.clone();
                let coord_c = Arc::clone(coord);
                rt_handle.spawn(async move {
                    let res = fetch_enrichment(&c, &t, &a, &art).await;
                    ENRICH_CACHE.lock().unwrap().insert(k.clone(), res.clone());
                    ENRICH_IN_FLIGHT.lock().unwrap().remove(&k);
                    let cur = get_media_playback_state();
                    let cur_k = format!("{} - {}", cur.artist.trim(), cur.title.trim()).to_lowercase();
                    if cur_k == k {
                        let mut tm = TrackMetadata {
                            title: cur.title.clone(),
                            artist: cur.artist.clone(),
                            album: cur.album.clone(),
                            genre: res.genre.clone(),
                            bpm: res.bpm,
                            energy: res.energy,
                            duration_ms: if cur.duration_ms > 0 { cur.duration_ms } else { res.duration_ms },
                            album_art_url: if cur.album_art_url.is_empty() { res.album_art_url.clone() } else { cur.album_art_url.clone() },
                            palette: res.palette.clone(),
                            style_hint: String::new(),
                            is_playing: cur.is_playing,
                            source: cur.source.clone(),
                            last_update: Some(Utc::now()),
                        };
                        classify_music_style_and_palette(&mut tm);
                        *TRACK_META.write().unwrap() = tm.clone();
                        update_track_clock_snapshot(TrackClockSnapshot {
                            active: cur.active,
                            is_playing: cur.is_playing,
                            title: tm.title.clone(),
                            artist: tm.artist.clone(),
                            style_hint: tm.style_hint.clone(),
                            bpm: tm.bpm,
                            energy: tm.energy,
                            position_ms: cur.position_ms,
                            duration_ms: tm.duration_ms,
                            updated_at: Some(Instant::now()),
                        });
                        let mut updated = cur;
                        updated.genre = tm.genre.clone();
                        updated.bpm = tm.bpm;
                        updated.energy = tm.energy;
                        updated.album_art_url = tm.album_art_url.clone();
                        updated.palette = tm.palette.clone();
                        updated.style_hint = tm.style_hint.clone();
                        *MEDIA_STATE.write().unwrap() = updated;
                        coord_c.on_track_changed(tm);
                    }
                });
            }
        }
        cached
    } else {
        None
    };

    let mut tm = TrackMetadata {
        title: obs.title.clone(),
        artist: obs.artist.clone(),
        album: obs.album.clone(),
        album_art_url: obs.art_url.clone(),
        duration_ms: obs.dur_ms,
        is_playing: obs.is_playing,
        source: obs.source.to_string(),
        last_update: Some(now),
        ..Default::default()
    };
    if let Some(ref e) = enriched {
        if !e.genre.is_empty() { tm.genre = e.genre.clone(); }
        if e.bpm > 0.0 { tm.bpm = e.bpm; }
        if e.energy > 0.0 { tm.energy = e.energy; }
        if tm.album_art_url.is_empty() && !e.album_art_url.is_empty() { tm.album_art_url = e.album_art_url.clone(); }
        if tm.duration_ms <= 0 && e.duration_ms > 0 { tm.duration_ms = e.duration_ms; }
        if !e.palette.is_empty() { tm.palette = e.palette.clone(); }
    }
    classify_music_style_and_palette(&mut tm);

    let prev = get_media_playback_state();
    let changed = prev.title != tm.title || prev.artist != tm.artist || prev.is_playing != tm.is_playing;

    if !tm.title.is_empty() || !obs.is_playing {
        *TRACK_META.write().unwrap() = tm.clone();
    }
    update_track_clock_snapshot(TrackClockSnapshot {
        active: obs.is_open,
        is_playing: obs.is_playing,
        title: tm.title.clone(),
        artist: tm.artist.clone(),
        style_hint: tm.style_hint.clone(),
        bpm: tm.bpm,
        energy: tm.energy,
        position_ms: obs.pos_ms,
        duration_ms: tm.duration_ms,
        updated_at: Some(Instant::now()),
    });
    *MEDIA_STATE.write().unwrap() = MediaPlaybackState {
        active: obs.is_open,
        is_playing: obs.is_playing,
        app: obs.app,
        device_name: dev_name,
        is_remote_device: is_remote,
        title: tm.title.clone(),
        artist: tm.artist.clone(),
        album: tm.album.clone(),
        genre: tm.genre.clone(),
        bpm: tm.bpm,
        energy: tm.energy,
        position_ms: obs.pos_ms,
        duration_ms: tm.duration_ms,
        album_art_url: tm.album_art_url.clone(),
        palette: tm.palette.clone(),
        style_hint: tm.style_hint.clone(),
        source: obs.source.to_string(),
        updated_at: Some(now),
    };

    if changed && !tm.title.is_empty() {
        coord.on_track_changed(tm.clone());
    }

    // Auto-Music trigger mode handling ("play" vs "open") with pause/idle deadband
    apply_auto_music_tick(obs.is_open, obs.is_playing, &tm.style_hint, coord);
}

async fn valid_spotify_token(client: &reqwest::Client, cfg: &AudioConfig) -> Option<String> {
    if let Some(acc) = cfg.spotify_access_token.as_deref().filter(|s| !s.is_empty()) {
        if cfg.spotify_refresh_token.as_deref().unwrap_or("").is_empty() {
            return Some(acc.to_string());
        }
    }
    {
        let g = SPOTIFY_TOKEN.lock().unwrap();
        if !g.0.is_empty() && g.1.map(|e| e > Instant::now() + Duration::from_secs(30)).unwrap_or(false) {
            return Some(g.0.clone());
        }
    }
    let ref_tok = cfg.spotify_refresh_token.as_deref().filter(|s| !s.is_empty())?;
    let cid = cfg.spotify_client_id.as_deref().filter(|s| !s.is_empty())?;
    let mut form = vec![("grant_type", "refresh_token"), ("refresh_token", ref_tok)];
    if cfg.spotify_client_secret.as_deref().unwrap_or("").is_empty() {
        form.push(("client_id", cid));
    }
    let mut req = client.post("https://accounts.spotify.com/api/token").form(&form);
    if let Some(sec) = cfg.spotify_client_secret.as_deref().filter(|s| !s.is_empty()) {
        req = req.header("Authorization", format!("Basic {}", B64.encode(format!("{cid}:{sec}"))));
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let v = resp.json::<serde_json::Value>().await.ok()?;
    let tok = v.get("access_token")?.as_str()?.to_string();
    let exp = v.get("expires_in").and_then(|e| e.as_u64()).unwrap_or(3600);
    *SPOTIFY_TOKEN.lock().unwrap() = (tok.clone(), Some(Instant::now() + Duration::from_secs(exp)));
    Some(tok)
}

pub fn start_media_sync_watcher(coord: Arc<dyn EffectCoordinator>, rt_handle: tokio::runtime::Handle) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_default();

    // Platform watcher (WinRT GSMTC + EnumWindows on Windows, playerctl/MPRIS on Linux)
    {
        let c = client.clone();
        let co = Arc::clone(&coord);
        let rh = rt_handle.clone();
        spawn_platform_watcher(Arc::clone(&stop), move |obs| {
            process_observed_media(obs, &co, &c, &rh);
        });
    }
    #[cfg(not(windows))]
    {
        let c = client.clone();
        let co = Arc::clone(&coord);
        let rh = rt_handle.clone();
        spawn_linux_mpris_watcher(Arc::clone(&stop), move |obs| {
            process_observed_media(obs, &co, &c, &rh);
        });
    }

    // Periodic 500ms deadband evaluation so paused/idle media always restores on time
    {
        let stop_db = Arc::clone(&stop);
        let coord_db = Arc::clone(&coord);
        let _ = rt_handle.spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            while !stop_db.load(Ordering::Relaxed) {
                tick.tick().await;
                let ms = get_media_playback_state();
                apply_auto_music_tick(ms.active, ms.is_playing, &ms.style_hint, &coord_db);
            }
        });
    }

    // Spotify Connect OAuth Web API poller (/v1/me/player)
    let stop_api = Arc::clone(&stop);
    let rh_api = rt_handle.clone();
    let _ = rt_handle.spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_millis(1250));
        while !stop_api.load(Ordering::Relaxed) {
            tick.tick().await;
            let cfg = get_audio_config();
            if cfg.spotify_refresh_token.as_deref().unwrap_or("").is_empty()
                && cfg.spotify_access_token.as_deref().unwrap_or("").is_empty()
            {
                continue;
            }
            let Some(tok) = valid_spotify_token(&client, &cfg).await else { continue };
            let Ok(resp) = client
                .get("https://api.spotify.com/v1/me/player")
                .bearer_auth(tok)
                .send()
                .await
            else {
                continue;
            };
            if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
                *SPOTIFY_TOKEN.lock().unwrap() = (String::new(), None);
                continue;
            }
            if resp.status() == reqwest::StatusCode::NO_CONTENT {
                process_observed_media(
                    ObservedMedia {
                        app: "Spotify".to_string(),
                        is_open: false,
                        is_playing: false,
                        source: "spotify_api_connect",
                        ..Default::default()
                    },
                    &coord,
                    &client,
                    &rh_api,
                );
                continue;
            }
            if resp.status() != reqwest::StatusCode::OK {
                continue;
            }
            let Ok(v) = resp.json::<serde_json::Value>().await else { continue };
            let title = v.pointer("/item/name").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let is_playing = v.get("is_playing").and_then(|x| x.as_bool()).unwrap_or(false);
            if title.is_empty() {
                if !is_playing {
                    process_observed_media(
                        ObservedMedia {
                            app: "Spotify".to_string(),
                            is_open: true,
                            is_playing: false,
                            source: "spotify_api_connect",
                            ..Default::default()
                        },
                        &coord,
                        &client,
                        &rh_api,
                    );
                }
                continue;
            }
            let pos_ms = v.get("progress_ms").and_then(|x| x.as_i64()).unwrap_or(0);
            let dur_ms = v.pointer("/item/duration_ms").and_then(|x| x.as_i64()).unwrap_or(0);
            let artists = v
                .pointer("/item/artists")
                .and_then(|a| a.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|x| x.get("name").and_then(|n| n.as_str()))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            let album = v.pointer("/item/album/name").and_then(|x| x.as_str()).unwrap_or("").to_string();
            let art_url = v
                .pointer("/item/album/images/0/url")
                .and_then(|x| x.as_str())
                .unwrap_or("")
                .to_string();
            let dname = v.pointer("/device/name").and_then(|x| x.as_str()).unwrap_or("");
            let dtype = v.pointer("/device/type").and_then(|x| x.as_str()).unwrap_or("");
            let device_name = if !dname.is_empty() && !dtype.is_empty() {
                format!("{dname} ({dtype})")
            } else {
                dname.to_string()
            };
            process_observed_media(
                ObservedMedia {
                    app: "Spotify".to_string(),
                    device_name,
                    is_open: true,
                    is_playing,
                    title,
                    artist: artists,
                    album,
                    art_url,
                    pos_ms,
                    dur_ms,
                    source: "spotify_api_connect",
                },
                &coord,
                &client,
                &rh_api,
            );
        }
    });

    stop
}

pub fn set_manual_track_metadata(mut meta: TrackMetadata) -> TrackMetadata {
    meta.last_update = Some(Utc::now());
    classify_music_style_and_palette(&mut meta);
    *TRACK_META.write().unwrap() = meta.clone();
    meta
}

pub fn current_audio_state_for_effects() -> arco_core::AudioState {
    let st = get_capture_audio_state();
    if st.last_update.map(|u| (Utc::now() - u).num_milliseconds().abs() < 1200).unwrap_or(false) {
        st
    } else {
        arco_core::AudioState::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Rgb};

    #[test]
    fn music_themes_all_11_registered_and_classifier_works() {
        assert_eq!(MUSIC_THEMES.len(), 12);
        assert!(MUSIC_THEMES.iter().any(|m| m.id == "music_waterfall"));
        let mut tm = TrackMetadata {
            artist: "Carpenter Brut".to_string(),
            title: "Turbo Killer".to_string(),
            ..Default::default()
        };
        classify_music_style_and_palette(&mut tm);
        assert_eq!(tm.style_hint, "music_synthwave_audio");
        assert_eq!(tm.palette.len(), 4);
    }

    #[test]
    fn palette_extractor_reads_png_hues() {
        let mut img: ImageBuffer<Rgb<u8>, Vec<u8>> = ImageBuffer::new(32, 32);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = if x < 16 { Rgb([0, 240, 255]) } else { Rgb([255, 0, 128]) };
        }
        let mut png_bytes = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png_bytes, image::ImageFormat::Png).unwrap();
        let pal = extract_palette_from_image_bytes(png_bytes.get_ref()).unwrap();
        assert_eq!(pal.len(), 4);
    }

    #[test]
    fn auto_music_waits_for_deadband_then_restores_selected_theme() {
        let cfg = AudioConfig::default();
        let mut st = AutoMusicState::default();
        let t0 = Instant::now();

        let a1 = evaluate_auto_music(t0, true, true, true, "music_spectrum", &cfg, "cyberpunk", "weather_metrics", &mut st);
        assert_eq!(a1, Some(AutoMusicAction::StartAutoMusic("music_spectrum".to_string())));

        // Pause starts deadband timer; stay on music_spectrum before 4.0s
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(1), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st), None);
        assert_eq!(evaluate_auto_music(t0 + Duration::from_millis(4500), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st), None);
        // After 4.0s deadband, restore selected theme
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_millis(5100), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st),
            Some(AutoMusicAction::RestoreTheme("cyberpunk".to_string()))
        );
    }

    #[test]
    fn auto_music_brief_pause_resume_cancels_deadband() {
        let cfg = AudioConfig::default();
        let mut st = AutoMusicState::default();
        let t0 = Instant::now();

        assert_eq!(
            evaluate_auto_music(t0, true, true, true, "music_spectrum", &cfg, "aurora", "weather_metrics", &mut st),
            Some(AutoMusicAction::StartAutoMusic("music_spectrum".to_string()))
        );
        // Pause for 2s then resume -> cancels deadband
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(1), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st), None);
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(3), true, true, true, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st), None);
        // New pause starts a fresh 4s deadband
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(4), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st), None);
        assert_eq!(evaluate_auto_music(t0 + Duration::from_millis(7500), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st), None);
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_millis(8100), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st),
            Some(AutoMusicAction::RestoreTheme("aurora".to_string()))
        );
    }

    #[test]
    fn auto_music_recovers_idle_stuck_visualizer_and_respects_manual_override() {
        let cfg = AudioConfig::default();
        let mut st = AutoMusicState::default();
        let t0 = Instant::now();

        // Starting stuck on music_spectrum with paused media and silent audio recovers to fallback after deadband
        assert_eq!(evaluate_auto_music(t0, true, false, false, "music_spectrum", &cfg, "music_spectrum", "synthwave", &mut st), None);
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_millis(4100), true, false, false, "music_spectrum", &cfg, "music_spectrum", "synthwave", &mut st),
            Some(AutoMusicAction::RestoreTheme("synthwave".to_string()))
        );

        // Playing triggers visualizer; manual switch to aurora suppresses re-entry until idle
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(5), true, true, true, "music_spectrum", &cfg, "synthwave", "synthwave", &mut st),
            Some(AutoMusicAction::StartAutoMusic("music_spectrum".to_string()))
        );
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(6), true, true, true, "music_spectrum", &cfg, "aurora", "synthwave", &mut st), None);
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(7), true, true, true, "music_spectrum", &cfg, "aurora", "synthwave", &mut st), None);
        // Going idle clears suppression
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(8), true, false, false, "music_spectrum", &cfg, "aurora", "synthwave", &mut st), None);
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(9), true, true, true, "music_spectrum", &cfg, "aurora", "synthwave", &mut st),
            Some(AutoMusicAction::StartAutoMusic("music_spectrum".to_string()))
        );

        // Blackout ("off") is never woken
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(10), true, true, true, "music_spectrum", &cfg, "off", "aurora", &mut st), None);
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(15), true, false, false, "music_spectrum", &cfg, "off", "aurora", &mut st), None);
    }
}
