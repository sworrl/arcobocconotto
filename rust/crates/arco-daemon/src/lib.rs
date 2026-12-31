use anyhow::Result;
use chrono::Utc;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::net::TcpListener;

use arco_audio::{has_active_playback_stream, AudioCapture};
use arco_core::{config_file, AuthManager, PairingManager, TrackMetadata};
use arco_effects::EffectEngine;
use arco_games::{ActiveGameStatus, GameEffectCoordinator, GamesManager};
use arco_hid::{
    ensure_controller_tracker_started, ensure_copilot_started, BridgeServer, Fleet,
    DEFAULT_BRIDGE_PORT,
};
use arco_media::{
    current_audio_state_for_effects, start_media_sync_watcher, EffectCoordinator,
};
use arco_server::{build_router, AppState, WsHub};
use arco_weather::{set_global_weather_manager, WeatherManager};

fn env_or_config(env_key: &str, config_name: &str) -> PathBuf {
    match std::env::var(env_key) {
        Ok(val) if !val.trim().is_empty() => PathBuf::from(val.trim()),
        _ => config_file(config_name),
    }
}

static LOG_MU: std::sync::LazyLock<std::sync::Mutex<()>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(()));

fn log_daemon(msg: &str) {
    let _g = LOG_MU.lock().unwrap();
    let path = config_file("daemon.log");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > 512 * 1024 {
            let old = config_file("daemon.log.old");
            let _ = std::fs::rename(&path, &old);
        }
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
        use std::io::Write;
        let _ = writeln!(f, "[{}] {msg}", Utc::now().to_rfc3339());
    }
}

fn install_panic_hook() {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            log_daemon(&format!("PANIC: {info}"));
            prev(info);
        }));
    });
}

#[cfg(windows)]
struct DaemonInstanceGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
unsafe impl Send for DaemonInstanceGuard {}

#[cfg(windows)]
impl Drop for DaemonInstanceGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
fn acquire_daemon_single_instance() -> Option<DaemonInstanceGuard> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::GetLastError;
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = "Local\\ArcobocconottoDaemonSingleInstance\0"
        .encode_utf16()
        .collect();
    let h = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;
    if unsafe { GetLastError() }.0 == 183 {
        unsafe {
            let _ = windows::Win32::Foundation::CloseHandle(h);
        }
        return None;
    }
    Some(DaemonInstanceGuard(h))
}

#[cfg(windows)]
fn enable_eco_qos() {
    use core::ffi::c_void;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetProcessInformation,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_STATE,
    };

    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    };
    unsafe {
        let _ = SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            &state as *const _ as *const c_void,
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        );
    }
}

struct DaemonCoordinator {
    engine: Arc<EffectEngine>,
    ws_hub: Arc<WsHub>,
}

impl EffectCoordinator for DaemonCoordinator {
    fn current_effect(&self) -> String {
        self.engine.status()
    }

    fn start_effect(&self, effect: &str) {
        let _ = self.engine.start(effect, &[]);
        self.ws_hub.broadcast_status(&self.engine.status());
    }

    fn start_auto_music_effect(&self, effect: &str) {
        let _ = self.engine.start_auto_music(effect);
        self.ws_hub.broadcast_status(&self.engine.status());
    }

    fn previous_non_music_effect(&self) -> String {
        self.engine.previous_non_music_effect()
    }

    fn on_track_changed(&self, track: TrackMetadata) {
        self.ws_hub.broadcast_track_changed(&track);
    }
}

impl GameEffectCoordinator for DaemonCoordinator {
    fn current_effect(&self) -> String {
        self.engine.status()
    }

    fn start_effect(&self, effect: &str) {
        let _ = self.engine.start(effect, &[]);
        self.ws_hub.broadcast_status(&self.engine.status());
    }

    fn on_game_status_changed(&self, status: ActiveGameStatus) {
        if let Ok(v) = serde_json::to_value(&status) {
            self.ws_hub.broadcast_event("game_status_change", v);
        }
        self.ws_hub.broadcast_status(&self.engine.status());
    }
}

async fn wait_for_shutdown_signal(mut shutdown_rx: tokio::sync::watch::Receiver<bool>) {
    let api_shutdown = async move {
        while !*shutdown_rx.borrow_and_update() {
            if shutdown_rx.changed().await.is_err() {
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        let mut term = signal(SignalKind::terminate()).ok();
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = async {
                if let Some(ref mut s) = term {
                    s.recv().await;
                } else {
                    std::future::pending::<()>().await;
                }
            } => {}
            _ = api_shutdown => {}
        }
    }
    #[cfg(not(unix))]
    {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = api_shutdown => {}
        }
    }
}

pub fn run_bridge_forever(addr_opt: Option<&str>) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        let bind_addr = addr_opt
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| format!("127.0.0.1:{DEFAULT_BRIDGE_PORT}"));
        #[cfg(windows)]
        enable_eco_qos();
        ensure_copilot_started();
        ensure_controller_tracker_started();
        let bridge = BridgeServer::start(&bind_addr)?;
        eprintln!("[redragon-bridge] listening on {bind_addr}");
        let (_tx, rx) = tokio::sync::watch::channel(false);
        wait_for_shutdown_signal(rx).await;
        bridge.close();
        Ok(())
    })
}

pub fn run_server_sync() -> Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(run_server_async())
}

pub async fn run_server_async() -> Result<()> {
    install_panic_hook();
    #[cfg(windows)]
    let _single_guard = match acquire_daemon_single_instance() {
        Some(g) => g,
        None => {
            log_daemon("Duplicate arcobocconotto daemon instance detected; exiting.");
            return Ok(());
        }
    };
    #[cfg(windows)]
    enable_eco_qos();
    log_daemon("Starting arcobocconotto daemon");
    let rt_handle = tokio::runtime::Handle::current();

    // 1. Start embedded Redragon/ITE + LightBar HID bridge unless port 7744 is already bound
    let kb_addr = std::env::var("KEYBOARD_ADDR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("127.0.0.1:{DEFAULT_BRIDGE_PORT}"));
    let embedded_bridge = BridgeServer::start(&kb_addr).ok();
    ensure_copilot_started();
    ensure_controller_tracker_started();

    // 2. Connect synchronized OpenRGB + Direct HID fleet
    let fleet = Fleet::connect_default();

    // 3. Create EffectEngine and point state persistence to STATE_PATH or config dir
    let engine = EffectEngine::new(Arc::clone(&fleet), rt_handle.clone());
    engine.set_state_path(env_or_config("STATE_PATH", "state.json"));

    // 4. WebSocket broadcast hub + Coordinator bridging Media & Game changes into engine + UI
    let ws_hub = WsHub::new(Arc::clone(&engine));
    let coord = Arc::new(DaemonCoordinator {
        engine: Arc::clone(&engine),
        ws_hub: Arc::clone(&ws_hub),
    });

    // 5. Audio DSP capture + 18ms stream-aware effect push loop
    let audio_cap = Arc::new(AudioCapture::new());
    audio_cap.start();
    let audio_stop = Arc::new(AtomicBool::new(false));
    {
        let cap = Arc::clone(&audio_cap);
        let eng = Arc::clone(&engine);
        let stop = Arc::clone(&audio_stop);
        rt_handle.spawn(async move {
            let mut zero_sent = false;
            while !stop.load(Ordering::Relaxed) {
                if !has_active_playback_stream() {
                    if !zero_sent {
                        let mut idle = cap.get_state();
                        idle.level = 0.0;
                        idle.beat = 0.0;
                        idle.bands = [0.0; 8];
                        idle.bands20 = [0.0; 20];
                        eng.push_audio_state(idle);
                        zero_sent = true;
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    continue;
                }
                tokio::time::sleep(Duration::from_millis(18)).await;
                let mut aud = cap.get_state();
                let stale = aud
                    .last_update
                    .map(|u| (Utc::now() - u).num_milliseconds().abs() >= 1200)
                    .unwrap_or(true);
                if stale {
                    aud = current_audio_state_for_effects();
                }
                let recent = aud
                    .last_update
                    .map(|u| (Utc::now() - u).num_milliseconds().abs() < 1200)
                    .unwrap_or(false);
                if recent || aud.level > 0.005 {
                    eng.push_audio_state(aud);
                    zero_sent = false;
                }
            }
        });
    }

    // 6. Media & Spotify Connect watcher
    let media_stop = start_media_sync_watcher(
        Arc::clone(&coord) as Arc<dyn EffectCoordinator>,
        rt_handle.clone(),
    );

    // 7. Weather & Space/Celestial telemetry manager
    let weather_path = env_or_config("WEATHER_CONFIG_PATH", "weather.json");
    let weather = WeatherManager::load_or_create(&weather_path);
    set_global_weather_manager(Arc::clone(&weather));
    {
        let hub = Arc::clone(&ws_hub);
        weather.set_on_update(Arc::new(move |data| {
            hub.broadcast_weather_update(data);
        }));
    }
    let weather_stop = weather.start(&rt_handle);

    // 8. Universal App, Game & Retro/ES-DE/RetroArch manager
    let games_path = env_or_config("GAMES_CONFIG_PATH", "games.json");
    let games = GamesManager::load_or_create(&games_path);
    let games_stop = games.start(Arc::clone(&coord) as Arc<dyn GameEffectCoordinator>);

    // 9. Auth (Argon2id + DPAPI/AES sealed HMAC keys) & Paired Devices
    let secrets_path = env_or_config("SECRETS_PATH", "secrets.json");
    let auth = Arc::new(AuthManager::load_or_create(&secrets_path)?);
    let paired_path = env_or_config("PAIRED_DEVICES_PATH", "paired_devices.json");
    let pairing = Arc::new(PairingManager::load_or_create(&paired_path));

    // 10. HTTP/WebSocket API Server
    let bind_addr = std::env::var("BIND_ADDR")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "127.0.0.1:8000".to_string());
    let listener = {
        let mut bound = None;
        let mut last_err = None;
        for attempt in 1..=5 {
            match TcpListener::bind(&bind_addr).await {
                Ok(l) => {
                    bound = Some(l);
                    break;
                }
                Err(e) => {
                    log_daemon(&format!(
                        "HTTP bind {bind_addr} attempt {attempt}/5 failed: {e}"
                    ));
                    last_err = Some(e);
                    if attempt < 5 {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                    }
                }
            }
        }
        match bound {
            Some(l) => l,
            None => {
                let err = last_err.unwrap();
                log_daemon(&format!("HTTP bind {bind_addr} exhausted retries: {err}"));
                return Err(err.into());
            }
        }
    };
    log_daemon(&format!("HTTP API & WebUI listening on http://{bind_addr}"));
    eprintln!("[arcobocconotto] WebUI & API listening on http://{bind_addr}");

    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let app_state = Arc::new(AppState {
        auth,
        engine: Arc::clone(&engine),
        pairing: Some(pairing),
        weather: Some(weather),
        games: Some(games),
        ws_hub,
        rt_handle: rt_handle.clone(),
        shutdown_tx: Some(shutdown_tx),
    });
    let app = build_router(app_state).into_make_service_with_connect_info::<SocketAddr>();

    // 11. Restore previous active lighting state after initial hardware & weather warmup (1.5s)
    {
        let eng = Arc::clone(&engine);
        rt_handle.spawn(async move {
            tokio::time::sleep(Duration::from_millis(1500)).await;
            let _ = eng.load_and_restore_state();
        });
    }

    // 12. Serve until Ctrl+C / SIGTERM / API shutdown, then shut down cleanly
    let serve_res = axum::serve(listener, app)
        .with_graceful_shutdown(wait_for_shutdown_signal(shutdown_rx))
        .await;
    log_daemon("Shutting down arcobocconotto daemon");

    audio_stop.store(true, Ordering::Relaxed);
    media_stop.store(true, Ordering::Relaxed);
    weather_stop.store(true, Ordering::Relaxed);
    games_stop.store(true, Ordering::Relaxed);
    engine.shutdown();
    audio_cap.stop();
    fleet.close();
    if let Some(br) = embedded_bridge {
        br.close();
    }

    serve_res?;
    Ok(())
}
