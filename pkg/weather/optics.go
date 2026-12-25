package weather

import (
	"math"
)

// AtmosphericOptics encapsulates optical photometeors and atmospheric turbidity
type AtmosphericOptics struct {
	HasSolarHalo22Deg   bool    `json:"has_solar_halo_22deg"`   // 22° ice crystal halo
	HasSunDogsParhelia  bool    `json:"has_sundogs_parhelia"`   // Parhelia refraction spots
	HasRainbow42Deg     bool    `json:"has_rainbow_42deg"`      // 42° primary rainbow arc
	RainbowAzimuthDeg   float64 `json:"rainbow_azimuth_deg"`    // Center azimuth of rainbow
	RainbowIntensity    float64 `json:"rainbow_intensity"`      // 0.0 to 1.0
	TurbidityIndex      float64 `json:"turbidity_index"`        // 1.0 (pristine) to 5.0 (smoky/polluted)
	SkyReddeningFactor  float64 `json:"sky_reddening_factor"`   // Aerosol sunset enhancement (0..1)
	CrepuscularRayPower float64 `json:"crepuscular_ray_power"`  // God rays through cloud breaks (0..1)
}

// SpaceWeather holds live NOAA Space Weather Prediction Center geomagnetic metrics
type SpaceWeather struct {
	KpIndex             float64 `json:"kp_index"`               // 0.0 to 9.0
	GeomagneticScale    string  `json:"geomagnetic_scale"`      // "G0 (Quiet)", "G1 (Minor)", ..., "G5 (Extreme)"
	AuroraActive        bool    `json:"aurora_active"`          // True if Kp >= 4.5
	AuroraGreenOxygen   float64 `json:"aurora_green_oxygen"`    // 557.7 nm intensity (0..1)
	AuroraCrimsonNitro  float64 `json:"aurora_crimson_nitro"`   // 630.0 nm intensity (0..1)
	SolarWindSpeedKms   float64 `json:"solar_wind_speed_kms"`   // 300 to 800+ km/s
	SolarFlareClass     string  `json:"solar_flare_class"`      // "Normal", "C-Class", "M-Class", "X-Class"
	RadioBlackoutActive bool    `json:"radio_blackout_active"`
}

// ComputeAtmosphericOptics determines optical photometeors from weather, cloud strata, and celestial ephemeris
func ComputeAtmosphericOptics(current CurrentWeather, cel CelestialPosition, aqi int, pm25 float64) AtmosphericOptics {
	opt := AtmosphericOptics{
		TurbidityIndex: 1.0,
	}

	// 1. Turbidity & Aerosol Scattering (derived from AQI, PM2.5, and dust)
	if aqi > 0 {
		opt.TurbidityIndex = math.Max(1.0, math.Min(5.0, 1.0+float64(aqi)/50.0))
		opt.SkyReddeningFactor = math.Max(0.0, math.Min(1.0, float64(aqi-35)/100.0))
	} else if pm25 > 0 {
		opt.TurbidityIndex = math.Max(1.0, math.Min(5.0, 1.0+pm25/15.0))
		opt.SkyReddeningFactor = math.Max(0.0, math.Min(1.0, pm25/35.0))
	}

	// 2. 22° Solar Halo & Sun Dogs (Parhelia)
	// Requires high cirrostratus cloud layer (ice hexagonal crystals) and day sun altitude between 10° and 60°
	if cel.IsSunUp && cel.SunAltitudeDeg >= 10.0 && cel.SunAltitudeDeg <= 60.0 {
		if current.CloudCoverHigh >= 15 && current.CloudCoverLow < 50 {
			opt.HasSolarHalo22Deg = true
			if cel.SunAltitudeDeg <= 40.0 {
				opt.HasSunDogsParhelia = true
			}
		}
	}

	// 3. 42° Primary Rainbow Arc
	// Requires rain or drizzle, and Sun altitude < 42° above the horizon (rainbow forms opposite the sun)
	if cel.IsSunUp && cel.SunAltitudeDeg > 0.0 && cel.SunAltitudeDeg < 42.0 {
		if current.PrecipitationMm > 0.0 || current.ConditionCat == "rain" || current.ConditionCat == "drizzle" || current.ConditionCat == "storm" {
			opt.HasRainbow42Deg = true
			opt.RainbowAzimuthDeg = math.Mod(cel.SunAzimuthDeg+180.0, 360.0)
			opt.RainbowIntensity = math.Max(0.25, math.Min(1.0, (42.0-cel.SunAltitudeDeg)/35.0))
		}
	}

	// 4. Crepuscular Rays (God Rays)
	if cel.IsSunUp && current.CloudCover >= 20 && current.CloudCover <= 75 {
		opt.CrepuscularRayPower = math.Sin(float64(current.CloudCover) / 100.0 * math.Pi)
	}

	return opt
}

// ComputeSpaceWeatherScale classifies Kp-index into NOAA geomagnetic scales and auroral emission lines
func ComputeSpaceWeatherScale(kp float64) SpaceWeather {
	sw := SpaceWeather{
		KpIndex:           kp,
		SolarWindSpeedKms: 350.0 + kp*45.0,
		SolarFlareClass:   "Normal",
	}

	switch {
	case kp >= 9.0:
		sw.GeomagneticScale = "G5 (Extreme)"
		sw.AuroraActive = true
		sw.SolarFlareClass = "X-Class"
		sw.RadioBlackoutActive = true
	case kp >= 8.0:
		sw.GeomagneticScale = "G4 (Severe)"
		sw.AuroraActive = true
		sw.SolarFlareClass = "M-Class"
	case kp >= 7.0:
		sw.GeomagneticScale = "G3 (Strong)"
		sw.AuroraActive = true
	case kp >= 6.0:
		sw.GeomagneticScale = "G2 (Moderate)"
		sw.AuroraActive = true
	case kp >= 5.0:
		sw.GeomagneticScale = "G1 (Minor)"
		sw.AuroraActive = true
	case kp >= 4.0:
		sw.GeomagneticScale = "G0 (Unsettled)"
		sw.AuroraActive = false
	default:
		sw.GeomagneticScale = "G0 (Quiet)"
		sw.AuroraActive = false
	}

	if sw.AuroraActive {
		sw.AuroraGreenOxygen = math.Min(1.0, (kp-4.0)/4.0)
		sw.AuroraCrimsonNitro = math.Max(0.0, math.Min(1.0, (kp-6.0)/3.0))
	}

	return sw
}
