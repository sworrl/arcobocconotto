package tray

import (
	"context"
	"encoding/json"
	"log"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/audio"
	"arcobocconotto/pkg/cli"
	"arcobocconotto/pkg/effects"
	"github.com/godbus/dbus/v5"
)

type MusicConfig struct {
	AutoMusicEnabled bool   `json:"auto_music_enabled"`
	TriggerMode      string `json:"trigger_mode"`   // "open" (whenever Spotify is open) or "play" (only while playing)
	SelectedTheme    string `json:"selected_theme"` // e.g. "music_spectrum"
	AutoRestore      bool   `json:"auto_restore"`
}

type MusicManager struct {
	mu             sync.Mutex
	app            *TrayApp
	cfg            MusicConfig
	cfgPath        string
	capture        *audio.AudioCapture
	inMusicMode    bool
	previousEffect string
	cancelStream   context.CancelFunc
	ctx            context.Context
	cancelAll      context.CancelFunc
	spotifyOpen    bool
	spotifyPlaying bool
}

func NewMusicManager(app *TrayApp) *MusicManager {
	dir, err := os.UserConfigDir()
	if err != nil {
		dir = os.Getenv("HOME") + "/.config"
	}
	cfgDir := filepath.Join(dir, "arcobocconotto")
	_ = os.MkdirAll(cfgDir, 0755)

	mm := &MusicManager{
		app:            app,
		cfgPath:        filepath.Join(cfgDir, "music.json"),
		capture:        audio.NewAudioCapture(),
		previousEffect: "weather_metrics",
		cfg: MusicConfig{
			AutoMusicEnabled: false,
			TriggerMode:      "play",
			SelectedTheme:    "music_spectrum",
			AutoRestore:      true,
		},
	}
	mm.loadConfig()
	return mm
}

func (mm *MusicManager) loadConfig() {
	data, err := os.ReadFile(mm.cfgPath)
	if err == nil {
		_ = json.Unmarshal(data, &mm.cfg)
	}
	if mm.cfg.SelectedTheme == "" {
		mm.cfg.SelectedTheme = "music_spectrum"
	}
	if mm.cfg.TriggerMode == "" {
		mm.cfg.TriggerMode = "play"
	}
}

func (mm *MusicManager) saveConfig() {
	mm.mu.Lock()
	defer mm.mu.Unlock()
	data, err := json.MarshalIndent(mm.cfg, "", "  ")
	if err == nil {
		_ = os.WriteFile(mm.cfgPath, data, 0644)
	}
}

func (mm *MusicManager) Start() {
	mm.ctx, mm.cancelAll = context.WithCancel(context.Background())

	// Start DBus MPRIS event listener
	go mm.dbusListener(mm.ctx)

	// Start polling watchdog (checks Spotify status every 1.5s)
	go mm.watchdogLoop(mm.ctx)
}

func (mm *MusicManager) Stop() {
	if mm.cancelAll != nil {
		mm.cancelAll()
	}
	mm.stopAudioStream()
	mm.capture.Stop()
}

func (mm *MusicManager) SetAutoMusicEnabled(enabled bool) {
	mm.mu.Lock()
	mm.cfg.AutoMusicEnabled = enabled
	mm.mu.Unlock()
	mm.saveConfig()

	if !enabled && mm.inMusicMode {
		mm.exitMusicMode()
	} else if enabled {
		mm.evaluateState()
	}
}

func (mm *MusicManager) SetSelectedTheme(themeID string) {
	mm.mu.Lock()
	mm.cfg.SelectedTheme = themeID
	wasInMusic := mm.inMusicMode
	mm.mu.Unlock()
	mm.saveConfig()

	if wasInMusic {
		mm.app.startEffect(themeID, "Music Mode: "+themeID)
	}
}

func (mm *MusicManager) SetTriggerMode(mode string) {
	mm.mu.Lock()
	mm.cfg.TriggerMode = mode
	mm.mu.Unlock()
	mm.saveConfig()
	mm.evaluateState()
}

func (mm *MusicManager) IsAutoMusicEnabled() bool {
	mm.mu.Lock()
	defer mm.mu.Unlock()
	return mm.cfg.AutoMusicEnabled
}

func (mm *MusicManager) GetSelectedTheme() string {
	mm.mu.Lock()
	defer mm.mu.Unlock()
	return mm.cfg.SelectedTheme
}

func (mm *MusicManager) GetTriggerMode() string {
	mm.mu.Lock()
	defer mm.mu.Unlock()
	return mm.cfg.TriggerMode
}

func (mm *MusicManager) enterMusicMode() {
	mm.mu.Lock()
	if mm.inMusicMode {
		mm.mu.Unlock()
		return
	}
	mm.inMusicMode = true

	// Record previous effect before switching
	cur := mm.app.lastEffect
	if cur != "" && cur != "off" && !strings.HasPrefix(cur, "music_") {
		mm.previousEffect = cur
	}
	selectedTheme := mm.cfg.SelectedTheme
	mm.mu.Unlock()

	log.Printf("[music] Spotify active -> Entering Music Mode (%s, previous: %s)", selectedTheme, mm.previousEffect)
	mm.app.startEffect(selectedTheme, "Music Mode: "+selectedTheme)

	// Start audio capture & HTTP push stream to CT 100 daemon
	mm.startAudioStream()
}

func (mm *MusicManager) exitMusicMode() {
	mm.mu.Lock()
	if !mm.inMusicMode {
		mm.mu.Unlock()
		return
	}
	mm.inMusicMode = false
	prev := mm.previousEffect
	restore := mm.cfg.AutoRestore
	mm.mu.Unlock()

	log.Printf("[music] Spotify inactive -> Exiting Music Mode (restoring: %s)", prev)
	mm.stopAudioStream()

	if restore && prev != "" {
		mm.app.startEffect(prev, "Restoring: "+prev)
	}
}

func (mm *MusicManager) startAudioStream() {
	// If the API server is running on localhost, it already captures desktop monitor audio
	// directly in-process at 40 FPS, so no duplicate parec or HTTP POST stream is needed.
	if err := mm.app.ensureConfig(); err == nil {
		u := strings.ToLower(mm.app.cfg.BaseURL)
		if strings.Contains(u, "127.0.0.1") || strings.Contains(u, "localhost") {
			return
		}
	}

	mm.capture.Start()

	ctx, cancel := context.WithCancel(mm.ctx)
	mm.cancelStream = cancel

	go func(ctx context.Context) {
		ticker := time.NewTicker(30 * time.Millisecond) // ~33 FPS
		defer ticker.Stop()

		for {
			select {
			case <-ctx.Done():
				return
			case <-ticker.C:
				st := mm.capture.GetState()
				payloadData, err := json.Marshal(st)
				if err != nil {
					continue
				}

				if err := mm.app.ensureConfig(); err == nil {
					_, _, _ = cli.CallAPI(mm.app.cfg, "POST", "/api/audio", payloadData)
				}
			}
		}
	}(ctx)
}

func (mm *MusicManager) stopAudioStream() {
	if mm.cancelStream != nil {
		mm.cancelStream()
		mm.cancelStream = nil
	}
	mm.capture.Stop()
}

func (mm *MusicManager) watchdogLoop(ctx context.Context) {
	ticker := time.NewTicker(1500 * time.Millisecond)
	defer ticker.Stop()

	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			mm.pollSpotifyStatus()
		}
	}
}

// hasActiveLocalAudioSinkInput verifies that at least one local ALSA/PipeWire playback
// stream is actively RUNNING via /proc/asound (zero subprocess overhead).
func hasActiveLocalAudioSinkInput() bool {
	matches, _ := filepath.Glob("/proc/asound/card*/pcm*p/sub*/status")
	for _, m := range matches {
		if b, err := os.ReadFile(m); err == nil && strings.Contains(string(b), "RUNNING") {
			return true
		}
	}
	return false
}

func (mm *MusicManager) pollSpotifyStatus() {
	conn, err := dbus.ConnectSessionBus()
	if err != nil {
		return
	}
	defer conn.Close()

	// Discover all active MPRIS2 media players on DBus (Spotify, browsers, VLC, mpv, etc.)
	var names []string
	if err := conn.BusObject().Call("org.freedesktop.DBus.ListNames", 0).Store(&names); err != nil {
		return
	}

	var mprisPlayers []string
	for _, n := range names {
		if strings.HasPrefix(n, "org.mpris.MediaPlayer2.") {
			if n == "org.mpris.MediaPlayer2.spotify" {
				// Put Spotify first in priority
				mprisPlayers = append([]string{n}, mprisPlayers...)
			} else {
				mprisPlayers = append(mprisPlayers, n)
			}
		}
	}

	if len(mprisPlayers) == 0 {
		mm.updateStatus(false, false)
		return
	}

	activePlayer := mprisPlayers[0]
	isPlaying := false
	for _, player := range mprisPlayers {
		obj := conn.Object(player, "/org/mpris/MediaPlayer2")
		variant, err := obj.GetProperty("org.mpris.MediaPlayer2.Player.PlaybackStatus")
		if err == nil {
			if statusStr, _ := variant.Value().(string); statusStr == "Playing" {
				activePlayer = player
				isPlaying = true
				break
			}
		}
	}

	if isPlaying && !hasActiveLocalAudioSinkInput() {
		isPlaying = false
	}

	mm.updateStatus(true, isPlaying)

	// Query Track Metadata from active player
	obj := conn.Object(activePlayer, "/org/mpris/MediaPlayer2")
	metaVar, err := obj.GetProperty("org.mpris.MediaPlayer2.Player.Metadata")
	if err == nil {
		if metaMap, ok := metaVar.Value().(map[string]dbus.Variant); ok {
			mm.handleTrackMetadata(metaMap, isPlaying)
		}
	}
}

func (mm *MusicManager) updateStatus(open, playing bool) {
	mm.mu.Lock()
	changed := (mm.spotifyOpen != open || mm.spotifyPlaying != playing)
	mm.spotifyOpen = open
	mm.spotifyPlaying = playing
	mm.mu.Unlock()

	if changed {
		mm.evaluateState()
	}
}

func (mm *MusicManager) evaluateState() {
	mm.mu.Lock()
	enabled := mm.cfg.AutoMusicEnabled
	triggerMode := mm.cfg.TriggerMode
	open := mm.spotifyOpen
	playing := mm.spotifyPlaying
	inMusic := mm.inMusicMode
	mm.mu.Unlock()

	if !enabled {
		if inMusic {
			mm.exitMusicMode()
		}
		return
	}

	shouldTrigger := false
	if triggerMode == "open" {
		shouldTrigger = open
	} else { // "play"
		shouldTrigger = open && playing
	}

	if shouldTrigger && !inMusic {
		mm.enterMusicMode()
	} else if !shouldTrigger && inMusic {
		mm.exitMusicMode()
	}
}

func (mm *MusicManager) dbusListener(ctx context.Context) {
	conn, err := dbus.ConnectSessionBus()
	if err != nil {
		return
	}
	defer conn.Close()

	// Add match rules for NameOwnerChanged and PropertiesChanged
	_ = conn.BusObject().Call("org.freedesktop.DBus.AddMatch", 0,
		"type='signal',interface='org.freedesktop.DBus',member='NameOwnerChanged',arg0='org.mpris.MediaPlayer2.spotify'").Err
	_ = conn.BusObject().Call("org.freedesktop.DBus.AddMatch", 0,
		"type='signal',interface='org.freedesktop.DBus.Properties',member='PropertiesChanged',path='/org/mpris/MediaPlayer2'").Err

	signalCh := make(chan *dbus.Signal, 32)
	conn.Signal(signalCh)

	for {
		select {
		case <-ctx.Done():
			return
		case sig := <-signalCh:
			if sig == nil {
				continue
			}
			if (sig.Name == "org.freedesktop.DBus.NameOwnerChanged" || strings.HasSuffix(sig.Name, ".NameOwnerChanged")) && len(sig.Body) >= 3 {
				name, _ := sig.Body[0].(string)
				newOwner, _ := sig.Body[2].(string)
				if name == "org.mpris.MediaPlayer2.spotify" {
					isOpen := (newOwner != "")
					mm.updateStatus(isOpen, mm.spotifyPlaying && isOpen)
				}
			} else if (sig.Name == "org.freedesktop.DBus.Properties.PropertiesChanged" || strings.HasSuffix(sig.Name, ".PropertiesChanged")) && len(sig.Body) >= 2 {
				mm.mu.Lock()
				isOpen := mm.spotifyOpen
				mm.mu.Unlock()
				if !isOpen {
					continue
				}
				props, ok := sig.Body[1].(map[string]dbus.Variant)
				if ok {
					isPlaying := mm.spotifyPlaying
					if statusVar, exists := props["PlaybackStatus"]; exists {
						statusStr, _ := statusVar.Value().(string)
						isPlaying = (statusStr == "Playing") && hasActiveLocalAudioSinkInput()
						mm.updateStatus(true, isPlaying)
					}
					if metaVar, exists := props["Metadata"]; exists {
						if metaMap, ok := metaVar.Value().(map[string]dbus.Variant); ok {
							mm.handleTrackMetadata(metaMap, isPlaying)
						}
					}
				}
			}
		}
	}
}

func (mm *MusicManager) handleTrackMetadata(metaMap map[string]dbus.Variant, isPlaying bool) {
	title := ""
	if v, ok := metaMap["xesam:title"]; ok {
		title, _ = v.Value().(string)
	}

	artist := ""
	if v, ok := metaMap["xesam:artist"]; ok {
		if arr, ok := v.Value().([]string); ok && len(arr) > 0 {
			artist = strings.Join(arr, ", ")
		} else if s, ok := v.Value().(string); ok {
			artist = s
		}
	}

	album := ""
	if v, ok := metaMap["xesam:album"]; ok {
		album, _ = v.Value().(string)
	}

	artURL := ""
	if v, ok := metaMap["mpris:artUrl"]; ok {
		artURL, _ = v.Value().(string)
	}

	var durationMs int64
	if v, ok := metaMap["mpris:length"]; ok {
		if u, ok := v.Value().(uint64); ok {
			durationMs = int64(u / 1000)
		} else if i, ok := v.Value().(int64); ok {
			durationMs = i / 1000
		}
	}

	genre := ""
	if v, ok := metaMap["xesam:genre"]; ok {
		if arr, ok := v.Value().([]string); ok && len(arr) > 0 {
			genre = strings.Join(arr, ", ")
		} else if s, ok := v.Value().(string); ok {
			genre = s
		}
	}

	if title == "" && artist == "" {
		return
	}

	track := effects.TrackMetadata{
		Title:       title,
		Artist:      artist,
		Album:       album,
		Genre:       genre,
		DurationMs:  durationMs,
		AlbumArtURL: artURL,
		IsPlaying:   isPlaying,
		Source:      "spotify_desktop",
	}

	effects.ClassifyMusicStyleAndPalette(&track)

	// Push track metadata to API server asynchronously
	go func(tm effects.TrackMetadata) {
		data, err := json.Marshal(tm)
		if err != nil {
			return
		}
		if err := mm.app.ensureConfig(); err == nil {
			_, _, _ = cli.CallAPI(mm.app.cfg, "POST", "/api/music/track", data)
		}
	}(track)
}

func (mm *MusicManager) PushMusicConfigPatch(patch effects.MusicConfigPatch) {
	_, _ = effects.UpdateMusicConfig(patch)
	data, err := json.Marshal(patch)
	if err != nil {
		return
	}
	go func() {
		if err := mm.app.ensureConfig(); err == nil {
			_, _, _ = cli.CallAPI(mm.app.cfg, "POST", "/api/music/config", data)
		}
	}()
}
