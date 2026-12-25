package redragon

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"sort"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/openrgb"
)

// ExhaustMode defines how the two rear exhaust LED strips (048d:8911) behave
// independently of the keyboard lighting mode.
const (
	ExhaustModeTempMean        = "temp_mean"           // Default: Mean of CPU & GPU temperatures
	ExhaustModeTempCPU         = "temp_cpu"            // CPU package/core mean temperature
	ExhaustModeTempGPU         = "temp_gpu"            // NVIDIA dGPU temperature
	ExhaustModeTempMax         = "temp_max"            // Hottest of CPU or GPU
	ExhaustModeAfterburner     = "exhaust_afterburner" // Thermal color + CPU load dynamic intensity/pulse
	ExhaustModeScanner         = "exhaust_scanner"     // Left-Right addressable scanner across both vents
	ExhaustModeWave            = "exhaust_wave"        // Addressable rainbow wave across both exhaust strips
	ExhaustModeBreathe         = "exhaust_breathe"     // Smooth breathing pulse (thermal or static color)
	ExhaustModeCycle           = "exhaust_cycle"       // Hardware spectrum color cycle
	ExhaustModeStatic          = "static"              // Granular user-selected static color & brightness
	ExhaustModeSyncKeyboard    = "sync_keyboard"       // Mirror top edge of keyboard matrix
	ExhaustModeOff             = "off"                 // Rear exhaust strips turned off
)

// ExhaustConfig holds the persistent user configuration for the Rear Exhaust Port LED strips.
type ExhaustConfig struct {
	Mode            string `json:"mode"`             // Default: "temp_mean"
	ColorName       string `json:"color_name"`       // "thermal", "red", "orange", "yellow", "green", "cyan", "blue", "purple", "pink", "white"
	Brightness      int    `json:"brightness"`       // 1 (Off), 2 (25%), 3 (50%), 4 (75%), 5 (100%)
	Speed           int    `json:"speed"`            // 1 (Slow) .. 4 (Turbo)
	RespectBlackout bool   `json:"respect_blackout"` // Turn off exhaust strips when full system blackout ("off") is active
}

// ExhaustStatus represents the live telemetry and hardware state of the Rear Exhaust Port LED strips.
type ExhaustStatus struct {
	Config          ExhaustConfig `json:"config"`
	CPUTempC        float64       `json:"cpu_temp_c"`
	GPUTempC        float64       `json:"gpu_temp_c"`
	MeanTempC       float64       `json:"mean_temp_c"`
	MaxTempC        float64       `json:"max_temp_c"`
	SelectedTempC   float64       `json:"selected_temp_c"`
	CPULoadPct      float64       `json:"cpu_load_pct"`
	ActiveColorID   byte          `json:"active_color_id"`
	ActiveColorName string        `json:"active_color_name"`
	ActiveColorHex  string        `json:"active_color_hex"`
	ActiveColorRGB  openrgb.Color `json:"active_color_rgb"`
	ActiveBright    byte          `json:"active_brightness"`
	ActiveBrightPct int           `json:"active_brightness_pct"`
	ActiveEffect    byte          `json:"active_effect"`
	UpdatedAt       time.Time     `json:"updated_at"`
}

func exhaustLiveStateFilePath() string {
	return filepath.Join(os.TempDir(), "arcobocconotto-exhaust-state.json")
}

type exhaustTracker struct {
	mu              sync.Mutex
	started         bool
	isBridgeOwner   bool
	cfg             ExhaustConfig
	lastConfigCheck time.Time
	lastConfigMod   time.Time

	cpuRing          [5]float64
	gpuRing          [5]float64
	ringCount        int
	ringIdx          int
	medianCPUTempC   float64
	medianGPUTempC   float64
	rawLoadPct       float64
	cpuTempC         float64
	gpuTempC         float64
	meanTempC        float64
	maxTempC         float64
	smoothedTempC    float64
	cpuLoadPct       float64
	thermalStage     int
	thermalStageInit bool
	lastStageChange  time.Time
	lastStageDir     int
	activeColorID    byte
	activeBright     byte
}

var globalExhaustTracker = &exhaustTracker{
	cfg:           DefaultExhaustConfig(),
	cpuTempC:      0.0,
	gpuTempC:      0.0,
	meanTempC:     47.5,
	maxTempC:      50.0,
	smoothedTempC: 0.0,
	thermalStage:  1, // Cool Green
	activeColorID: 4, // Green
	activeBright:  4, // 75%
}

func DefaultExhaustConfig() ExhaustConfig {
	return ExhaustConfig{
		Mode:            ExhaustModeTempCPU,
		ColorName:       "thermal",
		Brightness:      4, // 75% default ceiling (thermal modes auto-scale 50%..100%)
		Speed:           2,
		RespectBlackout: true,
	}
}

func exhaustConfigPath() string {
	if home, err := os.UserHomeDir(); err == nil {
		dir := filepath.Join(home, ".config", "arcobocconotto")
		_ = os.MkdirAll(dir, 0755)
		return filepath.Join(dir, "exhaust.json")
	}
	return filepath.Join(os.TempDir(), "arcobocconotto-exhaust-config.json")
}

type namedExhaustColor struct {
	Name string
	Hex  string
	RGB  openrgb.Color
}

var exhaustNamedColors = map[string]namedExhaustColor{
	"red":     {Name: "Red", Hex: "#FF0000", RGB: openrgb.Color{R: 255, G: 0, B: 0}},
	"orange":  {Name: "Orange", Hex: "#FF6E00", RGB: openrgb.Color{R: 255, G: 110, B: 0}},
	"amber":   {Name: "Amber", Hex: "#FFA000", RGB: openrgb.Color{R: 255, G: 160, B: 0}},
	"yellow":  {Name: "Yellow", Hex: "#FFF000", RGB: openrgb.Color{R: 255, G: 240, B: 0}},
	"lime":    {Name: "Lime", Hex: "#8CFF00", RGB: openrgb.Color{R: 140, G: 255, B: 0}},
	"green":   {Name: "Green", Hex: "#00FF00", RGB: openrgb.Color{R: 0, G: 255, B: 0}},
	"cyan":    {Name: "Cyan", Hex: "#00F0FF", RGB: openrgb.Color{R: 0, G: 240, B: 255}},
	"sky":     {Name: "Cyan", Hex: "#00F0FF", RGB: openrgb.Color{R: 0, G: 240, B: 255}},
	"blue":    {Name: "Blue", Hex: "#0028FF", RGB: openrgb.Color{R: 0, G: 40, B: 255}},
	"purple":  {Name: "Purple", Hex: "#9B00FF", RGB: openrgb.Color{R: 155, G: 0, B: 255}},
	"violet":  {Name: "Purple", Hex: "#9B00FF", RGB: openrgb.Color{R: 155, G: 0, B: 255}},
	"pink":    {Name: "Pink", Hex: "#FF289D", RGB: openrgb.Color{R: 255, G: 40, B: 157}},
	"magenta": {Name: "Pink", Hex: "#FF289D", RGB: openrgb.Color{R: 255, G: 40, B: 157}},
	"white":   {Name: "White", Hex: "#FFFFFF", RGB: openrgb.Color{R: 255, G: 255, B: 255}},
}

// True Clevo LightBar_X58 (048d:8911 v0.0.2.6) hardware color IDs (1..7)
var clevoIDToName = map[byte]struct {
	Name string
	Hex  string
}{
	1: {"Red", "#FF0000"},
	2: {"Yellow", "#FFFF00"},
	3: {"Lime", "#80FF00"},
	4: {"Green", "#00FF00"},
	5: {"Cyan", "#00FFFF"},
	6: {"Blue", "#0000FF"},
	7: {"Purple", "#8000FF"},
}

func isValidHexColor(s string) (openrgb.Color, string, bool) {
	trimmed := strings.TrimPrefix(strings.TrimSpace(s), "#")
	if len(trimmed) != 6 {
		return openrgb.Color{}, "", false
	}
	for i := 0; i < 6; i++ {
		ch := trimmed[i]
		if !((ch >= '0' && ch <= '9') || (ch >= 'a' && ch <= 'f') || (ch >= 'A' && ch <= 'F')) {
			return openrgb.Color{}, "", false
		}
	}
	col := parseHexColorString(trimmed, openrgb.Color{R: 0, G: 240, B: 255})
	hexUpper := "#" + strings.ToUpper(trimmed)
	return col, hexUpper, true
}

func normalizeExhaustConfig(cfg *ExhaustConfig) {
	switch cfg.Mode {
	case ExhaustModeTempMean, ExhaustModeTempCPU, ExhaustModeTempGPU, ExhaustModeTempMax,
		ExhaustModeAfterburner, ExhaustModeScanner, ExhaustModeWave, ExhaustModeBreathe,
		ExhaustModeCycle, ExhaustModeStatic, ExhaustModeSyncKeyboard, ExhaustModeOff:
	case "afterburner":
		cfg.Mode = ExhaustModeAfterburner
	case "scanner":
		cfg.Mode = ExhaustModeScanner
	case "wave":
		cfg.Mode = ExhaustModeWave
	case "breathe":
		cfg.Mode = ExhaustModeBreathe
	case "cycle":
		cfg.Mode = ExhaustModeCycle
	default:
		cfg.Mode = ExhaustModeTempMean
	}

	cName := strings.ToLower(strings.TrimSpace(cfg.ColorName))
	if cName == "" {
		if strings.HasPrefix(cfg.Mode, "temp_") || cfg.Mode == ExhaustModeAfterburner {
			cName = "thermal"
		} else {
			cName = "cyan"
		}
	}
	if cName != "thermal" {
		if _, ok := exhaustNamedColors[cName]; !ok {
			if _, hexNorm, hexOK := isValidHexColor(cName); hexOK {
				cName = strings.ToLower(hexNorm)
			} else {
				cName = "cyan"
			}
		}
	}
	cfg.ColorName = cName

	if cfg.Brightness > 5 {
		// Convert percentage (25, 50, 75, 100) to 2..5
		switch {
		case cfg.Brightness <= 30:
			cfg.Brightness = 2
		case cfg.Brightness <= 60:
			cfg.Brightness = 3
		case cfg.Brightness <= 85:
			cfg.Brightness = 4
		default:
			cfg.Brightness = 5
		}
	}
	if cfg.Brightness < 1 || cfg.Brightness > 5 {
		cfg.Brightness = 4
	}
	if cfg.Speed < 1 {
		cfg.Speed = 1
	} else if cfg.Speed > 4 {
		cfg.Speed = 4
	}
}

func medianSample5(ring *[5]float64, count int) float64 {
	if count <= 0 {
		return 0
	}
	var buf [5]float64
	for i := 0; i < count; i++ {
		buf[i] = ring[i]
	}
	s := buf[:count]
	sort.Float64s(s)
	mid := count / 2
	if count%2 == 1 {
		return s[mid]
	}
	return (s[mid-1] + s[mid]) * 0.5
}

func (et *exhaustTracker) pushSensorSampleLocked(cpuT, gpuT float64) {
	if cpuT <= 1.0 && gpuT <= 1.0 {
		return
	}
	et.cpuRing[et.ringIdx] = cpuT
	et.gpuRing[et.ringIdx] = gpuT
	et.ringIdx = (et.ringIdx + 1) % len(et.cpuRing)
	if et.ringCount < len(et.cpuRing) {
		et.ringCount++
	}
	et.medianCPUTempC = medianSample5(&et.cpuRing, et.ringCount)
	et.medianGPUTempC = medianSample5(&et.gpuRing, et.ringCount)
}

func (et *exhaustTracker) ensureStarted() {
	et.mu.Lock()
	if et.started {
		et.mu.Unlock()
		return
	}
	et.started = true
	et.loadConfigFromDiskLocked(true)
	cpuT := readCPUTempC()
	gpuT := readGPUTempC(cpuT)
	// Dampen any momentary process-launch CPU turbo spike when seeding heatsink thermal mass
	seedCPU := cpuT
	if gpuT > 25.0 && cpuT > gpuT+14.0 {
		seedCPU = gpuT + (cpuT-gpuT)*0.65
	}
	for i := 0; i < len(et.cpuRing); i++ {
		et.pushSensorSampleLocked(seedCPU, gpuT)
	}
	et.rawLoadPct = 10.0
	et.cpuTempC = seedCPU
	et.gpuTempC = gpuT
	et.meanTempC = (seedCPU + gpuT) * 0.5
	et.maxTempC = math.Max(seedCPU, gpuT)
	et.smoothedTempC = et.meanTempC
	et.mu.Unlock()

	// Decoupled hardware EC polling (1.5s) + 10 Hz (100ms) heatsink thermal mass soak filter
	go et.sensorLoop()
	go et.smoothLoop()
}

func (et *exhaustTracker) loadConfigFromDiskLocked(force bool) {
	now := time.Now()
	if !force && now.Sub(et.lastConfigCheck) < 150*time.Millisecond {
		return
	}
	et.lastConfigCheck = now

	p := exhaustConfigPath()
	info, err := os.Stat(p)
	if err != nil {
		// Save default config on first run
		def := DefaultExhaustConfig()
		et.cfg = def
		if data, err := json.MarshalIndent(def, "", "  "); err == nil {
			_ = os.WriteFile(p, data, 0644)
		}
		return
	}
	if !force && !et.lastConfigMod.IsZero() && !info.ModTime().After(et.lastConfigMod) {
		return
	}
	data, err := os.ReadFile(p)
	if err != nil {
		return
	}
	var parsed ExhaustConfig
	if err := json.Unmarshal(data, &parsed); err != nil {
		return
	}
	normalizeExhaustConfig(&parsed)
	et.cfg = parsed
	et.lastConfigMod = info.ModTime()
}

// SetExhaustConfig updates and persists the Rear Exhaust Port configuration.
func SetExhaustConfig(update ExhaustConfig) ExhaustStatus {
	globalExhaustTracker.ensureStarted()

	normalizeExhaustConfig(&update)
	p := exhaustConfigPath()
	if data, err := json.MarshalIndent(update, "", "  "); err == nil {
		_ = os.WriteFile(p, data, 0644)
	}

	globalExhaustTracker.mu.Lock()
	if update.Mode != globalExhaustTracker.cfg.Mode || update.ColorName != globalExhaustTracker.cfg.ColorName {
		globalExhaustTracker.thermalStageInit = false
		globalExhaustTracker.activeColorID = 0
		globalExhaustTracker.activeBright = 0
	}
	globalExhaustTracker.cfg = update
	globalExhaustTracker.lastConfigMod = time.Now()
	globalExhaustTracker.lastConfigCheck = time.Now()
	st := globalExhaustTracker.computeStatusLocked()
	globalExhaustTracker.mu.Unlock()

	writeExhaustLiveState(st)
	return st
}

// UpdateExhaustPartial allows updating individual fields (mode, color, brightness, speed) without resetting others.
func UpdateExhaustPartial(mode *string, colorName *string, brightness *int, speed *int, respectBlackout *bool) ExhaustStatus {
	globalExhaustTracker.ensureStarted()

	globalExhaustTracker.mu.Lock()
	globalExhaustTracker.loadConfigFromDiskLocked(true)
	cur := globalExhaustTracker.cfg
	globalExhaustTracker.mu.Unlock()

	if mode != nil && *mode != "" {
		cur.Mode = *mode
		if strings.HasPrefix(cur.Mode, "temp_") || cur.Mode == ExhaustModeAfterburner {
			cur.ColorName = "thermal"
		} else if cur.Mode == ExhaustModeStatic && cur.ColorName == "thermal" {
			cur.ColorName = "cyan"
		}
	}
	if colorName != nil && *colorName != "" {
		cur.ColorName = *colorName
	}
	if brightness != nil && *brightness > 0 {
		cur.Brightness = *brightness
	}
	if speed != nil && *speed > 0 {
		cur.Speed = *speed
	}
	if respectBlackout != nil {
		cur.RespectBlackout = *respectBlackout
	}

	return SetExhaustConfig(cur)
}

func hasFreshBridgeExhaustState() bool {
	info, err := os.Stat(exhaustLiveStateFilePath())
	return err == nil && time.Since(info.ModTime()) < 3*time.Second
}

// sensorLoop queries raw EC/hardware thermal sensors every 1.5s in the hardware bridge owner
// and feeds a 5-sample (~7.5s) median spike rejection ring so transient 1–3s CPU turbo boosts
// never disturb the heatsink soak model.
func (et *exhaustTracker) sensorLoop() {
	for {
		time.Sleep(1500 * time.Millisecond)

		et.mu.Lock()
		owner := et.isBridgeOwner
		et.mu.Unlock()
		if !owner && hasFreshBridgeExhaustState() {
			continue
		}

		cpuT := readCPUTempC()
		gpuT := readGPUTempC(cpuT)
		loadPct := readCPULoadPct()

		et.mu.Lock()
		et.pushSensorSampleLocked(cpuT, gpuT)
		et.rawLoadPct = loadPct
		if et.cpuTempC <= 1.0 && et.medianCPUTempC > 1.0 {
			et.cpuTempC = et.medianCPUTempC
		}
		if et.gpuTempC <= 1.0 && et.medianGPUTempC > 1.0 {
			et.gpuTempC = et.medianGPUTempC
		}
		et.mu.Unlock()
	}
}

// smoothLoop updates the physical heatsink/exhaust thermal inertia model in-memory at 10 Hz (100ms)
// with asymmetric long-horizon time constants (tau_up = 16s warming, tau_down = 22s cooling).
// Brief silicon die spikes are completely absorbed, while sustained workloads glide smoothly.
func (et *exhaustTracker) smoothLoop() {
	const (
		alphaUp   = 0.10 / 16.0 // tau_up = 16s warming inertia
		alphaDown = 0.10 / 22.0 // tau_down = 22s cooling inertia
	)
	tick := 0
	for {
		time.Sleep(100 * time.Millisecond)

		et.mu.Lock()
		owner := et.isBridgeOwner
		if !owner && hasFreshBridgeExhaustState() {
			et.mu.Unlock()
			time.Sleep(300 * time.Millisecond)
			continue
		}
		prevMode := et.cfg.Mode
		prevColor := et.cfg.ColorName
		et.loadConfigFromDiskLocked(false)
		if et.cfg.Mode != prevMode || et.cfg.ColorName != prevColor {
			et.thermalStageInit = false
			et.activeColorID = 0
			et.activeBright = 0
		}

		if et.medianCPUTempC > 1.0 {
			diff := et.medianCPUTempC - et.cpuTempC
			if diff >= 0 {
				et.cpuTempC += diff * alphaUp
			} else {
				et.cpuTempC += diff * alphaDown
			}
		}
		if et.medianGPUTempC > 1.0 {
			diff := et.medianGPUTempC - et.gpuTempC
			if diff >= 0 {
				et.gpuTempC += diff * alphaUp
			} else {
				et.gpuTempC += diff * alphaDown
			}
		}
		et.meanTempC = (et.cpuTempC + et.gpuTempC) * 0.5
		et.maxTempC = math.Max(et.cpuTempC, et.gpuTempC)
		et.cpuLoadPct += (et.rawLoadPct - et.cpuLoadPct) * 0.08

		var publish *ExhaustStatus
		tick++
		if owner && tick%3 == 0 {
			st := et.computeStatusLocked()
			publish = &st
		}
		et.mu.Unlock()

		if publish != nil {
			writeExhaustLiveState(*publish)
		}
	}
}

// Hardware thermal palette stages on Clevo LightBar_X58 (048d:8911), ordered coolest -> hottest
// along adjacent native firmware Color IDs so transitions always step cleanly through neighbors:
//   Stage 0: ID 5 Cyan   (< 47°C)
//   Stage 1: ID 4 Green  (47°C .. 58°C)
//   Stage 2: ID 3 Lime   (58°C .. 69°C)
//   Stage 3: ID 2 Yellow (69°C .. 80°C)
//   Stage 4: ID 1 Red    (>= 80°C sustained heatsink soak)
type lightBarThermalStage struct {
	hwID byte
	name string
	hex  string
	col  openrgb.Color
}

var clevoThermalStages = [5]lightBarThermalStage{
	{5, "Cool Cyan", "#00FFFF", openrgb.Color{R: 0, G: 255, B: 255}},
	{4, "Cool Green", "#00FF00", openrgb.Color{R: 0, G: 255, B: 0}},
	{3, "Lime Green", "#80FF00", openrgb.Color{R: 128, G: 255, B: 0}},
	{2, "Warm Yellow", "#FFFF00", openrgb.Color{R: 255, G: 255, B: 0}},
	{1, "Hot Red", "#FF0000", openrgb.Color{R: 255, G: 0, B: 0}},
}

// Boundary centers (°C) between adjacent stages [0↔1, 1↔2, 2↔3, 3↔4] with ±2.5°C (5.0°C total) deadband
var clevoThermalCenters = [4]float64{47.0, 58.0, 69.0, 80.0}

const (
	thermalHysteresisHalfBand = 2.5               // ±2.5°C = 5.0°C deadband per boundary
	thermalMinDwellSameDir    = 6 * time.Second   // Minimum 6s hold before advancing another stage
	thermalMinDwellReverseDir = 12 * time.Second  // Minimum 12s hold before reversing thermal direction
)

func initialThermalStageForTemp(tempC float64) int {
	for i := len(clevoThermalCenters) - 1; i >= 0; i-- {
		if tempC >= clevoThermalCenters[i] {
			return i + 1
		}
	}
	return 0
}

// advanceThermalStageLocked steps at most ±1 neighbor color stage when soaked temperature crosses
// the ±2.5°C hysteresis deadband AND satisfies the 6s/12s dwell lock.
func (et *exhaustTracker) advanceThermalStageLocked(tempC float64) lightBarThermalStage {
	now := time.Now()
	if !et.thermalStageInit {
		et.thermalStage = initialThermalStageForTemp(tempC)
		et.thermalStageInit = true
		et.lastStageChange = now
		et.lastStageDir = 0
		return clevoThermalStages[et.thermalStage]
	}

	s := et.thermalStage
	if s < 0 {
		s = 0
	} else if s >= len(clevoThermalStages) {
		s = len(clevoThermalStages) - 1
	}

	wantDir := 0
	if s < len(clevoThermalStages)-1 && tempC >= clevoThermalCenters[s]+thermalHysteresisHalfBand {
		wantDir = 1
	} else if s > 0 && tempC <= clevoThermalCenters[s-1]-thermalHysteresisHalfBand {
		wantDir = -1
	}

	if wantDir != 0 {
		minDwell := thermalMinDwellSameDir
		if et.lastStageDir != 0 && wantDir != et.lastStageDir {
			minDwell = thermalMinDwellReverseDir
		}
		if now.Sub(et.lastStageChange) >= minDwell {
			s += wantDir
			et.thermalStage = s
			et.lastStageChange = now
			et.lastStageDir = wantDir
		}
	}

	return clevoThermalStages[s]
}

var thermalColorStops = []struct {
	temp float64
	col  openrgb.Color
	name string
}{
	{38.0, openrgb.Color{R: 0, G: 255, B: 210}, "Cool Cyan"},
	{48.0, openrgb.Color{R: 0, G: 255, B: 0}, "Cool Green"},
	{59.0, openrgb.Color{R: 128, G: 255, B: 0}, "Lime Green"},
	{68.0, openrgb.Color{R: 225, G: 250, B: 0}, "Yellow-Lime"},
	{74.0, openrgb.Color{R: 255, G: 200, B: 0}, "Warm Yellow"},
	{79.0, openrgb.Color{R: 255, G: 105, B: 0}, "Orange"},
	{85.0, openrgb.Color{R: 255, G: 0, B: 0}, "Hot Red"},
}

// ContinuousThermalRGB maps any soaked temperature (°C) smoothly across a multi-stop 24-bit
// thermal spectrum for per-key RGB effects (`key_heatmap` on 048d:8910 / 258a:019d / mouse).
func ContinuousThermalRGB(tempC float64) (openrgb.Color, string) {
	if tempC <= thermalColorStops[0].temp {
		return thermalColorStops[0].col, thermalColorStops[0].name
	}
	last := len(thermalColorStops) - 1
	if tempC >= thermalColorStops[last].temp {
		return thermalColorStops[last].col, thermalColorStops[last].name
	}
	for i := 0; i < last; i++ {
		s0 := thermalColorStops[i]
		s1 := thermalColorStops[i+1]
		if tempC >= s0.temp && tempC <= s1.temp {
			u := (tempC - s0.temp) / (s1.temp - s0.temp)
			// Smoothstep easing within each segment for buttery transitions across stops
			t := u * u * (3.0 - 2.0*u)
			c := openrgb.Color{
				R: uint8(math.Round(float64(s0.col.R)*(1.0-t) + float64(s1.col.R)*t)),
				G: uint8(math.Round(float64(s0.col.G)*(1.0-t) + float64(s1.col.G)*t)),
				B: uint8(math.Round(float64(s0.col.B)*(1.0-t) + float64(s1.col.B)*t)),
			}
			label := s0.name
			if u >= 0.5 {
				label = s1.name
			}
			return c, label
		}
	}
	return thermalColorStops[last].col, thermalColorStops[last].name
}

func resolveHardwareColor(colorName string, prevID byte) (byte, openrgb.Color, string) {
	switch strings.ToLower(strings.TrimSpace(colorName)) {
	case "red":
		return 1, openrgb.Color{R: 255, G: 0, B: 0}, "Red"
	case "yellow", "orange", "amber":
		return 2, openrgb.Color{R: 255, G: 255, B: 0}, "Yellow"
	case "lime":
		return 3, openrgb.Color{R: 128, G: 255, B: 0}, "Lime"
	case "green":
		return 4, openrgb.Color{R: 0, G: 255, B: 0}, "Green"
	case "cyan", "sky", "white":
		return 5, openrgb.Color{R: 0, G: 255, B: 255}, "Cyan"
	case "blue":
		return 6, openrgb.Color{R: 0, G: 0, B: 255}, "Blue"
	case "purple", "violet", "pink", "magenta":
		return 7, openrgb.Color{R: 128, G: 0, B: 255}, "Purple"
	}
	if hexCol, _, ok := isValidHexColor(colorName); ok {
		hwID := nearestLightBarHardwareID(hexCol, prevID)
		if info, exists := clevoIDToName[hwID]; exists {
			col := parseHexColorString(strings.TrimPrefix(info.Hex, "#"), hexCol)
			return hwID, col, info.Name
		}
	}
	return 5, openrgb.Color{R: 0, G: 255, B: 255}, "Cyan"
}

func (et *exhaustTracker) computeStatusLocked() ExhaustStatus {
	cfg := et.cfg
	var selTemp float64
	switch cfg.Mode {
	case ExhaustModeTempCPU:
		selTemp = et.cpuTempC
	case ExhaustModeTempGPU:
		selTemp = et.gpuTempC
	case ExhaustModeTempMax:
		selTemp = et.maxTempC
	default:
		selTemp = et.meanTempC
	}
	et.smoothedTempC = selTemp

	stage := et.advanceThermalStageLocked(selTemp)

	var (
		effect     byte = ITELightBarStatic
		hwID       byte = stage.hwID
		activeCol       = stage.col
		activeName      = stage.name
		bright     byte = byte(cfg.Brightness)
	)
	if bright < 2 {
		bright = 4
	}

	if cfg.ColorName != "" && cfg.ColorName != "thermal" {
		hwID, activeCol, activeName = resolveHardwareColor(cfg.ColorName, et.activeColorID)
	}

	switch cfg.Mode {
	case ExhaustModeOff:
		effect = ITELightBarStatic
		bright = 1 // 0% Off
		activeName = "Off"

	case ExhaustModeTempMean, ExhaustModeTempCPU, ExhaustModeTempGPU, ExhaustModeTempMax:
		// Calm, rock-steady solid DC color driven by the heatsink soak state machine (never flashes/breathes)
		effect = ITELightBarStatic
		if cfg.ColorName == "" || cfg.ColorName == "thermal" {
			hwID = stage.hwID
			activeCol = stage.col
			activeName = stage.name
		}

	case ExhaustModeAfterburner:
		hwID = stage.hwID
		activeCol = stage.col
		activeName = stage.name
		if et.smoothedTempC >= 83.0 && et.cpuLoadPct >= 80.0 {
			effect = ITELightBarBreathe
			bright = 5
		} else {
			effect = ITELightBarStatic
		}

	case ExhaustModeScanner:
		effect = ITELightBarMoveRL
		if cfg.ColorName == "thermal" {
			hwID, activeCol, activeName = stage.hwID, stage.col, stage.name
		}

	case ExhaustModeWave:
		effect = ITELightBarWave
		activeName = "Rainbow Wave"

	case ExhaustModeBreathe:
		effect = ITELightBarBreathe
		if cfg.ColorName == "thermal" {
			hwID, activeCol, activeName = stage.hwID, stage.col, stage.name
		}

	case ExhaustModeCycle:
		effect = ITELightBarCycle
		activeName = "Spectrum Cycle"

	case ExhaustModeStatic:
		effect = ITELightBarStatic
		if cfg.ColorName == "thermal" {
			hwID, activeCol, activeName = stage.hwID, stage.col, stage.name
		}

	case ExhaustModeSyncKeyboard:
		effect = ITELightBarStatic
		activeName = "Keyboard Sync"
	}

	et.activeColorID = hwID
	et.activeBright = bright

	activeHex := fmt.Sprintf("#%02X%02X%02X", activeCol.R, activeCol.G, activeCol.B)
	if bright <= 1 {
		activeHex = "#000000"
	}

	brightPct := 0
	switch bright {
	case 2:
		brightPct = 25
	case 3:
		brightPct = 50
	case 4:
		brightPct = 75
	case 5:
		brightPct = 100
	}

	return ExhaustStatus{
		Config:          cfg,
		CPUTempC:        math.Round(et.cpuTempC*100) / 100,
		GPUTempC:        math.Round(et.gpuTempC*100) / 100,
		MeanTempC:       math.Round(et.meanTempC*100) / 100,
		MaxTempC:        math.Round(et.maxTempC*100) / 100,
		SelectedTempC:   math.Round(selTemp*100) / 100,
		CPULoadPct:      math.Round(et.cpuLoadPct*10) / 10,
		ActiveColorID:   hwID,
		ActiveColorName: activeName,
		ActiveColorHex:  activeHex,
		ActiveColorRGB:  activeCol,
		ActiveBright:    bright,
		ActiveBrightPct: brightPct,
		ActiveEffect:    effect,
		UpdatedAt:       time.Now(),
	}
}

func getLocalExhaustStatus() ExhaustStatus {
	globalExhaustTracker.ensureStarted()
	globalExhaustTracker.mu.Lock()
	defer globalExhaustTracker.mu.Unlock()
	globalExhaustTracker.loadConfigFromDiskLocked(false)
	return globalExhaustTracker.computeStatusLocked()
}

func writeExhaustLiveState(st ExhaustStatus) {
	if data, err := json.Marshal(st); err == nil {
		_ = os.WriteFile(exhaustLiveStateFilePath(), data, 0644)
	}
}

// GetExhaustStatus returns the current Rear Exhaust Port configuration and live thermal telemetry.
// Long-running daemons/CLI read the authoritative smoothed live state published by the hardware bridge owner
// (falling back seamlessly to in-process smoothed sensors if the bridge isn't running).
func GetExhaustStatus() ExhaustStatus {
	if data, err := os.ReadFile(exhaustLiveStateFilePath()); err == nil {
		var live ExhaustStatus
		if json.Unmarshal(data, &live) == nil && time.Since(live.UpdatedAt) < 2500*time.Millisecond {
			globalExhaustTracker.mu.Lock()
			globalExhaustTracker.loadConfigFromDiskLocked(false)
			diskCfg := globalExhaustTracker.cfg
			globalExhaustTracker.mu.Unlock()
			if live.Config == diskCfg {
				return live
			}
		}
	}
	return getLocalExhaustStatus()
}

// syncExhaustPorts8911 drives the Clevo X580WNT-G rear exhaust LED strips (048d:8911)
// according to their independent area assignment (e.g. CPU / Mean Temperature),
// completely decoupled from the keyboard color mode unless Mode == "sync_keyboard".
func (d *Device) syncExhaustPorts8911(isKeyboardBlackout bool, keyboardColors []openrgb.Color) {
	if !d.isClevoITE {
		return
	}

	globalExhaustTracker.mu.Lock()
	globalExhaustTracker.isBridgeOwner = true
	globalExhaustTracker.mu.Unlock()

	now := time.Now()
	wasBlackout := d.lastLBBlackout
	d.lastLBBlackout = isKeyboardBlackout

	// Update smooth thermal target at 20 Hz (50ms) when blackout state hasn't changed
	if isKeyboardBlackout == wasBlackout && !d.lastLBCheck.IsZero() && now.Sub(d.lastLBCheck) < 50*time.Millisecond {
		if len(keyboardColors) > 0 {
			// Still allow sync_keyboard frames if active
			globalExhaustTracker.mu.Lock()
			mode := globalExhaustTracker.cfg.Mode
			globalExhaustTracker.mu.Unlock()
			if mode == ExhaustModeSyncKeyboard {
				d.syncLightBar8911(keyboardColors)
			}
		}
		return
	}
	d.lastLBCheck = now

	st := getLocalExhaustStatus()
	if now.Sub(d.lastLBStateSave) >= 200*time.Millisecond || isKeyboardBlackout != wasBlackout {
		d.lastLBStateSave = now
		writeExhaustLiveState(st)
	}

	// If the user explicitly chose "sync_keyboard", delegate to keyboard top-edge mirroring
	if st.Config.Mode == ExhaustModeSyncKeyboard {
		if len(keyboardColors) > 0 {
			d.syncLightBar8911(keyboardColors)
		}
		return
	}

	// If full system blackout ("Turn Off Lighting") is active and RespectBlackout is true, turn off exhaust strips
	if isKeyboardBlackout && st.Config.RespectBlackout {
		d.setLightBarOff()
		return
	}

	// If the user is actively pulling LT/RT triggers or hitting A/B/X/Y on the 8BitDo controller
	// and Controller Exhaust Boost is enabled, smoothly boost the rear exhaust vents
	if ctlCol, ctlW, ctlOK := GetControllerExhaustOverride(); ctlOK && ctlW >= 0.35 && st.Config.Mode != ExhaustModeOff {
		d.setLightBarStaticRGB(ctlCol, 5, 4)
		return
	}

	if st.ActiveBright <= 1 {
		d.setLightBarOff()
		return
	}

	targetSpeed := byte(st.Config.Speed)
	if st.Config.Mode == ExhaustModeAfterburner && st.CPULoadPct >= 60.0 {
		targetSpeed = 4
	}

	d.setLightBarState(st.ActiveEffect, st.ActiveColorID, st.ActiveBright, targetSpeed)
}

// FormatExhaustTempSummary returns a concise human-readable summary of live temperatures and exhaust state.
func FormatExhaustTempSummary(st ExhaustStatus) string {
	switch st.Config.Mode {
	case ExhaustModeTempCPU:
		return fmt.Sprintf("CPU %.1f°C (GPU %.0f°C | Mean %.1f°C) → %s (%d%%)",
			st.CPUTempC, st.GPUTempC, st.MeanTempC, st.ActiveColorName, st.ActiveBrightPct)
	case ExhaustModeTempGPU:
		return fmt.Sprintf("GPU %.1f°C (CPU %.0f°C | Mean %.1f°C) → %s (%d%%)",
			st.GPUTempC, st.CPUTempC, st.MeanTempC, st.ActiveColorName, st.ActiveBrightPct)
	case ExhaustModeTempMax:
		return fmt.Sprintf("Max %.1f°C (CPU %.0f°C | GPU %.0f°C) → %s (%d%%)",
			st.MaxTempC, st.CPUTempC, st.GPUTempC, st.ActiveColorName, st.ActiveBrightPct)
	default:
		return fmt.Sprintf("Mean %.1f°C (CPU %.0f°C / GPU %.0f°C) → %s (%d%%)",
			st.MeanTempC, st.CPUTempC, st.GPUTempC, st.ActiveColorName, st.ActiveBrightPct)
	}
}

// KeyboardBrightnessConfig controls the dynamic brightness range [MinPct .. MaxPct]
// and idle sleep dimming behavior for the per-key RGB keyboard matrix (048d:8910 & 258a:019d).
type KeyboardBrightnessConfig struct {
	MinPct          int     `json:"min_pct"`           // 0..100 floor for ambient/idle lit keys (Default: 65)
	MaxPct          int     `json:"max_pct"`           // 0..100 ceiling for peak/active keys (Default: 100)
	Preset          string  `json:"preset"`            // "vibrant", "max", "dynamic", "reactive_dark", "balanced", "dim", "custom"
	HardwareLevel   int     `json:"hardware_level"`    // 0..10 equivalent hardware scale
	SleepEnabled    bool    `json:"sleep_enabled"`     // Smoothly dim keyboard after idle timeout instead of EC hard cut (Default: true)
	SleepTimeoutSec int     `json:"sleep_timeout_sec"` // Idle seconds before dimming (Default: 30s)
	SleepDimPct     int     `json:"sleep_dim_pct"`     // Target brightness % when asleep/idle (Default: 10%)
	SleepFadeMs     int     `json:"sleep_fade_ms"`     // Smooth S-curve fade duration in ms when entering sleep (Default: 2500ms)
	IsSleeping      bool    `json:"is_sleeping"`       // Live status: true when idle sleep dimming is active
	IdleSeconds     int     `json:"idle_seconds"`      // Live status: current user input idle seconds
	EffectiveMinV   float64 `json:"-"`                 // Continuous [0.0..1.0] smoothed floor for flicker-free fades
	EffectiveMaxV   float64 `json:"-"`                 // Continuous [0.0..1.0] smoothed ceiling for flicker-free fades
}

type kbdBrightnessTracker struct {
	mu            sync.Mutex
	loaded        bool
	cfg           KeyboardBrightnessConfig
	lastCheck     time.Time
	lastConfigMod time.Time
	hasSmooth     bool
	smoothMinPct  float64
	smoothMaxPct  float64
	fadeStartMin  float64
	fadeStartMax  float64
	goalMinPct    float64
	goalMaxPct    float64
	fadeStartTime time.Time
	fadeDuration  time.Duration
	wasSleeping   bool
}

var globalKbdBrightness = &kbdBrightnessTracker{
	cfg: DefaultKeyboardBrightnessConfig(),
}

func DefaultKeyboardBrightnessConfig() KeyboardBrightnessConfig {
	return KeyboardBrightnessConfig{
		MinPct:          65,
		MaxPct:          100,
		Preset:          "vibrant",
		HardwareLevel:   10,
		SleepEnabled:    true,
		SleepTimeoutSec: 30,
		SleepDimPct:     10,
		SleepFadeMs:     2500,
		EffectiveMinV:   0.65,
		EffectiveMaxV:   1.00,
	}
}

func keyboardBrightnessConfigPath() string {
	if home, err := os.UserHomeDir(); err == nil {
		dir := filepath.Join(home, ".config", "arcobocconotto")
		_ = os.MkdirAll(dir, 0755)
		return filepath.Join(dir, "keyboard_brightness.json")
	}
	return "/tmp/arcobocconotto-keyboard-brightness.json"
}

func normalizeKeyboardBrightness(cfg *KeyboardBrightnessConfig) {
	switch strings.ToLower(strings.TrimSpace(cfg.Preset)) {
	case "max", "full", "lock_100":
		cfg.MinPct = 100
		cfg.MaxPct = 100
		cfg.Preset = "max"
	case "high", "vivid_high":
		cfg.MinPct = 80
		cfg.MaxPct = 100
		cfg.Preset = "high"
	case "vibrant", "default":
		cfg.MinPct = 65
		cfg.MaxPct = 100
		cfg.Preset = "vibrant"
	case "dynamic", "full_range":
		cfg.MinPct = 35
		cfg.MaxPct = 100
		cfg.Preset = "dynamic"
	case "reactive_dark", "dark_base", "zero_floor":
		cfg.MinPct = 0
		cfg.MaxPct = 100
		cfg.Preset = "reactive_dark"
	case "balanced", "medium":
		cfg.MinPct = 30
		cfg.MaxPct = 70
		cfg.Preset = "balanced"
	case "dim", "night", "low":
		cfg.MinPct = 10
		cfg.MaxPct = 35
		cfg.Preset = "dim"
	}

	if cfg.MinPct < 0 {
		cfg.MinPct = 0
	} else if cfg.MinPct > 100 {
		cfg.MinPct = 100
	}
	if cfg.MaxPct < 0 {
		cfg.MaxPct = 0
	} else if cfg.MaxPct > 100 {
		cfg.MaxPct = 100
	}
	if cfg.MinPct > cfg.MaxPct {
		cfg.MinPct = cfg.MaxPct
	}

	// Derive preset label from [MinPct, MaxPct] if custom or unmatched
	switch {
	case cfg.MinPct == 100 && cfg.MaxPct == 100:
		cfg.Preset = "max"
	case cfg.MinPct == 80 && cfg.MaxPct == 100:
		cfg.Preset = "high"
	case cfg.MinPct == 65 && cfg.MaxPct == 100:
		cfg.Preset = "vibrant"
	case cfg.MinPct == 35 && cfg.MaxPct == 100:
		cfg.Preset = "dynamic"
	case cfg.MinPct == 0 && cfg.MaxPct == 100:
		cfg.Preset = "reactive_dark"
	case cfg.MinPct == 30 && cfg.MaxPct == 70:
		cfg.Preset = "balanced"
	case cfg.MinPct == 10 && cfg.MaxPct == 35:
		cfg.Preset = "dim"
	default:
		cfg.Preset = "custom"
	}

	if cfg.MaxPct <= 0 {
		cfg.HardwareLevel = 0
	} else {
		lvl := (cfg.MaxPct + 9) / 10
		if lvl > 10 {
			lvl = 10
		}
		cfg.HardwareLevel = lvl
	}

	if cfg.SleepTimeoutSec < 0 {
		cfg.SleepTimeoutSec = 0
	} else if cfg.SleepTimeoutSec > 86400 {
		cfg.SleepTimeoutSec = 86400
	}
	if cfg.SleepTimeoutSec == 0 && cfg.SleepEnabled {
		cfg.SleepTimeoutSec = 30
	}
	if cfg.SleepDimPct < 0 {
		cfg.SleepDimPct = 0
	} else if cfg.SleepDimPct > 100 {
		cfg.SleepDimPct = 100
	}
	if cfg.SleepFadeMs < 200 {
		cfg.SleepFadeMs = 2500
	} else if cfg.SleepFadeMs > 15000 {
		cfg.SleepFadeMs = 15000
	}
	cfg.EffectiveMinV = float64(cfg.MinPct) / 100.0
	cfg.EffectiveMaxV = float64(cfg.MaxPct) / 100.0
}

func GetKeyboardBrightness() KeyboardBrightnessConfig {
	globalKbdBrightness.mu.Lock()
	defer globalKbdBrightness.mu.Unlock()

	now := time.Now()
	if !globalKbdBrightness.loaded || now.Sub(globalKbdBrightness.lastCheck) >= 250*time.Millisecond {
		globalKbdBrightness.lastCheck = now
		path := keyboardBrightnessConfigPath()
		if info, err := os.Stat(path); err == nil {
			if !globalKbdBrightness.loaded || info.ModTime().After(globalKbdBrightness.lastConfigMod) {
				if data, err := os.ReadFile(path); err == nil {
					parsed := DefaultKeyboardBrightnessConfig()
					var rawMap map[string]json.RawMessage
					_ = json.Unmarshal(data, &rawMap)
					if json.Unmarshal(data, &parsed) == nil {
						needsMigrationWrite := false
						if rawMap != nil {
							if _, ok := rawMap["sleep_enabled"]; !ok {
								parsed.SleepEnabled = true
								needsMigrationWrite = true
							}
							if _, ok := rawMap["sleep_timeout_sec"]; !ok {
								parsed.SleepTimeoutSec = 30
								needsMigrationWrite = true
							}
							if _, ok := rawMap["sleep_dim_pct"]; !ok {
								parsed.SleepDimPct = 10
								needsMigrationWrite = true
							}
							if _, ok := rawMap["sleep_fade_ms"]; !ok {
								parsed.SleepFadeMs = 2500
								needsMigrationWrite = true
							}
						}
						// Clear Preset before normalizing if MinPct/MaxPct were stored directly
						p := parsed.Preset
						parsed.Preset = ""
						normalizeKeyboardBrightness(&parsed)
						if p != "" && parsed.Preset == "custom" {
							parsed.Preset = p
						}
						globalKbdBrightness.cfg = parsed
						globalKbdBrightness.lastConfigMod = info.ModTime()
						globalKbdBrightness.loaded = true
						if needsMigrationWrite {
							if migrated, err := json.MarshalIndent(parsed, "", "  "); err == nil {
								_ = os.WriteFile(path, migrated, 0644)
								if st, err := os.Stat(path); err == nil {
									globalKbdBrightness.lastConfigMod = st.ModTime()
								}
							}
						}
					}
				}
			}
		} else if !globalKbdBrightness.loaded {
			globalKbdBrightness.cfg = DefaultKeyboardBrightnessConfig()
			globalKbdBrightness.loaded = true
			if data, err := json.MarshalIndent(globalKbdBrightness.cfg, "", "  "); err == nil {
				_ = os.WriteFile(path, data, 0644)
			}
		}
	}
	out := globalKbdBrightness.cfg
	idleDur := GetUserIdleDuration()
	out.IdleSeconds = int(idleDur.Seconds())
	out.IsSleeping = out.SleepEnabled && out.SleepTimeoutSec > 0 && idleDur >= time.Duration(out.SleepTimeoutSec)*time.Second
	return out
}

func SetKeyboardBrightness(minPct, maxPct *int, preset *string) KeyboardBrightnessConfig {
	return SetKeyboardBrightnessFull(minPct, maxPct, preset, nil, nil, nil, nil)
}

func SetKeyboardBrightnessFull(minPct, maxPct *int, preset *string, sleepEnabled *bool, sleepTimeoutSec, sleepDimPct, sleepFadeMs *int) KeyboardBrightnessConfig {
	NoteUserActivity()
	cur := GetKeyboardBrightness()

	globalKbdBrightness.mu.Lock()
	defer globalKbdBrightness.mu.Unlock()

	if preset != nil && strings.TrimSpace(*preset) != "" {
		cur.Preset = strings.TrimSpace(*preset)
		normalizeKeyboardBrightness(&cur)
	}
	if minPct != nil || maxPct != nil {
		cur.Preset = ""
		if minPct != nil {
			cur.MinPct = *minPct
		}
		if maxPct != nil {
			cur.MaxPct = *maxPct
			if minPct == nil && cur.MinPct > cur.MaxPct {
				cur.MinPct = cur.MaxPct
			}
		}
		normalizeKeyboardBrightness(&cur)
	}
	if sleepEnabled != nil {
		cur.SleepEnabled = *sleepEnabled
	}
	if sleepTimeoutSec != nil {
		if *sleepTimeoutSec <= 0 {
			cur.SleepEnabled = false
		} else {
			cur.SleepTimeoutSec = *sleepTimeoutSec
			if sleepEnabled == nil {
				cur.SleepEnabled = true
			}
		}
	}
	if sleepDimPct != nil {
		cur.SleepDimPct = *sleepDimPct
	}
	if sleepFadeMs != nil {
		cur.SleepFadeMs = *sleepFadeMs
	}
	normalizeKeyboardBrightness(&cur)

	globalKbdBrightness.cfg = cur
	globalKbdBrightness.loaded = true
	path := keyboardBrightnessConfigPath()
	if data, err := json.MarshalIndent(cur, "", "  "); err == nil {
		_ = os.WriteFile(path, data, 0644)
		if info, err := os.Stat(path); err == nil {
			globalKbdBrightness.lastConfigMod = info.ModTime()
		}
	}
	return cur
}

// NotifyKeyboardSystemWake resets the smoothed keyboard brightness floor/ceiling to 0
// when waking from OS sleep/standby so the keyboard smoothly fades in instead of cutting or staying dark.
func NotifyKeyboardSystemWake() {
	NoteUserActivity()
	globalKbdBrightness.mu.Lock()
	globalKbdBrightness.hasSmooth = true
	globalKbdBrightness.smoothMinPct = 0
	globalKbdBrightness.smoothMaxPct = 0
	globalKbdBrightness.fadeStartMin = 0
	globalKbdBrightness.fadeStartMax = 0
	globalKbdBrightness.goalMinPct = -1
	globalKbdBrightness.goalMaxPct = -1
	globalKbdBrightness.fadeStartTime = time.Now()
	globalKbdBrightness.fadeDuration = 650 * time.Millisecond
	globalKbdBrightness.mu.Unlock()
}

// GetLiveKeyboardCeilingScale returns the current smoothed [0.0..1.0] ceiling multiplier
// including idle sleep dimming so lock keys and overlays dim in unison with the keyboard matrix.
func GetLiveKeyboardCeilingScale() float64 {
	globalKbdBrightness.mu.Lock()
	defer globalKbdBrightness.mu.Unlock()
	if !globalKbdBrightness.hasSmooth {
		return float64(globalKbdBrightness.cfg.MaxPct) / 100.0
	}
	return math.Max(0.0, math.Min(1.0, globalKbdBrightness.smoothMaxPct/100.0))
}

// GetSmoothedKeyboardBrightness returns a smoothly interpolated brightness range
// (using an S-curve smoothstep over SleepFadeMs when dimming to idle sleep, and 500ms on wake)
// plus a boolean indicating whether an active fade is still in flight.
func GetSmoothedKeyboardBrightness() (KeyboardBrightnessConfig, bool) {
	target := GetKeyboardBrightness()

	globalKbdBrightness.mu.Lock()
	defer globalKbdBrightness.mu.Unlock()

	now := time.Now()
	tMin := float64(target.MinPct)
	tMax := float64(target.MaxPct)

	if target.IsSleeping {
		dimPct := float64(target.SleepDimPct)
		if dimPct <= 0 {
			tMin = 0
			tMax = 0
		} else if dimPct < tMax {
			if tMax > 0 {
				tMin = tMin * (dimPct / tMax)
			}
			tMax = dimPct
			if tMin > tMax {
				tMin = tMax
			}
		}
	}

	if !globalKbdBrightness.hasSmooth {
		globalKbdBrightness.hasSmooth = true
		globalKbdBrightness.smoothMinPct = tMin
		globalKbdBrightness.smoothMaxPct = tMax
		globalKbdBrightness.fadeStartMin = tMin
		globalKbdBrightness.fadeStartMax = tMax
		globalKbdBrightness.goalMinPct = tMin
		globalKbdBrightness.goalMaxPct = tMax
		globalKbdBrightness.fadeStartTime = now
		globalKbdBrightness.fadeDuration = 0
		globalKbdBrightness.wasSleeping = target.IsSleeping
		target.EffectiveMinV = tMin / 100.0
		target.EffectiveMaxV = tMax / 100.0
		return target, false
	}

	// Start a new S-curve transition whenever the goal (active vs sleep dim or preset) changes
	if math.Abs(tMin-globalKbdBrightness.goalMinPct) > 0.05 || math.Abs(tMax-globalKbdBrightness.goalMaxPct) > 0.05 {
		globalKbdBrightness.fadeStartMin = globalKbdBrightness.smoothMinPct
		globalKbdBrightness.fadeStartMax = globalKbdBrightness.smoothMaxPct
		globalKbdBrightness.goalMinPct = tMin
		globalKbdBrightness.goalMaxPct = tMax
		globalKbdBrightness.fadeStartTime = now

		if target.IsSleeping && tMax < globalKbdBrightness.fadeStartMax {
			fadeMs := target.SleepFadeMs
			if fadeMs < 300 {
				fadeMs = 2500
			}
			globalKbdBrightness.fadeDuration = time.Duration(fadeMs) * time.Millisecond
		} else if !target.IsSleeping && globalKbdBrightness.wasSleeping {
			globalKbdBrightness.fadeDuration = 500 * time.Millisecond
		} else {
			globalKbdBrightness.fadeDuration = 400 * time.Millisecond
		}
	}
	globalKbdBrightness.wasSleeping = target.IsSleeping

	animating := false
	if globalKbdBrightness.fadeDuration <= 0 {
		globalKbdBrightness.smoothMinPct = tMin
		globalKbdBrightness.smoothMaxPct = tMax
	} else {
		u := now.Sub(globalKbdBrightness.fadeStartTime).Seconds() / globalKbdBrightness.fadeDuration.Seconds()
		if u >= 1.0 {
			globalKbdBrightness.smoothMinPct = tMin
			globalKbdBrightness.smoothMaxPct = tMax
		} else {
			if u < 0.0 {
				u = 0.0
			}
			// Cubic Hermite S-curve smoothstep: 3u^2 - 2u^3
			s := u * u * (3.0 - 2.0*u)
			globalKbdBrightness.smoothMinPct = globalKbdBrightness.fadeStartMin + (tMin-globalKbdBrightness.fadeStartMin)*s
			globalKbdBrightness.smoothMaxPct = globalKbdBrightness.fadeStartMax + (tMax-globalKbdBrightness.fadeStartMax)*s
			animating = true
		}
	}

	smoothed := target
	smoothed.MinPct = int(math.Round(globalKbdBrightness.smoothMinPct))
	smoothed.MaxPct = int(math.Round(globalKbdBrightness.smoothMaxPct))
	smoothed.EffectiveMinV = math.Max(0.0, math.Min(1.0, globalKbdBrightness.smoothMinPct/100.0))
	smoothed.EffectiveMaxV = math.Max(0.0, math.Min(1.0, globalKbdBrightness.smoothMaxPct/100.0))
	return smoothed, animating
}

// ApplyKeyboardBrightness remaps a per-key RGB color's HSV value (V) into the user's
// configured [MinPct .. MaxPct] dynamic range (using continuous float64 EffectiveMinV/MaxV
// during sleep/wake fades) while keeping intentionally unlit (0,0,0) keys dark.
func ApplyKeyboardBrightness(c openrgb.Color, cfg KeyboardBrightnessConfig) openrgb.Color {
	if c.R == 0 && c.G == 0 && c.B == 0 {
		return c
	}
	minV := cfg.EffectiveMinV
	maxV := cfg.EffectiveMaxV
	if maxV == 0 && cfg.MaxPct > 0 && !cfg.IsSleeping {
		minV = float64(cfg.MinPct) / 100.0
		maxV = float64(cfg.MaxPct) / 100.0
	}
	if maxV <= 0.001 {
		return openrgb.Color{}
	}
	h, s, v := rgbToHSV(c.R, c.G, c.B)
	if minV > maxV {
		minV = maxV
	}

	// Smoothly blend effectFloor across minV = 0..0.25 (0.26 -> 0.18) with zero threshold jump
	floorMix := math.Max(0.0, math.Min(1.0, (minV*100.0)/25.0))
	effectFloor := 0.26 - 0.08*floorMix

	var vOut float64
	if v <= effectFloor {
		if effectFloor > 0 {
			vOut = (v / effectFloor) * minV
		} else {
			vOut = minV
		}
	} else {
		t := (v - effectFloor) / (1.0 - effectFloor)
		if t > 1.0 {
			t = 1.0
		}
		// Slight perceptual lift so mid-tones feel punchy and responsive
		t = math.Pow(t, 0.80)
		vOut = minV + (maxV-minV)*t
	}

	if vOut <= 0.004 {
		return openrgb.Color{}
	}
	if vOut > 1.0 {
		vOut = 1.0
	}
	return hsvToRGB(h, s, vOut)
}

func FormatKeyboardSleepDuration(sec int) string {
	if sec <= 0 {
		return "Never"
	}
	if sec < 60 {
		return fmt.Sprintf("%ds", sec)
	}
	if sec%60 == 0 {
		return fmt.Sprintf("%dm", sec/60)
	}
	return fmt.Sprintf("%dm%ds", sec/60, sec%60)
}

func FormatKeyboardBrightnessSummary(cfg KeyboardBrightnessConfig) string {
	sleepSummary := "Sleep: Off"
	if cfg.SleepEnabled && cfg.SleepTimeoutSec > 0 {
		stateTag := ""
		if cfg.IsSleeping {
			stateTag = " [ASLEEP]"
		}
		sleepSummary = fmt.Sprintf("Sleep: %d%% after %s%s", cfg.SleepDimPct, FormatKeyboardSleepDuration(cfg.SleepTimeoutSec), stateTag)
	}
	return fmt.Sprintf("Range %d%%-%d%% (%s) | %s", cfg.MinPct, cfg.MaxPct, strings.ToUpper(cfg.Preset), sleepSummary)
}

