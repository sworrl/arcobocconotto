package effects

import (
	"context"
	"math"
	"time"

	"arcobocconotto/pkg/openrgb"
)

// GameKeyHighlight defines a group of matrix coordinates (row, col) and their target color.
type GameKeyHighlight struct {
	Coords [][2]int
	Color  openrgb.Color
}

var (
	// Common keyboard coordinate groups on the 6x21 matrix
	keysWASD = [][2]int{
		{2, 3}, // W
		{3, 2}, // A
		{3, 3}, // S
		{3, 4}, // D
	}
	keysArrows = [][2]int{
		{4, 15}, // Up
		{5, 14}, // Left
		{5, 15}, // Down
		{5, 16}, // Right
	}
	keysNumRow1To0 = [][2]int{
		{1, 1}, {1, 2}, {1, 3}, {1, 4}, {1, 5},
		{1, 6}, {1, 7}, {1, 8}, {1, 9}, {1, 10},
	}
	keysNumRow1To5 = [][2]int{
		{1, 1}, {1, 2}, {1, 3}, {1, 4}, {1, 5},
	}
	keysFuncRowF1ToF12 = [][2]int{
		{0, 1}, {0, 2}, {0, 3}, {0, 4}, {0, 5}, {0, 6},
		{0, 7}, {0, 8}, {0, 9}, {0, 10}, {0, 11}, {0, 12},
	}
	keysFuncRowF1ToF4 = [][2]int{
		{0, 1}, {0, 2}, {0, 3}, {0, 4},
	}
	keysSpacebar = [][2]int{
		{5, 5}, {5, 6}, {5, 7}, {5, 8}, {5, 9},
	}
	keysModifiers = [][2]int{
		{4, 0}, {4, 1}, // LShift
		{5, 0}, {5, 1}, // LCtrl
		{5, 4},         // LAlt
		{2, 0}, {2, 1}, // Tab
	}
	keyEsc   = [][2]int{{0, 0}}
	keyEnter = [][2]int{{3, 13}, {3, 14}, {3, 15}}
)

var GameTacticalThemes = []ThemeDef{
	{
		ID:          "game_generative",
		Name:        "Bespoke Generative Game Wave (Per-Game & Per-Event)",
		Category:    "Gaming Legends",
		Description: "Deterministic heuristic + procedural wave theme synthesized uniquely for each game and input event",
		PaletteHex:  []string{"00F0FF", "FF00D0", "FFD700", "00FF66"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "game_bg3_tactical",
		Name:        "Baldur's Gate 3 (Tactical HUD)",
		Category:    "Gaming Legends",
		Description: "Astral Prism violet & Balduran gold wave with illuminated spell hotbar, party F1-F4, and turn-based keys",
		PaletteHex:  []string{"8A2BE2", "D4AF37", "B4145A", "00E1FF"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "game_beamng_telemetry",
		Name:        "BeamNG.drive (Sim Rig HUD)",
		Category:    "Gaming Legends",
		Description: "BeamNG tachometer orange & telemetry cyan with illuminated steering, gearbox, handbrake, and recovery keys",
		PaletteHex:  []string{"FF6600", "00D2FF", "FFBE00", "00FF64"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "game_zomboid_survival",
		Name:        "Project Zomboid (Knox Survival)",
		Category:    "Gaming Legends",
		Description: "Knox County twilight forest, biohazard amber, and blood crimson with illuminated survival, combat, and inventory keys",
		PaletteHex:  []string{"2E6F40", "CC1122", "FFAA00", "66FF88"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "game_fps_tactical",
		Name:        "FPS / Shooter (WASD + Arsenal)",
		Category:    "Gaming Legends",
		Description: "High-visibility tactical shooter layout illuminating WASD, weapon slots 1-8, Reload, Use, Sprint, Crouch, and Jump",
		PaletteHex:  []string{"FF3300", "00F0FF", "FFE600", "00FF66"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "game_rpg_adventure",
		Name:        "RPG & MMO (Spellbar & Quest)",
		Category:    "Gaming Legends",
		Description: "Arcane gold & mana sapphire aura with illuminated 1-0 ability hotbar, F1-F8 quickslots, Inventory, Map, and Journal",
		PaletteHex:  []string{"FFD700", "0088FF", "9933FF", "00FF99"},
		Motion:      MotionWave,
		Speed:       0.85,
	},
	{
		ID:          "game_rts_commander",
		Name:        "RTS & Strategy (Command Grid)",
		Category:    "Gaming Legends",
		Description: "Tactical radar emerald & command cyan with illuminated control groups 1-0, camera arrows, Attack-Move, and Build keys",
		PaletteHex:  []string{"00FF66", "00E5FF", "FFAA00", "0055AA"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "game_retro_dos",
		Name:        "Retro DOS (CRT Phosphor & VGA)",
		Category:    "Gaming Legends",
		Description: "Authentic IBM 5151 green phosphor & P3 amber CRT monitor glow with classic DOS arrow, Ctrl/Alt/Space, and F1-F10 keys",
		PaletteHex:  []string{"33FF33", "FFB000", "00AA44", "55FF88"},
		Motion:      MotionWave,
		Speed:       0.75,
	},
	{
		ID:          "game_win95_classic",
		Name:        "Classic Windows 95/98 PC Gaming",
		Category:    "Gaming Legends",
		Description: "Nostalgic Win95 desktop teal (#008080), VGA navy (#000080), and Sound Blaster gold with classic PC gaming highlights",
		PaletteHex:  []string{"008080", "0044AA", "FFD700", "00CED1"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "game_arcade_cabinet",
		Name:        "Retro Arcade & Emulator Neon",
		Category:    "Gaming Legends",
		Description: "16-bit/32-bit arcade cabinet neon magenta, electric cyan, and coin-slot gold with directional & action button highlights",
		PaletteHex:  []string{"FF007F", "00F0FF", "FFE600", "8A2BE2"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
}

// runGameTacticalEffect renders a smooth ambient wave across all chassis zones and the keyboard
// background while illuminating specific tactical key clusters for the active game.
func runGameTacticalEffect(
	ctx context.Context,
	fleet *openrgb.Fleet,
	ambientPalette []openrgb.Color,
	speed float64,
	highlights []GameKeyHighlight,
) error {
	palette := smoothLiftPalette(ambientPalette)
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()

	type keySpec struct {
		col openrgb.Color
	}
	var keyMap [6][21]*keySpec
	for _, hl := range highlights {
		c := hl.Color
		for _, coord := range hl.Coords {
			r, col := coord[0], coord[1]
			if r >= 0 && r < 6 && col >= 0 && col < 21 {
				keyMap[r][col] = &keySpec{col: c}
			}
		}
	}

	t := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.015 * speed
			arrays := make(map[int][]openrgb.Color)

			// 1. RAM (0..3)
			for i, zi := range RAMZones {
				buf := make([]openrgb.Color, 5)
				for j := 0; j < 5; j++ {
					phase := t*0.85 + float64(i)*0.35 + float64(j)*0.12
					buf[j] = blendPalette(palette, phase)
				}
				arrays[zi] = buf
			}

			// 2. GPU (4) & Mobo (9)
			arrays[GPUZone] = []openrgb.Color{blendPalette(palette, t*0.7+1.0)}
			moboCol := blendPalette(palette, t*0.65+0.5)
			arrays[MoboOnboardZone] = []openrgb.Color{moboCol, moboCol}

			// 3. Mouse (5, 6, 7)
			mouseCol := blendPalette(palette, t*0.8+1.5)
			arrays[5] = []openrgb.Color{mouseCol}
			arrays[6] = []openrgb.Color{mouseCol}
			mStrip := make([]openrgb.Color, 9)
			for j := 0; j < 9; j++ {
				mStrip[j] = blendPalette(palette, t*0.9+float64(j)*0.12)
			}
			arrays[7] = mStrip

			// 4. ARGB Fans (8, 10, 11, 12)
			for i, zi := range ARGBZones {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for j := 0; j < n; j++ {
					phase := t*0.8 + float64(i)*0.45 + float64(j)/float64(n)*1.2
					buf[j] = blendPalette(palette, phase)
				}
				arrays[zi] = buf
			}

			// 5. Keyboard (16): Smooth ambient backdrop + Tactical Keymap Overlay
			kBuf := make([]openrgb.Color, 126)
			keyPulse := 0.88 + 0.12*((math.Sin(t*1.6)+1.0)/2.0)

			for row := 0; row < 6; row++ {
				for col := 0; col < 21; col++ {
					idx := row*21 + col
					if spec := keyMap[row][col]; spec != nil {
						kBuf[idx] = Scale(spec.col, keyPulse)
					} else {
						phase := t*0.75 + float64(col)*0.06 + float64(row)*0.12
						amb := blendPalette(palette, phase)
						kBuf[idx] = Scale(amb, 0.45)
					}
				}
			}
			arrays[KeyboardZone] = kBuf

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func init() {
	// 1. Baldur's Gate 3 (Astral Prism & Balduran Tactical)
	Register("game_bg3_tactical", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 138, G: 43, B: 226}, // Illithid Astral Violet
			{R: 212, G: 175, B: 55}, // Balduran Gold
			{R: 180, G: 20, B: 90},  // Netherese Crimson
			{R: 45, G: 25, B: 95},   // Shadowfell Indigo
		}
		highlights := []GameKeyHighlight{
			{Coords: keysWASD, Color: openrgb.Color{R: 255, G: 215, B: 0}},                  // Camera WASD (Gold)
			{Coords: keysNumRow1To0, Color: openrgb.Color{R: 0, G: 225, B: 255}},            // Spell/Action Hotbar 1-0 (Arcane Cyan)
			{Coords: keysFuncRowF1ToF4, Color: openrgb.Color{R: 255, G: 140, B: 0}},         // Party Members F1-F4 (Amber)
			{Coords: [][2]int{{0, 5}, {0, 8}}, Color: openrgb.Color{R: 0, G: 255, B: 120}},  // F5 Quicksave / F8 Quickload
			{Coords: keysSpacebar, Color: openrgb.Color{R: 255, G: 50, B: 120}},             // End Turn / Turn-Based Mode
			{Coords: [][2]int{{2, 9}, {4, 9}, {3, 6}, {4, 5}, {4, 3}, {2, 6}}, Color: openrgb.Color{R: 230, G: 190, B: 255}}, // I, M, G, C, Z, T
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 0.9, highlights)
	})

	// 2. BeamNG.drive (Vehicle Telemetry & Sim Rig)
	Register("game_beamng_telemetry", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 255, G: 102, B: 0}, // BeamNG Signature Orange
			{R: 0, G: 210, B: 255}, // Nitrous / Telemetry Cyan
			{R: 255, G: 190, B: 0}, // Tachometer Amber
			{R: 30, G: 60, B: 110}, // Asphalt Midnight
		}
		highlights := []GameKeyHighlight{
			{Coords: keysWASD, Color: openrgb.Color{R: 255, G: 110, B: 0}},          // Throttle / Steer (BeamNG Orange)
			{Coords: keysArrows, Color: openrgb.Color{R: 255, G: 110, B: 0}},        // Arrow Steering
			{Coords: keysSpacebar, Color: openrgb.Color{R: 255, G: 20, B: 40}},      // Handbrake (Brake Red)
			{Coords: [][2]int{{2, 2}, {2, 4}, {4, 3}, {4, 4}}, Color: openrgb.Color{R: 0, G: 240, B: 255}}, // Q, E, Z, X Gearbox
			{Coords: [][2]int{{2, 5}, {0, 14}, {0, 16}}, Color: openrgb.Color{R: 0, G: 255, B: 100}},       // R, Ins, Home (Vehicle Reset/Recover)
			{Coords: [][2]int{{4, 8}, {3, 7}, {4, 6}}, Color: openrgb.Color{R: 255, G: 230, B: 0}},         // N (Lights), H (Horn), V (Camera)
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 1.0, highlights)
	})

	// 3. Project Zomboid (Knox Event Survival)
	Register("game_zomboid_survival", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 46, G: 111, B: 64},  // Knox Pine Forest Green
			{R: 190, G: 20, B: 35},  // Zombie Bite Crimson
			{R: 230, G: 150, B: 20}, // Flashlight Amber
			{R: 30, G: 55, B: 75},   // Kentucky Night Rain
		}
		highlights := []GameKeyHighlight{
			{Coords: keysWASD, Color: openrgb.Color{R: 80, G: 255, B: 120}},                 // Survival Movement WASD
			{Coords: keysSpacebar, Color: openrgb.Color{R: 255, G: 40, B: 40}},              // Shove / Stomp (Blood Red)
			{Coords: keysNumRow1To5, Color: openrgb.Color{R: 255, G: 190, B: 40}},           // Belt / Back Weapons 1-5 (Amber)
			{Coords: [][2]int{{2, 4}, {2, 5}, {3, 5}}, Color: openrgb.Color{R: 0, G: 230, B: 255}}, // E (Interact), R (Reload), F (Flashlight)
			{Coords: [][2]int{{2, 9}, {3, 7}, {4, 9}, {3, 8}}, Color: openrgb.Color{R: 180, G: 255, B: 200}}, // I (Inv), H (Health), M (Map), J (Skills)
			{Coords: [][2]int{{2, 2}}, Color: openrgb.Color{R: 255, G: 0, B: 80}},           // Q (Shout / Antidote Warning!)
			{Coords: keysModifiers, Color: openrgb.Color{R: 120, G: 200, B: 255}},
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 0.8, highlights)
	})

	// 4. FPS / Boomer Shooter Tactical (DOOM, Quake, Half-Life, CS, Halo, etc.)
	Register("game_fps_tactical", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 255, G: 55, B: 0},
			{R: 0, G: 220, B: 255},
			{R: 255, G: 180, B: 0},
			{R: 80, G: 20, B: 60},
		}
		highlights := []GameKeyHighlight{
			{Coords: keysWASD, Color: openrgb.Color{R: 255, G: 50, B: 20}},
			{Coords: keysNumRow1To0[:8], Color: openrgb.Color{R: 255, G: 200, B: 0}},
			{Coords: [][2]int{{2, 4}, {2, 5}, {3, 5}, {2, 2}, {3, 6}}, Color: openrgb.Color{R: 0, G: 255, B: 220}}, // E, R, F, Q, G
			{Coords: keysSpacebar, Color: openrgb.Color{R: 0, G: 200, B: 255}},
			{Coords: keysModifiers, Color: openrgb.Color{R: 255, G: 130, B: 0}},
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 1.0, highlights)
	})

	// 5. RPG / Adventure Tactical (Elder Scrolls, Witcher, Elden Ring, Fallout, Diablo, etc.)
	Register("game_rpg_adventure", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 255, G: 200, B: 40},
			{R: 0, G: 130, B: 255},
			{R: 150, G: 50, B: 255},
			{R: 0, G: 210, B: 140},
		}
		highlights := []GameKeyHighlight{
			{Coords: keysWASD, Color: openrgb.Color{R: 255, G: 215, B: 0}},
			{Coords: keysNumRow1To0, Color: openrgb.Color{R: 0, G: 200, B: 255}},
			{Coords: keysFuncRowF1ToF4, Color: openrgb.Color{R: 0, G: 255, B: 140}},
			{Coords: [][2]int{{2, 4}, {2, 5}, {2, 9}, {4, 9}, {3, 8}, {4, 5}}, Color: openrgb.Color{R: 220, G: 150, B: 255}}, // E, R, I, M, J, C
			{Coords: keysSpacebar, Color: openrgb.Color{R: 255, G: 170, B: 40}},
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 0.85, highlights)
	})

	// 6. RTS / Strategy Commander (StarCraft, Command & Conquer, Warcraft, Age of Empires, Civ, X-COM)
	Register("game_rts_commander", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 0, G: 240, B: 110},
			{R: 0, G: 200, B: 255},
			{R: 255, G: 180, B: 0},
			{R: 20, G: 80, B: 130},
		}
		highlights := []GameKeyHighlight{
			{Coords: keysNumRow1To0, Color: openrgb.Color{R: 255, G: 215, B: 0}}, // Control Groups 1-0
			{Coords: keysArrows, Color: openrgb.Color{R: 0, G: 240, B: 255}},     // Map Scroll Arrows
			{Coords: [][2]int{{3, 2}, {3, 3}, {3, 7}, {4, 7}, {2, 11}}, Color: openrgb.Color{R: 255, G: 70, B: 50}}, // A (Attack), S (Stop), H (Hold), B (Build), P (Patrol)
			{Coords: keysFuncRowF1ToF4, Color: openrgb.Color{R: 0, G: 255, B: 150}},
			{Coords: keysModifiers, Color: openrgb.Color{R: 0, G: 200, B: 255}},
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 0.9, highlights)
	})

	// 7. Retro DOS (CRT Green & Amber Phosphor + Classic DOS Keymap)
	Register("game_retro_dos", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 51, G: 255, B: 51},  // IBM 5151 P1 Green Phosphor
			{R: 255, G: 176, B: 0},  // IBM P3 Amber Phosphor
			{R: 0, G: 200, B: 100},  // CGA Cyan-Green
			{R: 35, G: 110, B: 45},  // Deep CRT Scanline Green
		}
		highlights := []GameKeyHighlight{
			{Coords: keysArrows, Color: openrgb.Color{R: 255, G: 190, B: 0}},                 // Classic DOS Arrow Movement (Amber)
			{Coords: keysWASD, Color: openrgb.Color{R: 120, G: 255, B: 120}},                 // WASD
			{Coords: [][2]int{{5, 0}, {5, 1}, {5, 4}}, Color: openrgb.Color{R: 255, G: 90, B: 0}}, // Ctrl (Fire) & Alt (Strafe/Jump)
			{Coords: keysSpacebar, Color: openrgb.Color{R: 255, G: 215, B: 0}},               // Space (Open / Use)
			{Coords: keyEnter, Color: openrgb.Color{R: 255, G: 190, B: 0}},                   // Enter
			{Coords: keysFuncRowF1ToF12[:10], Color: openrgb.Color{R: 0, G: 255, B: 160}},    // F1-F10 DOS Function Row
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 0.75, highlights)
	})

	// 8. Classic Windows 95/98 Retro PC
	Register("game_win95_classic", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 0, G: 148, B: 148},  // Classic Win95 Desktop Teal
			{R: 0, G: 68, B: 170},   // Win95 Titlebar Navy Blue
			{R: 255, G: 200, B: 40}, // Sound Blaster 16 Gold
			{R: 0, G: 210, B: 210},  // Voodoo 3dfx Cyan
		}
		highlights := []GameKeyHighlight{
			{Coords: keysWASD, Color: openrgb.Color{R: 255, G: 215, B: 0}},
			{Coords: keysArrows, Color: openrgb.Color{R: 255, G: 215, B: 0}},
			{Coords: keysNumRow1To5, Color: openrgb.Color{R: 0, G: 245, B: 255}},
			{Coords: keysSpacebar, Color: openrgb.Color{R: 0, G: 255, B: 180}},
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 0.8, highlights)
	})

	// 9. Retro Arcade & Console Emulator Neon
	Register("game_arcade_cabinet", func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		palette := []openrgb.Color{
			{R: 255, G: 0, B: 127},
			{R: 0, G: 240, B: 255},
			{R: 255, G: 230, B: 0},
			{R: 138, G: 43, B: 226},
		}
		highlights := []GameKeyHighlight{
			{Coords: keysArrows, Color: openrgb.Color{R: 255, G: 230, B: 0}}, // Joystick Directions
			{Coords: keysWASD, Color: openrgb.Color{R: 255, G: 230, B: 0}},
			{Coords: [][2]int{{4, 3}, {4, 4}, {4, 5}, {3, 2}, {3, 3}, {3, 4}}, Color: openrgb.Color{R: 255, G: 0, B: 100}}, // Z, X, C, A, S, D Arcade Buttons
			{Coords: [][2]int{{1, 1}, {1, 5}}, Color: openrgb.Color{R: 0, G: 255, B: 120}},                                  // 1 (P1 Start), 5 (Insert Coin)
			{Coords: keysSpacebar, Color: openrgb.Color{R: 0, G: 240, B: 255}},
			{Coords: keyEsc, Color: openrgb.Color{R: 255, G: 60, B: 60}},
		}
		return runGameTacticalEffect(ctx, fleet, palette, 0.95, highlights)
	})
}
