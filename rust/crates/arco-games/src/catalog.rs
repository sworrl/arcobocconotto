pub struct CatalogSeed {
    pub id: &'static str,
    pub name: &'static str,
    pub platform: &'static str,
    pub kind: &'static str,
    pub category: &'static str,
    pub source: &'static str,
    pub steam_app_id: &'static str,
    pub executables: &'static [&'static str],
    pub window_match: &'static [&'static str],
    pub install_dir: &'static str,
    pub effect: &'static str,
}

pub const IGNORED_STEAM_APP_IDS: &[&str] = &[
    "0", "228980", "1070560", "1391110", "1628350", "1826330",
    "1493710", "2348590", "2805730", "2180100", "1887720", "1580130", "250820",
];

pub fn is_ignored_steam_app(app_id: &str, name: &str) -> bool {
    if IGNORED_STEAM_APP_IDS.contains(&app_id) {
        return true;
    }
    let low = name.to_lowercase();
    low.starts_with("proton ")
        || low.starts_with("proton_")
        || low.starts_with("proton-")
        || low.starts_with("steam linux runtime")
        || low.starts_with("steamlinuxruntime")
        || low.contains("steamlinuxruntime")
        || low.contains("pressure-vessel")
        || low.contains("steamworks common redistributables")
        || low.contains("directx")
}

pub fn is_ignored_process(exe_lower: &str) -> bool {
    matches!(
        exe_lower,
        "services.exe" | "winedevice.exe" | "plugplay.exe" | "svchost.exe" | "rpcss.exe"
            | "explorer.exe" | "tabtip.exe" | "conhost.exe" | "wineboot.exe" | "winemenubuilder.exe"
            | "winecfg.exe" | "regedit.exe" | "msiexec.exe" | "rundll32.exe" | "cmd.exe"
            | "powershell.exe" | "steam.exe" | "steamwebhelper.exe" | "steamerrorreporter.exe"
            | "gameoverlayui.exe" | "epicgameslauncher.exe" | "epicwebhelper.exe"
            | "galaxyclient.exe" | "goggalaxy.exe" | "ubisoftconnect.exe" | "upc.exe"
            | "eaapp.exe" | "eadm.exe" | "eabackgroundservice.exe" | "battle.net.exe"
            | "agent.exe" | "larianlauncher.exe" | "crashpad_handler.exe"
            | "unitycrashhandler64.exe" | "unitycrashhandler32.exe" | "unrealcefsub.exe"
            | "cefprocess.exe" | "vcredist_x64.exe" | "vcredist_x86.exe" | "dxsetup.exe"
            | "officeclicktorun.exe" | "officec2rclient.exe" | "appvshnotify.exe"
            | "sdxhelper.exe" | "integrator.exe" | "firstrun.exe" | "msoia.exe"
            | "arcobocconotto.exe" | "rgb-tray.exe" | "redragon-bridge.exe" | "rgbctl.exe"
            | "shellexperiencehost.exe" | "startmenuexperiencehost.exe" | "searchhost.exe"
            | "lockapp.exe" | "applicationframehost.exe"
    )
}

pub const UNIVERSAL_CATALOG: &[CatalogSeed] = &[
    CatalogSeed { id: "steam_4078430", name: "STAR WARS: Galactic Racer™", platform: "steam", kind: "game", category: "Racing & Sim", source: "builtin", steam_app_id: "4078430", executables: &["SWGR-Win64-Shipping.exe"], window_match: &["Galactic Racer"], install_dir: "", effect: "game_generative" },
    CatalogSeed { id: "steam_1086940", name: "Baldur's Gate 3", platform: "steam", kind: "game", category: "RPG & Fantasy", source: "builtin", steam_app_id: "1086940", executables: &["bg3.exe", "bg3_dx11.exe", "bg3"], window_match: &[], install_dir: "Baldurs Gate 3", effect: "game_generative" },
    CatalogSeed { id: "steam_284160", name: "BeamNG.drive", platform: "steam", kind: "game", category: "Racing & Sim", source: "builtin", steam_app_id: "284160", executables: &["BeamNG.drive.x64.exe", "BeamNG.drive.x64", "BeamNG.drive.exe"], window_match: &[], install_dir: "BeamNG.drive", effect: "game_generative" },
    CatalogSeed { id: "steam_108600", name: "Project Zomboid", platform: "steam", kind: "game", category: "Survival & Horror", source: "builtin", steam_app_id: "108600", executables: &["ProjectZomboid64", "ProjectZomboid64.exe", "ProjectZomboid32.exe"], window_match: &[], install_dir: "ProjectZomboid", effect: "game_generative" },
    CatalogSeed { id: "steam_1091500", name: "Cyberpunk 2077", platform: "steam", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "1091500", executables: &["Cyberpunk2077.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_1245620", name: "ELDEN RING", platform: "steam", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "1245620", executables: &["eldenring.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_292030", name: "The Witcher 3: Wild Hunt", platform: "steam", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "292030", executables: &["witcher3.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_1174180", name: "Red Dead Redemption 2", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "1174180", executables: &["RDR2.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_271590", name: "Grand Theft Auto V", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "271590", executables: &["GTA5.exe", "GTA5_Enhanced.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_220", name: "Half-Life 2", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "220", executables: &["hl2.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_620", name: "Portal 2", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "620", executables: &["portal2.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_782330", name: "DOOM Eternal", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "782330", executables: &["DOOMEternalx64vk.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_553850", name: "HELLDIVERS 2", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "553850", executables: &["helldivers2.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_548430", name: "Deep Rock Galactic", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "548430", executables: &["FSD-Win64-Shipping.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_1145360", name: "Hades", platform: "steam", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "1145360", executables: &["Hades.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_367520", name: "Hollow Knight", platform: "steam", kind: "game", category: "Indie & Sandbox", source: "catalog", steam_app_id: "367520", executables: &["hollow_knight.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_413150", name: "Stardew Valley", platform: "steam", kind: "game", category: "Indie & Sandbox", source: "catalog", steam_app_id: "413150", executables: &["Stardew Valley.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_427520", name: "Factorio", platform: "steam", kind: "game", category: "Strategy & Builder", source: "catalog", steam_app_id: "427520", executables: &["factorio.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_526870", name: "Satisfactory", platform: "steam", kind: "game", category: "Strategy & Builder", source: "catalog", steam_app_id: "526870", executables: &["FactoryGame-Win64-Shipping.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_105600", name: "Terraria", platform: "steam", kind: "game", category: "Indie & Sandbox", source: "catalog", steam_app_id: "105600", executables: &["Terraria.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_275850", name: "No Man's Sky", platform: "steam", kind: "game", category: "Indie & Sandbox", source: "catalog", steam_app_id: "275850", executables: &["NMS.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_264710", name: "Subnautica", platform: "steam", kind: "game", category: "Survival & Horror", source: "catalog", steam_app_id: "264710", executables: &["Subnautica.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_1716740", name: "Starfield", platform: "steam", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "1716740", executables: &["Starfield.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_489830", name: "The Elder Scrolls V: Skyrim", platform: "steam", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "489830", executables: &["SkyrimSE.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_1551360", name: "Forza Horizon 5", platform: "steam", kind: "game", category: "Racing & Sim", source: "catalog", steam_app_id: "1551360", executables: &["ForzaHorizon5.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "steam_244210", name: "Assetto Corsa", platform: "steam", kind: "game", category: "Racing & Sim", source: "catalog", steam_app_id: "244210", executables: &["acs.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_minecraft", name: "Minecraft", platform: "native", kind: "game", category: "Indie & Sandbox", source: "catalog", steam_app_id: "", executables: &["Minecraft.exe", "Minecraft.Windows.exe", "javaw.exe"], window_match: &["Minecraft"], install_dir: "", effect: "" },
    CatalogSeed { id: "game_valorant", name: "VALORANT", platform: "riot", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "", executables: &["VALORANT-Win64-Shipping.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_league_of_legends", name: "League of Legends", platform: "riot", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "", executables: &["League of Legends.exe", "LeagueClientUx.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_fortnite", name: "Fortnite", platform: "epic", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "", executables: &["FortniteClient-Win64-Shipping.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_apex_legends", name: "Apex Legends", platform: "steam", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "", executables: &["r5apex.exe", "r5apex_dx12.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_overwatch_2", name: "Overwatch 2", platform: "battlenet", kind: "game", category: "FPS & Action", source: "catalog", steam_app_id: "", executables: &["Overwatch.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_diablo_4", name: "Diablo IV", platform: "battlenet", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "", executables: &["Diablo IV.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_wow", name: "World of Warcraft", platform: "battlenet", kind: "game", category: "RPG & Fantasy", source: "catalog", steam_app_id: "", executables: &["Wow.exe", "WowClassic.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_starcraft_2", name: "StarCraft II", platform: "battlenet", kind: "game", category: "Strategy & Builder", source: "catalog", steam_app_id: "", executables: &["SC2_x64.exe", "SC2.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_roblox", name: "Roblox", platform: "native", kind: "game", category: "Indie & Sandbox", source: "catalog", steam_app_id: "", executables: &["RobloxPlayerBeta.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_balatro", name: "Balatro", platform: "steam", kind: "game", category: "Strategy & Builder", source: "catalog", steam_app_id: "", executables: &["Balatro.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "game_osu", name: "osu!", platform: "native", kind: "game", category: "Music & Rhythm", source: "catalog", steam_app_id: "", executables: &["osu!.exe"], window_match: &[], install_dir: "", effect: "" },
    // Apps
    CatalogSeed { id: "app_antigravity", name: "Antigravity IDE", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["Antigravity.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_vscode", name: "Visual Studio Code", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["Code.exe", "code"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_cursor", name: "Cursor AI Editor", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["Cursor.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_windsurf", name: "Windsurf IDE", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["Windsurf.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_terminal", name: "Windows Terminal", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["WindowsTerminal.exe"], window_match: &["Terminal"], install_dir: "", effect: "" },
    CatalogSeed { id: "app_powershell", name: "Windows PowerShell", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["powershell.exe", "pwsh.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_git_bash", name: "Git Bash / MINGW64", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["mintty.exe", "git-bash.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_jetbrains_idea", name: "IntelliJ / PyCharm / GoLand", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["idea64.exe", "pycharm64.exe", "goland64.exe", "clion64.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_sublime_text", name: "Sublime Text", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["sublime_text.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_notepadpp", name: "Notepad++", platform: "app", kind: "app", category: "AI & Coding", source: "catalog", steam_app_id: "", executables: &["notepad++.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_brave", name: "Brave Browser", platform: "app", kind: "app", category: "Browser & Web", source: "catalog", steam_app_id: "", executables: &["brave.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_chrome", name: "Google Chrome", platform: "app", kind: "app", category: "Browser & Web", source: "catalog", steam_app_id: "", executables: &["chrome.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_edge", name: "Microsoft Edge", platform: "app", kind: "app", category: "Browser & Web", source: "catalog", steam_app_id: "", executables: &["msedge.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_firefox", name: "Mozilla Firefox", platform: "app", kind: "app", category: "Browser & Web", source: "catalog", steam_app_id: "", executables: &["firefox.exe", "zen.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_opera_gx", name: "Opera GX / Vivaldi", platform: "app", kind: "app", category: "Browser & Web", source: "catalog", steam_app_id: "", executables: &["opera.exe", "vivaldi.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_discord", name: "Discord", platform: "app", kind: "app", category: "Comms & Social", source: "catalog", steam_app_id: "", executables: &["Discord.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_slack", name: "Slack", platform: "app", kind: "app", category: "Comms & Social", source: "catalog", steam_app_id: "", executables: &["slack.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_teams", name: "Microsoft Teams", platform: "app", kind: "app", category: "Comms & Social", source: "catalog", steam_app_id: "", executables: &["ms-teams.exe", "Teams.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_outlook", name: "Microsoft Outlook", platform: "app", kind: "app", category: "Comms & Social", source: "catalog", steam_app_id: "", executables: &["olk.exe", "OUTLOOK.EXE"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_signal", name: "Signal Messenger", platform: "app", kind: "app", category: "Comms & Social", source: "catalog", steam_app_id: "", executables: &["Signal.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_telegram", name: "Telegram Desktop", platform: "app", kind: "app", category: "Comms & Social", source: "catalog", steam_app_id: "", executables: &["Telegram.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_spotify", name: "Spotify", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["Spotify.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_vlc", name: "VLC Media Player", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["vlc.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_obs", name: "OBS Studio", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["obs64.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_blender", name: "Blender 3D", platform: "app", kind: "app", category: "CAD, GIS & 3D Print", source: "catalog", steam_app_id: "", executables: &["blender.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_photoshop", name: "Adobe Photoshop", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["Photoshop.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_premiere", name: "Adobe Premiere Pro", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["Adobe Premiere Pro.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_davinci", name: "DaVinci Resolve", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["Resolve.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_gimp", name: "GIMP", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["gimp-2.10.exe", "gimp-3.0.exe", "gimp.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_fl_studio", name: "FL Studio", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["FL64.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_ableton", name: "Ableton Live", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["Ableton Live 12 Suite.exe", "Ableton Live 11 Suite.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_audacity", name: "Audacity", platform: "app", kind: "app", category: "Creative & Media", source: "catalog", steam_app_id: "", executables: &["Audacity.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_orcaslicer", name: "OrcaSlicer", platform: "app", kind: "app", category: "CAD, GIS & 3D Print", source: "catalog", steam_app_id: "", executables: &["orca-slicer.exe", "OrcaSlicer.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_creality_print", name: "Creality Print", platform: "app", kind: "app", category: "CAD, GIS & 3D Print", source: "catalog", steam_app_id: "", executables: &["CrealityPrint.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_bambu_studio", name: "Bambu Studio / PrusaSlicer", platform: "app", kind: "app", category: "CAD, GIS & 3D Print", source: "catalog", steam_app_id: "", executables: &["bambu-studio.exe", "prusa-slicer.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_qgis", name: "QGIS Desktop", platform: "app", kind: "app", category: "CAD, GIS & 3D Print", source: "catalog", steam_app_id: "", executables: &["qgis-bin.exe", "qgis-ltr-bin.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_librecad", name: "LibreCAD", platform: "app", kind: "app", category: "CAD, GIS & 3D Print", source: "catalog", steam_app_id: "", executables: &["LibreCAD.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_figma", name: "Figma", platform: "app", kind: "app", category: "CAD, GIS & 3D Print", source: "catalog", steam_app_id: "", executables: &["Figma.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_obsidian", name: "Obsidian", platform: "app", kind: "app", category: "Office & Productivity", source: "catalog", steam_app_id: "", executables: &["Obsidian.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_notion", name: "Notion", platform: "app", kind: "app", category: "Office & Productivity", source: "catalog", steam_app_id: "", executables: &["Notion.exe"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_ms_word", name: "Microsoft Word", platform: "app", kind: "app", category: "Office & Productivity", source: "catalog", steam_app_id: "", executables: &["WINWORD.EXE"], window_match: &[], install_dir: "", effect: "" },
    CatalogSeed { id: "app_ms_excel", name: "Microsoft Excel", platform: "app", kind: "app", category: "Office & Productivity", source: "catalog", steam_app_id: "", executables: &["EXCEL.EXE"], window_match: &[], install_dir: "", effect: "" },
];
