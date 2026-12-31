use chrono::{DateTime, Utc};
use rustfft::{num_complex::Complex, Fft, FftPlanner};
use serde::{Deserialize, Serialize};
use std::f64::consts::{PI, TAU};
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};

use arco_core::AudioConfig;

pub const SOURCE_AUTO: &str = "auto";
pub const SOURCE_LOOPBACK: &str = "loopback";
pub const SOURCE_ROOM_MIC: &str = "room_mic";
pub const SOURCE_LINE_IN: &str = "line_in";
pub const SOURCE_SPOTIFY_CONNECT: &str = "spotify_connect";

pub const FFT_WINDOW_SIZE: usize = 4096;
pub const BAND_EDGES_HZ: [f64; 9] = [20.0, 62.0, 130.0, 260.0, 520.0, 1100.0, 2400.0, 5400.0, 14000.0];
pub const BAND_WEIGHTS: [f64; 8] = [0.82, 0.96, 1.05, 1.12, 1.18, 1.28, 1.45, 1.65];
pub const BAND20_EDGES_HZ: [f64; 21] = [
    30.0, 42.0, 58.0, 80.0, 110.0, 150.0, 205.0, 280.0, 385.0, 525.0,
    720.0, 990.0, 1350.0, 1850.0, 2550.0, 3500.0, 4800.0, 6600.0, 9000.0, 12200.0, 16000.0,
];
pub const BAND20_TILT_DB: [f64; 20] = [
    -1.5, -1.0, -0.5, 0.0, 0.2, 0.4, 0.6, 0.9, 1.2, 1.5,
    1.8, 2.1, 2.5, 2.9, 3.3, 3.7, 4.1, 4.5, 4.8, 5.0,
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AudioEndpointInfo {
    pub id: String,
    pub name: String,
    pub flow: String,
    pub is_default: bool,
    pub is_line_in: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DSPFrame {
    pub level: f64,
    pub beat: f64,
    pub bands: [f64; 8],
    #[serde(default)]
    pub bands20: [f64; 20],
    pub kick: f64,
    pub snare: f64,
    pub hihat: f64,
    pub flux: f64,
    #[serde(default)]
    pub auto_gain_db: f64,
    pub raw_peak: f64,
    pub signal_detected: bool,
    pub source: String,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AudioTelemetry {
    pub capture_source: String,
    pub active_backend: String,
    pub device_name: String,
    pub sample_rate: i32,
    pub signal_detected: bool,
    pub raw_peak: f64,
    pub level: f64,
    pub beat: f64,
    pub kick: f64,
    pub snare: f64,
    pub hihat: f64,
    pub flux: f64,
    #[serde(default)]
    pub auto_gain_db: f64,
    pub bpm: f64,
    pub bands: [f64; 8],
    #[serde(default)]
    pub bands20: [f64; 20],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub available_devices: Vec<AudioEndpointInfo>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_error: String,
    pub updated_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default)]
pub struct TrackClockSnapshot {
    pub active: bool,
    pub is_playing: bool,
    pub title: String,
    pub artist: String,
    pub style_hint: String,
    pub bpm: f64,
    pub energy: f64,
    pub position_ms: i64,
    pub duration_ms: i64,
    pub updated_at: Option<Instant>,
}

static AUDIO_CFG: LazyLock<RwLock<AudioConfig>> = LazyLock::new(|| RwLock::new(AudioConfig::load()));
static AUDIO_TEL: LazyLock<RwLock<AudioTelemetry>> = LazyLock::new(|| RwLock::new(AudioTelemetry::default()));
static LATEST_DSP: LazyLock<RwLock<(DSPFrame, Option<Instant>)>> = LazyLock::new(|| RwLock::new((DSPFrame::default(), None)));
static TRACK_CLOCK: LazyLock<RwLock<TrackClockSnapshot>> = LazyLock::new(|| RwLock::new(TrackClockSnapshot::default()));

pub fn get_audio_config() -> AudioConfig {
    AUDIO_CFG.read().unwrap().clone()
}

pub fn save_audio_config(mut cfg: AudioConfig) -> anyhow::Result<AudioConfig> {
    cfg.sanitize();
    cfg.save()?;
    *AUDIO_CFG.write().unwrap() = cfg.clone();
    Ok(cfg)
}

pub fn set_audio_telemetry(tel: AudioTelemetry) {
    *AUDIO_TEL.write().unwrap() = tel;
}

pub fn get_audio_telemetry() -> AudioTelemetry {
    let mut tel = AUDIO_TEL.read().unwrap().clone();
    if tel.capture_source.is_empty() {
        tel.capture_source = get_audio_config().capture_source;
    }
    tel
}

pub fn set_latest_dsp_frame(frame: DSPFrame) {
    *LATEST_DSP.write().unwrap() = (frame, Some(Instant::now()));
}

pub fn get_latest_dsp_frame() -> DSPFrame {
    let g = LATEST_DSP.read().unwrap();
    if let Some(at) = g.1 {
        if at.elapsed() <= Duration::from_millis(1200) {
            return g.0.clone();
        }
    }
    DSPFrame {
        updated_at: Some(Utc::now()),
        ..Default::default()
    }
}

pub fn update_track_clock_snapshot(snap: TrackClockSnapshot) {
    *TRACK_CLOCK.write().unwrap() = snap;
}

pub fn get_track_clock_snapshot() -> TrackClockSnapshot {
    TRACK_CLOCK.read().unwrap().clone()
}

struct AnalyzerInner {
    ring: [f64; FFT_WINDOW_SIZE],
    ring_pos: usize,
    ring_filled: usize,
    hann: [f64; FFT_WINDOW_SIZE],
    fft: Arc<dyn Fft<f64>>,
    noise_floor: [f64; 8],
    band_peak_agc: [f64; 8],
    prev_band_norm: [f64; 8],
    flux_mean: f64,
    kick_mean: f64,
    snare_mean: f64,
    hihat_mean: f64,
    env_level: f64,
    env_beat: f64,
    env_kick: f64,
    env_snare: f64,
    env_hihat: f64,
    env_bands: [f64; 8],
    noise_floor20: [f64; 20],
    global_ref_db: f64,
    agc_rms_db: f64,
    agc_gain_db: f64,
    agc_settled: bool,
    silence_secs: f64,
    spec_ceil_db: f64,
    spec_floor_db: f64,
    spec_settled: bool,
    prev_band20: [f64; 20],
    env_bands20: [f64; 20],
    last_eval: Option<Instant>,
    last_beat: Option<Instant>,
    last_bpm_beat: Option<Instant>,
    bpm_estimate: f64,
}

pub struct Analyzer {
    inner: Mutex<AnalyzerInner>,
}

impl Analyzer {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f64>::new();
        let fft = planner.plan_fft_forward(FFT_WINDOW_SIZE);
        let mut hann = [0.0f64; FFT_WINDOW_SIZE];
        for (i, slot) in hann.iter_mut().enumerate() {
            *slot = 0.5 * (1.0 - (TAU * i as f64 / (FFT_WINDOW_SIZE - 1) as f64).cos());
        }
        Self {
            inner: Mutex::new(AnalyzerInner {
                ring: [0.0; FFT_WINDOW_SIZE],
                ring_pos: 0,
                ring_filled: 0,
                hann,
                fft,
                noise_floor: [0.0; 8],
                band_peak_agc: [0.08; 8],
                prev_band_norm: [0.0; 8],
                flux_mean: 0.0,
                kick_mean: 0.0,
                snare_mean: 0.0,
                hihat_mean: 0.0,
                env_level: 0.0,
                env_beat: 0.0,
                env_kick: 0.0,
                env_snare: 0.0,
                env_hihat: 0.0,
                env_bands: [0.0; 8],
                noise_floor20: [0.0; 20],
                global_ref_db: -36.0,
                agc_rms_db: -24.0,
                agc_gain_db: 0.0,
                agc_settled: false,
                silence_secs: 0.0,
                spec_ceil_db: -18.0,
                spec_floor_db: -48.0,
                spec_settled: false,
                prev_band20: [0.0; 20],
                env_bands20: [0.0; 20],
                last_eval: None,
                last_beat: None,
                last_bpm_beat: None,
                bpm_estimate: 0.0,
            }),
        }
    }

    pub fn reset(&self) {
        let mut a = self.inner.lock().unwrap();
        a.ring_pos = 0;
        a.ring_filled = 0;
        a.env_level = 0.0;
        a.env_beat = 0.0;
        a.env_kick = 0.0;
        a.env_snare = 0.0;
        a.env_hihat = 0.0;
        a.flux_mean = 0.0;
        a.kick_mean = 0.0;
        a.snare_mean = 0.0;
        a.hihat_mean = 0.0;
        a.env_bands = [0.0; 8];
        a.prev_band_norm = [0.0; 8];
        a.noise_floor = [0.0; 8];
        a.band_peak_agc = [0.08; 8];
        a.noise_floor20 = [0.0; 20];
        a.global_ref_db = -36.0;
        a.agc_rms_db = -24.0;
        a.agc_gain_db = 0.0;
        a.agc_settled = false;
        a.silence_secs = 0.0;
        a.spec_ceil_db = -18.0;
        a.spec_floor_db = -48.0;
        a.spec_settled = false;
        a.prev_band20 = [0.0; 20];
        a.env_bands20 = [0.0; 20];
    }

    pub fn estimated_bpm(&self) -> f64 {
        self.inner.lock().unwrap().bpm_estimate
    }

    pub fn push_and_analyze(
        &self,
        raw_mono: &[f64],
        mut sample_rate: usize,
        is_room_or_mic: bool,
        cfg: &AudioConfig,
        source_label: &str,
    ) -> DSPFrame {
        let mut a = self.inner.lock().unwrap();
        if sample_rate == 0 {
            sample_rate = 48000;
        }
        let downsampled: Vec<f64>;
        let mono = if !raw_mono.is_empty() && sample_rate > 64000 {
            let factor = (sample_rate / 48000).max(2);
            downsampled = raw_mono
                .chunks_exact(factor)
                .map(|c| c.iter().sum::<f64>() / factor as f64)
                .collect();
            sample_rate /= factor;
            &downsampled[..]
        } else {
            raw_mono
        };

        let now = Instant::now();
        let wall_dt = a
            .last_eval
            .map(|t| t.elapsed().as_secs_f64())
            .filter(|&d| d > 0.0 && d <= 0.25)
            .unwrap_or(0.018);
        let sample_dt = if !mono.is_empty() {
            (mono.len() as f64 / sample_rate as f64).clamp(0.0, 0.25)
        } else {
            0.0
        };
        let dt = wall_dt.max(sample_dt);
        a.last_eval = Some(now);

        let mut sum_sq = 0.0f64;
        let mut peak_abs = 0.0f64;
        for &s in mono {
            let pos = a.ring_pos;
            a.ring[pos] = s;
            a.ring_pos = (pos + 1) % FFT_WINDOW_SIZE;
            if a.ring_filled < FFT_WINDOW_SIZE {
                a.ring_filled += 1;
            }
            peak_abs = peak_abs.max(s.abs());
            sum_sq += s * s;
        }
        if !mono.is_empty() {
            peak_abs = peak_abs.max((sum_sq / mono.len() as f64).sqrt());
        }

        let beat_decay = (-dt / 0.11).exp();
        let hit_decay = (-dt / 0.075).exp();
        let band_decay = (-dt / 0.095).exp();
        let band20_decay = (-dt / 0.062).exp();
        let level_decay = (-dt / 0.14).exp();

        a.env_beat *= beat_decay;
        a.env_kick *= hit_decay;
        a.env_snare *= hit_decay;
        a.env_hihat *= hit_decay;

        let gate = if is_room_or_mic {
            (cfg.room_noise_gate * 0.35).max(0.0025)
        } else if cfg.auto_gain {
            0.00025
        } else {
            0.0006
        };

        if peak_abs < gate || a.ring_filled < FFT_WINDOW_SIZE {
            if peak_abs < gate {
                a.silence_secs += dt;
                a.global_ref_db = (a.global_ref_db - dt * 4.5).max(-48.0);
                if a.silence_secs > 1.5 {
                    a.agc_settled = false;
                    a.spec_settled = false;
                    a.agc_gain_db *= (-dt / 0.8).exp();
                }
            }
            a.env_level *= level_decay;
            for b in 0..8 {
                a.env_bands[b] *= band_decay;
                a.prev_band_norm[b] *= 0.85;
            }
            for b in 0..20 {
                a.env_bands20[b] *= band20_decay;
                a.prev_band20[b] *= 0.85;
            }
            return DSPFrame {
                level: a.env_level.clamp(0.0, 1.0),
                beat: a.env_beat.clamp(0.0, 1.0),
                bands: a.env_bands,
                bands20: a.env_bands20,
                kick: a.env_kick.clamp(0.0, 1.0),
                snare: a.env_snare.clamp(0.0, 1.0),
                hihat: a.env_hihat.clamp(0.0, 1.0),
                flux: 0.0,
                auto_gain_db: a.agc_gain_db,
                raw_peak: peak_abs,
                signal_detected: peak_abs >= gate && a.env_level > 0.015,
                source: source_label.to_string(),
                updated_at: Some(Utc::now()),
            };
        }

        a.silence_secs = 0.0;
        let ring_rms = (a.ring.iter().map(|&x| x * x).sum::<f64>() / FFT_WINDOW_SIZE as f64).sqrt();
        let ring_rms_db = 20.0 * (ring_rms + 1e-7).log10();
        let agc_gain = if cfg.auto_gain {
            const TARGET_RMS_DB: f64 = -16.0;
            let max_gain_db = if is_room_or_mic { 24.0 } else { 42.0 };
            if !a.agc_settled {
                a.agc_rms_db = ring_rms_db;
                a.agc_settled = true;
            } else if ring_rms_db > a.agc_rms_db {
                let alpha = 1.0 - (-dt / 0.35).exp();
                a.agc_rms_db += (ring_rms_db - a.agc_rms_db) * alpha;
            } else {
                let alpha = 1.0 - (-dt / 1.8).exp();
                a.agc_rms_db += (ring_rms_db - a.agc_rms_db) * alpha;
            }
            a.agc_gain_db = (TARGET_RMS_DB - a.agc_rms_db).clamp(-12.0, max_gain_db);
            10.0f64.powf(a.agc_gain_db / 20.0)
        } else {
            a.agc_gain_db = 0.0;
            1.0
        };

        let mut buf: Vec<Complex<f64>> = (0..FFT_WINDOW_SIZE)
            .map(|i| {
                let idx = (a.ring_pos + i) % FFT_WINDOW_SIZE;
                Complex::new(a.ring[idx] * agc_gain * a.hann[i], 0.0)
            })
            .collect();
        a.fft.process(&mut buf);

        let bin_hz = sample_rate as f64 / FFT_WINDOW_SIZE as f64;
        let half_n = FFT_WINDOW_SIZE / 2;
        let sens = if cfg.sensitivity > 0.0 { cfg.sensitivity } else { 1.25 };
        let boost = if cfg.beat_boost > 0.0 { cfg.beat_boost } else { 1.35 };

        let mut band_cur = [0.0f64; 8];
        for b in 0..8 {
            let bin_lo = ((BAND_EDGES_HZ[b] / bin_hz).floor() as usize).max(1);
            let bin_hi = ((BAND_EDGES_HZ[b + 1] / bin_hz).ceil() as usize)
                .min(half_n - 1)
                .max(bin_lo + 1);
            let mut sum_pow = 0.0;
            for k in bin_lo..bin_hi {
                let mag = buf[k].norm() / (FFT_WINDOW_SIZE as f64 * 0.5);
                sum_pow += mag * mag;
            }
            let mut rms = (sum_pow / (bin_hi - bin_lo) as f64).sqrt() * BAND_WEIGHTS[b];
            if is_room_or_mic {
                if a.noise_floor[b] == 0.0 {
                    a.noise_floor[b] = rms * 0.65;
                } else if rms < a.noise_floor[b] {
                    a.noise_floor[b] = a.noise_floor[b] * 0.82 + rms * 0.18;
                } else {
                    a.noise_floor[b] = a.noise_floor[b] * 0.996 + rms * 0.004;
                }
                rms = (rms - a.noise_floor[b] * (1.15 + cfg.room_noise_gate * 8.0)).max(0.0);
            }
            if rms > a.band_peak_agc[b] {
                a.band_peak_agc[b] = a.band_peak_agc[b] * 0.50 + rms * 0.50;
            } else {
                a.band_peak_agc[b] = (a.band_peak_agc[b] * (-dt / 2.6).exp()).max(0.018);
            }
            let norm_agc = rms / a.band_peak_agc[b].max(0.022);
            let norm_abs = (rms * 52.0 * sens).ln_1p() / (6.5f64).ln_1p();
            let combined = ((norm_agc * 0.58 + norm_abs * 0.42) * sens * 0.92).clamp(0.0, 1.0);
            band_cur[b] = combined.powf(1.18).clamp(0.0, 1.0);
        }

        let mut band_db = [-90.0f64; 20];
        let fft_scale = 1.0 / (FFT_WINDOW_SIZE as f64 * 0.25);
        for b in 0..20 {
            let f_lo = BAND20_EDGES_HZ[b];
            let f_hi = BAND20_EDGES_HZ[b + 1];
            let k_start = ((f_lo / bin_hz).floor() as usize).max(1);
            let k_end = ((f_hi / bin_hz).ceil() as usize).min(half_n - 1);
            let mut band_pow = 0.0;
            for k in k_start..=k_end {
                let k_lo = (k as f64 - 0.5) * bin_hz;
                let k_hi = (k as f64 + 0.5) * bin_hz;
                let overlap = ((k_hi.min(f_hi) - k_lo.max(f_lo)) / bin_hz).clamp(0.0, 1.0);
                if overlap > 0.0 {
                    let mag = buf[k].norm() * fft_scale;
                    band_pow += mag * mag * overlap;
                }
            }
            let mut band_rms = (band_pow / 1.5).sqrt();
            if is_room_or_mic {
                if a.noise_floor20[b] == 0.0 {
                    a.noise_floor20[b] = band_rms * 0.65;
                } else if band_rms < a.noise_floor20[b] {
                    a.noise_floor20[b] = a.noise_floor20[b] * 0.82 + band_rms * 0.18;
                } else {
                    a.noise_floor20[b] = a.noise_floor20[b] * 0.996 + band_rms * 0.004;
                }
                band_rms = (band_rms - a.noise_floor20[b] * (1.15 + cfg.room_noise_gate * 8.0)).max(0.0);
            }
            band_db[b] = 20.0 * (band_rms + 1e-7).log10() + BAND20_TILT_DB[b];
        }

        let (_top_db, floor_db, dyn_range_db) = if cfg.auto_gain {
            let mut sorted = band_db;
            sorted.sort_by(|x, y| x.total_cmp(y));
            let frame_peak_db = sorted[19];
            let frame_body_floor_db = sorted[5];

            let sens_clamped = sens.clamp(0.5, 2.2);
            let min_span_db = (18.0 / sens_clamped).clamp(13.0, 24.0);
            let max_span_db = (42.0 / sens_clamped).clamp(24.0, 50.0);

            if !a.spec_settled {
                a.spec_ceil_db = frame_peak_db;
            } else if frame_peak_db > a.spec_ceil_db {
                let alpha = 1.0 - (-dt / 0.06).exp();
                a.spec_ceil_db = (a.spec_ceil_db + (frame_peak_db - a.spec_ceil_db) * alpha)
                    .max(frame_peak_db - 4.0);
            } else {
                let alpha = 1.0 - (-dt / 0.90).exp();
                a.spec_ceil_db += (frame_peak_db - a.spec_ceil_db) * alpha;
            }
            a.spec_ceil_db = a.spec_ceil_db.clamp(-32.0, 6.0);

            let target_floor_db = (frame_body_floor_db - 2.5)
                .clamp(a.spec_ceil_db - max_span_db, a.spec_ceil_db - min_span_db);
            if !a.spec_settled {
                a.spec_floor_db = target_floor_db;
                a.spec_settled = true;
            } else {
                let alpha = 1.0 - (-dt / 0.85).exp();
                a.spec_floor_db += (target_floor_db - a.spec_floor_db) * alpha;
            }

            let top = a.spec_ceil_db + 1.0;
            let span = (top - a.spec_floor_db).clamp(min_span_db, max_span_db);
            (top, top - span, span)
        } else {
            let frame_peak_db = band_db.iter().copied().fold(-90.0f64, f64::max);
            if frame_peak_db > a.global_ref_db {
                a.global_ref_db = frame_peak_db;
            } else {
                a.global_ref_db = (a.global_ref_db - dt * 4.5).max(-48.0);
            }
            let span = (42.0 / sens.clamp(0.5, 2.2)).clamp(24.0, 56.0);
            let top = a.global_ref_db + 1.5;
            (top, top - span, span)
        };

        let mut band20_cur = [0.0f64; 20];
        let boost_clamped = boost.clamp(0.5, 1.8);
        for b in 0..20 {
            let norm = ((band_db[b] - floor_db) / dyn_range_db).clamp(0.0, 1.0);
            let gated = ((norm - 0.06) / 0.94).clamp(0.0, 1.0);
            let flux_b = (gated - a.prev_band20[b]).max(0.0);
            a.prev_band20[b] = gated;
            band20_cur[b] = (gated.powf(1.28) + flux_b * 0.24 * boost_clamped).clamp(0.0, 1.0);
        }

        let (mut flux_tot, mut flux_kick, mut flux_snare, mut flux_hihat) = (0.0, 0.0, 0.0, 0.0);
        for b in 0..8 {
            let diff = (band_cur[b] - a.prev_band_norm[b]).max(0.0);
            flux_tot += diff;
            if b <= 1 { flux_kick += diff; }
            else if (3..=5).contains(&b) { flux_snare += diff; }
            else { flux_hihat += diff; }
            a.prev_band_norm[b] = band_cur[b];
        }
        flux_tot /= 8.0;
        flux_kick /= 2.0;
        flux_snare /= 3.0;
        flux_hihat /= 2.0;

        a.flux_mean = a.flux_mean * 0.90 + flux_tot * 0.10;
        a.kick_mean = a.kick_mean * 0.88 + flux_kick * 0.12;
        a.snare_mean = a.snare_mean * 0.88 + flux_snare * 0.12;
        a.hihat_mean = a.hihat_mean * 0.88 + flux_hihat * 0.12;

        let mut kick_punch = 0.0;
        if flux_kick > a.kick_mean * 1.35 + 0.035 {
            kick_punch = ((flux_kick - a.kick_mean * 1.1) * 3.8 * boost).clamp(0.0, 1.0);
            a.env_kick = a.env_kick.max(kick_punch);
        }
        let mut snare_punch = 0.0;
        if flux_snare > a.snare_mean * 1.35 + 0.03 {
            snare_punch = ((flux_snare - a.snare_mean * 1.1) * 4.2 * boost).clamp(0.0, 1.0);
            a.env_snare = a.env_snare.max(snare_punch);
        }
        if flux_hihat > a.hihat_mean * 1.30 + 0.025 {
            let hp = ((flux_hihat - a.hihat_mean * 1.05) * 4.5 * boost).clamp(0.0, 1.0);
            a.env_hihat = a.env_hihat.max(hp);
        }

        let overall_flux = ((flux_tot - a.flux_mean * 1.15) * 4.5 * boost).clamp(0.0, 1.0);
        let combined_beat = overall_flux.max(kick_punch).max(snare_punch * 0.85);
        if combined_beat > 0.25 && combined_beat > a.env_beat {
            a.env_beat = combined_beat;
            let beat_cd = a.last_beat.map(|t| t.elapsed() > Duration::from_millis(220)).unwrap_or(true);
            if combined_beat > 0.42 && beat_cd {
                if let Some(prev) = a.last_bpm_beat {
                    let ibi = prev.elapsed().as_secs_f64();
                    if (0.32..=0.95).contains(&ibi) {
                        let inst = 60.0 / ibi;
                        if a.bpm_estimate == 0.0 {
                            a.bpm_estimate = inst;
                        } else if (inst - a.bpm_estimate).abs() < 28.0 {
                            a.bpm_estimate = a.bpm_estimate * 0.82 + inst * 0.18;
                        }
                    }
                }
                a.last_bpm_beat = Some(now);
                a.last_beat = Some(now);
            }
        }

        let (mut max_b, mut w_b) = (0.0f64, 0.0f64);
        for b in 0..8 {
            if band_cur[b] >= a.env_bands[b] {
                a.env_bands[b] = a.env_bands[b] * 0.22 + band_cur[b] * 0.78;
            } else {
                a.env_bands[b] = a.env_bands[b] * band_decay + band_cur[b] * (1.0 - band_decay);
            }
            max_b = max_b.max(a.env_bands[b]);
            w_b += a.env_bands[b];
        }
        for b in 0..20 {
            if band20_cur[b] >= a.env_bands20[b] {
                a.env_bands20[b] = a.env_bands20[b] * 0.08 + band20_cur[b] * 0.92;
            } else {
                a.env_bands20[b] = a.env_bands20[b] * band20_decay + band20_cur[b] * (1.0 - band20_decay);
            }
        }

        let mut raw_level = ((w_b / 8.0) * 0.75 + max_b * 0.35).min(1.0);
        if is_room_or_mic && peak_abs < cfg.room_noise_gate.max(0.003) && flux_tot < 0.04 {
            raw_level *= 0.25;
        }
        if raw_level >= a.env_level {
            a.env_level = a.env_level * 0.25 + raw_level * 0.75;
        } else {
            a.env_level = a.env_level * level_decay + raw_level * (1.0 - level_decay);
        }

        DSPFrame {
            level: a.env_level.clamp(0.0, 1.0),
            beat: a.env_beat.clamp(0.0, 1.0),
            bands: a.env_bands,
            bands20: a.env_bands20,
            kick: a.env_kick.clamp(0.0, 1.0),
            snare: a.env_snare.clamp(0.0, 1.0),
            hihat: a.env_hihat.clamp(0.0, 1.0),
            flux: (flux_tot * 3.0).clamp(0.0, 1.0),
            auto_gain_db: a.agc_gain_db,
            raw_peak: peak_abs,
            signal_detected: a.env_level > 0.015,
            source: source_label.to_string(),
            updated_at: Some(Utc::now()),
        }
    }
}

pub fn resolve_track_bpm(bpm: f64, style_hint: &str, title: &str, artist: &str) -> f64 {
    if bpm > 40.0 && bpm <= 220.0 {
        return bpm;
    }
    let lower = format!("{style_hint} {title} {artist}").to_lowercase();
    if lower.contains("strobe") || lower.contains("edm") || lower.contains("rave") || lower.contains("techno") {
        128.0
    } else if lower.contains("synthwave") || lower.contains("concert") {
        118.0
    } else if lower.contains("subwoofer") || lower.contains("metal") || lower.contains("rock") {
        136.0
    } else if lower.contains("ambient") || lower.contains("lofi") || lower.contains("chill") {
        84.0
    } else {
        116.0
    }
}

pub fn synthesize_track_dsp(
    bpm: f64,
    energy: f64,
    pos_ms: i64,
    dur_ms: i64,
    style_hint: &str,
    title: &str,
    artist: &str,
    sens: f64,
) -> DSPFrame {
    let bpm = resolve_track_bpm(bpm, style_hint, title, artist);
    let energy = if energy <= 0.1 { 0.72 } else { energy };
    let sens = if sens <= 0.0 { 1.25 } else { sens };

    let t_sec = if pos_ms > 0 || (pos_ms == 0 && dur_ms > 0) {
        pos_ms as f64 / 1000.0
    } else {
        Utc::now().timestamp_millis() as f64 / 1000.0
    };

    let beat_float = t_sec * (bpm / 60.0);
    let beat_in_bar = beat_float.rem_euclid(4.0);
    let sub_beat = beat_float.fract();
    let eighth_sub = (beat_float * 2.0).fract();
    let sixteenth_sub = (beat_float * 4.0).fract();

    let section_energy = if dur_ms > 15000 && pos_ms > 0 {
        let p = (pos_ms as f64 / dur_ms as f64).clamp(0.0, 1.0);
        if p < 0.08 { 0.62 + p * 3.0 }
        else if p < 0.24 { 0.76 + 0.10 * (p * 25.0).sin() }
        else if p < 0.42 { 0.96 + 0.06 * (p * 18.0).sin() }
        else if p < 0.58 { 0.80 + 0.10 * (p * 22.0).sin() }
        else if p < 0.78 { 1.0 }
        else if p < 0.86 { 0.68 }
        else { 0.96 - (p - 0.86) * 1.4 }
    } else {
        0.85
    };

    let mut hash: u32 = 2166136261;
    for b in title.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(16777619);
    }
    let groove_phase = (hash % 100) as f64 / 100.0;
    let four_on_floor = style_hint.contains("strobe") || style_hint.contains("synthwave") || style_hint.contains("spectrum");
    let kick_trig = if beat_in_bar < 0.95 {
        (-sub_beat * 5.2).exp()
    } else if four_on_floor {
        (-sub_beat * 5.8).exp() * 0.92
    } else if (2.0..2.95).contains(&beat_in_bar) {
        (-sub_beat * 5.6).exp() * 0.88
    } else {
        0.0
    };
    let snare_trig = if (1.0..1.95).contains(&beat_in_bar) || (3.0..3.95).contains(&beat_in_bar) {
        (-sub_beat * 6.8).exp() * 0.96
    } else {
        0.0
    };
    let hihat_trig = (-eighth_sub * 7.8).exp() * 0.65 + (-sixteenth_sub * 9.5).exp() * 0.35;
    let bass_g = 0.24 + 0.26 * (0.5 + 0.5 * (beat_float * PI + groove_phase * 3.14).sin());
    let vocal_bed = 0.28 + 0.30 * (0.5 + 0.5 * (beat_float * PI * 0.5 + groove_phase * 6.28).sin());
    let chord_swell = 0.24 + 0.28 * (0.5 + 0.5 * (beat_float * PI * 0.25 + 1.3).sin());

    let gain = (energy * section_energy * sens * 0.88).clamp(0.0, 1.0);
    let bands = [
        ((kick_trig * 0.72 + bass_g * 0.55) * gain).clamp(0.0, 1.0),
        ((kick_trig * 0.68 + bass_g * 0.48 + vocal_bed * 0.22) * gain).clamp(0.0, 1.0),
        ((kick_trig * 0.42 + chord_swell * 0.62 + snare_trig * 0.20) * gain).clamp(0.0, 1.0),
        ((snare_trig * 0.65 + vocal_bed * 0.64) * gain).clamp(0.0, 1.0),
        ((snare_trig * 0.74 + vocal_bed * 0.68) * gain).clamp(0.0, 1.0),
        ((snare_trig * 0.66 + chord_swell * 0.58 + hihat_trig * 0.28) * gain).clamp(0.0, 1.0),
        ((hihat_trig * 0.72 + snare_trig * 0.44 + chord_swell * 0.28) * gain).clamp(0.0, 1.0),
        ((hihat_trig * 0.86 + vocal_bed * 0.25) * gain).clamp(0.0, 1.0),
    ];
    let mut bands20 = [0.0f64; 20];
    for (col, slot) in bands20.iter_mut().enumerate() {
        let cf = col as f64;
        let harmonic = 0.5 + 0.5 * (beat_float * PI * 0.75 + cf * 0.85 + groove_phase * TAU).sin();
        let kick_w = if col <= 4 { 1.0 - cf / 5.5 } else { 0.0 };
        let bass_w = if (2..=7).contains(&col) { 1.0 - ((cf - 4.5).abs() / 3.5) } else { 0.0 };
        let chord_w = if (6..=13).contains(&col) { 1.0 - ((cf - 9.5).abs() / 4.5) } else { 0.0 };
        let snare_w = if (9..=15).contains(&col) { 1.0 - ((cf - 12.0).abs() / 3.8) } else { 0.0 };
        let hat_w = if col >= 15 { (cf - 14.5) / 5.5 } else { 0.0 };
        let raw = kick_trig * 0.78 * kick_w
            + bass_g * 0.68 * bass_w
            + chord_swell * 0.70 * chord_w
            + vocal_bed * 0.45 * harmonic
            + snare_trig * 0.76 * snare_w
            + hihat_trig * 0.88 * hat_w;
        *slot = (raw * gain).clamp(0.0, 1.0);
    }
    let beat = (kick_trig.max(snare_trig * 0.85) * section_energy * (sens * 0.90).clamp(0.0, 1.0)).clamp(0.0, 1.0);
    let lvl = (bands[0] * 0.16 + bands[1] * 0.15 + bands[3] * 0.15 + bands[4] * 0.16 + bands[6] * 0.13 + beat * 0.25).clamp(0.0, 1.0);

    DSPFrame {
        level: lvl,
        beat,
        bands,
        bands20,
        kick: (kick_trig * section_energy).clamp(0.0, 1.0),
        snare: (snare_trig * section_energy).clamp(0.0, 1.0),
        hihat: (hihat_trig * section_energy).clamp(0.0, 1.0),
        flux: beat * 0.85,
        auto_gain_db: 0.0,
        raw_peak: lvl * 0.65,
        signal_detected: true,
        source: SOURCE_SPOTIFY_CONNECT.to_string(),
        updated_at: Some(Utc::now()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fft_detects_bass_sine_and_decimates_high_rate() {
        let analyzer = Analyzer::new();
        let cfg = AudioConfig::default();
        // 80 Hz sine sampled at 192 kHz -> should decimate by 4x to 48kHz and concentrate in bands 0..1
        let samples: Vec<f64> = (0..16384)
            .map(|i| 0.5 * (TAU * 80.0 * (i as f64 / 192000.0)).sin())
            .collect();
        let frame = analyzer.push_and_analyze(&samples, 192000, false, &cfg, SOURCE_LOOPBACK);
        assert!(frame.signal_detected);
        assert!(frame.bands[1] > frame.bands[7], "expected bass > treble, got {:?}", frame.bands);
    }

    #[test]
    fn track_clock_synth_produces_bpm_beats() {
        let frame = synthesize_track_dsp(128.0, 0.85, 0, 180_000, "music_strobe", "Track", "Artist", 1.25);
        assert!(frame.signal_detected);
        assert!(frame.kick > 0.7);
        assert!(frame.level > 0.2);
    }

    #[test]
    fn fft_20band_resolves_separate_low_and_high_columns() {
        let cfg = AudioConfig::default();
        let low_analyzer = Analyzer::new();
        let low_samples: Vec<f64> = (0..8192)
            .map(|i| 0.5 * (TAU * 90.0 * (i as f64 / 48000.0)).sin())
            .collect();
        let low_frame = low_analyzer.push_and_analyze(&low_samples, 48000, false, &cfg, SOURCE_LOOPBACK);
        let low_peak = low_frame.bands20[3];
        let low_high_bleed = low_frame.bands20[15..20].iter().copied().fold(0.0f64, f64::max);
        assert!(low_peak > 0.5 && low_peak > low_high_bleed * 3.0, "expected 90 Hz peak in bands20[3], got {:?}", low_frame.bands20);

        let high_analyzer = Analyzer::new();
        let high_samples: Vec<f64> = (0..8192)
            .map(|i| 0.5 * (TAU * 6000.0 * (i as f64 / 48000.0)).sin())
            .collect();
        let high_frame = high_analyzer.push_and_analyze(&high_samples, 48000, false, &cfg, SOURCE_LOOPBACK);
        let high_peak = high_frame.bands20[16];
        let high_low_bleed = high_frame.bands20[0..5].iter().copied().fold(0.0f64, f64::max);
        assert!(high_peak > 0.5 && high_peak > high_low_bleed * 3.0, "expected 6 kHz peak in bands20[16], got {:?}", high_frame.bands20);
    }

    #[test]
    fn fft_20band_preserves_true_relative_loudness() {
        let cfg = AudioConfig::default();
        let analyzer = Analyzer::new();
        let mut frame = DSPFrame::default();
        for chunk_idx in 0..8usize {
            let offset = chunk_idx * 1024;
            let samples: Vec<f64> = (0..1024)
                .map(|i| {
                    let t = (offset + i) as f64 / 48000.0;
                    0.5 * (TAU * 100.0 * t).sin() + 0.1 * (TAU * 4000.0 * t).sin()
                })
                .collect();
            frame = analyzer.push_and_analyze(&samples, 48000, false, &cfg, SOURCE_LOOPBACK);
        }
        let bass_col = frame.bands20[3]; // 80..110 Hz
        let treb_col = frame.bands20[15]; // 3500..4800 Hz
        let mid_bleed = frame.bands20[8..=12].iter().copied().fold(0.0f64, f64::max);
        assert!(
            bass_col > treb_col + 0.12 && treb_col > mid_bleed + 0.25,
            "expected shared dB scaling (100 Hz > 4 kHz > silence), got {:?}",
            frame.bands20
        );
    }

    #[test]
    fn auto_gain_matches_dynamics_across_34db_volume_change() {
        let cfg = AudioConfig::default();
        let loud_analyzer = Analyzer::new();
        let quiet_analyzer = Analyzer::new();
        let mut loud = DSPFrame::default();
        let mut quiet = DSPFrame::default();
        for chunk_idx in 0..8usize {
            let offset = chunk_idx * 1024;
            let loud_samples: Vec<f64> = (0..1024)
                .map(|i| {
                    let t = (offset + i) as f64 / 48000.0;
                    0.5 * (TAU * 100.0 * t).sin() + 0.1 * (TAU * 4000.0 * t).sin()
                })
                .collect();
            let quiet_samples: Vec<f64> = (0..1024)
                .map(|i| {
                    let t = (offset + i) as f64 / 48000.0;
                    0.01 * (TAU * 100.0 * t).sin() + 0.002 * (TAU * 4000.0 * t).sin()
                })
                .collect();
            loud = loud_analyzer.push_and_analyze(&loud_samples, 48000, false, &cfg, SOURCE_LOOPBACK);
            quiet = quiet_analyzer.push_and_analyze(&quiet_samples, 48000, false, &cfg, SOURCE_LOOPBACK);
        }
        assert!(quiet.signal_detected, "expected quiet signal to stay active under auto-gain");
        assert!(
            (loud.bands20[3] - quiet.bands20[3]).abs() < 0.05,
            "expected bass bar matched across 34 dB drop: loud={} quiet={}",
            loud.bands20[3],
            quiet.bands20[3]
        );
        assert!(
            (loud.bands20[15] - quiet.bands20[15]).abs() < 0.05,
            "expected treble bar matched across 34 dB drop: loud={} quiet={}",
            loud.bands20[15],
            quiet.bands20[15]
        );
        assert!(
            quiet.auto_gain_db > loud.auto_gain_db + 30.0,
            "expected ~34 dB more auto-gain on quiet signal: loud={} dB quiet={} dB",
            loud.auto_gain_db,
            quiet.auto_gain_db
        );
    }

    #[test]
    fn auto_gain_stretches_compressed_mix_dynamics() {
        let cfg = AudioConfig::default();
        let analyzer = Analyzer::new();
        let freqs: [f64; 20] = std::array::from_fn(|b| (BAND20_EDGES_HZ[b] * BAND20_EDGES_HZ[b + 1]).sqrt());
        let amps: [f64; 20] = std::array::from_fn(|b| {
            let base = if b <= 4 {
                0.15
            } else if b <= 14 {
                0.08
            } else {
                0.05
            };
            base * 10.0f64.powf(-BAND20_TILT_DB[b] / 20.0)
        });
        let mut frame = DSPFrame::default();
        for chunk_idx in 0..8usize {
            let offset = chunk_idx * 1024;
            let samples: Vec<f64> = (0..1024)
                .map(|i| {
                    let t = (offset + i) as f64 / 48000.0;
                    let mut sum = 0.0;
                    for b in 0..20 {
                        sum += amps[b] * (TAU * freqs[b] * t + b as f64 * 0.7).sin();
                    }
                    sum
                })
                .collect();
            frame = analyzer.push_and_analyze(&samples, 48000, false, &cfg, SOURCE_LOOPBACK);
        }
        let max_bar = frame.bands20.iter().copied().fold(0.0f64, f64::max);
        let min_bar = frame.bands20.iter().copied().fold(1.0f64, f64::min);
        assert!(
            max_bar > 0.80 && min_bar < 0.45 && (max_bar - min_bar) > 0.45,
            "expected adaptive window to expand compressed mix (~9.5 dB spread), got {:?}",
            frame.bands20
        );
        assert!(
            frame.bands20[2] > frame.bands20[10] && frame.bands20[10] > frame.bands20[17],
            "expected relative ordering preserved across compressed bands, got {:?}",
            frame.bands20
        );
    }
}
