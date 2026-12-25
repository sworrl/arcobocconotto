package redragon

import (
	"fmt"
	"hash/fnv"
	"math"
	"strings"
	"sync"

	"arcobocconotto/pkg/openrgb"
)

// EventWaveMorphology defines the consistent, recognizable wave geometry for a specific
// controller or keyboard event within a game or app's generative theme.
type EventWaveMorphology string

const (
	WaveMorphRadialRing EventWaveMorphology = "radial_ring"   // Concentric expanding pond ripple rings
	WaveMorphSpiral     EventWaveMorphology = "spiral_vortex" // Swirling logarithmic spiral crest
	WaveMorphDiamond    EventWaveMorphology = "diamond_shock" // Sharp Manhattan/octagonal shockwave
	WaveMorphCrossBeam  EventWaveMorphology = "cross_beam"    // Perpendicular planar wave beams
	WaveMorphBowWake    EventWaveMorphology = "bow_wake"      // Parabolic directional surf wake
	WaveMorphTidalBore  EventWaveMorphology = "tidal_bore"    // Full-span rolling plasma bore
)

// GameEventSignature is the deterministic, consistent visual and physical signature for a specific
// input event (e.g., "A", "B", "X", "Y", "LB", "RB", "LT", "RT", "LStick", "RStick", "DPad-Up", etc.)
// tailored to a specific game or application.
type GameEventSignature struct {
	EventName  string              `json:"event_name"`
	CrestColor openrgb.Color       `json:"crest_color"`
	CrestHex   string              `json:"crest_hex"`
	WakeColor  openrgb.Color       `json:"wake_color"`
	WakeHex    string              `json:"wake_hex"`
	Morphology EventWaveMorphology `json:"morphology"`
	Speed      float64             `json:"speed"`      // Columns/sec (16..29)
	Wavelength float64             `json:"wavelength"` // Crest spacing (2.4..4.8)
	Width      float64             `json:"width"`      // Packet envelope width (1.8..3.2)
	Damping    float64             `json:"damping"`    // Decay exponent (1.25..1.85)
}

// GameGenerativeTheme holds the deterministic heuristic + procedural lighting and wave theme
// synthesized for a specific game, emulator, or desktop application.
type GameGenerativeTheme struct {
	GameID            string                        `json:"game_id"`
	GameName          string                        `json:"game_name"`
	Platform          string                        `json:"platform"`
	Kind              string                        `json:"kind"`     // "game", "app", "emulator", "launcher"
	Category          string                        `json:"category"` // e.g. "FPS & Action", "AI & Coding", "Browser & Web"
	Seed              uint64                        `json:"seed"`
	Archetype         string                        `json:"archetype"`
	RecommendedEffect string                        `json:"recommended_effect"`
	KeyProfile        string                        `json:"key_profile"` // "fps_wasd", "ide_code", "browser_nav", etc.
	MotionHint        string                        `json:"motion_hint"` // "ocean_swell", "tactical_scan", "neon_stream", "ember_hearth", "aurora_curtain", "phosphor_rain"
	AmbientPalette    [4]openrgb.Color              `json:"ambient_palette"`
	AmbientHex        [4]string                     `json:"ambient_hex"`
	WaveTurbulence    float64                       `json:"wave_turbulence"`
	WaveSpeedScale    float64                       `json:"wave_speed_scale"`
	EventMap          map[string]GameEventSignature `json:"event_map"`
}

var (
	activeGameMu    sync.RWMutex
	activeGameTheme GameGenerativeTheme
)

func init() {
	activeGameTheme = SynthesizeContextTheme("default", "Arcobocconotto Rig", "native", "app", "System & Hardware")
}

// SetActiveGameContext updates the live game/app context so the 8BitDo controller wave engine,
// Fire Ring LEDs, and `game_generative` effect automatically adopt the active profile's bespoke
// heuristic/generative theme and per-event wave signatures.
func SetActiveGameContext(gameID, gameName, platform string) GameGenerativeTheme {
	return SetActiveContext(gameID, gameName, platform, "", "")
}

// SetActiveContext updates the live context with explicit kind ("game"|"app"|"emulator") and category.
func SetActiveContext(id, name, platform, kind, category string) GameGenerativeTheme {
	var theme GameGenerativeTheme
	if strings.TrimSpace(id) == "" && strings.TrimSpace(name) == "" {
		theme = SynthesizeContextTheme("default", "Arcobocconotto Rig", "native", "app", "System & Hardware")
	} else {
		theme = SynthesizeContextTheme(id, name, platform, kind, category)
	}
	activeGameMu.Lock()
	activeGameTheme = theme
	activeGameMu.Unlock()

	UpdateControllerRigPalette(theme.AmbientPalette[0], theme.AmbientPalette[1])
	return theme
}

// GetActiveGameTheme returns the currently active game or app's generative theme.
func GetActiveGameTheme() GameGenerativeTheme {
	activeGameMu.RLock()
	defer activeGameMu.RUnlock()
	return activeGameTheme
}

func fnvSeed64(parts ...string) uint64 {
	h := fnv.New64a()
	for _, p := range parts {
		_, _ = h.Write([]byte(strings.ToLower(strings.TrimSpace(p))))
		_, _ = h.Write([]byte{0})
	}
	s := h.Sum64()
	if s == 0 {
		s = 0x9E3779B97F4A7C15
	}
	return s
}

func splitMix64(x uint64) uint64 {
	x += 0x9e3779b97f4a7c15
	x = (x ^ (x >> 30)) * 0xbf58476d1ce4e5b9
	x = (x ^ (x >> 27)) * 0x94d049bb133111eb
	return x ^ (x >> 31)
}

func seedFloat01(seed uint64, salt string) float64 {
	v := splitMix64(seed ^ fnvSeed64(salt))
	return float64(v&0xFFFFFF) / float64(0x1000000)
}

func colorToHexStr(c openrgb.Color) string {
	return fmt.Sprintf("#%02X%02X%02X", c.R, c.G, c.B)
}

type gameHeuristicRule struct {
	Tokens       []string
	Kind         string // "game", "app", "emulator" (empty = inherit caller hint)
	Category     string
	Archetype    string
	RecEffect    string
	KeyProfile   string
	MotionHint   string
	BaseHues     [4]float64 // 0..1 HSV hues
	BaseSats     [4]float64
	BaseVals     [4]float64
	Turbulence   float64
	SpeedScale   float64
	PrimaryMorph EventWaveMorphology
}

var bespokeHeuristicTable = []gameHeuristicRule{
	// =========================================================================
	// 1. Flagship & Installed PC Games
	// =========================================================================
	{
		Tokens: []string{"baldur", "bg3", "divinity: original sin", "pillars of eternity", "pathfinder"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Astral Arcane & Eldritch Weave",
		RecEffect: "game_bg3_tactical", KeyProfile: "rpg_spellbar", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.77, 0.12, 0.53, 0.94}, BaseSats: [4]float64{0.92, 0.88, 0.90, 0.90}, BaseVals: [4]float64{0.95, 1.00, 0.95, 0.92},
		Turbulence: 0.62, SpeedScale: 0.92, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"max payne"},
		Kind: "game", Category: "FPS & Action", Archetype: "Neo-Noir Bullet-Time & Muzzle Wake",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.08, 0.54, 0.99, 0.13}, BaseSats: [4]float64{0.95, 0.82, 0.94, 0.88}, BaseVals: [4]float64{1.00, 0.95, 0.98, 0.90},
		Turbulence: 0.78, SpeedScale: 0.85, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"doom", "heretic", "hexen", "quak", "ultrakill"},
		Kind: "game", Category: "FPS & Action", Archetype: "Argent Hellfire & BFG Plasma Shock",
		RecEffect: "doom_slayer", KeyProfile: "fps_wasd", MotionHint: "ember_hearth",
		BaseHues: [4]float64{0.01, 0.06, 0.34, 0.51}, BaseSats: [4]float64{0.98, 0.96, 0.95, 0.92}, BaseVals: [4]float64{1.00, 1.00, 0.98, 0.96},
		Turbulence: 0.95, SpeedScale: 1.25, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"armored core"},
		Kind: "game", Category: "FPS & Action", Archetype: "Rubicon Coral Resonance & Assault Boost",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.96, 0.53, 0.07, 0.78}, BaseSats: [4]float64{0.96, 0.92, 0.94, 0.85}, BaseVals: [4]float64{1.00, 0.98, 0.96, 0.90},
		Turbulence: 0.90, SpeedScale: 1.22, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"control resonant", "control.exe", "alan wake"},
		Kind: "game", Category: "FPS & Action", Archetype: "Oldest House Astral Pyramid & Hiss",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.99, 0.52, 0.12, 0.73}, BaseSats: [4]float64{0.95, 0.35, 0.82, 0.78}, BaseVals: [4]float64{1.00, 0.96, 0.92, 0.90},
		Turbulence: 0.76, SpeedScale: 1.02, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"counter-strike", "cs2", "bodycam", "valorant", "rainbow six", "escape from tarkov", "ready or not"},
		Kind: "game", Category: "FPS & Action", Archetype: "Ballistic Shockfront & Sonar Sweep",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.57, 0.10, 0.01, 0.49}, BaseSats: [4]float64{0.92, 0.95, 0.96, 0.85}, BaseVals: [4]float64{0.98, 1.00, 0.98, 1.00},
		Turbulence: 0.88, SpeedScale: 1.22, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"black mesa", "half-life", "halflife"},
		Kind: "game", Category: "FPS & Action", Archetype: "Xen Resonance Cascade & HEV Pulse",
		RecEffect: "halflife_lambda", KeyProfile: "fps_wasd", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.07, 0.32, 0.54, 0.12}, BaseSats: [4]float64{0.98, 0.94, 0.92, 0.94}, BaseVals: [4]float64{1.00, 0.96, 0.98, 0.98},
		Turbulence: 0.85, SpeedScale: 1.12, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"portal"},
		Kind: "game", Category: "FPS & Action", Archetype: "Aperture Dual-Portal Continuum",
		RecEffect: "portal_aperture", KeyProfile: "fps_wasd", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.55, 0.07, 0.58, 0.11}, BaseSats: [4]float64{0.96, 0.96, 0.35, 0.90}, BaseVals: [4]float64{1.00, 1.00, 0.98, 0.94},
		Turbulence: 0.65, SpeedScale: 1.05, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"cyberpunk", "redlauncher", "ghostrunner", "deus ex", "system shock"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Night City Cyberdeck & Blackwall",
		RecEffect: "cyberpunk_city", KeyProfile: "fps_wasd", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.14, 0.92, 0.51, 0.76}, BaseSats: [4]float64{0.98, 0.96, 0.95, 0.90}, BaseVals: [4]float64{1.00, 1.00, 1.00, 0.92},
		Turbulence: 0.84, SpeedScale: 1.14, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"grand theft auto", "gta ", "gtav", "gtaiv", "red dead"},
		Kind: "game", Category: "FPS & Action", Archetype: "Metropolis Sodium Drift & Siren Wake",
		RecEffect: "game_generative", KeyProfile: "racing_sim", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.09, 0.60, 0.98, 0.84}, BaseSats: [4]float64{0.92, 0.95, 0.96, 0.88}, BaseVals: [4]float64{0.98, 1.00, 1.00, 0.94},
		Turbulence: 0.76, SpeedScale: 1.08, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"beamng", "forza", "assetto", "iracing", "dirt rally", "f1 ", "euro truck", "american truck"},
		Kind: "game", Category: "Racing & Sim", Archetype: "Sim-Rig Aerodynamic Slipstream",
		RecEffect: "game_beamng_telemetry", KeyProfile: "racing_sim", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.06, 0.52, 0.13, 0.38}, BaseSats: [4]float64{0.96, 0.92, 0.94, 0.90}, BaseVals: [4]float64{1.00, 0.98, 0.98, 0.94},
		Turbulence: 0.82, SpeedScale: 1.18, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"rocket league"},
		Kind: "game", Category: "Racing & Sim", Archetype: "Supersonic Octane Boost & Stadium Glow",
		RecEffect: "game_generative", KeyProfile: "racing_sim", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.06, 0.58, 0.12, 0.52}, BaseSats: [4]float64{0.98, 0.96, 0.95, 0.94}, BaseVals: [4]float64{1.00, 1.00, 0.98, 0.96},
		Turbulence: 0.92, SpeedScale: 1.28, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"zomboid"},
		Kind: "game", Category: "Survival & Horror", Archetype: "Knox Event Forest & Panic Heartbeat",
		RecEffect: "game_zomboid_survival", KeyProfile: "fps_wasd", MotionHint: "ember_hearth",
		BaseHues: [4]float64{0.36, 0.98, 0.10, 0.48}, BaseSats: [4]float64{0.85, 0.94, 0.92, 0.80}, BaseVals: [4]float64{0.90, 0.98, 0.96, 0.90},
		Turbulence: 0.58, SpeedScale: 0.88, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"zomboid", "scum ", "(scum)", "scum.exe", "dayz", "rust", "7 days to die", "green hell", "sons of the forest", "subnautica"},
		Kind: "game", Category: "Survival & Horror", Archetype: "Chernarus Flare & Survival Sonar",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.39, 0.03, 0.50, 0.11}, BaseSats: [4]float64{0.84, 0.94, 0.88, 0.88}, BaseVals: [4]float64{0.90, 0.98, 0.94, 0.92},
		Turbulence: 0.64, SpeedScale: 0.92, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"dark souls", "elden ring", "sekiro", "bloodborne", "lies of p"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Bonfire Cinder & Grace Resonance",
		RecEffect: "elden_erdtree", KeyProfile: "rpg_spellbar", MotionHint: "ember_hearth",
		BaseHues: [4]float64{0.10, 0.58, 0.03, 0.74}, BaseSats: [4]float64{0.92, 0.88, 0.95, 0.86}, BaseVals: [4]float64{1.00, 0.94, 0.96, 0.90},
		Turbulence: 0.68, SpeedScale: 0.90, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"oblivion", "skyrim", "morrowind", "elder scrolls"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Ayleid Welkynd & Daedric Sigil",
		RecEffect: "skyrim_dragonborn", KeyProfile: "rpg_spellbar", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.52, 0.05, 0.12, 0.66}, BaseSats: [4]float64{0.90, 0.96, 0.88, 0.88}, BaseVals: [4]float64{0.98, 1.00, 0.96, 0.92},
		Turbulence: 0.65, SpeedScale: 0.94, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"witcher"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Kaer Morhen Signs & Silver Alchemy",
		RecEffect: "witcher_signs", KeyProfile: "rpg_spellbar", MotionHint: "ember_hearth",
		BaseHues: [4]float64{0.04, 0.54, 0.78, 0.34}, BaseSats: [4]float64{0.94, 0.90, 0.88, 0.90}, BaseVals: [4]float64{1.00, 0.96, 0.92, 0.94},
		Turbulence: 0.74, SpeedScale: 1.00, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"fallout"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Pip-Boy CRT Phosphor & Nuka Quantum",
		RecEffect: "meltdown_reactor", KeyProfile: "rpg_spellbar", MotionHint: "phosphor_rain",
		BaseHues: [4]float64{0.35, 0.14, 0.51, 0.08}, BaseSats: [4]float64{0.94, 0.95, 0.92, 0.94}, BaseVals: [4]float64{1.00, 0.98, 1.00, 0.95},
		Turbulence: 0.72, SpeedScale: 1.00, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"ship of harkinian", "zelda", "hyrule", "ocarina"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Hyrule Kokiri Emerald & Triforce Gold",
		RecEffect: "zelda_triforce", KeyProfile: "arcade_pad", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.37, 0.13, 0.53, 0.78}, BaseSats: [4]float64{0.92, 0.96, 0.92, 0.86}, BaseVals: [4]float64{0.96, 1.00, 0.98, 0.90},
		Turbulence: 0.62, SpeedScale: 0.96, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"red alert", "command & conquer", "command and conquer", "cnc4", "tiberian", "starcraft", "warcraft", "age of empires", "civilization", "factorio", "satisfactory", "stellaris", "total war"},
		Kind: "game", Category: "Strategy & Builder", Archetype: "Tactical Prism Command & Radar Sweep",
		RecEffect: "game_generative", KeyProfile: "rts_grid", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.98, 0.52, 0.13, 0.36}, BaseSats: [4]float64{0.96, 0.92, 0.94, 0.90}, BaseVals: [4]float64{1.00, 0.98, 0.98, 0.94},
		Turbulence: 0.74, SpeedScale: 1.06, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"godzilla"},
		Kind: "game", Category: "FPS & Action", Archetype: "Kaiju Atomic Breath & Seismic Tsunami",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.53, 0.78, 0.05, 0.38}, BaseSats: [4]float64{0.98, 0.94, 0.96, 0.88}, BaseVals: [4]float64{1.00, 0.98, 1.00, 0.92},
		Turbulence: 0.96, SpeedScale: 1.15, PrimaryMorph: WaveMorphTidalBore,
	},
	{
		Tokens: []string{"rollercoaster", "cities: skylines", "cities skylines", "townscaper", "tiny glade", "openttd", "openrct2"},
		Kind: "game", Category: "Strategy & Builder", Archetype: "Architectural Tide & Midway Carousel",
		RecEffect: "game_generative", KeyProfile: "rts_grid", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.50, 0.12, 0.95, 0.37}, BaseSats: [4]float64{0.84, 0.90, 0.82, 0.84}, BaseVals: [4]float64{0.96, 0.98, 0.95, 0.92},
		Turbulence: 0.48, SpeedScale: 0.86, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"rocksmith", "projectm", "clone hero", "osu!", "beat saber", "geometry dash", "miku"},
		Kind: "game", Category: "Music & Rhythm", Archetype: "Harmonic Fretboard & Laser Note Highway",
		RecEffect: "game_generative", KeyProfile: "media_music", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.82, 0.52, 0.13, 0.02}, BaseSats: [4]float64{0.95, 0.95, 0.95, 0.95}, BaseVals: [4]float64{1.00, 1.00, 1.00, 1.00},
		Turbulence: 0.85, SpeedScale: 1.15, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"prominence poker", "poker", "balatro", "slay the spire"},
		Kind: "game", Category: "Strategy & Builder", Archetype: "Velvet Felt Casino & Neon Chip Stack",
		RecEffect: "game_generative", KeyProfile: "rts_grid", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.39, 0.12, 0.97, 0.77}, BaseSats: [4]float64{0.88, 0.92, 0.90, 0.84}, BaseVals: [4]float64{0.92, 1.00, 0.96, 0.90},
		Turbulence: 0.52, SpeedScale: 0.90, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"mycelarium"},
		Kind: "game", Category: "Survival & Horror", Archetype: "Bioluminescent Spore & Fungal Bloom",
		RecEffect: "game_generative", KeyProfile: "rpg_spellbar", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.48, 0.82, 0.34, 0.68}, BaseSats: [4]float64{0.90, 0.88, 0.85, 0.86}, BaseVals: [4]float64{0.96, 0.94, 0.92, 0.90},
		Turbulence: 0.64, SpeedScale: 0.92, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"node: protocol", "node protocol", "hacknet", "shenzhen", "tis-100"},
		Kind: "game", Category: "Strategy & Builder", Archetype: "Cybergrid Packet Trace & Breach Vector",
		RecEffect: "game_generative", KeyProfile: "terminal_shell", MotionHint: "phosphor_rain",
		BaseHues: [4]float64{0.50, 0.37, 0.99, 0.13}, BaseSats: [4]float64{0.95, 0.92, 0.96, 0.90}, BaseVals: [4]float64{1.00, 0.96, 0.98, 0.94},
		Turbulence: 0.80, SpeedScale: 1.12, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"i am bread"},
		Kind: "game", Category: "Indie & Sandbox", Archetype: "Golden Toast Crust & Kitchen Butter",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "ember_hearth",
		BaseHues: [4]float64{0.10, 0.14, 0.97, 0.54}, BaseSats: [4]float64{0.85, 0.90, 0.88, 0.72}, BaseVals: [4]float64{0.98, 1.00, 0.94, 0.92},
		Turbulence: 0.66, SpeedScale: 1.00, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"one more lawn", "powerwash", "lawn mowing"},
		Kind: "game", Category: "Indie & Sandbox", Archetype: "Fresh Clover Meadow & Sprinkler Mist",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.34, 0.48, 0.14, 0.25}, BaseSats: [4]float64{0.88, 0.85, 0.90, 0.84}, BaseVals: [4]float64{0.96, 0.95, 0.98, 0.92},
		Turbulence: 0.52, SpeedScale: 0.95, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"underworld idle", "cookie clicker", "melvor"},
		Kind: "game", Category: "Indie & Sandbox", Archetype: "Abyssal Torch & Dungeon Loot Gold",
		RecEffect: "game_generative", KeyProfile: "rts_grid", MotionHint: "ember_hearth",
		BaseHues: [4]float64{0.06, 0.76, 0.13, 0.52}, BaseSats: [4]float64{0.92, 0.90, 0.94, 0.85}, BaseVals: [4]float64{0.98, 0.94, 1.00, 0.90},
		Turbulence: 0.58, SpeedScale: 0.90, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"geoguessr"},
		Kind: "game", Category: "Indie & Sandbox", Archetype: "Global Cartography Pin & Horizon Compass",
		RecEffect: "game_generative", KeyProfile: "browser_nav", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.98, 0.39, 0.54, 0.13}, BaseSats: [4]float64{0.94, 0.88, 0.88, 0.92}, BaseVals: [4]float64{1.00, 0.94, 0.98, 0.98},
		Turbulence: 0.56, SpeedScale: 0.94, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"minecraft", "terraria", "stardew valley", "valheim", "palworld"},
		Kind: "game", Category: "Indie & Sandbox", Archetype: "Biome Daylight & Redstone Torch",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.34, 0.53, 0.99, 0.11}, BaseSats: [4]float64{0.88, 0.88, 0.94, 0.90}, BaseVals: [4]float64{0.95, 0.98, 0.96, 0.96},
		Turbulence: 0.55, SpeedScale: 0.92, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"league of legends", "dota", "world of warcraft", "final fantasy", "diablo", "path of exile"},
		Kind: "game", Category: "RPG & Fantasy", Archetype: "Runeterra Arcane Rift & Mythic Mana",
		RecEffect: "game_rpg_adventure", KeyProfile: "rpg_spellbar", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.54, 0.12, 0.76, 0.01}, BaseSats: [4]float64{0.92, 0.94, 0.90, 0.95}, BaseVals: [4]float64{0.98, 1.00, 0.95, 0.96},
		Turbulence: 0.76, SpeedScale: 1.08, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"fortnite", "apex legends", "overwatch", "halo", "helldivers", "deep rock"},
		Kind: "game", Category: "FPS & Action", Archetype: "Drop-Pod Orbital Telemetry & Shield Pulse",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.13, 0.54, 0.81, 0.04}, BaseSats: [4]float64{0.96, 0.94, 0.92, 0.96}, BaseVals: [4]float64{1.00, 1.00, 0.98, 0.98},
		Turbulence: 0.88, SpeedScale: 1.20, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"wallpaper engine", "wallpaper32", "wallpaper64"},
		Kind: "app", Category: "Creative & Media", Archetype: "Live Canvas Prism & Shader Flow",
		RecEffect: "game_generative", KeyProfile: "productivity", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.55, 0.78, 0.88, 0.42}, BaseSats: [4]float64{0.90, 0.88, 0.90, 0.86}, BaseVals: [4]float64{0.98, 0.96, 0.98, 0.94},
		Turbulence: 0.52, SpeedScale: 0.88, PrimaryMorph: WaveMorphSpiral,
	},

	// =========================================================================
	// 2. Iconic Retro Console Franchises (ES-DE / RetroArch / ROM Libraries)
	// =========================================================================
	{
		Tokens: []string{"mario", "luigi", "peach", "yoshi", "toad", "wario"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Mushroom Kingdom Fire Red & Starman Gold",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.99, 0.36, 0.14, 0.58}, BaseSats: [4]float64{0.96, 0.94, 0.96, 0.92}, BaseVals: [4]float64{1.00, 0.96, 1.00, 0.98},
		Turbulence: 0.68, SpeedScale: 1.04, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"pokemon", "pikachu", "charizard", "lugia", "emerald", "firered", "leafgreen", "heartgold", "soulsilver", "platinum"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Kanto Pokeball Crimson & Electric Aura",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.99, 0.14, 0.54, 0.37}, BaseSats: [4]float64{0.96, 0.96, 0.92, 0.90}, BaseVals: [4]float64{1.00, 1.00, 0.98, 0.96},
		Turbulence: 0.60, SpeedScale: 0.98, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"sonic", "shadow the hedgehog", "knuckles", "tails"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Green Hill Sapphire & Super Chaos Gold",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.61, 0.13, 0.38, 0.99}, BaseSats: [4]float64{0.98, 0.96, 0.92, 0.94}, BaseVals: [4]float64{1.00, 1.00, 0.96, 0.98},
		Turbulence: 0.85, SpeedScale: 1.24, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"star wars", "rogue squadron", "jedi", "kotor", "battlefront"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Hyperspace Rebel Amber & Saber Cyan",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.52, 0.99, 0.35, 0.08}, BaseSats: [4]float64{0.96, 0.96, 0.92, 0.94}, BaseVals: [4]float64{1.00, 1.00, 0.96, 0.98},
		Turbulence: 0.82, SpeedScale: 1.15, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"chrono", "final fantasy", "persona", "shin megami", "earthbound", "mother 2", "mother 3", "fire emblem", "xenoblade", "golden sun", "tales of", "breath of fire"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Velvet Time-Gate Indigo & Esper Cyan",
		RecEffect: "game_generative", KeyProfile: "rpg_spellbar", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.63, 0.49, 0.13, 0.86}, BaseSats: [4]float64{0.92, 0.90, 0.94, 0.88}, BaseVals: [4]float64{0.98, 0.98, 1.00, 0.94},
		Turbulence: 0.56, SpeedScale: 0.92, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"resident evil", "silent hill", "castlevania", "metroid", "fatal frame", "dino crisis"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Raccoon Mist Crimson & Moonlight Fog",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "ember_hearth",
		BaseHues: [4]float64{0.98, 0.07, 0.52, 0.72}, BaseSats: [4]float64{0.95, 0.90, 0.85, 0.82}, BaseVals: [4]float64{0.98, 0.92, 0.94, 0.88},
		Turbulence: 0.66, SpeedScale: 0.90, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"gran turismo", "burnout", "f-zero", "need for speed", "wipeout", "mario kart", "midnight club", "ridge racer", "daytona", "outrun"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Arcade Turbo Apex Orange & Neon Checkered",
		RecEffect: "game_generative", KeyProfile: "racing_sim", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.07, 0.54, 0.92, 0.13}, BaseSats: [4]float64{0.96, 0.96, 0.94, 0.96}, BaseVals: [4]float64{1.00, 1.00, 0.98, 1.00},
		Turbulence: 0.88, SpeedScale: 1.24, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"metal gear", "splinter cell", "syphon filter", "goldeneye", "perfect dark", "007", "ace combat"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Soliton Radar Emerald & Stealth Ops Cyan",
		RecEffect: "game_generative", KeyProfile: "fps_wasd", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.40, 0.52, 0.99, 0.12}, BaseSats: [4]float64{0.92, 0.90, 0.94, 0.88}, BaseVals: [4]float64{0.96, 0.96, 0.98, 0.94},
		Turbulence: 0.74, SpeedScale: 1.06, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"street fighter", "mortal kombat", "tekken", "king of fighters", "fatal fury", "garou", "marvel vs", "soulcalibur", "samurai shodown", "guilty gear"},
		Kind: "game", Category: "Retro & Emulation", Archetype: "Arcade Versus Hadouken Blue & KO Crimson",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.55, 0.99, 0.12, 0.78}, BaseSats: [4]float64{0.96, 0.96, 0.96, 0.92}, BaseVals: [4]float64{1.00, 1.00, 1.00, 0.96},
		Turbulence: 0.92, SpeedScale: 1.22, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"es-de", "emulationstation"},
		Kind: "emulator", Category: "Retro & Emulation", Archetype: "ES-DE Museum Front-End Neon Indigo & Gold",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.54, 0.75, 0.13, 0.92}, BaseSats: [4]float64{0.90, 0.88, 0.92, 0.88}, BaseVals: [4]float64{0.98, 0.96, 0.98, 0.94},
		Turbulence: 0.54, SpeedScale: 0.92, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"dolphin", "primehack", "gamecube", "wii", "super smash", "pikmin", "luigi"},
		Kind: "emulator", Category: "Retro & Emulation", Archetype: "GameCube Indigo & Wii Aero Wave",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.71, 0.53, 0.13, 0.96}, BaseSats: [4]float64{0.90, 0.92, 0.90, 0.88}, BaseVals: [4]float64{0.98, 1.00, 0.96, 0.95},
		Turbulence: 0.64, SpeedScale: 1.00, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"cemu", "ryujinx", "yuzu", "eden", "azahar", "citra", "melonds", "mgba", "nintendo switch", "snes", "famicom", "nintendo entertainment", "nes"},
		Kind: "emulator", Category: "Retro & Emulation", Archetype: "Nintendo Joy-Con Neon & Cartridge Flow",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.98, 0.52, 0.76, 0.14}, BaseSats: [4]float64{0.96, 0.96, 0.88, 0.94}, BaseVals: [4]float64{1.00, 1.00, 0.96, 0.98},
		Turbulence: 0.68, SpeedScale: 1.04, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"pcsx2", "rpcs3", "duckstation", "ppsspp", "vita3k", "shadps4", "ps1", "ps2", "ps3", "psx"},
		Kind: "emulator", Category: "Retro & Emulation", Archetype: "PlayStation DualShock Cobalt & XMB Silk",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.62, 0.96, 0.39, 0.80}, BaseSats: [4]float64{0.95, 0.92, 0.90, 0.90}, BaseVals: [4]float64{1.00, 0.98, 0.94, 0.96},
		Turbulence: 0.60, SpeedScale: 0.96, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"xemu", "xenia", "xbox"},
		Kind: "emulator", Category: "Retro & Emulation", Archetype: "Xbox Xenon Pulse Emerald & Ring of Light",
		RecEffect: "game_generative", KeyProfile: "arcade_pad", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.34, 0.42, 0.15, 0.54}, BaseSats: [4]float64{0.96, 0.90, 0.88, 0.86}, BaseVals: [4]float64{1.00, 0.95, 0.96, 0.92},
		Turbulence: 0.66, SpeedScale: 1.02, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"retroarch", "emulationstation", "emudeck", "bigpemu", "supermodel", "mame", "dreamcast", "saturn", "neogeo", "megadrive"},
		Kind: "emulator", Category: "Retro & Emulation", Archetype: "Arcade Cabinet Marquee & Scanline Neon",
		RecEffect: "game_arcade_cabinet", KeyProfile: "arcade_pad", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.90, 0.51, 0.14, 0.76}, BaseSats: [4]float64{0.96, 0.96, 0.96, 0.92}, BaseVals: [4]float64{1.00, 1.00, 1.00, 0.96},
		Turbulence: 0.72, SpeedScale: 1.05, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"dosbox", "scummvm", "pcem", "86box", "monkey island", "keen"},
		Kind: "emulator", Category: "Retro & Emulation", Archetype: "IBM CRT P1 Phosphor & SoundBlaster Gold",
		RecEffect: "game_retro_dos", KeyProfile: "retro_dos", MotionHint: "phosphor_rain",
		BaseHues: [4]float64{0.33, 0.11, 0.48, 0.50}, BaseSats: [4]float64{0.95, 0.96, 0.92, 0.88}, BaseVals: [4]float64{1.00, 0.98, 0.95, 0.90},
		Turbulence: 0.54, SpeedScale: 0.86, PrimaryMorph: WaveMorphCrossBeam,
	},

	// =========================================================================
	// 3. Desktop Applications: AI, IDEs & Terminals
	// =========================================================================
	{
		Tokens: []string{"antigravity"},
		Kind: "app", Category: "AI & Coding", Archetype: "Antigravity Neon Emerald & Orchid Workspace",
		RecEffect: "game_generative", KeyProfile: "ide_code", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.44, 0.76, 0.54, 0.13}, BaseSats: [4]float64{0.92, 0.84, 0.94, 0.88}, BaseVals: [4]float64{0.98, 0.96, 1.00, 0.94},
		Turbulence: 0.46, SpeedScale: 0.90, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"visual studio code", "vscode", "code.exe", "cursor", "windsurf", "zed", "sublime", "notepad++", "pycharm", "goland", "intellij", "webstorm"},
		Kind: "app", Category: "AI & Coding", Archetype: "IntelliSense Syntax Cobalt & Bracket Gold",
		RecEffect: "game_generative", KeyProfile: "ide_code", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.57, 0.13, 0.48, 0.80}, BaseSats: [4]float64{0.94, 0.90, 0.88, 0.86}, BaseVals: [4]float64{1.00, 0.96, 0.96, 0.92},
		Turbulence: 0.42, SpeedScale: 0.88, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"deepseek", "gemini", "stalwart", "hione", "ollama", "claude", "chatgpt"},
		Kind: "app", Category: "AI & Coding", Archetype: "Neural Token Stream & Tally Amber",
		RecEffect: "game_generative", KeyProfile: "ide_code", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.55, 0.09, 0.74, 0.46}, BaseSats: [4]float64{0.90, 0.94, 0.88, 0.90}, BaseVals: [4]float64{1.00, 1.00, 0.96, 0.95},
		Turbulence: 0.50, SpeedScale: 0.94, PrimaryMorph: WaveMorphSpiral,
	},
	{
		Tokens: []string{"windows terminal", "windowsterminal", "powershell", "command prompt", "cmd.exe", "git bash", "wezterm", "alacritty", "kitty", "wsl", "debian", "ubuntu"},
		Kind: "app", Category: "AI & Coding", Archetype: "Shell Matrix Phosphor & Pipeline Cyan",
		RecEffect: "game_generative", KeyProfile: "terminal_shell", MotionHint: "phosphor_rain",
		BaseHues: [4]float64{0.37, 0.50, 0.12, 0.75}, BaseSats: [4]float64{0.95, 0.92, 0.88, 0.84}, BaseVals: [4]float64{1.00, 0.98, 0.94, 0.88},
		Turbulence: 0.54, SpeedScale: 0.96, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"git gui", "github", "gitkraken", "vortex", "python", "idle"},
		Kind: "app", Category: "AI & Coding", Archetype: "Branch Commit Ember & Merge Emerald",
		RecEffect: "game_generative", KeyProfile: "ide_code", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.05, 0.42, 0.72, 0.54}, BaseSats: [4]float64{0.92, 0.88, 0.85, 0.88}, BaseVals: [4]float64{0.98, 0.96, 0.92, 0.94},
		Turbulence: 0.48, SpeedScale: 0.92, PrimaryMorph: WaveMorphBowWake,
	},

	// =========================================================================
	// 4. Browsers & Web Suites
	// =========================================================================
	{
		Tokens: []string{"brave"},
		Kind: "app", Category: "Browser & Web", Archetype: "Brave Lion Shield Flame & Privacy Purple",
		RecEffect: "game_generative", KeyProfile: "browser_nav", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.06, 0.84, 0.53, 0.11}, BaseSats: [4]float64{0.96, 0.88, 0.84, 0.92}, BaseVals: [4]float64{1.00, 0.95, 0.92, 0.98},
		Turbulence: 0.45, SpeedScale: 0.90, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"google chrome", "chrome"},
		Kind: "app", Category: "Browser & Web", Archetype: "Chromium Spectrum Quad & Tab Surf",
		RecEffect: "game_generative", KeyProfile: "browser_nav", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.58, 0.38, 0.13, 0.99}, BaseSats: [4]float64{0.92, 0.90, 0.95, 0.92}, BaseVals: [4]float64{1.00, 0.96, 0.98, 0.96},
		Turbulence: 0.44, SpeedScale: 0.90, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"microsoft edge", "msedge"},
		Kind: "app", Category: "Browser & Web", Archetype: "Fluent Edge Ocean Crest & Mint Breeze",
		RecEffect: "game_generative", KeyProfile: "browser_nav", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.52, 0.44, 0.60, 0.48}, BaseSats: [4]float64{0.92, 0.88, 0.90, 0.85}, BaseVals: [4]float64{0.98, 0.96, 0.95, 0.94},
		Turbulence: 0.40, SpeedScale: 0.86, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"firefox", "zen browser", "waterfox", "opera", "vivaldi"},
		Kind: "app", Category: "Browser & Web", Archetype: "Quantum Fox Ember & Cosmic Nebula",
		RecEffect: "game_generative", KeyProfile: "browser_nav", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.07, 0.76, 0.93, 0.55}, BaseSats: [4]float64{0.95, 0.90, 0.92, 0.88}, BaseVals: [4]float64{1.00, 0.96, 0.98, 0.94},
		Turbulence: 0.48, SpeedScale: 0.92, PrimaryMorph: WaveMorphSpiral,
	},

	// =========================================================================
	// 5. CAD, GIS & 3D Printing
	// =========================================================================
	{
		Tokens: []string{"orcaslicer", "creality print", "crealityprint", "prusaslicer", "bambu studio", "cura"},
		Kind: "app", Category: "CAD, GIS & 3D Print", Archetype: "Hotend Nozzle Thermal & PLA Layer Wave",
		RecEffect: "game_generative", KeyProfile: "cad_3d_gis", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.05, 0.45, 0.13, 0.54}, BaseSats: [4]float64{0.96, 0.90, 0.94, 0.88}, BaseVals: [4]float64{1.00, 0.96, 0.98, 0.94},
		Turbulence: 0.52, SpeedScale: 0.92, PrimaryMorph: WaveMorphBowWake,
	},
	{
		Tokens: []string{"qgis", "grass gis", "saga gis", "arcgis", "google earth"},
		Kind: "app", Category: "CAD, GIS & 3D Print", Archetype: "Topographic Contour & Hydrological Cyan",
		RecEffect: "game_generative", KeyProfile: "cad_3d_gis", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.34, 0.52, 0.12, 0.75}, BaseSats: [4]float64{0.90, 0.88, 0.90, 0.82}, BaseVals: [4]float64{0.96, 0.96, 0.98, 0.90},
		Turbulence: 0.44, SpeedScale: 0.86, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"librecad", "cadcraft", "vectorcraft", "designcraft", "blender", "autocad", "freecad", "fusion", "figma"},
		Kind: "app", Category: "CAD, GIS & 3D Print", Archetype: "XYZ Axis Precision & Bezier Grid",
		RecEffect: "game_generative", KeyProfile: "cad_3d_gis", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.54, 0.06, 0.36, 0.83}, BaseSats: [4]float64{0.90, 0.94, 0.88, 0.88}, BaseVals: [4]float64{0.98, 1.00, 0.94, 0.94},
		Turbulence: 0.45, SpeedScale: 0.88, PrimaryMorph: WaveMorphCrossBeam,
	},

	// =========================================================================
	// 6. Creative, Photo, Audio & Media
	// =========================================================================
	{
		Tokens: []string{"spotify", "tidal", "apple music", "foobar", "musicbee"},
		Kind: "app", Category: "Creative & Media", Archetype: "Spotify Emerald Soundstage & Vinyl Glow",
		RecEffect: "game_generative", KeyProfile: "media_music", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.39, 0.49, 0.82, 0.12}, BaseSats: [4]float64{0.94, 0.90, 0.88, 0.85}, BaseVals: [4]float64{0.98, 0.96, 0.92, 0.94},
		Turbulence: 0.60, SpeedScale: 1.02, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"gimp", "photocraft", "photoshop", "lightcraft", "paint", "krita", "premiere", "davinci", "obs studio", "audacity", "fl studio", "ableton", "vlc", "media player"},
		Kind: "app", Category: "Creative & Media", Archetype: "Studio Color-Grade & Waveform Magenta",
		RecEffect: "game_generative", KeyProfile: "creative_studio", MotionHint: "aurora_curtain",
		BaseHues: [4]float64{0.84, 0.53, 0.10, 0.65}, BaseSats: [4]float64{0.90, 0.92, 0.94, 0.86}, BaseVals: [4]float64{0.98, 1.00, 0.98, 0.92},
		Turbulence: 0.54, SpeedScale: 0.94, PrimaryMorph: WaveMorphSpiral,
	},

	// =========================================================================
	// 7. Comms, Social & Messaging
	// =========================================================================
	{
		Tokens: []string{"discord"},
		Kind: "app", Category: "Comms & Social", Archetype: "Discord Blurple Voice & Online Emerald",
		RecEffect: "game_generative", KeyProfile: "comms_chat", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.65, 0.41, 0.88, 0.53}, BaseSats: [4]float64{0.88, 0.90, 0.86, 0.85}, BaseVals: [4]float64{0.98, 0.96, 0.96, 0.94},
		Turbulence: 0.48, SpeedScale: 0.94, PrimaryMorph: WaveMorphRadialRing,
	},
	{
		Tokens: []string{"microsoft teams", "msteams", "slack", "outlook", "messages", "google photos", "signal", "telegram", "whatsapp", "zoom"},
		Kind: "app", Category: "Comms & Social", Archetype: "Inbox Violet & Signal Azure Beacon",
		RecEffect: "game_generative", KeyProfile: "comms_chat", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.58, 0.74, 0.48, 0.94}, BaseSats: [4]float64{0.88, 0.84, 0.86, 0.86}, BaseVals: [4]float64{0.98, 0.95, 0.96, 0.94},
		Turbulence: 0.40, SpeedScale: 0.88, PrimaryMorph: WaveMorphRadialRing,
	},

	// =========================================================================
	// 8. System, Hardware Telemetry & Security Utilities
	// =========================================================================
	{
		Tokens: []string{"cpu-z", "gpu-z", "speccy", "performancetest", "task manager", "resource monitor", "performance monitor", "hwinfo", "windirstat"},
		Kind: "app", Category: "System & Hardware", Archetype: "Hardware Oscilloscope & Thermal Die Map",
		RecEffect: "game_generative", KeyProfile: "system_ops", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.48, 0.33, 0.11, 0.01}, BaseSats: [4]float64{0.92, 0.92, 0.94, 0.96}, BaseVals: [4]float64{0.98, 0.96, 0.98, 0.98},
		Turbulence: 0.58, SpeedScale: 1.00, PrimaryMorph: WaveMorphCrossBeam,
	},
	{
		Tokens: []string{"nvidia app", "nvidia control", "intel graphics", "intel(r)", "killer", "armoury crate", "realtek", "logi"},
		Kind: "app", Category: "System & Hardware", Archetype: "Silicon Driver Matrix & RTX Emerald",
		RecEffect: "game_generative", KeyProfile: "system_ops", MotionHint: "neon_stream",
		BaseHues: [4]float64{0.31, 0.54, 0.62, 0.14}, BaseSats: [4]float64{0.94, 0.90, 0.88, 0.85}, BaseVals: [4]float64{0.98, 0.98, 0.94, 0.92},
		Turbulence: 0.50, SpeedScale: 0.96, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"wifiman", "wireguard", "rustdesk", "teamviewer", "hwinfo", "sysinternals"},
		Kind: "app", Category: "System & Hardware", Archetype: "NOC Mesh Cipher & Encrypted Tunnel",
		RecEffect: "game_generative", KeyProfile: "system_ops", MotionHint: "tactical_scan",
		BaseHues: [4]float64{0.53, 0.42, 0.08, 0.68}, BaseSats: [4]float64{0.94, 0.88, 0.92, 0.88}, BaseVals: [4]float64{1.00, 0.96, 0.96, 0.92},
		Turbulence: 0.46, SpeedScale: 0.95, PrimaryMorph: WaveMorphDiamond,
	},
	{
		Tokens: []string{"file explorer", "pdfcraft", "craft anything", "artcraft", "notepad", "obsidian", "notion", "word", "excel", "powerpoint", "onenote", "calculator", "ea app", "rockstar", "steam"},
		Kind: "app", Category: "Office & Productivity", Archetype: "Focused Studio Slate & Accent Ripple",
		RecEffect: "game_generative", KeyProfile: "productivity", MotionHint: "ocean_swell",
		BaseHues: [4]float64{0.58, 0.48, 0.12, 0.72}, BaseSats: [4]float64{0.78, 0.82, 0.84, 0.76}, BaseVals: [4]float64{0.95, 0.96, 0.96, 0.90},
		Turbulence: 0.36, SpeedScale: 0.84, PrimaryMorph: WaveMorphRadialRing,
	},
}

func inferFallbackRule(lower, platform, kind, category string, seed uint64) gameHeuristicRule {
	// Secondary semantic token cues so even completely unseen titles feel intentional
	h0 := seedFloat01(seed, "base_hue")
	morphs := []EventWaveMorphology{WaveMorphRadialRing, WaveMorphSpiral, WaveMorphDiamond, WaveMorphCrossBeam, WaveMorphBowWake}
	mIdx := int(splitMix64(seed^0xA5A5A5A5) % uint64(len(morphs)))

	recKind := kind
	if recKind == "" {
		recKind = "game"
		if platform == "app" || platform == "uwp" || platform == "start_menu" || platform == "registry" || platform == "pwa" {
			recKind = "app"
		} else if platform == "emulator" || platform == "retroarch" || platform == "dosbox" || platform == "scummvm" {
			recKind = "emulator"
		}
	}

	recCat := category
	keyProf := "fps_wasd"
	motion := "ocean_swell"
	arch := "Bespoke Kinetic Wave"
	turb := 0.55 + seedFloat01(seed, "turb")*0.32
	spd := 0.88 + seedFloat01(seed, "spd")*0.28

	switch {
	case containsWordToken(lower, "slicer") || containsWordToken(lower, "cad") || containsWordToken(lower, "3d") || containsWordToken(lower, "gis"):
		recKind = "app"
		if recCat == "" {
			recCat = "CAD, GIS & 3D Print"
		}
		keyProf = "cad_3d_gis"
		motion = "tactical_scan"
		arch = "Precision Spatial Wireframe"
	case containsWordToken(lower, "code") || containsWordToken(lower, "studio") || containsWordToken(lower, "dev") || containsWordToken(lower, "git") || containsWordToken(lower, "shell") || containsWordToken(lower, "term"):
		recKind = "app"
		if recCat == "" {
			recCat = "AI & Coding"
		}
		keyProf = "ide_code"
		motion = "phosphor_rain"
		arch = "Developer Syntax Flux"
	case strings.Contains(lower, "browser") || strings.Contains(lower, "web"):
		recKind = "app"
		if recCat == "" {
			recCat = "Browser & Web"
		}
		keyProf = "browser_nav"
		arch = "Web Viewport Current"
	case strings.Contains(lower, "music") || strings.Contains(lower, "audio") || strings.Contains(lower, "synth") || strings.Contains(lower, "video") || strings.Contains(lower, "photo"):
		recKind = "app"
		if recCat == "" {
			recCat = "Creative & Media"
		}
		keyProf = "creative_studio"
		motion = "aurora_curtain"
		arch = "Studio Spectral Harmonic"
	case strings.Contains(lower, "sim") || strings.Contains(lower, "racing") || strings.Contains(lower, "rally") || strings.Contains(lower, "drift") || strings.Contains(lower, "flight"):
		if recCat == "" {
			recCat = "Racing & Sim"
		}
		keyProf = "racing_sim"
		motion = "neon_stream"
		arch = "Aerodynamic Velocity Wake"
	case strings.Contains(lower, "rpg") || strings.Contains(lower, "quest") || strings.Contains(lower, "Chronicle") || strings.Contains(lower, "fantasy") || strings.Contains(lower, "magic") || strings.Contains(lower, "dragon"):
		if recCat == "" {
			recCat = "RPG & Fantasy"
		}
		keyProf = "rpg_spellbar"
		motion = "aurora_curtain"
		arch = "Arcane Sigil Resonance"
	case strings.Contains(lower, "tycoon") || strings.Contains(lower, "strategy") || strings.Contains(lower, "tactics") || strings.Contains(lower, "commander") || strings.Contains(lower, "empire") || strings.Contains(lower, "idle"):
		if recCat == "" {
			recCat = "Strategy & Builder"
		}
		keyProf = "rts_grid"
		motion = "tactical_scan"
		arch = "Command Grid Telemetry"
	case recKind == "emulator":
		if recCat == "" {
			recCat = "Retro & Emulation"
		}
		keyProf = "arcade_pad"
		motion = "neon_stream"
		arch = "16-Bit Arcade Vector Wave"
	case recKind == "app":
		if recCat == "" {
			recCat = "Office & Productivity"
		}
		keyProf = "productivity"
		arch = "App Focus Harmonic Wave"
	default:
		if recCat == "" {
			recCat = "Indie & Sandbox"
		}
		arch = "Procedural Kinetic Wave"
	}

	// Golden-ratio conjugate harmony
	const phi = 0.61803398875
	h1 := math.Mod(h0+0.382+seedFloat01(seed, "h1_jitter")*0.08, 1.0)
	h2 := math.Mod(h0+phi+seedFloat01(seed, "h2_jitter")*0.08, 1.0)
	h3 := math.Mod(h0+0.25+seedFloat01(seed, "h3_jitter")*0.10, 1.0)

	return gameHeuristicRule{
		Kind:         recKind,
		Category:     recCat,
		Archetype:    arch,
		RecEffect:    "game_generative",
		KeyProfile:   keyProf,
		MotionHint:   motion,
		BaseHues:     [4]float64{h0, h1, h2, h3},
		BaseSats:     [4]float64{0.90, 0.88, 0.92, 0.86},
		BaseVals:     [4]float64{0.98, 0.95, 0.98, 0.92},
		Turbulence:   turb,
		SpeedScale:   spd,
		PrimaryMorph: morphs[mIdx],
	}
}

func containsWordToken(hay, tok string) bool {
	if tok == "" {
		return false
	}
	// Short alphanumeric tokens (<= 5 chars) must appear on word boundaries so "nes" doesn't match "darkness" or "harness".
	isShortAlpha := len(tok) <= 5
	if isShortAlpha {
		for _, r := range tok {
			if !((r >= 'a' && r <= 'z') || (r >= '0' && r <= '9')) {
				isShortAlpha = false
				break
			}
		}
	}
	if !isShortAlpha {
		return strings.Contains(hay, tok)
	}
	isAlnum := func(b byte) bool {
		return (b >= 'a' && b <= 'z') || (b >= '0' && b <= '9')
	}
	offset := 0
	for {
		idx := strings.Index(hay[offset:], tok)
		if idx < 0 {
			return false
		}
		abs := offset + idx
		leftOK := abs == 0 || !isAlnum(hay[abs-1])
		rightIdx := abs + len(tok)
		rightOK := rightIdx >= len(hay) || !isAlnum(hay[rightIdx])
		if leftOK && rightOK {
			return true
		}
		offset = abs + 1
	}
}

func matchGameHeuristic(lower, platform, kind, category string, seed uint64) gameHeuristicRule {
	for _, rule := range bespokeHeuristicTable {
		for _, tok := range rule.Tokens {
			if containsWordToken(lower, tok) {
				out := rule
				if kind != "" && (out.Kind == "" || out.Kind == "app") && kind == "emulator" {
					out.Kind = kind
				}
				if category != "" && out.Category == "" {
					out.Category = category
				}
				return out
			}
		}
	}
	return inferFallbackRule(lower, platform, kind, category, seed)
}

// SynthesizeGameTheme deterministically generates a bespoke lighting & wave theme for a game,
// preserving the signature expected by existing callers.
func SynthesizeGameTheme(gameID, gameName, platform string) GameGenerativeTheme {
	return SynthesizeContextTheme(gameID, gameName, platform, "", "")
}

// SynthesizeContextTheme deterministically generates a bespoke lighting & wave theme for ANY
// game, emulator/ROM, or desktop application, plus consistent per-event wave signatures.
func SynthesizeContextTheme(gameID, gameName, platform, kind, category string) GameGenerativeTheme {
	seed := fnvSeed64(gameID, gameName, platform)
	lower := strings.ToLower(gameID + " " + gameName + " " + platform)
	rule := matchGameHeuristic(lower, platform, kind, category, seed)

	var ambCol [4]openrgb.Color
	var ambHex [4]string
	var tunedHues [4]float64
	for i := 0; i < 4; i++ {
		jitter := (seedFloat01(seed, fmt.Sprintf("hue_tune_%d", i)) - 0.5) * 0.042
		if gameID == "default" {
			jitter = 0
		}
		h := math.Mod(rule.BaseHues[i]+jitter+1.0, 1.0)
		tunedHues[i] = h
		c := hsvToRGB(h, rule.BaseSats[i], rule.BaseVals[i])
		ambCol[i] = c
		ambHex[i] = colorToHexStr(c)
	}

	allEvents := []struct {
		Name         string
		AnchorIdx    int
		HueOffset    float64
		DefaultMorph EventWaveMorphology
		BaseSpeed    float64
		BaseWavelen  float64
	}{
		{"A", 0, 0.00, rule.PrimaryMorph, 20.5, 3.2},
		{"B", 1, 0.04, WaveMorphDiamond, 22.0, 2.9},
		{"X", 2, -0.04, WaveMorphSpiral, 21.0, 3.4},
		{"Y", 3, 0.07, WaveMorphCrossBeam, 23.0, 3.1},
		{"LB", 0, -0.08, WaveMorphBowWake, 24.0, 3.8},
		{"RB", 1, 0.08, WaveMorphBowWake, 24.0, 3.8},
		{"LT", 2, 0.05, WaveMorphTidalBore, 25.5, 4.3},
		{"RT", 3, -0.05, WaveMorphTidalBore, 25.5, 4.3},
		{"LStick", 0, 0.02, WaveMorphBowWake, 19.5, 3.6},
		{"RStick", 1, -0.02, WaveMorphBowWake, 19.5, 3.6},
		{"L3", 2, 0.11, WaveMorphSpiral, 22.5, 2.8},
		{"R3", 3, -0.11, WaveMorphSpiral, 22.5, 2.8},
		{"DPad-Up", 0, 0.06, WaveMorphBowWake, 21.5, 3.0},
		{"DPad-Down", 0, -0.06, WaveMorphBowWake, 21.5, 3.0},
		{"DPad-Left", 2, 0.06, WaveMorphBowWake, 21.5, 3.0},
		{"DPad-Right", 2, -0.06, WaveMorphBowWake, 21.5, 3.0},
		{"Start", 1, 0.14, WaveMorphRadialRing, 24.0, 3.6},
		{"Select", 3, -0.14, WaveMorphRadialRing, 24.0, 3.6},
		{"Home", 0, 0.20, WaveMorphCrossBeam, 26.0, 4.0},
	}

	evMap := make(map[string]GameEventSignature, len(allEvents))
	for _, ev := range allEvents {
		evSeed := fnvSeed64(gameID, gameName, ev.Name)
		evJitter := (seedFloat01(evSeed, "ev_hue") - 0.5) * 0.07
		crestHue := math.Mod(tunedHues[ev.AnchorIdx]+ev.HueOffset+evJitter+1.0, 1.0)
		wakeShift := 0.11 + seedFloat01(evSeed, "ev_wake")*0.14
		if (evSeed & 1) == 1 {
			wakeShift = -wakeShift
		}
		wakeHue := math.Mod(crestHue+wakeShift+1.0, 1.0)

		crestCol := hsvToRGB(crestHue, 0.92, 1.0)
		wakeCol := hsvToRGB(wakeHue, 0.90, 0.92)

		spd := (ev.BaseSpeed + (seedFloat01(evSeed, "ev_spd")-0.5)*3.5) * rule.SpeedScale
		wlen := ev.BaseWavelen + (seedFloat01(evSeed, "ev_wlen")-0.5)*0.8
		width := 2.0 + seedFloat01(evSeed, "ev_width")*0.9
		damp := 1.35 + seedFloat01(evSeed, "ev_damp")*0.40

		evMap[ev.Name] = GameEventSignature{
			EventName:  ev.Name,
			CrestColor: crestCol,
			CrestHex:   colorToHexStr(crestCol),
			WakeColor:  wakeCol,
			WakeHex:    colorToHexStr(wakeCol),
			Morphology: ev.DefaultMorph,
			Speed:      spd,
			Wavelength: wlen,
			Width:      width,
			Damping:    damp,
		}
	}

	recEff := rule.RecEffect
	if recEff == "" {
		recEff = "game_generative"
	}

	return GameGenerativeTheme{
		GameID:            gameID,
		GameName:          gameName,
		Platform:          platform,
		Kind:              rule.Kind,
		Category:          rule.Category,
		Seed:              seed,
		Archetype:         rule.Archetype,
		RecommendedEffect: recEff,
		KeyProfile:        rule.KeyProfile,
		MotionHint:        rule.MotionHint,
		AmbientPalette:    ambCol,
		AmbientHex:        ambHex,
		WaveTurbulence:    rule.Turbulence,
		WaveSpeedScale:    rule.SpeedScale,
		EventMap:          evMap,
	}
}
