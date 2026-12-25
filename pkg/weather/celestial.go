package weather

import (
	"math"
	"time"
)

type CelestialPosition struct {
	SunAltitudeDeg    float64 `json:"sun_altitude_deg"`
	SunAzimuthDeg     float64 `json:"sun_azimuth_deg"`
	SunX              float64 `json:"sun_x"` // 0..20 matrix column
	SunY              float64 `json:"sun_y"` // 0..5 matrix row
	IsSunUp           bool    `json:"is_sun_up"`
	SolarPhase        string  `json:"solar_phase"` // "Day", "Golden Hour", "Civil Twilight", "Nautical Twilight", "Night"

	MoonAltitudeDeg   float64 `json:"moon_altitude_deg"`
	MoonAzimuthDeg    float64 `json:"moon_azimuth_deg"`
	MoonX             float64 `json:"moon_x"` // 0..20 matrix column
	MoonY             float64 `json:"moon_y"` // 0..5 matrix row
	IsMoonUp          bool    `json:"is_moon_up"`
	MoonPhaseFraction float64 `json:"moon_phase_fraction"` // 0.0..1.0
	MoonIllumination  float64 `json:"moon_illumination"`   // 0%..100%
	MoonPhaseName     string  `json:"moon_phase_name"`
}

const (
	rad2deg = 180.0 / math.Pi
	deg2rad = math.Pi / 180.0
)

func normDeg(d float64) float64 {
	d = math.Mod(d, 360.0)
	if d < 0 {
		d += 360.0
	}
	return d
}

// CalculateCelestialPosition computes high-precision solar and lunar coordinates and matrix projections
func CalculateCelestialPosition(lat, lon float64, t time.Time) CelestialPosition {
	utc := t.UTC()
	unixSec := float64(utc.Unix()) + float64(utc.Nanosecond())/1e9
	jd := 2440587.5 + unixSec/86400.0
	tCent := (jd - 2451545.0) / 36525.0

	// ==================== 1. SOLAR POSITION ====================
	// Geometric mean longitude of the Sun (deg)
	l0 := normDeg(280.46646 + tCent*(36000.76983+tCent*0.0003032))
	// Mean anomaly of the Sun (deg)
	mSun := normDeg(357.52911 + tCent*(35999.05029-tCent*0.0001537))
	mSunRad := mSun * deg2rad

	// Equation of Center (deg)
	cSun := math.Sin(mSunRad)*(1.914602-tCent*(0.004817+0.000014*tCent)) +
		math.Sin(2*mSunRad)*(0.019993-0.000101*tCent) +
		math.Sin(3*mSunRad)*0.000289

	// Sun True Longitude & Apparent Longitude (deg)
	sunTrueLon := l0 + cSun
	omega := 125.04 - 1934.136*tCent
	lambdaSun := sunTrueLon - 0.00569 - 0.00478*math.Sin(omega*deg2rad)
	lambdaSunRad := lambdaSun * deg2rad

	// Obliquity of the Ecliptic (deg)
	eps0 := 23.0 + (26.0+(21.448-tCent*(46.815+tCent*(0.00059-tCent*0.001813)))/60.0)/60.0
	eps := (eps0 + 0.00256*math.Cos(omega*deg2rad)) * deg2rad

	// Sun Declination & Right Ascension
	sinDecSun := math.Sin(eps) * math.Sin(lambdaSunRad)
	decSun := math.Asin(sinDecSun) // rad
	cosDecSun := math.Cos(decSun)
	raSun := math.Atan2(math.Cos(eps)*math.Sin(lambdaSunRad), math.Cos(lambdaSunRad)) // rad

	// Greenwich Mean Sidereal Time (deg)
	gmst := normDeg(280.46061837 + 360.98564736629*(jd-2451545.0) + tCent*tCent*(0.000387933-tCent/38710000.0))
	lmst := normDeg(gmst + lon) * deg2rad

	// Local Hour Angle of Sun (rad)
	hSun := lmst - raSun
	latRad := lat * deg2rad
	sinLat := math.Sin(latRad)
	cosLat := math.Cos(latRad)

	// Solar Altitude (Elevation)
	sinAltSun := sinLat*sinDecSun + cosLat*cosDecSun*math.Cos(hSun)
	sunAltRad := math.Asin(math.Max(-1.0, math.Min(1.0, sinAltSun)))
	sunAltDeg := sunAltRad * rad2deg

	// Solar Azimuth (0=North, 90=East, 180=South, 270=West)
	sunAzRad := math.Atan2(-math.Sin(hSun), math.Tan(decSun)*cosLat-sinLat*math.Cos(hSun))
	sunAzDeg := normDeg(sunAzRad * rad2deg)

	// Classify Solar Phase
	var solarPhase string
	isSunUp := sunAltDeg > 0.0
	switch {
	case sunAltDeg > 6.0:
		solarPhase = "Day"
	case sunAltDeg > -0.833:
		solarPhase = "Golden Hour / Sunrise-Sunset"
	case sunAltDeg > -6.0:
		solarPhase = "Civil Twilight"
	case sunAltDeg > -12.0:
		solarPhase = "Nautical Twilight"
	case sunAltDeg > -18.0:
		solarPhase = "Astronomical Twilight"
	default:
		solarPhase = "Night"
	}

	// Project Sun onto Keyboard Matrix (21 Columns X 6 Rows)
	// Map East (90°) -> Col 2, South (180°) -> Col 10, West (270°) -> Col 18
	sunX := ((sunAzDeg - 60.0) / 240.0) * 20.0
	sunX = math.Max(0.0, math.Min(20.0, sunX))

	// Altitude: Zenith (90°) -> Row 0, Horizon (0°) -> Row 5
	sunY := 5.0 - (math.Max(0.0, sunAltDeg)/90.0)*5.0
	sunY = math.Max(0.0, math.Min(5.0, sunY))

	// ==================== 2. LUNAR POSITION & PHASE ====================
	// Moon Mean Longitude, Mean Elongation, Mean Anomaly, Argument of Latitude
	lMoon := normDeg(218.3164477 + 481267.88123421*tCent)
	dMoon := normDeg(297.8501921 + 445267.1114034*tCent)
	mMoon := normDeg(134.9633964 + 477198.8675055*tCent)
	fMoon := normDeg(93.2720950 + 483202.0175233*tCent)

	mMoonRad := mMoon * deg2rad
	dMoonRad := dMoon * deg2rad
	fMoonRad := fMoon * deg2rad

	// Lunar Ecliptic Longitude (deg)
	lambdaMoon := lMoon + 6.289*math.Sin(mMoonRad) -
		1.274*math.Sin(mMoonRad-2*dMoonRad) +
		0.658*math.Sin(2*dMoonRad) -
		0.214*math.Sin(2*mMoonRad) -
		0.186*math.Sin(mSunRad) -
		0.114*math.Sin(2*fMoonRad)
	lambdaMoonRad := lambdaMoon * deg2rad

	// Lunar Ecliptic Latitude (deg)
	betaMoon := 5.128*math.Sin(fMoonRad) +
		0.280*math.Sin(mMoonRad+fMoonRad) +
		0.277*math.Sin(mMoonRad-fMoonRad) +
		0.173*math.Sin(2*dMoonRad-fMoonRad)
	betaMoonRad := betaMoon * deg2rad

	// Lunar Declination & Right Ascension
	sinDecMoon := math.Sin(betaMoonRad)*math.Cos(eps) + math.Cos(betaMoonRad)*math.Sin(eps)*math.Sin(lambdaMoonRad)
	decMoon := math.Asin(math.Max(-1.0, math.Min(1.0, sinDecMoon)))
	cosDecMoon := math.Cos(decMoon)
	raMoon := math.Atan2(math.Sin(lambdaMoonRad)*math.Cos(eps)-math.Tan(betaMoonRad)*math.Sin(eps), math.Cos(lambdaMoonRad))

	// Local Hour Angle of Moon
	hMoon := lmst - raMoon

	// Lunar Altitude & Azimuth
	sinAltMoon := sinLat*sinDecMoon + cosLat*cosDecMoon*math.Cos(hMoon)
	moonAltRad := math.Asin(math.Max(-1.0, math.Min(1.0, sinAltMoon)))
	moonAltDeg := moonAltRad * rad2deg

	moonAzRad := math.Atan2(-math.Sin(hMoon), math.Tan(decMoon)*cosLat-sinLat*math.Cos(hMoon))
	moonAzDeg := normDeg(moonAzRad * rad2deg)
	isMoonUp := moonAltDeg > 0.0

	// Project Moon onto Keyboard Matrix
	moonX := ((moonAzDeg - 60.0) / 240.0) * 20.0
	moonX = math.Max(0.0, math.Min(20.0, moonX))
	moonY := 5.0 - (math.Max(0.0, moonAltDeg)/90.0)*5.0
	moonY = math.Max(0.0, math.Min(5.0, moonY))

	// Moon Phase & Illumination
	phaseFrac := normDeg(dMoon) / 360.0
	illumination := ((1.0 - math.Cos(dMoon*deg2rad)) / 2.0) * 100.0

	var phaseName string
	switch {
	case phaseFrac < 0.03 || phaseFrac >= 0.97:
		phaseName = "New Moon 🌑"
	case phaseFrac < 0.22:
		phaseName = "Waxing Crescent 🌒"
	case phaseFrac < 0.28:
		phaseName = "First Quarter 🌓"
	case phaseFrac < 0.47:
		phaseName = "Waxing Gibbous 🌔"
	case phaseFrac < 0.53:
		phaseName = "Full Moon 🌕"
	case phaseFrac < 0.72:
		phaseName = "Waning Gibbous 🌖"
	case phaseFrac < 0.78:
		phaseName = "Third Quarter 🌗"
	default:
		phaseName = "Waning Crescent 🌘"
	}

	return CelestialPosition{
		SunAltitudeDeg:    math.Round(sunAltDeg*10) / 10,
		SunAzimuthDeg:     math.Round(sunAzDeg*10) / 10,
		SunX:              math.Round(sunX*10) / 10,
		SunY:              math.Round(sunY*10) / 10,
		IsSunUp:           isSunUp,
		SolarPhase:        solarPhase,
		MoonAltitudeDeg:   math.Round(moonAltDeg*10) / 10,
		MoonAzimuthDeg:    math.Round(moonAzDeg*10) / 10,
		MoonX:             math.Round(moonX*10) / 10,
		MoonY:             math.Round(moonY*10) / 10,
		IsMoonUp:          isMoonUp,
		MoonPhaseFraction: math.Round(phaseFrac*1000) / 1000,
		MoonIllumination:  math.Round(illumination*10) / 10,
		MoonPhaseName:     phaseName,
	}
}
