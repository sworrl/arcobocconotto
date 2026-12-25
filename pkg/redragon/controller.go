package redragon

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/openrgb"
)

// 8BitDo USB Vendor ID and Ultimate 2 Product IDs
const (
	VendorID8BitDo          uint16 = 0x2DC8
	ProductIDUltimate2Dock  uint16 = 0x6013 // 8BitDo Ultimate 2 2.4G Wireless Adapter / Dock Config HID (UsagePage 0xFFA0)
	ProductIDUltimate2XIn   uint16 = 0x310B // 8BitDo Ultimate 2 2.4G Active Composite (MI_00 XInput + MI_02 Vendor HID 0xFFA0)
	ProductIDUltimate2USB   uint16 = 0x6012 // 8BitDo Ultimate 2 Wired USB / Bluetooth LE Gamepad
	ProductIDUltimate2BT    uint16 = 0x600F // 8BitDo Ultimate 2 Bluetooth Controller
	ProductIDUltimate2BTRR  uint16 = 0x6011 // 8BitDo Ultimate 2 Bluetooth Receiver
	ProductIDUltimate24G    uint16 = 0x3012 // 8BitDo Ultimate 2.4G
	ProductIDUltimate24GRR  uint16 = 0x3013 // 8BitDo Ultimate 2.4G Receiver
	ProductIDUltimateBT     uint16 = 0x6006 // 8BitDo Ultimate Bluetooth
	ProductIDUltimate2C     uint16 = 0x310A // 8BitDo Ultimate 2C Wireless
	ProductIDIdle8BitDo     uint16 = 0x3109 // 8BitDo Idle Receiver
	ProductIDPro3           uint16 = 0x6009 // 8BitDo Pro 3
)

// ControllerInfluenceMode controls how the 8BitDo controller influences the rig's RGB lighting
// (keyboards, rear exhaust vents, mouse, RAM, and fans).
const (
	ControllerInfluenceOverlay   = "overlay"   // Default: Live button ripples, stick vector fields, and trigger afterburners overlaid on any active effect
	ControllerInfluenceDedicated = "dedicated" // Full 8BitDo Controller HUD canvas across keyboard, mouse, and vents
	ControllerInfluenceWakeOnly  = "wake_only" // Only wake keyboard from idle sleep on controller input
	ControllerInfluenceOff       = "off"       // Disable controller influence on rig lighting
)

// ControllerLEDMode controls the 8BitDo Ultimate 2's built-in Fire Ring RGB thumbstick rings.
const (
	ControllerLEDSyncRig  = "sync_rig"  // Default: Sync 8BitDo Fire Ring 24-LED colors with the rig's active palette
	ControllerLEDFireRing = "fire_ring" // Hardware Fire Ring (Hotwheel) mode
	ControllerLEDTracing  = "tracing"   // Hardware Light-Tracing (Dynamic) mode
	ControllerLEDRing     = "ring"      // Hardware 24-LED solid/custom ring color
	ControllerLEDOff      = "off"       // Turn off 8BitDo Fire Ring LEDs
)

// ControllerButtonEvent represents a discrete button press from the 8BitDo controller
// that should spawn a color ripple or spatial strike on the keyboard/rig.
type ControllerButtonEvent struct {
	Seq        uint64              `json:"seq"`
	Button     string              `json:"button"`
	Row        float64             `json:"row"`
	Col        float64             `json:"col"`
	Hue        float64             `json:"hue"`
	Color      openrgb.Color       `json:"color"`
	WakeColor  openrgb.Color       `json:"wake_color"`
	Morphology EventWaveMorphology `json:"morphology"`
	At         time.Time           `json:"at"`
}

// ControllerConfig stores persistent user preferences for the 8BitDo controller integration.
type ControllerConfig struct {
	InfluenceMode string `json:"influence_mode"` // "overlay" (default), "dedicated", "wake_only", "off"
	InfluencePct  int    `json:"influence_pct"`  // 25 .. 100 (default 85%)
	WakeOnInput   bool   `json:"wake_on_input"`  // Wake keyboard from idle sleep on controller input (default true)
	ExhaustBoost  bool   `json:"exhaust_boost"`  // Allow LT/RT triggers to boost rear exhaust vents (default true)
	LEDMode       string `json:"led_mode"`       // "sync_rig" (default), "fire_ring", "tracing", "ring", "off"
	LEDColorName  string `json:"led_color_name"` // "rig", "cyan", "red", "green", "yellow", "blue", "purple", "orange", "pink", "white"
	LEDSpeed      int    `json:"led_speed"`      // 1 (Slow) .. 5 (Turbo), default 3
	ProfileSlot   int    `json:"profile_slot"`   // 0 (All Profiles 1-3), 1, 2, or 3
}

// ControllerInputState represents live normalized gamepad inputs from the 8BitDo controller.
type ControllerInputState struct {
	Active      bool      `json:"active"`       // True if controller input was seen within the last 4 seconds
	ButtonsMask uint16    `json:"buttons_mask"` // XInput-compatible button bitmask
	ButtonNames []string  `json:"button_names"` // Currently held button names
	LeftTrigger float64   `json:"left_trigger"` // 0.0 .. 1.0
	RightTrigger float64  `json:"right_trigger"` // 0.0 .. 1.0
	LeftStickX  float64   `json:"left_stick_x"` // -1.0 .. +1.0
	LeftStickY  float64   `json:"left_stick_y"` // -1.0 .. +1.0 (up is +1.0)
	RightStickX float64   `json:"right_stick_x"` // -1.0 .. +1.0
	RightStickY float64   `json:"right_stick_y"` // -1.0 .. +1.0 (up is +1.0)
	LastInputAt time.Time `json:"last_input_at"`
}

// ControllerStatus represents the full connection, hardware lighting, and live input state
// of the 8BitDo Ultimate 2 Wireless controller.
type ControllerStatus struct {
	Config            ControllerConfig        `json:"config"`
	Connected         bool                    `json:"connected"`
	ConnectionType    string                  `json:"connection_type"`     // "2.4G Wireless Active", "2.4G Dock / Receiver", "Bluetooth LE", "USB Wired", "Disconnected"
	DeviceName        string                  `json:"device_name"`         // "8BitDo Ultimate 2 Wireless"
	ActivePID         string                  `json:"active_pid"`          // e.g. "2DC8:310B", "2DC8:6013", "2DC8:6012"
	VendorHIDReady    bool                    `json:"vendor_hid_ready"`    // True when UsagePage 0xFFA0 is openable for Fire Ring RGB packets
	GamepadReady      bool                    `json:"gamepad_ready"`       // True when XInput or HID Gamepad is connected
	HardwareLEDSynced bool                    `json:"hardware_led_synced"` // True if the last Fire Ring HID write succeeded
	ActiveLEDColorHex string                  `json:"active_led_color_hex"`
	ActiveLEDColorRGB openrgb.Color           `json:"active_led_color_rgb"`
	ActiveGameTheme   GameGenerativeTheme     `json:"active_game_theme"`
	Input             ControllerInputState    `json:"input"`
	RecentEvents      []ControllerButtonEvent `json:"recent_events"`
	UpdatedAt         time.Time               `json:"updated_at"`
}

// XInput standard button masks
const (
	XInputBtnDPadUp        uint16 = 0x0001
	XInputBtnDPadDown      uint16 = 0x0002
	XInputBtnDPadLeft      uint16 = 0x0004
	XInputBtnDPadRight     uint16 = 0x0008
	XInputBtnStart         uint16 = 0x0010
	XInputBtnBack          uint16 = 0x0020
	XInputBtnLeftThumb     uint16 = 0x0040
	XInputBtnRightThumb    uint16 = 0x0080
	XInputBtnLeftShoulder  uint16 = 0x0100
	XInputBtnRightShoulder uint16 = 0x0200
	XInputBtnGuide         uint16 = 0x0400
	XInputBtnA             uint16 = 0x1000
	XInputBtnB             uint16 = 0x2000
	XInputBtnX             uint16 = 0x4000
	XInputBtnY             uint16 = 0x8000
)

// ControllerKineticWave represents a traveling ephemeral wave front or momentum wake
// launched by flicking a thumbstick, snapping a trigger, or striking a button.
type ControllerKineticWave struct {
	OriginRow  float64             `json:"origin_row"`
	OriginCol  float64             `json:"origin_col"`
	DirRow     float64             `json:"dir_row"` // 0,0 for isotropic circular ripple, or unit vector for directional surf wave
	DirCol     float64             `json:"dir_col"`
	Morphology EventWaveMorphology `json:"morphology"` // radial_ring, spiral_vortex, diamond_shock, cross_beam, bow_wake, tidal_bore
	Speed      float64             `json:"speed"`      // Columns per second (e.g. 16..26)
	Width      float64             `json:"width"`      // Wave crest thickness
	Energy     float64             `json:"energy"`     // Initial amplitude 0.25 .. 1.35
	Duration   float64             `json:"duration"`   // Lifetime in seconds (e.g. 0.9 .. 1.7s)
	Wavelen    float64             `json:"wavelen"`    // Multi-crest wavelength
	Damping    float64             `json:"damping"`    // Decay exponent
	Color      openrgb.Color       `json:"color"`      // Primary crest color
	TailColor  openrgb.Color       `json:"tail_color"` // Secondary harmonic wake color
	BornAt     time.Time           `json:"born_at"`
}

type controllerTracker struct {
	mu               sync.Mutex
	started          bool
	cfg              ControllerConfig
	lastConfigCheck  time.Time
	lastConfigMod    time.Time

	connected        bool
	connType         string
	deviceName       string
	activePID        uint16
	vendorHIDPath    string
	vendorHIDReady   bool
	gamepadReady     bool
	hwLEDSynced      bool
	lastHWWriteAt    time.Time
	lastHWMode       string
	lastHWColor      openrgb.Color
	lastHWSpeed      int
	forceHWSync      bool

	rigAccentColor   openrgb.Color
	rigSecondary     openrgb.Color

	input            ControllerInputState
	smoothLX         float64
	smoothLY         float64
	smoothRX         float64
	smoothRY         float64
	smoothLT         float64
	smoothRT         float64
	velLX            float64
	velLY            float64
	velRX            float64
	velRY            float64
	velLT            float64
	velRT            float64
	lastLeftWaveAt   time.Time
	lastRightWaveAt  time.Time
	lastLTWaveAt     time.Time
	lastRTWaveAt     time.Time
	prevButtons      uint16
	eventSeq         uint64
	recentEvents     []ControllerButtonEvent
	kineticWaves     []ControllerKineticWave
}

var globalControllerTracker = &controllerTracker{
	cfg:            DefaultControllerConfig(),
	connType:       "Disconnected",
	deviceName:     "8BitDo Ultimate 2 Wireless",
	rigAccentColor: openrgb.Color{R: 0, G: 240, B: 255},
	rigSecondary:   openrgb.Color{R: 155, G: 0, B: 255},
}

func init() {
	openrgb.LiveControllerOverlay = ApplyControllerOverlayToZone
}

func DefaultControllerConfig() ControllerConfig {
	return ControllerConfig{
		InfluenceMode: ControllerInfluenceOverlay,
		InfluencePct:  85,
		WakeOnInput:   true,
		ExhaustBoost:  true,
		LEDMode:       ControllerLEDSyncRig,
		LEDColorName:  "rig",
		LEDSpeed:      3,
		ProfileSlot:   0, // Update all 3 onboard profile slots
	}
}

func controllerConfigPath() string {
	if home, err := os.UserHomeDir(); err == nil {
		dir := filepath.Join(home, ".config", "arcobocconotto")
		_ = os.MkdirAll(dir, 0755)
		return filepath.Join(dir, "controller_8bitdo.json")
	}
	return filepath.Join(os.TempDir(), "arcobocconotto-controller-config.json")
}

func controllerLiveStateFilePath() string {
	return filepath.Join(os.TempDir(), "arcobocconotto-controller-state.json")
}

func normalizeControllerConfig(cfg *ControllerConfig) {
	switch strings.ToLower(strings.TrimSpace(cfg.InfluenceMode)) {
	case ControllerInfluenceOverlay, ControllerInfluenceDedicated, ControllerInfluenceWakeOnly, ControllerInfluenceOff:
		cfg.InfluenceMode = strings.ToLower(strings.TrimSpace(cfg.InfluenceMode))
	default:
		cfg.InfluenceMode = ControllerInfluenceOverlay
	}
	if cfg.InfluencePct < 20 {
		cfg.InfluencePct = 20
	} else if cfg.InfluencePct > 100 {
		cfg.InfluencePct = 100
	}
	switch strings.ToLower(strings.TrimSpace(cfg.LEDMode)) {
	case ControllerLEDSyncRig, ControllerLEDFireRing, ControllerLEDTracing, ControllerLEDRing, ControllerLEDOff:
		cfg.LEDMode = strings.ToLower(strings.TrimSpace(cfg.LEDMode))
	default:
		cfg.LEDMode = ControllerLEDSyncRig
	}
	cfg.LEDColorName = strings.ToLower(strings.TrimSpace(cfg.LEDColorName))
	if cfg.LEDColorName == "" {
		cfg.LEDColorName = "rig"
	}
	if cfg.LEDSpeed < 1 {
		cfg.LEDSpeed = 1
	} else if cfg.LEDSpeed > 5 {
		cfg.LEDSpeed = 5
	}
	if cfg.ProfileSlot < 0 || cfg.ProfileSlot > 3 {
		cfg.ProfileSlot = 0
	}
}

func LoadControllerConfig() ControllerConfig {
	cfg := DefaultControllerConfig()
	data, err := os.ReadFile(controllerConfigPath())
	if err == nil {
		_ = json.Unmarshal(data, &cfg)
	}
	normalizeControllerConfig(&cfg)
	return cfg
}

func SaveControllerConfig(cfg ControllerConfig) error {
	normalizeControllerConfig(&cfg)
	data, err := json.MarshalIndent(cfg, "", "  ")
	if err != nil {
		return err
	}
	err = os.WriteFile(controllerConfigPath(), data, 0644)
	if err == nil {
		globalControllerTracker.mu.Lock()
		globalControllerTracker.cfg = cfg
		globalControllerTracker.lastConfigMod = time.Now()
		globalControllerTracker.forceHWSync = true
		globalControllerTracker.mu.Unlock()
	}
	return err
}

func GetControllerConfig() ControllerConfig {
	globalControllerTracker.mu.Lock()
	defer globalControllerTracker.mu.Unlock()
	globalControllerTracker.reloadConfigLocked()
	return globalControllerTracker.cfg
}

func (ct *controllerTracker) reloadConfigLocked() {
	now := time.Now()
	if !ct.lastConfigCheck.IsZero() && now.Sub(ct.lastConfigCheck) < 750*time.Millisecond {
		return
	}
	ct.lastConfigCheck = now
	p := controllerConfigPath()
	st, err := os.Stat(p)
	if err != nil {
		return
	}
	if st.ModTime().After(ct.lastConfigMod) {
		data, err := os.ReadFile(p)
		if err == nil {
			cfg := DefaultControllerConfig()
			if json.Unmarshal(data, &cfg) == nil {
				normalizeControllerConfig(&cfg)
				if cfg.LEDMode != ct.cfg.LEDMode || cfg.LEDColorName != ct.cfg.LEDColorName || cfg.LEDSpeed != ct.cfg.LEDSpeed {
					ct.forceHWSync = true
				}
				ct.cfg = cfg
				ct.lastConfigMod = st.ModTime()
			}
		}
	}
}

// EnsureControllerTrackerStarted launches the 8BitDo controller hardware poller and Fire Ring sync loop.
func EnsureControllerTrackerStarted() {
	globalControllerTracker.mu.Lock()
	if globalControllerTracker.started {
		globalControllerTracker.mu.Unlock()
		return
	}
	globalControllerTracker.started = true
	globalControllerTracker.cfg = LoadControllerConfig()
	globalControllerTracker.forceHWSync = true
	globalControllerTracker.mu.Unlock()

	go globalControllerTracker.runLoop()
}

// UpdateControllerRigPalette updates the live primary and secondary rig colors so the 8BitDo Fire Ring
// can mirror the active keyboard/rig palette when LEDMode == "sync_rig".
func UpdateControllerRigPalette(primary, secondary openrgb.Color) {
	if primary.R == 0 && primary.G == 0 && primary.B == 0 {
		return
	}
	globalControllerTracker.mu.Lock()
	globalControllerTracker.rigAccentColor = primary
	if secondary.R > 0 || secondary.G > 0 || secondary.B > 0 {
		globalControllerTracker.rigSecondary = secondary
	} else {
		globalControllerTracker.rigSecondary = openrgb.Color{
			R: primary.B,
			G: primary.R,
			B: primary.G,
		}
	}
	globalControllerTracker.mu.Unlock()
}

func (ct *controllerTracker) resolveTargetLEDColorLocked() (openrgb.Color, openrgb.Color) {
	if ct.cfg.LEDColorName == "rig" || ct.cfg.LEDMode == ControllerLEDSyncRig {
		return ct.rigAccentColor, ct.rigSecondary
	}
	if c, _, ok := isValidHexColor(ct.cfg.LEDColorName); ok {
		return c, openrgb.Color{R: c.R / 4, G: c.G / 4, B: c.B / 4}
	}
	if named, ok := exhaustNamedColors[ct.cfg.LEDColorName]; ok {
		c := named.RGB
		return c, openrgb.Color{R: c.R / 4, G: c.G / 4, B: c.B / 4}
	}
	return ct.rigAccentColor, ct.rigSecondary
}

// GetControllerStatus returns the live 8BitDo Ultimate 2 status.
func GetControllerStatus() ControllerStatus {
	EnsureControllerTrackerStarted()

	globalControllerTracker.mu.Lock()
	globalControllerTracker.reloadConfigLocked()
	st := globalControllerTracker.snapshotStatusLocked()
	globalControllerTracker.mu.Unlock()

	// If the shared state file from the hardware bridge owner (rgb-tray) is fresh, merge its hardware sync & input state
	if data, err := os.ReadFile(controllerLiveStateFilePath()); err == nil {
		var shared ControllerStatus
		if json.Unmarshal(data, &shared) == nil && time.Since(shared.UpdatedAt) < 4*time.Second {
			if shared.HardwareLEDSynced {
				st.HardwareLEDSynced = true
			}
			if !st.Connected && shared.Connected {
				shared.Config = st.Config
				return shared
			}
		}
	}
	return st
}

func (ct *controllerTracker) snapshotStatusLocked() ControllerStatus {
	fg, _ := ct.resolveTargetLEDColorLocked()
	if ct.cfg.LEDMode == ControllerLEDOff {
		fg = openrgb.Color{}
	}
	pidStr := ""
	if ct.activePID != 0 {
		pidStr = fmt.Sprintf("2DC8:%04X", ct.activePID)
	}
	inp := ct.input
	inp.LeftStickX = ct.smoothLX
	inp.LeftStickY = ct.smoothLY
	inp.RightStickX = ct.smoothRX
	inp.RightStickY = ct.smoothRY
	inp.LeftTrigger = ct.smoothLT
	inp.RightTrigger = ct.smoothRT
	inp.Active = !inp.LastInputAt.IsZero() && time.Since(inp.LastInputAt) < 4*time.Second

	evCopy := make([]ControllerButtonEvent, len(ct.recentEvents))
	copy(evCopy, ct.recentEvents)

	return ControllerStatus{
		Config:            ct.cfg,
		Connected:         ct.connected,
		ConnectionType:    ct.connType,
		DeviceName:        ct.deviceName,
		ActivePID:         pidStr,
		VendorHIDReady:    ct.vendorHIDReady,
		GamepadReady:      ct.gamepadReady,
		HardwareLEDSynced: ct.hwLEDSynced,
		ActiveLEDColorHex: fmt.Sprintf("#%02X%02X%02X", fg.R, fg.G, fg.B),
		ActiveLEDColorRGB: fg,
		ActiveGameTheme:   GetActiveGameTheme(),
		Input:             inp,
		RecentEvents:      evCopy,
		UpdatedAt:         time.Now(),
	}
}

// ConsumeControllerButtonEvents returns any new controller button press events with Seq > afterSeq.
func ConsumeControllerButtonEvents(afterSeq uint64) ([]ControllerButtonEvent, uint64) {
	EnsureControllerTrackerStarted()
	globalControllerTracker.mu.Lock()
	defer globalControllerTracker.mu.Unlock()

	maxSeq := afterSeq
	var out []ControllerButtonEvent
	for _, ev := range globalControllerTracker.recentEvents {
		if ev.Seq > afterSeq {
			out = append(out, ev)
			if ev.Seq > maxSeq {
				maxSeq = ev.Seq
			}
		}
	}
	return out, maxSeq
}

// ControllerButtonSpatialSpec maps each physical 8BitDo button to a keyboard matrix coordinate
// (6 rows x 21 cols) and its authentic physical/arcade color.
type controllerButtonSpec struct {
	Mask  uint16
	Name  string
	Row   float64
	Col   float64
	Hue   float64
	Color openrgb.Color
}

var controllerButtonSpecs = []controllerButtonSpec{
	// Right-side Action Diamond (A/B/X/Y with classic Xbox/8BitDo colors)
	{XInputBtnA, "A", 4.0, 14.5, 0.33, openrgb.Color{R: 0, G: 255, B: 60}},    // A = Emerald Green (bottom of right diamond)
	{XInputBtnB, "B", 3.0, 16.5, 0.00, openrgb.Color{R: 255, G: 25, B: 40}},   // B = Crimson Red (right of diamond)
	{XInputBtnX, "X", 3.0, 12.5, 0.58, openrgb.Color{R: 0, G: 160, B: 255}},   // X = Electric Blue (left of diamond)
	{XInputBtnY, "Y", 2.0, 14.5, 0.14, openrgb.Color{R: 255, G: 220, B: 0}},   // Y = Golden Yellow (top of diamond)
	// Left-side D-Pad Cross (WASD / Left Cluster)
	{XInputBtnDPadUp, "DPad-Up", 2.0, 3.5, 0.50, openrgb.Color{R: 0, G: 245, B: 255}},
	{XInputBtnDPadDown, "DPad-Down", 4.0, 3.5, 0.50, openrgb.Color{R: 0, G: 245, B: 255}},
	{XInputBtnDPadLeft, "DPad-Left", 3.0, 2.0, 0.50, openrgb.Color{R: 0, G: 245, B: 255}},
	{XInputBtnDPadRight, "DPad-Right", 3.0, 5.0, 0.50, openrgb.Color{R: 0, G: 245, B: 255}},
	// Shoulders & Thumbsticks
	{XInputBtnLeftShoulder, "LB", 0.5, 3.5, 0.48, openrgb.Color{R: 0, G: 255, B: 200}},
	{XInputBtnRightShoulder, "RB", 0.5, 16.5, 0.83, openrgb.Color{R: 255, G: 0, B: 220}},
	{XInputBtnLeftThumb, "L3", 3.0, 5.5, 0.52, openrgb.Color{R: 40, G: 220, B: 255}},
	{XInputBtnRightThumb, "R3", 3.5, 13.5, 0.80, openrgb.Color{R: 220, G: 60, B: 255}},
	// Center Menu Buttons
	{XInputBtnBack, "Select", 2.5, 8.5, 0.75, openrgb.Color{R: 180, G: 120, B: 255}},
	{XInputBtnStart, "Start", 2.5, 10.5, 0.08, openrgb.Color{R: 255, G: 180, B: 80}},
	{XInputBtnGuide, "Home", 1.5, 9.5, 0.55, openrgb.Color{R: 255, G: 255, B: 255}},
}

func (ct *controllerTracker) spawnKineticWaveLocked(w ControllerKineticWave) {
	if w.Duration <= 0 {
		w.Duration = 1.45
	}
	if w.Width <= 0 {
		w.Width = 2.2
	}
	if w.Wavelen <= 0 {
		w.Wavelen = 3.2
	}
	if w.Energy <= 0 {
		w.Energy = 1.0
	}
	ct.kineticWaves = append(ct.kineticWaves, w)
	if len(ct.kineticWaves) > 48 {
		ct.kineticWaves = ct.kineticWaves[len(ct.kineticWaves)-48:]
	}
}

func (ct *controllerTracker) updateInputLocked(mask uint16, lt, rt, lx, ly, rx, ry float64, now time.Time) {
	// Deadzone filtering on sticks and triggers
	cleanAxis := func(v, dz float64) float64 {
		if math.Abs(v) < dz {
			return 0
		}
		sign := 1.0
		if v < 0 {
			sign = -1.0
		}
		return sign * (math.Abs(v) - dz) / (1.0 - dz)
	}
	lx = cleanAxis(lx, 0.11)
	ly = cleanAxis(ly, 0.11)
	rx = cleanAxis(rx, 0.11)
	ry = cleanAxis(ry, 0.11)
	if lt < 0.04 {
		lt = 0
	}
	if rt < 0.04 {
		rt = 0
	}

	prevLX, prevLY := ct.smoothLX, ct.smoothLY
	prevRX, prevRY := ct.smoothRX, ct.smoothRY
	prevLT, prevRT := ct.smoothLT, ct.smoothRT

	// Smooth analog values so visual sweeps have zero jitter
	const stickAlpha = 0.38
	ct.smoothLX += (lx - ct.smoothLX) * stickAlpha
	ct.smoothLY += (ly - ct.smoothLY) * stickAlpha
	ct.smoothRX += (rx - ct.smoothRX) * stickAlpha
	ct.smoothRY += (ry - ct.smoothRY) * stickAlpha
	ct.smoothLT += (lt - ct.smoothLT) * 0.42
	ct.smoothRT += (rt - ct.smoothRT) * 0.42

	if math.Abs(ct.smoothLX) < 0.01 {
		ct.smoothLX = 0
	}
	if math.Abs(ct.smoothLY) < 0.01 {
		ct.smoothLY = 0
	}
	if math.Abs(ct.smoothRX) < 0.01 {
		ct.smoothRX = 0
	}
	if math.Abs(ct.smoothRY) < 0.01 {
		ct.smoothRY = 0
	}
	if ct.smoothLT < 0.01 {
		ct.smoothLT = 0
	}
	if ct.smoothRT < 0.01 {
		ct.smoothRT = 0
	}

	// Track instantaneous stick & trigger velocities for ephemeral kinetic wave launches
	dLX := ct.smoothLX - prevLX
	dLY := -(ct.smoothLY - prevLY) // Invert Y so Up on stick is negative row delta
	dRX := ct.smoothRX - prevRX
	dRY := -(ct.smoothRY - prevRY)
	dLT := ct.smoothLT - prevLT
	dRT := ct.smoothRT - prevRT

	ct.velLX = ct.velLX*0.62 + dLX*18.0
	ct.velLY = ct.velLY*0.62 + dLY*18.0
	ct.velRX = ct.velRX*0.62 + dRX*18.0
	ct.velRY = ct.velRY*0.62 + dRY*18.0
	ct.velLT = ct.velLT*0.60 + dLT*20.0
	ct.velRT = ct.velRT*0.60 + dRT*20.0

	gameTheme := GetActiveGameTheme()

	// Spawn directional bow-wake wave when Left Stick is flicked or swept rapidly
	lVelMag := math.Hypot(ct.velLX, ct.velLY)
	lMag := math.Hypot(ct.smoothLX, ct.smoothLY)
	if lVelMag > 1.05 && lMag > 0.22 && now.Sub(ct.lastLeftWaveAt) > 95*time.Millisecond {
		ct.lastLeftWaveAt = now
		ct.eventSeq++
		lsSig, ok := gameTheme.EventMap["LStick"]
		if !ok {
			lsSig = GameEventSignature{
				CrestColor: gameTheme.AmbientPalette[0],
				WakeColor:  gameTheme.AmbientPalette[1],
				Morphology: WaveMorphBowWake,
				Speed:      21.0,
				Wavelength: 3.1,
				Width:      2.2,
				Damping:    1.55,
			}
		}
		ct.spawnKineticWaveLocked(ControllerKineticWave{
			OriginRow:  2.7 - ct.smoothLY*1.6,
			OriginCol:  3.6 + ct.smoothLX*2.6,
			DirRow:     ct.velLY / lVelMag,
			DirCol:     ct.velLX / lVelMag,
			Morphology: lsSig.Morphology,
			Speed:      lsSig.Speed + math.Min(12.0, lVelMag*2.6),
			Width:      lsSig.Width,
			Energy:     math.Min(1.25, 0.55+lVelMag*0.22),
			Duration:   1.30,
			Wavelen:    lsSig.Wavelength,
			Damping:    lsSig.Damping,
			Color:      lsSig.CrestColor,
			TailColor:  lsSig.WakeColor,
			BornAt:     now,
		})
	}

	// Spawn directional bow-wake wave when Right Stick is flicked or swept rapidly
	rVelMag := math.Hypot(ct.velRX, ct.velRY)
	rMag := math.Hypot(ct.smoothRX, ct.smoothRY)
	if rVelMag > 1.05 && rMag > 0.22 && now.Sub(ct.lastRightWaveAt) > 95*time.Millisecond {
		ct.lastRightWaveAt = now
		ct.eventSeq++
		rsSig, ok := gameTheme.EventMap["RStick"]
		if !ok {
			rsSig = GameEventSignature{
				CrestColor: gameTheme.AmbientPalette[2],
				WakeColor:  gameTheme.AmbientPalette[1],
				Morphology: WaveMorphBowWake,
				Speed:      21.0,
				Wavelength: 3.1,
				Width:      2.2,
				Damping:    1.55,
			}
		}
		ct.spawnKineticWaveLocked(ControllerKineticWave{
			OriginRow:  3.0 - ct.smoothRY*1.6,
			OriginCol:  14.2 + ct.smoothRX*2.8,
			DirRow:     ct.velRY / rVelMag,
			DirCol:     ct.velRX / rVelMag,
			Morphology: rsSig.Morphology,
			Speed:      rsSig.Speed + math.Min(12.0, rVelMag*2.6),
			Width:      rsSig.Width,
			Energy:     math.Min(1.25, 0.55+rVelMag*0.22),
			Duration:   1.30,
			Wavelen:    rsSig.Wavelength,
			Damping:    rsSig.Damping,
			Color:      rsSig.CrestColor,
			TailColor:  rsSig.WakeColor,
			BornAt:     now,
		})
	}

	// Spawn inward tidal bore wave when Left Trigger (LT) is squeezed
	if ct.velLT > 0.90 && ct.smoothLT > 0.15 && now.Sub(ct.lastLTWaveAt) > 125*time.Millisecond {
		ct.lastLTWaveAt = now
		ct.eventSeq++
		ltSig, ok := gameTheme.EventMap["LT"]
		if !ok {
			ltSig = GameEventSignature{
				CrestColor: gameTheme.AmbientPalette[1],
				WakeColor:  gameTheme.AmbientPalette[0],
				Morphology: WaveMorphTidalBore,
				Speed:      22.0,
				Wavelength: 3.6,
				Width:      2.5,
				Damping:    1.50,
			}
		}
		ct.spawnKineticWaveLocked(ControllerKineticWave{
			OriginRow:  2.5,
			OriginCol:  0.0,
			DirRow:     0.0,
			DirCol:     1.0,
			Morphology: ltSig.Morphology,
			Speed:      ltSig.Speed + ct.smoothLT*8.0,
			Width:      ltSig.Width,
			Energy:     math.Min(1.30, 0.60+ct.smoothLT*0.50),
			Duration:   1.45,
			Wavelen:    ltSig.Wavelength,
			Damping:    ltSig.Damping,
			Color:      ltSig.CrestColor,
			TailColor:  ltSig.WakeColor,
			BornAt:     now,
		})
	}

	// Spawn inward tidal bore wave when Right Trigger (RT) is squeezed
	if ct.velRT > 0.90 && ct.smoothRT > 0.15 && now.Sub(ct.lastRTWaveAt) > 125*time.Millisecond {
		ct.lastRTWaveAt = now
		ct.eventSeq++
		rtSig, ok := gameTheme.EventMap["RT"]
		if !ok {
			rtSig = GameEventSignature{
				CrestColor: gameTheme.AmbientPalette[0],
				WakeColor:  gameTheme.AmbientPalette[2],
				Morphology: WaveMorphTidalBore,
				Speed:      23.0,
				Wavelength: 3.5,
				Width:      2.5,
				Damping:    1.50,
			}
		}
		ct.spawnKineticWaveLocked(ControllerKineticWave{
			OriginRow:  2.5,
			OriginCol:  20.0,
			DirRow:     0.0,
			DirCol:     -1.0,
			Morphology: rtSig.Morphology,
			Speed:      rtSig.Speed + ct.smoothRT*8.0,
			Width:      rtSig.Width,
			Energy:     math.Min(1.30, 0.60+ct.smoothRT*0.50),
			Duration:   1.45,
			Wavelen:    rtSig.Wavelength,
			Damping:    rtSig.Damping,
			Color:      rtSig.CrestColor,
			TailColor:  rtSig.WakeColor,
			BornAt:     now,
		})
	}

	newlyPressed := mask &^ ct.prevButtons
	ct.prevButtons = mask

	anyInput := mask != 0 || lt > 0.08 || rt > 0.08 ||
		math.Hypot(lx, ly) > 0.18 || math.Hypot(rx, ry) > 0.18

	var heldNames []string
	for _, spec := range controllerButtonSpecs {
		if (mask & spec.Mask) != 0 {
			heldNames = append(heldNames, spec.Name)
		}
		if (newlyPressed & spec.Mask) != 0 {
			ct.eventSeq++
			btnSig, hasSig := gameTheme.EventMap[spec.Name]
			if !hasSig {
				btnSig = GameEventSignature{
					EventName:  spec.Name,
					CrestColor: spec.Color,
					WakeColor:  gameTheme.AmbientPalette[1],
					Morphology: WaveMorphRadialRing,
					Speed:      18.5,
					Wavelength: 2.65,
					Width:      2.2,
					Damping:    1.55,
				}
			}
			ct.recentEvents = append(ct.recentEvents, ControllerButtonEvent{
				Seq:        ct.eventSeq,
				Button:     spec.Name,
				Row:        spec.Row,
				Col:        spec.Col,
				Hue:        spec.Hue,
				Color:      btnSig.CrestColor,
				WakeColor:  btnSig.WakeColor,
				Morphology: btnSig.Morphology,
				At:         now,
			})
			ct.spawnKineticWaveLocked(ControllerKineticWave{
				OriginRow:  spec.Row,
				OriginCol:  spec.Col,
				Morphology: btnSig.Morphology,
				Speed:      btnSig.Speed,
				Width:      btnSig.Width,
				Energy:     1.10,
				Duration:   1.45,
				Wavelen:    btnSig.Wavelength,
				Damping:    btnSig.Damping,
				Color:      btnSig.CrestColor,
				TailColor:  btnSig.WakeColor,
				BornAt:     now,
			})
		}
	}
	if len(ct.recentEvents) > 32 {
		ct.recentEvents = ct.recentEvents[len(ct.recentEvents)-32:]
	}

	// Prune fully decayed kinetic waves (> 2.4s old)
	activeWaves := ct.kineticWaves[:0]
	for _, w := range ct.kineticWaves {
		if now.Sub(w.BornAt) < 2400*time.Millisecond {
			activeWaves = append(activeWaves, w)
		}
	}
	ct.kineticWaves = activeWaves

	ct.input.ButtonsMask = mask
	ct.input.ButtonNames = heldNames
	ct.input.LeftTrigger = lt
	ct.input.RightTrigger = rt
	ct.input.LeftStickX = lx
	ct.input.LeftStickY = ly
	ct.input.RightStickX = rx
	ct.input.RightStickY = ry
	if anyInput {
		ct.input.LastInputAt = now
		ct.input.Active = true
		if ct.cfg.WakeOnInput && ct.cfg.InfluenceMode != ControllerInfluenceOff {
			NoteUserActivity()
		}
	} else {
		ct.input.Active = !ct.input.LastInputAt.IsZero() && now.Sub(ct.input.LastInputAt) < 4*time.Second
	}
}

// ApplyControllerOverlayToZone sculpts ephemeral 8BitDo controller kinetic waves, directional
// bow wakes, trigger surf bores, and multi-ring harmonic ripples onto any active lighting effect
// across Keyboard (zone 16), Mouse (5..7), RAM (0..3), and Fans/Exhaust (8, 10..12).
// When the controller is idle, its overlay contribution decays completely to 0.0 so the underlying
// theme breathes untouched.
func ApplyControllerOverlayToZone(zi int, rawColors []openrgb.Color) []openrgb.Color {
	if len(rawColors) == 0 {
		return rawColors
	}
	globalControllerTracker.mu.Lock()
	cfg := globalControllerTracker.cfg
	if cfg.InfluenceMode != ControllerInfluenceOverlay && cfg.InfluenceMode != ControllerInfluenceDedicated {
		globalControllerTracker.mu.Unlock()
		return rawColors
	}
	now := time.Now()
	idleDur := time.Duration(999 * time.Hour)
	if !globalControllerTracker.input.LastInputAt.IsZero() {
		idleDur = now.Sub(globalControllerTracker.input.LastInputAt)
	}
	if idleDur > 2600*time.Millisecond && len(globalControllerTracker.kineticWaves) == 0 {
		globalControllerTracker.mu.Unlock()
		return rawColors
	}
	lx := globalControllerTracker.smoothLX
	ly := globalControllerTracker.smoothLY
	rx := globalControllerTracker.smoothRX
	ry := globalControllerTracker.smoothRY
	lt := globalControllerTracker.smoothLT
	rt := globalControllerTracker.smoothRT
	vLX := globalControllerTracker.velLX
	vLY := globalControllerTracker.velLY
	vRX := globalControllerTracker.velRX
	vRY := globalControllerTracker.velRY
	waves := append([]ControllerKineticWave(nil), globalControllerTracker.kineticWaves...)
	mix := float64(cfg.InfluencePct) / 100.0
	globalControllerTracker.mu.Unlock()

	lMag := math.Min(1.0, math.Hypot(lx, ly))
	rMag := math.Min(1.0, math.Hypot(rx, ry))
	lVel := math.Min(1.5, math.Hypot(vLX, vLY))
	rVel := math.Min(1.5, math.Hypot(vRX, vRY))
	if lMag < 0.02 && rMag < 0.02 && lt < 0.02 && rt < 0.02 && len(waves) == 0 {
		return rawColors
	}

	out := make([]openrgb.Color, len(rawColors))
	copy(out, rawColors)

	// Ephemeral screen/luminous wave blend: lifts dark keys with luminous wave crests while
	// refracting and boosting lit keys without muddying their hue.
	blendWave := func(base openrgb.Color, crest openrgb.Color, weight float64) openrgb.Color {
		if weight <= 0.004 {
			return base
		}
		if weight > 1.0 {
			weight = 1.0
		}
		// Screen-blend component + additive specular shimmer at peak wave crest
		bR, bG, bB := float64(base.R)/255.0, float64(base.G)/255.0, float64(base.B)/255.0
		cR, cG, cB := float64(crest.R)/255.0, float64(crest.G)/255.0, float64(crest.B)/255.0
		scrR := 1.0 - (1.0-bR)*(1.0-cR*weight)
		scrG := 1.0 - (1.0-bG)*(1.0-cG*weight)
		scrB := 1.0 - (1.0-bB)*(1.0-cB*weight)
		lerpR := bR*(1.0-weight*0.72) + cR*weight*0.72
		lerpG := bG*(1.0-weight*0.72) + cG*weight*0.72
		lerpB := bB*(1.0-weight*0.72) + cB*weight*0.72
		spec := math.Pow(weight, 2.4) * 0.28
		r := (scrR*0.62 + lerpR*0.38 + spec) * 255.0
		g := (scrG*0.62 + lerpG*0.38 + spec) * 255.0
		b := (scrB*0.62 + lerpB*0.38 + spec) * 255.0
		return openrgb.Color{
			R: uint8(math.Min(255, math.Max(0, math.Round(r)))),
			G: uint8(math.Min(255, math.Max(0, math.Round(g)))),
			B: uint8(math.Min(255, math.Max(0, math.Round(b)))),
		}
	}

	evalWaveAt := func(rf, cf float64, w ControllerKineticWave, age float64) (openrgb.Color, float64) {
		life := age / w.Duration
		if life < 0 || life >= 1.0 {
			return openrgb.Color{}, 0
		}
		damp := w.Damping
		if damp < 1.1 {
			damp = 1.55
		}
		// Smooth ephemeral envelope: fast attack, long silky cosine-squared decay into nothing
		env := math.Sin(math.Min(1.0, life*5.5)*(math.Pi*0.5)) * math.Pow(1.0-life, damp) * w.Energy
		if env <= 0.01 {
			return openrgb.Color{}, 0
		}

		dr := (rf - w.OriginRow) * 1.35
		dc := cf - w.OriginCol
		front := age * w.Speed

		mixWaveColor := func(tailMix float64) openrgb.Color {
			if tailMix < 0 {
				tailMix = 0
			} else if tailMix > 1.0 {
				tailMix = 1.0
			}
			return openrgb.Color{
				R: uint8(math.Round(float64(w.Color.R)*(1.0-tailMix) + float64(w.TailColor.R)*tailMix)),
				G: uint8(math.Round(float64(w.Color.G)*(1.0-tailMix) + float64(w.TailColor.G)*tailMix)),
				B: uint8(math.Round(float64(w.Color.B)*(1.0-tailMix) + float64(w.TailColor.B)*tailMix)),
			}
		}

		switch w.Morphology {
		case WaveMorphSpiral:
			dist := math.Hypot(dc, dr)
			delta := dist - front
			if delta > w.Width*0.95 || delta < -w.Wavelen*2.1 {
				return openrgb.Color{}, 0
			}
			theta := math.Atan2(dr, dc)
			gaussian := math.Exp(-(delta * delta) / (2.0 * w.Width * w.Width * 0.60))
			// Spiral phase twists by 2*theta as the radial crest expands
			osc := 0.5 + 0.5*math.Cos((delta/w.Wavelen)*2.0*math.Pi+theta*2.0)
			amp := env * gaussian * (0.32 + 0.68*osc)
			return mixWaveColor(-delta / (w.Wavelen * 1.6)), amp

		case WaveMorphDiamond:
			// Sharp octagonal/Manhattan shockfront (signature for DOOM/CS2/B-button)
			manh := (math.Abs(dc) + math.Abs(dr))*0.78 + math.Hypot(dc, dr)*0.28
			delta := manh - front
			if delta > w.Width*0.85 || delta < -w.Wavelen*1.85 {
				return openrgb.Color{}, 0
			}
			gaussian := math.Exp(-(delta * delta) / (2.0 * w.Width * w.Width * 0.52))
			osc := 0.5 + 0.5*math.Cos((delta/w.Wavelen)*2.0*math.Pi)
			amp := env * gaussian * (0.38 + 0.62*osc)
			return mixWaveColor(-delta / (w.Wavelen * 1.5)), amp

		case WaveMorphCrossBeam:
			// Orthogonal planar wave beams firing along the event's row & column axes
			axisDist := math.Min(math.Abs(dc)*0.85, math.Abs(dr))
			radDist := math.Hypot(dc, dr)
			delta := radDist - front
			if axisDist > 2.4 || delta > w.Width*1.0 || delta < -w.Wavelen*2.2 {
				return openrgb.Color{}, 0
			}
			beamEnv := math.Exp(-(axisDist * axisDist) / 2.2)
			longEnv := math.Exp(-(delta * delta) / (2.0 * w.Width * w.Width * 0.70))
			osc := 0.5 + 0.5*math.Cos((delta/w.Wavelen)*2.0*math.Pi)
			amp := env * beamEnv * longEnv * (0.40 + 0.60*osc)
			return mixWaveColor(-delta / (w.Wavelen * 1.7)), amp

		case WaveMorphBowWake, WaveMorphTidalBore:
			if w.DirCol != 0 || w.DirRow != 0 {
				along := dc*w.DirCol + dr*w.DirRow
				perp := -dc*w.DirRow + dr*w.DirCol
				curvature := 0.085
				latSpread := 28.0
				if w.Morphology == WaveMorphTidalBore {
					curvature = 0.025 // Full-width tidal surf bore
					latSpread = 75.0
				}
				curvedFront := front - curvature*perp*perp
				delta := along - curvedFront
				if delta > w.Width*0.95 || delta < -w.Wavelen*2.2 || math.Abs(perp) > 12.0 {
					return openrgb.Color{}, 0
				}
				latFalloff := math.Exp(-(perp * perp) / latSpread)
				longFalloff := math.Exp(-(delta * delta) / (2.0 * w.Width * w.Width * 0.68))
				osc := 0.5 + 0.5*math.Cos((delta/w.Wavelen)*2.0*math.Pi)
				amp := env * latFalloff * longFalloff * (0.38 + 0.62*osc)
				return mixWaveColor((-delta + w.Width*0.3) / (w.Wavelen * 1.6)), amp
			}
		}

		// Default: Isotropic multi-crest radial wave (Pond ripple with primary crest + trailing harmonic wake)
		dist := math.Hypot(dc, dr)
		delta := dist - front
		if delta > w.Width*0.85 || delta < -w.Wavelen*1.85 {
			return openrgb.Color{}, 0
		}
		gaussian := math.Exp(-(delta * delta) / (2.0 * w.Width * w.Width * 0.55))
		osc := 0.5 + 0.5*math.Cos((delta/w.Wavelen)*2.0*math.Pi)
		amp := env * gaussian * (0.35 + 0.65*osc)
		return mixWaveColor(-delta / (w.Wavelen * 1.5)), amp
	}

	tSec := float64(now.UnixNano()) * 1e-9
	gTheme := GetActiveGameTheme()
	lSig, hasLSig := gTheme.EventMap["LStick"]
	rSig, hasRSig := gTheme.EventMap["RStick"]
	ltSig, hasLTSig := gTheme.EventMap["LT"]
	rtSig, hasRTSig := gTheme.EventMap["RT"]
	if !hasLSig {
		lSig = GameEventSignature{CrestColor: openrgb.Color{R: 0, G: 245, B: 255}, WakeColor: openrgb.Color{R: 25, G: 115, B: 255}}
	}
	if !hasRSig {
		rSig = GameEventSignature{CrestColor: openrgb.Color{R: 255, G: 35, B: 215}, WakeColor: openrgb.Color{R: 135, G: 0, B: 255}}
	}
	if !hasLTSig {
		ltSig = GameEventSignature{CrestColor: openrgb.Color{R: 255, G: 165, B: 15}, WakeColor: openrgb.Color{R: 255, G: 40, B: 100}}
	}
	if !hasRTSig {
		rtSig = GameEventSignature{CrestColor: openrgb.Color{R: 255, G: 55, B: 15}, WakeColor: openrgb.Color{R: 255, G: 185, B: 0}}
	}
	lerpRGB := func(a, b openrgb.Color, t float64) openrgb.Color {
		return openrgb.Color{
			R: uint8(math.Round(float64(a.R)*(1.0-t) + float64(b.R)*t)),
			G: uint8(math.Round(float64(a.G)*(1.0-t) + float64(b.G)*t)),
			B: uint8(math.Round(float64(a.B)*(1.0-t) + float64(b.B)*t)),
		}
	}

	if zi == openrgb.KeyboardZone && len(out) >= 126 {
		lCenterCol := 4.5 + lx*4.5
		lCenterRow := 2.8 - ly*2.2
		rCenterCol := 15.5 + rx*4.5
		rCenterRow := 2.8 - ry*2.2

		for row := 0; row < 6; row++ {
			rf := float64(row)
			for col := 0; col < 21; col++ {
				idx := row*21 + col
				c := out[idx]
				cf := float64(col)

				// 1. Traveling ephemeral kinetic waves (button ripples, stick flick wakes, trigger surf bores)
				for i := range waves {
					age := now.Sub(waves[i].BornAt).Seconds()
					wCol, amp := evalWaveAt(rf, cf, waves[i], age)
					if amp > 0.01 {
						c = blendWave(c, wCol, amp*mix)
					}
				}

				// 2. Live Left Stick ephemeral ripple train (rippling concentric wave rings in the game's LStick signature)
				if lMag > 0.06 {
					dx := (cf - lCenterCol) * 0.82
					dy := rf - lCenterRow
					dist := math.Hypot(dx, dy)
					if dist < 6.8 {
						ripple := 0.5 + 0.5*math.Sin(dist*2.3-tSec*11.5)
						env := math.Pow(1.0-dist/6.8, 1.7) * lMag * (0.35 + 0.65*ripple) * (0.65 + 0.35*math.Min(1.0, lVel))
						wCol := lerpRGB(lSig.WakeColor, lSig.CrestColor, ripple)
						c = blendWave(c, wCol, env*mix*0.78)
					}
				}

				// 3. Live Right Stick ephemeral ripple train (in the game's RStick signature)
				if rMag > 0.06 {
					dx := (cf - rCenterCol) * 0.82
					dy := rf - rCenterRow
					dist := math.Hypot(dx, dy)
					if dist < 6.8 {
						ripple := 0.5 + 0.5*math.Sin(dist*2.3-tSec*11.5)
						env := math.Pow(1.0-dist/6.8, 1.7) * rMag * (0.35 + 0.65*ripple) * (0.65 + 0.35*math.Min(1.0, rVel))
						wCol := lerpRGB(rSig.WakeColor, rSig.CrestColor, ripple)
						c = blendWave(c, wCol, env*mix*0.78)
					}
				}

				// 4. Held LT / RT undulating plasma wave across the board (in the game's LT/RT signature)
				if lt > 0.05 {
					reach := lt * 14.0
					if cf <= reach+2.5 {
						surf := 0.5 + 0.5*math.Sin(cf*1.15-tSec*14.0+rf*0.7)
						crestDist := math.Abs(cf - reach)
						crestBoost := math.Max(0, 1.0-crestDist/2.4)
						rowFall := math.Exp(-rf * 0.24)
						w := (0.28*surf + 0.72*crestBoost) * lt * rowFall * mix
						wCol := lerpRGB(ltSig.WakeColor, ltSig.CrestColor, crestBoost)
						c = blendWave(c, wCol, w*0.85)
					}
				}
				if rt > 0.05 {
					reach := rt * 14.0
					distRight := 20.0 - cf
					if distRight <= reach+2.5 {
						surf := 0.5 + 0.5*math.Sin(distRight*1.15-tSec*14.0+rf*0.7)
						crestDist := math.Abs(distRight - reach)
						crestBoost := math.Max(0, 1.0-crestDist/2.4)
						rowFall := math.Exp(-rf * 0.24)
						w := (0.28*surf + 0.72*crestBoost) * rt * rowFall * mix
						wCol := lerpRGB(rtSig.WakeColor, rtSig.CrestColor, crestBoost)
						c = blendWave(c, wCol, w*0.85)
					}
				}

				out[idx] = c
			}
		}
		return out
	}

	// Peripheral Zones (Mouse 5..7, RAM 0..3, GPU 4, Exhaust/Fans 8, 10..12):
	// Propagate the same traveling kinetic waves across the spatial coordinates of the mouse underglow, RAM sticks, and fans
	n := len(out)
	for i := 0; i < n; i++ {
		c := out[i]
		// Map peripheral LED index into the 21x6 virtual wave coordinate space so waves roll seamlessly off the keyboard onto the mouse, RAM, and vents
		u := float64(i) / float64(max(1, n-1))
		virtCol := u * 20.0
		virtRow := 2.5
		switch {
		case zi >= 5 && zi <= 7: // Mouse is right of the keyboard
			virtCol = 15.0 + u*5.0
			virtRow = 2.0 + u*3.0
		case zi == 8: // Left Rear Exhaust
			virtCol = u * 9.5
			virtRow = 0.0
		case zi == 10: // Right Rear Exhaust
			virtCol = 10.5 + u*9.5
			virtRow = 0.0
		case zi <= 3: // RAM sticks 0..3
			virtCol = float64(zi)*5.0 + u*4.0
			virtRow = 0.5
		}

		for wIdx := range waves {
			age := now.Sub(waves[wIdx].BornAt).Seconds()
			wCol, amp := evalWaveAt(virtRow, virtCol, waves[wIdx], age)
			if amp > 0.01 {
				c = blendWave(c, wCol, amp*mix*0.90)
			}
		}

		trigMax := math.Max(lt, rt)
		if trigMax > 0.05 {
			surf := 0.5 + 0.5*math.Sin(u*4.5-tSec*13.0+float64(zi)*0.8)
			wCol := openrgb.Color{
				R: 255,
				G: uint8(math.Round(55.0 + 135.0*surf)),
				B: uint8(math.Round(35.0 * (1.0 - surf))),
			}
			c = blendWave(c, wCol, trigMax*(0.35+0.55*surf)*mix)
		}
		out[i] = c
	}
	return out
}

// GetControllerExhaustOverride returns an immediate afterburner override color and blend weight (0..1)
// for the rear exhaust vents (048d:8911) when the user pulls LT/RT triggers or presses A/B/X/Y.
func GetControllerExhaustOverride() (openrgb.Color, float64, bool) {
	globalControllerTracker.mu.Lock()
	defer globalControllerTracker.mu.Unlock()

	if !globalControllerTracker.cfg.ExhaustBoost || globalControllerTracker.cfg.InfluenceMode == ControllerInfluenceOff || globalControllerTracker.cfg.InfluenceMode == ControllerInfluenceWakeOnly {
		return openrgb.Color{}, 0, false
	}
	lt := globalControllerTracker.smoothLT
	rt := globalControllerTracker.smoothRT
	trig := math.Max(lt, rt)

	var btnCol openrgb.Color
	btnWeight := 0.0
	now := time.Now()
	for i := len(globalControllerTracker.recentEvents) - 1; i >= 0; i-- {
		ev := globalControllerTracker.recentEvents[i]
		age := now.Sub(ev.At).Seconds()
		if age >= 0 && age < 0.35 {
			btnCol = ev.Color
			btnWeight = (1.0 - age/0.35) * 0.85
			break
		}
	}

	if trig < 0.05 && btnWeight < 0.05 {
		return openrgb.Color{}, 0, false
	}

	// Trigger pull ramps exhaust from Amber-Orange to Nitro Crimson Red
	trigCol := openrgb.Color{
		R: 255,
		G: uint8(math.Round(160.0 * (1.0 - trig*0.85))),
		B: 0,
	}
	if btnWeight > trig {
		return btnCol, btnWeight, true
	}
	return trigCol, math.Min(1.0, trig*0.95), true
}

// ---------------------------------------------------------------------------
// 8BitDo Ultimate 2 64-byte Vendor HID Protocol (UsagePage 0xFFA0, Usage 0x0001)
// Reverse-engineered from 8BitDoAdvance.dll:
//   - _writeUltimate2dynamic@1596  (0x10437720)
//   - _writeUltimate2hotwheel@1596 (0x10437A00)
//   - _writeUltimate2single@1596   (0x10437CF0)
//   - _writeUltimate2theme@1596    (0x10438370)
//   - CRC16-IBM/ANSI table [0x0000, 0xA001] at 0x1040EFC0
// ---------------------------------------------------------------------------

const (
	u2StructTotalSize  uint16 = 0x0638
	u2EnableModifyFlag uint32 = 0x20200911
)

func crc16IBM8BitDo(data []byte) uint16 {
	crc := uint16(0xFFFF)
	for _, b := range data {
		cur := b
		for bit := 0; bit < 8; bit++ {
			if ((crc ^ uint16(cur)) & 1) != 0 {
				crc = (crc >> 1) ^ 0xA001
			} else {
				crc >>= 1
			}
			cur >>= 1
		}
	}
	return crc
}

func packRGB24(c openrgb.Color) uint32 {
	return (uint32(c.R) << 16) | (uint32(c.G) << 8) | uint32(c.B)
}

func putU16LE(b []byte, v uint16) {
	b[0] = byte(v)
	b[1] = byte(v >> 8)
}

func putU32LE(b []byte, v uint32) {
	b[0] = byte(v)
	b[1] = byte(v >> 8)
	b[2] = byte(v >> 16)
	b[3] = byte(v >> 24)
}

// build8BitDoFramedPacket builds a 64-byte HID Output Report for UsagePage 0xFFA0
// matching 0x1040D290 in 8BitDoAdvance.dll.
// Note: use81Header is true for PID 0x6012 / 0x600F / 0x6009, and false (length-prefixed)
// for PID 0x6013 / 0x310B. We can support both or auto-select by PID.
func build8BitDoFramedPacket(pid uint16, inner []byte) []byte {
	pkt := make([]byte, 64)
	n := len(inner)
	if n > 0x3D {
		n = 0x3D
	}
	use81 := pid == ProductIDUltimate2USB || pid == ProductIDUltimate2BT || pid == ProductIDPro3
	if use81 {
		pkt[0] = 0x81
		pkt[1] = 0x04
		copy(pkt[2:], inner[:n])
	} else {
		pkt[0] = byte(n + 1)
		pkt[1] = 0x04
		copy(pkt[2:], inner[:n])
	}
	return pkt
}

// buildUltimate2ChunkPacket builds a 16-byte header + payload chunk packet
// matching 0x10408BD0 in 8BitDoAdvance.dll.
func buildUltimate2ChunkPacket(pid uint16, cmdLo, cmdHi uint16, structOffset, totalSize uint16, payload []byte) []byte {
	chunkLen := len(payload)
	if chunkLen > 0x2D {
		chunkLen = 0x2D
	}
	inner := make([]byte, 16+chunkLen)
	putU16LE(inner[0:2], cmdLo)
	putU16LE(inner[2:4], cmdHi)
	crc := uint16(0)
	if chunkLen > 0 {
		copy(inner[16:], payload[:chunkLen])
		crc = crc16IBM8BitDo(payload[:chunkLen])
	}
	putU16LE(inner[4:6], uint16(chunkLen))
	putU16LE(inner[6:8], crc)
	putU32LE(inner[8:12], uint32(totalSize))
	putU32LE(inner[12:16], uint32(structOffset))
	return build8BitDoFramedPacket(pid, inner)
}

// buildUltimate2ShortCmd builds a 16-byte command packet (such as commit 0x0006/0x0123 or mode switch)
// matching 0x10409150 in 8BitDoAdvance.dll.
func buildUltimate2ShortCmd(pid uint16, cmdLo, cmdHi uint16) []byte {
	inner := make([]byte, 16)
	putU16LE(inner[0:2], cmdLo)
	putU16LE(inner[2:4], cmdHi)
	return build8BitDoFramedPacket(pid, inner)
}

// buildUltimate2ThemeSelectPacket builds the active LED theme selection packet (cmd 0x0040)
// matching 0x10438370 -> 0x104089A0 in 8BitDoAdvance.dll.
// themeVal: 0 = Off, 1 = Light-tracing (Dynamic), 2 = Fire Ring (Hotwheel), 3 = Single/Ring
func buildUltimate2ThemeSelectPacket(pid uint16, themeVal uint16) []byte {
	inner := make([]byte, 16)
	putU16LE(inner[0:2], 0x0040)
	putU16LE(inner[2:4], themeVal)
	return build8BitDoFramedPacket(pid, inner)
}

// buildUltimate2DynamicPackets builds the packets to write dynamic_theme (Light-tracing)
// for a profile slot (1..3) and commit to flash/RAM (0x0006, 0x0123).
func buildUltimate2DynamicPackets(pid uint16, slot int, fg, bg openrgb.Color) [][]byte {
	payload := make([]byte, 12)
	putU32LE(payload[0:4], u2EnableModifyFlag)
	putU32LE(payload[4:8], packRGB24(fg))
	putU32LE(payload[8:12], packRGB24(bg))
	offset := uint16(0x04B8 + slot*12)
	return [][]byte{
		buildUltimate2ChunkPacket(pid, 0x0001, 0x0000, offset, u2StructTotalSize, payload),
		buildUltimate2ShortCmd(pid, 0x0006, 0x0123),
	}
}

// buildUltimate2HotwheelPackets builds the packets to write hotwheel_theme (Fire Ring)
// for a profile slot (1..3) and commit (0x0006, 0x0123).
func buildUltimate2HotwheelPackets(pid uint16, slot int, fg, bg openrgb.Color, speed int) [][]byte {
	if speed < 1 {
		speed = 1
	} else if speed > 5 {
		speed = 5
	}
	payload := make([]byte, 16)
	putU32LE(payload[0:4], u2EnableModifyFlag)
	putU32LE(payload[4:8], packRGB24(fg))
	putU32LE(payload[8:12], packRGB24(bg))
	payload[12] = byte(speed)
	offset := uint16(0x04DC + slot*16)
	return [][]byte{
		buildUltimate2ChunkPacket(pid, 0x0001, 0x0000, offset, u2StructTotalSize, payload),
		buildUltimate2ShortCmd(pid, 0x0006, 0x0123),
	}
}

// buildUltimate2SinglePackets builds the 3 chunk packets + commit packet to write single_theme
// (24 per-LED RGB colors around the Left and Right joystick Fire Rings) for a profile slot (1..3).
func buildUltimate2SinglePackets(pid uint16, slot int, ringColors [24]openrgb.Color) [][]byte {
	payload := make([]byte, 100)
	putU32LE(payload[0:4], u2EnableModifyFlag)
	for i := 0; i < 24; i++ {
		putU32LE(payload[4+i*4:8+i*4], packRGB24(ringColors[i]))
	}
	baseOffset := uint16(0x050C + slot*100)
	// Split 100 bytes into 45 + 45 + 10 byte chunks exactly as _writeUltimate2single@1596 does
	return [][]byte{
		buildUltimate2ChunkPacket(pid, 0x0001, 0x0000, baseOffset, u2StructTotalSize, payload[0:45]),
		buildUltimate2ChunkPacket(pid, 0x0001, 0x0000, baseOffset+45, u2StructTotalSize, payload[45:90]),
		buildUltimate2ChunkPacket(pid, 0x0001, 0x0000, baseOffset+90, u2StructTotalSize, payload[90:100]),
		buildUltimate2ShortCmd(pid, 0x0006, 0x0123),
	}
}

// FormatControllerSummary returns a concise human-readable summary for the tray menu and CLI.
func FormatControllerSummary(st ControllerStatus) string {
	conn := "Standby"
	if st.Connected {
		conn = st.ConnectionType
	}
	inf := "Off"
	switch st.Config.InfluenceMode {
	case ControllerInfluenceOverlay:
		inf = fmt.Sprintf("Waves %d%%", st.Config.InfluencePct)
	case ControllerInfluenceDedicated:
		inf = "Fluid HUD"
	case ControllerInfluenceWakeOnly:
		inf = "Wake Only"
	}
	led := strings.ToUpper(st.Config.LEDMode)
	gameLabel := "Default"
	if st.ActiveGameTheme.GameName != "" {
		gameLabel = fmt.Sprintf("%s (%s)", st.ActiveGameTheme.GameName, st.ActiveGameTheme.Archetype)
	}
	return fmt.Sprintf("%s | Rig: %s [%s] | Fire Ring: %s", conn, inf, gameLabel, led)
}

// SimulateControllerEvent triggers an ephemeral kinetic wave for the specified event name
// ("A", "B", "X", "Y", "LB", "RB", "LT", "RT", "LStick", "RStick", "DPad-Up", etc.)
// using the currently active game's bespoke generative wave signature.
func SimulateControllerEvent(eventName string) (GameEventSignature, bool) {
	EnsureControllerTrackerStarted()
	globalControllerTracker.mu.Lock()
	defer globalControllerTracker.mu.Unlock()

	theme := GetActiveGameTheme()
	var matchedKey string
	var sig GameEventSignature
	found := false
	for k, v := range theme.EventMap {
		if strings.EqualFold(k, strings.TrimSpace(eventName)) {
			matchedKey = k
			sig = v
			found = true
			break
		}
	}
	if !found {
		return GameEventSignature{}, false
	}

	now := time.Now()
	globalControllerTracker.eventSeq++
	globalControllerTracker.input.LastInputAt = now
	globalControllerTracker.input.Active = true

	origRow, origCol := 3.0, 10.0
	for _, spec := range controllerButtonSpecs {
		if strings.EqualFold(spec.Name, matchedKey) {
			origRow = spec.Row
			origCol = spec.Col
			break
		}
	}
	dirRow, dirCol := 0.0, 0.0
	switch matchedKey {
	case "LT":
		origRow, origCol = 2.5, 0.0
		dirCol = 1.0
	case "RT":
		origRow, origCol = 2.5, 20.0
		dirCol = -1.0
	case "LStick":
		origRow, origCol = 2.7, 3.6
		dirRow, dirCol = -0.35, 0.93
	case "RStick":
		origRow, origCol = 3.0, 14.2
		dirRow, dirCol = -0.35, -0.93
	}

	globalControllerTracker.recentEvents = append(globalControllerTracker.recentEvents, ControllerButtonEvent{
		Seq:        globalControllerTracker.eventSeq,
		Button:     matchedKey,
		Row:        origRow,
		Col:        origCol,
		Color:      sig.CrestColor,
		WakeColor:  sig.WakeColor,
		Morphology: sig.Morphology,
		At:         now,
	})
	if len(globalControllerTracker.recentEvents) > 32 {
		globalControllerTracker.recentEvents = globalControllerTracker.recentEvents[len(globalControllerTracker.recentEvents)-32:]
	}

	globalControllerTracker.spawnKineticWaveLocked(ControllerKineticWave{
		OriginRow:  origRow,
		OriginCol:  origCol,
		DirRow:     dirRow,
		DirCol:     dirCol,
		Morphology: sig.Morphology,
		Speed:      sig.Speed,
		Width:      sig.Width,
		Energy:     1.15,
		Duration:   1.45,
		Wavelen:    sig.Wavelength,
		Damping:    sig.Damping,
		Color:      sig.CrestColor,
		TailColor:  sig.WakeColor,
		BornAt:     now,
	})
	if globalControllerTracker.cfg.WakeOnInput && globalControllerTracker.cfg.InfluenceMode != ControllerInfluenceOff {
		NoteUserActivity()
	}
	return sig, true
}
