pub mod platform;

use anyhow::Result;
use muda::{Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray_icon::{Icon, TrayIconBuilder};

use arco_cli::{call_api, load_cli_config, CliConfig};
use arco_core::config_dir;
use arco_effects::get_themes_by_category;

use crate::platform::{
    ensure_daemon_running, init_windows_dark_theme, open_url_in_browser, pump_os_events_once,
    wait_for_explorer_tray_ready, DaemonEnsureResult,
};

static TRAY_ICO_BYTES: &[u8] = include_bytes!("../../../../pkg/tray/icon.ico");

#[derive(Clone)]
enum TrayAction {
    ToggleBlackout,
    StartEffect(String),
    SolidColor(String),
    BrightnessPreset(String),
    BrightnessSleep(bool, i32),
    ExhaustMode(String),
    ExhaustBright(i32),
    ControllerMode(String),
    ControllerLedMode(String),
    CopilotMode(String),
    CopilotAction(String),
    MusicSource(String),
    MusicAuto(bool),
    GamesAutoTrack(String),
    GamesScan,
    TestNotify,
    OpenDashboard,
    OpenConfigDir,
    RefreshStatus,
    RestartDaemon,
    Quit,
}

#[derive(Clone)]
enum TrayUiUpdate {
    Connected {
        effect: String,
        focus: String,
        exhaust: Option<String>,
        tooltip: String,
    },
    Offline {
        status_text: String,
        tooltip: String,
    },
}

#[derive(Default)]
struct ReviveState {
    consecutive_failures: u32,
    revive_attempts: u32,
    last_revive_attempt: Option<Instant>,
    last_missing_binary: bool,
}

fn load_tray_icon() -> Icon {
    if let Ok(img) = image::load_from_memory(TRAY_ICO_BYTES) {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        if let Ok(ic) = Icon::from_rgba(rgba.into_raw(), w, h) {
            return ic;
        }
    }
    let mut raw = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32u32 {
        for x in 0..32u32 {
            let d = ((x as f64 - 15.5).hypot(y as f64 - 15.5) / 16.0).clamp(0.0, 1.0);
            if d > 0.92 {
                raw.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                raw.extend_from_slice(&[0, 240, 255, 255]);
            }
        }
    }
    Icon::from_rgba(raw, 32, 32).expect("fallback tray icon")
}

pub fn run_tray() -> Result<()> {
    init_windows_dark_theme();
    #[cfg(windows)]
    let _single_guard = crate::platform::acquire_single_instance();
    #[cfg(windows)]
    if _single_guard.is_none() {
        ensure_daemon_running();
        tracing::info!("[tray] Existing rgb-tray instance detected; exiting.");
        return Ok(());
    }

    std::thread::spawn(|| {
        let _ = ensure_daemon_running();
    });
    wait_for_explorer_tray_ready();

    let rt = Arc::new(tokio::runtime::Builder::new_multi_thread().enable_all().worker_threads(2).build()?);
    let menu = Menu::new();
    let mut actions: HashMap<muda::MenuId, TrayAction> = HashMap::new();

    let m_header = MenuItem::new("arcobocconotto RGB v3 (Rust)", false, None);
    let m_status = MenuItem::new("Status: Connecting...", false, None);
    let m_game = MenuItem::new("Focus: Idle", false, None);
    let m_exhaust_stat = MenuItem::new("Exhaust: --", false, None);
    let _ = menu.append(&m_header);
    let _ = menu.append(&m_status);
    let _ = menu.append(&m_game);
    let _ = menu.append(&m_exhaust_stat);
    let _ = menu.append(&PredefinedMenuItem::separator());

    let m_blackout = MenuItem::new("Turn Off / Toggle Blackout", true, None);
    actions.insert(m_blackout.id().clone(), TrayAction::ToggleBlackout);
    let _ = menu.append(&m_blackout);

    // Brightness Submenu
    let sub_bright = Submenu::new("Keyboard Brightness & Sleep", true);
    for (label, preset) in [
        ("Vibrant (25% - 100%)", "vibrant"),
        ("Full Lock (100%)", "full"),
        ("Balanced (15% - 65%)", "balanced"),
        ("Night Dim (8% - 35%)", "night"),
    ] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::BrightnessPreset(preset.into()));
        let _ = sub_bright.append(&it);
    }
    let _ = sub_bright.append(&PredefinedMenuItem::separator());
    for (label, en, sec) in [("Idle Sleep: 2 min", true, 120), ("Idle Sleep: 5 min", true, 300), ("Idle Sleep: Off", false, 0)] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::BrightnessSleep(en, sec));
        let _ = sub_bright.append(&it);
    }
    let _ = menu.append(&sub_bright);

    // Game & App Studio Submenu
    let sub_games = Submenu::new("Game, App & EMUs Studio", true);
    for (label, style) in [
        ("App Tracking: Waves Overlay", "waves"),
        ("App Tracking: Full Switch", "full"),
        ("App Tracking: Games Only", "off"),
    ] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::GamesAutoTrack(style.into()));
        let _ = sub_games.append(&it);
    }
    let m_scan = MenuItem::new("Rescan Games, Apps & ROMs", true, None);
    actions.insert(m_scan.id().clone(), TrayAction::GamesScan);
    let _ = sub_games.append(&m_scan);
    let _ = menu.append(&sub_games);

    // Music Mode & Spotify Sync Submenu
    let sub_music = Submenu::new("Music Mode & Spotify Sync", true);
    for (label, src) in [
        ("Source: Auto (PC + Spotify Connect)", "auto"),
        ("Source: PC Loopback WASAPI", "loopback"),
        ("Source: Room Mic", "room_mic"),
        ("Source: Spotify Connect BPM Clock", "spotify_connect"),
    ] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::MusicSource(src.into()));
        let _ = sub_music.append(&it);
    }
    let _ = sub_music.append(&PredefinedMenuItem::separator());
    let it_auto_on = MenuItem::new("Enable Auto-Music Switch", true, None);
    let it_auto_off = MenuItem::new("Disable Auto-Music Switch", true, None);
    actions.insert(it_auto_on.id().clone(), TrayAction::MusicAuto(true));
    actions.insert(it_auto_off.id().clone(), TrayAction::MusicAuto(false));
    let _ = sub_music.append(&it_auto_on);
    let _ = sub_music.append(&it_auto_off);
    let _ = menu.append(&sub_music);

    // Weather Submenu
    let sub_weather = Submenu::new("Weather & Atmospheric Sky", true);
    for (label, id) in [
        ("Live Atmospheric Telemetry", "weather_metrics"),
        ("Supercell Thunderstorm", "weather_thunderstorm"),
        ("Cascading Downpour", "weather_rain"),
        ("Arctic Blizzard", "weather_blizzard"),
        ("Aurora Solar Kp", "weather_aurora_solar"),
        ("Maritime Semaphore", "weather_semaphore"),
    ] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::StartEffect(id.into()));
        let _ = sub_weather.append(&it);
    }
    let _ = menu.append(&sub_weather);

    // Rear Exhaust Strips Submenu
    let sub_ex = Submenu::new("Rear Exhaust Port LEDs", true);
    for (label, mode) in [
        ("CPU Temp Reactive", "temp_cpu"),
        ("GPU Temp Reactive", "temp_gpu"),
        ("Mean Temp Reactive", "temp_mean"),
        ("Afterburner Plasma", "exhaust_afterburner"),
        ("Knight Rider Scanner", "exhaust_scanner"),
        ("Exhaust LEDs Off", "off"),
    ] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::ExhaustMode(mode.into()));
        let _ = sub_ex.append(&it);
    }
    for (label, b) in [("Brightness: 100%", 4), ("Brightness: 75%", 3), ("Brightness: 50%", 2), ("Brightness: 25%", 1)] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::ExhaustBright(b));
        let _ = sub_ex.append(&it);
    }
    let _ = menu.append(&sub_ex);

    // 8BitDo Controller Submenu
    let sub_ctl = Submenu::new("8BitDo Ultimate 2 Controller", true);
    for (label, mode) in [
        ("Influence: Keyboard Overlay", "overlay"),
        ("Influence: Dedicated HUD", "dedicated"),
        ("Influence: Wake Only", "wake_only"),
        ("Influence: Off", "off"),
    ] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::ControllerMode(mode.into()));
        let _ = sub_ctl.append(&it);
    }
    for (label, lm) in [("Fire Ring: Sync Rig", "sync_rig"), ("Fire Ring: Rainbow", "fire_ring"), ("Fire Ring: Off", "off")] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::ControllerLedMode(lm.into()));
        let _ = sub_ctl.append(&it);
    }
    let _ = menu.append(&sub_ctl);

    // Copilot Key Submenu
    let sub_cop = Submenu::new("Copilot Key (0xAB)", true);
    for (label, cm) in [
        ("Mode: Auto Switch", "auto"),
        ("Controller: Liquid Glass Wheel", "copilot_service"),
        ("Controller: Stalwart Companion", "stalwart"),
    ] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::CopilotMode(cm.into()));
        let _ = sub_cop.append(&it);
    }
    for (label, act) in [("Open Liquid Glass Wheel", "show_wheel"), ("Cycle Target", "cycle"), ("Prism Tri-Color Scheme", "prism")] {
        let it = MenuItem::new(label, true, None);
        actions.insert(it.id().clone(), TrayAction::CopilotAction(act.into()));
        let _ = sub_cop.append(&it);
    }
    let _ = menu.append(&sub_cop);

    let _ = menu.append(&PredefinedMenuItem::separator());

    // All Theme Categories
    let by_cat = get_themes_by_category();
    let cat_order = [
        "Gaming Legends",
        "\u{2328}\u{fe0f} Reactive Keyboard",
        "\u{1f3b5} Music & Visualizer",
        "Cyberpunk & Sci-Fi",
        "Anime & Vocaloid",
        "Nature & Atmosphere",
        "Cosmic & Space",
        "Neon & Music",
        "Food & Delicacies",
        "Fantasy & Myth",
        "Holidays & Seasons",
        "Artistic & Abstract",
    ];
    for cat in cat_order {
        let Some(themes) = by_cat.get(cat) else { continue; };
        let sub = Submenu::new(cat, true);
        for th in themes {
            let it = MenuItem::new(th.name, true, None);
            actions.insert(it.id().clone(), TrayAction::StartEffect(th.id.to_string()));
            let _ = sub.append(&it);
        }
        let _ = menu.append(&sub);
    }

    // Solid Colors Submenu
    let sub_solid = Submenu::new("Solid Colors", true);
    for (name, hex) in [
        ("Crypton Teal", "00F0FF"), ("Hot Magenta", "FF0055"), ("Electric Purple", "8000FF"),
        ("Neon Yellow", "FFE600"), ("Sunset Orange", "FF6600"), ("Phosphor Green", "00FF41"),
        ("Ruby Red", "FF0000"), ("Diamond White", "FFFFFF"),
    ] {
        let it = MenuItem::new(format!("{name} (#{hex})"), true, None);
        actions.insert(it.id().clone(), TrayAction::SolidColor(hex.to_string()));
        let _ = sub_solid.append(&it);
    }
    let _ = menu.append(&sub_solid);

    let _ = menu.append(&PredefinedMenuItem::separator());
    let m_web = MenuItem::new("Open Web Dashboard (127.0.0.1:8000)", true, None);
    let m_test_notif = MenuItem::new("Trigger Test RGB Alert", true, None);
    let m_cfg = MenuItem::new("Open Config Directory", true, None);
    let m_refresh = MenuItem::new("Refresh Status", true, None);
    let m_restart = MenuItem::new("Restart Lighting Daemon", true, None);
    let m_quit = MenuItem::new("Quit Tray", true, None);
    actions.insert(m_web.id().clone(), TrayAction::OpenDashboard);
    actions.insert(m_test_notif.id().clone(), TrayAction::TestNotify);
    actions.insert(m_cfg.id().clone(), TrayAction::OpenConfigDir);
    actions.insert(m_refresh.id().clone(), TrayAction::RefreshStatus);
    actions.insert(m_restart.id().clone(), TrayAction::RestartDaemon);
    actions.insert(m_quit.id().clone(), TrayAction::Quit);
    let _ = menu.append(&m_web);
    let _ = menu.append(&m_test_notif);
    let _ = menu.append(&m_cfg);
    let _ = menu.append(&m_refresh);
    let _ = menu.append(&m_restart);
    let _ = menu.append(&m_quit);

    let mut tray_opt = None;
    let mut last_tray_err = None;
    for attempt in 0..10 {
        match TrayIconBuilder::new()
            .with_tooltip("arcobocconotto RGB Lighting Controller")
            .with_icon(load_tray_icon())
            .build()
        {
            Ok(ic) => {
                tray_opt = Some(ic);
                break;
            }
            Err(e) => {
                last_tray_err = Some(e);
                if attempt < 9 {
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
        }
    }
    let tray_icon = match tray_opt {
        Some(ic) => ic,
        None => return Err(last_tray_err.unwrap().into()),
    };
    tray_icon.set_menu(Some(Box::new(menu)));

    let (tx_ui, rx_ui) = std::sync::mpsc::channel::<TrayUiUpdate>();
    let cached_cfg: Arc<Mutex<Option<CliConfig>>> = Arc::new(Mutex::new(load_cli_config().ok()));
    let revive_state = Arc::new(Mutex::new(ReviveState::default()));
    let poll_status = {
        let cached_cfg = Arc::clone(&cached_cfg);
        let revive_state = Arc::clone(&revive_state);
        let tx_ui = tx_ui.clone();
        let rt = Arc::clone(&rt);
        move || {
            let mut g = cached_cfg.lock().unwrap();
            if g.is_none() {
                *g = load_cli_config().ok();
            }
            let Some(cfg) = g.clone() else { return; };
            drop(g);
            let tx = tx_ui.clone();
            let rev = Arc::clone(&revive_state);
            rt.spawn(async move {
                let mut connected_ok = false;
                if let Ok((200, text)) = call_api(&cfg, "GET", "/api/status", None).await {
                    if let Ok(v) = serde_json::from_str::<Value>(&text) {
                        let eff = v["current_effect"].as_str().unwrap_or("unknown");
                        let eff_txt = format!("Effect: {eff}");
                        let active_name = v["active_game"]["game_name"]
                            .as_str()
                            .filter(|s| !s.is_empty())
                            .or_else(|| v["active_game"]["app_name"].as_str().filter(|s| !s.is_empty()))
                            .unwrap_or("Idle");
                        let game_txt = format!("Focus: {active_name}");
                        let ex_txt = if let (Some(cpu), Some(gpu)) = (
                            v["exhaust"]["cpu_temp_c"].as_f64(),
                            v["exhaust"]["gpu_temp_c"].as_f64(),
                        ) {
                            Some(format!("Exhaust: CPU {cpu:.0}C | GPU {gpu:.0}C"))
                        } else {
                            None
                        };
                        {
                            let mut rs = rev.lock().unwrap();
                            rs.consecutive_failures = 0;
                            rs.revive_attempts = 0;
                            rs.last_missing_binary = false;
                        }
                        let _ = tx.send(TrayUiUpdate::Connected {
                            effect: eff_txt,
                            focus: game_txt,
                            exhaust: ex_txt,
                            tooltip: format!("arcobocconotto - {eff}"),
                        });
                        connected_ok = true;
                    }
                }
                if !connected_ok {
                    let should_revive = {
                        let mut rs = rev.lock().unwrap();
                        rs.consecutive_failures = rs.consecutive_failures.saturating_add(1);
                        let backoff_secs = match rs.revive_attempts {
                            0 => 6,
                            1 => 15,
                            2 => 30,
                            _ => 60,
                        };
                        let ready = rs
                            .last_revive_attempt
                            .map(|t| t.elapsed() >= Duration::from_secs(backoff_secs))
                            .unwrap_or(true);
                        if rs.consecutive_failures >= 2 && ready {
                            rs.last_revive_attempt = Some(Instant::now());
                            rs.revive_attempts = rs.revive_attempts.saturating_add(1);
                            true
                        } else {
                            false
                        }
                    };
                    if should_revive {
                        let res = tokio::task::spawn_blocking(ensure_daemon_running)
                            .await
                            .unwrap_or(DaemonEnsureResult::LaunchFailed);
                        let (status_text, tooltip, missing) = match res {
                            DaemonEnsureResult::MissingBinary => (
                                "Status: Daemon Missing (arcobocconotto.exe)".to_string(),
                                "arcobocconotto - Daemon missing".to_string(),
                                true,
                            ),
                            DaemonEnsureResult::Launched => (
                                "Status: Restarting daemon...".to_string(),
                                "arcobocconotto - Restarting daemon".to_string(),
                                false,
                            ),
                            DaemonEnsureResult::LaunchFailed => (
                                "Status: Daemon Offline (launch failed)".to_string(),
                                "arcobocconotto - Daemon offline".to_string(),
                                false,
                            ),
                            DaemonEnsureResult::AlreadyRunning => (
                                "Status: Connecting...".to_string(),
                                "arcobocconotto - Connecting...".to_string(),
                                false,
                            ),
                        };
                        rev.lock().unwrap().last_missing_binary = missing;
                        let _ = tx.send(TrayUiUpdate::Offline { status_text, tooltip });
                    } else if rev.lock().unwrap().last_missing_binary {
                        let _ = tx.send(TrayUiUpdate::Offline {
                            status_text: "Status: Daemon Missing (arcobocconotto.exe)".to_string(),
                            tooltip: "arcobocconotto - Daemon missing".to_string(),
                        });
                    } else {
                        let _ = tx.send(TrayUiUpdate::Offline {
                            status_text: "Status: Connecting...".to_string(),
                            tooltip: "arcobocconotto - Connecting...".to_string(),
                        });
                    }
                }
            });
        }
    };
    poll_status();
    let mut last_poll = std::time::Instant::now();

    loop {
        if !pump_os_events_once() {
            break;
        }
        while let Ok(upd) = rx_ui.try_recv() {
            match upd {
                TrayUiUpdate::Connected { effect, focus, exhaust, tooltip } => {
                    m_status.set_text(effect);
                    m_game.set_text(focus);
                    if let Some(et) = exhaust {
                        m_exhaust_stat.set_text(et);
                    }
                    let _ = tray_icon.set_tooltip(Some(&tooltip));
                }
                TrayUiUpdate::Offline { status_text, tooltip } => {
                    m_status.set_text(status_text);
                    m_game.set_text("Focus: Offline");
                    let _ = tray_icon.set_tooltip(Some(&tooltip));
                }
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if let Some(act) = actions.get(&ev.id).cloned() {
                if matches!(act, TrayAction::Quit) {
                    return Ok(());
                }
                match act {
                    TrayAction::RefreshStatus => poll_status(),
                    TrayAction::RestartDaemon => {
                        let cfg = {
                            let mut g = cached_cfg.lock().unwrap();
                            if g.is_none() { *g = load_cli_config().ok(); }
                            g.clone()
                        };
                        let poll = poll_status.clone();
                        let tx = tx_ui.clone();
                        let rev = Arc::clone(&revive_state);
                        rt.spawn(async move {
                            let _ = tx.send(TrayUiUpdate::Offline {
                                status_text: "Status: Restarting daemon...".to_string(),
                                tooltip: "arcobocconotto - Restarting daemon".to_string(),
                            });
                            if let Some(cfg) = cfg {
                                let _ = call_api(&cfg, "POST", "/api/system/shutdown", None).await;
                            }
                            tokio::time::sleep(Duration::from_millis(700)).await;
                            let res = tokio::task::spawn_blocking(ensure_daemon_running)
                                .await
                                .unwrap_or(DaemonEnsureResult::LaunchFailed);
                            {
                                let mut rs = rev.lock().unwrap();
                                rs.consecutive_failures = 0;
                                rs.revive_attempts = 0;
                                rs.last_missing_binary = res == DaemonEnsureResult::MissingBinary;
                            }
                            if res == DaemonEnsureResult::MissingBinary {
                                let _ = tx.send(TrayUiUpdate::Offline {
                                    status_text: "Status: Daemon Missing (arcobocconotto.exe)".to_string(),
                                    tooltip: "arcobocconotto - Daemon missing".to_string(),
                                });
                            } else if res == DaemonEnsureResult::LaunchFailed {
                                let _ = tx.send(TrayUiUpdate::Offline {
                                    status_text: "Status: Daemon Offline (launch failed)".to_string(),
                                    tooltip: "arcobocconotto - Daemon offline".to_string(),
                                });
                            } else {
                                tokio::time::sleep(Duration::from_millis(1200)).await;
                                poll();
                            }
                        });
                    }
                    TrayAction::OpenDashboard => {
                        let url = cached_cfg.lock().unwrap().as_ref().map(|c| c.base_url.clone()).unwrap_or_else(|| "http://127.0.0.1:8000".into());
                        open_url_in_browser(&url);
                    }
                    TrayAction::OpenConfigDir => {
                        open_url_in_browser(&config_dir().to_string_lossy());
                    }
                    other => {
                        let cfg = {
                            let mut g = cached_cfg.lock().unwrap();
                            if g.is_none() { *g = load_cli_config().ok(); }
                            g.clone()
                        };
                        if let Some(cfg) = cfg {
                            let poll = poll_status.clone();
                            rt.spawn(async move {
                                let _ = dispatch_action(&cfg, other).await;
                                poll();
                            });
                        }
                    }
                }
            }
        }
        if last_poll.elapsed() >= Duration::from_secs(3) {
            poll_status();
            last_poll = std::time::Instant::now();
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    Ok(())
}

async fn dispatch_action(cfg: &CliConfig, act: TrayAction) -> Result<()> {
    match act {
        TrayAction::ToggleBlackout => { let _ = call_api(cfg, "POST", "/api/blackout/toggle", None).await?; }
        TrayAction::StartEffect(eff) => { let _ = call_api(cfg, "POST", &format!("/api/effect/{eff}"), None).await?; }
        TrayAction::SolidColor(hex) => { let _ = call_api(cfg, "POST", &format!("/api/effect/solid?args={hex}"), None).await?; }
        TrayAction::BrightnessPreset(p) => { let _ = call_api(cfg, "POST", "/api/brightness", Some(serde_json::to_vec(&json!({"preset": p}))?)).await?; }
        TrayAction::BrightnessSleep(en, sec) => { let _ = call_api(cfg, "POST", "/api/brightness", Some(serde_json::to_vec(&json!({"sleep_enabled": en, "sleep_timeout_sec": sec}))?)).await?; }
        TrayAction::ExhaustMode(m) => { let _ = call_api(cfg, "POST", "/api/exhaust", Some(serde_json::to_vec(&json!({"mode": m}))?)).await?; }
        TrayAction::ExhaustBright(b) => { let _ = call_api(cfg, "POST", "/api/exhaust", Some(serde_json::to_vec(&json!({"brightness": b}))?)).await?; }
        TrayAction::ControllerMode(m) => { let _ = call_api(cfg, "POST", "/api/controller", Some(serde_json::to_vec(&json!({"influence_mode": m}))?)).await?; }
        TrayAction::ControllerLedMode(m) => { let _ = call_api(cfg, "POST", "/api/controller", Some(serde_json::to_vec(&json!({"led_mode": m}))?)).await?; }
        TrayAction::CopilotMode(m) => { let _ = call_api(cfg, "POST", "/api/copilot", Some(serde_json::to_vec(&json!({"controller_mode": m}))?)).await?; }
        TrayAction::CopilotAction(a) => {
            let p = if a == "prism" { json!({"color_scheme_mode": "prism"}) } else { json!({"service_action": a}) };
            let _ = call_api(cfg, "POST", "/api/copilot", Some(serde_json::to_vec(&p)?)).await?;
        }
        TrayAction::MusicSource(s) => { let _ = call_api(cfg, "POST", "/api/music/config", Some(serde_json::to_vec(&json!({"capture_source": s}))?)).await?; }
        TrayAction::MusicAuto(en) => { let _ = call_api(cfg, "POST", "/api/music/config", Some(serde_json::to_vec(&json!({"auto_music_mode": en}))?)).await?; }
        TrayAction::GamesAutoTrack(st) => { let _ = call_api(cfg, "POST", "/api/games/settings", Some(serde_json::to_vec(&json!({"auto_app_mode": st != "off", "app_switch_style": st}))?)).await?; }
        TrayAction::GamesScan => { let _ = call_api(cfg, "POST", "/api/games/scan", None).await?; }
        TrayAction::TestNotify => { let _ = call_api(cfg, "POST", "/api/notify?color=00F0FF&style=triple_flash&zones=all&duration_ms=1500", None).await?; }
        TrayAction::OpenDashboard | TrayAction::OpenConfigDir | TrayAction::RefreshStatus | TrayAction::RestartDaemon | TrayAction::Quit => {}
    }
    Ok(())
}
