package weather

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"math"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"
)

// WMO Weather Condition Codes
const (
	WMOClearSky            = 0
	WMOMainlyClear         = 1
	WMOPartlyCloudy        = 2
	WMOOvercast            = 3
	WMOFog                 = 45
	WMORimeFog             = 48
	WMODrizzleLight        = 51
	WMODrizzleMod          = 53
	WMODrizzleDense        = 55
	WMOFreezingDrizzle     = 56
	WMOFreezingDrizzleHvy  = 57
	WMORainSlight          = 61
	WMORainModerate        = 63
	WMORainHeavy           = 65
	WMOFreezingRainLight   = 66
	WMOFreezingRainHeavy   = 67
	WMOSnowSlight          = 71
	WMOSnowModerate        = 73
	WMOSnowHeavy           = 75
	WMOSnowGrains          = 77
	WMORainShowersSlight   = 80
	WMORainShowersModerate = 81
	WMORainShowersViolent  = 82
	WMOSnowShowersSlight   = 85
	WMOSnowShowersHeavy    = 86
	WMOThunderstorm        = 95
	WMOThunderstormHail    = 96
	WMOThunderstormHvyHail = 99
)

type WeatherCondition struct {
	Code        int      `json:"code"`
	Name        string   `json:"name"`
	Category    string   `json:"category"` // "clear", "cloudy", "rain", "snow", "fog", "storm", "severe"
	Description string   `json:"description"`
	Icon        string   `json:"icon"`
	PaletteHex  []string `json:"palette_hex"`
}

type WeatherAlert struct {
	ID          string    `json:"id"`
	Severity    string    `json:"severity"` // "advisory", "watch", "warning", "emergency"
	Event       string    `json:"event"`    // e.g. "Tornado Warning", "Flash Flood Warning", "Severe Thunderstorm"
	Headline    string    `json:"headline"`
	Description string    `json:"description"`
	ColorHex    string    `json:"color_hex"`
	MorseCode   string    `json:"morse_code"` // e.g. "TOR", "FLD", "SOS"
	StartsAt    time.Time `json:"starts_at"`
	ExpiresAt   time.Time `json:"expires_at"`
}

type SemaphoreAspect struct {
	Symbol      string  `json:"symbol"`      // Letter or flag name
	LeftAngle   float64 `json:"left_angle"`  // Degrees (0..360)
	RightAngle  float64 `json:"right_angle"` // Degrees (0..360)
	PrimaryHex  string  `json:"primary_hex"`
	AccentHex   string  `json:"accent_hex"`
	Meaning     string  `json:"meaning"`
}

type CurrentWeather struct {
	Temperature           float64 `json:"temperature_c"`
	TemperatureF          float64 `json:"temperature_f"`
	FeelsLike             float64 `json:"feels_like_c"`
	FeelsLikeF            float64 `json:"feels_like_f"`
	Humidity              int     `json:"humidity_percent"`
	Pressure              float64 `json:"pressure_hpa"`
	SurfacePressure       float64 `json:"surface_pressure_hpa"`
	WindSpeedKmh          float64 `json:"wind_speed_kmh"`
	WindSpeedMph          float64 `json:"wind_speed_mph"`
	WindDirectionDeg      float64 `json:"wind_direction_deg"`
	WindGustsMph          float64 `json:"wind_gusts_mph"`
	CloudCover            int     `json:"cloud_cover_percent"`
	CloudCoverLow         int     `json:"cloud_cover_low"`
	CloudCoverMid         int     `json:"cloud_cover_mid"`
	CloudCoverHigh        int     `json:"cloud_cover_high"`
	CAPE                  float64 `json:"cape_j_kg"`
	DistantStormActive    bool    `json:"distant_storm_active"`
	DistantStormAzimuth   float64 `json:"distant_storm_azimuth_deg"`
	DistantStormIntensity float64 `json:"distant_storm_intensity"`
	PrecipitationMm       float64 `json:"precipitation_mm"`
	WeatherCode           int     `json:"weather_code"`
	IsDay                 bool    `json:"is_day"`
	Condition             string  `json:"condition"`
	ConditionCat          string  `json:"condition_category"`
	AQI                   int     `json:"aqi"`      // 0..500
	KpIndex               float64 `json:"kp_index"` // 0..9 Solar geomagnetic storm index
	LastUpdated           string  `json:"last_updated"`
}

type WeatherLocation struct {
	City      string  `json:"city"`
	Region    string  `json:"region"`
	Country   string  `json:"country"`
	Latitude  float64 `json:"latitude"`
	Longitude float64 `json:"longitude"`
	Timezone  string  `json:"timezone"`
}

type WeatherData struct {
	Location        WeatherLocation   `json:"location"`
	Current         CurrentWeather    `json:"current"`
	Celestial       CelestialPosition `json:"celestial"`
	Optics          AtmosphericOptics `json:"optics"`
	Space           SpaceWeather      `json:"space_weather"`
	Stormglass      StormglassState   `json:"stormglass"`
	ICS             ICSFlag           `json:"ics_flag"`
	PressureHistory []float64         `json:"pressure_history"`
	Alerts          []WeatherAlert    `json:"alerts"`
	Semaphore       SemaphoreAspect   `json:"semaphore"`
	Palette         []string          `json:"palette"`
}

type WeatherConfig struct {
	AutoDetectLocation bool    `json:"auto_detect_location"`
	Latitude           float64 `json:"latitude"`
	Longitude          float64 `json:"longitude"`
	CityName           string  `json:"city_name"`
	Units              string  `json:"units"` // "metric" or "imperial"
	PollIntervalMin    int     `json:"poll_interval_min"`
	EnableAlertsFlash  bool    `json:"enable_alerts_flash"`
}

type Manager struct {
	mu         sync.RWMutex
	cfg        WeatherConfig
	cfgPath    string
	data       WeatherData
	ctx        context.Context
	cancel     context.CancelFunc
	onUpdate   func(data WeatherData)
	httpClient *http.Client
}

func DefaultConfig() WeatherConfig {
	return WeatherConfig{
		AutoDetectLocation: true,
		Latitude:           40.7128,
		Longitude:          -74.0060,
		CityName:           "Auto-Detect",
		Units:              "imperial",
		PollIntervalMin:    5,
		EnableAlertsFlash:  true,
	}
}

func NewManager(cfgPath string, onUpdate func(data WeatherData)) *Manager {
	if cfgPath == "" {
		home, _ := os.UserHomeDir()
		cfgPath = filepath.Join(home, ".config", "arcobocconotto", "weather.json")
	}

	cfg := DefaultConfig()
	if data, err := os.ReadFile(cfgPath); err == nil {
		_ = json.Unmarshal(data, &cfg)
	}

	ctx, cancel := context.WithCancel(context.Background())

	m := &Manager{
		cfg:      cfg,
		cfgPath:  cfgPath,
		ctx:      ctx,
		cancel:   cancel,
		onUpdate: onUpdate,
		httpClient: &http.Client{
			Timeout: 12 * time.Second,
		},
	}

	// Initialize with sensible defaults
	defaultCel := CalculateCelestialPosition(cfg.Latitude, cfg.Longitude, time.Now())
	defaultCurrent := CurrentWeather{
		Temperature:           21.0,
		TemperatureF:          70.0,
		Humidity:              50,
		Pressure:              1013.25,
		SurfacePressure:       1013.25,
		IsDay:                 true,
		Condition:             "Clear Sky",
		ConditionCat:          "clear",
		WeatherCode:           WMOClearSky,
		CAPE:                  0.0,
		CloudCoverHigh:        0,
		LastUpdated:           time.Now().Format(time.RFC3339),
	}

	m.data = WeatherData{
		Location: WeatherLocation{
			City:      "Auto-Detecting…",
			Latitude:  cfg.Latitude,
			Longitude: cfg.Longitude,
		},
		Current:         defaultCurrent,
		Celestial:       defaultCel,
		Optics:          ComputeAtmosphericOptics(defaultCurrent, defaultCel, 35, 2.0),
		Space:           ComputeSpaceWeatherScale(2.0),
		Stormglass:      ComputeStormglass(70.0, 1013.25, 50, 5.0),
		ICS:             ICSFlagDictionary["UW"],
		PressureHistory: []float64{1013.2, 1013.4, 1013.1, 1013.5, 1013.25},
		Palette:         []string{"00F0FF", "FFE600", "0055FF", "FFFFFF"},
	}

	return m
}

func (m *Manager) Start() {
	go m.pollLoop()
}

func (m *Manager) Stop() {
	m.cancel()
}

func (m *Manager) GetData() WeatherData {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.data.Celestial = CalculateCelestialPosition(m.data.Location.Latitude, m.data.Location.Longitude, time.Now())
	return m.data
}

func (m *Manager) SetData(data WeatherData) {
	m.mu.Lock()
	m.data = data
	m.mu.Unlock()
	if m.onUpdate != nil {
		m.onUpdate(data)
	}
}

func (m *Manager) UpdateConfig(cfg WeatherConfig) error {
	m.mu.Lock()
	m.cfg = cfg
	m.mu.Unlock()

	_ = os.MkdirAll(filepath.Dir(m.cfgPath), 0755)
	if data, err := json.MarshalIndent(cfg, "", "  "); err == nil {
		_ = os.WriteFile(m.cfgPath, data, 0644)
	}

	go m.FetchWeather()
	return nil
}

func (m *Manager) AddAlert(alert WeatherAlert) {
	m.mu.Lock()
	m.data.Alerts = append(m.data.Alerts, alert)
	m.mu.Unlock()
	if m.onUpdate != nil {
		m.onUpdate(m.data)
	}
}

func (m *Manager) ClearAlerts() {
	m.mu.Lock()
	m.data.Alerts = nil
	m.mu.Unlock()
	if m.onUpdate != nil {
		m.onUpdate(m.data)
	}
}

func (m *Manager) pollLoop() {
	// First fetch immediately
	m.FetchWeather()

	interval := 5 * time.Minute
	m.mu.RLock()
	if m.cfg.PollIntervalMin > 0 {
		interval = time.Duration(m.cfg.PollIntervalMin) * time.Minute
	}
	m.mu.RUnlock()

	ticker := time.NewTicker(interval)
	defer ticker.Stop()

	for {
		select {
		case <-m.ctx.Done():
			return
		case <-ticker.C:
			m.FetchWeather()
		}
	}
}

func (m *Manager) FetchWeather() {
	m.mu.RLock()
	autoLoc := m.cfg.AutoDetectLocation
	lat := m.cfg.Latitude
	lon := m.cfg.Longitude
	cityName := m.cfg.CityName
	m.mu.RUnlock()

	// 1. Resolve Location if Auto-Detect
	if autoLoc || lat == 0 && lon == 0 {
		if loc, err := m.fetchIPLocation(); err == nil {
			lat = loc.Latitude
			lon = loc.Longitude
			cityName = loc.City + ", " + loc.Region
			m.mu.Lock()
			m.data.Location = *loc
			m.mu.Unlock()
		}
	}

	// 2. Fetch Open-Meteo High-Resolution Multi-Strata Forecast
	url := fmt.Sprintf(
		"https://api.open-meteo.com/v1/forecast?latitude=%.4f&longitude=%.4f&current=temperature_2m,relative_humidity_2m,apparent_temperature,is_day,precipitation,rain,showers,snowfall,weather_code,cloud_cover,cloud_cover_low,cloud_cover_mid,cloud_cover_high,pressure_msl,surface_pressure,wind_speed_10m,wind_direction_10m,wind_gusts_10m,cape&hourly=precipitation_probability,precipitation,weather_code,cloud_cover,cape&timezone=auto",
		lat, lon,
	)

	req, err := http.NewRequestWithContext(m.ctx, "GET", url, nil)
	if err != nil {
		return
	}

	resp, err := m.httpClient.Do(req)
	if err != nil {
		log.Printf("[weather] Fetch error: %v", err)
		return
	}
	defer resp.Body.Close()

	if resp.StatusCode != 200 {
		log.Printf("[weather] Open-Meteo HTTP %d", resp.StatusCode)
		return
	}

	var om struct {
		Timezone string `json:"timezone"`
		Current  struct {
			Time            string  `json:"time"`
			Temp2m          float64 `json:"temperature_2m"`
			ApparentTemp    float64 `json:"apparent_temperature"`
			Humidity        int     `json:"relative_humidity_2m"`
			IsDay           int     `json:"is_day"`
			Precipitation   float64 `json:"precipitation"`
			WeatherCode     int     `json:"weather_code"`
			CloudCover      int     `json:"cloud_cover"`
			CloudCoverLow   int     `json:"cloud_cover_low"`
			CloudCoverMid   int     `json:"cloud_cover_mid"`
			CloudCoverHigh  int     `json:"cloud_cover_high"`
			PressureMSL     float64 `json:"pressure_msl"`
			SurfacePressure float64 `json:"surface_pressure"`
			WindSpeed10m    float64 `json:"wind_speed_10m"`
			WindDir10m      float64 `json:"wind_direction_10m"`
			WindGusts10m    float64 `json:"wind_gusts_10m"`
			CAPE            float64 `json:"cape"`
		} `json:"current"`
		Hourly struct {
			PrecipProb  []float64 `json:"precipitation_probability"`
			Precip      []float64 `json:"precipitation"`
			WeatherCode []int     `json:"weather_code"`
			CAPE        []float64 `json:"cape"`
		} `json:"hourly"`
	}

	if err := json.NewDecoder(resp.Body).Decode(&om); err != nil {
		log.Printf("[weather] JSON decode error: %v", err)
		return
	}

	cond := ClassifyWMO(om.Current.WeatherCode, om.Current.IsDay == 1)
	tempC := om.Current.Temp2m
	tempF := tempC*9.0/5.0 + 32.0
	feelsC := om.Current.ApparentTemp
	feelsF := feelsC*9.0/5.0 + 32.0
	windMph := om.Current.WindSpeed10m * 0.621371
	gustsMph := om.Current.WindGusts10m * 0.621371

	// Deduce Distant Horizon Convective Storm Cells (CAPE / Convective instability analysis)
	cape := om.Current.CAPE
	distantStormActive := false
	distantStormIntensity := 0.0
	if cape > 300.0 || (om.Current.CloudCoverHigh > 10 && cape > 150.0) {
		distantStormActive = true
		distantStormIntensity = math.Min(1.0, cape/1200.0)
		if distantStormIntensity < 0.25 {
			distantStormIntensity = 0.25
		}
	}
	for i := 0; i < len(om.Hourly.WeatherCode) && i < 4; i++ {
		code := om.Hourly.WeatherCode[i]
		if code >= 80 && code <= 99 {
			distantStormActive = true
			distantStormIntensity = math.Max(distantStormIntensity, 0.6)
		}
	}

	// Convective cells in mountain terrain typically build on the eastern mountain flank (~85° ENE)
	distantStormAzimuth := 85.0
	if om.Current.WindDir10m > 0 {
		distantStormAzimuth = math.Mod(om.Current.WindDir10m+180.0, 360.0)
	}

	sem := ComputeSemaphore(cond, om.Current.WindSpeed10m, om.Current.IsDay == 1)

	m.mu.Lock()
	if cityName != "" {
		m.data.Location.City = cityName
	}
	m.data.Location.Latitude = lat
	m.data.Location.Longitude = lon
	m.data.Location.Timezone = om.Timezone

	m.data.Current = CurrentWeather{
		Temperature:           math.Round(tempC*10) / 10,
		TemperatureF:          math.Round(tempF*10) / 10,
		FeelsLike:             math.Round(feelsC*10) / 10,
		FeelsLikeF:            math.Round(feelsF*10) / 10,
		Humidity:              om.Current.Humidity,
		Pressure:              om.Current.PressureMSL,
		SurfacePressure:       om.Current.SurfacePressure,
		WindSpeedKmh:          math.Round(om.Current.WindSpeed10m*10) / 10,
		WindSpeedMph:          math.Round(windMph*10) / 10,
		WindDirectionDeg:      om.Current.WindDir10m,
		WindGustsMph:          math.Round(gustsMph*10) / 10,
		CloudCover:            om.Current.CloudCover,
		CloudCoverLow:         om.Current.CloudCoverLow,
		CloudCoverMid:         om.Current.CloudCoverMid,
		CloudCoverHigh:        om.Current.CloudCoverHigh,
		CAPE:                  om.Current.CAPE,
		DistantStormActive:    distantStormActive,
		DistantStormAzimuth:   distantStormAzimuth,
		DistantStormIntensity: distantStormIntensity,
		PrecipitationMm:       om.Current.Precipitation,
		WeatherCode:           om.Current.WeatherCode,
		IsDay:                 om.Current.IsDay == 1,
		Condition:             cond.Name,
		ConditionCat:          cond.Category,
		LastUpdated:           time.Now().Format(time.RFC3339),
	}

	cel := CalculateCelestialPosition(lat, lon, time.Now())
	m.data.Celestial = cel
	m.data.Semaphore = sem
	m.data.Palette = cond.PaletteHex

	// Fetch Air Quality & Space Weather asynchronously or with short timeout
	aqi, pm25 := m.fetchAirQuality(lat, lon)
	kp := m.fetchSpaceWeather()

	m.data.Current.AQI = aqi
	m.data.Current.KpIndex = kp
	m.data.Optics = ComputeAtmosphericOptics(m.data.Current, cel, aqi, pm25)
	m.data.Space = ComputeSpaceWeatherScale(kp)
	m.data.Stormglass = ComputeStormglass(tempF, om.Current.PressureMSL, float64(om.Current.Humidity), windMph)
	m.data.ICS = determineICSFlag(cond, windMph, m.data.Alerts)

	// Update 12-hour pressure history
	m.data.PressureHistory = append(m.data.PressureHistory, math.Round(om.Current.PressureMSL*10)/10)
	if len(m.data.PressureHistory) > 12 {
		m.data.PressureHistory = m.data.PressureHistory[len(m.data.PressureHistory)-12:]
	}

	currData := m.data
	m.mu.Unlock()

	log.Printf("[weather] Updated: %s (%.1f°F / %.1f°C), %s, Wind: %.1f mph, CAPE: %.0f J/kg, Kp: %.1f (Distant Storm: %v)",
		cityName, tempF, tempC, cond.Name, windMph, cape, kp, distantStormActive)

	if m.onUpdate != nil {
		m.onUpdate(currData)
	}
}

func determineICSFlag(cond WeatherCondition, windMph float64, alerts []WeatherAlert) ICSFlag {
	if len(alerts) > 0 {
		return ICSFlagDictionary["NC"] // In distress, storm imminent
	}
	switch {
	case windMph >= 64.0:
		return ICSFlagDictionary["HURRICANE"]
	case windMph >= 48.0:
		return ICSFlagDictionary["STORM"]
	case windMph >= 34.0:
		return ICSFlagDictionary["GALE"]
	case windMph >= 18.0:
		return ICSFlagDictionary["CRAFT"]
	case cond.Category == "fog":
		return ICSFlagDictionary["D"]
	case cond.Category == "storm":
		return ICSFlagDictionary["U"]
	default:
		return ICSFlagDictionary["UW"]
	}
}

func (m *Manager) fetchAirQuality(lat, lon float64) (int, float64) {
	url := fmt.Sprintf("https://air-quality-api.open-meteo.com/v1/air-quality?latitude=%.4f&longitude=%.4f&current=us_aqi,pm2_5", lat, lon)
	req, err := http.NewRequestWithContext(m.ctx, "GET", url, nil)
	if err != nil {
		return 35, 2.0
	}
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return 35, 2.0
	}
	defer resp.Body.Close()

	var aq struct {
		Current struct {
			USAQI int     `json:"us_aqi"`
			PM25  float64 `json:"pm2_5"`
		} `json:"current"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&aq); err == nil && aq.Current.USAQI > 0 {
		return aq.Current.USAQI, aq.Current.PM25
	}
	return 35, 2.0
}

func (m *Manager) fetchSpaceWeather() float64 {
	req, err := http.NewRequestWithContext(m.ctx, "GET", "https://services.swpc.noaa.gov/products/noaa-planetary-k-index.json", nil)
	if err != nil {
		return 2.0
	}
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return 2.0
	}
	defer resp.Body.Close()

	var records []struct {
		TimeTag string  `json:"time_tag"`
		Kp      float64 `json:"Kp"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&records); err == nil && len(records) > 0 {
		return records[len(records)-1].Kp
	}
	return 2.0
}

func (m *Manager) fetchIPLocation() (*WeatherLocation, error) {
	req, err := http.NewRequestWithContext(m.ctx, "GET", "http://ip-api.com/json/?fields=status,city,regionName,country,lat,lon,timezone", nil)
	if err != nil {
		return nil, err
	}
	resp, err := m.httpClient.Do(req)
	if err != nil {
		return nil, err
	}
	defer resp.Body.Close()

	var res struct {
		Status   string  `json:"status"`
		City     string  `json:"city"`
		Region   string  `json:"regionName"`
		Country  string  `json:"country"`
		Lat      float64 `json:"lat"`
		Lon      float64 `json:"lon"`
		Timezone string  `json:"timezone"`
	}
	if err := json.NewDecoder(resp.Body).Decode(&res); err != nil || res.Status != "success" {
		return nil, fmt.Errorf("ip lookup failed")
	}

	return &WeatherLocation{
		City:      res.City,
		Region:    res.Region,
		Country:   res.Country,
		Latitude:  res.Lat,
		Longitude: res.Lon,
		Timezone:  res.Timezone,
	}, nil
}

// ClassifyWMO resolves WMO weather codes into rich visual palettes & categories
func ClassifyWMO(code int, isDay bool) WeatherCondition {
	switch code {
	case WMOClearSky, WMOMainlyClear:
		if isDay {
			return WeatherCondition{
				Code:        code,
				Name:        "Clear & Sunny",
				Category:    "clear",
				Description: "Brilliant daylight sunshine with radiant golden beams",
				Icon:        "☀️",
				PaletteHex:  []string{"FFD700", "00BFFF", "FFA500", "FFFFFF", "0055FF"},
			}
		}
		return WeatherCondition{
			Code:        code,
			Name:        "Clear Starlight Night",
			Category:    "clear_night",
			Description: "Deep celestial indigo night with sparkling silver stars",
			Icon:        "🌌",
			PaletteHex:  []string{"000033", "4B0082", "00F0FF", "E0FFFF", "FFFFFF"},
		}

	case WMOPartlyCloudy:
		if isDay {
			return WeatherCondition{
				Code:        code,
				Name:        "Partly Cloudy",
				Category:    "cloudy",
				Description: "Scattered sunbeams breaking through billowing white clouds",
				Icon:        "⛅",
				PaletteHex:  []string{"00BFFF", "FFFFFF", "FFE600", "B0C4DE"},
			}
		}
		return WeatherCondition{
			Code:        code,
			Name:        "Partly Cloudy Night",
			Category:    "cloudy_night",
			Description: "Moonlight silver edges drifting behind nocturnal clouds",
			Icon:        "☁️",
			PaletteHex:  []string{"1A1A3A", "4682B4", "C0C0C0", "000022"},
		}

	case WMOOvercast:
		return WeatherCondition{
			Code:        code,
			Name:        "Overcast Sky",
			Category:    "overcast",
			Description: "Uniform slate-grey layered stratus cloud canopy",
			Icon:        "☁️",
			PaletteHex:  []string{"708090", "A9A9A9", "4A5568", "E2E8F0"},
		}

	case WMOFog, WMORimeFog:
		return WeatherCondition{
			Code:        code,
			Name:        "Dense Fog / Mist",
			Category:    "fog",
			Description: "Diffused amber-white low-visibility mist shroud",
			Icon:        "🌫️",
			PaletteHex:  []string{"DCDCDC", "B8860B", "A9A9A9", "E6E6FA"},
		}

	case WMODrizzleLight, WMODrizzleMod, WMODrizzleDense, WMOFreezingDrizzle, WMOFreezingDrizzleHvy:
		return WeatherCondition{
			Code:        code,
			Name:        "Light Drizzle",
			Category:    "drizzle",
			Description: "Gentle misting raindrops and glistening wet pavement",
			Icon:        "🌦️",
			PaletteHex:  []string{"4682B4", "00CED1", "87CEEB", "2F4F4F"},
		}

	case WMORainSlight, WMORainModerate, WMORainShowersSlight, WMORainShowersModerate:
		return WeatherCondition{
			Code:        code,
			Name:        "Steady Rain",
			Category:    "rain",
			Description: "Continuous cascading rainfall streaks and puddle ripples",
			Icon:        "🌧️",
			PaletteHex:  []string{"0055FF", "00F0FF", "1E90FF", "001133", "FFFFFF"},
		}

	case WMORainHeavy, WMORainShowersViolent, WMOFreezingRainLight, WMOFreezingRainHeavy:
		return WeatherCondition{
			Code:        code,
			Name:        "Torrential Downpour",
			Category:    "heavy_rain",
			Description: "Heavy deluge with surging rainfall sheets",
			Icon:        "⛈️",
			PaletteHex:  []string{"002288", "0088FF", "00FFFF", "000033", "FFFFFF"},
		}

	case WMOSnowSlight, WMOSnowModerate, WMOSnowGrains, WMOSnowShowersSlight:
		return WeatherCondition{
			Code:        code,
			Name:        "Snow Flurries",
			Category:    "snow",
			Description: "Crisp crystalline white snowflakes floating gently",
			Icon:        "🌨️",
			PaletteHex:  []string{"FFFFFF", "E0FFFF", "B0E0E6", "87CEEB"},
		}

	case WMOSnowHeavy, WMOSnowShowersHeavy:
		return WeatherCondition{
			Code:        code,
			Name:        "Blizzard / Heavy Snow",
			Category:    "blizzard",
			Description: "Howling arctic whiteout gale with swirling snow drifts",
			Icon:        "❄️",
			PaletteHex:  []string{"FFFFFF", "00FFFF", "E0F7FA", "002244"},
		}

	case WMOThunderstorm, WMOThunderstormHail, WMOThunderstormHvyHail:
		return WeatherCondition{
			Code:        code,
			Name:        "Severe Thunderstorm & Lightning",
			Category:    "storm",
			Description: "Dark convective supercell clouds with violent lightning strobes",
			Icon:        "⚡",
			PaletteHex:  []string{"4B0082", "FF0055", "FFE600", "00FFFF", "FFFFFF"},
		}

	default:
		return WeatherCondition{
			Code:        code,
			Name:        "Atmospheric Sky",
			Category:    "clear",
			Description: "Live ambient meteorological conditions",
			Icon:        "🌤️",
			PaletteHex:  []string{"00F0FF", "0055FF", "FFE600", "FFFFFF"},
		}
	}
}

// ComputeSemaphore calculates optical semaphore arm angles and maritime signals
func ComputeSemaphore(cond WeatherCondition, windKmh float64, isDay bool) SemaphoreAspect {
	switch cond.Category {
	case "storm":
		// Urgent Warning: 45° and 225° diagonal cross-aspect with intense crimson / amber
		return SemaphoreAspect{
			Symbol:     "STORM-WARN",
			LeftAngle:  45.0,
			RightAngle: 225.0,
			PrimaryHex: "FF0033",
			AccentHex:  "FFE600",
			Meaning:    "Gale / Severe Thunderstorm Warning (Hazardous Conditions)",
		}
	case "heavy_rain", "rain":
		// Rain: Downward 135° and 225° (Falling vectors)
		return SemaphoreAspect{
			Symbol:     "RAIN-FALL",
			LeftAngle:  135.0,
			RightAngle: 225.0,
			PrimaryHex: "0088FF",
			AccentHex:  "00F0FF",
			Meaning:    "Active Precipitation / Rain Inbound",
		}
	case "snow", "blizzard":
		// Snow: 315° and 225° (Left side cold front)
		return SemaphoreAspect{
			Symbol:     "FROST-COLD",
			LeftAngle:  315.0,
			RightAngle: 225.0,
			PrimaryHex: "E0FFFF",
			AccentHex:  "00CED1",
			Meaning:    "Winter Weather / Freezing Advisory",
		}
	case "fog":
		// Fog: Horizontal 90° and 270° (Low visibility horizon)
		return SemaphoreAspect{
			Symbol:     "FOG-HAZE",
			LeftAngle:  90.0,
			RightAngle: 270.0,
			PrimaryHex: "B8860B",
			AccentHex:  "DCDCDC",
			Meaning:    "Low Visibility / Fog Barrier",
		}
	default:
		// Clear / Fair: Upward V 45° and 315° ("Uplifting skies")
		if isDay {
			return SemaphoreAspect{
				Symbol:     "FAIR-DAY",
				LeftAngle:  45.0,
				RightAngle: 315.0,
				PrimaryHex: "00BFFF",
				AccentHex:  "FFD700",
				Meaning:    "Fair Weather / Clear Visibility",
			}
		}
		return SemaphoreAspect{
			Symbol:     "FAIR-NIGHT",
			LeftAngle:  45.0,
			RightAngle: 315.0,
			PrimaryHex: "4B0082",
			AccentHex:  "00F0FF",
			Meaning:    "Clear Celestial Night",
		}
	}
}

// MorseTable translates text into optical dit/dah pulse patterns
var MorseTable = map[rune]string{
	'A': ".-", 'B': "-...", 'C': "-.-.", 'D': "-..", 'E': ".", 'F': "..-.",
	'G': "--.", 'H': "....", 'I': "..", 'J': ".---", 'K': "-.-", 'L': ".-..",
	'M': "--", 'N': "-.", 'O': "---", 'P': ".--.", 'Q': "--.-", 'R': ".-.",
	'S': "...", 'T': "-", 'U': "..-", 'V': "...-", 'W': ".--", 'X': "-..-",
	'Y': "-.--", 'Z': "--..",
	'0': "-----", '1': ".----", '2': "..---", '3': "...--", '4': "....-",
	'5': ".....", '6': "-....", '7': "--...", '8': "---..", '9': "----.",
	' ': " ",
}

// TextToMorse converts a string into Morse optical patterns (e.g. "SOS" -> "... --- ...")
func TextToMorse(text string) string {
	var sb strings.Builder
	upper := strings.ToUpper(text)
	for i, r := range upper {
		if code, ok := MorseTable[r]; ok {
			sb.WriteString(code)
			if i < len(upper)-1 {
				sb.WriteString(" ")
			}
		}
	}
	return sb.String()
}
