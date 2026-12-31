use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, LazyLock, Mutex, RwLock,
};
use std::time::Duration;

use arco_core::{config_file, write_json_atomic, GameGenerativeTheme};
use arco_hid::{
    get_active_game_theme, set_active_game_theme, set_screen_color_config,
    synthesize_context_theme,
};

use crate::artwork::{
    enrich_theme_with_cached_artwork, enrich_theme_with_steam_artwork, get_steam_artwork_palette,
};
use crate::catalog::{is_ignored_process, is_ignored_steam_app, UNIVERSAL_CATALOG};
use crate::emulation::{
    clean_rom_title, extract_rom_path_from_cmdline, parse_emulator_window_title, sanitize_id,
    scan_esde_and_retroarch, ROMEntry, ROMSystemSummary, KNOWN_EMULATORS,
};
use crate::platform::{
    available_drives, foreground_window_process, list_running_processes, list_visible_windows,
    read_steam_running_appid,
};

pub const APP_SWITCH_WAVES: &str = "waves";
pub const APP_SWITCH_FULL: &str = "full";
pub const APP_SWITCH_OFF: &str = "off";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GameProfile {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub kind: String,
    pub category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(default)]
    pub installed: bool,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rom_count: usize,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub steam_app_id: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub executables: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub match_tokens: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub window_match: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub install_dir: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub launch_uri: String,
    pub effect: String,
    #[serde(default)]
    pub generative_theme: GameGenerativeTheme,
    pub enabled: bool,
    pub auto_detected: bool,
    #[serde(default)]
    pub user_customized: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub last_played: String,
}

fn is_zero(v: &usize) -> bool {
    *v == 0
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ActiveGameStatus {
    pub running: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub game_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub platform: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub console_system: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub emulator_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub rom_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub active_effect: String,
    pub generative_theme: GameGenerativeTheme,
    #[serde(default)]
    pub pid: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub process_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detected_since: String,
    pub app_running: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_category: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_window_title: String,
    #[serde(default)]
    pub app_pid: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_process_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app_effect: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GamesConfig {
    pub auto_game_mode: bool,
    pub auto_app_mode: bool,
    pub app_switch_style: String,
    pub auto_restore: bool,
    pub notify_on_switch: bool,
    #[serde(default = "def_true")]
    pub screen_color_sync: bool,
    #[serde(default = "def_screen_blend")]
    pub screen_color_blend: f64,
    #[serde(default = "def_dos")]
    pub fallback_dos_effect: String,
    #[serde(default = "def_gen")]
    pub fallback_wine_effect: String,
    #[serde(default = "def_gen")]
    pub fallback_steam_effect: String,
    #[serde(default = "def_gen")]
    pub fallback_retro_effect: String,
    #[serde(default = "def_gen")]
    pub fallback_app_effect: String,
    #[serde(default)]
    pub profiles: HashMap<String, GameProfile>,
}

fn def_true() -> bool { true }
fn def_screen_blend() -> f64 { 0.72 }
fn def_dos() -> String { "game_retro_dos".to_string() }
fn def_gen() -> String { "game_generative".to_string() }

impl Default for GamesConfig {
    fn default() -> Self {
        Self {
            auto_game_mode: true,
            auto_app_mode: true,
            app_switch_style: APP_SWITCH_WAVES.to_string(),
            auto_restore: true,
            notify_on_switch: true,
            screen_color_sync: true,
            screen_color_blend: def_screen_blend(),
            fallback_dos_effect: def_dos(),
            fallback_wine_effect: def_gen(),
            fallback_steam_effect: def_gen(),
            fallback_retro_effect: def_gen(),
            fallback_app_effect: def_gen(),
            profiles: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ProfileStats {
    pub total_profiles: usize,
    pub installed_profiles: usize,
    pub game_profiles: usize,
    pub app_profiles: usize,
    pub emulator_profiles: usize,
    pub total_roms: usize,
    pub rom_systems: Vec<ROMSystemSummary>,
}

pub trait GameEffectCoordinator: Send + Sync + 'static {
    fn current_effect(&self) -> String;
    fn start_effect(&self, effect: &str);
    fn on_game_status_changed(&self, status: ActiveGameStatus);
}

static VDF_PATH_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""path"\s+"([^"]+)""#).unwrap());
static ACF_KV_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""([^"]+)"\s+"([^"]*)""#).unwrap());

fn scan_steam_libraries(home: &Path, drives: &[PathBuf]) -> Vec<GameProfile> {
    let mut vdf_cands = vec![
        home.join(".local/share/Steam/steamapps/libraryfolders.vdf"),
        home.join(".steam/steam/steamapps/libraryfolders.vdf"),
        PathBuf::from(r"C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf"),
        PathBuf::from(r"C:\Program Files\Steam\steamapps\libraryfolders.vdf"),
    ];
    let mut lib_dirs: HashSet<PathBuf> = HashSet::new();
    for vdf in vdf_cands.drain(..) {
        if let Ok(raw) = fs::read_to_string(&vdf) {
            if let Some(p) = vdf.parent() {
                lib_dirs.insert(p.to_path_buf());
            }
            for cap in VDF_PATH_RE.captures_iter(&raw) {
                let p = cap[1].replace("\\\\", "\\");
                lib_dirs.insert(PathBuf::from(p).join("steamapps"));
            }
        }
    }
    for d in drives {
        for sub in [
            d.join(r"SteamLibrary\steamapps"),
            d.join(r"Program Files (x86)\Steam\steamapps"),
            d.join(r"Games\SteamLibrary\steamapps"),
        ] {
            if sub.is_dir() {
                lib_dirs.insert(sub);
            }
        }
    }

    let mut out = Vec::new();
    let mut seen_ids = HashSet::new();
    for dir in lib_dirs {
        let Ok(ents) = fs::read_dir(&dir) else { continue };
        for ent in ents.flatten() {
            let fname = ent.file_name().to_string_lossy().to_string();
            if !(fname.starts_with("appmanifest_") && fname.ends_with(".acf")) { continue; }
            let Ok(raw) = fs::read_to_string(ent.path()) else { continue };
            let mut kv = HashMap::new();
            for cap in ACF_KV_RE.captures_iter(&raw) {
                kv.insert(cap[1].to_lowercase(), cap[2].to_string());
            }
            let app_id = kv.get("appid").cloned().unwrap_or_default();
            let name = kv.get("name").cloned().unwrap_or_default();
            let install_dir = kv.get("installdir").cloned().unwrap_or_default();
            if app_id.is_empty() || name.is_empty() || !seen_ids.insert(app_id.clone()) || is_ignored_steam_app(&app_id, &name) {
                continue;
            }
            let kind = if app_id == "431960" || name.to_lowercase().contains("wallpaper engine") { "app" } else { "game" };
            let th = synthesize_context_theme(&format!("steam_{app_id}"), &name, "steam", kind, "");
            out.push(GameProfile {
                id: format!("steam_{app_id}"),
                name,
                platform: "steam".to_string(),
                kind: th.kind.clone(),
                category: th.category.clone(),
                source: "steam".to_string(),
                installed: true,
                steam_app_id: app_id.clone(),
                install_dir,
                launch_uri: format!("steam://rungameid/{app_id}"),
                effect: th.recommended_effect.clone(),
                generative_theme: th,
                enabled: true,
                auto_detected: true,
                user_customized: false,
                ..Default::default()
            });
        }
    }
    out
}

pub struct GamesManager {
    cfg_path: PathBuf,
    cfg: RwLock<GamesConfig>,
    active: Mutex<ActiveGameStatus>,
    rom_catalog: RwLock<Vec<ROMEntry>>,
    rom_systems: RwLock<Vec<ROMSystemSummary>>,
    rom_by_stem: RwLock<HashMap<String, ROMEntry>>,
    prev_effect: Mutex<Option<String>>,
    pending_app: Mutex<(String, usize)>,
}

impl GamesManager {
    pub fn load_or_create(path: impl AsRef<Path>) -> Arc<Self> {
        let p = if path.as_ref().as_os_str().is_empty() {
            config_file("games.json")
        } else {
            path.as_ref().to_path_buf()
        };
        let mut cfg = fs::read_to_string(&p)
            .ok()
            .and_then(|s| serde_json::from_str::<GamesConfig>(&s).ok())
            .unwrap_or_default();
        if !matches!(cfg.app_switch_style.as_str(), APP_SWITCH_WAVES | APP_SWITCH_FULL | APP_SWITCH_OFF) {
            cfg.app_switch_style = APP_SWITCH_WAVES.to_string();
        }
        cfg.screen_color_blend = cfg.screen_color_blend.clamp(0.0, 1.0);
        set_screen_color_config(cfg.screen_color_sync, cfg.screen_color_blend);

        for seed in UNIVERSAL_CATALOG {
            let th = synthesize_context_theme(seed.id, seed.name, seed.platform, seed.kind, seed.category);
            if let Some(ex) = cfg.profiles.get_mut(seed.id) {
                if ex.executables.is_empty() && !seed.executables.is_empty() {
                    ex.executables = seed.executables.iter().map(|s| (*s).to_string()).collect();
                }
                if ex.steam_app_id.is_empty() && !seed.steam_app_id.is_empty() {
                    ex.steam_app_id = seed.steam_app_id.to_string();
                }
            } else {
                cfg.profiles.insert(seed.id.to_string(), GameProfile {
                    id: seed.id.to_string(),
                    name: seed.name.to_string(),
                    platform: seed.platform.to_string(),
                    kind: th.kind.clone(),
                    category: th.category.clone(),
                    source: seed.source.to_string(),
                    installed: false,
                    steam_app_id: seed.steam_app_id.to_string(),
                    executables: seed.executables.iter().map(|s| (*s).to_string()).collect(),
                    window_match: seed.window_match.iter().map(|s| (*s).to_string()).collect(),
                    install_dir: seed.install_dir.to_string(),
                    effect: if seed.effect.is_empty() { th.recommended_effect.clone() } else { seed.effect.to_string() },
                    generative_theme: th,
                    enabled: true,
                    auto_detected: true,
                    user_customized: false,
                    ..Default::default()
                });
            }
        }

        // Refresh auto-detected game profiles so newly added bespoke rules, input modes,
        // and mechanics profiles apply cleanly without wiping games.json.
        for prof in cfg.profiles.values_mut() {
            if prof.auto_detected && !prof.user_customized && prof.kind == "game" {
                let mut th = synthesize_context_theme(&prof.id, &prof.name, &prof.platform, &prof.kind, &prof.category);
                if !prof.steam_app_id.is_empty() {
                    enrich_theme_with_cached_artwork(&mut th, &prof.steam_app_id);
                }
                prof.category = th.category.clone();
                prof.effect = th.recommended_effect.clone();
                prof.generative_theme = th;
            }
        }

        let _ = write_json_atomic(&p, &cfg, false);
        Arc::new(Self {
            cfg_path: p,
            cfg: RwLock::new(cfg),
            active: Mutex::new(ActiveGameStatus::default()),
            rom_catalog: RwLock::new(Vec::new()),
            rom_systems: RwLock::new(Vec::new()),
            rom_by_stem: RwLock::new(HashMap::new()),
            prev_effect: Mutex::new(None),
            pending_app: Mutex::new((String::new(), 0)),
        })
    }

    pub fn scan_installed_games(&self) -> usize {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        let drives = available_drives();
        let steam_games = scan_steam_libraries(&home, &drives);
        let (roms, summaries) = scan_esde_and_retroarch(&home, &drives);

        let mut by_stem = HashMap::with_capacity(roms.len() * 2);
        for r in &roms {
            if !r.stem_lower.is_empty() {
                by_stem.entry(format!("{}|{}", r.system, r.stem_lower)).or_insert_with(|| r.clone());
                by_stem.entry(r.stem_lower.clone()).or_insert_with(|| r.clone());
            }
            let title_key = clean_rom_title(&r.name).to_lowercase();
            if !title_key.is_empty() {
                by_stem.entry(format!("{}|{title_key}", r.system)).or_insert_with(|| r.clone());
                by_stem.entry(title_key).or_insert_with(|| r.clone());
            }
        }
        *self.rom_by_stem.write().unwrap() = by_stem;
        *self.rom_catalog.write().unwrap() = roms;
        *self.rom_systems.write().unwrap() = summaries.clone();

        // Warm Steam artwork cache outside the cfg write lock so HTTP requests never stall on disk/decode.
        let mut art_ids: HashSet<String> = steam_games
            .iter()
            .filter(|g| !g.steam_app_id.is_empty())
            .map(|g| g.steam_app_id.clone())
            .collect();
        {
            let cfg_r = self.cfg.read().unwrap();
            for p in cfg_r.profiles.values() {
                if !p.steam_app_id.is_empty() {
                    art_ids.insert(p.steam_app_id.clone());
                }
            }
        }
        for aid in &art_ids {
            let _ = get_steam_artwork_palette(aid);
        }

        let mut added = 0usize;
        let mut cfg = self.cfg.write().unwrap();
        for g in steam_games {
            if let Some(ex) = cfg.profiles.get_mut(&g.id) {
                ex.installed = true;
                if ex.install_dir.is_empty() { ex.install_dir = g.install_dir; }
                if ex.launch_uri.is_empty() { ex.launch_uri = g.launch_uri; }
                if ex.steam_app_id.is_empty() { ex.steam_app_id = g.steam_app_id.clone(); }
                if ex.auto_detected && !ex.user_customized && ex.kind == "game" {
                    let mut th = synthesize_context_theme(&ex.id, &ex.name, &ex.platform, &ex.kind, &ex.category);
                    if !ex.steam_app_id.is_empty() {
                        enrich_theme_with_cached_artwork(&mut th, &ex.steam_app_id);
                    }
                    ex.category = th.category.clone();
                    ex.effect = th.recommended_effect.clone();
                    ex.generative_theme = th;
                } else if !ex.steam_app_id.is_empty() {
                    enrich_theme_with_cached_artwork(&mut ex.generative_theme, &ex.steam_app_id);
                }
            } else {
                let mut g_new = g;
                if !g_new.steam_app_id.is_empty() {
                    enrich_theme_with_cached_artwork(&mut g_new.generative_theme, &g_new.steam_app_id);
                }
                cfg.profiles.insert(g_new.id.clone(), g_new);
                added += 1;
            }
        }
        for s in &summaries {
            let id = format!("system_{}", sanitize_id(&s.system));
            let th = synthesize_context_theme(&id, &s.system_name, &s.system, "emulator", "Retro & Emulation");
            cfg.profiles
                .entry(id.clone())
                .and_modify(|p| {
                    p.installed = true;
                    p.rom_count = s.count;
                })
                .or_insert_with(|| GameProfile {
                    id,
                    name: format!("{} (Console Library)", s.system_name),
                    platform: s.system.clone(),
                    kind: "emulator".to_string(),
                    category: "Retro & Emulation".to_string(),
                    source: "esde".to_string(),
                    installed: true,
                    rom_count: s.count,
                    effect: th.recommended_effect.clone(),
                    generative_theme: th,
                    enabled: true,
                    auto_detected: true,
                    ..Default::default()
                });
        }
        for em in KNOWN_EMULATORS {
            let th = synthesize_context_theme(em.id, em.name, em.platform, "emulator", "Retro & Emulation");
            cfg.profiles.entry(em.id.to_string()).or_insert_with(|| GameProfile {
                id: em.id.to_string(),
                name: em.name.to_string(),
                platform: em.platform.to_string(),
                kind: "emulator".to_string(),
                category: "Retro & Emulation".to_string(),
                source: "esde".to_string(),
                installed: false,
                executables: em.executables.iter().map(|s| (*s).to_string()).collect(),
                effect: th.recommended_effect.clone(),
                generative_theme: th,
                enabled: true,
                auto_detected: true,
                ..Default::default()
            });
        }
        let _ = write_json_atomic(&self.cfg_path, &*cfg, false);
        added
    }

    pub fn get_config(&self) -> GamesConfig {
        self.cfg.read().unwrap().clone()
    }

    pub fn update_settings(
        &self,
        auto_game: Option<bool>,
        auto_app: Option<bool>,
        app_style: Option<&str>,
        auto_restore: Option<bool>,
        notify_on_switch: Option<bool>,
        screen_color_sync: Option<bool>,
        screen_color_blend: Option<f64>,
    ) {
        let mut cfg = self.cfg.write().unwrap();
        if let Some(v) = auto_game { cfg.auto_game_mode = v; }
        if let Some(v) = auto_app { cfg.auto_app_mode = v; }
        if let Some(s) = app_style {
            let s = s.trim().to_lowercase();
            if matches!(s.as_str(), APP_SWITCH_WAVES | APP_SWITCH_FULL | APP_SWITCH_OFF) {
                cfg.app_switch_style = s;
            }
        }
        if let Some(v) = auto_restore { cfg.auto_restore = v; }
        if let Some(v) = notify_on_switch { cfg.notify_on_switch = v; }
        if let Some(v) = screen_color_sync { cfg.screen_color_sync = v; }
        if let Some(v) = screen_color_blend { cfg.screen_color_blend = v.clamp(0.0, 1.0); }
        set_screen_color_config(cfg.screen_color_sync, cfg.screen_color_blend);
        let _ = write_json_atomic(&self.cfg_path, &*cfg, false);
    }

    pub fn upsert_profile(&self, mut prof: GameProfile) -> GameProfile {
        if prof.id.is_empty() {
            prof.id = sanitize_id(&format!("{}_{}", prof.platform, prof.name));
        }
        let mut th = synthesize_context_theme(&prof.id, &prof.name, &prof.platform, &prof.kind, &prof.category);
        if !prof.steam_app_id.is_empty() {
            enrich_theme_with_steam_artwork(&mut th, &prof.steam_app_id);
        }
        if prof.kind.is_empty() { prof.kind = th.kind.clone(); }
        if prof.category.is_empty() { prof.category = th.category.clone(); }
        if prof.effect.is_empty() { prof.effect = th.recommended_effect.clone(); }
        prof.generative_theme = th;
        prof.user_customized = true;
        let out = prof.clone();
        let mut cfg = self.cfg.write().unwrap();
        cfg.profiles.insert(prof.id.clone(), prof);
        let _ = write_json_atomic(&self.cfg_path, &*cfg, false);
        out
    }

    pub fn preview_profile(
        &self,
        id_or_name: &str,
        force_generative: bool,
        coord: &Arc<dyn GameEffectCoordinator>,
    ) -> (GameProfile, GameGenerativeTheme) {
        let q = id_or_name.trim();
        let q_low = q.to_lowercase();
        let mut chosen: Option<GameProfile> = {
            let cfg = self.cfg.read().unwrap();
            cfg.profiles.get(q).cloned().or_else(|| {
                cfg.profiles
                    .values()
                    .find(|p| p.name.eq_ignore_ascii_case(q) || p.name.to_lowercase().contains(&q_low))
                    .cloned()
            })
        };
        if chosen.is_none() {
            let roms = self.rom_catalog.read().unwrap();
            if let Some(r) = roms.iter().find(|r| {
                r.id.eq_ignore_ascii_case(q) || r.name.eq_ignore_ascii_case(q) || r.name.to_lowercase().contains(&q_low)
            }) {
                chosen = Some(GameProfile {
                    id: r.id.clone(),
                    name: r.name.clone(),
                    platform: r.system.clone(),
                    kind: "game".to_string(),
                    category: "Retro & Emulation".to_string(),
                    source: r.source.clone(),
                    installed: true,
                    effect: "game_generative".to_string(),
                    enabled: true,
                    auto_detected: true,
                    ..Default::default()
                });
            }
        }
        let mut prof = chosen.unwrap_or_else(|| GameProfile {
            id: format!("preview_{}", sanitize_id(q)),
            name: q.to_string(),
            platform: "custom".to_string(),
            kind: "game".to_string(),
            effect: "game_generative".to_string(),
            enabled: true,
            ..Default::default()
        });
        let mut th = synthesize_context_theme(&prof.id, &prof.name, &prof.platform, &prof.kind, &prof.category);
        if !prof.steam_app_id.is_empty() {
            enrich_theme_with_steam_artwork(&mut th, &prof.steam_app_id);
        }
        set_active_game_theme(th.clone());
        prof.generative_theme = th.clone();
        let eff = if force_generative || prof.effect.is_empty() {
            "game_generative"
        } else {
            prof.effect.as_str()
        };
        coord.start_effect(eff);
        let st = self.get_active_status();
        coord.on_game_status_changed(st);
        (prof, th)
    }

    pub fn delete_profile(&self, id: &str) -> bool {
        let mut cfg = self.cfg.write().unwrap();
        if cfg.profiles.remove(id).is_some() {
            let _ = write_json_atomic(&self.cfg_path, &*cfg, false);
            true
        } else {
            false
        }
    }

    pub fn get_stats(&self) -> ProfileStats {
        let cfg = self.cfg.read().unwrap();
        let rom_systems = self.rom_systems.read().unwrap().clone();
        let total_roms = self.rom_catalog.read().unwrap().len();
        let mut st = ProfileStats { total_roms, rom_systems, ..Default::default() };
        for p in cfg.profiles.values() {
            st.total_profiles += 1;
            if p.installed { st.installed_profiles += 1; }
            match p.kind.as_str() {
                "app" => st.app_profiles += 1,
                "emulator" => st.emulator_profiles += 1,
                _ => st.game_profiles += 1,
            }
        }
        st
    }

    pub fn get_profiles_sorted(&self) -> Vec<GameProfile> {
        let cfg = self.cfg.read().unwrap();
        let mut list: Vec<GameProfile> = cfg
            .profiles
            .values()
            .map(|p| {
                let mut cp = p.clone();
                let mut th = synthesize_context_theme(&cp.id, &cp.name, &cp.platform, &cp.kind, &cp.category);
                if !cp.steam_app_id.is_empty() {
                    enrich_theme_with_cached_artwork(&mut th, &cp.steam_app_id);
                }
                if cp.kind.is_empty() { cp.kind = th.kind.clone(); }
                if cp.category.is_empty() { cp.category = th.category.clone(); }
                cp.generative_theme = th;
                cp
            })
            .collect();
        list.sort_by(|a, b| {
            b.installed
                .cmp(&a.installed)
                .then_with(|| a.kind.cmp(&b.kind))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        list
    }

    pub fn search_roms(&self, system: &str, query: &str, offset: usize, limit: usize) -> (Vec<serde_json::Value>, usize) {
        let limit = limit.clamp(1, 250);
        let sys_low = system.trim().to_lowercase();
        let q_low = query.trim().to_lowercase();
        let roms = self.rom_catalog.read().unwrap();
        let matched: Vec<&ROMEntry> = roms
            .iter()
            .filter(|r| {
                if !sys_low.is_empty() && sys_low != "all" && !r.system.eq_ignore_ascii_case(&sys_low) {
                    return false;
                }
                if !q_low.is_empty()
                    && !r.name.to_lowercase().contains(&q_low)
                    && !r.system_name.to_lowercase().contains(&q_low)
                    && !r.path.to_lowercase().contains(&q_low)
                {
                    return false;
                }
                true
            })
            .collect();
        let total = matched.len();
        let slice: Vec<serde_json::Value> = matched
            .into_iter()
            .skip(offset)
            .take(limit)
            .map(|r| {
                let th = synthesize_context_theme(&r.id, &r.name, &r.system, "game", "Retro & Emulation");
                serde_json::json!({
                    "id": r.id,
                    "name": r.name,
                    "system": r.system,
                    "system_name": r.system_name,
                    "path": r.path,
                    "source": r.source,
                    "generative_theme": th,
                })
            })
            .collect();
        (slice, total)
    }

    pub fn get_active_status(&self) -> ActiveGameStatus {
        let mut st = self.active.lock().unwrap().clone();
        st.generative_theme = get_active_game_theme();
        st
    }

    pub fn poll_once(&self, coord: &Arc<dyn GameEffectCoordinator>) {
        let mut detected_game: Option<(String, String, String, String, String, String, String, String, String, u32, String, String)> = None;
        let auto_restore;

        {
            let cfg = self.cfg.read().unwrap();
            auto_restore = cfg.auto_restore;
            if cfg.auto_game_mode {
                let procs = list_running_processes();
                let mut windows_opt: Option<Vec<(u32, String)>> = None;
                let steam_app = read_steam_running_appid();

                // 1. Check Steam registry RunningAppID first
                if let Some(ref aid) = steam_app {
                    let sid = format!("steam_{aid}");
                    if let Some(p) = cfg.profiles.get(&sid) {
                        if p.enabled {
                            let (matched_pid, matched_exe) = procs
                                .iter()
                                .find(|pr| p.executables.iter().any(|ex| ex.eq_ignore_ascii_case(&pr.exe_name)))
                                .map(|pr| (pr.pid, pr.exe_name.clone()))
                                .unwrap_or_default();
                            detected_game = Some((p.id.clone(), p.name.clone(), p.platform.clone(), p.kind.clone(), p.category.clone(), String::new(), String::new(), String::new(), p.effect.clone(), matched_pid, matched_exe, p.steam_app_id.clone()));
                        }
                    }
                }

                // 2. Check Emulators + PEB cmdline / window title + ROM index
                if detected_game.is_none() {
                    for proc in &procs {
                        if is_ignored_process(&proc.exe_lower) { continue; }
                        if let Some(emu) = KNOWN_EMULATORS.iter().find(|e| e.executables.iter().any(|ex| ex.eq_ignore_ascii_case(&proc.exe_name))) {
                            let windows = windows_opt.get_or_insert_with(list_visible_windows);
                            let win_t = windows.iter().find(|w| w.0 == proc.pid).map(|w| w.1.clone()).unwrap_or_default();
                            let (mut rom_title, sys_hint) = parse_emulator_window_title(emu, &win_t);
                            if rom_title.is_empty() {
                                if let Some(rp) = extract_rom_path_from_cmdline(&proc.cmdline) {
                                    rom_title = clean_rom_title(&rp);
                                }
                            }
                            let mut name = emu.name.to_string();
                            let mut plat = emu.platform.to_string();
                            let mut sys_col = sys_hint.clone();
                            let mut pid_id = emu.id.to_string();
                            if !rom_title.is_empty() {
                                let rom_map = self.rom_by_stem.read().unwrap();
                                let found = rom_map.get(&format!("{sys_hint}|{}", rom_title.to_lowercase()))
                                    .or_else(|| rom_map.get(&rom_title.to_lowercase()));
                                if let Some(r) = found {
                                    name = r.name.clone();
                                    sys_col = r.system.clone();
                                } else {
                                    name = rom_title.clone();
                                }
                                plat = if sys_col.is_empty() { emu.platform.to_string() } else { sys_col.clone() };
                                pid_id = format!("emu_{}", sanitize_id(&format!("{plat}_{name}")));
                            }
                            let th = synthesize_context_theme(&pid_id, &name, &plat, "game", "Retro & Emulation");
                            detected_game = Some((pid_id, name, plat, "game".to_string(), th.category.clone(), sys_col, emu.name.to_string(), rom_title, th.recommended_effect, proc.pid, proc.exe_name.clone(), String::new()));
                            break;
                        }
                    }
                }

                // 3. Match installed game profiles by executable name
                if detected_game.is_none() {
                    'outer: for proc in &procs {
                        if is_ignored_process(&proc.exe_lower) { continue; }
                        for p in cfg.profiles.values() {
                            if !p.enabled || p.kind == "app" || p.kind == "emulator" { continue; }
                            if p.executables.iter().any(|e| e.eq_ignore_ascii_case(&proc.exe_name)) {
                                detected_game = Some((p.id.clone(), p.name.clone(), p.platform.clone(), p.kind.clone(), p.category.clone(), String::new(), String::new(), String::new(), p.effect.clone(), proc.pid, proc.exe_name.clone(), p.steam_app_id.clone()));
                                break 'outer;
                            }
                        }
                    }
                }
            }
        }

        if let Some((gid, gname, plat, kind, cat, csys, emu, rom, eff, pid, pname, steam_app_id)) = detected_game {
            let need_switch = {
                let a = self.active.lock().unwrap();
                !a.running || a.game_id != gid
            };
            if need_switch {
                let mut th = synthesize_context_theme(&gid, &gname, &plat, &kind, &cat);
                let steam_aid = if !steam_app_id.is_empty() {
                    Some(steam_app_id.as_str())
                } else {
                    gid.strip_prefix("steam_")
                };
                if let Some(aid) = steam_aid {
                    enrich_theme_with_steam_artwork(&mut th, aid);
                }
                set_active_game_theme(th.clone());
                let cur = coord.current_effect();
                if !cur.is_empty() && cur != "off" && !cur.starts_with("notify_") {
                    *self.prev_effect.lock().unwrap() = Some(cur);
                }
                let snap = {
                    let mut a = self.active.lock().unwrap();
                    a.running = true;
                    a.game_id = gid;
                    a.game_name = gname;
                    a.platform = plat;
                    a.kind = kind;
                    a.category = cat;
                    a.console_system = csys;
                    a.emulator_name = emu;
                    a.rom_name = rom;
                    a.active_effect = eff.clone();
                    a.generative_theme = th;
                    a.pid = pid;
                    a.process_name = pname;
                    a.detected_since = Utc::now().to_rfc3339();
                    a.clone()
                };
                coord.start_effect(&eff);
                coord.on_game_status_changed(snap);
            }
            return;
        }

        // Handle game exit -> restore previous effect
        let prev_to_restore = {
            let mut a = self.active.lock().unwrap();
            if a.running {
                a.running = false;
                a.game_id.clear();
                a.game_name.clear();
                a.console_system.clear();
                a.emulator_name.clear();
                a.rom_name.clear();
                a.pid = 0;
                a.process_name.clear();
                self.prev_effect.lock().unwrap().take()
            } else {
                None
            }
        };
        if let Some(prev) = prev_to_restore {
            set_active_game_theme(synthesize_context_theme("default", "System Idle", "desktop", "app", ""));
            if auto_restore && !prev.is_empty() {
                coord.start_effect(&prev);
            }
            coord.on_game_status_changed(self.get_active_status());
        }

        // 4. Foreground application awareness
        let (app_switch_style, fg, app_prof) = {
            let cfg = self.cfg.read().unwrap();
            if !cfg.auto_app_mode || cfg.app_switch_style == APP_SWITCH_OFF {
                return;
            }
            let Some(fg) = foreground_window_process() else { return };
            if is_ignored_process(&fg.exe_lower) {
                return;
            }
            let prof = cfg
                .profiles
                .values()
                .find(|p| p.enabled && p.executables.iter().any(|e| e.eq_ignore_ascii_case(&fg.exe_name)))
                .cloned();
            (cfg.app_switch_style.clone(), fg, prof)
        };
        let app_prof = app_prof.unwrap_or_else(|| {
            let clean = fg.exe_name.trim_end_matches(".exe").trim_end_matches(".EXE");
            let id = format!("app_{}", sanitize_id(clean));
            let th = synthesize_context_theme(&id, clean, "app", "app", "");
            GameProfile {
                id,
                name: clean.to_string(),
                platform: "app".to_string(),
                kind: "app".to_string(),
                category: th.category.clone(),
                effect: th.recommended_effect.clone(),
                generative_theme: th,
                enabled: true,
                auto_detected: true,
                ..Default::default()
            }
        });

        let (prev_app_id, prev_title, was_running) = {
            let a = self.active.lock().unwrap();
            (a.app_id.clone(), a.app_window_title.clone(), a.app_running)
        };
        if prev_app_id != app_prof.id || !was_running || fg.window_title != prev_title {
            if prev_app_id != app_prof.id {
                let mut pend = self.pending_app.lock().unwrap();
                if pend.0 != app_prof.id {
                    *pend = (app_prof.id.clone(), 1);
                    return;
                }
                pend.1 += 1;
                if pend.1 < 2 {
                    return;
                }
            }
            let th = synthesize_context_theme(&app_prof.id, &app_prof.name, &app_prof.platform, &app_prof.kind, &app_prof.category);
            set_active_game_theme(th.clone());
            let snap = {
                let mut a = self.active.lock().unwrap();
                a.app_running = true;
                a.app_id = app_prof.id.clone();
                a.app_name = app_prof.name.clone();
                a.app_category = app_prof.category.clone();
                a.app_window_title = fg.window_title;
                a.app_pid = fg.pid;
                a.app_process_name = fg.exe_name;
                a.app_effect = app_prof.effect.clone();
                a.generative_theme = th;
                a.clone()
            };
            if app_switch_style == APP_SWITCH_FULL {
                let cur = coord.current_effect();
                if !cur.starts_with("music_") && cur != "album_art_ambient" && cur != "audio_push" {
                    coord.start_effect(&app_prof.effect);
                }
            }
            coord.on_game_status_changed(snap);
        }
    }

    pub fn start(self: &Arc<Self>, coord: Arc<dyn GameEffectCoordinator>) -> Arc<AtomicBool> {
        let stop = Arc::new(AtomicBool::new(false));
        let me_scan = Arc::clone(self);
        std::thread::spawn(move || {
            me_scan.scan_installed_games();
        });
        let stop_c = Arc::clone(&stop);
        let me_poll = Arc::clone(self);
        std::thread::spawn(move || {
            // Wait for daemon's 1.5s load_and_restore_state() so active game mode isn't overwritten on boot.
            std::thread::sleep(Duration::from_millis(1850));
            while !stop_c.load(Ordering::Relaxed) {
                me_poll.poll_once(&coord);
                std::thread::sleep(Duration::from_millis(2000));
            }
        });
        stop
    }
}
