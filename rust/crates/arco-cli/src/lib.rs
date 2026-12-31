use anyhow::{anyhow, Result};
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha512};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use arco_core::{config_dir, unseal_secret, AuthManager};

#[derive(Debug, Clone)]
pub struct CliConfig {
    pub base_url: String,
    pub key_id: String,
    pub secret: String,
}

#[derive(Deserialize)]
struct CliJson {
    #[serde(default)]
    base_url: String,
    #[serde(default)]
    key_id: String,
    #[serde(default)]
    secret: String,
}

#[derive(Deserialize)]
struct SecretsInspect {
    #[serde(default)]
    api_keys: HashMap<String, ApiKeyInspect>,
    #[serde(default)]
    api_secrets: HashMap<String, String>,
}

#[derive(Deserialize)]
struct ApiKeyInspect {
    #[serde(default)]
    secret: String,
}

pub fn load_cli_config() -> Result<CliConfig> {
    let mut base_url = std::env::var("ARCOBOCCONOTTO_URL").unwrap_or_default();
    if base_url.is_empty() {
        base_url = "http://127.0.0.1:8000".to_string();
    }
    let mut key_id = std::env::var("ARCOBOCCONOTTO_KEY_ID").unwrap_or_default();
    if key_id.is_empty() {
        key_id = "local-cli".to_string();
    }
    let mut secret = std::env::var("ARCOBOCCONOTTO_API_SECRET").unwrap_or_default();

    let cfg_dir = config_dir();
    let cfg_path = cfg_dir.join("config.json");
    if let Ok(raw) = fs::read_to_string(&cfg_path) {
        if let Ok(parsed) = serde_json::from_str::<CliJson>(&raw) {
            if !parsed.base_url.is_empty() && std::env::var("ARCOBOCCONOTTO_URL").is_err() {
                base_url = parsed.base_url;
            }
            if !parsed.key_id.is_empty() && std::env::var("ARCOBOCCONOTTO_KEY_ID").is_err() {
                key_id = parsed.key_id;
            }
            if !parsed.secret.is_empty() && secret.is_empty() {
                secret = unseal_secret(&parsed.secret).unwrap_or(parsed.secret);
            }
        }
    }

    if secret.is_empty() {
        for candidate in [cfg_dir.join("secrets.json"), PathBuf::from("/etc/rgb-api/secrets.json")] {
            if let Ok(raw) = fs::read_to_string(&candidate) {
                if let Ok(sf) = serde_json::from_str::<SecretsInspect>(&raw) {
                    if let Some(entry) = sf.api_keys.get(&key_id) {
                        if !entry.secret.is_empty() {
                            secret = unseal_secret(&entry.secret).unwrap_or_else(|_| entry.secret.clone());
                            break;
                        }
                    }
                    if key_id == "local-cli" {
                        if let Some((k, entry)) = sf.api_keys.iter().next() {
                            if !entry.secret.is_empty() {
                                key_id = k.clone();
                                secret = unseal_secret(&entry.secret).unwrap_or_else(|_| entry.secret.clone());
                                break;
                            }
                        }
                    }
                    if let Some(s) = sf.api_secrets.get(&key_id) {
                        if !s.is_empty() {
                            secret = unseal_secret(s).unwrap_or_else(|_| s.clone());
                            break;
                        }
                    }
                }
            }
        }
    }

    if secret.is_empty() {
        return Err(anyhow!(
            "no API secret found (set ARCOBOCCONOTTO_API_SECRET or run daemon once to initialize ~/.config/arcobocconotto/secrets.json)"
        ));
    }

    Ok(CliConfig {
        base_url: base_url.trim_end_matches('/').to_string(),
        key_id,
        secret,
    })
}

pub async fn call_api(cfg: &CliConfig, method: &str, path: &str, body: Option<Vec<u8>>) -> Result<(u16, String)> {
    let body_bytes = body.unwrap_or_default();
    let ts_str = Utc::now().timestamp().to_string();
    let mut nonce_bytes = [0u8; 8];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let nonce = hex::encode(nonce_bytes);
    let body_hex = hex::encode(Sha512::digest(&body_bytes));

    let full_url = format!("{}{}", cfg.base_url, path);
    let parsed = url::Url::parse(&full_url)?;
    let sign_path = parsed.path();

    let to_sign = format!("{ts_str}\n{nonce}\n{method}\n{sign_path}\n{body_hex}");
    let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(cfg.secret.as_bytes()).expect("hmac key");
    mac.update(to_sign.as_bytes());
    let sig = hex::encode(mac.finalize().into_bytes());

    let client = reqwest::Client::builder().timeout(Duration::from_secs(10)).build()?;
    let m = reqwest::Method::from_bytes(method.as_bytes())?;
    let mut req = client
        .request(m, parsed)
        .header("X-Api-Key-Id", &cfg.key_id)
        .header("X-Timestamp", &ts_str)
        .header("X-Nonce", &nonce)
        .header("X-Signature", &sig);
    if !body_bytes.is_empty() {
        req = req.header("Content-Type", "application/json").body(body_bytes);
    }
    let resp = req.send().await?;
    let code = resp.status().as_u16();
    let text = resp.text().await?;
    Ok((code, text))
}

pub fn print_pretty_json(text: &str) {
    if let Ok(val) = serde_json::from_str::<Value>(text) {
        if let Ok(pretty) = serde_json::to_string_pretty(&val) {
            println!("{pretty}");
            return;
        }
    }
    println!("{text}");
}

pub fn print_usage() {
    println!(
        r#"arcobocconotto (rgbctl) - RGB Fleet Controller CLI

Usage:
  rgbctl start <effect> [args...]        Start any theme, game, music, reactive, or weather effect
  rgbctl stop | off                      Turn off all lighting (Blackout mode)
  rgbctl resume | on | exit-blackout     Resume last effect before Blackout
  rgbctl blackout | toggle               Toggle Blackout mode
  rgbctl list                            List all registered effects and themes
  rgbctl status                          Show full rig status (hardware, weather, game, music)
  rgbctl notify [color] [--style S] [--zones Z] [--duration MS]
  rgbctl music [status|source|device|sensitivity|beat|gate|auto|auto_gain|deadband|trigger|theme|cache]
  rgbctl weather [status|alert|clear]
  rgbctl games [list|scan|preview|roms|screen]
  rgbctl areas                           Show keyboard, exhaust, and 8BitDo controller status
  rgbctl brightness [preset|min-max]     Configure keyboard brightness and sleep dimming
  rgbctl exhaust [mode|brightness|speed] Configure rear exhaust strips (048d:8911)
  rgbctl controller [mode|led_mode]      Configure 8BitDo Ultimate 2 wireless controller
  rgbctl copilot [auto|service|stalwart|prism|wheel|cycle|color]
  rgbctl devices [list|revoke <id>]
  rgbctl pair [init <name>|verify <id> <code>]
  rgbctl user set <username> <password>  Create or update a WebUI account (Argon2id)"#
    );
}

pub fn run_cli_sync(args: &[String]) -> Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(run_cli_async(args))
}

pub async fn run_cli_async(args: &[String]) -> Result<()> {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_usage();
        return Ok(());
    }
    let cmd = args[0].to_lowercase();
    if cmd == "tray" {
        let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("rgbctl"));
        let tray_name = if cfg!(windows) { "rgb-tray.exe" } else { "rgb-tray" };
        let candidate = exe.parent().map(|d| d.join(tray_name)).filter(|p| p.is_file()).unwrap_or_else(|| PathBuf::from(tray_name));
        let mut c = Command::new(candidate);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(0x0800_0000);
        }
        c.spawn()?;
        return Ok(());
    }
    if cmd == "user" && args.get(1).map(|s| s.as_str()) == Some("set") {
        if args.len() < 4 {
            return Err(anyhow!("usage: rgbctl user set <username> <password>"));
        }
        let sp = config_dir().join("secrets.json");
        let auth = AuthManager::load_or_create(&sp)?;
        auth.set_user_password(&args[2], &args[3])?;
        println!("Updated Argon2id password for user '{}' in {:?}", args[2], sp);
        return Ok(());
    }

    let cfg = load_cli_config()?;
    match cmd.as_str() {
        "list" => {
            let (code, body) = call_api(&cfg, "GET", "/api/effects", None).await?;
            if code != 200 {
                print_pretty_json(&body);
                return Ok(());
            }
            if let Ok(v) = serde_json::from_str::<Value>(&body) {
                if let Some(themes) = v.get("themes").and_then(|t| t.as_array()) {
                    println!("=== arcobocconotto Themes & Effects ({} themes) ===\n", themes.len());
                    let mut by_cat: HashMap<String, Vec<&Value>> = HashMap::new();
                    let mut order = Vec::new();
                    for th in themes {
                        let cat = th["category"].as_str().unwrap_or("Other").to_string();
                        if !by_cat.contains_key(&cat) { order.push(cat.clone()); }
                        by_cat.entry(cat).or_default().push(th);
                    }
                    for cat in order {
                        println!("[{cat}]");
                        for th in &by_cat[&cat] {
                            let id = th["id"].as_str().unwrap_or("");
                            let name = th["name"].as_str().unwrap_or("");
                            println!("  - {id:<28} {name}");
                        }
                        println!();
                    }
                    return Ok(());
                }
            }
            print_pretty_json(&body);
        }
        "status" => {
            let (_, body) = call_api(&cfg, "GET", "/api/status", None).await?;
            print_pretty_json(&body);
        }
        "stop" | "off" => {
            let (_, body) = call_api(&cfg, "POST", "/api/stop", None).await?;
            print_pretty_json(&body);
        }
        "resume" | "on" | "exit-blackout" => {
            let (_, body) = call_api(&cfg, "POST", "/api/resume", None).await?;
            print_pretty_json(&body);
        }
        "blackout" | "toggle" => {
            let path = match args.get(1).map(|s| s.to_lowercase()).as_deref() {
                Some("on" | "enter" | "stop") => "/api/stop",
                Some("off" | "exit" | "resume") => "/api/resume",
                _ => "/api/blackout/toggle",
            };
            let (_, body) = call_api(&cfg, "POST", path, None).await?;
            print_pretty_json(&body);
        }
        "start" => {
            let eff = args.get(1).ok_or_else(|| anyhow!("usage: rgbctl start <effect> [args...]"))?;
            let q: Vec<String> = args[2..]
                .iter()
                .map(|a| format!("args={}", url::form_urlencoded::byte_serialize(a.as_bytes()).collect::<String>()))
                .collect();
            let path = if q.is_empty() {
                format!("/api/effect/{eff}")
            } else {
                format!("/api/effect/{eff}?{}", q.join("&"))
            };
            let (_, body) = call_api(&cfg, "POST", &path, None).await?;
            print_pretty_json(&body);
        }
        "notify" => {
            let (mut color, mut style, mut zones, mut dur) = ("00F0FF".to_string(), "pulse".to_string(), "all".to_string(), "1800".to_string());
            let mut i = 1usize;
            while i < args.len() {
                match args[i].to_lowercase().as_str() {
                    "--color" | "-c" if i + 1 < args.len() => { color = args[i + 1].clone(); i += 1; }
                    "--style" | "-s" if i + 1 < args.len() => { style = args[i + 1].clone(); i += 1; }
                    "--zones" | "-z" if i + 1 < args.len() => { zones = args[i + 1].clone(); i += 1; }
                    "--duration" | "-d" if i + 1 < args.len() => { dur = args[i + 1].clone(); i += 1; }
                    other if !other.starts_with('-') => { color = args[i].clone(); }
                    _ => {}
                }
                i += 1;
            }
            let payload = serde_json::to_vec(&json!({
                "color": color,
                "style": style,
                "zones": zones.split(',').map(str::trim).collect::<Vec<_>>(),
                "duration_ms": dur.parse::<u64>().unwrap_or(1800),
            }))?;
            let (_, body) = call_api(&cfg, "POST", "/api/notify", Some(payload)).await?;
            print_pretty_json(&body);
        }
        "devices" => {
            if args.get(1).map(|s| s.as_str()) == Some("revoke") {
                let id = args.get(2).ok_or_else(|| anyhow!("usage: rgbctl devices revoke <device_id>"))?;
                let (_, body) = call_api(&cfg, "DELETE", &format!("/api/devices/{id}"), None).await?;
                print_pretty_json(&body);
            } else {
                let (_, body) = call_api(&cfg, "GET", "/api/devices", None).await?;
                print_pretty_json(&body);
            }
        }
        "pair" => {
            if args.get(1).map(|s| s.as_str()) == Some("verify") {
                if args.len() < 4 { return Err(anyhow!("usage: rgbctl pair verify <session_id> <code>")); }
                let p = serde_json::to_vec(&json!({"session_id": args[2], "code": args[3]}))?;
                let (_, body) = call_api(&cfg, "POST", "/api/pair/verify", Some(p)).await?;
                print_pretty_json(&body);
            } else {
                let name = args.get(2).cloned().unwrap_or_else(|| "Mobile Client".to_string());
                let p = serde_json::to_vec(&json!({"device_name": name, "platform": "Android", "app_version": "3.0.0"}))?;
                let (_, body) = call_api(&cfg, "POST", "/api/pair/init", Some(p)).await?;
                print_pretty_json(&body);
            }
        }
        "weather" => {
            match args.get(1).map(|s| s.to_lowercase()).as_deref() {
                Some("alert") => {
                    let ev = args.get(2).ok_or_else(|| anyhow!("usage: rgbctl weather alert <event> [severity]"))?;
                    let sev = args.get(3).cloned().unwrap_or_else(|| "Severe".to_string());
                    let p = serde_json::to_vec(&json!({"event": ev, "severity": sev}))?;
                    let (_, body) = call_api(&cfg, "POST", "/api/weather/alert", Some(p)).await?;
                    print_pretty_json(&body);
                }
                Some("clear") => {
                    let (_, body) = call_api(&cfg, "DELETE", "/api/weather/alert", None).await?;
                    print_pretty_json(&body);
                }
                _ => {
                    let (_, body) = call_api(&cfg, "GET", "/api/weather", None).await?;
                    print_pretty_json(&body);
                }
            }
        }
        "games" | "game" | "apps" | "app" | "roms" => {
            let sub = if cmd == "roms" { "roms".to_string() } else { args.get(1).map(|s| s.to_lowercase()).unwrap_or_else(|| "list".to_string()) };
            match sub.as_str() {
                "scan" | "rescan" => {
                    let (_, body) = call_api(&cfg, "POST", "/api/games/scan", None).await?;
                    print_pretty_json(&body);
                }
                "preview" | "test" | "activate" => {
                    let target = args.get(2).ok_or_else(|| anyhow!("usage: rgbctl games preview <id_or_title> [--gen]"))?;
                    let force_gen = args.get(3).map(|s| s == "--gen").unwrap_or(false);
                    let p = serde_json::to_vec(&json!({"id": target, "name": target, "force_generative": force_gen}))?;
                    let (_, body) = call_api(&cfg, "POST", "/api/games/preview", Some(p)).await?;
                    print_pretty_json(&body);
                }
                "roms" => {
                    let q = args.get(2).cloned().unwrap_or_default();
                    let enc: String = url::form_urlencoded::byte_serialize(q.as_bytes()).collect();
                    let (_, body) = call_api(&cfg, "GET", &format!("/api/roms?limit=80&q={enc}"), None).await?;
                    print_pretty_json(&body);
                }
                "screen" | "screen_color" => {
                    let mode = args.get(2).map(|s| s.to_lowercase()).unwrap_or_default();
                    let mut m = serde_json::Map::new();
                    match mode.as_str() {
                        "on" | "true" | "1" | "enable" => { m.insert("screen_color_sync".into(), json!(true)); }
                        "off" | "false" | "0" | "disable" => { m.insert("screen_color_sync".into(), json!(false)); }
                        "blend" => {
                            let val = args.get(3).ok_or_else(|| anyhow!("usage: rgbctl games screen blend <0..100>"))?;
                            let n = val.trim_end_matches('%').parse::<f64>()?;
                            let b = if n > 1.0 { n / 100.0 } else { n };
                            m.insert("screen_color_blend".into(), json!(b.clamp(0.0, 1.0)));
                        }
                        _ => {
                            let (_, body) = call_api(&cfg, "GET", "/api/games", None).await?;
                            print_pretty_json(&body);
                            return Ok(());
                        }
                    }
                    let (_, body) = call_api(&cfg, "POST", "/api/games/settings", Some(serde_json::to_vec(&Value::Object(m))?)).await?;
                    print_pretty_json(&body);
                }
                _ => {
                    let (_, body) = call_api(&cfg, "GET", "/api/games", None).await?;
                    print_pretty_json(&body);
                }
            }
        }
        "areas" => {
            let (_, body) = call_api(&cfg, "GET", "/api/areas", None).await?;
            print_pretty_json(&body);
        }
        "brightness" | "bright" => {
            if args.len() == 1 || args[1] == "status" {
                let (_, body) = call_api(&cfg, "GET", "/api/brightness", None).await?;
                print_pretty_json(&body);
                return Ok(());
            }
            let mut m = serde_json::Map::new();
            let mut pos = Vec::new();
            let mut i = 1usize;
            while i < args.len() {
                let a = args[i].trim_end_matches('%').to_lowercase();
                match a.as_str() {
                    "--min" | "-min" | "min" if i + 1 < args.len() => {
                        if let Ok(v) = args[i + 1].trim_end_matches('%').parse::<i32>() { m.insert("min_pct".into(), json!(v)); }
                        i += 1;
                    }
                    "--max" | "-max" | "max_pct" if i + 1 < args.len() => {
                        if let Ok(v) = args[i + 1].trim_end_matches('%').parse::<i32>() { m.insert("max_pct".into(), json!(v)); }
                        i += 1;
                    }
                    "max" | "full" | "lock_100" | "high" | "vibrant" | "default" | "dynamic" | "full_range" | "reactive_dark" | "dark_base" | "balanced" | "medium" | "dim" | "night" | "low" => {
                        m.insert("preset".into(), json!(a));
                    }
                    _ => {
                        if let Ok(v) = a.parse::<i32>() { pos.push(v); }
                    }
                }
                i += 1;
            }
            if pos.len() == 1 && !m.contains_key("max_pct") { m.insert("max_pct".into(), json!(pos[0])); }
            else if pos.len() >= 2 { m.insert("min_pct".into(), json!(pos[0])); m.insert("max_pct".into(), json!(pos[1])); }
            let (_, body) = call_api(&cfg, "POST", "/api/brightness", Some(serde_json::to_vec(&Value::Object(m))?)).await?;
            print_pretty_json(&body);
        }
        "exhaust" => {
            if args.len() == 1 || args[1] == "status" {
                let (_, body) = call_api(&cfg, "GET", "/api/exhaust", None).await?;
                print_pretty_json(&body);
                return Ok(());
            }
            let sub = args[1].to_lowercase();
            let mut m = serde_json::Map::new();
            match sub.as_str() {
                "brightness" | "bright" if args.len() > 2 => { if let Ok(v) = args[2].parse::<i32>() { m.insert("brightness".into(), json!(v)); } }
                "speed" if args.len() > 2 => { if let Ok(v) = args[2].parse::<i32>() { m.insert("speed".into(), json!(v)); } }
                "static" | "color" => { m.insert("mode".into(), json!("static")); if let Some(c) = args.get(2) { m.insert("color_name".into(), json!(c)); } }
                other => {
                    let mapped = match other {
                        "mean" => "temp_mean", "cpu" => "temp_cpu", "gpu" => "temp_gpu", "max" => "temp_max",
                        "afterburner" => "exhaust_afterburner", "scanner" => "exhaust_scanner", "wave" => "exhaust_wave",
                        "breathe" => "exhaust_breathe", "cycle" => "exhaust_cycle", "sync" => "sync_keyboard",
                        o => o,
                    };
                    m.insert("mode".into(), json!(mapped));
                    if let Some(c) = args.get(2) { m.insert("color_name".into(), json!(c)); }
                }
            }
            let (_, body) = call_api(&cfg, "POST", "/api/exhaust", Some(serde_json::to_vec(&Value::Object(m))?)).await?;
            print_pretty_json(&body);
        }
        "controller" | "8bitdo" | "gamepad" => {
            if args.len() == 1 || args[1] == "status" {
                let (_, body) = call_api(&cfg, "GET", "/api/controller", None).await?;
                print_pretty_json(&body);
                return Ok(());
            }
            let mut m = serde_json::Map::new();
            let mut i = 1usize;
            while i < args.len() {
                let a = args[i].to_lowercase();
                match a.as_str() {
                    "overlay" | "dedicated" | "wake_only" | "off" => { m.insert("influence_mode".into(), json!(a)); }
                    "hud" => { m.insert("influence_mode".into(), json!("dedicated")); }
                    "--color" | "color" if i + 1 < args.len() => { m.insert("led_color_name".into(), json!(args[i + 1])); i += 1; }
                    "--game" | "game" if i + 1 < args.len() => { m.insert("game_id".into(), json!(args[i + 1])); i += 1; }
                    "--fire" | "fire" if i + 1 < args.len() => { m.insert("fire_event".into(), json!(args[i + 1])); i += 1; }
                    _ => { m.insert("led_mode".into(), json!(a)); }
                }
                i += 1;
            }
            let (_, body) = call_api(&cfg, "POST", "/api/controller", Some(serde_json::to_vec(&Value::Object(m))?)).await?;
            print_pretty_json(&body);
        }
        "copilot" => {
            if args.len() == 1 || args[1] == "status" {
                let (_, body) = call_api(&cfg, "GET", "/api/copilot", None).await?;
                print_pretty_json(&body);
                return Ok(());
            }
            let sub = args[1].to_lowercase();
            let p = match sub.as_str() {
                "auto" => json!({"controller_mode": "auto", "color_scheme_mode": "auto"}),
                "service" | "copilot_service" | "wheel_service" => json!({"controller_mode": "copilot_service"}),
                "stalwart" | "oki" => json!({"controller_mode": "stalwart"}),
                "prism" => json!({"color_scheme_mode": "prism"}),
                "wheel" | "show_wheel" | "open" => json!({"service_action": "show_wheel"}),
                "close_wheel" | "close" => json!({"service_action": "close_wheel"}),
                "cycle" => json!({"service_action": "cycle"}),
                "on" => json!({"chat_enabled": true}),
                "off" => json!({"chat_enabled": false}),
                other => json!({"color_scheme_mode": "custom", "color": other}),
            };
            let (_, body) = call_api(&cfg, "POST", "/api/copilot", Some(serde_json::to_vec(&p)?)).await?;
            print_pretty_json(&body);
        }
        "music" | "audio" | "spotify" => {
            if args.len() < 2 || args[1] == "status" {
                let (_, body) = call_api(&cfg, "GET", "/api/music/status", None).await?;
                print_pretty_json(&body);
                return Ok(());
            }
            let sub = args[1].to_lowercase();
            if sub == "cache" {
                let action = args.get(2).map(|s| s.to_lowercase()).unwrap_or_else(|| "status".to_string());
                let (_, body) = if action == "clear" {
                    call_api(&cfg, "POST", "/api/music/cache/clear", None).await?
                } else {
                    call_api(&cfg, "GET", "/api/music/cache", None).await?
                };
                print_pretty_json(&body);
                return Ok(());
            }
            let p = match sub.as_str() {
                "source" | "src" if args.len() > 2 => json!({"capture_source": args[2].to_lowercase()}),
                "device" | "dev" if args.len() > 2 => json!({"preferred_device_name": args[2..].join(" ")}),
                "sensitivity" | "sens" if args.len() > 2 => json!({"sensitivity": args[2].parse::<f64>()?}),
                "beat" | "beat_boost" if args.len() > 2 => json!({"beat_boost": args[2].parse::<f64>()?}),
                "gate" | "noise_gate" if args.len() > 2 => json!({"room_noise_gate": args[2].parse::<f64>()?}),
                "auto_gain" | "autogain" | "agc" if args.len() > 2 => {
                    let on = matches!(args[2].to_lowercase().as_str(), "on" | "true" | "1" | "yes" | "enable" | "enabled");
                    json!({"auto_gain": on})
                }
                "auto" if args.len() > 2 => {
                    let on = matches!(args[2].to_lowercase().as_str(), "on" | "true" | "1" | "yes" | "enable" | "enabled");
                    json!({"auto_music_mode": on})
                }
                "deadband" | "pause_deadband" if args.len() > 2 => json!({"pause_deadband_sec": args[2].parse::<f64>()?}),
                "trigger" if args.len() > 2 => json!({"trigger_mode": args[2].to_lowercase()}),
                "theme" if args.len() > 2 => json!({"selected_theme": args[2].to_lowercase()}),
                "loopback" | "room_mic" | "line_in" | "spotify_connect" => json!({"capture_source": sub}),
                _ => json!({"capture_source": "auto"}),
            };
            let (_, body) = call_api(&cfg, "POST", "/api/music/config", Some(serde_json::to_vec(&p)?)).await?;
            print_pretty_json(&body);
        }
        other => return Err(anyhow!("unknown command: {other} (try 'rgbctl help')")),
    }
    Ok(())
}
