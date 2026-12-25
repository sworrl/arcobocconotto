package effects

import (
	"context"
	"math"
	"time"

	"arcobocconotto/pkg/openrgb"
)

type MotionType string

const (
	MotionWave         MotionType = "wave"
	MotionChaser       MotionType = "chaser"
	MotionBreathing    MotionType = "breathing"
	MotionRain         MotionType = "rain"
	MotionComet        MotionType = "comet"
	MotionShimmer      MotionType = "shimmer"
	MotionStrobeGlitch MotionType = "strobe_glitch"
	MotionAurora       MotionType = "aurora"
	MotionEmber        MotionType = "ember"
	MotionPulse        MotionType = "pulse"
)

type ThemeDef struct {
	ID          string     `json:"id"`
	Name        string     `json:"name"`
	Category    string     `json:"category"`
	Description string     `json:"description"`
	PaletteHex  []string   `json:"palette_hex"`
	Motion      MotionType `json:"motion"`
	Speed       float64    `json:"speed"`
}

var AllThemes = []ThemeDef{
	{
		ID:          "cyberpunk_city",
		Name:        "Cyberpunk (Night City)",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "High-octane neon yellow, hot magenta, and electric cyan over dark navy",
		PaletteHex:  []string{"FFE600", "FF0055", "00F0FF", "0A001F"},
		Motion:      MotionChaser,
		Speed:       1.0,
	},
	{
		ID:          "matrix_rain",
		Name:        "Matrix (Digital Rain)",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Digital rain white phosphor drop heads with cascading code green phosphor tails",
		PaletteHex:  []string{"00FF41", "DCFFDC", "003B0F", "001A07"},
		Motion:      MotionRain,
		Speed:       1.0,
	},
	{
		ID:          "blade_runner",
		Name:        "Blade Runner 2049",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Tyrell pyramid amber, misty rain cyan, and hologram magenta noir",
		PaletteHex:  []string{"FF6B00", "0099FF", "D12E66", "111122"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "neo_tokyo",
		Name:        "Neo-Tokyo 1988",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Akira motorcycle laser red, speed blur violet, and exhaust amber",
		PaletteHex:  []string{"FF0022", "8000FF", "FFAA00", "1A0033"},
		Motion:      MotionComet,
		Speed:       1.2,
	},
	{
		ID:          "synthwave_sunset",
		Name:        "Synthwave (Outrun Sunset)",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Retrowave sunset pink, horizon deep purple, solar orange, and grid cyan",
		PaletteHex:  []string{"FF007F", "7A00FF", "FF8800", "00FFFF"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "vaporwave_aesthetic",
		Name:        "Vaporwave (Aesthetic 1995)",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Pastel flamingo pink, Arizona iced tea aqua, lilac, and soft marble white",
		PaletteHex:  []string{"FF71CE", "01CDFE", "05FFA1", "B967FF", "FFFb96"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "deus_ex",
		Name:        "Deus Ex (Augmented Gold)",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Human Revolution cybernetic gold, carbon fiber black, and neural amber",
		PaletteHex:  []string{"FFAA00", "1A1A1A", "FFD700", "332200"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "tron_grid",
		Name:        "Tron (Lightcycle Grid)",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Identity disk electric cyan, lightcycle cobalt, and core laser white",
		PaletteHex:  []string{"00F0FF", "0055FF", "FFFFFF", "001133"},
		Motion:      MotionChaser,
		Speed:       1.3,
	},
	{
		ID:          "ghost_in_shell",
		Name:        "Ghost in the Shell",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Cyborg optic green, neural connection blue, and deep ghost purple",
		PaletteHex:  []string{"00FF88", "0088FF", "7700FF", "001122"},
		Motion:      MotionRain,
		Speed:       0.9,
	},
	{
		ID:          "event_horizon",
		Name:        "Event Horizon (Singularity)",
		Category:    "Cyberpunk & Sci-Fi",
		Description: "Gravitational singularity violet, accretion disk plasma, and void black",
		PaletteHex:  []string{"6A0DAD", "FF4500", "FFAA00", "000000"},
		Motion:      MotionComet,
		Speed:       1.1,
	},
	{
		ID:          "miku_vocaloid_stage",
		Name:        "Hatsune Miku (Stage Diva)",
		Category:    "Anime & Vocaloid",
		Description: "Signature #39C5BB Crypton teal, hot magenta hair ribbon, and starlight white",
		PaletteHex:  []string{"00F0FF", "FF007F", "39C5BB", "FFFFFF"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "miku_magical_mirai",
		Name:        "Miku (Magical Mirai Live)",
		Category:    "Anime & Vocaloid",
		Description: "Official #39C5BB arena penlight sea, golden laser flares, and spotlight white",
		PaletteHex:  []string{"39C5BB", "FF1493", "FFD700", "002244", "FFFFFF"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "miku_senbonzakura",
		Name:        "Senbonzakura (千本桜)",
		Category:    "Anime & Vocaloid",
		Description: "KuroUsa-P Taisho sakura pink, cherry crimson, imperial brass gold, and jet black",
		PaletteHex:  []string{"FFB7C5", "E02257", "D4AF37", "111111", "39C5BB"},
		Motion:      MotionRain,
		Speed:       0.9,
	},
	{
		ID:          "miku_world_is_mine",
		Name:        "The World is Mine (王女殿下)",
		Category:    "Anime & Vocaloid",
		Description: "ryo/supercell royal velvet rose, princess crown gold, and strawberry cream",
		PaletteHex:  []string{"C71585", "FFD700", "FFF0F5", "39C5BB", "4A0033"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "miku_disappearance",
		Name:        "Disappearance of Hatsune Miku",
		Category:    "Anime & Vocaloid",
		Description: "cosMo@Bousou-P 240BPM buffer overflow glitch: fading teal, memory error violet & alert red",
		PaletteHex:  []string{"39C5BB", "8A2BE2", "FF0033", "FFFFFF", "000000"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.4,
	},
	{
		ID:          "miku_sand_planet",
		Name:        "Sand Planet (砂の惑星)",
		Category:    "Anime & Vocaloid",
		Description: "Hachi/Kenshi Yonezu post-apocalyptic dune sand, weathered rust, and relic turquoise",
		PaletteHex:  []string{"C2B280", "B7410E", "39C5BB", "4A3C28", "E6C280"},
		Motion:      MotionWave,
		Speed:       0.7,
	},
	{
		ID:          "miku_melt",
		Name:        "Melt (メルト)",
		Category:    "Anime & Vocaloid",
		Description: "ryo/supercell romantic winter pastel sky blue, blushing cherry pink, and pure snow",
		PaletteHex:  []string{"87CEEB", "FFB6C1", "FFFFFF", "39C5BB", "E0FFFF"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "miku_rolling_girl",
		Name:        "Rolling Girl (ローリンガール)",
		Category:    "Anime & Vocaloid",
		Description: "wowaka chalkboard monochrome noir, bruised indigo, and resilient teal perseverance",
		PaletteHex:  []string{"1A1A1A", "39C5BB", "3F51B5", "E0E0E0", "000000"},
		Motion:      MotionChaser,
		Speed:       1.2,
	},
	{
		ID:          "miku_deep_sea_girl",
		Name:        "Deep Sea Girl (深海少女)",
		Category:    "Anime & Vocaloid",
		Description: "Yuuyu-P 1,000m abyssal midnight indigo, bioluminescent teal, and surface sunbeams",
		PaletteHex:  []string{"000033", "00CED1", "39C5BB", "4169E1", "E0FFFF"},
		Motion:      MotionWave,
		Speed:       0.6,
	},
	{
		ID:          "miku_vampire",
		Name:        "The Vampire (ヴァンパイア)",
		Category:    "Anime & Vocaloid",
		Description: "DECO*27 gothic cyber-pop blood cherry, seductive hot magenta, and phantom dark violet",
		PaletteHex:  []string{"8B0000", "FF1493", "4B0082", "FFFFFF", "39C5BB"},
		Motion:      MotionPulse,
		Speed:       1.0,
	},
	{
		ID:          "miku_god_ish",
		Name:        "God-ish (神っぽいな)",
		Category:    "Anime & Vocaloid",
		Description: "PinocchioP satirical golden halo, mocking acid cyan, and cynical plastic pink",
		PaletteHex:  []string{"FFD700", "00F0FF", "FF007F", "110022", "FFFFFF"},
		Motion:      MotionChaser,
		Speed:       1.3,
	},
	{
		ID:          "miku_ghost_rule",
		Name:        "Ghost Rule (ゴーストルール)",
		Category:    "Anime & Vocaloid",
		Description: "DECO*27 electric ghost blue, spirit turquoise echoes, and monochrome static",
		PaletteHex:  []string{"0055FF", "39C5BB", "E0E0E0", "111122", "FFFFFF"},
		Motion:      MotionPulse,
		Speed:       1.1,
	},
	{
		ID:          "vocaloid_crypton_six",
		Name:        "Crypton Virtual Singers (6-Stars)",
		Category:    "Anime & Vocaloid",
		Description: "Full Crypton chorus: Miku Teal, Rin Orange, Len Yellow, Luka Pink, MEIKO Red & KAITO Blue",
		PaletteHex:  []string{"39C5BB", "FFA500", "FFE600", "FFB6C1", "D80000", "0044FF"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "miku_diva_night",
		Name:        "Project DIVA (Fever Night)",
		Category:    "Anime & Vocaloid",
		Description: "Arcade rhythm game fever pink, note cyan, and perfect gold bursts",
		PaletteHex:  []string{"00FFFF", "FF1493", "FFE600", "8A2BE2"},
		Motion:      MotionChaser,
		Speed:       1.2,
	},
	{
		ID:          "miku_concert_glow",
		Name:        "Miku Expo (Glowstick Chorus)",
		Category:    "Anime & Vocaloid",
		Description: "Stadium glowstick synchronized sea of teal, chorus pink, and deep stage blue",
		PaletteHex:  []string{"39C5BB", "FF69B4", "00BFFF", "191970"},
		Motion:      MotionBreathing,
		Speed:       0.8,
	},
	{
		ID:          "popipo",
		Name:        "PoPiPo (Vegetable Juice)",
		Category:    "Anime & Vocaloid",
		Description: "Lamaze-P hypnotic hyper-energy: vegetable lime green, carrot orange, tomato crimson, and bubbly yellow",
		PaletteHex:  []string{"00FF00", "FF7700", "FF0033", "FFFF00", "39C5BB"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.5,
	},
	{
		ID:          "electric_angel",
		Name:        "Electric Angel (えれくとりっく・えんじぇぅ)",
		Category:    "Anime & Vocaloid",
		Description: "Yasuo-P transceiver stars: sparkling Crypton teal, cosmic transmission violet, and pure radio wave white",
		PaletteHex:  []string{"39C5BB", "9933FF", "FFFFFF", "00F0FF", "220044"},
		Motion:      MotionShimmer,
		Speed:       0.9,
	},
	{
		ID:          "meltdown_reactor",
		Name:        "Meltdown (炉心融解 - Nuclear Core)",
		Category:    "Anime & Vocaloid",
		Description: "iroha/Rin nuclear core meltdown: radioactive yellow, thermal core orange, warning crimson, and graphite black",
		PaletteHex:  []string{"FFE600", "FF4500", "FF0000", "1A1A1A", "FFFFFF"},
		Motion:      MotionWave,
		Speed:       1.1,
	},
	{
		ID:          "kokoro_energy",
		Name:        "Kokoro (ココロ - Miracle Heart)",
		Category:    "Anime & Vocaloid",
		Description: "Toraboruta-P robot awakening: steel zinc silver, warm golden emotion heart, and glowing soul amber",
		PaletteHex:  []string{"C0C0C0", "FFD700", "FFA500", "FFFFFF", "333333"},
		Motion:      MotionPulse,
		Speed:       0.8,
	},
	{
		ID:          "evangelion_01",
		Name:        "Evangelion Unit-01",
		Category:    "Anime & Vocaloid",
		Description: "Iconic EVA-01 deep armor purple, fluorescent lime green, and berserk orange",
		PaletteHex:  []string{"682860", "00FF00", "FF7700", "110022"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "evangelion_02",
		Name:        "Evangelion Unit-02",
		Category:    "Anime & Vocaloid",
		Description: "Asuka Langley flame crimson red, armor solar orange, and sync rate gold",
		PaletteHex:  []string{"E60000", "FFA500", "FFD700", "330000"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "sailor_moon",
		Name:        "Sailor Moon (Moonlight Prism)",
		Category:    "Anime & Vocaloid",
		Description: "Moonlight silver prism, rose pink, tiara gold, and magical starlight sparkles",
		PaletteHex:  []string{"FFB7C5", "FFE135", "E0B0FF", "FFFFFF"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "akira_drift",
		Name:        "Kaneda's Slide (Bike Flare)",
		Category:    "Anime & Vocaloid",
		Description: "High-octane motorcycle chassis red, decal white, and screeching sparks gold",
		PaletteHex:  []string{"FF0000", "FFFFFF", "FFD700", "1A0000"},
		Motion:      MotionComet,
		Speed:       1.3,
	},
	{
		ID:          "spirited_away",
		Name:        "Spirited Away (Bathhouse Lantern)",
		Category:    "Anime & Vocaloid",
		Description: "Spirited bathhouse paper lantern gold, Haku river dragon teal, and Chihiro pink",
		PaletteHex:  []string{"FF9900", "00CED1", "FF69B4", "2E0854"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "jojo_menacing",
		Name:        "JoJo's Menacing Aura",
		Category:    "Anime & Vocaloid",
		Description: "Gothic menacing purple, Stand aura radiant gold, and vibrant action pink",
		PaletteHex:  []string{"800080", "FFD700", "FF0055", "100010"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.1,
	},
	{
		ID:          "tokyo_ghoul",
		Name:        "Tokyo Ghoul (Kakugan)",
		Category:    "Anime & Vocaloid",
		Description: "Kakugan glowing crimson iris, Rize kagune tendril violet, and centipede black",
		PaletteHex:  []string{"CC0000", "4B0082", "FF0033", "0A0A0A"},
		Motion:      MotionPulse,
		Speed:       0.9,
	},
	{
		ID:          "aurora_borealis",
		Name:        "Aurora Borealis",
		Category:    "Nature & Atmosphere",
		Description: "Dancing celestial curtains of emerald green, glacial cyan, and solar violet",
		PaletteHex:  []string{"00FF7F", "00E5FF", "8A2BE2", "001A33"},
		Motion:      MotionAurora,
		Speed:       0.8,
	},
	{
		ID:          "deep_ocean",
		Name:        "Abyssal Deep Ocean",
		Category:    "Nature & Atmosphere",
		Description: "Midnight ocean trench, pelagic blue currents, and bioluminescent angler teal",
		PaletteHex:  []string{"000B29", "00558F", "00FFCC", "002244"},
		Motion:      MotionWave,
		Speed:       0.6,
	},
	{
		ID:          "bioluminescence",
		Name:        "Bioluminescent Lagoon",
		Category:    "Nature & Atmosphere",
		Description: "Glowing phytoplankton cyan, translucent jellyfish violet, and reef marine",
		PaletteHex:  []string{"00FFB3", "7B00FF", "0044AA", "00FF88"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "monsoon_storm",
		Name:        "Monsoon Lightning",
		Category:    "Nature & Atmosphere",
		Description: "Dark slate storm clouds, torrential rain blue, and blinding lightning strikes",
		PaletteHex:  []string{"2F4F4F", "FFFFFF", "00BFFF", "112233"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.2,
	},
	{
		ID:          "sakura_bloom",
		Name:        "Sakura Cherry Blossom",
		Category:    "Nature & Atmosphere",
		Description: "Drifting cherry blossom petals, fresh spring rose, and blossom dew white",
		PaletteHex:  []string{"FFB7C5", "FF69B4", "FFF0F5", "E6A8D7"},
		Motion:      MotionWave,
		Speed:       0.7,
	},
	{
		ID:          "autumn_canopy",
		Name:        "Autumn Canopy",
		Category:    "Nature & Atmosphere",
		Description: "Fallen maple leaf crimson, burnt pumpkin orange, harvest gold, and chestnut",
		PaletteHex:  []string{"C0392B", "E67E22", "F1C40F", "795548"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "frozen_tundra",
		Name:        "Frozen Tundra",
		Category:    "Nature & Atmosphere",
		Description: "Glacial ice frost, permafrost deep blue, and shimmering blizzard white",
		PaletteHex:  []string{"E0FFFF", "00BFFF", "F0FFFF", "87CEEB"},
		Motion:      MotionBreathing,
		Speed:       0.6,
	},
	{
		ID:          "volcanic_magma",
		Name:        "Volcanic Magma",
		Category:    "Nature & Atmosphere",
		Description: "Molten lava red, glowing fissure basalt orange, and hardened obsidian crust",
		PaletteHex:  []string{"FF2200", "FF7700", "220000", "FFAA00"},
		Motion:      MotionEmber,
		Speed:       0.9,
	},
	{
		ID:          "solar_flare",
		Name:        "Solar Flare (Prominence)",
		Category:    "Nature & Atmosphere",
		Description: "Coronal mass ejection core white, plasma gold, and solar prominence flare",
		PaletteHex:  []string{"FFFFFF", "FFD700", "FF4500", "FF8800"},
		Motion:      MotionPulse,
		Speed:       1.1,
	},
	{
		ID:          "bamboo_forest",
		Name:        "Kyoto Bamboo Grove",
		Category:    "Nature & Atmosphere",
		Description: "Soothing sea green bamboo stalks, fresh lime shoots, and morning mist",
		PaletteHex:  []string{"2E8B57", "98FB98", "F5FFFA", "3CB371"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "halflife_lambda",
		Name:        "Half-Life (HEV Hazard)",
		Category:    "Gaming Legends",
		Description: "HEV Mark V suit hazard orange, gravity gun electric blue, and Xen green",
		PaletteHex:  []string{"FF6600", "00E5FF", "39FF14", "1A1A1A"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "portal_aperture",
		Name:        "Portal (Aperture Science)",
		Category:    "Gaming Legends",
		Description: "Testing chamber portal blue and portal orange continuous crossfade loop",
		PaletteHex:  []string{"0080FF", "FF6600", "F0F0F0", "002266"},
		Motion:      MotionComet,
		Speed:       1.1,
	},
	{
		ID:          "zelda_triforce",
		Name:        "Zelda (Triforce & Master Sword)",
		Category:    "Gaming Legends",
		Description: "Sacred Triforce radiant gold, Master Sword azure, and fairy sparkle green",
		PaletteHex:  []string{"FFD700", "0066FF", "00FF88", "FFFFFF"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "metroid_prime",
		Name:        "Metroid (Varia Suit)",
		Category:    "Gaming Legends",
		Description: "Samus Aran Varia suit orange, visor lime green, and Phazon hazard cyan",
		PaletteHex:  []string{"FF5500", "00FF44", "00EEFF", "660000"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "halo_cortana",
		Name:        "Halo (Cortana Hologram)",
		Category:    "Gaming Legends",
		Description: "Smart AI holographic cobalt blue, hardlight purple, and data stream aqua",
		PaletteHex:  []string{"0044FF", "7700FF", "00FFFF", "001155"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "elden_erdtree",
		Name:        "Elden Ring (Erdtree Grace)",
		Category:    "Gaming Legends",
		Description: "Site of Grace radiant gold, Erdtree amber leaf glow, and Tarnished silver",
		PaletteHex:  []string{"FFD700", "FFB300", "C0C0C0", "3A2800"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "witcher_signs",
		Name:        "The Witcher (Combat Signs)",
		Category:    "Gaming Legends",
		Description: "Igni fire red, Quen golden shield barrier, and Aard kinetic sapphire pulse",
		PaletteHex:  []string{"FF3300", "FFCC00", "0088FF", "7700AA"},
		Motion:      MotionChaser,
		Speed:       1.1,
	},
	{
		ID:          "mass_effect",
		Name:        "Mass Effect (Paragon & Renegade)",
		Category:    "Gaming Legends",
		Description: "Paragon righteous azure blue and Renegade ruthless blood red binary choice",
		PaletteHex:  []string{"0088FF", "FF1100", "E0E0E0", "001133"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "doom_slayer",
		Name:        "Doom (Argent Energy)",
		Category:    "Gaming Legends",
		Description: "Argent energy inferno red, Praetor suit olive drab, and Crucible blade fire",
		PaletteHex:  []string{"FF0000", "4B5320", "FF5500", "1A0000"},
		Motion:      MotionPulse,
		Speed:       1.2,
	},
	{
		ID:          "skyrim_dragonborn",
		Name:        "Skyrim (Sovngarde & Thu'um)",
		Category:    "Gaming Legends",
		Description: "Sovngarde starry nebula purple, Unrelenting Force frost blue, and ancient gold",
		PaletteHex:  []string{"8A2BE2", "00BFFF", "DAA520", "110033"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "supernova_blast",
		Name:        "Supernova Collapse",
		Category:    "Cosmic & Space",
		Description: "Stellar core collapse blinding white, expanding nebula violet, and shockwave pink",
		PaletteHex:  []string{"FFFFFF", "9900FF", "FF0066", "220044"},
		Motion:      MotionPulse,
		Speed:       1.1,
	},
	{
		ID:          "black_hole_gargantua",
		Name:        "Gargantua Black Hole",
		Category:    "Cosmic & Space",
		Description: "Photon sphere gravitational lens orange, accretion gold, and event horizon",
		PaletteHex:  []string{"FF6600", "FFAA00", "050505", "FF3300"},
		Motion:      MotionComet,
		Speed:       1.0,
	},
	{
		ID:          "pulsar_beam",
		Name:        "Relativistic Pulsar",
		Category:    "Cosmic & Space",
		Description: "Magnetic pole jet strobe, relativistic electron beam, and vacuum indigo",
		PaletteHex:  []string{"00FFFF", "FFFFFF", "002266", "0088FF"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.4,
	},
	{
		ID:          "andromeda_drift",
		Name:        "Andromeda Galaxy",
		Category:    "Cosmic & Space",
		Description: "Spiral galaxy interstellar dust orchid pink, galactic arm royal blue, and core",
		PaletteHex:  []string{"DA70D6", "4169E1", "00FFFF", "191970"},
		Motion:      MotionWave,
		Speed:       0.7,
	},
	{
		ID:          "blood_moon_eclipse",
		Name:        "Blood Moon Eclipse",
		Category:    "Cosmic & Space",
		Description: "Total lunar eclipse deep terracotta red, copper atmospheric shadow, and void",
		PaletteHex:  []string{"8B0000", "D2691E", "1A0000", "FF4500"},
		Motion:      MotionBreathing,
		Speed:       0.6,
	},
	{
		ID:          "meteor_shower",
		Name:        "Perseid Meteor Shower",
		Category:    "Cosmic & Space",
		Description: "Atmospheric streak white, ionized gas trail cyan, and burning fireball sparks",
		PaletteHex:  []string{"FFFFFF", "00FFFF", "FF8800", "002244"},
		Motion:      MotionRain,
		Speed:       1.3,
	},
	{
		ID:          "quantum_entanglement",
		Name:        "Quantum Entanglement",
		Category:    "Cosmic & Space",
		Description: "Spooky action-at-a-distance spin-up magenta and spin-down cyan superposition",
		PaletteHex:  []string{"FF0055", "00F0FF", "7B00FF", "000022"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "dark_matter_halo",
		Name:        "Dark Matter Halo",
		Category:    "Cosmic & Space",
		Description: "Cosmic filament gravitational web indigo, deep space void, and violet lensing",
		PaletteHex:  []string{"4B0082", "2E0854", "9400D3", "050010"},
		Motion:      MotionBreathing,
		Speed:       0.6,
	},
	{
		ID:          "crab_nebula",
		Name:        "Crab Nebula Remnant",
		Category:    "Cosmic & Space",
		Description: "Supernova pulsar green, expanding filament orange, and high-energy x-ray blue",
		PaletteHex:  []string{"00FF7F", "FF4500", "00BFFF", "800080"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "cosmic_microwave",
		Name:        "Cosmic Microwave Background",
		Category:    "Cosmic & Space",
		Description: "Relic Big Bang primordial radiation temperature map red, cold blue, and gold",
		PaletteHex:  []string{"FF2200", "0055FF", "FFDD00", "00AA88"},
		Motion:      MotionWave,
		Speed:       0.7,
	},
	{
		ID:          "miami_vice_beach",
		Name:        "Miami Vice (South Beach)",
		Category:    "Neon & Music",
		Description: "1980s South Beach turquoise ocean wave, flamingo pink, and art deco gold",
		PaletteHex:  []string{"00F0FF", "FF1493", "FFE600", "006688"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "las_vegas_strip",
		Name:        "Las Vegas (Casino Strip)",
		Category:    "Neon & Music",
		Description: "Flashing casino marquee gold, lucky craps emerald, and roulette wheel red",
		PaletteHex:  []string{"FFD700", "00FF66", "FF0033", "FF00AA"},
		Motion:      MotionChaser,
		Speed:       1.2,
	},
	{
		ID:          "hong_kong_rain",
		Name:        "Hong Kong Neon Rain",
		Category:    "Neon & Music",
		Description: "Kowloon wet street reflections, restaurant neon pink, sign cyan, and amber",
		PaletteHex:  []string{"FF0055", "00E5FF", "FFAA00", "110022"},
		Motion:      MotionRain,
		Speed:       0.9,
	},
	{
		ID:          "lofi_hiphop_vibes",
		Name:        "Lofi Hip-Hop (Study Beats)",
		Category:    "Neon & Music",
		Description: "Cozy warm sepia, vinyl crackle purple dust, and peaceful rainy window blue",
		PaletteHex:  []string{"9C7A5B", "6A5ACD", "4682B4", "2E1F18"},
		Motion:      MotionBreathing,
		Speed:       0.6,
	},
	{
		ID:          "darksynth_overdrive",
		Name:        "Darksynth (Overdrive)",
		Category:    "Neon & Music",
		Description: "Brutal distorted darksynth blood crimson, obsidian purple, and fire red",
		PaletteHex:  []string{"FF0033", "660099", "FF3300", "100015"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.3,
	},
	{
		ID:          "future_funk_disco",
		Name:        "Future Funk (Plastic Love)",
		Category:    "Neon & Music",
		Description: "City pop sparkling pastel pink, disco mirrorball teal, and champagne gold",
		PaletteHex:  []string{"FF69B4", "00FFFF", "FFD700", "9400D3"},
		Motion:      MotionChaser,
		Speed:       1.2,
	},
	{
		ID:          "acid_techno_303",
		Name:        "Acid Techno (TB-303)",
		Category:    "Neon & Music",
		Description: "Underground warehouse 303 squelch fluorescent lime and strobe acid green",
		PaletteHex:  []string{"CCFF00", "39FF14", "000000", "00FF88"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.4,
	},
	{
		ID:          "vapor_mall_nostalgia",
		Name:        "90s Dead Mall",
		Category:    "Neon & Music",
		Description: "Atrium fountain teal, sun-bleached peach tile, and soft pastel lavender",
		PaletteHex:  []string{"20B2AA", "FFDAB9", "E6E6FA", "87CEEB"},
		Motion:      MotionWave,
		Speed:       0.7,
	},
	{
		ID:          "hyperpop_frenzy",
		Name:        "Hyperpop Glitchcore",
		Category:    "Neon & Music",
		Description: "Max-energy bubblegum hot pink, super-saturated teal, and high-speed glitch",
		PaletteHex:  []string{"FF007F", "00F0FF", "FFE600", "8A2BE2"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.5,
	},
	{
		ID:          "ambient_meditation",
		Name:        "Ambient Meditation",
		Category:    "Neon & Music",
		Description: "Singing bowl deep indigo, healing chakra aqua, and serene lavender white",
		PaletteHex:  []string{"483D8B", "20B2AA", "E6E6FA", "191970"},
		Motion:      MotionBreathing,
		Speed:       0.5,
	},
	{
		ID:          "bocconotto_pastry",
		Name:        "Arcobocconotto Pastry",
		Category:    "Food & Delicacies",
		Description: "Authentic Apulian shortcrust pastry gold, dark amarena cherry, and sugar dust",
		PaletteHex:  []string{"FFC846", "800020", "FFFFFF", "C68B59"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "gelato_pistacchio",
		Name:        "Pistacchio di Bronte Gelato",
		Category:    "Food & Delicacies",
		Description: "Creamy Sicilian Bronte pistachio emerald, lemon cream, and waffle cone",
		PaletteHex:  []string{"93C572", "FFFDD0", "C68B59", "556B2F"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "espresso_crema_roast",
		Name:        "Italian Espresso Crema",
		Category:    "Food & Delicacies",
		Description: "Dark roasted Arabica bean brown, thick golden crema, and caramel swirl",
		PaletteHex:  []string{"3D2314", "C49A45", "8B5A2B", "F5DEB3"},
		Motion:      MotionWave,
		Speed:       0.7,
	},
	{
		ID:          "matcha_latte_froth",
		Name:        "Kyoto Uji Matcha Latte",
		Category:    "Food & Delicacies",
		Description: "Stone-ground ceremonial matcha green, whisked foam, and steamed milk white",
		PaletteHex:  []string{"557A46", "8FBC8F", "FFFFF0", "2E4F2E"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "cotton_candy_swirl",
		Name:        "Carnival Cotton Candy",
		Category:    "Food & Delicacies",
		Description: "Carnival spun sugar baby blue, fluffy strawberry pink, and sweet white",
		PaletteHex:  []string{"89CFF0", "FFB6C1", "FFFFFF", "DDA0DD"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "bubble_tea_boba",
		Name:        "Brown Sugar Boba Milk Tea",
		Category:    "Food & Delicacies",
		Description: "Chewy black tapioca pearls, Taiwanese sweet milk tea, and brown sugar drizzle",
		PaletteHex:  []string{"1A1110", "D2B48C", "8B4513", "F5F5DC"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "strawberry_mochi",
		Name:        "Ichigo Daifuku (Mochi)",
		Category:    "Food & Delicacies",
		Description: "Ripe sweet strawberry red, soft chewy rice cake white, and sweet red bean",
		PaletteHex:  []string{"FF2442", "FFFFFF", "4A2E2B", "FFB6C1"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "caramel_macchiato",
		Name:        "Caramel Macchiato",
		Category:    "Food & Delicacies",
		Description: "Buttery warm caramel drizzle, vanilla steamed milk, and dark espresso shot",
		PaletteHex:  []string{"FFB347", "FFF8DC", "5C4033", "D2691E"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "blue_raspberry_slush",
		Name:        "Blue Raspberry Slush",
		Category:    "Food & Delicacies",
		Description: "Electric blue icy slush, tart violet berry burst, and frosty neon cyan",
		PaletteHex:  []string{"00BFFF", "8A2BE2", "00FFFF", "0055FF"},
		Motion:      MotionChaser,
		Speed:       1.1,
	},
	{
		ID:          "tiramisu_treviso",
		Name:        "Treviso Tiramisù",
		Category:    "Food & Delicacies",
		Description: "Bittersweet cocoa powder, rich mascarpone cream, and espresso savoiardi",
		PaletteHex:  []string{"4A2C11", "FFF8DC", "8B5A2B", "3E2723"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "phoenix_rebirth",
		Name:        "Phoenix Rebirth",
		Category:    "Fantasy & Myth",
		Description: "Resurrection flame crimson, rising ember orange, solar gold crest, and ash",
		PaletteHex:  []string{"FF2200", "FF8800", "FFD700", "333333"},
		Motion:      MotionEmber,
		Speed:       1.0,
	},
	{
		ID:          "atlantis_sunken",
		Name:        "Sunken Atlantis",
		Category:    "Fantasy & Myth",
		Description: "Ancient submerged temple aqua, deep marble blue, and imperial treasure gold",
		PaletteHex:  []string{"00CED1", "4682B4", "DAA520", "003366"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "valhalla_glory",
		Name:        "Valhalla Shield Hall",
		Category:    "Fantasy & Myth",
		Description: "Norse warriors feast mead gold, polished shield silver, and Odin sky blue",
		PaletteHex:  []string{"DAA520", "C0C0C0", "4169E1", "B8860B"},
		Motion:      MotionShimmer,
		Speed:       0.9,
	},
	{
		ID:          "draconic_breath",
		Name:        "Dragon's Hearth",
		Category:    "Fantasy & Myth",
		Description: "Ancient fire drake scales, furnace inferno breath, and molten gold hoard",
		PaletteHex:  []string{"B22222", "FF4500", "1C1C1C", "FFD700"},
		Motion:      MotionEmber,
		Speed:       1.0,
	},
	{
		ID:          "enchanted_forest",
		Name:        "Enchanted Fae Forest",
		Category:    "Fantasy & Myth",
		Description: "Luminescent fae moss green, magical mushroom violet, and fairy dust sparkles",
		PaletteHex:  []string{"32CD32", "8A2BE2", "FFD700", "00FF7F"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "infernal_abyss",
		Name:        "Infernal Underworld",
		Category:    "Fantasy & Myth",
		Description: "Brimstone sulfur yellow, hellfire surging crimson, and blackened obsidian",
		PaletteHex:  []string{"8B0000", "FF4500", "2F0000", "FFCC00"},
		Motion:      MotionPulse,
		Speed:       1.1,
	},
	{
		ID:          "celestial_sanctuary",
		Name:        "Celestial Angelic Light",
		Category:    "Fantasy & Myth",
		Description: "Divine radiance white, seraphic halo gold, and heavenly cathedral azure",
		PaletteHex:  []string{"FFFFFF", "FFD700", "87CEEB", "E0F7FA"},
		Motion:      MotionBreathing,
		Speed:       0.6,
	},
	{
		ID:          "necromancer_curse",
		Name:        "Necromancer's Phylactery",
		Category:    "Fantasy & Myth",
		Description: "Trapped soul jar eerie green, dark spirit smoke, and ancient tombstone grey",
		PaletteHex:  []string{"00FF66", "2E0854", "696969", "003311"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "eldritch_void",
		Name:        "Eldritch Void (Cthulhu)",
		Category:    "Fantasy & Myth",
		Description: "Non-Euclidean deep indigo, eldritch madness green, and abyssal tentacle purple",
		PaletteHex:  []string{"4B0082", "00FF99", "800080", "001A10"},
		Motion:      MotionBreathing,
		Speed:       0.6,
	},
	{
		ID:          "alchemical_transmutation",
		Name:        "Alchemical Opus",
		Category:    "Fantasy & Myth",
		Description: "Elemental mercury silver, philosopher's gold, and ruby red elixir of life",
		PaletteHex:  []string{"C0C0C0", "FFD700", "DC143C", "4B0082"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "halloween_spook",
		Name:        "Halloween Jack-o'-Lantern",
		Category:    "Holidays & Seasons",
		Description: "Flickering carved pumpkin orange, witch cauldron purple, and eerie slime green",
		PaletteHex:  []string{"FF6600", "800080", "00FF00", "1A0022"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.1,
	},
	{
		ID:          "christmas_glow",
		Name:        "Christmas Festive Hearth",
		Category:    "Holidays & Seasons",
		Description: "Evergreen pine needle green, candy cane ruby red, and treetop star gold",
		PaletteHex:  []string{"228B22", "DC143C", "FFD700", "FFFFFF"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "new_years_sparkler",
		Name:        "New Year's Eve Sparklers",
		Category:    "Holidays & Seasons",
		Description: "Midnight toast champagne gold, cascading silver sparklers, and firework cyan",
		PaletteHex:  []string{"FFD700", "C0C0C0", "00FFFF", "FF0055"},
		Motion:      MotionShimmer,
		Speed:       1.2,
	},
	{
		ID:          "valentines_romance",
		Name:        "Valentine's Velvet Romance",
		Category:    "Holidays & Seasons",
		Description: "Deep velvet rose red, passionate magenta heart, and gentle blush pink",
		PaletteHex:  []string{"E0115F", "FF69B4", "FFC0CB", "800020"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "st_patricks_luck",
		Name:        "St. Patrick's Shamrock",
		Category:    "Holidays & Seasons",
		Description: "Four-leaf clover emerald, Leprechaun lime green, and pot of gold amber",
		PaletteHex:  []string{"008000", "32CD32", "FFD700", "004400"},
		Motion:      MotionChaser,
		Speed:       1.0,
	},
	{
		ID:          "midsummer_night",
		Name:        "Midsummer Solstice",
		Category:    "Holidays & Seasons",
		Description: "Nordic solstice golden hour, midnight meadow violet, and dancing fireflies",
		PaletteHex:  []string{"FFD700", "483D8B", "ADFF2F", "FF8C00"},
		Motion:      MotionShimmer,
		Speed:       0.8,
	},
	{
		ID:          "dia_de_muertos",
		Name:        "Día de los Muertos",
		Category:    "Holidays & Seasons",
		Description: "Cempasúchil marigold orange, sugar skull magenta, and festive papel picado",
		PaletteHex:  []string{"FF7F00", "E0115F", "00E5FF", "FFFF00"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "hanami_picnic",
		Name:        "Spring Hanami Festival",
		Category:    "Holidays & Seasons",
		Description: "Gentle falling sakura petals, picnic green grass, and celebration sake white",
		PaletteHex:  []string{"FFB7C5", "98FB98", "FFFFFF", "FF69B4"},
		Motion:      MotionBreathing,
		Speed:       0.7,
	},
	{
		ID:          "cyber_carnival",
		Name:        "Rio Carnival Sambadrome",
		Category:    "Holidays & Seasons",
		Description: "Dazzling samba plume hot pink, tropical ocean aqua, and parade feather gold",
		PaletteHex:  []string{"FF0055", "00FFCC", "FFCC00", "7B00FF"},
		Motion:      MotionChaser,
		Speed:       1.3,
	},
	{
		ID:          "winter_solstice",
		Name:        "Winter Solstice Hearth",
		Category:    "Holidays & Seasons",
		Description: "The longest night deep navy blue, crackling hearth ember, and frost silver",
		PaletteHex:  []string{"001F3F", "FF851B", "DDDDDD", "000B18"},
		Motion:      MotionBreathing,
		Speed:       0.6,
	},
	{
		ID:          "mondrian_grid",
		Name:        "Piet Mondrian De Stijl",
		Category:    "Artistic & Abstract",
		Description: "Neoplasticism primary cadmium red, cobalt blue, chrome yellow, and black grid",
		PaletteHex:  []string{"FF0000", "0000FF", "FFFF00", "FFFFFF", "000000"},
		Motion:      MotionChaser,
		Speed:       1.1,
	},
	{
		ID:          "vapor_noir",
		Name:        "Film Noir Cyber Puddle",
		Category:    "Artistic & Abstract",
		Description: "1940s detective rain puddle asphalt grey, neon sign magenta, and streetlight",
		PaletteHex:  []string{"555555", "FF007F", "00FFFF", "111111"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "synth_grid_runner",
		Name:        "80s Wireframe Horizon",
		Category:    "Artistic & Abstract",
		Description: "Infinite wireframe perspective horizon magenta, cyan road lines, and deep sky",
		PaletteHex:  []string{"FF00FF", "00FFFF", "000033", "FF0088"},
		Motion:      MotionWave,
		Speed:       1.1,
	},
	{
		ID:          "pixel_dungeon",
		Name:        "16-Bit Pixel Dungeon",
		Category:    "Artistic & Abstract",
		Description: "Retro arcade stone dungeon torch fire, magic mana potion blue, and boss gold",
		PaletteHex:  []string{"FF8C00", "0080FF", "FFD700", "331100"},
		Motion:      MotionShimmer,
		Speed:       0.9,
	},
	{
		ID:          "cmyk_halftone",
		Name:        "CMYK Printmaking",
		Category:    "Artistic & Abstract",
		Description: "Offset lithography process Cyan, Magenta, Yellow, and Key Black halftone",
		PaletteHex:  []string{"00FFFF", "FF00FF", "FFFF00", "111111"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "oil_slick_sheen",
		Name:        "Iridescent Oil Slick",
		Category:    "Artistic & Abstract",
		Description: "Thin-film optical interference rainbow shifting on dark wet asphalt",
		PaletteHex:  []string{"FF0055", "00FF99", "0088FF", "FFCC00", "8A2BE2"},
		Motion:      MotionWave,
		Speed:       0.8,
	},
	{
		ID:          "kaleidoscope_dream",
		Name:        "Chromatic Kaleidoscope",
		Category:    "Artistic & Abstract",
		Description: "Symmetrical multifaceted crystal prisms rotating through glowing spectrums",
		PaletteHex:  []string{"FF0099", "00FFCC", "FFCC00", "9900FF"},
		Motion:      MotionWave,
		Speed:       1.1,
	},
	{
		ID:          "glitch_matrix_crt",
		Name:        "CRT Scanline Glitch",
		Category:    "Artistic & Abstract",
		Description: "RGB shadow mask CRT phosphors, VHS horizontal tracking error, and signal noise",
		PaletteHex:  []string{"FF0033", "00FF66", "0066FF", "FFFFFF"},
		Motion:      MotionStrobeGlitch,
		Speed:       1.3,
	},
	{
		ID:          "prism_dispersion",
		Name:        "Newtonian Prism Dispersion",
		Category:    "Artistic & Abstract",
		Description: "Optical glass light refraction separating pure white into the 7 rainbow bands",
		PaletteHex:  []string{"FF0000", "FF7F00", "FFFF00", "00FF00", "0000FF", "8B00FF"},
		Motion:      MotionWave,
		Speed:       0.9,
	},
	{
		ID:          "arcobocconotto_master",
		Name:        "Arcobocconotto Master Symphony",
		Category:    "Artistic & Abstract",
		Description: "The Flagship Masterpiece: All 150 LEDs orchestrating a fluid chromatic wave",
		PaletteHex:  []string{"FFC846", "FF007F", "00F0FF", "00FF66", "8000FF", "FF3300"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
}

var ReactiveThemes = []ThemeDef{
	{
		ID:          "type_follow",
		Name:        "Type Follow (Comet Trail)",
		Category:    "⌨️ Reactive Keyboard",
		Description: "Gliding cursor halo and white-to-cyan-to-magenta comet trails on every keypress",
		PaletteHex:  []string{"00F0FF", "FF007F", "FFFFFF", "112244"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "key_ripple",
		Name:        "Press & Ripple (Shockwave)",
		Category:    "⌨️ Reactive Keyboard",
		Description: "2D circular shockwaves expanding outward across the keyboard matrix from each key strike",
		PaletteHex:  []string{"00FFFF", "8A2BE2", "FF1493", "0A1E3C"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "key_crosshair",
		Name:        "Laser Crosshair (Row & Col)",
		Category:    "⌨️ Reactive Keyboard",
		Description: "High-speed horizontal and vertical laser beams firing across the pressed row and column",
		PaletteHex:  []string{"FF0055", "00F0FF", "FFFFFF", "220033"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "key_supernova",
		Name:        "Key Supernova & Ember Rain",
		Category:    "⌨️ Reactive Keyboard",
		Description: "3x3 starburst bloom on impact with cascading digital embers down adjacent columns",
		PaletteHex:  []string{"FFD700", "FF4500", "00FF88", "08241C"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "key_heatmap",
		Name:        "Typing Heatmap & Overdrive",
		Category:    "⌨️ Reactive Keyboard",
		Description: "Live thermal key map warming from ice blue to emerald, gold, and magma red as you type",
		PaletteHex:  []string{"00A8FF", "00FF66", "FFD700", "FF2200"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "key_synth_wave",
		Name:        "Reactive Synthwave Horizon",
		Category:    "⌨️ Reactive Keyboard",
		Description: "Flowing Outrun sunset backdrop with inverted electric cyan shockwaves on keypress",
		PaletteHex:  []string{"FF007F", "7A00FF", "00FFFF", "FFE600"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
	{
		ID:          "controller_hud",
		Name:        "8BitDo Ultimate 2 Controller HUD",
		Category:    "⌨️ Reactive Keyboard",
		Description: "Dual Fire Ring thumbstick vector fields, LT/RT trigger afterburners, and A/B/X/Y color ripples",
		PaletteHex:  []string{"00F0FF", "FF00D0", "00FF3C", "FF1928"},
		Motion:      MotionWave,
		Speed:       1.0,
	},
}

func GetThemesList() []ThemeDef {
	list := make([]ThemeDef, 0, len(AllThemes)+len(GameTacticalThemes)+len(MusicThemes)+len(ReactiveThemes))
	list = append(list, GameTacticalThemes...)
	list = append(list, AllThemes...)
	list = append(list, ReactiveThemes...)
	for _, mt := range MusicThemes {
		list = append(list, ThemeDef{
			ID:          mt.ID,
			Name:        mt.Name,
			Category:    "🎵 Music & Visualizer",
			Description: mt.Description,
			PaletteHex:  mt.PaletteHex,
			Motion:      MotionWave,
			Speed:       1.0,
		})
	}
	return list
}

func GetThemesByCategory() map[string][]ThemeDef {
	res := make(map[string][]ThemeDef)
	for _, t := range GetThemesList() {
		res[t.Category] = append(res[t.Category], t)
	}
	return res
}

func init() {
	for _, theme := range AllThemes {
		th := theme
		Register(th.ID, th.BuildRunner())
	}
}

func smoothLiftPalette(raw []openrgb.Color) []openrgb.Color {
	if len(raw) == 0 {
		return []openrgb.Color{{R: 0, G: 240, B: 255}}
	}
	// Find brightest anchor color in palette to tint any pitch-black stops
	anchor := raw[0]
	maxLum := 0
	for _, c := range raw {
		lum := int(c.R) + int(c.G) + int(c.B)
		if lum > maxLum {
			maxLum = lum
			anchor = c
		}
	}
	out := make([]openrgb.Color, len(raw))
	for i, c := range raw {
		peak := c.R
		if c.G > peak {
			peak = c.G
		}
		if c.B > peak {
			peak = c.B
		}
		// Lift ultra-dark/black palette stops so continuous waves never dip into blackout flashes
		if peak < 65 {
			liftFactor := 0.32 * (1.0 - float64(peak)/65.0)
			out[i] = Blend(c, anchor, liftFactor)
		} else {
			out[i] = c
		}
	}
	return out
}

func (t *ThemeDef) BuildRunner() EffectFunc {
	// Pre-parse palette colors and lift near-black stops for smooth continuous transitions
	rawPalette := make([]openrgb.Color, len(t.PaletteHex))
	for i, hex := range t.PaletteHex {
		rawPalette[i] = HexToColor(hex, openrgb.Color{R: 255, G: 255, B: 255})
	}
	palette := smoothLiftPalette(rawPalette)

	return func(ctx context.Context, fleet *openrgb.Fleet, _ <-chan openrgb.Color, _ []string) error {
		switch t.Motion {
		case MotionChaser:
			return runThemeChaser(ctx, fleet, palette, t.Speed)
		case MotionBreathing:
			return runThemeBreathing(ctx, fleet, palette, t.Speed)
		case MotionRain:
			return runThemeRain(ctx, fleet, palette, t.Speed)
		case MotionComet:
			return runThemeComet(ctx, fleet, palette, t.Speed)
		case MotionShimmer:
			return runThemeShimmer(ctx, fleet, palette, t.Speed)
		case MotionStrobeGlitch:
			return runThemeStrobeGlitch(ctx, fleet, palette, t.Speed)
		case MotionAurora:
			return runThemeAurora(ctx, fleet, palette, t.Speed)
		case MotionEmber:
			return runThemeEmber(ctx, fleet, palette, t.Speed)
		case MotionPulse:
			return runThemePulse(ctx, fleet, palette, t.Speed)
		case MotionWave:
			fallthrough
		default:
			return runThemeWave(ctx, fleet, palette, t.Speed)
		}
	}
}

func blendPalette(palette []openrgb.Color, pos float64) openrgb.Color {
	n := len(palette)
	if n == 0 {
		return openrgb.Color{}
	}
	if n == 1 {
		return palette[0]
	}
	pos = math.Mod(pos, float64(n))
	if pos < 0 {
		pos += float64(n)
	}
	idx := int(pos)
	next := (idx + 1) % n
	frac := pos - float64(idx)
	// Smoothstep C1-continuous easing between palette stops
	smoothFrac := frac * frac * (3.0 - 2.0*frac)
	return Blend(palette[idx], palette[next], smoothFrac)
}

func runThemeWave(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.014 * speed
			arrays := make(map[int][]openrgb.Color)

			// 1. RAM (0..3) - Host leads the harmonic phase
			for i, zi := range RAMZones {
				buf := make([]openrgb.Color, 5)
				for j := 0; j < 5; j++ {
					phase := t*0.9 + float64(i)*0.35 + float64(j)*0.10
					buf[j] = blendPalette(palette, phase)
				}
				arrays[zi] = buf
			}

			// 2. Mouse (5, 6, 7) - Guest
			mouseCol := blendPalette(palette, t*0.8+1.2)
			arrays[5] = []openrgb.Color{mouseCol}
			arrays[6] = []openrgb.Color{mouseCol}
			mStrip := make([]openrgb.Color, 9)
			for j := 0; j < 9; j++ {
				mStrip[j] = blendPalette(palette, t*0.9+float64(j)*0.12)
			}
			arrays[7] = mStrip

			// 3. GPU (4)
			arrays[GPUZone] = []openrgb.Color{blendPalette(palette, t*0.75+1.8)}

			// 4. Mobo Onboard (9)
			moboCol := blendPalette(palette, t*0.7+0.5)
			arrays[MoboOnboardZone] = []openrgb.Color{moboCol, moboCol}

			// 5. ARGB Fans (8, 10, 11, 12)
			for i, zi := range ARGBZones {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for j := 0; j < n; j++ {
					phase := t*0.85 + float64(i)*0.45 + float64(j)/float64(n)*1.2
					buf[j] = blendPalette(palette, phase)
				}
				arrays[zi] = buf
			}

			// 6. Keyboard (16) - 126 LEDs (21 cols x 6 rows)
			kBuf := make([]openrgb.Color, 126)
			for j := 0; j < 126; j++ {
				colIdx := j % 21
				rowIdx := j / 21
				phase := t*0.85 + float64(colIdx)*0.07 + float64(rowIdx)*0.12 + 0.8
				kBuf[j] = blendPalette(palette, phase)
			}
			arrays[16] = kBuf

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeChaser(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()

	t := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.016 * speed
			arrays := make(map[int][]openrgb.Color)

			// Smooth flowing wave across Keyboard (16)
			kBuf := make([]openrgb.Color, 126)
			for j := 0; j < 126; j++ {
				colIdx := j % 21
				rowIdx := j / 21
				phase := t*1.1 - float64(colIdx)*0.09 + float64(rowIdx)*0.08
				kBuf[j] = blendPalette(palette, phase)
			}
			arrays[KeyboardZone] = kBuf

			// Smooth zones (RAM, Mouse, GPU, Mobo)
			for idx, zi := range append(RAMZones, append(MouseZones, GPUZone, MoboOnboardZone)...) {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := range buf {
					buf[i] = blendPalette(palette, t*0.8+float64(idx)*0.25+float64(i)*0.08)
				}
				arrays[zi] = buf
			}

			// ARGB Fan Smooth Continuous Chasers (floating-point sub-LED interpolation)
			for fanIdx, zi := range ARGBZones {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				headPos := math.Mod(t*6.0+float64(fanIdx)*3.5, float64(n))
				chCol := blendPalette(palette, t*0.5+float64(fanIdx)*0.7)
				bgCol := Scale(blendPalette(palette, t*0.5+float64(fanIdx)*0.7+1.5), 0.38)
				for i := 0; i < n; i++ {
					dist := math.Mod(headPos-float64(i)+float64(n), float64(n))
					if dist < 6.0 {
						fade := math.Cos((dist / 6.0) * (math.Pi / 2.0))
						buf[i] = Blend(bgCol, chCol, fade*fade)
					} else {
						buf[i] = bgCol
					}
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeBreathing(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.015 * speed

			primary := blendPalette(palette, t*0.35)
			secondary := blendPalette(palette, t*0.35+float64(len(palette))/2.0)

			// Smooth serene breathing intensity sine (stays between 52% and 100% brightness)
			sine := (math.Sin(t*1.2) + 1.0) / 2.0
			intensity := 0.52 + sine*0.48

			col1 := Scale(primary, intensity)
			col2 := Scale(secondary, intensity)

			arrays := make(map[int][]openrgb.Color)

			// Fans take primary
			for _, zi := range ARGBZones {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := range buf {
					buf[i] = col1
				}
				arrays[zi] = buf
			}

			// RAM, Mouse, GPU, Mobo take complementary secondary
			for _, zi := range append(RAMZones, append(MouseZones, GPUZone, MoboOnboardZone)...) {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := range buf {
					buf[i] = col2
				}
				arrays[zi] = buf
			}

			// Keyboard breathes with a gentle spatial gradient between primary and secondary
			kBuf := make([]openrgb.Color, 126)
			for j := 0; j < 126; j++ {
				colIdx := j % 21
				mix := (math.Sin(t*0.8+float64(colIdx)*0.15) + 1.0) / 2.0
				kBuf[j] = Scale(Blend(primary, secondary, mix), intensity)
			}
			arrays[KeyboardZone] = kBuf

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeRain(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()

	t := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.018 * speed
			arrays := make(map[int][]openrgb.Color)

			// ARGB Strips: Smooth continuous falling wave droplets
			for fanIdx, zi := range ARGBZones {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := 0; i < n; i++ {
					wave := (math.Sin(t*2.4-float64(i)*0.45+float64(fanIdx)*1.1) + 1.0) / 2.0
					col := blendPalette(palette, t*0.3+float64(i)/float64(n)+float64(fanIdx)*0.4)
					buf[i] = Scale(col, 0.42+0.58*math.Pow(wave, 1.5))
				}
				arrays[zi] = buf
			}

			// RAM: Smooth vertical cascade
			for i, zi := range RAMZones {
				buf := make([]openrgb.Color, 5)
				for led := 0; led < 5; led++ {
					wave := (math.Sin(t*2.2-float64(led)*0.65+float64(i)*0.8) + 1.0) / 2.0
					col := blendPalette(palette, t*0.35+float64(i)*0.3+float64(led)*0.15)
					buf[led] = Scale(col, 0.45+0.55*wave)
				}
				arrays[zi] = buf
			}

			// Mouse, GPU, Mobo
			for _, zi := range append(MouseZones, GPUZone, MoboOnboardZone) {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := range buf {
					buf[i] = blendPalette(palette, t*0.4+float64(zi)*0.2+float64(i)*0.1)
				}
				arrays[zi] = buf
			}

			// Keyboard Raindrops (16): Continuous sub-pixel vertical flow (no integer row snapping)
			kBuf := make([]openrgb.Color, 126)
			for colIdx := 0; colIdx < 21; colIdx++ {
				colSpeed := 1.4 + 0.4*math.Sin(float64(colIdx)*1.7)
				colOffset := float64(colIdx)*0.85 + math.Cos(float64(colIdx)*2.3)*1.5
				baseCol := blendPalette(palette, t*0.25+float64(colIdx)*0.08)
				crestCol := blendPalette(palette, t*0.25+float64(colIdx)*0.08+1.0)

				for rowIdx := 0; rowIdx < 6; rowIdx++ {
					wave := (math.Sin(t*colSpeed-float64(rowIdx)*0.75+colOffset) + 1.0) / 2.0
					smoothCrest := math.Pow(wave, 1.8)
					c := Blend(Scale(baseCol, 0.48), crestCol, smoothCrest)
					kBuf[rowIdx*21+colIdx] = c
				}
			}
			arrays[KeyboardZone] = kBuf

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeComet(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(28 * time.Millisecond)
	defer ticker.Stop()

	t := 0.0
	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.016 * speed
			arrays := make(map[int][]openrgb.Color)

			// Smooth sweeping orbital comet across chassis zones
			for zi := range fleet.Zones {
				if zi == KeyboardZone {
					continue
				}
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := 0; i < n; i++ {
					coord := float64(zi)*0.25 + float64(i)/math.Max(1.0, float64(n))
					wave := (math.Sin(t*1.8-coord*2.0*math.Pi) + 1.0) / 2.0
					col := blendPalette(palette, t*0.4+coord*0.5)
					buf[i] = Scale(col, 0.45+0.55*math.Pow(wave, 1.6))
				}
				arrays[zi] = buf
			}

			// Smooth 2D diagonal comet crest gliding across the 21x6 keyboard
			kBuf := make([]openrgb.Color, 126)
			crestX := math.Mod(t*6.5, 26.0) - 2.5
			headCol := blendPalette(palette, t*0.45)
			tailCol := blendPalette(palette, t*0.45+0.8)
			bgCol := Scale(blendPalette(palette, t*0.45+1.6), 0.45)

			for row := 0; row < 6; row++ {
				for col := 0; col < 21; col++ {
					proj := float64(col) + float64(row)*0.6
					dist := math.Abs(proj - crestX)
					if dist < 6.5 {
						env := math.Cos((dist / 6.5) * (math.Pi / 2.0))
						c := Blend(tailCol, headCol, env)
						kBuf[row*21+col] = Blend(bgCol, c, env*env)
					} else {
						kBuf[row*21+col] = bgCol
					}
				}
			}
			arrays[KeyboardZone] = kBuf

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeShimmer(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.015 * speed
			arrays := make(map[int][]openrgb.Color)

			baseCol := blendPalette(palette, t*0.25)
			accentCol := blendPalette(palette, t*0.25+1.2)

			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := 0; i < n; i++ {
					// Smooth continuous harmonic shimmer (no abrupt threshold)
					noise := (math.Sin(float64(zi*7+i*5)*0.45+t*1.6) + math.Cos(float64(zi*3+i*11)*0.35-t*1.1) + 2.0) / 4.0
					shimmer := math.Pow(noise, 1.8)
					c := Blend(baseCol, accentCol, shimmer)
					buf[i] = Scale(c, 0.55+0.45*noise)
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeStrobeGlitch(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.016 * speed
			arrays := make(map[int][]openrgb.Color)

			// Smooth dual-frequency cybernetic phase drift (zero random single-frame flashing)
			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := 0; i < n; i++ {
					w1 := math.Sin(t*1.4 + float64(zi)*0.5 + float64(i)*0.14)
					w2 := math.Sin(t*2.1 - float64(zi)*0.3 + float64(i)*0.22)
					phase := t*0.45 + (w1+w2+2.0)*0.35
					col := blendPalette(palette, phase)
					bright := 0.58 + 0.42*((w1+1.0)/2.0)
					buf[i] = Scale(col, bright)
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeAurora(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.015 * speed
			arrays := make(map[int][]openrgb.Color)

			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := 0; i < n; i++ {
					// Double harmonic wave for organic aurora curtains
					w1 := math.Sin(t*0.75 + float64(zi)*0.5 + float64(i)*0.12)
					w2 := math.Cos(t*0.45 - float64(zi)*0.35 + float64(i)*0.07)
					val := (w1 + w2 + 2.0) / 4.0

					pos := t*0.25 + val*float64(len(palette))
					buf[i] = blendPalette(palette, pos)
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemeEmber(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.015 * speed
			arrays := make(map[int][]openrgb.Color)

			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := 0; i < n; i++ {
					// Smooth rolling hearth glow (no single-frame random sparks)
					noise := math.Sin(t*1.2+float64(i)*0.25+float64(zi)*0.6) * math.Cos(t*0.85-float64(i)*0.15)
					intensity := 0.55 + 0.45*(noise+1.0)/2.0
					col := blendPalette(palette, t*0.2+(1.0-intensity)*float64(len(palette)-1))
					buf[i] = Scale(col, intensity)
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}

func runThemePulse(ctx context.Context, fleet *openrgb.Fleet, palette []openrgb.Color, speed float64) error {
	ticker := time.NewTicker(30 * time.Millisecond)
	defer ticker.Stop()
	t := 0.0

	for {
		select {
		case <-ctx.Done():
			return nil
		case <-ticker.C:
			t += 0.015 * speed

			// Smooth harmonic swell across the rig (never dips into blackout or double-strobe)
			arrays := make(map[int][]openrgb.Color)
			for zi := 0; zi < len(fleet.Zones); zi++ {
				n := fleet.Zones[zi].LEDCount
				buf := make([]openrgb.Color, n)
				for i := 0; i < n; i++ {
					var spatial float64
					if zi == KeyboardZone {
						colIdx := i % 21
						rowIdx := i / 21
						spatial = float64(colIdx)*0.08 + float64(rowIdx)*0.10
					} else {
						spatial = float64(zi)*0.25 + float64(i)*0.08
					}
					swell := (math.Sin(t*1.4-spatial) + 1.0) / 2.0
					intensity := 0.58 + 0.42*swell
					col := blendPalette(palette, t*0.35+spatial*0.25)
					buf[i] = Scale(col, intensity)
				}
				arrays[zi] = buf
			}

			fleet.SetZoneLEDArrays(arrays)
		}
	}
}
