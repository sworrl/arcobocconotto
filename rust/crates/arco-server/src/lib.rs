pub mod routes;
pub mod ws;

pub use routes::{build_router, is_tray_running, AppState};
pub use ws::WsHub;

#[cfg(test)]
mod tests {
    use super::*;
    use arco_core::{AuthManager, PairingManager};
    use arco_effects::EffectEngine;
    use arco_hid::Fleet;
    use hmac::{Hmac, Mac};
    use sha2::{Digest, Sha512};
    use std::net::SocketAddr;
    use std::sync::Arc;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn server_auth_headers_and_replay_protection() {
        let dir = std::env::temp_dir().join(format!("arco_srv_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let secrets_path = dir.join("secrets.json");
        let paired_path = dir.join("paired.json");

        let auth = Arc::new(AuthManager::load_or_create(&secrets_path).unwrap());
        auth.set_user_password("admin", "StrongPass123!").unwrap();
        let fleet = Fleet::connect_default();
        let rt = tokio::runtime::Handle::current();
        let engine = EffectEngine::new(fleet, rt.clone());
        let pairing = Arc::new(PairingManager::load_or_create(&paired_path));
        let ws_hub = WsHub::new(Arc::clone(&engine));
        let st = Arc::new(AppState {
            auth: Arc::clone(&auth),
            engine,
            pairing: Some(pairing),
            weather: None,
            games: None,
            ws_hub,
            rt_handle: rt,
            shutdown_tx: None,
        });

        let app = build_router(st).into_make_service_with_connect_info::<SocketAddr>();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
        let base = format!("http://{addr}");

        // 1. Unauthenticated /api/status must return 401 + hardening headers
        let r1 = client.get(format!("{base}/api/status")).send().await.unwrap();
        assert_eq!(r1.status().as_u16(), 401);
        assert_eq!(r1.headers().get("x-content-type-options").unwrap(), "nosniff");
        assert_eq!(r1.headers().get("x-frame-options").unwrap(), "DENY");
        assert!(r1.headers().contains_key("content-security-policy"));

        // 2. Login via Argon2id form sets HttpOnly session cookie
        let r_login = client
            .post(format!("{base}/login"))
            .form(&[("username", "admin"), ("password", "StrongPass123!")])
            .send()
            .await
            .unwrap();
        assert_eq!(r_login.status().as_u16(), 303);
        let set_cookie = r_login.headers().get("set-cookie").unwrap().to_str().unwrap();
        assert!(set_cookie.contains("HttpOnly"));
        assert!(set_cookie.contains("SameSite=Lax"));
        let cookie_kv = set_cookie.split(';').next().unwrap().to_string();

        // 3. Authenticated / serves embedded index.html & /api/effects lists full catalog
        let r_idx = client.get(format!("{base}/")).header("cookie", &cookie_kv).send().await.unwrap();
        assert_eq!(r_idx.status().as_u16(), 200);
        let body = r_idx.text().await.unwrap();
        assert!(body.contains("arcobocconotto"));

        let r_eff = client.get(format!("{base}/api/effects")).header("cookie", &cookie_kv).send().await.unwrap();
        assert_eq!(r_eff.status().as_u16(), 200);
        let v: serde_json::Value = r_eff.json().await.unwrap();
        assert!(v["effects"].as_array().unwrap().len() >= 150);

        // 4. HMAC check + replay nonce rejection
        let raw_sf = std::fs::read_to_string(&secrets_path).unwrap();
        let sf: serde_json::Value = serde_json::from_str(&raw_sf).unwrap();
        let sealed_sec = sf["api_keys"]["local-cli"]["secret"].as_str().unwrap();
        let plain_sec = arco_core::unseal_secret(sealed_sec).unwrap();
        let ts = chrono::Utc::now().timestamp().to_string();
        let nonce = "test_nonce_123456";
        let bh = hex::encode(Sha512::digest(b""));
        let msg = format!("{ts}\n{nonce}\nGET\n/api/status\n{bh}");
        let mut mac = <Hmac<Sha512> as Mac>::new_from_slice(plain_sec.as_bytes()).unwrap();
        mac.update(msg.as_bytes());
        let sig = hex::encode(mac.finalize().into_bytes());

        let r_hmac1 = client
            .get(format!("{base}/api/status"))
            .header("X-Api-Key-Id", "local-cli")
            .header("X-Timestamp", &ts)
            .header("X-Nonce", nonce)
            .header("X-Signature", &sig)
            .send()
            .await
            .unwrap();
        assert_eq!(r_hmac1.status().as_u16(), 200);

        let r_hmac_replay = client
            .get(format!("{base}/api/status"))
            .header("X-Api-Key-Id", "local-cli")
            .header("X-Timestamp", &ts)
            .header("X-Nonce", nonce)
            .header("X-Signature", &sig)
            .send()
            .await
            .unwrap();
        assert_eq!(r_hmac_replay.status().as_u16(), 401);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
