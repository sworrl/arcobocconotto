package cli

import (
	"bytes"
	"crypto/hmac"
	"crypto/rand"
	"crypto/sha512"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"net/http"
	"net/url"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"time"
)

type Config struct {
	BaseURL string
	KeyID   string
	Secret  string
}

func LoadConfig() (*Config, error) {
	baseURL := os.Getenv("ARCOBOCCONOTTO_URL")
	if baseURL == "" {
		baseURL = "http://127.0.0.1:8000"
	}

	keyID := os.Getenv("ARCOBOCCONOTTO_KEY_ID")
	if keyID == "" {
		keyID = "local-cli"
	}

	secret := os.Getenv("ARCOBOCCONOTTO_API_SECRET")

	// Try reading ~/.config/arcobocconotto/config.json
	if home, err := os.UserHomeDir(); err == nil {
		cfgPath := filepath.Join(home, ".config", "arcobocconotto", "config.json")
		if data, err := os.ReadFile(cfgPath); err == nil {
			var parsed struct {
				BaseURL string `json:"base_url"`
				KeyID   string `json:"key_id"`
				Secret  string `json:"secret"`
			}
			if err := json.Unmarshal(data, &parsed); err == nil {
				if parsed.BaseURL != "" && os.Getenv("ARCOBOCCONOTTO_URL") == "" {
					baseURL = parsed.BaseURL
				}
				if parsed.KeyID != "" && os.Getenv("ARCOBOCCONOTTO_KEY_ID") == "" {
					keyID = parsed.KeyID
				}
				if parsed.Secret != "" && secret == "" {
					secret = parsed.Secret
				}
			}
		}
		if secret == "" {
			secretsPath := filepath.Join(home, ".config", "arcobocconotto", "secrets.json")
			if data, err := os.ReadFile(secretsPath); err == nil {
				var parsed struct {
					APIKeys map[string]struct {
						Secret string `json:"secret"`
					} `json:"api_keys"`
				}
				if err := json.Unmarshal(data, &parsed); err == nil {
					if kw, ok := parsed.APIKeys[keyID]; ok && kw.Secret != "" {
						secret = kw.Secret
					}
				}
			}
		}
	}

	if secret == "" {
		// Try reading local secrets file if present
		if data, err := os.ReadFile("/etc/rgb-api/secrets.json"); err == nil {
			var parsed struct {
				APISecrets map[string]string `json:"api_secrets"`
			}
			if err := json.Unmarshal(data, &parsed); err == nil {
				if s, ok := parsed.APISecrets[keyID]; ok {
					secret = s
				}
			}
		}
	}

	if secret == "" {
		return nil, fmt.Errorf("no API secret found (set ARCOBOCCONOTTO_API_SECRET or run daemon once to create ~/.config/arcobocconotto/secrets.json)")
	}

	return &Config{
		BaseURL: strings.TrimRight(baseURL, "/"),
		KeyID:   keyID,
		Secret:  secret,
	}, nil
}

func CallAPI(cfg *Config, method, path string, body []byte) (int, []byte, error) {
	tsStr := strconvFormatInt(time.Now().Unix())
	nonceBytes := make([]byte, 8)
	_, _ = rand.Read(nonceBytes)
	nonce := hex.EncodeToString(nonceBytes)

	bodyHash := sha512.Sum512(body)
	bodyHex := hex.EncodeToString(bodyHash[:])

	u, err := url.Parse(cfg.BaseURL + path)
	if err != nil {
		return 0, nil, err
	}

	toSign := fmt.Sprintf("%s\n%s\n%s\n%s\n%s", tsStr, nonce, method, u.Path, bodyHex)
	mac := hmac.New(sha512.New, []byte(cfg.Secret))
	mac.Write([]byte(toSign))
	sig := hex.EncodeToString(mac.Sum(nil))

	req, err := http.NewRequest(method, u.String(), bytes.NewReader(body))
	if err != nil {
		return 0, nil, err
	}

	req.Header.Set("X-Api-Key-Id", cfg.KeyID)
	req.Header.Set("X-Timestamp", tsStr)
	req.Header.Set("X-Nonce", nonce)
	req.Header.Set("X-Signature", sig)
	if len(body) > 0 {
		req.Header.Set("Content-Type", "application/json")
	}

	client := &http.Client{Timeout: 10 * time.Second}
	resp, err := client.Do(req)
	if err != nil {
		return 0, nil, err
	}
	defer resp.Body.Close()

	respBody, err := io.ReadAll(resp.Body)
	return resp.StatusCode, respBody, err
}

func strconvFormatInt(i int64) string {
	return fmt.Sprintf("%d", i)
}

func RunCLI(args []string) error {
	if len(args) == 0 {
		PrintUsage()
		return nil
	}

	cmd := args[0]
	cfg, err := LoadConfig()
	if err != nil {
		return err
	}

	switch cmd {
	case "list":
		status, body, err := CallAPI(cfg, "GET", "/api/effects", nil)
		if err != nil {
			return err
		}
		if status != 200 {
			printPrettyJSON(status, body)
			return nil
		}
		var parsed struct {
			Effects []string `json:"effects"`
			Themes  []struct {
				ID          string   `json:"id"`
				Name        string   `json:"name"`
				Category    string   `json:"category"`
				Description string   `json:"description"`
				PaletteHex  []string `json:"palette_hex"`
			} `json:"themes"`
		}
		if err := json.Unmarshal(body, &parsed); err == nil && len(parsed.Themes) > 0 {
			byCat := make(map[string][]struct {
				ID          string   `json:"id"`
				Name        string   `json:"name"`
				Category    string   `json:"category"`
				Description string   `json:"description"`
				PaletteHex  []string `json:"palette_hex"`
			})
			var catOrder []string
			for _, th := range parsed.Themes {
				if len(byCat[th.Category]) == 0 {
					catOrder = append(catOrder, th.Category)
				}
				byCat[th.Category] = append(byCat[th.Category], th)
			}
			fmt.Printf("=== arcobocconotto Themes & Effects (%d total) ===\n\n", len(parsed.Themes))
			for _, cat := range catOrder {
				fmt.Printf("■ %s:\n", cat)
				for _, th := range byCat[cat] {
					colors := strings.Join(th.PaletteHex, " ")
					fmt.Printf("  • %-26s %-32s [%s]\n", th.ID, th.Name, colors)
					if th.Description != "" {
						fmt.Printf("    %s\n", th.Description)
					}
				}
				fmt.Println()
			}
		} else {
			printPrettyJSON(status, body)
		}

	case "status":
		status, body, err := CallAPI(cfg, "GET", "/api/status", nil)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "stop", "off":
		status, body, err := CallAPI(cfg, "POST", "/api/stop", nil)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "resume", "on", "exit-blackout":
		status, body, err := CallAPI(cfg, "POST", "/api/resume", nil)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "blackout", "toggle":
		if len(args) > 1 {
			switch strings.ToLower(args[1]) {
			case "on", "enter", "stop":
				status, body, err := CallAPI(cfg, "POST", "/api/stop", nil)
				if err != nil {
					return err
				}
				printPrettyJSON(status, body)
				return nil
			case "off", "exit", "resume":
				status, body, err := CallAPI(cfg, "POST", "/api/resume", nil)
				if err != nil {
					return err
				}
				printPrettyJSON(status, body)
				return nil
			}
		}
		status, body, err := CallAPI(cfg, "POST", "/api/blackout/toggle", nil)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "start":
		if len(args) < 2 {
			return fmt.Errorf("usage: rgbctl start <effect> [args...]")
		}
		effect := args[1]
		var queryParams []string
		for _, a := range args[2:] {
			queryParams = append(queryParams, "args="+url.QueryEscape(a))
		}
		path := "/api/effect/" + effect
		if len(queryParams) > 0 {
			path += "?" + strings.Join(queryParams, "&")
		}
		status, body, err := CallAPI(cfg, "POST", path, nil)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "notify":
		color := "00F0FF"
		style := "pulse"
		zones := "all"
		duration := "1800"

		for i := 1; i < len(args); i++ {
			switch args[i] {
			case "--color", "-c":
				if i+1 < len(args) {
					color = args[i+1]
					i++
				}
			case "--style", "-s":
				if i+1 < len(args) {
					style = args[i+1]
					i++
				}
			case "--zones", "-z":
				if i+1 < len(args) {
					zones = args[i+1]
					i++
				}
			case "--duration", "-d":
				if i+1 < len(args) {
					duration = args[i+1]
					i++
				}
			default:
				if !strings.HasPrefix(args[i], "-") {
					color = args[i]
				}
			}
		}

		path := fmt.Sprintf("/api/notify?color=%s&style=%s&zones=%s&duration_ms=%s",
			url.QueryEscape(color), url.QueryEscape(style), url.QueryEscape(zones), url.QueryEscape(duration))
		status, body, err := CallAPI(cfg, "POST", path, nil)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "devices":
		if len(args) > 1 && args[1] == "revoke" {
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl devices revoke <device_id>")
			}
			devID := args[2]
			status, body, err := CallAPI(cfg, "DELETE", "/api/devices/"+url.PathEscape(devID), nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}

		status, body, err := CallAPI(cfg, "GET", "/api/devices", nil)
		if err != nil {
			return err
		}
		if status != 200 {
			printPrettyJSON(status, body)
			return nil
		}

		var parsed struct {
			Devices []struct {
				ID         string `json:"id"`
				Name       string `json:"name"`
				Platform   string `json:"platform"`
				AppVersion string `json:"app_version"`
				LastSeen   string `json:"last_seen"`
				LastIP     string `json:"last_ip"`
			} `json:"devices"`
		}
		if err := json.Unmarshal(body, &parsed); err == nil {
			if len(parsed.Devices) == 0 {
				fmt.Println("No mobile / external devices currently paired.")
				return nil
			}
			fmt.Printf("=== Paired Devices (%d total) ===\n\n", len(parsed.Devices))
			fmt.Printf("%-24s %-20s %-16s %-16s %s\n", "DEVICE ID", "NAME", "PLATFORM", "LAST IP", "LAST SEEN")
			fmt.Println(strings.Repeat("-", 90))
			for _, d := range parsed.Devices {
				fmt.Printf("%-24s %-20s %-16s %-16s %s\n", d.ID, d.Name, d.Platform, d.LastIP, d.LastSeen)
			}
		} else {
			printPrettyJSON(status, body)
		}

	case "pair":
		if len(args) > 1 && args[1] == "verify" {
			if len(args) < 4 {
				return fmt.Errorf("usage: rgbctl pair verify <session_id> <code>")
			}
			reqData, _ := json.Marshal(map[string]string{
				"session_id": args[2],
				"code":       args[3],
			})
			status, body, err := CallAPI(cfg, "POST", "/api/pair/verify", reqData)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}

		devName := "Android Client"
		if len(args) > 2 && args[1] == "init" {
			devName = args[2]
		}
		reqData, _ := json.Marshal(map[string]string{
			"device_name": devName,
			"platform":    "Android",
			"app_version": "1.0.0",
		})
		status, body, err := CallAPI(cfg, "POST", "/api/pair/init", reqData)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "weather":
		if len(args) > 1 && args[1] == "alert" {
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl weather alert <event_name> [severity] [color_hex]")
			}
			event := args[2]
			sev := "warning"
			if len(args) > 3 {
				sev = args[3]
			}
			col := "FF0033"
			if len(args) > 4 {
				col = args[4]
			}
			reqData, _ := json.Marshal(map[string]string{
				"event":     event,
				"severity":  sev,
				"color_hex": col,
			})
			status, body, err := CallAPI(cfg, "POST", "/api/weather/alert", reqData)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}

		if len(args) > 1 && args[1] == "clear" {
			status, body, err := CallAPI(cfg, "DELETE", "/api/weather/alert", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}

		status, body, err := CallAPI(cfg, "GET", "/api/weather", nil)
		if err != nil {
			return err
		}
		if status == 200 {
			var parsed struct {
				Location struct {
					City      string  `json:"city"`
					Region    string  `json:"region"`
					Latitude  float64 `json:"latitude"`
					Longitude float64 `json:"longitude"`
				} `json:"location"`
				Current struct {
					TemperatureF       float64 `json:"temperature_f"`
					FeelsLikeF         float64 `json:"feels_like_f"`
					Condition          string  `json:"condition"`
					Humidity           int     `json:"humidity_percent"`
					WindSpeedMph       float64 `json:"wind_speed_mph"`
					CloudCoverHigh     int     `json:"cloud_cover_high"`
					CAPE               float64 `json:"cape_j_kg"`
					DistantStormActive bool    `json:"distant_storm_active"`
					AQI                int     `json:"aqi"`
					KpIndex            float64 `json:"kp_index"`
					IsDay              bool    `json:"is_day"`
				} `json:"current"`
				Celestial struct {
					SunAltitudeDeg   float64 `json:"sun_altitude_deg"`
					SunAzimuthDeg    float64 `json:"sun_azimuth_deg"`
					SolarPhase       string  `json:"solar_phase"`
					IsSunUp          bool    `json:"is_sun_up"`
					MoonAltitudeDeg  float64 `json:"moon_altitude_deg"`
					MoonAzimuthDeg   float64 `json:"moon_azimuth_deg"`
					MoonIllumination float64 `json:"moon_illumination"`
					MoonPhaseName    string  `json:"moon_phase_name"`
					IsMoonUp         bool    `json:"is_moon_up"`
				} `json:"celestial"`
				Optics struct {
					HasSolarHalo22Deg  bool    `json:"has_solar_halo_22deg"`
					HasSunDogsParhelia bool    `json:"has_sundogs_parhelia"`
					HasRainbow42Deg    bool    `json:"has_rainbow_42deg"`
					TurbidityIndex     float64 `json:"turbidity_index"`
				} `json:"optics"`
				Space struct {
					KpIndex          float64 `json:"kp_index"`
					GeomagneticScale string  `json:"geomagnetic_scale"`
					AuroraActive     bool    `json:"aurora_active"`
				} `json:"space_weather"`
				Stormglass struct {
					Morphology string `json:"morphology"`
					Forecast   string `json:"forecast"`
				} `json:"stormglass"`
				ICS struct {
					Code        string `json:"code"`
					Name        string `json:"name"`
					Description string `json:"description"`
				} `json:"ics_flag"`
				Semaphore struct {
					Symbol  string `json:"symbol"`
					Meaning string `json:"meaning"`
				} `json:"semaphore"`
				Alerts []struct {
					Event     string `json:"event"`
					Severity  string `json:"severity"`
					MorseCode string `json:"morse_code"`
				} `json:"alerts"`
			}
			if err := json.Unmarshal(body, &parsed); err == nil && parsed.Current.Condition != "" {
				dayNight := "☀️ Day"
				if !parsed.Current.IsDay {
					dayNight = "🌙 Night"
				}
				fmt.Printf("=== 🌤️ Live Atmospheric Weather, Planetary & Semaphore Systems ===\n\n")
				fmt.Printf("Location:    %s (%.4f, %.4f)\n", parsed.Location.City, parsed.Location.Latitude, parsed.Location.Longitude)
				fmt.Printf("Conditions:  %s (%s)\n", parsed.Current.Condition, dayNight)
				fmt.Printf("Temperature: %.1f°F (Feels like %.1f°F) | Humidity: %d%%\n", parsed.Current.TemperatureF, parsed.Current.FeelsLikeF, parsed.Current.Humidity)
				fmt.Printf("Atmosphere:  Wind: %.1f mph | CAPE: %.0f J/kg | AQI: %d\n", parsed.Current.WindSpeedMph, parsed.Current.CAPE, parsed.Current.AQI)
				if parsed.Current.DistantStormActive {
					fmt.Printf("Horizon:     ⛈️ Distant Mountain Thunderstorm Active (Intra-Cloud Heat Lightning)\n")
				}
				if parsed.Optics.HasSunDogsParhelia {
					fmt.Printf("Photometeor: ☀️ 22° Solar Halo & Parhelia (Sun Dogs) Active\n")
				} else if parsed.Optics.HasRainbow42Deg {
					fmt.Printf("Photometeor: 🌈 42° Primary Rainbow Arc Visible\n")
				}
				fmt.Printf("Space:       🌌 Planetary Kp: %.1f [%s] (Aurora: %v)\n", parsed.Space.KpIndex, parsed.Space.GeomagneticScale, parsed.Space.AuroraActive)
				fmt.Printf("Stormglass:  🧪 FitzRoy Crystallography: %s (%s)\n", parsed.Stormglass.Morphology, parsed.Stormglass.Forecast)
				fmt.Printf("Celestial:   ☀️ Sun: %s (Alt: %.1f°, Az: %.1f°) | 🌙 Moon: %s (%.0f%%, Alt: %.1f°)\n",
					parsed.Celestial.SolarPhase, parsed.Celestial.SunAltitudeDeg, parsed.Celestial.SunAzimuthDeg,
					parsed.Celestial.MoonPhaseName, parsed.Celestial.MoonIllumination, parsed.Celestial.MoonAltitudeDeg)
				fmt.Printf("Nautical ICS:[%s] %s — \"%s\"\n", parsed.ICS.Code, parsed.ICS.Name, parsed.ICS.Description)
				fmt.Printf("Semaphore:   [%s] %s\n", parsed.Semaphore.Symbol, parsed.Semaphore.Meaning)
				if len(parsed.Alerts) > 0 {
					fmt.Printf("\n⚠️ ACTIVE SEVERE WEATHER ALERTS (%d):\n", len(parsed.Alerts))
					for _, a := range parsed.Alerts {
						fmt.Printf("  • [%s] %s (Morse Optical Code: %s)\n", strings.ToUpper(a.Severity), a.Event, a.MorseCode)
					}
				}
				return nil
			}
		}
		printPrettyJSON(status, body)

	case "games", "game", "apps", "app", "roms":
		sub := "list"
		if cmd == "roms" {
			sub = "roms"
		} else if len(args) > 1 {
			sub = strings.ToLower(args[1])
		}
		switch sub {
		case "scan", "rescan":
			status, body, err := CallAPI(cfg, "POST", "/api/games/scan", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil

		case "preview", "test", "activate":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl games preview <id_or_title> [--gen]")
			}
			reqData, _ := json.Marshal(map[string]interface{}{
				"id":               args[2],
				"name":             args[2],
				"force_generative": len(args) > 3 && args[3] == "--gen",
			})
			status, body, err := CallAPI(cfg, "POST", "/api/games/preview", reqData)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil

		case "roms":
			q := url.Values{}
			q.Set("limit", "80")
			for i := 1; i < len(args); i++ {
				a := args[i]
				if a == "roms" {
					continue
				}
				switch strings.ToLower(a) {
				case "--system", "-s":
					if i+1 < len(args) {
						q.Set("system", args[i+1])
						i++
					}
				case "--search", "-q":
					if i+1 < len(args) {
						q.Set("q", args[i+1])
						i++
					}
				case "--limit", "-n":
					if i+1 < len(args) {
						q.Set("limit", args[i+1])
						i++
					}
				default:
					if !strings.HasPrefix(a, "-") && q.Get("q") == "" {
						q.Set("q", a)
					}
				}
			}
			status, body, err := CallAPI(cfg, "GET", "/api/roms?"+q.Encode(), nil)
			if err != nil {
				return err
			}
			if status == 200 {
				var parsed struct {
					Total int `json:"total"`
					Roms  []struct {
						ID         string `json:"id"`
						Name       string `json:"name"`
						System     string `json:"system"`
						SystemName string `json:"system_name"`
						GenTheme   struct {
							Archetype  string    `json:"archetype"`
							AmbientHex [4]string `json:"ambient_hex"`
						} `json:"generative_theme"`
					} `json:"roms"`
				}
				if json.Unmarshal(body, &parsed) == nil {
					fmt.Printf("=== ES-DE / RetroArch ROMs (%d matched, showing %d) ===\n", parsed.Total, len(parsed.Roms))
					fmt.Printf("%-12s %-38s %-30s %s\n", "SYSTEM", "TITLE", "GENERATIVE ARCHETYPE", "SWATCHES")
					fmt.Println(strings.Repeat("-", 120))
					for _, r := range parsed.Roms {
						name := r.Name
						if len(name) > 36 {
							name = name[:35] + "..."
						}
						arch := r.GenTheme.Archetype
						if len(arch) > 28 {
							arch = arch[:27] + "..."
						}
						fmt.Printf("%-12s %-38s %-30s %s\n", r.System, name, arch, strings.Join(r.GenTheme.AmbientHex[:], " "))
					}
					return nil
				}
			}
			printPrettyJSON(status, body)
			return nil

		case "set", "profile":
			if len(args) < 4 {
				return fmt.Errorf("usage: rgbctl games set <game_or_app_id> <effect_id> [--name \"Title\"] [--platform app]")
			}
			gameID := args[2]
			effID := args[3]
			payload := map[string]interface{}{
				"id":      gameID,
				"effect":  effID,
				"enabled": true,
			}
			for i := 4; i < len(args); i++ {
				switch args[i] {
				case "--name", "-n":
					if i+1 < len(args) {
						payload["name"] = args[i+1]
						i++
					}
				case "--platform", "-p":
					if i+1 < len(args) {
						payload["platform"] = args[i+1]
						i++
					}
				case "--disable":
					payload["enabled"] = false
				case "--enable":
					payload["enabled"] = true
				}
			}
			reqData, _ := json.Marshal(payload)
			status, body, err := CallAPI(cfg, "POST", "/api/games/profile", reqData)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil

		case "delete", "remove", "rm":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl games delete <id>")
			}
			status, body, err := CallAPI(cfg, "DELETE", "/api/games/profile/"+url.PathEscape(args[2]), nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil

		case "auto":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl games auto <on|off>")
			}
			val := strings.ToLower(args[2])
			enabled := val == "on" || val == "true" || val == "1" || val == "enable"
			reqData, _ := json.Marshal(map[string]interface{}{
				"auto_game_mode": enabled,
			})
			status, body, err := CallAPI(cfg, "POST", "/api/games/settings", reqData)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil

		case "app-mode", "appmode":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl apps app-mode <waves|full|off>")
			}
			style := strings.ToLower(args[2])
			reqData, _ := json.Marshal(map[string]interface{}{
				"app_switch_style": style,
				"auto_app_mode":    style != "off",
			})
			status, body, err := CallAPI(cfg, "POST", "/api/games/settings", reqData)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil

		default:
			q := url.Values{}
			if cmd == "apps" || cmd == "app" {
				q.Set("kind", "app")
			}
			for i := 1; i < len(args); i++ {
				switch strings.ToLower(args[i]) {
				case "--kind", "-k":
					if i+1 < len(args) {
						q.Set("kind", args[i+1])
						i++
					}
				case "--category", "-c":
					if i+1 < len(args) {
						q.Set("category", args[i+1])
						i++
					}
				case "--installed":
					q.Set("installed", "true")
				case "--universal":
					q.Set("installed", "false")
				case "--search", "-q":
					if i+1 < len(args) {
						q.Set("q", args[i+1])
						i++
					}
				}
			}
			status, body, err := CallAPI(cfg, "GET", "/api/games?"+q.Encode(), nil)
			if err != nil {
				return err
			}
			if status == 200 {
				var parsed struct {
					AutoGameMode   bool   `json:"auto_game_mode"`
					AutoAppMode    bool   `json:"auto_app_mode"`
					AppSwitchStyle string `json:"app_switch_style"`
					AutoRestore    bool   `json:"auto_restore"`
					Active         struct {
						Running         bool   `json:"running"`
						GameID          string `json:"game_id"`
						GameName        string `json:"game_name"`
						Platform        string `json:"platform"`
						EmulatorName    string `json:"emulator_name"`
						ActiveEffect    string `json:"active_effect"`
						AppRunning      bool   `json:"app_running"`
						AppName         string `json:"app_name"`
						AppCategory     string `json:"app_category"`
						GenerativeTheme struct {
							Archetype  string    `json:"archetype"`
							AmbientHex [4]string `json:"ambient_hex"`
						} `json:"generative_theme"`
					} `json:"active"`
					Stats struct {
						TotalProfiles     int `json:"total_profiles"`
						InstalledProfiles int `json:"installed_profiles"`
						TotalROMs         int `json:"total_roms"`
					} `json:"stats"`
					Profiles []struct {
						ID              string `json:"id"`
						Name            string `json:"name"`
						Kind            string `json:"kind"`
						Category        string `json:"category"`
						Platform        string `json:"platform"`
						Source          string `json:"source"`
						Installed       bool   `json:"installed"`
						ROMCount        int    `json:"rom_count"`
						Effect          string `json:"effect"`
						GenerativeTheme struct {
							Archetype  string    `json:"archetype"`
							AmbientHex [4]string `json:"ambient_hex"`
						} `json:"generative_theme"`
					} `json:"profiles"`
				}
				if err := json.Unmarshal(body, &parsed); err == nil {
					fmt.Printf("=== Per-Game, App & Emulator Bespoke Themes (%d shown | %d Installed / %d Total | %d ES-DE & RetroArch ROMs) ===\n",
						len(parsed.Profiles), parsed.Stats.InstalledProfiles, parsed.Stats.TotalProfiles, parsed.Stats.TotalROMs)
					fmt.Printf("Auto-Games: %v | Auto-Apps: %s | Auto-Restore: %v\n",
						parsed.AutoGameMode, parsed.AppSwitchStyle, parsed.AutoRestore)
					if parsed.Active.Running {
						fmt.Printf("ACTIVE GAME: %s [%s] (%s) -> %s (%s)\n",
							parsed.Active.GameName, parsed.Active.Platform, parsed.Active.EmulatorName,
							parsed.Active.ActiveEffect, parsed.Active.GenerativeTheme.Archetype)
					} else if parsed.Active.AppRunning {
						fmt.Printf("ACTIVE APP FOCUS: %s [%s] -> %s (%s)\n",
							parsed.Active.AppName, parsed.Active.AppCategory,
							parsed.Active.GenerativeTheme.Archetype, strings.Join(parsed.Active.GenerativeTheme.AmbientHex[:], " "))
					} else {
						fmt.Printf("Active Focus: Idle\n")
					}
					fmt.Println()
					fmt.Printf("%-6s %-26s %-10s %-18s %-28s %-11s %s\n", "KIND", "NAME", "PLATFORM", "CATEGORY", "BESPOKE ARCHETYPE", "STATUS", "SWATCHES")
					fmt.Println(strings.Repeat("-", 142))
					for _, p := range parsed.Profiles {
						st := "catalog"
						if p.Installed {
							st = "installed"
						}
						if p.ROMCount > 0 {
							st = fmt.Sprintf("%d roms", p.ROMCount)
						}
						name := p.Name
						if len(name) > 24 {
							name = name[:23] + "..."
						}
						arch := p.GenerativeTheme.Archetype
						if len(arch) > 26 {
							arch = arch[:25] + "..."
						}
						cat := p.Category
						if len(cat) > 16 {
							cat = cat[:15] + "..."
						}
						fmt.Printf("%-6s %-26s %-10s %-18s %-28s %-11s %s\n",
							strings.ToUpper(p.Kind), name, p.Platform, cat, arch, st, strings.Join(p.GenerativeTheme.AmbientHex[:], " "))
					}
					return nil
				}
			}
			printPrettyJSON(status, body)
		}

	case "tray":
		sub := "start"
		if len(args) > 1 {
			sub = args[1]
		}
		switch sub {
		case "status":
			status, body, err := CallAPI(cfg, "GET", "/api/tray/status", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
		case "stop":
			_ = exec.Command("systemctl", "--user", "stop", "rgb-tray.service").Run()
			_ = exec.Command("pkill", "-f", "rgb-tray").Run()
			fmt.Println("Stopped rgb-tray.")
		case "start", "restart":
			if sub == "restart" {
				if err := exec.Command("systemctl", "--user", "restart", "rgb-tray.service").Run(); err == nil {
					fmt.Println("Restarted rgb-tray.service via systemd.")
					return nil
				}
			}
			status, body, err := CallAPI(cfg, "POST", "/api/tray/start", nil)
			if err == nil && status == 200 {
				printPrettyJSON(status, body)
				return nil
			}
			if err := exec.Command("systemctl", "--user", "start", "rgb-tray.service").Run(); err == nil {
				fmt.Println("Started rgb-tray.service via systemd.")
				return nil
			}
			trayCmd := exec.Command("rgb-tray")
			if err := trayCmd.Start(); err != nil {
				return fmt.Errorf("failed to launch rgb-tray: %w", err)
			}
			_ = trayCmd.Process.Release()
			fmt.Println("Launched rgb-tray in background.")
		default:
			return fmt.Errorf("usage: rgbctl tray [start|restart|stop|status]")
		}

	case "areas":
		status, body, err := CallAPI(cfg, "GET", "/api/areas", nil)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "brightness", "bright":
		if len(args) == 1 || args[1] == "status" {
			status, body, err := CallAPI(cfg, "GET", "/api/brightness", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}
		payload := make(map[string]interface{})
		var positionalInts []int
		for i := 1; i < len(args); i++ {
			arg := strings.ToLower(strings.TrimSuffix(args[i], "%"))
			switch arg {
			case "--min", "-min", "min":
				if i+1 < len(args) {
					var v int
					_, _ = fmt.Sscanf(strings.TrimSuffix(args[i+1], "%"), "%d", &v)
					payload["min_pct"] = v
					i++
				}
			case "--max", "-max", "max_pct":
				if i+1 < len(args) {
					var v int
					_, _ = fmt.Sscanf(strings.TrimSuffix(args[i+1], "%"), "%d", &v)
					payload["max_pct"] = v
					i++
				}
			case "--sleep-dim", "-sleep-dim", "sleep-dim", "sleep_dim", "sleep":
				if i+1 < len(args) {
					nextArg := strings.ToLower(strings.TrimSuffix(args[i+1], "%"))
					if nextArg == "off" || nextArg == "disable" || nextArg == "disabled" || nextArg == "never" {
						payload["sleep_enabled"] = false
					} else if nextArg == "on" || nextArg == "enable" || nextArg == "enabled" {
						payload["sleep_enabled"] = true
					} else {
						var v int
						if n, _ := fmt.Sscanf(nextArg, "%d", &v); n == 1 {
							payload["sleep_dim_pct"] = v
							payload["sleep_enabled"] = true
						}
					}
					i++
				}
			case "--sleep-timeout", "-sleep-timeout", "sleep-timeout", "sleep_timeout", "timeout":
				if i+1 < len(args) {
					nextArg := strings.ToLower(strings.TrimSuffix(args[i+1], "s"))
					if nextArg == "off" || nextArg == "never" || nextArg == "0" {
						payload["sleep_enabled"] = false
						payload["sleep_timeout_sec"] = 0
					} else {
						var v int
						if n, _ := fmt.Sscanf(nextArg, "%d", &v); n == 1 {
							payload["sleep_timeout_sec"] = v
							payload["sleep_enabled"] = v > 0
						}
					}
					i++
				}
			case "--sleep-fade", "-sleep-fade", "sleep-fade", "sleep_fade", "fade":
				if i+1 < len(args) {
					var v int
					if n, _ := fmt.Sscanf(strings.TrimSuffix(args[i+1], "ms"), "%d", &v); n == 1 {
						payload["sleep_fade_ms"] = v
					}
					i++
				}
			case "max", "full", "lock_100", "high", "vibrant", "default", "dynamic", "full_range", "reactive_dark", "dark_base", "balanced", "medium", "dim", "night", "low":
				payload["preset"] = arg
			default:
				if strings.Contains(arg, "-") && !strings.HasPrefix(arg, "-") {
					var minV, maxV int
					if n, _ := fmt.Sscanf(arg, "%d-%d", &minV, &maxV); n == 2 {
						payload["min_pct"] = minV
						payload["max_pct"] = maxV
						continue
					}
				}
				var v int
				if n, _ := fmt.Sscanf(arg, "%d", &v); n == 1 {
					positionalInts = append(positionalInts, v)
				}
			}
		}
		if len(positionalInts) == 1 && payload["min_pct"] == nil && payload["max_pct"] == nil {
			payload["max_pct"] = positionalInts[0]
		} else if len(positionalInts) >= 2 {
			payload["min_pct"] = positionalInts[0]
			payload["max_pct"] = positionalInts[1]
		}
		reqBytes, _ := json.Marshal(payload)
		status, body, err := CallAPI(cfg, "POST", "/api/brightness", reqBytes)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "exhaust":
		if len(args) == 1 || args[1] == "status" {
			status, body, err := CallAPI(cfg, "GET", "/api/exhaust", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}
		sub := strings.ToLower(args[1])
		payload := make(map[string]interface{})
		switch sub {
		case "temp_mean", "mean", "temp_cpu", "cpu", "temp_gpu", "gpu", "temp_max", "max",
			"exhaust_afterburner", "afterburner", "exhaust_scanner", "scanner",
			"exhaust_wave", "wave", "exhaust_breathe", "breathe", "exhaust_cycle", "cycle",
			"sync_keyboard", "sync", "off":
			modeMap := map[string]string{
				"mean":        "temp_mean",
				"cpu":         "temp_cpu",
				"gpu":         "temp_gpu",
				"max":         "temp_max",
				"afterburner": "exhaust_afterburner",
				"scanner":     "exhaust_scanner",
				"wave":        "exhaust_wave",
				"breathe":     "exhaust_breathe",
				"cycle":       "exhaust_cycle",
				"sync":        "sync_keyboard",
			}
			if mapped, ok := modeMap[sub]; ok {
				sub = mapped
			}
			payload["mode"] = sub
			if len(args) > 2 {
				payload["color_name"] = args[2]
			}
		case "static", "color":
			payload["mode"] = "static"
			if len(args) > 2 {
				payload["color_name"] = args[2]
			}
		case "brightness", "bright":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl exhaust brightness <25|50|75|100>")
			}
			var bVal int
			_, _ = fmt.Sscanf(args[2], "%d", &bVal)
			payload["brightness"] = bVal
		case "speed":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl exhaust speed <1|2|3|4>")
			}
			var sVal int
			_, _ = fmt.Sscanf(args[2], "%d", &sVal)
			payload["speed"] = sVal
		default:
			// Treat as color name if valid
			payload["mode"] = "static"
			payload["color_name"] = sub
		}
		reqBytes, _ := json.Marshal(payload)
		status, body, err := CallAPI(cfg, "POST", "/api/exhaust", reqBytes)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "controller", "8bitdo", "gamepad":
		if len(args) == 1 || args[1] == "status" {
			status, body, err := CallAPI(cfg, "GET", "/api/controller", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}
		payload := make(map[string]interface{})
		for i := 1; i < len(args); i++ {
			arg := strings.ToLower(strings.TrimSuffix(args[i], "%"))
			switch arg {
			case "overlay", "dedicated", "wake_only", "off":
				payload["influence_mode"] = arg
			case "hud":
				payload["influence_mode"] = "dedicated"
			case "sync_rig", "sync", "fire_ring", "hotwheel", "tracing", "dynamic", "ring", "single", "led_off":
				modeMap := map[string]string{
					"sync":     "sync_rig",
					"hotwheel": "fire_ring",
					"dynamic":  "tracing",
					"single":   "ring",
					"led_off":  "off",
				}
				if m, ok := modeMap[arg]; ok {
					arg = m
				}
				payload["led_mode"] = arg
			case "--color", "-color", "color":
				if i+1 < len(args) {
					payload["led_color_name"] = strings.ToLower(args[i+1])
					i++
				}
			case "--intensity", "-intensity", "intensity":
				if i+1 < len(args) {
					var v int
					if n, _ := fmt.Sscanf(strings.TrimSuffix(args[i+1], "%"), "%d", &v); n == 1 {
						payload["influence_pct"] = v
					}
					i++
				}
			case "--speed", "-speed", "speed":
				if i+1 < len(args) {
					var v int
					if n, _ := fmt.Sscanf(args[i+1], "%d", &v); n == 1 {
						payload["led_speed"] = v
					}
					i++
				}
			case "--wake", "wake":
				if i+1 < len(args) {
					next := strings.ToLower(args[i+1])
					payload["wake_on_input"] = next == "on" || next == "true" || next == "1"
					i++
				}
			case "--exhaust-boost", "exhaust-boost":
				if i+1 < len(args) {
					next := strings.ToLower(args[i+1])
					payload["exhaust_boost"] = next == "on" || next == "true" || next == "1"
					i++
				}
			case "--game", "-game", "game":
				if i+1 < len(args) {
					payload["game_id"] = args[i+1]
					payload["game_name"] = args[i+1]
					i++
				}
			case "--fire", "-fire", "fire", "wave", "pulse":
				if i+1 < len(args) {
					payload["fire_event"] = args[i+1]
					i++
				}
			default:
				var v int
				if n, _ := fmt.Sscanf(arg, "%d", &v); n == 1 {
					payload["influence_pct"] = v
				} else {
					payload["led_color_name"] = arg
				}
			}
		}
		reqBytes, _ := json.Marshal(payload)
		status, body, err := CallAPI(cfg, "POST", "/api/controller", reqBytes)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "copilot":
		if len(args) == 1 || args[1] == "status" {
			status, body, err := CallAPI(cfg, "GET", "/api/copilot", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}
		sub := strings.ToLower(args[1])
		payload := make(map[string]interface{})
		switch sub {
		case "auto":
			payload["controller_mode"] = "auto"
			payload["color_scheme_mode"] = "auto"
		case "service", "copilot_service", "wheel_service":
			payload["controller_mode"] = "copilot_service"
		case "stalwart", "oki":
			payload["controller_mode"] = "stalwart"
		case "prism":
			payload["color_scheme_mode"] = "prism"
		case "wheel", "show_wheel", "open":
			payload["service_action"] = "show_wheel"
		case "close_wheel", "close":
			payload["service_action"] = "close_wheel"
		case "cycle":
			payload["service_action"] = "cycle"
		case "gemini", "0":
			payload["service_action"] = "select:0"
		case "antigravity", "1":
			payload["service_action"] = "select:1"
		case "ide", "2":
			payload["service_action"] = "select:2"
		case "launch":
			idx := "0"
			if len(args) > 2 {
				idx = args[2]
			}
			payload["service_action"] = "launch:" + idx
		case "on":
			payload["chat_enabled"] = true
		case "off":
			payload["chat_enabled"] = false
		default:
			payload["color_scheme_mode"] = "custom"
			payload["color"] = sub
		}
		reqBytes, _ := json.Marshal(payload)
		status, body, err := CallAPI(cfg, "POST", "/api/copilot", reqBytes)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	case "music", "audio", "spotify":
		if len(args) < 2 || args[1] == "status" {
			status, body, err := CallAPI(cfg, "GET", "/api/music/status", nil)
			if err != nil {
				return err
			}
			printPrettyJSON(status, body)
			return nil
		}
		payload := map[string]interface{}{}
		sub := strings.ToLower(args[1])
		switch sub {
		case "source", "src":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl music source <auto|loopback|room_mic|line_in|spotify_connect>")
			}
			payload["capture_source"] = strings.ToLower(args[2])
		case "device", "dev":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl music device <device_name_or_empty>")
			}
			val := strings.Join(args[2:], " ")
			if strings.EqualFold(val, "default") || strings.EqualFold(val, "none") {
				val = ""
			}
			payload["preferred_device_name"] = val
		case "sensitivity", "sens":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl music sensitivity <0.4..3.0>")
			}
			v, err := strconv.ParseFloat(args[2], 64)
			if err != nil {
				return err
			}
			payload["sensitivity"] = v
		case "beat", "beat_boost":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl music beat <0.5..2.5>")
			}
			v, err := strconv.ParseFloat(args[2], 64)
			if err != nil {
				return err
			}
			payload["beat_boost"] = v
		case "gate", "noise_gate":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl music gate <0.0..0.2>")
			}
			v, err := strconv.ParseFloat(args[2], 64)
			if err != nil {
				return err
			}
			payload["room_noise_gate"] = v
		case "auto":
			if len(args) < 3 {
				payload["capture_source"] = "auto"
			} else if strings.EqualFold(args[2], "on") || strings.EqualFold(args[2], "true") || strings.EqualFold(args[2], "off") || strings.EqualFold(args[2], "false") {
				payload["auto_music_mode"] = strings.EqualFold(args[2], "on") || strings.EqualFold(args[2], "true")
			} else {
				payload["capture_source"] = "auto"
			}
		case "trigger":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl music trigger <play|open>")
			}
			payload["trigger_mode"] = strings.ToLower(args[2])
		case "theme":
			if len(args) < 3 {
				return fmt.Errorf("usage: rgbctl music theme <music_effect_id>")
			}
			payload["selected_theme"] = strings.ToLower(args[2])
		case "loopback", "room_mic", "line_in", "spotify_connect":
			payload["capture_source"] = sub
		default:
			return fmt.Errorf("unknown music command: %s (use status, source, device, sensitivity, beat, gate, auto, trigger, theme)", sub)
		}
		reqBytes, _ := json.Marshal(payload)
		status, body, err := CallAPI(cfg, "POST", "/api/music/config", reqBytes)
		if err != nil {
			return err
		}
		printPrettyJSON(status, body)

	default:
		return fmt.Errorf("unknown command: %s (use start, stop, resume, blackout, list, status, music, brightness, areas, exhaust, copilot, games, tray, notify, devices, pair, weather)", cmd)
	}

	return nil
}

func printPrettyJSON(status int, body []byte) {
	var val interface{}
	if err := json.Unmarshal(body, &val); err == nil {
		pretty, _ := json.MarshalIndent(val, "", "  ")
		fmt.Println(string(pretty))
	} else {
		fmt.Println(string(body))
	}
}

func PrintUsage() {
	fmt.Print(`arcobocconotto RGB Controller

Usage:
  arcobocconotto server                          Start RGB daemon and HTTP API server
  arcobocconotto tray                            Start desktop system tray app
  rgbctl tray [start|restart|stop|status]        Start, restart, stop, or check the desktop tray app
  rgbctl list                                    List available lighting effects & themes
  rgbctl status                                  Show currently active effect, brightness, exhaust, game & tray status
  rgbctl music [status|source <mode>|sens <v>]   Show live audio FFT/Spotify Connect state or switch source (auto|loopback|room_mic|line_in|spotify_connect)
  rgbctl brightness [<min%> <max%> | <preset>]   Get or set Keyboard RGB Brightness & Range (e.g. 65 100, 0-100, max, vibrant, dim)
  rgbctl areas                                   Show independent status of Keyboard Matrix & Rear Exhaust Ports
  rgbctl exhaust [mode|color|brightness|speed]   Configure Rear Exhaust Port LED strips (e.g. temp_mean, scanner, static cyan)
  rgbctl start <effect> [args...]                Start a keyboard lighting effect
  rgbctl stop                                    Stop running effect and enter Blackout mode
  rgbctl resume                                  Exit Blackout mode and restore the previous lighting effect
  rgbctl blackout [toggle|on|off]                Toggle Blackout mode (or explicitly enter/exit Blackout)
  rgbctl games [list]                            List discovered games, retro platforms & profiles
  rgbctl games scan                              Rescan Steam, Lutris, Heroic, ScummVM & Desktop games
  rgbctl games set <game_id> <effect>            Assign a lighting profile to a specific game
  rgbctl games delete <game_id>                  Remove a custom game profile
  rgbctl games auto <on|off>                     Enable or disable automatic per-game profile switching
  rgbctl notify [options]                        Trigger an RGB notification flash
  rgbctl weather                                 Display live weather, sky state & semaphore aspect
  rgbctl weather alert <event> [sev]             Trigger a severe weather alert & optical flash
  rgbctl weather clear                           Clear active severe weather alerts
  rgbctl devices                                 List all paired mobile & external devices
  rgbctl devices revoke <device_id>              Revoke a paired device
  rgbctl pair init [device_name]                 Initiate network pairing session
  rgbctl pair verify <session_id> <code>         Confirm and finalize pairing

Notify Options:
  -c, --color <hex>      RGB color (e.g. FF0055, 00F0FF, red, purple)
  -s, --style <name>     Flash style (pulse, double_strobe, triple_flash, solid, comet, rainbow)
  -z, --zones <targets>  Hardware target (all, fans, ram, mouse, mobo, keyboard, fans+ram)
  -d, --duration <ms>    Flash duration in milliseconds (default 1800)
`)
}
