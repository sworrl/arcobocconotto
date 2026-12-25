use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        ConnectInfo, Query, State,
    },
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use chrono::Utc;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::{broadcast, mpsc};

use arco_core::{Color, PairedDevice, TrackMetadata};
use arco_effects::{parse_color_or_hex, EffectEngine};
use arco_games::GamesManager;
use arco_hid::{
    get_exhaust_status, get_keyboard_brightness, set_keyboard_brightness_full,
    update_exhaust_partial,
};
use arco_weather::{WeatherData, WeatherManager};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WSMessage {
    #[serde(rename = "type")]
    pub msg_type: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reply_to: String,
    #[serde(default)]
    pub payload: Value,
}

pub struct WsHub {
    tx: broadcast::Sender<String>,
    client_count: AtomicUsize,
}

impl WsHub {
    pub fn new(engine: Arc<EffectEngine>) -> Arc<Self> {
        let (tx, _) = broadcast::channel(256);
        let hub = Arc::new(Self {
            tx,
            client_count: AtomicUsize::new(0),
        });
        let hub_c = Arc::clone(&hub);
        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(33));
            loop {
                ticker.tick().await;
                if hub_c.client_count.load(Ordering::Relaxed) == 0 {
                    continue;
                }
                let st = engine.get_audio_state();
                let recent = st
                    .last_update
                    .map(|u| (Utc::now() - u).num_milliseconds().abs() < 500)
                    .unwrap_or(false);
                if recent || st.level > 0.05 {
                    let msg = WSMessage {
                        msg_type: "audio_spectrum".to_string(),
                        id: String::new(),
                        reply_to: String::new(),
                        payload: json!({
                            "level": st.level,
                            "beat": st.beat,
                            "bands": st.bands,
                            "bands20": st.bands20,
                        }),
                    };
                    if let Ok(raw) = serde_json::to_string(&msg) {
                        let _ = hub_c.tx.send(raw);
                    }
                }
            }
        });
        hub
    }

    pub fn broadcast_event(&self, msg_type: &str, payload: Value) {
        let msg = WSMessage {
            msg_type: msg_type.to_string(),
            id: String::new(),
            reply_to: String::new(),
            payload,
        };
        if let Ok(raw) = serde_json::to_string(&msg) {
            let _ = self.tx.send(raw);
        }
    }

    pub fn broadcast_status(&self, effect_name: &str) {
        self.broadcast_event("status_change", json!({ "current_effect": effect_name }));
    }

    pub fn broadcast_notification(&self, color: &str, style: &str, zones: &[String], duration_ms: u64) {
        self.broadcast_event(
            "notification_flash",
            json!({
                "color": color,
                "style": style,
                "zones": zones,
                "duration_ms": duration_ms,
            }),
        );
    }

    pub fn broadcast_track_changed(&self, meta: &TrackMetadata) {
        if let Ok(v) = serde_json::to_value(meta) {
            self.broadcast_event("track_changed", v);
        }
    }

    pub fn broadcast_weather_update(&self, data: &WeatherData) {
        if let Ok(v) = serde_json::to_value(data) {
            self.broadcast_event("weather_update", v);
        }
    }
}

#[derive(Deserialize)]
pub struct WsQuery {
    pub token: Option<String>,
}

pub fn restore_areas_on_wake() {
    let bcfg = get_keyboard_brightness();
    if bcfg.max_pct == 0 {
        set_keyboard_brightness_full(None, None, Some("vibrant"), None, None, None, None);
    }
    let ex = get_exhaust_status();
    if ex.config.mode == "off" {
        update_exhaust_partial(Some("temp_mean"), None, None, None, None);
    }
}

pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let trimmed = part.trim();
        if let Some((k, v)) = trimmed.split_once('=') {
            if k.trim() == name {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn extract_client_ip(headers: &HeaderMap, addr: SocketAddr) -> String {
    if let Some(fwd) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
        if let Some(first) = fwd.split(',').next() {
            let t = first.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    addr.ip().to_string()
}

pub async fn ws_handler<S>(
    ws: WebSocketUpgrade,
    Query(q): Query<WsQuery>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    State(st): State<Arc<S>>,
) -> Response
where
    S: WsAppState,
{
    let ip = extract_client_ip(&headers, addr);
    let mut token = q.token.unwrap_or_default();
    if token.is_empty() {
        if let Some(auth) = headers.get(axum::http::header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
            if let Some(b) = auth.strip_prefix("Bearer ") {
                token = b.trim().to_string();
            }
        }
    }

    let mut device = if !token.is_empty() {
        st.validate_pairing_token(&token, &ip)
    } else {
        None
    };
    if device.is_none() {
        if let Some(cookie) = extract_cookie(&headers, "rgb_session") {
            if st.verify_session(&cookie) {
                device = Some(PairedDevice {
                    id: "web_dashboard".to_string(),
                    name: "Web Dashboard".to_string(),
                    platform: "Browser".to_string(),
                    app_version: String::new(),
                    key_id: String::new(),
                    auth_token: String::new(),
                    paired_at: Utc::now(),
                    last_seen: Utc::now(),
                    last_ip: ip,
                });
            }
        }
    }
    let Some(dev) = device else {
        return (
            StatusCode::UNAUTHORIZED,
            r#"{"error":"unauthorized: invalid or missing device token"}"#,
        )
            .into_response();
    };
    ws.on_upgrade(move |socket| handle_ws_connection(socket, st, dev))
}

pub trait WsAppState: Send + Sync + 'static {
    fn verify_session(&self, token: &str) -> bool;
    fn validate_pairing_token(&self, token: &str, ip: &str) -> Option<PairedDevice>;
    fn engine(&self) -> &Arc<EffectEngine>;
    fn weather(&self) -> Option<&Arc<WeatherManager>>;
    fn games(&self) -> Option<&Arc<GamesManager>>;
    fn ws_hub(&self) -> &Arc<WsHub>;
}

async fn handle_ws_connection<S: WsAppState>(socket: WebSocket, st: Arc<S>, dev: PairedDevice) {
    let hub = Arc::clone(st.ws_hub());
    hub.client_count.fetch_add(1, Ordering::Relaxed);
    let mut rx_bcast = hub.tx.subscribe();
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (priv_tx, mut priv_rx) = mpsc::channel::<String>(64);

    let welcome = WSMessage {
        msg_type: "welcome".to_string(),
        id: String::new(),
        reply_to: String::new(),
        payload: json!({
            "server_name": "arcobocconotto",
            "server_version": "3.0.0",
            "current_effect": st.engine().status(),
            "zones": st.engine().get_dynamic_zones(),
            "device_id": dev.id,
            "device_name": dev.name,
            "timestamp": Utc::now().timestamp(),
        }),
    };
    if let Ok(raw) = serde_json::to_string(&welcome) {
        let _ = priv_tx.send(raw).await;
    }

    let send_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                Some(raw) = priv_rx.recv() => {
                    if ws_tx.send(Message::Text(raw.into())).await.is_err() {
                        break;
                    }
                }
                res = rx_bcast.recv() => {
                    match res {
                        Ok(raw) => {
                            if ws_tx.send(Message::Text(raw.into())).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    while let Some(Ok(msg)) = ws_rx.next().await {
        let text = match msg {
            Message::Text(t) => t.to_string(),
            Message::Close(_) => break,
            _ => continue,
        };
        if text.len() > 32_768 {
            continue;
        }
        let Ok(req) = serde_json::from_str::<WSMessage>(&text) else {
            let err = WSMessage {
                msg_type: "error".into(),
                id: String::new(),
                reply_to: String::new(),
                payload: json!({"error": "malformed JSON message"}),
            };
            if let Ok(s) = serde_json::to_string(&err) {
                let _ = priv_tx.try_send(s);
            }
            continue;
        };
        handle_ws_msg(&st, &priv_tx, req).await;
    }

    send_task.abort();
    hub.client_count.fetch_sub(1, Ordering::Relaxed);
}

fn reply_json(tx: &mpsc::Sender<String>, req_id: &str, msg_type: &str, payload: Value) {
    let msg = WSMessage {
        msg_type: msg_type.to_string(),
        id: String::new(),
        reply_to: req_id.to_string(),
        payload,
    };
    if let Ok(raw) = serde_json::to_string(&msg) {
        let _ = tx.try_send(raw);
    }
}

async fn handle_ws_msg<S: WsAppState>(st: &Arc<S>, tx: &mpsc::Sender<String>, req: WSMessage) {
    let eng = st.engine();
    let id = req.id.as_str();
    match req.msg_type.as_str() {
        "ping" => reply_json(tx, id, "pong", json!({ "timestamp": Utc::now().timestamp() })),
        "get_status" => reply_json(tx, id, "status", json!({ "current_effect": eng.status(), "timestamp": Utc::now().timestamp() })),
        "set_effect" => {
            let name = req.payload.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let args: Vec<String> = req.payload.get("args")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            if name.is_empty() {
                reply_json(tx, id, "error", json!({"error": "missing or invalid effect 'name'"}));
                return;
            }
            match eng.start(&name, &args) {
                Ok(_) => {
                    reply_json(tx, id, "ack", json!({"started": name}));
                    st.ws_hub().broadcast_status(&name);
                }
                Err(e) => reply_json(tx, id, "error", json!({"error": format!("start effect error: {e}")})),
            }
        }
        "set_color" => {
            let target = if let Some(s) = req.payload.get("color").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                parse_color_or_hex(s)
            } else {
                Color::new(
                    req.payload.get("r").and_then(|v| v.as_u64()).unwrap_or(255) as u8,
                    req.payload.get("g").and_then(|v| v.as_u64()).unwrap_or(255) as u8,
                    req.payload.get("b").and_then(|v| v.as_u64()).unwrap_or(255) as u8,
                )
            };
            let hex = target.to_hex();
            let _ = eng.start("solid", &[hex.clone()]);
            reply_json(tx, id, "ack", json!({"color": hex}));
            st.ws_hub().broadcast_status("solid");
        }
        "notify" => {
            let color = req.payload.get("color").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("00F0FF").to_string();
            let style = req.payload.get("style").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).unwrap_or("triple_flash").to_string();
            let zones: Vec<String> = req.payload.get("zones")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            let duration_ms = req.payload.get("duration_ms").and_then(|v| v.as_u64()).filter(|&d| d > 0).unwrap_or(1800);
            eng.trigger_notification(&color, &style, &zones, duration_ms);
            reply_json(tx, id, "ack", json!({"notified": true, "color": color, "style": style}));
            st.ws_hub().broadcast_notification(&color, &style, &zones, duration_ms);
        }
        "blackout" | "stop" => {
            let _ = eng.stop();
            reply_json(tx, id, "ack", json!({"stopped": true, "current_effect": "off", "previous_effect": eng.previous_effect()}));
            st.ws_hub().broadcast_status("off");
        }
        "resume" | "on" | "exit_blackout" => {
            restore_areas_on_wake();
            match eng.resume() {
                Ok((eff, _)) => {
                    reply_json(tx, id, "ack", json!({"resumed": true, "current_effect": eff}));
                    st.ws_hub().broadcast_status(&eff);
                }
                Err(e) => reply_json(tx, id, "error", json!({"error": format!("resume error: {e}")})),
            }
        }
        "toggle_blackout" | "toggle" => match eng.toggle_blackout() {
            Ok((is_blackout, eff)) => {
                if !is_blackout { restore_areas_on_wake(); }
                reply_json(tx, id, "ack", json!({"blackout": is_blackout, "current_effect": eff}));
                st.ws_hub().broadcast_status(&eff);
            }
            Err(e) => reply_json(tx, id, "error", json!({"error": format!("toggle error: {e}")})),
        },
        "get_track_metadata" => {
            let meta = eng.get_track_metadata();
            reply_json(tx, id, "track_metadata", serde_json::to_value(meta).unwrap_or(Value::Null));
        }
        "set_track_metadata" => match serde_json::from_value::<TrackMetadata>(req.payload) {
            Ok(meta) => {
                eng.push_track_metadata(meta);
                let stored = eng.get_track_metadata();
                reply_json(tx, id, "ack", json!({"updated": true, "title": stored.title, "artist": stored.artist, "style_hint": stored.style_hint, "palette": stored.palette}));
                st.ws_hub().broadcast_track_changed(&stored);
            }
            Err(_) => reply_json(tx, id, "error", json!({"error": "invalid track metadata JSON"})),
        },
        "set_album_palette" => {
            let palette: Vec<String> = req.payload.get("palette")
                .and_then(|v| v.as_array())
                .map(|arr| arr.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                .unwrap_or_default();
            if palette.is_empty() {
                reply_json(tx, id, "error", json!({"error": "empty palette array"}));
                return;
            }
            let apply_mode = req.payload.get("apply_mode").and_then(|v| v.as_str()).unwrap_or("");
            let mut meta = eng.get_track_metadata();
            meta.palette = palette.clone();
            eng.push_track_metadata(meta.clone());
            if apply_mode == "ambient" {
                let _ = eng.start("album_art_ambient", &[]);
            }
            reply_json(tx, id, "ack", json!({"palette": palette}));
            st.ws_hub().broadcast_track_changed(&meta);
        }
        "get_weather" => {
            if let Some(wm) = st.weather() {
                reply_json(tx, id, "weather", serde_json::to_value(wm.get_data()).unwrap_or(Value::Null));
            } else {
                reply_json(tx, id, "error", json!({"error": "weather engine disabled"}));
            }
        }
        "set_weather" => {
            if let Some(wm) = st.weather() {
                match serde_json::from_value::<WeatherData>(req.payload) {
                    Ok(data) => {
                        wm.set_data(data.clone());
                        st.ws_hub().broadcast_weather_update(&data);
                        reply_json(tx, id, "ack", json!({"updated": true}));
                    }
                    Err(_) => reply_json(tx, id, "error", json!({"error": "invalid weather JSON"})),
                }
            } else {
                reply_json(tx, id, "error", json!({"error": "weather engine disabled"}));
            }
        }
        other => reply_json(tx, id, "error", json!({"error": format!("unsupported message type {other:?}")})),
    }
}
