package effects

import (
	"context"
	"math"
	"math/rand"
	"sync"
	"time"

	"arcobocconotto/pkg/openrgb"
	"arcobocconotto/pkg/weather"
)

var (
	globalWeatherMgr   *weather.Manager
	globalWeatherMgrMu sync.RWMutex
)

const (
	deg2rad = math.Pi / 180.0
	rad2deg = 180.0 / math.Pi
)

// SetGlobalWeatherManager sets the shared weather manager instance
func SetGlobalWeatherManager(m *weather.Manager) {
	globalWeatherMgrMu.Lock()
	defer globalWeatherMgrMu.Unlock()
	globalWeatherMgr = m
}

// GetGlobalWeatherData returns the current weather data with live refreshed celestial ephemeris
func GetGlobalWeatherData() weather.WeatherData {
	globalWeatherMgrMu.RLock()
	defer globalWeatherMgrMu.RUnlock()
	if globalWeatherMgr != nil {
		return globalWeatherMgr.GetData()
	}
	return weather.WeatherData{
		Current: weather.CurrentWeather{
			TemperatureF: 72.0,
			Humidity:     50,
			Pressure:     1013.25,
			WindSpeedMph: 5.0,
			CloudCover:   20,
			IsDay:        true,
			Condition:    "Clear Sky",
			ConditionCat: "clear",
		},
		Celestial:       weather.CalculateCelestialPosition(40.7128, -74.0060, time.Now()),
		Optics:          weather.AtmosphericOptics{TurbidityIndex: 1.0},
		Space:           weather.ComputeSpaceWeatherScale(2.0),
		Stormglass:      weather.ComputeStormglass(72.0, 1013.25, 50, 5.0),
		ICS:             weather.ICSFlagDictionary["UW"],
		PressureHistory: []float64{1013.25},
		Palette:         []string{"00F0FF", "FFE600", "0055FF", "FFFFFF"},
	}
}

// InterpolateThermalSpectrum generates an exact continuous color from temperature (°F)
func InterpolateThermalSpectrum(tempF float64) openrgb.Color {
	type thermalStop struct {
		temp float64
		col  openrgb.Color
	}
	stops := []thermalStop{
		{temp: 0.0, col: openrgb.Color{R: 140, G: 160, B: 255}},  // Sub-zero Polar Violet
		{temp: 20.0, col: openrgb.Color{R: 0, G: 240, B: 255}},   // Arctic Frost Cyan
		{temp: 32.0, col: openrgb.Color{R: 0, G: 200, B: 255}},   // Freezing Threshold Blue
		{temp: 45.0, col: openrgb.Color{R: 0, G: 140, B: 255}},   // Chilly Marine Blue
		{temp: 58.0, col: openrgb.Color{R: 0, G: 230, B: 180}},   // Crisp Mint / Teal
		{temp: 68.0, col: openrgb.Color{R: 40, G: 240, B: 90}},   // Fresh Spring Green
		{temp: 75.0, col: openrgb.Color{R: 140, G: 255, B: 0}},   // Ideal Comfort Chartreuse
		{temp: 82.0, col: openrgb.Color{R: 255, G: 215, B: 0}},   // Warm Golden Sun
		{temp: 90.0, col: openrgb.Color{R: 255, G: 110, B: 0}},   // Hot Solar Orange
		{temp: 100.0, col: openrgb.Color{R: 255, G: 30, B: 40}},  // Scorching Heatwave Red
		{temp: 115.0, col: openrgb.Color{R: 255, G: 0, B: 120}},  // Extreme Heat Magenta
	}

	if tempF <= stops[0].temp {
		return stops[0].col
	}
	if tempF >= stops[len(stops)-1].temp {
		return stops[len(stops)-1].col
	}

	for i := 0; i < len(stops)-1; i++ {
		if tempF >= stops[i].temp && tempF <= stops[i+1].temp {
			t := (tempF - stops[i].temp) / (stops[i+1].temp - stops[i].temp)
			t = t * t * (3.0 - 2.0*t)
			return Blend(stops[i].col, stops[i+1].col, t)
		}
	}

	return stops[len(stops)-1].col
}

// TemperatureToColor is retained for backward compatibility
func TemperatureToColor(tempF float64) openrgb.Color {
	return InterpolateThermalSpectrum(tempF)
}

func init() {
	// 1. weather_live / weather_metrics / weather_ambient (Master Metric & Earth Atmospheric Engine)
	metricHandler := func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runWeatherMetricsEngine(ctx, fleet)
	}

	Register("weather_live", metricHandler)
	Register("weather_metrics", metricHandler)
	Register("weather_ambient", metricHandler)
	Register("weather_continuous", metricHandler)

	// 2. weather_thunderstorm (Supercell Lightning Simulation)
	Register("weather_thunderstorm", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runWeatherThunderstorm(ctx, fleet)
	})

	// 3. weather_blizzard (Arctic Whiteout & Howling Gale)
	Register("weather_blizzard", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runWeatherBlizzard(ctx, fleet)
	})

	// 4. weather_rain (Cascading Downpour & Splashes)
	Register("weather_rain", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runWeatherRain(ctx, fleet)
	})

	// 5. weather_semaphore (Optical Semaphore Maritime Flags & Morse Telegraph)
	Register("weather_semaphore", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runWeatherSemaphore(ctx, fleet)
	})

	// 6. weather_aurora_solar (Space Weather & Geomagnetic Kp-Index)
	Register("weather_aurora_solar", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		return runWeatherAurora(ctx, fleet)
	})
}

// Particle types for weather simulation
type weatherParticle struct {
	x, y      float64
	speed     float64
	col       openrgb.Color
	isSplash  bool
	splashAge float64
}

type shootingStar struct {
	active bool
	x, y   float64
	vx, vy float64
	age    float64
	maxAge float64
	col    openrgb.Color
}

type starTwinkle struct {
	idx       int
	intensity float64
	phase     float64
	speed     float64
	col       openrgb.Color
}

// Spectral rainbow colors (Red, Orange, Yellow, Green, Cyan, Blue, Violet)
var rainbowSpectralColors = []openrgb.Color{
	{R: 255, G: 0, B: 0},
	{R: 255, G: 127, B: 0},
	{R: 255, G: 255, B: 0},
	{R: 0, G: 255, B: 0},
	{R: 0, G: 200, B: 255},
	{R: 0, G: 65, B: 255},
	{R: 148, G: 0, B: 211},
}

// runWeatherMetricsEngine runs a 24/7 continuous dynamic simulation derived purely from physical metrics and celestial position
func runWeatherMetricsEngine(ctx context.Context, fleet *openrgb.Fleet) error {
	ticker := time.NewTicker(25 * time.Millisecond) // 40 FPS
	defer ticker.Stop()

	initData := GetGlobalWeatherData()
	smoothedTempF := initData.Current.TemperatureF
	smoothedHumidity := float64(initData.Current.Humidity)
	smoothedPressure := initData.Current.Pressure
	smoothedWindMph := initData.Current.WindSpeedMph
	smoothedCloudCover := float64(initData.Current.CloudCover)
	smoothedCAPE := initData.Current.CAPE

	// Particle & Effect Buffers
	particles := make([]weatherParticle, 0, 48)
	lastParticleSpawn := time.Now()

	// Keyboard Star Scintillation Buffer (28 stars, slow serene respiration)
	starColors := []openrgb.Color{
		{R: 255, G: 255, B: 255},
		{R: 215, G: 238, B: 255},
		{R: 225, G: 250, B: 255},
		{R: 255, G: 242, B: 210},
	}

	stars := make([]starTwinkle, 28)
	for i := range stars {
		stars[i] = starTwinkle{
			idx:       rand.Intn(126),
			intensity: rand.Float64(),
			phase:     rand.Float64() * math.Pi * 2.0,
			speed:     rand.Float64()*0.45 + 0.20,
			col:       starColors[rand.Intn(len(starColors))],
		}
	}

	// Shooting Star / Meteor
	meteor := shootingStar{active: false}
	lastMeteorCheck := time.Now()

	// Thunderstorm / Overhead Lightning
	lightningActive := false
	lightningDuration := 0
	lightningCol := openrgb.Color{R: 255, G: 255, B: 255}
	thunderRumble := 0.0

	// Distant Horizon Sheet Lightning ("Heat Lightning") inside convective anvil clouds
	distantFlashActive := false
	distantFlashAge := 0.0
	distantFlashDuration := 0.35
	lastDistantFlashCheck := time.Now()

	// Dust devil / thermal vortex position on arid hot days
	dustDevilActive := false
	dustDevilX := 0.0
	dustDevilSpeed := 0.15
	lastDustDevilSpawn := time.Now()

	// Animated Semaphore Signalman Pose Interpolator
	signalmanLeftDeg := 180.0
	signalmanRightDeg := 180.0
	signalmanWord := "FAIR"
	signalmanLetterIdx := 0
	lastPoseChange := time.Now()

	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.025
			wData := GetGlobalWeatherData()
			raw := wData.Current
			cel := wData.Celestial
			opt := wData.Optics
			sw := wData.Space
			sg := wData.Stormglass

			// 1. Asymptotic Smooth Interpolation of Live 5-Minute Online Weather
			lerpRate := 0.03
			smoothedTempF += (raw.TemperatureF - smoothedTempF) * lerpRate
			smoothedHumidity += (float64(raw.Humidity) - smoothedHumidity) * lerpRate
			smoothedPressure += (raw.Pressure - smoothedPressure) * lerpRate
			smoothedWindMph += (raw.WindSpeedMph - smoothedWindMph) * lerpRate
			smoothedCloudCover += (float64(raw.CloudCover) - smoothedCloudCover) * lerpRate
			smoothedCAPE += (raw.CAPE - smoothedCAPE) * lerpRate

			// 2. Derive Continuous Atmospheric Spectra & Condition Dynamics
			thermalCol := InterpolateThermalSpectrum(smoothedTempF)

			// Heatwave Sizzle Factor (0.0 at 78°F, 0.5 at 90°F, 1.0 at 103°F+)
			heatSizzleFactor := math.Max(0.0, math.Min(1.0, (smoothedTempF-78.0)/25.0))

			// Frost / Freezing Factor (0.0 at 36°F, 0.5 at 18°F, 1.0 at 0°F)
			frostFreezeFactor := math.Max(0.0, math.Min(1.0, (36.0-smoothedTempF)/36.0))

			// Humidity Moisture Gradient (shifts towards saturated tropical aqua dewpoint)
			humidRatio := math.Max(0.0, math.Min(1.0, smoothedHumidity/100.0))
			var dewpointCol openrgb.Color
			if humidRatio > 0.5 {
				dewpointCol = Blend(thermalCol, openrgb.Color{R: 0, G: 245, B: 195}, (humidRatio-0.5)*1.8)
			} else {
				dewpointCol = Blend(thermalCol, openrgb.Color{R: 255, G: 200, B: 80}, (0.5-humidRatio)*1.2)
			}

			// Majestic Barometric Pressure Density Breathing (~9 to 14 second respiration)
			pressDelta := (smoothedPressure - 1013.25) / 30.0
			pressDelta = math.Max(-1.0, math.Min(1.0, pressDelta))
			pressBreathPeriod := 10.0 + pressDelta*2.5
			pressBreath := (math.Sin(t*2.0*math.Pi/pressBreathPeriod) + 1.0) / 2.0
			ambientLuminance := 0.68 + 0.22*pressBreath + 0.08*pressDelta

			// Sky / Diurnal Chromatic Basis with Rayleigh & Mie Turbidity Scattering
			cloudRatio := math.Max(0.0, math.Min(1.0, smoothedCloudCover/100.0))
			var skyBaseCol openrgb.Color

			if cel.IsSunUp {
				if cel.SunAltitudeDeg <= 6.0 {
					// Golden hour enhanced by aerosol reddening
					goldenSky := openrgb.Color{R: 255, G: 120, B: 50}
					if opt.SkyReddeningFactor > 0.1 {
						goldenSky = Blend(goldenSky, openrgb.Color{R: 255, G: 40, B: 20}, opt.SkyReddeningFactor*0.6)
					}
					overcastGolden := openrgb.Color{R: 180, G: 120, B: 110}
					skyBaseCol = Blend(goldenSky, overcastGolden, cloudRatio)
				} else {
					clearDay := openrgb.Color{R: 0, G: 170, B: 255}
					if opt.TurbidityIndex > 1.5 {
						// Turbid / hazy sky shift
						clearDay = Blend(clearDay, openrgb.Color{R: 210, G: 225, B: 240}, (opt.TurbidityIndex-1.0)/4.0*0.4)
					}
					overcastDay := openrgb.Color{R: 160, G: 180, B: 205}
					skyBaseCol = Blend(clearDay, overcastDay, cloudRatio)
				}
			} else {
				if cel.SunAltitudeDeg > -12.0 {
					twilightSky := openrgb.Color{R: 40, G: 25, B: 85}
					if opt.SkyReddeningFactor > 0.1 {
						twilightSky = Blend(twilightSky, openrgb.Color{R: 85, G: 20, B: 65}, opt.SkyReddeningFactor*0.5)
					}
					skyBaseCol = Blend(twilightSky, openrgb.Color{R: 25, G: 30, B: 55}, cloudRatio)
				} else {
					clearNight := openrgb.Color{R: 10, G: 12, B: 45}
					overcastNight := openrgb.Color{R: 30, G: 35, B: 55}
					skyBaseCol = Blend(clearNight, overcastNight, cloudRatio)
				}
			}

			// Serene Wind Velocity & Wave Frequency
			windSpeedRatio := math.Max(0.0, math.Min(1.0, smoothedWindMph/35.0))
			windWaveFreq := 0.18 + windSpeedRatio*0.32
			windTurbulence := math.Sin(t*windWaveFreq*1.5)*0.10 + math.Cos(t*windWaveFreq*0.9)*0.08

			hasAlerts := len(wData.Alerts) > 0

			// 3. Convective Instability & Distant Horizon Storm Triggering
			hasDistantStorm := raw.DistantStormActive || smoothedCAPE > 300.0
			if hasDistantStorm && !distantFlashActive {
				flashInterval := time.Duration(math.Max(4.0, 14.0-smoothedCAPE/150.0)) * time.Second
				if time.Since(lastDistantFlashCheck) > flashInterval && rand.Float64() < 0.12 {
					distantFlashActive = true
					distantFlashAge = 0.0
					distantFlashDuration = rand.Float64()*0.25 + 0.25
					lastDistantFlashCheck = time.Now()
				}
			}

			var distantFlashIntensity float64
			if distantFlashActive {
				distantFlashAge += 0.025
				if distantFlashAge >= distantFlashDuration {
					distantFlashActive = false
				} else {
					normAge := distantFlashAge / distantFlashDuration
					distantFlashIntensity = math.Sin(normAge * math.Pi)
				}
			}

			// Dust devil simulation on hot arid days (T > 88°F, RH < 28%)
			if heatSizzleFactor > 0.40 && humidRatio < 0.28 && !dustDevilActive {
				if time.Since(lastDustDevilSpawn) > 18*time.Second && rand.Float64() < 0.06 {
					dustDevilActive = true
					dustDevilX = 0.0
					dustDevilSpeed = rand.Float64()*0.12 + 0.08
					lastDustDevilSpawn = time.Now()
				}
			}
			if dustDevilActive {
				dustDevilX += dustDevilSpeed
				if dustDevilX > 22.0 {
					dustDevilActive = false
				}
			}

			// 4. Update Animated Semaphore Signalman Pose
			if raw.ConditionCat == "storm" {
				signalmanWord = "STORM"
			} else if raw.WindSpeedMph >= 34.0 {
				signalmanWord = "GALE"
			} else if raw.ConditionCat == "rain" {
				signalmanWord = "RAIN"
			} else {
				signalmanWord = "FAIR"
			}

			if time.Since(lastPoseChange) > 2200*time.Millisecond {
				signalmanLetterIdx = (signalmanLetterIdx + 1) % len(signalmanWord)
				lastPoseChange = time.Now()
			}
			targetPose := weather.GetSemaphorePose(rune(signalmanWord[signalmanLetterIdx]))
			// Smooth angle interpolation
			signalmanLeftDeg += (targetPose.LeftAngle - signalmanLeftDeg) * 0.15
			signalmanRightDeg += (targetPose.RightAngle - signalmanRightDeg) * 0.15

			arrays := make(map[int][]openrgb.Color)

			// --- Zone Group 1: RAM Sticks 0..3 (Admiral FitzRoy Stormglass Crystallography & Convection) ---
			sgCol := HexToColor(sg.ColorHex, openrgb.Color{R: 0, G: 240, B: 255})
			for i, zi := range RAMZones {
				buf := make([]openrgb.Color, 5)
				stickPhase := float64(i)*0.35 + t*windWaveFreq*0.4

				for led := 0; led < 5; led++ {
					convection := math.Sin(t*0.35 - float64(led)*0.5 + stickPhase)
					wave := (convection + 1.0) / 2.0

					ledRatio := float64(led) / 4.0
					col := Blend(thermalCol, dewpointCol, ledRatio*0.7)

					// Blend historic stormglass crystallography morphology into RAM columns
					if sg.Crystallinity > 0.15 {
						switch sg.Morphology {
						case "Needle Ferning":
							// Crystalline frost needles growing down from top (led 4, 3)
							if led >= 2 {
								fernWave := math.Sin(t*1.2+float64(i)*0.8+float64(led)*1.2)*0.2 + 0.8
								col = Blend(col, sgCol, sg.Crystallinity*fernWave)
							}
						case "Rising Crystals":
							// Flakes rising up
							flakePhase := math.Sin(t*1.5-float64(led)*1.0+float64(i)*0.5)*0.5 + 0.5
							col = Blend(col, sgCol, sg.Crystallinity*flakePhase)
						case "Floating Spots":
							// Spot clusters floating in middle LEDs
							if led >= 1 && led <= 3 {
								col = Blend(col, sgCol, sg.Crystallinity*0.6)
							}
						case "Bottom Sediment":
							// Sediment settling at bottom LED 0
							if led <= 1 {
								col = Blend(col, sgCol, sg.Crystallinity*0.7)
							}
						}
					}

					// Distant storm reflection on RAM stick 3 (East flank, facing Front Fans on right)
					if hasDistantStorm && i == 3 && led >= 2 && distantFlashActive {
						anvilFlash := Blend(openrgb.Color{R: 120, G: 90, B: 180}, openrgb.Color{R: 240, G: 230, B: 255}, distantFlashIntensity)
						col = Blend(col, anvilFlash, distantFlashIntensity*0.7)
					}

					// Western Solar Zenith warmth on RAM stick 0 (West flank, facing Rear Fan on left)
					if cel.IsSunUp && i == 0 && led >= 3 {
						col = Blend(col, openrgb.Color{R: 255, G: 220, B: 130}, 0.35)
					}

					shimmer := math.Sin(t*0.60+float64(i*5+led)*0.4) * (humidRatio * 0.12)

					brightness := (ambientLuminance + shimmer + wave*0.18) * 0.85
					buf[led] = Scale(col, math.Max(0.1, math.Min(1.0, brightness)))
				}
				arrays[zi] = buf
			}

			// --- Zone Group 2: GPU Zone 4 (Celestial Sun / Moon Zenith & Optical Telegraph Heliograph) ---
			gpuBreathe := (math.Sin(t*0.30+windTurbulence*0.3) + 1.0)*0.15 + 0.70
			var gpuCol openrgb.Color

			if cel.IsSunUp {
				alt := cel.SunAltitudeDeg
				switch {
				case alt <= 6.0:
					sunGlow := (math.Sin(t*0.4) + 1.0) / 2.0
					gpuCol = Blend(openrgb.Color{R: 255, G: 69, B: 0}, openrgb.Color{R: 255, G: 165, B: 0}, sunGlow)
				case alt <= 25.0:
					gpuCol = openrgb.Color{R: 255, G: 215, B: 0}
				default:
					if heatSizzleFactor > 0.2 {
						coronalBurst := (math.Sin(t*0.8) + 1.0) / 2.0
						flareCol := Blend(openrgb.Color{R: 255, G: 215, B: 0}, openrgb.Color{R: 255, G: 60, B: 20}, coronalBurst*heatSizzleFactor*0.6)
						gpuCol = Blend(flareCol, openrgb.Color{R: 255, G: 255, B: 255}, 0.25)
					} else {
						gpuCol = Blend(openrgb.Color{R: 255, G: 245, B: 180}, openrgb.Color{R: 255, G: 255, B: 255}, 0.4)
					}
				}
			} else if cel.IsMoonUp {
				illumRatio := cel.MoonIllumination / 100.0
				moonBase := openrgb.Color{R: 180, G: 210, B: 255}
				gpuCol = Scale(moonBase, 0.3+0.7*illumRatio)
			} else {
				gpuCol = openrgb.Color{R: 20, G: 25, B: 75}
			}
			arrays[GPUZone] = []openrgb.Color{Scale(gpuCol, gpuBreathe*ambientLuminance)}

			// --- Zone Group 3: ARGB Fans 8..15 & Mobo 9 (Multi-Directional Dome & NOAA Aurora) ---
			if raw.ConditionCat == "storm" && !lightningActive {
				if rand.Float64() < 0.015 {
					lightningActive = true
					lightningDuration = rand.Intn(4) + 2
					lightningCol = openrgb.Color{R: 255, G: 255, B: 255}
					thunderRumble = 1.0
				}
			}

			if thunderRumble > 0 {
				thunderRumble -= 0.015
			}

			var celAzDeg float64
			if cel.IsSunUp {
				celAzDeg = cel.SunAzimuthDeg
			} else {
				celAzDeg = cel.MoonAzimuthDeg
			}
			celAzRad := celAzDeg * deg2rad

			for fanIdx, zi := range ARGBZones {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)

				for j := 0; j < n; j++ {
					if lightningActive {
						buf[j] = lightningCol
					} else if hasAlerts {
						alertPulse := (math.Sin(t*4.0) + 1.0) / 2.0
						alertCol := HexToColor(wData.Alerts[0].ColorHex, openrgb.Color{R: 255, G: 0, B: 50})
						buf[j] = Blend(Scale(alertCol, 0.2), alertCol, alertPulse)
					} else {
						angularPos := float64(j) / float64(n) * 2.0 * math.Pi
						vortexPhase := angularPos + t*windWaveFreq + float64(fanIdx)*0.4
						vortexWave := (math.Sin(vortexPhase) + math.Cos(vortexPhase*0.5) + 2.0) / 4.0

						celBeam := math.Max(0.0, math.Cos(angularPos-celAzRad)) * 0.30
						cloudMist := (math.Sin(t*0.15+angularPos*1.5) + 1.0) / 2.0
						curColor := Blend(skyBaseCol, thermalCol, vortexWave*0.4)

						// NOAA Space Weather Aurora Emission Curtains on Top Fans (fanIdx 2, 3, 4)
						if sw.AuroraActive && (fanIdx >= 2 && fanIdx <= 4) {
							auroraWave := (math.Sin(t*0.4+angularPos*2.0) + 1.0) / 2.0
							auroraOxygen := openrgb.Color{R: 0, G: 255, B: 128}
							auroraNitro := openrgb.Color{R: 240, G: 0, B: 130}
							auroraCol := Blend(auroraOxygen, auroraNitro, sw.AuroraCrimsonNitro*auroraWave)
							curColor = Blend(curColor, auroraCol, sw.AuroraGreenOxygen*0.65)
						}

						// Front Fans (fanIdx 0 & 1, Right side of chassis): East mountain convective anvil & distant sheet lightning
						if (fanIdx == 0 || fanIdx == 1) && hasDistantStorm {
							anvilShadow := openrgb.Color{R: 35, G: 22, B: 55}
							curColor = Blend(curColor, anvilShadow, 0.55)
							if distantFlashActive {
								flashIllum := Blend(openrgb.Color{R: 130, G: 95, B: 190}, openrgb.Color{R: 240, G: 230, B: 255}, distantFlashIntensity)
								curColor = Blend(curColor, flashIllum, distantFlashIntensity*0.75)
							}
						}

						// Rear Exhaust Fan (fanIdx >= 5, Left side of chassis): Western horizon & afternoon solar ray
						if fanIdx >= 5 && cel.IsSunUp && cel.SunAzimuthDeg >= 180.0 {
							curColor = Blend(curColor, openrgb.Color{R: 255, G: 180, B: 60}, 0.35)
						}

						if cel.IsSunUp && celBeam > 0.05 {
							curColor = Blend(curColor, openrgb.Color{R: 255, G: 220, B: 120}, celBeam*(1.0-cloudRatio*0.7))
						} else if cel.IsMoonUp && celBeam > 0.05 {
							curColor = Blend(curColor, openrgb.Color{R: 190, G: 220, B: 255}, celBeam*(cel.MoonIllumination/100.0))
						}

						if cloudRatio > 0.1 {
							curColor = Blend(curColor, openrgb.Color{R: 190, G: 205, B: 220}, cloudMist*cloudRatio*0.4)
						}

						b := (ambientLuminance + vortexWave*0.22 + celBeam*0.15) * 0.85
						buf[j] = Scale(curColor, math.Max(0.1, math.Min(1.0, b)))
					}
				}
				arrays[zi] = buf
			}

			if lightningActive {
				lightningDuration--
				if lightningDuration <= 0 {
					lightningActive = false
				}
			}

			moboBreathe := (math.Sin(t*0.35) + 1.0)*0.12 + 0.76
			arrays[MoboOnboardZone] = []openrgb.Color{
				Scale(Blend(thermalCol, dewpointCol, 0.4), moboBreathe*ambientLuminance),
				Scale(Blend(skyBaseCol, thermalCol, 0.5), moboBreathe*ambientLuminance),
			}

			// --- Zone Group 4: Razer Basilisk V3 Mouse 5..7 (Aldis Heliograph Morse Telegraph) ---
			arrays[5] = []openrgb.Color{thermalCol}

			// Zone 6 (Scroll Wheel): Smooth Heliograph Beacon Pulse
			heliographPulse := (math.Sin(t*1.8) + 1.0) / 2.0
			if hasAlerts {
				arrays[6] = []openrgb.Color{Scale(openrgb.Color{R: 255, G: 0, B: 50}, 0.35+0.65*heliographPulse)}
			} else {
				arrays[6] = []openrgb.Color{Scale(dewpointCol, 0.45+0.55*heliographPulse)}
			}

			mStrip := make([]openrgb.Color, 9)
			for j := 0; j < 9; j++ {
				windPhase := t*windWaveFreq*0.8 + float64(j)*0.35
				wave := (math.Sin(windPhase) + 1.0) / 2.0
				col := Blend(dewpointCol, thermalCol, wave)
				mStrip[j] = Scale(col, (0.40+0.60*wave)*ambientLuminance)
			}
			arrays[7] = mStrip

			// --- Zone Group 5: Redragon Keyboard 16 (21x6 Atmospheric Sky Matrix & Instrumentation HUD) ---
			kBuf := make([]openrgb.Color, 126)

			// Check Shooting Star / Meteor spawn on clear night
			if !cel.IsSunUp && cloudRatio < 0.6 && !meteor.active {
				if time.Since(lastMeteorCheck) > 12*time.Second && rand.Float64() < 0.05 {
					meteor = shootingStar{
						active: true,
						x:      float64(rand.Intn(5)),
						y:      0.0,
						vx:     rand.Float64()*0.45 + 0.35,
						vy:     rand.Float64()*0.15 + 0.10,
						age:    0.0,
						maxAge: rand.Float64()*0.4 + 0.9,
						col:    openrgb.Color{R: 255, G: 255, B: uint8(rand.Intn(80) + 175)},
					}
					lastMeteorCheck = time.Now()
				}
			}

			switch raw.ConditionCat {
			case "storm", "rain", "heavy_rain", "drizzle":
				spawnInterval := time.Duration(math.Max(35.0, 120.0-raw.PrecipitationMm*15.0)) * time.Millisecond
				if time.Since(lastParticleSpawn) > spawnInterval && len(particles) < 32 {
					particles = append(particles, weatherParticle{
						x:        float64(rand.Intn(21)),
						y:        0.0,
						speed:    rand.Float64()*0.25 + 0.15 + raw.PrecipitationMm*0.03,
						col:      Blend(openrgb.Color{R: 180, G: 225, B: 255}, thermalCol, 0.25),
						isSplash: false,
					})
					lastParticleSpawn = time.Now()
				}

				skyBg := Scale(skyBaseCol, 0.45)
				if lightningActive {
					skyBg = lightningCol
				}
				for i := range kBuf {
					kBuf[i] = skyBg
				}

				newParticles := make([]weatherParticle, 0, len(particles))
				for _, p := range particles {
					if p.isSplash {
						p.splashAge += 0.04
						if p.splashAge < 0.45 {
							cx := int(p.x)
							r := 5
							if cx >= 0 && cx < 21 {
								kBuf[r*21+cx] = Blend(kBuf[r*21+cx], openrgb.Color{R: 220, G: 245, B: 255}, 1.0-p.splashAge/0.45)
							}
							if cx > 0 {
								kBuf[r*21+(cx-1)] = Blend(kBuf[r*21+(cx-1)], openrgb.Color{R: 140, G: 210, B: 255}, 0.5*(1.0-p.splashAge/0.45))
							}
							if cx < 20 {
								kBuf[r*21+(cx+1)] = Blend(kBuf[r*21+(cx+1)], openrgb.Color{R: 140, G: 210, B: 255}, 0.5*(1.0-p.splashAge/0.45))
							}
							newParticles = append(newParticles, p)
						}
					} else {
						p.y += p.speed
						if p.y >= 5.0 {
							p.isSplash = true
							p.splashAge = 0.0
							newParticles = append(newParticles, p)
						} else {
							row := int(p.y)
							col := int(p.x) % 21
							kBuf[row*21+col] = p.col
							newParticles = append(newParticles, p)
						}
					}
				}
				particles = newParticles

			default:
				// Base Multi-Stratum Atmospheric Sky Matrix
				for col := 0; col < 21; col++ {
					tCol := float64(col) / 20.0
					windSweep := (math.Sin(t*windWaveFreq*0.5 + tCol*2.0) + 1.0) / 2.0

					for row := 0; row < 6; row++ {
						tRow := float64(row) / 5.0
						convection := (math.Sin(t*0.25 - tRow*1.5 + tCol*1.0) + 1.0) / 2.0

						cellCol := Blend(skyBaseCol, thermalCol, convection*0.4+windSweep*0.25)
						cellCol = Blend(cellCol, dewpointCol, (1.0-tRow)*humidRatio*0.35)

						// 1. Distant Mountain Convective Storm Anvil (Cols 0..5)
						if hasDistantStorm && col <= 5 {
							distToAnvil := float64(col) / 5.0
							anvilHeight := 1.0 - (float64(row)-1.0)/4.0
							anvilDensity := math.Max(0.0, (1.0-distToAnvil)*0.85*anvilHeight)

							anvilBaseCol := openrgb.Color{R: 22, G: 14, B: 38}
							anvilMidCol := openrgb.Color{R: 44, G: 30, B: 66}
							anvilTopCol := openrgb.Color{R: 90, G: 80, B: 120}

							var stormCol openrgb.Color
							if row <= 2 {
								stormCol = Blend(anvilMidCol, anvilTopCol, 0.6)
							} else {
								stormCol = Blend(anvilBaseCol, anvilMidCol, 0.4)
							}

							if distantFlashActive {
								flashIllum := Blend(openrgb.Color{R: 140, G: 110, B: 210}, openrgb.Color{R: 255, G: 250, B: 255}, distantFlashIntensity)
								stormCol = Blend(stormCol, flashIllum, distantFlashIntensity*0.80)
							}

							cellCol = Blend(cellCol, stormCol, anvilDensity)
						}

						// 2. High-Altitude Cirrus Cloud Layer (Rows 0..1)
						if raw.CloudCoverHigh > 5 && row <= 1 {
							cirrusRatio := float64(raw.CloudCoverHigh) / 100.0
							cirrusWave := (math.Sin(t*0.08 + tCol*3.0) + 1.0) / 2.0
							cellCol = Blend(cellCol, openrgb.Color{R: 220, G: 235, B: 255}, cirrusWave*cirrusRatio*0.40)
						}

						// 3. 42° Primary Rainbow Arc (Opposite to Sun)
						if opt.HasRainbow42Deg {
							// Rainbow center is at opposite azimuth
							bowCenterCol := 5.0 // Approximate opposite to afternoon sun
							bowDist := math.Sqrt(math.Pow(float64(col)-bowCenterCol, 2) + math.Pow((float64(row)-1.5)*1.8, 2))
							// Arc radius ~ 5.5 units
							if bowDist >= 4.2 && bowDist <= 6.8 {
								bandNorm := (bowDist - 4.2) / 2.6
								bandIdx := int(bandNorm * float64(len(rainbowSpectralColors)-1))
								if bandIdx >= 0 && bandIdx < len(rainbowSpectralColors) {
									rainbowCol := rainbowSpectralColors[bandIdx]
									arcIntensity := math.Sin(bandNorm*math.Pi) * opt.RainbowIntensity * 0.70
									cellCol = Blend(cellCol, rainbowCol, arcIntensity)
								}
							}
						}

						// 4. 22° Solar Halo & Sun Dogs (Parhelia)
						if opt.HasSolarHalo22Deg && cel.IsSunUp {
							dx := float64(col) - cel.SunX
							dy := (float64(row) - cel.SunY) * 1.8
							haloDist := math.Sqrt(dx*dx + dy*dy)
							// 22° Halo ring at radius ~3.8
							if math.Abs(haloDist-3.8) < 0.6 {
								haloIntensity := (1.0 - math.Abs(haloDist-3.8)/0.6) * 0.45
								cellCol = Blend(cellCol, openrgb.Color{R: 255, G: 240, B: 210}, haloIntensity)
							}
							// Sun Dogs parhelia glints (Left and Right at halo radius)
							if opt.HasSunDogsParhelia && math.Abs(dy) < 0.8 && (math.Abs(dx-3.8) < 0.7 || math.Abs(dx+3.8) < 0.7) {
								dogGlint := (math.Sin(t*1.5) + 1.0)*0.15 + 0.70
								cellCol = Blend(cellCol, openrgb.Color{R: 255, G: 215, B: 150}, dogGlint*0.65)
							}
						}

						// 5. Hot Day Thermal Mirage (Row 5 & 4)
						if heatSizzleFactor > 0.15 && row >= 4 {
							mirageDistort := math.Sin(t*5.0 + float64(col)*0.8 + float64(row)*1.2) * heatSizzleFactor * 0.22
							if mirageDistort > 0 {
								cellCol = Blend(cellCol, openrgb.Color{R: 255, G: 80, B: 20}, mirageDistort)
							}
						}

						// 6. Dust Devil Vortex on spacebar row
						if dustDevilActive && row == 5 {
							distToDustDevil := math.Abs(float64(col) - dustDevilX)
							if distToDustDevil < 1.8 {
								whirlIntensity := (1.0 - distToDustDevil/1.8) * 0.65
								cellCol = Blend(cellCol, openrgb.Color{R: 245, G: 190, B: 110}, whirlIntensity)
							}
						}

						// 7. Cold Day Frost Shimmer
						if frostFreezeFactor > 0.20 {
							frostWave := (math.Sin(t*1.1+float64(col)*0.5+float64(row)*0.8) + 1.0) / 2.0
							if frostWave > 0.75 {
								cellCol = Blend(cellCol, openrgb.Color{R: 235, G: 250, B: 255}, (frostWave-0.75)/0.25*frostFreezeFactor*0.5)
							}
						}

						b := (ambientLuminance + windSweep*0.12 + convection*0.12) * 0.85
						kBuf[row*21+col] = Scale(cellCol, math.Max(0.08, math.Min(1.0, b)))
					}
				}

				// Starlight Twinkling on Clear Nights
				if !cel.IsSunUp && cloudRatio < 0.65 {
					for sIdx := range stars {
						stars[sIdx].phase += 0.008 * stars[sIdx].speed
						sinVal := (math.Sin(stars[sIdx].phase) + 1.0) / 2.0
						twinkleCurve := math.Pow(sinVal, 2.5)

						if twinkleCurve > 0.25 {
							bright := (twinkleCurve - 0.25) / 0.75
							starCol := Blend(kBuf[stars[sIdx].idx], stars[sIdx].col, bright*0.75)
							kBuf[stars[sIdx].idx] = starCol
						}
					}
				}
			}

			// Render Celestial Sun / Moon Orb
			renderCelestialOrbOnKeyboard(kBuf, cel, cloudRatio, t)

			arrays[KeyboardZone] = kBuf
			if lightningActive {
				fleet.SetZoneLEDArraysInstant(arrays)
			} else {
				fleet.SetZoneLEDArrays(arrays)
			}
		}
	}
}

// renderPressureHistoryBarGraph displays the rolling 12-hour barometric trend along F1..F12 (Row 0, Cols 0..11)
func renderPressureHistoryBarGraph(kBuf []openrgb.Color, history []float64) {
	if len(history) == 0 {
		return
	}
	baseP := 1013.25
	for i := 0; i < 12 && i < len(history); i++ {
		p := history[i]
		delta := p - baseP // -15.0 to +15.0 hPa
		var pCol openrgb.Color
		if delta > 3.0 {
			pCol = openrgb.Color{R: 0, G: 240, B: 255} // High pressure / fair weather cyan
		} else if delta < -3.0 {
			pCol = openrgb.Color{R: 255, G: 60, B: 80} // Low pressure / storm front crimson
		} else {
			pCol = openrgb.Color{R: 120, G: 220, B: 180} // Standard barometric mint
		}
		// Soft indicator on top row
		kBuf[0*21+i] = Blend(kBuf[0*21+i], pCol, 0.45)
	}
}

// renderWindCompassRose renders an illuminated wind vector on the arrow cluster
func renderWindCompassRose(kBuf []openrgb.Color, windDirDeg, windMph float64) {
	windCol := openrgb.Color{R: 0, G: 240, B: 255}
	if windMph >= 25.0 {
		windCol = openrgb.Color{R: 255, G: 80, B: 0}
	}
	// Approximate arrow positions: Up: Row 4, Col 16; Left: Row 5, Col 15; Down: Row 5, Col 16; Right: Row 5, Col 17
	normDir := math.Mod(windDirDeg+360.0, 360.0)
	switch {
	case normDir >= 315.0 || normDir < 45.0: // North wind (points Down)
		kBuf[5*21+16] = Blend(kBuf[5*21+16], windCol, 0.65)
	case normDir >= 45.0 && normDir < 135.0: // East wind (points Left)
		kBuf[5*21+15] = Blend(kBuf[5*21+15], windCol, 0.65)
	case normDir >= 135.0 && normDir < 225.0: // South wind (points Up)
		kBuf[4*21+16] = Blend(kBuf[4*21+16], windCol, 0.65)
	case normDir >= 225.0 && normDir < 315.0: // West wind (points Right)
		kBuf[5*21+17] = Blend(kBuf[5*21+17], windCol, 0.65)
	}
}

// renderAnimatedSemaphoreSignalman draws a smoothly animated humanoid silhouette waving illuminated flag arms
func renderAnimatedSemaphoreSignalman(kBuf []openrgb.Color, leftDeg, rightDeg, t float64) {
	breathe := (math.Sin(t*0.8)+1.0)*0.15 + 0.85
	torsoCol := openrgb.Color{R: 255, G: 214, B: 0}   // Golden Signalman Torso
	flagLeftCol := openrgb.Color{R: 255, G: 0, B: 50}  // Red Flag
	flagRightCol := openrgb.Color{R: 0, G: 150, B: 255} // Blue Flag

	// Torso pivot (Col 10, Row 3)
	kBuf[3*21+10] = Scale(torsoCol, breathe)
	kBuf[2*21+10] = Scale(openrgb.Color{R: 255, G: 255, B: 255}, breathe*0.8) // Head

	// Left arm & flag vector
	leftRad := leftDeg * deg2rad
	lx := int(10.0 + math.Cos(leftRad)*2.5)
	ly := int(3.0 + math.Sin(leftRad)*1.5)
	if lx >= 0 && lx < 21 && ly >= 0 && ly < 6 {
		kBuf[ly*21+lx] = Scale(flagLeftCol, breathe)
	}

	// Right arm & flag vector
	rightRad := rightDeg * deg2rad
	rx := int(10.0 + math.Cos(rightRad)*2.5)
	ry := int(3.0 + math.Sin(rightRad)*1.5)
	if rx >= 0 && rx < 21 && ry >= 0 && ry < 6 {
		kBuf[ry*21+rx] = Scale(flagRightCol, breathe)
	}
}

// renderCelestialOrbOnKeyboard projects the live Sun or Moon coordinates onto the 21x6 Keyboard Grid (Serene 8-12s pulsation)
func renderCelestialOrbOnKeyboard(kBuf []openrgb.Color, cel weather.CelestialPosition, cloudRatio float64, t float64) {
	diffuseFactor := math.Max(0.15, 1.0-cloudRatio*0.85)

	if cel.IsSunUp {
		sunX := cel.SunX
		sunY := cel.SunY
		alt := cel.SunAltitudeDeg

		var sunCoreCol, sunCoronaCol openrgb.Color
		switch {
		case alt <= 6.0: // Golden Hour / Sunrise / Sunset
			sunCoreCol = openrgb.Color{R: 255, G: 80, B: 0}
			sunCoronaCol = openrgb.Color{R: 255, G: 160, B: 30}
		case alt <= 25.0: // Morning / Late Afternoon
			sunCoreCol = openrgb.Color{R: 255, G: 215, B: 0}
			sunCoronaCol = openrgb.Color{R: 255, G: 240, B: 100}
		default: // High Sun / Solar Noon
			sunCoreCol = openrgb.Color{R: 255, G: 255, B: 240}
			sunCoronaCol = openrgb.Color{R: 255, G: 235, B: 150}
		}

		pulse := (math.Sin(t*0.40)+1.0)*0.10 + 0.90

		for r := 0; r < 6; r++ {
			for c := 0; c < 21; c++ {
				dx := float64(c) - sunX
				dy := (float64(r) - sunY) * 1.8
				dist := math.Sqrt(dx*dx + dy*dy)

				if dist < 1.3 {
					coreBright := (1.0 - dist/1.3) * pulse * diffuseFactor
					kBuf[r*21+c] = Blend(kBuf[r*21+c], sunCoreCol, math.Min(1.0, coreBright*1.15))
				} else if dist < 4.8 {
					rayAngle := math.Atan2(dy, dx)
					rayShimmer := math.Sin(rayAngle*4.0+t*0.50)*0.18 + 0.82
					coronaBright := (1.0 - dist/4.8) * rayShimmer * 0.55 * pulse * diffuseFactor
					kBuf[r*21+c] = Blend(kBuf[r*21+c], sunCoronaCol, math.Min(1.0, coronaBright))
				}
			}
		}

		// Twilight / Horizon Alpenglow when Sun is near horizon
		if alt >= -4.0 && alt <= 8.0 {
			alpenIntensity := (1.0 - math.Abs(alt-2.0)/6.0) * pulse * diffuseFactor
			alpenCol := openrgb.Color{R: 255, G: 60, B: 50}
			for c := 0; c < 21; c++ {
				kBuf[5*21+c] = Blend(kBuf[5*21+c], alpenCol, alpenIntensity*0.65)
				kBuf[4*21+c] = Blend(kBuf[4*21+c], openrgb.Color{R: 255, G: 140, B: 0}, alpenIntensity*0.35)
			}
		}

	} else if cel.IsMoonUp {
		moonX := cel.MoonX
		moonY := cel.MoonY
		illumRatio := cel.MoonIllumination / 100.0

		moonCoreCol := openrgb.Color{R: 220, G: 235, B: 255}
		moonHaloCol := openrgb.Color{R: 120, G: 170, B: 255}

		moonPulse := (math.Sin(t*0.25)+1.0)*0.08 + 0.92

		for r := 0; r < 6; r++ {
			for c := 0; c < 21; c++ {
				dx := float64(c) - moonX
				dy := (float64(r) - moonY) * 1.8
				dist := math.Sqrt(dx*dx + dy*dy)

				if dist < 1.2 {
					coreBright := (1.0 - dist/1.2) * (0.3 + 0.7*illumRatio) * moonPulse * diffuseFactor
					kBuf[r*21+c] = Blend(kBuf[r*21+c], moonCoreCol, math.Min(1.0, coreBright*1.05))
				} else if dist < 3.5 && illumRatio > 0.15 {
					haloBright := (1.0 - dist/3.5) * illumRatio * 0.40 * moonPulse * diffuseFactor
					kBuf[r*21+c] = Blend(kBuf[r*21+c], moonHaloCol, math.Min(1.0, haloBright))
				}
			}
		}
	}
}

func runWeatherThunderstorm(ctx context.Context, fleet *openrgb.Fleet) error {
	ticker := time.NewTicker(20 * time.Millisecond)
	defer ticker.Stop()

	t := 0.0
	flashDuration := 0
	flashZone := -1

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.02
			arrays := make(map[int][]openrgb.Color)

			cDark := openrgb.Color{R: 8, G: 4, B: 24}
			cCloud := openrgb.Color{R: 35, G: 15, B: 65}

			if flashDuration <= 0 && rand.Float64() < 0.025 {
				flashDuration = rand.Intn(5) + 3
				flashZone = rand.Intn(len(fleet.Zones))
			}

			isFlashing := flashDuration > 0
			if isFlashing {
				flashDuration--
			}

			for _, zi := range ARGBZones {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for j := 0; j < n; j++ {
					if isFlashing && (flashZone == zi || rand.Float64() < 0.25) {
						buf[j] = openrgb.Color{R: 255, G: 255, B: 255}
					} else {
						wave := (math.Sin(t*0.4+float64(j)*0.3) + 1.0) / 2.0
						buf[j] = Blend(cDark, cCloud, wave)
					}
				}
				arrays[zi] = buf
			}

			for _, zi := range RAMZones {
				buf := make([]openrgb.Color, 5)
				for j := 0; j < 5; j++ {
					if isFlashing && flashZone == zi {
						buf[j] = openrgb.Color{R: 255, G: 255, B: 255}
					} else {
						buf[j] = cCloud
					}
				}
				arrays[zi] = buf
			}

			if isFlashing && flashZone == GPUZone {
				arrays[GPUZone] = []openrgb.Color{{R: 255, G: 255, B: 255}}
			} else {
				arrays[GPUZone] = []openrgb.Color{cDark}
			}

			kBuf := make([]openrgb.Color, 126)
			for i := range kBuf {
				kBuf[i] = cDark
			}
			if isFlashing {
				boltCol := rand.Intn(21)
				for row := 0; row < 6; row++ {
					jitter := rand.Intn(3) - 1
					c := boltCol + jitter
					if c >= 0 && c < 21 {
						kBuf[row*21+c] = openrgb.Color{R: 255, G: 255, B: 255}
					}
				}
			}
			arrays[KeyboardZone] = kBuf

			if isFlashing {
				fleet.SetZoneLEDArraysInstant(arrays)
			} else {
				fleet.SetZoneLEDArrays(arrays)
			}
		}
	}
}

func runWeatherBlizzard(ctx context.Context, fleet *openrgb.Fleet) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.02
			arrays := make(map[int][]openrgb.Color)

			cIce := openrgb.Color{R: 0, G: 240, B: 255}
			cWhite := openrgb.Color{R: 235, G: 250, B: 255}
			cDeep := openrgb.Color{R: 15, G: 55, B: 110}

			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for j := 0; j < n; j++ {
					gale := math.Sin(t*0.85+float64(zi*5+j)*0.22) * math.Cos(t*0.55+float64(j)*0.12)
					w := (gale + 1.0) / 2.0
					if w > 0.72 {
						buf[j] = Blend(cIce, cWhite, (w-0.72)/0.28)
					} else {
						buf[j] = Blend(cDeep, cIce, w/0.72)
					}
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runWeatherRain(ctx context.Context, fleet *openrgb.Fleet) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.022
			arrays := make(map[int][]openrgb.Color)

			cRain := openrgb.Color{R: 0, G: 136, B: 255}
			cSplash := openrgb.Color{R: 120, G: 235, B: 255}
			cDark := openrgb.Color{R: 10, G: 35, B: 85}

			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for j := 0; j < n; j++ {
					w := (math.Sin(t*1.1-float64(j)*0.30+float64(zi)*0.4) + 1.0) / 2.0
					if w > 0.70 {
						buf[j] = Blend(cRain, cSplash, (w-0.70)/0.30)
					} else {
						buf[j] = Blend(cDark, cRain, w/0.70)
					}
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runWeatherSemaphore(ctx context.Context, fleet *openrgb.Fleet) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	icsColors := []openrgb.Color{
		{R: 255, G: 30, B: 30},
		{R: 245, G: 250, B: 255},
		{R: 0, G: 110, B: 255},
		{R: 255, G: 214, B: 0},
	}

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.015
			arrays := make(map[int][]openrgb.Color)

			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for j := 0; j < n; j++ {
					pos := t*0.4 + float64(zi)*0.35 + float64(j)*0.12
					buf[j] = blendPalette(icsColors, pos)
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runWeatherAurora(ctx context.Context, fleet *openrgb.Fleet) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	auroraPalette := []openrgb.Color{
		{R: 0, G: 255, B: 128},
		{R: 0, G: 240, B: 255},
		{R: 180, G: 0, B: 255},
		{R: 255, G: 0, B: 85},
		{R: 0, G: 17, B: 40},
	}

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.03
			arrays := make(map[int][]openrgb.Color)

			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for j := 0; j < n; j++ {
					curtain1 := math.Sin(t*0.15 + float64(zi)*0.4 + float64(j)*0.08)
					curtain2 := math.Cos(t*0.10 - float64(zi)*0.25 + float64(j)*0.04)
					val := (curtain1 + curtain2 + 2.0) / 4.0
					buf[j] = blendPalette(auroraPalette, t*0.06+val*float64(len(auroraPalette)))
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func parseHexSlice(hexes []string) []openrgb.Color {
	res := make([]openrgb.Color, len(hexes))
	for i, h := range hexes {
		res[i] = HexToColor(h, openrgb.Color{R: 255, G: 255, B: 255})
	}
	return res
}
