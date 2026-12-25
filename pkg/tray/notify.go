package tray

import (
	"context"
	"encoding/json"
	"fmt"
	"log"
	"os"
	"path/filepath"
	"regexp"
	"runtime"
	"strings"
	"sync"
	"time"

	"arcobocconotto/pkg/cli"
	"github.com/godbus/dbus/v5"
)

type NotificationRule struct {
	Name         string   `json:"name"`
	App          string   `json:"app,omitempty"`
	SummaryMatch string   `json:"summary_match,omitempty"`
	BodyMatch    string   `json:"body_match,omitempty"`
	Urgency      string   `json:"urgency,omitempty"`
	HasSound     bool     `json:"has_sound,omitempty"`
	SoundName    string   `json:"sound_name,omitempty"`
	Category     string   `json:"category,omitempty"`
	Color        string   `json:"color"`
	Style        string   `json:"style"`
	Zones        []string `json:"zones"`
	DurationMs   int      `json:"duration_ms"`
}

type NotificationConfig struct {
	Enabled           bool               `json:"enabled"`
	DefaultColor      string             `json:"default_color"`
	DefaultStyle      string             `json:"default_style"`
	DefaultZones      []string           `json:"default_zones"`
	DefaultDurationMs int                `json:"default_duration_ms"`
	Rules             []NotificationRule `json:"rules"`
}

func DefaultNotificationConfig() *NotificationConfig {
	return &NotificationConfig{
		Enabled:           true,
		DefaultColor:      "00F0FF",
		DefaultStyle:      "triple_flash",
		DefaultZones:      []string{"all"},
		DefaultDurationMs: 1800,
		Rules: []NotificationRule{
			{
				Name:       "Critical System & Hardware Alerts",
				Urgency:    "critical",
				Color:      "FF0000",
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 2200,
			},
			{
				Name:       "Discord Messages & Mentions",
				App:        "(?i)discord",
				Color:      "5865F2", // Discord Blurple
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Signal Private Messenger",
				App:        "(?i)signal",
				Color:      "3A76F0", // Signal Blue
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Slack Workspace Alerts",
				App:        "(?i)slack",
				Color:      "E01E5A", // Slack Aubergine/Magenta
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Telegram Messenger",
				App:        "(?i)telegram",
				Color:      "229ED9", // Telegram Azure
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Steam Gaming & Invites",
				App:        "(?i)steam",
				Color:      "66C0F4", // Steam Neon Cyan
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Spotify Music & Media",
				App:        "(?i)spotify",
				Color:      "1DB954", // Spotify Emerald Green
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1600,
			},
			{
				Name:       "Firefox Browser",
				App:        "(?i)firefox",
				Color:      "FF7139", // Firefox Flame Orange
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Chrome & Chromium Browser",
				App:        "(?i)chrome|chromium|google",
				Color:      "4285F4", // Google Blue
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Thunderbird & Email",
				App:        "(?i)thunderbird|mail|kmail",
				Color:      "0A84FF", // Mail Royal Blue
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "VSCode & Code Editors",
				App:        "(?i)code|vscode|vscodium",
				Color:      "007ACC", // VSCode Azure
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "GitHub & Developer Tools",
				App:        "(?i)github|git",
				Color:      "8957E5", // GitHub Purple
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Terminal & Shell Notifications",
				App:        "(?i)konsole|terminal|alacritty|kitty|wezterm",
				Color:      "00FF41", // Matrix / Terminal Phosphor Green
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:         "Errors, Warnings & Build Failures",
				SummaryMatch: "(?i)error|fail|exception|crash|broken|warning",
				Color:        "FF0033", // Crimson Fire Red
				Style:        "triple_flash",
				Zones:        []string{"all"},
				DurationMs:   2200,
			},
			{
				Name:       "KDE Plasma & System Updates",
				App:        "(?i)plasma|discover|kded|systemsettings",
				Color:      "1D99F3", // KDE Plasma Neon Cyan
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Calendar & Reminders",
				App:        "(?i)calendar|korganizer|clock|alarm|timer",
				Color:      "FF9500", // Amber Gold
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
			{
				Name:       "Audio & Sound Effect Events",
				HasSound:   true,
				Color:      "FFAA00", // Warm Golden Amber
				Style:      "triple_flash",
				Zones:      []string{"all"},
				DurationMs: 1800,
			},
		},
	}
}

type NotificationManager struct {
	mu     sync.RWMutex
	cfg    *NotificationConfig
	appCfg *cli.Config
	path   string
}

func NewNotificationManager(appCfg *cli.Config) *NotificationManager {
	home, _ := os.UserHomeDir()
	configPath := filepath.Join(home, ".config", "arcobocconotto", "notifications.json")

	nm := &NotificationManager{
		appCfg: appCfg,
		path:   configPath,
	}
	nm.Load()
	return nm
}

func (nm *NotificationManager) Load() {
	nm.mu.Lock()
	defer nm.mu.Unlock()

	data, err := os.ReadFile(nm.path)
	if err != nil {
		nm.cfg = DefaultNotificationConfig()
		_ = nm.saveLocked()
		return
	}

	var parsed NotificationConfig
	if err := json.Unmarshal(data, &parsed); err != nil {
		log.Printf("[notify] Error parsing %s: %v, using defaults", nm.path, err)
		nm.cfg = DefaultNotificationConfig()
		return
	}
	nm.cfg = &parsed
}

func (nm *NotificationManager) Save() error {
	nm.mu.Lock()
	defer nm.mu.Unlock()
	return nm.saveLocked()
}

func (nm *NotificationManager) saveLocked() error {
	if nm.cfg == nil {
		return nil
	}
	dir := filepath.Dir(nm.path)
	_ = os.MkdirAll(dir, 0755)

	data, err := json.MarshalIndent(nm.cfg, "", "  ")
	if err != nil {
		return err
	}
	return os.WriteFile(nm.path, data, 0644)
}

func (nm *NotificationManager) Match(app, summary, body, urgency, soundName, category string, hasSound bool) (color, style string, zones []string, dur int, ok bool) {
	nm.mu.RLock()
	defer nm.mu.RUnlock()

	if nm.cfg == nil || !nm.cfg.Enabled {
		return "", "", nil, 0, false
	}

	for _, rule := range nm.cfg.Rules {
		if rule.Urgency != "" && !strings.EqualFold(rule.Urgency, urgency) {
			continue
		}
		if rule.HasSound && !hasSound {
			continue
		}
		if rule.App != "" && !matchRegexOrSub(rule.App, app) {
			continue
		}
		if rule.SummaryMatch != "" && !matchRegexOrSub(rule.SummaryMatch, summary) {
			continue
		}
		if rule.BodyMatch != "" && !matchRegexOrSub(rule.BodyMatch, body) {
			continue
		}
		if rule.SoundName != "" && !matchRegexOrSub(rule.SoundName, soundName) {
			continue
		}
		if rule.Category != "" && !matchRegexOrSub(rule.Category, category) {
			continue
		}

		// Matched rule!
		z := rule.Zones
		if len(z) == 0 {
			z = nm.cfg.DefaultZones
		}
		durMs := rule.DurationMs
		if durMs <= 0 {
			durMs = nm.cfg.DefaultDurationMs
		}
		return rule.Color, rule.Style, z, durMs, true
	}

	// Default fallback rule
	return nm.cfg.DefaultColor, nm.cfg.DefaultStyle, nm.cfg.DefaultZones, nm.cfg.DefaultDurationMs, true
}

func matchRegexOrSub(pattern, target string) bool {
	if pattern == "" || pattern == "*" {
		return true
	}
	if re, err := regexp.Compile(pattern); err == nil {
		return re.MatchString(target)
	}
	return strings.Contains(strings.ToLower(target), strings.ToLower(pattern))
}

// StartDBusListener starts background DBus eavesdropping for desktop notifications
func StartDBusListener(ctx context.Context, nm *NotificationManager, app *TrayApp) {
	if runtime.GOOS == "windows" {
		return
	}
	go func() {
		for {
			select {
			case <-ctx.Done():
				return
			default:
			}

			err := runDBusSession(ctx, nm, app)
			if err != nil {
				log.Printf("[notify] DBus session error: %v, retrying in 5s...", err)
				select {
				case <-ctx.Done():
					return
				case <-time.After(5 * time.Second):
				}
			}
		}
	}()
}

func runDBusSession(ctx context.Context, nm *NotificationManager, app *TrayApp) error {
	conn, err := dbus.ConnectSessionBus()
	if err != nil {
		return fmt.Errorf("connect session bus: %w", err)
	}
	defer conn.Close()

	rules := []string{
		"type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
	}
	call := conn.BusObject().Call("org.freedesktop.DBus.Monitoring.BecomeMonitor", 0, rules, uint32(0))
	if call.Err != nil {
		return fmt.Errorf("BecomeMonitor call: %w", call.Err)
	}

	msgChan := make(chan *dbus.Message, 100)
	conn.Eavesdrop(msgChan)

	log.Printf("[notify] RGB notification listener attached to session DBus")

	for {
		select {
		case <-ctx.Done():
			return nil
		case msg, ok := <-msgChan:
			if !ok {
				return fmt.Errorf("message channel closed")
			}

			member, _ := msg.Headers[dbus.FieldMember].Value().(string)
			if member != "Notify" || len(msg.Body) < 5 {
				continue
			}

			appName, _ := msg.Body[0].(string)
			// Ignore internal notifications from arcobocconotto
			if strings.EqualFold(appName, "arcobocconotto") {
				continue
			}

			summary, _ := msg.Body[3].(string)
			body, _ := msg.Body[4].(string)

			urgency := "normal"
			soundName := ""
			category := ""
			hasSound := false

			if len(msg.Body) >= 7 {
				if hints, ok := msg.Body[6].(map[string]dbus.Variant); ok {
					if u, ok := hints["urgency"]; ok {
						switch fmt.Sprintf("%v", u.Value()) {
						case "0":
							urgency = "low"
						case "1":
							urgency = "normal"
						case "2":
							urgency = "critical"
						}
					}
					if s, ok := hints["sound-name"]; ok {
						soundName = fmt.Sprintf("%v", s.Value())
						hasSound = true
					}
					if s, ok := hints["sound-file"]; ok && soundName == "" {
						soundName = fmt.Sprintf("%v", s.Value())
						hasSound = true
					}
					if c, ok := hints["category"]; ok {
						category = fmt.Sprintf("%v", c.Value())
					}
					if s, ok := hints["suppress-sound"]; ok && fmt.Sprintf("%v", s.Value()) == "true" {
						hasSound = false
					}
				}
			}

			color, style, zones, dur, matched := nm.Match(appName, summary, body, urgency, soundName, category, hasSound)
			if !matched {
				continue
			}

			log.Printf("[notify] Matched notification: App=%q, Urgency=%s, Sound=%v -> RGB(%s, %s, %v, %dms)",
				appName, urgency, hasSound, color, style, zones, dur)

			// Trigger RGB notification via API
			go app.TriggerRGBNotification(color, style, zones, dur)
		}
	}
}
