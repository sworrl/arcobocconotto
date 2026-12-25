package effects

import (
	"context"
	"math"
	"math/rand"
	"sync"
	"time"

	"arcobocconotto/pkg/openrgb"
	"arcobocconotto/pkg/redragon"
)

// MusicThemeDef defines metadata for each music visualizer & album-art reactive theme.
type MusicThemeDef struct {
	ID          string   `json:"id"`
	Name        string   `json:"name"`
	Description string   `json:"description"`
	PaletteHex  []string `json:"palette_hex"`
}

// MusicThemes is the canonical registry of all 11 music & Spotify-reactive lighting themes.
var MusicThemes = []MusicThemeDef{
	{
		ID:          "music_spectrum",
		Name:        "Audio Spectrum Bars",
		Description: "21-column 55Hz FFT spectrum with falling peak-hold caps and peripheral beat waves",
		PaletteHex:  []string{"00F0FF", "00FF66", "FF007F", "FFE600"},
	},
	{
		ID:          "music_bass_pulse",
		Name:        "Bass Drop Shockwave",
		Description: "Radial shockwaves erupting from WASD on every kick drum with sub-bass afterglow",
		PaletteHex:  []string{"FF0055", "7B1FA2", "00F0FF", "140028"},
	},
	{
		ID:          "music_neon_equalizer",
		Name:        "Neon Club Equalizer",
		Description: "Club stereo EQ with white peak markers, snare center flashes, and vivid track hues",
		PaletteHex:  []string{"39FF14", "00FFFF", "FF00FF", "0E0520"},
	},
	{
		ID:          "music_vu_meter",
		Name:        "Studio Mastering VU Meter",
		Description: "Horizontal console VU dB bar across 21 columns with orange/red clip peaks and RAM stereos",
		PaletteHex:  []string{"00FF55", "FFE600", "FF1E00", "08140C"},
	},
	{
		ID:          "music_concert_rhythm",
		Name:        "Live Concert Lightshow",
		Description: "Sweeping stage trusses, kick floor cannons, center snare blinders, and hi-hat laser sparkles",
		PaletteHex:  []string{"39C5BB", "FF69B4", "FFFFFF", "120028"},
	},
	{
		ID:          "music_synthwave_audio",
		Name:        "Outrun Retrowave Sync",
		Description: "Beat-accelerated synthwave grid scrolling over an audio-throbbing cyber horizon sun",
		PaletteHex:  []string{"FF007F", "00F0FF", "FFE600", "240046"},
	},
	{
		ID:          "music_subwoofer_heat",
		Name:        "Subwoofer Thermal Slam",
		Description: "Molten bass plasma erupting upward from spacebar on kick impacts with snare flares",
		PaletteHex:  []string{"FF1100", "FF6D00", "FFD600", "1A0000"},
	},
	{
		ID:          "music_frequency_rain",
		Name:        "Harmonic Beat Rain",
		Description: "Spectral droplets cascading down columns fired strictly by bass, vocal, and hi-hat peaks",
		PaletteHex:  []string{"00E5FF", "7C4DFF", "FF4081", "FFFFFF"},
	},
	{
		ID:          "music_ambient_swell",
		Name:        "Ambient Velvet Swell",
		Description: "Warm silk spectral aurora blooming across all zones with song energy and builds",
		PaletteHex:  []string{"8E6BFF", "38BDF8", "F472B6", "140E26"},
	},
	{
		ID:          "music_strobe_rave",
		Name:        "Festival Rave Strobe",
		Description: "Sharp kick/snare/hi-hat transient cannons triggering full-rig strobe contrast and exhaust flashes",
		PaletteHex:  []string{"00FFCC", "FF0055", "FFFF00", "8A2BE2"},
	},
	{
		ID:          "album_art_ambient",
		Name:        "Spotify Album Art Ambient",
		Description: "Real cover-art palette flowing smoothly across every zone while breathing with live beat energy",
		PaletteHex:  []string{"1DB954", "00F0FF", "FF007F", "0B1914"},
	},
}

func init() {
	Register("music_spectrum", runMusicSpectrum)
	Register("music_bass_pulse", runMusicBassPulse)
	Register("music_neon_equalizer", runMusicNeonEqualizer)
	Register("music_vu_meter", runMusicVUMeter)
	Register("music_concert_rhythm", runMusicConcertRhythm)
	Register("music_synthwave_audio", runMusicSynthwaveAudio)
	Register("music_subwoofer_heat", runMusicSubwooferHeat)
	Register("music_frequency_rain", runMusicFrequencyRain)
	Register("music_ambient_swell", runMusicAmbientSwell)
	Register("music_strobe_rave", runMusicStrobeRave)
	Register("album_art_ambient", runAlbumArtAmbient)
}

const musicFrameInterval = 18 * time.Millisecond // ~55Hz ultra-responsive music visualizers

var (
	musicPalMu     sync.Mutex
	smoothMusicPal [][3]float64
	lastMusicPalAt time.Time

	musicCtrlMu     sync.Mutex
	lastCtrlPalPush time.Time
)

type musicSample struct {
	Level   float64
	Beat    float64
	Kick    float64
	Snare   float64
	HiHat   float64
	Bass    float64
	Mid     float64
	High    float64
	Bands   [8]float64
	Active  bool
	Playing bool
}

func sampleMusicFrame() musicSample {
	a := currentEngineAudio()
	r := GetRichAudioSnapshot()
	tr := GetGlobalTrackMetadata()

	lvl := math.Max(a.Level, r.Level)
	beat := math.Max(a.Beat, r.Beat)
	bands := a.Bands
	var sumRich float64
	for i := 0; i < 8; i++ {
		if r.Bands[i] > bands[i] {
			bands[i] = r.Bands[i]
		}
		sumRich += bands[i]
	}

	kick := r.Kick
	if kick == 0 {
		kick = clampFloat01(bands[0]*0.65 + bands[1]*0.55 - 0.12)
		if beat > kick {
			kick = beat * 0.9
		}
	}
	snare := r.Snare
	if snare == 0 {
		snare = clampFloat01((bands[3]+bands[4])*0.65 - 0.10)
	}
	hihat := r.HiHat
	if hihat == 0 {
		hihat = clampFloat01((bands[6]+bands[7])*0.70 - 0.08)
	}

	bass := clampFloat01(bands[0]*0.45 + bands[1]*0.40 + bands[2]*0.25)
	mid := clampFloat01(bands[3]*0.38 + bands[4]*0.38 + bands[5]*0.30)
	high := clampFloat01(bands[6]*0.52 + bands[7]*0.58)

	active := lvl > 0.015 || beat > 0.05 || sumRich > 0.06
	return musicSample{
		Level:   clampFloat01(lvl),
		Beat:    clampFloat01(beat),
		Kick:    clampFloat01(kick),
		Snare:   clampFloat01(snare),
		HiHat:   clampFloat01(hihat),
		Bass:    bass,
		Mid:     mid,
		High:    high,
		Bands:   bands,
		Active:  active,
		Playing: tr.IsPlaying || active,
	}
}

func getLiveMusicPalette(fallback []openrgb.Color) []openrgb.Color {
	meta := GetGlobalTrackMetadata()
	target := make([]openrgb.Color, len(fallback))
	copy(target, fallback)
	if len(meta.Palette) >= 2 && time.Since(meta.LastUpdate) < 6*time.Hour {
		for i := 0; i < len(target) && i < len(meta.Palette); i++ {
			target[i] = HexToColor(meta.Palette[i], fallback[i])
		}
	}

	musicPalMu.Lock()
	defer musicPalMu.Unlock()

	now := time.Now()
	dt := now.Sub(lastMusicPalAt).Seconds()
	lastMusicPalAt = now

	if len(smoothMusicPal) != len(target) || dt > 5.0 {
		smoothMusicPal = make([][3]float64, len(target))
		for i, c := range target {
			smoothMusicPal[i] = [3]float64{float64(c.R), float64(c.G), float64(c.B)}
		}
		return target
	}

	// Smooth 1.2s palette crossfade when track changes on Spotify
	alpha := 1.0 - math.Exp(-dt/1.2)
	out := make([]openrgb.Color, len(target))
	for i, c := range target {
		smoothMusicPal[i][0] += (float64(c.R) - smoothMusicPal[i][0]) * alpha
		smoothMusicPal[i][1] += (float64(c.G) - smoothMusicPal[i][1]) * alpha
		smoothMusicPal[i][2] += (float64(c.B) - smoothMusicPal[i][2]) * alpha
		out[i] = openrgb.Color{
			R: uint8(math.Round(smoothMusicPal[i][0])),
			G: uint8(math.Round(smoothMusicPal[i][1])),
			B: uint8(math.Round(smoothMusicPal[i][2])),
		}
	}
	return out
}

func sampleBandAtCol(bands [8]float64, col int) float64 {
	pos := (float64(col) / 20.0) * 7.0
	idx := int(math.Floor(pos))
	if idx >= 7 {
		return bands[7]
	}
	if idx < 0 {
		return bands[0]
	}
	frac := pos - float64(idx)
	return bands[idx]*(1.0-frac) + bands[idx+1]*frac
}

func clampFloat01(v float64) float64 {
	if v < 0 {
		return 0
	}
	if v > 1 {
		return 1
	}
	return v
}

func syncMusicControllerAndPeripherals(fleet *openrgb.Fleet, kBuf []openrgb.Color, pal []openrgb.Color, s musicSample, now time.Time) map[int][]openrgb.Color {
	zoneArrays := make(map[int][]openrgb.Color, len(fleet.Zones))

	musicCtrlMu.Lock()
	due := now.Sub(lastCtrlPalPush) > 110*time.Millisecond || s.Beat > 0.55
	if due {
		lastCtrlPalPush = now
		primary := pal[0]
		secondary := pal[1]
		if len(pal) >= 3 && s.Kick > 0.45 {
			primary = Blend(pal[0], pal[2], clampFloat01(s.Kick))
		}
		if !s.Active {
			primary = Scale(pal[0], 0.35)
			secondary = Scale(pal[min(1, len(pal)-1)], 0.25)
		}
		redragon.UpdateControllerRigPalette(primary, secondary)
	}
	musicCtrlMu.Unlock()

	for zi, z := range fleet.Zones {
		if zi == openrgb.KeyboardZone {
			zoneArrays[zi] = kBuf
			continue
		}
		buf := make([]openrgb.Color, z.LEDCount)
		for i := 0; i < z.LEDCount; i++ {
			u := float64(i) / float64(max(1, z.LEDCount-1))
			switch {
			case zi <= 3: // 4 RAM sticks = stereo multi-band LED towers
				bandVal := s.Bands[(zi*2)%8]
				fill := clampFloat01((bandVal*1.25 + s.Beat*0.35) - u*0.78)
				c1 := pal[zi%len(pal)]
				c2 := pal[(zi+1)%len(pal)]
				if s.Active {
					col := Blend(Scale(c1, 0.14), Blend(c1, c2, u), clampFloat01(fill*1.35))
					if s.Kick > 0.45 && u < 0.35 {
						col = Blend(col, openrgb.Color{R: 255, G: 245, B: 255}, s.Kick*0.45)
					}
					buf[i] = col
				} else {
					buf[i] = Scale(Blend(c1, c2, u), 0.16)
				}
			case zi == 8 || zi == 10: // Rear exhaust strips: left=bass/kick, right=snare/hi-hat + top-edge energy
				bVal := s.Bass
				hit := s.Kick
				if zi == 10 {
					bVal = math.Max(s.Snare, s.High)
					hit = math.Max(s.Snare, s.HiHat*0.8)
				}
				cBase := pal[0]
				cPeak := pal[min(2, len(pal)-1)]
				if zi == 10 && len(pal) >= 2 {
					cBase = pal[1]
				}
				if s.Active {
					amp := clampFloat01(0.16 + bVal*0.85 + hit*0.45)
					buf[i] = Blend(Scale(cBase, amp), cPeak, clampFloat01(hit*0.75*(1.0-u*0.4)))
				} else {
					buf[i] = Scale(cBase, 0.18)
				}
			case zi == 4: // GPU bar: bass energy wave + beat pulse
				c0 := pal[0]
				c1 := pal[min(1, len(pal)-1)]
				wave := 0.5 + 0.5*math.Sin(u*5.0-float64(now.UnixNano())/3e8)
				if s.Active {
					bri := clampFloat01(0.22 + s.Level*0.65 + s.Kick*0.35)
					buf[i] = Scale(Blend(c0, c1, wave), bri)
				} else {
					buf[i] = Scale(Blend(c0, c1, wave), 0.18)
				}
			case zi >= 5 && zi <= 7: // Mouse zones: crisp treble/snare/kick pulse
				c := pal[(zi-5)%len(pal)]
				if s.Active {
					amp := clampFloat01(0.20 + s.Level*0.65 + s.Snare*0.45 + s.Beat*0.25)
					buf[i] = Blend(Scale(c, amp), openrgb.Color{R: 255, G: 255, B: 255}, clampFloat01(s.Beat*0.30))
				} else {
					buf[i] = Scale(c, 0.16)
				}
			default: // Case fans: spinning frequency rings synced to band & hihat/beat
				c := pal[zi%len(pal)]
				c2 := pal[(zi+1)%len(pal)]
				bVal := s.Bands[(zi+2)%8]
				phase := 0.5 + 0.5*math.Sin(u*math.Pi*2.0+float64(now.UnixNano())/2.2e8)
				if s.Active {
					bri := clampFloat01(0.18 + bVal*0.72 + s.Beat*0.35)
					buf[i] = Blend(Scale(Blend(c, c2, phase), bri), openrgb.Color{R: 255, G: 255, B: 255}, clampFloat01(s.HiHat*0.35*phase))
				} else {
					buf[i] = Scale(Blend(c, c2, phase), 0.16)
				}
			}
		}
		zoneArrays[zi] = buf
	}
	return zoneArrays
}

func runAlbumArtAmbient(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[10].PaletteHex[0], openrgb.Color{R: 29, G: 185, B: 84}),
		HexToColor(MusicThemes[10].PaletteHex[1], openrgb.Color{R: 0, G: 240, B: 255}),
		HexToColor(MusicThemes[10].PaletteHex[2], openrgb.Color{R: 255, G: 0, B: 127}),
		HexToColor(MusicThemes[10].PaletteHex[3], openrgb.Color{R: 11, G: 25, B: 20}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	t := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			t += 0.025 + s.Level*0.095 + s.Kick*0.05

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				rf := float64(row) / 5.0
				for col := 0; col < 21; col++ {
					cf := float64(col) / 20.0
					band := sampleBandAtCol(s.Bands, col)

					// Sweeping multi-palette album artwork wave warped by real kick & spectral energy
					distCenter := math.Hypot((cf-0.5)*1.8, (rf-0.5)*1.2)
					w1 := 0.5 + 0.5*math.Sin(cf*3.4-t*0.95+rf*1.8)
					w2 := 0.5 + 0.5*math.Cos(distCenter*5.5-t*1.3-s.Kick*2.1)

					c := Blend(pal[0], pal[1], w1)
					c = Blend(c, pal[2], w2*0.62)

					if s.Active {
						ripple := math.Exp(-math.Pow((distCenter*4.0)-math.Mod(t*2.4, 3.8), 2)*4.0) * s.Kick
						bri := clampFloat01(0.28 + band*0.58 + s.Level*0.35 + ripple*0.45)
						c = Blend(Scale(pal[3], 0.35), Scale(c, bri), clampFloat01(0.45+band*0.65+s.Beat*0.35))
						if s.HiHat > 0.45 && row == 0 {
							c = Blend(c, openrgb.Color{R: 255, G: 255, B: 255}, s.HiHat*0.35)
						}
					} else {
						c = Scale(c, 0.24+0.12*w2)
					}
					kBuf[row*21+col] = c
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArrays(zones)
		}
	}
}

func runMusicSpectrum(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[0].PaletteHex[0], openrgb.Color{R: 0, G: 240, B: 255}),
		HexToColor(MusicThemes[0].PaletteHex[1], openrgb.Color{R: 0, G: 255, B: 102}),
		HexToColor(MusicThemes[0].PaletteHex[2], openrgb.Color{R: 255, G: 0, B: 127}),
		HexToColor(MusicThemes[0].PaletteHex[3], openrgb.Color{R: 255, G: 230, B: 0}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	var peaks [21]float64
	var peakHold [21]time.Time
	standbyPhase := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			standbyPhase += 0.04

			kBuf := make([]openrgb.Color, 126)
			for col := 0; col < 21; col++ {
				bandVal := sampleBandAtCol(s.Bands, col)
				// Nonlinear contrast expansion so peaks shoot crisp to the F-keys while dips open headroom
				barH := math.Pow(bandVal, 0.85)*5.8 + s.Kick*0.65*(1.0-float64(col)/26.0)
				if barH > 6.0 {
					barH = 6.0
				}

				// Classic studio peak-hold gravity cap per column
				if barH >= peaks[col] {
					peaks[col] = barH
					peakHold[col] = now
				} else if now.Sub(peakHold[col]) > 220*time.Millisecond {
					peaks[col] = math.Max(0, peaks[col]-0.16)
				}

				colRatio := float64(col) / 20.0
				colTint := Blend(pal[0], pal[2], colRatio)
				topTint := pal[min(3, len(pal)-1)]

				for row := 0; row < 6; row++ {
					fromBot := float64(5 - row)
					idx := row*21 + col

					if !s.Active {
						breathe := 0.08 + 0.06*(0.5+0.5*math.Sin(standbyPhase-colRatio*3.0+float64(row)*0.3))
						kBuf[idx] = Scale(colTint, breathe)
						continue
					}

					cellColor := Scale(colTint, 0.04+s.Level*0.06)
					if barH > fromBot {
						fill := clampFloat01((barH - fromBot) / 0.85)
						vPos := fromBot / 5.0
						barCol := Blend(colTint, topTint, math.Pow(vPos, 1.3))
						// Crest luminescence on the top edge of the bar
						if barH-fromBot < 1.15 {
							barCol = Blend(barCol, openrgb.Color{R: 255, G: 255, B: 255}, 0.25+s.Beat*0.35)
						}
						cellColor = Blend(cellColor, barCol, fill)
					}

					// Peak-hold cap floating crisp in bright gold/white above falling bar
					if peaks[col] > 0.35 {
						capDist := math.Abs(peaks[col] - (fromBot + 0.5))
						if capDist < 0.55 {
							capW := (1.0 - capDist/0.55) * 0.92
							capCol := Blend(topTint, openrgb.Color{R: 255, G: 255, B: 255}, 0.65)
							cellColor = Blend(cellColor, capCol, capW)
						}
					}
					kBuf[idx] = cellColor
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicBassPulse(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[1].PaletteHex[0], openrgb.Color{R: 255, G: 0, B: 85}),
		HexToColor(MusicThemes[1].PaletteHex[1], openrgb.Color{R: 123, G: 31, B: 162}),
		HexToColor(MusicThemes[1].PaletteHex[2], openrgb.Color{R: 0, G: 240, B: 255}),
		HexToColor(MusicThemes[1].PaletteHex[3], openrgb.Color{R: 20, G: 0, B: 40}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	type shockRing struct {
		born   time.Time
		power  float64
		colIdx int
	}
	var rings []shockRing
	var lastKickAt time.Time
	prevKick := 0.0
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			t += 0.03 + s.Level*0.08

			// Spawn crisp radial shockwave ring on rising Kick / Beat transients
			if (s.Kick-prevKick > 0.14 || s.Beat > 0.58) && now.Sub(lastKickAt) > 135*time.Millisecond {
				rings = append(rings, shockRing{
					born:   now,
					power:  clampFloat01(math.Max(s.Kick, s.Beat)),
					colIdx: len(rings) % 3,
				})
				lastKickAt = now
			}
			prevKick = s.Kick

			activeRings := rings[:0]
			for _, rg := range rings {
				if now.Sub(rg.born) < 750*time.Millisecond {
					activeRings = append(activeRings, rg)
				}
			}
			rings = activeRings

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				for col := 0; col < 21; col++ {
					dist := math.Hypot(float64(col-10)*0.78, float64(row-2)*1.35)
					idx := row*21 + col

					if !s.Active {
						glow := math.Exp(-dist*0.26) * (0.12 + 0.08*math.Sin(t*2.0))
						kBuf[idx] = Blend(Scale(pal[3], 0.30), pal[0], glow)
						continue
					}

					// Continuous pulsing sub-bass core
					coreRadius := 1.6 + s.Bass*7.2 + s.Kick*2.5
					coreW := math.Exp(-math.Pow(dist/coreRadius, 1.8))
					c := Blend(Scale(pal[3], 0.28), Blend(pal[1], pal[0], coreW), coreW*(0.45+s.Level*0.75))

					// Overlay expanding acoustic shockwave rings
					for _, rg := range rings {
						age := now.Sub(rg.born).Seconds()
						radius := age * 21.0
						bandDist := math.Abs(dist - radius)
						if bandDist < 2.2 {
							crest := (1.0 - bandDist/2.2) * rg.power * math.Max(0, 1.0-age/0.75)
							ringCol := pal[rg.colIdx%len(pal)]
							if bandDist < 0.7 {
								ringCol = Blend(ringCol, openrgb.Color{R: 255, G: 255, B: 255}, 0.55)
							}
							c = Blend(c, ringCol, clampFloat01(crest*1.1))
						}
					}

					if s.HiHat > 0.5 && (col == 0 || col == 20 || row == 0) {
						c = Blend(c, pal[2], s.HiHat*0.55)
					}
					kBuf[idx] = c
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicNeonEqualizer(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[2].PaletteHex[0], openrgb.Color{R: 57, G: 255, B: 20}),
		HexToColor(MusicThemes[2].PaletteHex[1], openrgb.Color{R: 0, G: 255, B: 255}),
		HexToColor(MusicThemes[2].PaletteHex[2], openrgb.Color{R: 255, G: 0, B: 255}),
		HexToColor(MusicThemes[2].PaletteHex[3], openrgb.Color{R: 14, G: 5, B: 32}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	var colPeaks [21]float64
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			t += 0.04

			kBuf := make([]openrgb.Color, 126)
			for col := 0; col < 21; col++ {
				// Mirror symmetric stereo EQ: bass boom on wings, vocals/snares dead center
				symCol := col * 2
				if col > 10 {
					symCol = (20 - col) * 2
				}
				bandVal := sampleBandAtCol(s.Bands, symCol)
				barH := math.Pow(bandVal, 0.80)*5.9 + s.Snare*0.75*math.Max(0, 1.0-math.Abs(float64(col-10))/5.0)
				if barH > 6.0 {
					barH = 6.0
				}
				if barH >= colPeaks[col] {
					colPeaks[col] = barH
				} else {
					colPeaks[col] = math.Max(0, colPeaks[col]-0.13)
				}

				huePhase := math.Mod(float64(col)*0.07+t*0.25, 1.0)
				barBase := Blend(pal[0], pal[1], huePhase)
				if math.Abs(float64(col-10)) <= 3 {
					barBase = Blend(barBase, pal[2], 0.55)
				}

				for row := 0; row < 6; row++ {
					fromBot := float64(5 - row)
					idx := row*21 + col

					if !s.Active {
						kBuf[idx] = Scale(pal[3], 0.35+0.20*math.Sin(t+float64(col)*0.3))
						continue
					}

					bg := Scale(pal[3], 0.16+s.Level*0.18)
					c := bg
					if barH > fromBot {
						fill := clampFloat01((barH - fromBot) / 0.78)
						topMix := math.Pow(fromBot/5.0, 1.15)
						cBar := Blend(barBase, pal[2], topMix*0.7)
						if s.Beat > 0.45 {
							cBar = Blend(cBar, openrgb.Color{R: 255, G: 255, B: 255}, s.Beat*0.28)
						}
						c = Blend(c, cBar, fill)
					}

					if colPeaks[col] > 0.35 && math.Abs(colPeaks[col]-(fromBot+0.5)) < 0.52 {
						c = Blend(c, openrgb.Color{R: 255, G: 255, B: 255}, 0.85)
					}
					kBuf[idx] = c
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicVUMeter(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[3].PaletteHex[0], openrgb.Color{R: 0, G: 255, B: 85}),
		HexToColor(MusicThemes[3].PaletteHex[1], openrgb.Color{R: 255, G: 230, B: 0}),
		HexToColor(MusicThemes[3].PaletteHex[2], openrgb.Color{R: 255, G: 30, B: 0}),
		HexToColor(MusicThemes[3].PaletteHex[3], openrgb.Color{R: 8, G: 20, B: 12}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	peakHoldL := 0.0
	peakHoldR := 0.0
	peakHoldAt := time.Now()

	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)

			// Upper 3 rows track low+mid punch; lower 3 rows track overall + high crest
			lvlLow := clampFloat01(s.Level*0.75 + s.Bass*0.45 + s.Kick*0.28)
			lvlHigh := clampFloat01(s.Level*0.75 + (s.Mid+s.High)*0.32 + s.Snare*0.26)
			colLow := lvlLow * 21.0
			colHigh := lvlHigh * 21.0

			if colLow >= peakHoldL {
				peakHoldL = colLow
				peakHoldAt = now
			} else if now.Sub(peakHoldAt) > 280*time.Millisecond {
				peakHoldL = math.Max(0, peakHoldL-0.35)
			}
			if colHigh >= peakHoldR {
				peakHoldR = colHigh
			} else if now.Sub(peakHoldAt) > 280*time.Millisecond {
				peakHoldR = math.Max(0, peakHoldR-0.35)
			}

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				barCols := colLow
				holdPos := peakHoldL
				if row >= 3 {
					barCols = colHigh
					holdPos = peakHoldR
				}
				for col := 0; col < 21; col++ {
					idx := row*21 + col
					// Classic console metering zones: 0..11 Nominal, 12..16 Warm -3dB, 17..20 Clip +0dB
					var segCol openrgb.Color
					switch {
					case col < 12:
						segCol = pal[0]
					case col < 17:
						segCol = pal[1]
					default:
						segCol = pal[2]
					}

					if !s.Active {
						kBuf[idx] = Scale(segCol, 0.09)
						continue
					}

					cf := float64(col)
					c := Scale(pal[3], 0.35)
					if barCols > cf {
						fill := clampFloat01((barCols - cf) / 0.85)
						c = Blend(c, segCol, fill)
					}
					if holdPos > 1.0 && math.Abs(holdPos-(cf+0.5)) < 0.7 {
						c = Blend(c, openrgb.Color{R: 255, G: 255, B: 255}, 0.90)
					}
					kBuf[idx] = c
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicConcertRhythm(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[4].PaletteHex[0], openrgb.Color{R: 57, G: 197, B: 187}),
		HexToColor(MusicThemes[4].PaletteHex[1], openrgb.Color{R: 255, G: 105, B: 180}),
		HexToColor(MusicThemes[4].PaletteHex[2], openrgb.Color{R: 255, G: 255, B: 255}),
		HexToColor(MusicThemes[4].PaletteHex[3], openrgb.Color{R: 18, G: 0, B: 40}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	sweep := 0.0
	rng := rand.New(rand.NewSource(time.Now().UnixNano()))
	var sparkles [126]float64

	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			sweep += 0.045 + s.Level*0.14 + s.Beat*0.09

			for i := 0; i < 126; i++ {
				sparkles[i] *= 0.80
			}
			if s.HiHat > 0.35 {
				hits := int(2 + s.HiHat*7)
				for h := 0; h < hits; h++ {
					sparkles[rng.Intn(42)] = 0.65 + 0.35*s.HiHat // Laser sparkles across top rows
				}
			}

			beam1X := 10.0 + 9.2*math.Sin(sweep)
			beam2X := 10.0 + 9.2*math.Cos(sweep*1.17+1.5)

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				rf := float64(row)
				for col := 0; col < 21; col++ {
					cf := float64(col)
					idx := row*21 + col

					if !s.Active {
						dimSpot := math.Exp(-math.Pow(cf-beam1X, 2)*0.12) * 0.22
						kBuf[idx] = Blend(Scale(pal[3], 0.25), pal[0], dimSpot)
						continue
					}

					// Twin sweeping angled stage spotlights
					coneW := 1.4 + rf*0.6
					b1 := math.Exp(-math.Pow(cf-beam1X, 2) / (coneW * coneW))
					b2 := math.Exp(-math.Pow(cf-beam2X, 2) / (coneW * coneW))

					c := Scale(pal[3], 0.22+s.Level*0.20)
					c = Blend(c, pal[0], clampFloat01(b1*(0.45+s.Mid*0.65)))
					c = Blend(c, pal[1], clampFloat01(b2*(0.45+s.Bass*0.65)))

					// Kick bottom floor cannons across row 4 & 5
					if row >= 4 && s.Kick > 0.25 {
						c = Blend(c, pal[1], s.Kick*0.85*(float64(row-3)*0.5))
					}
					// Snare center stage blinder cone
					centerDist := math.Hypot(cf-10.0, (rf-2.5)*2.0)
					if s.Snare > 0.30 && centerDist < 6.5 {
						c = Blend(c, pal[2], s.Snare*(1.0-centerDist/6.5)*0.95)
					}
					if sparkles[idx] > 0.03 {
						c = Blend(c, pal[2], clampFloat01(sparkles[idx]))
					}
					kBuf[idx] = c
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicSynthwaveAudio(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[5].PaletteHex[0], openrgb.Color{R: 255, G: 0, B: 127}),
		HexToColor(MusicThemes[5].PaletteHex[1], openrgb.Color{R: 0, G: 240, B: 255}),
		HexToColor(MusicThemes[5].PaletteHex[2], openrgb.Color{R: 255, G: 230, B: 0}),
		HexToColor(MusicThemes[5].PaletteHex[3], openrgb.Color{R: 36, G: 0, B: 70}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	scrollZ := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			scrollZ += 0.04 + s.Level*0.18 + s.Kick*0.12

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				for col := 0; col < 21; col++ {
					idx := row*21 + col
					cf := float64(col)
					band := sampleBandAtCol(s.Bands, col)

					if row <= 2 {
						// Synthwave horizon sky + reactive audio sun centered at col 10, row 1.5
						sunDist := math.Hypot(cf-10.0, float64(row)-1.4)
						sunR := 2.4 + s.Kick*2.6 + s.Level*1.2
						if sunDist < sunR {
							scan := 1.0
							if row == 2 && math.Mod(scrollZ*2.0, 2.0) > 1.2 {
								scan = 0.65
							}
							sunCol := Blend(pal[2], pal[0], clampFloat01(float64(row)/2.5))
							kBuf[idx] = Scale(sunCol, scan*(0.55+s.Level*0.45+s.Beat*0.25))
						} else {
							sky := Scale(pal[3], 0.25+band*0.65)
							if s.HiHat > 0.45 && (col%4 == 0 && row == 0) {
								sky = Blend(sky, pal[1], s.HiHat*0.7)
							}
							kBuf[idx] = sky
						}
					} else {
						// Perspective neon grid speeding toward viewer with beat acceleration
						perspectiveZ := float64(row-2) * 1.4
						gridPulse := 0.5 + 0.5*math.Sin((perspectiveZ*2.8)-scrollZ*2.2)
						vertLine := math.Abs(math.Mod(math.Abs(cf-10.0)*0.75/(perspectiveZ*0.5+0.4), 1.0) - 0.5)
						lineMask := clampFloat01(1.0 - vertLine*3.0)

						c := Scale(pal[3], 0.18)
						if s.Active {
							gridVal := clampFloat01((gridPulse*0.55 + lineMask*0.45) * (0.35 + band*0.75 + s.Kick*0.45))
							c = Blend(c, pal[1], gridVal)
							if s.Snare > 0.35 && row == 5 {
								c = Blend(c, pal[0], s.Snare*0.75)
							}
						}
						kBuf[idx] = c
					}
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicSubwooferHeat(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[6].PaletteHex[0], openrgb.Color{R: 255, G: 17, B: 0}),
		HexToColor(MusicThemes[6].PaletteHex[1], openrgb.Color{R: 255, G: 109, B: 0}),
		HexToColor(MusicThemes[6].PaletteHex[2], openrgb.Color{R: 255, G: 214, B: 0}),
		HexToColor(MusicThemes[6].PaletteHex[3], openrgb.Color{R: 26, G: 0, B: 0}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	t := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			t += 0.05 + s.Level*0.14 + s.Kick*0.10

			kBuf := make([]openrgb.Color, 126)
			for col := 0; col < 21; col++ {
				cf := float64(col)
				colBass := sampleBandAtCol(s.Bands, min(8, col/2))
				flameH := clampFloat01(s.Kick*0.55+s.Bass*0.45+colBass*0.35)*5.8 + 0.6*math.Sin(cf*0.6-t*2.4)*s.Level

				for row := 0; row < 6; row++ {
					fromBot := float64(5 - row)
					idx := row*21 + col
					if !s.Active {
						glow := 0.06 + 0.08*math.Max(0, 1.0-fromBot*0.25)*(0.5+0.5*math.Sin(t*0.7+cf*0.2))
						kBuf[idx] = Blend(Scale(pal[3], 0.35), pal[0], glow)
						continue
					}

					heat := clampFloat01((flameH - fromBot + 0.8) / 3.2)
					c := Scale(pal[3], 0.25)
					switch {
					case heat > 0.78:
						c = Blend(pal[2], openrgb.Color{R: 255, G: 255, B: 230}, (heat-0.78)/0.22*clampFloat01(0.4+s.Beat*0.6))
					case heat > 0.35:
						c = Blend(pal[1], pal[2], (heat-0.35)/0.43)
					case heat > 0.05:
						c = Blend(pal[0], pal[1], heat/0.35)
					}
					if s.Snare > 0.45 && row == 0 {
						c = Blend(c, pal[2], s.Snare*0.70)
					}
					kBuf[idx] = c
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicFrequencyRain(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[7].PaletteHex[0], openrgb.Color{R: 0, G: 229, B: 255}),
		HexToColor(MusicThemes[7].PaletteHex[1], openrgb.Color{R: 124, G: 77, B: 255}),
		HexToColor(MusicThemes[7].PaletteHex[2], openrgb.Color{R: 255, G: 64, B: 129}),
		HexToColor(MusicThemes[7].PaletteHex[3], openrgb.Color{R: 255, G: 255, B: 255}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	var drops [21][6]float64
	var dropStepAcc [21]float64
	var prevColBand [21]float64
	rng := rand.New(rand.NewSource(time.Now().UnixNano()))

	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)

			for col := 0; col < 21; col++ {
				band := sampleBandAtCol(s.Bands, col)
				flux := band - prevColBand[col]
				prevColBand[col] = band

				// Advance column downward speed proportionally to live energy + beat
				dropStepAcc[col] += 0.24 + band*0.52 + s.Beat*0.25
				if dropStepAcc[col] >= 1.0 {
					dropStepAcc[col] -= 1.0
					for r := 5; r > 0; r-- {
						drops[col][r] = drops[col][r-1] * 0.88
					}
					drops[col][0] *= 0.45
				}

				// Trigger bright top raindrop strictly when that frequency band surges
				if s.Active && (flux > 0.08 || (band > 0.55 && rng.Float64() < band*0.45) || (s.Kick > 0.55 && col < 6)) {
					amp := clampFloat01(0.55 + band*0.65 + s.Beat*0.35)
					if amp > drops[col][0] {
						drops[col][0] = amp
					}
				}
				if !s.Active {
					for r := 0; r < 6; r++ {
						drops[col][r] *= 0.90
					}
				}
			}

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				for col := 0; col < 21; col++ {
					idx := row*21 + col
					colRatio := float64(col) / 20.0
					colPal := Blend(pal[2], pal[0], colRatio)
					if col > 7 && col < 14 {
						colPal = Blend(colPal, pal[1], 0.55)
					}

					val := drops[col][row]
					if val > 0.02 {
						c := Scale(colPal, val)
						if val > 0.80 {
							c = Blend(c, pal[3], (val-0.80)*3.0)
						}
						kBuf[idx] = c
					} else if s.Active {
						kBuf[idx] = Scale(colPal, 0.06+s.Level*0.08)
					} else {
						kBuf[idx] = Scale(colPal, 0.05)
					}
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}

func runMusicAmbientSwell(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[8].PaletteHex[0], openrgb.Color{R: 142, G: 107, B: 255}),
		HexToColor(MusicThemes[8].PaletteHex[1], openrgb.Color{R: 56, G: 189, B: 248}),
		HexToColor(MusicThemes[8].PaletteHex[2], openrgb.Color{R: 244, G: 114, B: 182}),
		HexToColor(MusicThemes[8].PaletteHex[3], openrgb.Color{R: 20, G: 14, B: 38}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	t := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)
			t += 0.022 + s.Level*0.065

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				rf := float64(row) / 5.0
				for col := 0; col < 21; col++ {
					cf := float64(col) / 20.0
					band := sampleBandAtCol(s.Bands, col)

					aurora := 0.5 + 0.5*math.Sin(cf*4.2+t*1.1+math.Cos(rf*3.0-t*0.7)*1.4)
					c := Blend(pal[0], pal[1], aurora)
					c = Blend(c, pal[2], clampFloat01(s.High*0.75*(1.0-rf*0.5)))

					if s.Active {
						swell := clampFloat01(0.24 + band*0.62 + s.Level*0.35 + s.Kick*0.24*(1.0-math.Abs(cf-0.5)*1.4))
						kBuf[row*21+col] = Blend(Scale(pal[3], 0.35), c, swell)
					} else {
						kBuf[row*21+col] = Scale(c, 0.16+0.08*aurora)
					}
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArrays(zones)
		}
	}
}

func runMusicStrobeRave(ctx context.Context, fleet *openrgb.Fleet, directCh <-chan openrgb.Color, args []string) error {
	defPal := []openrgb.Color{
		HexToColor(MusicThemes[9].PaletteHex[0], openrgb.Color{R: 0, G: 255, B: 204}),
		HexToColor(MusicThemes[9].PaletteHex[1], openrgb.Color{R: 255, G: 0, B: 85}),
		HexToColor(MusicThemes[9].PaletteHex[2], openrgb.Color{R: 255, G: 255, B: 0}),
		HexToColor(MusicThemes[9].PaletteHex[3], openrgb.Color{R: 138, G: 43, B: 226}),
	}
	ticker := time.NewTicker(musicFrameInterval)
	defer ticker.Stop()

	colorStep := 0
	var lastKick, lastSnare time.Time
	kickFlash := 0.0
	snareFlash := 0.0
	rng := rand.New(rand.NewSource(time.Now().UnixNano()))

	for {
		select {
		case <-ctx.Done():
			return nil
		case now := <-ticker.C:
			s := sampleMusicFrame()
			pal := getLiveMusicPalette(defPal)

			kickFlash *= 0.72
			snareFlash *= 0.70

			if s.Kick > 0.42 && now.Sub(lastKick) > 130*time.Millisecond {
				kickFlash = clampFloat01(0.55 + s.Kick*0.55)
				colorStep = (colorStep + 1) % len(pal)
				lastKick = now
			}
			if s.Snare > 0.42 && now.Sub(lastSnare) > 140*time.Millisecond {
				snareFlash = clampFloat01(0.60 + s.Snare*0.50)
				lastSnare = now
			}

			primary := pal[colorStep%len(pal)]
			secondary := pal[(colorStep+1)%len(pal)]

			kBuf := make([]openrgb.Color, 126)
			for row := 0; row < 6; row++ {
				for col := 0; col < 21; col++ {
					idx := row*21 + col
					if !s.Active {
						kBuf[idx] = Scale(primary, 0.09)
						continue
					}

					band := sampleBandAtCol(s.Bands, col)
					c := Scale(pal[(colorStep+3)%len(pal)], 0.08+band*0.38)

					// Kick: heavy wing cannons & bottom laser deck
					if kickFlash > 0.05 && (col < 7 || col > 13 || row >= 4) {
						c = Blend(c, primary, kickFlash*0.95)
					}
					// Snare: center white/gold rave blinder
					if snareFlash > 0.05 && col >= 5 && col <= 15 {
						c = Blend(c, openrgb.Color{R: 255, G: 250, B: 230}, snareFlash*0.88)
					}
					// Hi-hat: crisp micro-sparkle laser scatter
					if s.HiHat > 0.40 && rng.Float64() < s.HiHat*0.32 {
						c = Blend(c, secondary, 0.90)
					}
					kBuf[idx] = c
				}
			}

			zones := syncMusicControllerAndPeripherals(fleet, kBuf, pal, s, now)
			fleet.SetZoneLEDArraysReactive(zones)
		}
	}
}
