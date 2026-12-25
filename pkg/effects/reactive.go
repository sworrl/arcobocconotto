package effects

import (
	"context"
	"encoding/binary"
	"math"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"syscall"
	"time"

	"arcobocconotto/pkg/openrgb"
	"arcobocconotto/pkg/redragon"
)

// KeyCoord represents a physical key's row and column span on the 6x21 (6x20 Clevo ITE) matrix.
type KeyCoord struct {
	Row  int
	Cols []int
}

// RippleEvent represents an active expanding shockwave or laser burst from a keypress.
type RippleEvent struct {
	Row   float64
	Col   float64
	Start time.Time
	Hue   float64
}

// KeyTracker monitors Linux evdev keyboard devices (/dev/input/event*) in non-blocking
// read-only mode (without EVIOCGRAB, so zero impact on Wayland/X11 input latency)
// and tracks live keypress coordinates, heatmaps, ripples, and cursor trails.
type KeyTracker struct {
	mu          sync.Mutex
	started     bool
	lastPress   [6][21]time.Time
	keyHue      [6][21]float64
	heat        [6][21]float64
	heatUpdated time.Time
	ripples     []RippleEvent
	cursorRow   float64
	cursorCol   float64
	targetRow   float64
	targetCol   float64
	lastKeyTime time.Time
	hueCounter  float64
	recentTimes []time.Time
}

var globalKeyTracker = &KeyTracker{
	cursorRow: 2.5,
	cursorCol: 9.5,
	targetRow: 2.5,
	targetCol: 9.5,
}

// Linux evdev keycode (KEY_*) to Clevo X580WNT-G / 6x20 matrix coordinate table.
// Wide keys include all physical LED columns under the keycap.
var evdevKeyMap = map[uint16]KeyCoord{
	// Row 0: ESC, F1..F12, PRSC, INS, DEL, HOME, END, PGUP, PGDN
	1:   {0, []int{0}},  // KEY_ESC
	59:  {0, []int{1}},  // KEY_F1
	60:  {0, []int{2}},  // KEY_F2
	61:  {0, []int{3}},  // KEY_F3
	62:  {0, []int{4}},  // KEY_F4
	63:  {0, []int{5}},  // KEY_F5
	64:  {0, []int{6}},  // KEY_F6
	65:  {0, []int{7}},  // KEY_F7
	66:  {0, []int{8}},  // KEY_F8
	67:  {0, []int{9}},  // KEY_F9
	68:  {0, []int{10}}, // KEY_F10
	87:  {0, []int{11}}, // KEY_F11
	88:  {0, []int{12}}, // KEY_F12
	99:  {0, []int{13}}, // KEY_SYSRQ / PRSC
	70:  {0, []int{13}}, // KEY_SCROLLLOCK
	110: {0, []int{14}}, // KEY_INSERT
	111: {0, []int{15}}, // KEY_DELETE
	102: {0, []int{16}}, // KEY_HOME
	107: {0, []int{17}}, // KEY_END
	104: {0, []int{18}}, // KEY_PAGEUP
	109: {0, []int{19}}, // KEY_PAGEDOWN

	// Row 1: `, 1..0, -, =, BSPC (wide), NMLK, KP/, KP*, KP-
	41: {1, []int{0}},      // KEY_GRAVE
	2:  {1, []int{1}},      // KEY_1
	3:  {1, []int{2}},      // KEY_2
	4:  {1, []int{3}},      // KEY_3
	5:  {1, []int{4}},      // KEY_4
	6:  {1, []int{5}},      // KEY_5
	7:  {1, []int{6}},      // KEY_6
	8:  {1, []int{7}},      // KEY_7
	9:  {1, []int{8}},      // KEY_8
	10: {1, []int{9}},      // KEY_9
	11: {1, []int{10}},     // KEY_0
	12: {1, []int{11}},     // KEY_MINUS
	13: {1, []int{12, 13}}, // KEY_EQUAL
	14: {1, []int{14, 15}}, // KEY_BACKSPACE (2 LEDs)
	69: {1, []int{16}},     // KEY_NUMLOCK
	98: {1, []int{17}},     // KEY_KPSLASH
	55: {1, []int{18}},     // KEY_KPASTERISK
	74: {1, []int{19}},     // KEY_KPMINUS

	// Row 2: TAB (wide), Q..P, [, ], \, KP7, KP8, KP9, KP+
	15: {2, []int{0, 1}},   // KEY_TAB (2 LEDs)
	16: {2, []int{2}},      // KEY_Q
	17: {2, []int{3}},      // KEY_W
	18: {2, []int{4}},      // KEY_E
	19: {2, []int{5}},      // KEY_R
	20: {2, []int{6}},      // KEY_T
	21: {2, []int{7}},      // KEY_Y
	22: {2, []int{8}},      // KEY_U
	23: {2, []int{9}},      // KEY_I
	24: {2, []int{10}},     // KEY_O
	25: {2, []int{11}},     // KEY_P
	26: {2, []int{12}},     // KEY_LEFTBRACE
	27: {2, []int{13}},     // KEY_RIGHTBRACE
	43: {2, []int{14, 15}}, // KEY_BACKSLASH
	71: {2, []int{16}},     // KEY_KP7
	72: {2, []int{17}},     // KEY_KP8
	73: {2, []int{18}},     // KEY_KP9
	78: {2, []int{19}},     // KEY_KPPLUS

	// Row 3: CAPSLOCK (2 LEDs: 0, 1), A..L, ;, ', ENTER (wide), KP4, KP5, KP6
	58: {3, []int{0, 1}},      // KEY_CAPSLOCK (2 LEDs)
	30: {3, []int{2}},         // KEY_A
	31: {3, []int{3}},         // KEY_S
	32: {3, []int{4}},         // KEY_D
	33: {3, []int{5}},         // KEY_F
	34: {3, []int{6}},         // KEY_G
	35: {3, []int{7}},         // KEY_H
	36: {3, []int{8}},         // KEY_J
	37: {3, []int{9}},         // KEY_K
	38: {3, []int{10}},        // KEY_L
	39: {3, []int{11}},        // KEY_SEMICOLON
	40: {3, []int{12}},        // KEY_APOSTROPHE
	28: {3, []int{13, 14, 15}}, // KEY_ENTER (wide)
	75: {3, []int{16}},        // KEY_KP4
	76: {3, []int{17}},        // KEY_KP5
	77: {3, []int{18}},        // KEY_KP6

	// Row 4: LSHIFT (wide), Z../, RSHIFT (wide), UP, KP1, KP2, KP3, KPENTER
	42:  {4, []int{0, 1, 2}}, // KEY_LEFTSHIFT (wide)
	86:  {4, []int{2}},       // KEY_102ND (ISO backslash if present)
	44:  {4, []int{3}},       // KEY_Z
	45:  {4, []int{4}},       // KEY_X
	46:  {4, []int{5}},       // KEY_C
	47:  {4, []int{6}},       // KEY_V
	48:  {4, []int{7}},       // KEY_B
	49:  {4, []int{8}},       // KEY_N
	50:  {4, []int{9}},       // KEY_M
	51:  {4, []int{10}},      // KEY_COMMA
	52:  {4, []int{11}},      // KEY_DOT
	53:  {4, []int{12}},      // KEY_SLASH
	54:  {4, []int{13, 14}},  // KEY_RIGHTSHIFT (wide)
	103: {4, []int{15}},      // KEY_UP
	79:  {4, []int{16}},      // KEY_KP1
	80:  {4, []int{17}},      // KEY_KP2
	81:  {4, []int{18}},      // KEY_KP3
	96:  {4, []int{19}},      // KEY_KPENTER

	// Row 5: LCTRL, FN, LWIN, LALT, SPACE (5 LEDs: 5..9), RALT, COPILOT/MENU, RCTRL, LEFT, DOWN, RIGHT, KP0, KP.
	29:  {5, []int{0, 1}},            // KEY_LEFTCTRL
	125: {5, []int{3}},               // KEY_LEFTMETA (Super/Win)
	56:  {5, []int{4}},               // KEY_LEFTALT
	57:  {5, []int{5, 6, 7, 8, 9}},   // KEY_SPACE (all LEDs under Spacebar)
	100: {5, []int{10}},              // KEY_RIGHTALT
	127: {5, []int{11}},              // KEY_COMPOSE (Menu / Copilot)
	193: {5, []int{11}},              // KEY_F23 (Windows 11 / Clevo Copilot PTT key)
	194: {5, []int{11}},              // KEY_F24
	583: {5, []int{11}},              // KEY_ASSISTANT (Copilot key)
	97:  {5, []int{12, 13}},          // KEY_RIGHTCTRL
	105: {5, []int{14}},              // KEY_LEFT
	108: {5, []int{15}},              // KEY_DOWN
	106: {5, []int{16}},              // KEY_RIGHT
	82:  {5, []int{17}},              // KEY_KP0
	83:  {5, []int{18}},              // KEY_KPDOT
}

func (kt *KeyTracker) EnsureStarted() {
	kt.mu.Lock()
	if kt.started {
		kt.mu.Unlock()
		return
	}
	kt.started = true
	kt.heatUpdated = time.Now()
	kt.mu.Unlock()

	go kt.listenLoop()
	go kt.listenPlatformLoop()
}

func findKeyboardEventDevices() []string {
	var paths []string
	matches, _ := filepath.Glob("/sys/class/input/event*/device/name")
	for _, m := range matches {
		data, err := os.ReadFile(m)
		if err != nil {
			continue
		}
		name := strings.ToLower(strings.TrimSpace(string(data)))
		if strings.Contains(name, "keyboard") || strings.Contains(name, "kbd") || strings.Contains(name, "intel hid") {
			evName := filepath.Base(filepath.Dir(filepath.Dir(m)))
			devPath := filepath.Join("/dev/input", evName)
			paths = append(paths, devPath)
		}
	}
	return paths
}

func (kt *KeyTracker) listenLoop() {
	opened := make(map[string]*os.File)
	for {
		candidates := findKeyboardEventDevices()
		for _, p := range candidates {
			if _, exists := opened[p]; exists {
				continue
			}
			f, err := os.OpenFile(p, os.O_RDONLY|syscall.O_NONBLOCK, 0)
			if err == nil {
				opened[p] = f
				go kt.readDeviceEvents(p, f, opened)
			}
		}
		time.Sleep(3 * time.Second)
	}
}

func (kt *KeyTracker) readDeviceEvents(path string, f *os.File, opened map[string]*os.File) {
	defer func() {
		f.Close()
		kt.mu.Lock()
		delete(opened, path)
		kt.mu.Unlock()
	}()

	// 64-bit Linux input_event is 24 bytes:
	// [0..7]   tv_sec (int64)
	// [8..15]  tv_usec (int64)
	// [16..17] type (uint16) - EV_KEY == 1
	// [18..19] code (uint16) - KEY_*
	// [20..23] value (int32) - 1 = press, 2 = repeat, 0 = release
	buf := make([]byte, 24*16)
	for {
		n, err := f.Read(buf)
		if n >= 24 {
			now := time.Now()
			for offset := 0; offset+24 <= n; offset += 24 {
				evType := binary.LittleEndian.Uint16(buf[offset+16 : offset+18])
				evCode := binary.LittleEndian.Uint16(buf[offset+18 : offset+20])
				evVal := int32(binary.LittleEndian.Uint32(buf[offset+20 : offset+24]))
				if evType == 1 && (evVal == 1 || evVal == 2) {
					kt.recordKeyPress(evCode, evVal == 1, now)
				}
			}
		}
		if err != nil {
			if err == syscall.EAGAIN || err == syscall.EWOULDBLOCK {
				time.Sleep(8 * time.Millisecond)
				continue
			}
			return
		}
	}
}

func (kt *KeyTracker) recordKeyPress(code uint16, isInitialPress bool, now time.Time) {
	coord, ok := evdevKeyMap[code]
	if !ok {
		// Fallback deterministic position for any unmapped multimedia/fn key
		r := int(code%5) + 1
		c := int((code*7)%18) + 1
		coord = KeyCoord{Row: r, Cols: []int{c}}
	}

	kt.mu.Lock()
	defer kt.mu.Unlock()

	kt.hueCounter = math.Mod(kt.hueCounter+0.075, 1.0)
	h := kt.hueCounter

	centerCol := 0.0
	for _, c := range coord.Cols {
		if coord.Row >= 0 && coord.Row < 6 && c >= 0 && c < 21 {
			kt.lastPress[coord.Row][c] = now
			kt.keyHue[coord.Row][c] = h
			boost := 0.55
			if !isInitialPress {
				boost = 0.22
			}
			kt.heat[coord.Row][c] = math.Min(1.0, kt.heat[coord.Row][c]+boost)
		}
		centerCol += float64(c)
	}
	if len(coord.Cols) > 0 {
		centerCol /= float64(len(coord.Cols))
	}

	kt.targetRow = float64(coord.Row)
	kt.targetCol = centerCol
	kt.lastKeyTime = now

	if isInitialPress {
		kt.ripples = append(kt.ripples, RippleEvent{
			Row:   float64(coord.Row),
			Col:   centerCol,
			Start: now,
			Hue:   h,
		})
		if len(kt.ripples) > 28 {
			kt.ripples = kt.ripples[len(kt.ripples)-28:]
		}
		kt.recentTimes = append(kt.recentTimes, now)
		if len(kt.recentTimes) > 80 {
			kt.recentTimes = kt.recentTimes[len(kt.recentTimes)-80:]
		}
	}
}

// RecordControllerPress injects an 8BitDo controller button press or stick/trigger action
// directly into KeyTracker at a specific spatial matrix coordinate and hue so all reactive effects
// (key_ripple, type_follow, key_heatmap, key_matrix_rain, key_crosshair, key_synth_wave) react
// seamlessly to controller gameplay.
func (kt *KeyTracker) RecordControllerPress(row, col, hue float64, isInitialPress bool, now time.Time) {
	kt.mu.Lock()
	defer kt.mu.Unlock()

	rIdx := int(math.Round(row))
	if rIdx < 0 {
		rIdx = 0
	} else if rIdx > 5 {
		rIdx = 5
	}
	cIdx := int(math.Round(col))
	if cIdx < 0 {
		cIdx = 0
	} else if cIdx > 20 {
		cIdx = 20
	}

	for dr := -1; dr <= 1; dr++ {
		for dc := -1; dc <= 1; dc++ {
			rr := rIdx + dr
			cc := cIdx + dc
			if rr >= 0 && rr < 6 && cc >= 0 && cc < 21 {
				boost := 0.28
				if dr == 0 && dc == 0 {
					kt.lastPress[rr][cc] = now
					kt.keyHue[rr][cc] = hue
					boost = 0.65
				}
				if !isInitialPress {
					boost *= 0.4
				}
				kt.heat[rr][cc] = math.Min(1.0, kt.heat[rr][cc]+boost)
			}
		}
	}

	kt.targetRow = row
	kt.targetCol = col
	kt.lastKeyTime = now

	if isInitialPress {
		kt.ripples = append(kt.ripples, RippleEvent{
			Row:   row,
			Col:   col,
			Start: now,
			Hue:   hue,
		})
		if len(kt.ripples) > 28 {
			kt.ripples = kt.ripples[len(kt.ripples)-28:]
		}
		kt.recentTimes = append(kt.recentTimes, now)
		if len(kt.recentTimes) > 80 {
			kt.recentTimes = kt.recentTimes[len(kt.recentTimes)-80:]
		}
	}
}

// ReactiveSnapshot holds an immutable frame snapshot of live keypress state for rendering.
type ReactiveSnapshot struct {
	Now          time.Time
	LastPress    [6][21]time.Time
	KeyHue       [6][21]float64
	Heat         [6][21]float64
	Ripples      []RippleEvent
	CursorRow    float64
	CursorCol    float64
	LastKeyTime  time.Time
	KeysPerSec   float64
}

func (kt *KeyTracker) Snapshot() ReactiveSnapshot {
	kt.mu.Lock()
	defer kt.mu.Unlock()

	now := time.Now()
	dt := now.Sub(kt.heatUpdated).Seconds()
	if dt > 0 {
		decay := math.Exp(-dt / 5.5) // 5.5s thermal half-life
		for r := 0; r < 6; r++ {
			for c := 0; c < 21; c++ {
				kt.heat[r][c] *= decay
				if kt.heat[r][c] < 0.01 {
					kt.heat[r][c] = 0
				}
			}
		}
		// Smoothly glide typing cursor toward target key
		lerp := math.Min(1.0, dt*18.0)
		kt.cursorRow += (kt.targetRow - kt.cursorRow) * lerp
		kt.cursorCol += (kt.targetCol - kt.cursorCol) * lerp
		kt.heatUpdated = now
	}

	// Prune expired ripples (> 1.8s old)
	validRipples := kt.ripples[:0]
	for _, rp := range kt.ripples {
		if now.Sub(rp.Start).Seconds() < 1.8 {
			validRipples = append(validRipples, rp)
		}
	}
	kt.ripples = validRipples

	// Prune recent keypresses (> 4.0s old) to compute live keys/sec
	validTimes := kt.recentTimes[:0]
	for _, t := range kt.recentTimes {
		if now.Sub(t).Seconds() < 4.0 {
			validTimes = append(validTimes, t)
		}
	}
	kt.recentTimes = validTimes

	var ripplesCopy []RippleEvent
	if len(kt.ripples) > 0 {
		ripplesCopy = make([]RippleEvent, len(kt.ripples))
		copy(ripplesCopy, kt.ripples)
	}

	return ReactiveSnapshot{
		Now:         now,
		LastPress:   kt.lastPress,
		KeyHue:      kt.keyHue,
		Heat:        kt.heat,
		Ripples:     ripplesCopy,
		CursorRow:   kt.cursorRow,
		CursorCol:   kt.cursorCol,
		LastKeyTime: kt.lastKeyTime,
		KeysPerSec:  float64(len(kt.recentTimes)) / 4.0,
	}
}

func addColor(a, b openrgb.Color) openrgb.Color {
	r := int(a.R) + int(b.R)
	g := int(a.G) + int(b.G)
	bl := int(a.B) + int(b.B)
	if r > 255 {
		r = 255
	}
	if g > 255 {
		g = 255
	}
	if bl > 255 {
		bl = 255
	}
	return openrgb.Color{R: uint8(r), G: uint8(g), B: uint8(bl)}
}

// runReactiveKeyboardEffect runs a 40 FPS keypress-reactive effect across the keyboard and fleet.
func runReactiveKeyboardEffect(
	ctx context.Context,
	fleet *openrgb.Fleet,
	renderKey func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color,
) error {
	globalKeyTracker.EnsureStarted()
	ticker := time.NewTicker(25 * time.Millisecond) // 40 FPS
	defer ticker.Stop()

	start := time.Now()
	kbdColors := make([]openrgb.Color, 126)

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t := time.Since(start).Seconds()
			snap := globalKeyTracker.Snapshot()

			var avgR, avgG, avgB int
			for row := 0; row < 6; row++ {
				for col := 0; col < 21; col++ {
					c := renderKey(row, col, t, &snap)
					kbdColors[row*21+col] = c
					avgR += int(c.R)
					avgG += int(c.G)
					avgB += int(c.B)
				}
			}

			arrays := make(map[int][]openrgb.Color)
			for zi, z := range fleet.Zones {
				if zi == KeyboardZone {
					buf := make([]openrgb.Color, len(kbdColors))
					copy(buf, kbdColors)
					arrays[zi] = buf
				} else if z.LEDCount > 0 {
					// Mirror reactive energy onto any connected mouse/chassis zones
					zoneCols := make([]openrgb.Color, z.LEDCount)
					for i := 0; i < z.LEDCount; i++ {
						srcCol := (i * 20) / maxInt(1, z.LEDCount)
						zoneCols[i] = kbdColors[2*21+srcCol]
					}
					arrays[zi] = zoneCols
				}
			}
			fleet.SetZoneLEDArraysReactive(arrays)
		}
	}
}

func maxInt(a, b int) int {
	if a > b {
		return a
	}
	return b
}

func minInt(a, b int) int {
	if a < b {
		return a
	}
	return b
}

func rgbToHSVLocal(c openrgb.Color) (float64, float64, float64) {
	r := float64(c.R) / 255.0
	g := float64(c.G) / 255.0
	b := float64(c.B) / 255.0
	maxV := math.Max(r, math.Max(g, b))
	minV := math.Min(r, math.Min(g, b))
	d := maxV - minV
	var h, s float64
	if maxV > 0 {
		s = d / maxV
	}
	if d > 0 {
		switch maxV {
		case r:
			h = (g - b) / d
			if g < b {
				h += 6.0
			}
		case g:
			h = (b-r)/d + 2.0
		case b:
			h = (r-g)/d + 4.0
		}
		h /= 6.0
	}
	return h, s, maxV
}

func init() {
	// 1. Type Follow (Comet Trail & Gliding Cursor)
	Register("type_follow", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runReactiveKeyboardEffect(ctx, fleet, func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color {
			// Readable cyber-midnight ambient base so every key legend is legible in the dark
			ambientHue := math.Mod(0.58+float64(col)*0.008+math.Sin(t*0.7+float64(row)*0.4)*0.03, 1.0)
			base := HSVToColor(ambientHue, 0.82, 0.24)

			// 1. Smooth gliding cursor halo that follows the active typing position
			idleAge := snap.Now.Sub(snap.LastKeyTime).Seconds()
			if !snap.LastKeyTime.IsZero() && idleAge < 4.0 {
				dr := (float64(row) - snap.CursorRow) * 1.35
				dc := float64(col) - snap.CursorCol
				dist := math.Sqrt(dr*dr + dc*dc)
				if dist < 2.8 {
					fade := math.Max(0, 1.0-idleAge/4.0)
					halo := math.Pow(1.0-dist/2.8, 2.0) * fade
					cursorCol := HSVToColor(math.Mod(t*0.35, 1.0), 0.75, 0.85*halo)
					base = addColor(base, cursorCol)
				}
			}

			// 2. Direct key trail decay: White-Hot -> Electric Cyan -> Neon Magenta -> Deep Violet
			lp := snap.LastPress[row][col]
			if !lp.IsZero() {
				age := snap.Now.Sub(lp).Seconds()
				if age >= 0 && age < 2.8 {
					norm := age / 2.8
					intensity := math.Pow(1.0-norm, 1.65)
					var trail openrgb.Color
					if age < 0.14 {
						// Crisp white-cyan strike flash
						trail = Blend(openrgb.Color{R: 255, G: 255, B: 255}, openrgb.Color{R: 0, G: 255, B: 230}, age/0.14)
					} else {
						// Smoothly shift hue along the cooling comet tail
						h := math.Mod(snap.KeyHue[row][col]+age*0.28, 1.0)
						trail = HSVToColor(h, 0.95, intensity)
					}
					base = addColor(base, trail)
				}
			}
			return base
		})
	})

	// 2. Press & Ripple (2D Expanding Shockwave Rings)
	Register("key_ripple", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runReactiveKeyboardEffect(ctx, fleet, func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color {
			// Readable deep twilight-teal ambient backlight
			ambientHue := math.Mod(0.62+float64(col)*0.006+math.Sin(t*0.5)*0.02, 1.0)
			out := HSVToColor(ambientHue, 0.85, 0.22)

			// Sum all active 2D circular shockwaves
			for _, rp := range snap.Ripples {
				age := snap.Now.Sub(rp.Start).Seconds()
				if age < 0 || age > 1.5 {
					continue
				}
				dr := (float64(row) - rp.Row) * 1.65 // Aspect-ratio corrected for 20x6 keyboard
				dc := float64(col) - rp.Col
				dist := math.Sqrt(dr*dr + dc*dc)

				radius := age * 21.0 // Wave expands at 21 keys/sec
				ringDist := math.Abs(dist - radius)
				ringWidth := 1.85
				if ringDist < ringWidth {
					env := math.Cos((ringDist / ringWidth) * (math.Pi / 2.0))
					fade := math.Pow(1.0-age/1.5, 1.35)
					amp := env * env * fade
					h := math.Mod(rp.Hue+dist*0.035, 1.0)
					s := 0.92
					if dist < 1.2 && age < 0.15 {
						s = 0.25 // Bright white-core center on key impact
					}
					waveCol := HSVToColor(h, s, amp)
					out = addColor(out, waveCol)
				}
			}

			// Keep the pressed key glowing briefly after impact
			lp := snap.LastPress[row][col]
			if !lp.IsZero() {
				age := snap.Now.Sub(lp).Seconds()
				if age >= 0 && age < 0.65 {
					core := HSVToColor(snap.KeyHue[row][col], 0.5, (1.0-age/0.65)*0.9)
					out = addColor(out, core)
				}
			}
			return out
		})
	})

	// 3. Laser Crosshair (Row & Column Laser Beams on Keypress)
	Register("key_crosshair", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runReactiveKeyboardEffect(ctx, fleet, func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color {
			// Readable dark cyber-violet ambient grid
			out := HSVToColor(math.Mod(0.76+float64(row)*0.02, 1.0), 0.85, 0.22)

			for _, rp := range snap.Ripples {
				age := snap.Now.Sub(rp.Start).Seconds()
				if age < 0 || age > 0.75 {
					continue
				}
				rIdx := int(math.Round(rp.Row))
				cIdx := int(math.Round(rp.Col))
				if row != rIdx && col != cIdx {
					continue
				}

				var dist float64
				if row == rIdx {
					dist = math.Abs(float64(col) - rp.Col)
				} else {
					dist = math.Abs(float64(row)-rp.Row) * 2.2
				}

				beamPos := age * 34.0 // High-speed laser beam
				if dist <= beamPos+1.5 {
					trailFade := math.Max(0, 1.0-(beamPos-dist)/10.0) * (1.0 - age/0.75)
					if trailFade > 0 {
						h := math.Mod(rp.Hue+0.12, 1.0)
						beamCol := HSVToColor(h, 0.85, math.Min(1.0, trailFade*1.2))
						out = addColor(out, beamCol)
					}
				}
			}

			// Direct key plasma flash
			lp := snap.LastPress[row][col]
			if !lp.IsZero() {
				age := snap.Now.Sub(lp).Seconds()
				if age >= 0 && age < 0.9 {
					flash := openrgb.Color{
						R: uint8(255 * (1.0 - age/0.9)),
						G: uint8(240 * (1.0 - age/0.9)),
						B: uint8(255 * (1.0 - age/0.9)),
					}
					out = addColor(out, flash)
				}
			}
			return out
		})
	})

	// 4. Key Supernova & Digital Ember Rain
	Register("key_supernova", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runReactiveKeyboardEffect(ctx, fleet, func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color {
			// Readable deep emerald/cyber ambient base
			out := HSVToColor(0.45+float64(row)*0.015, 0.85, 0.22)

			for _, rp := range snap.Ripples {
				age := snap.Now.Sub(rp.Start).Seconds()
				if age < 0 || age > 1.4 {
					continue
				}
				// 1. 3x3 Supernova starburst around pressed key
				dr := float64(row) - rp.Row
				dc := float64(col) - rp.Col
				dist := math.Sqrt(dr*dr + dc*dc)
				if dist < 2.3 && age < 0.55 {
					burst := (1.0 - dist/2.3) * (1.0 - age/0.55)
					out = addColor(out, HSVToColor(rp.Hue, 0.65, burst))
				}

				// 2. Digital rain / embers cascading down the pressed column & adjacent columns
				if math.Abs(dc) <= 1.0 && float64(row) >= rp.Row {
					dropRow := rp.Row + age*7.5
					dropDist := math.Abs(float64(row) - dropRow)
					if dropDist < 1.6 {
						ember := (1.0 - dropDist/1.6) * (1.0 - age/1.4)
						if math.Abs(dc) > 0.5 {
							ember *= 0.55
						}
						out = addColor(out, HSVToColor(math.Mod(rp.Hue+0.08, 1.0), 0.9, ember))
					}
				}
			}
			return out
		})
	})

	// 5. Typing Heatmap & Velocity Overdrive (Live CPU/GPU Hardware Thermal Base + Keypress Heat)
	Register("key_heatmap", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		var (
			seeded    bool
			lastPollT float64 = -10.0
			targetCPU float64 = 50.0
			targetGPU float64 = 46.0
			smoothCPU float64 = 50.0
			smoothGPU float64 = 46.0
		)
		return runReactiveKeyboardEffect(ctx, fleet, func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color {
			if row == 0 && col == 0 {
				if !seeded || t-lastPollT >= 0.10 {
					exSt := redragon.GetExhaustStatus()
					targetCPU = exSt.CPUTempC
					targetGPU = exSt.GPUTempC
					lastPollT = t
					if !seeded {
						smoothCPU = targetCPU
						smoothGPU = targetGPU
						seeded = true
					}
				}
				smoothCPU += (targetCPU - smoothCPU) * 0.08
				smoothGPU += (targetGPU - smoothGPU) * 0.08
			}

			// Smooth spatial interpolation between CPU (left chassis) and GPU (right chassis),
			// with top rows near the rear exhaust vents slightly warmer than the palmrest row.
			u := float64(col) / 20.0
			colMix := u * u * (3.0 - 2.0*u)
			rowWarmth := (1.0 - float64(row)/5.0) * 1.6
			shimmer := math.Sin(t*1.4+float64(col)*0.28+float64(row)*0.45) * 0.75
			baseTemp := smoothCPU*(1.0-colMix) + smoothGPU*colMix + rowWarmth + shimmer

			keyHeat := snap.Heat[row][col]
			speedBoost := math.Min(1.0, snap.KeysPerSec*0.08)
			effTemp := baseTemp + keyHeat*34.0 + speedBoost*6.0

			baseCol, _ := redragon.ContinuousThermalRGB(effTemp)
			hwNorm := math.Max(0.0, math.Min(1.0, (baseTemp-36.0)/48.0))

			if keyHeat < 0.015 {
				val := math.Min(1.0, 0.50+hwNorm*0.32+speedBoost*0.12)
				return Scale(baseCol, val)
			}

			val := math.Min(1.0, 0.62+hwNorm*0.20+keyHeat*0.38)
			out := Scale(baseCol, val)
			if keyHeat > 0.65 {
				// Smooth incandescent core glow on rapid repeated keystrokes
				glow := math.Min(0.70, (keyHeat-0.65)/0.35*0.70)
				out = Blend(out, openrgb.Color{R: 255, G: 240, B: 195}, glow)
			}
			return out
		})
	})

	// 6. Reactive Synthwave (Flowing Outrun Sunset + Inverted Keypress Ripples)
	Register("key_synth_wave", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runReactiveKeyboardEffect(ctx, fleet, func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color {
			// Flowing Synthwave Horizon base (readable and vibrant)
			wave := math.Sin(float64(col)*0.22 - t*1.8 + float64(row)*0.35)
			baseHue := 0.82 + wave*0.10 // Synthwave Magenta -> Violet -> Sunset Pink
			out := HSVToColor(math.Mod(baseHue+1.0, 1.0), 0.88, 0.42)

			// Inverted Electric Cyan/Gold shockwaves on keypress
			for _, rp := range snap.Ripples {
				age := snap.Now.Sub(rp.Start).Seconds()
				if age < 0 || age > 1.2 {
					continue
				}
				dr := (float64(row) - rp.Row) * 1.6
				dc := float64(col) - rp.Col
				dist := math.Sqrt(dr*dr + dc*dc)
				radius := age * 19.0
				if math.Abs(dist-radius) < 1.7 {
					env := 1.0 - math.Abs(dist-radius)/1.7
					fade := 1.0 - age/1.2
					// Opposite hue (Electric Cyan / Solar Gold)
					invCol := HSVToColor(0.50+dist*0.02, 0.9, env*fade)
					out = Blend(out, openrgb.Color{R: 0, G: 255, B: 255}, env*fade*0.85)
					out = addColor(out, Scale(invCol, 0.5))
				}
			}

			lp := snap.LastPress[row][col]
			if !lp.IsZero() {
				age := snap.Now.Sub(lp).Seconds()
				if age >= 0 && age < 0.8 {
					out = Blend(out, openrgb.Color{R: 255, G: 255, B: 180}, math.Pow(1.0-age/0.8, 1.5))
				}
			}
			return out
		})
	})

	// 7. 8BitDo Ultimate 2 Controller HUD (Ephemeral Bioluminescent Wave Pond + Kinetic Wakes + Harmonic Interference)
	Register("controller_hud", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		redragon.EnsureControllerTrackerStarted()
		// 2D shallow-water wave heightfield (current height, previous height) across the 6x21 matrix
		var waveH [6][21]float64
		var wavePrev [6][21]float64
		var waveHue [6][21]float64
		var lastSimT float64

		return runReactiveKeyboardEffect(ctx, fleet, func(row, col int, t float64, snap *ReactiveSnapshot) openrgb.Color {
			// Step the 2D wave equation once per frame when (row==0 && col==0)
			if row == 0 && col == 0 {
				if lastSimT == 0 || t-lastSimT > 0.005 {
					lastSimT = t
					ctlSt := redragon.GetControllerStatus()

					// Inject live controller thumbstick wakes & trigger surf into the wave tank using the active game's generative theme
					gTheme := ctlSt.ActiveGameTheme
					lHue, _, _ := rgbToHSVLocal(gTheme.AmbientPalette[0])
					rHue, _, _ := rgbToHSVLocal(gTheme.AmbientPalette[1])
					ltHue, _, _ := rgbToHSVLocal(gTheme.AmbientPalette[2])
					rtHue, _, _ := rgbToHSVLocal(gTheme.AmbientPalette[3])
					if sig, ok := gTheme.EventMap["LStick"]; ok {
						lHue, _, _ = rgbToHSVLocal(sig.CrestColor)
					}
					if sig, ok := gTheme.EventMap["RStick"]; ok {
						rHue, _, _ = rgbToHSVLocal(sig.CrestColor)
					}
					if sig, ok := gTheme.EventMap["LT"]; ok {
						ltHue, _, _ = rgbToHSVLocal(sig.CrestColor)
					}
					if sig, ok := gTheme.EventMap["RT"]; ok {
						rtHue, _, _ = rgbToHSVLocal(sig.CrestColor)
					}

					lMag := math.Hypot(ctlSt.Input.LeftStickX, ctlSt.Input.LeftStickY)
					rMag := math.Hypot(ctlSt.Input.RightStickX, ctlSt.Input.RightStickY)
					if lMag > 0.08 {
						lr := int(math.Round(math.Max(0, math.Min(5, 2.8-ctlSt.Input.LeftStickY*2.1))))
						lc := int(math.Round(math.Max(0, math.Min(20, 4.5+ctlSt.Input.LeftStickX*4.2))))
						waveH[lr][lc] += lMag * 0.55
						waveHue[lr][lc] = math.Mod(lHue+0.04*math.Sin(t*3.0)+1.0, 1.0)
					}
					if rMag > 0.08 {
						rr := int(math.Round(math.Max(0, math.Min(5, 2.8-ctlSt.Input.RightStickY*2.1))))
						rc := int(math.Round(math.Max(0, math.Min(20, 15.5+ctlSt.Input.RightStickX*4.2))))
						waveH[rr][rc] += rMag * 0.55
						waveHue[rr][rc] = math.Mod(rHue+0.04*math.Cos(t*3.0)+1.0, 1.0)
					}
					if ctlSt.Input.LeftTrigger > 0.08 {
						tc := int(math.Round(math.Min(10.0, ctlSt.Input.LeftTrigger*10.0)))
						waveH[0][tc] += ctlSt.Input.LeftTrigger * 0.65
						waveHue[0][tc] = ltHue
					}
					if ctlSt.Input.RightTrigger > 0.08 {
						tc := int(math.Round(math.Max(10.0, 20.0-ctlSt.Input.RightTrigger*10.0)))
						waveH[0][tc] += ctlSt.Input.RightTrigger * 0.65
						waveHue[0][tc] = rtHue
					}

					// Propagate 2D damped wave equation with soft wall reflections
					var nextH [6][21]float64
					var nextHue [6][21]float64
					for r := 0; r < 6; r++ {
						for c := 0; c < 21; c++ {
							up := waveH[maxInt(0, r-1)][c]
							dn := waveH[minInt(5, r+1)][c]
							lf := waveH[r][maxInt(0, c-1)]
							rt := waveH[r][minInt(20, c+1)]
							lap := (up + dn + lf + rt) * 0.25
							v := (lap*2.0 - wavePrev[r][c]) * 0.915
							if math.Abs(v) < 0.002 {
								v = 0
							}
							nextH[r][c] = math.Max(-1.5, math.Min(1.5, v))
							// Advect hue toward strongest neighbor wave crest
							nextHue[r][c] = waveHue[r][c]*0.82 + 0.18*(waveHue[r][maxInt(0, c-1)]+waveHue[r][minInt(20, c+1)])*0.5
						}
					}
					wavePrev = waveH
					waveH = nextH
					waveHue = nextHue
				}
			}

			rf := float64(row)
			cf := float64(col)
			gTheme := redragon.GetActiveGameTheme()
			pal := []openrgb.Color{
				gTheme.AmbientPalette[0],
				gTheme.AmbientPalette[1],
				gTheme.AmbientPalette[2],
				gTheme.AmbientPalette[3],
			}
			// Ephemeral ambient ocean / motion wave tailored to the active game or app theme
			spd := gTheme.WaveSpeedScale
			if spd <= 0 {
				spd = 1.0
			}
			var ocean float64
			var palPos float64
			switch gTheme.MotionHint {
			case "tactical_scan":
				beam := math.Cos((cf - math.Mod(t*4.2*spd, 21.0)) * 0.45)
				ocean = 0.65*beam + 0.35*math.Sin(rf*0.75-t*1.1*spd)
				palPos = t*0.34*spd + cf*0.11 + ocean*0.45
			case "neon_stream":
				s1 := math.Sin(cf*0.30 - t*2.0*spd + rf*0.25)
				s2 := math.Cos(cf*0.14 - t*1.3*spd - rf*0.35)
				ocean = (s1 + s2) * 0.5
				palPos = t*0.42*spd + cf*0.12 + rf*0.10 + ocean*0.55
			case "ember_hearth":
				s1 := math.Sin(cf*0.28 + t*1.1*spd + rf*0.55)
				s2 := math.Cos(cf*0.36 - t*0.9*spd + rf*0.42)
				ocean = (s1 + s2) * 0.5
				palPos = t*0.24*spd + (5.0-rf)*0.16 + ocean*0.60
			case "aurora_curtain":
				s1 := math.Sin(cf*0.18 + t*0.95*spd + math.Sin(rf*0.5+t*0.5))
				s2 := math.Cos(cf*0.24 - t*0.75*spd + rf*0.30)
				ocean = (s1 + s2) * 0.5
				palPos = t*0.26*spd + cf*0.08 + ocean*0.70
			case "phosphor_rain":
				drop := math.Sin(rf*0.95 - t*2.4*spd + math.Sin(cf*1.7)*2.2)
				ocean = drop * 0.85
				palPos = t*0.28*spd + cf*0.07 + rf*0.12 + drop*0.45
			default: // "ocean_swell"
				swell1 := math.Sin(cf*0.24 - t*1.25*spd + rf*0.42)
				swell2 := math.Cos(cf*0.17 + t*0.90*spd - rf*0.52)
				ocean = (swell1 + swell2) * 0.5
				palPos = t*0.30*spd + cf*0.09 + rf*0.14 + ocean*0.65
			}
			ambCol := blendPalette(pal, palPos)
			out := Scale(ambCol, 0.28+0.16*(0.5+0.5*ocean))

			// Contextual Keymap Highlights for the active game or desktop app workflow
			if hlCol, hlMix := evalContextKeyHighlight(gTheme, row, col, t); hlMix > 0 {
				out = Blend(out, hlCol, hlMix)
			}

			// Render 2D wave tank crests & troughs
			hVal := waveH[row][col]
			if math.Abs(hVal) > 0.015 {
				crestEnergy := math.Min(1.0, math.Abs(hVal)*1.15)
				hue := waveHue[row][col]
				if hVal < 0 {
					// Trough refracts toward companion palette hue
					hue = math.Mod(hue+0.12, 1.0)
					crestEnergy *= 0.55
				}
				wCol := HSVToColor(math.Mod(hue+1.0, 1.0), 0.92-crestEnergy*0.25, 1.0)
				out = Blend(out, wCol, crestEnergy*0.88)
			}

			// Overlay multi-ring expanding ripples from keypresses mapped consistently to this theme
			for _, rp := range snap.Ripples {
				age := snap.Now.Sub(rp.Start).Seconds()
				if age < 0 || age > 1.25 {
					continue
				}
				dr := (rf - rp.Row) * 1.38
				dc := cf - rp.Col
				dist := math.Hypot(dc, dr)
				front := age * (17.5 * spd)
				delta := dist - front
				if delta < 1.8 && delta > -4.8 {
					env := math.Exp(-(delta*delta)/3.2) * math.Pow(1.0-age/1.25, 1.45)
					osc := 0.5 + 0.5*math.Cos(delta*2.1)
					// Deterministic key-to-theme palette anchor so every key emits consistent game/app colors
					anchor := int(math.Round(rp.Col)*7+math.Round(rp.Row)*13) % 4
					if anchor < 0 {
						anchor += 4
					}
					crestC := gTheme.AmbientPalette[anchor]
					wakeC := gTheme.AmbientPalette[(anchor+1)%4]
					rpCol := Blend(crestC, wakeC, math.Max(0, math.Min(1, -delta/3.6)))
					out = Blend(out, rpCol, env*(0.35+0.65*osc)*0.92)
				}
			}
			return out
		})
	})
	Register("game_generative", func(ctx context.Context, fleet *openrgb.Fleet, c <-chan openrgb.Color, args []string) error {
		fn, _ := Get("controller_hud")
		return fn(ctx, fleet, c, args)
	})
}

func evalContextKeyHighlight(th redragon.GameGenerativeTheme, row, col int, t float64) (openrgb.Color, float64) {
	p0, p1, p2 := th.AmbientPalette[0], th.AmbientPalette[1], th.AmbientPalette[2]
	breath := 0.42 + 0.14*((math.Sin(t*1.6+float64(col)*0.15)+1.0)*0.5)
	isWASD := (row == 2 && col == 3) || (row == 3 && (col >= 2 && col <= 4))
	isArrows := (row == 4 && col == 15) || (row == 5 && (col >= 14 && col <= 16))
	isSpace := row == 5 && col >= 5 && col <= 9
	isEnter := row == 3 && col >= 13 && col <= 15
	isEsc := row == 0 && col == 0
	isMods := ((row == 4 || row == 5) && col <= 1) || (row == 5 && (col == 4 || col == 12 || col == 13))
	isF1ToF12 := row == 0 && col >= 1 && col <= 12
	isNumRow := row == 1 && col >= 1 && col <= 10

	switch th.KeyProfile {
	case "fps_wasd":
		if isWASD {
			return p0, breath * 1.15
		}
		if (row == 2 && (col == 2 || col == 4 || col == 5)) || (row == 3 && (col == 5 || col == 6)) || isSpace {
			return p1, breath * 0.90
		}
		if isNumRow && col <= 5 {
			return p2, breath * 0.72
		}
	case "rpg_spellbar":
		if isNumRow {
			return p1, breath * 1.05
		}
		if isF1ToF12 && col <= 4 {
			return p2, breath * 0.85
		}
		if isWASD || (row == 2 && col == 9) || (row == 4 && col == 9) {
			return p0, breath * 0.95
		}
	case "rts_grid":
		if isNumRow || isArrows {
			return p1, breath * 1.00
		}
		if isMods || (row == 3 && (col == 2 || col == 3)) || (row == 4 && col == 7) {
			return p0, breath * 0.88
		}
	case "racing_sim":
		if isWASD || isArrows || isSpace {
			return p0, breath * 1.15
		}
		if row == 2 && (col == 2 || col == 4 || col == 5) {
			return p1, breath * 0.85
		}
	case "arcade_pad", "retro_dos":
		if isWASD || isArrows || isSpace || isEnter {
			return p0, breath * 1.05
		}
		if (row == 4 && (col >= 3 && col <= 5)) || (isF1ToF12 && col <= 4) {
			return p1, breath * 0.90
		}
	case "ide_code", "terminal_shell":
		if (row == 2 && col <= 1) || isEnter || isMods || (row == 0 && (col == 5 || col == 10 || col == 11 || col == 12)) {
			return p0, breath * 0.95
		}
		if isArrows || (row == 4 && col == 12) || (row == 3 && (col == 11 || col == 12)) {
			return p1, breath * 0.80
		}
	case "browser_nav":
		if isMods || (row == 0 && (col == 5 || col == 11 || col == 12)) || (row == 2 && (col == 6 || col == 10)) || isArrows {
			return p0, breath * 0.88
		}
		if isSpace || isEnter {
			return p1, breath * 0.72
		}
	case "cad_3d_gis", "creative_studio":
		if isNumRow || isWASD || isArrows || isMods {
			return p0, breath * 0.92
		}
		if (row == 2 && (col == 4 || col == 5)) || (row == 3 && (col == 3 || col == 6)) || isSpace {
			return p1, breath * 0.86
		}
	case "comms_chat", "media_music":
		if isSpace || isEnter || isArrows || (row == 1 && col >= 1 && col <= 6) {
			return p0, breath * 0.92
		}
	case "system_ops", "productivity":
		if (row == 0 && (col == 5 || col == 12)) || isEnter || isArrows || isMods {
			return p0, breath * 0.84
		}
	}
	if isEsc {
		return p2, breath * 0.70
	}
	return openrgb.Color{}, 0
}
