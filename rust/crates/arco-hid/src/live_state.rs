use serde::Serialize;
use std::path::Path;
use std::time::{Duration, Instant};

use arco_core::write_json_atomic;

/// Coalesces high-frequency runtime status snapshots before writing them to `%TEMP%`.
///
/// The bridge/daemon used to rewrite the controller and exhaust state files every
/// 400-500 ms even when nothing observable had changed. Each atomic write creates a
/// `.tmp` file and renames it, which made Defender inspect the same paths several times
/// per second for the entire lifetime of the process.
///
/// `LiveStatePublisher` keeps two properties that the rest of the app relies on:
/// - a changed state is written promptly (subject to a small debounce); and
/// - `updated_at` stays fresh for readers that use it as a liveness heartbeat.
///
/// Timestamp-only and sub-display-precision changes are coalesced into the heartbeat.
pub(crate) struct LiveStatePublisher {
    last_semantic: Option<Vec<u8>>,
    last_write: Instant,
    heartbeat: Duration,
    min_interval: Duration,
}

impl LiveStatePublisher {
    pub(crate) fn new(heartbeat: Duration, min_interval: Duration) -> Self {
        Self {
            last_semantic: None,
            last_write: Instant::now(),
            heartbeat,
            min_interval,
        }
    }

    /// Serialize and atomically publish `value` when its semantic payload changed or when
    /// the heartbeat is due. Returns `true` when the file was written.
    ///
    /// `semantic` must be a deterministic serialization of the fields that represent an
    /// actual state change: exclude the wall-clock timestamp (and any sensor noise that
    /// should only ride along with the heartbeat).
    pub(crate) fn publish_if_needed<T: Serialize>(
        &mut self,
        path: &Path,
        semantic: &[u8],
        value: &T,
    ) -> bool {
        let now = Instant::now();
        let changed = self.last_semantic.as_deref() != Some(semantic);
        let since_write = now.duration_since(self.last_write);

        let due = if changed {
            // Always write the first snapshot; afterwards debounce bursts of real changes.
            self.last_semantic.is_none() || since_write >= self.min_interval
        } else {
            // State is unchanged: refresh updated_at only at the low heartbeat rate so
            // readers keep treating the shared snapshot as live.
            since_write >= self.heartbeat
        };
        if !due {
            return false;
        }

        if write_json_atomic(path, value, false).is_err() {
            // Leave the last successful fingerprint/time untouched so a transient I/O
            // failure is retried on the next poll tick.
            return false;
        }

        self.last_write = now;
        if changed {
            self.last_semantic = Some(semantic.to_vec());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::Serialize;
    use std::sync::atomic::{AtomicU64, Ordering};

    #[derive(Serialize)]
    struct Sample {
        value: u32,
        updated_at: u64,
    }

    static NEXT_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_path() -> std::path::PathBuf {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "arco-live-state-test-{}-{}.json",
            std::process::id(),
            id
        ))
    }

    #[test]
    fn coalesces_unchanged_timestamp_only_writes() {
        let path = temp_path();
        let mut publisher =
            LiveStatePublisher::new(Duration::from_millis(80), Duration::from_millis(10));
        let semantic = 42u32.to_le_bytes();

        assert!(publisher.publish_if_needed(
            &path,
            &semantic,
            &Sample { value: 42, updated_at: 1 }
        ));
        assert!(!publisher.publish_if_needed(
            &path,
            &semantic,
            &Sample { value: 42, updated_at: 2 }
        ));

        std::thread::sleep(Duration::from_millis(100));
        assert!(publisher.publish_if_needed(
            &path,
            &semantic,
            &Sample { value: 42, updated_at: 3 }
        ));
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["updated_at"], 3);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn debounces_a_semantic_change_then_writes_latest() {
        let path = temp_path();
        let mut publisher =
            LiveStatePublisher::new(Duration::from_millis(500), Duration::from_millis(50));
        let first = 1u32.to_le_bytes();
        let second = 2u32.to_le_bytes();
        let third = 3u32.to_le_bytes();

        assert!(publisher.publish_if_needed(
            &path,
            &first,
            &Sample { value: 1, updated_at: 1 }
        ));
        // Too soon after the first write: deferred, not lost.
        assert!(!publisher.publish_if_needed(
            &path,
            &second,
            &Sample { value: 2, updated_at: 2 }
        ));
        std::thread::sleep(Duration::from_millis(60));
        assert!(publisher.publish_if_needed(
            &path,
            &third,
            &Sample { value: 3, updated_at: 3 }
        ));
        let raw: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["value"], 3);
        let _ = std::fs::remove_file(&path);
    }
}
