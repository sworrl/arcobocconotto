use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::watch;

use arco_core::Color;
use arco_hid::{Fleet, KEYBOARD_ZONE};

use crate::modifiers::ModifierDriver;
use crate::themes::{
    blend_palette, smooth_lift_palette, MotionType, ThemeDef, ARGB_ZONES, GPU_ZONE,
    MOBO_ONBOARD_ZONE, RAM_ZONES,
};

pub static GAME_TACTICAL_THEMES: &[ThemeDef] = &[
    ThemeDef { id: "game_generative", name: "Bespoke Generative Game Wave (Per-Game & Per-Event)", category: "Gaming Legends", description: "Deterministic heuristic + procedural wave theme synthesized uniquely for each game and input event", palette_hex: &["00F0FF", "FF00D0", "FFD700", "00FF66"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "game_bg3_tactical", name: "Baldur's Gate 3 (Tactical HUD)", category: "Gaming Legends", description: "Astral Prism violet & Balduran gold wave with illuminated spell hotbar, party F1-F4, and turn-based keys", palette_hex: &["8A2BE2", "D4AF37", "B4145A", "00E1FF"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "game_beamng_telemetry", name: "BeamNG.drive (Sim Rig HUD)", category: "Gaming Legends", description: "BeamNG tachometer orange & telemetry cyan with illuminated steering, gearbox, handbrake, and recovery keys", palette_hex: &["FF6600", "00D2FF", "FFBE00", "00FF64"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "game_zomboid_survival", name: "Project Zomboid (Knox Survival)", category: "Gaming Legends", description: "Knox County twilight forest, biohazard amber, and blood crimson with illuminated survival, combat, and inventory keys", palette_hex: &["2E6F40", "CC1122", "FFAA00", "66FF88"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "game_fps_tactical", name: "FPS / Shooter (WASD + Arsenal)", category: "Gaming Legends", description: "High-visibility tactical shooter layout illuminating WASD, weapon slots 1-8, Reload, Use, Sprint, Crouch, and Jump", palette_hex: &["FF3300", "00F0FF", "FFE600", "00FF66"], motion: MotionType::Wave, speed: 1.0 },
    ThemeDef { id: "game_rpg_adventure", name: "RPG & MMO (Spellbar & Quest)", category: "Gaming Legends", description: "Arcane gold & mana sapphire aura with illuminated 1-0 ability hotbar, F1-F8 quickslots, Inventory, Map, and Journal", palette_hex: &["FFD700", "0088FF", "9933FF", "00FF99"], motion: MotionType::Wave, speed: 0.85 },
    ThemeDef { id: "game_rts_commander", name: "RTS & Strategy (Command Grid)", category: "Gaming Legends", description: "Tactical radar emerald & command cyan with illuminated control groups 1-0, camera arrows, Attack-Move, and Build keys", palette_hex: &["00FF66", "00E5FF", "FFAA00", "0055AA"], motion: MotionType::Wave, speed: 0.9 },
    ThemeDef { id: "game_retro_dos", name: "Retro DOS (CRT Phosphor & VGA)", category: "Gaming Legends", description: "Authentic IBM 5151 green phosphor & P3 amber CRT monitor glow with classic DOS arrow, Ctrl/Alt/Space, and F1-F10 keys", palette_hex: &["33FF33", "FFB000", "00AA44", "55FF88"], motion: MotionType::Wave, speed: 0.75 },
    ThemeDef { id: "game_win95_classic", name: "Classic Windows 95/98 PC Gaming", category: "Gaming Legends", description: "Nostalgic Win95 desktop teal (#008080), VGA navy (#000080), and Sound Blaster gold with classic PC gaming highlights", palette_hex: &["008080", "0044AA", "FFD700", "00CED1"], motion: MotionType::Wave, speed: 0.8 },
    ThemeDef { id: "game_arcade_cabinet", name: "Retro Arcade & Emulator Neon", category: "Gaming Legends", description: "16-bit/32-bit arcade cabinet neon magenta, electric cyan, and coin-slot gold with directional & action button highlights", palette_hex: &["FF007F", "00F0FF", "FFE600", "8A2BE2"], motion: MotionType::Wave, speed: 1.0 },
];

const WASD: &[(usize, usize)] = &[(2, 3), (3, 2), (3, 3), (3, 4)];
const ARROWS: &[(usize, usize)] = &[(4, 15), (5, 14), (5, 15), (5, 16)];
const NUM_ROW_1_0: &[(usize, usize)] = &[(1, 1), (1, 2), (1, 3), (1, 4), (1, 5), (1, 6), (1, 7), (1, 8), (1, 9), (1, 10)];
const NUM_ROW_1_5: &[(usize, usize)] = &[(1, 1), (1, 2), (1, 3), (1, 4), (1, 5)];
const F1_F4: &[(usize, usize)] = &[(0, 1), (0, 2), (0, 3), (0, 4)];
const F1_F10: &[(usize, usize)] = &[(0, 1), (0, 2), (0, 3), (0, 4), (0, 5), (0, 6), (0, 7), (0, 8), (0, 9), (0, 10)];
const SPACEBAR: &[(usize, usize)] = &[(5, 5), (5, 6), (5, 7), (5, 8), (5, 9)];
const MODIFIERS: &[(usize, usize)] = &[(4, 0), (4, 1), (5, 0), (5, 1), (5, 4), (2, 0), (2, 1)];
const ESC_KEY: &[(usize, usize)] = &[(0, 0)];
const ENTER_KEY: &[(usize, usize)] = &[(3, 13), (3, 14), (3, 15)];

async fn run_tactical(
    theme_id: &str,
    mut cancel: watch::Receiver<bool>,
    fleet: &Fleet,
    ambient: &[Color],
    speed: f64,
    highlights: &[(&[(usize, usize)], Color)],
) {
    let palette = smooth_lift_palette(ambient);
    let mut mods = ModifierDriver::new(theme_id);
    let mut key_map: [[Option<Color>; 21]; 6] = [[None; 21]; 6];
    for &(coords, col) in highlights {
        for &(r, c) in coords {
            if r < 6 && c < 21 {
                key_map[r][c] = Some(col);
            }
        }
    }
    let mut ticker = tokio::time::interval(Duration::from_millis(30));
    let mut t = 0.0f64;
    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                mods.step(0.030);
                t += 0.015 * speed * mods.speed_mult();
                let active_pal;
                let pal = if mods.is_active() {
                    active_pal = mods.transform_palette(&palette);
                    active_pal.as_slice()
                } else {
                    palette.as_slice()
                };
                let mut arrays = HashMap::new();
                for (i, &zi) in RAM_ZONES.iter().enumerate() {
                    arrays.insert(zi, (0..5).map(|j| blend_palette(pal, t * 0.85 + i as f64 * 0.35 + j as f64 * 0.12)).collect());
                }
                arrays.insert(GPU_ZONE, vec![blend_palette(pal, t * 0.7 + 1.0)]);
                let mobo = blend_palette(pal, t * 0.65 + 0.5);
                arrays.insert(MOBO_ONBOARD_ZONE, vec![mobo, mobo]);
                let mc = blend_palette(pal, t * 0.8 + 1.5);
                arrays.insert(5, vec![mc]);
                arrays.insert(6, vec![mc]);
                arrays.insert(7, (0..9).map(|j| blend_palette(pal, t * 0.9 + j as f64 * 0.12)).collect());
                for (i, &zi) in ARGB_ZONES.iter().enumerate() {
                    let n = fleet.zones[zi].led_count.max(1);
                    arrays.insert(zi, (0..n).map(|j| blend_palette(pal, t * 0.8 + i as f64 * 0.45 + (j as f64 / n as f64) * 1.2)).collect());
                }
                let key_pulse = 0.88 + 0.12 * (((t * 1.6).sin() + 1.0) / 2.0);
                let mut kbuf = vec![Color::BLACK; 126];
                for row in 0..6usize {
                    for col in 0..21usize {
                        kbuf[row * 21 + col] = if let Some(c) = key_map[row][col] {
                            c.scale(key_pulse)
                        } else {
                            blend_palette(pal, t * 0.75 + col as f64 * 0.06 + row as f64 * 0.12).scale(0.45)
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

pub async fn run_game_profile_effect(name: &str, cancel: watch::Receiver<bool>, fleet: Arc<Fleet>) -> bool {
    let red_esc = Color::new(255, 60, 60);
    match name {
        "game_bg3_tactical" => {
            let pal = [Color::new(138, 43, 226), Color::new(212, 175, 55), Color::new(180, 20, 90), Color::new(45, 25, 95)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (WASD, Color::new(255, 215, 0)), (NUM_ROW_1_0, Color::new(0, 225, 255)),
                (F1_F4, Color::new(255, 140, 0)), (&[(0, 5), (0, 8)], Color::new(0, 255, 120)),
                (SPACEBAR, Color::new(255, 50, 120)), (&[(2, 9), (4, 9), (3, 6), (4, 5), (4, 3), (2, 6)], Color::new(230, 190, 255)),
                (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 0.9, &hl).await;
        }
        "game_beamng_telemetry" => {
            let pal = [Color::new(255, 102, 0), Color::new(0, 210, 255), Color::new(255, 190, 0), Color::new(30, 60, 110)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (WASD, Color::new(255, 110, 0)), (ARROWS, Color::new(255, 110, 0)),
                (SPACEBAR, Color::new(255, 20, 40)), (&[(2, 2), (2, 4), (4, 3), (4, 4)], Color::new(0, 240, 255)),
                (&[(2, 5), (0, 14), (0, 16)], Color::new(0, 255, 100)), (&[(4, 8), (3, 7), (4, 6)], Color::new(255, 230, 0)),
                (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 1.0, &hl).await;
        }
        "game_zomboid_survival" => {
            let pal = [Color::new(46, 111, 64), Color::new(190, 20, 35), Color::new(230, 150, 20), Color::new(30, 55, 75)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (WASD, Color::new(80, 255, 120)), (SPACEBAR, Color::new(255, 40, 40)),
                (NUM_ROW_1_5, Color::new(255, 190, 40)), (&[(2, 4), (2, 5), (3, 5)], Color::new(0, 230, 255)),
                (&[(2, 9), (3, 7), (4, 9), (3, 8)], Color::new(180, 255, 200)), (&[(2, 2)], Color::new(255, 0, 80)),
                (MODIFIERS, Color::new(120, 200, 255)), (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 0.8, &hl).await;
        }
        "game_fps_tactical" => {
            let pal = [Color::new(255, 55, 0), Color::new(0, 220, 255), Color::new(255, 180, 0), Color::new(80, 20, 60)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (WASD, Color::new(255, 50, 20)), (&NUM_ROW_1_0[..8], Color::new(255, 200, 0)),
                (&[(2, 4), (2, 5), (3, 5), (2, 2), (3, 6)], Color::new(0, 255, 220)),
                (SPACEBAR, Color::new(0, 200, 255)), (MODIFIERS, Color::new(255, 130, 0)), (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 1.0, &hl).await;
        }
        "game_rpg_adventure" => {
            let pal = [Color::new(255, 200, 40), Color::new(0, 130, 255), Color::new(150, 50, 255), Color::new(0, 210, 140)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (WASD, Color::new(255, 215, 0)), (NUM_ROW_1_0, Color::new(0, 200, 255)),
                (F1_F4, Color::new(0, 255, 140)), (&[(2, 4), (2, 5), (2, 9), (4, 9), (3, 8), (4, 5)], Color::new(220, 150, 255)),
                (SPACEBAR, Color::new(255, 170, 40)), (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 0.85, &hl).await;
        }
        "game_rts_commander" => {
            let pal = [Color::new(0, 240, 110), Color::new(0, 200, 255), Color::new(255, 180, 0), Color::new(20, 80, 130)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (NUM_ROW_1_0, Color::new(255, 215, 0)), (ARROWS, Color::new(0, 240, 255)),
                (&[(3, 2), (3, 3), (3, 7), (4, 7), (2, 11)], Color::new(255, 70, 50)),
                (F1_F4, Color::new(0, 255, 150)), (MODIFIERS, Color::new(0, 200, 255)), (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 0.9, &hl).await;
        }
        "game_retro_dos" => {
            let pal = [Color::new(51, 255, 51), Color::new(255, 176, 0), Color::new(0, 200, 100), Color::new(35, 110, 45)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (ARROWS, Color::new(255, 190, 0)), (WASD, Color::new(120, 255, 120)),
                (&[(5, 0), (5, 1), (5, 4)], Color::new(255, 90, 0)), (SPACEBAR, Color::new(255, 215, 0)),
                (ENTER_KEY, Color::new(255, 190, 0)), (F1_F10, Color::new(0, 255, 160)), (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 0.75, &hl).await;
        }
        "game_win95_classic" => {
            let pal = [Color::new(0, 148, 148), Color::new(0, 68, 170), Color::new(255, 200, 40), Color::new(0, 210, 210)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (WASD, Color::new(255, 215, 0)), (ARROWS, Color::new(255, 215, 0)),
                (NUM_ROW_1_5, Color::new(0, 245, 255)), (SPACEBAR, Color::new(0, 255, 180)), (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 0.8, &hl).await;
        }
        "game_arcade_cabinet" => {
            let pal = [Color::new(255, 0, 127), Color::new(0, 240, 255), Color::new(255, 230, 0), Color::new(138, 43, 226)];
            let hl: Vec<(&[(usize, usize)], Color)> = vec![
                (ARROWS, Color::new(255, 230, 0)), (WASD, Color::new(255, 230, 0)),
                (&[(4, 3), (4, 4), (4, 5), (3, 2), (3, 3), (3, 4)], Color::new(255, 0, 100)),
                (&[(1, 1), (1, 5)], Color::new(0, 255, 120)), (SPACEBAR, Color::new(0, 240, 255)), (ESC_KEY, red_esc),
            ];
            run_tactical(name, cancel, &fleet, &pal, 0.95, &hl).await;
        }
        _ => return false,
    }
    true
}
