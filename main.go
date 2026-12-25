package main

import (
	"context"
	"fmt"
	"log"
	"net/http"
	"os"
	"os/signal"
	"path/filepath"
	"strings"
	"syscall"
	"time"

	"arcobocconotto/pkg/audio"
	"arcobocconotto/pkg/cli"
	"arcobocconotto/pkg/effects"
	"arcobocconotto/pkg/games"
	"arcobocconotto/pkg/openrgb"
	"arcobocconotto/pkg/pairing"
	"arcobocconotto/pkg/redragon"
	"arcobocconotto/pkg/server"
	"arcobocconotto/pkg/tray"
	"arcobocconotto/pkg/weather"
)

func main() {
	exe := strings.TrimSuffix(strings.ToLower(filepath.Base(os.Args[0])), ".exe")
	args := os.Args[1:]

	// If invoked as rgb-tray binary, or `arcobocconotto tray` (without subcommands)
	if exe == "rgb-tray" || (exe != "rgbctl" && len(args) == 1 && args[0] == "tray") || (len(args) >= 2 && args[0] == "tray" && args[1] == "--foreground") {
		tray.RunTray()
		return
	}

	// If invoked as standalone redragon-bridge
	if exe == "redragon-bridge" || (len(args) > 0 && args[0] == "bridge") {
		srv, err := redragon.StartBridgeServer("127.0.0.1:7744")
		if err != nil {
			log.Fatalf("failed to start Redragon bridge: %v", err)
		}
		defer srv.Close()
		log.Println("[redragon] Bridge server running on 127.0.0.1:7744. Press Ctrl+C to stop.")
		sigCh := make(chan os.Signal, 1)
		signal.Notify(sigCh, os.Interrupt, syscall.SIGTERM)
		<-sigCh
		return
	}

	// If invoked as rgbctl or subcommands like start/stop/list/status/devices/pair/weather
	if exe == "rgbctl" || (len(args) > 0 && isCLICommand(args[0])) {
		if err := cli.RunCLI(args); err != nil {
			fmt.Fprintf(os.Stderr, "error: %v\n", err)
			os.Exit(1)
		}
		return
	}

	if len(args) > 0 && (args[0] == "-h" || args[0] == "--help" || args[0] == "help") {
		cli.PrintUsage()
		return
	}

	// Server mode
	runServer()
}

func isCLICommand(cmd string) bool {
	switch cmd {
	case "start", "stop", "off", "resume", "on", "blackout", "toggle", "exit-blackout", "list", "status", "notify", "devices", "pair", "weather", "games", "game", "apps", "app", "roms", "tray", "exhaust", "areas", "brightness", "bright", "copilot", "controller", "8bitdo", "gamepad":
		return true
	default:
		return false
	}
}

func defaultConfigFile(filename, etcFallback string) string {
	if _, err := os.Stat(etcFallback); err == nil {
		return etcFallback
	}
	if home, err := os.UserHomeDir(); err == nil {
		dir := filepath.Join(home, ".config", "arcobocconotto")
		_ = os.MkdirAll(dir, 0700)
		return filepath.Join(dir, filename)
	}
	return etcFallback
}

func runServer() {
	guestAddr := getEnv("GUEST_OPENRGB_ADDR", "127.0.0.1:7742")
	hostAddr := getEnv("HOST_OPENRGB_ADDR", "127.0.0.1:7743")
	kbdAddr := getEnv("KEYBOARD_ADDR", "127.0.0.1:7744")
	bindAddr := getEnv("BIND_ADDR", "127.0.0.1:8000")
	secretsPath := getEnv("SECRETS_PATH", defaultConfigFile("secrets.json", "/etc/rgb-api/secrets.json"))
	pairedPath := getEnv("PAIRED_DEVICES_PATH", defaultConfigFile("paired_devices.json", "/etc/rgb-api/paired_devices.json"))
	weatherPath := getEnv("WEATHER_CONFIG_PATH", defaultConfigFile("weather.json", "/etc/rgb-api/weather.json"))
	gamesPath := getEnv("GAMES_CONFIG_PATH", defaultConfigFile("games.json", "/etc/rgb-api/games.json"))
	statePath := getEnv("STATE_PATH", defaultConfigFile("state.json", "/etc/rgb-api/state.json"))

	log.Printf("[arcobocconotto] Starting RGB daemon (Guest: %s, Host: %s, Keyboard: %s, Listen: %s)...", guestAddr, hostAddr, kbdAddr, bindAddr)

	fleet := openrgb.NewFleet(guestAddr, hostAddr)
	fleet.SetMouseOverlay(redragon.ApplyMouseOverlay)
	if kbdAddr != "" {
		fleet.SetKeyboardClient(redragon.NewClient(kbdAddr))
	}
	engine := effects.NewEngine(fleet)
	engine.SetStatePath(statePath)

	// Only open the in-process passive sink-output monitor when an application is
	// actively playing audio, and never use parec or any microphone input source.
	audioCap := audio.NewAudioCapture()
	audioCtx, cancelAudio := context.WithCancel(context.Background())
	effects.StartMediaSyncWatcher(audioCtx, engine, nil)
	go func() {
		ticker := time.NewTicker(18 * time.Millisecond)
		defer ticker.Stop()
		var lastStreamCheck time.Time
		var cachedHasStream bool
		var capStarted bool
		var lastActiveAt time.Time

		for {
			select {
			case <-audioCtx.Done():
				audioCap.Stop()
				return
			case now := <-ticker.C:
				eff := engine.Status()
				isMusicEff := strings.HasPrefix(eff, "music_") || eff == "album_art_ambient"
				if eff == "off" {
					if capStarted {
						audioCap.Stop()
						capStarted = false
					}
					engine.PushAudioState(effects.AudioState{LastUpdate: now})
					effects.SetRichAudioSnapshot(effects.RichAudioSnapshot{LastUpdate: now})
					continue
				}

				if capStarted || isMusicEff || now.Sub(lastStreamCheck) >= 250*time.Millisecond {
					cachedHasStream = audio.HasActivePlaybackStream()
					lastStreamCheck = now
				}

				if cachedHasStream || isMusicEff {
					if !capStarted {
						audioCap.Start()
						capStarted = true
					}
					st := audioCap.GetState()
					dsp := audio.GetLatestDSPFrame()
					tel := audio.GetAudioTelemetry()
					if st.Level > 0.015 || dsp.SignalDetected {
						lastActiveAt = now
					}
					engine.PushAudioState(effects.AudioState{
						Level:      st.Level,
						Beat:       st.Beat,
						Bands:      st.Bands,
						LastUpdate: st.LastUpdate,
					})
					effects.SetRichAudioSnapshot(effects.RichAudioSnapshot{
						Level:          st.Level,
						Beat:           st.Beat,
						Kick:           dsp.Kick,
						Snare:          dsp.Snare,
						HiHat:          dsp.HiHat,
						Flux:           dsp.Flux,
						RawPeak:        dsp.RawPeak,
						BPM:            tel.BPM,
						Bands:          st.Bands,
						SignalDetected: dsp.SignalDetected,
						Backend:        tel.ActiveBackend,
						DeviceName:     tel.DeviceName,
						LastUpdate:     now,
					})
				} else {
					if capStarted && now.Sub(lastActiveAt) > 4*time.Second {
						audioCap.Stop()
						capStarted = false
					}
					engine.PushAudioState(effects.AudioState{
						LastUpdate: now,
					})
					effects.SetRichAudioSnapshot(effects.RichAudioSnapshot{
						LastUpdate: now,
					})
				}
			}
		}
	}()

	auth, err := server.NewAuthManager(secretsPath)
	if err != nil {
		log.Fatalf("failed to initialize auth manager: %v", err)
	}

	weatherMgr := weather.NewManager(weatherPath, nil)
	weatherMgr.Start()
	effects.SetGlobalWeatherManager(weatherMgr)

	gamesMgr := games.NewManager(gamesPath, engine, nil)
	gamesMgr.Start()

	pm := pairing.NewPairingManager(pairedPath)
	srv := server.NewServer(auth, engine, pm, weatherMgr, gamesMgr)
	httpServer := &http.Server{
		Addr:         bindAddr,
		Handler:      srv,
		ReadTimeout:  10 * time.Second,
		WriteTimeout: 10 * time.Second,
	}

	// Restore last active effect or default to weather_metrics across reboots
	go func() {
		time.Sleep(1500 * time.Millisecond)
		if err := engine.LoadAndRestoreState(); err != nil {
			log.Printf("[arcobocconotto] Notice: State restore: %v (defaulting to weather_metrics)", err)
			_ = engine.Start("weather_metrics", nil)
		} else {
			log.Printf("[arcobocconotto] Active effect successfully restored across reboot: %s", engine.Status())
		}
	}()

	sigCh := make(chan os.Signal, 1)
	signal.Notify(sigCh, os.Interrupt, syscall.SIGTERM)

	go func() {
		if err := httpServer.ListenAndServe(); err != nil && err != http.ErrServerClosed {
			log.Fatalf("HTTP server error: %v", err)
		}
	}()

	log.Printf("[arcobocconotto] HTTP API and Web UI listening on http://%s", bindAddr)

	<-sigCh
	log.Println("[arcobocconotto] Shutting down gracefully...")

	cancelAudio()
	audioCap.Stop()
	gamesMgr.Stop()
	engine.Shutdown()
	fleet.Close()

	ctx, cancel := context.WithTimeout(context.Background(), 3*time.Second)
	defer cancel()
	_ = httpServer.Shutdown(ctx)

	log.Println("[arcobocconotto] Stopped.")
}

func getEnv(key, fallback string) string {
	if val := os.Getenv(key); val != "" {
		return val
	}
	return fallback
}
