package redragon

import (
	"fmt"
	"log"
	"math"
	"os"
	"sync"
	"time"

	"arcobocconotto/pkg/openrgb"
)

const (
	// Redragon K762 PRO
	VendorID     = 0x258a
	ProductIDUSB = 0x019d
	ProductID24G = 0x0150
	ProductIDBT  = 0x0040

	ReportIDVendorUSB = 0x06
	ReportIDVendorAlt = 0x09
	PacketSize        = 520

	NumLEDs       = 126
	LEDPayloadLen = NumLEDs * 3 // 378 bytes

	CmdAuth           = 0x01
	CmdSetLED         = 0x08
	CmdSetScreenParam = 0x0B

	// Clevo X580WNT-G ITE 829x (048d:8910) Per-Key RGB Controller
	VendorIDITE      = 0x048d
	ProductIDITE8910 = 0x8910
	ITEReportID8910  = 0xCC
	ITEPacketSize    = 6
	ITERows          = 6
	ITECols          = 20
	ITECmdAnim       = 0x00
	ITECmdSetLED     = 0x01
	ITECmdClear      = 0x0C // Stops firmware animations and clears matrix (perkey_api.dll / OpenRGB !3236)
	ITECmdBrightness = 0x09
	ITEBrightnessMax = 0x0A

	// Clevo X580WNT-G Rear LED Strips / LightBar Controller (048d:8911, CC.Device.LightBar_X58 v0.0.2.6)
	ProductIDITE8911      = 0x8911
	ITEReportID8911       = 0xCD
	ITELightBarPacketSize = 17
	ITECmdLightBar        = 0xE2
	ITELightBarSpeed      = 0x01 // data[1] = 1..4
	ITELightBarBright     = 0x02 // data[1] = 1 (Off), 2 (25%), 3 (50%), 4 (75%), 5 (100%)
	ITELightBarColor      = 0x03 // data[1] = 1..7 (1:Red, 2:Yellow, 3:Lime, 4:Green, 5:Cyan, 6:Blue, 7:Purple)
	ITELightBarStatic     = 0x05 // Mode 0 + 5 = Static Color
	ITELightBarWave       = 0x06 // Mode 1 + 5 = Wave
	ITELightBarCycle      = 0x07 // Mode 2 + 5 = Cycle
	ITELightBarBreathe    = 0x08 // Mode 3 + 5 = Breathe
	ITELightBarMoveRL     = 0x09 // Mode 4 + 5 = MoveRightLeft

	// Latchable Key Coordinates in the 6x21 effect matrix and 6x20 Clevo ITE 829x hardware matrix
	// Caps Lock on Clevo X580WNT-G has 2 physical LEDs under the keycap: (Row 3, Col 0) [0x60] and (Row 3, Col 1) [0x61]
	CapsLockRow            = 3
	CapsLockLeftCol        = 0
	CapsLockRightCol       = 1
	CapsLockLeftMatrixIdx  = CapsLockRow*21 + CapsLockLeftCol  // 63
	CapsLockRightMatrixIdx = CapsLockRow*21 + CapsLockRightCol // 64
	CapsLockNeighbor       = CapsLockRow*21 + 2                // 'A' key (65)
	CapsLockLeftITELedID   = byte(((CapsLockRow & 0x07) << 5) | (CapsLockLeftCol & 0x1F))  // 0x60
	CapsLockRightITELedID  = byte(((CapsLockRow & 0x07) << 5) | (CapsLockRightCol & 0x1F)) // 0x61

	NumLockRow       = 1
	NumLockCol       = 16
	NumLockMatrixIdx = NumLockRow*21 + NumLockCol // 37
	NumLockNeighbor  = NumLockRow*21 + 17         // Numpad '/' key (38)
	NumLockITELedID  = byte(((NumLockRow & 0x07) << 5) | (NumLockCol & 0x1F)) // 0x30

	ScrollLockRow       = 0
	ScrollLockCol       = 13
	ScrollLockMatrixIdx = ScrollLockRow*21 + ScrollLockCol // 13
	ScrollLockNeighbor  = ScrollLockRow*21 + 12            // 'F12' key (12)
	ScrollLockITELedID  = byte(((ScrollLockRow & 0x07) << 5) | (ScrollLockCol & 0x1F)) // 0x0D
)

var password = []byte{0x00, 0x00, 0x00, 0x00, 0x00, 0x7C}

// LatchState holds the live ON/OFF status of latchable keyboard lock keys plus animation phase.
type LatchState struct {
	CapsLock   bool
	NumLock    bool
	ScrollLock bool
	Phase      int // Ticks when any latch key is ON to animate dual-LED ping-pong / beacon
}

func rgbToHSV(r, g, b uint8) (h, s, v float64) {
	rf := float64(r) / 255.0
	gf := float64(g) / 255.0
	bf := float64(b) / 255.0
	maxC := math.Max(rf, math.Max(gf, bf))
	minC := math.Min(rf, math.Min(gf, bf))
	v = maxC
	d := maxC - minC
	if maxC == 0 {
		s = 0
	} else {
		s = d / maxC
	}
	if maxC == minC {
		h = 0
	} else {
		switch maxC {
		case rf:
			h = (gf - bf) / d
			if gf < bf {
				h += 6
			}
		case gf:
			h = (bf-rf)/d + 2
		case bf:
			h = (rf-gf)/d + 4
		}
		h /= 6
	}
	return
}

func hsvToRGB(h, s, v float64) openrgb.Color {
	h = math.Mod(h, 1.0)
	if h < 0 {
		h += 1.0
	}
	i := math.Floor(h * 6)
	f := h*6 - i
	p := v * (1 - s)
	q := v * (1 - f*s)
	t := v * (1 - (1-f)*s)
	var r, g, b float64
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
	return openrgb.Color{
		R: uint8(math.Round(r * 255)),
		G: uint8(math.Round(g * 255)),
		B: uint8(math.Round(b * 255)),
	}
}

// sampleNeighborHue extracts the dominant hue of adjacent keys so latchable keys
// can always display a crisp, readable 180-degree inverted/complementary color
// without any discontinuous threshold jump.
func sampleNeighborHue(payload *[LEDPayloadLen]byte, indices ...int) float64 {
	if payload == nil {
		return 0.56
	}
	var sumR, sumG, sumB int
	count := 0
	for _, idx := range indices {
		if idx >= 0 && idx < NumLEDs {
			sumR += int(payload[idx*3+0])
			sumG += int(payload[idx*3+1])
			sumB += int(payload[idx*3+2])
			count++
		}
	}
	if count == 0 {
		return 0.56
	}
	avgR := uint8(sumR / count)
	avgG := uint8(sumG / count)
	avgB := uint8(sumB / count)
	h, s, v := rgbToHSV(avgR, avgG, avgB)
	weight := math.Min(1.0, (s*v)/0.12)
	// Circular smooth interpolation between 0.56 default and measured hue h
	diff := h - 0.56
	if diff > 0.5 {
		diff -= 1.0
	} else if diff < -0.5 {
		diff += 1.0
	}
	res := math.Mod(0.56+diff*weight+1.0, 1.0)
	return res
}

func scaleByCeiling(c openrgb.Color) openrgb.Color {
	scale := GetLiveKeyboardCeilingScale()
	if scale >= 0.999 {
		return c
	}
	if scale <= 0.001 {
		return openrgb.Color{}
	}
	return openrgb.Color{
		R: uint8(math.Round(float64(c.R) * scale)),
		G: uint8(math.Round(float64(c.G) * scale)),
		B: uint8(math.Round(float64(c.B) * scale)),
	}
}

// capsLockColors computes the Left (0x60) and Right (0x61) LED colors for the dual-LED Caps Lock key.
// Both physical LEDs under the Caps Lock keycap toggle together in unison:
// - When OFF (unlatched): Steady, readable (~75% brightness) complementary hue across both 0x60 and 0x61.
// - When ON (latched): Steady high-contrast indicator across both 0x60 and 0x61.
func capsLockColors(st LatchState, payload *[LEDPayloadLen]byte) (left, right openrgb.Color) {
	baseHue := sampleNeighborHue(payload, CapsLockNeighbor, CapsLockNeighbor+1, 2*21+2)
	invHue := math.Mod(baseHue+0.50, 1.0)

	if !st.CapsLock {
		offCol := scaleByCeiling(hsvToRGB(invHue, 0.88, 0.75))
		return offCol, offCol
	}

	// Latched (ON): Both Left (0x60) and Right (0x61) LEDs toggle to the high-visibility latched color
	onCol := openrgb.Color{R: 0, G: 255, B: 110}
	if math.Abs(baseHue-0.36) < 0.14 {
		onCol = openrgb.Color{R: 255, G: 255, B: 255}
	}
	onCol = scaleByCeiling(onCol)
	return onCol, onCol
}

// singleLatchColor computes the indicator color for single-LED latchable keys (Num Lock 0x30, Scroll Lock 0x0D).
func singleLatchColor(on bool, _ int, payload *[LEDPayloadLen]byte, neighborIndices ...int) openrgb.Color {
	baseHue := sampleNeighborHue(payload, neighborIndices...)
	invHue := math.Mod(baseHue+0.50, 1.0)

	if !on {
		return scaleByCeiling(hsvToRGB(invHue, 0.88, 0.75))
	}

	// Latched (ON): Steady high-contrast indicator (no blinking)
	if math.Abs(baseHue-0.36) < 0.14 {
		return scaleByCeiling(openrgb.Color{R: 255, G: 255, B: 255})
	}
	return scaleByCeiling(openrgb.Color{R: 0, G: 255, B: 110})
}

func setPayloadColor(payload *[LEDPayloadLen]byte, idx int, c openrgb.Color) {
	if idx >= 0 && idx < NumLEDs {
		payload[idx*3+0] = c.R
		payload[idx*3+1] = c.G
		payload[idx*3+2] = c.B
	}
}

func applyLatchOverlay(payload *[LEDPayloadLen]byte, st LatchState, prevScroll bool) {
	capsLeft, capsRight := capsLockColors(st, payload)
	setPayloadColor(payload, CapsLockLeftMatrixIdx, capsLeft)
	setPayloadColor(payload, CapsLockRightMatrixIdx, capsRight)

	numCol := singleLatchColor(st.NumLock, st.Phase, payload, NumLockNeighbor, NumLockNeighbor+1, 2*21+16)
	setPayloadColor(payload, NumLockMatrixIdx, numCol)

	if st.ScrollLock {
		scrollCol := singleLatchColor(true, st.Phase, payload, ScrollLockNeighbor)
		setPayloadColor(payload, ScrollLockMatrixIdx, scrollCol)
	} else if prevScroll {
		scrollOff := singleLatchColor(false, 0, payload, ScrollLockNeighbor)
		setPayloadColor(payload, ScrollLockMatrixIdx, scrollOff)
	}
}

type Device struct {
	mu              sync.Mutex
	fd              *os.File
	path            string
	reportID        byte
	isClevoITE      bool
	authed          bool
	lastWrite       time.Time
	lastBrightWrite time.Time
	lastFullRefresh time.Time
	lastSentCount   int
	rawPayload      [LEDPayloadLen]byte
	basePayload     [LEDPayloadLen]byte
	lastPayload     [LEDPayloadLen]byte
	hasPayload      bool
	lastKbdBright   KeyboardBrightnessConfig
	wasIdleSleeping bool
	lastTickTime    time.Time
	lastLatch       LatchState
	hasLatch        bool
	lastPTT         CopilotPTTState

	// Clevo X580WNT-G Rear LED Strips / LightBar (048d:8911)
	lightbarMu       sync.Mutex
	lbStartOnce      sync.Once
	lbBlenderRunning bool
	lbStopCh         chan struct{}
	lbDoneCh         chan struct{}
	lightbarFD       *os.File
	lightbarPath     string
	lbTargetEffect   byte
	lbTargetSpeed    byte
	lbTargetBright   byte
	lbTargetSingleID byte
	lbForceResync    bool
	lbSyncSmoothR    float64
	lbSyncSmoothG    float64
	lbSyncSmoothB    float64
	lbSyncHasSmooth  bool
	lbSyncLockedID   byte
	lastLBSyncSwitch time.Time
	lastLBCheck      time.Time
	lastLBStateSave  time.Time
	lastLBBlackout   bool
	isBlackout       bool

	// External Redragon K762 PRO (258a:019d USB / 258a:0150 2.4G / 258a:0040 BT) companion handle
	redragonFD            *os.File
	redragonPath          string
	redragonRepID         byte
	redragonAuthed        bool
	lastRedragonProbe     time.Time
	lastRedragonWrite     time.Time
	lastRedragonClockSync time.Time
	lastRedragonClockMin  int
}

func (d *Device) Close() error {
	d.lightbarMu.Lock()
	var stopCh, doneCh chan struct{}
	if d.lbBlenderRunning && d.lbStopCh != nil {
		d.lbBlenderRunning = false
		stopCh = d.lbStopCh
		doneCh = d.lbDoneCh
	}
	d.lightbarMu.Unlock()
	if stopCh != nil {
		close(stopCh)
		if doneCh != nil {
			<-doneCh
		}
	}

	d.mu.Lock()
	defer d.mu.Unlock()
	if d.lightbarFD != nil {
		_ = d.lightbarFD.Close()
		d.lightbarFD = nil
	}
	if d.redragonFD != nil && d.redragonFD != d.fd {
		_ = d.redragonFD.Close()
		d.redragonFD = nil
	}
	if d.fd != nil {
		err := d.fd.Close()
		d.fd = nil
		return err
	}
	return nil
}

// syncRedragonClockLocked sends the current local system time to the Redragon K762 PRO
// LCD screen clock (CmdSetScreenParam = 0x0B).
// Format from USB capture: [brightness(100), 0, 0, year_lo, year_hi, month, day, hour, minute, second, weekday(1..7), 0, 0, 0]
func (d *Device) syncRedragonClockLocked(force bool) {
	var fd *os.File
	var repID byte
	if d.redragonFD != nil {
		fd = d.redragonFD
		repID = d.redragonRepID
	} else if !d.isClevoITE && d.fd != nil {
		fd = d.fd
		repID = d.reportID
	}
	if fd == nil {
		return
	}
	if repID == 0 {
		repID = ReportIDVendorAlt
	}

	now := time.Now()
	curMin := now.Year()*1000000 + int(now.Month())*10000 + now.Day()*100 + now.Hour()*60 + now.Minute()
	if !force && !d.lastRedragonClockSync.IsZero() && curMin == d.lastRedragonClockMin && now.Sub(d.lastRedragonClockSync) < 45*time.Second {
		return
	}

	if d.redragonFD != nil && !d.redragonAuthed {
		authPkt := make([]byte, PacketSize)
		authPkt[0] = repID
		authPkt[1] = CmdAuth
		authPkt[4] = 0x01
		authPkt[6] = byte(len(password))
		authPkt[7] = byte(len(password) >> 8)
		copy(authPkt[8:], password)
		if err := d.setFeatureHandle(fd, authPkt); err != nil {
			return
		}
		time.Sleep(20 * time.Millisecond)
		d.redragonAuthed = true
	}

	var data [14]byte
	data[0] = 100 // Screen brightness (100%)
	data[3] = byte(now.Year())
	data[4] = byte(now.Year() >> 8)
	data[5] = byte(now.Month())
	data[6] = byte(now.Day())
	data[7] = byte(now.Hour())
	data[8] = byte(now.Minute())
	data[9] = byte(now.Second())
	wd := now.Weekday()
	if wd == 0 {
		wd = 7 // Sunday = 7 in K762 PRO firmware
	}
	data[10] = byte(wd)

	// Send on active vendor reportID (and also 0x09 if repID is 0x06)
	pkt := make([]byte, PacketSize)
	pkt[0] = repID
	pkt[1] = CmdSetScreenParam
	pkt[4] = 0x01
	pkt[6] = byte(len(data))
	pkt[7] = byte(len(data) >> 8)
	copy(pkt[8:], data[:])

	if err := d.setFeatureHandle(fd, pkt); err == nil {
		if d.lastRedragonClockSync.IsZero() || force {
			log.Printf("[redragon] Synced K762 PRO LCD screen clock to %s", now.Format("2006-01-02 15:04:05 MST"))
		}
		d.lastRedragonClockSync = now
		d.lastRedragonClockMin = curMin
		time.Sleep(5 * time.Millisecond)
	}
}

// SyncRedragonClock forces an immediate local clock sync to the Redragon K762 PRO screen.
func (d *Device) SyncRedragonClock() {
	d.mu.Lock()
	defer d.mu.Unlock()
	d.syncRedragonClockLocked(true)
}

func (d *Device) sendRedragonFrame(payload *[LEDPayloadLen]byte, force bool) {
	if d.redragonFD == nil {
		return
	}
	d.syncRedragonClockLocked(false)
	now := time.Now()
	if !force && !d.lastRedragonWrite.IsZero() && now.Sub(d.lastRedragonWrite) < 35*time.Millisecond {
		return
	}
	if !d.redragonAuthed {
		authPkt := make([]byte, PacketSize)
		authPkt[0] = d.redragonRepID
		authPkt[1] = CmdAuth
		authPkt[4] = 0x01
		authPkt[6] = byte(len(password))
		authPkt[7] = byte(len(password) >> 8)
		copy(authPkt[8:], password)
		if err := d.setFeatureHandle(d.redragonFD, authPkt); err != nil {
			_ = d.redragonFD.Close()
			d.redragonFD = nil
			d.redragonAuthed = false
			return
		}
		time.Sleep(20 * time.Millisecond)
		d.redragonAuthed = true
		d.syncRedragonClockLocked(true)
	}

	pkt := make([]byte, PacketSize)
	pkt[0] = d.redragonRepID
	pkt[1] = CmdSetLED
	pkt[4] = 0x01
	pkt[6] = byte(LEDPayloadLen & 0xFF)
	pkt[7] = byte((LEDPayloadLen >> 8) & 0xFF)
	copy(pkt[8:], payload[:])
	if err := d.setFeatureHandle(d.redragonFD, pkt); err != nil {
		_ = d.redragonFD.Close()
		d.redragonFD = nil
		d.redragonAuthed = false
		return
	}
	d.lastRedragonWrite = time.Now()
}

// clevoLightBarPaletteHue maps the 7 real Clevo LightBar_X58 (048d:8911 v0.0.2.6) hardware color IDs
// to normalized HSV hues:
//   1: Red (255,0,0), 2: Yellow (255,255,0), 3: Lime (128,255,0), 4: Green (0,255,0),
//   5: Cyan (0,255,255), 6: Blue (0,0,255), 7: Purple (128,0,255)
var clevoLightBarPaletteHue = [7]struct {
	id  byte
	hue float64
}{
	{1, 0.0000}, // Red
	{2, 0.1667}, // Yellow
	{3, 0.2500}, // Lime / Chartreuse
	{4, 0.3333}, // Green
	{5, 0.5000}, // Cyan
	{6, 0.6667}, // Blue
	{7, 0.7500}, // Purple / Violet
}

func circularHueDist(h1, h2 float64) float64 {
	diff := math.Abs(h1 - h2)
	if diff > 0.5 {
		diff = 1.0 - diff
	}
	return diff
}

// nearestLightBarHardwareID maps an RGB color to the closest native 1..7 hardware Color ID
// on Clevo LightBar_X58 (048d:8911) with wide hue hysteresis so boundary hues never chatter.
func nearestLightBarHardwareID(col openrgb.Color, prevID byte) byte {
	h, s, _ := rgbToHSV(col.R, col.G, col.B)
	if s < 0.20 {
		return 5 // Cyan (closest cool white among native 1..7 firmware IDs)
	}
	bestID := byte(4)
	bestDist := 999.0
	for _, entry := range clevoLightBarPaletteHue {
		dist := circularHueDist(h, entry.hue)
		if entry.id == prevID {
			dist -= 0.045 // Strong hysteresis deadband against rapid palette switching
		}
		if dist < bestDist {
			bestDist = dist
			bestID = entry.id
		}
	}
	return bestID
}

func (d *Device) ensureLightBarBlenderStarted() {
	if !d.isClevoITE {
		return
	}
	d.lbStartOnce.Do(func() {
		d.lightbarMu.Lock()
		d.lbStopCh = make(chan struct{})
		d.lbDoneCh = make(chan struct{})
		d.lbBlenderRunning = true
		if d.lbTargetSpeed == 0 {
			d.lbTargetSpeed = 2
		}
		if d.lbTargetEffect == 0 {
			d.lbTargetEffect = ITELightBarStatic
		}
		if d.lbTargetSingleID == 0 {
			d.lbTargetSingleID = 4
		}
		stopCh := d.lbStopCh
		doneCh := d.lbDoneCh
		d.lightbarMu.Unlock()

		go d.lightbarBlenderLoop(stopCh, doneCh)
	})
}

func (d *Device) setLightBarOff() {
	d.ensureLightBarBlenderStarted()
	d.lightbarMu.Lock()
	d.lbTargetEffect = ITELightBarStatic
	d.lbTargetBright = 1
	d.lightbarMu.Unlock()
}

func (d *Device) setLightBarState(effect, colorID, bright, speed byte) {
	if bright <= 1 {
		d.setLightBarOff()
		return
	}
	if colorID < 1 || colorID > 7 {
		colorID = 4
	}
	if speed < 1 || speed > 4 {
		speed = 2
	}
	if effect < ITELightBarStatic || effect > ITELightBarMoveRL {
		effect = ITELightBarStatic
	}
	d.ensureLightBarBlenderStarted()
	d.lightbarMu.Lock()
	d.lbTargetEffect = effect
	d.lbTargetSingleID = colorID
	d.lbTargetBright = bright
	d.lbTargetSpeed = speed
	d.lightbarMu.Unlock()
}

func (d *Device) setLightBarStaticRGB(col openrgb.Color, bright, speed byte) {
	if (col.R == 0 && col.G == 0 && col.B == 0) || bright <= 1 {
		d.setLightBarOff()
		return
	}
	d.lightbarMu.Lock()
	prevID := d.lbTargetSingleID
	d.lightbarMu.Unlock()
	colorID := nearestLightBarHardwareID(col, prevID)
	d.setLightBarState(ITELightBarStatic, colorID, bright, speed)
}

func (d *Device) setLightBarHardwareMode(effect byte, col openrgb.Color, bright, speed byte) {
	if bright <= 1 {
		d.setLightBarOff()
		return
	}
	d.lightbarMu.Lock()
	prevID := d.lbTargetSingleID
	d.lightbarMu.Unlock()
	colorID := nearestLightBarHardwareID(col, prevID)
	d.setLightBarState(effect, colorID, bright, speed)
}

// nextLightBarRingColor advances one step along the shortest arc around the 7-color
// Clevo LightBar_X58 circular hue wheel (1:Red, 2:Yellow, 3:Lime, 4:Green, 5:Cyan, 6:Blue, 7:Purple)
// so multi-color transitions sweep smoothly through adjacent hues instead of hard-jumping.
func nextLightBarRingColor(curID, targetID byte) byte {
	if curID < 1 || curID > 7 || curID == targetID {
		return targetID
	}
	fwd := (int(targetID) - int(curID) + 7) % 7
	if fwd == 0 {
		return targetID
	}
	if fwd <= 3 {
		return byte((int(curID)-1+1)%7 + 1)
	}
	return byte((int(curID)-1+6)%7 + 1)
}

func stepLightBarBrightness(curBright, targetBright byte) byte {
	if curBright == 0 {
		if targetBright <= 1 {
			return 1
		}
		return 2
	}
	if curBright < targetBright {
		return curBright + 1
	}
	if curBright > targetBright {
		return curBright - 1
	}
	return targetBright
}

// lightbarBlenderLoop is the sole writer to 048d:8911 (Rear Exhaust Port LED Strips).
// Because 048d:8911 (CC.Device.LightBar_X58) drives addressable WS2812B strips on a ~30 Hz MCU
// frame timer and only accepts discrete Color IDs 1..7 and Brightness 1..5, this worker:
//   1. Smoothly ramps brightness one step at a time (80ms/step) on blackout fade-out, wake fade-in, and slider changes.
//   2. Smoothly walks the shortest path around the 1..7 hue ring (130ms/step) on multi-hue jumps.
//   3. Periodically self-heals the steady hardware state every 3s so Clevo FnKey.exe boot/wake resets never leave the vents dark.
func (d *Device) lightbarBlenderLoop(stopCh <-chan struct{}, doneCh chan<- struct{}) {
	defer close(doneCh)

	var (
		appliedEffect  byte
		appliedSpeed   byte
		appliedBright  byte
		appliedColorID byte
		lastReopenTry  time.Time
		lastColorStep  time.Time
		lastBrightStep time.Time
		lastHealSync   time.Time
		lastLoopTick   = time.Now()
	)

	for {
		select {
		case <-stopCh:
			return
		default:
		}

		now := time.Now()
		// Detect OS sleep/hibernate wakeups via wall-clock jump (>6s across a 50ms sleep)
		if now.Sub(lastLoopTick) > 6*time.Second {
			appliedEffect = 0
			appliedSpeed = 0
			appliedBright = 0
			appliedColorID = 0
		}
		lastLoopTick = now

		if d.lightbarFD == nil {
			if now.Sub(lastReopenTry) >= 2*time.Second {
				lastReopenTry = now
				d.openLightBar8911()
				appliedEffect = 0
				appliedSpeed = 0
				appliedBright = 0
				appliedColorID = 0
			}
			if d.lightbarFD == nil {
				select {
				case <-stopCh:
					return
				case <-time.After(250 * time.Millisecond):
				}
				lastLoopTick = time.Now()
				continue
			}
		}

		d.lightbarMu.Lock()
		tEffect := d.lbTargetEffect
		tSpeed := d.lbTargetSpeed
		tBright := d.lbTargetBright
		tSingle := d.lbTargetSingleID
		forceResync := d.lbForceResync
		d.lbForceResync = false
		d.lightbarMu.Unlock()

		if forceResync {
			appliedEffect = 0
			appliedSpeed = 0
			appliedBright = 0
			appliedColorID = 0
		}

		// Wait until initial target configuration is populated
		if tEffect == 0 || tBright == 0 {
			select {
			case <-stopCh:
				return
			case <-time.After(40 * time.Millisecond):
			}
			continue
		}

		// Smooth dim-down to Off / Blackout state (5 -> 4 -> 3 -> 2 -> 1 at 80ms/step)
		if tBright <= 1 {
			if appliedBright != 1 {
				if appliedBright == 0 {
					_ = d.sendLightBar8911(ITECmdLightBar, ITELightBarBright, 1)
					appliedBright = 1
					appliedEffect = 0
					appliedColorID = 0
				} else if now.Sub(lastBrightStep) >= 80*time.Millisecond {
					nextB := stepLightBarBrightness(appliedBright, 1)
					if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarBright, nextB); err == nil {
						appliedBright = nextB
						lastBrightStep = time.Now()
						if nextB == 1 {
							appliedEffect = 0
						}
					}
				}
			}
			waitDur := 60 * time.Millisecond
			if appliedBright > 1 {
				waitDur = 25 * time.Millisecond
			}
			select {
			case <-stopCh:
				return
			case <-time.After(waitDur):
			}
			continue
		}

		if tSpeed < 1 || tSpeed > 4 {
			tSpeed = 2
		}
		if tSingle < 1 || tSingle > 7 {
			tSingle = 4
		}

		waking := appliedBright <= 1 || appliedEffect != tEffect
		wasExplicitBlackout := appliedBright == 1

		if appliedSpeed != tSpeed || waking {
			if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarSpeed, tSpeed); err != nil {
				appliedEffect = 0
				appliedBright = 0
				appliedColorID = 0
				continue
			}
			appliedSpeed = tSpeed
		}

		// Only send effect mode byte when entering/changing effect or during periodic self-heal
		if waking {
			if err := d.sendLightBar8911(ITECmdLightBar, tEffect, 0); err != nil {
				appliedEffect = 0
				appliedBright = 0
				appliedColorID = 0
				continue
			}
			appliedEffect = tEffect
		}

		if tEffect != ITELightBarWave && tEffect != ITELightBarCycle {
			if waking || appliedColorID == 0 {
				if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarColor, tSingle); err != nil {
					appliedEffect = 0
					appliedBright = 0
					appliedColorID = 0
					continue
				}
				appliedColorID = tSingle
				lastColorStep = time.Now()
			} else if appliedColorID != tSingle && now.Sub(lastColorStep) >= 130*time.Millisecond {
				nextID := nextLightBarRingColor(appliedColorID, tSingle)
				if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarColor, nextID); err != nil {
					appliedEffect = 0
					appliedBright = 0
					appliedColorID = 0
					continue
				}
				appliedColorID = nextID
				lastColorStep = time.Now()
			}
		}

		if waking {
			startB := tBright
			if wasExplicitBlackout {
				startB = stepLightBarBrightness(0, tBright)
			}
			if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarBright, startB); err != nil {
				appliedEffect = 0
				appliedBright = 0
				appliedColorID = 0
				continue
			}
			appliedBright = startB
			lastBrightStep = time.Now()
			lastHealSync = lastBrightStep
		} else if appliedBright != tBright && now.Sub(lastBrightStep) >= 80*time.Millisecond {
			nextB := stepLightBarBrightness(appliedBright, tBright)
			if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarBright, nextB); err != nil {
				appliedEffect = 0
				appliedBright = 0
				appliedColorID = 0
				continue
			}
			appliedBright = nextB
			lastBrightStep = time.Now()
			lastHealSync = lastBrightStep
		} else if appliedBright == tBright &&
			appliedEffect == tEffect &&
			(tEffect == ITELightBarWave || tEffect == ITELightBarCycle || appliedColorID == tSingle) &&
			now.Sub(lastHealSync) >= 3*time.Second {
			// Periodic non-destructive hardware self-heal: Clevo's FnKey.exe starts ~14s after Windows login
			// and sends Mode=Cycle, Brightness=Off (1) to 048d:8911 when InsydeDCHU AppSettings returns zeros.
			// Re-asserting the steady state every 3s guarantees 048d:8911 self-heals after boot or EC resets.
			if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarSpeed, appliedSpeed); err != nil {
				appliedEffect = 0
				appliedBright = 0
				appliedColorID = 0
				continue
			}
			if err := d.sendLightBar8911(ITECmdLightBar, appliedEffect, 0); err != nil {
				appliedEffect = 0
				appliedBright = 0
				appliedColorID = 0
				continue
			}
			if appliedEffect != ITELightBarWave && appliedEffect != ITELightBarCycle {
				if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarColor, appliedColorID); err != nil {
					appliedEffect = 0
					appliedBright = 0
					appliedColorID = 0
					continue
				}
			}
			if err := d.sendLightBar8911(ITECmdLightBar, ITELightBarBright, appliedBright); err != nil {
				appliedEffect = 0
				appliedBright = 0
				appliedColorID = 0
				continue
			}
			lastHealSync = time.Now()
		}

		waitDur := 50 * time.Millisecond
		if appliedBright != tBright || (tEffect != ITELightBarWave && tEffect != ITELightBarCycle && appliedColorID != tSingle) {
			waitDur = 25 * time.Millisecond
		}
		select {
		case <-stopCh:
			return
		case <-time.After(waitDur):
		}
	}
}

// syncLightBar8911 synchronizes the Clevo X580WNT-G rear LED strips (048d:8911) with the live
// keyboard color frame using heavy temporal smoothing and a 2.0s dwell lock so dynamic keyboard
// effects never cause rapid color chatter on the rear exhaust strips.
func (d *Device) syncLightBar8911(colors []openrgb.Color) {
	if !d.isClevoITE {
		return
	}

	// Sample the frame before latch-key overlay so `stop` (all black) is detected accurately.
	// Weight rows 0..1 (top edge closest to the rear LED strips) 2.5x for cohesive physical matching.
	var sumR, sumG, sumB, totalWeight float64
	var maxVal uint8
	limit := len(colors)
	if limit > NumLEDs {
		limit = NumLEDs
	}
	for i := 0; i < limit; i++ {
		c := colors[i]
		if c.R > maxVal {
			maxVal = c.R
		}
		if c.G > maxVal {
			maxVal = c.G
		}
		if c.B > maxVal {
			maxVal = c.B
		}
		row := i / 21
		w := 1.0
		if row <= 1 {
			w = 2.5
		}
		lum := float64(max(c.R, max(c.G, c.B))) / 255.0
		w *= (0.2 + lum*0.8)
		sumR += float64(c.R) * w
		sumG += float64(c.G) * w
		sumB += float64(c.B) * w
		totalWeight += w
	}

	if maxVal == 0 || totalWeight <= 0 {
		d.lbSyncHasSmooth = false
		d.lbSyncLockedID = 0
		d.setLightBarOff()
		return
	}

	rawR := sumR / totalWeight
	rawG := sumG / totalWeight
	rawB := sumB / totalWeight
	if !d.lbSyncHasSmooth {
		d.lbSyncSmoothR = rawR
		d.lbSyncSmoothG = rawG
		d.lbSyncSmoothB = rawB
		d.lbSyncHasSmooth = true
	} else {
		const alpha = 0.06
		d.lbSyncSmoothR += (rawR - d.lbSyncSmoothR) * alpha
		d.lbSyncSmoothG += (rawG - d.lbSyncSmoothG) * alpha
		d.lbSyncSmoothB += (rawB - d.lbSyncSmoothB) * alpha
	}

	avgCol := openrgb.Color{
		R: uint8(math.Round(math.Max(0, math.Min(255, d.lbSyncSmoothR)))),
		G: uint8(math.Round(math.Max(0, math.Min(255, d.lbSyncSmoothG)))),
		B: uint8(math.Round(math.Max(0, math.Min(255, d.lbSyncSmoothB)))),
	}

	candidateID := nearestLightBarHardwareID(avgCol, d.lbSyncLockedID)
	now := time.Now()
	if d.lbSyncLockedID == 0 || (candidateID != d.lbSyncLockedID && now.Sub(d.lastLBSyncSwitch) >= 2*time.Second) {
		d.lbSyncLockedID = candidateID
		d.lastLBSyncSwitch = now
	}

	_, _, v := rgbToHSV(avgCol.R, avgCol.G, avgCol.B)
	peakV := float64(maxVal) / 255.0
	effectiveV := v*0.6 + peakV*0.4

	var targetBright byte = 4
	if effectiveV >= 0.65 {
		targetBright = 5
	} else if effectiveV < 0.25 {
		targetBright = 3
	}

	d.setLightBarState(ITELightBarStatic, d.lbSyncLockedID, targetBright, 2)
}

func (d *Device) Authenticate() error {
	if d.isClevoITE {
		// Disable Clevo EC hardware hard-cut keyboard sleep timer (WMI 0x79, subcmd 0x18)
		// so arcobocconotto can smoothly fade to 10% (or user-configured level) instead.
		DisableClevoECKeyboardSleepTimer(true)
		// Send CMD_CLEAR (0x0C) to stop built-in firmware animations and enter per-key mode,
		// then set global hardware brightness to max (0x0A) and speed (0x02).
		_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdAnim, ITECmdClear, 0, 0, 0)
		time.Sleep(2 * time.Millisecond)
		if err := d.sendITE829x(d.fd, ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0x02, 0, 0); err != nil {
			return err
		}
		time.Sleep(2 * time.Millisecond)
		d.lastBrightWrite = time.Now()
		d.lastFullRefresh = time.Time{}
		d.hasPayload = false
		// Initialize rear exhaust LED strips (048d:8911) into their independent area mode
		d.lightbarMu.Lock()
		d.lbForceResync = true
		d.lightbarMu.Unlock()
		d.lastLBCheck = time.Time{}
		d.syncExhaustPorts8911(false, nil)
		d.syncRedragonClockLocked(true)
		d.authed = true
		return nil
	}

	pkt := make([]byte, PacketSize)
	pkt[0] = d.reportID
	pkt[1] = CmdAuth
	pkt[4] = 0x01
	pkt[6] = byte(len(password))
	pkt[7] = byte(len(password) >> 8)
	copy(pkt[8:], password)

	if err := d.setFeature(pkt); err != nil {
		return err
	}
	time.Sleep(20 * time.Millisecond)
	d.authed = true
	d.syncRedragonClockLocked(true)
	return nil
}

// SyncLatchLEDs checks live sysfs lock key states (Caps Lock dual-LED, Num Lock, Scroll Lock)
// AND the momentary Copilot / Nebula Companion PTT button press-and-hold state,
// immediately updating their RGB LEDs when state or animation phase changes.
func (d *Device) SyncLatchLEDs(force bool) error {
	st := ReadLatchState()
	ptt := ReadCopilotPTTState()

	d.mu.Lock()
	defer d.mu.Unlock()

	if d.fd == nil {
		return fmt.Errorf("device not open")
	}

	now := time.Now()
	osWakeDetected := !d.lastTickTime.IsZero() && now.Sub(d.lastTickTime) > 4*time.Second
	d.lastTickTime = now
	if d.isClevoITE {
		DisableClevoECKeyboardSleepTimer(osWakeDetected)
		if osWakeDetected {
			NotifyKeyboardSystemWake()
			_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdAnim, ITECmdClear, 0, 0, 0)
			time.Sleep(2 * time.Millisecond)
			_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0x02, 0, 0)
			time.Sleep(2 * time.Millisecond)
			d.lastBrightWrite = now
			d.lastFullRefresh = time.Time{}
			d.hasPayload = false
		}
	}

	if d.isClevoITE && !ptt.Held && !ptt.LaunchActive && !ptt.ShortPressActive {
		d.syncExhaustPorts8911(d.isBlackout, nil)
	}

	kbdBright, brightAnimating := GetSmoothedKeyboardBrightness()
	wokeFromIdleSleep := d.wasIdleSleeping && !kbdBright.IsSleeping
	d.wasIdleSleeping = kbdBright.IsSleeping
	if d.isClevoITE && wokeFromIdleSleep {
		DisableClevoECKeyboardSleepTimer(true)
		_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0x02, 0, 0)
		time.Sleep(400 * time.Microsecond)
		d.lastBrightWrite = now
		d.lastFullRefresh = time.Time{}
	}
	brightChanged := d.hasPayload && !d.isBlackout && (kbdBright != d.lastKbdBright || brightAnimating || wokeFromIdleSleep || osWakeDetected)
	if brightChanged {
		for i := 0; i < NumLEDs; i++ {
			rawCol := openrgb.Color{
				R: d.rawPayload[i*3+0],
				G: d.rawPayload[i*3+1],
				B: d.rawPayload[i*3+2],
			}
			scaled := ApplyKeyboardBrightness(rawCol, kbdBright)
			d.basePayload[i*3+0] = scaled.R
			d.basePayload[i*3+1] = scaled.G
			d.basePayload[i*3+2] = scaled.B
		}
		d.lastKbdBright = kbdBright
	}

	// Self-healing periodic hardware refresh when a static mode is active (so SetAllLEDs isn't streaming)
	needStaticHeal := brightChanged || (d.isClevoITE && !d.isBlackout && d.hasPayload && time.Since(d.lastFullRefresh) >= 3*time.Second)

	justConnectedRedragon := false
	if d.isClevoITE && d.redragonFD == nil && time.Since(d.lastRedragonProbe) >= 2*time.Second {
		d.lastRedragonProbe = time.Now()
		if d.openRedragon() {
			justConnectedRedragon = true
		}
	}
	d.syncRedragonClockLocked(justConnectedRedragon)

	latchUnchanged := d.hasLatch && st == d.lastLatch
	pttUnchanged := ptt.Controller == d.lastPTT.Controller &&
		ptt.Active == d.lastPTT.Active &&
		ptt.Held == d.lastPTT.Held &&
		ptt.WheelOpen == d.lastPTT.WheelOpen &&
		ptt.WheelIndex == d.lastPTT.WheelIndex &&
		ptt.ShortPressActive == d.lastPTT.ShortPressActive &&
		ptt.LaunchActive == d.lastPTT.LaunchActive &&
		ptt.ChatEnabled == d.lastPTT.ChatEnabled &&
		ptt.StateMode == d.lastPTT.StateMode &&
		ptt.TapLatched == d.lastPTT.TapLatched &&
		ptt.ButtonColor == d.lastPTT.ButtonColor &&
		ptt.PhaseBucket == d.lastPTT.PhaseBucket &&
		!isCopilotOverlayAnimating(ptt)
	if !force && !needStaticHeal && !justConnectedRedragon && latchUnchanged && pttUnchanged {
		return nil
	}

	if !d.authed {
		if err := d.Authenticate(); err != nil {
			return err
		}
	}

	var currentPayload [LEDPayloadLen]byte
	if d.hasPayload {
		currentPayload = d.basePayload
	} else {
		currentPayload = d.lastPayload
	}

	prevScroll := d.hasLatch && d.lastLatch.ScrollLock
	applyCopilotPTTOverlay(&currentPayload, ptt)
	applyLatchOverlay(&currentPayload, st, prevScroll)

	capsToggled := force || !d.hasLatch || st.CapsLock != d.lastLatch.CapsLock
	numToggled := force || !d.hasLatch || st.NumLock != d.lastLatch.NumLock
	scrollToggled := force || st.ScrollLock || prevScroll

	if d.isClevoITE {
		if needStaticHeal {
			_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0x02, 0, 0)
			time.Sleep(500 * time.Microsecond)
			for row := 0; row < ITERows; row++ {
				for col := 0; col < ITECols; col++ {
					srcIdx := row*21 + col
					if srcIdx >= NumLEDs {
						srcIdx = NumLEDs - 1
					}
					ledID := byte(((row & 0x07) << 5) | (col & 0x1F))
					_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdSetLED, ledID, currentPayload[srcIdx*3+0], currentPayload[srcIdx*3+1], currentPayload[srcIdx*3+2])
					if (row*ITECols+col)%4 == 3 {
						time.Sleep(180 * time.Microsecond)
					}
				}
			}
			d.lastBrightWrite = time.Now()
			d.lastFullRefresh = time.Now()
		}

		// 1. Explicitly send BOTH Caps Lock LEDs (0x60 Left and 0x61 Right) with inter-packet guard delay
		if capsToggled {
			cLeft, cRight := capsLockColors(st, &currentPayload)
			if err := d.sendITE829x(d.fd, ITEReportID8910, ITECmdSetLED, CapsLockLeftITELedID, cLeft.R, cLeft.G, cLeft.B); err != nil {
				d.authed = false
				return err
			}
			time.Sleep(250 * time.Microsecond)
			if err := d.sendITE829x(d.fd, ITEReportID8910, ITECmdSetLED, CapsLockRightITELedID, cRight.R, cRight.G, cRight.B); err != nil {
				d.authed = false
				return err
			}
			time.Sleep(200 * time.Microsecond)
		}

		// 2. Explicitly send Num Lock (0x30) and Scroll Lock (0x0D) when toggled
		if numToggled {
			c := singleLatchColor(st.NumLock, st.Phase, &currentPayload, NumLockNeighbor, NumLockNeighbor+1, 2*21+16)
			if err := d.sendITE829x(d.fd, ITEReportID8910, ITECmdSetLED, NumLockITELedID, c.R, c.G, c.B); err != nil {
				d.authed = false
				return err
			}
			time.Sleep(200 * time.Microsecond)
		}
		if scrollToggled {
			c := singleLatchColor(st.ScrollLock, st.Phase, &currentPayload, ScrollLockNeighbor)
			_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdSetLED, ScrollLockITELedID, c.R, c.G, c.B)
			time.Sleep(200 * time.Microsecond)
		}

		// 3. Send any changed keys in the Copilot PTT button (0xAB) & halo (Rows 4..5, Cols 8..15)
		copilotChanged := force ||
			ptt.Controller != d.lastPTT.Controller ||
			ptt.Active ||
			d.lastPTT.Active ||
			ptt.WheelOpen != d.lastPTT.WheelOpen ||
			ptt.WheelIndex != d.lastPTT.WheelIndex ||
			ptt.ChatEnabled != d.lastPTT.ChatEnabled ||
			ptt.StateMode != d.lastPTT.StateMode ||
			ptt.ButtonColor != d.lastPTT.ButtonColor
		if copilotChanged {
			for r := 4; r <= 5; r++ {
				for c := 8; c <= 15; c++ {
					srcIdx := r*21 + c
					newR := currentPayload[srcIdx*3+0]
					newG := currentPayload[srcIdx*3+1]
					newB := currentPayload[srcIdx*3+2]
					oldR := d.lastPayload[srcIdx*3+0]
					oldG := d.lastPayload[srcIdx*3+1]
					oldB := d.lastPayload[srcIdx*3+2]
					isCopilotKey := (r == CopilotRow && c == CopilotCol)
					if !force && d.hasPayload && newR == oldR && newG == oldG && newB == oldB && !(isCopilotKey && (ptt.Held != d.lastPTT.Held || ptt.ChatEnabled != d.lastPTT.ChatEnabled || ptt.ButtonColor != d.lastPTT.ButtonColor || ptt.Controller != d.lastPTT.Controller || ptt.WheelIndex != d.lastPTT.WheelIndex)) {
						continue
					}
					ledID := byte(((r & 0x07) << 5) | (c & 0x1F))
					if err := d.sendITE829x(d.fd, ITEReportID8910, ITECmdSetLED, ledID, newR, newG, newB); err != nil {
						d.authed = false
						return err
					}
					time.Sleep(180 * time.Microsecond)
				}
			}

			// Sync rear lightbar (048d:8911) cleanly during momentary physical Copilot key holds/launches
			// (Note: never override independent Rear Exhaust thermal mode just because WheelOpen is docked!)
			if ptt.Controller == ControllerCopilotService && (ptt.Held || ptt.ShortPressActive || ptt.LaunchActive) {
				targetSlotIdx := ptt.WheelIndex
				if ptt.LaunchActive {
					targetSlotIdx = ptt.LaunchedIndex
				}
				pal := GetCopilotWheelPalette(targetSlotIdx)
				d.setLightBarStaticRGB(pal.Primary, 5, 2)
			} else if ptt.Held {
				// Steady Cyan (<1s) -> Purple (>=1s) during Stalwart PTT hold (no rapid color toggling)
				if ptt.HoldDuration >= time.Second {
					d.setLightBarState(ITELightBarStatic, 7, 5, 2)
				} else {
					d.setLightBarState(ITELightBarStatic, 5, 5, 2)
				}
			}
		}

		if d.redragonFD != nil {
			d.sendRedragonFrame(&currentPayload, force || needStaticHeal || justConnectedRedragon || capsToggled || numToggled || scrollToggled)
		}

		d.lastPayload = currentPayload
		d.lastLatch = st
		d.hasLatch = true
		d.lastPTT = ptt
		return nil
	}

	pkt := make([]byte, PacketSize)
	pkt[0] = d.reportID
	pkt[1] = CmdSetLED
	pkt[4] = 0x01
	pkt[6] = byte(LEDPayloadLen & 0xFF)
	pkt[7] = byte((LEDPayloadLen >> 8) & 0xFF)
	copy(pkt[8:], currentPayload[:])

	if err := d.setFeature(pkt); err != nil {
		d.authed = false
		return err
	}
	d.lastPayload = currentPayload
	d.lastLatch = st
	d.hasLatch = true
	d.lastPTT = ptt
	return nil
}

func absByteDiff(a, b byte) int {
	if a > b {
		return int(a - b)
	}
	return int(b - a)
}

func (d *Device) SetAllLEDs(colors []openrgb.Color) error {
	d.mu.Lock()
	defer d.mu.Unlock()

	if d.fd == nil {
		return fmt.Errorf("device not open")
	}

	if !d.authed {
		if err := d.Authenticate(); err != nil {
			return err
		}
	}

	minInterval := 45 * time.Millisecond
	if d.isClevoITE {
		// Adaptive pacing based on how many USB packets were sent in the previous frame:
		// - Sparse/reactive updates (e.g. type_follow, key_ripple) run at ~33 FPS (30ms)
		// - Full 120-key changes scale up to 68ms so USB 1.1 Endpoint 0 is never saturated
		minInterval = time.Duration(d.lastSentCount) * 550 * time.Microsecond
		if minInterval < 30*time.Millisecond {
			minInterval = 30 * time.Millisecond
		} else if minInterval > 68*time.Millisecond {
			minInterval = 68 * time.Millisecond
		}
	}
	now := time.Now()
	if elapsed := now.Sub(d.lastWrite); elapsed < minInterval {
		time.Sleep(minInterval - elapsed)
		now = time.Now()
	}

	osWakeDetected := !d.lastTickTime.IsZero() && now.Sub(d.lastTickTime) > 4*time.Second
	d.lastTickTime = now
	if d.isClevoITE {
		DisableClevoECKeyboardSleepTimer(osWakeDetected)
		if osWakeDetected {
			NotifyKeyboardSystemWake()
		}
	}

	kbdBright, brightAnimating := GetSmoothedKeyboardBrightness()
	wokeFromIdleSleep := d.wasIdleSleeping && !kbdBright.IsSleeping
	d.wasIdleSleeping = kbdBright.IsSleeping
	brightChanged := kbdBright != d.lastKbdBright || brightAnimating || wokeFromIdleSleep || osWakeDetected
	d.lastKbdBright = kbdBright

	EnsureControllerTrackerStarted()
	if len(colors) >= NumLEDs {
		colors = ApplyControllerOverlayToZone(openrgb.KeyboardZone, colors)
	}

	var sumPrR, sumPrG, sumPrB, cntPr int
	var sumSecR, sumSecG, sumSecB, cntSec int
	n := len(colors)
	allBlack := true
	for i := 0; i < NumLEDs; i++ {
		var c openrgb.Color
		if i < n {
			c = colors[i]
		}
		if c.R > 0 || c.G > 0 || c.B > 0 {
			allBlack = false
			col := i % 21
			if col <= 10 {
				sumPrR += int(c.R)
				sumPrG += int(c.G)
				sumPrB += int(c.B)
				cntPr++
			} else {
				sumSecR += int(c.R)
				sumSecG += int(c.G)
				sumSecB += int(c.B)
				cntSec++
			}
		}
		d.rawPayload[i*3+0] = c.R
		d.rawPayload[i*3+1] = c.G
		d.rawPayload[i*3+2] = c.B
		scaled := ApplyKeyboardBrightness(c, kbdBright)
		d.basePayload[i*3+0] = scaled.R
		d.basePayload[i*3+1] = scaled.G
		d.basePayload[i*3+2] = scaled.B
	}
	if cntPr > 0 {
		pr := openrgb.Color{R: uint8(sumPrR / cntPr), G: uint8(sumPrG / cntPr), B: uint8(sumPrB / cntPr)}
		sec := pr
		if cntSec > 0 {
			sec = openrgb.Color{R: uint8(sumSecR / cntSec), G: uint8(sumSecG / cntSec), B: uint8(sumSecB / cntSec)}
		}
		UpdateControllerRigPalette(pr, sec)
	}
	wasBlackout := d.isBlackout
	d.isBlackout = allBlack

	// If waking out of blackout or OS sleep on Clevo ITE (048d:8910), re-assert per-key mode and max brightness
	if d.isClevoITE && ((wasBlackout && !allBlack) || osWakeDetected) {
		DisableClevoECKeyboardSleepTimer(true)
		_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdAnim, ITECmdClear, 0, 0, 0)
		time.Sleep(2 * time.Millisecond)
		_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0x02, 0, 0)
		time.Sleep(2 * time.Millisecond)
		d.lastBrightWrite = time.Now()
		d.lastFullRefresh = time.Time{}
		d.lightbarMu.Lock()
		d.lbForceResync = true
		d.lightbarMu.Unlock()
		d.lastLBCheck = time.Time{}
		d.hasPayload = false
	} else if d.isClevoITE && wokeFromIdleSleep && !allBlack {
		DisableClevoECKeyboardSleepTimer(true)
		_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0x02, 0, 0)
		time.Sleep(400 * time.Microsecond)
		d.lastBrightWrite = time.Now()
		d.lastFullRefresh = time.Time{}
	}

	currentPayload := d.basePayload

	// Overlay live momentary Copilot PTT press-and-hold animation AND lock key states
	ptt := ReadCopilotPTTState()
	applyCopilotPTTOverlay(&currentPayload, ptt)

	st := ReadLatchState()
	prevCaps := d.hasLatch && d.lastLatch.CapsLock
	prevScroll := d.hasLatch && d.lastLatch.ScrollLock
	capsToggled := !d.hasLatch || st.CapsLock != prevCaps
	applyLatchOverlay(&currentPayload, st, prevScroll)
	d.lastLatch = st
	d.hasLatch = true
	d.lastPTT = ptt

	if d.isClevoITE && !ptt.Held && !ptt.LaunchActive && !ptt.ShortPressActive {
		d.syncExhaustPorts8911(d.isBlackout, colors)
	}

	// Periodically re-assert hardware brightness (every 1s) and full 120-key refresh (every 2.5s)
	// so if the Clevo EC, Fn key, or power management ever dims or resets the MCU, it self-heals.
	periodicFullRefresh := false
	if d.isClevoITE && !allBlack {
		if brightChanged || time.Since(d.lastBrightWrite) >= time.Second {
			_ = d.sendITE829x(d.fd, ITEReportID8910, ITECmdBrightness, ITEBrightnessMax, 0x02, 0, 0)
			time.Sleep(400 * time.Microsecond)
			d.lastBrightWrite = time.Now()
		}
		if d.lastFullRefresh.IsZero() || time.Since(d.lastFullRefresh) >= 2500*time.Millisecond {
			periodicFullRefresh = true
			d.lastFullRefresh = time.Now()
		}
	}

	justConnectedRedragon := false
	if d.isClevoITE && d.redragonFD == nil && time.Since(d.lastRedragonProbe) >= 2*time.Second {
		d.lastRedragonProbe = time.Now()
		if d.openRedragon() {
			justConnectedRedragon = true
		}
	}

	if d.hasPayload && !periodicFullRefresh && !brightChanged && !justConnectedRedragon && currentPayload == d.lastPayload && !capsToggled {
		d.lastSentCount = 0
		d.lastWrite = time.Now()
		return nil
	}

	if d.isClevoITE {
		if d.redragonFD != nil {
			d.sendRedragonFrame(&currentPayload, true)
		}
		sentCount := 0
		for row := 0; row < ITERows; row++ {
			for col := 0; col < ITECols; col++ {
				srcIdx := row*21 + col
				if srcIdx >= NumLEDs {
					srcIdx = NumLEDs - 1
				}
				r := currentPayload[srcIdx*3+0]
				g := currentPayload[srcIdx*3+1]
				b := currentPayload[srcIdx*3+2]

				isCapsKey := row == CapsLockRow && (col == CapsLockLeftCol || col == CapsLockRightCol)
				if d.hasPayload && !periodicFullRefresh && !(isCapsKey && capsToggled) {
					oldR := d.lastPayload[srcIdx*3+0]
					oldG := d.lastPayload[srcIdx*3+1]
					oldB := d.lastPayload[srcIdx*3+2]
					if oldR == r && oldG == g && oldB == b {
						continue
					}
					// During an active brightness/sleep fade (brightChanged), send every 1-LSB step so the
					// 2.5s fade to 10% is completely smooth; otherwise filter 1-LSB sub-perceptual noise.
					if !brightChanged {
						isEndpoint := (r == 0 && g == 0 && b == 0) || (r == 255 && g == 255 && b == 255)
						if !isEndpoint && absByteDiff(oldR, r) <= 1 && absByteDiff(oldG, g) <= 1 && absByteDiff(oldB, b) <= 1 {
							currentPayload[srcIdx*3+0] = oldR
							currentPayload[srcIdx*3+1] = oldG
							currentPayload[srcIdx*3+2] = oldB
							continue
						}
					}
				}

				ledID := byte(((row & 0x07) << 5) | (col & 0x1F))
				if err := d.sendITE829x(d.fd, ITEReportID8910, ITECmdSetLED, ledID, r, g, b); err != nil {
					d.authed = false
					d.hasPayload = false
					return err
				}
				sentCount++
				if isCapsKey {
					time.Sleep(250 * time.Microsecond)
				} else if sentCount%4 == 0 {
					time.Sleep(180 * time.Microsecond)
				}
			}
		}

		d.lastSentCount = sentCount
		d.lastWrite = time.Now()
		d.lastPayload = currentPayload
		d.hasPayload = true
		return nil
	}

	d.syncRedragonClockLocked(false)

	pkt := make([]byte, PacketSize)
	pkt[0] = d.reportID
	pkt[1] = CmdSetLED
	pkt[4] = 0x01
	pkt[6] = byte(LEDPayloadLen & 0xFF)
	pkt[7] = byte((LEDPayloadLen >> 8) & 0xFF)
	copy(pkt[8:], currentPayload[:])

	err := d.setFeature(pkt)
	if err != nil {
		d.authed = false
		d.hasPayload = false
		return err
	}

	d.lastWrite = time.Now()
	d.lastPayload = currentPayload
	d.hasPayload = true
	return nil
}

func (d *Device) SetSolidColor(col openrgb.Color) error {
	colors := make([]openrgb.Color, NumLEDs)
	for i := range colors {
		colors[i] = col
	}
	return d.SetAllLEDs(colors)
}

