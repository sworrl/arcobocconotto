use std::collections::HashMap;
use std::sync::{LazyLock, RwLock};

use arco_core::{
    Color, EventWaveMorphology, GameEventSignature, GameGenerativeTheme,
};

static ACTIVE_GAME_THEME: LazyLock<RwLock<GameGenerativeTheme>> =
    LazyLock::new(|| RwLock::new(synthesize_game_theme("default", "System Idle", "desktop")));

pub fn set_active_game_theme(theme: GameGenerativeTheme) {
    *ACTIVE_GAME_THEME.write().unwrap() = theme;
}

pub fn get_active_game_theme() -> GameGenerativeTheme {
    ACTIVE_GAME_THEME.read().unwrap().clone()
}

pub fn fnv_seed64(parts: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for p in parts {
        for &b in p.trim().to_lowercase().as_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h = h.wrapping_mul(0x100000001b3);
    }
    if h == 0 {
        0x9E3779B97F4A7C15
    } else {
        h
    }
}

pub fn split_mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

pub fn seed_float01(seed: u64, salt: &str) -> f64 {
    let v = split_mix64(seed ^ fnv_seed64(&[salt]));
    ((v & 0xFFFFFF) as f64) / (0x1000000 as f64)
}

#[derive(Clone)]
struct GameHeuristicRule {
    tokens: &'static [&'static str],
    kind: &'static str,
    category: &'static str,
    archetype: &'static str,
    rec_effect: &'static str,
    key_profile: &'static str,
    motion_hint: &'static str,
    base_hues: [f64; 4],
    base_sats: [f64; 4],
    base_vals: [f64; 4],
    turbulence: f64,
    speed_scale: f64,
    primary_morph: EventWaveMorphology,
}

const BESPOKE_TABLE: &[GameHeuristicRule] = &[
    GameHeuristicRule {
        tokens: &["baldur", "bg3", "divinity: original sin", "pillars of eternity", "pathfinder"],
        kind: "game", category: "RPG & Fantasy", archetype: "Astral Arcane & Eldritch Weave",
        rec_effect: "game_bg3_tactical", key_profile: "rpg_spellbar", motion_hint: "aurora_curtain",
        base_hues: [0.77, 0.12, 0.53, 0.94], base_sats: [0.92, 0.88, 0.90, 0.90], base_vals: [0.95, 1.00, 0.95, 0.92],
        turbulence: 0.62, speed_scale: 0.92, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["max payne"],
        kind: "game", category: "FPS & Action", archetype: "Neo-Noir Bullet-Time & Muzzle Wake",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "neon_stream",
        base_hues: [0.08, 0.54, 0.99, 0.13], base_sats: [0.95, 0.82, 0.94, 0.88], base_vals: [1.00, 0.95, 0.98, 0.90],
        turbulence: 0.78, speed_scale: 0.85, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["doom", "heretic", "hexen", "quak", "ultrakill"],
        kind: "game", category: "FPS & Action", archetype: "Argent Hellfire & BFG Plasma Shock",
        rec_effect: "doom_slayer", key_profile: "fps_wasd", motion_hint: "ember_hearth",
        base_hues: [0.01, 0.06, 0.34, 0.51], base_sats: [0.98, 0.96, 0.95, 0.92], base_vals: [1.00, 1.00, 0.98, 0.96],
        turbulence: 0.95, speed_scale: 1.25, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["armored core"],
        kind: "game", category: "FPS & Action", archetype: "Rubicon Coral Resonance & Assault Boost",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        base_hues: [0.96, 0.53, 0.07, 0.78], base_sats: [0.96, 0.92, 0.94, 0.85], base_vals: [1.00, 0.98, 0.96, 0.90],
        turbulence: 0.90, speed_scale: 1.22, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["control resonant", "control.exe", "alan wake"],
        kind: "game", category: "FPS & Action", archetype: "Oldest House Astral Pyramid & Hiss",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        base_hues: [0.99, 0.52, 0.12, 0.73], base_sats: [0.95, 0.35, 0.82, 0.78], base_vals: [1.00, 0.96, 0.92, 0.90],
        turbulence: 0.76, speed_scale: 1.02, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["counter-strike", "cs2", "bodycam", "valorant", "rainbow six", "escape from tarkov", "ready or not"],
        kind: "game", category: "FPS & Action", archetype: "Ballistic Shockfront & Sonar Sweep",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        base_hues: [0.57, 0.10, 0.01, 0.49], base_sats: [0.92, 0.95, 0.96, 0.85], base_vals: [0.98, 1.00, 0.98, 1.00],
        turbulence: 0.88, speed_scale: 1.22, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["black mesa", "half-life", "halflife"],
        kind: "game", category: "FPS & Action", archetype: "Xen Resonance Cascade & HEV Pulse",
        rec_effect: "halflife_lambda", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        base_hues: [0.07, 0.32, 0.54, 0.12], base_sats: [0.98, 0.94, 0.92, 0.94], base_vals: [1.00, 0.96, 0.98, 0.98],
        turbulence: 0.85, speed_scale: 1.12, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["portal"],
        kind: "game", category: "FPS & Action", archetype: "Aperture Dual-Portal Continuum",
        rec_effect: "portal_aperture", key_profile: "fps_wasd", motion_hint: "neon_stream",
        base_hues: [0.55, 0.07, 0.58, 0.11], base_sats: [0.96, 0.96, 0.35, 0.90], base_vals: [1.00, 1.00, 0.98, 0.94],
        turbulence: 0.65, speed_scale: 1.05, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["cyberpunk", "redlauncher", "ghostrunner", "deus ex", "system shock"],
        kind: "game", category: "RPG & Fantasy", archetype: "Night City Cyberdeck & Blackwall",
        rec_effect: "cyberpunk_city", key_profile: "fps_wasd", motion_hint: "neon_stream",
        base_hues: [0.14, 0.92, 0.51, 0.76], base_sats: [0.98, 0.96, 0.95, 0.90], base_vals: [1.00, 1.00, 1.00, 0.92],
        turbulence: 0.84, speed_scale: 1.14, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["grand theft auto", "gta ", "gtav", "gtaiv", "red dead"],
        kind: "game", category: "FPS & Action", archetype: "Metropolis Sodium Drift & Siren Wake",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        base_hues: [0.09, 0.60, 0.98, 0.84], base_sats: [0.92, 0.95, 0.96, 0.88], base_vals: [0.98, 1.00, 1.00, 0.94],
        turbulence: 0.76, speed_scale: 1.08, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["beamng", "forza", "assetto", "iracing", "dirt rally", "f1 ", "euro truck", "american truck"],
        kind: "game", category: "Racing & Sim", archetype: "Sim-Rig Aerodynamic Slipstream",
        rec_effect: "game_beamng_telemetry", key_profile: "racing_sim", motion_hint: "neon_stream",
        base_hues: [0.06, 0.52, 0.13, 0.38], base_sats: [0.96, 0.92, 0.94, 0.90], base_vals: [1.00, 0.98, 0.98, 0.94],
        turbulence: 0.82, speed_scale: 1.18, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["rocket league"],
        kind: "game", category: "Racing & Sim", archetype: "Supersonic Octane Boost & Stadium Glow",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        base_hues: [0.06, 0.58, 0.12, 0.52], base_sats: [0.98, 0.96, 0.95, 0.94], base_vals: [1.00, 1.00, 0.98, 0.96],
        turbulence: 0.92, speed_scale: 1.28, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["zomboid"],
        kind: "game", category: "Survival & Horror", archetype: "Knox Event Forest & Panic Heartbeat",
        rec_effect: "game_zomboid_survival", key_profile: "fps_wasd", motion_hint: "ember_hearth",
        base_hues: [0.36, 0.98, 0.10, 0.48], base_sats: [0.85, 0.94, 0.92, 0.80], base_vals: [0.90, 0.98, 0.96, 0.90],
        turbulence: 0.58, speed_scale: 0.88, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["scum ", "(scum)", "scum.exe", "dayz", "rust", "7 days to die", "green hell", "sons of the forest", "subnautica"],
        kind: "game", category: "Survival & Horror", archetype: "Chernarus Flare & Survival Sonar",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "ocean_swell",
        base_hues: [0.39, 0.03, 0.50, 0.11], base_sats: [0.84, 0.94, 0.88, 0.88], base_vals: [0.90, 0.98, 0.94, 0.92],
        turbulence: 0.64, speed_scale: 0.92, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["dark souls", "elden ring", "sekiro", "bloodborne", "lies of p"],
        kind: "game", category: "RPG & Fantasy", archetype: "Bonfire Cinder & Grace Resonance",
        rec_effect: "elden_erdtree", key_profile: "rpg_spellbar", motion_hint: "ember_hearth",
        base_hues: [0.10, 0.58, 0.03, 0.74], base_sats: [0.92, 0.88, 0.95, 0.86], base_vals: [1.00, 0.94, 0.96, 0.90],
        turbulence: 0.68, speed_scale: 0.90, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["oblivion", "skyrim", "morrowind", "elder scrolls"],
        kind: "game", category: "RPG & Fantasy", archetype: "Ayleid Welkynd & Daedric Sigil",
        rec_effect: "skyrim_dragonborn", key_profile: "rpg_spellbar", motion_hint: "aurora_curtain",
        base_hues: [0.52, 0.05, 0.12, 0.66], base_sats: [0.90, 0.96, 0.88, 0.88], base_vals: [0.98, 1.00, 0.96, 0.92],
        turbulence: 0.65, speed_scale: 0.94, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["witcher"],
        kind: "game", category: "RPG & Fantasy", archetype: "Kaer Morhen Signs & Silver Alchemy",
        rec_effect: "witcher_signs", key_profile: "rpg_spellbar", motion_hint: "ember_hearth",
        base_hues: [0.04, 0.54, 0.78, 0.34], base_sats: [0.94, 0.90, 0.88, 0.90], base_vals: [1.00, 0.96, 0.92, 0.94],
        turbulence: 0.74, speed_scale: 1.00, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["fallout"],
        kind: "game", category: "RPG & Fantasy", archetype: "Pip-Boy CRT Phosphor & Nuka Quantum",
        rec_effect: "meltdown_reactor", key_profile: "rpg_spellbar", motion_hint: "phosphor_rain",
        base_hues: [0.35, 0.14, 0.51, 0.08], base_sats: [0.94, 0.95, 0.92, 0.94], base_vals: [1.00, 0.98, 1.00, 0.95],
        turbulence: 0.72, speed_scale: 1.00, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["ship of harkinian", "zelda", "hyrule", "ocarina"],
        kind: "game", category: "RPG & Fantasy", archetype: "Hyrule Kokiri Emerald & Triforce Gold",
        rec_effect: "zelda_triforce", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        base_hues: [0.37, 0.13, 0.53, 0.78], base_sats: [0.92, 0.96, 0.92, 0.86], base_vals: [0.96, 1.00, 0.98, 0.90],
        turbulence: 0.62, speed_scale: 0.96, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["red alert", "command & conquer", "command and conquer", "cnc4", "tiberian", "starcraft", "warcraft", "age of empires", "civilization", "factorio", "satisfactory", "stellaris", "total war"],
        kind: "game", category: "Strategy & Builder", archetype: "Tactical Prism Command & Radar Sweep",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "tactical_scan",
        base_hues: [0.98, 0.52, 0.13, 0.36], base_sats: [0.96, 0.92, 0.94, 0.90], base_vals: [1.00, 0.98, 0.98, 0.94],
        turbulence: 0.74, speed_scale: 1.06, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["godzilla"],
        kind: "game", category: "FPS & Action", archetype: "Kaiju Atomic Breath & Seismic Tsunami",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ocean_swell",
        base_hues: [0.53, 0.78, 0.05, 0.38], base_sats: [0.98, 0.94, 0.96, 0.88], base_vals: [1.00, 0.98, 1.00, 0.92],
        turbulence: 0.96, speed_scale: 1.15, primary_morph: EventWaveMorphology::TidalBore,
    },
    GameHeuristicRule {
        tokens: &["rollercoaster", "cities: skylines", "cities skylines", "townscaper", "tiny glade", "openttd", "openrct2"],
        kind: "game", category: "Strategy & Builder", archetype: "Architectural Tide & Midway Carousel",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ocean_swell",
        base_hues: [0.50, 0.12, 0.95, 0.37], base_sats: [0.84, 0.90, 0.82, 0.84], base_vals: [0.96, 0.98, 0.95, 0.92],
        turbulence: 0.48, speed_scale: 0.86, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["rocksmith", "projectm", "clone hero", "osu!", "beat saber", "geometry dash", "miku"],
        kind: "game", category: "Music & Rhythm", archetype: "Harmonic Fretboard & Laser Note Highway",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "neon_stream",
        base_hues: [0.82, 0.52, 0.13, 0.02], base_sats: [0.95, 0.95, 0.95, 0.95], base_vals: [1.00, 1.00, 1.00, 1.00],
        turbulence: 0.85, speed_scale: 1.15, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["prominence poker", "poker", "balatro", "slay the spire"],
        kind: "game", category: "Strategy & Builder", archetype: "Velvet Felt Casino & Neon Chip Stack",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ocean_swell",
        base_hues: [0.39, 0.12, 0.97, 0.77], base_sats: [0.88, 0.92, 0.90, 0.84], base_vals: [0.92, 1.00, 0.96, 0.90],
        turbulence: 0.52, speed_scale: 0.90, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["minecraft", "terraria", "stardew valley", "valheim", "palworld"],
        kind: "game", category: "Indie & Sandbox", archetype: "Biome Daylight & Redstone Torch",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "aurora_curtain",
        base_hues: [0.34, 0.53, 0.99, 0.11], base_sats: [0.88, 0.88, 0.94, 0.90], base_vals: [0.95, 0.98, 0.96, 0.96],
        turbulence: 0.55, speed_scale: 0.92, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["league of legends", "dota", "world of warcraft", "final fantasy", "diablo", "path of exile"],
        kind: "game", category: "RPG & Fantasy", archetype: "Runeterra Arcane Rift & Mythic Mana",
        rec_effect: "game_rpg_adventure", key_profile: "rpg_spellbar", motion_hint: "aurora_curtain",
        base_hues: [0.54, 0.12, 0.76, 0.01], base_sats: [0.92, 0.94, 0.90, 0.95], base_vals: [0.98, 1.00, 0.95, 0.96],
        turbulence: 0.76, speed_scale: 1.08, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["fortnite", "apex legends", "overwatch", "halo", "helldivers", "deep rock"],
        kind: "game", category: "FPS & Action", archetype: "Drop-Pod Orbital Telemetry & Shield Pulse",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        base_hues: [0.13, 0.54, 0.81, 0.04], base_sats: [0.96, 0.94, 0.92, 0.96], base_vals: [1.00, 1.00, 0.98, 0.98],
        turbulence: 0.88, speed_scale: 1.20, primary_morph: EventWaveMorphology::DiamondShock,
    },
    // Retro / Emulators
    GameHeuristicRule {
        tokens: &["mario", "luigi", "peach", "yoshi", "toad", "wario"],
        kind: "game", category: "Retro & Emulation", archetype: "Mushroom Kingdom Fire Red & Starman Gold",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        base_hues: [0.99, 0.36, 0.14, 0.58], base_sats: [0.96, 0.94, 0.96, 0.92], base_vals: [1.00, 0.96, 1.00, 0.98],
        turbulence: 0.68, speed_scale: 1.04, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["pokemon", "pikachu", "charizard", "lugia", "emerald", "firered", "leafgreen", "heartgold", "soulsilver", "platinum"],
        kind: "game", category: "Retro & Emulation", archetype: "Kanto Pokeball Crimson & Electric Aura",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        base_hues: [0.99, 0.14, 0.54, 0.37], base_sats: [0.96, 0.96, 0.92, 0.90], base_vals: [1.00, 1.00, 0.98, 0.96],
        turbulence: 0.60, speed_scale: 0.98, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["sonic", "shadow the hedgehog", "knuckles", "tails"],
        kind: "game", category: "Retro & Emulation", archetype: "Green Hill Sapphire & Super Chaos Gold",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        base_hues: [0.61, 0.13, 0.38, 0.99], base_sats: [0.98, 0.96, 0.92, 0.94], base_vals: [1.00, 1.00, 0.96, 0.98],
        turbulence: 0.85, speed_scale: 1.24, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["es-de", "emulationstation"],
        kind: "emulator", category: "Retro & Emulation", archetype: "ES-DE Museum Front-End Neon Indigo & Gold",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        base_hues: [0.54, 0.75, 0.13, 0.92], base_sats: [0.90, 0.88, 0.92, 0.88], base_vals: [0.98, 0.96, 0.98, 0.94],
        turbulence: 0.54, speed_scale: 0.92, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["dolphin", "primehack", "gamecube", "wii", "super smash", "pikmin"],
        kind: "emulator", category: "Retro & Emulation", archetype: "GameCube Indigo & Wii Aero Wave",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ocean_swell",
        base_hues: [0.71, 0.53, 0.13, 0.96], base_sats: [0.90, 0.92, 0.90, 0.88], base_vals: [0.98, 1.00, 0.96, 0.95],
        turbulence: 0.64, speed_scale: 1.00, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["cemu", "ryujinx", "yuzu", "eden", "azahar", "citra", "melonds", "mgba", "nintendo switch", "snes", "famicom", "nes"],
        kind: "emulator", category: "Retro & Emulation", archetype: "Nintendo Joy-Con Neon & Cartridge Flow",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        base_hues: [0.98, 0.52, 0.76, 0.14], base_sats: [0.96, 0.96, 0.88, 0.94], base_vals: [1.00, 1.00, 0.96, 0.98],
        turbulence: 0.68, speed_scale: 1.04, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["pcsx2", "rpcs3", "duckstation", "ppsspp", "vita3k", "shadps4", "ps1", "ps2", "ps3", "psx"],
        kind: "emulator", category: "Retro & Emulation", archetype: "PlayStation DualShock Cobalt & XMB Silk",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        base_hues: [0.62, 0.96, 0.39, 0.80], base_sats: [0.95, 0.92, 0.90, 0.90], base_vals: [1.00, 0.98, 0.94, 0.96],
        turbulence: 0.60, speed_scale: 0.96, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["xemu", "xenia", "xbox"],
        kind: "emulator", category: "Retro & Emulation", archetype: "Xbox Xenon Pulse Emerald & Ring of Light",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        base_hues: [0.34, 0.42, 0.15, 0.54], base_sats: [0.96, 0.90, 0.88, 0.86], base_vals: [1.00, 0.95, 0.96, 0.92],
        turbulence: 0.66, speed_scale: 1.02, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["retroarch", "emudeck", "bigpemu", "supermodel", "mame", "dreamcast", "saturn", "neogeo", "megadrive"],
        kind: "emulator", category: "Retro & Emulation", archetype: "Arcade Cabinet Marquee & Scanline Neon",
        rec_effect: "game_arcade_cabinet", key_profile: "arcade_pad", motion_hint: "neon_stream",
        base_hues: [0.90, 0.51, 0.14, 0.76], base_sats: [0.96, 0.96, 0.96, 0.92], base_vals: [1.00, 1.00, 1.00, 0.96],
        turbulence: 0.72, speed_scale: 1.05, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["dosbox", "scummvm", "pcem", "86box", "monkey island", "keen"],
        kind: "emulator", category: "Retro & Emulation", archetype: "IBM CRT P1 Phosphor & SoundBlaster Gold",
        rec_effect: "game_retro_dos", key_profile: "retro_dos", motion_hint: "phosphor_rain",
        base_hues: [0.33, 0.11, 0.48, 0.50], base_sats: [0.95, 0.96, 0.92, 0.88], base_vals: [1.00, 0.98, 0.95, 0.90],
        turbulence: 0.54, speed_scale: 0.86, primary_morph: EventWaveMorphology::CrossBeam,
    },
    // Desktop Apps
    GameHeuristicRule {
        tokens: &["antigravity"],
        kind: "app", category: "AI & Coding", archetype: "Antigravity Neon Emerald & Orchid Workspace",
        rec_effect: "game_generative", key_profile: "ide_code", motion_hint: "aurora_curtain",
        base_hues: [0.44, 0.76, 0.54, 0.13], base_sats: [0.92, 0.84, 0.94, 0.88], base_vals: [0.98, 0.96, 1.00, 0.94],
        turbulence: 0.46, speed_scale: 0.90, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["visual studio code", "vscode", "code.exe", "cursor", "windsurf", "zed", "sublime", "notepad++", "pycharm", "goland", "intellij", "webstorm"],
        kind: "app", category: "AI & Coding", archetype: "IntelliSense Syntax Cobalt & Bracket Gold",
        rec_effect: "game_generative", key_profile: "ide_code", motion_hint: "ocean_swell",
        base_hues: [0.57, 0.13, 0.48, 0.80], base_sats: [0.94, 0.90, 0.88, 0.86], base_vals: [1.00, 0.96, 0.96, 0.92],
        turbulence: 0.42, speed_scale: 0.88, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["deepseek", "gemini", "stalwart", "hione", "ollama", "claude", "chatgpt"],
        kind: "app", category: "AI & Coding", archetype: "Neural Token Stream & Tally Amber",
        rec_effect: "game_generative", key_profile: "ide_code", motion_hint: "aurora_curtain",
        base_hues: [0.55, 0.09, 0.74, 0.46], base_sats: [0.90, 0.94, 0.88, 0.90], base_vals: [1.00, 1.00, 0.96, 0.95],
        turbulence: 0.50, speed_scale: 0.94, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["windows terminal", "windowsterminal", "powershell", "command prompt", "cmd.exe", "git bash", "wezterm", "alacritty", "kitty", "wsl", "debian", "ubuntu"],
        kind: "app", category: "AI & Coding", archetype: "Shell Matrix Phosphor & Pipeline Cyan",
        rec_effect: "game_generative", key_profile: "terminal_shell", motion_hint: "phosphor_rain",
        base_hues: [0.37, 0.50, 0.12, 0.75], base_sats: [0.95, 0.92, 0.88, 0.84], base_vals: [1.00, 0.98, 0.94, 0.88],
        turbulence: 0.54, speed_scale: 0.96, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["brave", "google chrome", "chrome", "microsoft edge", "msedge", "firefox", "zen browser", "waterfox", "opera", "vivaldi"],
        kind: "app", category: "Browser & Web", archetype: "Web Viewport Neon Spectrum",
        rec_effect: "game_generative", key_profile: "browser_nav", motion_hint: "ocean_swell",
        base_hues: [0.06, 0.58, 0.84, 0.38], base_sats: [0.92, 0.90, 0.88, 0.90], base_vals: [1.00, 0.98, 0.95, 0.96],
        turbulence: 0.45, speed_scale: 0.90, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["orcaslicer", "creality print", "crealityprint", "prusaslicer", "bambu studio", "cura", "qgis", "arcgis", "librecad", "blender", "autocad", "freecad", "fusion", "figma"],
        kind: "app", category: "CAD, GIS & 3D Print", archetype: "XYZ Axis Precision & Thermal Wireframe",
        rec_effect: "game_generative", key_profile: "cad_3d_gis", motion_hint: "tactical_scan",
        base_hues: [0.54, 0.06, 0.36, 0.83], base_sats: [0.90, 0.94, 0.88, 0.88], base_vals: [0.98, 1.00, 0.94, 0.94],
        turbulence: 0.48, speed_scale: 0.90, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["spotify", "tidal", "apple music", "foobar", "musicbee"],
        kind: "app", category: "Creative & Media", archetype: "Spotify Emerald Soundstage & Vinyl Glow",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "ocean_swell",
        base_hues: [0.39, 0.49, 0.82, 0.12], base_sats: [0.94, 0.90, 0.88, 0.85], base_vals: [0.98, 0.96, 0.92, 0.94],
        turbulence: 0.60, speed_scale: 1.02, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["discord", "microsoft teams", "msteams", "slack", "signal", "telegram", "whatsapp", "zoom"],
        kind: "app", category: "Comms & Social", archetype: "Comms Blurple Voice & Signal Beacon",
        rec_effect: "game_generative", key_profile: "comms_chat", motion_hint: "ocean_swell",
        base_hues: [0.65, 0.41, 0.58, 0.88], base_sats: [0.88, 0.90, 0.86, 0.86], base_vals: [0.98, 0.96, 0.96, 0.94],
        turbulence: 0.44, speed_scale: 0.92, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["wifiman", "wireguard", "rustdesk", "splitguard", "falcon", "kestrel", "beaconfix", "nexar", "hwinfo", "task manager", "cpu-z", "gpu-z"],
        kind: "app", category: "System & Hardware", archetype: "NOC Mesh Cipher & Thermal Oscilloscope",
        rec_effect: "game_generative", key_profile: "system_ops", motion_hint: "tactical_scan",
        base_hues: [0.53, 0.42, 0.08, 0.68], base_sats: [0.94, 0.88, 0.92, 0.88], base_vals: [1.00, 0.96, 0.96, 0.92],
        turbulence: 0.48, speed_scale: 0.96, primary_morph: EventWaveMorphology::DiamondShock,
    },
];

pub fn contains_word_token(hay: &str, tok: &str) -> bool {
    if tok.is_empty() {
        return false;
    }
    let is_short_alpha = tok.len() <= 5
        && tok
            .chars()
            .all(|r| r.is_ascii_lowercase() || r.is_ascii_digit());
    if !is_short_alpha {
        return hay.contains(tok);
    }
    let is_alnum = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    let bytes = hay.as_bytes();
    let mut offset = 0usize;
    while let Some(pos) = hay[offset..].find(tok) {
        let abs = offset + pos;
        let left_ok = abs == 0 || !is_alnum(bytes[abs - 1]);
        let right = abs + tok.len();
        let right_ok = right >= bytes.len() || !is_alnum(bytes[right]);
        if left_ok && right_ok {
            return true;
        }
        offset = abs + 1;
    }
    false
}

fn infer_fallback(lower: &str, platform: &str, kind: &str, category: &str, seed: u64) -> (String, String, String, String, String, [f64; 4], f64, f64, EventWaveMorphology) {
    let h0 = seed_float01(seed, "base_hue");
    let morphs = [
        EventWaveMorphology::RadialRing,
        EventWaveMorphology::SpiralVortex,
        EventWaveMorphology::DiamondShock,
        EventWaveMorphology::CrossBeam,
        EventWaveMorphology::BowWake,
    ];
    let morph = morphs[(split_mix64(seed ^ 0xA5A5A5A5) % morphs.len() as u64) as usize];

    let mut rec_kind = if !kind.is_empty() {
        kind.to_string()
    } else if matches!(platform, "app" | "uwp" | "start_menu" | "registry" | "pwa") {
        "app".to_string()
    } else if matches!(platform, "emulator" | "retroarch" | "dosbox" | "scummvm") {
        "emulator".to_string()
    } else {
        "game".to_string()
    };

    let mut rec_cat = category.to_string();
    let mut key_prof = "fps_wasd".to_string();
    let mut motion = "ocean_swell".to_string();
    let mut arch = "Procedural Kinetic Wave".to_string();

    if contains_word_token(lower, "slicer") || contains_word_token(lower, "cad") || contains_word_token(lower, "3d") || contains_word_token(lower, "gis") {
        rec_kind = "app".to_string();
        if rec_cat.is_empty() { rec_cat = "CAD, GIS & 3D Print".to_string(); }
        key_prof = "cad_3d_gis".to_string();
        motion = "tactical_scan".to_string();
        arch = "Precision Spatial Wireframe".to_string();
    } else if contains_word_token(lower, "code") || contains_word_token(lower, "studio") || contains_word_token(lower, "dev") || contains_word_token(lower, "git") || contains_word_token(lower, "shell") {
        rec_kind = "app".to_string();
        if rec_cat.is_empty() { rec_cat = "AI & Coding".to_string(); }
        key_prof = "ide_code".to_string();
        motion = "phosphor_rain".to_string();
        arch = "Developer Syntax Flux".to_string();
    } else if lower.contains("browser") || lower.contains("web") {
        rec_kind = "app".to_string();
        if rec_cat.is_empty() { rec_cat = "Browser & Web".to_string(); }
        key_prof = "browser_nav".to_string();
        arch = "Web Viewport Current".to_string();
    } else if lower.contains("sim") || lower.contains("racing") || lower.contains("rally") || lower.contains("drift") {
        if rec_cat.is_empty() { rec_cat = "Racing & Sim".to_string(); }
        key_prof = "racing_sim".to_string();
        motion = "neon_stream".to_string();
        arch = "Aerodynamic Velocity Wake".to_string();
    } else if lower.contains("rpg") || lower.contains("quest") || lower.contains("fantasy") || lower.contains("magic") || lower.contains("dragon") {
        if rec_cat.is_empty() { rec_cat = "RPG & Fantasy".to_string(); }
        key_prof = "rpg_spellbar".to_string();
        motion = "aurora_curtain".to_string();
        arch = "Arcane Sigil Resonance".to_string();
    } else if rec_kind == "emulator" {
        if rec_cat.is_empty() { rec_cat = "Retro & Emulation".to_string(); }
        key_prof = "arcade_pad".to_string();
        motion = "neon_stream".to_string();
        arch = "16-Bit Arcade Vector Wave".to_string();
    } else if rec_kind == "app" {
        if rec_cat.is_empty() { rec_cat = "Office & Productivity".to_string(); }
        key_prof = "productivity".to_string();
        arch = "App Focus Harmonic Wave".to_string();
    } else if rec_cat.is_empty() {
        rec_cat = "Indie & Sandbox".to_string();
    }

    const PHI: f64 = 0.61803398875;
    let h1 = (h0 + 0.382 + seed_float01(seed, "h1_jitter") * 0.08) % 1.0;
    let h2 = (h0 + PHI + seed_float01(seed, "h2_jitter") * 0.08) % 1.0;
    let h3 = (h0 + 0.25 + seed_float01(seed, "h3_jitter") * 0.10) % 1.0;
    let turb = 0.55 + seed_float01(seed, "turb") * 0.32;
    let spd = 0.88 + seed_float01(seed, "spd") * 0.28;

    (rec_kind, rec_cat, arch, key_prof, motion, [h0, h1, h2, h3], turb, spd, morph)
}

pub fn synthesize_game_theme(game_id: &str, game_name: &str, platform: &str) -> GameGenerativeTheme {
    synthesize_context_theme(game_id, game_name, platform, "", "")
}

pub fn synthesize_context_theme(
    game_id: &str,
    game_name: &str,
    platform: &str,
    kind: &str,
    category: &str,
) -> GameGenerativeTheme {
    let seed = fnv_seed64(&[game_id, game_name, platform]);
    let lower = format!("{game_id} {game_name} {platform}").to_lowercase();

    let (r_kind, r_cat, r_arch, r_rec, r_kprof, r_motion, hues, sats, vals, turb, spd_scale, primary_morph) =
        if let Some(rule) = BESPOKE_TABLE.iter().find(|r| r.tokens.iter().any(|t| contains_word_token(&lower, t))) {
            let k = if !kind.is_empty() && (rule.kind.is_empty() || rule.kind == "app") && kind == "emulator" {
                kind.to_string()
            } else {
                rule.kind.to_string()
            };
            let cat = if !category.is_empty() && rule.category.is_empty() {
                category.to_string()
            } else {
                rule.category.to_string()
            };
            (
                k, cat, rule.archetype.to_string(), rule.rec_effect.to_string(),
                rule.key_profile.to_string(), rule.motion_hint.to_string(),
                rule.base_hues, rule.base_sats, rule.base_vals,
                rule.turbulence, rule.speed_scale, rule.primary_morph,
            )
        } else {
            let (k, cat, arch, kprof, motion, hs, tb, sp, pm) =
                infer_fallback(&lower, platform, kind, category, seed);
            (
                k, cat, arch, "game_generative".to_string(),
                kprof, motion, hs, [0.90, 0.88, 0.92, 0.86], [0.98, 0.95, 0.98, 0.92],
                tb, sp, pm,
            )
        };

    let mut amb_col = [Color::BLACK; 4];
    let mut amb_hex: [String; 4] = Default::default();
    let mut tuned_hues = [0.0f64; 4];
    for i in 0..4 {
        let jitter = if game_id == "default" {
            0.0
        } else {
            (seed_float01(seed, &format!("hue_tune_{i}")) - 0.5) * 0.042
        };
        let h = (hues[i] + jitter + 1.0) % 1.0;
        tuned_hues[i] = h;
        let c = Color::from_hsv_unit(h, sats[i], vals[i]);
        amb_col[i] = c;
        amb_hex[i] = c.to_hash_hex();
    }

    let events: &[(&str, usize, f64, EventWaveMorphology, f64, f64)] = &[
        ("A", 0, 0.00, primary_morph, 20.5, 3.2),
        ("B", 1, 0.04, EventWaveMorphology::DiamondShock, 22.0, 2.9),
        ("X", 2, -0.04, EventWaveMorphology::SpiralVortex, 21.0, 3.4),
        ("Y", 3, 0.07, EventWaveMorphology::CrossBeam, 23.0, 3.1),
        ("LB", 0, -0.08, EventWaveMorphology::BowWake, 24.0, 3.8),
        ("RB", 1, 0.08, EventWaveMorphology::BowWake, 24.0, 3.8),
        ("LT", 2, 0.05, EventWaveMorphology::TidalBore, 25.5, 4.3),
        ("RT", 3, -0.05, EventWaveMorphology::TidalBore, 25.5, 4.3),
        ("LStick", 0, 0.02, EventWaveMorphology::BowWake, 19.5, 3.6),
        ("RStick", 1, -0.02, EventWaveMorphology::BowWake, 19.5, 3.6),
        ("L3", 2, 0.11, EventWaveMorphology::SpiralVortex, 22.5, 2.8),
        ("R3", 3, -0.11, EventWaveMorphology::SpiralVortex, 22.5, 2.8),
        ("DPad-Up", 0, 0.06, EventWaveMorphology::BowWake, 21.5, 3.0),
        ("DPad-Down", 0, -0.06, EventWaveMorphology::BowWake, 21.5, 3.0),
        ("DPad-Left", 2, 0.06, EventWaveMorphology::BowWake, 21.5, 3.0),
        ("DPad-Right", 2, -0.06, EventWaveMorphology::BowWake, 21.5, 3.0),
        ("Start", 1, 0.14, EventWaveMorphology::RadialRing, 24.0, 3.6),
        ("Select", 3, -0.14, EventWaveMorphology::RadialRing, 24.0, 3.6),
        ("Home", 0, 0.20, EventWaveMorphology::CrossBeam, 26.0, 4.0),
    ];

    let mut ev_map = HashMap::with_capacity(events.len());
    for &(ev_name, anchor_idx, hue_off, morph, base_spd, base_wl) in events {
        let ev_seed = fnv_seed64(&[game_id, game_name, ev_name]);
        let ev_jitter = (seed_float01(ev_seed, "ev_hue") - 0.5) * 0.07;
        let crest_hue = (tuned_hues[anchor_idx] + hue_off + ev_jitter + 1.0) % 1.0;
        let mut wake_shift = 0.11 + seed_float01(ev_seed, "ev_wake") * 0.14;
        if (ev_seed & 1) == 1 {
            wake_shift = -wake_shift;
        }
        let wake_hue = (crest_hue + wake_shift + 1.0) % 1.0;
        let crest = Color::from_hsv_unit(crest_hue, 0.92, 1.0);
        let wake = Color::from_hsv_unit(wake_hue, 0.90, 0.92);

        ev_map.insert(
            ev_name.to_string(),
            GameEventSignature {
                event_name: ev_name.to_string(),
                crest_color: crest,
                crest_hex: crest.to_hash_hex(),
                wake_color: wake,
                wake_hex: wake.to_hash_hex(),
                morphology: morph,
                speed: (base_spd + (seed_float01(ev_seed, "ev_spd") - 0.5) * 3.5) * spd_scale,
                wavelength: base_wl + (seed_float01(ev_seed, "ev_wlen") - 0.5) * 0.8,
                width: 2.0 + seed_float01(ev_seed, "ev_width") * 0.9,
                damping: 1.35 + seed_float01(ev_seed, "ev_damp") * 0.40,
            },
        );
    }

    GameGenerativeTheme {
        game_id: game_id.to_string(),
        game_name: game_name.to_string(),
        platform: platform.to_string(),
        kind: r_kind,
        category: r_cat,
        seed,
        archetype: r_arch,
        recommended_effect: if r_rec.is_empty() { "game_generative".to_string() } else { r_rec },
        key_profile: r_kprof,
        motion_hint: r_motion,
        ambient_palette: amb_col,
        ambient_hex: amb_hex,
        wave_turbulence: turb,
        wave_speed_scale: spd_scale,
        event_map: ev_map,
    }
}
