package tray

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"net/url"
	"os"
	"os/exec"
	"os/signal"
	"path/filepath"
	"runtime"
	"strings"
	"sync"
	"sync/atomic"
	"syscall"
	"time"

	"arcobocconotto/pkg/cli"
	"arcobocconotto/pkg/effects"
	"arcobocconotto/pkg/redragon"
	"fyne.io/systray"
)

type TrayApp struct {
	cfg            *cli.Config
	ctx            context.Context
	cancel         context.CancelFunc
	ready          atomic.Bool
	mu             sync.RWMutex
	lastEffect     string
	previousEffect string
	effectItems    map[string]*systray.MenuItem
	nm             *NotificationManager
	mm             *MusicManager
	kbdBridge      *redragon.BridgeServer

	mHeader            *systray.MenuItem
	mStatus            *systray.MenuItem
	mBrightnessStatus  *systray.MenuItem
	mExhaustStatus     *systray.MenuItem
	mGameStatus        *systray.MenuItem
	mCopilotController *systray.MenuItem
	mCopilotTarget     *systray.MenuItem
	mOff               *systray.MenuItem
	activeGameID       string
	activeGameName     string
	exhaustModeItems        map[string]*systray.MenuItem
	brightPresetItems       map[string]*systray.MenuItem
	brightMinItems          map[int]*systray.MenuItem
	brightMaxItems          map[int]*systray.MenuItem
	brightSleepDimItems     map[int]*systray.MenuItem
	brightSleepTimeoutItems map[int]*systray.MenuItem
	brightSleepFadeItems    map[int]*systray.MenuItem
	mBrightSleepToggle      *systray.MenuItem
	copilotCtrlItems        map[string]*systray.MenuItem
	copilotTargetItems      map[int]*systray.MenuItem
	mControllerStatus       *systray.MenuItem
	ctlInfluenceItems       map[string]*systray.MenuItem
	ctlLEDModeItems         map[string]*systray.MenuItem
	ctlLEDColorItems        map[string]*systray.MenuItem
	ctlIntensityItems       map[int]*systray.MenuItem
	mCtlWakeToggle          *systray.MenuItem
	mCtlExhaustToggle       *systray.MenuItem
}

type EffectDef struct {
	ID    string
	Label string
}

type ColorPreset struct {
	Name string
	Hex  string
}

var solidColors = []ColorPreset{
	{Name: "Crypton Teal", Hex: "00F0FF"},
	{Name: "Hot Magenta", Hex: "FF0055"},
	{Name: "Electric Purple", Hex: "8000FF"},
	{Name: "Cyber Cyan", Hex: "00FFFF"},
	{Name: "Neon Yellow", Hex: "FFE600"},
	{Name: "Sunset Orange", Hex: "FF6600"},
	{Name: "Ruby Red", Hex: "FF0000"},
	{Name: "Phosphor Green", Hex: "00FF41"},
	{Name: "Diamond White", Hex: "FFFFFF"},
	{Name: "Golden Amber", Hex: "FFAA33"},
	{Name: "Ice Frost", Hex: "66CCFF"},
	{Name: "Deep Navy", Hex: "002288"},
}

func acquireSingleInstanceLock() (*os.File, error) {
	runtimeDir := os.Getenv("XDG_RUNTIME_DIR")
	if runtimeDir == "" {
		runtimeDir = os.TempDir()
	}
	lockPath := filepath.Join(runtimeDir, "arcobocconotto-tray.lock")
	lockFile, err := os.OpenFile(lockPath, os.O_CREATE|os.O_RDWR, 0600)
	if err != nil {
		return nil, fmt.Errorf("failed to open lock file: %w", err)
	}

	err = lockFileNonBlocking(lockFile)
	if err != nil {
		_ = lockFile.Close()
		return nil, fmt.Errorf("another instance of rgb-tray is already running")
	}

	_ = lockFile.Truncate(0)
	_, _ = lockFile.WriteString(fmt.Sprintf("%d\n", os.Getpid()))
	return lockFile, nil
}

func RunTray() {
	initSystemTheme()
	lock, err := acquireSingleInstanceLock()
	if err != nil {
		ensureDaemonRunning()
		if popupExistingTrayMenu() {
			log.Printf("[tray] Existing instance found; popped open tray menu.")
			return
		}
		log.Printf("[tray] %v. Exiting.", err)
		return
	}
	defer func() {
		_ = unlockFile(lock)
		_ = lock.Close()
	}()

	go ensureDaemonRunning()

	cfg, err := cli.LoadConfig()
	if err != nil {
		log.Printf("[tray] Warning: %v (will retry on API calls)", err)
	}

	ctx, cancel := context.WithCancel(context.Background())
	bridge, err := redragon.StartBridgeServer("127.0.0.1:7744")
	if err != nil {
		log.Printf("[tray] Notice: Redragon bridge: %v", err)
	}

	app := &TrayApp{
		cfg:         cfg,
		ctx:         ctx,
		cancel:      cancel,
		effectItems: make(map[string]*systray.MenuItem),
		kbdBridge:   bridge,
	}

	app.mm = NewMusicManager(app)
	app.mm.Start()

	sigCh := make(chan os.Signal, 1)
	signal.Notify(sigCh, os.Interrupt, syscall.SIGTERM)
	go func() {
		<-sigCh
		cancel()
		systray.Quit()
	}()

	// Wait for Windows Explorer (Shell_TrayWnd + TrayNotifyWnd) before calling systray.Run
	// so early logon triggers never fail Shell_NotifyIconW(NIM_ADD).
	waitForSystemTrayReady()

	// Watchdog: if fyne.io/systray still failed initInstance() during early Windows logon
	// (leaving onReady uncalled), cleanly release the lock/bridge and respawn rgb-tray.
	go func() {
		time.Sleep(4 * time.Second)
		if !app.ready.Load() {
			log.Printf("[tray] systray onReady did not fire within 4s (Shell_NotifyIconW busy at logon); respawning tray...")
			cancel()
			if app.mm != nil {
				app.mm.Stop()
			}
			if app.kbdBridge != nil {
				_ = app.kbdBridge.Close()
			}
			_ = unlockFile(lock)
			_ = lock.Close()
			respawnSelfTray()
			os.Exit(0)
		}
	}()

	systray.Run(app.onReady, app.onExit)
}

func (a *TrayApp) onReady() {
	a.ready.Store(true)
	syncSystemTheme(true)
	systray.SetIcon(TrayIcon)
	systray.SetTitle("arcobocconotto")
	systray.SetTooltip("arcobocconotto RGB Lighting Controller")

	// Re-assert tray icon a few seconds after logon in case Windows 11 Explorer recreates the taskbar
	go func() {
		for _, delay := range []time.Duration{3 * time.Second, 8 * time.Second} {
			select {
			case <-a.ctx.Done():
				return
			case <-time.After(delay):
				reassertSystemTrayIcon()
				systray.SetIcon(TrayIcon)
			}
		}
	}()

	// Header section
	a.mHeader = systray.AddMenuItem("arcobocconotto RGB", "Centralized Lighting Controller")
	a.mHeader.Disable()

	a.mStatus = systray.AddMenuItem("Status: Initializing…", "Current active effect")
	a.mStatus.Disable()

	systray.AddSeparator()

	// Keyboard Brightness & Dynamic Range (Min Floor % – Max Ceiling %)
	a.buildBrightnessMenu()

	// Game-Aware Per-Game Profiles (Steam, Wine, DOSBox, RetroArch, Lutris, Heroic)
	a.buildGamesMenu()

	// Music Mode & Spotify Sync
	a.buildMusicMenu()

	// Weather & Atmospheric Sky
	a.buildWeatherMenu()

	// Copilot Key Color & Local Chat (Oki Hione / Stalwart Companion)
	a.buildCopilotChatMenu()

	// Rear Exhaust Port LED Strips (048d:8911 Dual Back Vents — Independent Area Control)
	a.buildExhaustMenu()

	// 8BitDo Ultimate 2 Wireless Controller (Fire Ring RGB & Rig Lighting Influence)
	a.buildControllerMenu()

	// Power Off / Blackout Toggle
	a.mOff = systray.AddMenuItem("🌑 Turn Off Now (Blackout Mode)", "Toggle blackout mode (turn off all lighting or exit blackout)")
	go func() {
		for range a.mOff.ClickedCh {
			a.toggleBlackout()
		}
	}()

	systray.AddSeparator()

	// Theme Categories
	categories := []struct {
		Name string
		Icon string
	}{
		{"Gaming Legends", "🎮 "},
		{"⌨️ Reactive Keyboard", ""},
		{"Cyberpunk & Sci-Fi", "⚡ "},
		{"Anime & Vocaloid", "🌸 "},
		{"Nature & Atmosphere", "🌿 "},
		{"Cosmic & Space", "🌌 "},
		{"Neon & Music", "🎵 "},
		{"Food & Delicacies", "🍰 "},
		{"Fantasy & Myth", "🐉 "},
		{"Holidays & Seasons", "🎃 "},
		{"Artistic & Abstract", "🎨 "},
	}

	byCategory := effects.GetThemesByCategory()
	for _, cat := range categories {
		themes := byCategory[cat.Name]
		if len(themes) == 0 {
			continue
		}
		var defs []EffectDef
		for _, th := range themes {
			defs = append(defs, EffectDef{
				ID:    th.ID,
				Label: th.Name,
			})
		}
		a.buildEffectGroup(cat.Icon+cat.Name, defs)
	}

	// Solid Color Presets Submenu
	mColors := systray.AddMenuItem("Solid Colors", "Set all addressable headers to a static color")
	for _, cp := range solidColors {
		colorPreset := cp
		key := "solid_" + colorPreset.Hex
		mItem := mColors.AddSubMenuItemCheckbox(fmt.Sprintf("%s (#%s)", colorPreset.Name, colorPreset.Hex), "Set solid color", false)
		a.mu.Lock()
		a.effectItems[key] = mItem
		a.mu.Unlock()
		go func(hex, name string) {
			for range mItem.ClickedCh {
				a.startColorPreset(hex, name)
			}
		}(colorPreset.Hex, colorPreset.Name)
	}

	systray.AddSeparator()

	// RGB Notifications Submenu
	a.nm = NewNotificationManager(a.cfg)
	mNotif := systray.AddMenuItem("RGB Notifications 🔔", "Configure RGB lighting reaction to OS notifications & sounds")
	mNotifEnable := mNotif.AddSubMenuItemCheckbox("Enable Notification Flashes", "Toggle notification RGB reaction", a.nm.cfg.Enabled)
	go func() {
		for range mNotifEnable.ClickedCh {
			a.nm.mu.Lock()
			a.nm.cfg.Enabled = !a.nm.cfg.Enabled
			enabled := a.nm.cfg.Enabled
			a.nm.mu.Unlock()
			if enabled {
				mNotifEnable.Check()
				notify("arcobocconotto", "RGB notifications enabled")
			} else {
				mNotifEnable.Uncheck()
				notify("arcobocconotto", "RGB notifications disabled")
			}
			_ = a.nm.Save()
		}
	}()

	// Notification Styles Submenu
	mStyles := mNotif.AddSubMenuItem("Default Flash Style", "Select lighting animation pattern for notifications")
	styles := []struct{ ID, Name string }{
		{"pulse", "Smooth Breathing Pulse"},
		{"double_strobe", "Double Emergency Strobe"},
		{"triple_flash", "Triple Fast Bursts"},
		{"solid", "Solid Glow & Fade"},
		{"comet", "Orbital Comet Chase"},
		{"rainbow", "Rainbow Spectrum Pulse"},
	}
	for _, st := range styles {
		sID, sName := st.ID, st.Name
		mItem := mStyles.AddSubMenuItem(sName, "Set default animation")
		go func(id, name string) {
			for range mItem.ClickedCh {
				a.nm.mu.Lock()
				a.nm.cfg.DefaultStyle = id
				a.nm.mu.Unlock()
				_ = a.nm.Save()
				notify("arcobocconotto", "Default notification style: "+name)
				go a.TriggerRGBNotification(a.nm.cfg.DefaultColor, id, a.nm.cfg.DefaultZones, a.nm.cfg.DefaultDurationMs)
			}
		}(sID, sName)
	}

	// Notification Colors Submenu
	mNotifColors := mNotif.AddSubMenuItem("Default Flash Color", "Select default RGB color for notifications")
	for _, cp := range solidColors {
		colorPreset := cp
		mItem := mNotifColors.AddSubMenuItem(fmt.Sprintf("%s (#%s)", colorPreset.Name, colorPreset.Hex), "Set default notification color")
		go func(hex, name string) {
			for range mItem.ClickedCh {
				a.nm.mu.Lock()
				a.nm.cfg.DefaultColor = hex
				a.nm.mu.Unlock()
				_ = a.nm.Save()
				notify("arcobocconotto", "Default notification color: "+name)
				go a.TriggerRGBNotification(hex, a.nm.cfg.DefaultStyle, a.nm.cfg.DefaultZones, a.nm.cfg.DefaultDurationMs)
			}
		}(colorPreset.Hex, colorPreset.Name)
	}

	// Notification Hardware Zones
	mHardware := mNotif.AddSubMenuItem("Default Target Hardware", "Select which devices react to notifications")
	zonePresets := []struct{ ID, Name string }{
		{"all", "All Hardware (Rig-wide)"},
		{"fans", "Fans Only (ARGB Headers)"},
		{"ram", "RAM Only (ENE DRAM)"},
		{"mouse", "Mouse Only (Razer Basilisk V3)"},
		{"fans+ram", "Fans + RAM"},
		{"fans+mouse", "Fans + Mouse"},
		{"ram+mouse", "RAM + Mouse"},
	}
	for _, zp := range zonePresets {
		zID, zName := zp.ID, zp.Name
		mItem := mHardware.AddSubMenuItem(zName, "Set target hardware")
		go func(id, name string) {
			for range mItem.ClickedCh {
				a.nm.mu.Lock()
				a.nm.cfg.DefaultZones = []string{id}
				a.nm.mu.Unlock()
				_ = a.nm.Save()
				notify("arcobocconotto", "Notification hardware: "+name)
				go a.TriggerRGBNotification(a.nm.cfg.DefaultColor, a.nm.cfg.DefaultStyle, []string{id}, a.nm.cfg.DefaultDurationMs)
			}
		}(zID, zName)
	}

	// Trigger Test Notification
	mTestAlert := mNotif.AddSubMenuItem("Trigger Test RGB Alert", "Simulate an incoming notification flash")
	go func() {
		for range mTestAlert.ClickedCh {
			go a.TriggerRGBNotification(a.nm.cfg.DefaultColor, a.nm.cfg.DefaultStyle, a.nm.cfg.DefaultZones, a.nm.cfg.DefaultDurationMs)
		}
	}()

	// Open Rules Config
	mOpenRules := mNotif.AddSubMenuItem("Edit Rules Config (JSON)", "Open notifications.json in default editor")
	go func() {
		for range mOpenRules.ClickedCh {
			openURLOrFile(a.nm.path)
		}
	}()

	// Reload Rules Config
	mReloadRules := mNotif.AddSubMenuItem("Reload Rules from Disk", "Re-read notifications.json")
	go func() {
		for range mReloadRules.ClickedCh {
			a.nm.Load()
			notify("arcobocconotto", "Reloaded notification rules from disk")
		}
	}()

	systray.AddSeparator()

	// Start DBus notification listener
	StartDBusListener(a.ctx, a.nm, a)

	// Mobile & Paired Devices Submenu
	a.buildPairingMenu()

	systray.AddSeparator()

	// Tools & Settings Submenu
	mTools := systray.AddMenuItem("Tools & Hardware", "Rig hardware diagnostics and links")
	mWebUI := mTools.AddSubMenuItem("Open Web Dashboard", "Open browser controller interface")
	go func() {
		for range mWebUI.ClickedCh {
			openURLOrFile("http://127.0.0.1:8000")
		}
	}()

	mVisualizer := mTools.AddSubMenuItem("Launch PipeWire Visualizer", "Run local audio FFT visualizer")
	go func() {
		for range mVisualizer.ClickedCh {
			a.startVisualizer()
		}
	}()

	mRestartOpenRGB := mTools.AddSubMenuItem("Restart Local OpenRGB Server", "Restart user OpenRGB SDK daemon")
	go func() {
		for range mRestartOpenRGB.ClickedCh {
			_ = exec.Command("systemctl", "--user", "restart", "openrgb-server.service").Run()
			notify("arcobocconotto", "Restarted local OpenRGB server")
		}
	}()

	mRefresh := mTools.AddSubMenuItem("Force Status Refresh", "Query daemon for current status")
	go func() {
		for range mRefresh.ClickedCh {
			a.pollStatus()
		}
	}()

	systray.AddSeparator()

	// Quit
	mQuit := systray.AddMenuItem("Quit Tray", "Exit arcobocconotto tray app")
	go func() {
		for range mQuit.ClickedCh {
			a.cancel()
			systray.Quit()
		}
	}()

	// Start background status polling loop
	go a.pollLoop()

	for _, arg := range os.Args[1:] {
		if strings.EqualFold(arg, "--show") {
			go popupOwnTrayMenu()
			break
		}
	}
}

func (a *TrayApp) onExit() {
	if a.mm != nil {
		a.mm.Stop()
	}
	if a.kbdBridge != nil {
		_ = a.kbdBridge.Close()
	}
	a.cancel()
}

func (a *TrayApp) buildMusicMenu() {
	mMusic := systray.AddMenuItem("Music Mode & Spotify Sync", "Audio reactive lighting, room mic, and cross-device Spotify Connect")

	musicCfg := effects.GetMusicFullStatus().Config
	mAutoToggle := mMusic.AddSubMenuItemCheckbox("Auto-Music Mode (Spotify)", "Automatically switch to Music Mode when Spotify is playing locally or via Connect", a.mm.IsAutoMusicEnabled())
	go func() {
		for range mAutoToggle.ClickedCh {
			newState := !a.mm.IsAutoMusicEnabled()
			a.mm.SetAutoMusicEnabled(newState)
			a.mm.PushMusicConfigPatch(effects.MusicConfigPatch{AutoMusicMode: &newState})
			if newState {
				mAutoToggle.Check()
				notify("Auto-Music Mode Enabled", "arcobocconotto will enter music mode when Spotify is active")
			} else {
				mAutoToggle.Uncheck()
				notify("Auto-Music Mode Disabled", "Lighting will remain on manual/standard effects")
			}
		}
	}()

	mSource := mMusic.AddSubMenuItem("Audio Listen Source", "Select PC loopback, Room Mic (for external speakers), Line-In, or silent Spotify Connect BPM clock")
	srcAuto := mSource.AddSubMenuItemCheckbox("Auto (PC Audio Loopback + Spotify Connect BPM)", "Uses PC output loopback when playing locally, falling back to silent Spotify Connect BPM", musicCfg.CaptureSource == "auto")
	srcLoop := mSource.AddSubMenuItemCheckbox("PC Output Loopback Only", "Strict WASAPI render loopback (speakers/headphones)", musicCfg.CaptureSource == "loopback")
	srcMic := mSource.AddSubMenuItemCheckbox("Room Mic (Listen to External Speaker/Device)", "Captures room audio from external Spotify speakers with fan-noise cancellation", musicCfg.CaptureSource == "room_mic")
	srcLine := mSource.AddSubMenuItemCheckbox("Line-In / AUX Capture", "Captures analog line-in or virtual cable input", musicCfg.CaptureSource == "line_in")
	srcConn := mSource.AddSubMenuItemCheckbox("Spotify Connect BPM Clock (Silent)", "Reacts using live Spotify Connect track progress, BPM & album art palette", musicCfg.CaptureSource == "spotify_connect")

	srcItems := []struct {
		mode string
		item *systray.MenuItem
		desc string
	}{
		{"auto", srcAuto, "Auto (PC Loopback + Spotify Connect BPM)"},
		{"loopback", srcLoop, "PC Output Loopback"},
		{"room_mic", srcMic, "Room Mic (External Speaker Acoustic Sync)"},
		{"line_in", srcLine, "Line-In / AUX Capture"},
		{"spotify_connect", srcConn, "Spotify Connect BPM Clock"},
	}
	for _, entry := range srcItems {
		e := entry
		go func() {
			for range e.item.ClickedCh {
				modeVal := e.mode
				a.mm.PushMusicConfigPatch(effects.MusicConfigPatch{CaptureSource: &modeVal})
				for _, other := range srcItems {
					if other.mode == modeVal {
						other.item.Check()
					} else {
						other.item.Uncheck()
					}
				}
				notify("Audio Listen Source", "Switched to "+e.desc)
			}
		}()
	}

	mSens := mMusic.AddSubMenuItem("Music Reactivity Sensitivity", "Tune dynamic gain and transient threshold")
	sensLevels := []struct {
		label string
		val   float64
	}{
		{"0.85x Calm", 0.85},
		{"1.25x Punchy (Default)", 1.25},
		{"1.65x Club", 1.65},
		{"2.10x Maximum", 2.10},
	}
	var sensMenuItems []*systray.MenuItem
	for _, sl := range sensLevels {
		checked := musicCfg.Sensitivity >= sl.val-0.18 && musicCfg.Sensitivity <= sl.val+0.18
		itm := mSens.AddSubMenuItemCheckbox(sl.label, "Set audio reactivity gain", checked)
		sensMenuItems = append(sensMenuItems, itm)
	}
	for idx, sl := range sensLevels {
		val := sl.val
		itm := sensMenuItems[idx]
		lbl := sl.label
		go func() {
			for range itm.ClickedCh {
				v := val
				a.mm.PushMusicConfigPatch(effects.MusicConfigPatch{Sensitivity: &v})
				for _, o := range sensMenuItems {
					if o == itm {
						o.Check()
					} else {
						o.Uncheck()
					}
				}
				notify("Music Sensitivity", "Set sensitivity to "+lbl)
			}
		}()
	}

	mTriggerMode := mMusic.AddSubMenuItem("Trigger Mode", "When to trigger Music Mode")
	mTrigOpen := mTriggerMode.AddSubMenuItemCheckbox("Whenever Spotify is Open", "Trigger music mode as long as Spotify is open", a.mm.GetTriggerMode() == "open")
	mTrigPlay := mTriggerMode.AddSubMenuItemCheckbox("Only When Actively Playing", "Trigger music mode only while audio is playing", a.mm.GetTriggerMode() == "play")

	go func() {
		for range mTrigOpen.ClickedCh {
			mode := "open"
			a.mm.SetTriggerMode(mode)
			a.mm.PushMusicConfigPatch(effects.MusicConfigPatch{TriggerMode: &mode})
			mTrigOpen.Check()
			mTrigPlay.Uncheck()
		}
	}()
	go func() {
		for range mTrigPlay.ClickedCh {
			mode := "play"
			a.mm.SetTriggerMode(mode)
			a.mm.PushMusicConfigPatch(effects.MusicConfigPatch{TriggerMode: &mode})
			mTrigPlay.Check()
			mTrigOpen.Uncheck()
		}
	}()

	mThemes := mMusic.AddSubMenuItem("Visualizer Themes", "Select active music visualizer theme")
	currentSelected := a.mm.GetSelectedTheme()

	var themeItems []*systray.MenuItem
	for _, mth := range effects.MusicThemes {
		th := mth
		isChecked := (th.ID == currentSelected)
		mItem := mThemes.AddSubMenuItemCheckbox(th.Name, th.Description, isChecked)
		themeItems = append(themeItems, mItem)
		a.mu.Lock()
		a.effectItems[th.ID] = mItem
		a.mu.Unlock()

		go func(id, name string, itm *systray.MenuItem) {
			for range itm.ClickedCh {
				themeID := id
				a.mm.SetSelectedTheme(themeID)
				a.mm.PushMusicConfigPatch(effects.MusicConfigPatch{SelectedTheme: &themeID})
				a.startEffect(themeID, "Music Mode: "+name)
				for _, ti := range themeItems {
					ti.Uncheck()
				}
				itm.Check()
			}
		}(th.ID, th.Name, mItem)
	}
}

func (a *TrayApp) buildPairingMenu() {
	mDevices := systray.AddMenuItem("📱 Mobile & Paired Devices", "Manage Android app connections and pairing")

	mPairNew := mDevices.AddSubMenuItem("⚡ Pair New Android Device (Generate PIN)", "Initiate network pairing with 6-digit code")
	go func() {
		for range mPairNew.ClickedCh {
			if err := a.ensureConfig(); err != nil {
				notify("Pairing Error", "Could not connect to API server")
				continue
			}
			reqData, _ := json.Marshal(map[string]string{
				"device_name": "New Android Phone",
				"platform":    "Android",
				"app_version": "1.0.0",
			})
			status, body, err := cli.CallAPI(a.cfg, "POST", "/api/pair/init", reqData)
			if err != nil || status != 200 {
				notify("Pairing Error", "Failed to initiate pairing session")
				continue
			}
			var res struct {
				DisplayCode string `json:"display_code"`
				ExpiresIn   int    `json:"expires_in"`
			}
			_ = json.Unmarshal(body, &res)
			notify("📱 Android Pairing Code", fmt.Sprintf("Enter code on phone: %s (Expires in %ds)", res.DisplayCode, res.ExpiresIn))
		}
	}()
}

func (a *TrayApp) buildEffectGroup(title string, list []EffectDef) {
	parent := systray.AddMenuItem(title, title)
	for _, eff := range list {
		e := eff
		item := parent.AddSubMenuItemCheckbox(e.Label, "Start "+e.ID, false)
		a.mu.Lock()
		a.effectItems[e.ID] = item
		a.mu.Unlock()

		go func(effectID, label string) {
			for range item.ClickedCh {
				a.startEffect(effectID, label)
			}
		}(e.ID, e.Label)
	}
}

func (a *TrayApp) ensureConfig() error {
	if a.cfg == nil {
		cfg, err := cli.LoadConfig()
		if err != nil {
			return err
		}
		a.cfg = cfg
	}
	return nil
}

func (a *TrayApp) startEffect(effectID, label string) {
	log.Printf("[tray] User selected effect: %s (%s)", effectID, label)
	if err := a.ensureConfig(); err != nil {
		log.Printf("[tray] Error loading config: %v", err)
		notify("arcobocconotto Error", "Failed to load auth config: "+err.Error())
		return
	}

	path := "/api/effect/" + effectID
	status, body, err := cli.CallAPI(a.cfg, "POST", path, nil)
	if err != nil || status != 200 {
		errMsg := string(body)
		if err != nil {
			errMsg = err.Error()
		}
		log.Printf("[tray] Error starting %s: %s", effectID, errMsg)
		notify("arcobocconotto Error", fmt.Sprintf("Failed to start %s: %s", effectID, errMsg))
		return
	}

	log.Printf("[tray] Successfully switched to effect: %s", effectID)
	a.updateActiveEffect(effectID)
	notify("arcobocconotto", fmt.Sprintf("Lighting changed: %s", label))
}

func (a *TrayApp) startColorPreset(hex, name string) {
	log.Printf("[tray] User selected solid color: %s (#%s)", name, hex)
	if err := a.ensureConfig(); err != nil {
		notify("arcobocconotto Error", "Failed to load auth config: "+err.Error())
		return
	}

	path := "/api/effect/solid?args=" + url.QueryEscape(hex)
	status, body, err := cli.CallAPI(a.cfg, "POST", path, nil)
	if err != nil || status != 200 {
		errMsg := string(body)
		if err != nil {
			errMsg = err.Error()
		}
		log.Printf("[tray] Error setting color: %s", errMsg)
		notify("arcobocconotto Error", fmt.Sprintf("Failed to set color %s: %s", name, errMsg))
		return
	}

	log.Printf("[tray] Successfully switched to solid color: #%s", hex)
	a.updateActiveEffect("solid_" + hex)
	notify("arcobocconotto", fmt.Sprintf("Solid Color: %s (#%s)", name, hex))
}

func (a *TrayApp) stopLighting() {
	a.toggleBlackout()
}

func (a *TrayApp) toggleBlackout() {
	log.Printf("[tray] User toggled blackout / turn off now")
	if err := a.ensureConfig(); err != nil {
		notify("arcobocconotto Error", "Failed to load auth config: "+err.Error())
		return
	}

	status, body, err := cli.CallAPI(a.cfg, "POST", "/api/blackout/toggle", nil)
	if err != nil || status != 200 {
		// Fallback if daemon is older: inspect current state and call /api/resume or /api/stop
		a.mu.RLock()
		wasOff := a.lastEffect == "off"
		prevEff := a.previousEffect
		a.mu.RUnlock()

		if wasOff {
			target := prevEff
			if target == "" || target == "off" {
				target = "weather_metrics"
			}
			a.startEffect(target, "Restored Lighting")
			return
		}
		status, body, err = cli.CallAPI(a.cfg, "POST", "/api/stop", nil)
		if err != nil || status != 200 {
			errMsg := string(body)
			if err != nil {
				errMsg = err.Error()
			}
			notify("arcobocconotto Error", fmt.Sprintf("Failed to toggle blackout: %s", errMsg))
			return
		}
		a.updateActiveEffect("off")
		notify("arcobocconotto", "Lighting turned off (Blackout Mode — click again to exit)")
		return
	}

	var res struct {
		Blackout       bool   `json:"blackout"`
		CurrentEffect  string `json:"current_effect"`
		PreviousEffect string `json:"previous_effect"`
	}
	if err := json.Unmarshal(body, &res); err == nil {
		if res.PreviousEffect != "" && res.PreviousEffect != "off" {
			a.mu.Lock()
			a.previousEffect = res.PreviousEffect
			a.mu.Unlock()
		}
		if res.Blackout || res.CurrentEffect == "off" {
			a.updateActiveEffect("off")
			notify("arcobocconotto", "Lighting turned off (Blackout Mode — click again to exit)")
		} else {
			if bCfg := redragon.GetKeyboardBrightness(); bCfg.MaxPct == 0 {
				preset := "vibrant"
				updated := redragon.SetKeyboardBrightness(nil, nil, &preset)
				a.syncBrightnessMenuState(updated)
			}
			if exSt := redragon.GetExhaustStatus(); exSt.Config.Mode == redragon.ExhaustModeOff {
				mode := redragon.ExhaustModeTempCPU
				redragon.UpdateExhaustPartial(&mode, nil, nil, nil, nil)
			}
			eff := res.CurrentEffect
			if eff == "" {
				eff = "weather_metrics"
			}
			a.updateActiveEffect(eff)
			disp := strings.Title(strings.ReplaceAll(eff, "_", " "))
			notify("arcobocconotto", fmt.Sprintf("Exited Blackout Mode — Restored: %s", disp))
		}
		a.pollStatus()
	}
}

func (a *TrayApp) startVisualizer() {
	// First start audio_push effect
	a.startEffect("audio_push", "Audio Push")

	// Check if visualizer script exists
	home, _ := os.UserHomeDir()
	scriptPath := home + "/Documents/GitHub/arcobocconotto/local-audio-visualizer/visualizer.py"
	if _, err := os.Stat(scriptPath); err == nil {
		cmd := exec.Command("python3", scriptPath)
		if err := cmd.Start(); err != nil {
			notify("arcobocconotto", "Started audio_push mode (run visualizer.py manually)")
		} else {
			notify("arcobocconotto", "Launched PipeWire audio visualizer stream")
		}
	} else {
		notify("arcobocconotto", "Started audio_push mode")
	}
}

func (a *TrayApp) pollStatus() {
	syncSystemTheme(false)
	a.updateCopilotMenuStatus()
	if err := a.ensureConfig(); err != nil {
		a.mStatus.SetTitle("Status: Auth Error")
		return
	}

	status, body, err := cli.CallAPI(a.cfg, "GET", "/api/status", nil)
	if err != nil || status != 200 {
		go ensureDaemonRunning()
		a.mStatus.SetTitle("Status: Offline / Disconnected")
		systray.SetTooltip("arcobocconotto: Disconnected")
		return
	}

	var res struct {
		CurrentEffect  string `json:"current_effect"`
		PreviousEffect string `json:"previous_effect"`
		ActiveGame     *struct {
			Running         bool   `json:"running"`
			GameID          string `json:"game_id"`
			GameName        string `json:"game_name"`
			Platform        string `json:"platform"`
			EmulatorName    string `json:"emulator_name"`
			ActiveEffect    string `json:"active_effect"`
			AppRunning      bool   `json:"app_running"`
			AppID           string `json:"app_id"`
			AppName         string `json:"app_name"`
			AppCategory     string `json:"app_category"`
			GenerativeTheme struct {
				Archetype string `json:"archetype"`
			} `json:"generative_theme"`
		} `json:"active_game"`
	}
	if err := json.Unmarshal(body, &res); err == nil {
		if res.PreviousEffect != "" && res.PreviousEffect != "off" {
			a.mu.Lock()
			a.previousEffect = res.PreviousEffect
			a.mu.Unlock()
		}
		if res.CurrentEffect != "" {
			a.updateActiveEffect(res.CurrentEffect)
		}
		if a.mGameStatus != nil {
			a.mu.Lock()
			if res.ActiveGame != nil && res.ActiveGame.Running {
				a.activeGameID = res.ActiveGame.GameID
				a.activeGameName = res.ActiveGame.GameName
				tag := strings.ToUpper(res.ActiveGame.Platform)
				if res.ActiveGame.EmulatorName != "" {
					tag = res.ActiveGame.EmulatorName + " / " + tag
				}
				a.mGameStatus.SetTitle(fmt.Sprintf("Game: %s [%s]", res.ActiveGame.GameName, tag))
			} else if res.ActiveGame != nil && res.ActiveGame.AppRunning {
				a.activeGameID = res.ActiveGame.AppID
				a.activeGameName = res.ActiveGame.AppName
				a.mGameStatus.SetTitle(fmt.Sprintf("App Focus: %s [%s]", res.ActiveGame.AppName, res.ActiveGame.GenerativeTheme.Archetype))
			} else {
				a.activeGameID = ""
				a.activeGameName = ""
				a.mGameStatus.SetTitle("Active Focus: Idle (Watching Games, ES-DE, RetroArch & Apps)")
			}
			a.mu.Unlock()
		}
		if a.mBrightnessStatus != nil {
			a.syncBrightnessMenuState(redragon.GetKeyboardBrightness())
		}
		if a.mExhaustStatus != nil {
			exSt := redragon.GetExhaustStatus()
			a.mExhaustStatus.SetTitle("🌡️ " + redragon.FormatExhaustTempSummary(exSt))
			a.mu.Lock()
			for mID, mItem := range a.exhaustModeItems {
				if mID == exSt.Config.Mode {
					mItem.Check()
				} else {
					mItem.Uncheck()
				}
			}
			if offItem, ok := a.exhaustModeItems[redragon.ExhaustModeOff]; ok && offItem != nil {
				if exSt.Config.Mode == redragon.ExhaustModeOff {
					offItem.SetTitle("☀️ Exit Exhaust Blackout (Turn On Rear Exhaust Strips)")
				} else {
					offItem.SetTitle("🚫 Turn Off Rear Exhaust Strips")
				}
			}
			a.mu.Unlock()
		}
		if a.mControllerStatus != nil {
			a.syncControllerMenuState(redragon.GetControllerStatus())
		}
	}
}

func (a *TrayApp) syncBlackoutMenuItemLocked(effectName string) {
	if a.mOff == nil {
		return
	}
	if effectName == "off" {
		if a.previousEffect != "" && a.previousEffect != "off" {
			prevDisp := strings.Title(strings.ReplaceAll(a.previousEffect, "_", " "))
			a.mOff.SetTitle(fmt.Sprintf("☀️ Exit Blackout Mode (Restore %s)", prevDisp))
		} else {
			a.mOff.SetTitle("☀️ Exit Blackout Mode (Turn On Now)")
		}
		a.mOff.SetTooltip("Exit blackout mode and restore active lighting")
		a.mOff.Check()
	} else {
		a.mOff.SetTitle("🌑 Turn Off Now (Blackout Mode)")
		a.mOff.SetTooltip("Stop all lighting effects and enter blackout mode")
		a.mOff.Uncheck()
	}
}

func (a *TrayApp) updateActiveEffect(effectName string) {
	a.mu.Lock()
	defer a.mu.Unlock()

	if effectName != "" && effectName != "off" {
		a.previousEffect = effectName
	}
	a.syncBlackoutMenuItemLocked(effectName)

	if a.lastEffect == effectName {
		return
	}

	prevEffect := a.lastEffect
	a.lastEffect = effectName

	dispName := strings.ReplaceAll(effectName, "_", " ")
	dispName = strings.Title(dispName)

	if effectName == "off" {
		a.mStatus.SetTitle("Status: Off (Blackout — Click Below to Exit)")
		systray.SetTooltip("arcobocconotto: Off (Blackout)")
	} else {
		a.mStatus.SetTitle(fmt.Sprintf("Status: %s (Active)", dispName))
		systray.SetTooltip(fmt.Sprintf("arcobocconotto: %s", dispName))
	}

	// Resolve aliases
	prevKey := prevEffect
	if prevEffect == "weather_metrics" {
		prevKey = "weather_live"
	}
	newKey := effectName
	if effectName == "weather_metrics" {
		newKey = "weather_live"
	}

	if prevItem, ok := a.effectItems[prevKey]; ok && prevItem != nil {
		prevItem.Uncheck()
	}
	if newItem, ok := a.effectItems[newKey]; ok && newItem != nil {
		newItem.Check()
	}
}

func (a *TrayApp) pollLoop() {
	ticker := time.NewTicker(2500 * time.Millisecond)
	defer ticker.Stop()

	// Initial poll immediately
	a.pollStatus()

	for {
		select {
		case <-a.ctx.Done():
			return
		case <-ticker.C:
			a.pollStatus()
		}
	}
}

func notify(title, msg string) {
	if runtime.GOOS == "windows" {
		log.Printf("[tray-notify] %s: %s", title, msg)
		return
	}
	_ = exec.Command("notify-send", "-a", "arcobocconotto", "-i", "arcobocconotto", title, msg).Run()
}

func (a *TrayApp) TriggerRGBNotification(color, style string, zones []string, durationMs int) {
	if err := a.ensureConfig(); err != nil {
		log.Printf("[tray] TriggerRGBNotification ensureConfig error: %v", err)
		return
	}

	payload := map[string]interface{}{
		"color":       color,
		"style":       style,
		"zones":       zones,
		"duration_ms": durationMs,
	}
	bodyData, err := json.Marshal(payload)
	if err != nil {
		return
	}

	status, resBody, err := cli.CallAPI(a.cfg, "POST", "/api/notify", bodyData)
	if err != nil || status != 200 {
		log.Printf("[tray] Failed to send RGB notification: %v (status %d, %s)", err, status, string(resBody))
	}
}

func (a *TrayApp) buildWeatherMenu() {
	mWeather := systray.AddMenuItem("🌤️ Weather & Atmospheric Sky", "Live weather sky tracker & optical semaphore")

	mWeatherLive := mWeather.AddSubMenuItemCheckbox("🌤️ Live Sky Tracker (Dynamic)", "Real-time sky, temperature, wind & rain physics", false)
	a.mu.Lock()
	a.effectItems["weather_live"] = mWeatherLive
	a.effectItems["weather_metrics"] = mWeatherLive
	a.mu.Unlock()
	go func() {
		for range mWeatherLive.ClickedCh {
			a.startEffect("weather_live", "Live Sky Tracker")
		}
	}()

	mStorm := mWeather.AddSubMenuItemCheckbox("⚡ Severe Thunderstorm & Lightning", "Convective supercell & cloud-to-ground strikes", false)
	a.mu.Lock()
	a.effectItems["weather_thunderstorm"] = mStorm
	a.mu.Unlock()
	go func() {
		for range mStorm.ClickedCh {
			a.startEffect("weather_thunderstorm", "Severe Thunderstorm")
		}
	}()

	mBlizzard := mWeather.AddSubMenuItemCheckbox("❄️ Arctic Blizzard & Whiteout", "Howling gale snow drifts & ice crystals", false)
	a.mu.Lock()
	a.effectItems["weather_blizzard"] = mBlizzard
	a.mu.Unlock()
	go func() {
		for range mBlizzard.ClickedCh {
			a.startEffect("weather_blizzard", "Arctic Blizzard")
		}
	}()

	mRain := mWeather.AddSubMenuItemCheckbox("🌧️ Continuous Rainstorm", "Cascading rainfall sheets & puddle splashes", false)
	a.mu.Lock()
	a.effectItems["weather_rain"] = mRain
	a.mu.Unlock()
	go func() {
		for range mRain.ClickedCh {
			a.startEffect("weather_rain", "Continuous Rainstorm")
		}
	}()

	mAurora := mWeather.AddSubMenuItemCheckbox("🌌 Solar Aurora & Geomagnetic Storm", "Ionospheric oxygen & nitrogen plasma curtains", false)
	a.mu.Lock()
	a.effectItems["weather_aurora_solar"] = mAurora
	a.mu.Unlock()
	go func() {
		for range mAurora.ClickedCh {
			a.startEffect("weather_aurora_solar", "Solar Aurora")
		}
	}()

	mSemaphore := mWeather.AddSubMenuItemCheckbox("🚩 Maritime Semaphore & Morse Beacon", "International Code of Signals & optical telegraph", false)
	a.mu.Lock()
	a.effectItems["weather_semaphore"] = mSemaphore
	a.mu.Unlock()
	go func() {
		for range mSemaphore.ClickedCh {
			a.startEffect("weather_semaphore", "Maritime Semaphore")
		}
	}()

	mWeatherRefresh := mWeather.AddSubMenuItem("🔄 Query Live Weather Data", "Fetch current Open-Meteo observation")
	go func() {
		for range mWeatherRefresh.ClickedCh {
			if err := a.ensureConfig(); err != nil {
				notify("Weather Error", "Could not connect to API server")
				continue
			}
			status, body, err := cli.CallAPI(a.cfg, "GET", "/api/weather", nil)
			if err != nil || status != 200 {
				notify("Weather Error", "Failed to fetch weather observation")
				continue
			}
			var parsed struct {
				Location struct {
					City string `json:"city"`
				} `json:"location"`
				Current struct {
					TemperatureF float64 `json:"temperature_f"`
					Condition    string  `json:"condition"`
					WindSpeedMph float64 `json:"wind_speed_mph"`
				} `json:"current"`
				Semaphore struct {
					Symbol string `json:"symbol"`
				} `json:"semaphore"`
			}
			if err := json.Unmarshal(body, &parsed); err == nil && parsed.Current.Condition != "" {
				notify("🌤️ "+parsed.Location.City, fmt.Sprintf("%.1f°F, %s | Wind: %.1f mph | Semaphore: %s",
					parsed.Current.TemperatureF, parsed.Current.Condition, parsed.Current.WindSpeedMph, parsed.Semaphore.Symbol))
			}
		}
	}()
}

func (a *TrayApp) buildGamesMenu() {
	mGames := systray.AddMenuItem("🎮 & 💻 Game, App & Emulator Themes", "Per-game, ES-DE/RetroArch emulator & ROM, and per-app bespoke themes")

	a.mGameStatus = mGames.AddSubMenuItem("Active Focus: Idle (Watching Games, ES-DE, RetroArch & Apps)", "Live detected game, ROM, or focused desktop app")
	a.mGameStatus.Disable()

	mAutoGame := mGames.AddSubMenuItemCheckbox("Auto-Switch on Game / Emulator / ROM Launch", "Automatically switch RGB profile when a game or emulator ROM starts and restore on exit", true)
	go func() {
		autoEnabled := true
		for range mAutoGame.ClickedCh {
			autoEnabled = !autoEnabled
			if autoEnabled {
				mAutoGame.Check()
			} else {
				mAutoGame.Uncheck()
			}
			if err := a.ensureConfig(); err == nil {
				reqData, _ := json.Marshal(map[string]bool{"auto_game_mode": autoEnabled})
				_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/games/settings", reqData)
			}
			notify("Auto-Game Mode", fmt.Sprintf("Auto-switch on game launch: %v", autoEnabled))
		}
	}()

	mAppMode := mGames.AddSubMenuItem("Auto-Track Desktop Apps (Foreground Window)", "Choose how focused desktop applications shape lighting")
	mAppWaves := mAppMode.AddSubMenuItemCheckbox("Wave & Fire Ring Context Only (Default — Keeps Ambient Wallpaper)", "Keep Weather/Ambient background untouched while keys, 8BitDo waves & Fire Ring match the active app", true)
	mAppFull := mAppMode.AddSubMenuItemCheckbox("Full Lighting Switch Per Focused App", "Automatically switch entire keyboard & rig theme when switching between apps", false)
	mAppOff := mAppMode.AddSubMenuItemCheckbox("Off (Do Not Track Desktop Apps)", "Only react to launched games and emulators", false)
	appStyleItems := map[string]*systray.MenuItem{
		"waves": mAppWaves,
		"full":  mAppFull,
		"off":   mAppOff,
	}
	for styleID, item := range appStyleItems {
		sID, itm := styleID, item
		go func() {
			for range itm.ClickedCh {
				for k, v := range appStyleItems {
					if k == sID {
						v.Check()
					} else {
						v.Uncheck()
					}
				}
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]interface{}{
						"app_switch_style": sID,
						"auto_app_mode":    sID != "off",
					})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/games/settings", reqData)
				}
				notify("Desktop App Lighting Mode", "Switched app tracking mode to: "+sID)
			}
		}()
	}

	mBindActive := mGames.AddSubMenuItem("Save Current Effect to Active Game / App", "Assign currently active RGB effect to whichever game or app is currently focused")
	go func() {
		for range mBindActive.ClickedCh {
			a.mu.RLock()
			gID := a.activeGameID
			gName := a.activeGameName
			curEff := a.lastEffect
			a.mu.RUnlock()

			if gID == "" || curEff == "" || curEff == "off" {
				notify("No Active Profile", "Focus an app/game first or open the Full Studio in Web UI")
				continue
			}
			if err := a.ensureConfig(); err == nil {
				reqData, _ := json.Marshal(map[string]interface{}{
					"id":      gID,
					"name":    gName,
					"effect":  curEff,
					"enabled": true,
				})
				_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/games/profile", reqData)
				notify("Saved Profile", fmt.Sprintf("%s -> %s", gName, curEff))
			}
		}
	}()

	// Quick Preview Submenus (Compact for Win32 HMENU; full 38k+ catalog in Web Studio)
	mQuickGames := mGames.AddSubMenuItem("Quick Preview: Installed PC Games", "Activate bespoke wave theme for installed PC games")
	for _, gName := range []string{
		"Baldur's Gate 3", "Max Payne", "DOOM 3", "DOOM 64", "BeamNG.drive",
		"Project Zomboid", "Counter-Strike 2", "DARK SOULS III", "Fallout 4",
		"Oblivion", "Black Mesa", "Godzilla", "Grand Theft Auto IV",
		"Command and Conquer Red Alert 3", "Ship of Harkinian", "Rocksmith 2014",
	} {
		name := gName
		itm := mQuickGames.AddSubMenuItem("Preview: "+name, "Activate bespoke theme for "+name)
		go func() {
			for range itm.ClickedCh {
				a.previewGameOrApp(name)
			}
		}()
	}

	mQuickEmu := mGames.AddSubMenuItem("Quick Preview: Emulators & ES-DE Consoles", "Activate bespoke theme for ES-DE, RetroArch & consoles")
	for _, emName := range []string{
		"EmulationStation-DE", "RetroArch", "Dolphin (GameCube / Wii)", "PrimeHack",
		"PCSX2 (PlayStation 2)", "DuckStation (PlayStation 1)", "RPCS3 (PlayStation 3)",
		"Cemu (Wii U)", "Ryujinx (Nintendo Switch)", "PPSSPP (PSP)", "xemu (Xbox)",
		"Xenia Canary (Xbox 360)", "ScummVM", "DOSBox", "Legend of Zelda - Twilight Princess",
	} {
		name := emName
		itm := mQuickEmu.AddSubMenuItem("Preview: "+name, "Activate bespoke theme for "+name)
		go func() {
			for range itm.ClickedCh {
				a.previewGameOrApp(name)
			}
		}()
	}

	mQuickApps := mGames.AddSubMenuItem("Quick Preview: Desktop Apps & Tools", "Activate bespoke theme for browsers, IDEs, CAD & creative tools")
	for _, appName := range []string{
		"Antigravity IDE", "Visual Studio Code", "Windows Terminal", "Brave Browser",
		"Google Chrome", "Discord", "Spotify", "OrcaSlicer", "Creality Print",
		"QGIS Desktop", "LibreCAD", "GIMP", "Microsoft Outlook", "DeepSeek Harness",
	} {
		name := appName
		itm := mQuickApps.AddSubMenuItem("Preview: "+name, "Activate bespoke theme for "+name)
		go func() {
			for range itm.ClickedCh {
				a.previewGameOrApp(name)
			}
		}()
	}

	mOpenStudio := mGames.AddSubMenuItem("Open Full Game, App & 38k+ ROM Studio (Web UI)", "Browse & customize every installed app, game, emulator and ES-DE/RetroArch ROM")
	go func() {
		for range mOpenStudio.ClickedCh {
			openURLOrFile("http://127.0.0.1:8000")
		}
	}()

	mScanGames := mGames.AddSubMenuItem("Rescan All Games, Apps, ES-DE & RetroArch", "Scan drives, Start Menu, Registry, Steam, EA, Epic, ES-DE & RetroArch")
	go func() {
		for range mScanGames.ClickedCh {
			if err := a.ensureConfig(); err != nil {
				continue
			}
			status, body, err := cli.CallAPI(a.cfg, "POST", "/api/games/scan", nil)
			if err == nil && status == 200 {
				var res struct {
					NewlyAdded int `json:"newly_added"`
					Stats      struct {
						TotalProfiles int `json:"total_profiles"`
						TotalROMs     int `json:"total_roms"`
					} `json:"stats"`
				}
				_ = json.Unmarshal(body, &res)
				notify("Scan Complete", fmt.Sprintf("%d profiles (+%d new), %d ROMs indexed", res.Stats.TotalProfiles, res.NewlyAdded, res.Stats.TotalROMs))
			}
		}
	}()

	mEditGames := mGames.AddSubMenuItem("Open Saved Profiles JSON (games.json)", "Open games.json in default text editor")
	go func() {
		for range mEditGames.ClickedCh {
			home, _ := os.UserHomeDir()
			openURLOrFile(filepath.Join(home, ".config", "arcobocconotto", "games.json"))
		}
	}()
}

func (a *TrayApp) previewGameOrApp(name string) {
	if err := a.ensureConfig(); err != nil {
		return
	}
	reqData, _ := json.Marshal(map[string]interface{}{
		"id":               name,
		"name":             name,
		"force_generative": false,
	})
	_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/games/preview", reqData)
	a.pollStatus()
}

func formatCopilotControllerSummary(st redragon.CopilotPTTState) (string, string) {
	if !st.ChatEnabled {
		return "🤖 In Charge: Paused / LED Off", "🎯 Status: Disabled"
	}
	if st.Controller == redragon.ControllerCopilotService {
		pal := redragon.GetCopilotWheelPalette(st.WheelIndex)
		ctrlLine := "🎡 In Charge: Copilot Key Service (Liquid Glass Wheel)"
		if !st.CopilotServiceLive {
			ctrlLine = "🎡 In Charge: Copilot Key Service (Standby)"
		}
		var targetLine string
		switch {
		case st.LaunchActive:
			lnPal := redragon.GetCopilotWheelPalette(st.LaunchedIndex)
			targetLine = fmt.Sprintf("🚀 Launching: %s (%s)", lnPal.Title, lnPal.PrimaryHex)
		case st.Held:
			targetLine = fmt.Sprintf("⚡ Hold-to-Launch: %.0f%% — %s (%s)", st.HoldProgress*100, pal.Title, pal.PrimaryHex)
		case st.WheelOpen:
			targetLine = fmt.Sprintf("🎡 Wheel Open: %s (%s)", pal.Title, pal.PrimaryHex)
		default:
			targetLine = fmt.Sprintf("🎯 Active Target: %d. %s (%s)", pal.Index+1, pal.Title, pal.PrimaryHex)
		}
		return ctrlLine, targetLine
	}

	ctrlLine := "🦊 In Charge: Stalwart Companion (Oki Hione)"
	var stateStr string
	switch st.StateMode {
	case 1:
		stateStr = "🎙 Listening / Recording PTT"
	case 2:
		stateStr = "🧠 Thinking…"
	case 3:
		stateStr = "🗣 Oki Hione Speaking"
	default:
		stateStr = fmt.Sprintf("🔶 Ready (#%02X%02X%02X)", st.ButtonColor.R, st.ButtonColor.G, st.ButtonColor.B)
	}
	return ctrlLine, "🎯 Status: " + stateStr
}

func (a *TrayApp) updateCopilotMenuStatus() {
	if a.mCopilotController == nil || a.mCopilotTarget == nil {
		return
	}
	st := redragon.ReadCopilotPTTState()
	ctrlLine, targetLine := formatCopilotControllerSummary(st)
	a.mCopilotController.SetTitle(ctrlLine)
	a.mCopilotTarget.SetTitle(targetLine)

	a.mu.Lock()
	for modeID, item := range a.copilotCtrlItems {
		if modeID == st.ControllerMode {
			item.Check()
		} else {
			item.Uncheck()
		}
	}
	for idx, item := range a.copilotTargetItems {
		if idx == st.WheelIndex {
			item.Check()
		} else {
			item.Uncheck()
		}
	}
	a.mu.Unlock()
}

func (a *TrayApp) buildCopilotChatMenu() {
	mCopilot := systray.AddMenuItem("🤖 Copilot Key (Liquid Glass Wheel / Oki Hione)", "Control physical Copilot key (0xAB), Windows Copilot Key Service (Liquid Glass Wheel), and Stalwart Companion (Oki Hione)")

	curState := redragon.ReadCopilotPTTState()
	ctrlLine, targetLine := formatCopilotControllerSummary(curState)

	a.mCopilotController = mCopilot.AddSubMenuItem(ctrlLine, "Companion service currently controlling the physical Copilot key (0xAB)")
	a.mCopilotController.Disable()

	a.mCopilotTarget = mCopilot.AddSubMenuItem(targetLine, "Current active target or voice state and color scheme")
	a.mCopilotTarget.Disable()

	// Controller Priority Submenu (Who is in charge)
	mCtrlMode := mCopilot.AddSubMenuItem("👑 Companion Service in Charge", "Choose whether Windows Copilot Key Service or Stalwart Companion controls the Copilot key")
	a.copilotCtrlItems = make(map[string]*systray.MenuItem)
	ctrlModes := []struct {
		ID    string
		Label string
		Desc  string
	}{
		{redragon.ControllerAuto, "⚡ Auto-Detect (Copilot Key Service on Windows / Stalwart)", "Automatically follow whichever service is active (Copilot Key Service on Windows, Stalwart on Linux)"},
		{redragon.ControllerCopilotService, "🎡 Windows Copilot Key Service (Liquid Glass Wheel)", "Force Liquid Glass Wheel color schemes & press animations (Gemini Cyan / Antigravity Emerald / IDE Violet)"},
		{redragon.ControllerStalwart, "🦊 Stalwart Companion (Oki Hione Local Chat)", "Force Oki Hione Tally Amber / Ice Blue / Stage Ivory PTT color schemes"},
	}
	for _, cm := range ctrlModes {
		modeDef := cm
		itm := mCtrlMode.AddSubMenuItemCheckbox(modeDef.Label, modeDef.Desc, curState.ControllerMode == modeDef.ID)
		a.copilotCtrlItems[modeDef.ID] = itm
		go func(mID, mLabel string) {
			for range itm.ClickedCh {
				redragon.SetCopilotControllerConfig(mID, "", "")
				a.updateCopilotMenuStatus()
				notify("🤖 Copilot Key Controller", mLabel)
			}
		}(modeDef.ID, modeDef.Label)
	}

	// Windows Copilot Key Service (Liquid Glass Wheel) Actions Submenu
	mWheel := mCopilot.AddSubMenuItem("🎡 Liquid Glass Wheel (Copilot Key Service)", "Open the radial wheel or switch active target & LED color scheme")
	mOpenWheel := mWheel.AddSubMenuItem("🎡 Open Liquid Glass Wheel Overlay", "Pop open the radial switcher on screen and activate 3-zone wheel halo")
	go func() {
		for range mOpenWheel.ClickedCh {
			redragon.SendCopilotServiceCommand("show_wheel")
			a.updateCopilotMenuStatus()
		}
	}()

	mCycleWheel := mWheel.AddSubMenuItem("🔄 Cycle Next Target (Short-Press Ripple)", "Cycle to the next target on the Liquid Glass Wheel with rotational ripple animation")
	go func() {
		for range mCycleWheel.ClickedCh {
			redragon.SendCopilotServiceCommand("cycle")
			a.updateCopilotMenuStatus()
		}
	}()

	a.copilotTargetItems = make(map[int]*systray.MenuItem)
	wheelTargets := []struct {
		Index int
		Label string
	}{
		{0, "💎 1. Google Gemini — Sky Cyan (#38BDF8)"},
		{1, "💚 2. Antigravity — Neon Emerald (#10B981)"},
		{2, "💜 3. Antigravity IDE — Orchid Violet (#C084FC)"},
	}
	for _, wt := range wheelTargets {
		tDef := wt
		itm := mWheel.AddSubMenuItemCheckbox(tDef.Label, "Select active target on Liquid Glass Wheel and sync Copilot key color", curState.WheelIndex == tDef.Index)
		a.copilotTargetItems[tDef.Index] = itm
		go func(idx int, label string) {
			for range itm.ClickedCh {
				redragon.SendCopilotServiceCommand(fmt.Sprintf("select:%d", idx))
				a.updateCopilotMenuStatus()
				notify("🎡 Copilot Key Target", label)
			}
		}(tDef.Index, tDef.Label)
	}

	mLaunchActive := mWheel.AddSubMenuItem("🚀 Launch Active Target (Long-Press Burst)", "Launch currently selected target with radial shockwave burst animation")
	go func() {
		for range mLaunchActive.ClickedCh {
			st := redragon.ReadCopilotPTTState()
			redragon.SendCopilotServiceCommand(fmt.Sprintf("launch:%d", st.WheelIndex))
			a.updateCopilotMenuStatus()
		}
	}()

	mChatToggle := mCopilot.AddSubMenuItemCheckbox("🎙 Enable Copilot Key LED & Animations", "Turn physical Copilot button LED (0xAB) and animations ON or OFF", curState.ChatEnabled)
	go func() {
		enabled := curState.ChatEnabled
		for range mChatToggle.ClickedCh {
			enabled = !enabled
			if enabled {
				mChatToggle.Check()
				notify("🤖 Copilot Key LED Enabled", "Copilot button (0xAB) active")
			} else {
				mChatToggle.Uncheck()
				notify("🤖 Copilot Key LED Disabled", "Copilot button LED turned off")
			}
			redragon.SetCopilotChatControl("", &enabled, nil, nil)
			a.updateCopilotMenuStatus()
		}
	}()

	mHaloToggle := mCopilot.AddSubMenuItemCheckbox("✨ Enable Copilot Key Radial Halo", "Expand radial halo across neighboring keys (Rows 4..5, Cols 8..15) on press, wheel open, hold-charge, and launch", curState.HaloEnabled)
	go func() {
		haloOn := curState.HaloEnabled
		for range mHaloToggle.ClickedCh {
			haloOn = !haloOn
			if haloOn {
				mHaloToggle.Check()
			} else {
				mHaloToggle.Uncheck()
			}
			redragon.SetCopilotChatControl("", nil, nil, &haloOn)
		}
	}()

	mNebulaToggle := mCopilot.AddSubMenuItemCheckbox("🌌 Show 3D Nebula Buddy Orb (Stalwart)", "Toggle floating 3D Nebula Buddy orb when Stalwart Companion is active", curState.NebulaEnabled)
	go func() {
		nebOn := curState.NebulaEnabled
		for range mNebulaToggle.ClickedCh {
			nebOn = !nebOn
			if nebOn {
				mNebulaToggle.Check()
				notify("🌌 3D Nebula Buddy Enabled", "Floating 3D Nebula orb is visible")
			} else {
				mNebulaToggle.Uncheck()
				notify("🚫 3D Nebula Buddy Disabled", "Nebula orb hidden; companion remains active")
			}
			redragon.SetCopilotChatControl("", nil, &nebOn, nil)
		}
	}()

	mColors := mCopilot.AddSubMenuItem("🎨 Copilot Button Color Scheme (LED 0xAB)", "Select automatic service color scheme, tri-color prism, or custom steady color")
	var colorItems []*systray.MenuItem

	mSchemeAuto := mColors.AddSubMenuItemCheckbox("⚡ Auto Color Scheme (Follows Active Service & Target)", "Automatically show Sky Cyan / Neon Emerald / Orchid Violet for Copilot Key Service or Tally Amber for Stalwart", curState.ColorSchemeMode == redragon.ColorSchemeAuto)
	colorItems = append(colorItems, mSchemeAuto)
	go func() {
		for range mSchemeAuto.ClickedCh {
			for _, ci := range colorItems {
				ci.Uncheck()
			}
			mSchemeAuto.Check()
			redragon.SetCopilotControllerConfig("", redragon.ColorSchemeAuto, "")
			a.updateCopilotMenuStatus()
			notify("🎨 Copilot Color Scheme", "Auto (Follows Active Service & Target)")
		}
	}()

	mSchemePrism := mColors.AddSubMenuItemCheckbox("🌈 Liquid Glass Tri-Color Prism (Cyan / Emerald / Violet)", "Smoothly cycle across all 3 Liquid Glass Wheel slot colors on the Copilot key", curState.ColorSchemeMode == redragon.ColorSchemePrism)
	colorItems = append(colorItems, mSchemePrism)
	go func() {
		for range mSchemePrism.ClickedCh {
			for _, ci := range colorItems {
				ci.Uncheck()
			}
			mSchemePrism.Check()
			redragon.SetCopilotControllerConfig("", redragon.ColorSchemePrism, "")
			a.updateCopilotMenuStatus()
			notify("🎨 Copilot Color Scheme", "Liquid Glass Tri-Color Prism")
		}
	}()

	copilotPresets := []struct {
		Name string
		Hex  string
	}{
		{"💎 Google Gemini Sky Cyan", "38BDF8"},
		{"💚 Antigravity Neon Emerald", "10B981"},
		{"💜 Antigravity IDE Orchid Violet", "C084FC"},
		{"🔶 Oki Hione Tally Amber", "FFAB2E"},
		{"❄️ Oki Hione Ice Blue", "8EC5FF"},
		{"🩵 Crypton Teal", "00F0FF"},
		{"💖 Hot Magenta", "FF0055"},
		{"💎 Cyber Cyan", "00FFFF"},
		{"🤍 Diamond White", "FFFFFF"},
	}

	for _, cp := range copilotPresets {
		preset := cp
		itm := mColors.AddSubMenuItemCheckbox(fmt.Sprintf("%s (#%s)", preset.Name, preset.Hex), "Set custom Copilot key LED color", curState.ColorSchemeMode == redragon.ColorSchemeCustom && strings.EqualFold(fmt.Sprintf("%02X%02X%02X", curState.ButtonColor.R, curState.ButtonColor.G, curState.ButtonColor.B), preset.Hex))
		colorItems = append(colorItems, itm)
		go func(hexCode, label string, clickedItem *systray.MenuItem) {
			for range clickedItem.ClickedCh {
				for _, ci := range colorItems {
					ci.Uncheck()
				}
				clickedItem.Check()
				redragon.SetCopilotControllerConfig("", redragon.ColorSchemeCustom, "")
				redragon.SetCopilotChatControl("#"+hexCode, nil, nil, nil)
				a.updateCopilotMenuStatus()
				notify("⌨️ Copilot Button Color", fmt.Sprintf("%s (#%s)", label, hexCode))
			}
		}(preset.Hex, preset.Name, itm)
	}
}

func (a *TrayApp) buildExhaustMenu() {
	mExhaust := systray.AddMenuItem("🔥 Rear Exhaust Ports (Back LED Strips)", "Independent control of the two addressable LED strips above the rear cooling exhaust vents (048d:8911)")

	initSt := redragon.GetExhaustStatus()
	a.mExhaustStatus = mExhaust.AddSubMenuItem("🌡️ "+redragon.FormatExhaustTempSummary(initSt), "Live CPU / GPU / Mean temperature & rear exhaust strip status")
	a.mExhaustStatus.Disable()

	a.exhaustModeItems = make(map[string]*systray.MenuItem)
	modes := []struct {
		ID    string
		Label string
		Desc  string
	}{
		{redragon.ExhaustModeTempCPU, "🧠 Thermal: CPU Temp Gradient (Green → Yellow → Orange → Red)", "Map Clevo EC CPU temperature to Control Center Green → Yellow → Orange → Red gradient"},
		{redragon.ExhaustModeTempMean, "🌡️ Thermal: Mean CPU + GPU Temp", "Map overall mean CPU & GPU temperature smoothly to rear exhaust color"},
		{redragon.ExhaustModeTempGPU, "🎮 Thermal: NVIDIA RTX 5090 GPU Temp", "Map discrete GPU temperature to rear exhaust color"},
		{redragon.ExhaustModeTempMax, "🔥 Thermal: Hottest Component (Max CPU/GPU)", "Map whichever processor is hotter to rear exhaust color"},
		{redragon.ExhaustModeAfterburner, "🚀 Jet Afterburner (Thermal + Load Pulse)", "Thermal color that breathes/pulses with high CPU & thermal load"},
		{redragon.ExhaustModeScanner, "↔️ Exhaust Port Scanner (Left-Right Sweep)", "Addressable scanner sweeping left-to-right across both exhaust vents"},
		{redragon.ExhaustModeWave, "🌊 Addressable Rainbow Wave", "Flowing rainbow wave across both rear exhaust strips"},
		{redragon.ExhaustModeBreathe, "💨 Exhaust Breathing Pulse", "Smooth breathing pulse across the rear exhaust strips"},
		{redragon.ExhaustModeCycle, "🌈 Spectrum Color Cycle", "Continuous spectrum cycle across the rear exhaust strips"},
		{redragon.ExhaustModeStatic, "🎨 Granular Static Color", "Lock rear exhaust strips to a chosen static color & brightness"},
		{redragon.ExhaustModeSyncKeyboard, "⌨️ Mirror Keyboard Top Edge", "Couple rear exhaust strips to the keyboard's active color mode"},
		{redragon.ExhaustModeOff, "🚫 Turn Off Rear Exhaust Strips", "Keep keyboard lit while turning off rear exhaust strips"},
	}

	for _, md := range modes {
		modeDef := md
		itm := mExhaust.AddSubMenuItemCheckbox(modeDef.Label, modeDef.Desc, initSt.Config.Mode == modeDef.ID)
		a.exhaustModeItems[modeDef.ID] = itm
		go func(mID, mLabel string) {
			for range itm.ClickedCh {
				targetMode := mID
				targetLabel := mLabel
				if mID == redragon.ExhaustModeOff && redragon.GetExhaustStatus().Config.Mode == redragon.ExhaustModeOff {
					targetMode = redragon.ExhaustModeTempCPU
					targetLabel = "🧠 Thermal: CPU Temp Gradient (Restored)"
				}
				st := redragon.UpdateExhaustPartial(&targetMode, nil, nil, nil, nil)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]string{"mode": targetMode})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/exhaust", reqData)
				}
				a.mu.Lock()
				for id, item := range a.exhaustModeItems {
					if id == st.Config.Mode {
						item.Check()
					} else {
						item.Uncheck()
					}
				}
				if offItem, ok := a.exhaustModeItems[redragon.ExhaustModeOff]; ok && offItem != nil {
					if st.Config.Mode == redragon.ExhaustModeOff {
						offItem.SetTitle("☀️ Exit Exhaust Blackout (Turn On Rear Exhaust Strips)")
					} else {
						offItem.SetTitle("🚫 Turn Off Rear Exhaust Strips")
					}
				}
				a.mu.Unlock()
				if a.mBrightnessStatus != nil {
					bCfg := redragon.GetKeyboardBrightness()
					a.mBrightnessStatus.SetTitle("🔆 " + redragon.FormatKeyboardBrightnessSummary(bCfg))
					a.mu.Lock()
					for pID, pItem := range a.brightPresetItems {
						if pID == bCfg.Preset {
							pItem.Check()
						} else {
							pItem.Uncheck()
						}
					}
					for minV, minItem := range a.brightMinItems {
						if minV == bCfg.MinPct {
							minItem.Check()
						} else {
							minItem.Uncheck()
						}
					}
					for maxV, maxItem := range a.brightMaxItems {
						if maxV == bCfg.MaxPct {
							maxItem.Check()
						} else {
							maxItem.Uncheck()
						}
					}
					a.mu.Unlock()
				}
				if a.mExhaustStatus != nil {
					a.mExhaustStatus.SetTitle("🌡️ " + redragon.FormatExhaustTempSummary(st))
				}
				notify("🔥 Rear Exhaust Ports", fmt.Sprintf("%s\n%s", targetLabel, redragon.FormatExhaustTempSummary(st)))
			}
		}(modeDef.ID, modeDef.Label)
	}

	// Granular Color Submenu for Static / Scanner / Breathe modes
	mExColors := mExhaust.AddSubMenuItem("🎨 Exhaust Strip Color (Granular)", "Choose thermal auto-color or a fixed hardware color for the rear exhaust strips")
	exColors := []struct {
		ID    string
		Label string
	}{
		{"thermal", "🌡️ Auto Thermal Blend (Smooth Temp Gradient)"},
		{"red", "❤️ Red (#FF0000)"},
		{"orange", "🧡 Orange (#FF6E00)"},
		{"amber", "🟠 Amber (#FFA000)"},
		{"yellow", "💛 Yellow (#FFF000)"},
		{"lime", "💚 Lime (#8CFF00)"},
		{"green", "💚 Green (#00FF00)"},
		{"cyan", "🩵 Cyan / Sky Blue (#00F0FF)"},
		{"blue", "💙 Blue (#0028FF)"},
		{"purple", "💜 Purple / Violet (#9B00FF)"},
		{"pink", "💖 Pink / Magenta (#FF289D)"},
		{"white", "🤍 White (#FFFFFF)"},
	}
	var exColorItems []*systray.MenuItem
	for _, ec := range exColors {
		cDef := ec
		cItem := mExColors.AddSubMenuItemCheckbox(cDef.Label, "Set rear exhaust strip color", initSt.Config.ColorName == cDef.ID)
		exColorItems = append(exColorItems, cItem)
		go func(cID, cLabel string, clicked *systray.MenuItem) {
			for range clicked.ClickedCh {
				for _, ci := range exColorItems {
					ci.Uncheck()
				}
				clicked.Check()
				var modeOverride *string
				cur := redragon.GetExhaustStatus()
				if cID != "thermal" && (strings.HasPrefix(cur.Config.Mode, "temp_") || cur.Config.Mode == redragon.ExhaustModeOff) {
					m := redragon.ExhaustModeStatic
					modeOverride = &m
				}
				st := redragon.UpdateExhaustPartial(modeOverride, &cID, nil, nil, nil)
				if err := a.ensureConfig(); err == nil {
					payload := map[string]string{"color_name": cID}
					if modeOverride != nil {
						payload["mode"] = *modeOverride
					}
					reqData, _ := json.Marshal(payload)
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/exhaust", reqData)
				}
				if a.mBrightnessStatus != nil {
			a.syncBrightnessMenuState(redragon.GetKeyboardBrightness())
		}
		if a.mExhaustStatus != nil {
					a.mExhaustStatus.SetTitle("🌡️ " + redragon.FormatExhaustTempSummary(st))
				}
				notify("🔥 Rear Exhaust Color", cLabel)
			}
		}(cDef.ID, cDef.Label, cItem)
	}

	// Granular Brightness Submenu
	mExBright := mExhaust.AddSubMenuItem("🔆 Exhaust Strip Brightness", "Set brightness ceiling for rear exhaust strips")
	for _, bDef := range []struct {
		Level int
		Label string
	}{
		{2, "25% (Subtle Glow)"},
		{3, "50% (Balanced)"},
		{4, "75% (Vivid Default)"},
		{5, "100% (Maximum Afterburner)"},
	} {
		bd := bDef
		bItem := mExBright.AddSubMenuItem(bd.Label, "Set rear exhaust brightness")
		go func(lvl int, lbl string) {
			for range bItem.ClickedCh {
				st := redragon.UpdateExhaustPartial(nil, nil, &lvl, nil, nil)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]int{"brightness": lvl})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/exhaust", reqData)
				}
				if a.mBrightnessStatus != nil {
			a.syncBrightnessMenuState(redragon.GetKeyboardBrightness())
		}
		if a.mExhaustStatus != nil {
					a.mExhaustStatus.SetTitle("🌡️ " + redragon.FormatExhaustTempSummary(st))
				}
				notify("🔥 Rear Exhaust Brightness", lbl)
			}
		}(bd.Level, bd.Label)
	}

	// Granular Speed Submenu
	mExSpeed := mExhaust.AddSubMenuItem("⚡ Exhaust Animation Speed", "Set hardware animation speed for Scanner, Wave, Breathe & Cycle modes")
	for _, sDef := range []struct {
		Speed int
		Label string
	}{
		{1, "1 — Slow"},
		{2, "2 — Medium (Default)"},
		{3, "3 — Fast"},
		{4, "4 — Turbo"},
	} {
		sd := sDef
		sItem := mExSpeed.AddSubMenuItem(sd.Label, "Set rear exhaust animation speed")
		go func(spd int, lbl string) {
			for range sItem.ClickedCh {
				_ = redragon.UpdateExhaustPartial(nil, nil, nil, &spd, nil)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]int{"speed": spd})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/exhaust", reqData)
				}
				notify("🔥 Rear Exhaust Speed", lbl)
			}
		}(sd.Speed, sd.Label)
	}
}

func (a *TrayApp) syncBrightnessMenuState(cfg redragon.KeyboardBrightnessConfig) {
	if a.mBrightnessStatus != nil {
		a.mBrightnessStatus.SetTitle("🔆 " + redragon.FormatKeyboardBrightnessSummary(cfg))
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	if a.mBrightSleepToggle != nil {
		if cfg.SleepEnabled && cfg.SleepTimeoutSec > 0 {
			a.mBrightSleepToggle.Check()
		} else {
			a.mBrightSleepToggle.Uncheck()
		}
	}
	for pID, pItem := range a.brightPresetItems {
		if pID == cfg.Preset {
			pItem.Check()
		} else {
			pItem.Uncheck()
		}
	}
	for minV, minItem := range a.brightMinItems {
		if minV == cfg.MinPct {
			minItem.Check()
		} else {
			minItem.Uncheck()
		}
	}
	for maxV, maxItem := range a.brightMaxItems {
		if maxV == cfg.MaxPct {
			maxItem.Check()
		} else {
			maxItem.Uncheck()
		}
	}
	for dimV, dimItem := range a.brightSleepDimItems {
		if dimV == cfg.SleepDimPct {
			dimItem.Check()
		} else {
			dimItem.Uncheck()
		}
	}
	effectiveTimeout := cfg.SleepTimeoutSec
	if !cfg.SleepEnabled {
		effectiveTimeout = 0
	}
	for toV, toItem := range a.brightSleepTimeoutItems {
		if toV == effectiveTimeout {
			toItem.Check()
		} else {
			toItem.Uncheck()
		}
	}
	for fadeV, fadeItem := range a.brightSleepFadeItems {
		if fadeV == cfg.SleepFadeMs {
			fadeItem.Check()
		} else {
			fadeItem.Uncheck()
		}
	}
}

func (a *TrayApp) buildBrightnessMenu() {
	mBright := systray.AddMenuItem("🔆 Keyboard Brightness & Sleep Dimming", "Control per-key RGB keyboard brightness range and smooth idle sleep dimming")

	initCfg := redragon.GetKeyboardBrightness()
	a.mBrightnessStatus = mBright.AddSubMenuItem("🔆 "+redragon.FormatKeyboardBrightnessSummary(initCfg), "Current Keyboard RGB Brightness & Sleep Dimming Status")
	a.mBrightnessStatus.Disable()

	// 1. Idle Sleep Dimming Controls (Replaces Clevo EC hard cut with smooth S-curve fade to 10% by default)
	a.mBrightSleepToggle = mBright.AddSubMenuItemCheckbox(
		"🌙 Enable Smooth Idle Sleep Dimming (Replaces Hard Cut Off)",
		"Smoothly dim keyboard after inactivity instead of cutting off abruptly",
		initCfg.SleepEnabled && initCfg.SleepTimeoutSec > 0,
	)
	go func() {
		for range a.mBrightSleepToggle.ClickedCh {
			cur := redragon.GetKeyboardBrightness()
			nextEnabled := !(cur.SleepEnabled && cur.SleepTimeoutSec > 0)
			var nextTimeout *int
			if nextEnabled && cur.SleepTimeoutSec <= 0 {
				defTo := 30
				nextTimeout = &defTo
			}
			updated := redragon.SetKeyboardBrightnessFull(nil, nil, nil, &nextEnabled, nextTimeout, nil, nil)
			if err := a.ensureConfig(); err == nil {
				reqData, _ := json.Marshal(map[string]interface{}{
					"sleep_enabled":     updated.SleepEnabled,
					"sleep_timeout_sec": updated.SleepTimeoutSec,
				})
				_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/brightness", reqData)
			}
			a.syncBrightnessMenuState(updated)
			notify("Keyboard Sleep Dimming", redragon.FormatKeyboardBrightnessSummary(updated))
		}
	}()

	mSleepDim := mBright.AddSubMenuItem("🌙 Sleep Dim Brightness Level (Default: 10%)", "Choose how dim the keyboard fades when idle/asleep instead of cutting off")
	a.brightSleepDimItems = make(map[int]*systray.MenuItem)
	sleepDimChoices := []struct {
		Pct   int
		Label string
	}{
		{10, "10% Dim Glow (Default - Instead of Off)"},
		{5, "5% Ultra-Low Night Glow"},
		{15, "15% Soft Ambient Glow"},
		{20, "20% Low Glow"},
		{25, "25% Quarter Brightness"},
		{35, "35% Medium-Low Brightness"},
		{50, "50% Half Brightness"},
		{0, "0% Fade Completely Off"},
		{100, "100% Never Dim (Keep Full Brightness)"},
	}
	for _, sc := range sleepDimChoices {
		choice := sc
		itm := mSleepDim.AddSubMenuItemCheckbox(choice.Label, "Set idle sleep dim target percentage", initCfg.SleepDimPct == choice.Pct)
		a.brightSleepDimItems[choice.Pct] = itm
		go func(pct int, lbl string) {
			for range itm.ClickedCh {
				en := true
				updated := redragon.SetKeyboardBrightnessFull(nil, nil, nil, &en, nil, &pct, nil)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]interface{}{
						"sleep_enabled": true,
						"sleep_dim_pct": pct,
					})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/brightness", reqData)
				}
				a.syncBrightnessMenuState(updated)
				notify("Keyboard Sleep Dim Level", fmt.Sprintf("%s\n%s", lbl, redragon.FormatKeyboardBrightnessSummary(updated)))
			}
		}(choice.Pct, choice.Label)
	}

	mSleepTimeout := mBright.AddSubMenuItem("⏱️ Sleep Dim Idle Timeout (Before Dimming)", "How long to wait with no keyboard/mouse input before smoothly dimming")
	a.brightSleepTimeoutItems = make(map[int]*systray.MenuItem)
	sleepTimeoutChoices := []struct {
		Sec   int
		Label string
	}{
		{15, "15 Seconds"},
		{30, "30 Seconds (Default)"},
		{60, "1 Minute"},
		{120, "2 Minutes"},
		{300, "5 Minutes"},
		{600, "10 Minutes"},
		{900, "15 Minutes"},
		{1800, "30 Minutes"},
		{0, "Never (Disable Idle Sleep Dimming)"},
	}
	initEffectiveTimeout := initCfg.SleepTimeoutSec
	if !initCfg.SleepEnabled {
		initEffectiveTimeout = 0
	}
	for _, tc := range sleepTimeoutChoices {
		choice := tc
		itm := mSleepTimeout.AddSubMenuItemCheckbox(choice.Label, "Set idle timeout before keyboard dims", initEffectiveTimeout == choice.Sec)
		a.brightSleepTimeoutItems[choice.Sec] = itm
		go func(sec int, lbl string) {
			for range itm.ClickedCh {
				en := sec > 0
				updated := redragon.SetKeyboardBrightnessFull(nil, nil, nil, &en, &sec, nil, nil)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]interface{}{
						"sleep_enabled":     en,
						"sleep_timeout_sec": sec,
					})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/brightness", reqData)
				}
				a.syncBrightnessMenuState(updated)
				notify("Keyboard Sleep Timeout", fmt.Sprintf("%s\n%s", lbl, redragon.FormatKeyboardBrightnessSummary(updated)))
			}
		}(choice.Sec, choice.Label)
	}

	mSleepFade := mBright.AddSubMenuItem("🌊 Sleep Fade Transition Speed", "How smoothly the keyboard fades down to sleep brightness")
	a.brightSleepFadeItems = make(map[int]*systray.MenuItem)
	sleepFadeChoices := []struct {
		Ms    int
		Label string
	}{
		{1000, "1.0s Smooth Fade"},
		{2500, "2.5s Smooth S-Curve Fade (Default)"},
		{4000, "4.0s Slow Cinema Fade"},
		{6000, "6.0s Ultra-Slow Fade"},
	}
	for _, fc := range sleepFadeChoices {
		choice := fc
		itm := mSleepFade.AddSubMenuItemCheckbox(choice.Label, "Set smooth fade duration into sleep", initCfg.SleepFadeMs == choice.Ms)
		a.brightSleepFadeItems[choice.Ms] = itm
		go func(ms int, lbl string) {
			for range itm.ClickedCh {
				updated := redragon.SetKeyboardBrightnessFull(nil, nil, nil, nil, nil, nil, &ms)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]interface{}{
						"sleep_fade_ms": ms,
					})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/brightness", reqData)
				}
				a.syncBrightnessMenuState(updated)
				notify("Keyboard Sleep Fade Speed", lbl)
			}
		}(choice.Ms, choice.Label)
	}

	a.brightPresetItems = make(map[string]*systray.MenuItem)
	presets := []struct {
		ID    string
		Label string
		Desc  string
	}{
		{"max", "☀️ 100% Max Lock (100% – 100%)", "Lock all lit keys to 100% full brightness"},
		{"high", "✨ Vivid High (80% – 100%)", "Bright 80% floor with 100% peak highlights"},
		{"vibrant", "🔆 Vibrant Default (65% – 100%)", "Bright 65% ambient base with 100% reactive & animation peaks"},
		{"dynamic", "🌈 Full Dynamic Range (35% – 100%)", "Wide contrast between ambient background (35%) and active keys (100%)"},
		{"reactive_dark", "⚡ Reactive Dark Base (0% – 100%)", "Idle background keys stay dark (0%); pressed/active keys flash up to 100%"},
		{"balanced", "🌤️ Medium Balanced (30% – 70%)", "Comfortable medium range for low-glare environments"},
		{"dim", "🌙 Night Dim (10% – 35%)", "Soft dark-room illumination"},
	}

	for _, pr := range presets {
		pDef := pr
		itm := mBright.AddSubMenuItemCheckbox(pDef.Label, pDef.Desc, initCfg.Preset == pDef.ID)
		a.brightPresetItems[pDef.ID] = itm
		go func(presetID, presetLabel string) {
			for range itm.ClickedCh {
				updated := redragon.SetKeyboardBrightness(nil, nil, &presetID)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]string{"preset": presetID})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/brightness", reqData)
				}
				a.syncBrightnessMenuState(updated)
				notify("🔆 Keyboard Brightness", fmt.Sprintf("%s\n%s", presetLabel, redragon.FormatKeyboardBrightnessSummary(updated)))
			}
		}(pDef.ID, pDef.Label)
	}

	// Granular Minimum Floor % Submenu
	mMin := mBright.AddSubMenuItem("📉 Minimum Floor % (Idle / Base Brightness)", "Set how bright ambient/background keys are at rest")
	a.brightMinItems = make(map[int]*systray.MenuItem)
	for _, pct := range []int{0, 15, 25, 35, 50, 65, 80, 100} {
		val := pct
		lbl := fmt.Sprintf("%d%% Floor", val)
		if val == 0 {
			lbl = "0% Floor (Dark Idle Base)"
		} else if val == 65 {
			lbl = "65% Floor (Vibrant Default)"
		} else if val == 100 {
			lbl = "100% Floor (Full Lock)"
		}
		itm := mMin.AddSubMenuItemCheckbox(lbl, "Set minimum keyboard brightness floor", initCfg.MinPct == val)
		a.brightMinItems[val] = itm
		go func(v int) {
			for range itm.ClickedCh {
				cur := redragon.GetKeyboardBrightness()
				maxV := cur.MaxPct
				if v > maxV {
					maxV = v
				}
				updated := redragon.SetKeyboardBrightness(&v, &maxV, nil)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]int{"min_pct": v, "max_pct": maxV})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/brightness", reqData)
				}
				a.syncBrightnessMenuState(updated)
				notify("🔆 Keyboard Brightness Floor", redragon.FormatKeyboardBrightnessSummary(updated))
			}
		}(val)
	}

	// Granular Maximum Ceiling % Submenu
	mMax := mBright.AddSubMenuItem("📈 Maximum Ceiling % (Peak Brightness)", "Set peak brightness ceiling for the keyboard")
	a.brightMaxItems = make(map[int]*systray.MenuItem)
	for _, pct := range []int{20, 35, 50, 70, 85, 100} {
		val := pct
		lbl := fmt.Sprintf("%d%% Ceiling", val)
		if val == 100 {
			lbl = "100% Ceiling (Full Power Default)"
		}
		itm := mMax.AddSubMenuItemCheckbox(lbl, "Set maximum keyboard brightness ceiling", initCfg.MaxPct == val)
		a.brightMaxItems[val] = itm
		go func(v int) {
			for range itm.ClickedCh {
				updated := redragon.SetKeyboardBrightness(nil, &v, nil)
				if err := a.ensureConfig(); err == nil {
					reqData, _ := json.Marshal(map[string]int{"max_pct": v})
					_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/brightness", reqData)
				}
				a.syncBrightnessMenuState(updated)
				notify("🔆 Keyboard Brightness Ceiling", redragon.FormatKeyboardBrightnessSummary(updated))
			}
		}(val)
	}
}

func (a *TrayApp) syncControllerMenuState(st redragon.ControllerStatus) {
	if a.mControllerStatus != nil {
		a.mControllerStatus.SetTitle("🎮 " + redragon.FormatControllerSummary(st))
	}
	a.mu.Lock()
	defer a.mu.Unlock()
	for id, itm := range a.ctlInfluenceItems {
		if id == st.Config.InfluenceMode {
			itm.Check()
		} else {
			itm.Uncheck()
		}
	}
	for id, itm := range a.ctlLEDModeItems {
		if id == st.Config.LEDMode {
			itm.Check()
		} else {
			itm.Uncheck()
		}
	}
	for id, itm := range a.ctlLEDColorItems {
		if id == st.Config.LEDColorName {
			itm.Check()
		} else {
			itm.Uncheck()
		}
	}
	for pct, itm := range a.ctlIntensityItems {
		if pct == st.Config.InfluencePct {
			itm.Check()
		} else {
			itm.Uncheck()
		}
	}
	if a.mCtlWakeToggle != nil {
		if st.Config.WakeOnInput {
			a.mCtlWakeToggle.Check()
		} else {
			a.mCtlWakeToggle.Uncheck()
		}
	}
	if a.mCtlExhaustToggle != nil {
		if st.Config.ExhaustBoost {
			a.mCtlExhaustToggle.Check()
		} else {
			a.mCtlExhaustToggle.Uncheck()
		}
	}
}

func (a *TrayApp) applyControllerConfigUpdate(mutate func(*redragon.ControllerConfig), title string) {
	cfg := redragon.GetControllerConfig()
	mutate(&cfg)
	_ = redragon.SaveControllerConfig(cfg)
	if err := a.ensureConfig(); err == nil {
		reqData, _ := json.Marshal(cfg)
		_, _, _ = cli.CallAPI(a.cfg, "POST", "/api/controller", reqData)
	}
	st := redragon.GetControllerStatus()
	a.syncControllerMenuState(st)
	notify(title, redragon.FormatControllerSummary(st))
}

func (a *TrayApp) buildControllerMenu() {
	initSt := redragon.GetControllerStatus()
	mCtl := systray.AddMenuItem("🎮 8BitDo Ultimate 2 Controller", "8BitDo Fire Ring RGB control and live gamepad influence over keyboard, mouse, and back vents")

	a.mControllerStatus = mCtl.AddSubMenuItem("🎮 "+redragon.FormatControllerSummary(initSt), "Live 8BitDo Ultimate 2 connection and lighting mode")
	a.mControllerStatus.Disable()

	// 1. Controller Influence on Rig Lighting
	mInf := mCtl.AddSubMenuItem("⚡ Rig Lighting Influence (Keyboard, Vents, Mouse)", "Choose how 8BitDo sticks, triggers, and buttons drive your rig's RGB lighting")
	a.ctlInfluenceItems = make(map[string]*systray.MenuItem)
	infModes := []struct {
		ID    string
		Label string
		Desc  string
	}{
		{redragon.ControllerInfluenceOverlay, "Overlay on All Effects (Default: Stick Waves + Trigger Afterburner + A/B/X/Y Ripples)", "Blend live controller stick vectors, trigger afterburners, and button shockwaves over any active effect"},
		{redragon.ControllerInfluenceDedicated, "Dedicated 8BitDo Controller HUD Mode", "Switch rig to the full 8BitDo dual Fire-Ring HUD effect"},
		{redragon.ControllerInfluenceWakeOnly, "Wake From Sleep Only (No Color Overlay)", "Only wake keyboard from idle sleep when controller is used"},
		{redragon.ControllerInfluenceOff, "Off (Disable Controller Influence)", "Do not let controller inputs alter rig lighting"},
	}
	for _, im := range infModes {
		modeDef := im
		itm := mInf.AddSubMenuItemCheckbox(modeDef.Label, modeDef.Desc, initSt.Config.InfluenceMode == modeDef.ID)
		a.ctlInfluenceItems[modeDef.ID] = itm
		go func(id, lbl string) {
			for range itm.ClickedCh {
				a.applyControllerConfigUpdate(func(c *redragon.ControllerConfig) {
					c.InfluenceMode = id
				}, "8BitDo Rig Influence")
			}
		}(modeDef.ID, modeDef.Label)
	}

	// 2. Influence Intensity %
	mInt := mCtl.AddSubMenuItem("🎚️ Controller Reactivity Intensity", "Set how strongly sticks, triggers, and buttons blend over active effects")
	a.ctlIntensityItems = make(map[int]*systray.MenuItem)
	for _, pct := range []int{40, 65, 85, 100} {
		val := pct
		lbl := fmt.Sprintf("%d%% Reactivity", val)
		if val == 85 {
			lbl = "85% Reactivity (Default)"
		} else if val == 100 {
			lbl = "100% Max Overdrive"
		}
		itm := mInt.AddSubMenuItemCheckbox(lbl, "Set controller overlay intensity", initSt.Config.InfluencePct == val)
		a.ctlIntensityItems[val] = itm
		go func(v int) {
			for range itm.ClickedCh {
				a.applyControllerConfigUpdate(func(c *redragon.ControllerConfig) {
					c.InfluencePct = v
				}, "8BitDo Reactivity Intensity")
			}
		}(val)
	}

	// 3. Wake on Input & Rear Exhaust Trigger Afterburner Toggles
	a.mCtlWakeToggle = mCtl.AddSubMenuItemCheckbox("☀️ Wake Keyboard from Sleep on Controller Input", "Smoothly wake keyboard from 10% idle sleep dim when any button, stick, or trigger is used", initSt.Config.WakeOnInput)
	go func() {
		for range a.mCtlWakeToggle.ClickedCh {
			a.applyControllerConfigUpdate(func(c *redragon.ControllerConfig) {
				c.WakeOnInput = !c.WakeOnInput
			}, "8BitDo Sleep Wake")
		}
	}()

	a.mCtlExhaustToggle = mCtl.AddSubMenuItemCheckbox("🔥 LT/RT Trigger Afterburner on Rear Exhaust Vents", "Ramp rear exhaust vents to nitro orange/red when pulling analog triggers", initSt.Config.ExhaustBoost)
	go func() {
		for range a.mCtlExhaustToggle.ClickedCh {
			a.applyControllerConfigUpdate(func(c *redragon.ControllerConfig) {
				c.ExhaustBoost = !c.ExhaustBoost
			}, "8BitDo Exhaust Afterburner")
		}
	}()

	// 4. 8BitDo Hardware Fire Ring RGB Mode (UsagePage 0xFFA0)
	mRing := mCtl.AddSubMenuItem("💍 8BitDo Fire Ring Hardware LED Mode", "Control the 24-LED RGB rings around the 8BitDo Ultimate 2 joysticks")
	a.ctlLEDModeItems = make(map[string]*systray.MenuItem)
	ledModes := []struct {
		ID    string
		Label string
		Desc  string
	}{
		{redragon.ControllerLEDSyncRig, "Sync 24-LED Rings with Rig Palette (Default)", "Mirror your active keyboard/rig colors onto the 8BitDo thumbstick rings"},
		{redragon.ControllerLEDFireRing, "Fire Ring (Hotwheel Spin)", "Built-in 8BitDo rotating Fire Ring mode"},
		{redragon.ControllerLEDTracing, "Light-Tracing (Stick Tracking)", "Built-in 8BitDo stick direction light-tracing mode"},
		{redragon.ControllerLEDRing, "Static Dual-Tone Ring", "Solid custom color on both 8BitDo thumbstick rings"},
		{redragon.ControllerLEDOff, "Off (Dark Thumbstick Rings)", "Turn off 8BitDo thumbstick LEDs"},
	}
	for _, lm := range ledModes {
		lDef := lm
		itm := mRing.AddSubMenuItemCheckbox(lDef.Label, lDef.Desc, initSt.Config.LEDMode == lDef.ID)
		a.ctlLEDModeItems[lDef.ID] = itm
		go func(id string) {
			for range itm.ClickedCh {
				a.applyControllerConfigUpdate(func(c *redragon.ControllerConfig) {
					c.LEDMode = id
				}, "8BitDo Fire Ring Mode")
			}
		}(lDef.ID)
	}

	// 5. 8BitDo Hardware Fire Ring Color Override
	mRingCol := mCtl.AddSubMenuItem("🎨 8BitDo Fire Ring Color", "Choose automatic rig palette sync or a dedicated Fire Ring color")
	a.ctlLEDColorItems = make(map[string]*systray.MenuItem)
	colChoices := []struct {
		ID    string
		Label string
	}{
		{"rig", "Automatic (Sync with Rig Lighting)"},
		{"cyan", "Cyber Cyan (#00F0FF)"},
		{"red", "Crimson Red (#FF0000)"},
		{"green", "Emerald Green (#00FF00)"},
		{"yellow", "Golden Yellow (#FFF000)"},
		{"purple", "Electric Purple (#9B00FF)"},
		{"orange", "Afterburner Orange (#FF6E00)"},
		{"pink", "Synthwave Pink (#FF289D)"},
		{"blue", "Cobalt Blue (#0028FF)"},
		{"white", "Pure White (#FFFFFF)"},
	}
	for _, cc := range colChoices {
		cDef := cc
		itm := mRingCol.AddSubMenuItemCheckbox(cDef.Label, "Set 8BitDo Fire Ring color", initSt.Config.LEDColorName == cDef.ID)
		a.ctlLEDColorItems[cDef.ID] = itm
		go func(id string) {
			for range itm.ClickedCh {
				a.applyControllerConfigUpdate(func(c *redragon.ControllerConfig) {
					c.LEDColorName = id
					if id != "rig" && c.LEDMode == redragon.ControllerLEDSyncRig {
						c.LEDMode = redragon.ControllerLEDFireRing
					}
				}, "8BitDo Fire Ring Color")
			}
		}(cDef.ID)
	}
}
