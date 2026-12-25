package effects

import (
	"context"
	"encoding/json"
	"fmt"
	"math"
	"math/rand"
	"os"
	"strconv"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/openrgb"
)

// Common color helpers
func HexToColor(s string, fallback openrgb.Color) openrgb.Color {
	s = strings.TrimPrefix(s, "#")
	if len(s) != 6 {
		return fallback
	}
	r, err1 := strconv.ParseUint(s[0:2], 16, 8)
	g, err2 := strconv.ParseUint(s[2:4], 16, 8)
	b, err3 := strconv.ParseUint(s[4:6], 16, 8)
	if err1 != nil || err2 != nil || err3 != nil {
		return fallback
	}
	return openrgb.Color{R: uint8(r), G: uint8(g), B: uint8(b)}
}

func ColorToHex(c openrgb.Color) string {
	return fmt.Sprintf("%02X%02X%02X", c.R, c.G, c.B)
}

func Blend(c1, c2 openrgb.Color, t float64) openrgb.Color {
	if t <= 0 {
		return c1
	}
	if t >= 1 {
		return c2
	}
	return openrgb.Color{
		R: uint8(float64(c1.R)*(1.0-t) + float64(c2.R)*t),
		G: uint8(float64(c1.G)*(1.0-t) + float64(c2.G)*t),
		B: uint8(float64(c1.B)*(1.0-t) + float64(c2.B)*t),
	}
}

func Scale(c openrgb.Color, f float64) openrgb.Color {
	if f <= 0 {
		return openrgb.Color{}
	}
	if f >= 1 {
		return c
	}
	return openrgb.Color{
		R: uint8(math.Round(float64(c.R) * f)),
		G: uint8(math.Round(float64(c.G) * f)),
		B: uint8(math.Round(float64(c.B) * f)),
	}
}

func HSVToColor(h, s, v float64) openrgb.Color {
	h = math.Mod(h, 1.0)
	if h < 0 {
		h += 1.0
	}
	var r, g, b float64
	if s == 0 {
		r, g, b = v, v, v
	} else {
		i := math.Floor(h * 6)
		f := h*6 - i
		p := v * (1 - s)
		q := v * (1 - s*f)
		t := v * (1 - s*(1-f))
		switch int(i) % 6 {
		case 0:
			r, g, b = v, t, p
		case 1:
			r, g, b = q, v, p
		case 2:
			r, g, b = p, v, t
		case 3:
			r, g, b = p, q, v
		case 4:
			r, g, b = t, p, v
		case 5:
			r, g, b = v, p, q
		}
	}
	return openrgb.Color{
		R: uint8(math.Round(r * 255)),
		G: uint8(math.Round(g * 255)),
		B: uint8(math.Round(b * 255)),
	}
}

// Effect function signature
type EffectFunc func(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error

var (
	registryMu sync.RWMutex
	registry   = make(map[string]EffectFunc)
)

func Register(name string, fn EffectFunc) {
	registryMu.Lock()
	defer registryMu.Unlock()
	registry[name] = fn
}

func Get(name string) (EffectFunc, bool) {
	registryMu.RLock()
	defer registryMu.RUnlock()
	fn, ok := registry[name]
	return fn, ok
}

func List() []string {
	registryMu.RLock()
	defer registryMu.RUnlock()
	names := make([]string, 0, len(registry))
	for k := range registry {
		names = append(names, k)
	}
	return names
}

type AudioState struct {
	Level      float64    `json:"level"`
	Beat       float64    `json:"beat"`
	Bands      [8]float64 `json:"bands"`
	LastUpdate time.Time  `json:"last_update"`
}

type TrackMetadata struct {
	Title       string    `json:"title"`
	Artist      string    `json:"artist"`
	Album       string    `json:"album"`
	Genre       string    `json:"genre"`
	BPM         float64   `json:"bpm"`
	Energy      float64   `json:"energy"` // 0.0 - 1.0
	DurationMs  int64     `json:"duration_ms"`
	AlbumArtURL string    `json:"album_art_url"`
	Palette     []string  `json:"palette"`    // Hex colors e.g. ["#FF0055", "#00F0FF", "#FFE600", "#110022"]
	StyleHint   string    `json:"style_hint"` // e.g. "synthwave", "rave", "metal", "lofi", "miku", "ambient", "neon"
	IsPlaying   bool      `json:"is_playing"`
	Source      string    `json:"source"` // "spotify_desktop", "android_app", "id3_api"
	LastUpdate  time.Time `json:"last_update"`
}

var (
	globalAudioMu       sync.RWMutex
	globalAudioState    AudioState
	globalTrackMu       sync.RWMutex
	globalTrackMetadata TrackMetadata
)

func SetGlobalAudioState(state AudioState) {
	globalAudioMu.Lock()
	defer globalAudioMu.Unlock()
	state.LastUpdate = time.Now()
	globalAudioState = state
}

func SetGlobalTrackMetadata(meta TrackMetadata) {
	globalTrackMu.Lock()
	defer globalTrackMu.Unlock()
	meta.LastUpdate = time.Now()
	ClassifyMusicStyleAndPalette(&meta)
	globalTrackMetadata = meta
}

func GetGlobalTrackMetadata() TrackMetadata {
	globalTrackMu.RLock()
	defer globalTrackMu.RUnlock()
	return globalTrackMetadata
}

// ClassifyMusicStyleAndPalette auto-detects visualizer style and palette based on ID3 tags, genre, or artist
func ClassifyMusicStyleAndPalette(meta *TrackMetadata) {
	text := strings.ToLower(fmt.Sprintf("%s %s %s %s", meta.Genre, meta.Artist, meta.Title, meta.Album))

	// If palette not supplied, infer aesthetic palette from genre/artist
	if len(meta.Palette) == 0 {
		switch {
		case strings.Contains(text, "synthwave") || strings.Contains(text, "retrowave") || strings.Contains(text, "outrun") ||
			strings.Contains(text, "kavinsky") || strings.Contains(text, "carpenter brut") || strings.Contains(text, "weeknd") ||
			strings.Contains(text, "gunship") || strings.Contains(text, "daft punk"):
			meta.Palette = []string{"FF007F", "00F0FF", "7B1FA2", "FFE600"}
			if meta.StyleHint == "" {
				meta.StyleHint = "music_synthwave_audio"
			}

		case strings.Contains(text, "metal") || strings.Contains(text, "rock") || strings.Contains(text, "deathcore") ||
			strings.Contains(text, "mick gordon") || strings.Contains(text, "doom") || strings.Contains(text, "slipknot") ||
			strings.Contains(text, "phonk") || strings.Contains(text, "rammstein"):
			meta.Palette = []string{"FF1100", "FF4500", "FFCC00", "110000"}
			if meta.StyleHint == "" {
				meta.StyleHint = "music_subwoofer_heat"
			}

		case strings.Contains(text, "vocaloid") || strings.Contains(text, "miku") || strings.Contains(text, "yoasobi") ||
			strings.Contains(text, "ado") || strings.Contains(text, "anime") || strings.Contains(text, "city pop") ||
			strings.Contains(text, "future funk") || strings.Contains(text, "j-pop"):
			meta.Palette = []string{"39C5BB", "FF69B4", "00BFFF", "FFFFFF"}
			if meta.StyleHint == "" {
				meta.StyleHint = "music_concert_rhythm"
			}

		case strings.Contains(text, "edm") || strings.Contains(text, "techno") || strings.Contains(text, "house") ||
			strings.Contains(text, "dubstep") || strings.Contains(text, "trance") || strings.Contains(text, "rave") ||
			strings.Contains(text, "skrillex") || strings.Contains(text, "deadmau5") || strings.Contains(text, "subtronics"):
			meta.Palette = []string{"00FFCC", "FF0055", "FFFF00", "8A2BE2"}
			if meta.StyleHint == "" {
				meta.StyleHint = "music_strobe_rave"
			}

		case strings.Contains(text, "lofi") || strings.Contains(text, "chill") || strings.Contains(text, "study") ||
			strings.Contains(text, "jazz") || strings.Contains(text, "ambient") || strings.Contains(text, "classical") ||
			strings.Contains(text, "acoustic"):
			meta.Palette = []string{"9C7A5B", "6A5ACD", "4682B4", "2E1F18"}
			if meta.StyleHint == "" {
				meta.StyleHint = "music_ambient_swell"
			}

		default:
			// Dynamic multi-color default
			meta.Palette = []string{"00F0FF", "FF007F", "FFE600", "001133"}
			if meta.StyleHint == "" {
				meta.StyleHint = "music_spectrum"
			}
		}
	} else if meta.StyleHint == "" {
		meta.StyleHint = "music_spectrum"
	}
}

func currentEngineAudio() AudioState {
	globalAudioMu.RLock()
	defer globalAudioMu.RUnlock()
	if time.Since(globalAudioState.LastUpdate) < 1200*time.Millisecond {
		return globalAudioState
	}
	return AudioState{
		LastUpdate: time.Now(),
	}
}

func isDedicatedMusicEffect(name string) bool {
	return strings.HasPrefix(name, "music_") || name == "album_art_ambient" || name == "audio_push"
}

type EngineState struct {
	ActiveEffect string   `json:"active_effect"`
	Args         []string `json:"args"`
	PreviousEffect string `json:"previous_effect,omitempty"`
	PreviousArgs   []string `json:"previous_args,omitempty"`
	LastUpdated  string   `json:"last_updated"`
}

// Engine coordinates running effects
type Engine struct {
	mu             sync.Mutex
	fleet          *openrgb.Fleet
	cancel         context.CancelFunc
	currentEffect  string
	currentArgs    []string
	previousEffect string
	previousArgs   []string
	savedEffect    string
	savedArgs      []string
	isNotifying    bool
	notifyID       uint64
	directCh       chan openrgb.Color
	statePath      string
}

func NewEngine(fleet *openrgb.Fleet) *Engine {
	return &Engine{
		fleet:    fleet,
		directCh: make(chan openrgb.Color, 64),
	}
}

func (e *Engine) SetStatePath(path string) {
	e.mu.Lock()
	defer e.mu.Unlock()
	e.statePath = path
}

func isTransientEffect(name string) bool {
	return name == "" || name == "off" || name == "game_generative" ||
		name == "controller_hud" || strings.HasPrefix(name, "notify_") ||
		strings.HasPrefix(name, "game_")
}

func (e *Engine) saveStateLocked() {
	if e.statePath == "" {
		return
	}
	active := e.currentEffect
	prev := e.previousEffect
	prevArgs := e.previousArgs
	// Never overwrite baseline previous_effect with transient game/controller/notify states
	if isTransientEffect(active) && isTransientEffect(prev) {
		prev = "weather_metrics"
		prevArgs = nil
	}
	st := EngineState{
		ActiveEffect:   active,
		Args:           e.currentArgs,
		PreviousEffect: prev,
		PreviousArgs:   prevArgs,
		LastUpdated:    time.Now().Format(time.RFC3339),
	}
	data, err := json.MarshalIndent(st, "", "  ")
	if err == nil {
		_ = os.WriteFile(e.statePath, data, 0644)
	}
}

func (e *Engine) LoadAndRestoreState() error {
	e.mu.Lock()
	sp := e.statePath
	e.mu.Unlock()

	defaultEffect := "weather_metrics"

	if sp == "" {
		return e.Start(defaultEffect, nil)
	}
	data, err := os.ReadFile(sp)
	if err != nil {
		return e.Start(defaultEffect, nil)
	}
	var st EngineState
	if err := json.Unmarshal(data, &st); err != nil {
		return e.Start(defaultEffect, nil)
	}
	if !isTransientEffect(st.PreviousEffect) {
		e.mu.Lock()
		e.previousEffect = st.PreviousEffect
		e.previousArgs = append([]string(nil), st.PreviousArgs...)
		e.mu.Unlock()
	}
	if isTransientEffect(st.ActiveEffect) {
		if !isTransientEffect(st.PreviousEffect) {
			return e.Start(st.PreviousEffect, st.PreviousArgs)
		}
		return e.Start(defaultEffect, nil)
	}
	return e.Start(st.ActiveEffect, st.Args)
}

func (e *Engine) PushAudioState(state AudioState) {
	SetGlobalAudioState(state)
	e.mu.Lock()
	eff := e.currentEffect
	fleet := e.fleet
	e.mu.Unlock()
	if fleet != nil {
		fleet.SetLiveAudio(openrgb.LiveAudioSnapshot{
			Level:         state.Level,
			Beat:          state.Beat,
			Bands:         state.Bands,
			Active:        state.Level > 0.015,
			IsMusicEffect: isDedicatedMusicEffect(eff),
		})
	}
}

func (e *Engine) GetAudioState() AudioState {
	return currentEngineAudio()
}

func (e *Engine) PushTrackMetadata(meta TrackMetadata) {
	SetGlobalTrackMetadata(meta)
}

func (e *Engine) GetTrackMetadata() TrackMetadata {
	return GetGlobalTrackMetadata()
}

func (e *Engine) GetDynamicZones() []openrgb.DynamicZoneDescriptor {
	if e.fleet == nil {
		return nil
	}
	return e.fleet.GetDynamicZoneDescriptors()
}

func (e *Engine) SetZoneColors(zoneIdx int, colors []openrgb.Color) error {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.fleet == nil {
		return fmt.Errorf("fleet not initialized")
	}
	e.fleet.TransitionZoneTo(zoneIdx, colors, 450*time.Millisecond)
	return nil
}

func (e *Engine) Start(name string, args []string) error {
	e.mu.Lock()
	defer e.mu.Unlock()

	e.isNotifying = false
	return e.startLocked(name, args)
}

func (e *Engine) startLocked(name string, args []string) error {
	fn, ok := Get(name)
	if !ok {
		return fmt.Errorf("unknown effect: %s", name)
	}

	// Stop active running effect
	if e.cancel != nil {
		e.cancel()
		e.cancel = nil
	}

	e.fleet.BeginTransition(650 * time.Millisecond)
	e.fleet.InitDirectMode()

	ctx, cancel := context.WithCancel(context.Background())
	e.cancel = cancel
	e.currentEffect = name
	e.currentArgs = args
	if !isTransientEffect(name) {
		e.previousEffect = name
		e.previousArgs = append([]string(nil), args...)
	}
	e.saveStateLocked()

	aud := currentEngineAudio()
	e.fleet.SetLiveAudio(openrgb.LiveAudioSnapshot{
		Level:         aud.Level,
		Beat:          aud.Beat,
		Bands:         aud.Bands,
		Active:        aud.Level > 0.015,
		IsMusicEffect: isDedicatedMusicEffect(name),
	})

	go func() {
		_ = fn(ctx, e.fleet, e.directCh, args)
	}()

	return nil
}

func (e *Engine) Stop() error {
	e.mu.Lock()
	defer e.mu.Unlock()

	e.isNotifying = false
	return e.stopLocked()
}

// Shutdown cancels the active effect goroutine cleanly on daemon termination (SIGTERM)
// without overwriting the saved effect in state.json with "off".
func (e *Engine) Shutdown() {
	e.mu.Lock()
	defer e.mu.Unlock()

	e.isNotifying = false
	if e.cancel != nil {
		e.cancel()
		e.cancel = nil
	}
}

func (e *Engine) stopLocked() error {
	if e.cancel != nil {
		e.cancel()
		e.cancel = nil
	}
	if e.currentEffect != "" && e.currentEffect != "off" && !strings.HasPrefix(e.currentEffect, "notify_") {
		e.previousEffect = e.currentEffect
		e.previousArgs = append([]string(nil), e.currentArgs...)
	}
	e.currentEffect = "off"
	e.currentArgs = nil
	e.saveStateLocked()

	ctx, cancel := context.WithCancel(context.Background())
	e.cancel = cancel
	go func() {
		e.fleet.TransitionAll(ctx, openrgb.Color{R: 0, G: 0, B: 0}, 480*time.Millisecond)
	}()
	return nil
}

// Resume exits Blackout ("off") mode and restores the last active lighting effect
// (or defaults to weather_metrics if none was recorded).
func (e *Engine) Resume() (string, []string, error) {
	e.mu.Lock()
	defer e.mu.Unlock()

	e.isNotifying = false
	target := e.previousEffect
	args := e.previousArgs
	if target == "" || target == "off" || strings.HasPrefix(target, "notify_") {
		target = "weather_metrics"
		args = nil
	}
	if err := e.startLocked(target, args); err != nil {
		target = "weather_metrics"
		args = nil
		err = e.startLocked(target, args)
		return target, args, err
	}
	return target, args, nil
}

// ToggleBlackout toggles between Blackout ("off") and the active/previous lighting effect.
func (e *Engine) ToggleBlackout() (isBlackout bool, activeEffect string, err error) {
	e.mu.Lock()
	defer e.mu.Unlock()

	e.isNotifying = false
	if e.currentEffect == "" || e.currentEffect == "off" {
		target := e.previousEffect
		args := e.previousArgs
		if target == "" || target == "off" || strings.HasPrefix(target, "notify_") {
			target = "weather_metrics"
			args = nil
		}
		if err := e.startLocked(target, args); err != nil {
			target = "weather_metrics"
			args = nil
			err = e.startLocked(target, args)
			return false, target, err
		}
		return false, target, nil
	}
	err = e.stopLocked()
	return true, "off", err
}

func (e *Engine) PreviousEffect() string {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.previousEffect == "" || e.previousEffect == "off" {
		return "weather_metrics"
	}
	return e.previousEffect
}

func (e *Engine) Status() string {
	e.mu.Lock()
	defer e.mu.Unlock()
	if e.currentEffect == "" {
		return "off"
	}
	return e.currentEffect
}

func (e *Engine) TriggerNotification(hexColor, style string, targetZones []string, durationMs int) error {
	e.mu.Lock()
	defer e.mu.Unlock()

	col := parseColorOrHex(hexColor)
	if style == "" {
		style = "pulse"
	}
	if durationMs <= 0 {
		durationMs = 1800
	}

	zones := resolveTargetZones(targetZones, len(e.fleet.Zones))

	if !e.isNotifying {
		e.savedEffect = e.currentEffect
		e.savedArgs = e.currentArgs
	}
	e.isNotifying = true
	e.notifyID++
	currentID := e.notifyID

	if e.cancel != nil {
		e.cancel()
		e.cancel = nil
	}

	if style == "double_strobe" || style == "triple_flash" {
		// Intentional immediate optical strike for urgent alert styles
		e.fleet.CancelTransition()
	} else {
		e.fleet.BeginTransition(260 * time.Millisecond)
	}
	e.fleet.InitDirectMode()

	ctx, cancel := context.WithCancel(context.Background())
	e.cancel = cancel
	e.currentEffect = "notify_" + style

	go func(notifID uint64) {
		defer cancel()
		e.runNotificationAnimation(ctx, col, style, zones, durationMs)

		e.mu.Lock()
		defer e.mu.Unlock()

		if e.notifyID == notifID && e.isNotifying {
			e.isNotifying = false
			if e.savedEffect != "" && e.savedEffect != "off" && !strings.HasPrefix(e.savedEffect, "notify_") {
				_ = e.startLocked(e.savedEffect, e.savedArgs)
			} else {
				_ = e.stopLocked()
			}
		}
	}(currentID)

	return nil
}

func resolveTargetZones(zoneNames []string, maxZones int) map[int]bool {
	res := make(map[int]bool)
	if len(zoneNames) == 0 {
		for i := 0; i < maxZones; i++ {
			res[i] = true
		}
		return res
	}

	for _, zn := range zoneNames {
		zn = strings.ToLower(strings.TrimSpace(zn))
		switch zn {
		case "all", "*":
			for i := 0; i < maxZones; i++ {
				res[i] = true
			}
		case "fans", "argb":
			for _, z := range ARGBZones {
				res[z] = true
			}
		case "ram":
			for _, z := range RAMZones {
				res[z] = true
			}
		case "mouse":
			for _, z := range MouseZones {
				res[z] = true
			}
		case "keyboard", "kb", "keys":
			res[KeyboardZone] = true
		case "keyboard+mouse", "mouse+keyboard", "peripherals":
			res[KeyboardZone] = true
			for _, z := range MouseZones {
				res[z] = true
			}
		case "mobo", "motherboard":
			for _, z := range []int{8, 9, 10, 11} {
				res[z] = true
			}
		case "gpu":
			res[GPUZone] = true
		case "fans+ram", "ram+fans":
			for _, z := range append(ARGBZones, RAMZones...) {
				res[z] = true
			}
		case "fans+mouse", "mouse+fans":
			for _, z := range append(ARGBZones, MouseZones...) {
				res[z] = true
			}
		case "ram+mouse", "mouse+ram":
			for _, z := range append(RAMZones, MouseZones...) {
				res[z] = true
			}
		default:
			var zi int
			if _, err := fmt.Sscanf(zn, "%d", &zi); err == nil && zi >= 0 && zi < maxZones {
				res[zi] = true
			}
		}
	}
	if len(res) == 0 {
		for i := 0; i < maxZones; i++ {
			res[i] = true
		}
	}
	return res
}

func parseColorOrHex(input string) openrgb.Color {
	input = strings.TrimPrefix(strings.TrimSpace(input), "#")
	switch strings.ToLower(input) {
	case "red":
		return openrgb.Color{R: 255, G: 0, B: 0}
	case "green":
		return openrgb.Color{R: 0, G: 255, B: 65}
	case "blue":
		return openrgb.Color{R: 0, G: 120, B: 255}
	case "cyan", "teal", "miku":
		return openrgb.Color{R: 0, G: 240, B: 255}
	case "magenta", "pink":
		return openrgb.Color{R: 255, G: 0, B: 85}
	case "purple":
		return openrgb.Color{R: 128, G: 0, B: 255}
	case "yellow":
		return openrgb.Color{R: 255, G: 230, B: 0}
	case "amber", "orange":
		return openrgb.Color{R: 255, G: 120, B: 0}
	case "white":
		return openrgb.Color{R: 255, G: 255, B: 255}
	default:
		return HexToColor(input, openrgb.Color{R: 0, G: 240, B: 255})
	}
}

func (e *Engine) runNotificationAnimation(ctx context.Context, col openrgb.Color, style string, zones map[int]bool, durationMs int) {
	frameRate := 25 * time.Millisecond
	ticker := time.NewTicker(frameRate)
	defer ticker.Stop()

	startTime := time.Now()
	totalDur := time.Duration(durationMs) * time.Millisecond
	totalFrames := int(totalDur / frameRate)
	frame := 0

	for {
		select {
		case <-ctx.Done():
			return
		case now := <-ticker.C:
			elapsed := now.Sub(startTime)
			if elapsed >= totalDur {
				return
			}

			progress := float64(elapsed) / float64(totalDur)
			var activeCol openrgb.Color
			isBlackout := false

			switch style {
			case "double_strobe":
				// 2 sharp flashes (0-20% on, 20-35% off, 35-55% on, 55-70% off, 70-100% gentle fade)
				if (progress >= 0.0 && progress < 0.20) || (progress >= 0.35 && progress < 0.55) {
					activeCol = col
				} else if progress >= 0.70 {
					fade := 1.0 - (progress-0.70)/0.30
					activeCol = Scale(col, fade*fade)
				} else {
					isBlackout = true
				}

			case "triple_flash":
				// Stylish triple flash: 3 dynamic energy pulses with specular peak bloom
				// followed by an elegant cinematic dissolve
				white := openrgb.Color{R: 255, G: 255, B: 255}
				if progress < 0.22 {
					// Pulse 1
					p := progress / 0.22
					var intensity float64
					if p < 0.3 {
						intensity = p / 0.3
					} else {
						intensity = math.Pow(1.0-(p-0.3)/0.7, 2.2)
					}
					activeCol = Scale(col, intensity)
					if intensity > 0.85 {
						activeCol = Blend(activeCol, white, (intensity-0.85)/0.15*0.35)
					}
				} else if progress < 0.44 {
					// Pulse 2
					p := (progress - 0.22) / 0.22
					var intensity float64
					if p < 0.3 {
						intensity = p / 0.3
					} else {
						intensity = math.Pow(1.0-(p-0.3)/0.7, 2.2)
					}
					activeCol = Scale(col, intensity)
					if intensity > 0.85 {
						activeCol = Blend(activeCol, white, (intensity-0.85)/0.15*0.45)
					}
				} else if progress < 0.70 {
					// Pulse 3 (Crescendo pulse)
					p := (progress - 0.44) / 0.26
					var intensity float64
					if p < 0.35 {
						intensity = p / 0.35
					} else {
						intensity = math.Pow(1.0-(p-0.35)/0.65, 1.8)
					}
					activeCol = Scale(col, intensity)
					if intensity > 0.80 {
						activeCol = Blend(activeCol, white, (intensity-0.80)/0.20*0.55)
					}
				} else {
					// Outro Dissolve / Bloom
					fade := math.Pow(1.0-(progress-0.70)/0.30, 2.0)
					activeCol = Scale(col, fade*0.35)
					if fade < 0.02 {
						isBlackout = true
					}
				}

			case "solid":
				if progress < 0.15 {
					u := progress / 0.15
					activeCol = Scale(col, u*u*(3.0-2.0*u))
				} else if progress < 0.80 {
					activeCol = col
				} else {
					u := 1.0 - (progress-0.80)/0.20
					activeCol = Scale(col, u*u*(3.0-2.0*u))
				}

			case "comet", "chase":
				// Rapid orbital rotation around physical zones
				arrays := make(map[int][]openrgb.Color)
				rotSpeed := 1.2
				pos := int(progress * float64(len(PhysicalZoneOrder)) * rotSpeed * 8)
				activeZI := PhysicalZoneOrder[pos%len(PhysicalZoneOrder)]

				for zi := range zones {
					n := e.fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					if zi == activeZI {
						for i := range buf {
							buf[i] = col
						}
					}
					arrays[zi] = buf
				}
				e.fleet.SetZoneLEDArraysInstant(arrays)
				frame++
				continue

			case "rainbow":
				hue := math.Mod(progress*3.0, 1.0)
				activeCol = HSVToColor(hue, 1.0, 1.0)

			case "pulse":
				fallthrough
			default:
				// Smooth breathing sine waves (2 cycles)
				sine := math.Sin(progress * math.Pi * 4.0)
				intensity := math.Pow((sine+1.0)/2.0, 1.5)
				if intensity < 0.05 {
					intensity = 0.0
				}
				activeCol = Scale(col, intensity)
			}

			// Push colors to target zones
			arrays := make(map[int][]openrgb.Color)
			for zi := range zones {
				n := e.fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				if !isBlackout {
					for i := range buf {
						buf[i] = activeCol
					}
				}
				arrays[zi] = buf
			}
			if style == "double_strobe" || style == "triple_flash" {
				e.fleet.SetZoneLEDArraysInstant(arrays)
			} else {
				e.fleet.SetZoneLEDArrays(arrays)
			}
			frame++
			_ = totalFrames
		}
	}
}

func (e *Engine) DirectPush(c openrgb.Color) bool {
	e.mu.Lock()
	isAudio := (e.currentEffect == "audio_push")
	e.mu.Unlock()

	if !isAudio {
		return false
	}
	select {
	case e.directCh <- c:
		return true
	default:
		return true // channel full, drop frame without blocking
	}
}

// Zone constants
var (
	ARGBZones         = []int{8, 10, 11, 12}
	RAMZones          = []int{0, 1, 2, 3}
	GPUZone           = 4
	MouseZones        = []int{5, 6, 7}
	MoboOnboardZone   = 9
	KeyboardZone      = 16
	SmoothZones       = []int{0, 1, 2, 3, 4, 5, 6, 7, 16}
	PhysicalZoneOrder = []int{8, 9, 4, 0, 1, 2, 3, 16, 7, 6, 5}
)

func init() {
	// 1. argb_runner (Single LED ARGB Sequencer)
	Register("argb_runner", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		colorArg := "00F0FF"
		step := 30 * time.Millisecond
		tailLen := 0
		bgCol := openrgb.Color{}

		if len(args) > 0 && args[0] != "" {
			colorArg = args[0]
		}
		if len(args) > 1 {
			if s, err := strconv.ParseFloat(args[1], 64); err == nil && s > 0 {
				step = time.Duration(s * float64(time.Second))
			}
		}
		if len(args) > 2 {
			if t, err := strconv.Atoi(args[2]); err == nil && t >= 0 {
				tailLen = t
			}
		}
		if len(args) > 3 {
			bgCol = HexToColor(args[3], openrgb.Color{})
		}

		isRainbow := strings.EqualFold(colorArg, "rainbow")
		dotColor := HexToColor(colorArg, openrgb.Color{R: 0, G: 240, B: 255})

		type ledRef struct {
			zi  int
			idx int
		}
		seq := make([]ledRef, 0, 112)
		for _, zi := range ARGBZones {
			n := fleet.Zones[zi].LEDCount
			for i := 0; i < n; i++ {
				seq = append(seq, ledRef{zi: zi, idx: i})
			}
		}
		total := len(seq)
		if total == 0 {
			return nil
		}

		ticker := time.NewTicker(step)
		defer ticker.Stop()

		pos := 0
		hue := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)
				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = bgCol
					}
					arrays[zi] = buf
				}

				activeCol := dotColor
				if isRainbow {
					activeCol = HSVToColor(hue, 1.0, 1.0)
					hue += 0.008
				}

				head := seq[pos%total]
				arrays[head.zi][head.idx] = activeCol

				if tailLen > 0 {
					for t := 1; t <= tailLen; t++ {
						fade := math.Pow(1.0-(float64(t)/float64(tailLen+1)), 1.5)
						trailCol := Blend(bgCol, activeCol, fade)
						tIdx := (pos - t + total*1000) % total
						ref := seq[tIdx]
						arrays[ref.zi][ref.idx] = trailCol
					}
				}

				fleet.SetZoneLEDArrays(arrays)
				pos++
			}
		}
	})

	// 2. fleet_runner (Global LED Sequencer across RAM, Mobo, GPU, Fans, Mouse)
	Register("fleet_runner", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		colorArg := "00F0FF"
		step := 25 * time.Millisecond
		tailLen := 0
		bgCol := openrgb.Color{}

		if len(args) > 0 && args[0] != "" {
			colorArg = args[0]
		}
		if len(args) > 1 {
			if s, err := strconv.ParseFloat(args[1], 64); err == nil && s > 0 {
				step = time.Duration(s * float64(time.Second))
			}
		}
		if len(args) > 2 {
			if t, err := strconv.Atoi(args[2]); err == nil && t >= 0 {
				tailLen = t
			}
		}
		if len(args) > 3 {
			bgCol = HexToColor(args[3], openrgb.Color{})
		}

		isRainbow := strings.EqualFold(colorArg, "rainbow")
		dotColor := HexToColor(colorArg, openrgb.Color{R: 0, G: 240, B: 255})

		type ledRef struct {
			zi  int
			idx int
		}
		seq := make([]ledRef, 0, 150)
		for _, zi := range PhysicalZoneOrder {
			n := fleet.Zones[zi].LEDCount
			for i := 0; i < n; i++ {
				seq = append(seq, ledRef{zi: zi, idx: i})
			}
		}
		total := len(seq)
		if total == 0 {
			return nil
		}

		ticker := time.NewTicker(step)
		defer ticker.Stop()

		pos := 0
		hue := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = bgCol
					}
					arrays[zi] = buf
				}

				activeCol := dotColor
				if isRainbow {
					activeCol = HSVToColor(hue, 1.0, 1.0)
					hue += 0.007
				}

				head := seq[pos%total]
				arrays[head.zi][head.idx] = activeCol

				if tailLen > 0 {
					for t := 1; t <= tailLen; t++ {
						fade := math.Pow(1.0-(float64(t)/float64(tailLen+1)), 1.5)
						trailCol := Blend(bgCol, activeCol, fade)
						tIdx := (pos - t + total*1000) % total
						ref := seq[tIdx]
						arrays[ref.zi][ref.idx] = trailCol
					}
				}

				fleet.SetZoneLEDArrays(arrays)
				pos++
			}
		}
	})

	// 3. cyberpunk
	Register("cyberpunk", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		neonYellow := openrgb.Color{R: 255, G: 230, B: 0}
		hotMagenta := openrgb.Color{R: 255, G: 0, B: 85}
		electricCyan := openrgb.Color{R: 0, G: 240, B: 255}
		darkNavy := openrgb.Color{R: 5, G: 0, B: 15}

		type stripState struct {
			pos   float64
			speed float64
			color openrgb.Color
		}
		palette := []openrgb.Color{electricCyan, hotMagenta, neonYellow}
		strips := make(map[int]*stripState)
		for _, zi := range ARGBZones {
			n := fleet.Zones[zi].LEDCount
			strips[zi] = &stripState{
				pos:   rand.Float64() * float64(n),
				speed: 0.7 + rand.Float64()*0.6,
				color: palette[rand.Intn(len(palette))],
			}
		}

		ticker := time.NewTicker(35 * time.Millisecond)
		defer ticker.Stop()
		t := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				// Smooth zones (RAM, GPU, Mouse)
				phase := (math.Sin(t*0.8) + 1.0) / 2.0
				var ramCol openrgb.Color
				if phase < 0.5 {
					ramCol = Blend(hotMagenta, neonYellow, phase*2.0)
				} else {
					ramCol = Blend(neonYellow, electricCyan, (phase-0.5)*2.0)
				}
				for _, zi := range SmoothZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = ramCol
					}
					arrays[zi] = buf
				}

				// Mobo Onboard
				moboCol := Blend(neonYellow, electricCyan, (math.Cos(t*1.2)+1.0)/2.0)
				moboBuf := make([]openrgb.Color, fleet.Zones[MoboOnboardZone].LEDCount)
				for i := range moboBuf {
					moboBuf[i] = moboCol
				}
				arrays[MoboOnboardZone] = moboBuf

				// ARGB Strips
				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					st := strips[zi]
					st.pos = math.Mod(st.pos+st.speed, float64(n))
					if rand.Float64() < 0.03 {
						st.color = palette[rand.Intn(len(palette))]
					}
					head := int(st.pos)
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						dist := (head - i + n) % n
						if dist < 4 {
							intensity := 1.0 - (float64(dist) / 4.0)
							buf[i] = Blend(darkNavy, st.color, intensity)
						} else {
							buf[i] = darkNavy
						}
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				t += 0.035
			}
		}
	})

	// 4. matrix
	Register("matrix", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		phosphorGreen := openrgb.Color{R: 0, G: 255, B: 65}
		headWhite := openrgb.Color{R: 220, G: 255, B: 220}
		deepGreen := openrgb.Color{R: 0, G: 30, B: 8}
		black := openrgb.Color{}

		type drop struct {
			pos     float64
			speed   float64
			tailLen int
			maxLen  int
		}
		newDrop := func(max int) *drop {
			return &drop{
				pos:     -float64(rand.Intn(4)),
				speed:   0.6 + rand.Float64()*0.6,
				tailLen: 3 + rand.Intn(4),
				maxLen:  max,
			}
		}

		drops := make(map[int][]*drop)
		for _, zi := range ARGBZones {
			n := fleet.Zones[zi].LEDCount
			numDrops := 2
			if n > 32 {
				numDrops = n / 16
			}
			dl := make([]*drop, numDrops)
			for d := range dl {
				dl[d] = newDrop(n)
			}
			drops[zi] = dl
		}
		for _, zi := range RAMZones {
			drops[zi] = []*drop{newDrop(5)}
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				// ARGB Strips
				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for _, d := range drops[zi] {
						d.pos += d.speed
						if d.pos-float64(d.tailLen) > float64(d.maxLen) {
							d.pos = -float64(rand.Intn(3))
							d.speed = 0.6 + rand.Float64()*0.6
						}
						head := int(d.pos)
						for i := 0; i < n; i++ {
							if head >= 0 && head < n && i == head {
								buf[i] = headWhite
							} else if i < head && i >= head-d.tailLen {
								fade := 1.0 - float64(head-i)/float64(d.tailLen)
								col := Blend(deepGreen, phosphorGreen, fade)
								if buf[i] == black || buf[i] == deepGreen {
									buf[i] = col
								}
							}
						}
					}
					arrays[zi] = buf
				}

				// RAM
				for _, zi := range RAMZones {
					buf := make([]openrgb.Color, 5)
					for _, d := range drops[zi] {
						d.pos += d.speed
						if d.pos-float64(d.tailLen) > float64(d.maxLen) {
							d.pos = -float64(rand.Intn(2))
							d.speed = 0.5 + rand.Float64()*0.5
						}
						head := int(d.pos)
						for i := 0; i < 5; i++ {
							if head >= 0 && head < 5 && i == head {
								buf[i] = headWhite
							} else if i < head && i >= head-d.tailLen {
								fade := 1.0 - float64(head-i)/float64(d.tailLen)
								buf[i] = Blend(deepGreen, phosphorGreen, fade)
							}
						}
					}
					arrays[zi] = buf
				}

				// Mouse & GPU & Mobo Onboard
				glowingGreen := Scale(phosphorGreen, 0.4)
				for _, zi := range append([]int{GPUZone, MoboOnboardZone}, MouseZones...) {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = glowingGreen
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
			}
		}
	})

	// 5. synthwave
	Register("synthwave", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 255, G: 20, B: 147},
			{R: 121, G: 40, B: 202},
			{R: 0, G: 255, B: 255},
			{R: 255, G: 107, B: 0},
		}
		samplePalette := func(pos float64) openrgb.Color {
			p := math.Mod(pos, 1.0)
			if p < 0 {
				p += 1.0
			}
			p *= float64(len(palette))
			idx := int(p)
			frac := p - float64(idx)
			c1 := palette[idx%len(palette)]
			c2 := palette[(idx+1)%len(palette)]
			return Blend(c1, c2, frac)
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()
		offset := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				// Smooth zones
				for _, zi := range SmoothZones {
					n := fleet.Zones[zi].LEDCount
					col := samplePalette(offset + float64(zi)*0.05)
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				// Mobo Onboard
				moboCol := samplePalette(offset + 0.3)
				moboBuf := make([]openrgb.Color, fleet.Zones[MoboOnboardZone].LEDCount)
				for i := range moboBuf {
					moboBuf[i] = moboCol
				}
				arrays[MoboOnboardZone] = moboBuf

				// ARGB Strips
				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						pos := offset + float64(zi)*0.1 + (float64(i)/float64(n))*0.5
						buf[i] = samplePalette(pos)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				offset = math.Mod(offset+0.015, 1.0)
			}
		}
	})

	// 6. aurora
	Register("aurora", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 0, G: 255, B: 135},
			{R: 96, G: 239, B: 255},
			{R: 123, G: 44, B: 191},
			{R: 58, G: 12, B: 163},
			{R: 0, G: 201, B: 167},
		}
		sampleAurora := func(t, coord float64) openrgb.Color {
			w1 := math.Sin(t*0.7 + coord*3.0)
			w2 := math.Cos(t*0.4 - coord*2.0)
			norm := (w1 + w2 + 2.0) / 4.0
			p := norm * float64(len(palette)-1)
			idx := int(p)
			frac := p - float64(idx)
			c1 := palette[idx]
			c2 := palette[int(math.Min(float64(idx+1), float64(len(palette)-1)))]
			return Blend(c1, c2, frac)
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()
		t := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				for _, zi := range RAMZones {
					n := fleet.Zones[zi].LEDCount
					col := sampleAurora(t, float64(zi)*0.2)
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}
				for _, zi := range append([]int{GPUZone, MoboOnboardZone}, MouseZones...) {
					n := fleet.Zones[zi].LEDCount
					col := sampleAurora(t+0.4, float64(zi)*0.1)
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}
				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						pos := float64(zi)*0.15 + (float64(i)/float64(n))*0.8
						buf[i] = sampleAurora(t, pos)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				t += 0.05
			}
		}
	})

	// 7. supernova
	Register("supernova", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		solarCore := openrgb.Color{R: 255, G: 255, B: 255}
		flareGold := openrgb.Color{R: 255, G: 170, B: 0}
		solarOrange := openrgb.Color{R: 255, G: 69, B: 0}
		crimsonRed := openrgb.Color{R: 139, G: 0, B: 0}
		spaceDark := openrgb.Color{R: 15, G: 0, B: 2}

		solarColor := func(heat float64) openrgb.Color {
			heat = math.Max(0, math.Min(1, heat))
			if heat < 0.25 {
				return Blend(spaceDark, crimsonRed, heat/0.25)
			} else if heat < 0.6 {
				return Blend(crimsonRed, solarOrange, (heat-0.25)/0.35)
			} else if heat < 0.85 {
				return Blend(solarOrange, flareGold, (heat-0.6)/0.25)
			}
			return Blend(flareGold, solarCore, (heat-0.85)/0.15)
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()
		pulse := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				ramHeat := (math.Sin(pulse*1.5)+1.0)*0.35 + 0.30
				for _, zi := range RAMZones {
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					col := solarColor(ramHeat)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range append([]int{GPUZone, MoboOnboardZone}, MouseZones...) {
					heat := (math.Sin(pulse+float64(zi)*0.3)+1.0)*0.3 + 0.3
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					col := solarColor(heat)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						dist := float64(i) / float64(n)
						wave := math.Sin(pulse*1.4 - dist*3.5)
						heat := math.Max(0.25, (wave+1.0)/2.0)
						buf[i] = solarColor(heat)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				pulse += 0.06
			}
		}
	})

	// 8. abyss
	Register("abyss", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		abyssBlack := openrgb.Color{R: 0, G: 4, B: 12}
		midnightNavy := openrgb.Color{R: 0, G: 20, B: 50}
		bioAqua := openrgb.Color{R: 0, G: 229, B: 255}
		bioSeafoam := openrgb.Color{R: 0, G: 255, B: 198}

		bioFlashes := make(map[int]map[int]int)
		for _, zi := range ARGBZones {
			bioFlashes[zi] = make(map[int]int)
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()
		t := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				swell := (math.Sin(t*0.6) + 1.0) / 2.0
				ramBase := Blend(abyssBlack, midnightNavy, swell)
				for _, zi := range RAMZones {
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					for i := range buf {
						buf[i] = ramBase
					}
					arrays[zi] = buf
				}

				for _, zi := range append([]int{GPUZone, MoboOnboardZone}, MouseZones...) {
					col := Blend(midnightNavy, bioAqua, (math.Sin(t*0.9)+1.0)*0.25)
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					if rand.Float64() < 0.12 {
						bioFlashes[zi][rand.Intn(n)] = 4 + rand.Intn(5)
					}
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						base := Blend(abyssBlack, midnightNavy, (math.Sin(t+float64(i)*0.3)+1.0)*0.2)
						if life, ok := bioFlashes[zi][i]; ok {
							intensity := math.Pow(float64(life)/8.0, 1.2)
							flashCol := bioAqua
							if i%2 == 0 {
								flashCol = bioSeafoam
							}
							buf[i] = Blend(base, flashCol, intensity)
							bioFlashes[zi][i]--
							if bioFlashes[zi][i] <= 0 {
								delete(bioFlashes[zi], i)
							}
						} else {
							buf[i] = base
						}
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				t += 0.04
			}
		}
	})

	// 9. magma
	Register("magma", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		obsidian := openrgb.Color{R: 15, G: 2, B: 0}
		deepEmber := openrgb.Color{R: 140, G: 10, B: 0}
		fieryRed := openrgb.Color{R: 255, G: 35, B: 0}
		moltenAmber := openrgb.Color{R: 255, G: 160, B: 0}

		magmaGradient := func(v float64) openrgb.Color {
			v = math.Max(0, math.Min(1, v))
			if v < 0.35 {
				return Blend(obsidian, deepEmber, v/0.35)
			} else if v < 0.75 {
				return Blend(deepEmber, fieryRed, (v-0.35)/0.4)
			}
			return Blend(fieryRed, moltenAmber, (v-0.75)/0.25)
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()
		t := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				for _, zi := range RAMZones {
					heat := (math.Sin(t*0.8+float64(zi)*0.4)+1.0)*0.35 + 0.3
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					col := magmaGradient(heat)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range append([]int{GPUZone, MoboOnboardZone}, MouseZones...) {
					heat := (math.Sin(t*1.1+float64(zi)*0.2)+1.0)*0.35 + 0.25
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					col := magmaGradient(heat)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						pos := float64(i) / float64(n)
						wave := math.Sin(t*1.0 - pos*3.0)
						heat := 0.25 + 0.75*(wave+1.0)/2.0
						buf[i] = magmaGradient(heat)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				t += 0.05
			}
		}
	})

	// 10. ice_shard
	Register("ice_shard", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		glacierDeep := openrgb.Color{R: 0, G: 15, B: 40}
		frostBlue := openrgb.Color{R: 0, G: 119, B: 182}
		iceCyan := openrgb.Color{R: 100, G: 223, B: 223}
		diamondWhite := openrgb.Color{R: 245, G: 255, B: 255}

		iceGradient := func(v float64) openrgb.Color {
			v = math.Max(0, math.Min(1, v))
			if v < 0.4 {
				return Blend(glacierDeep, frostBlue, v/0.4)
			} else if v < 0.8 {
				return Blend(frostBlue, iceCyan, (v-0.4)/0.4)
			}
			return Blend(iceCyan, diamondWhite, (v-0.8)/0.2)
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()
		t := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				for _, zi := range RAMZones {
					v := (math.Sin(t*0.7+float64(zi)*0.3)+1.0)*0.35 + 0.2
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					col := iceGradient(v)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range append([]int{GPUZone, MoboOnboardZone}, MouseZones...) {
					v := (math.Sin(t*0.9+float64(zi)*0.2)+1.0)*0.35 + 0.25
					buf := make([]openrgb.Color, fleet.Zones[zi].LEDCount)
					col := iceGradient(v)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						pos := float64(i) / float64(n)
						v := (math.Sin(t*0.85-pos*2.5)+1.0)/2.0*0.75 + 0.25
						buf[i] = iceGradient(v)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				t += 0.04
			}
		}
	})

	// 11. tokyo_pastel
	Register("tokyo_pastel", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 255, G: 117, B: 143},
			{R: 199, G: 125, B: 255},
			{R: 128, G: 255, B: 219},
			{R: 255, G: 209, B: 102},
		}
		samplePastel := func(pos float64) openrgb.Color {
			p := math.Mod(pos, 1.0)
			if p < 0 {
				p += 1.0
			}
			p *= float64(len(palette))
			idx := int(p)
			frac := p - float64(idx)
			c1 := palette[idx%len(palette)]
			c2 := palette[(idx+1)%len(palette)]
			return Blend(c1, c2, frac)
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()
		offset := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				for _, zi := range SmoothZones {
					n := fleet.Zones[zi].LEDCount
					col := samplePastel(offset + float64(zi)*0.08)
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				moboCol := samplePastel(offset + 0.3)
				moboBuf := make([]openrgb.Color, fleet.Zones[MoboOnboardZone].LEDCount)
				for i := range moboBuf {
					moboBuf[i] = moboCol
				}
				arrays[MoboOnboardZone] = moboBuf

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						pos := offset + float64(zi)*0.12 + (float64(i)/float64(n))*0.4
						buf[i] = samplePastel(pos)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				offset = math.Mod(offset+0.012, 1.0)
			}
		}
	})

	// 12. candlelight
	Register("candlelight", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		hearthEmber := openrgb.Color{R: 160, G: 30, B: 0}
		candleAmber := openrgb.Color{R: 255, G: 120, B: 0}
		goldenFlame := openrgb.Color{R: 255, G: 190, B: 30}

		flameColor := func(v float64) openrgb.Color {
			v = math.Max(0, math.Min(1, v))
			if v < 0.5 {
				return Blend(hearthEmber, candleAmber, v/0.5)
			}
			return Blend(candleAmber, goldenFlame, (v-0.5)/0.5)
		}

		currentFlame := make(map[int]float64)
		for zi := range fleet.Zones {
			currentFlame[zi] = 0.5
		}

		ticker := time.NewTicker(45 * time.Millisecond)
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				for zi := range fleet.Zones {
					target := 0.2 + rand.Float64()*0.7
					currentFlame[zi] += (target - currentFlame[zi]) * 0.35
				}

				for _, zi := range append(SmoothZones, MoboOnboardZone) {
					n := fleet.Zones[zi].LEDCount
					col := flameColor(currentFlame[zi])
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						ledVal := math.Max(0.1, math.Min(1.0, currentFlame[zi]+(rand.Float64()-0.5)*0.3))
						buf[i] = flameColor(ledVal)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
			}
		}
	})

	// 13. rainbow_wave
	Register("rainbow_wave", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		ticker := time.NewTicker(35 * time.Millisecond)
		defer ticker.Stop()
		hueOffset := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				for _, zi := range RAMZones {
					n := fleet.Zones[zi].LEDCount
					col := HSVToColor(hueOffset+float64(zi)*0.08, 1.0, 1.0)
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range append([]int{GPUZone, MoboOnboardZone}, MouseZones...) {
					n := fleet.Zones[zi].LEDCount
					col := HSVToColor(hueOffset+0.4+float64(zi)*0.05, 1.0, 1.0)
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						pos := hueOffset + float64(zi)*0.1 + (float64(i)/float64(n))*0.4
						buf[i] = HSVToColor(pos, 1.0, 1.0)
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
				hueOffset = math.Mod(hueOffset+0.012, 1.0)
			}
		}
	})

	// 14. glitch
	Register("glitch", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		dark := openrgb.Color{R: 5, G: 5, B: 10}
		glitchColors := []openrgb.Color{
			{R: 0, G: 255, B: 255},
			{R: 255, G: 0, B: 128},
			{R: 255, G: 255, B: 255},
			{R: 57, G: 255, B: 20},
		}

		ticker := time.NewTicker(35 * time.Millisecond)
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = dark
					}
					arrays[zi] = buf
				}

				roll := rand.Float64()
				if roll < 0.15 {
					glitchCol := glitchColors[rand.Intn(len(glitchColors))]
					numZones := 2 + rand.Intn(4)
					for i := 0; i < numZones; i++ {
						zi := rand.Intn(len(fleet.Zones))
						n := fleet.Zones[zi].LEDCount
						for j := 0; j < n; j++ {
							arrays[zi][j] = glitchCol
						}
					}
				} else if roll < 0.40 {
					for zi := range fleet.Zones {
						n := fleet.Zones[zi].LEDCount
						for j := 0; j < n; j++ {
							if rand.Float64() < 0.12 {
								arrays[zi][j] = glitchColors[rand.Intn(len(glitchColors))]
							}
						}
					}
				}

				fleet.SetZoneLEDArrays(arrays)
			}
		}
	})

	// 15. hyper_strobe
	Register("hyper_strobe", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		c1 := openrgb.Color{R: 255, G: 0, B: 0}
		c2 := openrgb.Color{R: 0, G: 30, B: 255}
		black := openrgb.Color{}

		if len(args) > 0 {
			c1 = HexToColor(args[0], c1)
		}
		if len(args) > 1 {
			c2 = HexToColor(args[1], c2)
		}

		g1 := []int{0, 1, 4, 8, 9}
		g2 := []int{2, 3, 5, 6, 7, 10, 11, 12}

		setGroups := func(cg1, cg2 openrgb.Color) {
			arrays := make(map[int][]openrgb.Color)
			for _, zi := range g1 {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := range buf {
					buf[i] = cg1
				}
				arrays[zi] = buf
			}
			for _, zi := range g2 {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := range buf {
					buf[i] = cg2
				}
				arrays[zi] = buf
			}
			fleet.SetZoneLEDArrays(arrays)
		}

		strobeDt := 50 * time.Millisecond
		pauseDt := 100 * time.Millisecond

		for {
			select {
			case <-ctx.Done():
				return nil
			default:
				for i := 0; i < 3; i++ {
					setGroups(c1, black)
					time.Sleep(strobeDt)
					setGroups(black, black)
					time.Sleep(strobeDt)
				}
				time.Sleep(pauseDt)

				for i := 0; i < 3; i++ {
					setGroups(black, c2)
					time.Sleep(strobeDt)
					setGroups(black, black)
					time.Sleep(strobeDt)
				}
				time.Sleep(pauseDt)
			}
		}
	})

	// 16. pulse
	Register("pulse", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		purple := openrgb.Color{R: 121, G: 40, B: 202}
		teal := openrgb.Color{R: 0, G: 240, B: 255}

		ticker := time.NewTicker(35 * time.Millisecond)
		defer ticker.Stop()
		t := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				phase := (math.Sin(t*1.0) + 1.0) / 2.0
				col := Blend(purple, teal, phase)

				arrays := make(map[int][]openrgb.Color)
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = col
					}
					arrays[zi] = buf
				}
				fleet.SetZoneLEDArrays(arrays)
				t += 0.04
			}
		}
	})

	// 17. firefly_chase
	Register("firefly_chase", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		purple := openrgb.Color{R: 148, G: 0, B: 211}
		firefly := openrgb.Color{R: 0, G: 255, B: 220}

		type strip struct {
			pos       float64
			speed     float64
			fireflies map[int]int
		}
		strips := make(map[int]*strip)
		for _, zi := range ARGBZones {
			n := fleet.Zones[zi].LEDCount
			strips[zi] = &strip{
				pos:       rand.Float64() * float64(n),
				speed:     0.6 + rand.Float64()*0.4,
				fireflies: make(map[int]int),
			}
		}

		ticker := time.NewTicker(40 * time.Millisecond)
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				for _, zi := range ARGBZones {
					n := fleet.Zones[zi].LEDCount
					st := strips[zi]
					st.pos = math.Mod(st.pos+st.speed, float64(n))
					if len(st.fireflies) < 4 && rand.Float64() < 0.10 {
						st.fireflies[rand.Intn(n)] = 4
					}
					head := int(st.pos)
					buf := make([]openrgb.Color, n)
					for i := 0; i < n; i++ {
						dist := (head - i + n) % n
						if dist < 4 {
							fade := 1.0 - (float64(dist) / 4.0)
							buf[i] = Scale(purple, fade)
						}
					}
					for idx, life := range st.fireflies {
						if idx < n {
							buf[idx] = Scale(firefly, float64(life)/4.0)
						}
						st.fireflies[idx]--
						if st.fireflies[idx] <= 0 {
							delete(st.fireflies, idx)
						}
					}
					arrays[zi] = buf
				}

				fleet.SetZoneLEDArrays(arrays)
			}
		}
	})

	// 18. miku & miku_snake (All Miku Purple + 3-LED Miku Teal Snake traversing all 6 fans then mobo, GPU, RAM, mouse)
	mikuSnakeFunc := func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		purple := openrgb.Color{R: 170, G: 0, B: 255}
		teal := openrgb.Color{R: 0x39, G: 0xC5, B: 0xBB}

		step := 40 * time.Millisecond
		snakeLen := 3

		if len(args) > 0 {
			if s, err := strconv.ParseFloat(args[0], 64); err == nil && s > 0 {
				step = time.Duration(s * float64(time.Second))
			}
		}
		if len(args) > 1 {
			if l, err := strconv.Atoi(args[1]); err == nil && l > 0 {
				snakeLen = l
			}
		}

		type ledRef struct {
			zi  int
			idx int
		}

		// Sequence order: 6 fans (16 LEDs) -> mobo onboard (2) -> GPU (1) -> 4x RAM (20) -> mouse (11)
		fullCaseOrder := PhysicalZoneOrder

		seq := make([]ledRef, 0, 140)
		for _, zi := range fullCaseOrder {
			n := fleet.Zones[zi].LEDCount
			for i := 0; i < n; i++ {
				seq = append(seq, ledRef{zi: zi, idx: i})
			}
		}
		total := len(seq)
		if total == 0 {
			return nil
		}

		ticker := time.NewTicker(step)
		defer ticker.Stop()
		pos := 0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				// Fill all zones with solid Miku purple background
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					buf := make([]openrgb.Color, n)
					for i := range buf {
						buf[i] = purple
					}
					arrays[zi] = buf
				}

				// Draw 3-LED long Miku teal snake
				for t := 0; t < snakeLen; t++ {
					tIdx := (pos - t + total*1000) % total
					ref := seq[tIdx]
					if t == 0 {
						arrays[ref.zi][ref.idx] = teal
					} else {
						fade := 1.0 - (float64(t) / float64(snakeLen+1))
						arrays[ref.zi][ref.idx] = Blend(purple, teal, fade)
					}
				}

				fleet.SetZoneLEDArrays(arrays)
				pos++
			}
		}
	}
	Register("miku", mikuSnakeFunc)
	Register("miku_snake", mikuSnakeFunc)

	// 19. rainbow_chain & rainbow_chase (Continuous smooth spectrum flowing through the physical chain)
	rainbowChainFunc := func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		speed := 0.25     // revolutions per second
		spread := 1.0    // number of full 360-degree rainbow loops across the full chain
		direction := 1.0 // 1 = forward (Fans -> Mobo -> GPU -> RAM -> Mouse), -1 = reverse

		if len(args) > 0 {
			if s, err := strconv.ParseFloat(args[0], 64); err == nil && s != 0 {
				speed = s
			}
		}
		if len(args) > 1 {
			if sp, err := strconv.ParseFloat(args[1], 64); err == nil && sp > 0 {
				spread = sp
			}
		}
		if len(args) > 2 {
			if d, err := strconv.ParseFloat(args[2], 64); err == nil && (d == 1 || d == -1) {
				direction = d
			}
		}

		type ledRef struct {
			zi  int
			idx int
		}

		// Sequence order: Fans (16) -> Mobo Onboard (2) -> GPU (1) -> 4x RAM (20) -> Mouse (11)
		fullChainOrder := PhysicalZoneOrder

		chain := make([]ledRef, 0, 64)
		for _, zi := range fullChainOrder {
			n := fleet.Zones[zi].LEDCount
			for i := 0; i < n; i++ {
				chain = append(chain, ledRef{zi: zi, idx: i})
			}
		}
		total := len(chain)
		if total == 0 {
			return nil
		}

		fps := 40.0
		ticker := time.NewTicker(time.Duration(float64(time.Second) / fps))
		defer ticker.Stop()

		hueOffset := 0.0
		stepDelta := (speed / fps) * direction

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)

				// Initialize buffers for all zones in the fleet
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					arrays[zi] = make([]openrgb.Color, n)
				}

				// Map the continuous rainbow spectrum along the physical chain
				for i, ref := range chain {
					pos := math.Mod(hueOffset+float64(i)/float64(total)*spread, 1.0)
					arrays[ref.zi][ref.idx] = HSVToColor(pos, 1.0, 1.0)
				}

				// Propagate matching flowing spectrum across any auxiliary ARGB headers
				for _, zi := range ARGBZones {
					if zi == 8 {
						continue // already part of main chain
					}
					n := fleet.Zones[zi].LEDCount
					buf := arrays[zi]
					for i := 0; i < n; i++ {
						pos := math.Mod(hueOffset+float64(zi)*0.1+float64(i)/float64(n)*spread, 1.0)
						buf[i] = HSVToColor(pos, 1.0, 1.0)
					}
				}

				fleet.SetZoneLEDArrays(arrays)
				hueOffset = math.Mod(hueOffset+stepDelta+1.0, 1.0)
			}
		}
	}
	Register("rainbow_chain", rainbowChainFunc)
	Register("rainbow_chase", rainbowChainFunc)

	// 20. rainbow_coarse & rainbow_stepped (High-contrast, high-spread rainbow chase with wide color jumps between adjacent LEDs)
	rainbowCoarseFunc := func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		speed := 0.35     // speed in cycles/sec
		spread := 4.5    // high frequency: 4.5 rainbow cycles across the 60-LED chain (~27° hue jump per LED)
		steps := 0       // 0 = continuous high-spread gradient, >0 = quantized into N discrete color steps
		direction := 1.0 // 1 = forward, -1 = reverse

		if len(args) > 0 {
			if s, err := strconv.ParseFloat(args[0], 64); err == nil && s != 0 {
				speed = s
			}
		}
		if len(args) > 1 {
			if sp, err := strconv.ParseFloat(args[1], 64); err == nil && sp > 0 {
				spread = sp
			}
		}
		if len(args) > 2 {
			if st, err := strconv.Atoi(args[2]); err == nil && st >= 0 {
				steps = st
			}
		}
		if len(args) > 3 {
			if d, err := strconv.ParseFloat(args[3], 64); err == nil && (d == 1 || d == -1) {
				direction = d
			}
		}

		type ledRef struct {
			zi  int
			idx int
		}

		fullChainOrder := PhysicalZoneOrder
		chain := make([]ledRef, 0, 64)
		for _, zi := range fullChainOrder {
			n := fleet.Zones[zi].LEDCount
			for i := 0; i < n; i++ {
				chain = append(chain, ledRef{zi: zi, idx: i})
			}
		}
		total := len(chain)
		if total == 0 {
			return nil
		}

		fps := 40.0
		ticker := time.NewTicker(time.Duration(float64(time.Second) / fps))
		defer ticker.Stop()

		hueOffset := 0.0
		stepDelta := (speed / fps) * direction

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					arrays[zi] = make([]openrgb.Color, n)
				}

				for i, ref := range chain {
					pos := math.Mod(hueOffset+float64(i)/float64(total)*spread, 1.0)
					if pos < 0 {
						pos += 1.0
					}
					if steps > 0 {
						pos = math.Floor(pos*float64(steps)) / float64(steps)
					}
					arrays[ref.zi][ref.idx] = HSVToColor(pos, 1.0, 1.0)
				}

				for _, zi := range ARGBZones {
					if zi == 8 {
						continue
					}
					n := fleet.Zones[zi].LEDCount
					buf := arrays[zi]
					for i := 0; i < n; i++ {
						pos := math.Mod(hueOffset+float64(zi)*0.2+float64(i)/float64(n)*spread, 1.0)
						if pos < 0 {
							pos += 1.0
						}
						if steps > 0 {
							pos = math.Floor(pos*float64(steps)) / float64(steps)
						}
						buf[i] = HSVToColor(pos, 1.0, 1.0)
					}
				}

				fleet.SetZoneLEDArrays(arrays)
				hueOffset = math.Mod(hueOffset+stepDelta+1000.0, 1.0)
			}
		}
	}
	Register("rainbow_coarse", rainbowCoarseFunc)
	Register("rainbow_stepped", rainbowCoarseFunc)

	// 21. random_chase & rainbow_random (High-entropy randomized color chase following the exact coarse wave cadence)
	randomChaseFunc := func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		speed := 0.35     // speed in cycles/sec (matches rainbow_coarse)
		spread := 4.5    // wave frequency across chain (matches rainbow_coarse)
		direction := 1.0 // 1 = forward, -1 = reverse

		if len(args) > 0 {
			if s, err := strconv.ParseFloat(args[0], 64); err == nil && s != 0 {
				speed = s
			}
		}
		if len(args) > 1 {
			if sp, err := strconv.ParseFloat(args[1], 64); err == nil && sp > 0 {
				spread = sp
			}
		}
		if len(args) > 2 {
			if d, err := strconv.ParseFloat(args[2], 64); err == nil && (d == 1 || d == -1) {
				direction = d
			}
		}

		type ledRef struct {
			zi  int
			idx int
		}

		fullChainOrder := PhysicalZoneOrder
		chain := make([]ledRef, 0, 64)
		for _, zi := range fullChainOrder {
			n := fleet.Zones[zi].LEDCount
			for i := 0; i < n; i++ {
				chain = append(chain, ledRef{zi: zi, idx: i})
			}
		}
		total := len(chain)
		if total == 0 {
			return nil
		}

		// Hash function generating a deterministic, highly-vibrant random color for any (LED, cycle)
		prngColor := func(ledIdx, cycle int) openrgb.Color {
			h := uint32(ledIdx*73856093 ^ cycle*19349663 ^ 0x85ebca6b)
			h ^= h >> 16
			h *= 0x45d9f3b
			h ^= h >> 16
			h *= 0x45d9f3b
			h ^= h >> 16
			hue := float64(h%10000) / 10000.0
			return HSVToColor(hue, 1.0, 1.0)
		}

		fps := 40.0
		ticker := time.NewTicker(time.Duration(float64(time.Second) / fps))
		defer ticker.Stop()

		phase := 0.0
		stepDelta := (speed / fps) * direction

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					arrays[zi] = make([]openrgb.Color, n)
				}

				// Calculate per-LED randomized color in flowing wave cadence
				for i, ref := range chain {
					waveCoord := phase + float64(i)/float64(total)*spread
					cycle := int(math.Floor(waveCoord))
					frac := waveCoord - float64(cycle)
					// Smoothstep S-curve for ultra-smooth buttery morph between random colors
					smoothFrac := frac * frac * (3.0 - 2.0*frac)

					c1 := prngColor(i, cycle)
					c2 := prngColor(i, cycle+1)
					arrays[ref.zi][ref.idx] = Blend(c1, c2, smoothFrac)
				}

				// Aux ARGB headers
				for _, zi := range ARGBZones {
					if zi == 8 {
						continue
					}
					n := fleet.Zones[zi].LEDCount
					buf := arrays[zi]
					for i := 0; i < n; i++ {
						ledGlobalIdx := 100 + zi*32 + i
						waveCoord := phase + float64(zi)*0.2 + float64(i)/float64(n)*spread
						cycle := int(math.Floor(waveCoord))
						frac := waveCoord - float64(cycle)
						smoothFrac := frac * frac * (3.0 - 2.0*frac)

						c1 := prngColor(ledGlobalIdx, cycle)
						c2 := prngColor(ledGlobalIdx, cycle+1)
						buf[i] = Blend(c1, c2, smoothFrac)
					}
				}

				fleet.SetZoneLEDArrays(arrays)
				phase += stepDelta
			}
		}
	}
	Register("random_chase", randomChaseFunc)
	Register("rainbow_random", randomChaseFunc)
	Register("random_chain", randomChaseFunc)

	// 22. miku_vocaloid (Official Hatsune Miku theme: Signature Teal, 01 Magenta, Cyber Aqua & Pearl Ribbon Waves)
	mikuVocaloidFunc := func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		mikuTeal := openrgb.Color{R: 0x39, G: 0xC5, B: 0xBB}    // #39C5BB Iconic Twin-tail Teal
		mikuAqua := openrgb.Color{R: 0x00, G: 0xF5, B: 0xD4}    // #00F5D4 Luminous Cyber Aqua
		mikuMagenta := openrgb.Color{R: 0xE0, G: 0x1D, B: 0x5A} // #E01D5A Official "01" Tattoo / Ribbon Pink
		mikuPearl := openrgb.Color{R: 0xF0, G: 0xFF, B: 0xFC}   // #F0FFFC Hologram Pearl Shimmer

		speed := 0.12 // Tranquil, slow-motion flow (~10-14s per full rig cycle)
		if len(args) > 0 {
			if s, err := strconv.ParseFloat(args[0], 64); err == nil && s > 0 {
				speed = s
			}
		}

		type ledRef struct {
			zi  int
			idx int
		}

		// Sequence order: Fans (16) -> Mobo (2) -> GPU (1) -> 4x RAM (20) -> Mouse (11)
		fullChainOrder := PhysicalZoneOrder
		chain := make([]ledRef, 0, 64)
		for _, zi := range fullChainOrder {
			n := fleet.Zones[zi].LEDCount
			for i := 0; i < n; i++ {
				chain = append(chain, ledRef{zi: zi, idx: i})
			}
		}
		total := len(chain)
		if total == 0 {
			return nil
		}

		fps := 40.0
		ticker := time.NewTicker(time.Duration(float64(time.Second) / fps))
		defer ticker.Stop()

		t := 0.0

		for {
			select {
			case <-ctx.Done():
				return nil
			case <-ticker.C:
				arrays := make(map[int][]openrgb.Color)
				for zi := range fleet.Zones {
					n := fleet.Zones[zi].LEDCount
					arrays[zi] = make([]openrgb.Color, n)
				}

				// The continuous traveling 01 Ribbon crest coordinate [0.0, 1.0)
				ribbonCenter := math.Mod(t*speed, 1.0)
				if ribbonCenter < 0 {
					ribbonCenter += 1.0
				}
				ribbonWidth := 0.24 // Broad, feathered, elegant ribbon width

				// 1. Map physical chain with unified, bespoke twin-tail flow + 01 ribbon crest
				for i, ref := range chain {
					x := float64(i) / float64(total)

					// Undulating organic twin-tail teal/aqua harmonic foundation
					w1 := math.Sin(t*0.6 + x*2.0*math.Pi)
					w2 := math.Cos(t*0.35 - x*4.0*math.Pi)
					tealMix := (w1 + w2 + 2.0) / 4.0
					color := Blend(mikuTeal, mikuAqua, tealMix)

					// Spatial 01 Ribbon wave sweeping across the rig
					dist := math.Abs(x - ribbonCenter)
					if dist > 0.5 {
						dist = 1.0 - dist
					}
					if dist < ribbonWidth {
						frac := 1.0 - (dist / ribbonWidth)
						smoothFrac := frac * frac * (3.0 - 2.0*frac) // Smoothstep S-curve
						color = Blend(color, mikuMagenta, smoothFrac*0.88)

						// Leading pearl highlight on the ribbon peak
						if dist < 0.06 {
							pFrac := (1.0 - dist/0.06) * 0.45
							color = Blend(color, mikuPearl, pFrac)
						}
					}

					arrays[ref.zi][ref.idx] = color
				}

				// 2. Aux ARGB Headers (10..15) - Harmonious ambient extension
				for _, zi := range ARGBZones {
					if zi == 8 {
						continue
					}
					n := fleet.Zones[zi].LEDCount
					buf := arrays[zi]
					for i := 0; i < n; i++ {
						x := float64(i) / float64(n)
						w := (math.Sin(t*0.4+float64(zi)*0.3+x*math.Pi) + 1.0) / 2.0
						buf[i] = Blend(mikuTeal, mikuAqua, w)
					}
				}

				fleet.SetZoneLEDArrays(arrays)
				t += 0.025
			}
		}
	}
	Register("miku_vocaloid", mikuVocaloidFunc)
	Register("miku_diva", mikuVocaloidFunc)
	Register("miku_concert", mikuVocaloidFunc)
	Register("hatsune_miku", mikuVocaloidFunc)

	// 23. audio_push
	Register("audio_push", func(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, _ []string) error {
		for {
			select {
			case <-ctx.Done():
				return nil
			case c := <-directCh:
				arrays := make(map[int][]openrgb.Color, len(fleet.Zones))
				for zi, z := range fleet.Zones {
					if z.LEDCount <= 0 {
						continue
					}
					buf := make([]openrgb.Color, z.LEDCount)
					for i := range buf {
						buf[i] = c
					}
					arrays[zi] = buf
				}
				fleet.SetZoneLEDArrays(arrays)
			}
		}
	})

	// 24. solid
	Register("solid", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, args []string) error {
		colStr := "00F0FF"
		if len(args) > 0 && args[0] != "" {
			colStr = args[0]
		}
		c := HexToColor(colStr, openrgb.Color{R: 0, G: 240, B: 255})
		// Smoothly crossfade all zones to `c` and then stop sending (zero Aura ARGB blinking once settled).
		fleet.TransitionAll(ctx, c, 650*time.Millisecond)
		<-ctx.Done()
		return nil
	})

	// 25. off
	Register("off", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		fleet.TransitionAll(ctx, openrgb.Color{R: 0, G: 0, B: 0}, 480*time.Millisecond)
		<-ctx.Done()
		return nil
	})
}
