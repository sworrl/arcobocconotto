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
    input_mode: &'static str,
    mechanics_profile: &'static str,
    palette_hex: [&'static str; 4],
    turbulence: f64,
    speed_scale: f64,
    primary_morph: EventWaveMorphology,
}

const BESPOKE_TABLE: &[GameHeuristicRule] = &[
    // --- HIGHEST PRIORITY: STAR WARS: Galactic Racer (steam_4078430) ---
    GameHeuristicRule {
        tokens: &["galactic racer", "swgr", "4078430", "star wars: galactic"],
        kind: "game", category: "Racing & Sim", archetype: "Star Wars Podracing Telemetry",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "podracer",
        palette_hex: ["FF9E1B", "00E5FF", "FF2A4B", "140F2E"],
        turbulence: 0.94, speed_scale: 1.32, primary_morph: EventWaveMorphology::BowWake,
    },
    // --- Racing & Vehicle Sim ---
    GameHeuristicRule {
        tokens: &["forza horizon", "forza motorsport", "1551360"],
        kind: "game", category: "Racing & Sim", archetype: "Horizon Festival Neon & Tachometer",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "sim_racer",
        palette_hex: ["FF007A", "FF6A00", "00E5D0", "160E28"],
        turbulence: 0.88, speed_scale: 1.24, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["assetto corsa", "244210", "iracing", "dirt rally", "f1 "],
        kind: "game", category: "Racing & Sim", archetype: "GT3 Curb Apex & Shift-Light Array",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "sim_racer",
        palette_hex: ["E6192E", "FFAA00", "88A0B8", "10141A"],
        turbulence: 0.82, speed_scale: 1.20, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["beamng", "284160", "euro truck", "american truck"],
        kind: "game", category: "Racing & Sim", archetype: "Soft-Body Chassis & Telemetry Drift",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "sim_racer",
        palette_hex: ["FF6B00", "00D8FF", "2A68C8", "12161E"],
        turbulence: 0.84, speed_scale: 1.18, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["rocket league", "252950"],
        kind: "game", category: "Racing & Sim", archetype: "Supersonic Octane Boost & Stadium Glow",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "arena_racer",
        palette_hex: ["0098FF", "FF7A00", "FFE030", "0E162A"],
        turbulence: 0.92, speed_scale: 1.28, primary_morph: EventWaveMorphology::BowWake,
    },
    // --- Mecha / Souls / Action (Pad-Primary) ---
    GameHeuristicRule {
        tokens: &["armored core", "1888160"],
        kind: "game", category: "FPS & Action", archetype: "Rubicon Coral Resonance & Assault Boost",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "tactical_scan",
        input_mode: "pad", mechanics_profile: "mecha",
        palette_hex: ["FF2244", "FFB800", "8DA4B8", "1A1418"],
        turbulence: 0.90, speed_scale: 1.22, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["elden ring", "1245620"],
        kind: "game", category: "RPG & Fantasy", archetype: "Erdtree Grace & Golden Order",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ember_hearth",
        input_mode: "pad", mechanics_profile: "souls_action",
        palette_hex: ["F2B830", "C97A16", "2CA6FF", "181410"],
        turbulence: 0.68, speed_scale: 0.90, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["dark souls", "374320", "sekiro", "bloodborne", "lies of p"],
        kind: "game", category: "RPG & Fantasy", archetype: "First Flame Cinder & Ash Ember",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ember_hearth",
        input_mode: "pad", mechanics_profile: "souls_action",
        palette_hex: ["FF5A14", "E8A838", "788494", "181014"],
        turbulence: 0.66, speed_scale: 0.88, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["hades", "1145360"],
        kind: "game", category: "RPG & Fantasy", archetype: "Underworld Blood-Boon & Dash Surge",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ember_hearth",
        input_mode: "pad", mechanics_profile: "souls_action",
        palette_hex: ["FF1E38", "FFC820", "28E898", "1C0A1E"],
        turbulence: 0.86, speed_scale: 1.18, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["hollow knight", "367520"],
        kind: "game", category: "Indie & Sandbox", archetype: "Hallownest Soul Vessel & Lifeblood",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        input_mode: "pad", mechanics_profile: "souls_action",
        palette_hex: ["C8E8FF", "3A64D8", "FF7818", "0C1022"],
        turbulence: 0.56, speed_scale: 0.96, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["godzilla", "4251460"],
        kind: "game", category: "FPS & Action", archetype: "Kaiju Atomic Breath & Seismic Tsunami",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ocean_swell",
        input_mode: "pad", mechanics_profile: "souls_action",
        palette_hex: ["00C8FF", "FFD800", "FF2418", "0E1024"],
        turbulence: 0.96, speed_scale: 1.15, primary_morph: EventWaveMorphology::TidalBore,
    },
    // --- Trick / Arcade / Indie ---
    GameHeuristicRule {
        tokens: &["skate.", "3354750"],
        kind: "game", category: "Indie & Sandbox", archetype: "San Van Street Deck & Flick-It Flow",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["FF4E50", "28D8FF", "FFD028", "181A30"],
        turbulence: 0.78, speed_scale: 1.12, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["katamari", "1880620"],
        kind: "game", category: "Indie & Sandbox", archetype: "Cosmic Prince Roll & Rainbow Clutter",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["38E048", "FF3898", "FFE020", "2088FF"],
        turbulence: 0.80, speed_scale: 1.10, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["i am bread", "327890"],
        kind: "game", category: "Indie & Sandbox", archetype: "Kitchen Toaster Glow & Buttered Chaos",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ember_hearth",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["FFAE28", "FFF0A8", "E83058", "284A68"],
        turbulence: 0.62, speed_scale: 0.94, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["rob run", "4262460"],
        kind: "game", category: "Indie & Sandbox", archetype: "Cyber Heist Laser Sprint",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "trick_arcade",
        palette_hex: ["48FF40", "00E0FF", "FF6A00", "101424"],
        turbulence: 0.86, speed_scale: 1.20, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["node: protocol", "4754280"],
        kind: "game", category: "Indie & Sandbox", archetype: "Signal Grid Intrusion & Packet Pulse",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "phosphor_rain",
        input_mode: "hybrid", mechanics_profile: "trick_arcade",
        palette_hex: ["00F0FF", "28FF78", "FF2068", "0A141C"],
        turbulence: 0.74, speed_scale: 1.12, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["mycelarium", "5181520"],
        kind: "game", category: "Indie & Sandbox", archetype: "Bioluminescent Spore Network",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "aurora_curtain",
        input_mode: "kbm", mechanics_profile: "trick_arcade",
        palette_hex: ["00F0B8", "A840FF", "38D868", "141A18"],
        turbulence: 0.56, speed_scale: 0.92, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["one more lawn", "5378110"],
        kind: "game", category: "Indie & Sandbox", archetype: "Turbo Mower Turf & Sunlit Stripe",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "trick_arcade",
        palette_hex: ["38E848", "FF3028", "FFD828", "28B8FF"],
        turbulence: 0.64, speed_scale: 1.00, primary_morph: EventWaveMorphology::BowWake,
    },
    // --- FPS Tactical & Arena ---
    GameHeuristicRule {
        tokens: &["counter-strike", "cs2", "730"],
        kind: "game", category: "FPS & Action", archetype: "CS2 Bomb-Site Amber & CT Cobalt",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "fps_tactical",
        palette_hex: ["FF9B00", "267BFF", "E0F2FF", "18202C"],
        turbulence: 0.88, speed_scale: 1.24, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["bodycam", "2406770"],
        kind: "game", category: "FPS & Action", archetype: "Night-Vision Bodycam Phosphor & Strobe",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "fps_tactical",
        palette_hex: ["32E875", "FFB84D", "1E6FFF", "0B1210"],
        turbulence: 0.90, speed_scale: 1.22, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["starship troopers", "1268750"],
        kind: "game", category: "FPS & Action", archetype: "Mobile Infantry Tracer & Arachnid Acid",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "fps_tactical",
        palette_hex: ["FFA818", "68FF28", "FF3818", "1A1410"],
        turbulence: 0.92, speed_scale: 1.20, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["max payne 3", "204100"],
        kind: "game", category: "FPS & Action", archetype: "Sao Paulo Bullet-Time & Glitch Amber",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "fps_tactical",
        palette_hex: ["D81828", "E89A30", "30B8E8", "141018"],
        turbulence: 0.80, speed_scale: 0.88, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["max payne", "12140", "12150"],
        kind: "game", category: "FPS & Action", archetype: "Neo-Noir Bullet-Time & Muzzle Wake",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "neon_stream",
        input_mode: "kbm", mechanics_profile: "fps_tactical",
        palette_hex: ["D81828", "E89A30", "30B8E8", "141018"],
        turbulence: 0.78, speed_scale: 0.85, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["valorant", "rainbow six", "escape from tarkov", "ready or not"],
        kind: "game", category: "FPS & Action", archetype: "Ballistic Shockfront & Sonar Sweep",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "fps_tactical",
        palette_hex: ["FF4655", "00E5FF", "E0F2FF", "141C2A"],
        turbulence: 0.88, speed_scale: 1.22, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["doom eternal", "782330"],
        kind: "game", category: "FPS & Action", archetype: "Slayer Argent Hellfire & Crucible",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "ember_hearth",
        input_mode: "hybrid", mechanics_profile: "fps_arena",
        palette_hex: ["FF2200", "FF7A00", "48A832", "1A0808"],
        turbulence: 0.96, speed_scale: 1.28, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["doom", "heretic", "hexen", "quak", "ultrakill"],
        kind: "game", category: "FPS & Action", archetype: "Argent Hellfire & BFG Plasma Shock",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "ember_hearth",
        input_mode: "kbm", mechanics_profile: "fps_arena",
        palette_hex: ["FF2200", "FF7A00", "48A832", "1A0808"],
        turbulence: 0.94, speed_scale: 1.24, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["helldivers", "553850"],
        kind: "game", category: "FPS & Action", archetype: "Super Earth Stratagem & Orbital Beacon",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "hybrid", mechanics_profile: "fps_arena",
        palette_hex: ["FFE000", "00B8FF", "FF2A18", "16161C"],
        turbulence: 0.90, speed_scale: 1.22, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["deep rock", "548430"],
        kind: "game", category: "FPS & Action", archetype: "Hoxxes Flare Gold & Nitra Veins",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "ember_hearth",
        input_mode: "hybrid", mechanics_profile: "fps_arena",
        palette_hex: ["FFB800", "00D8FF", "FF3030", "141022"],
        turbulence: 0.86, speed_scale: 1.16, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["black mesa", "362890"],
        kind: "game", category: "FPS & Action", archetype: "Xen Resonance Cascade & HEV Pulse",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "fps_arena",
        palette_hex: ["FF7A00", "00E8C6", "FFD000", "161210"],
        turbulence: 0.85, speed_scale: 1.12, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["half-life", "halflife"],
        kind: "game", category: "FPS & Action", archetype: "City 17 Gravity Gun & Combine Cyan",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "fps_arena",
        palette_hex: ["FF7800", "00D8FF", "5A748C", "12161E"],
        turbulence: 0.82, speed_scale: 1.10, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["portal 2", "portal"],
        kind: "game", category: "FPS & Action", archetype: "Aperture Dual-Portal Continuum",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "neon_stream",
        input_mode: "kbm", mechanics_profile: "fps_arena",
        palette_hex: ["00A8FF", "FF7A00", "E6F2FF", "161E28"],
        turbulence: 0.65, speed_scale: 1.05, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["fortnite", "apex legends", "overwatch", "halo"],
        kind: "game", category: "FPS & Action", archetype: "Drop-Pod Orbital Telemetry & Shield Pulse",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "hybrid", mechanics_profile: "fps_arena",
        palette_hex: ["00D4FF", "FF4E50", "FFE030", "161828"],
        turbulence: 0.88, speed_scale: 1.20, primary_morph: EventWaveMorphology::DiamondShock,
    },
    // --- Open World / Action RPG (Hybrid) ---
    GameHeuristicRule {
        tokens: &["cyberpunk", "1091500", "redlauncher", "ghostrunner", "deus ex", "system shock"],
        kind: "game", category: "RPG & Fantasy", archetype: "Night City Cyberdeck & Blackwall",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FCE803", "00F0FF", "FF007F", "140A24"],
        turbulence: 0.84, speed_scale: 1.14, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["grand theft auto iv", "gtaiv", "12210"],
        kind: "game", category: "FPS & Action", archetype: "Liberty City Rain & Amber Streetlight",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "ocean_swell",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["E09828", "546878", "E02838", "14181E"],
        turbulence: 0.70, speed_scale: 1.00, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["grand theft auto", "gta ", "gtav", "271590"],
        kind: "game", category: "FPS & Action", archetype: "Los Santos Sunset & Siren Wake",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FF2A9D", "FF8A1E", "00D4FF", "16102A"],
        turbulence: 0.78, speed_scale: 1.10, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["red dead", "1174180"],
        kind: "game", category: "FPS & Action", archetype: "Frontier Campfire & Dead Eye Crimson",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "ember_hearth",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["D82018", "F08A20", "FFC448", "1E1010"],
        turbulence: 0.66, speed_scale: 0.94, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["witcher", "292030"],
        kind: "game", category: "RPG & Fantasy", archetype: "Kaer Morhen Signs & Silver Alchemy",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "ember_hearth",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FF5A18", "FFC828", "5888FF", "181216"],
        turbulence: 0.74, speed_scale: 1.00, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["skyrim", "489830"],
        kind: "game", category: "RPG & Fantasy", archetype: "Throat of the World Aurora & Thu'um",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "aurora_curtain",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["58C8FF", "FF8820", "48E8B8", "101828"],
        turbulence: 0.65, speed_scale: 0.94, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["oblivion", "22330", "morrowind", "elder scrolls"],
        kind: "game", category: "RPG & Fantasy", archetype: "Ayleid Welkynd & Oblivion Gate",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "ember_hearth",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FF5218", "F0B838", "3898FF", "1A1410"],
        turbulence: 0.68, speed_scale: 0.96, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["fallout: new vegas", "new vegas", "22380"],
        kind: "game", category: "RPG & Fantasy", archetype: "Mojave Amber Pip-Boy & Strip Neon",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "phosphor_rain",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FFB820", "FF6A00", "28D8E8", "1C140A"],
        turbulence: 0.70, speed_scale: 0.98, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["creation kit", "1946160"],
        kind: "game", category: "Strategy & Builder", archetype: "Commonwealth Modding Viewport & CRT",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "phosphor_rain",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["28FF68", "1878E8", "FFD200", "0C1A12"],
        turbulence: 0.48, speed_scale: 0.88, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["fallout", "377160"],
        kind: "game", category: "RPG & Fantasy", archetype: "Pip-Boy CRT Phosphor & Nuka Quantum",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "phosphor_rain",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["28FF68", "1878E8", "FFD200", "0C1A12"],
        turbulence: 0.72, speed_scale: 1.00, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["dead rising", "2527390"],
        kind: "game", category: "FPS & Action", archetype: "Willamette Mall Neon & Horde Crimson",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FFD000", "E01828", "48E5FF", "2A1230"],
        turbulence: 0.84, speed_scale: 1.12, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["control resonant", "3669870", "control.exe", "alan wake"],
        kind: "game", category: "FPS & Action", archetype: "Oldest House Astral Pyramid & Hiss",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "tactical_scan",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FF1828", "F0E8D8", "586678", "140A0E"],
        turbulence: 0.76, speed_scale: 1.02, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["subnautica", "264710"],
        kind: "game", category: "Survival & Horror", archetype: "Planet 4546B Bioluminescence & Sonar",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "ocean_swell",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["00E8FF", "18E898", "FFD020", "061628"],
        turbulence: 0.62, speed_scale: 0.90, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["scum ", "(scum)", "scum.exe", "513710", "dayz", "rust", "7 days to die", "green hell", "sons of the forest"],
        kind: "game", category: "Survival & Horror", archetype: "BCU Survival Flare & Perimeter Scan",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "ocean_swell",
        input_mode: "hybrid", mechanics_profile: "open_world_hybrid",
        palette_hex: ["FF6818", "38D868", "D82020", "141814"],
        turbulence: 0.64, speed_scale: 0.92, primary_morph: EventWaveMorphology::RadialRing,
    },
    // --- Space & Flight Sims ---
    GameHeuristicRule {
        tokens: &["starfield", "1716740"],
        kind: "game", category: "RPG & Fantasy", archetype: "Constellation Horizon & Grav-Jump Pulse",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "aurora_curtain",
        input_mode: "hybrid", mechanics_profile: "space_flight",
        palette_hex: ["E84828", "FFB828", "2878E8", "0C1224"],
        turbulence: 0.68, speed_scale: 1.00, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["no man's sky", "no mans sky", "275850"],
        kind: "game", category: "Indie & Sandbox", archetype: "Atlas Pulse Drive & Prism Atmosphere",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "aurora_curtain",
        input_mode: "hybrid", mechanics_profile: "space_flight",
        palette_hex: ["FF2838", "00E8C8", "D828FF", "101028"],
        turbulence: 0.72, speed_scale: 1.06, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["elite dangerous", "359320"],
        kind: "game", category: "Racing & Sim", archetype: "Frame-Shift Cockpit Orange & Starlight",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "tactical_scan",
        input_mode: "hybrid", mechanics_profile: "space_flight",
        palette_hex: ["FF6A00", "00D8FF", "7A38FF", "080C18"],
        turbulence: 0.70, speed_scale: 1.04, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["flight simulator", "msfs", "1250410"],
        kind: "game", category: "Racing & Sim", archetype: "Glass Cockpit PFD & Stratosphere Sky",
        rec_effect: "game_generative", key_profile: "racing_sim", motion_hint: "ocean_swell",
        input_mode: "hybrid", mechanics_profile: "space_flight",
        palette_hex: ["28A8FF", "00E8C8", "FFB238", "0C1A32"],
        turbulence: 0.44, speed_scale: 0.86, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["star trek online", "9900"],
        kind: "game", category: "RPG & Fantasy", archetype: "LCARS Tactical Bridge & Warp Nacelle",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "space_flight",
        palette_hex: ["FFAA28", "28A8FF", "FF3038", "0C1428"],
        turbulence: 0.62, speed_scale: 0.98, primary_morph: EventWaveMorphology::CrossBeam,
    },
    // --- Builder / Tactical / Strategy (KBM-Primary) ---
    GameHeuristicRule {
        tokens: &["baldur", "bg3", "1086940", "divinity: original sin", "pillars of eternity", "pathfinder"],
        kind: "game", category: "RPG & Fantasy", archetype: "Astral Arcane & Eldritch Weave",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "aurora_curtain",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["9A4DFF", "FFB830", "C81E32", "18122E"],
        turbulence: 0.62, speed_scale: 0.92, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["factorio", "427520"],
        kind: "game", category: "Strategy & Builder", archetype: "Belt Logistics Amber & Science Cyan",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["FF8800", "00C8E6", "58FF28", "1C1814"],
        turbulence: 0.64, speed_scale: 1.02, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["satisfactory", "526870"],
        kind: "game", category: "Strategy & Builder", archetype: "FICSIT Industrial Orange & Conveyor",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "tactical_scan",
        input_mode: "hybrid", mechanics_profile: "builder_tactical",
        palette_hex: ["FF7810", "00D4E8", "28D890", "161820"],
        turbulence: 0.66, speed_scale: 1.04, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["cities: skylines", "cities skylines", "255710"],
        kind: "game", category: "Strategy & Builder", archetype: "Skyline Transit Cyan & Zoning Glow",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["00A8FF", "2EE585", "FFC233", "101C30"],
        turbulence: 0.46, speed_scale: 0.88, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["zomboid", "108600"],
        kind: "game", category: "Survival & Horror", archetype: "Knox Event Forest & Panic Heartbeat",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ember_hearth",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["C82028", "E8B030", "4A6852", "101412"],
        turbulence: 0.58, speed_scale: 0.88, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["rollercoaster", "285310", "285330", "openrct2"],
        kind: "game", category: "Strategy & Builder", archetype: "Midway Carousel & Track Neon",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["FF3038", "18A8FF", "FFD228", "28D868"],
        turbulence: 0.52, speed_scale: 0.94, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["risk: global", "1128810"],
        kind: "game", category: "Strategy & Builder", archetype: "War-Room Frontline & Dice Volley",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["E82828", "FFB820", "2078E8", "1E1C22"],
        turbulence: 0.56, speed_scale: 0.92, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["underworld idle", "1540960"],
        kind: "game", category: "Strategy & Builder", archetype: "Dungeon Soul-Gem & Gold Yield",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ember_hearth",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["9838FF", "FFC828", "E83030", "141020"],
        turbulence: 0.46, speed_scale: 0.86, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["red alert", "command & conquer", "command and conquer", "cnc4", "tiberian", "starcraft", "warcraft", "age of empires", "civilization", "stellaris", "total war", "openttd"],
        kind: "game", category: "Strategy & Builder", archetype: "Tactical Prism Command & Radar Sweep",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["FF2244", "00C8FF", "FFC828", "141828"],
        turbulence: 0.74, speed_scale: 1.06, primary_morph: EventWaveMorphology::CrossBeam,
    },
    // --- Chill / Card / Audio / Sandbox ---
    GameHeuristicRule {
        tokens: &["stardew valley", "413150"],
        kind: "game", category: "Indie & Sandbox", archetype: "Pelican Town Daylight & Harvest Gold",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "aurora_curtain",
        input_mode: "hybrid", mechanics_profile: "chill_audio_table",
        palette_hex: ["58D848", "FFC830", "48B8FF", "E87828"],
        turbulence: 0.40, speed_scale: 0.84, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["terraria", "105600"],
        kind: "game", category: "Indie & Sandbox", archetype: "Biome Canopy & Crystal Cavern",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "aurora_curtain",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["30D858", "38D8FF", "FF4828", "2888FF"],
        turbulence: 0.56, speed_scale: 0.94, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["townscaper", "1291340", "tiny glade"],
        kind: "game", category: "Indie & Sandbox", archetype: "Coastal Plaster & Harbor Breeze",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["FF8A68", "48D8C8", "FFE8A0", "2878A8"],
        turbulence: 0.36, speed_scale: 0.78, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["prominence poker", "384180", "poker"],
        kind: "game", category: "Strategy & Builder", archetype: "Velvet Felt Table & Neon Chip Stack",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["18B860", "FFC828", "E02038", "10181C"],
        turbulence: 0.44, speed_scale: 0.86, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["balatro", "slay the spire"],
        kind: "game", category: "Strategy & Builder", archetype: "CRT Joker Swirl & Foil Multiplier",
        rec_effect: "game_generative", key_profile: "rts_grid", motion_hint: "aurora_curtain",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["FF2A5F", "00E5FF", "FFD200", "121830"],
        turbulence: 0.62, speed_scale: 0.96, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["rocksmith", "221680"],
        kind: "game", category: "Music & Rhythm", archetype: "Harmonic Fretboard & Laser Note Highway",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "neon_stream",
        input_mode: "hybrid", mechanics_profile: "chill_audio_table",
        palette_hex: ["FF2838", "FFD200", "00B8FF", "FF7800"],
        turbulence: 0.84, speed_scale: 1.15, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["projectm", "1358800"],
        kind: "game", category: "Music & Rhythm", archetype: "MilkDrop Reactive Waveform Nebula",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "aurora_curtain",
        input_mode: "hybrid", mechanics_profile: "chill_audio_table",
        palette_hex: ["00F0FF", "FF00AA", "9820FF", "FFE020"],
        turbulence: 0.88, speed_scale: 1.18, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["the polynomial", "67000"],
        kind: "game", category: "Music & Rhythm", archetype: "Fractal Audio Tunnel & Neon Harmonics",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "neon_stream",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["FF20B8", "00F0FF", "FFE030", "1C0A34"],
        turbulence: 0.86, speed_scale: 1.16, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["steam 360 video", "613220"],
        kind: "game", category: "Music & Rhythm", archetype: "Cinema Dome Ambient Blue",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["1A9FFF", "2A4890", "C8DCF0", "0C101C"],
        turbulence: 0.34, speed_scale: 0.72, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["minecraft", "valheim", "palworld"],
        kind: "game", category: "Indie & Sandbox", archetype: "Biome Daylight & Redstone Torch",
        rec_effect: "game_generative", key_profile: "fps_wasd", motion_hint: "aurora_curtain",
        input_mode: "hybrid", mechanics_profile: "chill_audio_table",
        palette_hex: ["48D848", "38C8FF", "FF3828", "FFB828"],
        turbulence: 0.55, speed_scale: 0.92, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["clone hero", "osu!", "beat saber", "geometry dash", "miku"],
        kind: "game", category: "Music & Rhythm", archetype: "Harmonic Laser Note Highway",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "neon_stream",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["FF22AA", "00E8FF", "FFE020", "FF3028"],
        turbulence: 0.85, speed_scale: 1.15, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["league of legends", "dota", "world of warcraft", "final fantasy", "diablo", "path of exile"],
        kind: "game", category: "RPG & Fantasy", archetype: "Runeterra Arcane Rift & Mythic Mana",
        rec_effect: "game_generative", key_profile: "rpg_spellbar", motion_hint: "aurora_curtain",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["00B8FF", "FFC233", "9840FF", "FF2038"],
        turbulence: 0.76, speed_scale: 1.08, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["ship of harkinian", "zelda", "hyrule", "ocarina"],
        kind: "game", category: "RPG & Fantasy", archetype: "Hyrule Kokiri Emerald & Triforce Gold",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        input_mode: "pad", mechanics_profile: "souls_action",
        palette_hex: ["2EE860", "FFD820", "00C8FF", "8C48FF"],
        turbulence: 0.62, speed_scale: 0.96, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    // --- Retro / Emulators ---
    GameHeuristicRule {
        tokens: &["mario", "luigi", "peach", "yoshi", "toad", "wario"],
        kind: "game", category: "Retro & Emulation", archetype: "Mushroom Kingdom Fire Red & Starman Gold",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["FF2230", "38E048", "FFE020", "2868FF"],
        turbulence: 0.68, speed_scale: 1.04, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["pokemon", "pikachu", "charizard", "lugia", "emerald", "firered", "leafgreen", "heartgold", "soulsilver", "platinum"],
        kind: "game", category: "Retro & Emulation", archetype: "Kanto Pokeball Crimson & Electric Aura",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        input_mode: "pad", mechanics_profile: "chill_audio_table",
        palette_hex: ["FF2230", "FFE020", "00C8FF", "30E078"],
        turbulence: 0.60, speed_scale: 0.98, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["sonic", "shadow the hedgehog", "knuckles", "tails"],
        kind: "game", category: "Retro & Emulation", archetype: "Green Hill Sapphire & Super Chaos Gold",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "arena_racer",
        palette_hex: ["1A6BFF", "FFE020", "28E068", "FF2238"],
        turbulence: 0.85, speed_scale: 1.24, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["es-de", "emulationstation"],
        kind: "emulator", category: "Retro & Emulation", archetype: "ES-DE Museum Front-End Neon Indigo & Gold",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["00B8FF", "8A38FF", "FFD228", "FF2A98"],
        turbulence: 0.54, speed_scale: 0.92, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["dolphin", "primehack", "gamecube", "wii", "super smash", "pikmin"],
        kind: "emulator", category: "Retro & Emulation", archetype: "GameCube Indigo & Wii Aero Wave",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "ocean_swell",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["6A4DFF", "00D4FF", "FFD228", "FF2858"],
        turbulence: 0.64, speed_scale: 1.00, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["cemu", "ryujinx", "yuzu", "eden", "azahar", "citra", "melonds", "mgba", "nintendo switch", "snes", "famicom", "nes"],
        kind: "emulator", category: "Retro & Emulation", archetype: "Nintendo Joy-Con Neon & Cartridge Flow",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["FF2850", "00D8FF", "9848FF", "FFE020"],
        turbulence: 0.68, speed_scale: 1.04, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["pcsx2", "rpcs3", "duckstation", "ppsspp", "vita3k", "shadps4", "ps1", "ps2", "ps3", "psx"],
        kind: "emulator", category: "Retro & Emulation", archetype: "PlayStation DualShock Cobalt & XMB Silk",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "aurora_curtain",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["2858FF", "FF2878", "28E888", "9848FF"],
        turbulence: 0.60, speed_scale: 0.96, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["xemu", "xenia", "xbox"],
        kind: "emulator", category: "Retro & Emulation", archetype: "Xbox Xenon Pulse Emerald & Ring of Light",
        rec_effect: "game_generative", key_profile: "arcade_pad", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["18E830", "68FF50", "D8F020", "00C8FF"],
        turbulence: 0.66, speed_scale: 1.02, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["retroarch", "emudeck", "bigpemu", "supermodel", "mame", "dreamcast", "saturn", "neogeo", "megadrive"],
        kind: "emulator", category: "Retro & Emulation", archetype: "Arcade Cabinet Marquee & Scanline Neon",
        rec_effect: "game_arcade_cabinet", key_profile: "arcade_pad", motion_hint: "neon_stream",
        input_mode: "pad", mechanics_profile: "trick_arcade",
        palette_hex: ["FF18A8", "00E8FF", "FFE020", "8A38FF"],
        turbulence: 0.72, speed_scale: 1.05, primary_morph: EventWaveMorphology::DiamondShock,
    },
    GameHeuristicRule {
        tokens: &["dosbox", "scummvm", "pcem", "86box", "monkey island", "keen"],
        kind: "emulator", category: "Retro & Emulation", archetype: "IBM CRT P1 Phosphor & SoundBlaster Gold",
        rec_effect: "game_retro_dos", key_profile: "retro_dos", motion_hint: "phosphor_rain",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["20FF30", "FFB020", "00F0D8", "00D0E8"],
        turbulence: 0.54, speed_scale: 0.86, primary_morph: EventWaveMorphology::CrossBeam,
    },
    // --- Desktop Apps ---
    GameHeuristicRule {
        tokens: &["antigravity"],
        kind: "app", category: "AI & Coding", archetype: "Antigravity Neon Emerald & Orchid Workspace",
        rec_effect: "game_generative", key_profile: "ide_code", motion_hint: "aurora_curtain",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["18F0B8", "A848FF", "00D8FF", "FFD828"],
        turbulence: 0.46, speed_scale: 0.90, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["visual studio code", "vscode", "code.exe", "cursor", "windsurf", "zed", "sublime", "notepad++", "pycharm", "goland", "intellij", "webstorm"],
        kind: "app", category: "AI & Coding", archetype: "IntelliSense Syntax Cobalt & Bracket Gold",
        rec_effect: "game_generative", key_profile: "ide_code", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["1890FF", "FFD028", "00F0D8", "C048FF"],
        turbulence: 0.42, speed_scale: 0.88, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["deepseek", "gemini", "stalwart", "hione", "ollama", "claude", "chatgpt"],
        kind: "app", category: "AI & Coding", archetype: "Neural Token Stream & Tally Amber",
        rec_effect: "game_generative", key_profile: "ide_code", motion_hint: "aurora_curtain",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["18B0FF", "FF8A18", "9048FF", "18E8B8"],
        turbulence: 0.50, speed_scale: 0.94, primary_morph: EventWaveMorphology::SpiralVortex,
    },
    GameHeuristicRule {
        tokens: &["windows terminal", "windowsterminal", "powershell", "command prompt", "cmd.exe", "git bash", "wezterm", "alacritty", "kitty", "wsl", "debian", "ubuntu"],
        kind: "app", category: "AI & Coding", archetype: "Shell Matrix Phosphor & Pipeline Cyan",
        rec_effect: "game_generative", key_profile: "terminal_shell", motion_hint: "phosphor_rain",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["18F060", "00F0E0", "FFD228", "9048FF"],
        turbulence: 0.54, speed_scale: 0.96, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["brave", "google chrome", "chrome", "microsoft edge", "msedge", "firefox", "zen browser", "waterfox", "opera", "vivaldi"],
        kind: "app", category: "Browser & Web", archetype: "Web Viewport Neon Spectrum",
        rec_effect: "game_generative", key_profile: "browser_nav", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["FF6818", "2888FF", "F028C8", "28E868"],
        turbulence: 0.45, speed_scale: 0.90, primary_morph: EventWaveMorphology::BowWake,
    },
    GameHeuristicRule {
        tokens: &["orcaslicer", "creality print", "crealityprint", "prusaslicer", "bambu studio", "cura", "qgis", "arcgis", "librecad", "blender", "autocad", "freecad", "fusion", "figma"],
        kind: "app", category: "CAD, GIS & 3D Print", archetype: "XYZ Axis Precision & Thermal Wireframe",
        rec_effect: "game_generative", key_profile: "cad_3d_gis", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["18C8FF", "FF6818", "38E060", "F028E0"],
        turbulence: 0.48, speed_scale: 0.90, primary_morph: EventWaveMorphology::CrossBeam,
    },
    GameHeuristicRule {
        tokens: &["spotify", "tidal", "apple music", "foobar", "musicbee"],
        kind: "app", category: "Creative & Media", archetype: "Spotify Emerald Soundstage & Vinyl Glow",
        rec_effect: "game_generative", key_profile: "media_music", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["1DB954", "00E8D8", "F028B8", "FFD028"],
        turbulence: 0.60, speed_scale: 1.02, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["discord", "microsoft teams", "msteams", "slack", "signal", "telegram", "whatsapp", "zoom"],
        kind: "app", category: "Comms & Social", archetype: "Comms Blurple Voice & Signal Beacon",
        rec_effect: "game_generative", key_profile: "comms_chat", motion_hint: "ocean_swell",
        input_mode: "kbm", mechanics_profile: "chill_audio_table",
        palette_hex: ["5865F2", "18E8A0", "00C8FF", "FF48B8"],
        turbulence: 0.44, speed_scale: 0.92, primary_morph: EventWaveMorphology::RadialRing,
    },
    GameHeuristicRule {
        tokens: &["wifiman", "wireguard", "rustdesk", "splitguard", "falcon", "kestrel", "beaconfix", "nexar", "hwinfo", "task manager", "cpu-z", "gpu-z"],
        kind: "app", category: "System & Hardware", archetype: "NOC Mesh Cipher & Thermal Oscilloscope",
        rec_effect: "game_generative", key_profile: "system_ops", motion_hint: "tactical_scan",
        input_mode: "kbm", mechanics_profile: "builder_tactical",
        palette_hex: ["00B8FF", "28E898", "FF8A18", "5848FF"],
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

struct FallbackSpec {
    kind: String,
    category: String,
    archetype: String,
    key_profile: String,
    motion_hint: String,
    input_mode: String,
    mechanics_profile: String,
    hues: [f64; 4],
    turbulence: f64,
    speed_scale: f64,
    primary_morph: EventWaveMorphology,
}

fn infer_fallback(lower: &str, platform: &str, kind: &str, category: &str, seed: u64) -> FallbackSpec {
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
    let mut input_mode = "hybrid".to_string();
    let mut mechanics = "open_world_hybrid".to_string();

    if contains_word_token(lower, "slicer") || contains_word_token(lower, "cad") || contains_word_token(lower, "3d") || contains_word_token(lower, "gis") {
        rec_kind = "app".to_string();
        if rec_cat.is_empty() { rec_cat = "CAD, GIS & 3D Print".to_string(); }
        key_prof = "cad_3d_gis".to_string();
        motion = "tactical_scan".to_string();
        arch = "Precision Spatial Wireframe".to_string();
        input_mode = "kbm".to_string();
        mechanics = "builder_tactical".to_string();
    } else if contains_word_token(lower, "code") || contains_word_token(lower, "studio") || contains_word_token(lower, "dev") || contains_word_token(lower, "git") || contains_word_token(lower, "shell") {
        rec_kind = "app".to_string();
        if rec_cat.is_empty() { rec_cat = "AI & Coding".to_string(); }
        key_prof = "ide_code".to_string();
        motion = "phosphor_rain".to_string();
        arch = "Developer Syntax Flux".to_string();
        input_mode = "kbm".to_string();
        mechanics = "builder_tactical".to_string();
    } else if lower.contains("browser") || lower.contains("web") {
        rec_kind = "app".to_string();
        if rec_cat.is_empty() { rec_cat = "Browser & Web".to_string(); }
        key_prof = "browser_nav".to_string();
        arch = "Web Viewport Current".to_string();
        input_mode = "kbm".to_string();
        mechanics = "chill_audio_table".to_string();
    } else if lower.contains("racer") || lower.contains("racing") || lower.contains("rally") || lower.contains("drift") || lower.contains("speed") {
        if rec_cat.is_empty() { rec_cat = "Racing & Sim".to_string(); }
        key_prof = "racing_sim".to_string();
        motion = "neon_stream".to_string();
        arch = "Aerodynamic Velocity Wake".to_string();
        input_mode = "pad".to_string();
        mechanics = "sim_racer".to_string();
    } else if lower.contains("sim") || lower.contains("flight") || lower.contains("space") {
        if rec_cat.is_empty() { rec_cat = "Racing & Sim".to_string(); }
        key_prof = "racing_sim".to_string();
        motion = "tactical_scan".to_string();
        arch = "Cockpit Telemetry Sweep".to_string();
        input_mode = "hybrid".to_string();
        mechanics = "space_flight".to_string();
    } else if lower.contains("strategy") || lower.contains("tycoon") || lower.contains("tactics") || lower.contains("builder") || lower.contains("idle") {
        if rec_cat.is_empty() { rec_cat = "Strategy & Builder".to_string(); }
        key_prof = "rts_grid".to_string();
        motion = "tactical_scan".to_string();
        arch = "Tactical Grid Command".to_string();
        input_mode = "kbm".to_string();
        mechanics = "builder_tactical".to_string();
    } else if lower.contains("rpg") || lower.contains("quest") || lower.contains("fantasy") || lower.contains("magic") || lower.contains("dragon") {
        if rec_cat.is_empty() { rec_cat = "RPG & Fantasy".to_string(); }
        key_prof = "rpg_spellbar".to_string();
        motion = "aurora_curtain".to_string();
        arch = "Arcane Sigil Resonance".to_string();
        input_mode = "hybrid".to_string();
        mechanics = "open_world_hybrid".to_string();
    } else if rec_kind == "emulator" {
        if rec_cat.is_empty() { rec_cat = "Retro & Emulation".to_string(); }
        key_prof = "arcade_pad".to_string();
        motion = "neon_stream".to_string();
        arch = "16-Bit Arcade Vector Wave".to_string();
        input_mode = "pad".to_string();
        mechanics = "trick_arcade".to_string();
    } else if rec_kind == "app" {
        if rec_cat.is_empty() { rec_cat = "Office & Productivity".to_string(); }
        key_prof = "productivity".to_string();
        arch = "App Focus Harmonic Wave".to_string();
        input_mode = "kbm".to_string();
        mechanics = "chill_audio_table".to_string();
    } else if rec_cat.is_empty() {
        rec_cat = "Indie & Sandbox".to_string();
    }

    const PHI: f64 = 0.61803398875;
    let h1 = (h0 + 0.382 + seed_float01(seed, "h1_jitter") * 0.08) % 1.0;
    let h2 = (h0 + PHI + seed_float01(seed, "h2_jitter") * 0.08) % 1.0;
    let h3 = (h0 + 0.25 + seed_float01(seed, "h3_jitter") * 0.10) % 1.0;
    let turb = 0.55 + seed_float01(seed, "turb") * 0.32;
    let spd = 0.88 + seed_float01(seed, "spd") * 0.28;

    FallbackSpec {
        kind: rec_kind,
        category: rec_cat,
        archetype: arch,
        key_profile: key_prof,
        motion_hint: motion,
        input_mode,
        mechanics_profile: mechanics,
        hues: [h0, h1, h2, h3],
        turbulence: turb,
        speed_scale: spd,
        primary_morph: morph,
    }
}

pub fn rebuild_event_map_from_palette(theme: &mut GameGenerativeTheme) {
    let hues: [f64; 4] = std::array::from_fn(|i| theme.ambient_palette[i].to_hsv_unit().0);
    let spd_scale = if theme.wave_speed_scale > 0.0 { theme.wave_speed_scale } else { 1.0 };
    let primary_morph = theme
        .event_map
        .get("A")
        .map(|s| s.morphology)
        .unwrap_or(EventWaveMorphology::RadialRing);
    theme.event_map = build_event_map(
        &theme.game_id,
        &theme.game_name,
        hues,
        spd_scale,
        primary_morph,
    );
}

fn build_event_map(
    game_id: &str,
    game_name: &str,
    tuned_hues: [f64; 4],
    spd_scale: f64,
    primary_morph: EventWaveMorphology,
) -> HashMap<String, GameEventSignature> {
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
        let ev_jitter = (seed_float01(ev_seed, "ev_hue") - 0.5) * 0.06;
        let crest_hue = (tuned_hues[anchor_idx] + hue_off + ev_jitter + 1.0) % 1.0;
        let mut wake_shift = 0.10 + seed_float01(ev_seed, "ev_wake") * 0.13;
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
    ev_map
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

    let (
        r_kind,
        r_cat,
        r_arch,
        r_rec,
        r_kprof,
        r_motion,
        r_input,
        r_mech,
        pal_source,
        amb_col,
        turb,
        spd_scale,
        primary_morph,
    ) = if let Some(rule) = BESPOKE_TABLE.iter().find(|r| r.tokens.iter().any(|t| contains_word_token(&lower, t))) {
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
        let cols: [Color; 4] = std::array::from_fn(|i| Color::from_hex(rule.palette_hex[i], Color::WHITE));
        (
            k,
            cat,
            rule.archetype.to_string(),
            rule.rec_effect.to_string(),
            rule.key_profile.to_string(),
            rule.motion_hint.to_string(),
            rule.input_mode.to_string(),
            rule.mechanics_profile.to_string(),
            "bespoke".to_string(),
            cols,
            rule.turbulence,
            rule.speed_scale,
            rule.primary_morph,
        )
    } else {
        let fb = infer_fallback(&lower, platform, kind, category, seed);
        let cols: [Color; 4] = std::array::from_fn(|i| {
            let sats = [0.90, 0.88, 0.92, 0.86];
            let vals = [0.98, 0.95, 0.98, 0.92];
            Color::from_hsv_unit(fb.hues[i], sats[i], vals[i])
        });
        (
            fb.kind,
            fb.category,
            fb.archetype,
            "game_generative".to_string(),
            fb.key_profile,
            fb.motion_hint,
            fb.input_mode,
            fb.mechanics_profile,
            "procedural".to_string(),
            cols,
            fb.turbulence,
            fb.speed_scale,
            fb.primary_morph,
        )
    };

    let amb_hex: [String; 4] = std::array::from_fn(|i| amb_col[i].to_hash_hex());
    let tuned_hues: [f64; 4] = std::array::from_fn(|i| amb_col[i].to_hsv_unit().0);
    let ev_map = build_event_map(game_id, game_name, tuned_hues, spd_scale, primary_morph);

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
        input_mode: r_input,
        mechanics_profile: r_mech,
        palette_source: pal_source,
        artwork_palette: Vec::new(),
        event_map: ev_map,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn galactic_racer_gets_bespoke_podracer_pad_theme() {
        let th = synthesize_context_theme("steam_4078430", "STAR WARS: Galactic Racer™", "steam", "game", "");
        assert_eq!(th.archetype, "Star Wars Podracing Telemetry");
        assert_eq!(th.input_mode, "pad");
        assert_eq!(th.mechanics_profile, "podracer");
        assert_eq!(th.recommended_effect, "game_generative");
        assert_eq!(th.palette_source, "bespoke");
    }

    #[test]
    fn steam_library_rules_have_no_token_collisions() {
        let cases = [
            ("steam_1086940", "Baldur's Gate 3", "kbm", "builder_tactical"),
            ("steam_1174180", "Red Dead Redemption 2", "hybrid", "open_world_hybrid"),
            ("steam_12210", "Grand Theft Auto IV", "hybrid", "open_world_hybrid"),
            ("steam_271590", "Grand Theft Auto V", "hybrid", "open_world_hybrid"),
            ("steam_22380", "Fallout: New Vegas", "hybrid", "open_world_hybrid"),
            ("steam_1946160", "Fallout 4: Creation Kit", "kbm", "builder_tactical"),
            ("steam_427520", "Factorio", "kbm", "builder_tactical"),
            ("steam_526870", "Satisfactory", "hybrid", "builder_tactical"),
            ("steam_1250410", "Microsoft Flight Simulator (2020)", "hybrid", "space_flight"),
            ("steam_359320", "Elite Dangerous", "hybrid", "space_flight"),
            ("steam_275850", "No Man's Sky", "hybrid", "space_flight"),
            ("steam_1716740", "Starfield", "hybrid", "space_flight"),
            ("steam_3354750", "skate.", "pad", "trick_arcade"),
            ("steam_1145360", "Hades", "pad", "souls_action"),
            ("steam_367520", "Hollow Knight", "pad", "souls_action"),
            ("steam_1128810", "RISK: Global Domination", "kbm", "builder_tactical"),
            ("steam_3669870", "CONTROL Resonant", "hybrid", "open_world_hybrid"),
            ("steam_264710", "Subnautica", "hybrid", "open_world_hybrid"),
            ("steam_1551360", "Forza Horizon 5", "pad", "sim_racer"),
            ("steam_252950", "Rocket League", "pad", "arena_racer"),
            ("steam_1888160", "ARMORED CORE VI FIRES OF RUBICON", "pad", "mecha"),
            ("steam_730", "Counter-Strike 2", "kbm", "fps_tactical"),
        ];
        for (id, name, exp_in, exp_mech) in cases {
            let th = synthesize_context_theme(id, name, "steam", "game", "");
            assert_eq!(th.palette_source, "bespoke", "{name} should hit bespoke rule");
            assert_eq!(th.recommended_effect, "game_generative", "{name} should route to reactive game_generative");
            assert_eq!(th.input_mode, exp_in, "{name} input_mode");
            assert_eq!(th.mechanics_profile, exp_mech, "{name} mechanics_profile");
        }
        // Ensure "Controller" app name does not false-match CONTROL Resonant
        let ctl = synthesize_context_theme("app_ctl", "Controller Utility", "app", "app", "");
        assert_ne!(ctl.archetype, "Oldest House Astral Pyramid & Hiss");
    }
}
