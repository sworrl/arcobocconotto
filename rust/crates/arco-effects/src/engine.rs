use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

use arco_core::{
    is_dedicated_music_effect, is_transient_effect, write_json_atomic, AudioState, Color,
    DynamicZoneDescriptor, EngineState, TrackMetadata,
};
use arco_games::{ActiveGameStatus, GameEffectCoordinator};
use arco_hid::{Fleet, KEYBOARD_ZONE};
use arco_media::{set_manual_track_metadata, EffectCoordinator, MUSIC_THEMES};

use crate::builtins::run_builtin_effect;
use crate::game_profiles::{run_game_profile_effect, GAME_TACTICAL_THEMES};
use crate::music::run_music_effect;
use crate::reactive::{run_reactive_effect, REACTIVE_THEMES};
use crate::themes::{
    run_theme_motion, MotionType, ThemeDef, ARGB_ZONES, GPU_ZONE, MOUSE_ZONES, PHYSICAL_ZONE_ORDER,
    RAM_ZONES, ALL_THEMES,
};
use crate::weather::run_weather_effect;

static GLOBAL_AUDIO: LazyLock<RwLock<(AudioState, Instant)>> =
    LazyLock::new(|| RwLock::new((AudioState::default(), Instant::now() - Duration::from_secs(60))));
static LAST_NON_MUSIC_EFFECT: LazyLock<RwLock<String>> =
    LazyLock::new(|| RwLock::new("weather_metrics".to_string()));

pub(crate) fn current_last_non_music_effect() -> String {
    LAST_NON_MUSIC_EFFECT.read().unwrap().clone()
}

pub fn current_engine_audio_merged<F: FnOnce() -> AudioState>(capture_fn: F) -> AudioState {
    let pushed = GLOBAL_AUDIO.read().unwrap().clone();
    if pushed.1.elapsed() < Duration::from_millis(1200) && pushed.0.level > 0.01 {
        return pushed.0;
    }
    capture_fn()
}

pub static REGISTERED_NAMES: LazyLock<Vec<String>> = LazyLock::new(|| {
    let mut set = HashSet::<String>::new();
    for t in ALL_THEMES.iter().chain(GAME_TACTICAL_THEMES.iter()).chain(REACTIVE_THEMES.iter()) {
        set.insert(t.id.to_string());
    }
    for m in MUSIC_THEMES {
        set.insert(m.id.to_string());
    }
    for name in [
        "argb_runner", "fleet_runner", "cyberpunk", "matrix", "synthwave", "aurora", "supernova",
        "abyss", "magma", "ice_shard", "tokyo_pastel", "candlelight", "rainbow_wave", "glitch",
        "hyper_strobe", "pulse", "firefly_chase", "miku", "miku_snake", "rainbow_chain",
        "rainbow_chase", "rainbow_coarse", "rainbow_stepped", "random_chase", "rainbow_random",
        "random_chain", "miku_vocaloid", "miku_diva", "miku_concert", "hatsune_miku",
        "audio_push", "solid", "off", "weather_live", "weather_metrics", "weather_ambient",
        "weather_continuous", "weather_thunderstorm", "weather_blizzard", "weather_rain",
        "weather_semaphore", "weather_aurora_solar",
    ] {
        set.insert(name.to_string());
    }
    let mut list: Vec<String> = set.into_iter().collect();
    list.sort();
    list
});

pub fn list_effects() -> Vec<String> {
    REGISTERED_NAMES.clone()
}

pub fn has_effect(name: &str) -> bool {
    REGISTERED_NAMES.binary_search(&name.to_string()).is_ok()
}

pub fn get_themes_list() -> Vec<ThemeDef> {
    let mut list = Vec::with_capacity(
        GAME_TACTICAL_THEMES.len() + ALL_THEMES.len() + REACTIVE_THEMES.len() + MUSIC_THEMES.len(),
    );
    list.extend_from_slice(GAME_TACTICAL_THEMES);
    list.extend_from_slice(ALL_THEMES);
    list.extend_from_slice(REACTIVE_THEMES);
    for mt in MUSIC_THEMES {
        list.push(ThemeDef {
            id: mt.id,
            name: mt.name,
            category: "\u{1f3b5} Music & Visualizer",
            description: mt.description,
            palette_hex: mt.palette_hex,
            motion: MotionType::Wave,
            speed: 1.0,
        });
    }
    list
}

pub fn get_themes_by_category() -> HashMap<String, Vec<ThemeDef>> {
    let mut out: HashMap<String, Vec<ThemeDef>> = HashMap::new();
    for t in get_themes_list() {
        out.entry(t.category.to_string()).or_default().push(t);
    }
    out
}

pub fn resolve_target_zones(zone_names: &[String], max_zones: usize) -> HashSet<usize> {
    let mut res = HashSet::new();
    if zone_names.is_empty() {
        return (0..max_zones).collect();
    }
    for raw in zone_names {
        let zn = raw.trim().to_lowercase();
        match zn.as_str() {
            "all" | "*" => res.extend(0..max_zones),
            "fans" | "argb" => res.extend(ARGB_ZONES),
            "ram" => res.extend(RAM_ZONES),
            "mouse" => res.extend(MOUSE_ZONES),
            "keyboard" | "kb" | "keys" => { res.insert(KEYBOARD_ZONE); }
            "keyboard+mouse" | "mouse+keyboard" | "peripherals" => {
                res.insert(KEYBOARD_ZONE);
                res.extend(MOUSE_ZONES);
            }
            "mobo" | "motherboard" => res.extend([8, 9, 10, 11]),
            "gpu" => { res.insert(GPU_ZONE); }
            "fans+ram" | "ram+fans" => { res.extend(ARGB_ZONES); res.extend(RAM_ZONES); }
            "fans+mouse" | "mouse+fans" => { res.extend(ARGB_ZONES); res.extend(MOUSE_ZONES); }
            "ram+mouse" | "mouse+ram" => { res.extend(RAM_ZONES); res.extend(MOUSE_ZONES); }
            other => {
                if let Ok(zi) = other.parse::<usize>() {
                    if zi < max_zones { res.insert(zi); }
                }
            }
        }
    }
    if res.is_empty() {
        (0..max_zones).collect()
    } else {
        res
    }
}

pub fn parse_color_or_hex(input: &str) -> Color {
    let clean = input.trim().trim_start_matches('#').to_lowercase();
    match clean.as_str() {
        "red" => Color::new(255, 0, 0),
        "green" => Color::new(0, 255, 65),
        "blue" => Color::new(0, 120, 255),
        "cyan" | "teal" | "miku" => Color::new(0, 240, 255),
        "magenta" | "pink" => Color::new(255, 0, 85),
        "purple" => Color::new(128, 0, 255),
        "yellow" => Color::new(255, 230, 0),
        "amber" | "orange" => Color::new(255, 120, 0),
        "white" => Color::WHITE,
        _ => Color::from_hex(&clean, Color::new(0, 240, 255)),
    }
}

struct EngineInner {
    current_effect: String,
    current_args: Vec<String>,
    previous_effect: String,
    previous_args: Vec<String>,
    is_notifying: bool,
    saved_effect: String,
    saved_args: Vec<String>,
    notify_id: u64,
    cancel_tx: Option<watch::Sender<bool>>,
    direct_tx: mpsc::Sender<Color>,
    direct_rx: Option<mpsc::Receiver<Color>>,
    state_path: Option<PathBuf>,
}

pub struct EffectEngine {
    pub fleet: Arc<Fleet>,
    rt_handle: tokio::runtime::Handle,
    inner: Mutex<EngineInner>,
}

fn uses_native_audio_render(effect_name: &str) -> bool {
    is_dedicated_music_effect(effect_name)
        || ((effect_name == "game_generative" || effect_name == "controller_hud")
            && arco_media::get_music_audio_config().game_music_fusion != "off")
}

impl EffectEngine {
    pub fn new(fleet: Arc<Fleet>, rt_handle: tokio::runtime::Handle) -> Arc<Self> {
        let (direct_tx, direct_rx) = mpsc::channel(32);
        Arc::new(Self {
            fleet,
            rt_handle,
            inner: Mutex::new(EngineInner {
                current_effect: "off".to_string(),
                current_args: Vec::new(),
                previous_effect: "weather_metrics".to_string(),
                previous_args: Vec::new(),
                is_notifying: false,
                saved_effect: String::new(),
                saved_args: Vec::new(),
                notify_id: 0,
                cancel_tx: None,
                direct_tx,
                direct_rx: Some(direct_rx),
                state_path: None,
            }),
        })
    }

    pub fn set_state_path(&self, path: impl Into<PathBuf>) {
        self.inner.lock().unwrap().state_path = Some(path.into());
    }

    fn save_state_locked(&self, st: &EngineInner) {
        let Some(ref path) = st.state_path else { return; };
        let active = if st.is_notifying { st.saved_effect.clone() } else { st.current_effect.clone() };
        let (prev, prev_args) = if is_transient_effect(&active) && is_transient_effect(&st.previous_effect) {
            ("weather_metrics".to_string(), Vec::new())
        } else {
            (st.previous_effect.clone(), st.previous_args.clone())
        };
        let payload = EngineState {
            active_effect: active,
            args: Some(st.current_args.clone()),
            previous_effect: Some(prev),
            previous_args: Some(prev_args),
            last_updated: Utc::now().to_rfc3339(),
        };
        let _ = write_json_atomic(path, &payload, false);
    }

    pub fn load_and_restore_state(self: &Arc<Self>) -> anyhow::Result<()> {
        let sp = self.inner.lock().unwrap().state_path.clone();
        let Some(path) = sp else {
            return self.start("weather_metrics", &[]);
        };
        let Ok(raw) = fs::read(&path) else {
            return self.start("weather_metrics", &[]);
        };
        let Ok(st) = serde_json::from_slice::<EngineState>(&raw) else {
            return self.start("weather_metrics", &[]);
        };
        let prev = st.previous_effect.clone().unwrap_or_default();
        let prev_args = st.previous_args.clone().unwrap_or_default();
        if !prev.is_empty() && !is_transient_effect(&prev) {
            let mut inner = self.inner.lock().unwrap();
            inner.previous_effect = prev.clone();
            inner.previous_args = prev_args.clone();
            if !is_dedicated_music_effect(&prev) {
                *LAST_NON_MUSIC_EFFECT.write().unwrap() = prev.clone();
            }
        }
        if is_transient_effect(&st.active_effect) || is_dedicated_music_effect(&st.active_effect) {
            if !prev.is_empty() && !is_transient_effect(&prev) && !is_dedicated_music_effect(&prev) && has_effect(&prev) {
                return self.start(&prev, &prev_args);
            }
            return self.start("weather_metrics", &[]);
        }
        let act_args = st.args.unwrap_or_default();
        if has_effect(&st.active_effect) {
            self.start(&st.active_effect, &act_args)
        } else {
            self.start("weather_metrics", &[])
        }
    }

    pub fn start(self: &Arc<Self>, name: &str, args: &[String]) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        self.start_locked(&mut inner, name, args, true)
    }

    pub fn start_auto_music(self: &Arc<Self>, name: &str) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        self.start_locked(&mut inner, name, &[], false)
    }

    pub fn previous_non_music_effect(&self) -> String {
        let inner = self.inner.lock().unwrap();
        if !inner.previous_effect.is_empty()
            && !is_transient_effect(&inner.previous_effect)
            && !is_dedicated_music_effect(&inner.previous_effect)
        {
            inner.previous_effect.clone()
        } else {
            "weather_metrics".to_string()
        }
    }

    fn start_locked(&self, inner: &mut EngineInner, name: &str, args: &[String], persist_active: bool) -> anyhow::Result<()> {
        if !has_effect(name) {
            anyhow::bail!("unknown effect: {name}");
        }
        if let Some(tx) = inner.cancel_tx.take() {
            let _ = tx.send(true);
        }
        self.fleet.start_transition(Duration::from_millis(650));

        let (cancel_tx, cancel_rx) = watch::channel(false);
        inner.cancel_tx = Some(cancel_tx);
        inner.current_effect = name.to_string();
        inner.current_args = args.to_vec();
        if !is_transient_effect(name) && !is_dedicated_music_effect(name) {
            inner.previous_effect = name.to_string();
            inner.previous_args = args.to_vec();
            *LAST_NON_MUSIC_EFFECT.write().unwrap() = name.to_string();
        }
        if persist_active {
            self.save_state_locked(inner);
        }

        let aud = current_engine_audio_merged(arco_media::current_audio_state_for_effects);
        self.fleet.set_live_audio(arco_core::LiveAudioSnapshot {
            level: aud.level,
            beat: aud.beat,
            bands: aud.bands,
            bands20: aud.bands20,
            active: aud.level > 0.015,
            is_music_effect: uses_native_audio_render(name),
        });

        let eff_name = name.to_string();
        let eff_args = args.to_vec();
        let fleet = Arc::clone(&self.fleet);
        let direct_rx = if name == "audio_push" {
            let taken = inner.direct_rx.take();
            let (ntx, nrx) = mpsc::channel(32);
            inner.direct_tx = ntx;
            inner.direct_rx = Some(nrx);
            taken
        } else {
            None
        };

        self.rt_handle.spawn(async move {
            run_effect_by_name(&eff_name, cancel_rx, fleet, direct_rx, eff_args).await;
        });
        Ok(())
    }

    pub fn stop(&self) -> anyhow::Result<()> {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        self.stop_locked(&mut inner);
        Ok(())
    }

    pub fn shutdown(&self) {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        if let Some(tx) = inner.cancel_tx.take() {
            let _ = tx.send(true);
        }
    }

    fn stop_locked(&self, inner: &mut EngineInner) {
        if let Some(tx) = inner.cancel_tx.take() {
            let _ = tx.send(true);
        }
        if !inner.current_effect.is_empty() && !is_transient_effect(&inner.current_effect) {
            inner.previous_effect = inner.current_effect.clone();
            inner.previous_args = inner.current_args.clone();
        }
        inner.current_effect = "off".to_string();
        inner.current_args.clear();
        self.save_state_locked(inner);

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        inner.cancel_tx = Some(cancel_tx);
        let fleet = Arc::clone(&self.fleet);
        self.rt_handle.spawn(async move {
            tokio::select! {
                _ = cancel_rx.changed() => {}
                _ = fleet.transition_all(Color::BLACK, Duration::from_millis(480)) => {}
            }
        });
    }

    pub fn resume(self: &Arc<Self>) -> anyhow::Result<(String, Vec<String>)> {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        let (target, args) = if is_transient_effect(&inner.previous_effect) || !has_effect(&inner.previous_effect) {
            ("weather_metrics".to_string(), Vec::new())
        } else {
            (inner.previous_effect.clone(), inner.previous_args.clone())
        };
        self.start_locked(&mut inner, &target, &args, true)?;
        Ok((target, args))
    }

    pub fn toggle_blackout(self: &Arc<Self>) -> anyhow::Result<(bool, String)> {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        if inner.current_effect.is_empty() || inner.current_effect == "off" {
            let (target, args) = if is_transient_effect(&inner.previous_effect) || !has_effect(&inner.previous_effect) {
                ("weather_metrics".to_string(), Vec::new())
            } else {
                (inner.previous_effect.clone(), inner.previous_args.clone())
            };
            self.start_locked(&mut inner, &target, &args, true)?;
            Ok((false, target))
        } else {
            self.stop_locked(&mut inner);
            Ok((true, "off".to_string()))
        }
    }

    pub fn previous_effect(&self) -> String {
        let inner = self.inner.lock().unwrap();
        if inner.previous_effect.is_empty() || inner.previous_effect == "off" {
            "weather_metrics".to_string()
        } else {
            inner.previous_effect.clone()
        }
    }

    pub fn status(&self) -> String {
        let inner = self.inner.lock().unwrap();
        if inner.current_effect.is_empty() { "off".to_string() } else { inner.current_effect.clone() }
    }

    pub fn current_args(&self) -> Vec<String> {
        self.inner.lock().unwrap().current_args.clone()
    }

    pub fn push_audio_state(&self, state: AudioState) {
        *GLOBAL_AUDIO.write().unwrap() = (state.clone(), Instant::now());
        let eff = self.status();
        self.fleet.set_live_audio(arco_core::LiveAudioSnapshot {
            level: state.level,
            beat: state.beat,
            bands: state.bands,
            bands20: state.bands20,
            active: state.level > 0.015,
            is_music_effect: uses_native_audio_render(&eff),
        });
    }

    pub fn get_audio_state(&self) -> AudioState {
        current_engine_audio_merged(arco_media::current_audio_state_for_effects)
    }

    pub fn push_track_metadata(&self, meta: TrackMetadata) {
        set_manual_track_metadata(meta);
    }

    pub fn get_track_metadata(&self) -> TrackMetadata {
        arco_media::get_global_track_metadata()
    }

    pub fn get_dynamic_zones(&self) -> Vec<DynamicZoneDescriptor> {
        self.fleet.get_dynamic_zone_descriptors()
    }

    pub fn set_zone_colors(&self, zone_idx: usize, colors: Vec<Color>) -> anyhow::Result<()> {
        if zone_idx >= self.fleet.zones.len() {
            anyhow::bail!("zone index out of range");
        }
        let fleet = Arc::clone(&self.fleet);
        fleet.start_transition(Duration::from_millis(450));
        self.rt_handle.spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(25));
            let mut m = HashMap::new();
            m.insert(zone_idx, colors);
            for _ in 0..18usize {
                ticker.tick().await;
                fleet.set_zone_led_arrays(&m);
            }
        });
        Ok(())
    }

    pub fn trigger_notification(
        self: &Arc<Self>,
        hex_color: &str,
        style: &str,
        target_zones: &[String],
        duration_ms: u64,
    ) {
        let col = parse_color_or_hex(hex_color);
        let style_norm = if style.is_empty() { "pulse".to_string() } else { style.to_string() };
        let dur_ms = if duration_ms == 0 { 1800 } else { duration_ms };
        let zones = resolve_target_zones(target_zones, self.fleet.zones.len());

        let (cancel_rx, notif_id) = {
            let mut inner = self.inner.lock().unwrap();
            if !inner.is_notifying {
                inner.saved_effect = inner.current_effect.clone();
                inner.saved_args = inner.current_args.clone();
            }
            inner.is_notifying = true;
            inner.notify_id += 1;
            let nid = inner.notify_id;
            if let Some(tx) = inner.cancel_tx.take() {
                let _ = tx.send(true);
            }
            if style_norm == "double_strobe" || style_norm == "triple_flash" {
                self.fleet.cancel_transition();
            } else {
                self.fleet.start_transition(Duration::from_millis(260));
            }
            let (tx, rx) = watch::channel(false);
            inner.cancel_tx = Some(tx);
            inner.current_effect = format!("notify_{style_norm}");
            (rx, nid)
        };

        let engine = Arc::clone(self);
        self.rt_handle.spawn(async move {
            run_notification_animation(cancel_rx, &engine.fleet, col, &style_norm, &zones, dur_ms).await;
            let mut inner = engine.inner.lock().unwrap();
            if inner.notify_id == notif_id && inner.is_notifying {
                inner.is_notifying = false;
                let saved = inner.saved_effect.clone();
                let saved_args = inner.saved_args.clone();
                if !is_transient_effect(&saved) && has_effect(&saved) {
                    let _ = engine.start_locked(&mut inner, &saved, &saved_args, true);
                } else {
                    engine.stop_locked(&mut inner);
                }
            }
        });
    }

    pub fn direct_push(&self, c: Color) -> bool {
        let inner = self.inner.lock().unwrap();
        if inner.current_effect != "audio_push" {
            return false;
        }
        let _ = inner.direct_tx.try_send(c);
        true
    }
}

impl EffectCoordinator for EffectEngine {
    fn current_effect(&self) -> String {
        self.status()
    }
    fn start_effect(&self, effect: &str) {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        let _ = self.start_locked(&mut inner, effect, &[], true);
    }
    fn start_auto_music_effect(&self, effect: &str) {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        let _ = self.start_locked(&mut inner, effect, &[], false);
    }
    fn previous_non_music_effect(&self) -> String {
        EffectEngine::previous_non_music_effect(self)
    }
    fn on_track_changed(&self, _track: TrackMetadata) {}
}

impl GameEffectCoordinator for EffectEngine {
    fn current_effect(&self) -> String {
        self.status()
    }
    fn start_effect(&self, effect: &str) {
        let mut inner = self.inner.lock().unwrap();
        inner.is_notifying = false;
        let _ = self.start_locked(&mut inner, effect, &[], true);
    }
    fn on_game_status_changed(&self, _status: ActiveGameStatus) {}
}

async fn run_effect_by_name(
    name: &str,
    cancel: watch::Receiver<bool>,
    fleet: Arc<Fleet>,
    direct_rx: Option<mpsc::Receiver<Color>>,
    args: Vec<String>,
) {
    if run_builtin_effect(name, cancel.clone(), Arc::clone(&fleet), direct_rx, args).await {
        return;
    }
    if run_reactive_effect(name, cancel.clone(), Arc::clone(&fleet)).await {
        return;
    }
    if run_game_profile_effect(name, cancel.clone(), Arc::clone(&fleet)).await {
        return;
    }
    if run_music_effect(name, cancel.clone(), Arc::clone(&fleet)).await {
        return;
    }
    if run_weather_effect(name, cancel.clone(), Arc::clone(&fleet)).await {
        return;
    }
    if let Some(theme) = ALL_THEMES.iter().find(|t| t.id == name) {
        run_theme_motion(theme.id, cancel, fleet, theme.palette_hex, theme.motion, theme.speed).await;
    }
}

async fn run_notification_animation(
    mut cancel: watch::Receiver<bool>,
    fleet: &Fleet,
    col: Color,
    style: &str,
    zones: &HashSet<usize>,
    duration_ms: u64,
) {
    let mut ticker = tokio::time::interval(Duration::from_millis(25));
    let start = Instant::now();
    let total_dur = Duration::from_millis(duration_ms);
    let instant_push = style == "double_strobe" || style == "triple_flash";

    loop {
        tokio::select! {
            _ = cancel.changed() => return,
            _ = ticker.tick() => {
                let elapsed = start.elapsed();
                if elapsed >= total_dur { return; }
                let progress = elapsed.as_secs_f64() / total_dur.as_secs_f64();
                if style == "comet" || style == "chase" {
                    let pos = (progress * PHYSICAL_ZONE_ORDER.len() as f64 * 1.2 * 8.0) as usize;
                    let active_zi = PHYSICAL_ZONE_ORDER[pos % PHYSICAL_ZONE_ORDER.len()];
                    let arrays: HashMap<usize, Vec<Color>> = zones.iter().map(|&zi| {
                        let c = if zi == active_zi { col } else { Color::BLACK };
                        (zi, vec![c; fleet.zones[zi].led_count])
                    }).collect();
                    fleet.set_zone_led_arrays_instant(&arrays);
                    continue;
                }

                let mut is_blackout = false;
                let active_col = match style {
                    "double_strobe" => {
                        if (0.0..0.20).contains(&progress) || (0.35..0.55).contains(&progress) { col }
                        else if progress >= 0.70 { let f = 1.0 - (progress - 0.70) / 0.30; col.scale(f * f) }
                        else { is_blackout = true; Color::BLACK }
                    }
                    "triple_flash" => {
                        let eval_pulse = |p: f64, cut: f64, pow: f64| -> f64 {
                            if p < cut { p / cut } else { (1.0 - (p - cut) / (1.0 - cut)).powf(pow) }
                        };
                        if progress < 0.22 {
                            let i = eval_pulse(progress / 0.22, 0.3, 2.2);
                            let c = col.scale(i);
                            if i > 0.85 { c.blend(Color::WHITE, ((i - 0.85) / 0.15) * 0.35) } else { c }
                        } else if progress < 0.44 {
                            let i = eval_pulse((progress - 0.22) / 0.22, 0.3, 2.2);
                            let c = col.scale(i);
                            if i > 0.85 { c.blend(Color::WHITE, ((i - 0.85) / 0.15) * 0.45) } else { c }
                        } else if progress < 0.70 {
                            let i = eval_pulse((progress - 0.44) / 0.26, 0.35, 1.8);
                            let c = col.scale(i);
                            if i > 0.80 { c.blend(Color::WHITE, ((i - 0.80) / 0.20) * 0.55) } else { c }
                        } else {
                            let fade = (1.0 - (progress - 0.70) / 0.30).powf(2.0);
                            if fade < 0.02 { is_blackout = true; Color::BLACK } else { col.scale(fade * 0.35) }
                        }
                    }
                    "solid" => {
                        if progress < 0.15 { let u = progress / 0.15; col.scale(u * u * (3.0 - 2.0 * u)) }
                        else if progress < 0.80 { col }
                        else { let u = 1.0 - (progress - 0.80) / 0.20; col.scale(u * u * (3.0 - 2.0 * u)) }
                    }
                    "rainbow" => Color::from_hsv_unit((progress * 3.0) % 1.0, 1.0, 1.0),
                    _ => {
                        let i = (((progress * std::f64::consts::PI * 4.0).sin() + 1.0) / 2.0).powf(1.5);
                        col.scale(if i < 0.05 { 0.0 } else { i })
                    }
                };
                let fill = if is_blackout { Color::BLACK } else { active_col };
                let arrays: HashMap<usize, Vec<Color>> = zones.iter().map(|&zi| (zi, vec![fill; fleet.zones[zi].led_count])).collect();
                if instant_push { fleet.set_zone_led_arrays_instant(&arrays); } else { fleet.set_zone_led_arrays(&arrays); }
            }
        }
    }
}
