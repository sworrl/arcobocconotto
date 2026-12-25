package audio

import (
	"encoding/json"
	"math"
	"math/cmplx"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

const (
	SourceAuto           = "auto"            // Passive WASAPI loopback + silent Spotify Connect BPM fallback when loopback is idle
	SourceLoopback       = "loopback"        // Strictly WASAPI eRender loopback (PC speakers/headphones)
	SourceRoomMic        = "room_mic"        // Explicit opt-in WASAPI eCapture microphone with room noise cancellation
	SourceLineIn         = "line_in"         // Explicit opt-in WASAPI eCapture Line-In / AUX endpoint
	SourceSpotifyConnect = "spotify_connect" // Silent Spotify Connect / GSMTC BPM-locked visualizer clock
)

// AudioConfig persists user audio capture source, sensitivity, and Spotify Connect settings.
type AudioConfig struct {
	CaptureSource       string  `json:"capture_source"`
	Sensitivity         float64 `json:"sensitivity"`
	BeatBoost           float64 `json:"beat_boost"`
	RoomNoiseGate       float64 `json:"room_noise_gate"`
	AutoMusicMode       bool    `json:"auto_music_mode"`
	TriggerMode         string  `json:"trigger_mode"`
	SelectedTheme       string  `json:"selected_theme"`
	PreferredDeviceName string  `json:"preferred_device_name,omitempty"`
	SpotifyClientID     string  `json:"spotify_client_id,omitempty"`
	SpotifyClientSecret string  `json:"spotify_client_secret,omitempty"`
	SpotifyRefreshToken string  `json:"spotify_refresh_token,omitempty"`
	SpotifyAccessToken  string  `json:"spotify_access_token,omitempty"`
}

// AudioEndpointInfo describes an available playback or capture endpoint on the host.
type AudioEndpointInfo struct {
	ID        string `json:"id"`
	Name      string `json:"name"`
	Flow      string `json:"flow"` // "render" or "capture"
	IsDefault bool   `json:"is_default"`
	IsLineIn  bool   `json:"is_line_in"`
}

// DSPFrame contains rich transient and spectral telemetry computed at high frame rates.
type DSPFrame struct {
	Level          float64    `json:"level"`
	Beat           float64    `json:"beat"`
	Bands          [8]float64 `json:"bands"`
	Kick           float64    `json:"kick"`
	Snare          float64    `json:"snare"`
	HiHat          float64    `json:"hihat"`
	Flux           float64    `json:"flux"`
	RawPeak        float64    `json:"raw_peak"`
	SignalDetected bool       `json:"signal_detected"`
	Source         string     `json:"source"`
	UpdatedAt      time.Time  `json:"updated_at"`
}

// AudioTelemetry reports live audio capture health and normalized levels for UI/CLI/status APIs.
type AudioTelemetry struct {
	CaptureSource    string              `json:"capture_source"`
	ActiveBackend    string              `json:"active_backend"`
	DeviceName       string              `json:"device_name"`
	SampleRate       int                 `json:"sample_rate"`
	SignalDetected   bool                `json:"signal_detected"`
	RawPeak          float64             `json:"raw_peak"`
	Level            float64             `json:"level"`
	Beat             float64             `json:"beat"`
	Kick             float64             `json:"kick"`
	Snare            float64             `json:"snare"`
	HiHat            float64             `json:"hihat"`
	Flux             float64             `json:"flux"`
	BPM              float64             `json:"bpm"`
	Bands            [8]float64          `json:"bands"`
	AvailableDevices []AudioEndpointInfo `json:"available_devices,omitempty"`
	LastError        string              `json:"last_error,omitempty"`
	UpdatedAt        time.Time           `json:"updated_at"`
}

var (
	audioCfgMu       sync.RWMutex
	audioCfgCached   AudioConfig
	audioCfgLoaded   bool
	audioTelMu       sync.RWMutex
	audioTelemetry   AudioTelemetry
	audioFrameMu     sync.RWMutex
	latestDSPFrame   DSPFrame
	audioCfgFileOnce sync.Once
	audioCfgPathStr  string
)

func DefaultAudioConfig() AudioConfig {
	return AudioConfig{
		CaptureSource: SourceAuto,
		Sensitivity:   1.25,
		BeatBoost:     1.35,
		RoomNoiseGate: 0.012,
		AutoMusicMode: true,
		TriggerMode:   "play",
		SelectedTheme: "music_spectrum",
	}
}

func resolveAudioConfigPath() string {
	audioCfgFileOnce.Do(func() {
		home, err := os.UserHomeDir()
		if err != nil {
			home = os.Getenv("USERPROFILE")
		}
		if home == "" {
			home = "."
		}
		audioCfgPathStr = filepath.Join(home, ".config", "arcobocconotto", "audio_music.json")
	})
	return audioCfgPathStr
}

func sanitizeAudioConfig(cfg AudioConfig) AudioConfig {
	switch strings.ToLower(strings.TrimSpace(cfg.CaptureSource)) {
	case SourceAuto, SourceLoopback, SourceRoomMic, SourceLineIn, SourceSpotifyConnect:
		cfg.CaptureSource = strings.ToLower(strings.TrimSpace(cfg.CaptureSource))
	default:
		cfg.CaptureSource = SourceAuto
	}
	if cfg.Sensitivity < 0.35 || cfg.Sensitivity > 3.0 {
		if cfg.Sensitivity == 0 {
			cfg.Sensitivity = 1.25
		} else if cfg.Sensitivity < 0.35 {
			cfg.Sensitivity = 0.35
		} else {
			cfg.Sensitivity = 3.0
		}
	}
	if cfg.BeatBoost < 0.5 || cfg.BeatBoost > 2.5 {
		if cfg.BeatBoost == 0 {
			cfg.BeatBoost = 1.35
		} else if cfg.BeatBoost < 0.5 {
			cfg.BeatBoost = 0.5
		} else {
			cfg.BeatBoost = 2.5
		}
	}
	if cfg.RoomNoiseGate < 0 || cfg.RoomNoiseGate > 0.20 {
		if cfg.RoomNoiseGate < 0 {
			cfg.RoomNoiseGate = 0.012
		} else {
			cfg.RoomNoiseGate = 0.20
		}
	}
	if cfg.TriggerMode != "open" && cfg.TriggerMode != "play" {
		cfg.TriggerMode = "play"
	}
	if strings.TrimSpace(cfg.SelectedTheme) == "" {
		cfg.SelectedTheme = "music_spectrum"
	}
	return cfg
}

// GetAudioConfig returns the persistent audio/music configuration (loading once from disk).
func GetAudioConfig() AudioConfig {
	audioCfgMu.Lock()
	defer audioCfgMu.Unlock()
	if audioCfgLoaded {
		return audioCfgCached
	}
	cfg := DefaultAudioConfig()
	path := resolveAudioConfigPath()
	if data, err := os.ReadFile(path); err == nil {
		if err := json.Unmarshal(data, &cfg); err == nil {
			cfg = sanitizeAudioConfig(cfg)
		}
	} else {
		// Import settings from legacy music.json on first load if present
		home := filepath.Dir(filepath.Dir(filepath.Dir(path)))
		legacyPath := filepath.Join(home, ".config", "arcobocconotto", "music.json")
		if legData, err := os.ReadFile(legacyPath); err == nil {
			var leg struct {
				AutoMusicEnabled bool   `json:"auto_music_enabled"`
				TriggerMode      string `json:"trigger_mode"`
				SelectedTheme    string `json:"selected_theme"`
			}
			if json.Unmarshal(legData, &leg) == nil {
				cfg.AutoMusicMode = leg.AutoMusicEnabled
				if leg.TriggerMode != "" {
					cfg.TriggerMode = leg.TriggerMode
				}
				if leg.SelectedTheme != "" {
					cfg.SelectedTheme = leg.SelectedTheme
				}
			}
		}
	}
	cfg = sanitizeAudioConfig(cfg)
	audioCfgCached = cfg
	audioCfgLoaded = true
	return cfg
}

// SaveAudioConfig validates and persists audio/music settings to disk.
func SaveAudioConfig(cfg AudioConfig) error {
	cfg = sanitizeAudioConfig(cfg)
	path := resolveAudioConfigPath()
	if err := os.MkdirAll(filepath.Dir(path), 0755); err != nil {
		return err
	}
	data, err := json.MarshalIndent(cfg, "", "  ")
	if err != nil {
		return err
	}
	if err := os.WriteFile(path, data, 0644); err != nil {
		return err
	}
	audioCfgMu.Lock()
	audioCfgCached = cfg
	audioCfgLoaded = true
	audioCfgMu.Unlock()
	return nil
}

// SetAudioTelemetry updates the live telemetry snapshot read by HTTP/UI/CLI.
func SetAudioTelemetry(tel AudioTelemetry) {
	audioTelMu.Lock()
	audioTelemetry = tel
	audioTelMu.Unlock()
}

// GetAudioTelemetry returns the latest capture telemetry snapshot.
func GetAudioTelemetry() AudioTelemetry {
	audioTelMu.RLock()
	defer audioTelMu.RUnlock()
	tel := audioTelemetry
	if tel.CaptureSource == "" {
		tel.CaptureSource = GetAudioConfig().CaptureSource
	}
	return tel
}

// SetLatestDSPFrame records the latest rich DSP frame (Kick/Snare/HiHat/Flux).
func SetLatestDSPFrame(f DSPFrame) {
	audioFrameMu.Lock()
	latestDSPFrame = f
	audioFrameMu.Unlock()
}

// GetLatestDSPFrame returns the most recent rich DSP transient frame if fresh.
func GetLatestDSPFrame() DSPFrame {
	audioFrameMu.RLock()
	defer audioFrameMu.RUnlock()
	if time.Since(latestDSPFrame.UpdatedAt) > 1200*time.Millisecond {
		return DSPFrame{UpdatedAt: time.Now()}
	}
	return latestDSPFrame
}

// Radix2FFT computes an in-place Cooley-Tukey FFT on a power-of-two complex buffer.
func Radix2FFT(x []complex128) {
	n := len(x)
	if n <= 1 {
		return
	}
	j := 0
	for i := 1; i < n; i++ {
		bit := n >> 1
		for j&bit != 0 {
			j ^= bit
			bit >>= 1
		}
		j ^= bit
		if i < j {
			x[i], x[j] = x[j], x[i]
		}
	}
	for length := 2; length <= n; length <<= 1 {
		angle := -2.0 * math.Pi / float64(length)
		wlen := complex(math.Cos(angle), math.Sin(angle))
		for i := 0; i < n; i += length {
			w := complex(1, 0)
			half := length >> 1
			for k := 0; k < half; k++ {
				u := x[i+k]
				v := x[i+k+half] * w
				x[i+k] = u + v
				x[i+k+half] = u - v
				w *= wlen
			}
		}
	}
}

const fftWindowSize = 2048

var bandEdgesHz = [9]float64{20, 62, 130, 260, 520, 1100, 2400, 5400, 14000}

// Psychoacoustic loudness weighting so bass dominates kicks without starving high hats and vocals.
var bandPerceptualWeights = [8]float64{0.82, 0.96, 1.05, 1.12, 1.18, 1.28, 1.45, 1.65}

// Analyzer transforms streaming mono PCM blocks into low-latency 8-band spectral and onset features.
type Analyzer struct {
	mu           sync.Mutex
	ring         [fftWindowSize]float64
	ringPos      int
	ringFilled   int
	hann         [fftWindowSize]float64
	noiseFloor   [8]float64
	bandPeakAGC  [8]float64
	prevBandNorm [8]float64
	fluxMean     float64
	kickMean     float64
	snareMean    float64
	hihatMean    float64
	envLevel     float64
	envBeat      float64
	envKick      float64
	envSnare     float64
	envHiHat     float64
	envBands     [8]float64
	rmsAGC       float64
	lastEvalAt   time.Time
	lastBeatAt   time.Time
	lastBPMBeat  time.Time
	bpmEstimate  float64
}

func NewAnalyzer() *Analyzer {
	a := &Analyzer{
		rmsAGC:      0.12,
		bpmEstimate: 0,
	}
	for i := 0; i < fftWindowSize; i++ {
		a.hann[i] = 0.5 * (1.0 - math.Cos(2.0*math.Pi*float64(i)/float64(fftWindowSize-1)))
	}
	for i := 0; i < 8; i++ {
		a.bandPeakAGC[i] = 0.08
	}
	return a
}

func (a *Analyzer) Reset() {
	a.mu.Lock()
	defer a.mu.Unlock()
	a.ringPos = 0
	a.ringFilled = 0
	a.envLevel = 0
	a.envBeat = 0
	a.envKick = 0
	a.envSnare = 0
	a.envHiHat = 0
	a.rmsAGC = 0.12
	a.fluxMean = 0
	a.kickMean = 0
	a.snareMean = 0
	a.hihatMean = 0
	for i := 0; i < 8; i++ {
		a.envBands[i] = 0
		a.prevBandNorm[i] = 0
		a.noiseFloor[i] = 0
		a.bandPeakAGC[i] = 0.08
	}
}

// PushAndAnalyze pushes mono float64 samples (-1.0..1.0) into the sliding 2048-sample ring
// and computes the updated high-contrast DSP frame.
func (a *Analyzer) PushAndAnalyze(mono []float64, sampleRate int, isRoomOrMic bool, cfg AudioConfig, sourceLabel string) DSPFrame {
	a.mu.Lock()
	defer a.mu.Unlock()

	if sampleRate <= 0 {
		sampleRate = 48000
	}
	// Anti-alias downsample high-rate interfaces (e.g., 96kHz/192kHz Realtek) toward ~48kHz
	// so our 2048-sample FFT keeps ~23Hz bin resolution for crisp sub-bass vs kick separation.
	if len(mono) > 0 && sampleRate > 64000 {
		factor := sampleRate / 48000
		if factor < 2 {
			factor = 2
		}
		reduced := make([]float64, 0, len(mono)/factor+1)
		for i := 0; i+factor <= len(mono); i += factor {
			var s float64
			for k := 0; k < factor; k++ {
				s += mono[i+k]
			}
			reduced = append(reduced, s/float64(factor))
		}
		mono = reduced
		sampleRate = sampleRate / factor
	}
	now := time.Now()
	dt := now.Sub(a.lastEvalAt).Seconds()
	if a.lastEvalAt.IsZero() || dt <= 0 || dt > 0.25 {
		dt = 0.018
	}
	a.lastEvalAt = now

	var sumSq float64
	var peakAbs float64
	for _, s := range mono {
		a.ring[a.ringPos] = s
		a.ringPos = (a.ringPos + 1) % fftWindowSize
		if a.ringFilled < fftWindowSize {
			a.ringFilled++
		}
		abs := math.Abs(s)
		if abs > peakAbs {
			peakAbs = abs
		}
		sumSq += s * s
	}

	if len(mono) > 0 {
		rms := math.Sqrt(sumSq / float64(len(mono)))
		if peakAbs < rms {
			peakAbs = rms
		}
	}

	// Exponential decay coefficients scaled by dt for ~60Hz snappy punches + musical falloff
	beatDecay := math.Exp(-dt / 0.11)
	hitDecay := math.Exp(-dt / 0.09)
	bandDecay := math.Exp(-dt / 0.12)
	levelDecay := math.Exp(-dt / 0.14)

	a.envBeat *= beatDecay
	a.envKick *= hitDecay
	a.envSnare *= hitDecay
	a.envHiHat *= hitDecay

	gate := 0.0006
	if isRoomOrMic {
		gate = math.Max(0.0025, cfg.RoomNoiseGate*0.35)
	}

	if peakAbs < gate || a.ringFilled < 512 {
		a.envLevel *= levelDecay
		for i := 0; i < 8; i++ {
			a.envBands[i] *= bandDecay
			a.prevBandNorm[i] *= 0.85
		}
		frame := DSPFrame{
			Level:          clamp01(a.envLevel),
			Beat:           clamp01(a.envBeat),
			Bands:          a.envBands,
			Kick:           clamp01(a.envKick),
			Snare:          clamp01(a.envSnare),
			HiHat:          clamp01(a.envHiHat),
			RawPeak:        peakAbs,
			SignalDetected: peakAbs >= gate && a.envLevel > 0.015,
			Source:         sourceLabel,
			UpdatedAt:      now,
		}
		return frame
	}

	// Gather contiguous Hann-windowed 2048-sample buffer ordered oldest -> newest
	fftBuf := make([]complex128, fftWindowSize)
	start := a.ringPos
	for i := 0; i < fftWindowSize; i++ {
		idx := (start + i) % fftWindowSize
		sample := a.ring[idx] * a.hann[i]
		fftBuf[i] = complex(sample, 0)
	}
	Radix2FFT(fftBuf)

	binHz := float64(sampleRate) / float64(fftWindowSize)
	halfN := fftWindowSize / 2
	var bandRaw [8]float64
	var bandCur [8]float64

	sens := cfg.Sensitivity
	if sens <= 0 {
		sens = 1.25
	}
	boost := cfg.BeatBoost
	if boost <= 0 {
		boost = 1.35
	}

	var totalRaw float64
	for b := 0; b < 8; b++ {
		binLo := int(math.Floor(bandEdgesHz[b] / binHz))
		binHi := int(math.Ceil(bandEdgesHz[b+1] / binHz))
		if binLo < 1 {
			binLo = 1
		}
		if binHi >= halfN {
			binHi = halfN - 1
		}
		if binHi <= binLo {
			binHi = binLo + 1
		}
		var sumPower float64
		for k := binLo; k < binHi; k++ {
			mag := cmplx.Abs(fftBuf[k]) / float64(fftWindowSize/2)
			sumPower += mag * mag
		}
		rmsBand := math.Sqrt(sumPower/float64(binHi-binLo)) * bandPerceptualWeights[b]
		bandRaw[b] = rmsBand

		// Adaptive room noise-floor subtraction for mics/line-in (tracks steady AC/fan floor downwards quickly, rises very slowly)
		if isRoomOrMic {
			if a.noiseFloor[b] == 0 {
				a.noiseFloor[b] = rmsBand * 0.65
			} else if rmsBand < a.noiseFloor[b] {
				a.noiseFloor[b] = a.noiseFloor[b]*0.82 + rmsBand*0.18
			} else {
				a.noiseFloor[b] = a.noiseFloor[b]*0.996 + rmsBand*0.004
			}
			rmsBand = math.Max(0, rmsBand-a.noiseFloor[b]*(1.15+cfg.RoomNoiseGate*8.0))
		}

		// Per-band auto-gain peak tracker (fast rise, slow 2.5s decay, safe floor so silence stays dark)
		if rmsBand > a.bandPeakAGC[b] {
			a.bandPeakAGC[b] = a.bandPeakAGC[b]*0.50 + rmsBand*0.50
		} else {
			a.bandPeakAGC[b] = math.Max(0.018, a.bandPeakAGC[b]*math.Exp(-dt/2.6))
		}

		// Mix normalized AGC with absolute log loudness so loud chorus hits stay punchier than quiet verses
		normAGC := rmsBand / math.Max(0.022, a.bandPeakAGC[b])
		normAbs := math.Log1p(rmsBand*52.0*sens) / math.Log1p(6.5)
		combined := clamp01((normAGC*0.58 + normAbs*0.42) * sens * 0.92)
		// S-curve contrast expander: opens gaps between drums and melody
		combined = math.Pow(combined, 1.18)
		bandCur[b] = clamp01(combined)
		totalRaw += bandRaw[b]
	}

	// Spectral flux onset detection across drums & transients
	var fluxTotal, fluxKick, fluxSnare, fluxHiHat float64
	for b := 0; b < 8; b++ {
		posDiff := math.Max(0, bandCur[b]-a.prevBandNorm[b])
		fluxTotal += posDiff
		if b <= 1 {
			fluxKick += posDiff
		} else if b >= 3 && b <= 5 {
			fluxSnare += posDiff
		} else {
			fluxHiHat += posDiff
		}
		a.prevBandNorm[b] = bandCur[b]
	}
	fluxTotal /= 8.0
	fluxKick /= 2.0
	fluxSnare /= 3.0
	fluxHiHat /= 2.0

	a.fluxMean = a.fluxMean*0.90 + fluxTotal*0.10
	a.kickMean = a.kickMean*0.88 + fluxKick*0.12
	a.snareMean = a.snareMean*0.88 + fluxSnare*0.12
	a.hihatMean = a.hihatMean*0.88 + fluxHiHat*0.12

	kickPunch := 0.0
	if fluxKick > a.kickMean*1.35+0.035 {
		kickPunch = clamp01((fluxKick - a.kickMean*1.1) * 3.8 * boost)
		if kickPunch > a.envKick {
			a.envKick = kickPunch
		}
	}
	snarePunch := 0.0
	if fluxSnare > a.snareMean*1.35+0.03 {
		snarePunch = clamp01((fluxSnare - a.snareMean*1.1) * 4.2 * boost)
		if snarePunch > a.envSnare {
			a.envSnare = snarePunch
		}
	}
	hihatPunch := 0.0
	if fluxHiHat > a.hihatMean*1.30+0.025 {
		hihatPunch = clamp01((fluxHiHat - a.hihatMean*1.05) * 4.5 * boost)
		if hihatPunch > a.envHiHat {
			a.envHiHat = hihatPunch
		}
	}

	overallFlux := clamp01((fluxTotal - a.fluxMean*1.15) * 4.5 * boost)
	combinedBeat := math.Max(overallFlux, math.Max(kickPunch, snarePunch*0.85))
	if combinedBeat > 0.25 && combinedBeat > a.envBeat {
		a.envBeat = combinedBeat
		if combinedBeat > 0.42 && now.Sub(a.lastBeatAt) > 220*time.Millisecond {
			// Real-time inter-onset BPM tracking (clamped 65..185 BPM)
			if !a.lastBPMBeat.IsZero() {
				ibi := now.Sub(a.lastBPMBeat).Seconds()
				if ibi >= 0.32 && ibi <= 0.95 {
					instBPM := 60.0 / ibi
					if a.bpmEstimate == 0 {
						a.bpmEstimate = instBPM
					} else if math.Abs(instBPM-a.bpmEstimate) < 28 {
						a.bpmEstimate = a.bpmEstimate*0.82 + instBPM*0.18
					}
				}
			}
			a.lastBPMBeat = now
			a.lastBeatAt = now
		}
	}

	// Fast attack, smooth musical release per band so kick rises in 1 frame (<20ms) and tails decay gracefully
	var maxBand, weightedBand float64
	for b := 0; b < 8; b++ {
		if bandCur[b] >= a.envBands[b] {
			a.envBands[b] = a.envBands[b]*0.22 + bandCur[b]*0.78
		} else {
			a.envBands[b] = a.envBands[b]*bandDecay + bandCur[b]*(1.0-bandDecay)
		}
		if a.envBands[b] > maxBand {
			maxBand = a.envBands[b]
		}
		weightedBand += a.envBands[b]
	}

	// Dynamic overall loudness level: balances RMS energy + transient punch
	rawLevel := math.Min(1.0, (weightedBand/8.0)*0.75+maxBand*0.35)
	if isRoomOrMic && peakAbs < math.Max(0.003, cfg.RoomNoiseGate) && fluxTotal < 0.04 {
		rawLevel *= 0.25
	}
	if rawLevel >= a.envLevel {
		a.envLevel = a.envLevel*0.25 + rawLevel*0.75
	} else {
		a.envLevel = a.envLevel*levelDecay + rawLevel*(1.0-levelDecay)
	}

	return DSPFrame{
		Level:          clamp01(a.envLevel),
		Beat:           clamp01(a.envBeat),
		Bands:          a.envBands,
		Kick:           clamp01(a.envKick),
		Snare:          clamp01(a.envSnare),
		HiHat:          clamp01(a.envHiHat),
		Flux:           clamp01(fluxTotal * 3.0),
		RawPeak:        peakAbs,
		SignalDetected: a.envLevel > 0.015,
		Source:         sourceLabel,
		UpdatedAt:      now,
	}
}

// EstimatedBPM returns the live onset-tracked BPM (0 if not locked yet).
func (a *Analyzer) EstimatedBPM() float64 {
	a.mu.Lock()
	defer a.mu.Unlock()
	return a.bpmEstimate
}

// ResolveTrackBPM returns a resolved tempo (explicit BPM when valid, otherwise a genre-appropriate tempo).
func ResolveTrackBPM(bpm float64, styleHint, title, artist string) float64 {
	if bpm > 40 && bpm <= 220 {
		return bpm
	}
	lower := strings.ToLower(styleHint + " " + title + " " + artist)
	switch {
	case strings.Contains(lower, "strobe") || strings.Contains(lower, "edm") || strings.Contains(lower, "rave") || strings.Contains(lower, "techno"):
		return 128
	case strings.Contains(lower, "synthwave") || strings.Contains(lower, "concert"):
		return 118
	case strings.Contains(lower, "subwoofer") || strings.Contains(lower, "metal") || strings.Contains(lower, "rock"):
		return 136
	case strings.Contains(lower, "ambient") || strings.Contains(lower, "lofi") || strings.Contains(lower, "chill"):
		return 84
	default:
		return 116
	}
}

// SynthesizeTrackDSP creates a crisp, tempo-locked 8-band spectrum and kick/snare/hihat pulses
// when Spotify is playing via Spotify Connect on an external device with no local acoustic input.
func SynthesizeTrackDSP(bpm float64, energy float64, posMs, durMs int64, styleHint, title, artist string, sens float64, now time.Time) DSPFrame {
	bpm = ResolveTrackBPM(bpm, styleHint, title, artist)
	if energy <= 0.1 {
		energy = 0.72
	}
	if sens <= 0 {
		sens = 1.25
	}

	// Use exact track timeline if available so beat 1 stays quantized to track elapsed milliseconds
	var tSec float64
	if posMs > 0 || (posMs == 0 && durMs > 0) {
		tSec = float64(posMs) / 1000.0
	} else {
		tSec = float64(now.UnixNano()) / 1e9
	}

	beatsPerSec := bpm / 60.0
	beatFloat := tSec * beatsPerSec
	beatInBar := math.Mod(beatFloat, 4.0) // 0..4
	subBeat := beatFloat - math.Floor(beatFloat)
	eighthSub := (beatFloat * 2.0) - math.Floor(beatFloat*2.0)
	sixteenthSub := (beatFloat * 4.0) - math.Floor(beatFloat*4.0)

	// Musical arrangement intensity envelope across track progress (verse -> build -> chorus drop -> bridge -> outro)
	sectionEnergy := 0.85
	if durMs > 15000 && posMs > 0 {
		p := float64(posMs) / float64(durMs)
		switch {
		case p < 0.08:
			sectionEnergy = 0.62 + p*3.0 // Intro ramp
		case p < 0.24:
			sectionEnergy = 0.76 + 0.10*math.Sin(p*25.0) // Verse 1
		case p < 0.42:
			sectionEnergy = 0.96 + 0.06*math.Sin(p*18.0) // Chorus 1 Drop
		case p < 0.58:
			sectionEnergy = 0.80 + 0.10*math.Sin(p*22.0) // Verse 2
		case p < 0.78:
			sectionEnergy = 1.0 // Chorus 2 Peak
		case p < 0.86:
			sectionEnergy = 0.68 // Bridge / Breakdown
		default:
			sectionEnergy = 0.96 - (p-0.86)*1.4 // Final Chorus -> Outro
		}
	}

	// Deterministic groove variations seeded slightly by title hash
	hash := uint32(2166136261)
	for i := 0; i < len(title); i++ {
		hash ^= uint32(title[i])
		hash *= 16777619
	}
	groovePhase := float64(hash%100) / 100.0

	// Sharp kick envelope on beats 1 and 3 (or 4-on-the-floor for EDM/synthwave/pop)
	fourOnFloor := strings.Contains(styleHint, "strobe") || strings.Contains(styleHint, "synthwave") || strings.Contains(styleHint, "spectrum")
	kickTrig := 0.0
	if beatInBar < 0.95 {
		kickTrig = math.Exp(-subBeat * 5.2)
	} else if fourOnFloor {
		kickTrig = math.Exp(-subBeat*5.8) * 0.92
	} else if beatInBar >= 2.0 && beatInBar < 2.95 {
		kickTrig = math.Exp(-subBeat*5.6) * 0.88
	}

	// Backbeat snare crisp hit on beats 2 & 4
	snareTrig := 0.0
	if (beatInBar >= 1.0 && beatInBar < 1.95) || (beatInBar >= 3.0 && beatInBar < 3.95) {
		snareTrig = math.Exp(-subBeat*6.8) * 0.96
	}

	// Crisp 8th/16th hi-hat shimmer + sustained bass/chord/vocal musical bed
	hihatTrig := math.Exp(-eighthSub*7.8)*0.65 + math.Exp(-sixteenthSub*9.5)*0.35
	bassGrove := 0.24 + 0.26*(0.5+0.5*math.Sin(beatFloat*math.Pi*1.0+groovePhase*3.14))
	vocalBed := 0.28 + 0.30*(0.5+0.5*math.Sin(beatFloat*math.Pi*0.5+groovePhase*6.28))
	chordSwell := 0.24 + 0.28*(0.5+0.5*math.Sin(beatFloat*math.Pi*0.25+1.3))

	gain := clamp01(energy * sectionEnergy * sens * 0.88)
	var bands [8]float64
	bands[0] = clamp01((kickTrig*0.72 + bassGrove*0.55) * gain)
	bands[1] = clamp01((kickTrig*0.68 + bassGrove*0.48 + vocalBed*0.22) * gain)
	bands[2] = clamp01((kickTrig*0.42 + chordSwell*0.62 + snareTrig*0.20) * gain)
	bands[3] = clamp01((snareTrig*0.65 + vocalBed*0.64) * gain)
	bands[4] = clamp01((snareTrig*0.74 + vocalBed*0.68) * gain)
	bands[5] = clamp01((snareTrig*0.66 + chordSwell*0.58 + hihatTrig*0.28) * gain)
	bands[6] = clamp01((hihatTrig*0.72 + snareTrig*0.44 + chordSwell*0.28) * gain)
	bands[7] = clamp01((hihatTrig*0.86 + vocalBed*0.25) * gain)

	beat := clamp01(math.Max(kickTrig, snareTrig*0.85) * sectionEnergy * clamp01(sens*0.90))
	lvl := clamp01(bands[0]*0.16 + bands[1]*0.15 + bands[3]*0.15 + bands[4]*0.16 + bands[6]*0.13 + beat*0.25)

	return DSPFrame{
		Level:          lvl,
		Beat:           beat,
		Bands:          bands,
		Kick:           clamp01(kickTrig * sectionEnergy),
		Snare:          clamp01(snareTrig * sectionEnergy),
		HiHat:          clamp01(hihatTrig * sectionEnergy),
		Flux:           beat * 0.85,
		RawPeak:        lvl * 0.65,
		SignalDetected: true,
		Source:         SourceSpotifyConnect,
		UpdatedAt:      now,
	}
}

func clamp01(v float64) float64 {
	if v < 0 {
		return 0
	}
	if v > 1 {
		return 1
	}
	return v
}
