use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

use arco_core::Color;
use arco_hid::{Fleet, KEYBOARD_ZONE};

use crate::modifiers::ModifierDriver;

pub const ARGB_ZONES: [usize; 4] = [8, 10, 11, 12];
pub const RAM_ZONES: [usize; 4] = [0, 1, 2, 3];
pub const GPU_ZONE: usize = 4;
pub const MOUSE_ZONES: [usize; 3] = [5, 6, 7];
pub const MOBO_ONBOARD_ZONE: usize = 9;
pub const SMOOTH_ZONES: [usize; 9] = [0, 1, 2, 3, 4, 5, 6, 7, 16];
pub const PHYSICAL_ZONE_ORDER: [usize; 11] = [8, 9, 4, 0, 1, 2, 3, 16, 7, 6, 5];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MotionType {
    Wave,
    Chaser,
    Breathing,
    Rain,
    Comet,
    Shimmer,
    StrobeGlitch,
    Aurora,
    Ember,
    Pulse,
}

#[derive(Debug, Clone, Serialize)]
pub struct ThemeDef {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub palette_hex: &'static [&'static str],
    pub motion: MotionType,
    pub speed: f64,
}

pub static ALL_THEMES: &[ThemeDef] = &[
    ThemeDef { id: "cyberpunk_city", name: "Cyberpunk (Night City)", category: "Cyberpunk & Sci-Fi", description: "High-octane neon yellow, hot magenta, and electric cyan over dark navy", palette_hex: &["FFE600", "FF0055", "00F0FF", "0A001F"], motion: MotionType::Chaser, speed: 1.0 },
    ThemeDef { id: "matrix_rain", name: "Matrix (Digital Rain)", category: "Cyberpunk & Sci-Fi", description: "Digital rain white phosphor drop heads with cascading code green phosphor tails", palette_hex: &["00FF41", "DCFFDC", "003B0F", "001A07"], motion: MotionType::Rain, speed: 1.0 },
    ThemeDef { id: "blade_runner", name: "Blade Runner 2049", category: "Cyberpunk & Sci-Fi", description: "Tyrell pyramid amber, misty rain cyan, and hologram magenta noir", palette_hex: &["FF6B00", "0099FF", "D12E66", "111122"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "neo_tokyo", name: "Neo-Tokyo 1988", category: "Cyberpunk & Sci-Fi", description: "Akira motorcycle laser red, speed blur violet, and exhaust amber", palette_hex: &["FF0022", "8000FF", "FFAA00", "1A0033"], motion: MotionType::Comet, speed: 1.2 },
    ThemeDef { id: "synthwave_sunset", name: "Synthwave (Outrun Sunset)", category: "Cyberpunk & Sci-Fi", description: "Retrowave sunset pink, horizon deep purple, solar orange, and grid cyan", palette_hex: &["FF007F", "7A00FF", "FF8800", "00FFFF"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "vaporwave_aesthetic", name: "Vaporwave (Aesthetic 1995)", category: "Cyberpunk & Sci-Fi", description: "Pastel flamingo pink, Arizona iced tea aqua, lilac, and soft marble white", palette_hex: &["FF71CE", "01CDFE", "05FFA1", "B967FF", "FFFb96"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "deus_ex", name: "Deus Ex (Augmented Gold)", category: "Cyberpunk & Sci-Fi", description: "Human Revolution cybernetic gold, carbon fiber black, and neural amber", palette_hex: &["FFAA00", "1A1A1A", "FFD700", "332200"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "tron_grid", name: "Tron (Lightcycle Grid)", category: "Cyberpunk & Sci-Fi", description: "Identity disk electric cyan, lightcycle cobalt, and core laser white", palette_hex: &["00F0FF", "0055FF", "FFFFFF", "001133"], motion: MotionType::Chaser, speed: 1.3 },
    ThemeDef { id: "ghost_in_shell", name: "Ghost in the Shell", category: "Cyberpunk & Sci-Fi", description: "Cyborg optic green, neural connection blue, and deep ghost purple", palette_hex: &["00FF88", "0088FF", "7700FF", "001122"], motion: MotionType::Rain, speed: 0.9 },
    ThemeDef { id: "event_horizon", name: "Event Horizon (Singularity)", category: "Cyberpunk & Sci-Fi", description: "Gravitational singularity violet, accretion disk plasma, and void black", palette_hex: &["6A0DAD", "FF4500", "FFAA00", "000000"], motion: MotionType::Comet, speed: 1.1 },
    ThemeDef { id: "miku_vocaloid_stage", name: "Hatsune Miku (Stage Diva)", category: "Anime & Vocaloid", description: "Signature #39C5BB Crypton teal, hot magenta hair ribbon, and starlight white", palette_hex: &["00F0FF", "FF007F", "39C5BB", "FFFFFF"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "miku_magical_mirai", name: "Miku (Magical Mirai Live)", category: "Anime & Vocaloid", description: "Official #39C5BB arena penlight sea, golden laser flares, and spotlight white", palette_hex: &["39C5BB", "FF1493", "FFD700", "002244", "FFFFFF"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "miku_senbonzakura", name: "Senbonzakura (\u{5343}\u{672c}\u{685c})", category: "Anime & Vocaloid", description: "KuroUsa-P Taisho sakura pink, cherry crimson, imperial brass gold, and jet black", palette_hex: &["FFB7C5", "E02257", "D4AF37", "111111", "39C5BB"], motion: MotionType::Rain, speed: 0.9 },
    ThemeDef { id: "miku_world_is_mine", name: "The World is Mine (\u{738b}\u{5973}\u{6bbf}\u{4e0b})", category: "Anime & Vocaloid", description: "ryo/supercell royal velvet rose, princess crown gold, and strawberry cream", palette_hex: &["C71585", "FFD700", "FFF0F5", "39C5BB", "4A0033"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "miku_disappearance", name: "Disappearance of Hatsune Miku", category: "Anime & Vocaloid", description: "cosMo@Bousou-P 240BPM buffer overflow glitch: fading teal, memory error violet & alert red", palette_hex: &["39C5BB", "8A2BE2", "FF0033", "FFFFFF", "000000"], motion: MotionType::StrobeGlitch, speed: 1.4 },
    ThemeDef { id: "miku_sand_planet", name: "Sand Planet (\u{7802}\u{306e}\u{60d1}\u{661f})", category: "Anime & Vocaloid", description: "Hachi/Kenshi Yonezu post-apocalyptic dune sand, weathered rust, and relic turquoise", palette_hex: &["C2B280", "B7410E", "39C5BB", "4A3C28", "E6C280"], motion: MotionType::Wave, speed: 0.7 },
    ThemeDef { id: "miku_melt", name: "Melt (\u{30e1}\u{30eb}\u{30c8})", category: "Anime & Vocaloid", description: "ryo/supercell romantic winter pastel sky blue, blushing cherry pink, and pure snow", palette_hex: &["87CEEB", "FFB6C1", "FFFFFF", "39C5BB", "E0FFFF"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "miku_rolling_girl", name: "Rolling Girl (\u{30ed}\u{30fc}\u{30ea}\u{30f3}\u{30ac}\u{30fc}\u{30eb})", category: "Anime & Vocaloid", description: "wowaka chalkboard monochrome noir, bruised indigo, and resilient teal perseverance", palette_hex: &["1A1A1A", "39C5BB", "3F51B5", "E0E0E0", "000000"], motion: MotionType::Chaser, speed: 1.2 },
    ThemeDef { id: "miku_deep_sea_girl", name: "Deep Sea Girl (\u{6df1}\u{6d77}\u{5c11}\u{5973})", category: "Anime & Vocaloid", description: "Yuuyu-P 1,000m abyssal midnight indigo, bioluminescent teal, and surface sunbeams", palette_hex: &["000033", "00CED1", "39C5BB", "4169E1", "E0FFFF"], motion: MotionType::Wave, speed: 0.6 },
    ThemeDef { id: "miku_vampire", name: "The Vampire (\u{30f4}\u{30a1}\u{30f3}\u{30d1}\u{30a4}\u{30a2})", category: "Anime & Vocaloid", description: "DECO*27 gothic cyber-pop blood cherry, seductive hot magenta, and phantom dark violet", palette_hex: &["8B0000", "FF1493", "4B0082", "FFFFFF", "39C5BB"], motion: MotionType::Pulse, speed: 1.0 },
    ThemeDef { id: "miku_god_ish", name: "God-ish (\u{795e}\u{3063}\u{307d}\u{3044}\u{306a})", category: "Anime & Vocaloid", description: "PinocchioP satirical golden halo, mocking acid cyan, and cynical plastic pink", palette_hex: &["FFD700", "00F0FF", "FF007F", "110022", "FFFFFF"], motion: MotionType::Chaser, speed: 1.3 },
    ThemeDef { id: "miku_ghost_rule", name: "Ghost Rule (\u{30b4}\u{30fc}\u{30b9}\u{30c8}\u{30eb}\u{30fc}\u{30eb})", category: "Anime & Vocaloid", description: "DECO*27 electric ghost blue, spirit turquoise echoes, and monochrome static", palette_hex: &["0055FF", "39C5BB", "E0E0E0", "111122", "FFFFFF"], motion: MotionType::Pulse, speed: 1.1 },
    ThemeDef { id: "vocaloid_crypton_six", name: "Crypton Virtual Singers (6-Stars)", category: "Anime & Vocaloid", description: "Full Crypton chorus: Miku Teal, Rin Orange, Len Yellow, Luka Pink, MEIKO Red & KAITO Blue", palette_hex: &["39C5BB", "FFA500", "FFE600", "FFB6C1", "D80000", "0044FF"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "miku_diva_night", name: "Project DIVA (Fever Night)", category: "Anime & Vocaloid", description: "Arcade rhythm game fever pink, note cyan, and perfect gold bursts", palette_hex: &["00FFFF", "FF1493", "FFE600", "8A2BE2"], motion: MotionType::Chaser, speed: 1.2 },
    ThemeDef { id: "miku_concert_glow", name: "Miku Expo (Glowstick Chorus)", category: "Anime & Vocaloid", description: "Stadium glowstick synchronized sea of teal, chorus pink, and deep stage blue", palette_hex: &["39C5BB", "FF69B4", "00BFFF", "191970"], motion: MotionType::Breathing, speed: 0.8 },
    ThemeDef { id: "popipo", name: "PoPiPo (Vegetable Juice)", category: "Anime & Vocaloid", description: "Lamaze-P hypnotic hyper-energy: vegetable lime green, carrot orange, tomato crimson, and bubbly yellow", palette_hex: &["00FF00", "FF7700", "FF0033", "FFFF00", "39C5BB"], motion: MotionType::StrobeGlitch, speed: 1.5 },
    ThemeDef { id: "electric_angel", name: "Electric Angel (\u{3048}\u{308c}\u{304f}\u{3068}\u{308a}\u{3063}\u{304f}\u{30fb}\u{3048}\u{3093}\u{3058}\u{3047}\u{3045})", category: "Anime & Vocaloid", description: "Yasuo-P transceiver stars: sparkling Crypton teal, cosmic transmission violet, and pure radio wave white", palette_hex: &["39C5BB", "9933FF", "FFFFFF", "00F0FF", "220044"], motion: MotionType::Shimmer, speed: 0.9 },
    ThemeDef { id: "meltdown_reactor", name: "Meltdown (\u{7089}\u{5fc3}\u{878d}\u{89e3} - Nuclear Core)", category: "Anime & Vocaloid", description: "iroha/Rin nuclear core meltdown: radioactive yellow, thermal core orange, warning crimson, and graphite black", palette_hex: &["FFE600", "FF4500", "FF0000", "1A1A1A", "FFFFFF"], motion: MotionType::Wave, speed: 1.1 },
    ThemeDef { id: "kokoro_energy", name: "Kokoro (\u{30b3}\u{30b3}\u{30ed} - Miracle Heart)", category: "Anime & Vocaloid", description: "Toraboruta-P robot awakening: steel zinc silver, warm golden emotion heart, and glowing soul amber", palette_hex: &["C0C0C0", "FFD700", "FFA500", "FFFFFF", "333333"], motion: MotionType::Pulse, speed: 0.8 },
    ThemeDef { id: "evangelion_01", name: "Evangelion Unit-01", category: "Anime & Vocaloid", description: "Iconic EVA-01 deep armor purple, fluorescent lime green, and berserk orange", palette_hex: &["682860", "00FF00", "FF7700", "110022"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "evangelion_02", name: "Evangelion Unit-02", category: "Anime & Vocaloid", description: "Asuka Langley flame crimson red, armor solar orange, and sync rate gold", palette_hex: &["E60000", "FFA500", "FFD700", "330000"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "sailor_moon", name: "Sailor Moon (Moonlight Prism)", category: "Anime & Vocaloid", description: "Moonlight silver prism, rose pink, tiara gold, and magical starlight sparkles", palette_hex: &["FFB7C5", "FFE135", "E0B0FF", "FFFFFF"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "akira_drift", name: "Kaneda's Slide (Bike Flare)", category: "Anime & Vocaloid", description: "High-octane motorcycle chassis red, decal white, and screeching sparks gold", palette_hex: &["FF0000", "FFFFFF", "FFD700", "1A0000"], motion: MotionType::Comet, speed: 1.3 },
    ThemeDef { id: "spirited_away", name: "Spirited Away (Bathhouse Lantern)", category: "Anime & Vocaloid", description: "Spirited bathhouse paper lantern gold, Haku river dragon teal, and Chihiro pink", palette_hex: &["FF9900", "00CED1", "FF69B4", "2E0854"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "jojo_menacing", name: "JoJo's Menacing Aura", category: "Anime & Vocaloid", description: "Gothic menacing purple, Stand aura radiant gold, and vibrant action pink", palette_hex: &["800080", "FFD700", "FF0055", "100010"], motion: MotionType::StrobeGlitch, speed: 1.1 },
    ThemeDef { id: "tokyo_ghoul", name: "Tokyo Ghoul (Kakugan)", category: "Anime & Vocaloid", description: "Kakugan glowing crimson iris, Rize kagune tendril violet, and centipede black", palette_hex: &["CC0000", "4B0082", "FF0033", "0A0A0A"], motion: MotionType::Pulse, speed: 0.9 },
    ThemeDef { id: "aurora_borealis", name: "Aurora Borealis", category: "Nature & Atmosphere", description: "Dancing celestial curtains of emerald green, glacial cyan, and solar violet", palette_hex: &["00FF7F", "00E5FF", "8A2BE2", "001A33"], motion: MotionType::Aurora, speed: 0.8 },
    ThemeDef { id: "deep_ocean", name: "Abyssal Deep Ocean", category: "Nature & Atmosphere", description: "Midnight ocean trench, pelagic blue currents, and bioluminescent angler teal", palette_hex: &["000B29", "00558F", "00FFCC", "002244"], motion: MotionType::Wave, speed: 0.6 },
    ThemeDef { id: "bioluminescence", name: "Bioluminescent Lagoon", category: "Nature & Atmosphere", description: "Glowing phytoplankton cyan, translucent jellyfish violet, and reef marine", palette_hex: &["00FFB3", "7B00FF", "0044AA", "00FF88"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "monsoon_storm", name: "Monsoon Lightning", category: "Nature & Atmosphere", description: "Dark slate storm clouds, torrential rain blue, and blinding lightning strikes", palette_hex: &["2F4F4F", "FFFFFF", "00BFFF", "112233"], motion: MotionType::StrobeGlitch, speed: 1.2 },
    ThemeDef { id: "sakura_bloom", name: "Sakura Cherry Blossom", category: "Nature & Atmosphere", description: "Drifting cherry blossom petals, fresh spring rose, and blossom dew white", palette_hex: &["FFB7C5", "FF69B4", "FFF0F5", "E6A8D7"], motion: MotionType::Wave, speed: 0.7 },
    ThemeDef { id: "autumn_canopy", name: "Autumn Canopy", category: "Nature & Atmosphere", description: "Fallen maple leaf crimson, burnt pumpkin orange, harvest gold, and chestnut", palette_hex: &["C0392B", "E67E22", "F1C40F", "795548"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "frozen_tundra", name: "Frozen Tundra", category: "Nature & Atmosphere", description: "Glacial ice frost, permafrost deep blue, and shimmering blizzard white", palette_hex: &["E0FFFF", "00BFFF", "F0FFFF", "87CEEB"], motion: MotionType::Breathing, speed: 0.6 },
    ThemeDef { id: "volcanic_magma", name: "Volcanic Magma", category: "Nature & Atmosphere", description: "Molten lava red, glowing fissure basalt orange, and hardened obsidian crust", palette_hex: &["FF2200", "FF7700", "220000", "FFAA00"], motion: MotionType::Ember, speed: 0.9 },
    ThemeDef { id: "solar_flare", name: "Solar Flare (Prominence)", category: "Nature & Atmosphere", description: "Coronal mass ejection core white, plasma gold, and solar prominence flare", palette_hex: &["FFFFFF", "FFD700", "FF4500", "FF8800"], motion: MotionType::Pulse, speed: 1.1 },
    ThemeDef { id: "bamboo_forest", name: "Kyoto Bamboo Grove", category: "Nature & Atmosphere", description: "Soothing sea green bamboo stalks, fresh lime shoots, and morning mist", palette_hex: &["2E8B57", "98FB98", "F5FFFA", "3CB371"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "halflife_lambda", name: "Half-Life (HEV Hazard)", category: "Gaming Legends", description: "HEV Mark V suit hazard orange, gravity gun electric blue, and Xen green", palette_hex: &["FF6600", "00E5FF", "39FF14", "1A1A1A"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "portal_aperture", name: "Portal (Aperture Science)", category: "Gaming Legends", description: "Testing chamber portal blue and portal orange continuous crossfade loop", palette_hex: &["0080FF", "FF6600", "F0F0F0", "002266"], motion: MotionType::Comet, speed: 1.1 },
    ThemeDef { id: "zelda_triforce", name: "Zelda (Triforce & Master Sword)", category: "Gaming Legends", description: "Sacred Triforce radiant gold, Master Sword azure, and fairy sparkle green", palette_hex: &["FFD700", "0066FF", "00FF88", "FFFFFF"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "metroid_prime", name: "Metroid (Varia Suit)", category: "Gaming Legends", description: "Samus Aran Varia suit orange, visor lime green, and Phazon hazard cyan", palette_hex: &["FF5500", "00FF44", "00EEFF", "660000"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "halo_cortana", name: "Halo (Cortana Hologram)", category: "Gaming Legends", description: "Smart AI holographic cobalt blue, hardlight purple, and data stream aqua", palette_hex: &["0044FF", "7700FF", "00FFFF", "001155"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "elden_erdtree", name: "Elden Ring (Erdtree Grace)", category: "Gaming Legends", description: "Site of Grace radiant gold, Erdtree amber leaf glow, and Tarnished silver", palette_hex: &["FFD700", "FFB300", "C0C0C0", "3A2800"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "witcher_signs", name: "The Witcher (Combat Signs)", category: "Gaming Legends", description: "Igni fire red, Quen golden shield barrier, and Aard kinetic sapphire pulse", palette_hex: &["FF3300", "FFCC00", "0088FF", "7700AA"], motion: MotionType::Chaser, speed: 1.1 },
    ThemeDef { id: "mass_effect", name: "Mass Effect (Paragon & Renegade)", category: "Gaming Legends", description: "Paragon righteous azure blue and Renegade ruthless blood red binary choice", palette_hex: &["0088FF", "FF1100", "E0E0E0", "001133"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "doom_slayer", name: "Doom (Argent Energy)", category: "Gaming Legends", description: "Argent energy inferno red, Praetor suit olive drab, and Crucible blade fire", palette_hex: &["FF0000", "4B5320", "FF5500", "1A0000"], motion: MotionType::Pulse, speed: 1.2 },
    ThemeDef { id: "skyrim_dragonborn", name: "Skyrim (Sovngarde & Thu'um)", category: "Gaming Legends", description: "Sovngarde starry nebula purple, Unrelenting Force frost blue, and ancient gold", palette_hex: &["8A2BE2", "00BFFF", "DAA520", "110033"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "supernova_blast", name: "Supernova Collapse", category: "Cosmic & Space", description: "Stellar core collapse blinding white, expanding nebula violet, and shockwave pink", palette_hex: &["FFFFFF", "9900FF", "FF0066", "220044"], motion: MotionType::Pulse, speed: 1.1 },
    ThemeDef { id: "black_hole_gargantua", name: "Gargantua Black Hole", category: "Cosmic & Space", description: "Photon sphere gravitational lens orange, accretion gold, and event horizon", palette_hex: &["FF6600", "FFAA00", "050505", "FF3300"], motion: MotionType::Comet, speed: 1.0 },
    ThemeDef { id: "pulsar_beam", name: "Relativistic Pulsar", category: "Cosmic & Space", description: "Magnetic pole jet strobe, relativistic electron beam, and vacuum indigo", palette_hex: &["00FFFF", "FFFFFF", "002266", "0088FF"], motion: MotionType::StrobeGlitch, speed: 1.4 },
    ThemeDef { id: "andromeda_drift", name: "Andromeda Galaxy", category: "Cosmic & Space", description: "Spiral galaxy interstellar dust orchid pink, galactic arm royal blue, and core", palette_hex: &["DA70D6", "4169E1", "00FFFF", "191970"], motion: MotionType::Wave, speed: 0.7 },
    ThemeDef { id: "blood_moon_eclipse", name: "Blood Moon Eclipse", category: "Cosmic & Space", description: "Total lunar eclipse deep terracotta red, copper atmospheric shadow, and void", palette_hex: &["8B0000", "D2691E", "1A0000", "FF4500"], motion: MotionType::Breathing, speed: 0.6 },
    ThemeDef { id: "meteor_shower", name: "Perseid Meteor Shower", category: "Cosmic & Space", description: "Atmospheric streak white, ionized gas trail cyan, and burning fireball sparks", palette_hex: &["FFFFFF", "00FFFF", "FF8800", "002244"], motion: MotionType::Rain, speed: 1.3 },
    ThemeDef { id: "quantum_entanglement", name: "Quantum Entanglement", category: "Cosmic & Space", description: "Spooky action-at-a-distance spin-up magenta and spin-down cyan superposition", palette_hex: &["FF0055", "00F0FF", "7B00FF", "000022"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "dark_matter_halo", name: "Dark Matter Halo", category: "Cosmic & Space", description: "Cosmic filament gravitational web indigo, deep space void, and violet lensing", palette_hex: &["4B0082", "2E0854", "9400D3", "050010"], motion: MotionType::Breathing, speed: 0.6 },
    ThemeDef { id: "crab_nebula", name: "Crab Nebula Remnant", category: "Cosmic & Space", description: "Supernova pulsar green, expanding filament orange, and high-energy x-ray blue", palette_hex: &["00FF7F", "FF4500", "00BFFF", "800080"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "cosmic_microwave", name: "Cosmic Microwave Background", category: "Cosmic & Space", description: "Relic Big Bang primordial radiation temperature map red, cold blue, and gold", palette_hex: &["FF2200", "0055FF", "FFDD00", "00AA88"], motion: MotionType::Wave, speed: 0.7 },
    ThemeDef { id: "miami_vice_beach", name: "Miami Vice (South Beach)", category: "Neon & Music", description: "1980s South Beach turquoise ocean wave, flamingo pink, and art deco gold", palette_hex: &["00F0FF", "FF1493", "FFE600", "006688"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "las_vegas_strip", name: "Las Vegas (Casino Strip)", category: "Neon & Music", description: "Flashing casino marquee gold, lucky craps emerald, and roulette wheel red", palette_hex: &["FFD700", "00FF66", "FF0033", "FF00AA"], motion: MotionType::Chaser, speed: 1.2 },
    ThemeDef { id: "hong_kong_rain", name: "Hong Kong Neon Rain", category: "Neon & Music", description: "Kowloon wet street reflections, restaurant neon pink, sign cyan, and amber", palette_hex: &["FF0055", "00E5FF", "FFAA00", "110022"], motion: MotionType::Rain, speed: 0.9 },
    ThemeDef { id: "lofi_hiphop_vibes", name: "Lofi Hip-Hop (Study Beats)", category: "Neon & Music", description: "Cozy warm sepia, vinyl crackle purple dust, and peaceful rainy window blue", palette_hex: &["9C7A5B", "6A5ACD", "4682B4", "2E1F18"], motion: MotionType::Breathing, speed: 0.6 },
    ThemeDef { id: "darksynth_overdrive", name: "Darksynth (Overdrive)", category: "Neon & Music", description: "Brutal distorted darksynth blood crimson, obsidian purple, and fire red", palette_hex: &["FF0033", "660099", "FF3300", "100015"], motion: MotionType::StrobeGlitch, speed: 1.3 },
    ThemeDef { id: "future_funk_disco", name: "Future Funk (Plastic Love)", category: "Neon & Music", description: "City pop sparkling pastel pink, disco mirrorball teal, and champagne gold", palette_hex: &["FF69B4", "00FFFF", "FFD700", "9400D3"], motion: MotionType::Chaser, speed: 1.2 },
    ThemeDef { id: "acid_techno_303", name: "Acid Techno (TB-303)", category: "Neon & Music", description: "Underground warehouse 303 squelch fluorescent lime and strobe acid green", palette_hex: &["CCFF00", "39FF14", "000000", "00FF88"], motion: MotionType::StrobeGlitch, speed: 1.4 },
    ThemeDef { id: "vapor_mall_nostalgia", name: "90s Dead Mall", category: "Neon & Music", description: "Atrium fountain teal, sun-bleached peach tile, and soft pastel lavender", palette_hex: &["20B2AA", "FFDAB9", "E6E6FA", "87CEEB"], motion: MotionType::Wave, speed: 0.7 },
    ThemeDef { id: "hyperpop_frenzy", name: "Hyperpop Glitchcore", category: "Neon & Music", description: "Max-energy bubblegum hot pink, super-saturated teal, and high-speed glitch", palette_hex: &["FF007F", "00F0FF", "FFE600", "8A2BE2"], motion: MotionType::StrobeGlitch, speed: 1.5 },
    ThemeDef { id: "ambient_meditation", name: "Ambient Meditation", category: "Neon & Music", description: "Singing bowl deep indigo, healing chakra aqua, and serene lavender white", palette_hex: &["483D8B", "20B2AA", "E6E6FA", "191970"], motion: MotionType::Breathing, speed: 0.5 },
    ThemeDef { id: "bocconotto_pastry", name: "Arcobocconotto Pastry", category: "Food & Delicacies", description: "Authentic Apulian shortcrust pastry gold, dark amarena cherry, and sugar dust", palette_hex: &["FFC846", "800020", "FFFFFF", "C68B59"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "gelato_pistacchio", name: "Pistacchio di Bronte Gelato", category: "Food & Delicacies", description: "Creamy Sicilian Bronte pistachio emerald, lemon cream, and waffle cone", palette_hex: &["93C572", "FFFDD0", "C68B59", "556B2F"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "espresso_crema_roast", name: "Italian Espresso Crema", category: "Food & Delicacies", description: "Dark roasted Arabica bean brown, thick golden crema, and caramel swirl", palette_hex: &["3D2314", "C49A45", "8B5A2B", "F5DEB3"], motion: MotionType::Wave, speed: 0.7 },
    ThemeDef { id: "matcha_latte_froth", name: "Kyoto Uji Matcha Latte", category: "Food & Delicacies", description: "Stone-ground ceremonial matcha green, whisked foam, and steamed milk white", palette_hex: &["557A46", "8FBC8F", "FFFFF0", "2E4F2E"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "cotton_candy_swirl", name: "Carnival Cotton Candy", category: "Food & Delicacies", description: "Carnival spun sugar baby blue, fluffy strawberry pink, and sweet white", palette_hex: &["89CFF0", "FFB6C1", "FFFFFF", "DDA0DD"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "bubble_tea_boba", name: "Brown Sugar Boba Milk Tea", category: "Food & Delicacies", description: "Chewy black tapioca pearls, Taiwanese sweet milk tea, and brown sugar drizzle", palette_hex: &["1A1110", "D2B48C", "8B4513", "F5F5DC"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "strawberry_mochi", name: "Ichigo Daifuku (Mochi)", category: "Food & Delicacies", description: "Ripe sweet strawberry red, soft chewy rice cake white, and sweet red bean", palette_hex: &["FF2442", "FFFFFF", "4A2E2B", "FFB6C1"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "caramel_macchiato", name: "Caramel Macchiato", category: "Food & Delicacies", description: "Buttery warm caramel drizzle, vanilla steamed milk, and dark espresso shot", palette_hex: &["FFB347", "FFF8DC", "5C4033", "D2691E"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "blue_raspberry_slush", name: "Blue Raspberry Slush", category: "Food & Delicacies", description: "Electric blue icy slush, tart violet berry burst, and frosty neon cyan", palette_hex: &["00BFFF", "8A2BE2", "00FFFF", "0055FF"], motion: MotionType::Chaser, speed: 1.1 },
    ThemeDef { id: "tiramisu_treviso", name: "Treviso Tiramis\u{00f9}", category: "Food & Delicacies", description: "Bittersweet cocoa powder, rich mascarpone cream, and espresso savoiardi", palette_hex: &["4A2C11", "FFF8DC", "8B5A2B", "3E2723"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "phoenix_rebirth", name: "Phoenix Rebirth", category: "Fantasy & Myth", description: "Resurrection flame crimson, rising ember orange, solar gold crest, and ash", palette_hex: &["FF2200", "FF8800", "FFD700", "333333"], motion: MotionType::Ember, speed: 1.0 },
    ThemeDef { id: "atlantis_sunken", name: "Sunken Atlantis", category: "Fantasy & Myth", description: "Ancient submerged temple aqua, deep marble blue, and imperial treasure gold", palette_hex: &["00CED1", "4682B4", "DAA520", "003366"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "valhalla_glory", name: "Valhalla Shield Hall", category: "Fantasy & Myth", description: "Norse warriors feast mead gold, polished shield silver, and Odin sky blue", palette_hex: &["DAA520", "C0C0C0", "4169E1", "B8860B"], motion: MotionType::Shimmer, speed: 0.9 },
    ThemeDef { id: "draconic_breath", name: "Dragon's Hearth", category: "Fantasy & Myth", description: "Ancient fire drake scales, furnace inferno breath, and molten gold hoard", palette_hex: &["B22222", "FF4500", "1C1C1C", "FFD700"], motion: MotionType::Ember, speed: 1.0 },
    ThemeDef { id: "enchanted_forest", name: "Enchanted Fae Forest", category: "Fantasy & Myth", description: "Luminescent fae moss green, magical mushroom violet, and fairy dust sparkles", palette_hex: &["32CD32", "8A2BE2", "FFD700", "00FF7F"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "infernal_abyss", name: "Infernal Underworld", category: "Fantasy & Myth", description: "Brimstone sulfur yellow, hellfire surging crimson, and blackened obsidian", palette_hex: &["8B0000", "FF4500", "2F0000", "FFCC00"], motion: MotionType::Pulse, speed: 1.1 },
    ThemeDef { id: "celestial_sanctuary", name: "Celestial Angelic Light", category: "Fantasy & Myth", description: "Divine radiance white, seraphic halo gold, and heavenly cathedral azure", palette_hex: &["FFFFFF", "FFD700", "87CEEB", "E0F7FA"], motion: MotionType::Breathing, speed: 0.6 },
    ThemeDef { id: "necromancer_curse", name: "Necromancer's Phylactery", category: "Fantasy & Myth", description: "Trapped soul jar eerie green, dark spirit smoke, and ancient tombstone grey", palette_hex: &["00FF66", "2E0854", "696969", "003311"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "eldritch_void", name: "Eldritch Void (Cthulhu)", category: "Fantasy & Myth", description: "Non-Euclidean deep indigo, eldritch madness green, and abyssal tentacle purple", palette_hex: &["4B0082", "00FF99", "800080", "001A10"], motion: MotionType::Breathing, speed: 0.6 },
    ThemeDef { id: "alchemical_transmutation", name: "Alchemical Opus", category: "Fantasy & Myth", description: "Elemental mercury silver, philosopher's gold, and ruby red elixir of life", palette_hex: &["C0C0C0", "FFD700", "DC143C", "4B0082"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "halloween_spook", name: "Halloween Jack-o'-Lantern", category: "Holidays & Seasons", description: "Flickering carved pumpkin orange, witch cauldron purple, and eerie slime green", palette_hex: &["FF6600", "800080", "00FF00", "1A0022"], motion: MotionType::StrobeGlitch, speed: 1.1 },
    ThemeDef { id: "christmas_glow", name: "Christmas Festive Hearth", category: "Holidays & Seasons", description: "Evergreen pine needle green, candy cane ruby red, and treetop star gold", palette_hex: &["228B22", "DC143C", "FFD700", "FFFFFF"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "new_years_sparkler", name: "New Year's Eve Sparklers", category: "Holidays & Seasons", description: "Midnight toast champagne gold, cascading silver sparklers, and firework cyan", palette_hex: &["FFD700", "C0C0C0", "00FFFF", "FF0055"], motion: MotionType::Shimmer, speed: 1.2 },
    ThemeDef { id: "valentines_romance", name: "Valentine's Velvet Romance", category: "Holidays & Seasons", description: "Deep velvet rose red, passionate magenta heart, and gentle blush pink", palette_hex: &["E0115F", "FF69B4", "FFC0CB", "800020"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "st_patricks_luck", name: "St. Patrick's Shamrock", category: "Holidays & Seasons", description: "Four-leaf clover emerald, Leprechaun lime green, and pot of gold amber", palette_hex: &["008000", "32CD32", "FFD700", "004400"], motion: MotionType::Chaser, speed: 1.0 },
    ThemeDef { id: "midsummer_night", name: "Midsummer Solstice", category: "Holidays & Seasons", description: "Nordic solstice golden hour, midnight meadow violet, and dancing fireflies", palette_hex: &["FFD700", "483D8B", "ADFF2F", "FF8C00"], motion: MotionType::Shimmer, speed: 0.8 },
    ThemeDef { id: "dia_de_muertos", name: "D\u{00ed}a de los Muertos", category: "Holidays & Seasons", description: "Cempas\u{00fa}chil marigold orange, sugar skull magenta, and festive papel picado", palette_hex: &["FF7F00", "E0115F", "00E5FF", "FFFF00"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "hanami_picnic", name: "Spring Hanami Festival", category: "Holidays & Seasons", description: "Gentle falling sakura petals, picnic green grass, and celebration sake white", palette_hex: &["FFB7C5", "98FB98", "FFFFFF", "FF69B4"], motion: MotionType::Breathing, speed: 0.7 },
    ThemeDef { id: "cyber_carnival", name: "Rio Carnival Sambadrome", category: "Holidays & Seasons", description: "Dazzling samba plume hot pink, tropical ocean aqua, and parade feather gold", palette_hex: &["FF0055", "00FFCC", "FFCC00", "7B00FF"], motion: MotionType::Chaser, speed: 1.3 },
    ThemeDef { id: "winter_solstice", name: "Winter Solstice Hearth", category: "Holidays & Seasons", description: "The longest night deep navy blue, crackling hearth ember, and frost silver", palette_hex: &["001F3F", "FF851B", "DDDDDD", "000B18"], motion: MotionType::Breathing, speed: 0.6 },
    ThemeDef { id: "mondrian_grid", name: "Piet Mondrian De Stijl", category: "Artistic & Abstract", description: "Neoplasticism primary cadmium red, cobalt blue, chrome yellow, and black grid", palette_hex: &["FF0000", "0000FF", "FFFF00", "FFFFFF", "000000"], motion: MotionType::Chaser, speed: 1.1 },
    ThemeDef { id: "vapor_noir", name: "Film Noir Cyber Puddle", category: "Artistic & Abstract", description: "1940s detective rain puddle asphalt grey, neon sign magenta, and streetlight", palette_hex: &["555555", "FF007F", "00FFFF", "111111"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "synth_grid_runner", name: "80s Wireframe Horizon", category: "Artistic & Abstract", description: "Infinite wireframe perspective horizon magenta, cyan road lines, and deep sky", palette_hex: &["FF00FF", "00FFFF", "000033", "FF0088"], motion: MotionType::Wave, speed: 1.1 },
    ThemeDef { id: "pixel_dungeon", name: "16-Bit Pixel Dungeon", category: "Artistic & Abstract", description: "Retro arcade stone dungeon torch fire, magic mana potion blue, and boss gold", palette_hex: &["FF8C00", "0080FF", "FFD700", "331100"], motion: MotionType::Shimmer, speed: 0.9 },
    ThemeDef { id: "cmyk_halftone", name: "CMYK Printmaking", category: "Artistic & Abstract", description: "Offset lithography process Cyan, Magenta, Yellow, and Key Black halftone", palette_hex: &["00FFFF", "FF00FF", "FFFF00", "111111"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "oil_slick_sheen", name: "Iridescent Oil Slick", category: "Artistic & Abstract", description: "Thin-film optical interference rainbow shifting on dark wet asphalt", palette_hex: &["FF0055", "00FF99", "0088FF", "FFCC00", "8A2BE2"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "kaleidoscope_dream", name: "Chromatic Kaleidoscope", category: "Artistic & Abstract", description: "Symmetrical multifaceted crystal prisms rotating through glowing spectrums", palette_hex: &["FF0099", "00FFCC", "FFCC00", "9900FF"], motion: MotionType::Wave, speed: 1.1 },
    ThemeDef { id: "glitch_matrix_crt", name: "CRT Scanline Glitch", category: "Artistic & Abstract", description: "RGB shadow mask CRT phosphors, VHS horizontal tracking error, and signal noise", palette_hex: &["FF0033", "00FF66", "0066FF", "FFFFFF"], motion: MotionType::StrobeGlitch, speed: 1.3 },
    ThemeDef { id: "prism_dispersion", name: "Newtonian Prism Dispersion", category: "Artistic & Abstract", description: "Optical glass light refraction separating pure white into the 7 rainbow bands", palette_hex: &["FF0000", "FF7F00", "FFFF00", "00FF00", "0000FF", "8B00FF"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "arcobocconotto_master", name: "Arcobocconotto Master Symphony", category: "Artistic & Abstract", description: "The Flagship Masterpiece: All 150 LEDs orchestrating a fluid chromatic wave", palette_hex: &["FFC846", "FF007F", "00F0FF", "00FF66", "8000FF", "FF3300"], motion: MotionType::Wave, speed: 1.0 },
];

pub fn parse_hex_slice(hexes: &[&str]) -> Vec<Color> {
    hexes
        .iter()
        .map(|h| Color::from_hex(h, Color::WHITE))
        .collect()
}

pub fn smooth_lift_palette(raw: &[Color]) -> Vec<Color> {
    if raw.is_empty() {
        return vec![Color::new(0, 240, 255)];
    }
    let mut anchor = raw[0];
    let mut max_lum = 0i32;
    for &c in raw {
        let lum = c.r as i32 + c.g as i32 + c.b as i32;
        if lum > max_lum {
            max_lum = lum;
            anchor = c;
        }
    }
    raw.iter()
        .map(|&c| {
            let peak = c.r.max(c.g).max(c.b);
            if peak < 65 {
                let lift_factor = 0.32 * (1.0 - peak as f64 / 65.0);
                c.blend(anchor, lift_factor)
            } else {
                c
            }
        })
        .collect()
}

pub fn blend_palette(palette: &[Color], pos: f64) -> Color {
    let n = palette.len();
    if n == 0 {
        return Color::BLACK;
    }
    if n == 1 {
        return palette[0];
    }
    let mut p = pos % n as f64;
    if p < 0.0 {
        p += n as f64;
    }
    let idx = p.floor() as usize % n;
    let next = (idx + 1) % n;
    let frac = p - (p.floor());
    let smooth_frac = frac * frac * (3.0 - 2.0 * frac);
    palette[idx].blend(palette[next], smooth_frac)
}

pub async fn run_theme_motion(
    theme_id: &str,
    mut cancel: watch::Receiver<bool>,
    fleet: Arc<Fleet>,
    palette_hex: &[&str],
    motion: MotionType,
    speed: f64,
) {
    let palette = smooth_lift_palette(&parse_hex_slice(palette_hex));
    let mut mods = ModifierDriver::new(theme_id);
    match motion {
        MotionType::Chaser => run_theme_chaser(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Breathing => run_theme_breathing(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Rain => run_theme_rain(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Comet => run_theme_comet(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Shimmer => run_theme_shimmer(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::StrobeGlitch => run_theme_strobe_glitch(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Aurora => run_theme_aurora(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Ember => run_theme_ember(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Pulse => run_theme_pulse(&mut cancel, &fleet, &palette, speed, &mut mods).await,
        MotionType::Wave => run_theme_wave(&mut cancel, &fleet, &palette, speed, &mut mods).await,
    }
}

async fn run_theme_wave(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.014 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                for (i, &zi) in RAM_ZONES.iter().enumerate() {
                    let buf: Vec<Color> = (0..5)
                        .map(|j| blend_palette(pal, t * 0.9 + i as f64 * 0.35 + j as f64 * 0.10))
                        .collect();
                    arrays.insert(zi, buf);
                }
                let mouse_col = blend_palette(pal, t * 0.8 + 1.2);
                arrays.insert(5, vec![mouse_col]);
                arrays.insert(6, vec![mouse_col]);
                arrays.insert(7, (0..9).map(|j| blend_palette(pal, t * 0.9 + j as f64 * 0.12)).collect());
                arrays.insert(GPU_ZONE, vec![blend_palette(pal, t * 0.75 + 1.8)]);
                let mobo = blend_palette(pal, t * 0.7 + 0.5);
                arrays.insert(MOBO_ONBOARD_ZONE, vec![mobo, mobo]);
                for (i, &zi) in ARGB_ZONES.iter().enumerate() {
                    let n = fleet.zones[zi].led_count.max(1);
                    let buf: Vec<Color> = (0..n)
                        .map(|j| blend_palette(pal, t * 0.85 + i as f64 * 0.45 + (j as f64 / n as f64) * 1.2))
                        .collect();
                    arrays.insert(zi, buf);
                }
                let mut kbuf = Vec::with_capacity(126);
                for j in 0..126usize {
                    let col_idx = j % 21;
                    let row_idx = j / 21;
                    kbuf.push(blend_palette(pal, t * 0.85 + col_idx as f64 * 0.07 + row_idx as f64 * 0.12 + 0.8));
                }
                arrays.insert(KEYBOARD_ZONE, kbuf);
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_chaser(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.016 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                let kbuf: Vec<Color> = (0..126usize)
                    .map(|j| blend_palette(pal, t * 1.1 - (j % 21) as f64 * 0.09 + (j / 21) as f64 * 0.08))
                    .collect();
                arrays.insert(KEYBOARD_ZONE, kbuf);
                let smooth_list = [0, 1, 2, 3, 5, 6, 7, 4, 9];
                for (idx, &zi) in smooth_list.iter().enumerate() {
                    let n = fleet.zones[zi].led_count;
                    arrays.insert(zi, (0..n).map(|i| blend_palette(pal, t * 0.8 + idx as f64 * 0.25 + i as f64 * 0.08)).collect());
                }
                for (fan_idx, &zi) in ARGB_ZONES.iter().enumerate() {
                    let n = fleet.zones[zi].led_count.max(1);
                    let nf = n as f64;
                    let head_pos = (t * 6.0 + fan_idx as f64 * 3.5).rem_euclid(nf);
                    let ch_col = blend_palette(pal, t * 0.5 + fan_idx as f64 * 0.7);
                    let bg_col = blend_palette(pal, t * 0.5 + fan_idx as f64 * 0.7 + 1.5).scale(0.38);
                    let buf: Vec<Color> = (0..n).map(|i| {
                        let dist = (head_pos - i as f64).rem_euclid(nf);
                        if dist < 6.0 {
                            let fade = ((dist / 6.0) * (std::f64::consts::PI / 2.0)).cos();
                            bg_col.blend(ch_col, fade * fade)
                        } else {
                            bg_col
                        }
                    }).collect();
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_breathing(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.015 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let primary = blend_palette(pal, t * 0.35);
                let secondary = blend_palette(pal, t * 0.35 + pal.len() as f64 / 2.0);
                let sine = ((t * 1.2).sin() + 1.0) / 2.0;
                let intensity = 0.52 + sine * 0.48;
                let col1 = primary.scale(intensity);
                let col2 = secondary.scale(intensity);
                let mut arrays = HashMap::new();
                for &zi in &ARGB_ZONES {
                    arrays.insert(zi, vec![col1; fleet.zones[zi].led_count]);
                }
                for &zi in &[0, 1, 2, 3, 5, 6, 7, 4, 9] {
                    arrays.insert(zi, vec![col2; fleet.zones[zi].led_count]);
                }
                let kbuf: Vec<Color> = (0..126usize).map(|j| {
                    let mix = ((t * 0.8 + (j % 21) as f64 * 0.15).sin() + 1.0) / 2.0;
                    primary.blend(secondary, mix).scale(intensity)
                }).collect();
                arrays.insert(KEYBOARD_ZONE, kbuf);
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_rain(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.018 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                for (fan_idx, &zi) in ARGB_ZONES.iter().enumerate() {
                    let n = fleet.zones[zi].led_count.max(1);
                    let buf: Vec<Color> = (0..n).map(|i| {
                        let wave = ((t * 2.4 - i as f64 * 0.45 + fan_idx as f64 * 1.1).sin() + 1.0) / 2.0;
                        let col = blend_palette(pal, t * 0.3 + i as f64 / n as f64 + fan_idx as f64 * 0.4);
                        col.scale(0.42 + 0.58 * wave.powf(1.5))
                    }).collect();
                    arrays.insert(zi, buf);
                }
                for (i, &zi) in RAM_ZONES.iter().enumerate() {
                    let buf: Vec<Color> = (0..5).map(|led| {
                        let wave = ((t * 2.2 - led as f64 * 0.65 + i as f64 * 0.8).sin() + 1.0) / 2.0;
                        let col = blend_palette(pal, t * 0.35 + i as f64 * 0.3 + led as f64 * 0.15);
                        col.scale(0.45 + 0.55 * wave)
                    }).collect();
                    arrays.insert(zi, buf);
                }
                for &zi in &[5, 6, 7, 4, 9] {
                    let n = fleet.zones[zi].led_count;
                    arrays.insert(zi, (0..n).map(|i| blend_palette(pal, t * 0.4 + zi as f64 * 0.2 + i as f64 * 0.1)).collect());
                }
                let mut kbuf = vec![Color::BLACK; 126];
                for col_idx in 0..21usize {
                    let cf = col_idx.min(19) as f64;
                    let spd1 = 4.2 + 1.5 * (cf * 1.73).sin();
                    let off1 = (cf * 2.37 + (cf * 0.91).cos() * 2.4).rem_euclid(9.0);
                    let spd2 = 3.1 + 1.2 * (cf * 2.41 + 1.1).cos();
                    let off2 = (cf * 5.19 + 4.2).rem_euclid(9.0);
                    let head1 = (t * spd1 + off1).rem_euclid(9.0) - 1.5;
                    let head2 = (t * spd2 + off2).rem_euclid(9.0) - 1.5;

                    let base_col = blend_palette(pal, t * 0.25 + cf * 0.08);
                    let crest_col = blend_palette(pal, t * 0.25 + cf * 0.08 + 1.0);
                    let tip_col = crest_col.blend(Color::WHITE, 0.45);
                    let bg_col = base_col.scale(0.06);

                    for row_idx in 0..6usize {
                        let rf = row_idx as f64;
                        let mut stream_val = 0.0f64;
                        let mut tip_val = 0.0f64;
                        for head_y in [head1, head2] {
                            let dy = rf - head_y;
                            if dy.abs() < 0.75 {
                                let g = (-((dy * dy) / 0.16)).exp();
                                tip_val = tip_val.max(g);
                                stream_val = stream_val.max(g);
                            } else if dy < 0.0 && dy > -3.6 {
                                stream_val = stream_val.max((dy * 0.95).exp() * 0.85);
                            }
                        }
                        let mut px = bg_col.blend(base_col.blend(crest_col, stream_val * 0.65), stream_val.clamp(0.0, 1.0));
                        if tip_val > 0.25 {
                            px = px.blend(tip_col, ((tip_val - 0.25) / 0.75).clamp(0.0, 1.0));
                        }
                        kbuf[row_idx * 21 + col_idx] = px;
                    }
                }
                arrays.insert(KEYBOARD_ZONE, kbuf);
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_comet(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(28));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.028);
                t += 0.016 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                for (zi, z) in fleet.zones.iter().enumerate() {
                    if zi == KEYBOARD_ZONE || z.led_count == 0 {
                        continue;
                    }
                    let n = z.led_count;
                    let buf: Vec<Color> = (0..n).map(|i| {
                        let coord = zi as f64 * 0.25 + i as f64 / (n as f64).max(1.0);
                        let wave = ((t * 1.8 - coord * 2.0 * std::f64::consts::PI).sin() + 1.0) / 2.0;
                        blend_palette(pal, t * 0.4 + coord * 0.5).scale(0.45 + 0.55 * wave.powf(1.6))
                    }).collect();
                    arrays.insert(zi, buf);
                }
                let mut kbuf = vec![Color::BLACK; 126];
                let crest_x = (t * 6.5).rem_euclid(26.0) - 2.5;
                let head_col = blend_palette(pal, t * 0.45);
                let tail_col = blend_palette(pal, t * 0.45 + 0.8);
                let bg_col = blend_palette(pal, t * 0.45 + 1.6).scale(0.45);
                for row in 0..6usize {
                    for col in 0..21usize {
                        let proj = col as f64 + row as f64 * 0.6;
                        let dist = (proj - crest_x).abs();
                        kbuf[row * 21 + col] = if dist < 6.5 {
                            let env = ((dist / 6.5) * (std::f64::consts::PI / 2.0)).cos();
                            let c = tail_col.blend(head_col, env);
                            bg_col.blend(c, env * env)
                        } else {
                            bg_col
                        };
                    }
                }
                arrays.insert(KEYBOARD_ZONE, kbuf);
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_shimmer(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.015 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                let base_col = blend_palette(pal, t * 0.25);
                let accent_col = blend_palette(pal, t * 0.25 + 1.2);
                for (zi, z) in fleet.zones.iter().enumerate() {
                    let buf: Vec<Color> = (0..z.led_count).map(|i| {
                        let noise = (((zi * 7 + i * 5) as f64 * 0.45 + t * 1.6).sin()
                            + ((zi * 3 + i * 11) as f64 * 0.35 - t * 1.1).cos()
                            + 2.0) / 4.0;
                        base_col.blend(accent_col, noise.powf(1.8)).scale(0.55 + 0.45 * noise)
                    }).collect();
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_strobe_glitch(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.016 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                for (zi, z) in fleet.zones.iter().enumerate() {
                    let buf: Vec<Color> = (0..z.led_count).map(|i| {
                        let w1 = (t * 1.4 + zi as f64 * 0.5 + i as f64 * 0.14).sin();
                        let w2 = (t * 2.1 - zi as f64 * 0.3 + i as f64 * 0.22).sin();
                        let phase = t * 0.45 + (w1 + w2 + 2.0) * 0.35;
                        let col = blend_palette(pal, phase);
                        col.scale(0.58 + 0.42 * ((w1 + 1.0) / 2.0))
                    }).collect();
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_aurora(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.015 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                for (zi, z) in fleet.zones.iter().enumerate() {
                    let buf: Vec<Color> = (0..z.led_count).map(|i| {
                        let w1 = (t * 0.75 + zi as f64 * 0.5 + i as f64 * 0.12).sin();
                        let w2 = (t * 0.45 - zi as f64 * 0.35 + i as f64 * 0.07).cos();
                        let val = (w1 + w2 + 2.0) / 4.0;
                        blend_palette(pal, t * 0.25 + val * pal.len() as f64)
                    }).collect();
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_ember(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.015 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                for (zi, z) in fleet.zones.iter().enumerate() {
                    let buf: Vec<Color> = (0..z.led_count).map(|i| {
                        let noise = (t * 1.2 + i as f64 * 0.25 + zi as f64 * 0.6).sin()
                            * (t * 0.85 - i as f64 * 0.15).cos();
                        let intensity = 0.55 + 0.45 * (noise + 1.0) / 2.0;
                        let col = blend_palette(pal, t * 0.2 + (1.0 - intensity) * (pal.len().saturating_sub(1) as f64));
                        col.scale(intensity)
                    }).collect();
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}

async fn run_theme_pulse(cancel: &mut watch::Receiver<bool>, fleet: &Fleet, palette: &[Color], speed: f64, mods: &mut ModifierDriver) {
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.015 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() { active_pal = mods.transform_palette(palette); active_pal.as_slice() } else { palette };
                let mut arrays = HashMap::new();
                for (zi, z) in fleet.zones.iter().enumerate() {
                    let buf: Vec<Color> = (0..z.led_count).map(|i| {
                        let spatial = if zi == KEYBOARD_ZONE {
                            (i % 21) as f64 * 0.08 + (i / 21) as f64 * 0.10
                        } else {
                            zi as f64 * 0.25 + i as f64 * 0.08
                        };
                        let swell = ((t * 1.4 - spatial).sin() + 1.0) / 2.0;
                        let intensity = 0.58 + 0.42 * swell;
                        blend_palette(pal, t * 0.35 + spatial * 0.25).scale(intensity)
                    }).collect();
                    arrays.insert(zi, buf);
                }
                mods.apply_to_zones(&mut arrays, t);
                fleet.set_zone_led_arrays(&arrays);
            }
        }
    }
}
