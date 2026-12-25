package openrgb

import (
	"context"
	"fmt"
	"math"
	"sync"
	"time"
)

type ServerTarget int

const (
	TargetGuest ServerTarget = iota
	TargetHost
	TargetKeyboard
	// TargetNone marks a zone index kept for effect-layout compatibility
	// but with no physical hardware behind it on the current rig.
	TargetNone
)

// HostAuraDevice is the ASUS ROG MAXIMUS XI HERO Addressable (Aura USB
// 0b05:18a3) controller, enumerated on the host after the 4 ENE DRAM sticks.
const HostAuraDevice = 4

type KeyboardSender interface {
	SendFrame(colors []Color) error
}

type ZoneInfo struct {
	Target   ServerTarget
	DeviceID uint32
	ZoneID   uint32
	LEDCount int
}

type DynamicZoneDescriptor struct {
	Index       int    `json:"index"`
	Name        string `json:"name"`
	DeviceType  string `json:"device_type"` // "ram", "gpu", "mouse", "fan", "mobo", "keyboard"
	Target      string `json:"target"`      // "host", "guest", "keyboard"
	LEDCount    int    `json:"led_count"`
	IsConnected bool   `json:"is_connected"`
	DeviceID    uint32 `json:"device_id"`
	ZoneID      uint32 `json:"zone_id"`
}

const KeyboardZone = 16

var DefaultZones = []ZoneInfo{
	// 0..3: RAM x4 (Host, Devices 0..3, 5 LEDs each = 20 LEDs)
	{Target: TargetHost, DeviceID: 0, ZoneID: 0, LEDCount: 5},
	{Target: TargetHost, DeviceID: 1, ZoneID: 0, LEDCount: 5},
	{Target: TargetHost, DeviceID: 2, ZoneID: 0, LEDCount: 5},
	{Target: TargetHost, DeviceID: 3, ZoneID: 0, LEDCount: 5},

	// 4: GPU (Guest, Device 0, 1 LED)
	{Target: TargetGuest, DeviceID: 0, ZoneID: 0, LEDCount: 1},

	// 5..7: Mouse (Guest, Device 1: Logo 1, Wheel 1, Strip 9 = 11 LEDs)
	{Target: TargetGuest, DeviceID: 1, ZoneID: 0, LEDCount: 1},
	{Target: TargetGuest, DeviceID: 1, ZoneID: 1, LEDCount: 1},
	{Target: TargetGuest, DeviceID: 1, ZoneID: 2, LEDCount: 9},

	// 8: Aura Addressable 1 (Host, Maximus XI Hero Aura USB, Zone 0, 16 LEDs)
	{Target: TargetHost, DeviceID: HostAuraDevice, ZoneID: 0, LEDCount: 16},

	// 9: Mobo Onboard Aura (not exposed on the Maximus XI Hero)
	{Target: TargetNone, LEDCount: 2},

	// 10..12: Aura Addressable 2..4 (Host, Maximus XI Hero Aura USB, Zones 1..3, 16 LEDs each)
	{Target: TargetHost, DeviceID: HostAuraDevice, ZoneID: 1, LEDCount: 16},
	{Target: TargetHost, DeviceID: HostAuraDevice, ZoneID: 2, LEDCount: 16},
	{Target: TargetHost, DeviceID: HostAuraDevice, ZoneID: 3, LEDCount: 16},

	// 13..15: former external Aura Addressable box (not present on this rig)
	{Target: TargetNone, LEDCount: 16},
	{Target: TargetNone, LEDCount: 16},
	{Target: TargetNone, LEDCount: 16},

	// 16: Redragon K762 PRO Keyboard (Guest, 126 LEDs: 21 cols x 6 rows)
	{Target: TargetKeyboard, DeviceID: 0, ZoneID: 0, LEDCount: 126},
}

// LiveAudioSnapshot holds the current live desktop audio state so every mode/effect
// can dynamically react to music and sound across all 21 keyboard columns and peripheral zones.
type LiveAudioSnapshot struct {
	Level         float64
	Beat          float64
	Bands         [8]float64
	Active        bool
	IsMusicEffect bool
}

type Fleet struct {
	mu              sync.Mutex
	GuestClient     *Client
	HostClient      *Client
	KeyboardClient  KeyboardSender
	DirectMouse     *DirectRazerMouse
	mouseOverlay    func([]Color) []Color
	stopCh          chan struct{}
	Zones           []ZoneInfo
	zoneCache       map[int][]Color
	smoothState     map[int][][3]float64
	transitionStart map[int][][3]float64
	transitionAt    time.Time
	transitionDur   time.Duration
	zoneAnimGen     uint64
	liveAudio       LiveAudioSnapshot
}

func NewFleet(guestAddr, hostAddr string) *Fleet {
	f := &Fleet{
		GuestClient: NewClient(guestAddr, "arcobocconotto-guest"),
		HostClient:  NewClient(hostAddr, "arcobocconotto-host"),
		DirectMouse: NewDirectRazerMouse(),
		stopCh:      make(chan struct{}),
		Zones:       DefaultZones,
		zoneCache:   make(map[int][]Color),
		smoothState: make(map[int][][3]float64),
	}
	go f.mouseOverlayWatchdog()

	f.GuestClient.SetOnConnect(func(c *Client) error {
		// Put guest devices (0=GPU, 1=Mouse when plugged in) in Direct mode
		count, err := c.ControllerCountDirect()
		if err != nil {
			return err
		}
		for devID := uint32(0); devID <= 1 && devID < count; devID++ {
			_ = c.ApplyDirectModeDirect(devID)
		}
		return nil
	})

	f.HostClient.SetOnConnect(func(c *Client) error {
		// Resize the Aura Addressable headers (zones start at 0 LEDs)
		for z := uint32(0); z < 4; z++ {
			_ = c.ResizeZoneDirect(HostAuraDevice, z, 16)
		}

		// Put all host devices (0..3=RAM, 4=Aura USB) in Direct mode
		count, err := c.ControllerCountDirect()
		if err != nil {
			return err
		}
		for devID := uint32(0); devID <= HostAuraDevice && devID < count; devID++ {
			_ = c.ApplyDirectModeDirect(devID)
		}
		return nil
	})

	return f
}

func (f *Fleet) SetKeyboardClient(client KeyboardSender) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.KeyboardClient = client
}

func (f *Fleet) SetMouseOverlay(fn func([]Color) []Color) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.mouseOverlay = fn
}

func (f *Fleet) buildMouseFrameLocked() []Color {
	mouseBuf := make([]Color, 11)
	copy(mouseBuf[0:1], f.getZoneCached(5))
	copy(mouseBuf[1:2], f.getZoneCached(6))
	copy(mouseBuf[2:11], f.getZoneCached(7))
	if f.mouseOverlay != nil {
		return f.mouseOverlay(mouseBuf)
	}
	return mouseBuf
}

func (f *Fleet) pushMouseFrameLocked(force bool) error {
	mouseBuf := f.buildMouseFrameLocked()
	if f.DirectMouse != nil && f.DirectMouse.UpdateLEDs(mouseBuf, force) {
		return nil
	}
	return f.GuestClient.UpdateLEDs(1, mouseBuf)
}

func (f *Fleet) mouseOverlayWatchdog() {
	ticker := time.NewTicker(40 * time.Millisecond)
	defer ticker.Stop()
	for {
		select {
		case <-f.stopCh:
			return
		case <-ticker.C:
			f.mu.Lock()
			if f.DirectMouse != nil {
				mouseBuf := f.buildMouseFrameLocked()
				f.DirectMouse.UpdateLEDs(mouseBuf, false)
			}
			f.mu.Unlock()
		}
	}
}

func (f *Fleet) InitDirectMode() {
	f.mu.Lock()
	defer f.mu.Unlock()

	_ = f.GuestClient.Connect()
	_ = f.HostClient.Connect()
}

func (f *Fleet) ClearCache() {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.zoneCache = make(map[int][]Color)
}

func (f *Fleet) snapshotCurrentColorsLocked() map[int][][3]float64 {
	snap := make(map[int][][3]float64, len(f.Zones))
	for zi, z := range f.Zones {
		if z.LEDCount <= 0 {
			continue
		}
		arr := make([][3]float64, z.LEDCount)
		if st, ok := f.smoothState[zi]; ok && len(st) == z.LEDCount {
			copy(arr, st)
		} else if cached, ok := f.zoneCache[zi]; ok && len(cached) == z.LEDCount {
			for i, c := range cached {
				arr[i] = [3]float64{float64(c.R), float64(c.G), float64(c.B)}
			}
		}
		snap[zi] = arr
	}
	return snap
}

// BeginTransition captures the live per-LED colors across every zone so the incoming effect
// or static color smoothly crossfades along an S-curve instead of hard-cutting.
func (f *Fleet) BeginTransition(dur time.Duration) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.zoneAnimGen++
	if dur <= 0 {
		f.transitionStart = nil
		f.transitionDur = 0
		return
	}
	f.transitionStart = f.snapshotCurrentColorsLocked()
	f.transitionAt = time.Now()
	f.transitionDur = dur
}

// CancelTransition aborts any in-progress crossfade for intentional immediate optical strikes
// (e.g., urgent double-strobe alerts or thunderstorm lightning bolts).
func (f *Fleet) CancelTransition() {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.zoneAnimGen++
	f.transitionStart = nil
	f.transitionDur = 0
}

func colorsEqual(a, b []Color) bool {
	if len(a) != len(b) {
		return false
	}
	for i := range a {
		if a[i] != b[i] {
			return false
		}
	}
	return true
}

func (f *Fleet) getZoneCached(zi int) []Color {
	if cached, ok := f.zoneCache[zi]; ok && len(cached) == f.Zones[zi].LEDCount {
		return cached
	}
	return make([]Color, f.Zones[zi].LEDCount)
}

func (f *Fleet) updateTargetZone(zi int, newColors []Color) error {
	zoneInfo := f.Zones[zi]

	if zoneInfo.Target == TargetNone {
		return nil
	}

	if zoneInfo.Target == TargetHost {
		if zoneInfo.DeviceID == HostAuraDevice {
			return f.HostClient.UpdateZoneLEDs(zoneInfo.DeviceID, zoneInfo.ZoneID, newColors)
		}
		// Host devices (ENE DRAM 0..3) use UpdateLEDs
		return f.HostClient.UpdateLEDs(zoneInfo.DeviceID, newColors)
	}

	if zoneInfo.Target == TargetKeyboard {
		if f.KeyboardClient != nil {
			return f.KeyboardClient.SendFrame(newColors)
		}
		return nil
	}

	// Guest devices
	if zoneInfo.DeviceID == 1 {
		// Mouse (Device 1)
		f.zoneCache[zi] = append([]Color(nil), newColors...)
		return f.pushMouseFrameLocked(true)
	}

	if zoneInfo.DeviceID == 0 {
		// GPU (Device 0)
		return f.GuestClient.UpdateLEDs(0, newColors)
	}

	// Device 2 (Aura Box) and Device 3 (Mobo) use UpdateZoneLEDs
	return f.GuestClient.UpdateZoneLEDs(zoneInfo.DeviceID, zoneInfo.ZoneID, newColors)
}

func (f *Fleet) SetAll(c Color) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.zoneAnimGen++
	f.transitionStart = nil
	f.transitionDur = 0
	f.applyUniformColorLocked(c, true)
}

func (f *Fleet) applyUniformColorLocked(c Color, force bool) {
	if f.zoneCache == nil {
		f.zoneCache = make(map[int][]Color)
	}
	if f.smoothState == nil {
		f.smoothState = make(map[int][][3]float64)
	}
	mouseChanged := false
	for zi, z := range f.Zones {
		if z.LEDCount <= 0 {
			continue
		}
		buf := make([]Color, z.LEDCount)
		st := make([][3]float64, z.LEDCount)
		for i := range buf {
			buf[i] = c
			st[i] = [3]float64{float64(c.R), float64(c.G), float64(c.B)}
		}
		unchanged := !force && colorsEqual(f.zoneCache[zi], buf)
		f.zoneCache[zi] = buf
		f.smoothState[zi] = st
		if unchanged {
			continue
		}
		if zi >= 5 && zi <= 7 {
			mouseChanged = true
			continue
		}
		_ = f.updateTargetZone(zi, buf)
	}
	if force || mouseChanged {
		_ = f.pushMouseFrameLocked(force)
	}
}

// TransitionAll smoothly crossfades every zone from its current live per-LED colors to target `c`
// along a cubic smoothstep curve over `dur`, settling cleanly with zero ongoing USB/OpenRGB writes.
func (f *Fleet) TransitionAll(ctx context.Context, target Color, dur time.Duration) {
	if dur <= 0 {
		f.SetAll(target)
		return
	}

	f.mu.Lock()
	f.zoneAnimGen++
	myGen := f.zoneAnimGen
	f.transitionStart = nil
	f.transitionDur = 0
	startSnap := f.snapshotCurrentColorsLocked()
	f.mu.Unlock()

	tR := float64(target.R)
	tG := float64(target.G)
	tB := float64(target.B)

	startTime := time.Now()
	ticker := time.NewTicker(25 * time.Millisecond)
	defer ticker.Stop()

	for {
		select {
		case <-ctx.Done():
			return
		case now := <-ticker.C:
			u := now.Sub(startTime).Seconds() / dur.Seconds()
			if u >= 1.0 {
				f.mu.Lock()
				if f.zoneAnimGen == myGen {
					f.applyUniformColorLocked(target, true)
				}
				f.mu.Unlock()
				return
			}
			// Cubic smoothstep S-curve: zero velocity at start and finish
			w := u * u * (3.0 - 2.0*u)

			f.mu.Lock()
			if f.zoneAnimGen != myGen {
				f.mu.Unlock()
				return
			}
			if f.smoothState == nil {
				f.smoothState = make(map[int][][3]float64)
			}
			mouseUpdated := false
			for zi, z := range f.Zones {
				if z.LEDCount <= 0 {
					continue
				}
				from := startSnap[zi]
				newColors := make([]Color, z.LEDCount)
				st, hasSt := f.smoothState[zi]
				if !hasSt || len(st) != z.LEDCount {
					st = make([][3]float64, z.LEDCount)
					f.smoothState[zi] = st
				}
				for i := 0; i < z.LEDCount; i++ {
					var sR, sG, sB float64
					if i < len(from) {
						sR, sG, sB = from[i][0], from[i][1], from[i][2]
					}
					r := sR + (tR-sR)*w
					g := sG + (tG-sG)*w
					b := sB + (tB-sB)*w
					st[i] = [3]float64{r, g, b}
					newColors[i] = Color{
						R: uint8(math.Round(clampFloat(r, 0, 255))),
						G: uint8(math.Round(clampFloat(g, 0, 255))),
						B: uint8(math.Round(clampFloat(b, 0, 255))),
					}
				}
				if colorsEqual(f.zoneCache[zi], newColors) {
					continue
				}
				f.zoneCache[zi] = append([]Color(nil), newColors...)
				if zi >= 5 && zi <= 7 {
					mouseUpdated = true
					continue
				}
				_ = f.updateTargetZone(zi, newColors)
			}
			if mouseUpdated {
				_ = f.pushMouseFrameLocked(false)
			}
			f.mu.Unlock()
		}
	}
}

// TransitionZoneTo smoothly crossfades a single zone from its current live colors to `target` over `dur`.
func (f *Fleet) TransitionZoneTo(zoneIdx int, target []Color, dur time.Duration) {
	f.mu.Lock()
	if zoneIdx < 0 || zoneIdx >= len(f.Zones) || len(target) == 0 {
		f.mu.Unlock()
		return
	}
	f.zoneAnimGen++
	myGen := f.zoneAnimGen
	n := f.Zones[zoneIdx].LEDCount
	tgtCopy := make([]Color, n)
	for i := 0; i < n; i++ {
		tgtCopy[i] = target[i%len(target)]
	}
	from := make([][3]float64, n)
	if st, ok := f.smoothState[zoneIdx]; ok && len(st) == n {
		copy(from, st)
	} else if cached, ok := f.zoneCache[zoneIdx]; ok && len(cached) == n {
		for i, c := range cached {
			from[i] = [3]float64{float64(c.R), float64(c.G), float64(c.B)}
		}
	}
	f.mu.Unlock()

	if dur <= 0 {
		f.SetZoneLEDArraysInstant(map[int][]Color{zoneIdx: tgtCopy})
		return
	}

	go func() {
		startTime := time.Now()
		ticker := time.NewTicker(25 * time.Millisecond)
		defer ticker.Stop()
		for range ticker.C {
			u := time.Since(startTime).Seconds() / dur.Seconds()
			done := u >= 1.0
			if done {
				u = 1.0
			}
			w := u * u * (3.0 - 2.0*u)

			f.mu.Lock()
			if f.zoneAnimGen != myGen || f.stopCh == nil {
				f.mu.Unlock()
				return
			}
			if f.smoothState == nil {
				f.smoothState = make(map[int][][3]float64)
			}
			st, hasSt := f.smoothState[zoneIdx]
			if !hasSt || len(st) != n {
				st = make([][3]float64, n)
				f.smoothState[zoneIdx] = st
			}
			newColors := make([]Color, n)
			for i := 0; i < n; i++ {
				r := from[i][0] + (float64(tgtCopy[i].R)-from[i][0])*w
				g := from[i][1] + (float64(tgtCopy[i].G)-from[i][1])*w
				b := from[i][2] + (float64(tgtCopy[i].B)-from[i][2])*w
				st[i] = [3]float64{r, g, b}
				newColors[i] = Color{
					R: uint8(math.Round(clampFloat(r, 0, 255))),
					G: uint8(math.Round(clampFloat(g, 0, 255))),
					B: uint8(math.Round(clampFloat(b, 0, 255))),
				}
			}
			changed := !colorsEqual(f.zoneCache[zoneIdx], newColors)
			if changed || done {
				f.zoneCache[zoneIdx] = append([]Color(nil), newColors...)
				if zoneIdx >= 5 && zoneIdx <= 7 {
					_ = f.pushMouseFrameLocked(done)
				} else {
					_ = f.updateTargetZone(zoneIdx, newColors)
				}
			}
			f.mu.Unlock()
			if done {
				return
			}
		}
	}()
}

// SetLiveAudio updates the live audio state used to make all modes sound/music reactive.
func (f *Fleet) SetLiveAudio(snap LiveAudioSnapshot) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.liveAudio = snap
}

func clampFloat(v, lo, hi float64) float64 {
	if v < lo {
		return lo
	}
	if v > hi {
		return hi
	}
	return v
}

func interpBand21(bands [8]float64, col int) float64 {
	pos := (float64(col) / 20.0) * 7.0
	idx := int(math.Floor(pos))
	if idx < 0 {
		return bands[0]
	}
	if idx >= 7 {
		return bands[7]
	}
	frac := pos - float64(idx)
	return bands[idx]*(1.0-frac) + bands[idx+1]*frac
}

// applyLiveAudioModulation dynamically sculpts any active mode's colors across the full 21x6
// keyboard matrix and peripheral zones when desktop sound/music is actively playing.
func (f *Fleet) applyLiveAudioModulation(zi int, rawColors []Color) []Color {
	aud := f.liveAudio
	if !aud.Active || aud.IsMusicEffect || aud.Level <= 0.015 || len(rawColors) == 0 {
		return rawColors
	}

	audioMix := clampFloat(aud.Level*1.45, 0.0, 1.0)
	out := make([]Color, len(rawColors))

	if zi == KeyboardZone && len(rawColors) >= 126 {
		// Compute the active mode's dominant/accent color across the keyboard so dark/sparse keys
		// can still glow with the mode's own palette when equalizer bars rise through them.
		var sumR, sumG, sumB, wSum float64
		for _, c := range rawColors {
			m := float64(max(c.R, max(c.G, c.B)))
			w := 0.1 + (m / 255.0)
			sumR += float64(c.R) * w
			sumG += float64(c.G) * w
			sumB += float64(c.B) * w
			wSum += w
		}
		domR := sumR / wSum
		domG := sumG / wSum
		domB := sumB / wSum
		// Boost dominant palette brightness if the mode is naturally very dim
		domMax := math.Max(domR, math.Max(domG, domB))
		if domMax > 1.0 && domMax < 160.0 {
			boost := 160.0 / domMax
			domR = math.Min(255, domR*boost)
			domG = math.Min(255, domG*boost)
			domB = math.Min(255, domB*boost)
		}

		for col := 0; col < 21; col++ {
			bandVal := interpBand21(aud.Bands, col)
			// Bar height in rows (0.0 .. 6.0) from bottom row 5 up to top row 0
			barHeight := clampFloat(bandVal*6.2+aud.Beat*0.7, 0.0, 6.0)

			for row := 0; row < 6; row++ {
				idx := row*21 + col
				c := rawColors[idx]
				fromBottom := float64(5 - row) // 0 at bottom (row 5), 5 at top (row 0)

				// Fractional fill of this key within the column's equalizer bar
				eqFill := clampFloat((barHeight-fromBottom)/1.15, 0.0, 1.0)
				// Crest highlight at the top edge of the active equalizer bar
				crest := 0.0
				if bandVal > 0.12 {
					crest = clampFloat(1.0-math.Abs(barHeight-(fromBottom+0.45))/0.85, 0.0, 1.0) * bandVal
				}

				r := float64(c.R)
				g := float64(c.G)
				b := float64(c.B)
				keyMax := math.Max(r, math.Max(g, b))

				if eqFill > 0 {
					// If the underlying key in this mode is near-black, lift it with the mode's own palette
					if keyMax < 45.0 {
						lift := (1.0 - keyMax/45.0) * eqFill * (0.35 + bandVal*0.55)
						r += domR * lift
						g += domG * lift
						b += domB * lift
					}
					// Boost vibrancy inside the active frequency bar
					gain := 1.0 + audioMix*(eqFill*0.50+aud.Beat*0.28)
					r *= gain
					g *= gain
					b *= gain

					// Add luminous crest highlight at the bar peak & on bass kicks
					spec := audioMix * (crest*0.52 + aud.Beat*eqFill*0.22)
					if spec > 0 {
						// Complementary/luminous tint derived from the mode's palette
						r = r*(1.0-spec) + math.Min(255, domR*0.65+255.0*0.35)*spec
						g = g*(1.0-spec) + math.Min(255, domG*0.65+255.0*0.35)*spec
						b = b*(1.0-spec) + math.Min(255, domB*0.65+255.0*0.35)*spec
					}
				} else {
					// Gently sculpt keys above the equalizer bar so the 21-column wave is crisp across the whole board
					dim := 1.0 - audioMix*0.38*(1.0-bandVal*0.4)
					r *= dim
					g *= dim
					b *= dim
				}

				out[idx] = Color{
					R: uint8(math.Round(clampFloat(r, 0, 255))),
					G: uint8(math.Round(clampFloat(g, 0, 255))),
					B: uint8(math.Round(clampFloat(b, 0, 255))),
				}
			}
		}
		return out
	}

	// Peripheral zones (RAM, Fans, GPU, Mouse): modulate smoothly with corresponding frequency band & beat
	bandIdx := zi % 8
	bandVal := aud.Bands[bandIdx]
	gain := 1.0 - audioMix*0.22 + audioMix*(bandVal*0.55+aud.Beat*0.32)
	spec := audioMix * (aud.Beat * 0.24)
	for i, c := range rawColors {
		r := float64(c.R)*gain + 255.0*spec
		g := float64(c.G)*gain + 255.0*spec
		b := float64(c.B)*gain + 255.0*spec
		out[i] = Color{
			R: uint8(math.Round(clampFloat(r, 0, 255))),
			G: uint8(math.Round(clampFloat(g, 0, 255))),
			B: uint8(math.Round(clampFloat(b, 0, 255))),
		}
	}
	return out
}

// LiveControllerOverlay (optional) sculpts live 8BitDo controller stick vectors,
// trigger afterburners, and button shockwaves onto non-keyboard OpenRGB zones (Mouse, RAM, Fans).
var LiveControllerOverlay func(zi int, rawColors []Color) []Color

type frameSmoothMode int

const (
	smoothModeContinuous frameSmoothMode = iota
	smoothModeReactive
	smoothModeInstant
)

// SetZoneLEDArrays applies temporal low-pass smoothing and mode-switch S-curve crossfading
// across frames so all continuous animations and effect transitions are silky smooth.
func (f *Fleet) SetZoneLEDArrays(zoneArrays map[int][]Color) {
	f.setZoneLEDArraysInternal(zoneArrays, smoothModeContinuous)
}

// SetZoneLEDArraysReactive preserves crisp <25ms tactile attack on struck keys while smoothing
// ambient color shifts, thermal heatmaps, decay tails, mouse mirroring, and mode switches.
func (f *Fleet) SetZoneLEDArraysReactive(zoneArrays map[int][]Color) {
	f.setZoneLEDArraysInternal(zoneArrays, smoothModeReactive)
}

// SetZoneLEDArraysInstant bypasses temporal smoothing strictly for intentional hard optical strikes
// such as thunderstorm lightning bolts and urgent strobe notification alerts.
func (f *Fleet) SetZoneLEDArraysInstant(zoneArrays map[int][]Color) {
	f.setZoneLEDArraysInternal(zoneArrays, smoothModeInstant)
}

func (f *Fleet) setZoneLEDArraysInternal(zoneArrays map[int][]Color, mode frameSmoothMode) {
	f.mu.Lock()
	defer f.mu.Unlock()

	if f.smoothState == nil {
		f.smoothState = make(map[int][][3]float64)
	}

	crossfadeActive := false
	crossfadeWeight := 1.0
	if mode != smoothModeInstant && f.transitionDur > 0 && f.transitionStart != nil {
		u := time.Since(f.transitionAt).Seconds() / f.transitionDur.Seconds()
		if u >= 1.0 {
			f.transitionStart = nil
			f.transitionDur = 0
		} else {
			if u < 0 {
				u = 0
			}
			crossfadeActive = true
			crossfadeWeight = u * u * (3.0 - 2.0*u)
		}
	}

	mouseUpdated := false
	audioActive := f.liveAudio.Active && f.liveAudio.Level > 0.015

	for zi, origColors := range zoneArrays {
		if zi < 0 || zi >= len(f.Zones) || len(origColors) == 0 {
			continue
		}

		rawColors := origColors
		if mode != smoothModeInstant && audioActive && !f.liveAudio.IsMusicEffect {
			rawColors = f.applyLiveAudioModulation(zi, origColors)
		}
		if mode != smoothModeInstant && zi != KeyboardZone && LiveControllerOverlay != nil {
			rawColors = LiveControllerOverlay(zi, rawColors)
		}

		newColors := make([]Color, len(rawColors))
		st, hasSt := f.smoothState[zi]
		if !hasSt || len(st) != len(rawColors) {
			st = make([][3]float64, len(rawColors))
			for i, c := range rawColors {
				st[i] = [3]float64{float64(c.R), float64(c.G), float64(c.B)}
			}
			f.smoothState[zi] = st
		}

		if mode == smoothModeInstant {
			for i, c := range rawColors {
				st[i] = [3]float64{float64(c.R), float64(c.G), float64(c.B)}
				newColors[i] = c
			}
		} else {
			baseAlpha := 0.22
			if zi == KeyboardZone {
				baseAlpha = 0.18
			}
			if f.liveAudio.IsMusicEffect {
				// High-contrast transient attack with fluid decay so music beats punch sharply without strobing noise
				baseAlpha = 0.36
			} else if audioActive {
				// Faster, responsive tracking when dancing to live audio while still silky-smooth
				baseAlpha = 0.45
				if zi == KeyboardZone {
					baseAlpha = 0.40
				}
			}

			var fromSnap [][3]float64
			if crossfadeActive {
				fromSnap = f.transitionStart[zi]
			}

			for i, c := range rawColors {
				tR := float64(c.R)
				tG := float64(c.G)
				tB := float64(c.B)

				if crossfadeActive && i < len(fromSnap) {
					sR, sG, sB := fromSnap[i][0], fromSnap[i][1], fromSnap[i][2]
					r := sR + (tR-sR)*crossfadeWeight
					g := sG + (tG-sG)*crossfadeWeight
					b := sB + (tB-sB)*crossfadeWeight
					st[i] = [3]float64{r, g, b}
				} else {
					alpha := baseAlpha
					if f.liveAudio.IsMusicEffect {
						curMax := math.Max(st[i][0], math.Max(st[i][1], st[i][2]))
						tgtMax := math.Max(tR, math.Max(tG, tB))
						if tgtMax-curMax > 26.0 {
							alpha = 0.90
						} else if tgtMax > curMax {
							alpha = 0.72
						} else {
							alpha = 0.34
						}
					} else if mode == smoothModeReactive && zi == KeyboardZone {
						curMax := math.Max(st[i][0], math.Max(st[i][1], st[i][2]))
						tgtMax := math.Max(tR, math.Max(tG, tB))
						if tgtMax-curMax > 42.0 {
							// Physical key-strike / ripple hit: crisp <25ms tactile attack
							alpha = 0.84
						} else {
							alpha = 0.20
						}
					} else if audioActive {
						curMax := math.Max(st[i][0], math.Max(st[i][1], st[i][2]))
						tgtMax := math.Max(tR, math.Max(tG, tB))
						if tgtMax-curMax > 30.0 {
							alpha = 0.76
						}
					}
					st[i][0] += (tR - st[i][0]) * alpha
					st[i][1] += (tG - st[i][1]) * alpha
					st[i][2] += (tB - st[i][2]) * alpha
				}

				newColors[i] = Color{
					R: uint8(math.Round(clampFloat(st[i][0], 0, 255))),
					G: uint8(math.Round(clampFloat(st[i][1], 0, 255))),
					B: uint8(math.Round(clampFloat(st[i][2], 0, 255))),
				}
			}
		}

		if colorsEqual(f.zoneCache[zi], newColors) {
			continue
		}

		if zi >= 5 && zi <= 7 {
			mouseUpdated = true
			f.zoneCache[zi] = append([]Color(nil), newColors...)
			continue
		}

		f.zoneCache[zi] = append([]Color(nil), newColors...)
		_ = f.updateTargetZone(zi, newColors)
	}

	if mouseUpdated {
		_ = f.pushMouseFrameLocked(false)
	}
}

func (f *Fleet) Close() {
	f.mu.Lock()
	defer f.mu.Unlock()
	if f.stopCh != nil {
		close(f.stopCh)
		f.stopCh = nil
	}
	if f.DirectMouse != nil {
		_ = f.DirectMouse.Close()
	}
	_ = f.GuestClient.Close()
	_ = f.HostClient.Close()
}

func (f *Fleet) GetDynamicZoneDescriptors() []DynamicZoneDescriptor {
	f.mu.Lock()
	defer f.mu.Unlock()

	names := []string{
		"Host RAM Stick 1 (ENE DRAM)",
		"Host RAM Stick 2 (ENE DRAM)",
		"Host RAM Stick 3 (ENE DRAM)",
		"Host RAM Stick 4 (ENE DRAM)",
		"ASUS Aura GPU",
		"Razer Basilisk V3 Logo",
		"Razer Basilisk V3 Scroll Wheel",
		"Razer Basilisk V3 Underglow Strip",
		"Clevo X580WNT-G Left Rear Exhaust Strip (048d:8911)",
		"Motherboard Onboard Aura",
		"Clevo X580WNT-G Right Rear Exhaust Strip (048d:8911)",
		"Mobo ARGB Header 3 (Aura Addressable 3)",
		"Mobo ARGB Header 4 (Aura Addressable 4)",
		"Aura Addressable Box Header 2",
		"Aura Addressable Box Header 3",
		"Aura Addressable Box Header 4",
		"Clevo X580WNT-G Per-Key RGB Keyboard (048d:8910, 20x6 Matrix)",
	}

	types := []string{
		"ram", "ram", "ram", "ram",
		"gpu",
		"mouse", "mouse", "mouse",
		"exhaust",
		"mobo",
		"exhaust", "fan",
		"fan", "fan", "fan", "fan",
		"keyboard",
	}

	targets := []string{
		"host", "host", "host", "host",
		"guest",
		"guest", "guest", "guest",
		"host",
		"none",
		"host", "host",
		"host", "none", "none", "none",
		"keyboard",
	}

	res := make([]DynamicZoneDescriptor, len(f.Zones))
	for i, zi := range f.Zones {
		name := fmt.Sprintf("Zone %d", i)
		if i < len(names) {
			name = names[i]
		}
		dType := "other"
		if i < len(types) {
			dType = types[i]
		}
		target := "guest"
		if i < len(targets) {
			target = targets[i]
		}

		connected := true
		if zi.Target == TargetKeyboard && f.KeyboardClient == nil {
			connected = false
		}
		if zi.Target == TargetNone {
			connected = false
		}
		if i >= 5 && i <= 7 && f.DirectMouse != nil && f.DirectMouse.IsConnected() {
			target = "direct_hid"
			connected = true
		}

		res[i] = DynamicZoneDescriptor{
			Index:       i,
			Name:        name,
			DeviceType:  dType,
			Target:      target,
			LEDCount:    zi.LEDCount,
			IsConnected: connected,
			DeviceID:    zi.DeviceID,
			ZoneID:      zi.ZoneID,
		}
	}
	return res
}
