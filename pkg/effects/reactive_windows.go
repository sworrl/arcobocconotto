//go:build windows

package effects

import (
	"math"
	"syscall"
	"time"

	"arcobocconotto/pkg/redragon"
)

var (
	user32Reactive           = syscall.NewLazyDLL("user32.dll")
	procGetAsyncKeyStateReac = user32Reactive.NewProc("GetAsyncKeyState")
)

// winVKToEvdev maps Windows Virtual-Key codes to Linux evdev keycodes used by evdevKeyMap.
var winVKToEvdev = []struct {
	vk    int
	evdev uint16
}{
	{0x1B, 1},   // VK_ESCAPE -> KEY_ESC
	{0x70, 59},  // VK_F1 -> KEY_F1
	{0x71, 60},  // VK_F2 -> KEY_F2
	{0x72, 61},  // VK_F3 -> KEY_F3
	{0x73, 62},  // VK_F4 -> KEY_F4
	{0x74, 63},  // VK_F5 -> KEY_F5
	{0x75, 64},  // VK_F6 -> KEY_F6
	{0x76, 65},  // VK_F7 -> KEY_F7
	{0x77, 66},  // VK_F8 -> KEY_F8
	{0x78, 67},  // VK_F9 -> KEY_F9
	{0x79, 68},  // VK_F10 -> KEY_F10
	{0x7A, 87},  // VK_F11 -> KEY_F11
	{0x7B, 88},  // VK_F12 -> KEY_F12
	{0xC0, 41},  // VK_OEM_3 (`~) -> KEY_GRAVE
	{'1', 2},    // 1
	{'2', 3},    // 2
	{'3', 4},    // 3
	{'4', 5},    // 4
	{'5', 6},    // 5
	{'6', 7},    // 6
	{'7', 8},    // 7
	{'8', 9},    // 8
	{'9', 10},   // 9
	{'0', 11},   // 0
	{0xBD, 12},  // VK_OEM_MINUS -> KEY_MINUS
	{0xBB, 13},  // VK_OEM_PLUS -> KEY_EQUAL
	{0x08, 14},  // VK_BACK -> KEY_BACKSPACE
	{0x09, 15},  // VK_TAB -> KEY_TAB
	{'Q', 16},   // Q
	{'W', 17},   // W
	{'E', 18},   // E
	{'R', 19},   // R
	{'T', 20},   // T
	{'Y', 21},   // Y
	{'U', 22},   // U
	{'I', 23},   // I
	{'O', 24},   // O
	{'P', 25},   // P
	{0xDB, 26},  // VK_OEM_4 ([) -> KEY_LEFTBRACE
	{0xDD, 27},  // VK_OEM_6 (]) -> KEY_RIGHTBRACE
	{0xDC, 43},  // VK_OEM_5 (\) -> KEY_BACKSLASH
	{0x14, 58},  // VK_CAPITAL -> KEY_CAPSLOCK
	{'A', 30},   // A
	{'S', 31},   // S
	{'D', 32},   // D
	{'F', 33},   // F
	{'G', 34},   // G
	{'H', 35},   // H
	{'J', 36},   // J
	{'K', 37},   // K
	{'L', 38},   // L
	{0xBA, 39},  // VK_OEM_1 (;) -> KEY_SEMICOLON
	{0xDE, 40},  // VK_OEM_7 (') -> KEY_APOSTROPHE
	{0x0D, 28},  // VK_RETURN -> KEY_ENTER
	{0xA0, 42},  // VK_LSHIFT -> KEY_LEFTSHIFT
	{'Z', 44},   // Z
	{'X', 45},   // X
	{'C', 46},   // C
	{'V', 47},   // V
	{'B', 48},   // B
	{'N', 49},   // N
	{'M', 50},   // M
	{0xBC, 51},  // VK_OEM_COMMA -> KEY_COMMA
	{0xBE, 52},  // VK_OEM_PERIOD -> KEY_DOT
	{0xBF, 53},  // VK_OEM_2 (/) -> KEY_SLASH
	{0xA1, 54},  // VK_RSHIFT -> KEY_RIGHTSHIFT
	{0xA2, 29},  // VK_LCONTROL -> KEY_LEFTCTRL
	{0x5B, 125}, // VK_LWIN -> KEY_LEFTMETA
	{0xA4, 56},  // VK_LMENU -> KEY_LEFTALT
	{0x20, 57},  // VK_SPACE -> KEY_SPACE
	{0xA5, 100}, // VK_RMENU -> KEY_RIGHTALT
	{0x86, 193}, // VK_F23 -> KEY_F23 (Copilot Key)
	{0xA3, 97},  // VK_RCONTROL -> KEY_RIGHTCTRL
	{0x26, 103}, // VK_UP -> KEY_UP
	{0x25, 105}, // VK_LEFT -> KEY_LEFT
	{0x28, 108}, // VK_DOWN -> KEY_DOWN
	{0x27, 106}, // VK_RIGHT -> KEY_RIGHT
}

func (kt *KeyTracker) listenPlatformLoop() {
	var downState [256]bool
	var lastRepeat [256]time.Time
	var lastShortSeq, lastLaunchSeq int
	var wasCopilotHeld bool
	var lastCtlEventSeq uint64
	var lastStickPulse time.Time

	redragon.EnsureControllerTrackerStarted()

	for {
		now := time.Now()
		for _, m := range winVKToEvdev {
			ret, _, _ := procGetAsyncKeyStateReac.Call(uintptr(m.vk))
			isDown := (uint16(ret) & 0x8000) != 0
			if isDown {
				if !downState[m.vk] {
					downState[m.vk] = true
					lastRepeat[m.vk] = now
					kt.recordKeyPress(m.evdev, true, now)
				} else if now.Sub(lastRepeat[m.vk]) >= 120*time.Millisecond {
					lastRepeat[m.vk] = now
					kt.recordKeyPress(m.evdev, false, now)
				}
			} else {
				downState[m.vk] = false
			}
		}

		// Also observe Copilot Key Service state (since WH_KEYBOARD_LL swallows VK_F23)
		ptt := redragon.ReadCopilotPTTState()
		if ptt.Held && !wasCopilotHeld {
			wasCopilotHeld = true
			kt.recordKeyPress(193, true, now)
		} else if !ptt.Held {
			wasCopilotHeld = false
		}
		if ptt.ShortPressSeq != lastShortSeq {
			lastShortSeq = ptt.ShortPressSeq
			kt.recordKeyPress(193, true, now)
		}
		if ptt.LaunchSeq != lastLaunchSeq {
			lastLaunchSeq = ptt.LaunchSeq
			kt.recordKeyPress(193, true, now)
		}

		// Observe 8BitDo Ultimate 2 controller button events and stick/trigger deflection
		ctlEvents, nextSeq := redragon.ConsumeControllerButtonEvents(lastCtlEventSeq)
		lastCtlEventSeq = nextSeq
		for _, ev := range ctlEvents {
			kt.RecordControllerPress(ev.Row, ev.Col, ev.Hue, true, ev.At)
		}
		if now.Sub(lastStickPulse) >= 95*time.Millisecond {
			ctlSt := redragon.GetControllerStatus()
			if ctlSt.Config.InfluenceMode != redragon.ControllerInfluenceOff && ctlSt.Config.InfluenceMode != redragon.ControllerInfluenceWakeOnly {
				lMag := math.Hypot(ctlSt.Input.LeftStickX, ctlSt.Input.LeftStickY)
				rMag := math.Hypot(ctlSt.Input.RightStickX, ctlSt.Input.RightStickY)
				if lMag > 0.35 {
					r := math.Max(0, math.Min(5, 3.0-ctlSt.Input.LeftStickY*2.2))
					c := math.Max(0, math.Min(10, 4.5+ctlSt.Input.LeftStickX*4.2))
					kt.RecordControllerPress(r, c, 0.50, false, now)
					lastStickPulse = now
				}
				if rMag > 0.35 {
					r := math.Max(0, math.Min(5, 3.0-ctlSt.Input.RightStickY*2.2))
					c := math.Max(10, math.Min(20, 15.0+ctlSt.Input.RightStickX*4.5))
					kt.RecordControllerPress(r, c, 0.84, false, now)
					lastStickPulse = now
				}
			}
		}

		time.Sleep(15 * time.Millisecond)
	}
}
