use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use arco_hid::synthesize_context_theme;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ROMEntry {
    pub id: String,
    pub name: String,
    pub system: String,
    pub system_name: String,
    pub path: String,
    #[serde(skip)]
    pub stem_lower: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ROMSystemSummary {
    pub system: String,
    pub system_name: String,
    pub count: usize,
}

pub struct EmulatorSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub executables: &'static [&'static str],
    pub platform: &'static str,
    pub system_hint: &'static str,
}

pub const KNOWN_EMULATORS: &[EmulatorSpec] = &[
    EmulatorSpec { id: "emu_esde", name: "EmulationStation-DE (ES-DE)", executables: &["ES-DE.exe", "es-de", "EmulationStation.exe"], platform: "esde", system_hint: "" },
    EmulatorSpec { id: "emu_retroarch", name: "RetroArch (All Cores & Playlists)", executables: &["retroarch.exe", "retroarch"], platform: "retroarch", system_hint: "" },
    EmulatorSpec { id: "emu_dolphin", name: "Dolphin Emulator (GameCube / Wii)", executables: &["Dolphin.exe", "dolphin-emu"], platform: "emulator", system_hint: "gc" },
    EmulatorSpec { id: "emu_primehack", name: "PrimeHack (Metroid Prime)", executables: &["PrimeHack.exe", "primehack"], platform: "emulator", system_hint: "wii" },
    EmulatorSpec { id: "emu_cemu", name: "Cemu (Nintendo Wii U)", executables: &["Cemu.exe", "cemu"], platform: "emulator", system_hint: "wiiu" },
    EmulatorSpec { id: "emu_ryujinx", name: "Ryujinx (Nintendo Switch)", executables: &["Ryujinx.exe", "ryujinx", "yuzu.exe", "eden.exe"], platform: "emulator", system_hint: "switch" },
    EmulatorSpec { id: "emu_azahar", name: "Azahar / Citra (Nintendo 3DS)", executables: &["azahar.exe", "citra-qt.exe", "lime3ds-gui.exe"], platform: "emulator", system_hint: "n3ds" },
    EmulatorSpec { id: "emu_melonds", name: "melonDS (Nintendo DS)", executables: &["melonDS.exe", "melonds"], platform: "emulator", system_hint: "nds" },
    EmulatorSpec { id: "emu_mgba", name: "mGBA (Game Boy / GBA)", executables: &["mGBA.exe", "mgba-qt.exe", "mgba"], platform: "emulator", system_hint: "gba" },
    EmulatorSpec { id: "emu_pcsx2", name: "PCSX2 (Sony PlayStation 2)", executables: &["pcsx2-qtx64.exe", "pcsx2-qt.exe", "pcsx2.exe", "pcsx2-qt", "pcsx2"], platform: "emulator", system_hint: "ps2" },
    EmulatorSpec { id: "emu_duckstation", name: "DuckStation (Sony PlayStation 1)", executables: &["duckstation-qt-x64-ReleaseLTCG.exe", "duckstation-qt.exe", "duckstation"], platform: "emulator", system_hint: "psx" },
    EmulatorSpec { id: "emu_rpcs3", name: "RPCS3 (Sony PlayStation 3)", executables: &["rpcs3.exe", "rpcs3"], platform: "emulator", system_hint: "ps3" },
    EmulatorSpec { id: "emu_ppsspp", name: "PPSSPP (Sony PSP)", executables: &["PPSSPPWindows64.exe", "PPSSPPWindows.exe", "ppsspp"], platform: "emulator", system_hint: "psp" },
    EmulatorSpec { id: "emu_vita3k", name: "Vita3K (Sony PlayStation Vita)", executables: &["Vita3K.exe", "vita3k"], platform: "emulator", system_hint: "psvita" },
    EmulatorSpec { id: "emu_shadps4", name: "shadPS4 (Sony PlayStation 4)", executables: &["shadPS4QtLauncher.exe", "shadPS4.exe", "shadps4.exe"], platform: "emulator", system_hint: "ps4" },
    EmulatorSpec { id: "emu_xemu", name: "xemu (Original Xbox)", executables: &["xemu.exe", "xemu"], platform: "emulator", system_hint: "xbox" },
    EmulatorSpec { id: "emu_xenia", name: "Xenia Canary (Xbox 360)", executables: &["xenia_canary.exe", "xenia.exe"], platform: "emulator", system_hint: "xbox360" },
    EmulatorSpec { id: "emu_bigpemu", name: "BigPEmu (Atari Jaguar)", executables: &["BigPEmu.exe"], platform: "emulator", system_hint: "atarijaguar" },
    EmulatorSpec { id: "emu_supermodel", name: "Supermodel (Sega Model 3)", executables: &["supermodel.exe"], platform: "emulator", system_hint: "model3" },
    EmulatorSpec { id: "emu_scummvm", name: "ScummVM (Classic Adventures)", executables: &["scummvm.exe", "scummvm"], platform: "scummvm", system_hint: "scummvm" },
    EmulatorSpec { id: "emu_mame", name: "MAME / Arcade", executables: &["mame.exe", "mame64.exe", "mame"], platform: "emulator", system_hint: "mame" },
    EmulatorSpec { id: "emu_flycast", name: "Flycast (Sega Dreamcast / NAOMI)", executables: &["flycast.exe", "flycast"], platform: "emulator", system_hint: "dreamcast" },
];

pub fn sanitize_id(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_matches('_').to_string()
}

pub fn display_name_for_emu_system(sys: &str) -> String {
    match sys.trim().to_lowercase().as_str() {
        "arcade" => "Arcade (FBA / MAME)", "atari2600" => "Atari 2600", "atari5200" => "Atari 5200",
        "atari7800" => "Atari 7800", "atarijaguar" => "Atari Jaguar", "atarilynx" => "Atari Lynx",
        "c64" => "Commodore 64", "amiga" => "Commodore Amiga", "dos" => "MS-DOS (DOSBox)",
        "dreamcast" => "Sega Dreamcast", "famicom" => "Nintendo Famicom", "gamegear" => "Sega Game Gear",
        "gb" => "Nintendo Game Boy", "gba" => "Nintendo Game Boy Advance", "gbc" => "Nintendo Game Boy Color",
        "gc" => "Nintendo GameCube", "genesis" => "Sega Genesis", "mame" => "MAME Arcade",
        "mastersystem" => "Sega Master System", "megadrive" => "Sega Mega Drive", "n3ds" => "Nintendo 3DS",
        "n64" => "Nintendo 64", "nds" => "Nintendo DS", "neogeo" => "SNK Neo Geo",
        "nes" => "Nintendo Entertainment System", "pcengine" => "NEC PC Engine", "pico8" => "PICO-8 Fantasy Console",
        "ps2" => "Sony PlayStation 2", "ps3" => "Sony PlayStation 3", "ps4" => "Sony PlayStation 4",
        "psp" => "Sony PlayStation Portable", "psvita" => "Sony PlayStation Vita", "psx" => "Sony PlayStation (PS1)",
        "saturn" => "Sega Saturn", "scummvm" => "ScummVM Classic Adventures", "segacd" => "Sega CD",
        "sfc" => "Nintendo Super Famicom", "snes" => "Super Nintendo (SNES)", "switch" => "Nintendo Switch",
        "tg16" => "TurboGrafx-16", "wii" => "Nintendo Wii", "wiiu" => "Nintendo Wii U",
        "xbox" => "Microsoft Xbox", "xbox360" => "Microsoft Xbox 360",
        other => return other.to_uppercase(),
    }
    .to_string()
}

static ROM_TAG_STRIP: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*[\(\[].*?[\)\]]").unwrap());

pub fn clean_rom_title(raw: &str) -> String {
    let norm = raw.replace('\\', "/");
    let fname = Path::new(&norm)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(raw);
    let mut stem = fname;
    if let Some(dot) = fname.rfind('.') {
        if fname.len() - dot <= 8 && dot > 0 {
            stem = &fname[..dot];
        }
    }
    let cleaned = ROM_TAG_STRIP.replace_all(stem, "").trim().to_string();
    if cleaned.is_empty() { stem.trim().to_string() } else { cleaned }
}

pub fn extract_rom_path_from_cmdline(cmd: &str) -> Option<String> {
    const EXTS: &[&str] = &[
        ".rvz", ".gcz", ".gcm", ".wbfs", ".iso", ".chd", ".cso", ".pbp",
        ".nsp", ".xci", ".wux", ".wud", ".rpx", ".3ds", ".cia", ".cxi",
        ".nds", ".gba", ".gbc", ".gb", ".n64", ".z64", ".v64", ".sfc",
        ".smc", ".nes", ".unf", ".smd", ".gen", ".md", ".gg", ".sms",
        ".a26", ".a78", ".cue", ".bin", ".zip", ".7z", ".wad", ".pk3",
    ];
    for seg in cmd.split('"') {
        let trim = seg.trim();
        let low = trim.to_lowercase();
        if EXTS.iter().any(|e| low.ends_with(e)) {
            return Some(trim.to_string());
        }
    }
    if !cmd.to_lowercase().contains("--help") {
        for tok in cmd.split_whitespace() {
            let low = tok.to_lowercase();
            if EXTS.iter().any(|e| low.ends_with(e)) {
                return Some(tok.to_string());
            }
        }
    }
    None
}

pub fn infer_system_from_path_or_core(core: &str, rom_path: &str, fallback: &str) -> String {
    let text = format!("{core} {rom_path}").to_lowercase();
    for (needle, sys) in [
        ("mgba", "gba"), ("vba", "gba"), ("gambatte", "gbc"), ("snes9x", "snes"), ("bsnes", "snes"),
        ("nestopia", "nes"), ("fceumm", "nes"), ("mupen64", "n64"), ("parallel_n64", "n64"),
        ("dolphin", "gc"), ("melonds", "nds"), ("desmume", "nds"), ("citra", "n3ds"),
        ("pcsx2", "ps2"), ("beetle_psx", "psx"), ("swanstation", "psx"), ("ppsspp", "psp"),
        ("flycast", "dreamcast"), ("kronos", "saturn"), ("genesis_plus", "genesis"), ("picodrive", "genesis"),
        ("fbneo", "arcade"), ("mame", "mame"), ("scummvm", "scummvm"), ("dosbox", "dos"),
    ] {
        if text.contains(needle) {
            return sys.to_string();
        }
    }
    fallback.to_string()
}

pub fn parse_emulator_window_title(emu: &EmulatorSpec, title: &str) -> (String, String) {
    let sys_hint = emu.system_hint.to_string();
    let clean = title.trim();
    if clean.is_empty() {
        return (String::new(), sys_hint);
    }
    let low = clean.to_lowercase();
    if (low == "emulationstation-de" || low.starts_with("es-de") || low == "retroarch"
        || low == "rpcs3" || low == "pcsx2" || low == "dolphin"
        || (low.starts_with("dolphin ") && !clean.contains('|'))
        || low.contains("no game loaded") || low.contains("settings"))
        && !(low.starts_with("retroarch ") && (clean.contains(" - ") || clean.contains('|')))
    {
        return (String::new(), sys_hint);
    }
    if let Some(i) = low.find("[title:") {
        if let Some(end) = clean[i + 7..].find(']') {
            return (clean_rom_title(&clean[i + 7..i + 7 + end]), sys_hint);
        }
    }
    if clean.contains('|') {
        for part in clean.split('|').rev() {
            let p = part.trim();
            if p.len() > 2 && !p.starts_with("FPS:") && !p.starts_with("Vulkan") && !p.starts_with("OpenGL") && !p.starts_with("D3D") {
                return (clean_rom_title(p), sys_hint);
            }
        }
    }
    if let Some((_, rhs)) = clean.split_once(" - ") {
        let cand = clean_rom_title(rhs);
        if !cand.is_empty() {
            return (cand, sys_hint);
        }
    }
    (String::new(), sys_hint)
}

fn extract_xml_tag(block: &str, tag: &str) -> String {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    if let Some(s) = block.find(&open) {
        if let Some(e) = block[s + open.len()..].find(&close) {
            return block[s + open.len()..s + open.len() + e]
                .replace("&amp;", "&")
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&apos;", "'")
                .replace("&quot;", "\"")
                .trim()
                .to_string();
        }
    }
    String::new()
}

pub fn parse_esde_gamelist_xml(path: &Path, sys_slug: &str) -> Vec<ROMEntry> {
    let Ok(raw) = fs::read_to_string(path) else { return Vec::new() };
    let sys_name = display_name_for_emu_system(sys_slug);
    let mut out = Vec::new();
    let mut pos = 0usize;
    while let Some(start) = raw[pos..].find("<game>") {
        let abs_s = pos + start + 6;
        let Some(end) = raw[abs_s..].find("</game>") else { break };
        let block = &raw[abs_s..abs_s + end];
        pos = abs_s + end + 7;

        let path_val = extract_xml_tag(block, "path");
        let mut name_val = extract_xml_tag(block, "name");
        if name_val.is_empty() {
            name_val = clean_rom_title(&path_val);
        }
        if name_val.is_empty()
            || name_val.to_lowercase().starts_with("metadata")
            || name_val.eq_ignore_ascii_case("systeminfo")
        {
            continue;
        }
        let stem = clean_rom_title(&path_val).to_lowercase();
        out.push(ROMEntry {
            id: format!("emu_{}", sanitize_id(&format!("{sys_slug}_{name_val}"))),
            name: name_val,
            system: sys_slug.to_string(),
            system_name: sys_name.clone(),
            path: path_val,
            stem_lower: stem,
            source: "es-de".to_string(),
        });
    }
    out
}

pub fn parse_retroarch_playlist(path: &Path) -> Vec<ROMEntry> {
    #[derive(Deserialize)]
    struct Item {
        #[serde(default)]
        path: String,
        #[serde(default)]
        label: String,
        #[serde(default)]
        core_path: String,
    }
    #[derive(Deserialize)]
    struct Pl {
        #[serde(default)]
        items: Vec<Item>,
    }
    let Ok(raw) = fs::read_to_string(path) else { return Vec::new() };
    let Ok(pl) = serde_json::from_str::<Pl>(&raw) else { return Vec::new() };
    pl.items
        .into_iter()
        .filter_map(|it| {
            let title = if it.label.trim().is_empty() {
                clean_rom_title(&it.path)
            } else {
                it.label.trim().to_string()
            };
            if title.is_empty() {
                return None;
            }
            let sys = infer_system_from_path_or_core(&it.core_path, &it.path, "retroarch");
            let stem = clean_rom_title(&it.path).to_lowercase();
            Some(ROMEntry {
                id: format!("ra_{}", sanitize_id(&format!("{sys}_{title}"))),
                name: title,
                system_name: display_name_for_emu_system(&sys),
                system: sys,
                path: it.path,
                stem_lower: stem,
                source: "retroarch".to_string(),
            })
        })
        .collect()
}

pub fn scan_esde_and_retroarch(home: &Path, available_drives: &[PathBuf]) -> (Vec<ROMEntry>, Vec<ROMSystemSummary>) {
    let mut gamelist_roots: Vec<PathBuf> = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let a = PathBuf::from(appdata);
        gamelist_roots.push(a.join("emudeck").join("EmulationStation-DE").join("ES-DE").join("gamelists"));
        gamelist_roots.push(a.join("ES-DE").join("gamelists"));
    }
    gamelist_roots.push(home.join("ES-DE").join("gamelists"));
    gamelist_roots.push(home.join(".emulationstation").join("gamelists"));
    for d in available_drives {
        gamelist_roots.push(d.join("Emulation").join("storage").join("es-de").join("gamelists"));
    }

    let mut roms = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut sys_counts: HashMap<String, usize> = HashMap::new();

    for root in gamelist_roots {
        let Ok(ents) = fs::read_dir(&root) else { continue };
        for ent in ents.flatten() {
            if !ent.file_type().map(|t| t.is_dir()).unwrap_or(false) { continue; }
            let sys = ent.file_name().to_string_lossy().to_lowercase();
            if sys == "emulators" || sys.starts_with('.') { continue; }
            for r in parse_esde_gamelist_xml(&ent.path().join("gamelist.xml"), &sys) {
                let key = format!("{}|{}", r.system, r.name.to_lowercase());
                if seen.insert(key) {
                    *sys_counts.entry(r.system.clone()).or_insert(0) += 1;
                    roms.push(r);
                }
            }
        }
    }

    let mut pl_dirs: Vec<PathBuf> = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let a = PathBuf::from(appdata);
        pl_dirs.push(a.join("emudeck").join("Emulators").join("RetroArch").join("playlists"));
        pl_dirs.push(a.join("RetroArch").join("playlists"));
    }
    pl_dirs.push(home.join(".config").join("retroarch").join("playlists"));
    pl_dirs.push(home.join(".var").join("app").join("org.libretro.RetroArch").join("config").join("retroarch").join("playlists"));

    for pdir in pl_dirs {
        let Ok(ents) = fs::read_dir(&pdir) else { continue };
        for ent in ents.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("lpl")).unwrap_or(false) {
                for r in parse_retroarch_playlist(&p) {
                    let key = format!("{}|{}", r.system, r.name.to_lowercase());
                    if seen.insert(key) {
                        *sys_counts.entry(r.system.clone()).or_insert(0) += 1;
                        roms.push(r);
                    }
                }
            }
        }
    }

    let mut summaries: Vec<ROMSystemSummary> = sys_counts
        .into_iter()
        .map(|(system, count)| ROMSystemSummary {
            system_name: display_name_for_emu_system(&system),
            system,
            count,
        })
        .collect();
    summaries.sort_by(|a, b| b.count.cmp(&a.count));

    // Warm one synthesized theme sanity check so optimizer keeps linkage clean
    let _ = synthesize_context_theme("esde", "EmulationStation-DE", "esde", "emulator", "Retro & Emulation");
    (roms, summaries)
}
