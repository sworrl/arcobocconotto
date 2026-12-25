use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use crate::config::write_json_atomic;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationRule {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary_match: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub body_match: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub urgency: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_sound: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sound_name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub category: String,
    pub color: String,
    pub style: String,
    pub zones: Vec<String>,
    pub duration_ms: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotificationConfig {
    pub enabled: bool,
    pub default_color: String,
    pub default_style: String,
    pub default_zones: Vec<String>,
    pub default_duration_ms: i32,
    pub rules: Vec<NotificationRule>,
}

fn rule(name: &str, color: &str, dur: i32) -> NotificationRule {
    NotificationRule {
        name: name.to_string(),
        app: String::new(),
        summary_match: String::new(),
        body_match: String::new(),
        urgency: String::new(),
        has_sound: false,
        sound_name: String::new(),
        category: String::new(),
        color: color.to_string(),
        style: "triple_flash".to_string(),
        zones: vec!["all".to_string()],
        duration_ms: dur,
    }
}

impl Default for NotificationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            default_color: "00F0FF".to_string(),
            default_style: "triple_flash".to_string(),
            default_zones: vec!["all".to_string()],
            default_duration_ms: 1800,
            rules: vec![
                NotificationRule { urgency: "critical".to_string(), ..rule("Critical System & Hardware Alerts", "FF0000", 2200) },
                NotificationRule { app: "(?i)discord".to_string(), ..rule("Discord Messages & Mentions", "5865F2", 1800) },
                NotificationRule { app: "(?i)signal".to_string(), ..rule("Signal Private Messenger", "3A76F0", 1800) },
                NotificationRule { app: "(?i)slack".to_string(), ..rule("Slack Workspace Alerts", "E01E5A", 1800) },
                NotificationRule { app: "(?i)telegram".to_string(), ..rule("Telegram Messenger", "229ED9", 1800) },
                NotificationRule { app: "(?i)steam".to_string(), ..rule("Steam Gaming & Invites", "66C0F4", 1800) },
                NotificationRule { app: "(?i)spotify".to_string(), ..rule("Spotify Music & Media", "1DB954", 1600) },
                NotificationRule { app: "(?i)firefox".to_string(), ..rule("Firefox Browser", "FF7139", 1800) },
                NotificationRule { app: "(?i)chrome|chromium|google".to_string(), ..rule("Chrome & Chromium Browser", "4285F4", 1800) },
                NotificationRule { app: "(?i)thunderbird|mail|kmail".to_string(), ..rule("Thunderbird & Email", "0A84FF", 1800) },
                NotificationRule { app: "(?i)code|vscode|vscodium".to_string(), ..rule("VSCode & Code Editors", "007ACC", 1800) },
                NotificationRule { app: "(?i)github|git".to_string(), ..rule("GitHub & Developer Tools", "8957E5", 1800) },
                NotificationRule { app: "(?i)konsole|terminal|alacritty|kitty|wezterm".to_string(), ..rule("Terminal & Shell Notifications", "00FF41", 1800) },
                NotificationRule { summary_match: "(?i)error|fail|exception|crash|broken|warning".to_string(), ..rule("Errors, Warnings & Build Failures", "FF0033", 2200) },
                NotificationRule { app: "(?i)plasma|discover|kded|systemsettings".to_string(), ..rule("KDE Plasma & System Updates", "1D99F3", 1800) },
                NotificationRule { app: "(?i)calendar|korganizer|clock|alarm|timer".to_string(), ..rule("Calendar & Reminders", "FF9500", 1800) },
                NotificationRule { has_sound: true, ..rule("Audio & Sound Effect Events", "FFAA00", 1800) },
            ],
        }
    }
}

#[derive(Debug, Clone)]
pub struct MatchedNotificationAction {
    pub color: String,
    pub style: String,
    pub zones: Vec<String>,
    pub duration_ms: i32,
}

pub struct NotificationManager {
    path: PathBuf,
    cfg: RwLock<NotificationConfig>,
}

impl NotificationManager {
    pub fn load_or_create(path: impl AsRef<Path>) -> Self {
        let p = path.as_ref().to_path_buf();
        let cfg = match fs::read_to_string(&p) {
            Ok(raw) => serde_json::from_str::<NotificationConfig>(&raw).unwrap_or_default(),
            Err(_) => {
                let d = NotificationConfig::default();
                if !p.as_os_str().is_empty() {
                    let _ = write_json_atomic(&p, &d, false);
                }
                d
            }
        };
        Self {
            path: p,
            cfg: RwLock::new(cfg),
        }
    }

    pub fn get_config(&self) -> NotificationConfig {
        self.cfg.read().unwrap().clone()
    }

    pub fn update_config(&self, cfg: NotificationConfig) -> Result<()> {
        {
            let mut lock = self.cfg.write().unwrap();
            *lock = cfg.clone();
        }
        if !self.path.as_os_str().is_empty() {
            write_json_atomic(&self.path, &cfg, false)?;
        }
        Ok(())
    }

    pub fn match_event(
        &self,
        app: &str,
        summary: &str,
        body: &str,
        urgency: &str,
        has_sound: bool,
        sound_name: &str,
        category: &str,
    ) -> Option<MatchedNotificationAction> {
        let cfg = self.cfg.read().unwrap();
        if !cfg.enabled {
            return None;
        }
        for r in &cfg.rules {
            if !r.urgency.is_empty() && !r.urgency.eq_ignore_ascii_case(urgency) {
                continue;
            }
            if !r.app.is_empty() && !regex_matches(&r.app, app) {
                continue;
            }
            if !r.summary_match.is_empty() && !regex_matches(&r.summary_match, summary) {
                continue;
            }
            if !r.body_match.is_empty() && !regex_matches(&r.body_match, body) {
                continue;
            }
            if r.has_sound && !has_sound {
                continue;
            }
            if !r.sound_name.is_empty() && !regex_matches(&r.sound_name, sound_name) {
                continue;
            }
            if !r.category.is_empty() && !regex_matches(&r.category, category) {
                continue;
            }
            return Some(MatchedNotificationAction {
                color: if r.color.is_empty() { cfg.default_color.clone() } else { r.color.clone() },
                style: if r.style.is_empty() { cfg.default_style.clone() } else { r.style.clone() },
                zones: if r.zones.is_empty() { cfg.default_zones.clone() } else { r.zones.clone() },
                duration_ms: if r.duration_ms > 0 { r.duration_ms } else { cfg.default_duration_ms },
            });
        }
        Some(MatchedNotificationAction {
            color: cfg.default_color.clone(),
            style: cfg.default_style.clone(),
            zones: cfg.default_zones.clone(),
            duration_ms: cfg.default_duration_ms,
        })
    }
}

fn regex_matches(pattern: &str, text: &str) -> bool {
    Regex::new(pattern).map(|re| re.is_match(text)).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notification_rules_match_defaults() {
        let mgr = NotificationManager::load_or_create(Path::new(""));
        assert_eq!(mgr.get_config().rules.len(), 17);
        let discord = mgr.match_event("Discord", "New mention", "", "normal", false, "", "").unwrap();
        assert_eq!(discord.color, "5865F2");
        let crit = mgr.match_event("Unknown", "Disk full", "", "critical", false, "", "").unwrap();
        assert_eq!(crit.color, "FF0000");
        let err = mgr.match_event("App", "Build FAILED", "", "normal", false, "", "").unwrap();
        assert_eq!(err.color, "FF0033");
    }
}
