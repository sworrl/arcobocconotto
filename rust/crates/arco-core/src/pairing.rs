use anyhow::{anyhow, Result};
use chrono::{Duration, Utc};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use subtle::ConstantTimeEq;

use crate::{config::write_json_atomic, seal_secret, unseal_secret, PairedDevice, PairingSession};

const SESSION_TTL_SECS: i64 = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct StoredDeviceRecord {
    pub id: String,
    pub name: String,
    pub platform: String,
    #[serde(default)]
    pub app_version: String,
    #[serde(default)]
    pub key_id: String,
    pub auth_token: String,
    pub paired_at: chrono::DateTime<Utc>,
    pub last_seen: chrono::DateTime<Utc>,
    #[serde(default)]
    pub last_ip: String,
}

pub type PairNotifyHook = Arc<dyn Fn(&PairingSession) + Send + Sync>;

/// Manages short-lived 6-digit PIN pairing flows and persistent bearer-paired mobile clients.
/// Tokens are sealed via OS DPAPI/AES-GCM on disk and validated in constant time in memory.
pub struct PairingManager {
    data_path: PathBuf,
    devices: Mutex<HashMap<String, PairedDevice>>,
    sessions: Mutex<HashMap<String, PairingSession>>,
    notify_hook: Mutex<Option<PairNotifyHook>>,
}

impl PairingManager {
    pub fn load_or_create(path: impl AsRef<Path>) -> Self {
        let data_path = path.as_ref().to_path_buf();
        let mut devices = HashMap::new();
        if let Ok(raw) = fs::read_to_string(&data_path) {
            if let Ok(list) = serde_json::from_str::<Vec<StoredDeviceRecord>>(&raw) {
                for rec in list {
                    let plain_tok = unseal_secret(&rec.auth_token).unwrap_or_else(|_| rec.auth_token.clone());
                    if plain_tok.is_empty() {
                        continue;
                    }
                    devices.insert(
                        rec.id.clone(),
                        PairedDevice {
                            id: rec.id,
                            name: rec.name,
                            platform: rec.platform,
                            app_version: rec.app_version,
                            key_id: rec.key_id,
                            auth_token: plain_tok,
                            paired_at: rec.paired_at,
                            last_seen: rec.last_seen,
                            last_ip: rec.last_ip,
                        },
                    );
                }
            }
        }
        Self {
            data_path,
            devices: Mutex::new(devices),
            sessions: Mutex::new(HashMap::new()),
            notify_hook: Mutex::new(None),
        }
    }

    pub fn set_notify_hook(&self, hook: PairNotifyHook) {
        *self.notify_hook.lock().unwrap() = Some(hook);
    }

    fn save_locked(&self, devices: &HashMap<String, PairedDevice>) -> Result<()> {
        if self.data_path.as_os_str().is_empty() {
            return Ok(());
        }
        let mut list: Vec<StoredDeviceRecord> = devices
            .values()
            .map(|d| StoredDeviceRecord {
                id: d.id.clone(),
                name: d.name.clone(),
                platform: d.platform.clone(),
                app_version: d.app_version.clone(),
                key_id: d.key_id.clone(),
                auth_token: seal_secret(&d.auth_token).unwrap_or_else(|_| d.auth_token.clone()),
                paired_at: d.paired_at,
                last_seen: d.last_seen,
                last_ip: d.last_ip.clone(),
            })
            .collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        write_json_atomic(&self.data_path, &list, true)
    }

    fn random_hex(bytes_len: usize) -> String {
        let mut buf = vec![0u8; bytes_len];
        rand::rngs::OsRng.fill_bytes(&mut buf);
        hex::encode(buf)
    }

    fn generate_6_digit_code() -> String {
        let mut buf = [0u8; 4];
        loop {
            rand::rngs::OsRng.fill_bytes(&mut buf);
            let n = u32::from_le_bytes(buf);
            // Rejection sampling to avoid modulo bias on 1_000_000.
            let limit = u32::MAX - (u32::MAX % 1_000_000);
            if n < limit {
                return format!("{:06}", n % 1_000_000);
            }
        }
    }

    pub fn init_session(
        &self,
        client_id: &str,
        device_name: &str,
        platform: &str,
        app_version: &str,
        client_ip: &str,
    ) -> PairingSession {
        let cid = if client_id.trim().is_empty() {
            Self::random_hex(8)
        } else {
            client_id.trim().to_string()
        };
        let dname = if device_name.trim().is_empty() {
            "Android Device".to_string()
        } else {
            device_name.trim().to_string()
        };
        let plat = if platform.trim().is_empty() {
            "Android".to_string()
        } else {
            platform.trim().to_string()
        };

        let code = Self::generate_6_digit_code();
        let display_code = format!("{}-{}", &code[0..3], &code[3..6]);
        let session_id = format!("sess_{}", Self::random_hex(16));
        let now = Utc::now();

        let session = PairingSession {
            session_id: session_id.clone(),
            client_id: cid,
            device_name: dname,
            platform: plat,
            app_version: app_version.to_string(),
            code,
            display_code,
            created_at: now,
            expires_at: now + Duration::seconds(SESSION_TTL_SECS),
            client_ip: client_ip.to_string(),
        };

        {
            let mut sessions = self.sessions.lock().unwrap();
            sessions.retain(|_, s| Utc::now() <= s.expires_at);
            sessions.insert(session_id, session.clone());
        }

        if let Some(hook) = self.notify_hook.lock().unwrap().clone() {
            hook(&session);
        }
        session
    }

    pub fn verify_session(&self, session_id: &str, input_code: &str, client_ip: &str) -> Result<(PairedDevice, String)> {
        let session = {
            let mut sessions = self.sessions.lock().unwrap();
            let s = sessions
                .get(session_id)
                .cloned()
                .ok_or_else(|| anyhow!("invalid or expired pairing session"))?;
            if Utc::now() > s.expires_at {
                sessions.remove(session_id);
                return Err(anyhow!("pairing session has expired (TTL 120s)"));
            }
            let clean_input: String = input_code
                .trim()
                .chars()
                .filter(|c| !matches!(c, '-' | ' '))
                .collect();
            let eq: bool = clean_input.as_bytes().ct_eq(s.code.as_bytes()).into();
            if !eq {
                return Err(anyhow!("invalid verification code"));
            }
            sessions.remove(session_id);
            s
        };

        let clean_name: String = session
            .device_name
            .to_lowercase()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let clean_name = clean_name.trim_matches('-');
        let slug = if clean_name.is_empty() { "android" } else { clean_name };

        let short_hash = Sha256::digest(session.client_id.as_bytes());
        let dev_id = format!("dev_{}_{}", slug, hex::encode(&short_hash[..3]));
        let key_id = format!("android-{dev_id}");
        let auth_token = Self::random_hex(32);
        let now = Utc::now();

        let dev = PairedDevice {
            id: dev_id.clone(),
            name: session.device_name,
            platform: session.platform,
            app_version: session.app_version,
            key_id,
            auth_token: auth_token.clone(),
            paired_at: now,
            last_seen: now,
            last_ip: client_ip.to_string(),
        };

        let mut devices = self.devices.lock().unwrap();
        devices.insert(dev_id, dev.clone());
        let _ = self.save_locked(&devices);
        Ok((dev, auth_token))
    }

    pub fn validate_auth_token(&self, token: &str, client_ip: &str) -> Option<PairedDevice> {
        if token.is_empty() {
            return None;
        }
        let mut devices = self.devices.lock().unwrap();
        let mut matched_id = None;
        for (id, dev) in devices.iter() {
            if dev.auth_token.len() == token.len()
                && bool::from(dev.auth_token.as_bytes().ct_eq(token.as_bytes()))
            {
                matched_id = Some(id.clone());
            }
        }
        let id = matched_id?;
        let dev = devices.get_mut(&id)?;
        dev.last_seen = Utc::now();
        if !client_ip.is_empty() {
            dev.last_ip = client_ip.to_string();
        }
        Some(dev.clone())
    }

    pub fn list_devices(&self) -> Vec<PairedDevice> {
        let devices = self.devices.lock().unwrap();
        let mut list: Vec<PairedDevice> = devices.values().cloned().collect();
        list.sort_by(|a, b| a.id.cmp(&b.id));
        list
    }

    pub fn get_device(&self, id: &str) -> Option<PairedDevice> {
        self.devices.lock().unwrap().get(id).cloned()
    }

    pub fn revoke_device(&self, id: &str) -> bool {
        let mut devices = self.devices.lock().unwrap();
        if devices.remove(id).is_some() {
            let _ = self.save_locked(&devices);
            true
        } else {
            false
        }
    }

    pub fn rename_device(&self, id: &str, new_name: &str) -> bool {
        let mut devices = self.devices.lock().unwrap();
        if let Some(dev) = devices.get_mut(id) {
            dev.name = new_name.to_string();
            let _ = self.save_locked(&devices);
            true
        } else {
            false
        }
    }

    pub fn update_activity(&self, id: &str, ip: &str) {
        let mut devices = self.devices.lock().unwrap();
        if let Some(dev) = devices.get_mut(id) {
            dev.last_seen = Utc::now();
            if !ip.is_empty() {
                dev.last_ip = ip.to_string();
            }
        }
    }

    pub fn active_session(&self, session_id: &str) -> Option<PairingSession> {
        self.sessions.lock().unwrap().get(session_id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairing_lifecycle_roundtrip() {
        let dir = std::env::temp_dir().join(format!("arco_pair_{}", rand::random::<u32>()));
        let _ = fs::create_dir_all(&dir);
        let path = dir.join("paired_devices.json");
        let pm = PairingManager::load_or_create(&path);
        let sess = pm.init_session("pixel-9", "Pixel 9", "Android", "1.2", "192.168.1.50");
        assert_eq!(sess.code.len(), 6);
        assert!(pm.verify_session(&sess.session_id, "000-000", "192.168.1.50").is_err() || sess.code == "000000");

        let (dev, tok) = pm.verify_session(&sess.session_id, &sess.display_code, "192.168.1.50").unwrap();
        assert!(pm.validate_auth_token(&tok, "192.168.1.51").is_some());

        // Reload from sealed storage on disk
        let pm2 = PairingManager::load_or_create(&path);
        assert!(pm2.validate_auth_token(&tok, "192.168.1.52").is_some());
        assert!(pm2.revoke_device(&dev.id));
        assert!(pm2.validate_auth_token(&tok, "").is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
