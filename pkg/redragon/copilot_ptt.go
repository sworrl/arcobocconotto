package redragon

import (
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"math"
	"net"
	"os"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"syscall"
	"time"

	"arcobocconotto/pkg/openrgb"
)

var stalwartSettingsPath = os.Getenv("STALWART_SETTINGS_PATH")

const (
	// Clevo X580WNT-G Physical Copilot / Nebula Companion PTT Key
	// Located on Row 5, Col 11 (between Right Alt 0xAA and Right Ctrl 0xAC/0xAD)
	CopilotRow       = 5
	CopilotCol       = 11
	CopilotMatrixIdx = CopilotRow*21 + CopilotCol                             // 116
	CopilotITELedID  = byte(((CopilotRow & 0x07) << 5) | (CopilotCol & 0x1F)) // 0xAB

	copilotReleaseFadeDuration = 420 * time.Millisecond
	copilotShortPressDuration  = 480 * time.Millisecond
	copilotLaunchBurstDuration = 750 * time.Millisecond

	stalwartLiveStatePath = "/tmp/stalwart-chat-state.json"
	stalwartSocketPath    = "/tmp/stalwart-companion.sock"

	copilotServiceStateUDPAddr   = "127.0.0.1:47833"
	copilotServiceControlUDPAddr = "127.0.0.1:47832"
	stalwartWindowsUDPAddr       = "127.0.0.1:47831"
)

// Controller identifiers indicating who is in charge of the physical Copilot key.
const (
	ControllerAuto           = "auto"
	ControllerCopilotService = "copilot_service"
	ControllerStalwart       = "stalwart"

	ColorSchemeAuto   = "auto"
	ColorSchemePrism  = "prism"
	ColorSchemeCustom = "custom"
)

// CopilotWheelSlotPalette defines the signature colors for each slot of the
// Windows Copilot Key Service (Liquid Glass Wheel):
//   - Slot 0: Google Gemini (Sky Cyan #38BDF8 + Royal Blue #3B82F6, LightBar ID 5)
//   - Slot 1: Antigravity (Neon Emerald #10B981 + Liquid Teal #2DD4BF, LightBar ID 4)
//   - Slot 2: Antigravity IDE (Orchid Violet #C084FC + Neon Fuchsia #E879F9, LightBar ID 7)
type CopilotWheelSlotPalette struct {
	Index        int
	Title        string
	Primary      openrgb.Color
	PrimaryHex   string
	Secondary    openrgb.Color
	SecondaryHex string
	LightBarID   byte
}

var copilotWheelPalettes = [3]CopilotWheelSlotPalette{
	{
		Index:        0,
		Title:        "Google Gemini",
		Primary:      openrgb.Color{R: 56, G: 189, B: 248},
		PrimaryHex:   "#38BDF8",
		Secondary:    openrgb.Color{R: 59, G: 130, B: 246},
		SecondaryHex: "#3B82F6",
		LightBarID:   5, // Cyan
	},
	{
		Index:        1,
		Title:        "Antigravity",
		Primary:      openrgb.Color{R: 16, G: 185, B: 129},
		PrimaryHex:   "#10B981",
		Secondary:    openrgb.Color{R: 45, G: 212, B: 191},
		SecondaryHex: "#2DD4BF",
		LightBarID:   4, // Green
	},
	{
		Index:        2,
		Title:        "Antigravity IDE",
		Primary:      openrgb.Color{R: 192, G: 132, B: 252},
		PrimaryHex:   "#C084FC",
		Secondary:    openrgb.Color{R: 232, G: 121, B: 249},
		SecondaryHex: "#E879F9",
		LightBarID:   7, // Purple
	},
}

// GetCopilotWheelPalette returns the color palette for a Liquid Glass Wheel slot (0..2).
func GetCopilotWheelPalette(idx int) CopilotWheelSlotPalette {
	if idx < 0 || idx >= len(copilotWheelPalettes) {
		idx = ((idx % 3) + 3) % 3
	}
	return copilotWheelPalettes[idx]
}

// CopilotPTTState represents an instantaneous snapshot of the physical Copilot button
// and whichever companion service is currently in charge:
//   - Windows Copilot Key Service ("copilot_service": Liquid Glass Wheel for Gemini / Antigravity / Antigravity IDE)
//   - Stalwart Companion ("stalwart": Oki Hione Local Chat PTT & Nebula Buddy)
type CopilotPTTState struct {
	Controller         string        // Active controller in charge: "copilot_service" or "stalwart"
	ControllerMode     string        // Configured priority mode: "auto", "copilot_service", or "stalwart"
	ColorSchemeMode    string        // "auto" (follows controller/slot), "prism" (tri-color cycle), or "custom"
	CopilotServiceLive bool          // True when Windows Copilot Key Service (GeminiCopilotKey.exe) is active
	StalwartLive       bool          // True when Stalwart Companion state is live
	Held               bool          // True while physical Copilot key is held down
	Active             bool          // True while Held, WheelOpen, ShortPress, LaunchBurst, TapLatched, Thinking, Speaking, or release fade
	ChatEnabled        bool          // True when active controller is enabled (false when paused/off)
	NebulaEnabled      bool          // True when 3D Nebula Buddy orb is visible (Stalwart)
	StateMode          int           // -1=Off/Paused, 0=Ready/Idle, 1=Listening/HoldCharge, 2=Thinking/WheelOpen, 3=Speaking/Launching
	TapLatched         bool          // True when recording in Tap-to-Toggle mode (Stalwart)
	HaloEnabled        bool          // True when radial halo around Copilot key is enabled
	ButtonColor        openrgb.Color // Resolved steady/primary color for the physical Copilot button
	SecondaryColor     openrgb.Color // Secondary accent color for active slot/controller
	WheelOpen          bool          // True when Liquid Glass Wheel overlay is open on screen
	WheelIndex         int           // Active slot index (0=Google Gemini, 1=Antigravity, 2=Antigravity IDE)
	WheelTarget        string        // Name of currently selected wheel target
	HoldProgress       float64       // 0.0..1.0 hold-to-launch charge progress (380ms threshold)
	ShortPressActive   bool          // True during short-press wheel open / slot cycle animation (<480ms)
	ShortPressElapsed  time.Duration // Elapsed time since last short-press
	ShortPressSeq      int           // Monotonic counter for short-press events
	LaunchActive       bool          // True during long-press app launch burst animation (<750ms)
	LaunchElapsed      time.Duration // Elapsed time since last long-press launch
	LaunchSeq          int           // Monotonic counter for launch events
	LaunchedIndex      int           // Slot index that was most recently launched (0..2)
	HoldDuration       time.Duration
	ReleaseElapsed     time.Duration
	PhaseBucket        int // 45Hz quantized phase bucket so SyncLatchLEDs detects live animation frames
}

type copilotPTTTracker struct {
	mu              sync.Mutex
	started         bool
	held            bool
	chordHold       bool
	activeCode      uint16
	holdStart       time.Time
	lastEvent       time.Time
	releaseStart    time.Time
	leftMetaDown    bool
	leftShiftDown   bool
	customKeycodes  map[uint16]bool
	lastConfigCheck time.Time
	lastStateCheck  time.Time

	controllerMode     string
	colorSchemeMode    string
	copilotKeyEnabled  bool
	copilotHaloEnabled bool

	// Stalwart Companion state
	stalwartLive      bool
	stalwartUpdatedAt time.Time
	chatEnabled       bool
	nebulaEnabled     bool
	stateMode         int
	tapLatched        bool
	haloEnabled       bool
	buttonColor       openrgb.Color

	// Windows Copilot Key Service (GeminiCopilotKey.exe) state
	serviceLive       bool
	serviceUpdatedAt  time.Time
	serviceWheelOpen  bool
	serviceWheelIndex int
	serviceHeld       bool
	serviceHoldStart  time.Time
	serviceHoldProg   float64
	shortPressSeq     int
	shortPressTime    time.Time
	launchSeq         int
	launchTime        time.Time
	launchedIndex     int
}

var globalCopilotTracker = &copilotPTTTracker{
	customKeycodes: map[uint16]bool{
		193: true, // KEY_F23 (Windows 11 / Clevo Copilot key)
		583: true, // KEY_ASSISTANT (Copilot / Assistant key)
		194: true, // KEY_F24
		127: true, // KEY_COMPOSE / Menu key
	},
	controllerMode:     ControllerAuto,
	colorSchemeMode:    ColorSchemeAuto,
	copilotKeyEnabled:  true,
	copilotHaloEnabled: true,
	chatEnabled:        true,
	nebulaEnabled:      true,
	stateMode:          0,
	haloEnabled:        true,
	buttonColor:        openrgb.Color{R: 255, G: 171, B: 46}, // Oki Hione Tally Amber (#FFAB2E)
	serviceWheelIndex:  0,
}

func copilotControlFilePath() string {
	return filepath.Join(os.TempDir(), "arcobocconotto-copilot-control.json")
}

func copilotServiceStateFilePath() string {
	return filepath.Join(os.TempDir(), "copilot-key-service-state.json")
}

func copilotLauncherConfigPath() string {
	if appData := os.Getenv("APPDATA"); appData != "" {
		return filepath.Join(appData, "gemini", "copilot_launcher.json")
	}
	if home, err := os.UserHomeDir(); err == nil {
		return filepath.Join(home, "AppData", "Roaming", "gemini", "copilot_launcher.json")
	}
	return ""
}

func stalwartLiveStatePaths() []string {
	paths := []string{
		filepath.Join(os.TempDir(), "stalwart-chat-state.json"),
	}
	if runtime.GOOS != "windows" {
		paths = append(paths, stalwartLiveStatePath)
	}
	return paths
}

func parseHexColorString(s string, fallback openrgb.Color) openrgb.Color {
	s = strings.TrimPrefix(strings.TrimSpace(s), "#")
	if len(s) != 6 {
		return fallback
	}
	b, err := hex.DecodeString(s)
	if err != nil || len(b) != 3 {
		return fallback
	}
	return openrgb.Color{R: b[0], G: b[1], B: b[2]}
}

func (ct *copilotPTTTracker) ensureStarted() {
	ct.mu.Lock()
	if ct.started {
		ct.mu.Unlock()
		return
	}
	ct.started = true
	now := time.Now()
	ct.refreshControlConfigLocked(now)
	ct.refreshStalwartConfigLocked(now)
	ct.refreshLiveChatStateLocked(now)
	ct.refreshCopilotServiceStateLocked(now)
	ct.mu.Unlock()

	go ct.listenUDPStateLoop()
	if runtime.GOOS == "linux" {
		go ct.listenLoop()
	}
}

type copilotServicePacket struct {
	ServiceRunning       bool    `json:"service_running"`
	PID                  int     `json:"pid"`
	WheelOpen            bool    `json:"wheel_open"`
	SelectedIndex        int     `json:"selected_index"`
	SelectedTitle        string  `json:"selected_title"`
	SelectedPrimaryHex   string  `json:"selected_primary_hex"`
	SelectedSecondaryHex string  `json:"selected_secondary_hex"`
	KeyHeld              bool    `json:"key_held"`
	HoldProgress         float64 `json:"hold_progress"`
	HoldElapsedMs        int     `json:"hold_elapsed_ms"`
	ShortPressSeq        int     `json:"short_press_seq"`
	LastShortPressUnixMs int64   `json:"last_short_press_unix_ms"`
	LaunchSeq            int     `json:"launch_seq"`
	LastLaunchUnixMs     int64   `json:"last_launch_unix_ms"`
	LaunchedIndex        int     `json:"launched_index"`
	UpdatedUnixMs        int64   `json:"updated_unix_ms"`
}

func (ct *copilotPTTTracker) applyCopilotServicePacketLocked(pkt copilotServicePacket, now time.Time) {
	if pkt.UpdatedUnixMs > 0 {
		ageMs := time.Now().UnixMilli() - pkt.UpdatedUnixMs
		if ageMs > 12000 {
			return
		}
	}
	ct.serviceLive = pkt.ServiceRunning
	ct.serviceUpdatedAt = now
	ct.serviceWheelOpen = pkt.WheelOpen
	if pkt.SelectedIndex >= 0 && pkt.SelectedIndex <= 2 {
		ct.serviceWheelIndex = pkt.SelectedIndex
	}

	wasHeld := ct.serviceHeld
	ct.serviceHeld = pkt.KeyHeld
	ct.serviceHoldProg = math.Max(0.0, math.Min(1.0, pkt.HoldProgress))
	if pkt.KeyHeld {
		if !wasHeld {
			ct.serviceHoldStart = now.Add(-time.Duration(pkt.HoldElapsedMs) * time.Millisecond)
		}
		ct.lastEvent = now
	} else if wasHeld {
		ct.releaseStart = now
		ct.serviceHoldProg = 0
	}

	if pkt.ShortPressSeq > 0 && pkt.ShortPressSeq != ct.shortPressSeq {
		ct.shortPressSeq = pkt.ShortPressSeq
		if pkt.LastShortPressUnixMs > 0 {
			t := time.UnixMilli(pkt.LastShortPressUnixMs)
			if now.Sub(t) < 2*time.Second && now.Sub(t) >= -500*time.Millisecond {
				ct.shortPressTime = t
			} else {
				ct.shortPressTime = now
			}
		} else {
			ct.shortPressTime = now
		}
	}

	if pkt.LaunchSeq > 0 && pkt.LaunchSeq != ct.launchSeq {
		ct.launchSeq = pkt.LaunchSeq
		ct.launchedIndex = pkt.LaunchedIndex
		if pkt.LastLaunchUnixMs > 0 {
			t := time.UnixMilli(pkt.LastLaunchUnixMs)
			if now.Sub(t) < 2*time.Second && now.Sub(t) >= -500*time.Millisecond {
				ct.launchTime = t
			} else {
				ct.launchTime = now
			}
		} else {
			ct.launchTime = now
		}
	}
}

func (ct *copilotPTTTracker) listenUDPStateLoop() {
	addr, err := net.ResolveUDPAddr("udp", copilotServiceStateUDPAddr)
	if err != nil {
		return
	}
	conn, err := net.ListenUDP("udp", addr)
	if err != nil {
		// Another process (e.g. arcobocconotto.exe vs rgb-tray.exe) may hold the UDP port;
		// file polling on %TEMP%\copilot-key-service-state.json still works seamlessly.
		return
	}
	defer conn.Close()

	buf := make([]byte, 4096)
	for {
		n, _, err := conn.ReadFromUDP(buf)
		if err != nil {
			time.Sleep(50 * time.Millisecond)
			continue
		}
		if n <= 0 {
			continue
		}
		var pkt copilotServicePacket
		if json.Unmarshal(buf[:n], &pkt) == nil {
			now := time.Now()
			ct.mu.Lock()
			ct.applyCopilotServicePacketLocked(pkt, now)
			ct.mu.Unlock()
		}
	}
}

func (ct *copilotPTTTracker) refreshControlConfigLocked(now time.Time) {
	data, err := os.ReadFile(copilotControlFilePath())
	if err != nil {
		return
	}
	var ctrl struct {
		ControllerMode  string `json:"controller_mode"`
		ColorSchemeMode string `json:"color_scheme_mode"`
		CustomColorHex  string `json:"custom_color_hex"`
		HaloEnabled     *bool  `json:"halo_enabled"`
		ChatEnabled     *bool  `json:"chat_enabled"`
		WheelIndex      *int   `json:"wheel_index"`
	}
	if json.Unmarshal(data, &ctrl) != nil {
		return
	}
	switch strings.ToLower(strings.TrimSpace(ctrl.ControllerMode)) {
	case ControllerCopilotService, ControllerStalwart, ControllerAuto:
		ct.controllerMode = strings.ToLower(strings.TrimSpace(ctrl.ControllerMode))
	}
	switch strings.ToLower(strings.TrimSpace(ctrl.ColorSchemeMode)) {
	case ColorSchemeAuto, ColorSchemePrism, ColorSchemeCustom:
		ct.colorSchemeMode = strings.ToLower(strings.TrimSpace(ctrl.ColorSchemeMode))
	}
	if ctrl.CustomColorHex != "" {
		ct.buttonColor = parseHexColorString(ctrl.CustomColorHex, ct.buttonColor)
	}
	if ctrl.HaloEnabled != nil {
		ct.copilotHaloEnabled = *ctrl.HaloEnabled
		ct.haloEnabled = *ctrl.HaloEnabled
	}
	if ctrl.ChatEnabled != nil {
		ct.copilotKeyEnabled = *ctrl.ChatEnabled
		ct.chatEnabled = *ctrl.ChatEnabled
	}
	if ctrl.WheelIndex != nil && *ctrl.WheelIndex >= 0 && *ctrl.WheelIndex <= 2 && !ct.serviceLive {
		ct.serviceWheelIndex = *ctrl.WheelIndex
	}
}

func (ct *copilotPTTTracker) refreshCopilotServiceStateLocked(now time.Time) {
	stateFile := copilotServiceStateFilePath()
	if info, err := os.Stat(stateFile); err == nil {
		if now.Sub(info.ModTime()) <= 8*time.Second {
			if data, err := os.ReadFile(stateFile); err == nil {
				var pkt copilotServicePacket
				if json.Unmarshal(data, &pkt) == nil {
					ct.applyCopilotServicePacketLocked(pkt, now)
					return
				}
			}
		}
	}

	// Expire live flag if no UDP or file heartbeat has arrived for >8s
	if ct.serviceLive && now.Sub(ct.serviceUpdatedAt) > 8*time.Second {
		ct.serviceLive = false
		ct.serviceHeld = false
		ct.serviceWheelOpen = false
		ct.serviceHoldProg = 0
	}

	// Fallback: check %APPDATA%\gemini\copilot_launcher.json for last selected wheel slot on Windows
	if runtime.GOOS == "windows" && !ct.serviceLive {
		if cfgPath := copilotLauncherConfigPath(); cfgPath != "" {
			if data, err := os.ReadFile(cfgPath); err == nil {
				var lcfg struct {
					LastIndex int `json:"LastIndex"`
				}
				if json.Unmarshal(data, &lcfg) == nil && lcfg.LastIndex >= 0 && lcfg.LastIndex <= 2 {
					ct.serviceWheelIndex = lcfg.LastIndex
				}
			}
		}
	}
}

func (ct *copilotPTTTracker) refreshStalwartConfigLocked(now time.Time) {
	if now.Sub(ct.lastConfigCheck) < 2*time.Second {
		return
	}
	ct.lastConfigCheck = now
	ct.refreshControlConfigLocked(now)

	data, err := os.ReadFile(stalwartSettingsPath)
	if err != nil {
		return
	}
	var cfg struct {
		PTTKeycodes        []int  `json:"ptt_keycodes"`
		RunningMode        string `json:"running_mode"`
		ShowNebulaOrb      *bool  `json:"show_nebula_orb"`
		ChatEnabled        *bool  `json:"chat_enabled"`
		ChatStateMode      *int   `json:"chat_state_mode"`
		CopilotBtnColor    string `json:"copilot_btn_color"`
		CopilotHaloEnabled *bool  `json:"copilot_halo_enabled"`
	}
	if err := json.Unmarshal(data, &cfg); err != nil {
		return
	}
	if len(cfg.PTTKeycodes) > 0 {
		next := map[uint16]bool{
			193: true,
			583: true,
			194: true,
			127: true,
		}
		for _, k := range cfg.PTTKeycodes {
			if k > 0 && k < 1024 {
				next[uint16(k)] = true
			}
		}
		ct.customKeycodes = next
	}
	if cfg.CopilotBtnColor != "" && ct.colorSchemeMode == ColorSchemeCustom {
		ct.buttonColor = parseHexColorString(cfg.CopilotBtnColor, ct.buttonColor)
	}
	if cfg.CopilotHaloEnabled != nil {
		ct.haloEnabled = *cfg.CopilotHaloEnabled
	}
	if cfg.ShowNebulaOrb != nil {
		ct.nebulaEnabled = *cfg.ShowNebulaOrb
	}
	if !ct.stalwartLive && !ct.serviceLive {
		if cfg.RunningMode != "" {
			rm := strings.ToLower(strings.TrimSpace(cfg.RunningMode))
			ct.chatEnabled = (rm == "active" || rm == "eco" || rm == "stealth")
			if !ct.chatEnabled {
				ct.stateMode = -1
			} else if ct.stateMode < 0 {
				ct.stateMode = 0
			}
		} else if cfg.ChatEnabled != nil {
			ct.chatEnabled = *cfg.ChatEnabled
		}
	}
}

func (ct *copilotPTTTracker) refreshLiveChatStateLocked(now time.Time) {
	if now.Sub(ct.lastStateCheck) < 60*time.Millisecond {
		return
	}
	ct.lastStateCheck = now
	ct.refreshCopilotServiceStateLocked(now)

	var foundStalwart bool
	for _, path := range stalwartLiveStatePaths() {
		info, err := os.Stat(path)
		if err != nil {
			continue
		}
		data, err := os.ReadFile(path)
		if err != nil {
			continue
		}
		var live struct {
			ChatEnabled        bool    `json:"chat_enabled"`
			RunningMode        string  `json:"running_mode"`
			ShowNebulaOrb      *bool   `json:"show_nebula_orb"`
			StateMode          int     `json:"state_mode"`
			Recording          bool    `json:"recording"`
			TapLatched         bool    `json:"tap_latched"`
			CopilotBtnColor    string  `json:"copilot_btn_color"`
			CopilotHaloEnabled *bool   `json:"copilot_halo_enabled"`
			UpdatedAt          float64 `json:"updated_at"`
		}
		if err := json.Unmarshal(data, &live); err != nil {
			continue
		}
		fresh := now.Sub(info.ModTime()) <= 15*time.Second
		if live.UpdatedAt > 0 {
			ageSec := float64(now.UnixMilli())/1000.0 - live.UpdatedAt
			if ageSec <= 15.0 && ageSec >= -5.0 {
				fresh = true
			}
		}
		if fresh {
			foundStalwart = true
			ct.stalwartLive = true
			ct.stalwartUpdatedAt = now
		}
		ct.chatEnabled = live.ChatEnabled && live.RunningMode != "off" && live.RunningMode != "paused" && live.RunningMode != "deep_sleep"
		if live.ShowNebulaOrb != nil {
			ct.nebulaEnabled = *live.ShowNebulaOrb
		}
		ct.stateMode = live.StateMode
		if !ct.chatEnabled {
			ct.stateMode = -1
			ct.tapLatched = false
		} else {
			ct.tapLatched = live.TapLatched || (live.Recording && !ct.held)
			if live.Recording && ct.stateMode == 0 {
				ct.stateMode = 1
			}
		}
		if live.CopilotBtnColor != "" {
			ct.buttonColor = parseHexColorString(live.CopilotBtnColor, ct.buttonColor)
		}
		if live.CopilotHaloEnabled != nil {
			ct.haloEnabled = *live.CopilotHaloEnabled
		}
		break
	}
	if !foundStalwart && ct.stalwartLive && now.Sub(ct.stalwartUpdatedAt) > 15*time.Second {
		ct.stalwartLive = false
	}
}

// resolveActiveControllerLocked determines whether "copilot_service" (Windows Copilot Key Service)
// or "stalwart" (Stalwart Companion / Oki Hione) is currently in charge of the Copilot button.
func (ct *copilotPTTTracker) resolveActiveControllerLocked() string {
	switch ct.controllerMode {
	case ControllerCopilotService:
		return ControllerCopilotService
	case ControllerStalwart:
		return ControllerStalwart
	}

	// In Auto mode:
	// 1. If Stalwart is actively recording, thinking, or speaking right now, let Stalwart show its live voice state
	if ct.stalwartLive && ct.chatEnabled && (ct.stateMode >= 1 || ct.tapLatched) && !ct.serviceHeld && !ct.serviceWheelOpen {
		return ControllerStalwart
	}
	// 2. If Windows Copilot Key Service is live, it is in charge on Windows
	if ct.serviceLive {
		return ControllerCopilotService
	}
	// 3. If Stalwart Companion is live, it is in charge
	if ct.stalwartLive {
		return ControllerStalwart
	}
	// 4. Platform default: Windows -> Copilot Key Service, Linux -> Stalwart Companion
	if runtime.GOOS == "windows" {
		return ControllerCopilotService
	}
	return ControllerStalwart
}

// SendStalwartIPCCommand sends a control command to stalwart-companion's Unix socket (or Windows UDP port).
func SendStalwartIPCCommand(cmd string) bool {
	if runtime.GOOS == "windows" {
		conn, err := net.DialTimeout("udp", stalwartWindowsUDPAddr, 250*time.Millisecond)
		if err == nil {
			_, _ = conn.Write([]byte(cmd))
			_ = conn.Close()
			return true
		}
		return false
	}
	conn, err := net.DialTimeout("unix", stalwartSocketPath, 350*time.Millisecond)
	if err == nil {
		_, _ = conn.Write([]byte(cmd))
		_ = conn.Close()
		return true
	}
	return false
}

// SendCopilotServiceCommand sends a real-time UDP command ("show_wheel", "close_wheel",
// "cycle", "select:0|1|2", "launch:0|1|2") to the Windows Copilot Key Service (GeminiCopilotKey.exe).
func SendCopilotServiceCommand(cmd string) bool {
	cmd = strings.TrimSpace(cmd)
	if cmd == "" {
		return false
	}

	now := time.Now()
	globalCopilotTracker.mu.Lock()
	switch {
	case cmd == "show_wheel":
		globalCopilotTracker.serviceWheelOpen = true
		globalCopilotTracker.shortPressSeq++
		globalCopilotTracker.shortPressTime = now
	case cmd == "close_wheel":
		globalCopilotTracker.serviceWheelOpen = false
	case cmd == "cycle":
		globalCopilotTracker.serviceWheelIndex = (globalCopilotTracker.serviceWheelIndex + 1) % 3
		globalCopilotTracker.shortPressSeq++
		globalCopilotTracker.shortPressTime = now
	case strings.HasPrefix(cmd, "select:"):
		var idx int
		if _, err := fmtSscanfIndex(cmd[7:], &idx); err == nil && idx >= 0 && idx <= 2 {
			globalCopilotTracker.serviceWheelIndex = idx
			globalCopilotTracker.shortPressSeq++
			globalCopilotTracker.shortPressTime = now
		}
	case strings.HasPrefix(cmd, "launch:"):
		var idx int
		if _, err := fmtSscanfIndex(cmd[7:], &idx); err == nil && idx >= 0 && idx <= 2 {
			globalCopilotTracker.serviceWheelIndex = idx
			globalCopilotTracker.serviceWheelOpen = false
			globalCopilotTracker.launchSeq++
			globalCopilotTracker.launchTime = now
			globalCopilotTracker.launchedIndex = idx
		}
	}
	globalCopilotTracker.mu.Unlock()

	conn, err := net.DialTimeout("udp", copilotServiceControlUDPAddr, 250*time.Millisecond)
	if err != nil {
		return false
	}
	_, err = conn.Write([]byte(cmd))
	_ = conn.Close()
	return err == nil
}

func fmtSscanfIndex(s string, out *int) (int, error) {
	s = strings.TrimSpace(s)
	switch s {
	case "0":
		*out = 0
		return 1, nil
	case "1":
		*out = 1
		return 1, nil
	case "2":
		*out = 2
		return 1, nil
	default:
		return 0, os.ErrInvalid
	}
}

func saveCopilotControlSettings() {
	globalCopilotTracker.mu.Lock()
	ctrl := map[string]interface{}{
		"controller_mode":   globalCopilotTracker.controllerMode,
		"color_scheme_mode": globalCopilotTracker.colorSchemeMode,
		"custom_color_hex":  colorToHex(globalCopilotTracker.buttonColor),
		"halo_enabled":      globalCopilotTracker.copilotHaloEnabled,
		"chat_enabled":      globalCopilotTracker.copilotKeyEnabled,
		"wheel_index":       globalCopilotTracker.serviceWheelIndex,
		"updated_unix_ms":   time.Now().UnixMilli(),
	}
	globalCopilotTracker.mu.Unlock()

	if out, err := json.MarshalIndent(ctrl, "", "  "); err == nil {
		_ = os.WriteFile(copilotControlFilePath(), out, 0644)
	}
}

func colorToHex(c openrgb.Color) string {
	dst := make([]byte, 7)
	dst[0] = '#'
	hex.Encode(dst[1:], []byte{c.R, c.G, c.B})
	return strings.ToUpper(string(dst))
}

// SetCopilotControllerConfig updates which companion service is in charge ("auto", "copilot_service", "stalwart"),
// the color scheme mode ("auto", "prism", "custom"), or triggers a Liquid Glass Wheel action.
func SetCopilotControllerConfig(controllerMode string, colorSchemeMode string, serviceAction string) {
	globalCopilotTracker.mu.Lock()
	if controllerMode != "" {
		cm := strings.ToLower(strings.TrimSpace(controllerMode))
		if cm == ControllerAuto || cm == ControllerCopilotService || cm == ControllerStalwart {
			globalCopilotTracker.controllerMode = cm
		}
	}
	if colorSchemeMode != "" {
		cs := strings.ToLower(strings.TrimSpace(colorSchemeMode))
		if cs == ColorSchemeAuto || cs == ColorSchemePrism || cs == ColorSchemeCustom {
			globalCopilotTracker.colorSchemeMode = cs
		}
	}
	globalCopilotTracker.mu.Unlock()
	saveCopilotControlSettings()

	if serviceAction != "" {
		SendCopilotServiceCommand(serviceAction)
	}
}

// SetCopilotChatControl updates the Copilot button color, Nebula Buddy visibility, or Local Chat mode
// from arcobocconotto (tray/API) and syncs it with both Copilot Key Service and stalwart-companion.
func SetCopilotChatControl(colorHex string, chatEnabled *bool, nebulaEnabled *bool, haloEnabled *bool) {
	globalCopilotTracker.mu.Lock()
	if colorHex != "" {
		if !strings.HasPrefix(colorHex, "#") {
			colorHex = "#" + colorHex
		}
		colorHex = strings.ToUpper(colorHex)
		globalCopilotTracker.buttonColor = parseHexColorString(colorHex, globalCopilotTracker.buttonColor)
		// If user picked one of the 3 Liquid Glass Wheel slot colors while Copilot Key Service is active,
		// also select that slot on the wheel!
		for _, p := range copilotWheelPalettes {
			if strings.EqualFold(colorHex, p.PrimaryHex) {
				globalCopilotTracker.serviceWheelIndex = p.Index
			}
		}
	}
	if chatEnabled != nil {
		globalCopilotTracker.copilotKeyEnabled = *chatEnabled
		globalCopilotTracker.chatEnabled = *chatEnabled
		if !*chatEnabled {
			globalCopilotTracker.stateMode = -1
			globalCopilotTracker.tapLatched = false
		} else if globalCopilotTracker.stateMode < 0 {
			globalCopilotTracker.stateMode = 0
		}
	}
	if nebulaEnabled != nil {
		globalCopilotTracker.nebulaEnabled = *nebulaEnabled
	}
	if haloEnabled != nil {
		globalCopilotTracker.copilotHaloEnabled = *haloEnabled
		globalCopilotTracker.haloEnabled = *haloEnabled
	}
	globalCopilotTracker.mu.Unlock()

	saveCopilotControlSettings()

	// Update avatar-settings.json on disk so stalwart-companion persists the change
	if raw, err := os.ReadFile(stalwartSettingsPath); err == nil {
		var m map[string]interface{}
		if json.Unmarshal(raw, &m) == nil {
			if colorHex != "" {
				m["copilot_btn_color"] = colorHex
			}
			if chatEnabled != nil {
				m["chat_enabled"] = *chatEnabled
				if *chatEnabled {
					if globalCopilotTracker.nebulaEnabled {
						m["running_mode"] = "active"
					} else {
						m["running_mode"] = "stealth"
					}
					m["chat_state_mode"] = 0
				} else {
					m["running_mode"] = "paused"
					m["chat_state_mode"] = -1
				}
			}
			if nebulaEnabled != nil {
				m["show_nebula_orb"] = *nebulaEnabled
			}
			if haloEnabled != nil {
				m["copilot_halo_enabled"] = *haloEnabled
			}
			if out, err := json.MarshalIndent(m, "", "  "); err == nil {
				_ = os.WriteFile(stalwartSettingsPath, out, 0644)
			}
		}
	}

	// Also update stalwart-chat-state.json
	for _, statePath := range stalwartLiveStatePaths() {
		if raw, err := os.ReadFile(statePath); err == nil {
			var m map[string]interface{}
			if json.Unmarshal(raw, &m) == nil {
				if colorHex != "" {
					m["copilot_btn_color"] = colorHex
				}
				if chatEnabled != nil {
					m["chat_enabled"] = *chatEnabled
					if *chatEnabled {
						m["running_mode"] = "active"
						m["state_mode"] = 0
					} else {
						m["running_mode"] = "paused"
						m["state_mode"] = -1
					}
				}
				if nebulaEnabled != nil {
					m["show_nebula_orb"] = *nebulaEnabled
				}
				if haloEnabled != nil {
					m["copilot_halo_enabled"] = *haloEnabled
				}
				if out, err := json.Marshal(m); err == nil {
					_ = os.WriteFile(statePath, out, 0644)
				}
			}
		}
	}

	// Notify running stalwart-companion over IPC socket
	if colorHex != "" {
		SendStalwartIPCCommand("copilot_color:" + colorHex)
	}
	if nebulaEnabled != nil {
		if *nebulaEnabled {
			SendStalwartIPCCommand("nebula_on")
		} else {
			SendStalwartIPCCommand("nebula_off")
		}
	}
	if chatEnabled != nil {
		if *chatEnabled {
			if globalCopilotTracker.nebulaEnabled {
				SendStalwartIPCCommand("mode:active")
			} else {
				SendStalwartIPCCommand("mode:stealth")
			}
		} else {
			SendStalwartIPCCommand("mode:paused")
		}
	}
}

func discoverCopilotInputDevices() []string {
	seen := make(map[string]bool)
	var out []string
	addPath := func(p string) {
		real, err := filepath.EvalSymlinks(p)
		if err != nil {
			real = p
		}
		if !seen[real] {
			if _, err := os.Stat(real); err == nil {
				seen[real] = true
				out = append(out, real)
			}
		}
	}

	if byPath, err := filepath.Glob("/dev/input/by-path/*kbd*"); err == nil {
		for _, p := range byPath {
			addPath(p)
		}
	}
	addPath("/dev/input/by-path/platform-INTC10CB:00-event")

	if matches, err := filepath.Glob("/sys/class/input/event*/device/name"); err == nil {
		for _, m := range matches {
			data, err := os.ReadFile(m)
			if err != nil {
				continue
			}
			name := strings.ToLower(strings.TrimSpace(string(data)))
			if strings.Contains(name, "keyboard") || strings.Contains(name, "kbd") || strings.Contains(name, "intel hid") {
				evName := filepath.Base(filepath.Dir(filepath.Dir(m)))
				addPath(filepath.Join("/dev/input", evName))
			}
		}
	}
	return out
}

func (ct *copilotPTTTracker) listenLoop() {
	opened := make(map[string]*os.File)
	for {
		for _, p := range discoverCopilotInputDevices() {
			ct.mu.Lock()
			_, exists := opened[p]
			ct.mu.Unlock()
			if exists {
				continue
			}
			f, err := os.OpenFile(p, os.O_RDONLY|syscall.O_NONBLOCK, 0)
			if err == nil {
				ct.mu.Lock()
				opened[p] = f
				ct.mu.Unlock()
				go ct.readDeviceEvents(p, f, opened)
			}
		}
		time.Sleep(2500 * time.Millisecond)
	}
}

func (ct *copilotPTTTracker) readDeviceEvents(path string, f *os.File, opened map[string]*os.File) {
	defer func() {
		_ = f.Close()
		ct.mu.Lock()
		delete(opened, path)
		ct.mu.Unlock()
	}()

	buf := make([]byte, 24*16)
	for {
		n, err := f.Read(buf)
		if n >= 24 {
			now := time.Now()
			for offset := 0; offset+24 <= n; offset += 24 {
				evType := binary.LittleEndian.Uint16(buf[offset+16 : offset+18])
				if evType != 1 {
					continue
				}
				evCode := binary.LittleEndian.Uint16(buf[offset+18 : offset+20])
				evVal := int32(binary.LittleEndian.Uint32(buf[offset+20 : offset+24]))
				ct.handleKeyEvent(evCode, evVal, now)
			}
		}
		if err != nil {
			if err == syscall.EAGAIN || err == syscall.EWOULDBLOCK {
				time.Sleep(6 * time.Millisecond)
				continue
			}
			return
		}
	}
}

func (ct *copilotPTTTracker) handleKeyEvent(code uint16, val int32, now time.Time) {
	ct.mu.Lock()
	defer ct.mu.Unlock()

	ct.refreshStalwartConfigLocked(now)
	ct.refreshLiveChatStateLocked(now)

	// Track LeftMeta (125) and LeftShift (42) for hardware Copilot chord (LWin+LShift+F23)
	if code == 125 {
		ct.leftMetaDown = (val == 1 || val == 2)
		if val == 0 && ct.held && ct.chordHold && !ct.leftShiftDown {
			ct.held = false
			ct.chordHold = false
			ct.releaseStart = now
		}
		return
	}
	if code == 42 {
		ct.leftShiftDown = (val == 1 || val == 2)
		if val == 0 && ct.held && ct.chordHold && !ct.leftMetaDown {
			ct.held = false
			ct.chordHold = false
			ct.releaseStart = now
		}
		return
	}

	if !ct.customKeycodes[code] {
		return
	}

	if !ct.chatEnabled {
		return
	}

	if val == 1 || val == 2 {
		if !ct.held {
			ct.held = true
			ct.chordHold = false
			ct.activeCode = code
			ct.holdStart = now
		}
		ct.lastEvent = now
	} else if val == 0 && ct.held {
		if code == 193 && now.Sub(ct.holdStart) < 65*time.Millisecond && (ct.leftMetaDown || ct.leftShiftDown) {
			ct.chordHold = true
			ct.lastEvent = now
			return
		}
		ct.held = false
		ct.chordHold = false
		ct.releaseStart = now
	}
}

// ReadCopilotPTTState returns the live state of the physical Copilot button and whichever
// companion service ("copilot_service" or "stalwart") is currently in charge.
func ReadCopilotPTTState() CopilotPTTState {
	globalCopilotTracker.ensureStarted()

	now := time.Now()
	globalCopilotTracker.mu.Lock()
	defer globalCopilotTracker.mu.Unlock()

	globalCopilotTracker.refreshStalwartConfigLocked(now)
	globalCopilotTracker.refreshLiveChatStateLocked(now)

	if globalCopilotTracker.held && now.Sub(globalCopilotTracker.lastEvent) > 30*time.Second {
		globalCopilotTracker.held = false
		globalCopilotTracker.chordHold = false
		globalCopilotTracker.releaseStart = now
	}
	if globalCopilotTracker.serviceHeld && now.Sub(globalCopilotTracker.serviceUpdatedAt) > 3*time.Second {
		globalCopilotTracker.serviceHeld = false
		globalCopilotTracker.serviceHoldProg = 0
		globalCopilotTracker.releaseStart = now
	}

	controller := globalCopilotTracker.resolveActiveControllerLocked()
	slot := GetCopilotWheelPalette(globalCopilotTracker.serviceWheelIndex)

	resolvedButtonCol := globalCopilotTracker.buttonColor
	resolvedSecondaryCol := openrgb.Color{R: 142, G: 197, B: 255} // Oki Hione Ice Blue

	if controller == ControllerCopilotService {
		switch globalCopilotTracker.colorSchemeMode {
		case ColorSchemePrism:
			tSec := float64(now.UnixMilli()%9000) / 3000.0
			idxA := int(tSec) % 3
			idxB := (idxA + 1) % 3
			frac := tSec - math.Floor(tSec)
			resolvedButtonCol = blendRGB(copilotWheelPalettes[idxA].Primary, copilotWheelPalettes[idxB].Primary, frac)
			resolvedSecondaryCol = blendRGB(copilotWheelPalettes[idxA].Secondary, copilotWheelPalettes[idxB].Secondary, frac)
		case ColorSchemeCustom:
			resolvedButtonCol = globalCopilotTracker.buttonColor
			resolvedSecondaryCol = slot.Secondary
		default: // ColorSchemeAuto: slot-specific primary & secondary color
			resolvedButtonCol = slot.Primary
			resolvedSecondaryCol = slot.Secondary
		}
	} else {
		// Stalwart Companion in charge
		if globalCopilotTracker.colorSchemeMode == ColorSchemeAuto {
			resolvedButtonCol = globalCopilotTracker.buttonColor
		} else if globalCopilotTracker.colorSchemeMode == ColorSchemePrism {
			tSec := float64(now.UnixMilli()%9000) / 3000.0
			amber := openrgb.Color{R: 255, G: 171, B: 46}
			iceBlue := openrgb.Color{R: 142, G: 197, B: 255}
			violet := openrgb.Color{R: 138, G: 52, B: 255}
			cols := [3]openrgb.Color{amber, iceBlue, violet}
			idxA := int(tSec) % 3
			idxB := (idxA + 1) % 3
			resolvedButtonCol = blendRGB(cols[idxA], cols[idxB], tSec-math.Floor(tSec))
		}
	}

	effectiveChatEnabled := globalCopilotTracker.copilotKeyEnabled
	effectiveHaloEnabled := globalCopilotTracker.copilotHaloEnabled
	if controller == ControllerStalwart {
		effectiveChatEnabled = globalCopilotTracker.copilotKeyEnabled && globalCopilotTracker.chatEnabled
		effectiveHaloEnabled = globalCopilotTracker.copilotHaloEnabled && globalCopilotTracker.haloEnabled
	}

	base := CopilotPTTState{
		Controller:         controller,
		ControllerMode:     globalCopilotTracker.controllerMode,
		ColorSchemeMode:    globalCopilotTracker.colorSchemeMode,
		CopilotServiceLive: globalCopilotTracker.serviceLive,
		StalwartLive:       globalCopilotTracker.stalwartLive,
		ChatEnabled:        effectiveChatEnabled,
		NebulaEnabled:      globalCopilotTracker.nebulaEnabled,
		StateMode:          globalCopilotTracker.stateMode,
		TapLatched:         globalCopilotTracker.tapLatched,
		HaloEnabled:        effectiveHaloEnabled,
		ButtonColor:        resolvedButtonCol,
		SecondaryColor:     resolvedSecondaryCol,
		WheelOpen:          globalCopilotTracker.serviceWheelOpen,
		WheelIndex:         slot.Index,
		WheelTarget:        slot.Title,
		HoldProgress:       globalCopilotTracker.serviceHoldProg,
		ShortPressSeq:      globalCopilotTracker.shortPressSeq,
		LaunchSeq:          globalCopilotTracker.launchSeq,
		LaunchedIndex:      globalCopilotTracker.launchedIndex,
	}

	if !base.ChatEnabled {
		base.StateMode = -1
		return base
	}

	// If Windows Copilot Key Service is in charge, compute its rich interactive states:
	if controller == ControllerCopilotService {
		base.StateMode = 0
		if !globalCopilotTracker.shortPressTime.IsZero() {
			spElapsed := now.Sub(globalCopilotTracker.shortPressTime)
			if spElapsed >= 0 && spElapsed < copilotShortPressDuration {
				base.ShortPressActive = true
				base.ShortPressElapsed = spElapsed
				base.Active = true
			}
		}
		if !globalCopilotTracker.launchTime.IsZero() {
			lnElapsed := now.Sub(globalCopilotTracker.launchTime)
			if lnElapsed >= 0 && lnElapsed < copilotLaunchBurstDuration {
				base.LaunchActive = true
				base.LaunchElapsed = lnElapsed
				base.Active = true
				base.StateMode = 3 // Launching
			}
		}
		if globalCopilotTracker.serviceHeld || globalCopilotTracker.held {
			holdStart := globalCopilotTracker.serviceHoldStart
			if holdStart.IsZero() {
				holdStart = globalCopilotTracker.holdStart
			}
			dur := now.Sub(holdStart)
			if dur < 0 {
				dur = 0
			}
			base.Held = true
			base.Active = true
			base.HoldDuration = dur
			if base.HoldProgress <= 0 {
				base.HoldProgress = math.Min(1.0, dur.Seconds()/0.380)
			}
			base.StateMode = 1 // Hold-to-Launch Charging
		} else if base.WheelOpen {
			base.Active = true
			if base.StateMode == 0 {
				base.StateMode = 2 // Liquid Glass Wheel Open
			}
		} else if !globalCopilotTracker.releaseStart.IsZero() {
			rel := now.Sub(globalCopilotTracker.releaseStart)
			if rel >= 0 && rel < copilotReleaseFadeDuration {
				base.Active = true
				base.ReleaseElapsed = rel
			}
		}
		if base.Active || base.ColorSchemeMode == ColorSchemePrism {
			base.PhaseBucket = int(now.UnixMilli()/22) + 1
		}
		return base
	}

	// Stalwart Companion in charge:
	if globalCopilotTracker.held {
		dur := now.Sub(globalCopilotTracker.holdStart)
		base.Held = true
		base.Active = true
		base.HoldDuration = dur
		base.PhaseBucket = int(now.UnixMilli()/22) + 1
		return base
	}

	if base.TapLatched || base.StateMode >= 1 {
		dur := time.Duration(now.UnixMilli()%60000) * time.Millisecond
		if !globalCopilotTracker.holdStart.IsZero() {
			dur = now.Sub(globalCopilotTracker.holdStart)
		}
		base.Held = (base.StateMode == 1 || base.TapLatched)
		base.Active = true
		base.HoldDuration = dur
		base.PhaseBucket = int(now.UnixMilli()/25) + 1
		return base
	}

	if !globalCopilotTracker.releaseStart.IsZero() {
		rel := now.Sub(globalCopilotTracker.releaseStart)
		if rel < copilotReleaseFadeDuration {
			base.Held = false
			base.Active = true
			base.HoldDuration = globalCopilotTracker.releaseStart.Sub(globalCopilotTracker.holdStart)
			base.ReleaseElapsed = rel
			base.PhaseBucket = int(now.UnixMilli()/22) + 1
			return base
		}
	}

	if base.ColorSchemeMode == ColorSchemePrism {
		base.PhaseBucket = int(now.UnixMilli()/40) + 1
	}

	return base
}

func blendRGB(base, overlay openrgb.Color, alpha float64) openrgb.Color {
	if alpha <= 0 {
		return base
	}
	if alpha >= 1 {
		return overlay
	}
	inv := 1.0 - alpha
	return openrgb.Color{
		R: uint8(math.Round(float64(base.R)*inv + float64(overlay.R)*alpha)),
		G: uint8(math.Round(float64(base.G)*inv + float64(overlay.G)*alpha)),
		B: uint8(math.Round(float64(base.B)*inv + float64(overlay.B)*alpha)),
	}
}

func getPayloadColor(payload *[LEDPayloadLen]byte, idx int) openrgb.Color {
	if payload == nil || idx < 0 || idx >= NumLEDs {
		return openrgb.Color{}
	}
	return openrgb.Color{
		R: payload[idx*3+0],
		G: payload[idx*3+1],
		B: payload[idx*3+2],
	}
}

// applyCopilotServiceOverlay renders the Windows Copilot Key Service (Liquid Glass Wheel)
// color scheme and interactive press animations on the physical Copilot key (0xAB) and halo:
//   - Idle: Steady slot color (Sky Cyan #38BDF8 for Gemini, Neon Emerald #10B981 for Antigravity,
//     Orchid Violet #C084FC for Antigravity IDE), or tri-color prism.
//   - Short Press (<480ms): Specular white flash on 0xAB into new slot color + 120° rotational ripple across halo.
//   - Wheel Open: 3-zone Liquid Glass Wheel halo around 0xAB (Cyan top, Emerald right, Violet left)
//     with an orbiting highlight locked onto the selected slot.
//   - Hold-to-Launch Charge (0-380ms): 0xAB supercharges toward Diamond White while a 360° clockwise
//     charge arc sweeps around the halo.
//   - Long-Press App Launch Burst (<750ms): Expanding radial shockwave ring in the launched app's
//     primary + secondary colors with a Diamond White wavefront.
var (
	copilotOverlaySmoothMu sync.Mutex
	copilotSmoothPrimary   [3]float64
	copilotSmoothSecondary [3]float64
	copilotSmoothSector    [3]float64
	copilotSmoothWheelEnv  float64
	copilotSmoothSeeded    bool
	copilotSmoothLastAt    time.Time
)

func smoothCopilotPalette(primary, secondary openrgb.Color, slotIdx int, wheelOpen bool) (openrgb.Color, openrgb.Color, [3]float64, float64) {
	copilotOverlaySmoothMu.Lock()
	defer copilotOverlaySmoothMu.Unlock()

	now := time.Now()
	dt := now.Sub(copilotSmoothLastAt).Seconds()
	copilotSmoothLastAt = now

	if slotIdx < 0 || slotIdx > 2 {
		slotIdx = ((slotIdx % 3) + 3) % 3
	}
	wheelTarget := 0.0
	if wheelOpen {
		wheelTarget = 1.0
	}

	if !copilotSmoothSeeded || dt > 2.5 {
		copilotSmoothSeeded = true
		copilotSmoothPrimary = [3]float64{float64(primary.R), float64(primary.G), float64(primary.B)}
		copilotSmoothSecondary = [3]float64{float64(secondary.R), float64(secondary.G), float64(secondary.B)}
		copilotSmoothSector = [3]float64{0, 0, 0}
		copilotSmoothSector[slotIdx] = 1.0
		copilotSmoothWheelEnv = wheelTarget
		return primary, secondary, copilotSmoothSector, copilotSmoothWheelEnv
	}

	if dt < 0.004 {
		dt = 0.004
	} else if dt > 0.12 {
		dt = 0.12
	}
	alpha := 1.0 - math.Exp(-dt/0.18)

	copilotSmoothPrimary[0] += (float64(primary.R) - copilotSmoothPrimary[0]) * alpha
	copilotSmoothPrimary[1] += (float64(primary.G) - copilotSmoothPrimary[1]) * alpha
	copilotSmoothPrimary[2] += (float64(primary.B) - copilotSmoothPrimary[2]) * alpha

	copilotSmoothSecondary[0] += (float64(secondary.R) - copilotSmoothSecondary[0]) * alpha
	copilotSmoothSecondary[1] += (float64(secondary.G) - copilotSmoothSecondary[1]) * alpha
	copilotSmoothSecondary[2] += (float64(secondary.B) - copilotSmoothSecondary[2]) * alpha

	for i := 0; i < 3; i++ {
		tgt := 0.0
		if i == slotIdx {
			tgt = 1.0
		}
		copilotSmoothSector[i] += (tgt - copilotSmoothSector[i]) * alpha
	}
	copilotSmoothWheelEnv += (wheelTarget - copilotSmoothWheelEnv) * alpha

	pOut := openrgb.Color{
		R: uint8(math.Round(math.Max(0, math.Min(255, copilotSmoothPrimary[0])))),
		G: uint8(math.Round(math.Max(0, math.Min(255, copilotSmoothPrimary[1])))),
		B: uint8(math.Round(math.Max(0, math.Min(255, copilotSmoothPrimary[2])))),
	}
	sOut := openrgb.Color{
		R: uint8(math.Round(math.Max(0, math.Min(255, copilotSmoothSecondary[0])))),
		G: uint8(math.Round(math.Max(0, math.Min(255, copilotSmoothSecondary[1])))),
		B: uint8(math.Round(math.Max(0, math.Min(255, copilotSmoothSecondary[2])))),
	}
	return pOut, sOut, copilotSmoothSector, copilotSmoothWheelEnv
}

func isCopilotOverlayAnimating(ptt CopilotPTTState) bool {
	copilotOverlaySmoothMu.Lock()
	defer copilotOverlaySmoothMu.Unlock()
	if !copilotSmoothSeeded {
		return false
	}
	wheelTarget := 0.0
	if ptt.WheelOpen {
		wheelTarget = 1.0
	}
	if math.Abs(wheelTarget-copilotSmoothWheelEnv) > 0.015 {
		return true
	}
	if math.Abs(float64(ptt.ButtonColor.R)-copilotSmoothPrimary[0]) > 1.2 ||
		math.Abs(float64(ptt.ButtonColor.G)-copilotSmoothPrimary[1]) > 1.2 ||
		math.Abs(float64(ptt.ButtonColor.B)-copilotSmoothPrimary[2]) > 1.2 {
		return true
	}
	return false
}

func applyCopilotServiceOverlay(payload *[LEDPayloadLen]byte, ptt CopilotPTTState) {
	colWhite := openrgb.Color{R: 255, G: 255, B: 255}
	slot := GetCopilotWheelPalette(ptt.WheelIndex)
	colPrimary, colSecondary, sectorWeights, wheelEnv := smoothCopilotPalette(ptt.ButtonColor, ptt.SecondaryColor, slot.Index, ptt.WheelOpen)
	tSec := float64(time.Now().UnixMilli()%60000) / 1000.0

	// 1. Long-Press App Launch Burst (<750ms) — Highest visual priority
	if ptt.LaunchActive {
		launchSlot := GetCopilotWheelPalette(ptt.LaunchedIndex)
		prog := math.Max(0.0, math.Min(1.0, ptt.LaunchElapsed.Seconds()/copilotLaunchBurstDuration.Seconds()))
		env := math.Pow(1.0-prog, 1.35)

		// Center button flashes Diamond White then settles into the launched slot's primary color
		centerFlash := math.Max(0.0, 1.0-prog*2.2)
		centerCol := blendRGB(launchSlot.Primary, colWhite, centerFlash)
		setPayloadColor(payload, CopilotMatrixIdx, centerCol)

		if !ptt.HaloEnabled {
			return
		}

		// Expanding radial shockwave across Rows 4..5, Cols 8..15
		waveRadius := 0.4 + prog*3.8
		for r := 4; r <= 5; r++ {
			for c := 8; c <= 15; c++ {
				if r == CopilotRow && c == CopilotCol {
					continue
				}
				dr := float64(r-CopilotRow) * 1.15
				dc := float64(c - CopilotCol)
				dist := math.Hypot(dr, dc)
				ringDiff := dist - waveRadius
				waveFront := math.Exp(-ringDiff*ringDiff*2.6) * env
				innerGlow := math.Max(0.0, 1.0-dist/3.5) * env * 0.55
				alpha := math.Min(0.95, waveFront+innerGlow)
				if alpha <= 0.02 {
					continue
				}
				trailCol := blendRGB(launchSlot.Secondary, launchSlot.Primary, 0.5+0.5*math.Cos(dist*1.4-prog*6.0))
				burstCol := blendRGB(trailCol, colWhite, math.Min(1.0, waveFront*0.85))
				idx := r*21 + c
				baseCol := getPayloadColor(payload, idx)
				setPayloadColor(payload, idx, blendRGB(baseCol, burstCol, alpha))
			}
		}
		return
	}

	// 2. Hold-to-Launch Charge (0..380ms hold before long-press fires)
	if ptt.Held {
		prog := math.Max(0.0, math.Min(1.0, ptt.HoldProgress))
		// Supercharge center button from slot primary -> secondary -> Diamond White
		centerCol := blendRGB(colPrimary, colSecondary, math.Min(1.0, prog*1.3))
		centerCol = blendRGB(centerCol, colWhite, math.Pow(prog, 1.5)*0.88)
		setPayloadColor(payload, CopilotMatrixIdx, centerCol)

		if !ptt.HaloEnabled {
			return
		}

		// 360-degree clockwise charge arc around Copilot key (starting at top -pi/2)
		chargeAngle := prog * 2.0 * math.Pi
		maxRadius := 1.2 + 2.2*prog
		for r := 4; r <= 5; r++ {
			for c := 8; c <= 15; c++ {
				if r == CopilotRow && c == CopilotCol {
					continue
				}
				dr := float64(r-CopilotRow) * 1.15
				dc := float64(c - CopilotCol)
				dist := math.Hypot(dr, dc)
				if dist > maxRadius {
					continue
				}
				// Clockwise angle starting from 12 o'clock (-pi/2)
				ang := math.Atan2(dr, dc) + math.Pi/2.0
				if ang < 0 {
					ang += 2.0 * math.Pi
				}
				var arcWeight float64
				if ang <= chargeAngle {
					arcWeight = 1.0
				} else {
					diff := ang - chargeAngle
					arcWeight = math.Exp(-diff * diff * 4.5)
				}
				radial := math.Max(0.0, 1.0-dist/(maxRadius+0.35))
				alpha := math.Min(0.92, radial*arcWeight*(0.45+0.55*prog))
				if alpha <= 0.02 {
					continue
				}
				headDist := math.Abs(ang - chargeAngle)
				headFlash := math.Exp(-headDist*headDist*6.0) * prog
				haloCol := blendRGB(colSecondary, colPrimary, radial)
				haloCol = blendRGB(haloCol, colWhite, headFlash*0.80)
				idx := r*21 + c
				baseCol := getPayloadColor(payload, idx)
				setPayloadColor(payload, idx, blendRGB(baseCol, haloCol, alpha))
			}
		}
		return
	}

	// 3. Short-Press Tap / Slot Cycle Ripple (<480ms)
	if ptt.ShortPressActive {
		prog := math.Max(0.0, math.Min(1.0, ptt.ShortPressElapsed.Seconds()/copilotShortPressDuration.Seconds()))
		flash := math.Pow(1.0-prog, 1.8)
		centerCol := blendRGB(colPrimary, colWhite, flash*0.78)
		setPayloadColor(payload, CopilotMatrixIdx, centerCol)

		if !ptt.HaloEnabled {
			return
		}

		// Rotational 120-degree sweep + crisp radial ripple in the newly selected slot's color
		sweepAngle := (-math.Pi / 2.0) + float64(slot.Index)*(2.0*math.Pi/3.0) - (1.0-prog)*(2.0*math.Pi/3.0)
		rippleRadius := 0.6 + prog*2.9
		env := math.Pow(1.0-prog, 1.15)

		for r := 4; r <= 5; r++ {
			for c := 8; c <= 15; c++ {
				if r == CopilotRow && c == CopilotCol {
					continue
				}
				dr := float64(r-CopilotRow) * 1.15
				dc := float64(c - CopilotCol)
				dist := math.Hypot(dr, dc)
				if dist > 3.4 {
					continue
				}
				ringDiff := dist - rippleRadius
				ripple := math.Exp(-ringDiff * ringDiff * 3.2)
				ang := math.Atan2(dr, dc)
				angDiff := math.Sin((ang - sweepAngle) / 2.0)
				beam := math.Exp(-angDiff * angDiff * 3.5)

				alpha := math.Min(0.90, (ripple*0.72+beam*0.48)*env)
				if alpha <= 0.02 {
					continue
				}
				haloCol := blendRGB(colSecondary, colPrimary, beam)
				haloCol = blendRGB(haloCol, colWhite, ripple*flash*0.55)
				idx := r*21 + c
				baseCol := getPayloadColor(payload, idx)
				setPayloadColor(payload, idx, blendRGB(baseCol, haloCol, alpha))
			}
		}
		return
	}

	// 4. Liquid Glass Wheel Open State — 3-Zone Radial Halo + Active Slot Spotlight (with smooth fade-in/out)
	if wheelEnv > 0.02 {
		pulse := 0.5 + 0.5*math.Sin(tSec*3.4*2.0*math.Pi)
		centerCol := blendRGB(colPrimary, colWhite, pulse*0.42*wheelEnv)
		setPayloadColor(payload, CopilotMatrixIdx, centerCol)

		if !ptt.HaloEnabled {
			return
		}

		for r := 4; r <= 5; r++ {
			for c := 8; c <= 15; c++ {
				if r == CopilotRow && c == CopilotCol {
					continue
				}
				dr := float64(r-CopilotRow) * 1.15
				dc := float64(c - CopilotCol)
				dist := math.Hypot(dr, dc)
				if dist > 3.3 {
					continue
				}

				// Map surrounding keys to the 3 Liquid Glass Wheel sectors:
				//   - Sector 0 (Top: Row 4 Cols 10..12): Google Gemini Sky Cyan (#38BDF8)
				//   - Sector 1 (Right: Cols 12..15): Antigravity Neon Emerald (#10B981)
				//   - Sector 2 (Left: Cols 8..10): Antigravity IDE Orchid Violet (#C084FC)
				var keySector int
				if r == 4 && c >= 10 && c <= 12 {
					keySector = 0
				} else if c > CopilotCol {
					keySector = 1
				} else {
					keySector = 2
				}
				sectorPal := GetCopilotWheelPalette(keySector)
				radial := math.Max(0.0, 1.0-dist/3.4)

				selWeight := sectorWeights[keySector]
				secPulse := 0.5 + 0.5*math.Sin(tSec*4.0*2.0*math.Pi-dist*0.9)
				selAlpha := math.Min(0.86, radial*(0.58+0.30*secPulse))
				unselAlpha := math.Min(0.38, radial*0.32)
				alpha := (unselAlpha + (selAlpha-unselAlpha)*selWeight) * wheelEnv

				selCol := blendRGB(sectorPal.Primary, sectorPal.Secondary, secPulse*0.55)
				selCol = blendRGB(selCol, colWhite, secPulse*0.28)
				haloCol := blendRGB(sectorPal.Primary, selCol, selWeight)
				if alpha <= 0.02 {
					continue
				}
				idx := r*21 + c
				baseCol := getPayloadColor(payload, idx)
				setPayloadColor(payload, idx, blendRGB(baseCol, haloCol, alpha))
			}
		}
		return
	}

	// 5. Post-Hold Release Fade (if key was released before long-press threshold)
	if ptt.Active && ptt.ReleaseElapsed > 0 && ptt.ReleaseElapsed < copilotReleaseFadeDuration {
		relProg := math.Min(1.0, ptt.ReleaseElapsed.Seconds()/copilotReleaseFadeDuration.Seconds())
		fade := 0.5 * (1.0 + math.Cos(math.Pi*relProg))
		setPayloadColor(payload, CopilotMatrixIdx, blendRGB(colPrimary, colWhite, fade*0.45))
		return
	}

	// 6. Idle Ready State -> Steady slot primary color (or Prism color) on 0xAB, scaled by active/sleep ceiling
	setPayloadColor(payload, CopilotMatrixIdx, scaleByCeiling(colPrimary))
}

// applyCopilotPTTOverlay renders the physical Copilot button (Row 5, Col 11 / LED 0xAB)
// and surrounding halo (Rows 4..5, Cols 8..15) for whichever service is in charge:
//   - "copilot_service": Windows Copilot Key Service (Liquid Glass Wheel for Gemini / Antigravity / IDE)
//   - "stalwart": Stalwart Companion (Oki Hione Local Chat PTT & Nebula Buddy)
func applyCopilotPTTOverlay(payload *[LEDPayloadLen]byte, ptt CopilotPTTState) {
	if payload == nil {
		return
	}

	// 1. Companion OFF / Paused -> Turn off Copilot key LED (0xAB)
	if !ptt.ChatEnabled || ptt.StateMode < 0 {
		setPayloadColor(payload, CopilotMatrixIdx, openrgb.Color{R: 0, G: 0, B: 0})
		return
	}

	// 2. Delegate to Windows Copilot Key Service overlay when it is in charge
	if ptt.Controller == ControllerCopilotService {
		applyCopilotServiceOverlay(payload, ptt)
		return
	}

	// 3. Stalwart Companion (Oki Hione) Idle/Ready -> Steady Copilot Button Color on 0xAB, scaled by active/sleep ceiling
	if !ptt.Active && ptt.StateMode == 0 {
		setPayloadColor(payload, CopilotMatrixIdx, scaleByCeiling(ptt.ButtonColor))
		return
	}

	holdSec := ptt.HoldDuration.Seconds()
	if holdSec < 0 {
		holdSec = 0
	}

	colBtn := ptt.ButtonColor
	colIceBlue := openrgb.Color{R: 142, G: 197, B: 255} // Oki Hione Ice Blue (#8EC5FF)
	colCyan := openrgb.Color{R: 0, G: 242, B: 255}
	colIvory := openrgb.Color{R: 244, G: 239, B: 230} // Oki Hione Stage Ivory (#F4EFE6)
	colViolet := openrgb.Color{R: 138, G: 52, B: 255}

	// 4. Thinking (StateMode == 2) or Oki Hione Speaking (StateMode == 3)
	if !ptt.Held && !ptt.TapLatched && (ptt.StateMode == 2 || ptt.StateMode == 3) {
		tSec := float64(time.Now().UnixMilli()%60000) / 1000.0
		if ptt.StateMode == 2 {
			// Thinking: fast cerebral pulse between Ice Blue and Violet
			w := 0.5 + 0.5*math.Sin(tSec*4.2*2.0*math.Pi)
			setPayloadColor(payload, CopilotMatrixIdx, blendRGB(colIceBlue, colViolet, w))
		} else {
			// Speaking (Oki Hione voice active): warm vocal pulse between ButtonColor (Tally Amber) and Stage Ivory
			w := 0.5 + 0.5*math.Sin(tSec*3.2*2.0*math.Pi)
			setPayloadColor(payload, CopilotMatrixIdx, blendRGB(colBtn, colIvory, w*0.65))
		}
		return
	}

	// 5. Listening / Recording (Momentary Hold-to-Talk OR Tap-to-Toggle) + Post-Release Collapse
	charge := 1.0 - math.Exp(-holdSec/0.070)
	if charge < 0.25 {
		charge = 0.25
	}

	releaseFade := 1.0
	if !ptt.Held && !ptt.TapLatched {
		relProg := math.Min(1.0, ptt.ReleaseElapsed.Seconds()/copilotReleaseFadeDuration.Seconds())
		releaseFade = 0.5 * (1.0 + math.Cos(math.Pi*relProg))
	}

	var centerTarget openrgb.Color
	if (ptt.Held || ptt.TapLatched) && holdSec < 0.16 {
		u := holdSec / 0.16
		centerTarget = blendRGB(colIvory, colCyan, u)
	} else {
		waveA := 0.5 + 0.5*math.Sin(holdSec*2.6*2.0*math.Pi)
		waveB := 0.5 + 0.5*math.Cos(holdSec*1.4*2.0*math.Pi+0.8)
		primary := blendRGB(colBtn, colCyan, waveA*0.75)
		centerTarget = blendRGB(primary, colIvory, waveB*0.40)
	}

	setPayloadColor(payload, CopilotMatrixIdx, blendRGB(colBtn, centerTarget, math.Min(1.0, releaseFade*1.12)))

	if !ptt.HaloEnabled {
		return
	}

	// 6. Surrounding Press-and-Hold / Recording Halo (Row 4 Cols 9..14 & Row 5 Cols 8..15)
	maxRadius := (0.85 + 2.35*charge) * releaseFade
	shockRadius := math.Min(2.8, holdSec*11.0)
	shockEnv := math.Exp(-holdSec * 2.4)

	for r := 4; r <= 5; r++ {
		for c := 8; c <= 15; c++ {
			if r == CopilotRow && c == CopilotCol {
				continue
			}
			dr := float64(r-CopilotRow) * 1.15
			dc := float64(c - CopilotCol)
			dist := math.Hypot(dr, dc)
			if dist > maxRadius {
				continue
			}

			radial := math.Pow(math.Max(0.0, 1.0-dist/(maxRadius+0.20)), 1.35)
			ringDiff := dist - shockRadius
			shockWave := math.Exp(-ringDiff*ringDiff*3.0) * shockEnv

			angle := math.Atan2(dr, dc)
			orbital := 0.55 + 0.45*math.Sin(holdSec*7.2-dist*1.85+angle*1.5)
			alpha := math.Min(0.88, (radial*0.76*orbital+shockWave*0.65)*releaseFade)
			if alpha <= 0.02 {
				continue
			}

			colorMix := 0.5 + 0.5*math.Sin(holdSec*5.2-dist*1.4+angle)
			var haloCol openrgb.Color
			if dist <= 1.5 {
				haloCol = blendRGB(colBtn, colCyan, colorMix)
				haloCol = blendRGB(haloCol, colIvory, shockWave*0.55)
			} else {
				haloCol = blendRGB(colIceBlue, colBtn, colorMix)
			}

			idx := r*21 + c
			baseCol := getPayloadColor(payload, idx)
			setPayloadColor(payload, idx, blendRGB(baseCol, haloCol, alpha))
		}
	}
}

// ApplyMouseOverlay applies global brightness scaling and active Copilot Key Service / Stalwart
// Companion press, Liquid Glass Wheel, hold-charge, and launch-burst animations onto the 11 LEDs
// of the Razer Basilisk V3 ([0]=Logo, [1]=Scroll Wheel, [2..10]=9-LED Underglow Strip).
func ApplyMouseOverlay(mouseLEDs []openrgb.Color) []openrgb.Color {
	out := make([]openrgb.Color, 11)
	kbdBright, _ := GetSmoothedKeyboardBrightness()
	allBlack := true
	for i := 0; i < 11; i++ {
		var c openrgb.Color
		if i < len(mouseLEDs) {
			c = mouseLEDs[i]
		}
		if c.R > 0 || c.G > 0 || c.B > 0 {
			allBlack = false
		}
		out[i] = ApplyKeyboardBrightness(c, kbdBright)
	}

	ptt := ReadCopilotPTTState()
	if allBlack && !ptt.Held && !ptt.ShortPressActive && !ptt.LaunchActive && !ptt.TapLatched {
		return out
	}

	if ptt.Controller == ControllerCopilotService {
		// Only overlay momentary physical Copilot interactions onto the mouse
		// (never override the mouse's smooth active RGB effect just because WheelOpen is docked)
		if !ptt.Held && !ptt.ShortPressActive && !ptt.LaunchActive {
			return out
		}
		slotIdx := ptt.WheelIndex
		if ptt.LaunchActive {
			slotIdx = ptt.LaunchedIndex
		}
		pal := GetCopilotWheelPalette(slotIdx)
		tSec := float64(time.Now().UnixMilli()%60000) / 1000.0
		specWhite := openrgb.Color{R: 250, G: 253, B: 255}
		palHighlight := blendRGB(pal.Primary, specWhite, 0.45)

		if ptt.LaunchActive {
			el := ptt.LaunchElapsed.Seconds()
			env := math.Max(0.0, 1.0-el/copilotLaunchBurstDuration.Seconds())
			out[0] = blendRGB(out[0], specWhite, math.Min(1.0, env*1.2))
			out[1] = blendRGB(out[1], palHighlight, math.Min(1.0, env*1.2))
			for i := 0; i < 9; i++ {
				pos := float64(i) / 8.0
				wave := 0.5 + 0.5*math.Sin(el*18.0-math.Abs(pos-0.5)*6.0)
				col := blendRGB(pal.Primary, specWhite, wave*0.75)
				out[2+i] = blendRGB(out[2+i], col, math.Min(0.95, env*1.1))
			}
			return out
		}

		if ptt.ShortPressActive && !ptt.Held && !ptt.WheelOpen {
			el := ptt.ShortPressElapsed.Seconds()
			env := math.Max(0.0, 1.0-el/copilotShortPressDuration.Seconds())
			out[0] = blendRGB(out[0], palHighlight, env*0.92)
			out[1] = blendRGB(out[1], specWhite, env*0.92)
			for i := 0; i < 9; i++ {
				pos := math.Abs(float64(i)/8.0 - 0.5)
				ring := math.Exp(-math.Pow(pos-el*1.8, 2.0) * 18.0)
				col := blendRGB(pal.Primary, palHighlight, ring)
				out[2+i] = blendRGB(out[2+i], col, math.Min(0.92, env*(0.55+0.45*ring)))
			}
			return out
		}

		// Wheel open or Hold-to-Launch charging
		prog := ptt.HoldProgress
		pulse := 0.5 + 0.5*math.Sin(tSec*5.0*2.0*math.Pi)
		logoCol := blendRGB(pal.Primary, palHighlight, pulse*0.65)
		wheelCol := blendRGB(palHighlight, specWhite, math.Max(pulse*0.45, prog*0.85))
		out[0] = logoCol
		out[1] = wheelCol

		litLEDs := prog * 9.0
		for i := 0; i < 9; i++ {
			orbit := 0.5 + 0.5*math.Sin(tSec*6.5-float64(i)*0.7)
			stripCol := blendRGB(pal.Secondary, pal.Primary, orbit)
			alpha := 0.72
			if ptt.Held && prog > 0.05 {
				fill := math.Max(0.0, math.Min(1.0, litLEDs-float64(i)))
				if fill > 0 {
					stripCol = blendRGB(pal.Primary, specWhite, fill*0.55+prog*0.35)
					alpha = 0.94
				} else {
					stripCol = blendRGB(out[2+i], pal.Secondary, 0.45)
					alpha = 0.55
				}
			}
			out[2+i] = blendRGB(out[2+i], stripCol, alpha)
		}
		return out
	}

	// Stalwart Companion active recording / thinking / speaking
	if ptt.Active || ptt.StateMode >= 2 {
		tSec := float64(time.Now().UnixMilli()%60000) / 1000.0
		colBtn := ptt.ButtonColor
		colCyan := openrgb.Color{R: 0, G: 242, B: 255}
		colIvory := openrgb.Color{R: 244, G: 239, B: 230}
		w := 0.5 + 0.5*math.Sin(tSec*3.8*2.0*math.Pi)
		accent := blendRGB(colBtn, colCyan, w)
		out[0] = accent
		out[1] = blendRGB(accent, colIvory, 0.45)
		for i := 0; i < 9; i++ {
			wave := 0.5 + 0.5*math.Sin(tSec*5.2-float64(i)*0.65)
			out[2+i] = blendRGB(out[2+i], blendRGB(colBtn, colCyan, wave), 0.80)
		}
	}
	return out
}

