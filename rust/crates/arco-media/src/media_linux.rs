use crate::media_windows::ObservedMedia;
#[cfg(not(windows))]
use std::sync::atomic::Ordering;
use std::sync::{atomic::AtomicBool, Arc};
#[cfg(not(windows))]
use std::time::Duration;

/// Polls Linux MPRIS playback metadata via `playerctl` when available without panicking if absent.
pub fn spawn_linux_mpris_watcher<F>(stop: Arc<AtomicBool>, on_update: F)
where
    F: Fn(ObservedMedia) + Send + Sync + 'static,
{
    #[cfg(not(windows))]
    std::thread::spawn(move || {
        use std::process::Command;
        let mut prev_sig = String::new();
        while !stop.load(Ordering::Relaxed) {
            if let Ok(out) = Command::new("playerctl")
                .args(["metadata", "--format", "{{playerName}}||{{status}}||{{title}}||{{artist}}||{{album}}||{{mpris:artUrl}}"])
                .output()
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
                    let parts: Vec<&str> = s.split("||").collect();
                    if parts.len() >= 5 {
                        let sig = s.clone();
                        if sig != prev_sig {
                            prev_sig = sig;
                            on_update(ObservedMedia {
                                app: parts[0].to_string(),
                                device_name: String::new(),
                                is_open: !parts[0].is_empty(),
                                is_playing: parts[1].eq_ignore_ascii_case("Playing"),
                                title: parts[2].to_string(),
                                artist: parts[3].to_string(),
                                album: parts[4].to_string(),
                                art_url: parts.get(5).copied().unwrap_or("").to_string(),
                                pos_ms: 0,
                                dur_ms: 0,
                                source: "linux_mpris",
                            });
                        }
                    }
                } else if !prev_sig.is_empty() {
                    prev_sig.clear();
                    on_update(ObservedMedia { source: "linux_mpris", ..Default::default() });
                }
            }
            std::thread::sleep(Duration::from_millis(800));
        }
    });
    #[cfg(windows)]
    let _ = (stop, on_update);
}
