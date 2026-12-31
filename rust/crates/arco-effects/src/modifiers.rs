use std::collections::HashMap;
#[cfg(not(windows))]
use std::sync::atomic::{AtomicBool, Ordering};

use arco_core::Color;
use arco_hid::{read_latch_keys, KEYBOARD_ZONE};

#[cfg(not(windows))]
static UNIX_LSHIFT: AtomicBool = AtomicBool::new(false);
#[cfg(not(windows))]
static UNIX_RSHIFT: AtomicBool = AtomicBool::new(false);

#[cfg(not(windows))]
pub(crate) fn set_unix_shift_key(is_right: bool, down: bool) {
    if is_right {
        UNIX_RSHIFT.store(down, Ordering::Relaxed);
    } else {
        UNIX_LSHIFT.store(down, Ordering::Relaxed);
    }
}

/// Zero-overhead OS modifier key reader.
/// Returns `(shift_held, shift_side, caps_lock)` where `shift_side` is `-1` (left), `+1` (right), or `0` (both/none).
pub fn read_modifier_keys() -> (bool, i8, bool) {
    let caps_lock = read_latch_keys().0;
    #[cfg(windows)]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
        let (lshift, rshift) = unsafe {
            (
                (GetAsyncKeyState(0xA0) as u16 & 0x8000) != 0,
                (GetAsyncKeyState(0xA1) as u16 & 0x8000) != 0,
            )
        };
        let shift_side = match (lshift, rshift) {
            (true, false) => -1,
            (false, true) => 1,
            _ => 0,
        };
        (lshift || rshift, shift_side, caps_lock)
    }
    #[cfg(not(windows))]
    {
        let lshift = UNIX_LSHIFT.load(Ordering::Relaxed);
        let rshift = UNIX_RSHIFT.load(Ordering::Relaxed);
        let shift_side = match (lshift, rshift) {
            (true, false) => -1,
            (false, true) => 1,
            _ => 0,
        };
        (lshift || rshift, shift_side, caps_lock)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnimMod {
    ColorShift,
    MirrorSymmetry,
    ChromaticSplit,
    LaserSweep,
    ScanlineGlitch,
    ElectricArc,
    VortexPulse,
    PerimeterAura,
    QuasarBeams,
    CrystalShimmer,
    PlasmaOverdrive,
    RhythmStrobe,
    PolarityInvert,
    DualZoneSplit,
}

#[derive(Debug, Clone, Copy)]
pub struct ModifierStyle {
    pub name: &'static str,
    pub primary: Color,
    pub secondary: Color,
    pub hue_shift: f64,
    pub color_mix: f64,
    pub speed_mult: f64,
    pub anim_mod: AnimMod,
    pub contrast_boost: f64,
}

#[derive(Debug, Clone, Copy)]
pub struct ThemeModifierSpec {
    pub shift: ModifierStyle,
    pub caps: ModifierStyle,
}

#[inline]
const fn rgb(hex: u32) -> Color {
    Color::new(
        ((hex >> 16) & 0xFF) as u8,
        ((hex >> 8) & 0xFF) as u8,
        (hex & 0xFF) as u8,
    )
}

#[inline]
const fn ms(
    name: &'static str,
    p_hex: u32,
    s_hex: u32,
    hue_shift: f64,
    color_mix: f64,
    speed_mult: f64,
    anim_mod: AnimMod,
    contrast_boost: f64,
) -> ModifierStyle {
    ModifierStyle {
        name,
        primary: rgb(p_hex),
        secondary: rgb(s_hex),
        hue_shift,
        color_mix,
        speed_mult,
        anim_mod,
        contrast_boost,
    }
}

#[inline]
const fn spec(shift: ModifierStyle, caps: ModifierStyle) -> ThemeModifierSpec {
    ThemeModifierSpec { shift, caps }
}

const DEFAULT_FALLBACK_SPEC: ThemeModifierSpec = spec(
    ms("Arc Overdrive", 0x00F0FF, 0xFFFFFF, 0.12, 0.48, 1.85, AnimMod::PlasmaOverdrive, 1.25),
    ms("Prism Lock", 0xFF00AA, 0xFFE600, -0.18, 0.55, 1.50, AnimMod::PerimeterAura, 1.30),
);

fn lookup_bespoke_spec(id: &str) -> Option<ThemeModifierSpec> {
    use AnimMod::*;
    let s = match id {
        // ==================== 27 Reactive Touch Themes ====================
        "type_follow" => spec(
            ms("Hyper Comet Slipstream", 0x00FFFF, 0xFFFFFF, 0.08, 0.55, 2.0, LaserSweep, 1.25),
            ms("Crimson Tracer Lock", 0xFF1744, 0xFFE600, -0.42, 0.65, 1.55, ChromaticSplit, 1.32),
        ),
        "key_ripple" => spec(
            ms("Sonic Wave Double", 0x00FFAA, 0xFFFFFF, 0.16, 0.52, 2.1, VortexPulse, 1.28),
            ms("Prism Interference Lock", 0xFF00CC, 0x00F0FF, -0.28, 0.62, 1.45, MirrorSymmetry, 1.30),
        ),
        "key_crosshair" => spec(
            ms("Railgun Target Lock", 0x00FF66, 0xFFFFFF, 0.33, 0.58, 1.85, QuasarBeams, 1.32),
            ms("Orbital Strike Redline", 0xFF1100, 0xFFD600, -0.05, 0.68, 2.05, PerimeterAura, 1.38),
        ),
        "key_supernova" => spec(
            ms("Gamma Burst Surge", 0x00E5FF, 0xFFFFFF, 0.45, 0.62, 2.2, PlasmaOverdrive, 1.35),
            ms("Red Giant Collapse", 0xFF0033, 0xFFAA00, -0.10, 0.66, 0.55, VortexPulse, 1.36),
        ),
        "key_heatmap" => spec(
            ms("Cryo Thermal Invert", 0x00E5FF, 0xE0F7FF, 0.48, 0.64, 1.65, PolarityInvert, 1.25),
            ms("Meltdown Overclock", 0xFF1744, 0xFFFFFF, -0.08, 0.70, 2.15, PlasmaOverdrive, 1.40),
        ),
        "key_synth_wave" => spec(
            ms("Turbo Outrun Cyan", 0x00FFFF, 0xFF00CC, 0.18, 0.58, 2.1, ChromaticSplit, 1.28),
            ms("Blood Grid Midnight", 0xFF0033, 0xFFE600, -0.35, 0.66, 1.6, ScanlineGlitch, 1.35),
        ),
        "controller_hud" => spec(
            ms("Boost Afterburner", 0x00FF88, 0xFFFFFF, 0.14, 0.50, 1.95, PlasmaOverdrive, 1.28),
            ms("Overdrive Lock-On", 0xFF2200, 0xFFE600, -0.22, 0.60, 1.6, PerimeterAura, 1.32),
        ),
        "key_tesla_arc" => spec(
            ms("Overvolted Plasma Arc", 0xE879F9, 0xFFFFFF, 0.24, 0.62, 2.1, ChromaticSplit, 1.32),
            ms("EMP Overload Lock", 0xFFE600, 0xFF2200, -0.38, 0.70, 1.8, ElectricArc, 1.38),
        ),
        "key_constellation" => spec(
            ms("Supernova Starlink", 0x38BDF8, 0xFFFFFF, 0.08, 0.55, 1.9, CrystalShimmer, 1.28),
            ms("Golden Zodiac Lock", 0xFFD700, 0xC084FC, -0.45, 0.64, 0.50, MirrorSymmetry, 1.26),
        ),
        "key_fluid_pond" => spec(
            ms("Monsoon Tidal Surge", 0x00FFD5, 0xFFFFFF, 0.06, 0.58, 1.9, PlasmaOverdrive, 1.28),
            ms("Cryo Ice-Pond Freeze", 0xA5F3FC, 0x38BDF8, -0.04, 0.64, 0.42, CrystalShimmer, 1.22),
        ),
        "key_wildfire" => spec(
            ms("Blue-Flame Jet Fuel", 0x00C8FF, 0xFFFFFF, 0.50, 0.72, 2.0, PlasmaOverdrive, 1.34),
            ms("Hellfire Napalm Lock", 0xFF0044, 0xFFE600, -0.06, 0.68, 1.65, PerimeterAura, 1.38),
        ),
        "key_frost_shatter" => spec(
            ms("Blizzard Whiteout", 0xFFFFFF, 0x38BDF8, 0.02, 0.62, 2.1, CrystalShimmer, 1.30),
            ms("Absolute Zero Lock", 0x6366F1, 0x00F0FF, 0.14, 0.65, 0.36, MirrorSymmetry, 1.28),
        ),
        "key_prism_refract" => spec(
            ms("High-Index Split", 0xFFFFFF, 0x00F0FF, 0.25, 0.56, 2.0, ChromaticSplit, 1.32),
            ms("Spectral Mirror Lock", 0xFF00AA, 0xFFE600, -0.25, 0.62, -1.5, MirrorSymmetry, 1.30),
        ),
        "key_matrix_rain" => spec(
            ms("Red-Pill Breach", 0xFF0033, 0xFFFFFF, -0.35, 0.78, -1.9, PolarityInvert, 1.36),
            ms("Architect Gold Overclock", 0xFFD700, 0xFFFFFF, -0.22, 0.72, 2.2, ScanlineGlitch, 1.34),
        ),
        "key_sonar_ping" => spec(
            ms("Active Torpedo Lock", 0xFF3D00, 0xFFE600, -0.44, 0.68, 2.05, VortexPulse, 1.34),
            ms("Deep Abyss Stealth", 0x0066FF, 0x00FFCC, 0.14, 0.58, 0.45, PerimeterAura, 1.25),
        ),
        "key_portal_warp" => spec(
            ms("Aperture Invert", 0xFF7A00, 0x00A8FF, 0.50, 0.64, -1.8, DualZoneSplit, 1.30),
            ms("Black-Hole Tether", 0xC084FC, 0xFFFFFF, 0.28, 0.66, 2.0, QuasarBeams, 1.36),
        ),
        "key_fireworks" => spec(
            ms("Grand Finale Barrage", 0xFFFFFF, 0xFFD700, 0.12, 0.54, 2.2, RhythmStrobe, 1.34),
            ms("Neon Chrysanthemum", 0x00F0FF, 0xFF00AA, 0.36, 0.64, 1.55, CrystalShimmer, 1.30),
        ),
        "key_gravity_well" => spec(
            ms("Hawking White-Hole Surge", 0x00F0FF, 0xE0B0FF, 0.44, 0.68, -1.85, QuasarBeams, 1.34),
            ms("Supermassive Quasar Lock", 0xFFD700, 0xFF2200, -0.10, 0.70, 1.75, VortexPulse, 1.38),
        ),
        "key_aurora_ribbon" => spec(
            ms("Solar Storm Crimson", 0xFF0066, 0xFFE600, -0.40, 0.65, 2.0, LaserSweep, 1.30),
            ms("Polar Zenith Violet", 0xA855F7, 0x00F5D4, 0.22, 0.62, 0.52, MirrorSymmetry, 1.26),
        ),
        "key_cyber_glitch" => spec(
            ms("Sandevistan Tear", 0x00FFAA, 0xFCE803, 0.20, 0.58, 0.38, ChromaticSplit, 1.32),
            ms("Blackwall Corruption", 0xFF0022, 0xFFFFFF, -0.12, 0.74, 2.35, ScanlineGlitch, 1.42),
        ),
        "key_sakura_wind" => spec(
            ms("Midnight Gale Blossom", 0xC084FC, 0xFFFFFF, 0.18, 0.60, 2.15, LaserSweep, 1.26),
            ms("Crimson Autumn Storm", 0xFF1744, 0xFFD600, -0.08, 0.68, -1.45, CrystalShimmer, 1.30),
        ),
        "key_magma_fissure" => spec(
            ms("Plasma Core Eruption", 0xFFE600, 0xFFFFFF, 0.09, 0.62, 2.0, PlasmaOverdrive, 1.38),
            ms("Obsidian Sulfide Rift", 0x9B5DE5, 0xFF5500, -0.25, 0.68, 1.5, ElectricArc, 1.34),
        ),
        "key_biolum_tide" => spec(
            ms("Red-Tide Dinoflare", 0xFF0066, 0xFFAA00, -0.45, 0.68, 1.85, VortexPulse, 1.30),
            ms("Deep Trench Hyperglow", 0x00FFCC, 0xFFFFFF, 0.05, 0.60, 0.48, CrystalShimmer, 1.28),
        ),
        "key_radar_sweep" => spec(
            ms("Hostile Lock Red Alert", 0xFF1744, 0xFFFFFF, -0.34, 0.72, 2.15, RhythmStrobe, 1.36),
            ms("Tactical Amber Sweep", 0xFFB300, 0x00E5FF, -0.20, 0.65, -1.65, LaserSweep, 1.30),
        ),
        "key_plasma_coil" => spec(
            ms("Arc Harmonic Surge", 0x00FFFF, 0xFFFFFF, 0.22, 0.58, 2.1, ElectricArc, 1.34),
            ms("Standing Wave Lock", 0xFFE600, 0xFF00AA, -0.30, 0.64, 0.40, MirrorSymmetry, 1.30),
        ),
        "key_arcade_bomber" => spec(
            ms("Turbo Bomb Fever", 0x00E5FF, 0xFFFFFF, 0.42, 0.60, 2.15, QuasarBeams, 1.34),
            ms("Sudden Death Crimson", 0xFF0022, 0xFFD600, -0.06, 0.70, 1.8, RhythmStrobe, 1.38),
        ),
        "key_zen_sand" => spec(
            ms("Kintsugi Gold Ripple", 0xFFD700, 0xFFF8DC, -0.30, 0.60, 0.45, VortexPulse, 1.22),
            ms("Indigo Ink Mirror", 0x818CF8, 0x5EEAD4, 0.16, 0.62, -1.15, MirrorSymmetry, 1.24),
        ),

        // ==================== 12 FFT / Music Modes ====================
        "music_spectrum" => spec(
            ms("Studio RTA Mirror", 0x00FF88, 0xFFFFFF, 0.14, 0.46, 1.75, MirrorSymmetry, 1.28),
            ms("Solar Flare Overdrive", 0xFF2200, 0xFFE600, -0.45, 0.62, 1.55, PlasmaOverdrive, 1.36),
        ),
        "music_waterfall" => spec(
            ms("Reverse Geyser Prism", 0x00F0FF, 0xFFFFFF, 0.22, 0.52, -1.85, ChromaticSplit, 1.30),
            ms("Infrared Thermal Cascade", 0xFF1744, 0xFFD600, -0.38, 0.64, 1.7, ScanlineGlitch, 1.35),
        ),
        "music_bass_pulse" => spec(
            ms("Sub-Zero Shockwave", 0x00E5FF, 0xFFFFFF, 0.46, 0.60, 1.9, VortexPulse, 1.34),
            ms("Overpressured Redline", 0xFF0033, 0xFFE600, -0.08, 0.66, 1.75, RhythmStrobe, 1.40),
        ),
        "music_neon_equalizer" => spec(
            ms("Hyper-Neon Split", 0xFF00CC, 0x00F0FF, 0.30, 0.54, 1.8, DualZoneSplit, 1.30),
            ms("Laser Club Overload", 0xFFFFFF, 0x39FF14, 0.16, 0.58, 1.95, RhythmStrobe, 1.36),
        ),
        "music_vu_meter" => spec(
            ms("Broadcast Clip Red", 0xFF0033, 0xFFFFFF, -0.36, 0.66, 1.8, PerimeterAura, 1.36),
            ms("Tape Saturation Gold", 0xFFB300, 0x00E5FF, -0.18, 0.58, 1.35, MirrorSymmetry, 1.28),
        ),
        "music_concert_rhythm" => spec(
            ms("Encore Strobe Blinder", 0xFFFFFF, 0x00F0FF, 0.12, 0.56, 2.2, RhythmStrobe, 1.38),
            ms("Pyro Stage Lock", 0xFF3D00, 0xFFD700, -0.42, 0.68, 1.75, QuasarBeams, 1.36),
        ),
        "music_synthwave_audio" => spec(
            ms("Cyber Horizon Reverse", 0x00FFFF, 0xFFE600, 0.24, 0.58, -1.9, ChromaticSplit, 1.32),
            ms("Dark Outrun Crimson", 0xFF0044, 0x9B5DE5, -0.16, 0.68, 2.0, ScanlineGlitch, 1.36),
        ),
        "music_subwoofer_heat" => spec(
            ms("Blue Plasma Cone", 0x00C8FF, 0xFFFFFF, 0.50, 0.70, 2.0, PlasmaOverdrive, 1.36),
            ms("Core Meltdown Lock", 0xFF0022, 0xFFF200, -0.05, 0.68, 1.85, PerimeterAura, 1.42),
        ),
        "music_frequency_rain" => spec(
            ms("Neon Acid Downpour", 0x39FF14, 0xFFFFFF, 0.26, 0.60, 2.15, ElectricArc, 1.30),
            ms("Inverse Meteor Storm", 0xFF0066, 0x00E5FF, -0.32, 0.64, -1.75, CrystalShimmer, 1.32),
        ),
        "music_ambient_swell" => spec(
            ms("Opalescent Drift", 0x00F5D4, 0xFFFFFF, 0.18, 0.54, 0.48, CrystalShimmer, 1.24),
            ms("Ultraviolet Velvet", 0xC084FC, 0xFF00AA, -0.22, 0.62, 1.45, MirrorSymmetry, 1.28),
        ),
        "music_strobe_rave" => spec(
            ms("Acid Laser Frenzy", 0xCCFF00, 0xFFFFFF, 0.28, 0.62, 2.4, ChromaticSplit, 1.40),
            ms("UV Blacklight Invert", 0x8A2BE2, 0x00FFFF, 0.50, 0.70, 1.9, PolarityInvert, 1.38),
        ),
        "album_art_ambient" => spec(
            ms("Remix Palette Shift", 0x00F0FF, 0xFF00AA, 0.33, 0.54, 1.8, DualZoneSplit, 1.28),
            ms("Vinyl Gold Glow", 0xFFD700, 0xFFFFFF, -0.24, 0.58, 0.52, VortexPulse, 1.26),
        ),

        // ==================== 10 Game Tactical Profiles ====================
        "game_generative" => spec(
            ms("Tactical Boost Surge", 0x00F0FF, 0xFFFFFF, 0.16, 0.54, 1.95, LaserSweep, 1.28),
            ms("Boss Phase Redline", 0xFF0044, 0xFFD700, -0.38, 0.64, 1.75, PerimeterAura, 1.34),
        ),
        "game_bg3_tactical" => spec(
            ms("Illithid Astral Surge", 0x00F0FF, 0xD946EF, 0.22, 0.58, 1.75, VortexPulse, 1.28),
            ms("Action Surge Gold", 0xFFD700, 0xFFFFFF, -0.25, 0.64, 1.9, PerimeterAura, 1.34),
        ),
        "game_beamng_telemetry" => spec(
            ms("NOS Turbo Overboost", 0x00D2FF, 0xFFFFFF, 0.45, 0.64, 2.35, LaserSweep, 1.34),
            ms("Redline Engine Hazard", 0xFF0022, 0xFFE600, -0.08, 0.70, 1.9, RhythmStrobe, 1.38),
        ),
        "game_zomboid_survival" => spec(
            ms("Panic Adrenaline Flash", 0xFF1744, 0xFFFFFF, -0.35, 0.68, 2.0, RhythmStrobe, 1.36),
            ms("Biohazard Lockdown", 0xCCFF00, 0xFF5500, 0.12, 0.64, 0.55, PerimeterAura, 1.30),
        ),
        "game_fps_tactical" => spec(
            ms("Tactical Sprint Cyan", 0x00F0FF, 0xFFFFFF, 0.40, 0.58, 2.1, ChromaticSplit, 1.30),
            ms("Killstreak Alert", 0xFF0022, 0xFFE600, -0.06, 0.68, 1.85, PerimeterAura, 1.36),
        ),
        "game_rpg_adventure" => spec(
            ms("Arcane Haste Spell", 0x00E5FF, 0xC084FC, 0.26, 0.56, 1.9, CrystalShimmer, 1.28),
            ms("Divine Aura Lock", 0xFFD700, 0xFFFFFF, -0.18, 0.64, 0.50, PerimeterAura, 1.30),
        ),
        "game_rts_commander" => spec(
            ms("Air-Strike Ping", 0xFF3D00, 0xFFE600, -0.44, 0.66, 2.0, LaserSweep, 1.32),
            ms("Defcon Shield Grid", 0x0088FF, 0xFFFFFF, 0.14, 0.60, 1.45, MirrorSymmetry, 1.28),
        ),
        "game_retro_dos" => spec(
            ms("Turbo 486 Clock", 0xFFB000, 0xFFFFFF, -0.26, 0.64, 2.25, ScanlineGlitch, 1.30),
            ms("CGA Magenta Swap", 0xFF00FF, 0x00FFFF, 0.50, 0.72, 1.5, PolarityInvert, 1.32),
        ),
        "game_win95_classic" => spec(
            ms("BSOD Electric Blue", 0x0000FF, 0xFFFFFF, 0.18, 0.74, 1.8, ScanlineGlitch, 1.32),
            ms("Gold Multimedia CD", 0xFFD700, 0x00CED1, -0.32, 0.62, 1.4, DualZoneSplit, 1.26),
        ),
        "game_arcade_cabinet" => spec(
            ms("Insert Coin Hyper", 0xFFE600, 0xFFFFFF, 0.18, 0.58, 2.25, RhythmStrobe, 1.35),
            ms("Boss Stage Flip", 0xFF0044, 0x00F0FF, 0.45, 0.66, -1.7, MirrorSymmetry, 1.34),
        ),

        // ==================== Weather Themes (+ aliases) ====================
        "weather_live" | "weather_metrics" | "weather_ambient" | "weather_continuous" => spec(
            ms("Radar Doppler Surge", 0x00F0FF, 0xFF00CC, 0.20, 0.54, 2.0, LaserSweep, 1.28),
            ms("Severe Storm Warning", 0xFF1744, 0xFFD600, -0.40, 0.66, 1.75, PerimeterAura, 1.34),
        ),
        "weather_thunderstorm" => spec(
            ms("Cloud-to-Ground Arc", 0xFFFFFF, 0x00BFFF, 0.08, 0.58, 2.3, ElectricArc, 1.38),
            ms("Supercell Purple Eye", 0xA855F7, 0xFFE600, 0.30, 0.66, 1.65, VortexPulse, 1.34),
        ),
        "weather_blizzard" => spec(
            ms("Whiteout Crosswind", 0xFFFFFF, 0x38BDF8, 0.04, 0.60, 2.35, LaserSweep, 1.30),
            ms("Glacial Deep Freeze", 0x3B82F6, 0x00F0FF, 0.14, 0.65, 0.35, CrystalShimmer, 1.26),
        ),
        "weather_rain" => spec(
            ms("Squall Line Surge", 0x00E5FF, 0xFFFFFF, 0.08, 0.56, 2.2, LaserSweep, 1.28),
            ms("Neon Street Reflection", 0xFF00AA, 0x00FFFF, 0.38, 0.62, 1.5, ChromaticSplit, 1.30),
        ),
        "weather_semaphore" => spec(
            ms("Distress Flare Red", 0xFF1744, 0xFFFFFF, -0.42, 0.68, 2.0, RhythmStrobe, 1.35),
            ms("Harbor Gold Beacon", 0xFFD700, 0x00E5FF, -0.22, 0.60, 1.35, DualZoneSplit, 1.28),
        ),
        "weather_aurora_solar" => spec(
            ms("Coronal Mass Spike", 0xFF0066, 0xFFE600, -0.42, 0.66, 2.1, QuasarBeams, 1.34),
            ms("Geomagnetic G5 Lock", 0xA855F7, 0x00FF7F, 0.24, 0.60, 1.6, MirrorSymmetry, 1.30),
        ),

        // ==================== Builtin Animated Effects (+ aliases) ====================
        "argb_runner" => spec(
            ms("Reverse Warp Trail", 0xFF00CC, 0xFFFFFF, 0.36, 0.58, -2.1, LaserSweep, 1.28),
            ms("Dual Mirror Runner", 0xFFE600, 0x00F0FF, -0.28, 0.62, 1.8, MirrorSymmetry, 1.30),
        ),
        "fleet_runner" => spec(
            ms("Hyperlink Turbo", 0x00FF88, 0xFFFFFF, 0.18, 0.56, 2.2, ChromaticSplit, 1.30),
            ms("Perimeter Lock Loop", 0xFF1744, 0xFFE600, -0.40, 0.64, -1.75, PerimeterAura, 1.34),
        ),
        "cyberpunk" => spec(
            ms("Sandevistan Time-Dilation", 0x00FFAA, 0x00F0FF, 0.18, 0.55, 0.38, ChromaticSplit, 1.32),
            ms("Blackwall Glitch Lock", 0xFF0022, 0xFFFFFF, -0.14, 0.72, 2.3, ScanlineGlitch, 1.40),
        ),
        "matrix" => spec(
            ms("Agent Red-Pill Breach", 0xFF0033, 0xFFFFFF, -0.35, 0.78, -1.9, PolarityInvert, 1.36),
            ms("Source Gold Overclock", 0xFFD700, 0xFFFFFF, -0.22, 0.72, 2.2, ScanlineGlitch, 1.34),
        ),
        "synthwave" => spec(
            ms("Laser Outrun Cyan", 0x00FFFF, 0xFF00CC, 0.22, 0.56, 2.1, LaserSweep, 1.30),
            ms("Retro Sunset Invert", 0xFFE600, 0xFF0055, -0.32, 0.64, -1.5, PolarityInvert, 1.32),
        ),
        "aurora" => spec(
            ms("Solar Wind Burst", 0xFF0066, 0xFFE600, -0.40, 0.64, 2.0, PlasmaOverdrive, 1.30),
            ms("Boreal Mirror Veil", 0x8B5CF6, 0x00FFAA, 0.20, 0.58, 0.52, MirrorSymmetry, 1.26),
        ),
        "supernova" => spec(
            ms("Blueshift Implosion", 0x00E5FF, 0xFFFFFF, 0.45, 0.62, -1.9, VortexPulse, 1.36),
            ms("Pulsar Jet Flare", 0xFFD700, 0xFF0066, -0.12, 0.66, 2.2, QuasarBeams, 1.38),
        ),
        "abyss" => spec(
            ms("Hydrothermal Vent Glow", 0xFF5500, 0xFFE600, -0.46, 0.68, 1.85, VortexPulse, 1.32),
            ms("Biolum Surface Surge", 0x00FFCC, 0xFFFFFF, 0.08, 0.58, 0.50, CrystalShimmer, 1.28),
        ),
        "magma" => spec(
            ms("Blue Thermal Torch", 0x00C8FF, 0xFFFFFF, 0.50, 0.72, 2.0, PlasmaOverdrive, 1.34),
            ms("Caldera Brimstone", 0xFFE600, 0xFF0022, 0.08, 0.66, 1.65, PerimeterAura, 1.38),
        ),
        "ice_shard" => spec(
            ms("Diamond Shatter Burst", 0xFFFFFF, 0x00E5FF, 0.04, 0.58, 2.1, CrystalShimmer, 1.32),
            ms("Aurora Frost Lock", 0xA855F7, 0x38BDF8, 0.22, 0.64, 0.36, MirrorSymmetry, 1.28),
        ),
        "tokyo_pastel" => spec(
            ms("Shibuya Neon Hyper", 0xFF007F, 0x00F0FF, 0.14, 0.56, 2.0, ChromaticSplit, 1.28),
            ms("Golden Hour Dusk", 0xFFD700, 0xFF85A1, -0.30, 0.60, 0.55, DualZoneSplit, 1.24),
        ),
        "candlelight" => spec(
            ms("Hearth Roar Ember", 0xFF4500, 0xFFE600, -0.05, 0.58, 2.05, PlasmaOverdrive, 1.30),
            ms("Moonlight Taper", 0xB8F2FF, 0xFFFFFF, 0.50, 0.72, 0.42, CrystalShimmer, 1.22),
        ),
        "rainbow_wave" => spec(
            ms("Hyper-Prism Split", 0xFFFFFF, 0x00F0FF, 0.28, 0.40, 2.3, ChromaticSplit, 1.28),
            ms("Inverted Spectrum Lock", 0xFF00AA, 0xFFE600, 0.50, 0.52, -1.8, MirrorSymmetry, 1.32),
        ),
        "glitch" => spec(
            ms("VHS Tracking Tear", 0x00FFAA, 0xFF00CC, 0.26, 0.60, -2.2, ScanlineGlitch, 1.36),
            ms("Kernel Panic Strobe", 0xFF0022, 0xFFFFFF, -0.10, 0.74, 2.4, PolarityInvert, 1.42),
        ),
        "hyper_strobe" => spec(
            ms("Ultraviolet Flash", 0xA855F7, 0x00F0FF, 0.35, 0.60, 2.3, ChromaticSplit, 1.38),
            ms("Blinding Solar Cut", 0xFFE600, 0xFFFFFF, -0.18, 0.68, 0.45, RhythmStrobe, 1.40),
        ),
        "pulse" => spec(
            ms("Adrenaline Double-Beat", 0xFF0055, 0xFFFFFF, -0.35, 0.60, 2.25, VortexPulse, 1.34),
            ms("Deep Zen Breath", 0x00E5FF, 0x8A2BE2, 0.24, 0.62, 0.40, PerimeterAura, 1.24),
        ),
        "firefly_chase" => spec(
            ms("Starlight Swarm", 0x00F0FF, 0xFFFFFF, 0.32, 0.58, 2.15, CrystalShimmer, 1.30),
            ms("Amber Lantern Halo", 0xFF8800, 0xFFE600, -0.14, 0.64, -1.35, VortexPulse, 1.28),
        ),
        "miku" | "miku_snake" => spec(
            ms("Negi Overdrive Pink", 0xFF1493, 0x39C5BB, 0.36, 0.58, 2.15, LaserSweep, 1.30),
            ms("Encore Stage Gold", 0xFFD700, 0xFFFFFF, -0.34, 0.64, -1.65, MirrorSymmetry, 1.32),
        ),
        "rainbow_chain" | "rainbow_chase" => spec(
            ms("Chain Reverse Boost", 0x00F0FF, 0xFF00AA, 0.22, 0.44, -2.25, ChromaticSplit, 1.30),
            ms("Symmetry Cascade", 0xFFD700, 0xFFFFFF, 0.48, 0.52, 1.9, MirrorSymmetry, 1.32),
        ),
        "rainbow_coarse" | "rainbow_stepped" => spec(
            ms("8-Bit Step Glitch", 0xFFE600, 0x00FFFF, 0.30, 0.50, 2.2, ScanlineGlitch, 1.32),
            ms("Retro Color Invert", 0xFF007F, 0x39FF14, 0.50, 0.60, -1.8, PolarityInvert, 1.34),
        ),
        "random_chase" | "rainbow_random" | "random_chain" => spec(
            ms("Chaos Surge Split", 0xFF00AA, 0x00FFFF, 0.25, 0.48, 2.35, ChromaticSplit, 1.32),
            ms("Locked Prism Burst", 0xFFD700, 0xFFFFFF, -0.35, 0.56, 1.7, RhythmStrobe, 1.34),
        ),
        "miku_vocaloid" | "miku_diva" | "miku_concert" | "hatsune_miku" => spec(
            ms("DIVA Fever Time", 0xFF1493, 0xFFE600, 0.34, 0.56, 2.0, RhythmStrobe, 1.32),
            ms("Crypton Mirror Stage", 0x39C5BB, 0xFFFFFF, 0.08, 0.58, 1.55, MirrorSymmetry, 1.30),
        ),

        // ==================== ALL 116 ALL_THEMES ====================
        // Cyberpunk & Sci-Fi (10)
        "cyberpunk_city" => spec(
            ms("Sandevistan Bullet-Time", 0x00FFAA, 0x00F0FF, 0.18, 0.56, 0.38, ChromaticSplit, 1.32),
            ms("Blackwall Breach", 0xFF0022, 0xFFFFFF, -0.14, 0.74, 2.3, ScanlineGlitch, 1.40),
        ),
        "matrix_rain" => spec(
            ms("Red-Pill Breach", 0xFF0033, 0xFFFFFF, -0.35, 0.78, -1.9, PolarityInvert, 1.36),
            ms("Architect Gold Overclock", 0xFFD700, 0xFFFFFF, -0.22, 0.72, 2.2, ScanlineGlitch, 1.34),
        ),
        "blade_runner" => spec(
            ms("Spinner Rain Cyan", 0x00E5FF, 0xFFFFFF, 0.38, 0.62, 1.85, LaserSweep, 1.28),
            ms("Hologram Joi Magenta", 0xFF1493, 0xFFAA00, -0.22, 0.66, 0.48, DualZoneSplit, 1.28),
        ),
        "neo_tokyo" => spec(
            ms("Akira Laser Slide", 0xFF0022, 0xFFE600, -0.05, 0.60, 2.25, ChromaticSplit, 1.36),
            ms("Psychic Shockwave", 0x00F0FF, 0x9B5DE5, 0.44, 0.68, -1.6, VortexPulse, 1.34),
        ),
        "synthwave_sunset" => spec(
            ms("Outrun Nitro Cyan", 0x00FFFF, 0xFF00CC, 0.24, 0.58, 2.15, LaserSweep, 1.30),
            ms("Solar Horizon Lock", 0xFFD700, 0xFF0055, -0.18, 0.64, -1.5, DualZoneSplit, 1.32),
        ),
        "vaporwave_aesthetic" => spec(
            ms("Mallsoft Slow-Down", 0xB967FF, 0x01CDFE, 0.14, 0.54, 0.40, CrystalShimmer, 1.22),
            ms("VHS Glitch Tape", 0xFF71CE, 0x05FFA1, -0.28, 0.62, -1.7, ScanlineGlitch, 1.28),
        ),
        "deus_ex" => spec(
            ms("Augmentation Overclock", 0xFFE600, 0xFFFFFF, 0.05, 0.58, 2.1, PerimeterAura, 1.34),
            ms("Sarif Stealth Blue", 0x00B8FF, 0x1A1A1A, 0.46, 0.68, 0.45, MirrorSymmetry, 1.28),
        ),
        "tron_grid" => spec(
            ms("Rinzler Orange Reverse", 0xFF4500, 0xFFE600, 0.50, 0.72, -1.9, LaserSweep, 1.34),
            ms("Clu Solar Grid", 0xFFD700, 0xFFFFFF, -0.36, 0.66, 2.1, MirrorSymmetry, 1.32),
        ),
        "ghost_in_shell" => spec(
            ms("Thermoptic Camo", 0xA855F7, 0xFFFFFF, 0.34, 0.60, 0.42, CrystalShimmer, 1.28),
            ms("Puppet Master Breach", 0xFF0055, 0x00FF88, -0.38, 0.68, 2.15, ScanlineGlitch, 1.36),
        ),
        "event_horizon" => spec(
            ms("Time Dilation Blueshift", 0x00E5FF, 0xFFFFFF, 0.48, 0.68, 0.34, VortexPulse, 1.32),
            ms("Accretion Quasar Jet", 0xFFD700, 0xFF2200, -0.10, 0.70, 2.1, QuasarBeams, 1.38),
        ),

        // Anime & Vocaloid (26)
        "miku_vocaloid_stage" => spec(
            ms("Ribbon Pink Encore", 0xFF007F, 0xFFFFFF, 0.36, 0.58, 1.95, RhythmStrobe, 1.30),
            ms("Crypton Mirror Lock", 0x39C5BB, 0xFFE600, 0.08, 0.56, 1.5, MirrorSymmetry, 1.28),
        ),
        "miku_magical_mirai" => spec(
            ms("Penlight Fever Wave", 0xFFD700, 0xFF1493, 0.24, 0.56, 2.1, RhythmStrobe, 1.32),
            ms("Arena Spotlight White", 0xFFFFFF, 0x39C5BB, 0.04, 0.58, 1.4, QuasarBeams, 1.30),
        ),
        "miku_senbonzakura" => spec(
            ms("Imperial Brass Surge", 0xFFD700, 0xE02257, -0.14, 0.60, 1.95, LaserSweep, 1.30),
            ms("Sakura Blizzard Lock", 0xFFFFFF, 0xFFB7C5, 0.06, 0.62, -1.65, CrystalShimmer, 1.28),
        ),
        "miku_world_is_mine" => spec(
            ms("Royal Crown Gold", 0xFFD700, 0xFFFFFF, -0.22, 0.60, 1.8, PerimeterAura, 1.30),
            ms("Strawberry Diva Spark", 0x39C5BB, 0xFF1493, 0.42, 0.62, 1.5, CrystalShimmer, 1.28),
        ),
        "miku_disappearance" => spec(
            ms("240BPM Buffer Overflow", 0xFF0022, 0xFFFFFF, -0.35, 0.72, 2.45, ScanlineGlitch, 1.42),
            ms("System Recovery Cyan", 0x39C5BB, 0xE0FFFF, 0.08, 0.62, 0.35, PolarityInvert, 1.30),
        ),
        "miku_sand_planet" => spec(
            ms("Sandstorm Mirage", 0xFF8800, 0xE6C280, -0.12, 0.58, 2.05, LaserSweep, 1.28),
            ms("Relic Oasis Teal", 0x39C5BB, 0xFFFFFF, 0.40, 0.68, 0.48, VortexPulse, 1.28),
        ),
        "miku_melt" => spec(
            ms("First Snow Shimmer", 0xFFFFFF, 0x87CEEB, 0.04, 0.56, 0.45, CrystalShimmer, 1.22),
            ms("Cherry Blush Burst", 0xFF69B4, 0x39C5BB, 0.38, 0.62, 1.75, VortexPulse, 1.28),
        ),
        "miku_rolling_girl" => spec(
            ms("Chalkboard Static", 0xFFFFFF, 0x39C5BB, 0.06, 0.58, 2.25, ScanlineGlitch, 1.36),
            ms("Indigo Resolve Flip", 0x3F51B5, 0xFF007F, -0.25, 0.66, -1.8, PolarityInvert, 1.32),
        ),
        "miku_deep_sea_girl" => spec(
            ms("Surface Sunbeam Burst", 0xE0FFFF, 0x00CED1, -0.06, 0.58, 1.85, QuasarBeams, 1.28),
            ms("Abyssal Pressure Lock", 0x6A0DAD, 0x39C5BB, 0.20, 0.64, 0.40, VortexPulse, 1.26),
        ),
        "miku_vampire" => spec(
            ms("Blood Moon Bite", 0xFF0033, 0xFFFFFF, -0.06, 0.66, 2.0, RhythmStrobe, 1.36),
            ms("Phantom Neon Fang", 0x39C5BB, 0xFF1493, 0.45, 0.64, -1.6, ChromaticSplit, 1.34),
        ),
        "miku_god_ish" => spec(
            ms("Halo Overexposure", 0xFFFFFF, 0xFFD700, 0.10, 0.58, 2.2, PerimeterAura, 1.36),
            ms("Satire Glitch Flip", 0xFF007F, 0x00F0FF, 0.46, 0.66, -1.9, PolarityInvert, 1.38),
        ),
        "miku_ghost_rule" => spec(
            ms("Spirit Echo Split", 0x39C5BB, 0xFFFFFF, 0.14, 0.58, 2.1, ChromaticSplit, 1.32),
            ms("Static Possession", 0xFF0055, 0x0055FF, -0.35, 0.68, 2.25, ScanlineGlitch, 1.36),
        ),
        "vocaloid_crypton_six" => spec(
            ms("Stage Chorus Mirror", 0x39C5BB, 0xFFE600, 0.16, 0.42, 1.9, MirrorSymmetry, 1.28),
            ms("Prism Encore Split", 0xFF00AA, 0x00F0FF, 0.34, 0.48, -1.6, DualZoneSplit, 1.30),
        ),
        "miku_diva_night" => spec(
            ms("Extreme Chart Speed", 0xFFE600, 0xFFFFFF, 0.18, 0.56, 2.3, RhythmStrobe, 1.34),
            ms("Perfect Combo Glow", 0x00FFFF, 0xFF1493, -0.24, 0.60, 1.75, PerimeterAura, 1.32),
        ),
        "miku_concert_glow" => spec(
            ms("Crowd Wave Reverse", 0xFF69B4, 0xFFFFFF, 0.32, 0.56, -1.9, DualZoneSplit, 1.28),
            ms("Stadium Laser Lock", 0x00F0FF, 0xFFD700, -0.18, 0.62, 1.85, QuasarBeams, 1.32),
        ),
        "popipo" => spec(
            ms("Juice Blender Hyper", 0x00FF00, 0xFFE600, 0.25, 0.56, 2.45, RhythmStrobe, 1.36),
            ms("Tomato Splash Invert", 0xFF0033, 0x39C5BB, 0.50, 0.66, -2.0, PolarityInvert, 1.38),
        ),
        "electric_angel" => spec(
            ms("Radio Carrier White", 0xFFFFFF, 0x39C5BB, 0.08, 0.56, 2.0, ElectricArc, 1.30),
            ms("Cosmic Chorus Violet", 0xA855F7, 0x00F0FF, 0.24, 0.62, 0.50, CrystalShimmer, 1.26),
        ),
        "meltdown_reactor" => spec(
            ms("Cherenkov Blue Surge", 0x00C8FF, 0xFFFFFF, 0.50, 0.72, 2.1, PlasmaOverdrive, 1.36),
            ms("SCRAM Alert Redline", 0xFF0000, 0xFFE600, -0.06, 0.70, 2.2, RhythmStrobe, 1.42),
        ),
        "kokoro_energy" => spec(
            ms("Heart Awakening Gold", 0xFFD700, 0xFFFFFF, -0.08, 0.60, 1.75, VortexPulse, 1.30),
            ms("Mirror Circuit Silver", 0x00E5FF, 0xC0C0C0, 0.42, 0.62, 0.45, MirrorSymmetry, 1.26),
        ),
        "evangelion_01" => spec(
            ms("Berserk Crimson Mode", 0xFF0022, 0xFFE600, -0.32, 0.72, 2.2, RhythmStrobe, 1.40),
            ms("AT-Field Hex Gold", 0xFF8800, 0xFFD700, -0.22, 0.68, 1.6, PerimeterAura, 1.36),
        ),
        "evangelion_02" => spec(
            ms("Beast Mode Overdrive", 0x00FF44, 0xFF4500, 0.34, 0.68, 2.3, PlasmaOverdrive, 1.38),
            ms("AT-Field Barrier Lock", 0xFFD700, 0xFFFFFF, 0.12, 0.62, 1.55, PerimeterAura, 1.34),
        ),
        "sailor_moon" => spec(
            ms("Moon Tiara Flash", 0xFFE135, 0xFFFFFF, -0.18, 0.58, 1.95, CrystalShimmer, 1.28),
            ms("Silver Crystal Mirror", 0x00E5FF, 0xFFB7C5, 0.40, 0.60, 0.52, MirrorSymmetry, 1.26),
        ),
        "akira_drift" => spec(
            ms("Brake Spark Gold", 0xFFD700, 0xFFFFFF, 0.12, 0.58, 2.35, ChromaticSplit, 1.36),
            ms("Neo-Tokyo Siren", 0x00F0FF, 0xFF0022, 0.48, 0.68, -1.9, LaserSweep, 1.36),
        ),
        "spirited_away" => spec(
            ms("Haku Dragon Teal", 0x00CED1, 0xFFFFFF, 0.40, 0.62, 1.65, VortexPulse, 1.26),
            ms("Bathhouse Lantern Gold", 0xFF9900, 0xFF69B4, -0.14, 0.60, 0.48, PerimeterAura, 1.26),
        ),
        "jojo_menacing" => spec(
            ms("THE WORLD Time-Stop", 0x00F0FF, 0xFFE600, 0.50, 0.72, 0.15, PolarityInvert, 1.40),
            ms("Stand Rush Overdrive", 0xFFD700, 0xFF007F, 0.18, 0.66, 2.45, ScanlineGlitch, 1.38),
        ),
        "tokyo_ghoul" => spec(
            ms("Kakugan Full Crimson", 0xFF0022, 0xFFFFFF, -0.04, 0.72, 2.1, ChromaticSplit, 1.40),
            ms("Kagune Violet Lock", 0x9B5DE5, 0xFF0044, -0.22, 0.68, 1.6, ElectricArc, 1.36),
        ),

        // Nature & Atmosphere (10)
        "aurora_borealis" => spec(
            ms("Solar Storm Crimson", 0xFF0066, 0xFFE600, -0.40, 0.65, 2.0, LaserSweep, 1.30),
            ms("Polar Zenith Violet", 0xA855F7, 0x00FF7F, 0.24, 0.60, 0.50, MirrorSymmetry, 1.26),
        ),
        "deep_ocean" => spec(
            ms("Biolum Trench Surge", 0x00FFCC, 0xFFFFFF, 0.08, 0.58, 1.9, VortexPulse, 1.28),
            ms("Abyssal Hydrothermal", 0xFF5500, 0x0099FF, -0.48, 0.66, 0.48, PerimeterAura, 1.28),
        ),
        "bioluminescence" => spec(
            ms("Electric Plankton Wave", 0x00FFFF, 0xFFFFFF, 0.08, 0.56, 2.0, CrystalShimmer, 1.28),
            ms("Coral Magenta Bloom", 0xFF0088, 0x00FFB3, -0.35, 0.64, 1.45, DualZoneSplit, 1.28),
        ),
        "monsoon_storm" => spec(
            ms("Lightning Arc Strike", 0xFFFFFF, 0x00BFFF, 0.06, 0.62, 2.35, ElectricArc, 1.38),
            ms("Eye of the Storm", 0x38BDF8, 0xA855F7, 0.20, 0.60, 0.40, VortexPulse, 1.28),
        ),
        "sakura_bloom" => spec(
            ms("Petals in Gale", 0xFFFFFF, 0xFF69B4, 0.06, 0.56, 2.25, LaserSweep, 1.24),
            ms("Twilight Plum Glow", 0x9B5DE5, 0xFFB7C5, -0.20, 0.62, 0.46, CrystalShimmer, 1.24),
        ),
        "autumn_canopy" => spec(
            ms("Golden Harvest Gust", 0xFFD700, 0xFFFFFF, 0.10, 0.58, 2.05, LaserSweep, 1.28),
            ms("Frostbite Maple Invert", 0x38BDF8, 0xE67E22, 0.48, 0.64, 0.48, DualZoneSplit, 1.28),
        ),
        "frozen_tundra" => spec(
            ms("Blizzard Whiteout", 0xFFFFFF, 0x00BFFF, 0.02, 0.60, 2.3, CrystalShimmer, 1.30),
            ms("Glacier Core Indigo", 0x4F46E5, 0xE0FFFF, 0.16, 0.64, 0.35, MirrorSymmetry, 1.26),
        ),
        "volcanic_magma" => spec(
            ms("Blue Plasma Eruption", 0x00C8FF, 0xFFFFFF, 0.50, 0.72, 2.05, PlasmaOverdrive, 1.36),
            ms("Pyroclastic Gold", 0xFFE600, 0xFF2200, 0.08, 0.66, 1.65, PerimeterAura, 1.38),
        ),
        "solar_flare" => spec(
            ms("Ultraviolet Coronal", 0xA855F7, 0xFFFFFF, -0.35, 0.66, 2.2, QuasarBeams, 1.36),
            ms("X-Class Whiteout", 0xFFFFFF, 0xFF4500, 0.06, 0.64, 1.85, VortexPulse, 1.40),
        ),
        "bamboo_forest" => spec(
            ms("Firefly Jade Breeze", 0xCCFF00, 0xFFFFFF, 0.12, 0.56, 1.85, CrystalShimmer, 1.24),
            ms("Zen Mist Mirror", 0x00CED1, 0x98FB98, 0.16, 0.58, 0.42, MirrorSymmetry, 1.22),
        ),

        // Gaming Legends (10)
        "halflife_lambda" => spec(
            ms("Supercharged Gravity Gun", 0x00E5FF, 0xFFFFFF, 0.48, 0.68, 2.0, QuasarBeams, 1.34),
            ms("Resonance Cascade", 0x39FF14, 0xFF6600, 0.25, 0.66, 2.25, ElectricArc, 1.38),
        ),
        "portal_aperture" => spec(
            ms("Dual Portal Swap", 0xFF6600, 0x0080FF, 0.50, 0.64, -1.9, DualZoneSplit, 1.32),
            ms("Neurotoxin Warning", 0x39FF14, 0xFFE600, 0.28, 0.68, 1.75, PerimeterAura, 1.34),
        ),
        "zelda_triforce" => spec(
            ms("Master Sword Beam", 0x00E5FF, 0xFFFFFF, 0.44, 0.62, 2.05, LaserSweep, 1.30),
            ms("Ganon Blood Moon", 0xFF0033, 0xFFD700, -0.14, 0.70, 1.65, PerimeterAura, 1.36),
        ),
        "metroid_prime" => spec(
            ms("Phazon Hypermode", 0x00EEFF, 0xFFFFFF, 0.46, 0.68, 2.15, PlasmaOverdrive, 1.36),
            ms("Visor Thermal Lock", 0xFFE600, 0xFF2200, 0.08, 0.64, 1.6, ScanlineGlitch, 1.32),
        ),
        "halo_cortana" => spec(
            ms("Rampancy Red Glitch", 0xFF1744, 0x7700FF, -0.34, 0.70, 2.2, ScanlineGlitch, 1.36),
            ms("Overshield Gold", 0xFFD700, 0x00FFFF, -0.45, 0.64, 1.75, PerimeterAura, 1.32),
        ),
        "elden_erdtree" => spec(
            ms("Black Flame Destined", 0xFFFFFF, 0xFF0033, 0.42, 0.66, 1.85, PlasmaOverdrive, 1.34),
            ms("Ranni Lunar Blue", 0x60A5FA, 0xE0F2FE, 0.48, 0.66, 0.44, CrystalShimmer, 1.28),
        ),
        "witcher_signs" => spec(
            ms("Yrden Violet Trap", 0xA855F7, 0x00E5FF, 0.30, 0.62, 0.46, VortexPulse, 1.30),
            ms("Igni Inferno Surge", 0xFF3300, 0xFFD700, -0.06, 0.68, 2.1, PlasmaOverdrive, 1.36),
        ),
        "mass_effect" => spec(
            ms("Paragon Renegade Swap", 0xFF1100, 0x0088FF, 0.50, 0.66, -1.75, DualZoneSplit, 1.32),
            ms("Biotics Singularity", 0x00E5FF, 0xC084FC, 0.20, 0.64, 1.85, VortexPulse, 1.32),
        ),
        "doom_slayer" => spec(
            ms("BFG-9000 Surge", 0x39FF14, 0xFFFFFF, 0.33, 0.74, 2.2, PlasmaOverdrive, 1.40),
            ms("Crucible Rip & Tear", 0xFF0022, 0xFFE600, -0.04, 0.70, 2.35, RhythmStrobe, 1.42),
        ),
        "skyrim_dragonborn" => spec(
            ms("Unrelenting Shout", 0x00F0FF, 0xFFFFFF, 0.34, 0.64, 2.3, QuasarBeams, 1.34),
            ms("Dragon Aspect Gold", 0xFFD700, 0xFF4500, -0.26, 0.66, 1.65, PerimeterAura, 1.34),
        ),

        // Cosmic & Space (10)
        "supernova_blast" => spec(
            ms("Gamma Jet Collapse", 0x00E5FF, 0xFFFFFF, 0.42, 0.64, -1.9, QuasarBeams, 1.36),
            ms("Nebula Shock Ring", 0xFF007F, 0xFFE600, -0.18, 0.66, 2.05, VortexPulse, 1.38),
        ),
        "black_hole_gargantua" => spec(
            ms("Time Dilation Blueshift", 0x00E5FF, 0xFFFFFF, 0.50, 0.68, 0.35, VortexPulse, 1.34),
            ms("Quasar Jet Eruption", 0xFFD700, 0xFF2200, -0.06, 0.70, 2.0, QuasarBeams, 1.38),
        ),
        "pulsar_beam" => spec(
            ms("Millisecond Spin Over", 0xFFFFFF, 0x00FFFF, 0.08, 0.60, 2.5, QuasarBeams, 1.40),
            ms("Magnetar Violet Burst", 0xC084FC, 0xFF00AA, 0.32, 0.68, 1.85, ElectricArc, 1.36),
        ),
        "andromeda_drift" => spec(
            ms("Warp Drive Streak", 0x00FFFF, 0xFFFFFF, 0.22, 0.58, 2.2, LaserSweep, 1.30),
            ms("Galactic Core Mirror", 0xFFD700, 0xDA70D6, -0.32, 0.62, 0.48, MirrorSymmetry, 1.28),
        ),
        "blood_moon_eclipse" => spec(
            ms("Solar Corona Diamond", 0xFFFFFF, 0xFFD700, 0.14, 0.66, 1.85, PerimeterAura, 1.36),
            ms("Eclipse Umbra Pulse", 0x8B0000, 0xFF4500, -0.05, 0.64, 0.40, VortexPulse, 1.32),
        ),
        "meteor_shower" => spec(
            ms("Bolide Fireball Burst", 0xFF6600, 0xFFFFFF, -0.44, 0.64, 2.35, PlasmaOverdrive, 1.34),
            ms("Ion Tail Mirror", 0x00FFFF, 0x9B5DE5, 0.16, 0.58, -1.7, MirrorSymmetry, 1.30),
        ),
        "quantum_entanglement" => spec(
            ms("Spin Flip Superposition", 0x00F0FF, 0xFF0055, 0.50, 0.66, -1.9, DualZoneSplit, 1.32),
            ms("Wavefunction Collapse", 0xFFFFFF, 0x7B00FF, 0.18, 0.62, 2.2, ChromaticSplit, 1.36),
        ),
        "dark_matter_halo" => spec(
            ms("Cherenkov Detection", 0x00E5FF, 0xFFFFFF, 0.36, 0.66, 1.85, CrystalShimmer, 1.30),
            ms("Gravitational Lens", 0xD946EF, 0xFFD700, -0.22, 0.64, 0.42, VortexPulse, 1.30),
        ),
        "crab_nebula" => spec(
            ms("X-Ray Filament Flare", 0x00BFFF, 0xFFFFFF, 0.24, 0.58, 2.1, ElectricArc, 1.32),
            ms("Pulsar Heartbeat", 0x00FF7F, 0xFF4500, -0.18, 0.62, 1.85, RhythmStrobe, 1.34),
        ),
        "cosmic_microwave" => spec(
            ms("Big Bang Inflation", 0xFFFFFF, 0xFFDD00, 0.14, 0.56, 2.3, VortexPulse, 1.34),
            ms("Doppler Dipole Split", 0x0055FF, 0xFF2200, 0.38, 0.62, -1.6, DualZoneSplit, 1.30),
        ),

        // Neon & Music (10)
        "miami_vice_beach" => spec(
            ms("Vice Speedboat Cyan", 0x00FFFF, 0xFFFFFF, 0.12, 0.56, 2.1, LaserSweep, 1.30),
            ms("Art Deco Flamingo", 0xFF1493, 0xFFE600, -0.26, 0.64, 1.65, DualZoneSplit, 1.32),
        ),
        "las_vegas_strip" => spec(
            ms("Jackpot Bell Flash", 0xFFD700, 0xFFFFFF, 0.08, 0.58, 2.3, RhythmStrobe, 1.34),
            ms("Roulette Reverse Spin", 0xFF0033, 0x00FF66, -0.35, 0.64, -1.9, MirrorSymmetry, 1.32),
        ),
        "hong_kong_rain" => spec(
            ms("Kowloon Sign Surge", 0xFF0055, 0xFFE600, -0.18, 0.60, 2.1, ScanlineGlitch, 1.32),
            ms("Wet Asphalt Prism", 0x00E5FF, 0xFF00CC, 0.32, 0.62, 0.50, ChromaticSplit, 1.30),
        ),
        "lofi_hiphop_vibes" => spec(
            ms("Cassette Slow Tape", 0xFFB347, 0x6A5ACD, -0.12, 0.54, 0.42, CrystalShimmer, 1.20),
            ms("Midnight Study Neon", 0x00E5FF, 0xFF69B4, 0.36, 0.60, 1.25, PerimeterAura, 1.24),
        ),
        "darksynth_overdrive" => spec(
            ms("Chainsaw Synth Peak", 0xFF0022, 0xFFFFFF, -0.05, 0.68, 2.4, PlasmaOverdrive, 1.42),
            ms("Cyber Demon Invert", 0x00F0FF, 0x9B5DE5, 0.48, 0.72, -1.9, PolarityInvert, 1.38),
        ),
        "future_funk_disco" => spec(
            ms("Mirrorball Strobe", 0xFFFFFF, 0x00FFFF, 0.16, 0.56, 2.25, CrystalShimmer, 1.32),
            ms("City Pop Sunset", 0xFF69B4, 0xFFD700, -0.24, 0.60, -1.6, DualZoneSplit, 1.30),
        ),
        "acid_techno_303" => spec(
            ms("Resonance Squelch", 0xCCFF00, 0xFFFFFF, 0.08, 0.62, 2.45, ScanlineGlitch, 1.40),
            ms("Warehouse Strobe Invert", 0xFF00CC, 0x39FF14, 0.50, 0.70, 1.95, PolarityInvert, 1.40),
        ),
        "vapor_mall_nostalgia" => spec(
            ms("Fountain Prism Mist", 0x87CEEB, 0xFFFFFF, 0.10, 0.54, 0.45, CrystalShimmer, 1.22),
            ms("Food Court Sunset", 0xFF71CE, 0xFFDAB9, -0.28, 0.60, -1.4, DualZoneSplit, 1.24),
        ),
        "hyperpop_frenzy" => spec(
            ms("Bitcrush Overdrive", 0x00F0FF, 0xFFE600, 0.34, 0.58, 2.5, ChromaticSplit, 1.40),
            ms("Bubblegum Glitch Lock", 0xFF007F, 0xFFFFFF, -0.18, 0.66, -2.1, ScanlineGlitch, 1.38),
        ),
        "ambient_meditation" => spec(
            ms("Crown Chakra Gold", 0xFFD700, 0xE6E6FA, -0.30, 0.58, 0.38, VortexPulse, 1.20),
            ms("Lotus Mirror Calm", 0x20B2AA, 0xFFFFFF, 0.16, 0.54, 0.45, MirrorSymmetry, 1.20),
        ),

        // Food & Delicacies (10)
        "bocconotto_pastry" => spec(
            ms("Powdered Sugar Dust", 0xFFFFFF, 0xFFC846, 0.04, 0.54, 1.8, CrystalShimmer, 1.24),
            ms("Amarena Cherry Glaze", 0xB91C1C, 0xFFD700, -0.18, 0.66, 1.4, PerimeterAura, 1.30),
        ),
        "gelato_pistacchio" => spec(
            ms("Lemon Zest Swirl", 0xFFE600, 0xFFFDD0, -0.14, 0.56, 1.85, DualZoneSplit, 1.24),
            ms("Espresso Affogato", 0xD2691E, 0x93C572, -0.28, 0.62, 0.50, VortexPulse, 1.24),
        ),
        "espresso_crema_roast" => spec(
            ms("Golden Crema Steam", 0xFFD700, 0xFFF8DC, 0.08, 0.58, 1.85, PlasmaOverdrive, 1.26),
            ms("Double Shot Kick", 0xFF5500, 0xC49A45, -0.12, 0.64, 2.2, RhythmStrobe, 1.32),
        ),
        "matcha_latte_froth" => spec(
            ms("Whisked Foam Swirl", 0xFFFFF0, 0x8FBC8F, 0.05, 0.56, 1.75, VortexPulse, 1.22),
            ms("Sakura Matcha Split", 0xFFB7C5, 0x557A46, 0.45, 0.62, 0.48, DualZoneSplit, 1.24),
        ),
        "cotton_candy_swirl" => spec(
            ms("Carnival Sugar Rush", 0xFF69B4, 0x89CFF0, 0.25, 0.54, 2.15, MirrorSymmetry, 1.26),
            ms("Neon Fairground Glow", 0xFFE600, 0xFFFFFF, -0.22, 0.58, -1.65, CrystalShimmer, 1.28),
        ),
        "bubble_tea_boba" => spec(
            ms("Pearl Pop Bounce", 0xFFE600, 0xF5F5DC, 0.10, 0.56, 2.0, VortexPulse, 1.26),
            ms("Taro Milk Swirl", 0xC084FC, 0xF5F5DC, -0.35, 0.64, 0.50, DualZoneSplit, 1.26),
        ),
        "strawberry_mochi" => spec(
            ms("Berry Syrup Pop", 0xFF2442, 0xFFFFFF, -0.06, 0.58, 1.9, PlasmaOverdrive, 1.28),
            ms("Matcha Mochi Split", 0x7CF998, 0xFFB6C1, 0.42, 0.64, 0.52, DualZoneSplit, 1.26),
        ),
        "caramel_macchiato" => spec(
            ms("Torched Sugar Drizzle", 0xFFD700, 0xFFFFFF, 0.08, 0.58, 1.85, LaserSweep, 1.26),
            ms("Iced Vanilla Invert", 0xE0F7FF, 0xFFB347, 0.48, 0.66, 0.46, PolarityInvert, 1.26),
        ),
        "blue_raspberry_slush" => spec(
            ms("Brain Freeze Flash", 0xFFFFFF, 0x00FFFF, 0.06, 0.60, 2.2, CrystalShimmer, 1.32),
            ms("Cherry Slush Dual", 0xFF0055, 0x00BFFF, 0.46, 0.66, -1.8, DualZoneSplit, 1.32),
        ),
        "tiramisu_treviso" => spec(
            ms("Mascarpone Shimmer", 0xFFF8DC, 0xFFFFFF, 0.06, 0.56, 1.7, CrystalShimmer, 1.22),
            ms("Marsala Amber Glow", 0xD97706, 0x8B5A2B, -0.10, 0.62, 0.48, PerimeterAura, 1.26),
        ),

        // Fantasy & Myth (10)
        "phoenix_rebirth" => spec(
            ms("Supernova Ash Rise", 0xFFD700, 0xFFFFFF, 0.10, 0.62, 2.15, PlasmaOverdrive, 1.36),
            ms("Azure Spirit Flame", 0x00C8FF, 0xFFD700, 0.50, 0.70, -1.7, QuasarBeams, 1.34),
        ),
        "atlantis_sunken" => spec(
            ms("Trident Lightning", 0x00FFFF, 0xFFFFFF, 0.12, 0.60, 2.1, ElectricArc, 1.30),
            ms("Royal Orichalcum", 0xFFD700, 0x00CED1, -0.35, 0.64, 0.50, PerimeterAura, 1.28),
        ),
        "valhalla_glory" => spec(
            ms("Bifrost Bridge Flare", 0x00E5FF, 0xFF00AA, 0.30, 0.58, 2.1, ChromaticSplit, 1.32),
            ms("Mjolnir Thunder Strike", 0xFFFFFF, 0x60A5FA, 0.12, 0.64, 1.9, ElectricArc, 1.36),
        ),
        "draconic_breath" => spec(
            ms("Elder Blue Breath", 0x00C8FF, 0xFFFFFF, 0.50, 0.72, 2.15, PlasmaOverdrive, 1.36),
            ms("Hoard Gold Barrier", 0xFFD700, 0xFF4500, 0.12, 0.66, 1.55, PerimeterAura, 1.34),
        ),
        "enchanted_forest" => spec(
            ms("Fairy Dust Burst", 0xFFD700, 0xFFFFFF, 0.18, 0.56, 2.0, CrystalShimmer, 1.28),
            ms("Moonwell Mirror", 0x00E5FF, 0x8A2BE2, 0.34, 0.62, 0.45, MirrorSymmetry, 1.26),
        ),
        "infernal_abyss" => spec(
            ms("Soulfire Cyan Rift", 0x00E5FF, 0xFFFFFF, 0.48, 0.72, 2.05, ElectricArc, 1.36),
            ms("Brimstone Eclipse", 0xFFCC00, 0xFF0000, 0.08, 0.68, 1.85, VortexPulse, 1.40),
        ),
        "celestial_sanctuary" => spec(
            ms("Seraphim Sunbeam", 0xFFFFFF, 0xFFD700, 0.04, 0.58, 1.8, QuasarBeams, 1.30),
            ms("Cathedral Azure Halo", 0x38BDF8, 0xFFFFFF, 0.16, 0.60, 0.42, PerimeterAura, 1.26),
        ),
        "necromancer_curse" => spec(
            ms("Soul Harvest Surge", 0x00FF66, 0xFFFFFF, 0.10, 0.62, 2.1, VortexPulse, 1.34),
            ms("Lich Violet Seal", 0xA855F7, 0x00FF99, -0.28, 0.68, -1.5, PerimeterAura, 1.32),
        ),
        "eldritch_void" => spec(
            ms("Madness Rift Invert", 0x00FF99, 0xFF00AA, 0.38, 0.68, -1.8, PolarityInvert, 1.34),
            ms("Astral Eye Lock", 0x9B5DE5, 0xFFFFFF, 0.18, 0.62, 0.38, VortexPulse, 1.30),
        ),
        "alchemical_transmutation" => spec(
            ms("Philosopher Ruby Surge", 0xFF0044, 0xFFD700, -0.18, 0.64, 2.0, PlasmaOverdrive, 1.34),
            ms("Quicksilver Mirror", 0xE2E8F0, 0x00E5FF, 0.35, 0.62, -1.5, MirrorSymmetry, 1.30),
        ),

        // Holidays & Seasons (10)
        "halloween_spook" => spec(
            ms("Ghostly Ectoplasm", 0x00FF44, 0xFFFFFF, 0.30, 0.64, 2.05, ScanlineGlitch, 1.34),
            ms("Wicked Blood Moon", 0xFF0033, 0xFF8800, -0.14, 0.68, 1.75, RhythmStrobe, 1.36),
        ),
        "christmas_glow" => spec(
            ms("Treetop Star Burst", 0xFFD700, 0xFFFFFF, 0.10, 0.56, 1.9, CrystalShimmer, 1.28),
            ms("Candy Cane Alternate", 0xFF0033, 0xFFFFFF, -0.04, 0.64, 1.6, DualZoneSplit, 1.30),
        ),
        "new_years_sparkler" => spec(
            ms("Midnight Countdown", 0xFFFFFF, 0xFFD700, 0.08, 0.58, 2.35, RhythmStrobe, 1.36),
            ms("Champagne Prism", 0x00FFFF, 0xFF00AA, 0.34, 0.60, 1.75, CrystalShimmer, 1.32),
        ),
        "valentines_romance" => spec(
            ms("Heartbeat Pulse", 0xFF1493, 0xFFFFFF, 0.04, 0.58, 1.9, VortexPulse, 1.28),
            ms("Champagne Blush", 0xFFD700, 0xFFC0CB, -0.22, 0.60, 0.45, CrystalShimmer, 1.24),
        ),
        "st_patricks_luck" => spec(
            ms("Pot of Gold Burst", 0xFFD700, 0xFFFFFF, -0.26, 0.62, 2.0, CrystalShimmer, 1.30),
            ms("Rainbow End Split", 0x00FF66, 0x00E5FF, 0.24, 0.58, -1.65, DualZoneSplit, 1.28),
        ),
        "midsummer_night" => spec(
            ms("Solstice Sunbeam", 0xFFD700, 0xFFFFFF, 0.08, 0.56, 1.8, QuasarBeams, 1.28),
            ms("Firefly Twilight", 0x8B5CF6, 0xADFF2F, 0.24, 0.60, 0.46, CrystalShimmer, 1.26),
        ),
        "dia_de_muertos" => spec(
            ms("Marigold Altar Glow", 0xFF8800, 0xFFFF00, 0.06, 0.58, 1.95, PerimeterAura, 1.30),
            ms("Papel Picado Flip", 0xE0115F, 0x00E5FF, 0.42, 0.62, -1.6, MirrorSymmetry, 1.30),
        ),
        "hanami_picnic" => spec(
            ms("Lantern Evening Rose", 0xFF69B4, 0xFFD700, -0.14, 0.58, 0.45, CrystalShimmer, 1.24),
            ms("Spring Wind Sweep", 0xFFFFFF, 0xFFB7C5, 0.08, 0.54, 2.1, LaserSweep, 1.24),
        ),
        "cyber_carnival" => spec(
            ms("Samba Laser Frenzy", 0x00FFCC, 0xFFE600, 0.28, 0.56, 2.35, RhythmStrobe, 1.36),
            ms("Parade Mirror Burst", 0xFF0055, 0x7B00FF, -0.22, 0.62, -1.85, MirrorSymmetry, 1.32),
        ),
        "winter_solstice" => spec(
            ms("Crackling Hearth Flare", 0xFF851B, 0xFFD700, -0.45, 0.66, 1.9, PlasmaOverdrive, 1.30),
            ms("Longest Night Frost", 0xE0F2FE, 0x38BDF8, 0.12, 0.60, 0.36, CrystalShimmer, 1.24),
        ),

        // Artistic & Abstract (10)
        "mondrian_grid" => spec(
            ms("Primary Axis Swap", 0xFF0000, 0x0000FF, 0.33, 0.60, 1.85, DualZoneSplit, 1.32),
            ms("De Stijl Mirror", 0xFFFF00, 0xFFFFFF, -0.25, 0.58, -1.5, MirrorSymmetry, 1.30),
        ),
        "vapor_noir" => spec(
            ms("Headlight Neon Sweep", 0x00FFFF, 0xFFFFFF, 0.38, 0.62, 2.1, LaserSweep, 1.32),
            ms("Crime Scene Siren", 0xFF0055, 0x0088FF, -0.18, 0.68, 1.85, RhythmStrobe, 1.34),
        ),
        "synth_grid_runner" => spec(
            ms("Turbo Wireframe Cyan", 0x00FFFF, 0xFFFFFF, 0.26, 0.58, 2.25, LaserSweep, 1.32),
            ms("Outrun Invert Glitch", 0xFF0088, 0xFFE600, 0.50, 0.68, -1.9, ScanlineGlitch, 1.36),
        ),
        "pixel_dungeon" => spec(
            ms("Mana Potion Surge", 0x0080FF, 0xFFFFFF, 0.44, 0.64, 2.0, VortexPulse, 1.32),
            ms("Boss Loot Gold", 0xFFD700, 0xFF4500, -0.12, 0.64, 1.75, PerimeterAura, 1.32),
        ),
        "cmyk_halftone" => spec(
            ms("Registration Offset", 0x00FFFF, 0xFF00FF, 0.25, 0.52, 2.0, ChromaticSplit, 1.32),
            ms("Press Invert Proof", 0xFFFF00, 0xFFFFFF, 0.50, 0.64, -1.7, PolarityInvert, 1.34),
        ),
        "oil_slick_sheen" => spec(
            ms("Iridescent Angle Shift", 0x00FF99, 0xFF0055, 0.35, 0.50, 1.9, ChromaticSplit, 1.30),
            ms("Liquid Chrome Mirror", 0xE2E8F0, 0x00E5FF, 0.14, 0.56, -1.5, MirrorSymmetry, 1.28),
        ),
        "kaleidoscope_dream" => spec(
            ms("Facet Rotate Reverse", 0xFF0099, 0x00FFCC, 0.28, 0.48, -2.1, MirrorSymmetry, 1.32),
            ms("Crystal Prism Split", 0xFFCC00, 0x9900FF, -0.32, 0.56, 2.0, ChromaticSplit, 1.34),
        ),
        "glitch_matrix_crt" => spec(
            ms("Shadow Mask Split", 0x00FF66, 0xFF0033, 0.24, 0.60, 2.4, ChromaticSplit, 1.38),
            ms("Degauss Coil Invert", 0xFFFFFF, 0x0066FF, 0.50, 0.72, -2.1, ScanlineGlitch, 1.40),
        ),
        "prism_dispersion" => spec(
            ms("Double Refraction", 0xFFFFFF, 0x00F0FF, 0.30, 0.44, 2.2, ChromaticSplit, 1.32),
            ms("Spectrum Symmetry", 0x8B00FF, 0xFFE600, 0.50, 0.52, -1.7, MirrorSymmetry, 1.32),
        ),
        "arcobocconotto_master" => spec(
            ms("Maestro Forte Surge", 0xFFC846, 0xFFFFFF, 0.20, 0.46, 2.15, PlasmaOverdrive, 1.34),
            ms("Symphony Grand Mirror", 0xFF007F, 0x00F0FF, -0.30, 0.54, -1.75, MirrorSymmetry, 1.34),
        ),

        _ => return None,
    };
    Some(s)
}

pub fn has_bespoke_modifier_spec(theme_id: &str) -> bool {
    lookup_bespoke_spec(theme_id).is_some()
}

pub fn get_theme_modifier_spec(theme_id: &str) -> ThemeModifierSpec {
    lookup_bespoke_spec(theme_id).unwrap_or(DEFAULT_FALLBACK_SPEC)
}

#[derive(Debug, Clone)]
pub struct ModifierDriver {
    theme_id: String,
    spec: ThemeModifierSpec,
    shift_w: f64,
    caps_w: f64,
    shift_side: i8,
    prev_shift: bool,
    prev_caps: bool,
    burst_t: f64,
    burst_color: Color,
    burst_origin_col: f64,
}

impl ModifierDriver {
    pub fn new(theme_id: &str) -> Self {
        let spec = get_theme_modifier_spec(theme_id);
        Self {
            theme_id: theme_id.to_string(),
            spec,
            shift_w: 0.0,
            caps_w: 0.0,
            shift_side: 0,
            prev_shift: false,
            prev_caps: false,
            burst_t: 0.0,
            burst_color: spec.shift.primary,
            burst_origin_col: 1.0,
        }
    }

    pub fn theme_id(&self) -> &str {
        &self.theme_id
    }

    pub fn set_theme(&mut self, theme_id: &str) {
        if self.theme_id != theme_id {
            self.theme_id.clear();
            self.theme_id.push_str(theme_id);
            self.spec = get_theme_modifier_spec(theme_id);
        }
    }

    pub fn spec(&self) -> ThemeModifierSpec {
        self.spec
    }

    pub fn step(&mut self, dt: f64) {
        let (shift_held, shift_side, caps_lock) = read_modifier_keys();
        self.step_with_state(dt, shift_held, shift_side, caps_lock);
    }

    pub fn step_with_state(&mut self, dt: f64, shift_held: bool, shift_side: i8, caps_lock: bool) {
        let dt = dt.clamp(0.0, 0.25);
        self.shift_side = shift_side;

        if shift_held && !self.prev_shift {
            self.burst_t = 1.0;
            self.burst_color = self.spec.shift.primary;
            self.burst_origin_col = if shift_side > 0 { 14.0 } else { 1.0 };
        } else if caps_lock && !self.prev_caps {
            self.burst_t = 1.0;
            self.burst_color = self.spec.caps.primary;
            self.burst_origin_col = 1.0;
        }
        self.prev_shift = shift_held;
        self.prev_caps = caps_lock;

        let shift_target = if shift_held { 1.0 } else { 0.0 };
        let shift_tau = if shift_held { 0.12 } else { 0.22 };
        let shift_alpha = (dt / shift_tau).min(1.0);
        self.shift_w += (shift_target - self.shift_w) * shift_alpha;
        if !shift_held && self.shift_w < 0.004 {
            self.shift_w = 0.0;
        } else if shift_held && self.shift_w > 0.996 {
            self.shift_w = 1.0;
        }

        let caps_target = if caps_lock { 1.0 } else { 0.0 };
        let caps_tau = if caps_lock { 0.22 } else { 0.28 };
        let caps_alpha = (dt / caps_tau).min(1.0);
        self.caps_w += (caps_target - self.caps_w) * caps_alpha;
        if !caps_lock && self.caps_w < 0.004 {
            self.caps_w = 0.0;
        } else if caps_lock && self.caps_w > 0.996 {
            self.caps_w = 1.0;
        }

        if self.burst_t > 0.0 {
            self.burst_t = (self.burst_t - dt / 0.42).max(0.0);
            if self.burst_t < 0.004 {
                self.burst_t = 0.0;
            }
        }
    }

    #[inline]
    pub fn is_active(&self) -> bool {
        self.shift_w > 0.004 || self.caps_w > 0.004 || self.burst_t > 0.004
    }

    pub fn speed_mult(&self) -> f64 {
        if self.shift_w <= 0.004 && self.caps_w <= 0.004 {
            return 1.0;
        }
        let s_part = 1.0 + (self.spec.shift.speed_mult - 1.0) * self.shift_w;
        let c_part = 1.0 + (self.spec.caps.speed_mult - 1.0) * self.caps_w;
        (s_part * c_part).clamp(-2.6, 2.6)
    }

    #[inline]
    pub fn effective_dt(&self, dt: f64) -> f64 {
        dt * self.speed_mult()
    }

    pub fn transform_palette(&self, palette: &[Color]) -> Vec<Color> {
        if !self.is_active() {
            return palette.to_vec();
        }
        palette
            .iter()
            .map(|&c| {
                let mut out = c;
                if self.caps_w > 0.004 {
                    out = remap_color_style(out, &self.spec.caps, self.caps_w);
                }
                if self.shift_w > 0.004 {
                    out = remap_color_style(out, &self.spec.shift, self.shift_w);
                }
                out
            })
            .collect()
    }

    pub fn apply_to_zones(&self, zones: &mut HashMap<usize, Vec<Color>>, t: f64) {
        if !self.is_active() {
            return;
        }
        for (&zi, buf) in zones.iter_mut() {
            if buf.is_empty() {
                continue;
            }
            // 1. Color remap (preserves exact Color::BLACK troughs for high-contrast FFT modes).
            for px in buf.iter_mut() {
                if px.is_black() {
                    continue;
                }
                let mut c = *px;
                if self.caps_w > 0.004 {
                    c = remap_color_style(c, &self.spec.caps, self.caps_w);
                }
                if self.shift_w > 0.004 {
                    c = remap_color_style(c, &self.spec.shift, self.shift_w);
                }
                *px = c;
            }

            // 2. Spatial & kinematic animation overlays.
            if zi == KEYBOARD_ZONE && buf.len() >= 126 {
                if self.caps_w > 0.004 {
                    apply_spatial_mod_keyboard(
                        buf,
                        &self.spec.caps,
                        self.caps_w,
                        0,
                        t,
                    );
                }
                if self.shift_w > 0.004 {
                    apply_spatial_mod_keyboard(
                        buf,
                        &self.spec.shift,
                        self.shift_w,
                        self.shift_side,
                        t,
                    );
                }
                if self.burst_t > 0.004 {
                    apply_edge_burst_keyboard(buf, self.burst_t, self.burst_color, self.burst_origin_col);
                }
            } else {
                if self.caps_w > 0.004 {
                    apply_spatial_mod_strip(buf, &self.spec.caps, self.caps_w, t);
                }
                if self.shift_w > 0.004 {
                    apply_spatial_mod_strip(buf, &self.spec.shift, self.shift_w, t);
                }
                if self.burst_t > 0.004 {
                    let pulse = (self.burst_t * self.burst_t).clamp(0.0, 1.0) * 0.72;
                    for px in buf.iter_mut() {
                        *px = px.blend(self.burst_color.blend(Color::WHITE, 0.35), pulse);
                    }
                }
            }
        }
    }
}

fn remap_color_style(c: Color, style: &ModifierStyle, weight: f64) -> Color {
    if c.is_black() || weight <= 0.004 {
        return c;
    }
    let w = weight.clamp(0.0, 1.0);
    let (h, s, v) = c.to_hsv_unit();
    let shifted_h = (h + style.hue_shift * w).rem_euclid(1.0);
    let contrast_v = v.powf(1.0 / style.contrast_boost.clamp(1.0, 1.6).powf(w * 0.55));
    let shifted = Color::from_hsv_unit(shifted_h, (s * (1.0 + 0.14 * w)).clamp(0.0, 1.0), contrast_v.clamp(0.0, 1.0));
    let target = if v > 0.68 {
        style.primary.blend(style.secondary, ((v - 0.68) / 0.32).clamp(0.0, 1.0))
    } else {
        style.primary.scale((0.35 + v * 0.95).clamp(0.0, 1.0))
    };
    shifted.blend(target, (style.color_mix * w).clamp(0.0, 1.0))
}

fn apply_spatial_mod_keyboard(
    buf: &mut [Color],
    style: &ModifierStyle,
    w: f64,
    shift_side: i8,
    t: f64,
) {
    let w = w.clamp(0.0, 1.0);
    match style.anim_mod {
        AnimMod::ColorShift => {}
        AnimMod::MirrorSymmetry => {
            let src = buf[..126].to_vec();
            for row in 0..6usize {
                for col in 0..21usize {
                    let mirror_col = 20 - col;
                    let idx = row * 21 + col;
                    let m = src[row * 21 + mirror_col];
                    let mut c = src[idx].blend(m, 0.55 * w);
                    if (col as f64 - 10.0).abs() <= 1.2 {
                        let shimmer = 0.5 + 0.5 * (t * 6.0 + row as f64 * 0.8).sin();
                        c = c.blend(style.secondary, shimmer * 0.45 * w);
                    }
                    buf[idx] = c;
                }
            }
        }
        AnimMod::ChromaticSplit => {
            let src = buf[..126].to_vec();
            for row in 0..6usize {
                for col in 0..21usize {
                    let left = src[row * 21 + col.saturating_sub(1)];
                    let mid = src[row * 21 + col];
                    let right = src[row * 21 + (col + 1).min(20)];
                    let split = Color::new(left.r, mid.g, right.b);
                    buf[row * 21 + col] = mid.blend(split, 0.88 * w);
                }
            }
        }
        AnimMod::LaserSweep => {
            let dir = if shift_side > 0 { -1.0 } else { 1.0 };
            let beam_x = (t * 14.0 * dir).rem_euclid(26.0) - 2.5;
            for row in 0..6usize {
                for col in 0..21usize {
                    let proj = col as f64 + (row as f64 - 2.5) * 0.45;
                    let d = (proj - beam_x).abs();
                    if d < 2.2 {
                        let glow = ((1.0 - d / 2.2).powf(1.8)) * w;
                        let lc = if d < 0.7 {
                            style.secondary.blend(Color::WHITE, 0.55)
                        } else {
                            style.primary
                        };
                        let idx = row * 21 + col;
                        buf[idx] = buf[idx].blend(lc, glow * 0.90);
                    }
                }
            }
        }
        AnimMod::ScanlineGlitch => {
            let src = buf[..126].to_vec();
            let tick = (t * 22.0).floor() as i64;
            for row in 0..6usize {
                let trig = ((tick * 13 + row as i64 * 7).rem_euclid(11)) as f64;
                let off = if trig < 3.0 {
                    if (tick + row as i64) % 2 == 0 { 1isize } else { -1 }
                } else {
                    0
                };
                for col in 0..21usize {
                    let sc = (col as isize + off).rem_euclid(21) as usize;
                    let mut c = src[row * 21 + col].blend(src[row * 21 + sc], 0.85 * w);
                    if trig < 1.5 && ((col as i64 + tick).rem_euclid(5) == 0) {
                        c = c.blend(style.secondary, 0.70 * w);
                    }
                    buf[row * 21 + col] = c;
                }
            }
        }
        AnimMod::ElectricArc => {
            for col in 0..21usize {
                let cf = col as f64;
                let ridge = 2.5
                    + (cf * 0.9 + t * 24.0).sin() * 1.4
                    + (cf * 2.1 - t * 37.0).cos() * 0.9;
                for row in 0..6usize {
                    let d = (row as f64 - ridge).abs();
                    if d < 1.25 {
                        let bolt = (1.0 - d / 1.25).powf(1.8) * w;
                        let ac = style.secondary.blend(Color::WHITE, bolt * 0.65);
                        let idx = row * 21 + col;
                        buf[idx] = buf[idx].blend(ac, bolt * 0.85);
                    }
                }
            }
        }
        AnimMod::VortexPulse => {
            let phase = (t * 1.9).rem_euclid(1.0);
            let ring_r = phase * 11.5;
            for row in 0..6usize {
                for col in 0..21usize {
                    let dist = (col as f64 - 9.5).hypot((row as f64 - 2.5) * 1.7);
                    let bd = (dist - ring_r).abs();
                    if bd < 1.9 {
                        let env = (1.0 - bd / 1.9).powf(1.5) * (1.0 - phase * 0.65) * w;
                        let idx = row * 21 + col;
                        let rc = if bd < 0.6 {
                            style.secondary.blend(Color::WHITE, 0.35)
                        } else {
                            style.primary
                        };
                        buf[idx] = buf[idx].blend(rc, env * 0.85);
                    }
                }
            }
        }
        AnimMod::PerimeterAura => {
            let pulse = 0.65 + 0.35 * (t * 5.2).sin();
            for row in 0..6usize {
                for col in 0..21usize {
                    let is_edge = row == 0 || row == 5 || col == 0 || col == 19 || col == 20;
                    if is_edge {
                        let flow = 0.5 + 0.5 * ((col as f64 * 0.35 + row as f64 * 0.6 - t * 6.0).sin());
                        let ec = style.primary.blend(style.secondary, flow);
                        let idx = row * 21 + col;
                        buf[idx] = buf[idx].blend(ec, (0.58 + 0.28 * pulse) * w);
                    }
                }
            }
        }
        AnimMod::QuasarBeams => {
            let pulse = 0.55 + 0.45 * (t * 7.5).sin().abs();
            for row in 0..6usize {
                for col in 0..21usize {
                    let dr = (row as f64 - 2.5).abs();
                    let dc = (col as f64 - 9.5).abs();
                    let beam = if dr < 0.8 {
                        (1.0 - dr / 0.8) * (0.45 + 0.55 * pulse)
                    } else if dc < 1.2 {
                        (1.0 - dc / 1.2) * (0.40 + 0.60 * pulse)
                    } else {
                        0.0
                    };
                    if beam > 0.0 {
                        let idx = row * 21 + col;
                        let core = if dr < 0.8 && dc < 1.5 {
                            Color::WHITE
                        } else {
                            style.secondary
                        };
                        buf[idx] = buf[idx].blend(core, (beam * 0.78 * w).clamp(0.0, 1.0));
                    }
                }
            }
        }
        AnimMod::CrystalShimmer => {
            let frame = (t * 10.0).floor() as u64;
            for row in 0..6usize {
                for col in 0..21usize {
                    let idx = row * 21 + col;
                    if buf[idx].is_black() {
                        continue;
                    }
                    let mut x = (idx as u64).wrapping_mul(0x9e3779b9) ^ frame.wrapping_mul(0xbf58476d);
                    x ^= x >> 16;
                    if (x % 17) == 0 {
                        buf[idx] = buf[idx].blend(style.secondary.blend(Color::WHITE, 0.55), 0.78 * w);
                    }
                }
            }
        }
        AnimMod::PlasmaOverdrive => {
            for px in buf.iter_mut().take(126) {
                if px.is_black() {
                    continue;
                }
                let (_, _, v) = px.to_hsv_unit();
                if v > 0.52 {
                    let lift = ((v - 0.52) / 0.48).powf(1.25) * w;
                    *px = px.blend(style.secondary.blend(Color::WHITE, 0.42), lift * 0.78);
                } else {
                    *px = px.scale(1.0 - 0.22 * w);
                }
            }
        }
        AnimMod::RhythmStrobe => {
            let gate = ((t * 11.0).sin() * 0.5 + 0.5).powf(3.0);
            if gate > 0.25 {
                let flash = ((gate - 0.25) / 0.75) * w;
                for row in 0..6usize {
                    for col in 0..21usize {
                        let idx = row * 21 + col;
                        if (col + row) % 2 == 0 || gate > 0.78 {
                            buf[idx] = buf[idx].blend(style.secondary.blend(Color::WHITE, 0.45), flash * 0.72);
                        }
                    }
                }
            }
        }
        AnimMod::PolarityInvert => {
            for px in buf.iter_mut().take(126) {
                if px.is_black() {
                    continue;
                }
                let inv = Color::new(255 - px.r, 255 - px.g, 255 - px.b);
                let breach = inv.blend(style.primary, 0.55);
                *px = px.blend(breach, 0.72 * w);
            }
        }
        AnimMod::DualZoneSplit => {
            let split_col = 10.0 + (t * 2.4).sin() * 2.2;
            for row in 0..6usize {
                for col in 0..21usize {
                    let idx = row * 21 + col;
                    let cf = col as f64;
                    let d = (cf - split_col).abs();
                    if d < 0.75 {
                        buf[idx] = buf[idx].blend(Color::WHITE, (1.0 - d / 0.75) * 0.85 * w);
                    } else if !buf[idx].is_black() {
                        let tgt = if cf < split_col { style.primary } else { style.secondary };
                        buf[idx] = buf[idx].blend(tgt, 0.55 * w);
                    }
                }
            }
        }
    }
}

fn apply_spatial_mod_strip(buf: &mut [Color], style: &ModifierStyle, w: f64, t: f64) {
    let n = buf.len();
    if n == 0 {
        return;
    }
    let pulse = 0.5 + 0.5 * (t * 5.0).sin();
    let accent = style.primary.blend(style.secondary, pulse);
    match style.anim_mod {
        AnimMod::ColorShift => {}
        AnimMod::PerimeterAura | AnimMod::QuasarBeams => {
            for px in buf.iter_mut() {
                *px = px.blend(accent, 0.52 * w);
            }
        }
        AnimMod::RhythmStrobe => {
            let gate = ((t * 11.0).sin() * 0.5 + 0.5).powf(3.0);
            for px in buf.iter_mut() {
                *px = px.blend(style.secondary.blend(Color::WHITE, 0.4), gate * 0.68 * w);
            }
        }
        AnimMod::PolarityInvert => {
            for px in buf.iter_mut() {
                if !px.is_black() {
                    let inv = Color::new(255 - px.r, 255 - px.g, 255 - px.b);
                    *px = px.blend(inv.blend(style.primary, 0.5), 0.65 * w);
                }
            }
        }
        _ => {
            let denom = n.max(1) as f64;
            for (i, px) in buf.iter_mut().enumerate() {
                if px.is_black() {
                    continue;
                }
                let wave = 0.5 + 0.5 * ((i as f64 / denom) * std::f64::consts::TAU - t * 4.5).sin();
                *px = px.blend(style.primary.blend(style.secondary, wave), 0.42 * w);
            }
        }
    }
}

fn apply_edge_burst_keyboard(buf: &mut [Color], burst_t: f64, color: Color, origin_col: f64) {
    let progress = 1.0 - burst_t;
    let ring_r = progress * 21.0;
    let fade = (burst_t * burst_t).clamp(0.0, 1.0);
    let origin_row = if origin_col <= 2.0 { 3.5 } else { 4.0 };
    for row in 0..6usize {
        for col in 0..21usize {
            let d = (col as f64 - origin_col).hypot((row as f64 - origin_row) * 1.45);
            let bd = (d - ring_r).abs();
            if bd < 2.2 {
                let env = (1.0 - bd / 2.2).powf(1.4) * fade;
                let bc = if bd < 0.7 {
                    color.blend(Color::WHITE, 0.62)
                } else {
                    color
                };
                let idx = row * 21 + col;
                buf[idx] = buf[idx].blend(bc, (env * 0.92).clamp(0.0, 1.0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_profiles::GAME_TACTICAL_THEMES;
    use crate::reactive::REACTIVE_THEMES;
    use crate::themes::ALL_THEMES;
    use arco_media::MUSIC_THEMES;

    #[test]
    fn every_animated_and_reactive_theme_has_bespoke_shift_and_caps_specs() {
        let mut checked = 0usize;
        let mut assert_id = |id: &str| {
            assert!(
                has_bespoke_modifier_spec(id),
                "missing bespoke Shift/Caps modifier spec for '{id}'"
            );
            let s = get_theme_modifier_spec(id);
            assert_ne!(s.shift.name, s.caps.name, "Shift and Caps names match on '{id}'");
            assert!(
                s.shift.primary != s.caps.primary || s.shift.anim_mod != s.caps.anim_mod,
                "Shift and Caps look identical on '{id}'"
            );
            checked += 1;
        };

        for t in ALL_THEMES { assert_id(t.id); }
        for t in REACTIVE_THEMES { assert_id(t.id); }
        for t in GAME_TACTICAL_THEMES { assert_id(t.id); }
        for t in MUSIC_THEMES { assert_id(t.id); }
        for id in [
            "weather_live", "weather_metrics", "weather_ambient", "weather_continuous",
            "weather_thunderstorm", "weather_blizzard", "weather_rain",
            "weather_semaphore", "weather_aurora_solar",
        ] {
            assert_id(id);
        }
        for id in [
            "argb_runner", "fleet_runner", "cyberpunk", "matrix", "synthwave", "aurora",
            "supernova", "abyss", "magma", "ice_shard", "tokyo_pastel", "candlelight",
            "rainbow_wave", "glitch", "hyper_strobe", "pulse", "firefly_chase",
            "miku", "miku_snake", "rainbow_chain", "rainbow_chase", "rainbow_coarse",
            "rainbow_stepped", "random_chase", "rainbow_random", "random_chain",
            "miku_vocaloid", "miku_diva", "miku_concert", "hatsune_miku",
        ] {
            assert_id(id);
        }
        assert!(checked >= 190, "expected >= 190 bespoke entries checked, got {checked}");
    }

    #[test]
    fn modifier_driver_noop_when_idle_and_transforms_shift_caps_and_combo() {
        let base_kbd: Vec<Color> = (0..126)
            .map(|i| Color::from_hsv_unit((i % 21) as f64 / 21.0, 0.85, 0.75))
            .collect();
        let make_zones = || {
            let mut m = HashMap::new();
            m.insert(KEYBOARD_ZONE, base_kbd.clone());
            m.insert(0, vec![Color::new(40, 120, 220); 5]);
            m
        };

        // Idle must be an exact no-op
        let mut drv_idle = ModifierDriver::new("key_gravity_well");
        drv_idle.step_with_state(0.03, false, 0, false);
        assert!(!drv_idle.is_active());
        let mut z_idle = make_zones();
        drv_idle.apply_to_zones(&mut z_idle, 1.5);
        assert_eq!(z_idle[&KEYBOARD_ZONE], base_kbd);

        // Shift active -> distinct output & negative reverse speed on gravity well
        let mut drv_shift = ModifierDriver::new("key_gravity_well");
        for _ in 0..20 {
            drv_shift.step_with_state(0.05, true, -1, false);
        }
        assert!(drv_shift.is_active());
        assert!(drv_shift.speed_mult() < -1.0);
        let mut z_shift = make_zones();
        drv_shift.apply_to_zones(&mut z_shift, 1.5);
        assert_ne!(z_shift[&KEYBOARD_ZONE], base_kbd);

        // Caps active -> distinct from base and Shift
        let mut drv_caps = ModifierDriver::new("key_gravity_well");
        for _ in 0..20 {
            drv_caps.step_with_state(0.05, false, 0, true);
        }
        let mut z_caps = make_zones();
        drv_caps.apply_to_zones(&mut z_caps, 1.5);
        assert_ne!(z_caps[&KEYBOARD_ZONE], base_kbd);
        assert_ne!(z_caps[&KEYBOARD_ZONE], z_shift[&KEYBOARD_ZONE]);

        // Both Shift + Caps active -> combo overdrive distinct from both singles
        let mut drv_combo = ModifierDriver::new("key_gravity_well");
        for _ in 0..20 {
            drv_combo.step_with_state(0.05, true, 1, true);
        }
        let mut z_combo = make_zones();
        drv_combo.apply_to_zones(&mut z_combo, 1.5);
        assert_ne!(z_combo[&KEYBOARD_ZONE], z_shift[&KEYBOARD_ZONE]);
        assert_ne!(z_combo[&KEYBOARD_ZONE], z_caps[&KEYBOARD_ZONE]);

        // Spatial check: ChromaticSplit offsets R/B channels across columns
        let mut buf = vec![Color::BLACK; 126];
        buf[2 * 21 + 5] = Color::new(255, 0, 255);
        let split_style = ms("Test Split", 0xFFFFFF, 0xFFFFFF, 0.0, 0.0, 1.0, AnimMod::ChromaticSplit, 1.0);
        apply_spatial_mod_keyboard(&mut buf, &split_style, 1.0, 0, 0.5);
        assert_eq!(buf[2 * 21 + 6].r, 224, "red shifted right from col 5 -> 6");
        assert_eq!(buf[2 * 21 + 4].b, 224, "blue shifted left from col 5 -> 4");

        // Spatial check: MirrorSymmetry copies col 2 -> col 18
        let mut mbuf = vec![Color::BLACK; 126];
        mbuf[1 * 21 + 2] = Color::new(0, 200, 255);
        let mir_style = ms("Test Mirror", 0x00F0FF, 0xFFFFFF, 0.0, 0.0, 1.0, AnimMod::MirrorSymmetry, 1.0);
        apply_spatial_mod_keyboard(&mut mbuf, &mir_style, 1.0, 0, 0.5);
        assert!(mbuf[1 * 21 + 18].b > 100);

        // Spatial check: PerimeterAura lights border without touching center
        let mut pbuf = vec![Color::BLACK; 126];
        let per_style = ms("Test Perim", 0xFF0055, 0xFFE600, 0.0, 0.0, 1.0, AnimMod::PerimeterAura, 1.0);
        apply_spatial_mod_keyboard(&mut pbuf, &per_style, 1.0, 0, 0.5);
        assert!(!pbuf[0].is_black());
        assert!(pbuf[2 * 21 + 10].is_black());
    }
}
