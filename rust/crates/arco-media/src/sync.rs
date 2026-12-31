use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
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
use crate::art_cache::{
    clean_search_token, extract_album_art_colors_from_bytes, get_music_art_cache_stats,
    lookup_track_or_album, record_live_art_fetch, store_cached_art_entry, CacheLookup,
    CachedArtEntry, MusicArtCacheStats,
};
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
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub highlight_hex: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_cols: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_top_cols: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub art_source: String,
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
    pub extra_colors: Option<Vec<String>>,
    pub color_motion: Option<String>,
    pub color_motion_speed: Option<f64>,
    pub auto_expand_palette: Option<bool>,
    pub blend_theme: Option<String>,
    pub blend_theme_mix: Option<f64>,
    pub auto_adopt_underlying_theme: Option<bool>,
    pub underlying_theme_mix: Option<f64>,
    pub game_music_fusion: Option<String>,
    pub game_music_trigger: Option<String>,
    pub game_music_spectrum_mix: Option<f64>,
    pub game_music_beat_mix: Option<f64>,
    pub game_music_palette_mix: Option<f64>,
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
    pub cache_stats: MusicArtCacheStats,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub auto_music_underlying_theme: String,
}

#[derive(Clone, Default)]
struct EnrichResult {
    bpm: f64,
    energy: f64,
    genre: String,
    album: String,
    duration_ms: i64,
    album_art_url: String,
    palette: Vec<String>,
    highlight_hex: String,
    spectrum_cols: Vec<String>,
    spectrum_top_cols: Vec<String>,
    art_source: String,
}

impl From<CachedArtEntry> for EnrichResult {
    fn from(e: CachedArtEntry) -> Self {
        Self {
            bpm: e.bpm,
            energy: if e.energy > 0.0 { e.energy } else { 0.75 },
            genre: e.genre,
            album: e.album,
            duration_ms: e.duration_ms,
            album_art_url: e.album_art_url,
            palette: e.palette,
            highlight_hex: e.highlight_hex,
            spectrum_cols: e.spectrum_cols,
            spectrum_top_cols: e.spectrum_top_cols,
            art_source: e.art_source,
        }
    }
}

static MEDIA_STATE: LazyLock<RwLock<MediaPlaybackState>> = LazyLock::new(|| RwLock::new(MediaPlaybackState::default()));
static TRACK_META: LazyLock<RwLock<TrackMetadata>> = LazyLock::new(|| RwLock::new(TrackMetadata::default()));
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

pub fn get_auto_music_underlying_theme() -> Option<String> {
    let am = AUTO_MUSIC.lock().unwrap();
    if am.active
        && !am.return_effect.is_empty()
        && !is_transient_effect(&am.return_effect)
        && !is_dedicated_music_effect(&am.return_effect)
    {
        Some(am.return_effect.clone())
    } else {
        None
    }
}

fn is_game_effect(eff: &str) -> bool {
    eff.starts_with("game_") || eff == "controller_hud"
}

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
    if is_game_effect(cur_eff) {
        // Keep the running game active so Game + Music Fusion layers both together.
        // Never mark suppressed so exiting the game hands off cleanly to music if still playing.
        state.active = false;
        state.idle_since = None;
        state.suppressed_until_idle = false;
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
        cache_stats: get_music_art_cache_stats(),
        auto_music_underlying_theme: get_auto_music_underlying_theme().unwrap_or_default(),
    }
}

pub fn get_music_audio_config() -> AudioConfig {
    get_audio_config()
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
    if let Some(v) = patch.extra_colors { cfg.extra_colors = v; }
    if let Some(v) = patch.color_motion { cfg.color_motion = v; }
    if let Some(v) = patch.color_motion_speed { cfg.color_motion_speed = v; }
    if let Some(v) = patch.auto_expand_palette { cfg.auto_expand_palette = v; }
    if let Some(v) = patch.blend_theme { cfg.blend_theme = v; }
    if let Some(v) = patch.blend_theme_mix { cfg.blend_theme_mix = v; }
    if let Some(v) = patch.auto_adopt_underlying_theme { cfg.auto_adopt_underlying_theme = v; }
    if let Some(v) = patch.underlying_theme_mix { cfg.underlying_theme_mix = v; }
    if let Some(v) = patch.game_music_fusion { cfg.game_music_fusion = v; }
    if let Some(v) = patch.game_music_trigger { cfg.game_music_trigger = v; }
    if let Some(v) = patch.game_music_spectrum_mix { cfg.game_music_spectrum_mix = v; }
    if let Some(v) = patch.game_music_beat_mix { cfg.game_music_beat_mix = v; }
    if let Some(v) = patch.game_music_palette_mix { cfg.game_music_palette_mix = v; }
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

pub fn modify_music_extra_colors(mode: &str, colors: &[String]) -> anyhow::Result<MusicFullStatus> {
    let mut cfg = get_audio_config();
    match mode.trim().to_ascii_lowercase().as_str() {
        "add" => {
            for raw in colors {
                if let Some(c) = arco_core::Color::try_from_hex(raw) {
                    let hx = c.to_hex();
                    if !cfg.extra_colors.contains(&hx) {
                        cfg.extra_colors.push(hx);
                    }
                }
            }
        }
        "remove" => {
            let remove_set: HashSet<String> = colors
                .iter()
                .filter_map(|raw| arco_core::Color::try_from_hex(raw).map(|c| c.to_hex()))
                .collect();
            cfg.extra_colors.retain(|hx| !remove_set.contains(hx));
        }
        "set" => {
            cfg.extra_colors = colors
                .iter()
                .filter_map(|raw| arco_core::Color::try_from_hex(raw).map(|c| c.to_hex()))
                .collect();
        }
        "clear" => {
            cfg.extra_colors.clear();
        }
        other => anyhow::bail!("unsupported palette mode: {other}"),
    }
    let _ = save_audio_config(cfg)?;
    Ok(get_music_full_status())
}

pub fn extract_palette_from_image_bytes(bytes: &[u8]) -> Option<Vec<String>> {
    extract_album_art_colors_from_bytes(bytes).map(|c| c.palette)
}

const HTTP_USER_AGENT: &str = "arcobocconotto/3.4.0 (https://github.com/sworrl/arcobocconotto)";

fn encode_q(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn build_http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(6))
        .user_agent(HTTP_USER_AGENT)
        .build()
        .unwrap_or_default()
}

async fn fetch_enrichment(
    client: &reqwest::Client,
    title: &str,
    artist: &str,
    album_hint: &str,
    existing_art: &str,
) -> EnrichResult {
    let mut res = EnrichResult {
        bpm: 0.0,
        energy: 0.75,
        genre: String::new(),
        album: album_hint.trim().to_string(),
        duration_ms: 0,
        album_art_url: existing_art.trim().to_string(),
        palette: Vec::new(),
        highlight_hex: String::new(),
        spectrum_cols: Vec::new(),
        spectrum_top_cols: Vec::new(),
        art_source: if !existing_art.trim().is_empty() { "player".to_string() } else { String::new() },
    };
    let a_clean = clean_search_token(artist);
    let t_clean = clean_search_token(title);
    let alb_clean = clean_search_token(album_hint);
    let mut caa_bytes: Option<Vec<u8>> = None;

    // 1. Deezer (fast, keyless, provides cover_big, album title, duration, and BPM)
    if !a_clean.is_empty() || !t_clean.is_empty() {
        let mut queries = Vec::new();
        let mut qparts = Vec::new();
        if !a_clean.is_empty() { qparts.push(format!("artist:\"{a_clean}\"")); }
        if !t_clean.is_empty() { qparts.push(format!("track:\"{t_clean}\"")); }
        if !qparts.is_empty() { queries.push(qparts.join(" ")); }
        let plain = format!("{a_clean} {t_clean}").trim().to_string();
        if !plain.is_empty() { queries.push(plain); }

        for qraw in queries {
            let url_str = format!("https://api.deezer.com/search?limit=3&q={}", encode_q(&qraw));
            if let Ok(resp) = client.get(&url_str).send().await {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if let Some(arr) = val.get("data").and_then(|d| d.as_array()) {
                        let a_low = a_clean.to_lowercase();
                        let hit = arr
                            .iter()
                            .find(|h| {
                                !a_low.is_empty()
                                    && h.pointer("/artist/name")
                                        .and_then(|s| s.as_str())
                                        .map(|s| s.to_lowercase().contains(&a_low))
                                        .unwrap_or(false)
                            })
                            .or_else(|| arr.first());
                        if let Some(hit) = hit {
                            if res.duration_ms <= 0 {
                                if let Some(dur) = hit.get("duration").and_then(|v| v.as_i64()) {
                                    res.duration_ms = dur * 1000;
                                }
                            }
                            if res.album.is_empty() {
                                if let Some(alb) = hit.pointer("/album/title").and_then(|v| v.as_str()) {
                                    res.album = alb.to_string();
                                }
                            }
                            if res.album_art_url.is_empty() {
                                if let Some(u) = hit
                                    .pointer("/album/cover_big")
                                    .or_else(|| hit.pointer("/album/cover_medium"))
                                    .and_then(|v| v.as_str())
                                {
                                    res.album_art_url = u.to_string();
                                    res.art_source = "deezer".to_string();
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
                            break;
                        }
                    }
                }
            }
            if !res.album_art_url.is_empty() {
                break;
            }
        }
        if res.album_art_url.is_empty() && !alb_clean.is_empty() {
            let aq = format!("{a_clean} {alb_clean}").trim().to_string();
            let url_str = format!("https://api.deezer.com/search/album?limit=3&q={}", encode_q(&aq));
            if let Ok(resp) = client.get(&url_str).send().await {
                if let Ok(val) = resp.json::<serde_json::Value>().await {
                    if let Some(hit) = val.get("data").and_then(|d| d.as_array()).and_then(|a| a.first()) {
                        if let Some(u) = hit
                            .get("cover_big")
                            .or_else(|| hit.get("cover_medium"))
                            .and_then(|v| v.as_str())
                        {
                            res.album_art_url = u.to_string();
                            res.art_source = "deezer".to_string();
                        }
                    }
                }
            }
        }
    }

    // 2. Apple iTunes Search (high-res 600x600 cover, genre, album)
    if res.album_art_url.is_empty() || res.genre.is_empty() || res.album.is_empty() {
        let term = format!("{a_clean} {t_clean}").trim().to_string();
        if !term.is_empty() {
            let url_str = format!("https://itunes.apple.com/search?media=music&entity=song&limit=5&term={}", encode_q(&term));
            if let Ok(resp) = client.get(&url_str).send().await {
                if let Ok(v) = resp.json::<serde_json::Value>().await {
                    if let Some(arr) = v.get("results").and_then(|r| r.as_array()) {
                        let a_low = a_clean.to_lowercase();
                        let hit = arr
                            .iter()
                            .find(|h| {
                                !a_low.is_empty()
                                    && h.get("artistName")
                                        .and_then(|s| s.as_str())
                                        .map(|s| s.to_lowercase().contains(&a_low))
                                        .unwrap_or(false)
                            })
                            .or_else(|| arr.first());
                        if let Some(hit) = hit {
                            if res.genre.is_empty() {
                                res.genre = hit.get("primaryGenreName").and_then(|s| s.as_str()).unwrap_or("").to_string();
                            }
                            if res.album.is_empty() {
                                res.album = hit.get("collectionName").and_then(|s| s.as_str()).unwrap_or("").to_string();
                            }
                            if res.album_art_url.is_empty() {
                                if let Some(art) = hit.get("artworkUrl100").and_then(|s| s.as_str()) {
                                    res.album_art_url = art.replace("100x100bb", "600x600bb");
                                    res.art_source = "itunes".to_string();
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
        if res.album_art_url.is_empty() && !alb_clean.is_empty() {
            let term = format!("{a_clean} {alb_clean}").trim().to_string();
            let url_str = format!("https://itunes.apple.com/search?media=music&entity=album&limit=3&term={}", encode_q(&term));
            if let Ok(resp) = client.get(&url_str).send().await {
                if let Ok(v) = resp.json::<serde_json::Value>().await {
                    if let Some(hit) = v.get("results").and_then(|r| r.as_array()).and_then(|a| a.first()) {
                        if let Some(art) = hit.get("artworkUrl100").and_then(|s| s.as_str()) {
                            res.album_art_url = art.replace("100x100bb", "600x600bb");
                            res.art_source = "itunes".to_string();
                        }
                        if res.genre.is_empty() {
                            res.genre = hit.get("primaryGenreName").and_then(|s| s.as_str()).unwrap_or("").to_string();
                        }
                    }
                }
            }
        }
    }

    // 3. MusicBrainz + Cover Art Archive fallback
    if res.album_art_url.is_empty() && (!t_clean.is_empty() || !alb_clean.is_empty()) {
        let mb_url = if !alb_clean.is_empty() && !a_clean.is_empty() {
            let q = format!("release:\"{alb_clean}\" AND artist:\"{a_clean}\"");
            format!("https://musicbrainz.org/ws/2/release/?fmt=json&limit=3&query={}", encode_q(&q))
        } else if !a_clean.is_empty() {
            let q = format!("recording:\"{t_clean}\" AND artist:\"{a_clean}\"");
            format!("https://musicbrainz.org/ws/2/recording/?fmt=json&limit=3&query={}", encode_q(&q))
        } else {
            let q = format!("recording:\"{t_clean}\"");
            format!("https://musicbrainz.org/ws/2/recording/?fmt=json&limit=3&query={}", encode_q(&q))
        };
        if let Ok(resp) = client.get(&mb_url).header(reqwest::header::USER_AGENT, HTTP_USER_AGENT).send().await {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                let mut rel_ids: Vec<(String, String)> = Vec::new();
                if let Some(rels) = v.get("releases").and_then(|x| x.as_array()) {
                    for r in rels.iter().take(3) {
                        if let Some(id) = r.get("id").and_then(|x| x.as_str()) {
                            let ttl = r.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
                            rel_ids.push((id.to_string(), ttl));
                        }
                    }
                }
                if let Some(recs) = v.get("recordings").and_then(|x| x.as_array()) {
                    for rec in recs.iter().take(3) {
                        if res.genre.is_empty() {
                            if let Some(tag) = rec.pointer("/tags/0/name").and_then(|x| x.as_str()) {
                                res.genre = tag.to_string();
                            }
                        }
                        if let Some(rels) = rec.get("releases").and_then(|x| x.as_array()) {
                            for r in rels.iter().take(2) {
                                if let Some(id) = r.get("id").and_then(|x| x.as_str()) {
                                    let ttl = r.get("title").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                    rel_ids.push((id.to_string(), ttl));
                                }
                            }
                        }
                    }
                }
                for (mbid, rtitle) in rel_ids.into_iter().take(4) {
                    let caa_url = format!("https://coverartarchive.org/release/{mbid}/front-250");
                    if let Ok(cresp) = client.get(&caa_url).header(reqwest::header::USER_AGENT, HTTP_USER_AGENT).send().await {
                        if cresp.status().is_success() {
                            if let Ok(b) = cresp.bytes().await {
                                if !b.is_empty() && extract_album_art_colors_from_bytes(&b).is_some() {
                                    res.album_art_url = caa_url;
                                    res.art_source = "musicbrainz_caa".to_string();
                                    if res.album.is_empty() && !rtitle.is_empty() {
                                        res.album = rtitle;
                                    }
                                    caa_bytes = Some(b.to_vec());
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // 4. TheAudioDB fallback
    if res.album_art_url.is_empty() && !a_clean.is_empty() {
        let tadb_url = if !t_clean.is_empty() {
            format!(
                "https://www.theaudiodb.com/api/v1/json/2/searchtrack.php?s={}&t={}",
                encode_q(&a_clean),
                encode_q(&t_clean)
            )
        } else {
            format!(
                "https://www.theaudiodb.com/api/v1/json/2/searchalbum.php?s={}&a={}",
                encode_q(&a_clean),
                encode_q(&alb_clean)
            )
        };
        if let Ok(resp) = client.get(&tadb_url).send().await {
            if let Ok(v) = resp.json::<serde_json::Value>().await {
                let hit = v
                    .get("track")
                    .or_else(|| v.get("album"))
                    .and_then(|x| x.as_array())
                    .and_then(|a| a.first());
                if let Some(hit) = hit {
                    if let Some(thumb) = hit
                        .get("strAlbumThumb")
                        .or_else(|| hit.get("strTrackThumb"))
                        .and_then(|s| s.as_str())
                        .filter(|s| s.starts_with("http"))
                    {
                        res.album_art_url = thumb.to_string();
                        res.art_source = "theaudiodb".to_string();
                    }
                    if res.album.is_empty() {
                        res.album = hit.get("strAlbum").and_then(|s| s.as_str()).unwrap_or("").to_string();
                    }
                    if res.genre.is_empty() {
                        res.genre = hit.get("strGenre").and_then(|s| s.as_str()).unwrap_or("").to_string();
                    }
                }
            }
        }
    }

    // Extract 4-color dominant palette + 20-column horizontal/vertical cover slices + bright highlight.
    let fetched_bytes = if let Some(b) = caa_bytes {
        Some(b)
    } else if res.album_art_url.starts_with("http") {
        match client
            .get(&res.album_art_url)
            .header(reqwest::header::USER_AGENT, HTTP_USER_AGENT)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => resp.bytes().await.ok().map(|b| b.to_vec()),
            _ => None,
        }
    } else {
        None
    };
    if let Some(bytes) = fetched_bytes {
        if let Some(art) = extract_album_art_colors_from_bytes(&bytes) {
            res.palette = art.palette;
            res.highlight_hex = art.highlight_hex;
            res.spectrum_cols = art.spectrum_cols;
            res.spectrum_top_cols = art.spectrum_top_cols;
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
    let enriched: Option<EnrichResult> = if !obs.title.is_empty() {
        let lookup = lookup_track_or_album(&obs.artist, &obs.title, &obs.album);
        let (immediate, need_fetch) = match lookup {
            CacheLookup::TrackHit(e) => {
                let has_cols = e.spectrum_cols.len() == 20;
                let mut er = EnrichResult::from(e);
                er.art_source = "cache_track".to_string();
                (Some(er), !has_cols)
            }
            CacheLookup::AlbumHit(e) => {
                let need_bpm = e.bpm <= 0.0;
                let er = EnrichResult::from(e);
                (Some(er), need_bpm)
            }
            CacheLookup::Miss => (None, true),
        };
        if need_fetch {
            let mut inf = ENRICH_IN_FLIGHT.lock().unwrap();
            if !inf.contains(&key) {
                inf.insert(key.clone());
                drop(inf);
                let c = http_client.clone();
                let k = key.clone();
                let t = obs.title.clone();
                let a = obs.artist.clone();
                let alb = obs.album.clone();
                let art = obs.art_url.clone();
                let prev_imm = immediate.clone();
                let coord_c = Arc::clone(coord);
                rt_handle.spawn(async move {
                    record_live_art_fetch();
                    let fetched = fetch_enrichment(&c, &t, &a, &alb, &art).await;
                    // Never clobber a valid cached album palette with an empty live result
                    let res = if let Some(ref base) = prev_imm {
                        if fetched.spectrum_cols.is_empty() && !base.spectrum_cols.is_empty() {
                            let mut merged = base.clone();
                            if fetched.bpm > 0.0 { merged.bpm = fetched.bpm; }
                            if !fetched.genre.is_empty() && merged.genre.is_empty() { merged.genre = fetched.genre.clone(); }
                            if fetched.duration_ms > 0 && merged.duration_ms <= 0 { merged.duration_ms = fetched.duration_ms; }
                            merged
                        } else {
                            fetched
                        }
                    } else {
                        fetched
                    };
                    if !res.palette.is_empty() || !res.spectrum_cols.is_empty() {
                        store_cached_art_entry(CachedArtEntry {
                            artist: a.clone(),
                            album: if !res.album.is_empty() { res.album.clone() } else { alb.clone() },
                            title: t.clone(),
                            genre: res.genre.clone(),
                            bpm: res.bpm,
                            energy: res.energy,
                            duration_ms: res.duration_ms,
                            album_art_url: res.album_art_url.clone(),
                            palette: res.palette.clone(),
                            highlight_hex: res.highlight_hex.clone(),
                            spectrum_cols: res.spectrum_cols.clone(),
                            spectrum_top_cols: res.spectrum_top_cols.clone(),
                            art_source: res.art_source.clone(),
                            ..Default::default()
                        });
                    }
                    ENRICH_IN_FLIGHT.lock().unwrap().remove(&k);
                    let cur = get_media_playback_state();
                    let cur_k = format!("{} - {}", cur.artist.trim(), cur.title.trim()).to_lowercase();
                    if cur_k == k {
                        let mut tm = TrackMetadata {
                            title: cur.title.clone(),
                            artist: cur.artist.clone(),
                            album: if cur.album.is_empty() { res.album.clone() } else { cur.album.clone() },
                            genre: res.genre.clone(),
                            bpm: res.bpm,
                            energy: res.energy,
                            duration_ms: if cur.duration_ms > 0 { cur.duration_ms } else { res.duration_ms },
                            album_art_url: if cur.album_art_url.is_empty() { res.album_art_url.clone() } else { cur.album_art_url.clone() },
                            palette: res.palette.clone(),
                            highlight_hex: res.highlight_hex.clone(),
                            spectrum_cols: res.spectrum_cols.clone(),
                            spectrum_top_cols: res.spectrum_top_cols.clone(),
                            art_source: res.art_source.clone(),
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
                        updated.album = tm.album.clone();
                        updated.genre = tm.genre.clone();
                        updated.bpm = tm.bpm;
                        updated.energy = tm.energy;
                        updated.album_art_url = tm.album_art_url.clone();
                        updated.palette = tm.palette.clone();
                        updated.highlight_hex = tm.highlight_hex.clone();
                        updated.spectrum_cols = tm.spectrum_cols.clone();
                        updated.spectrum_top_cols = tm.spectrum_top_cols.clone();
                        updated.art_source = tm.art_source.clone();
                        updated.style_hint = tm.style_hint.clone();
                        *MEDIA_STATE.write().unwrap() = updated;
                        coord_c.on_track_changed(tm);
                    }
                });
            }
        }
        immediate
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
        if tm.album.is_empty() && !e.album.is_empty() { tm.album = e.album.clone(); }
        if e.bpm > 0.0 { tm.bpm = e.bpm; }
        if e.energy > 0.0 { tm.energy = e.energy; }
        if tm.album_art_url.is_empty() && !e.album_art_url.is_empty() { tm.album_art_url = e.album_art_url.clone(); }
        if tm.duration_ms <= 0 && e.duration_ms > 0 { tm.duration_ms = e.duration_ms; }
        if !e.palette.is_empty() { tm.palette = e.palette.clone(); }
        if !e.highlight_hex.is_empty() { tm.highlight_hex = e.highlight_hex.clone(); }
        if !e.spectrum_cols.is_empty() { tm.spectrum_cols = e.spectrum_cols.clone(); }
        if !e.spectrum_top_cols.is_empty() { tm.spectrum_top_cols = e.spectrum_top_cols.clone(); }
        if !e.art_source.is_empty() { tm.art_source = e.art_source.clone(); }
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
        highlight_hex: tm.highlight_hex.clone(),
        spectrum_cols: tm.spectrum_cols.clone(),
        spectrum_top_cols: tm.spectrum_top_cols.clone(),
        art_source: tm.art_source.clone(),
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
    let client = build_http_client();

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
    if meta.palette.is_empty() || meta.spectrum_cols.len() != 20 {
        match lookup_track_or_album(&meta.artist, &meta.title, &meta.album) {
            CacheLookup::TrackHit(e) => {
                if meta.palette.is_empty() { meta.palette = e.palette; }
                if meta.highlight_hex.is_empty() { meta.highlight_hex = e.highlight_hex; }
                if meta.spectrum_cols.len() != 20 { meta.spectrum_cols = e.spectrum_cols; }
                if meta.spectrum_top_cols.len() != 20 { meta.spectrum_top_cols = e.spectrum_top_cols; }
                if meta.album_art_url.is_empty() { meta.album_art_url = e.album_art_url; }
                if meta.album.is_empty() { meta.album = e.album; }
                if meta.genre.is_empty() { meta.genre = e.genre; }
                if meta.bpm <= 0.0 { meta.bpm = e.bpm; }
                meta.art_source = "cache_track".to_string();
            }
            CacheLookup::AlbumHit(e) => {
                if meta.palette.is_empty() { meta.palette = e.palette; }
                if meta.highlight_hex.is_empty() { meta.highlight_hex = e.highlight_hex; }
                if meta.spectrum_cols.len() != 20 { meta.spectrum_cols = e.spectrum_cols; }
                if meta.spectrum_top_cols.len() != 20 { meta.spectrum_top_cols = e.spectrum_top_cols; }
                if meta.album_art_url.is_empty() { meta.album_art_url = e.album_art_url; }
                if meta.genre.is_empty() { meta.genre = e.genre; }
                meta.art_source = "cache_album".to_string();
            }
            CacheLookup::Miss => {}
        }
    }
    classify_music_style_and_palette(&mut meta);
    *TRACK_META.write().unwrap() = meta.clone();
    let mut ms = MEDIA_STATE.write().unwrap();
    ms.title = meta.title.clone();
    ms.artist = meta.artist.clone();
    ms.album = meta.album.clone();
    ms.genre = meta.genre.clone();
    ms.bpm = meta.bpm;
    ms.album_art_url = meta.album_art_url.clone();
    ms.palette = meta.palette.clone();
    ms.highlight_hex = meta.highlight_hex.clone();
    ms.spectrum_cols = meta.spectrum_cols.clone();
    ms.spectrum_top_cols = meta.spectrum_top_cols.clone();
    ms.art_source = meta.art_source.clone();
    ms.style_hint = meta.style_hint.clone();
    ms.updated_at = Some(Utc::now());
    meta
}

pub async fn enrich_track_now(mut meta: TrackMetadata) -> TrackMetadata {
    if meta.title.trim().is_empty() && meta.album.trim().is_empty() {
        return set_manual_track_metadata(meta);
    }
    // Check persistent track/album cache first
    match lookup_track_or_album(&meta.artist, &meta.title, &meta.album) {
        CacheLookup::TrackHit(e) if e.spectrum_cols.len() == 20 => {
            meta.palette = e.palette;
            meta.highlight_hex = e.highlight_hex;
            meta.spectrum_cols = e.spectrum_cols;
            meta.spectrum_top_cols = e.spectrum_top_cols;
            if meta.album_art_url.is_empty() { meta.album_art_url = e.album_art_url; }
            if meta.album.is_empty() { meta.album = e.album; }
            if meta.genre.is_empty() { meta.genre = e.genre; }
            if meta.bpm <= 0.0 { meta.bpm = e.bpm; }
            meta.art_source = "cache_track".to_string();
            return set_manual_track_metadata(meta);
        }
        CacheLookup::AlbumHit(e) if e.spectrum_cols.len() == 20 => {
            meta.palette = e.palette;
            meta.highlight_hex = e.highlight_hex;
            meta.spectrum_cols = e.spectrum_cols;
            meta.spectrum_top_cols = e.spectrum_top_cols;
            if meta.album_art_url.is_empty() { meta.album_art_url = e.album_art_url; }
            if meta.genre.is_empty() { meta.genre = e.genre; }
            meta.art_source = "cache_album".to_string();
            return set_manual_track_metadata(meta);
        }
        _ => {}
    }
    let client = build_http_client();
    record_live_art_fetch();
    let res = fetch_enrichment(&client, &meta.title, &meta.artist, &meta.album, &meta.album_art_url).await;
    if !res.palette.is_empty() { meta.palette = res.palette.clone(); }
    if !res.highlight_hex.is_empty() { meta.highlight_hex = res.highlight_hex.clone(); }
    if !res.spectrum_cols.is_empty() { meta.spectrum_cols = res.spectrum_cols.clone(); }
    if !res.spectrum_top_cols.is_empty() { meta.spectrum_top_cols = res.spectrum_top_cols.clone(); }
    if meta.album_art_url.is_empty() && !res.album_art_url.is_empty() { meta.album_art_url = res.album_art_url.clone(); }
    if meta.album.is_empty() && !res.album.is_empty() { meta.album = res.album.clone(); }
    if meta.genre.is_empty() && !res.genre.is_empty() { meta.genre = res.genre.clone(); }
    if meta.bpm <= 0.0 && res.bpm > 0.0 { meta.bpm = res.bpm; }
    if meta.duration_ms <= 0 && res.duration_ms > 0 { meta.duration_ms = res.duration_ms; }
    if !res.art_source.is_empty() { meta.art_source = res.art_source.clone(); }

    if !meta.palette.is_empty() || !meta.spectrum_cols.is_empty() {
        store_cached_art_entry(CachedArtEntry {
            artist: meta.artist.clone(),
            album: meta.album.clone(),
            title: meta.title.clone(),
            genre: meta.genre.clone(),
            bpm: meta.bpm,
            energy: if meta.energy > 0.0 { meta.energy } else { 0.75 },
            duration_ms: meta.duration_ms,
            album_art_url: meta.album_art_url.clone(),
            palette: meta.palette.clone(),
            highlight_hex: meta.highlight_hex.clone(),
            spectrum_cols: meta.spectrum_cols.clone(),
            spectrum_top_cols: meta.spectrum_top_cols.clone(),
            art_source: meta.art_source.clone(),
            ..Default::default()
        });
    }
    set_manual_track_metadata(meta)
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

    #[test]
    fn auto_music_yields_to_active_games_and_resumes_on_exit() {
        let cfg = AudioConfig::default();
        let mut st = AutoMusicState::default();
        let t0 = Instant::now();

        // 1. Starting Spotify while a game is running keeps the game active (fusion handles music).
        assert_eq!(
            evaluate_auto_music(t0, true, true, true, "music_spectrum", &cfg, "game_generative", "weather_metrics", &mut st),
            None
        );

        // 2. Starting music, launching a game mid-song, then exiting back to weather_metrics while still playing
        // immediately resumes music_spectrum (not stuck suppressed).
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(1), true, true, true, "music_spectrum", &cfg, "weather_metrics", "weather_metrics", &mut st),
            Some(AutoMusicAction::StartAutoMusic("music_spectrum".to_string()))
        );
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(2), true, true, true, "music_spectrum", &cfg, "game_generative", "weather_metrics", &mut st),
            None
        );
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(3), true, true, true, "music_spectrum", &cfg, "weather_metrics", "weather_metrics", &mut st),
            Some(AutoMusicAction::StartAutoMusic("music_spectrum".to_string()))
        );

        // 3. Exiting game when Spotify is paused stays on weather_metrics.
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(4), true, false, false, "music_spectrum", &cfg, "game_generative", "weather_metrics", &mut st),
            None
        );
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(5), true, false, false, "music_spectrum", &cfg, "weather_metrics", "weather_metrics", &mut st),
            None
        );
    }

    #[test]
    fn auto_music_tracks_underlying_dynamic_theme_while_active() {
        let cfg = AudioConfig::default();
        let mut st = AutoMusicState::default();
        let t0 = Instant::now();

        assert_eq!(
            evaluate_auto_music(t0, true, true, true, "music_spectrum", &cfg, "key_gravity_well", "weather_metrics", &mut st),
            Some(AutoMusicAction::StartAutoMusic("music_spectrum".to_string()))
        );
        assert!(st.active);
        assert_eq!(st.return_effect, "key_gravity_well");

        // Pause -> deadband expires -> restores key_gravity_well and clears return_effect
        assert_eq!(evaluate_auto_music(t0 + Duration::from_secs(1), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st), None);
        assert_eq!(st.return_effect, "key_gravity_well");
        assert_eq!(
            evaluate_auto_music(t0 + Duration::from_secs(6), true, false, false, "music_spectrum", &cfg, "music_spectrum", "weather_metrics", &mut st),
            Some(AutoMusicAction::RestoreTheme("key_gravity_well".to_string()))
        );
        assert!(!st.active);
        assert!(st.return_effect.is_empty());
    }
}
