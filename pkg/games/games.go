package games

import (
	"bufio"
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"log"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"runtime"
	"sort"
	"strconv"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/effects"
	"arcobocconotto/pkg/redragon"
)

const (
	AppSwitchWaves = "waves" // Update controller waves, Fire Ring, keypress accents, and HUD badge without disrupting ambient background
	AppSwitchFull  = "full"  // Switch full rig lighting effect to active foreground app and restore on exit
	AppSwitchOff   = "off"
)

// GameProfile represents a per-game, per-emulator, or per-app RGB lighting profile and matching rules.
type GameProfile struct {
	ID              string                       `json:"id"`
	Name            string                       `json:"name"`
	Platform        string                       `json:"platform"`
	Kind            string                       `json:"kind"`     // "game", "app", "emulator"
	Category        string                       `json:"category"` // e.g. "FPS & Action", "AI & Coding", "Browser & Web"
	Source          string                       `json:"source,omitempty"`
	Installed       bool                         `json:"installed"`
	ROMCount        int                          `json:"rom_count,omitempty"`
	SteamAppID      string                       `json:"steam_app_id,omitempty"`
	Executables     []string                     `json:"executables,omitempty"`
	MatchTokens     []string                     `json:"match_tokens,omitempty"`
	WindowMatch     []string                     `json:"window_match,omitempty"`
	InstallDir      string                       `json:"install_dir,omitempty"`
	LaunchURI       string                       `json:"launch_uri,omitempty"`
	Effect          string                       `json:"effect"`
	GenerativeTheme redragon.GameGenerativeTheme `json:"generative_theme"`
	Enabled         bool                         `json:"enabled"`
	AutoDetected    bool                         `json:"auto_detected"`
	LastPlayed      string                       `json:"last_played,omitempty"`
}

// ActiveGameStatus describes the currently active game/ROM AND focused desktop application.
type ActiveGameStatus struct {
	Running         bool                         `json:"running"`
	GameID          string                       `json:"game_id,omitempty"`
	GameName        string                       `json:"game_name,omitempty"`
	Platform        string                       `json:"platform,omitempty"`
	Kind            string                       `json:"kind,omitempty"`
	Category        string                       `json:"category,omitempty"`
	ConsoleSystem   string                       `json:"console_system,omitempty"`
	EmulatorName    string                       `json:"emulator_name,omitempty"`
	ROMName         string                       `json:"rom_name,omitempty"`
	ActiveEffect    string                       `json:"active_effect,omitempty"`
	GenerativeTheme redragon.GameGenerativeTheme `json:"generative_theme"`
	PID             int                          `json:"pid,omitempty"`
	ProcessName     string                       `json:"process_name,omitempty"`
	DetectedSince   string                       `json:"detected_since,omitempty"`

	// Live Foreground Application (active when no fullscreen/game overrides)
	AppRunning     bool   `json:"app_running"`
	AppID          string `json:"app_id,omitempty"`
	AppName        string `json:"app_name,omitempty"`
	AppCategory    string `json:"app_category,omitempty"`
	AppWindowTitle string `json:"app_window_title,omitempty"`
	AppPID         int    `json:"app_pid,omitempty"`
	AppProcessName string `json:"app_process_name,omitempty"`
	AppEffect      string `json:"app_effect,omitempty"`
}

// GamesConfig stores global game & app-awareness settings and all per-title profiles.
type GamesConfig struct {
	AutoGameMode   bool                   `json:"auto_game_mode"`
	AutoAppMode    bool                   `json:"auto_app_mode"`
	AppSwitchStyle string                 `json:"app_switch_style"` // "waves" (default), "full", "off"
	AutoRestore    bool                   `json:"auto_restore"`
	NotifyOnSwitch bool                   `json:"notify_on_switch"`
	FallbackDOS    string                 `json:"fallback_dos_effect"`
	FallbackWine   string                 `json:"fallback_wine_effect"`
	FallbackSteam  string                 `json:"fallback_steam_effect"`
	FallbackRetro  string                 `json:"fallback_retro_effect"`
	FallbackApp    string                 `json:"fallback_app_effect"`
	Profiles       map[string]GameProfile `json:"profiles"`
}

// ProfileStats summarizes discovered games, apps, emulators, and indexed ROMs.
type ProfileStats struct {
	TotalProfiles     int                `json:"total_profiles"`
	InstalledProfiles int                `json:"installed_profiles"`
	GameProfiles      int                `json:"game_profiles"`
	AppProfiles       int                `json:"app_profiles"`
	EmulatorProfiles  int                `json:"emulator_profiles"`
	TotalROMs         int                `json:"total_roms"`
	ROMSystems        []ROMSystemSummary `json:"rom_systems"`
}

// Manager monitors running processes, ES-DE/RetroArch emulators, Steam/EA/Epic games, and
// foreground desktop windows, applying bespoke lighting & wave themes automatically.
type Manager struct {
	mu             sync.RWMutex
	cfgPath        string
	cfg            GamesConfig
	engine         *effects.Engine
	active         ActiveGameStatus
	romCatalog     []ROMEntry
	romSystems     []ROMSystemSummary
	romByStem      map[string]*ROMEntry
	previousEffect string
	previousArgs   []string
	pendingAppID   string
	pendingAppHits int
	ctx            context.Context
	cancel         context.CancelFunc
	onStateChange  func(ActiveGameStatus)
}

var ignoredSteamAppIDs = map[string]bool{
	"0":       true,
	"228980":  true, // Steamworks Common Redistributables
	"1070560": true, // Steam Linux Runtime 1.0 (scout)
	"1391110": true, // Steam Linux Runtime 2.0 (soldier)
	"1628350": true, // Steam Linux Runtime 3.0 (sniper)
	"1826330": true, // Steam Linux Runtime 4.0
	"1493710": true, // Proton Experimental
	"2348590": true, // Proton 8.0
	"2805730": true, // Proton 9.0
	"2180100": true, // Proton Hotfix
	"1887720": true, // Proton 7.0
	"1580130": true, // Proton 6.3
	"250820":  true, // SteamVR
}

var ignoredWineProcesses = map[string]bool{
	"services.exe": true, "winedevice.exe": true, "plugplay.exe": true, "svchost.exe": true,
	"rpcss.exe": true, "explorer.exe": true, "tabtip.exe": true, "conhost.exe": true,
	"wineboot.exe": true, "winemenubuilder.exe": true, "winecfg.exe": true, "regedit.exe": true,
	"msiexec.exe": true, "rundll32.exe": true, "cmd.exe": true, "powershell.exe": true,
	"steam.exe": true, "steamwebhelper.exe": true, "steamerrorreporter.exe": true,
	"gameoverlayui.exe": true, "epicgameslauncher.exe": true, "epicwebhelper.exe": true,
	"galaxyclient.exe": true, "goggalaxy.exe": true, "ubisoftconnect.exe": true, "upc.exe": true,
	"eaapp.exe": true, "eadm.exe": true, "eabackgroundservice.exe": true,
	"battle.net.exe": true, "agent.exe": true, "larianlauncher.exe": true,
	"crashpad_handler.exe": true, "unitycrashhandler64.exe": true, "unitycrashhandler32.exe": true,
	"unrealcefsub.exe": true, "cefprocess.exe": true, "vcredist_x64.exe": true, "vcredist_x86.exe": true,
	"dxsetup.exe": true, "officeclicktorun.exe": true, "officec2rclient.exe": true,
	"appvshnotify.exe": true, "sdxhelper.exe": true, "integrator.exe": true, "firstrun.exe": true,
	"msoia.exe": true,
}

func NewManager(cfgPath string, engine *effects.Engine, onChange func(ActiveGameStatus)) *Manager {
	m := &Manager{
		cfgPath:       cfgPath,
		engine:        engine,
		onStateChange: onChange,
		romByStem:     make(map[string]*ROMEntry),
		cfg: GamesConfig{
			AutoGameMode:   true,
			AutoAppMode:    true,
			AppSwitchStyle: AppSwitchWaves,
			AutoRestore:    true,
			NotifyOnSwitch: true,
			FallbackDOS:    "game_retro_dos",
			FallbackWine:   "game_generative",
			FallbackSteam:  "game_generative",
			FallbackRetro:  "game_generative",
			FallbackApp:    "game_generative",
			Profiles:       make(map[string]GameProfile),
		},
	}
	m.loadConfig()
	m.seedBuiltInProfiles()
	go m.ScanInstalledGames()
	return m
}

func compactNameKey(s string) string {
	var b strings.Builder
	for _, r := range strings.ToLower(s) {
		if (r >= 'a' && r <= 'z') || (r >= '0' && r <= '9') {
			b.WriteRune(r)
		}
	}
	return b.String()
}

func (m *Manager) loadConfig() {
	m.mu.Lock()
	defer m.mu.Unlock()

	data, err := os.ReadFile(m.cfgPath)
	if err == nil {
		_ = json.Unmarshal(data, &m.cfg)
	}
	if m.cfg.Profiles == nil {
		m.cfg.Profiles = make(map[string]GameProfile)
	}
	switch strings.ToLower(strings.TrimSpace(m.cfg.AppSwitchStyle)) {
	case AppSwitchWaves, AppSwitchFull, AppSwitchOff:
		m.cfg.AppSwitchStyle = strings.ToLower(strings.TrimSpace(m.cfg.AppSwitchStyle))
	default:
		m.cfg.AppSwitchStyle = AppSwitchWaves
		m.cfg.AutoAppMode = true
	}

	for k, p := range m.cfg.Profiles {
		kl := strings.ToLower(k)
		if isIgnoredSteamApp(p.SteamAppID, p.Name) || isIgnoredSteamApp(p.SteamAppID, p.InstallDir) ||
			strings.Contains(kl, "steamlinuxruntime") || strings.HasPrefix(kl, "wine_office") ||
			strings.HasPrefix(kl, "esde_") && p.Source == "esde" && p.Kind == "emulator" ||
			kl == "native_shipofharkinian" {
			delete(m.cfg.Profiles, k)
			continue
		}
		// Migrate legacy auto-detected profiles from generic game_fps_tactical to bespoke generative themes
		th := redragon.SynthesizeContextTheme(p.ID, p.Name, p.Platform, p.Kind, p.Category)
		if p.AutoDetected {
			p.Kind = th.Kind
			p.Category = th.Category
		} else {
			if p.Kind == "" {
				p.Kind = th.Kind
			}
			if p.Category == "" {
				p.Category = th.Category
			}
		}
		if p.SteamAppID == "431960" || strings.Contains(strings.ToLower(p.Name), "wallpaper engine") {
			p.Kind = "app"
			p.Category = "Creative & Media"
		}
		if p.AutoDetected && (p.Effect == "" || p.Effect == "game_fps_tactical") && th.RecommendedEffect != "" {
			p.Effect = th.RecommendedEffect
		}
		m.cfg.Profiles[k] = p
	}
	if m.cfg.FallbackApp == "" {
		m.cfg.FallbackApp = "game_generative"
	}
}

func (m *Manager) saveConfigLocked() {
	if m.cfgPath == "" {
		return
	}
	_ = os.MkdirAll(filepath.Dir(m.cfgPath), 0755)
	data, err := json.MarshalIndent(m.cfg, "", "  ")
	if err == nil {
		_ = os.WriteFile(m.cfgPath, data, 0644)
	}
}

func (m *Manager) seedBuiltInProfiles() {
	m.mu.Lock()
	defer m.mu.Unlock()

	builtins := []GameProfile{
		{
			ID: "steam_1086940", Name: "Baldur's Gate 3", Platform: "steam", Kind: "game", Category: "RPG & Fantasy",
			SteamAppID: "1086940", Executables: []string{"bg3.exe", "bg3_dx11.exe", "bg3"}, InstallDir: "Baldurs Gate 3",
			Effect: "game_bg3_tactical", Enabled: true, AutoDetected: true,
		},
		{
			ID: "steam_284160", Name: "BeamNG.drive", Platform: "steam", Kind: "game", Category: "Racing & Sim",
			SteamAppID: "284160", Executables: []string{"BeamNG.drive.x64.exe", "BeamNG.drive.x64", "BeamNG.drive.exe"}, InstallDir: "BeamNG.drive",
			Effect: "game_beamng_telemetry", Enabled: true, AutoDetected: true,
		},
		{
			ID: "steam_108600", Name: "Project Zomboid", Platform: "steam", Kind: "game", Category: "Survival & Horror",
			SteamAppID: "108600", Executables: []string{"ProjectZomboid64", "ProjectZomboid64.exe", "ProjectZomboid32.exe"}, InstallDir: "ProjectZomboid",
			Effect: "game_zomboid_survival", Enabled: true, AutoDetected: true,
		},
	}

	allSeeds := append(builtins, universalCatalogEntries...)
	changed := false
	for _, b := range allSeeds {
		th := redragon.SynthesizeContextTheme(b.ID, b.Name, b.Platform, b.Kind, b.Category)
		if b.Kind == "" {
			b.Kind = th.Kind
		}
		if b.Category == "" {
			b.Category = th.Category
		}
		if b.Effect == "" {
			b.Effect = th.RecommendedEffect
		}
		b.Enabled = true
		b.AutoDetected = true
		if existing, exists := m.cfg.Profiles[b.ID]; !exists {
			m.cfg.Profiles[b.ID] = b
			changed = true
		} else {
			updated := false
			if len(existing.Executables) == 0 && len(b.Executables) > 0 {
				existing.Executables = b.Executables
				updated = true
			}
			if len(existing.WindowMatch) == 0 && len(b.WindowMatch) > 0 {
				existing.WindowMatch = b.WindowMatch
				updated = true
			}
			if existing.Kind == "" {
				existing.Kind = b.Kind
				updated = true
			}
			if existing.Category == "" {
				existing.Category = b.Category
				updated = true
			}
			if updated {
				m.cfg.Profiles[b.ID] = existing
				changed = true
			}
		}
	}
	if changed {
		m.saveConfigLocked()
	}
}

// InferDefaultEffectForGame picks a bespoke theme or flagship HUD for any game.
func InferDefaultEffectForGame(name, platform, exe string) string {
	return InferDefaultEffectForContext(name, platform, exe, "game")
}

// InferDefaultEffectForContext returns the optimal lighting effect for any game, emulator, ROM, or app.
func InferDefaultEffectForContext(name, platform, exe, kind string) string {
	th := redragon.SynthesizeContextTheme(sanitizeID(platform+"_"+name), name, platform, kind, "")
	if th.RecommendedEffect != "" {
		return th.RecommendedEffect
	}
	return "game_generative"
}

func (m *Manager) Start() {
	m.ctx, m.cancel = context.WithCancel(context.Background())
	go m.watchLoop(m.ctx)
}

func (m *Manager) Stop() {
	if m.cancel != nil {
		m.cancel()
	}
}

func (m *Manager) GetConfig() GamesConfig {
	m.mu.RLock()
	defer m.mu.RUnlock()

	profilesCopy := make(map[string]GameProfile, len(m.cfg.Profiles))
	for k, v := range m.cfg.Profiles {
		profilesCopy[k] = v
	}
	cfgCopy := m.cfg
	cfgCopy.Profiles = profilesCopy
	return cfgCopy
}

func (m *Manager) GetStats() ProfileStats {
	m.mu.RLock()
	defer m.mu.RUnlock()

	st := ProfileStats{
		TotalROMs:  len(m.romCatalog),
		ROMSystems: append([]ROMSystemSummary(nil), m.romSystems...),
	}
	for _, p := range m.cfg.Profiles {
		st.TotalProfiles++
		if p.Installed {
			st.InstalledProfiles++
		}
		switch p.Kind {
		case "app":
			st.AppProfiles++
		case "emulator":
			st.EmulatorProfiles++
		default:
			st.GameProfiles++
		}
	}
	return st
}

func (m *Manager) GetProfilesSorted() []GameProfile {
	m.mu.RLock()
	defer m.mu.RUnlock()

	list := make([]GameProfile, 0, len(m.cfg.Profiles))
	for _, p := range m.cfg.Profiles {
		th := redragon.SynthesizeContextTheme(p.ID, p.Name, p.Platform, p.Kind, p.Category)
		if p.Kind == "" {
			p.Kind = th.Kind
		}
		if p.Category == "" {
			p.Category = th.Category
		}
		p.GenerativeTheme = th
		list = append(list, p)
	}
	sort.Slice(list, func(i, j int) bool {
		if list[i].Installed != list[j].Installed {
			return list[i].Installed
		}
		if list[i].Kind != list[j].Kind {
			rank := map[string]int{"game": 0, "emulator": 1, "app": 2}
			return rank[list[i].Kind] < rank[list[j].Kind]
		}
		return strings.ToLower(list[i].Name) < strings.ToLower(list[j].Name)
	})
	return list
}

// SearchROMs queries the in-memory ES-DE & RetroArch ROM index and synthesizes each match's
// bespoke GenerativeTheme on the fly without storing 38k objects in games.json.
func (m *Manager) SearchROMs(system, query string, offset, limit int) ([]map[string]interface{}, int) {
	m.mu.RLock()
	roms := m.romCatalog
	m.mu.RUnlock()

	if limit <= 0 {
		limit = 60
	} else if limit > 250 {
		limit = 250
	}
	if offset < 0 {
		offset = 0
	}

	sysLow := strings.ToLower(strings.TrimSpace(system))
	qLow := strings.ToLower(strings.TrimSpace(query))

	var matched []ROMEntry
	for _, r := range roms {
		if sysLow != "" && sysLow != "all" && !strings.EqualFold(r.System, sysLow) {
			continue
		}
		if qLow != "" && !strings.Contains(strings.ToLower(r.Name), qLow) &&
			!strings.Contains(strings.ToLower(r.SystemName), qLow) &&
			!strings.Contains(strings.ToLower(r.Path), qLow) {
			continue
		}
		matched = append(matched, r)
	}

	total := len(matched)
	if offset >= total {
		return nil, total
	}
	end := offset + limit
	if end > total {
		end = total
	}

	out := make([]map[string]interface{}, 0, end-offset)
	for _, r := range matched[offset:end] {
		th := redragon.SynthesizeContextTheme(r.ID, r.Name, r.System, "game", "Retro & Emulation")
		out = append(out, map[string]interface{}{
			"id":               r.ID,
			"name":             r.Name,
			"system":           r.System,
			"system_name":      r.SystemName,
			"path":             r.Path,
			"source":           r.Source,
			"generative_theme": th,
		})
	}
	return out, total
}

func (m *Manager) lookupROMByStem(stemOrTitle, systemHint string) *ROMEntry {
	m.mu.RLock()
	defer m.mu.RUnlock()

	norm := strings.ToLower(cleanROMTitle(stemOrTitle))
	rawLow := strings.ToLower(strings.TrimSpace(stemOrTitle))
	if norm == "" && rawLow == "" {
		return nil
	}
	if systemHint != "" {
		if r, ok := m.romByStem[systemHint+"|"+rawLow]; ok {
			cp := *r
			return &cp
		}
		if r, ok := m.romByStem[systemHint+"|"+norm]; ok {
			cp := *r
			return &cp
		}
	}
	if r, ok := m.romByStem[rawLow]; ok {
		cp := *r
		return &cp
	}
	if r, ok := m.romByStem[norm]; ok {
		cp := *r
		return &cp
	}
	return nil
}

func (m *Manager) GetActiveStatus() ActiveGameStatus {
	m.mu.RLock()
	defer m.mu.RUnlock()
	st := m.active
	st.GenerativeTheme = redragon.GetActiveGameTheme()
	return st
}

func (m *Manager) SetAutoGameMode(enabled bool) {
	m.mu.Lock()
	m.cfg.AutoGameMode = enabled
	wasRunning := m.active.Running
	prev := m.previousEffect
	prevArgs := m.previousArgs
	restore := m.cfg.AutoRestore
	m.saveConfigLocked()
	m.mu.Unlock()

	if !enabled && wasRunning {
		m.mu.Lock()
		m.active.Running = false
		m.active.GameID = ""
		m.active.GameName = ""
		m.active.PID = 0
		m.mu.Unlock()
		if restore && prev != "" && m.engine != nil {
			_ = m.engine.Start(prev, prevArgs)
		}
		m.notifyChange()
	}
}

func (m *Manager) UpdateSettings(autoGame, autoApp *bool, appStyle *string, autoRestore, notifySwitch *bool) {
	m.mu.Lock()
	if autoGame != nil {
		m.cfg.AutoGameMode = *autoGame
	}
	if autoApp != nil {
		m.cfg.AutoAppMode = *autoApp
	}
	if appStyle != nil {
		switch strings.ToLower(strings.TrimSpace(*appStyle)) {
		case AppSwitchWaves, AppSwitchFull, AppSwitchOff:
			m.cfg.AppSwitchStyle = strings.ToLower(strings.TrimSpace(*appStyle))
			m.cfg.AutoAppMode = m.cfg.AppSwitchStyle != AppSwitchOff
		}
	}
	if autoRestore != nil {
		m.cfg.AutoRestore = *autoRestore
	}
	if notifySwitch != nil {
		m.cfg.NotifyOnSwitch = *notifySwitch
	}
	enabledGame := m.cfg.AutoGameMode
	m.saveConfigLocked()
	m.mu.Unlock()

	if !enabledGame {
		m.SetAutoGameMode(false)
	}
}

// PreviewProfile immediately activates any game, ROM, emulator, or desktop app's bespoke theme
// and lighting effect across the rig and 8BitDo controller.
func (m *Manager) PreviewProfile(idOrName string, forceGenerative bool) (GameProfile, redragon.GameGenerativeTheme) {
	q := strings.TrimSpace(idOrName)
	qLow := strings.ToLower(q)

	var chosen *GameProfile
	m.mu.RLock()
	if p, ok := m.cfg.Profiles[q]; ok {
		cp := p
		chosen = &cp
	} else {
		for _, p := range m.cfg.Profiles {
			if strings.EqualFold(p.Name, q) || strings.Contains(strings.ToLower(p.Name), qLow) {
				cp := p
				chosen = &cp
				break
			}
		}
	}
	if chosen == nil {
		for _, r := range m.romCatalog {
			if strings.EqualFold(r.ID, q) || strings.EqualFold(r.Name, q) || strings.Contains(strings.ToLower(r.Name), qLow) {
				chosen = &GameProfile{
					ID:           r.ID,
					Name:         r.Name,
					Platform:     r.System,
					Kind:         "game",
					Category:     "Retro & Emulation",
					Source:       r.Source,
					Installed:    true,
					Effect:       "game_generative",
					Enabled:      true,
					AutoDetected: true,
				}
				break
			}
		}
	}
	m.mu.RUnlock()

	if chosen == nil {
		chosen = &GameProfile{
			ID:           "preview_" + sanitizeID(q),
			Name:         q,
			Platform:     "custom",
			Kind:         "game",
			Installed:    false,
			Effect:       "game_generative",
			Enabled:      true,
			AutoDetected: false,
		}
	}

	th := redragon.SetActiveContext(chosen.ID, chosen.Name, chosen.Platform, chosen.Kind, chosen.Category)
	chosen.GenerativeTheme = th
	eff := chosen.Effect
	if forceGenerative || eff == "" {
		eff = "game_generative"
	}
	if m.engine != nil {
		_ = m.engine.Start(eff, nil)
	}
	m.notifyChange()
	return *chosen, th
}

func (m *Manager) UpsertProfile(p GameProfile) GameProfile {
	m.mu.Lock()
	if p.ID == "" {
		p.ID = sanitizeID(p.Platform + "_" + p.Name)
	}
	existing, exists := m.cfg.Profiles[p.ID]
	if exists {
		if p.Name == "" {
			p.Name = existing.Name
		}
		if p.Platform == "" {
			p.Platform = existing.Platform
		}
		if p.Kind == "" {
			p.Kind = existing.Kind
		}
		if p.Category == "" {
			p.Category = existing.Category
		}
		if p.Source == "" {
			p.Source = existing.Source
		}
		if !p.Installed {
			p.Installed = existing.Installed
		}
		if p.SteamAppID == "" {
			p.SteamAppID = existing.SteamAppID
		}
		if len(p.Executables) == 0 {
			p.Executables = existing.Executables
		}
		if len(p.MatchTokens) == 0 {
			p.MatchTokens = existing.MatchTokens
		}
		if len(p.WindowMatch) == 0 {
			p.WindowMatch = existing.WindowMatch
		}
		if p.InstallDir == "" {
			p.InstallDir = existing.InstallDir
		}
		if p.LastPlayed == "" {
			p.LastPlayed = existing.LastPlayed
		}
	}
	if p.Effect == "" {
		p.Effect = InferDefaultEffectForContext(p.Name, p.Platform, "", p.Kind)
	}
	th := redragon.SynthesizeContextTheme(p.ID, p.Name, p.Platform, p.Kind, p.Category)
	p.GenerativeTheme = th
	if p.Kind == "" {
		p.Kind = th.Kind
	}
	if p.Category == "" {
		p.Category = th.Category
	}
	m.cfg.Profiles[p.ID] = p
	m.saveConfigLocked()
	activeGameID := m.active.GameID
	isGameRunning := m.active.Running
	m.mu.Unlock()

	if isGameRunning && activeGameID == p.ID && p.Enabled && m.engine != nil {
		_ = m.engine.Start(p.Effect, nil)
		m.mu.Lock()
		m.active.ActiveEffect = p.Effect
		m.mu.Unlock()
		m.notifyChange()
	}

	return p
}

func (m *Manager) DeleteProfile(id string) bool {
	m.mu.Lock()
	defer m.mu.Unlock()
	if _, ok := m.cfg.Profiles[id]; !ok {
		return false
	}
	delete(m.cfg.Profiles, id)
	m.saveConfigLocked()
	return true
}

func (m *Manager) notifyChange() {
	if m.onStateChange != nil {
		m.onStateChange(m.GetActiveStatus())
	}
}

// ScanInstalledGames discovers games, emulators, ROM systems, and desktop apps across Windows/Linux,
// populating profiles and rebuilding the in-memory ES-DE + RetroArch ROM lookup index.
func (m *Manager) ScanInstalledGames() int {
	home, err := os.UserHomeDir()
	if err != nil {
		return 0
	}

	installedExes := make(map[string]string)
	var discovered []GameProfile
	discovered = append(discovered, scanSteamLibraries(home)...)
	discovered = append(discovered, scanWindowsInstalledSoftware(installedExes)...)
	discovered = append(discovered, scanDesktopGameShortcuts(home)...)
	discovered = append(discovered, scanLutrisGames(home)...)
	discovered = append(discovered, scanHeroicGames(home)...)
	discovered = append(discovered, scanScummVMGames(home)...)

	emuProfiles, roms, romSummaries := m.scanESDEAndRetroArch(home, installedExes)
	discovered = append(discovered, emuProfiles...)

	// Build fast ROM lookup maps by cleaned stem & raw stem
	byStem := make(map[string]*ROMEntry, len(roms)*2)
	for i := range roms {
		r := &roms[i]
		cleanKey := strings.ToLower(cleanROMTitle(r.Name))
		if r.System != "" && cleanKey != "" {
			byStem[r.System+"|"+cleanKey] = r
		}
		if r.System != "" && r.StemLower != "" {
			byStem[r.System+"|"+r.StemLower] = r
		}
		if cleanKey != "" {
			if _, exists := byStem[cleanKey]; !exists {
				byStem[cleanKey] = r
			}
		}
		if r.StemLower != "" {
			if _, exists := byStem[r.StemLower]; !exists {
				byStem[r.StemLower] = r
			}
		}
	}

	m.mu.Lock()
	defer m.mu.Unlock()

	m.romCatalog = roms
	m.romSystems = romSummaries
	m.romByStem = byStem

	// Index existing profiles by normalized compact name & executables for clean deduplication
	byNameLower := make(map[string]string, len(m.cfg.Profiles))
	for id, p := range m.cfg.Profiles {
		byNameLower[compactNameKey(p.Name)] = id
	}

	added := 0
	for _, d := range discovered {
		th := redragon.SynthesizeContextTheme(d.ID, d.Name, d.Platform, d.Kind, d.Category)
		if d.Kind == "" {
			d.Kind = th.Kind
		}
		if d.Category == "" {
			d.Category = th.Category
		}
		if d.Effect == "" {
			d.Effect = th.RecommendedEffect
		}
		if d.SteamAppID == "431960" || strings.Contains(strings.ToLower(d.Name), "wallpaper engine") {
			d.Kind = "app"
			d.Category = "Creative & Media"
		}

		targetID := d.ID
		if _, exists := m.cfg.Profiles[targetID]; !exists {
			if altID, ok := byNameLower[compactNameKey(d.Name)]; ok {
				targetID = altID
			}
		}

		if existing, exists := m.cfg.Profiles[targetID]; exists {
			updated := false
			if d.Installed && !existing.Installed {
				existing.Installed = true
				updated = true
			}
			if d.ROMCount > 0 && existing.ROMCount != d.ROMCount {
				existing.ROMCount = d.ROMCount
				updated = true
			}
			if existing.InstallDir == "" && d.InstallDir != "" {
				existing.InstallDir = d.InstallDir
				updated = true
			}
			if existing.SteamAppID == "" && d.SteamAppID != "" {
				existing.SteamAppID = d.SteamAppID
				updated = true
			}
			if existing.Source == "" || existing.Source == "catalog" {
				if d.Source != "" && d.Source != "catalog" {
					existing.Source = d.Source
					updated = true
				}
			}
			if len(existing.Executables) == 0 && len(d.Executables) > 0 {
				existing.Executables = d.Executables
				updated = true
			}
			if len(existing.WindowMatch) == 0 && len(d.WindowMatch) > 0 {
				existing.WindowMatch = d.WindowMatch
				updated = true
			}
			if updated {
				m.cfg.Profiles[targetID] = existing
			}
			continue
		}
		m.cfg.Profiles[targetID] = d
		byNameLower[compactNameKey(d.Name)] = targetID
		added++
	}
	if added > 0 || len(discovered) > 0 {
		m.saveConfigLocked()
	}
	log.Printf("[games] Indexed %d profiles (+%d new) and %d ES-DE/RetroArch ROMs across %d console systems",
		len(m.cfg.Profiles), added, len(m.romCatalog), len(m.romSystems))
	return added
}

var vdfPathRegex = regexp.MustCompile(`"path"\s+"([^"]+)"`)
var acfKeyValRegex = regexp.MustCompile(`"([^"]+)"\s+"([^"]*)"`)

func scanSteamLibraries(home string) []GameProfile {
	var vdfCandidates = []string{
		filepath.Join(home, ".local", "share", "Steam", "steamapps", "libraryfolders.vdf"),
		filepath.Join(home, ".steam", "steam", "steamapps", "libraryfolders.vdf"),
		filepath.Join(home, ".var", "app", "com.valvesoftware.Steam", ".local", "share", "Steam", "steamapps", "libraryfolders.vdf"),
		`C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf`,
		`C:\Program Files\Steam\steamapps\libraryfolders.vdf`,
	}

	libDirs := make(map[string]bool)
	for _, vdf := range vdfCandidates {
		data, err := os.ReadFile(vdf)
		if err != nil {
			continue
		}
		libDirs[filepath.Dir(vdf)] = true
		matches := vdfPathRegex.FindAllStringSubmatch(string(data), -1)
		for _, m := range matches {
			if len(m) >= 2 && m[1] != "" {
				cleanPath := strings.ReplaceAll(m[1], `\\`, `\`)
				libDirs[filepath.Join(cleanPath, "steamapps")] = true
			}
		}
	}

	// Scan every mounted drive letter (A..Z) dynamically so K:\SteamLibrary, etc. are always discovered
	drives := listAvailableDrives()
	if len(drives) == 0 {
		drives = []string{"C:", "D:", "E:", "F:", "G:", "K:"}
	}
	for _, drive := range drives {
		for _, sub := range []string{
			filepath.Join(drive, `SteamLibrary\steamapps`),
			filepath.Join(drive, `Program Files (x86)\Steam\steamapps`),
			filepath.Join(drive, `Games\SteamLibrary\steamapps`),
		} {
			if st, err := os.Stat(sub); err == nil && st.IsDir() {
				libDirs[sub] = true
			}
		}
	}

	if entries, err := os.ReadDir("/mnt"); err == nil {
		for _, e := range entries {
			if e.IsDir() {
				cand := filepath.Join("/mnt", e.Name(), "SteamLibrary", "steamapps")
				if st, err := os.Stat(cand); err == nil && st.IsDir() {
					libDirs[cand] = true
				}
			}
		}
	}

	var results []GameProfile
	seenAppID := make(map[string]bool)

	for steamappsDir := range libDirs {
		manifests, _ := filepath.Glob(filepath.Join(steamappsDir, "appmanifest_*.acf"))
		for _, mf := range manifests {
			data, err := os.ReadFile(mf)
			if err != nil {
				continue
			}
			kv := make(map[string]string)
			for _, match := range acfKeyValRegex.FindAllStringSubmatch(string(data), -1) {
				if len(match) >= 3 {
					kv[strings.ToLower(match[1])] = match[2]
				}
			}
			appID := kv["appid"]
			name := kv["name"]
			installDir := kv["installdir"]

			if appID == "" || name == "" || seenAppID[appID] || isIgnoredSteamApp(appID, name) {
				continue
			}
			seenAppID[appID] = true

			kind := "game"
			if appID == "431960" || strings.Contains(strings.ToLower(name), "wallpaper engine") {
				kind = "app"
			}

			results = append(results, GameProfile{
				ID:           "steam_" + appID,
				Name:         name,
				Platform:     "steam",
				Kind:         kind,
				Source:       "steam",
				Installed:    true,
				SteamAppID:   appID,
				InstallDir:   installDir,
				LaunchURI:    "steam://rungameid/" + appID,
				Effect:       InferDefaultEffectForContext(name, "steam", installDir, kind),
				Enabled:      true,
				AutoDetected: true,
			})
		}
	}

	return results
}

func isIgnoredSteamApp(appID, name string) bool {
	if ignoredSteamAppIDs[appID] {
		return true
	}
	lower := strings.ToLower(name)
	return strings.HasPrefix(lower, "proton ") ||
		strings.HasPrefix(lower, "proton_") ||
		strings.HasPrefix(lower, "proton-") ||
		strings.HasPrefix(lower, "steam linux runtime") ||
		strings.HasPrefix(lower, "steamlinuxruntime") ||
		strings.Contains(lower, "steamlinuxruntime") ||
		strings.Contains(lower, "pressure-vessel") ||
		strings.Contains(lower, "steamworks common redistributables") ||
		strings.Contains(lower, "directx")
}

var steamRunGameRegex = regexp.MustCompile(`steam://rungameid/(\d+)`)

func scanDesktopGameShortcuts(home string) []GameProfile {
	dirs := []string{
		filepath.Join(home, ".local", "share", "applications"),
	}
	var results []GameProfile
	for _, dir := range dirs {
		files, _ := filepath.Glob(filepath.Join(dir, "*.desktop"))
		for _, f := range files {
			data, err := os.ReadFile(f)
			if err != nil {
				continue
			}
			var name, execLine, cats string
			scanner := bufio.NewScanner(bytes.NewReader(data))
			for scanner.Scan() {
				line := strings.TrimSpace(scanner.Text())
				if strings.HasPrefix(line, "Name=") && name == "" {
					name = strings.TrimPrefix(line, "Name=")
				} else if strings.HasPrefix(line, "Exec=") && execLine == "" {
					execLine = strings.TrimPrefix(line, "Exec=")
				} else if strings.HasPrefix(line, "Categories=") {
					cats = strings.TrimPrefix(line, "Categories=")
				}
			}
			if name == "" || execLine == "" {
				continue
			}
			if m := steamRunGameRegex.FindStringSubmatch(execLine); len(m) >= 2 {
				appID := m[1]
				if isIgnoredSteamApp(appID, name) {
					continue
				}
				results = append(results, GameProfile{
					ID:           "steam_" + appID,
					Name:         name,
					Platform:     "steam",
					Kind:         "game",
					Source:       "steam",
					Installed:    true,
					SteamAppID:   appID,
					Effect:       InferDefaultEffectForContext(name, "steam", "", "game"),
					Enabled:      true,
					AutoDetected: true,
				})
				continue
			}
			if strings.Contains(strings.ToLower(cats), "game") {
				lowerName := strings.ToLower(name)
				lowerExec := strings.ToLower(execLine)
				if strings.Contains(lowerName, "arcobocconotto") ||
					strings.Contains(lowerName, "rgb tray") ||
					strings.Contains(lowerExec, "rgbctl") ||
					strings.Contains(lowerExec, "rgb-tray") ||
					strings.Contains(lowerExec, "openrgb") {
					continue
				}
				platform := "native"
				switch {
				case strings.Contains(lowerExec, "dosbox"):
					platform = "dosbox"
				case strings.Contains(lowerExec, "lutris"):
					platform = "lutris"
				case strings.Contains(lowerExec, "heroic"):
					platform = "heroic"
				case strings.Contains(lowerExec, "wine") || strings.Contains(lowerExec, "bottles"):
					platform = "wine"
				case strings.Contains(lowerExec, "scummvm"):
					platform = "scummvm"
				case strings.Contains(lowerExec, "retroarch"):
					platform = "retroarch"
				}
				id := sanitizeID(platform + "_" + name)
				results = append(results, GameProfile{
					ID:           id,
					Name:         name,
					Platform:     platform,
					Kind:         "game",
					Source:       platform,
					Installed:    true,
					Effect:       InferDefaultEffectForContext(name, platform, execLine, "game"),
					Enabled:      true,
					AutoDetected: true,
				})
			}
		}
	}
	return results
}

func scanLutrisGames(home string) []GameProfile {
	dirs := []string{
		filepath.Join(home, ".config", "lutris", "games"),
		filepath.Join(home, ".var", "app", "net.lutris.Lutris", "config", "lutris", "games"),
	}
	var results []GameProfile
	for _, d := range dirs {
		files, _ := filepath.Glob(filepath.Join(d, "*.yml"))
		for _, f := range files {
			base := filepath.Base(f)
			slug := strings.TrimSuffix(base, ".yml")
			if idx := strings.LastIndex(slug, "-"); idx > 0 {
				if _, err := strconv.ParseInt(slug[idx+1:], 10, 64); err == nil {
					slug = slug[:idx]
				}
			}
			data, err := os.ReadFile(f)
			if err != nil {
				continue
			}
			var exePath string
			scanner := bufio.NewScanner(bytes.NewReader(data))
			for scanner.Scan() {
				line := strings.TrimSpace(scanner.Text())
				if strings.HasPrefix(line, "exe:") {
					exePath = strings.Trim(strings.TrimPrefix(line, "exe:"), " \"'")
				}
			}
			title := prettifySlug(slug)
			var exes []string
			if exePath != "" {
				exes = append(exes, filepath.Base(exePath))
			}
			results = append(results, GameProfile{
				ID:           sanitizeID("lutris_" + slug),
				Name:         title,
				Platform:     "lutris",
				Kind:         "game",
				Source:       "lutris",
				Installed:    true,
				Executables:  exes,
				MatchTokens:  []string{slug},
				Effect:       InferDefaultEffectForContext(title, "lutris", exePath, "game"),
				Enabled:      true,
				AutoDetected: true,
			})
		}
	}
	return results
}

func scanHeroicGames(home string) []GameProfile {
	roots := []string{
		filepath.Join(home, ".config", "heroic"),
		filepath.Join(home, ".var", "app", "com.heroicgameslauncher.hgl", "config", "heroic"),
	}
	var results []GameProfile
	for _, r := range roots {
		sideloadPath := filepath.Join(r, "sideload_apps", "library.json")
		if data, err := os.ReadFile(sideloadPath); err == nil {
			var parsed struct {
				Games []struct {
					AppName string `json:"app_name"`
					Title   string `json:"title"`
					Install struct {
						Executable string `json:"executable"`
					} `json:"install"`
				} `json:"games"`
			}
			if json.Unmarshal(data, &parsed) == nil {
				for _, g := range parsed.Games {
					if g.Title == "" {
						continue
					}
					var exes []string
					if g.Install.Executable != "" {
						exes = append(exes, filepath.Base(g.Install.Executable))
					}
					results = append(results, GameProfile{
						ID:           sanitizeID("heroic_" + g.Title),
						Name:         g.Title,
						Platform:     "heroic",
						Kind:         "game",
						Source:       "heroic",
						Installed:    true,
						Executables:  exes,
						MatchTokens:  []string{g.AppName},
						Effect:       InferDefaultEffectForContext(g.Title, "heroic", g.Install.Executable, "game"),
						Enabled:      true,
						AutoDetected: true,
					})
				}
			}
		}
	}
	return results
}

func scanScummVMGames(home string) []GameProfile {
	var paths = []string{
		filepath.Join(home, ".config", "scummvm", "scummvm.ini"),
		filepath.Join(home, ".var", "app", "org.scummvm.ScummVM", "config", "scummvm", "scummvm.ini"),
	}
	if appData := os.Getenv("APPDATA"); appData != "" {
		paths = append(paths, filepath.Join(appData, "ScummVM", "scummvm.ini"))
	}
	var results []GameProfile
	for _, p := range paths {
		data, err := os.ReadFile(p)
		if err != nil {
			continue
		}
		var currentSec, desc string
		scanner := bufio.NewScanner(bytes.NewReader(data))
		flush := func() {
			if currentSec != "" && currentSec != "scummvm" && desc != "" {
				results = append(results, GameProfile{
					ID:           sanitizeID("scummvm_" + currentSec),
					Name:         desc,
					Platform:     "scummvm",
					Kind:         "game",
					Category:     "Retro & Emulation",
					Source:       "scummvm",
					Installed:    true,
					MatchTokens:  []string{currentSec},
					Effect:       InferDefaultEffectForContext(desc, "scummvm", currentSec, "game"),
					Enabled:      true,
					AutoDetected: true,
				})
			}
		}
		for scanner.Scan() {
			line := strings.TrimSpace(scanner.Text())
			if strings.HasPrefix(line, "[") && strings.HasSuffix(line, "]") {
				flush()
				currentSec = strings.TrimSuffix(strings.TrimPrefix(line, "["), "]")
				desc = ""
			} else if strings.HasPrefix(line, "description=") {
				desc = strings.TrimPrefix(line, "description=")
			}
		}
		flush()
	}
	return results
}

func (m *Manager) watchLoop(ctx context.Context) {
	ticker := time.NewTicker(2 * time.Second)
	defer ticker.Stop()

	scanCounter := 0
	for {
		select {
		case <-ctx.Done():
			return
		case <-ticker.C:
			scanCounter++
			if scanCounter%45 == 0 {
				m.ScanInstalledGames()
			}
			m.evaluateRunningProcesses()
		}
	}
}

type detectedProc struct {
	pid           int
	procName      string
	platform      string
	kind          string
	category      string
	steamAppID    string
	gameTitle     string
	exeBase       string
	installDir    string
	windowTitle   string
	consoleSystem string
	emulatorName  string
	romName       string
	matchedProf   *GameProfile
}

func isDedicatedMusicEffectName(eff string) bool {
	return strings.HasPrefix(eff, "music_") || eff == "album_art_ambient" || eff == "audio_push"
}

func (m *Manager) evaluateRunningProcesses() {
	m.mu.RLock()
	autoGame := m.cfg.AutoGameMode
	autoApp := m.cfg.AutoAppMode
	appStyle := m.cfg.AppSwitchStyle
	autoRestore := m.cfg.AutoRestore
	notifySwitch := m.cfg.NotifyOnSwitch
	wasGameRunning := m.active.Running
	prevGameID := m.active.GameID
	wasAppRunning := m.active.AppRunning
	prevAppID := m.active.AppID
	m.mu.RUnlock()

	// 1. Evaluate Running Games / Emulators / ROMs
	var det *detectedProc
	if autoGame {
		det = m.detectActiveGameProcess()
	}

	if det != nil {
		prof := m.resolveOrCreateProfile(det)
		if prof.Enabled && (!wasGameRunning || prevGameID != prof.ID) {
			genTheme := redragon.SetActiveContext(prof.ID, prof.Name, prof.Platform, prof.Kind, prof.Category)
			m.mu.Lock()
			if !wasGameRunning && !wasAppRunning && m.engine != nil {
				cur := m.engine.Status()
				if cur != "" && cur != "off" && !strings.HasPrefix(cur, "notify_") {
					m.previousEffect = cur
					m.previousArgs = nil
				}
			}
			nowStr := time.Now().Format(time.RFC3339)
			prof.LastPlayed = nowStr
			prof.GenerativeTheme = genTheme
			if prof.Kind != "game" && prof.Kind != "emulator" {
				prof.Kind = "game"
			}
			// Do not permanently bloat games.json with dynamic individual ROM entries; only update saved profiles
			if _, exists := m.cfg.Profiles[prof.ID]; exists {
				m.cfg.Profiles[prof.ID] = prof
				m.saveConfigLocked()
			}

			m.active.Running = true
			m.active.GameID = prof.ID
			m.active.GameName = prof.Name
			m.active.Platform = prof.Platform
			m.active.Kind = prof.Kind
			m.active.Category = prof.Category
			m.active.ConsoleSystem = det.consoleSystem
			m.active.EmulatorName = det.emulatorName
			m.active.ROMName = det.romName
			m.active.ActiveEffect = prof.Effect
			m.active.GenerativeTheme = genTheme
			m.active.PID = det.pid
			m.active.ProcessName = det.procName
			m.active.DetectedSince = nowStr
			m.mu.Unlock()

			log.Printf("[games] Active Game/ROM: %s (%s | %s, PID %d) -> %s [%s]",
				prof.Name, prof.Platform, det.emulatorName, det.pid, prof.Effect, genTheme.Archetype)
			if m.engine != nil {
				_ = m.engine.Start(prof.Effect, nil)
			}
			if notifySwitch {
				sendDesktopNotify("Game Profile Active: "+prof.Name, fmt.Sprintf("%s -> %s", genTheme.Archetype, prof.Effect))
			}
			m.notifyChange()
		}
		return
	}

	// If a game just exited, restore previous effect cleanly
	if wasGameRunning {
		m.mu.Lock()
		exitedName := m.active.GameName
		prevEff := m.previousEffect
		prevArgs := m.previousArgs
		m.active.Running = false
		m.active.GameID = ""
		m.active.GameName = ""
		m.active.ConsoleSystem = ""
		m.active.EmulatorName = ""
		m.active.ROMName = ""
		m.active.PID = 0
		m.active.ProcessName = ""
		m.mu.Unlock()

		redragon.SetActiveGameContext("", "", "")
		log.Printf("[games] Game exited: %s -> restoring %s", exitedName, prevEff)
		if autoRestore && prevEff != "" && m.engine != nil {
			_ = m.engine.Start(prevEff, prevArgs)
		}
		m.notifyChange()
	}

	// 2. Evaluate Active Foreground Desktop Application (Browsers, IDEs, CAD, Slicers, Comms, Terminals, etc.)
	if !autoApp || appStyle == AppSwitchOff {
		if wasAppRunning {
			m.mu.Lock()
			m.active.AppRunning = false
			m.active.AppID = ""
			m.active.AppName = ""
			m.mu.Unlock()
			m.notifyChange()
		}
		return
	}

	fg := m.detectForegroundWindowWindows()
	if fg == nil {
		return
	}

	appProf := m.resolveOrCreateProfile(fg)
	if !appProf.Enabled {
		return
	}

	if prevAppID != appProf.ID || !wasAppRunning || fg.windowTitle != m.active.AppWindowTitle {
		// Require 1 consistent confirmation on brand new app switch to avoid alt-tab flicker
		if prevAppID != appProf.ID {
			if m.pendingAppID != appProf.ID {
				m.pendingAppID = appProf.ID
				m.pendingAppHits = 1
				return
			}
			m.pendingAppHits++
			if m.pendingAppHits < 2 {
				return
			}
		}

		th := redragon.SetActiveContext(appProf.ID, appProf.Name, appProf.Platform, appProf.Kind, appProf.Category)
		m.mu.Lock()
		m.active.AppRunning = true
		m.active.AppID = appProf.ID
		m.active.AppName = appProf.Name
		m.active.AppCategory = appProf.Category
		m.active.AppWindowTitle = fg.windowTitle
		m.active.AppPID = fg.pid
		m.active.AppProcessName = fg.procName
		m.active.AppEffect = appProf.Effect
		m.active.GenerativeTheme = th
		m.mu.Unlock()

		if appStyle == AppSwitchFull && m.engine != nil {
			cur := m.engine.Status()
			if !isDedicatedMusicEffectName(cur) {
				if !wasAppRunning && cur != "" && cur != "off" && !strings.HasPrefix(cur, "notify_") {
					m.mu.Lock()
					m.previousEffect = cur
					m.previousArgs = nil
					m.mu.Unlock()
				}
				_ = m.engine.Start(appProf.Effect, nil)
			}
		}
		m.notifyChange()
	}
}

func (m *Manager) resolveOrCreateProfile(det *detectedProc) GameProfile {
	m.mu.Lock()
	defer m.mu.Unlock()

	if det.matchedProf != nil {
		if p, ok := m.cfg.Profiles[det.matchedProf.ID]; ok {
			return p
		}
	}

	// Dynamic ROM loaded inside an emulator: return transient/rich profile without bloating games.json
	if det.romName != "" {
		id := "emu_" + sanitizeID(det.platform+"_"+det.romName)
		if existing, ok := m.cfg.Profiles[id]; ok {
			return existing
		}
		th := redragon.SynthesizeContextTheme(id, det.romName, det.platform, "game", "Retro & Emulation")
		return GameProfile{
			ID:              id,
			Name:            det.romName,
			Platform:        det.platform,
			Kind:            "game",
			Category:        "Retro & Emulation",
			Source:          "esde",
			Installed:       true,
			Effect:          th.RecommendedEffect,
			GenerativeTheme: th,
			Enabled:         true,
			AutoDetected:    true,
		}
	}

	if det.steamAppID != "" {
		id := "steam_" + det.steamAppID
		if p, ok := m.cfg.Profiles[id]; ok {
			return p
		}
		title := det.gameTitle
		if title == "" {
			title = "Steam Game (" + det.steamAppID + ")"
		}
		newProf := GameProfile{
			ID:           id,
			Name:         title,
			Platform:     "steam",
			Kind:         "game",
			Source:       "steam",
			Installed:    true,
			SteamAppID:   det.steamAppID,
			Executables:  nonEmptySlice(det.exeBase),
			InstallDir:   det.installDir,
			Effect:       InferDefaultEffectForContext(title, "steam", det.exeBase, "game"),
			Enabled:      true,
			AutoDetected: true,
		}
		m.cfg.Profiles[id] = newProf
		m.saveConfigLocked()
		return newProf
	}

	id := sanitizeID(det.platform + "_" + det.gameTitle)
	if p, ok := m.cfg.Profiles[id]; ok {
		return p
	}
	eff := InferDefaultEffectForContext(det.gameTitle, det.platform, det.exeBase, det.kind)
	th := redragon.SynthesizeContextTheme(id, det.gameTitle, det.platform, det.kind, det.category)
	newProf := GameProfile{
		ID:              id,
		Name:            det.gameTitle,
		Platform:        det.platform,
		Kind:            th.Kind,
		Category:        th.Category,
		Source:          "live_window",
		Installed:       true,
		Executables:     nonEmptySlice(det.exeBase),
		Effect:          eff,
		GenerativeTheme: th,
		Enabled:         true,
		AutoDetected:    true,
	}
	m.cfg.Profiles[id] = newProf
	m.saveConfigLocked()
	return newProf
}

func (m *Manager) detectActiveGameProcess() *detectedProc {
	if det := m.detectActiveGameProcessWindows(); det != nil {
		return det
	}
	entries, err := os.ReadDir("/proc")
	if err != nil {
		return nil
	}

	myPID := os.Getpid()
	m.mu.RLock()
	profiles := make([]GameProfile, 0, len(m.cfg.Profiles))
	for _, p := range m.cfg.Profiles {
		profiles = append(profiles, p)
	}
	m.mu.RUnlock()

	var fallbackCandidate *detectedProc
	for _, e := range entries {
		if !e.IsDir() {
			continue
		}
		pid, err := strconv.Atoi(e.Name())
		if err != nil || pid <= 300 || pid == myPID {
			continue
		}
		procDir := filepath.Join("/proc", e.Name())
		commBytes, err := os.ReadFile(filepath.Join(procDir, "comm"))
		if err != nil {
			continue
		}
		comm := strings.TrimSpace(string(commBytes))
		commLower := strings.ToLower(comm)
		if isCommonSystemProcess(commLower) {
			continue
		}
		cmdBytes, err := os.ReadFile(filepath.Join(procDir, "cmdline"))
		if err != nil || len(cmdBytes) == 0 {
			continue
		}
		args := splitNullStrings(cmdBytes)
		if len(args) == 0 {
			continue
		}
		fullCmd := strings.Join(args, " ")
		fullCmdLower := strings.ToLower(fullCmd)

		if emu := findEmulatorByExe(comm); emu != nil {
			romTitle := extractEmulatorROM(commLower, args)
			if romTitle != "" {
				return &detectedProc{
					pid: pid, procName: comm, platform: emu.Platform, kind: "game",
					category: "Retro & Emulation", gameTitle: romTitle, exeBase: comm,
					emulatorName: emu.Name, romName: romTitle,
				}
			}
		}

		for i := range profiles {
			p := &profiles[i]
			if !p.Enabled || p.Kind == "app" {
				continue
			}
			for _, exe := range p.Executables {
				exeLower := strings.ToLower(exe)
				if exeLower != "" && (commLower == exeLower || strings.HasSuffix(strings.ToLower(args[0]), "/"+exeLower)) {
					return &detectedProc{pid: pid, procName: comm, platform: p.Platform, steamAppID: p.SteamAppID, gameTitle: p.Name, exeBase: exe, matchedProf: p}
				}
			}
			for _, tok := range p.MatchTokens {
				if tok != "" && strings.Contains(fullCmdLower, strings.ToLower(tok)) {
					return &detectedProc{pid: pid, procName: comm, platform: p.Platform, steamAppID: p.SteamAppID, gameTitle: p.Name, matchedProf: p}
				}
			}
		}

		if idx := strings.Index(fullCmd, "AppId="); idx >= 0 {
			rest := fullCmd[idx+6:]
			if end := strings.IndexAny(rest, " \t\n"); end > 0 {
				rest = rest[:end]
			}
			if rest != "" && !ignoredSteamAppIDs[rest] {
				title, installDir := m.lookupSteamGameInfo(rest, fullCmd)
				return &detectedProc{pid: pid, procName: comm, platform: "steam", steamAppID: rest, gameTitle: title, installDir: installDir}
			}
		}
		if winExe, winTitle := extractWineGameExe(args); winExe != "" {
			fallbackCandidate = &detectedProc{pid: pid, procName: winExe, platform: "wine", gameTitle: winTitle, exeBase: winExe}
		}
	}
	return fallbackCandidate
}

func (m *Manager) lookupSteamGameInfo(appID, fullCmd string) (title, installDir string) {
	m.mu.RLock()
	if p, ok := m.cfg.Profiles["steam_"+appID]; ok {
		m.mu.RUnlock()
		return p.Name, p.InstallDir
	}
	m.mu.RUnlock()
	if dir, _ := extractSteamCommonGame([]string{fullCmd}); dir != "" {
		return dir, dir
	}
	return "Steam Game (" + appID + ")", ""
}

func extractSteamCommonGame(args []string) (installDir, exeName string) {
	for _, a := range args {
		norm := strings.ReplaceAll(a, "\\", "/")
		lower := strings.ToLower(norm)
		if idx := strings.Index(lower, "/steamapps/common/"); idx >= 0 {
			rest := norm[idx+len("/steamapps/common/"):]
			parts := strings.Split(rest, "/")
			if len(parts) > 0 && parts[0] != "" {
				return parts[0], parts[len(parts)-1]
			}
		}
	}
	return "", ""
}

func extractWineGameExe(args []string) (exeBase, gameTitle string) {
	for _, a := range args {
		trimmed := strings.TrimSpace(a)
		if !strings.HasSuffix(strings.ToLower(trimmed), ".exe") {
			continue
		}
		norm := strings.ReplaceAll(trimmed, "\\", "/")
		base := filepath.Base(norm)
		if ignoredWineProcesses[strings.ToLower(base)] {
			continue
		}
		return base, prettifySlug(strings.TrimSuffix(base, filepath.Ext(base)))
	}
	return "", ""
}

func extractEmulatorROM(commLower string, args []string) string {
	for i := len(args) - 1; i >= 1; i-- {
		a := strings.TrimSpace(args[i])
		if a == "" || strings.HasPrefix(a, "-") {
			continue
		}
		ext := strings.ToLower(filepath.Ext(a))
		switch ext {
		case ".iso", ".bin", ".cue", ".chd", ".rvz", ".wbfs", ".gcm", ".cso",
			".nes", ".sfc", ".smc", ".gb", ".gbc", ".gba", ".nds", ".n64", ".z64",
			".md", ".gen", ".smd", ".pce", ".zip", ".7z", ".wad", ".pk3", ".adf", ".d64":
			return cleanROMTitle(a)
		}
	}
	_ = commLower
	return ""
}

func isCommonSystemProcess(comm string) bool {
	switch comm {
	case "systemd", "kthreadd", "bash", "zsh", "sh", "fish", "svchost", "csrss", "smss", "wininit", "winlogon",
		"services", "lsass", "dwm", "fontdrvhost", "conhost", "sihost", "ctfmon", "taskhostw", "runtimebroker",
		"searchindexer", "searchhost", "shellexperiencehost", "startmenuexperiencehost", "lockapp",
		"arcobocconotto", "rgb-tray", "redragon-bridge", "rgbctl", "openrgb":
		return true
	}
	return strings.HasPrefix(comm, "kworker/") || strings.HasPrefix(comm, "migration/") || strings.HasPrefix(comm, "irq/")
}

func splitNullStrings(b []byte) []string {
	parts := bytes.Split(b, []byte{0})
	res := make([]string, 0, len(parts))
	for _, p := range parts {
		if len(p) > 0 {
			res = append(res, string(p))
		}
	}
	return res
}

func sanitizeID(s string) string {
	s = strings.ToLower(strings.TrimSpace(s))
	var b strings.Builder
	lastUnderscore := false
	for _, r := range s {
		if (r >= 'a' && r <= 'z') || (r >= '0' && r <= '9') {
			b.WriteRune(r)
			lastUnderscore = false
		} else if !lastUnderscore {
			b.WriteByte('_')
			lastUnderscore = true
		}
	}
	return strings.Trim(b.String(), "_")
}

func prettifySlug(s string) string {
	s = strings.ReplaceAll(s, "_", " ")
	s = strings.ReplaceAll(s, "-", " ")
	words := strings.Fields(s)
	for i, w := range words {
		if len(w) > 0 {
			words[i] = strings.ToUpper(w[:1]) + w[1:]
		}
	}
	return strings.Join(words, " ")
}

func nonEmptySlice(s string) []string {
	if s == "" {
		return nil
	}
	return []string{s}
}

func sendDesktopNotify(title, msg string) {
	if runtime.GOOS == "windows" {
		return
	}
	_ = exec.Command("notify-send", "-a", "arcobocconotto", "-i", "arcobocconotto", title, msg).Run()
}
