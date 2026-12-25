use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use anyhow::{anyhow, Result};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2, Params,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::Utc;
use hmac::{Hmac, Mac};
use rand::RngCore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::config::{config_file, write_json_atomic};

type HmacSha512 = Hmac<Sha512>;

const DPAPI_PREFIX: &str = "dpapi:v1:";
const ENC_PREFIX: &str = "enc:v1:";

/// Encrypts sensitive tokens (e.g. Spotify OAuth secrets) at rest.
/// On Windows uses Win32 DPAPI bound to the current OS user; on Linux uses a local 0600 AES-256-GCM key.
pub fn seal_secret(plaintext: &str) -> Result<String> {
    if plaintext.is_empty() || plaintext.starts_with(DPAPI_PREFIX) || plaintext.starts_with(ENC_PREFIX) {
        return Ok(plaintext.to_string());
    }
    #[cfg(windows)]
    {
        return dpapi_protect(plaintext.as_bytes());
    }
    #[cfg(not(windows))]
    {
        return aes_seal(plaintext.as_bytes());
    }
}

/// Decrypts sealed tokens and transparently passes through legacy plaintext values during migration.
pub fn unseal_secret(value: &str) -> Result<String> {
    if let Some(rest) = value.strip_prefix(DPAPI_PREFIX) {
        #[cfg(windows)]
        {
            let raw = B64.decode(rest)?;
            let plain = dpapi_unprotect(&raw)?;
            return Ok(String::from_utf8(plain.to_vec())?);
        }
        #[cfg(not(windows))]
        {
            let _ = rest;
            return Err(anyhow!("DPAPI secret cannot be unsealed on non-Windows host"));
        }
    }
    if let Some(rest) = value.strip_prefix(ENC_PREFIX) {
        let raw = B64.decode(rest)?;
        let plain = aes_unseal(&raw)?;
        return Ok(String::from_utf8(plain.to_vec())?);
    }
    Ok(value.to_string())
}

#[cfg(windows)]
fn dpapi_protect(data: &[u8]) -> Result<String> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptProtectData(
            &mut in_blob,
            windows::core::w!("arcobocconotto"),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| anyhow!("CryptProtectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let encoded = format!("{}{}", DPAPI_PREFIX, B64.encode(slice));
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as _)));
        Ok(encoded)
    }
}

#[cfg(windows)]
fn dpapi_unprotect(cipher: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    let mut in_blob = CRYPT_INTEGER_BLOB {
        cbData: cipher.len() as u32,
        pbData: cipher.as_ptr() as *mut u8,
    };
    let mut out_blob = CRYPT_INTEGER_BLOB::default();
    unsafe {
        CryptUnprotectData(
            &mut in_blob,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out_blob,
        )
        .map_err(|e| anyhow!("CryptUnprotectData failed: {e}"))?;
        let slice = std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize);
        let mut out = Zeroizing::new(Vec::with_capacity(slice.len()));
        out.extend_from_slice(slice);
        let _ = LocalFree(Some(HLOCAL(out_blob.pbData as _)));
        Ok(out)
    }
}

fn load_or_create_local_aes_key() -> Result<Zeroizing<[u8; 32]>> {
    let key_path = config_file("vault.key");
    if let Ok(raw) = fs::read_to_string(&key_path) {
        if let Ok(bytes) = hex::decode(raw.trim()) {
            if bytes.len() == 32 {
                let mut key = Zeroizing::new([0u8; 32]);
                key.copy_from_slice(&bytes);
                return Ok(key);
            }
        }
    }
    let mut key = Zeroizing::new([0u8; 32]);
    rand::rngs::OsRng.fill_bytes(key.as_mut());
    if let Some(parent) = key_path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&key_path, hex::encode(key.as_ref()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&key_path, fs::Permissions::from_mode(0o600));
    }
    Ok(key)
}

#[allow(dead_code)]
fn aes_seal(data: &[u8]) -> Result<String> {
    let key = load_or_create_local_aes_key()?;
    let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| anyhow!("{e}"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::rngs::OsRng.fill_bytes(&mut nonce_bytes);
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), data)
        .map_err(|e| anyhow!("encrypt error: {e}"))?;
    let mut out = Vec::with_capacity(12 + ct.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ct);
    Ok(format!("{}{}", ENC_PREFIX, B64.encode(out)))
}

fn aes_unseal(raw: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    if raw.len() < 13 {
        return Err(anyhow!("invalid encrypted blob"));
    }
    let key = load_or_create_local_aes_key()?;
    let cipher = Aes256Gcm::new_from_slice(key.as_ref()).map_err(|e| anyhow!("{e}"))?;
    let pt = cipher
        .decrypt(Nonce::from_slice(&raw[..12]), &raw[12..])
        .map_err(|e| anyhow!("decrypt error: {e}"))?;
    Ok(Zeroizing::new(pt))
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SecretsFile {
    #[serde(default)]
    pub session_secret: String,
    #[serde(default)]
    pub web_users: HashMap<String, WebUserEntry>,
    #[serde(default)]
    pub api_keys: HashMap<String, ApiKeyEntry>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WebUserEntry {
    pub password_hash: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApiKeyEntry {
    pub secret: String,
    #[serde(default)]
    pub note: String,
}

pub fn hash_password_argon2id(password: &str) -> Result<String> {
    let salt = SaltString::generate(&mut rand::rngs::OsRng);
    let params = Params::new(19456, 2, 1, None).map_err(|e| anyhow!("argon2 params: {e}"))?;
    let argon = Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params);
    let hash = argon
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!("argon2 hash: {e}"))?;
    Ok(hash.to_string())
}

pub fn verify_password_hash(password: &str, stored_hash: &str) -> bool {
    if stored_hash.starts_with("$argon2") {
        let Ok(parsed) = PasswordHash::new(stored_hash) else {
            return false;
        };
        return Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok();
    }
    if stored_hash.starts_with("$2") {
        return bcrypt::verify(password, stored_hash).unwrap_or(false);
    }
    false
}

/// Manages WebUI Argon2id + legacy bcrypt auth, CSPRNG session HMAC tokens,
/// replay-protected API HMAC-SHA512 signatures, and brute-force rate limiting.
pub struct AuthManager {
    secrets_path: PathBuf,
    session_key: Zeroizing<Vec<u8>>,
    web_users: Mutex<HashMap<String, String>>,
    api_secrets: Mutex<HashMap<String, String>>,
    seen_nonces: Mutex<HashMap<String, Instant>>,
    rate_limits: Mutex<HashMap<String, (u32, Instant)>>,
}

impl AuthManager {
    pub fn load_or_create(path: &Path) -> Result<Self> {
        let mut sf = if path.exists() {
            let raw = fs::read_to_string(path)?;
            serde_json::from_str::<SecretsFile>(&raw)?
        } else {
            SecretsFile::default()
        };

        let mut modified = false;
        let session_key = if let Ok(decoded) = hex::decode(sf.session_secret.trim()) {
            if decoded.len() >= 16 {
                Zeroizing::new(decoded)
            } else {
                let mut key = vec![0u8; 32];
                rand::rngs::OsRng.fill_bytes(&mut key);
                sf.session_secret = hex::encode(&key);
                modified = true;
                Zeroizing::new(key)
            }
        } else {
            let mut key = vec![0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut key);
            sf.session_secret = hex::encode(&key);
            modified = true;
            Zeroizing::new(key)
        };

        let mut api_secrets = HashMap::new();
        for (k, v) in &sf.api_keys {
            if let Ok(plain) = unseal_secret(&v.secret) {
                api_secrets.insert(k.clone(), plain);
            }
        }

        if api_secrets.is_empty() {
            let mut sec_bytes = [0u8; 32];
            rand::rngs::OsRng.fill_bytes(&mut sec_bytes);
            let sec_hex = hex::encode(sec_bytes);
            api_secrets.insert("local-cli".to_string(), sec_hex.clone());
            sf.api_keys.insert(
                "local-cli".to_string(),
                ApiKeyEntry {
                    secret: seal_secret(&sec_hex).unwrap_or(sec_hex),
                    note: "Auto-generated local controller key".to_string(),
                },
            );
            modified = true;
        }

        let mut web_users = HashMap::new();
        for (u, entry) in &sf.web_users {
            web_users.insert(u.clone(), entry.password_hash.clone());
        }

        if let Ok(env_hash) = std::env::var("ARCOBOCCONOTTO_WEBUI_PASSWORD_HASH") {
            if !env_hash.trim().is_empty() {
                let user = std::env::var("ARCOBOCCONOTTO_WEBUI_USER")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "admin".to_string());
                web_users.insert(user, env_hash);
            }
        }
        if let Ok(env_sec) = std::env::var("ARCOBOCCONOTTO_API_SECRET") {
            if !env_sec.trim().is_empty() {
                let key_id = std::env::var("ARCOBOCCONOTTO_KEY_ID")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| "local-cli".to_string());
                api_secrets.insert(key_id, env_sec);
            }
        }

        if modified && !path.as_os_str().is_empty() {
            let _ = write_json_atomic(path, &sf, true);
        }

        Ok(Self {
            secrets_path: path.to_path_buf(),
            session_key,
            web_users: Mutex::new(web_users),
            api_secrets: Mutex::new(api_secrets),
            seen_nonces: Mutex::new(HashMap::new()),
            rate_limits: Mutex::new(HashMap::new()),
        })
    }

    pub fn has_web_users(&self) -> bool {
        !self.web_users.lock().unwrap().is_empty()
    }

    pub fn set_user_password(&self, username: &str, password: &str) -> Result<()> {
        let hash = hash_password_argon2id(password)?;
        {
            let mut users = self.web_users.lock().unwrap();
            users.insert(username.to_string(), hash.clone());
        }
        if !self.secrets_path.as_os_str().is_empty() {
            let mut sf = fs::read_to_string(&self.secrets_path)
                .ok()
                .and_then(|s| serde_json::from_str::<SecretsFile>(&s).ok())
                .unwrap_or_default();
            if sf.session_secret.is_empty() {
                sf.session_secret = hex::encode(self.session_key.as_slice());
            }
            sf.web_users
                .insert(username.to_string(), WebUserEntry { password_hash: hash });
            write_json_atomic(&self.secrets_path, &sf, true)?;
        }
        Ok(())
    }

    /// Sliding-window rate limit check (`max_attempts` within `window`) to block brute-force logins.
    pub fn check_rate_limit(&self, key: &str, max_attempts: u32, window: Duration) -> bool {
        let mut map = self.rate_limits.lock().unwrap();
        let now = Instant::now();
        map.retain(|_, (_, ts)| now.duration_since(*ts) < window);
        let entry = map.entry(key.to_string()).or_insert((0, now));
        if now.duration_since(entry.1) >= window {
            *entry = (1, now);
            return true;
        }
        entry.0 = entry.0.saturating_add(1);
        entry.0 <= max_attempts
    }

    pub fn verify_password(&self, username: &str, password: &str) -> bool {
        let maybe_hash = {
            let users = self.web_users.lock().unwrap();
            users.get(username).cloned()
        };
        let Some(stored) = maybe_hash else {
            return false;
        };
        let ok = verify_password_hash(password, &stored);
        // Opportunistically upgrade legacy bcrypt hash to Argon2id on successful login
        if ok && stored.starts_with("$2") && !self.secrets_path.as_os_str().is_empty() {
            let _ = self.set_user_password(username, password);
        }
        ok
    }

    pub fn create_session_token(&self, username: &str) -> String {
        let exp = Utc::now().timestamp() + 7 * 86400;
        let payload = format!("{username}:{exp}");
        let mut mac = <HmacSha512 as Mac>::new_from_slice(&self.session_key).expect("hmac key");
        mac.update(payload.as_bytes());
        let sig = hex::encode(mac.finalize().into_bytes());
        format!("{payload}:{sig}")
    }

    pub fn verify_session_token(&self, token: &str) -> bool {
        let parts: Vec<&str> = token.split(':').collect();
        if parts.len() != 3 {
            return false;
        }
        let Ok(exp) = parts[1].parse::<i64>() else {
            return false;
        };
        if Utc::now().timestamp() > exp {
            return false;
        }
        let payload = format!("{}:{}", parts[0], parts[1]);
        let mut mac = <HmacSha512 as Mac>::new_from_slice(&self.session_key).expect("hmac key");
        mac.update(payload.as_bytes());
        let expected_sig = hex::encode(mac.finalize().into_bytes());
        expected_sig.as_bytes().ct_eq(parts[2].as_bytes()).into()
    }

    pub fn verify_hmac(&self, key_id: &str, ts_str: &str, sig: &str, nonce: &str, method: &str, path: &str, body: &[u8]) -> bool {
        if key_id.is_empty() || ts_str.is_empty() || sig.is_empty() {
            return false;
        }
        let Ok(ts) = ts_str.parse::<i64>() else {
            return false;
        };
        if (Utc::now().timestamp() - ts).abs() > 300 {
            return false;
        }

        let secret = {
            let secs = self.api_secrets.lock().unwrap();
            secs.get(key_id).cloned()
        };
        let Some(secret) = secret else {
            return false;
        };

        let body_hash = hex::encode(Sha512::digest(body));
        let msg = if nonce.is_empty() {
            format!("{ts_str}\n{method}\n{path}\n{body_hash}")
        } else {
            format!("{ts_str}\n{nonce}\n{method}\n{path}\n{body_hash}")
        };
        let mut mac = <HmacSha512 as Mac>::new_from_slice(secret.as_bytes()).expect("hmac key");
        mac.update(msg.as_bytes());
        let expected = hex::encode(mac.finalize().into_bytes());
        let sig_ok: bool = expected.as_bytes().ct_eq(sig.as_bytes()).into();
        if !sig_ok {
            return false;
        }

        // Only record seen nonces/signatures after MAC verification so unauthenticated requests
        // cannot poison legitimate signatures or bloat the replay table.
        let mut nonces = self.seen_nonces.lock().unwrap();
        let now = Instant::now();
        nonces.retain(|_, t| now.duration_since(*t) < Duration::from_secs(300));
        let cache_key = if nonce.is_empty() {
            format!("{key_id}:{ts_str}:{sig}")
        } else {
            format!("{key_id}:{ts_str}:{nonce}")
        };
        if nonces.contains_key(&cache_key) {
            return false;
        }
        nonces.insert(cache_key, now);
        true
    }

    pub fn get_api_secret(&self, key_id: &str) -> Option<String> {
        self.api_secrets.lock().unwrap().get(key_id).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2id_and_legacy_bcrypt_verify() {
        let h = hash_password_argon2id("S3cure!Pass").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password_hash("S3cure!Pass", &h));
        assert!(!verify_password_hash("wrong", &h));

        let legacy = bcrypt::hash("legacy-pass", bcrypt::DEFAULT_COST).unwrap();
        assert!(verify_password_hash("legacy-pass", &legacy));
        assert!(!verify_password_hash("bad", &legacy));
    }

    #[test]
    fn dpapi_or_aes_roundtrip() {
        let sealed = seal_secret("spotify-refresh-xyz-123").unwrap();
        assert_ne!(sealed, "spotify-refresh-xyz-123");
        let plain = unseal_secret(&sealed).unwrap();
        assert_eq!(plain, "spotify-refresh-xyz-123");
    }

    #[test]
    fn session_and_hmac_constant_time() {
        let dir = std::env::temp_dir().join(format!("arco_auth_{}", rand::random::<u32>()));
        let _ = fs::create_dir_all(&dir);
        let sp = dir.join("secrets.json");
        let am = AuthManager::load_or_create(&sp).unwrap();
        am.set_user_password("testuser", "pass123").unwrap();
        assert!(am.verify_password("testuser", "pass123"));
        let tok = am.create_session_token("testuser");
        assert!(am.verify_session_token(&tok));
        assert!(!am.verify_session_token(&(tok + "tamper")));

        // Verify SHA-512 canonical HMAC format matching Go pkg/server/auth.go (with and without nonce)
        let sec = am.get_api_secret("local-cli").unwrap();
        let ts = Utc::now().timestamp().to_string();
        let body = br#"{"effect":"solid"}"#;
        let body_hex = hex::encode(Sha512::digest(body));

        let msg_with_nonce = format!("{ts}\nn1\nPOST\n/api/effect\n{body_hex}");
        let mut mac = <HmacSha512 as Mac>::new_from_slice(sec.as_bytes()).unwrap();
        mac.update(msg_with_nonce.as_bytes());
        let sig1 = hex::encode(mac.finalize().into_bytes());
        assert!(am.verify_hmac("local-cli", &ts, &sig1, "n1", "POST", "/api/effect", body));
        assert!(!am.verify_hmac("local-cli", &ts, &sig1, "n1", "POST", "/api/effect", body), "replay must fail");

        let msg_no_nonce = format!("{ts}\nPOST\n/api/effect\n{body_hex}");
        let mut mac2 = <HmacSha512 as Mac>::new_from_slice(sec.as_bytes()).unwrap();
        mac2.update(msg_no_nonce.as_bytes());
        let sig2 = hex::encode(mac2.finalize().into_bytes());
        assert!(am.verify_hmac("local-cli", &ts, &sig2, "", "POST", "/api/effect", body));
        assert!(!am.verify_hmac("local-cli", &ts, &sig2, "", "POST", "/api/effect", body), "replay without nonce must fail");

        let _ = fs::remove_dir_all(&dir);
    }
}
