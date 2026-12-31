use axum::{
    body::Body,
    extract::{ConnectInfo, Path, Query, Request, State},
    http::{header, HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{delete, get, post},
    Form, Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tower_http::set_header::SetResponseHeaderLayer;

use arco_core::{
    runtime_temp_file, AudioState, AuthManager, Color, NetworkLedTarget, PairedDevice,
    PairingManager, TrackMetadata,
};
use arco_effects::{get_themes_list, list_effects, EffectEngine};
use arco_games::{GameProfile, GamesManager};
use arco_hid::{
    delete_network_target, get_bridge_health, get_controller_config, get_controller_status,
    get_exhaust_status, get_keyboard_brightness, get_platforms_status, read_copilot_ptt_state,
    read_latch_state, save_controller_config, send_copilot_service_action, set_active_game_theme,
    set_copilot_control_config, set_keyboard_brightness_full, simulate_controller_event,
    synthesize_game_theme, trigger_platforms_rescan, update_exhaust_partial,
    update_platforms_config, upsert_network_target, PlatformConfigPatch,
};
use arco_media::{
    clear_music_art_cache, enrich_track_now, get_music_art_cache_stats, get_music_full_status,
    modify_music_extra_colors, update_music_config, MusicConfigPatch,
};
use arco_weather::{compute_stormglass, get_semaphore_pose, text_to_morse, WeatherAlert, WeatherConfig, WeatherData, WeatherManager};

use crate::ws::{extract_client_ip, extract_cookie, restore_areas_on_wake, ws_handler, WsAppState, WsHub};

static INDEX_HTML: &str = include_str!("../../../../pkg/server/static/index.html");
static LOGIN_HTML: &str = include_str!("../../../../pkg/server/static/login.html");

const SETUP_HTML: &str = r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>arcobocconotto - First-Time Setup</title>
<style>body{font-family:system-ui,sans-serif;background:#0b0c10;color:#f0f2f8;display:flex;align-items:center;justify-content:center;min-height:100vh;margin:0}
form{width:360px;background:#131620;border:1px solid #222738;padding:2rem;border-radius:12px}
input,button{width:100%;padding:.68rem;margin:.4rem 0 1rem;border-radius:8px;border:1px solid #222738;background:#0b0e16;color:#f0f2f8}
button{background:#7c3aed;border:none;font-weight:600;cursor:pointer}</style></head>
<body><form method="post" action="/setup"><h2>Create Admin Account</h2><p>Set initial credentials for arcobocconotto.</p>
<label>Username <input name="username" value="admin" required></label>
<label>Password <input name="password" type="password" minlength="8" required autofocus></label>
<button type="submit">Save &amp; Sign In</button></form></body></html>"#;

pub struct AppState {
    pub auth: Arc<AuthManager>,
    pub engine: Arc<EffectEngine>,
    pub pairing: Option<Arc<PairingManager>>,
    pub weather: Option<Arc<WeatherManager>>,
    pub games: Option<Arc<GamesManager>>,
    pub ws_hub: Arc<WsHub>,
    pub rt_handle: tokio::runtime::Handle,
    pub shutdown_tx: Option<tokio::sync::watch::Sender<bool>>,
}

impl WsAppState for AppState {
    fn verify_session(&self, token: &str) -> bool {
        self.auth.verify_session_token(token)
    }
    fn validate_pairing_token(&self, token: &str, ip: &str) -> Option<PairedDevice> {
        self.pairing.as_ref()?.validate_auth_token(token, ip)
    }
    fn engine(&self) -> &Arc<EffectEngine> {
        &self.engine
    }
    fn weather(&self) -> Option<&Arc<WeatherManager>> {
        self.weather.as_ref()
    }
    fn games(&self) -> Option<&Arc<GamesManager>> {
        self.games.as_ref()
    }
    fn ws_hub(&self) -> &Arc<WsHub> {
        &self.ws_hub
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let protected_api = Router::new()
        .route("/effects", get(handle_list_effects))
        .route("/status", get(handle_status))
        .route("/effect/{name}", post(handle_start_effect))
        .route("/notify", post(handle_notify))
        .route("/stop", post(handle_stop))
        .route("/resume", post(handle_resume))
        .route("/blackout/toggle", post(handle_toggle_blackout))
        .route("/direct", post(handle_direct_push))
        .route("/audio", post(handle_audio_push))
        .route("/fleet/zones", get(handle_get_zones))
        .route("/zones", get(handle_get_zones))
        .route("/zone/{index}/color", post(handle_set_zone_color))
        .route("/music/track", get(handle_track_get).post(handle_track_push))
        .route("/music/palette", post(handle_palette_push))
        .route("/music/cache", get(handle_music_cache_get))
        .route("/music/cache/clear", post(handle_music_cache_clear))
        .route("/music/status", get(handle_music_status))
        .route("/music/config", get(handle_music_status).post(handle_music_config))
        .route("/weather", get(handle_weather_get).post(handle_weather_push))
        .route("/weather/config", post(handle_weather_config))
        .route("/weather/alert", post(handle_weather_alert_add).delete(handle_weather_alert_clear))
        .route("/games", get(handle_games_get))
        .route("/apps", get(handle_games_get))
        .route("/roms", get(handle_roms_search))
        .route("/games/profile", post(handle_games_upsert_profile))
        .route("/apps/profile", post(handle_games_upsert_profile))
        .route("/games/profile/{id}", delete(handle_games_delete_profile))
        .route("/games/settings", post(handle_games_settings))
        .route("/apps/settings", post(handle_games_settings))
        .route("/games/scan", post(handle_games_scan))
        .route("/apps/scan", post(handle_games_scan))
        .route("/games/preview", post(handle_games_preview))
        .route("/apps/preview", post(handle_games_preview))
        .route("/tray/status", get(handle_tray_status))
        .route("/tray/start", post(handle_tray_start))
        .route("/copilot", get(handle_copilot_get).post(handle_copilot_set))
        .route("/exhaust", get(handle_exhaust_get).post(handle_exhaust_set))
        .route("/brightness", get(handle_brightness_get).post(handle_brightness_set))
        .route("/controller", get(handle_controller_get).post(handle_controller_set))
        .route("/areas", get(handle_areas_get))
        .route("/platforms", get(handle_platforms_get).post(handle_platforms_set))
        .route("/platforms/network", post(handle_platforms_network_upsert))
        .route("/platforms/network/{name}", delete(handle_platforms_network_delete))
        .route("/platforms/rescan", post(handle_platforms_rescan))
        .route("/system/shutdown", post(handle_system_shutdown))
        .route("/devices", get(handle_list_devices))
        .route("/devices/{id}", delete(handle_revoke_device))
        .route("/devices/{id}/rename", post(handle_rename_device))
        .layer(middleware::from_fn_with_state(Arc::clone(&state), require_auth));

    let public_api = Router::new()
        .route("/pair/init", post(handle_pair_init))
        .route("/pair/verify", post(handle_pair_verify));

    Router::new()
        .route("/", get(handle_index))
        .route("/login", get(handle_login_page).post(handle_login_submit))
        .route("/setup", get(handle_setup_page).post(handle_setup_submit))
        .route("/logout", get(handle_logout))
        .route("/ws", get(ws_handler::<AppState>))
        .nest("/api", protected_api.merge(public_api))
        .with_state(state)
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::HeaderName::from_static("content-security-policy"),
            HeaderValue::from_static(
                "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; connect-src 'self' ws: wss:; frame-ancestors 'none'; base-uri 'self'; form-action 'self'",
            ),
        ))
}

async fn require_auth(
    State(st): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    axum::extract::OriginalUri(orig_uri): axum::extract::OriginalUri,
    req: Request,
    next: Next,
) -> Response {
    let headers = req.headers().clone();
    let method = req.method().as_str().to_string();
    let path = orig_uri.path().to_string();
    let ip = extract_client_ip(&headers, addr);

    if let Some(cookie) = extract_cookie(&headers, "rgb_session") {
        if st.auth.verify_session_token(&cookie) {
            return next.run(req).await;
        }
    }
    if let Some(auth_hdr) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(tok) = auth_hdr.strip_prefix("Bearer ") {
            if let Some(pm) = &st.pairing {
                if pm.validate_auth_token(tok.trim(), &ip).is_some() {
                    return next.run(req).await;
                }
            }
        }
    }

    let key_id = headers.get("x-api-key-id").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let ts_str = headers.get("x-timestamp").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let sig = headers.get("x-signature").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let nonce = headers.get("x-nonce").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();

    if !key_id.is_empty() && !ts_str.is_empty() && !sig.is_empty() {
        let (parts, body) = req.into_parts();
        if let Ok(bytes) = axum::body::to_bytes(body, 2 * 1024 * 1024).await {
            if st.auth.verify_hmac(&key_id, &ts_str, &sig, &nonce, &method, &path, &bytes) {
                let rebuilt = Request::from_parts(parts, Body::from(bytes));
                return next.run(rebuilt).await;
            }
        }
    }

    (
        StatusCode::UNAUTHORIZED,
        [(header::CONTENT_TYPE, "application/json")],
        r#"{"error":"unauthorized"}"#,
    )
        .into_response()
}

fn is_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("https"))
        .unwrap_or(false)
}

fn session_cookie_header(value: &str, max_age: i64, secure: bool) -> String {
    let mut s = format!("rgb_session={value}; Path=/; Max-Age={max_age}; HttpOnly; SameSite=Lax");
    if secure {
        s.push_str("; Secure");
    }
    s
}

async fn handle_login_page(State(st): State<Arc<AppState>>) -> Response {
    if !st.auth.has_web_users() {
        return Redirect::to("/setup").into_response();
    }
    Html(LOGIN_HTML).into_response()
}

async fn handle_setup_page(State(st): State<Arc<AppState>>) -> Response {
    if st.auth.has_web_users() {
        return Redirect::to("/login").into_response();
    }
    Html(SETUP_HTML).into_response()
}

#[derive(Deserialize)]
struct LoginForm {
    username: String,
    password: String,
}

async fn handle_setup_submit(
    State(st): State<Arc<AppState>>,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Response {
    if st.auth.has_web_users() {
        return (StatusCode::FORBIDDEN, "Initial setup already completed.").into_response();
    }
    if form.username.trim().is_empty() || form.password.len() < 8 {
        return (StatusCode::BAD_REQUEST, "Password must be at least 8 characters.").into_response();
    }
    if let Err(e) = st.auth.set_user_password(form.username.trim(), &form.password) {
        return (StatusCode::INTERNAL_SERVER_ERROR, format!("Setup failed: {e}")).into_response();
    }
    let tok = st.auth.create_session_token(form.username.trim());
    let mut resp = Redirect::to("/").into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&session_cookie_header(&tok, 86400 * 7, is_https(&headers))).unwrap(),
    );
    resp
}

async fn handle_login_submit(
    State(st): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Form(form): Form<LoginForm>,
) -> Response {
    let ip = extract_client_ip(&headers, addr);
    if !st.auth.check_rate_limit(&format!("login:{ip}"), 10, Duration::from_secs(300)) {
        return (
            StatusCode::TOO_MANY_REQUESTS,
            "Too many login attempts. Try again in 5 minutes.",
        )
            .into_response();
    }
    if !st.auth.verify_password(&form.username, &form.password) {
        return (
            StatusCode::UNAUTHORIZED,
            Html("Invalid credentials. <a href='/login'>Try again</a>"),
        )
            .into_response();
    }
    let tok = st.auth.create_session_token(&form.username);
    let mut resp = Redirect::to("/").into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&session_cookie_header(&tok, 86400 * 7, is_https(&headers))).unwrap(),
    );
    resp
}

async fn handle_logout(headers: HeaderMap) -> Response {
    let mut resp = Redirect::to("/login").into_response();
    resp.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&session_cookie_header("", -1, is_https(&headers))).unwrap(),
    );
    resp
}

async fn handle_index(State(st): State<Arc<AppState>>, headers: HeaderMap) -> Response {
    if !st.auth.has_web_users() {
        return Redirect::to("/setup").into_response();
    }
    let valid = extract_cookie(&headers, "rgb_session")
        .map(|tok| st.auth.verify_session_token(&tok))
        .unwrap_or(false);
    if !valid {
        return Redirect::to("/login").into_response();
    }
    Html(INDEX_HTML).into_response()
}

async fn handle_list_effects() -> Json<Value> {
    Json(json!({
        "effects": list_effects(),
        "themes": get_themes_list(),
    }))
}

async fn handle_status(State(st): State<Arc<AppState>>) -> Json<Value> {
    let active_game = st.games.as_ref().map(|g| g.get_active_status());
    let weather_data = st.weather.as_ref().map(|w| w.get_data());
    Json(json!({
        "current_effect": st.engine.status(),
        "previous_effect": st.engine.previous_effect(),
        "zones": st.engine.get_dynamic_zones(),
        "brightness": get_keyboard_brightness(),
        "exhaust": get_exhaust_status(),
        "controller": get_controller_status(),
        "copilot": read_copilot_ptt_state(),
        "weather": weather_data,
        "active_game": active_game,
        "music": get_music_full_status(),
        "tray_running": is_tray_running(),
    }))
}

async fn handle_get_zones(State(st): State<Arc<AppState>>) -> Json<Value> {
    let zones = st.engine.get_dynamic_zones();
    let n = zones.len();
    Json(json!({
        "zones": zones,
        "total_zones": n,
        "exhaust": get_exhaust_status(),
    }))
}

#[derive(Deserialize)]
struct ZoneColorReq {
    #[serde(default)]
    color: String,
    #[serde(default)]
    colors: Vec<String>,
}

async fn handle_set_zone_color(
    State(st): State<Arc<AppState>>,
    Path(idx_str): Path<String>,
    Json(req): Json<ZoneColorReq>,
) -> Response {
    let Ok(idx) = idx_str.parse::<usize>() else {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid zone index"}))).into_response();
    };
    let zones = st.engine.get_dynamic_zones();
    if idx >= zones.len() {
        return (StatusCode::NOT_FOUND, Json(json!({"error":"zone index out of range"}))).into_response();
    }
    let cnt = zones[idx].led_count;
    let buf: Vec<Color> = if !req.colors.is_empty() {
        (0..cnt)
            .map(|i| Color::from_hex(&req.colors[i % req.colors.len()], Color::WHITE))
            .collect()
    } else {
        vec![Color::from_hex(&req.color, Color::WHITE); cnt]
    };
    let _ = st.engine.set_zone_colors(idx, buf);
    Json(json!({
        "ok": true,
        "zone_index": idx,
        "zone_name": zones[idx].name,
        "led_count": cnt,
    })).into_response()
}

async fn handle_start_effect(
    State(st): State<Arc<AppState>>,
    Path(raw_name): Path<String>,
    raw_query: axum::extract::RawQuery,
) -> Response {
    let low = raw_name.to_lowercase();
    match low.as_str() {
        "off" | "blackout" | "stop" => return handle_stop(State(st)).await.into_response(),
        "on" | "resume" | "exit_blackout" => return handle_resume(State(st)).await.into_response(),
        "toggle" | "toggle_blackout" => return handle_toggle_blackout(State(st)).await.into_response(),
        _ => {}
    }
    let name = match low.as_str() {
        "39" | "san-kyuu" | "sankyuu" | "miku" => "miku_magical_mirai",
        "0831" | "831" => "miku_vocaloid_stage",
        "01" | "#01" | "cv01" => "vocaloid_crypton_six",
        "popipo" | "vegetable_juice" => "popipo",
        "electric_angel" | "angel" => "electric_angel",
        "meltdown" | "reactor" => "meltdown_reactor",
        "kokoro" | "heart" => "kokoro_energy",
        _ => raw_name.as_str(),
    };
    let args: Vec<String> = raw_query
        .0
        .as_deref()
        .unwrap_or("")
        .split('&')
        .filter_map(|kv| kv.split_once('=').filter(|(k, _)| *k == "args").map(|(_, v)| v.to_string()))
        .collect();

    match st.engine.start(name, &args) {
        Ok(_) => {
            st.ws_hub.broadcast_status(name);
            Json(json!({ "started": name, "args": args })).into_response()
        }
        Err(e) => (StatusCode::NOT_FOUND, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

async fn handle_stop(State(st): State<Arc<AppState>>) -> Json<Value> {
    let _ = st.engine.stop();
    st.ws_hub.broadcast_status("off");
    Json(json!({
        "stopped": true,
        "current_effect": "off",
        "previous_effect": st.engine.previous_effect(),
    }))
}

async fn handle_resume(State(st): State<Arc<AppState>>) -> Response {
    restore_areas_on_wake();
    match st.engine.resume() {
        Ok((eff, args)) => {
            st.ws_hub.broadcast_status(&eff);
            Json(json!({ "resumed": true, "current_effect": eff, "args": args })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

async fn handle_toggle_blackout(State(st): State<Arc<AppState>>) -> Response {
    match st.engine.toggle_blackout() {
        Ok((is_blackout, eff)) => {
            if !is_blackout {
                restore_areas_on_wake();
            }
            st.ws_hub.broadcast_status(&eff);
            Json(json!({
                "blackout": is_blackout,
                "current_effect": eff,
                "previous_effect": st.engine.previous_effect(),
            }))
            .into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

#[derive(Deserialize)]
struct DirectPushPayload {
    color: String,
}

async fn handle_direct_push(
    State(st): State<Arc<AppState>>,
    Json(p): Json<DirectPushPayload>,
) -> Response {
    let col = Color::from_hex(&p.color, Color::BLACK);
    if !st.engine.direct_push(col) {
        return (
            StatusCode::CONFLICT,
            Json(json!({"error": "audio_push effect isn't running -- POST /api/effect/audio_push first"})),
        )
            .into_response();
    }
    Json(json!({"ok": true})).into_response()
}

#[derive(Deserialize, Default)]
struct NotifyQuery {
    color: Option<String>,
    style: Option<String>,
    zones: Option<String>,
    duration_ms: Option<u64>,
}

#[derive(Deserialize, Default)]
struct NotifyBody {
    #[serde(default)]
    color: String,
    #[serde(default)]
    style: String,
    #[serde(default)]
    zones: Vec<String>,
    #[serde(default)]
    duration_ms: u64,
}

async fn handle_notify(
    State(st): State<Arc<AppState>>,
    Query(q): Query<NotifyQuery>,
    body: axum::body::Bytes,
) -> Json<Value> {
    let mut b: NotifyBody = serde_json::from_slice(&body).unwrap_or_default();
    if b.color.is_empty() { b.color = q.color.unwrap_or_default(); }
    if b.style.is_empty() { b.style = q.style.unwrap_or_default(); }
    if b.zones.is_empty() {
        if let Some(zs) = q.zones {
            b.zones = zs.split(',').map(String::from).collect();
        }
    }
    if b.duration_ms == 0 { b.duration_ms = q.duration_ms.unwrap_or(0); }
    st.engine.trigger_notification(&b.color, &b.style, &b.zones, b.duration_ms);
    st.ws_hub.broadcast_notification(&b.color, &b.style, &b.zones, b.duration_ms);
    Json(json!({
        "notified": true,
        "color": b.color,
        "style": b.style,
        "zones": b.zones,
        "duration_ms": b.duration_ms,
    }))
}

async fn handle_audio_push(State(st): State<Arc<AppState>>, Json(audio): Json<AudioState>) -> Json<Value> {
    st.engine.push_audio_state(audio);
    Json(json!({"ok": true}))
}

async fn handle_track_push(State(st): State<Arc<AppState>>, Json(meta): Json<TrackMetadata>) -> Json<Value> {
    let stored = if meta.spectrum_cols.len() == 20 || meta.title.trim().is_empty() {
        st.engine.push_track_metadata(meta);
        st.engine.get_track_metadata()
    } else {
        enrich_track_now(meta).await
    };
    st.ws_hub.broadcast_track_changed(&stored);
    Json(json!({
        "ok": true,
        "title": stored.title,
        "artist": stored.artist,
        "album": stored.album,
        "genre": stored.genre,
        "style_hint": stored.style_hint,
        "art_source": stored.art_source,
        "highlight_hex": stored.highlight_hex,
        "palette": stored.palette,
        "spectrum_cols": stored.spectrum_cols,
        "spectrum_top_cols": stored.spectrum_top_cols,
    }))
}

async fn handle_music_cache_get() -> Json<Value> {
    Json(serde_json::to_value(get_music_art_cache_stats()).unwrap_or(Value::Null))
}

async fn handle_music_cache_clear() -> Response {
    match clear_music_art_cache() {
        Ok(stats) => Json(json!({ "ok": true, "cache_stats": stats })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn handle_track_get(State(st): State<Arc<AppState>>) -> Json<TrackMetadata> {
    Json(st.engine.get_track_metadata())
}

#[derive(Deserialize)]
struct PaletteReq {
    #[serde(default)]
    palette: Vec<String>,
    #[serde(default)]
    apply_mode: String,
    #[serde(default)]
    mode: String,
}

async fn handle_palette_push(
    State(st): State<Arc<AppState>>,
    Json(req): Json<PaletteReq>,
) -> Response {
    let mode = req.mode.trim().to_ascii_lowercase();
    if matches!(mode.as_str(), "add" | "remove" | "set" | "clear") {
        return match modify_music_extra_colors(&mode, &req.palette) {
            Ok(status) => Json(serde_json::to_value(status).unwrap_or(Value::Null)).into_response(),
            Err(e) => (StatusCode::BAD_REQUEST, Json(json!({"error": e.to_string()}))).into_response(),
        };
    }
    if req.palette.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"empty palette array"}))).into_response();
    }
    let cols: Vec<Color> = req.palette.iter().filter_map(|h| Color::try_from_hex(h)).collect();
    if cols.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"no valid hex colors"}))).into_response();
    }
    let norm_pal: Vec<String> = cols.iter().map(|c| c.to_hex()).collect();
    let mut hi_src = cols[0];
    let mut hi_score = 0.0f64;
    for c in &cols {
        let (_, s, v) = c.to_hsv_unit();
        let sc = s * 0.65 + v * 0.35;
        if sc > hi_score {
            hi_score = sc;
            hi_src = *c;
        }
    }
    let (hh, hs, hv) = hi_src.to_hsv_unit();
    let highlight = Color::from_hsv_unit(hh, hs.clamp(0.45, 1.0), hv.max(0.94));
    let mut spec_cols = Vec::with_capacity(20);
    let mut spec_top_cols = Vec::with_capacity(20);
    for i in 0..20 {
        let base = if cols.len() == 1 {
            cols[0]
        } else {
            let pos = (i as f64 / 19.0) * (cols.len() - 1) as f64;
            let lo = pos.floor() as usize;
            let hi = (lo + 1).min(cols.len() - 1);
            cols[lo].blend(cols[hi], pos - lo as f64)
        };
        let top = base.blend(highlight, 0.50);
        spec_cols.push(base.to_hex());
        spec_top_cols.push(top.to_hex());
    }
    let mut meta = st.engine.get_track_metadata();
    meta.palette = norm_pal.clone();
    meta.highlight_hex = highlight.to_hex();
    meta.spectrum_cols = spec_cols;
    meta.spectrum_top_cols = spec_top_cols;
    meta.art_source = "manual".to_string();
    st.engine.push_track_metadata(meta.clone());
    if req.apply_mode == "ambient" {
        let _ = st.engine.start("album_art_ambient", &[]);
    }
    st.ws_hub.broadcast_track_changed(&meta);
    Json(json!({
        "ok": true,
        "palette": norm_pal,
        "highlight_hex": meta.highlight_hex,
        "spectrum_cols": meta.spectrum_cols,
        "spectrum_top_cols": meta.spectrum_top_cols,
    }))
    .into_response()
}

async fn handle_music_status() -> Json<Value> {
    Json(serde_json::to_value(get_music_full_status()).unwrap_or(Value::Null))
}

async fn handle_music_config(
    State(st): State<Arc<AppState>>,
    Json(patch): Json<MusicConfigPatch>,
) -> Response {
    let sel = patch.selected_theme.clone();
    match update_music_config(patch) {
        Ok(res) => {
            if let Some(theme) = sel.filter(|s| s.starts_with("music_") || s == "album_art_ambient") {
                let cur = st.engine.status();
                if cur.starts_with("music_") || cur == "album_art_ambient" {
                    let _ = st.engine.start(&theme, &[]);
                }
            }
            Json(res).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

#[derive(Deserialize, Default)]
struct PairInitReq {
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    device_name: String,
    #[serde(default)]
    platform: String,
    #[serde(default)]
    app_version: String,
}

async fn handle_pair_init(
    State(st): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let Some(pm) = &st.pairing else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"pairing disabled"}))).into_response();
    };
    let req: PairInitReq = serde_json::from_slice(&body).unwrap_or_default();
    let ip = extract_client_ip(&headers, addr);
    let s = pm.init_session(&req.client_id, &req.device_name, &req.platform, &req.app_version, &ip);
    Json(json!({
        "session_id": s.session_id,
        "code": s.code,
        "display_code": s.display_code,
        "expires_in": 120,
        "server_name": "arcobocconotto",
    }))
    .into_response()
}

#[derive(Deserialize)]
struct PairVerifyReq {
    session_id: String,
    code: String,
}

async fn handle_pair_verify(
    State(st): State<Arc<AppState>>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(req): Json<PairVerifyReq>,
) -> Response {
    let Some(pm) = &st.pairing else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"pairing disabled"}))).into_response();
    };
    if req.session_id.is_empty() || req.code.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"missing session_id or code"}))).into_response();
    }
    let ip = extract_client_ip(&headers, addr);
    match pm.verify_session(&req.session_id, &req.code, &ip) {
        Ok((dev, token)) => Json(json!({
            "status": "paired",
            "device_id": dev.id,
            "device_name": dev.name,
            "api_key_id": dev.key_id,
            "auth_token": token,
            "server_version": "3.2.0",
            "ws_endpoint": "/ws",
        }))
        .into_response(),
        Err(e) => (StatusCode::UNAUTHORIZED, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

async fn handle_list_devices(State(st): State<Arc<AppState>>) -> Response {
    let Some(pm) = &st.pairing else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"pairing disabled"}))).into_response();
    };
    Json(json!({ "devices": pm.list_devices() })).into_response()
}

async fn handle_revoke_device(State(st): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let Some(pm) = &st.pairing else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"pairing disabled"}))).into_response();
    };
    if !pm.revoke_device(&id) {
        return (StatusCode::NOT_FOUND, Json(json!({"error":"device not found"}))).into_response();
    }
    Json(json!({ "revoked": true })).into_response()
}

#[derive(Deserialize)]
struct RenameDeviceReq {
    name: String,
}

async fn handle_rename_device(
    State(st): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(req): Json<RenameDeviceReq>,
) -> Response {
    let Some(pm) = &st.pairing else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"pairing disabled"}))).into_response();
    };
    if req.name.is_empty() || !pm.rename_device(&id, &req.name) {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid name or device not found"}))).into_response();
    }
    Json(json!({ "renamed": true })).into_response()
}

async fn handle_weather_get(State(st): State<Arc<AppState>>) -> Response {
    let Some(wm) = &st.weather else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"weather engine disabled"}))).into_response();
    };
    Json(wm.get_data()).into_response()
}

async fn handle_weather_push(
    State(st): State<Arc<AppState>>,
    Json(data): Json<WeatherData>,
) -> Response {
    let Some(wm) = &st.weather else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"weather engine disabled"}))).into_response();
    };
    wm.set_data(data.clone());
    st.ws_hub.broadcast_weather_update(&data);
    Json(json!({ "ok": true })).into_response()
}

async fn handle_weather_config(
    State(st): State<Arc<AppState>>,
    Json(cfg): Json<WeatherConfig>,
) -> Response {
    let Some(wm) = &st.weather else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"weather engine disabled"}))).into_response();
    };
    let _ = wm.update_config(cfg, &st.rt_handle);
    let _ = (&compute_stormglass, &get_semaphore_pose);
    Json(json!({ "ok": true })).into_response()
}

async fn handle_weather_alert_add(
    State(st): State<Arc<AppState>>,
    Json(mut alert): Json<WeatherAlert>,
) -> Response {
    let Some(wm) = &st.weather else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"weather engine disabled"}))).into_response();
    };
    if alert.id.is_empty() {
        alert.id = format!("alert_{}", chrono::Utc::now().timestamp());
    }
    if alert.severity.is_empty() {
        alert.severity = "Severe".to_string();
    }
    let hex = if alert.severity.eq_ignore_ascii_case("severe") || alert.severity.eq_ignore_ascii_case("extreme") {
        "FF0033"
    } else {
        "FFAA00"
    };
    let _ = text_to_morse(&alert.event);
    wm.add_alert(alert.clone());
    st.ws_hub.broadcast_event("weather_alert", serde_json::to_value(&alert).unwrap_or(Value::Null));
    st.engine.trigger_notification(hex, "triple_flash", &["all".into()], 2500);
    Json(json!({ "ok": true, "alert": alert })).into_response()
}

async fn handle_weather_alert_clear(State(st): State<Arc<AppState>>) -> Response {
    let Some(wm) = &st.weather else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"weather engine disabled"}))).into_response();
    };
    wm.clear_alerts();
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize, Default)]
struct GamesQuery {
    kind: Option<String>,
    category: Option<String>,
    installed: Option<String>,
    q: Option<String>,
}

async fn handle_games_get(State(st): State<Arc<AppState>>, Query(q): Query<GamesQuery>) -> Response {
    let Some(gm) = &st.games else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"game/app profile manager disabled"}))).into_response();
    };
    let cfg = gm.get_config();
    let kind_f = q.kind.as_deref().unwrap_or("").trim().to_lowercase();
    let cat_f = q.category.as_deref().unwrap_or("").trim().to_lowercase();
    let inst_f = q.installed.as_deref().unwrap_or("").trim().to_lowercase();
    let q_f = q.q.as_deref().unwrap_or("").trim().to_lowercase();

    let filtered: Vec<GameProfile> = gm
        .get_profiles_sorted()
        .into_iter()
        .filter(|p| {
            if !kind_f.is_empty() && kind_f != "all" && !p.kind.eq_ignore_ascii_case(&kind_f) {
                return false;
            }
            if !cat_f.is_empty() && cat_f != "all" && !p.category.eq_ignore_ascii_case(&cat_f) {
                return false;
            }
            if inst_f == "true" && !p.installed {
                return false;
            } else if inst_f == "false" && p.installed {
                return false;
            }
            if !q_f.is_empty() {
                let hay = format!("{} {} {} {} {} {}", p.name, p.id, p.platform, p.category, p.source, p.generative_theme.archetype).to_lowercase();
                if !hay.contains(&q_f) {
                    return false;
                }
            }
            true
        })
        .collect();

    Json(json!({
        "auto_game_mode": cfg.auto_game_mode,
        "auto_app_mode": cfg.auto_app_mode,
        "app_switch_style": cfg.app_switch_style,
        "auto_restore": cfg.auto_restore,
        "notify_on_switch": cfg.notify_on_switch,
        "screen_color_sync": cfg.screen_color_sync,
        "screen_color_blend": cfg.screen_color_blend,
        "screen_sampler": arco_hid::get_screen_color_status(),
        "active": gm.get_active_status(),
        "stats": gm.get_stats(),
        "profiles": filtered,
    }))
    .into_response()
}

#[derive(Deserialize, Default)]
struct RomsQuery {
    system: Option<String>,
    q: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn handle_roms_search(State(st): State<Arc<AppState>>, Query(q): Query<RomsQuery>) -> Response {
    let Some(gm) = &st.games else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"game/app profile manager disabled"}))).into_response();
    };
    let limit = q.limit.filter(|&l| l > 0).unwrap_or(60);
    let offset = q.offset.unwrap_or(0);
    let (items, total) = gm.search_roms(q.system.as_deref().unwrap_or(""), q.q.as_deref().unwrap_or(""), offset, limit);
    let stats = gm.get_stats();
    Json(json!({
        "ok": true,
        "total": total,
        "offset": offset,
        "limit": limit,
        "systems": stats.rom_systems,
        "roms": items,
    }))
    .into_response()
}

#[derive(Deserialize)]
struct GamesPreviewReq {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    force_generative: bool,
}

async fn handle_games_preview(State(st): State<Arc<AppState>>, Json(req): Json<GamesPreviewReq>) -> Response {
    let Some(gm) = &st.games else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"game/app profile manager disabled"}))).into_response();
    };
    let target = if !req.id.trim().is_empty() { req.id.trim() } else { req.name.trim() };
    if target.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({"error":"id or name required"}))).into_response();
    }
    let coord: Arc<dyn arco_games::GameEffectCoordinator> = Arc::clone(&st.engine) as _;
    let (prof, theme) = gm.preview_profile(target, req.force_generative, &coord);
    Json(json!({ "ok": true, "profile": prof, "generative_theme": theme })).into_response()
}

async fn handle_games_upsert_profile(State(st): State<Arc<AppState>>, Json(prof): Json<GameProfile>) -> Response {
    let Some(gm) = &st.games else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"game profile manager disabled"}))).into_response();
    };
    let saved = gm.upsert_profile(prof);
    Json(json!({ "ok": true, "profile": saved })).into_response()
}

async fn handle_games_delete_profile(State(st): State<Arc<AppState>>, Path(id): Path<String>) -> Response {
    let Some(gm) = &st.games else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"game profile manager disabled"}))).into_response();
    };
    if !gm.delete_profile(&id) {
        return (StatusCode::NOT_FOUND, Json(json!({"error":"profile not found"}))).into_response();
    }
    Json(json!({ "deleted": true })).into_response()
}

#[derive(Deserialize)]
struct GamesSettingsReq {
    auto_game_mode: Option<bool>,
    auto_app_mode: Option<bool>,
    app_switch_style: Option<String>,
    auto_restore: Option<bool>,
    notify_on_switch: Option<bool>,
    screen_color_sync: Option<bool>,
    screen_color_blend: Option<f64>,
}

async fn handle_games_settings(State(st): State<Arc<AppState>>, Json(req): Json<GamesSettingsReq>) -> Response {
    let Some(gm) = &st.games else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"game profile manager disabled"}))).into_response();
    };
    gm.update_settings(
        req.auto_game_mode,
        req.auto_app_mode,
        req.app_switch_style.as_deref(),
        req.auto_restore,
        req.notify_on_switch,
        req.screen_color_sync,
        req.screen_color_blend,
    );
    let cfg = gm.get_config();
    Json(json!({
        "ok": true,
        "auto_game_mode": cfg.auto_game_mode,
        "auto_app_mode": cfg.auto_app_mode,
        "app_switch_style": cfg.app_switch_style,
        "auto_restore": cfg.auto_restore,
        "notify_on_switch": cfg.notify_on_switch,
        "screen_color_sync": cfg.screen_color_sync,
        "screen_color_blend": cfg.screen_color_blend,
        "screen_sampler": arco_hid::get_screen_color_status(),
    }))
    .into_response()
}

async fn handle_games_scan(State(st): State<Arc<AppState>>) -> Response {
    let Some(gm) = &st.games else {
        return (StatusCode::SERVICE_UNAVAILABLE, Json(json!({"error":"game profile manager disabled"}))).into_response();
    };
    let gm_scan = Arc::clone(gm);
    let added = tokio::task::spawn_blocking(move || gm_scan.scan_installed_games())
        .await
        .unwrap_or(0);
    Json(json!({
        "ok": true,
        "newly_added": added,
        "stats": gm.get_stats(),
        "profiles": gm.get_profiles_sorted(),
    }))
    .into_response()
}

pub fn is_tray_running() -> bool {
    if cfg!(windows) {
        if let Ok(addr) = "127.0.0.1:7744".parse::<SocketAddr>() {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(150)).is_ok() {
                return true;
            }
        }
    }
    let lock = runtime_temp_file("arcobocconotto-tray.lock");
    if let Ok(raw) = std::fs::read_to_string(&lock) {
        if let Ok(pid) = raw.trim().parse::<u32>() {
            if pid > 0 {
                #[cfg(unix)]
                {
                    if std::path::Path::new(&format!("/proc/{pid}")).exists() {
                        return true;
                    }
                }
                let _ = pid;
            }
        }
    }
    false
}

async fn handle_tray_status() -> Json<Value> {
    Json(json!({ "running": is_tray_running() }))
}

async fn handle_tray_start() -> Response {
    if is_tray_running() {
        return Json(json!({ "ok": true, "running": true, "message": "rgb-tray is already running" })).into_response();
    }
    let self_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("arcobocconotto"));
    let self_dir = self_exe.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();
    let local_bin = dirs_local_bin();
    let cands = [
        self_dir.join("rgb-tray.exe"),
        self_dir.join("rgb-tray"),
        local_bin.join("rgb-tray.exe"),
        local_bin.join("rgb-tray"),
    ];
    let Some(bin) = cands.into_iter().find(|p| p.is_file()) else {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({ "error": "rgb-tray binary not found" })),
        )
            .into_response();
    };
    let mut cmd = Command::new(&bin);
    cmd.args(["tray", "--foreground"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = bin.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000 | 0x0000_0008); // CREATE_NO_WINDOW | DETACHED_PROCESS
    }
    match cmd.spawn() {
        Ok(_) => Json(json!({ "ok": true, "running": true, "method": "spawn" })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e.to_string()}))).into_response(),
    }
}

fn dirs_local_bin() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("Arcobocconotto"))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/bin")))
        .unwrap_or_else(|| PathBuf::from("."));
    base
}

async fn handle_copilot_get() -> Json<Value> {
    let st = read_copilot_ptt_state();
    Json(json!({
        "controller": st.controller,
        "controller_mode": st.controller_mode,
        "color_scheme_mode": st.color_scheme_mode,
        "copilot_service_live": st.copilot_service_live,
        "stalwart_live": st.stalwart_live,
        "chat_enabled": st.chat_enabled,
        "nebula_enabled": st.nebula_enabled,
        "state_mode": st.state_mode,
        "held": st.held,
        "hold_progress": st.hold_progress,
        "wheel_open": st.wheel_open,
        "wheel_index": st.wheel_index,
        "wheel_target": st.wheel_target,
        "short_press_active": st.short_press_active,
        "launch_active": st.launch_active,
        "launched_index": st.launched_index,
        "tap_latched": st.tap_latched,
        "halo_enabled": st.halo_enabled,
        "button_color": st.button_color.to_hash_hex(),
        "secondary_color": st.secondary_color.to_hash_hex(),
    }))
}

#[derive(Deserialize)]
struct CopilotSetReq {
    #[serde(default)]
    controller_mode: String,
    #[serde(default)]
    color_scheme_mode: String,
    #[serde(default)]
    service_action: String,
    #[serde(default)]
    color: String,
    chat_enabled: Option<bool>,
    halo_enabled: Option<bool>,
    wheel_index: Option<i32>,
}

async fn handle_copilot_set(Json(req): Json<CopilotSetReq>) -> Json<Value> {
    if !req.service_action.trim().is_empty() {
        send_copilot_service_action(&req.service_action);
    }
    set_copilot_control_config(
        (!req.controller_mode.is_empty()).then_some(req.controller_mode.as_str()),
        (!req.color_scheme_mode.is_empty()).then_some(req.color_scheme_mode.as_str()),
        (!req.color.is_empty()).then_some(req.color.as_str()),
        req.chat_enabled,
        req.halo_enabled,
        req.wheel_index,
    );
    handle_copilot_get().await
}

async fn handle_exhaust_get() -> Json<Value> {
    Json(serde_json::to_value(get_exhaust_status()).unwrap_or(Value::Null))
}

#[derive(Deserialize)]
struct ExhaustSetReq {
    mode: Option<String>,
    color_name: Option<String>,
    color: Option<String>,
    brightness: Option<i32>,
    speed: Option<i32>,
    respect_blackout: Option<bool>,
}

async fn handle_exhaust_set(Json(req): Json<ExhaustSetReq>) -> Json<Value> {
    let col = req.color_name.or(req.color);
    let st = update_exhaust_partial(
        req.mode.as_deref(),
        col.as_deref(),
        req.brightness,
        req.speed,
        req.respect_blackout,
    );
    Json(serde_json::to_value(st).unwrap_or(Value::Null))
}

async fn handle_brightness_get() -> Json<Value> {
    Json(serde_json::to_value(get_keyboard_brightness()).unwrap_or(Value::Null))
}

#[derive(Deserialize)]
struct BrightnessSetReq {
    min_pct: Option<i32>,
    max_pct: Option<i32>,
    min: Option<i32>,
    max: Option<i32>,
    preset: Option<String>,
    sleep_enabled: Option<bool>,
    sleep_timeout_sec: Option<i32>,
    sleep_dim_pct: Option<i32>,
    sleep_fade_ms: Option<i32>,
}

async fn handle_brightness_set(Json(req): Json<BrightnessSetReq>) -> Json<Value> {
    let cfg = set_keyboard_brightness_full(
        req.min_pct.or(req.min),
        req.max_pct.or(req.max),
        req.preset.as_deref(),
        req.sleep_enabled,
        req.sleep_timeout_sec,
        req.sleep_dim_pct,
        req.sleep_fade_ms,
    );
    Json(serde_json::to_value(cfg).unwrap_or(Value::Null))
}

async fn handle_controller_get() -> Json<Value> {
    Json(serde_json::to_value(get_controller_status()).unwrap_or(Value::Null))
}

#[derive(Deserialize)]
struct ControllerSetReq {
    influence_mode: Option<String>,
    influence_pct: Option<i32>,
    wake_on_input: Option<bool>,
    exhaust_boost: Option<bool>,
    led_mode: Option<String>,
    led_color_name: Option<String>,
    color: Option<String>,
    led_speed: Option<i32>,
    profile_slot: Option<i32>,
    game_id: Option<String>,
    game_name: Option<String>,
    fire_event: Option<String>,
}

async fn handle_controller_set(
    State(st): State<Arc<AppState>>,
    Json(req): Json<ControllerSetReq>,
) -> Json<Value> {
    let mut cfg = get_controller_config();
    let mut changed = false;
    if let Some(v) = req.influence_mode { cfg.influence_mode = v; changed = true; }
    if let Some(v) = req.influence_pct { cfg.influence_pct = v; changed = true; }
    if let Some(v) = req.wake_on_input { cfg.wake_on_input = v; changed = true; }
    if let Some(v) = req.exhaust_boost { cfg.exhaust_boost = v; changed = true; }
    if let Some(v) = req.led_mode { cfg.led_mode = v; changed = true; }
    if let Some(v) = req.led_color_name.or(req.color) { cfg.led_color_name = v; changed = true; }
    if let Some(v) = req.led_speed { cfg.led_speed = v; changed = true; }
    if let Some(v) = req.profile_slot { cfg.profile_slot = v; changed = true; }
    if changed {
        let mode = cfg.influence_mode.clone();
        let _ = save_controller_config(cfg);
        if mode == "dedicated" {
            let _ = st.engine.start("controller_hud", &[]);
        }
    }
    if req.game_id.is_some() || req.game_name.is_some() {
        let gid = req.game_id.as_deref().unwrap_or("").trim();
        let gname = req.game_name.as_deref().unwrap_or("").trim();
        let key = if gid.is_empty() { gname } else { gid };
        if matches!(key.to_lowercase().as_str(), "clear" | "none" | "default" | "off" | "") {
            set_active_game_theme(synthesize_game_theme("default", "System Idle", "desktop"));
        } else {
            let mut matched = false;
            if let Some(gm) = &st.games {
                for p in gm.get_profiles_sorted() {
                    if p.id.eq_ignore_ascii_case(key)
                        || (!gname.is_empty() && p.name.eq_ignore_ascii_case(gname))
                        || p.name.to_lowercase().contains(&key.to_lowercase())
                    {
                        set_active_game_theme(synthesize_game_theme(&p.id, &p.name, &p.platform));
                        matched = true;
                        break;
                    }
                }
            }
            if !matched {
                let nm = if gname.is_empty() { key } else { gname };
                set_active_game_theme(synthesize_game_theme(key, nm, "custom"));
            }
        }
    }
    if let Some(fe) = req.fire_event {
        for ev in fe.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let _ = simulate_controller_event(ev);
        }
    }
    Json(serde_json::to_value(get_controller_status()).unwrap_or(Value::Null))
}

async fn handle_areas_get(State(st): State<Arc<AppState>>) -> Json<Value> {
    let latch = read_latch_state();
    Json(json!({
        "keyboard": {
            "device": "Clevo X580WNT-G Per-Key RGB Keyboard (048d:8910)",
            "matrix": "20x6 Addressable Per-Key Matrix",
            "current_effect": st.engine.status(),
            "brightness": get_keyboard_brightness(),
            "caps_lock_on": latch.caps_lock,
            "num_lock_on": latch.num_lock,
            "copilot_ptt": read_copilot_ptt_state(),
        },
        "rear_exhaust": get_exhaust_status(),
        "controller": get_controller_status(),
        "bridge_health": get_bridge_health(),
    }))
}

async fn handle_platforms_get() -> Json<Value> {
    Json(serde_json::to_value(get_platforms_status()).unwrap_or(Value::Null))
}

async fn handle_platforms_set(Json(patch): Json<PlatformConfigPatch>) -> Response {
    match update_platforms_config(patch) {
        Ok(st) => Json(serde_json::to_value(st).unwrap_or(Value::Null)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn handle_platforms_network_upsert(Json(target): Json<NetworkLedTarget>) -> Response {
    match upsert_network_target(target) {
        Ok(st) => Json(serde_json::to_value(st).unwrap_or(Value::Null)).into_response(),
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn handle_platforms_network_delete(Path(name): Path<String>) -> Response {
    match delete_network_target(&name) {
        Ok(st) => Json(serde_json::to_value(st).unwrap_or(Value::Null)).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

async fn handle_platforms_rescan() -> Json<Value> {
    Json(serde_json::to_value(trigger_platforms_rescan()).unwrap_or(Value::Null))
}

async fn handle_system_shutdown(State(st): State<Arc<AppState>>) -> Json<Value> {
    if let Some(tx) = &st.shutdown_tx {
        let _ = tx.send(true);
    }
    Json(json!({ "ok": true, "stopping": true }))
}

#[allow(dead_code)]
fn _method_ref() -> Method {
    Method::GET
}
