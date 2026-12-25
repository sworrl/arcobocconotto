package server

import (
	"embed"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"syscall"
	"time"

	"arcobocconotto/pkg/effects"
	"arcobocconotto/pkg/games"
	"arcobocconotto/pkg/openrgb"
	"arcobocconotto/pkg/pairing"
	"arcobocconotto/pkg/redragon"
	"arcobocconotto/pkg/weather"
)

//go:embed static/*
var staticFS embed.FS

type Server struct {
	auth    *AuthManager
	engine  *effects.Engine
	pairing *pairing.PairingManager
	weather *weather.Manager
	games   *games.Manager
	wsHub   *WSHub
	mux     *http.ServeMux
}

func NewServer(auth *AuthManager, engine *effects.Engine, pm *pairing.PairingManager, wm *weather.Manager, gm *games.Manager) *Server {
	s := &Server{
		auth:    auth,
		engine:  engine,
		pairing: pm,
		weather: wm,
		games:   gm,
		mux:     http.NewServeMux(),
	}
	s.wsHub = NewWSHub(s)
	s.routes()
	return s
}

func (s *Server) routes() {
	// Web UI
	s.mux.HandleFunc("GET /login", s.handleLoginPage)
	s.mux.HandleFunc("POST /login", s.handleLoginSubmit)
	s.mux.HandleFunc("GET /logout", s.handleLogout)
	s.mux.HandleFunc("GET /", s.handleIndex)

	// API Endpoints
	s.mux.HandleFunc("GET /api/effects", s.requireAuth(s.handleListEffects))
	s.mux.HandleFunc("GET /api/status", s.requireAuth(s.handleStatus))
	s.mux.HandleFunc("POST /api/effect/{name}", s.requireAuth(s.handleStartEffect))
	s.mux.HandleFunc("POST /api/notify", s.requireAuth(s.handleNotify))
	s.mux.HandleFunc("POST /api/stop", s.requireAuth(s.handleStop))
	s.mux.HandleFunc("POST /api/resume", s.requireAuth(s.handleResume))
	s.mux.HandleFunc("POST /api/blackout/toggle", s.requireAuth(s.handleToggleBlackout))
	s.mux.HandleFunc("POST /api/direct", s.requireAuth(s.handleDirectPush))
	s.mux.HandleFunc("POST /api/audio", s.requireAuth(s.handleAudioPush))

	// Fleet & Dynamic Hardware Zones Endpoints
	s.mux.HandleFunc("GET /api/fleet/zones", s.requireAuth(s.handleGetZones))
	s.mux.HandleFunc("GET /api/zones", s.requireAuth(s.handleGetZones))
	s.mux.HandleFunc("POST /api/zone/{index}/color", s.requireAuth(s.handleSetZoneColor))

	// Music, Audio Capture & Spotify Connect Endpoints
	s.mux.HandleFunc("POST /api/music/track", s.requireAuth(s.handleTrackPush))
	s.mux.HandleFunc("GET /api/music/track", s.requireAuth(s.handleTrackGet))
	s.mux.HandleFunc("POST /api/music/palette", s.requireAuth(s.handlePalettePush))
	s.mux.HandleFunc("GET /api/music/status", s.requireAuth(s.handleMusicStatusGet))
	s.mux.HandleFunc("GET /api/music/config", s.requireAuth(s.handleMusicStatusGet))
	s.mux.HandleFunc("POST /api/music/config", s.requireAuth(s.handleMusicConfigPost))

	effects.SetOnMediaTrackChanged(func(tm effects.TrackMetadata) {
		if s.wsHub != nil {
			s.wsHub.BroadcastTrackChanged(tm)
		}
	})

	// Live Atmospheric Weather & Severe Alert Endpoints
	s.mux.HandleFunc("GET /api/weather", s.requireAuth(s.handleWeatherGet))
	s.mux.HandleFunc("POST /api/weather", s.requireAuth(s.handleWeatherPush))
	s.mux.HandleFunc("POST /api/weather/config", s.requireAuth(s.handleWeatherConfig))
	s.mux.HandleFunc("POST /api/weather/alert", s.requireAuth(s.handleWeatherAlertAdd))
	s.mux.HandleFunc("DELETE /api/weather/alert", s.requireAuth(s.handleWeatherAlertClear))

	// Game, App, Emulator & ES-DE/RetroArch Per-Title Profile Endpoints
	s.mux.HandleFunc("GET /api/games", s.requireAuth(s.handleGamesGet))
	s.mux.HandleFunc("GET /api/apps", s.requireAuth(s.handleGamesGet))
	s.mux.HandleFunc("GET /api/roms", s.requireAuth(s.handleRomsSearch))
	s.mux.HandleFunc("POST /api/games/profile", s.requireAuth(s.handleGamesUpsertProfile))
	s.mux.HandleFunc("POST /api/apps/profile", s.requireAuth(s.handleGamesUpsertProfile))
	s.mux.HandleFunc("DELETE /api/games/profile/{id}", s.requireAuth(s.handleGamesDeleteProfile))
	s.mux.HandleFunc("POST /api/games/settings", s.requireAuth(s.handleGamesSettings))
	s.mux.HandleFunc("POST /api/apps/settings", s.requireAuth(s.handleGamesSettings))
	s.mux.HandleFunc("POST /api/games/scan", s.requireAuth(s.handleGamesScan))
	s.mux.HandleFunc("POST /api/apps/scan", s.requireAuth(s.handleGamesScan))
	s.mux.HandleFunc("POST /api/games/preview", s.requireAuth(s.handleGamesPreview))
	s.mux.HandleFunc("POST /api/apps/preview", s.requireAuth(s.handleGamesPreview))

	// Tray Process Status & Start Endpoints
	s.mux.HandleFunc("GET /api/tray/status", s.requireAuth(s.handleTrayStatus))
	s.mux.HandleFunc("POST /api/tray/start", s.requireAuth(s.handleTrayStart))

	// Copilot Key LED & Local Chat Control Endpoints
	s.mux.HandleFunc("GET /api/copilot", s.requireAuth(s.handleCopilotGet))
	s.mux.HandleFunc("POST /api/copilot", s.requireAuth(s.handleCopilotSet))

	// Hardware Areas & Rear Exhaust Port LED Strips (048d:8911) Endpoints
	s.mux.HandleFunc("GET /api/exhaust", s.requireAuth(s.handleExhaustGet))
	s.mux.HandleFunc("POST /api/exhaust", s.requireAuth(s.handleExhaustSet))
	s.mux.HandleFunc("GET /api/brightness", s.requireAuth(s.handleBrightnessGet))
	s.mux.HandleFunc("POST /api/brightness", s.requireAuth(s.handleBrightnessSet))
	s.mux.HandleFunc("GET /api/controller", s.requireAuth(s.handleControllerGet))
	s.mux.HandleFunc("POST /api/controller", s.requireAuth(s.handleControllerSet))
	s.mux.HandleFunc("GET /api/areas", s.requireAuth(s.handleAreasGet))
	s.mux.HandleFunc("POST /api/areas", s.requireAuth(s.handleExhaustSet))

	// Mobile Pairing & Device Management Endpoints
	s.mux.HandleFunc("POST /api/pair/init", s.handlePairInit)
	s.mux.HandleFunc("POST /api/pair/verify", s.handlePairVerify)
	s.mux.HandleFunc("GET /api/devices", s.requireAuth(s.handleListDevices))
	s.mux.HandleFunc("DELETE /api/devices/{id}", s.requireAuth(s.handleRevokeDevice))
	s.mux.HandleFunc("POST /api/devices/{id}/rename", s.requireAuth(s.handleRenameDevice))

	// 2-Way WebSocket Endpoint
	s.mux.HandleFunc("GET /ws", s.wsHub.HandleWebSocket)
}

func (s *Server) ServeHTTP(w http.ResponseWriter, r *http.Request) {
	s.mux.ServeHTTP(w, r)
}

func (s *Server) requireAuth(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		// 1. Check browser session cookie
		if cookie, err := r.Cookie("rgb_session"); err == nil && cookie != nil {
			if s.auth.VerifySessionToken(cookie.Value) {
				next(w, r)
				return
			}
		}

		// 2. Check Paired Device Bearer Token: Authorization: Bearer <token>
		authHeader := r.Header.Get("Authorization")
		if strings.HasPrefix(authHeader, "Bearer ") {
			token := strings.TrimPrefix(authHeader, "Bearer ")
			ip := r.RemoteAddr
			if fwd := r.Header.Get("X-Forwarded-For"); fwd != "" {
				ip = strings.Split(fwd, ",")[0]
			}
			if s.pairing != nil {
				if _, ok := s.pairing.ValidateAuthToken(token, ip); ok {
					next(w, r)
					return
				}
			}
		}

		// 3. Check HMAC signature
		var body []byte
		if r.Body != nil {
			body, _ = io.ReadAll(r.Body)
			r.Body = io.NopCloser(strings.NewReader(string(body)))
		}

		if s.auth.VerifyHMAC(r, body) {
			next(w, r)
			return
		}

		http.Error(w, `{"error":"unauthorized"}`, http.StatusUnauthorized)
	}
}

func (s *Server) handleLoginPage(w http.ResponseWriter, r *http.Request) {
	data, err := staticFS.ReadFile("static/login.html")
	if err != nil {
		http.Error(w, "login page not found", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	_, _ = w.Write(data)
}

func (s *Server) handleLoginSubmit(w http.ResponseWriter, r *http.Request) {
	_ = r.ParseForm()
	user := r.FormValue("username")
	pass := r.FormValue("password")

	if !s.auth.VerifyPassword(user, pass) {
		w.Header().Set("Content-Type", "text/html; charset=utf-8")
		w.WriteHeader(http.StatusUnauthorized)
		_, _ = w.Write([]byte("Invalid credentials. <a href='/login'>Try again</a>"))
		return
	}

	token := s.auth.CreateSessionToken(user)
	isHTTPS := r.TLS != nil || strings.EqualFold(r.Header.Get("X-Forwarded-Proto"), "https")
	http.SetCookie(w, &http.Cookie{
		Name:     "rgb_session",
		Value:    token,
		Path:     "/",
		MaxAge:   86400 * 7,
		HttpOnly: true,
		Secure:   isHTTPS,
		SameSite: http.SameSiteLaxMode,
	})
	http.Redirect(w, r, "/", http.StatusFound)
}

func (s *Server) handleLogout(w http.ResponseWriter, r *http.Request) {
	isHTTPS := r.TLS != nil || strings.EqualFold(r.Header.Get("X-Forwarded-Proto"), "https")
	http.SetCookie(w, &http.Cookie{
		Name:     "rgb_session",
		Value:    "",
		Path:     "/",
		MaxAge:   -1,
		HttpOnly: true,
		Secure:   isHTTPS,
		SameSite: http.SameSiteLaxMode,
	})
	http.Redirect(w, r, "/login", http.StatusFound)
}

func (s *Server) handleIndex(w http.ResponseWriter, r *http.Request) {
	cookie, err := r.Cookie("rgb_session")
	if err != nil || cookie == nil || !s.auth.VerifySessionToken(cookie.Value) {
		http.Redirect(w, r, "/login", http.StatusFound)
		return
	}

	data, err := staticFS.ReadFile("static/index.html")
	if err != nil {
		http.Error(w, "index page not found", http.StatusInternalServerError)
		return
	}
	w.Header().Set("Content-Type", "text/html; charset=utf-8")
	_, _ = w.Write(data)
}

func (s *Server) handleListEffects(w http.ResponseWriter, r *http.Request) {
	list := effects.List()
	sort.Strings(list)
	themes := effects.GetThemesList()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"effects": list,
		"themes":  themes,
	})
}

func (s *Server) handleStatus(w http.ResponseWriter, r *http.Request) {
	var activeGame interface{}
	if s.games != nil {
		activeGame = s.games.GetActiveStatus()
	}
	var weatherData interface{}
	if s.weather != nil {
		weatherData = s.weather.GetData()
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"current_effect":  s.engine.Status(),
		"previous_effect": s.engine.PreviousEffect(),
		"zones":           s.engine.GetDynamicZones(),
		"brightness":      redragon.GetKeyboardBrightness(),
		"exhaust":         redragon.GetExhaustStatus(),
		"controller":      redragon.GetControllerStatus(),
		"copilot":         redragon.ReadCopilotPTTState(),
		"weather":         weatherData,
		"active_game":     activeGame,
		"music":           effects.GetMusicFullStatus(),
		"tray_running":    isTrayRunning(),
	})
}

func (s *Server) handleGetZones(w http.ResponseWriter, r *http.Request) {
	zones := s.engine.GetDynamicZones()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"zones":       zones,
		"total_zones": len(zones),
		"exhaust":     redragon.GetExhaustStatus(),
	})
}

func (s *Server) handleSetZoneColor(w http.ResponseWriter, r *http.Request) {
	idxStr := r.PathValue("index")
	if idxStr == "" {
		parts := strings.Split(r.URL.Path, "/")
		if len(parts) >= 4 {
			idxStr = parts[3]
		}
	}
	idx, err := strconv.Atoi(idxStr)
	if err != nil {
		http.Error(w, `{"error":"invalid zone index"}`, http.StatusBadRequest)
		return
	}

	var req struct {
		Color  string   `json:"color"`
		Colors []string `json:"colors"`
	}
	_ = json.NewDecoder(r.Body).Decode(&req)

	zones := s.engine.GetDynamicZones()
	if idx < 0 || idx >= len(zones) {
		http.Error(w, `{"error":"zone index out of range"}`, http.StatusNotFound)
		return
	}

	targetCount := zones[idx].LEDCount
	colorBuf := make([]openrgb.Color, targetCount)

	if len(req.Colors) > 0 {
		for i := 0; i < targetCount; i++ {
			hexStr := req.Colors[i%len(req.Colors)]
			colorBuf[i] = effects.HexToColor(hexStr, openrgb.Color{R: 255, G: 255, B: 255})
		}
	} else {
		singleCol := effects.HexToColor(req.Color, openrgb.Color{R: 255, G: 255, B: 255})
		for i := range colorBuf {
			colorBuf[i] = singleCol
		}
	}

	_ = s.engine.SetZoneColors(idx, colorBuf)

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":         true,
		"zone_index": idx,
		"zone_name":  zones[idx].Name,
		"led_count":  targetCount,
	})
}

func (s *Server) handleStartEffect(w http.ResponseWriter, r *http.Request) {
	name := r.PathValue("name")
	if name == "" {
		parts := strings.Split(r.URL.Path, "/")
		if len(parts) >= 4 {
			name = parts[3]
		}
	}

	// Lore & Easter Egg Aliases + Blackout / Resume Shortcuts
	switch strings.ToLower(name) {
	case "off", "blackout", "stop":
		s.handleStop(w, r)
		return
	case "on", "resume", "exit_blackout":
		s.handleResume(w, r)
		return
	case "toggle", "toggle_blackout":
		s.handleToggleBlackout(w, r)
		return
	case "39", "san-kyuu", "sankyuu", "miku":
		name = "miku_magical_mirai"
	case "0831", "831":
		name = "miku_vocaloid_stage"
	case "01", "#01", "cv01":
		name = "vocaloid_crypton_six"
	case "popipo", "vegetable_juice":
		name = "popipo"
	case "electric_angel", "angel":
		name = "electric_angel"
	case "meltdown", "reactor":
		name = "meltdown_reactor"
	case "kokoro", "heart":
		name = "kokoro_energy"
	}

	var args []string
	if r.URL.Query().Has("args") {
		args = r.URL.Query()["args"]
	}

	if err := s.engine.Start(name, args); err != nil {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusNotFound)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": err.Error()})
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"started": name,
		"args":    args,
	})
}

func restoreAreasOnWake() {
	if bCfg := redragon.GetKeyboardBrightness(); bCfg.MaxPct == 0 {
		preset := "vibrant"
		redragon.SetKeyboardBrightness(nil, nil, &preset)
	}
	if exSt := redragon.GetExhaustStatus(); exSt.Config.Mode == redragon.ExhaustModeOff {
		mode := redragon.ExhaustModeTempMean
		redragon.UpdateExhaustPartial(&mode, nil, nil, nil, nil)
	}
}

func (s *Server) handleStop(w http.ResponseWriter, r *http.Request) {
	_ = s.engine.Stop()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"stopped":         true,
		"current_effect":  "off",
		"previous_effect": s.engine.PreviousEffect(),
	})
}

func (s *Server) handleResume(w http.ResponseWriter, r *http.Request) {
	restoreAreasOnWake()
	eff, args, err := s.engine.Resume()
	if err != nil {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusInternalServerError)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": err.Error()})
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"resumed":        true,
		"current_effect": eff,
		"args":           args,
	})
}

func (s *Server) handleToggleBlackout(w http.ResponseWriter, r *http.Request) {
	isBlackout, eff, err := s.engine.ToggleBlackout()
	if err != nil {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusInternalServerError)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": err.Error()})
		return
	}
	if !isBlackout {
		restoreAreasOnWake()
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"blackout":        isBlackout,
		"current_effect":  eff,
		"previous_effect": s.engine.PreviousEffect(),
	})
}

type DirectPushPayload struct {
	Color string `json:"color"`
	Seq   int64  `json:"seq"`
}

func (s *Server) handleDirectPush(w http.ResponseWriter, r *http.Request) {
	var payload DirectPushPayload
	if err := json.NewDecoder(r.Body).Decode(&payload); err != nil {
		http.Error(w, `{"error":"invalid json body"}`, http.StatusBadRequest)
		return
	}

	col := effects.HexToColor(payload.Color, openrgb.Color{})
	if ok := s.engine.DirectPush(col); !ok {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusConflict)
		_ = json.NewEncoder(w).Encode(map[string]string{
			"error": "audio_push effect isn't running -- POST /api/effect/audio_push first",
		})
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"ok": true})
}

type NotifyPayload struct {
	Color      string   `json:"color"`
	Style      string   `json:"style"`
	Zones      []string `json:"zones"`
	DurationMs int      `json:"duration_ms"`
}

func (s *Server) handleNotify(w http.ResponseWriter, r *http.Request) {
	var payload NotifyPayload
	if r.Header.Get("Content-Type") == "application/json" || r.ContentLength > 0 {
		_ = json.NewDecoder(r.Body).Decode(&payload)
	}

	q := r.URL.Query()
	if payload.Color == "" && q.Get("color") != "" {
		payload.Color = q.Get("color")
	}
	if payload.Style == "" && q.Get("style") != "" {
		payload.Style = q.Get("style")
	}
	if len(payload.Zones) == 0 && q.Get("zones") != "" {
		payload.Zones = strings.Split(q.Get("zones"), ",")
	}
	if payload.DurationMs == 0 && q.Get("duration_ms") != "" {
		var d int
		_, _ = fmt.Sscanf(q.Get("duration_ms"), "%d", &d)
		payload.DurationMs = d
	}

	if err := s.engine.TriggerNotification(payload.Color, payload.Style, payload.Zones, payload.DurationMs); err != nil {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusInternalServerError)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": err.Error()})
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"notified":    true,
		"color":       payload.Color,
		"style":       payload.Style,
		"zones":       payload.Zones,
		"duration_ms": payload.DurationMs,
	})
}

func (s *Server) handleAudioPush(w http.ResponseWriter, r *http.Request) {
	var state effects.AudioState
	if err := json.NewDecoder(r.Body).Decode(&state); err != nil {
		http.Error(w, `{"error":"invalid audio payload"}`, http.StatusBadRequest)
		return
	}
	s.engine.PushAudioState(state)
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"ok": true})
}

func (s *Server) handleTrackPush(w http.ResponseWriter, r *http.Request) {
	var meta effects.TrackMetadata
	if err := json.NewDecoder(r.Body).Decode(&meta); err != nil {
		http.Error(w, `{"error":"invalid track metadata JSON"}`, http.StatusBadRequest)
		return
	}
	s.engine.PushTrackMetadata(meta)
	stored := s.engine.GetTrackMetadata()
	if s.wsHub != nil {
		s.wsHub.BroadcastTrackChanged(stored)
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":         true,
		"title":      stored.Title,
		"artist":     stored.Artist,
		"genre":      stored.Genre,
		"style_hint": stored.StyleHint,
		"palette":    stored.Palette,
	})
}

func (s *Server) handleTrackGet(w http.ResponseWriter, r *http.Request) {
	meta := s.engine.GetTrackMetadata()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(meta)
}

func (s *Server) handlePalettePush(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Palette   []string `json:"palette"`
		ApplyMode string   `json:"apply_mode"` // "visualizer" or "ambient"
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || len(req.Palette) == 0 {
		http.Error(w, `{"error":"invalid palette payload"}`, http.StatusBadRequest)
		return
	}

	meta := s.engine.GetTrackMetadata()
	meta.Palette = req.Palette
	s.engine.PushTrackMetadata(meta)

	if req.ApplyMode == "ambient" {
		_ = s.engine.Start("album_art_ambient", nil)
	}

	if s.wsHub != nil {
		s.wsHub.BroadcastTrackChanged(meta)
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":      true,
		"palette": req.Palette,
	})
}

func (s *Server) handleMusicStatusGet(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(effects.GetMusicFullStatus())
}

func (s *Server) handleMusicConfigPost(w http.ResponseWriter, r *http.Request) {
	var patch effects.MusicConfigPatch
	if err := json.NewDecoder(r.Body).Decode(&patch); err != nil {
		http.Error(w, `{"error":"invalid music config JSON"}`, http.StatusBadRequest)
		return
	}
	st, err := effects.UpdateMusicConfig(patch)
	if err != nil {
		http.Error(w, fmt.Sprintf(`{"error":%q}`, err.Error()), http.StatusInternalServerError)
		return
	}
	if patch.SelectedTheme != nil && *patch.SelectedTheme != "" && isMusicThemeID(*patch.SelectedTheme) {
		cur := s.engine.Status()
		if strings.HasPrefix(cur, "music_") || cur == "album_art_ambient" {
			_ = s.engine.Start(*patch.SelectedTheme, nil)
		}
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(st)
}

func isMusicThemeID(id string) bool {
	return strings.HasPrefix(id, "music_") || id == "album_art_ambient"
}

type PairInitRequest struct {
	ClientID   string `json:"client_id"`
	DeviceName string `json:"device_name"`
	Platform   string `json:"platform"`
	AppVersion string `json:"app_version"`
}

func (s *Server) handlePairInit(w http.ResponseWriter, r *http.Request) {
	if s.pairing == nil {
		http.Error(w, `{"error":"pairing disabled"}`, http.StatusServiceUnavailable)
		return
	}

	var req PairInitRequest
	_ = json.NewDecoder(r.Body).Decode(&req)

	ip := r.RemoteAddr
	if fwd := r.Header.Get("X-Forwarded-For"); fwd != "" {
		ip = strings.Split(fwd, ",")[0]
	}

	session, err := s.pairing.InitSession(req.ClientID, req.DeviceName, req.Platform, req.AppVersion, ip)
	if err != nil {
		http.Error(w, fmt.Sprintf(`{"error":%q}`, err.Error()), http.StatusInternalServerError)
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"session_id":   session.SessionID,
		"code":         session.Code,
		"display_code": session.DisplayCode,
		"expires_in":   120,
		"server_name":  "arcobocconotto",
	})
}

type PairVerifyRequest struct {
	SessionID string `json:"session_id"`
	Code      string `json:"code"`
}

func (s *Server) handlePairVerify(w http.ResponseWriter, r *http.Request) {
	if s.pairing == nil {
		http.Error(w, `{"error":"pairing disabled"}`, http.StatusServiceUnavailable)
		return
	}

	var req PairVerifyRequest
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil || req.SessionID == "" || req.Code == "" {
		http.Error(w, `{"error":"missing session_id or code"}`, http.StatusBadRequest)
		return
	}

	ip := r.RemoteAddr
	if fwd := r.Header.Get("X-Forwarded-For"); fwd != "" {
		ip = strings.Split(fwd, ",")[0]
	}

	dev, token, err := s.pairing.VerifySession(req.SessionID, req.Code, ip)
	if err != nil {
		w.Header().Set("Content-Type", "application/json")
		w.WriteHeader(http.StatusUnauthorized)
		_ = json.NewEncoder(w).Encode(map[string]string{"error": err.Error()})
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"status":         "paired",
		"device_id":      dev.ID,
		"device_name":    dev.Name,
		"api_key_id":     dev.KeyID,
		"auth_token":     token,
		"server_version": "2.1.0",
		"ws_endpoint":    "/ws",
	})
}

func (s *Server) handleListDevices(w http.ResponseWriter, r *http.Request) {
	if s.pairing == nil {
		http.Error(w, `{"error":"pairing disabled"}`, http.StatusServiceUnavailable)
		return
	}
	devices := s.pairing.ListDevices()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"devices": devices,
	})
}

func (s *Server) handleRevokeDevice(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if id == "" {
		parts := strings.Split(r.URL.Path, "/")
		if len(parts) >= 4 {
			id = parts[3]
		}
	}

	if s.pairing == nil || !s.pairing.RevokeDevice(id) {
		http.Error(w, `{"error":"device not found"}`, http.StatusNotFound)
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"revoked": true})
}

func (s *Server) handleRenameDevice(w http.ResponseWriter, r *http.Request) {
	id := r.PathValue("id")
	if id == "" {
		parts := strings.Split(r.URL.Path, "/")
		if len(parts) >= 4 {
			id = parts[3]
		}
	}

	var req struct {
		Name string `json:"name"`
	}
	_ = json.NewDecoder(r.Body).Decode(&req)
	if req.Name == "" || s.pairing == nil || !s.pairing.RenameDevice(id, req.Name) {
		http.Error(w, `{"error":"invalid name or device not found"}`, http.StatusBadRequest)
		return
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"renamed": true})
}

func (s *Server) handleWeatherGet(w http.ResponseWriter, r *http.Request) {
	if s.weather == nil {
		http.Error(w, `{"error":"weather engine disabled"}`, http.StatusServiceUnavailable)
		return
	}
	data := s.weather.GetData()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(data)
}

func (s *Server) handleWeatherPush(w http.ResponseWriter, r *http.Request) {
	if s.weather == nil {
		http.Error(w, `{"error":"weather engine disabled"}`, http.StatusServiceUnavailable)
		return
	}
	var data weather.WeatherData
	if err := json.NewDecoder(r.Body).Decode(&data); err != nil {
		http.Error(w, `{"error":"invalid weather JSON payload"}`, http.StatusBadRequest)
		return
	}
	s.weather.SetData(data)
	if s.wsHub != nil {
		s.wsHub.BroadcastWeatherUpdate(data)
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"ok": true})
}

func (s *Server) handleWeatherConfig(w http.ResponseWriter, r *http.Request) {
	if s.weather == nil {
		http.Error(w, `{"error":"weather engine disabled"}`, http.StatusServiceUnavailable)
		return
	}
	var cfg weather.WeatherConfig
	if err := json.NewDecoder(r.Body).Decode(&cfg); err != nil {
		http.Error(w, `{"error":"invalid config JSON payload"}`, http.StatusBadRequest)
		return
	}
	_ = s.weather.UpdateConfig(cfg)
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"ok": true})
}

func (s *Server) handleWeatherAlertAdd(w http.ResponseWriter, r *http.Request) {
	if s.weather == nil {
		http.Error(w, `{"error":"weather engine disabled"}`, http.StatusServiceUnavailable)
		return
	}
	var alert weather.WeatherAlert
	if err := json.NewDecoder(r.Body).Decode(&alert); err != nil {
		http.Error(w, `{"error":"invalid alert JSON payload"}`, http.StatusBadRequest)
		return
	}
	if alert.ID == "" {
		alert.ID = fmt.Sprintf("alert_%d", time.Now().Unix())
	}
	if alert.StartsAt.IsZero() {
		alert.StartsAt = time.Now()
	}
	if alert.ExpiresAt.IsZero() {
		alert.ExpiresAt = time.Now().Add(2 * time.Hour)
	}
	if alert.ColorHex == "" {
		alert.ColorHex = "FF0033"
	}
	if alert.MorseCode == "" {
		alert.MorseCode = weather.TextToMorse(alert.Event)
	}
	s.weather.AddAlert(alert)
	if s.wsHub != nil {
		s.wsHub.BroadcastWeatherAlert(alert)
	}

	// Trigger alert flash if enabled
	_ = s.engine.TriggerNotification(alert.ColorHex, "triple_flash", []string{"all"}, 2500)

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":    true,
		"alert": alert,
	})
}

func (s *Server) handleWeatherAlertClear(w http.ResponseWriter, r *http.Request) {
	if s.weather == nil {
		http.Error(w, `{"error":"weather engine disabled"}`, http.StatusServiceUnavailable)
		return
	}
	s.weather.ClearAlerts()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"ok": true})
}

func (s *Server) handleGamesGet(w http.ResponseWriter, r *http.Request) {
	if s.games == nil {
		http.Error(w, `{"error":"game/app profile manager disabled"}`, http.StatusServiceUnavailable)
		return
	}
	cfg := s.games.GetConfig()
	all := s.games.GetProfilesSorted()

	kindFilter := strings.ToLower(strings.TrimSpace(r.URL.Query().Get("kind")))
	catFilter := strings.ToLower(strings.TrimSpace(r.URL.Query().Get("category")))
	instFilter := strings.ToLower(strings.TrimSpace(r.URL.Query().Get("installed")))
	qFilter := strings.ToLower(strings.TrimSpace(r.URL.Query().Get("q")))

	filtered := make([]games.GameProfile, 0, len(all))
	for _, p := range all {
		if kindFilter != "" && kindFilter != "all" && !strings.EqualFold(p.Kind, kindFilter) {
			continue
		}
		if catFilter != "" && catFilter != "all" && !strings.EqualFold(p.Category, catFilter) {
			continue
		}
		if instFilter == "true" && !p.Installed {
			continue
		} else if instFilter == "false" && p.Installed {
			continue
		}
		if qFilter != "" {
			hay := strings.ToLower(p.Name + " " + p.ID + " " + p.Platform + " " + p.Category + " " + p.Source + " " + p.GenerativeTheme.Archetype)
			if !strings.Contains(hay, qFilter) {
				continue
			}
		}
		filtered = append(filtered, p)
	}

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"auto_game_mode":   cfg.AutoGameMode,
		"auto_app_mode":    cfg.AutoAppMode,
		"app_switch_style": cfg.AppSwitchStyle,
		"auto_restore":     cfg.AutoRestore,
		"notify_on_switch": cfg.NotifyOnSwitch,
		"active":           s.games.GetActiveStatus(),
		"stats":            s.games.GetStats(),
		"profiles":         filtered,
	})
}

func (s *Server) handleRomsSearch(w http.ResponseWriter, r *http.Request) {
	if s.games == nil {
		http.Error(w, `{"error":"game/app profile manager disabled"}`, http.StatusServiceUnavailable)
		return
	}
	sys := r.URL.Query().Get("system")
	q := r.URL.Query().Get("q")
	offset, _ := strconv.Atoi(r.URL.Query().Get("offset"))
	limit, _ := strconv.Atoi(r.URL.Query().Get("limit"))
	if limit <= 0 {
		limit = 60
	}
	items, total := s.games.SearchROMs(sys, q, offset, limit)
	stats := s.games.GetStats()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":      true,
		"total":   total,
		"offset":  offset,
		"limit":   limit,
		"systems": stats.ROMSystems,
		"roms":    items,
	})
}

func (s *Server) handleGamesPreview(w http.ResponseWriter, r *http.Request) {
	if s.games == nil {
		http.Error(w, `{"error":"game/app profile manager disabled"}`, http.StatusServiceUnavailable)
		return
	}
	var req struct {
		ID              string `json:"id"`
		Name            string `json:"name"`
		ForceGenerative bool   `json:"force_generative"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, `{"error":"invalid preview JSON"}`, http.StatusBadRequest)
		return
	}
	target := strings.TrimSpace(req.ID)
	if target == "" {
		target = strings.TrimSpace(req.Name)
	}
	if target == "" {
		http.Error(w, `{"error":"id or name required"}`, http.StatusBadRequest)
		return
	}
	prof, theme := s.games.PreviewProfile(target, req.ForceGenerative)
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":               true,
		"profile":          prof,
		"generative_theme": theme,
	})
}

func (s *Server) handleGamesUpsertProfile(w http.ResponseWriter, r *http.Request) {
	if s.games == nil {
		http.Error(w, `{"error":"game profile manager disabled"}`, http.StatusServiceUnavailable)
		return
	}
	var p games.GameProfile
	if err := json.NewDecoder(r.Body).Decode(&p); err != nil {
		http.Error(w, `{"error":"invalid game profile JSON"}`, http.StatusBadRequest)
		return
	}
	saved := s.games.UpsertProfile(p)
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":      true,
		"profile": saved,
	})
}

func (s *Server) handleGamesDeleteProfile(w http.ResponseWriter, r *http.Request) {
	if s.games == nil {
		http.Error(w, `{"error":"game profile manager disabled"}`, http.StatusServiceUnavailable)
		return
	}
	id := r.PathValue("id")
	if id == "" {
		parts := strings.Split(r.URL.Path, "/")
		if len(parts) >= 5 {
			id = parts[4]
		}
	}
	if !s.games.DeleteProfile(id) {
		http.Error(w, `{"error":"profile not found"}`, http.StatusNotFound)
		return
	}
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{"deleted": true})
}

func (s *Server) handleGamesSettings(w http.ResponseWriter, r *http.Request) {
	if s.games == nil {
		http.Error(w, `{"error":"game profile manager disabled"}`, http.StatusServiceUnavailable)
		return
	}
	var req struct {
		AutoGameMode   *bool   `json:"auto_game_mode"`
		AutoAppMode    *bool   `json:"auto_app_mode"`
		AppSwitchStyle *string `json:"app_switch_style"`
		AutoRestore    *bool   `json:"auto_restore"`
		NotifyOnSwitch *bool   `json:"notify_on_switch"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, `{"error":"invalid settings JSON"}`, http.StatusBadRequest)
		return
	}
	s.games.UpdateSettings(req.AutoGameMode, req.AutoAppMode, req.AppSwitchStyle, req.AutoRestore, req.NotifyOnSwitch)
	cfg := s.games.GetConfig()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":               true,
		"auto_game_mode":   cfg.AutoGameMode,
		"auto_app_mode":    cfg.AutoAppMode,
		"app_switch_style": cfg.AppSwitchStyle,
		"auto_restore":     cfg.AutoRestore,
		"notify_on_switch": cfg.NotifyOnSwitch,
	})
}

func (s *Server) handleGamesScan(w http.ResponseWriter, r *http.Request) {
	if s.games == nil {
		http.Error(w, `{"error":"game profile manager disabled"}`, http.StatusServiceUnavailable)
		return
	}
	added := s.games.ScanInstalledGames()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":          true,
		"newly_added": added,
		"stats":       s.games.GetStats(),
		"profiles":    s.games.GetProfilesSorted(),
	})
}

func isTrayRunning() bool {
	if runtime.GOOS == "windows" {
		if conn, err := net.DialTimeout("tcp", "127.0.0.1:7744", 150*time.Millisecond); err == nil {
			_ = conn.Close()
			return true
		}
	}
	runtimeDir := os.Getenv("XDG_RUNTIME_DIR")
	if runtimeDir == "" {
		if runtime.GOOS == "windows" {
			runtimeDir = os.TempDir()
		} else {
			runtimeDir = fmt.Sprintf("/run/user/%d", os.Getuid())
		}
	}
	lockPath := filepath.Join(runtimeDir, "arcobocconotto-tray.lock")
	data, err := os.ReadFile(lockPath)
	if err == nil {
		pid, err := strconv.Atoi(strings.TrimSpace(string(data)))
		if err == nil && pid > 0 {
			if runtime.GOOS != "windows" {
				if proc, err := os.FindProcess(pid); err == nil {
					if proc.Signal(syscall.Signal(0)) == nil {
						return true
					}
				}
			}
		}
	} else if runtime.GOOS == "windows" && strings.Contains(strings.ToLower(err.Error()), "cannot access the file") {
		return true
	}
	return false
}

func (s *Server) handleTrayStatus(w http.ResponseWriter, r *http.Request) {
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]bool{
		"running": isTrayRunning(),
	})
}

func (s *Server) handleTrayStart(w http.ResponseWriter, r *http.Request) {
	if isTrayRunning() {
		w.Header().Set("Content-Type", "application/json")
		_ = json.NewEncoder(w).Encode(map[string]interface{}{
			"ok":      true,
			"running": true,
			"message": "rgb-tray is already running",
		})
		return
	}

	// First try starting via user systemd unit
	if err := exec.Command("systemctl", "--user", "start", "rgb-tray.service").Run(); err == nil {
		time.Sleep(350 * time.Millisecond)
		if isTrayRunning() {
			w.Header().Set("Content-Type", "application/json")
			_ = json.NewEncoder(w).Encode(map[string]interface{}{
				"ok":      true,
				"running": true,
				"method":  "systemd",
			})
			return
		}
	}

	// Fallback: spawn detached tray binary (handling Windows .exe paths and fallback to arcobocconotto.exe)
	home, _ := os.UserHomeDir()
	selfExe, _ := os.Executable()
	selfDir := filepath.Dir(selfExe)
	candidates := []string{
		filepath.Join(selfDir, "rgb-tray.exe"),
		filepath.Join(home, "AppData", "Local", "Arcobocconotto", "rgb-tray.exe"),
		filepath.Join(selfDir, "rgb-tray"),
		filepath.Join(home, ".local", "bin", "rgb-tray.exe"),
		filepath.Join(home, ".local", "bin", "rgb-tray"),
	}
	trayBin := ""
	for _, cand := range candidates {
		if st, err := os.Stat(cand); err == nil && !st.IsDir() {
			trayBin = cand
			break
		}
	}
	if trayBin == "" {
		trayBin = selfExe
	}
	cmd := exec.Command(trayBin, "tray", "--foreground")
	cmd.Dir = filepath.Dir(trayBin)
	setDetachedProcAttr(cmd)
	if err := cmd.Start(); err != nil {
		http.Error(w, fmt.Sprintf(`{"error":%q}`, err.Error()), http.StatusInternalServerError)
		return
	}
	go func() { _ = cmd.Wait() }()

	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"ok":      true,
		"running": true,
		"method":  "spawn",
	})
}

func (s *Server) handleCopilotGet(w http.ResponseWriter, r *http.Request) {
	st := redragon.ReadCopilotPTTState()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"controller":           st.Controller,
		"controller_mode":      st.ControllerMode,
		"color_scheme_mode":    st.ColorSchemeMode,
		"copilot_service_live": st.CopilotServiceLive,
		"stalwart_live":        st.StalwartLive,
		"chat_enabled":         st.ChatEnabled,
		"nebula_enabled":       st.NebulaEnabled,
		"state_mode":           st.StateMode,
		"held":                 st.Held,
		"hold_progress":        st.HoldProgress,
		"wheel_open":           st.WheelOpen,
		"wheel_index":          st.WheelIndex,
		"wheel_target":         st.WheelTarget,
		"short_press_active":   st.ShortPressActive,
		"launch_active":        st.LaunchActive,
		"launched_index":       st.LaunchedIndex,
		"tap_latched":          st.TapLatched,
		"halo_enabled":         st.HaloEnabled,
		"button_color":         fmt.Sprintf("#%02X%02X%02X", st.ButtonColor.R, st.ButtonColor.G, st.ButtonColor.B),
		"secondary_color":      fmt.Sprintf("#%02X%02X%02X", st.SecondaryColor.R, st.SecondaryColor.G, st.SecondaryColor.B),
	})
}

func (s *Server) handleCopilotSet(w http.ResponseWriter, r *http.Request) {
	var req struct {
		ControllerMode  string `json:"controller_mode"`
		ColorSchemeMode string `json:"color_scheme_mode"`
		ServiceAction   string `json:"service_action"`
		Color           string `json:"color"`
		ChatEnabled     *bool  `json:"chat_enabled"`
		NebulaEnabled   *bool  `json:"nebula_enabled"`
		HaloEnabled     *bool  `json:"halo_enabled"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, `{"error":"invalid json"}`, http.StatusBadRequest)
		return
	}
	if req.ControllerMode != "" || req.ColorSchemeMode != "" || req.ServiceAction != "" {
		redragon.SetCopilotControllerConfig(req.ControllerMode, req.ColorSchemeMode, req.ServiceAction)
	}
	if req.Color != "" || req.ChatEnabled != nil || req.NebulaEnabled != nil || req.HaloEnabled != nil {
		redragon.SetCopilotChatControl(req.Color, req.ChatEnabled, req.NebulaEnabled, req.HaloEnabled)
	}
	s.handleCopilotGet(w, r)
}

func (s *Server) handleExhaustGet(w http.ResponseWriter, r *http.Request) {
	st := redragon.GetExhaustStatus()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(st)
}

func (s *Server) handleExhaustSet(w http.ResponseWriter, r *http.Request) {
	var req struct {
		Mode            *string `json:"mode"`
		ColorName       *string `json:"color_name"`
		Color           *string `json:"color"`
		Brightness      *int    `json:"brightness"`
		Speed           *int    `json:"speed"`
		RespectBlackout *bool   `json:"respect_blackout"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, `{"error":"invalid json"}`, http.StatusBadRequest)
		return
	}
	col := req.ColorName
	if col == nil && req.Color != nil {
		col = req.Color
	}
	st := redragon.UpdateExhaustPartial(req.Mode, col, req.Brightness, req.Speed, req.RespectBlackout)
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(st)
}

func (s *Server) handleBrightnessGet(w http.ResponseWriter, r *http.Request) {
	cfg := redragon.GetKeyboardBrightness()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(cfg)
}

func (s *Server) handleBrightnessSet(w http.ResponseWriter, r *http.Request) {
	var req struct {
		MinPct          *int    `json:"min_pct"`
		MaxPct          *int    `json:"max_pct"`
		Min             *int    `json:"min"`
		Max             *int    `json:"max"`
		Preset          *string `json:"preset"`
		SleepEnabled    *bool   `json:"sleep_enabled"`
		SleepTimeoutSec *int    `json:"sleep_timeout_sec"`
		SleepDimPct     *int    `json:"sleep_dim_pct"`
		SleepFadeMs     *int    `json:"sleep_fade_ms"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, `{"error":"invalid json"}`, http.StatusBadRequest)
		return
	}
	minVal := req.MinPct
	if minVal == nil && req.Min != nil {
		minVal = req.Min
	}
	maxVal := req.MaxPct
	if maxVal == nil && req.Max != nil {
		maxVal = req.Max
	}
	cfg := redragon.SetKeyboardBrightnessFull(
		minVal,
		maxVal,
		req.Preset,
		req.SleepEnabled,
		req.SleepTimeoutSec,
		req.SleepDimPct,
		req.SleepFadeMs,
	)
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(cfg)
}

func (s *Server) handleControllerGet(w http.ResponseWriter, r *http.Request) {
	st := redragon.GetControllerStatus()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(st)
}

func (s *Server) handleControllerSet(w http.ResponseWriter, r *http.Request) {
	var req struct {
		InfluenceMode *string `json:"influence_mode"`
		InfluencePct  *int    `json:"influence_pct"`
		WakeOnInput   *bool   `json:"wake_on_input"`
		ExhaustBoost  *bool   `json:"exhaust_boost"`
		LEDMode       *string `json:"led_mode"`
		LEDColorName  *string `json:"led_color_name"`
		Color         *string `json:"color"`
		LEDSpeed      *int    `json:"led_speed"`
		ProfileSlot   *int    `json:"profile_slot"`
		GameID        *string `json:"game_id"`
		GameName      *string `json:"game_name"`
		FireEvent     *string `json:"fire_event"`
	}
	if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
		http.Error(w, `{"error":"invalid json"}`, http.StatusBadRequest)
		return
	}
	cfg := redragon.GetControllerConfig()
	cfgChanged := false
	if req.InfluenceMode != nil {
		cfg.InfluenceMode = *req.InfluenceMode
		cfgChanged = true
	}
	if req.InfluencePct != nil {
		cfg.InfluencePct = *req.InfluencePct
		cfgChanged = true
	}
	if req.WakeOnInput != nil {
		cfg.WakeOnInput = *req.WakeOnInput
		cfgChanged = true
	}
	if req.ExhaustBoost != nil {
		cfg.ExhaustBoost = *req.ExhaustBoost
		cfgChanged = true
	}
	if req.LEDMode != nil {
		cfg.LEDMode = *req.LEDMode
		cfgChanged = true
	}
	if req.LEDColorName != nil {
		cfg.LEDColorName = *req.LEDColorName
		cfgChanged = true
	} else if req.Color != nil {
		cfg.LEDColorName = *req.Color
		cfgChanged = true
	}
	if req.LEDSpeed != nil {
		cfg.LEDSpeed = *req.LEDSpeed
		cfgChanged = true
	}
	if req.ProfileSlot != nil {
		cfg.ProfileSlot = *req.ProfileSlot
		cfgChanged = true
	}
	if cfgChanged {
		_ = redragon.SaveControllerConfig(cfg)
		if cfg.InfluenceMode == redragon.ControllerInfluenceDedicated {
			_ = s.engine.Start("controller_hud", nil)
		}
	}
	if req.GameID != nil || req.GameName != nil {
		gID := ""
		gName := ""
		if req.GameID != nil {
			gID = strings.TrimSpace(*req.GameID)
		}
		if req.GameName != nil {
			gName = strings.TrimSpace(*req.GameName)
		}
		if gID == "" && gName != "" {
			gID = gName
		}
		if strings.EqualFold(gID, "clear") || strings.EqualFold(gID, "none") || strings.EqualFold(gID, "default") || strings.EqualFold(gID, "off") {
			redragon.SetActiveGameContext("", "", "")
		} else {
			matched := false
			if s.games != nil {
				for _, p := range s.games.GetProfilesSorted() {
					if strings.EqualFold(p.ID, gID) || strings.EqualFold(p.Name, gName) || strings.EqualFold(p.Name, gID) ||
						strings.Contains(strings.ToLower(p.Name), strings.ToLower(gID)) {
						redragon.SetActiveGameContext(p.ID, p.Name, p.Platform)
						matched = true
						break
					}
				}
			}
			if !matched {
				if gName == "" {
					gName = gID
				}
				redragon.SetActiveGameContext(gID, gName, "custom")
			}
		}
	}
	if req.FireEvent != nil && *req.FireEvent != "" {
		for _, ev := range strings.Split(*req.FireEvent, ",") {
			ev = strings.TrimSpace(ev)
			if ev != "" {
				_, _ = redragon.SimulateControllerEvent(ev)
			}
		}
	}
	st := redragon.GetControllerStatus()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(st)
}

func (s *Server) handleAreasGet(w http.ResponseWriter, r *http.Request) {
	exhaustSt := redragon.GetExhaustStatus()
	copilotSt := redragon.ReadCopilotPTTState()
	latchSt := redragon.ReadLatchState()
	controllerSt := redragon.GetControllerStatus()
	w.Header().Set("Content-Type", "application/json")
	_ = json.NewEncoder(w).Encode(map[string]interface{}{
		"keyboard": map[string]interface{}{
			"device":         "Clevo X580WNT-G Per-Key RGB Keyboard (048d:8910)",
			"matrix":         "20x6 Addressable Per-Key Matrix",
			"current_effect": s.engine.Status(),
			"brightness":     redragon.GetKeyboardBrightness(),
			"caps_lock_on":   latchSt.CapsLock,
			"num_lock_on":    latchSt.NumLock,
			"copilot_ptt":    copilotSt,
		},
		"rear_exhaust": exhaustSt,
		"controller":   controllerSt,
	})
}



