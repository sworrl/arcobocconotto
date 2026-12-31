#[derive(Debug, Clone, Default)]
pub struct ObservedMedia {
    pub app: String,
    pub device_name: String,
    pub is_open: bool,
    pub is_playing: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art_url: String,
    pub pos_ms: i64,
    pub dur_ms: i64,
    pub source: &'static str,
}

#[cfg(windows)]
mod imp {
    use super::ObservedMedia;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows::core::RuntimeType;
    use windows::Foundation::{AsyncStatus, IAsyncOperation};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession,
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus,
    };
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    fn await_op<T: RuntimeType + 'static>(op: IAsyncOperation<T>) -> windows::core::Result<T> {
        let start = Instant::now();
        while op.Status()? == AsyncStatus::Started {
            if start.elapsed() > Duration::from_secs(3) {
                return Err(windows::core::Error::empty());
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        op.GetResults()
    }

    pub fn poll_gsmtc_session(mgr: &GlobalSystemMediaTransportControlsSessionManager) -> Option<ObservedMedia> {
        let sessions = mgr.GetSessions().ok()?;
        let count = sessions.Size().ok()?;
        let mut best: Option<GlobalSystemMediaTransportControlsSession> = None;
        for i in 0..count {
            let Ok(s) = sessions.GetAt(i) else { continue };
            let app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
            if app.to_lowercase().contains("spotify") {
                best = Some(s);
                break;
            }
            let playing = s
                .GetPlaybackInfo()
                .and_then(|pb| pb.PlaybackStatus())
                .map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                .unwrap_or(false);
            if best.is_none() || playing {
                best = Some(s);
            }
        }
        let s = best?;
        let raw_app = s.SourceAppUserModelId().map(|h| h.to_string()).unwrap_or_default();
        let pb = s.GetPlaybackInfo().ok()?;
        let status = pb.PlaybackStatus().ok()?;
        let is_playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
        let is_open = !raw_app.is_empty()
            && status != GlobalSystemMediaTransportControlsSessionPlaybackStatus::Closed
            && status != GlobalSystemMediaTransportControlsSessionPlaybackStatus::Stopped;
        let tl = s.GetTimelineProperties().ok();
        let pos_ms = tl.as_ref().and_then(|t| t.Position().ok()).map(|ts| ts.Duration / 10_000).unwrap_or(0);
        let dur_ms = tl.as_ref().and_then(|t| t.EndTime().ok()).map(|ts| ts.Duration / 10_000).unwrap_or(0);
        let props = s.TryGetMediaPropertiesAsync().ok().and_then(|op| await_op(op).ok());
        let (title, artist, album) = props
            .map(|p| {
                (
                    p.Title().map(|h| h.to_string()).unwrap_or_default(),
                    p.Artist().map(|h| h.to_string()).unwrap_or_default(),
                    p.AlbumTitle().map(|h| h.to_string()).unwrap_or_default(),
                )
            })
            .unwrap_or_default();
        let app_clean = if raw_app.to_lowercase().contains("spotify") {
            "Spotify".to_string()
        } else {
            raw_app.trim_end_matches(".exe").to_string()
        };
        Some(ObservedMedia {
            app: app_clean,
            device_name: String::new(),
            is_open,
            is_playing,
            title,
            artist,
            album,
            art_url: String::new(),
            pos_ms,
            dur_ms,
            source: "windows_gsmtc",
        })
    }

    struct EnumState {
        found: bool,
        title: String,
    }

    unsafe extern "system" fn enum_spotify_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if unsafe { !IsWindowVisible(hwnd).as_bool() } {
            return BOOL(1);
        }
        let st = unsafe { &mut *(lparam.0 as *mut EnumState) };
        let mut wbuf = [0u16; 512];
        let len = unsafe { GetWindowTextW(hwnd, &mut wbuf) };
        if len <= 0 {
            return BOOL(1);
        }
        let title = String::from_utf16_lossy(&wbuf[..len as usize]);
        if !(title.contains(" - ") || title == "Spotify" || title.starts_with("Spotify ")) {
            return BOOL(1);
        }
        let mut pid: u32 = 0;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
        if pid == 0 {
            return BOOL(1);
        }
        let Ok(proc_h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
            return BOOL(1);
        };
        let mut exebuf = [0u16; 512];
        let mut sz = exebuf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(proc_h, PROCESS_NAME_WIN32, windows::core::PWSTR(exebuf.as_mut_ptr()), &mut sz)
        };
        let _ = unsafe { CloseHandle(proc_h) };
        if ok.is_err() || sz == 0 {
            return BOOL(1);
        }
        let full = String::from_utf16_lossy(&exebuf[..sz as usize]);
        let exe_name = Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        if exe_name == "spotify.exe" {
            st.found = true;
            if title.contains(" - ") {
                st.title = title;
                return BOOL(0);
            }
            if st.title.is_empty() && (title == "Spotify" || title.starts_with("Spotify ")) {
                st.title = title;
            }
        }
        BOOL(1)
    }

    pub fn probe_spotify_window_title() -> (bool, String) {
        let mut st = EnumState {
            found: false,
            title: String::new(),
        };
        let _ = unsafe { EnumWindows(Some(enum_spotify_cb), LPARAM(&mut st as *mut EnumState as isize)) };
        (st.found, st.title)
    }

    pub fn spawn_platform_watcher<F>(stop: Arc<AtomicBool>, on_update: F)
    where
        F: Fn(ObservedMedia) + Send + Sync + 'static,
    {
        let on_update = Arc::new(on_update);
        let last_gsmtc: Arc<Mutex<(Option<ObservedMedia>, Instant)>> =
            Arc::new(Mutex::new((None, Instant::now() - Duration::from_secs(10))));

        // 1. Native in-process WinRT GSMTC thread (ZERO powershell.exe child processes)
        {
            let stop_g = Arc::clone(&stop);
            let on_g = Arc::clone(&on_update);
            let lg = Arc::clone(&last_gsmtc);
            let _ = std::thread::Builder::new()
                .name("arco-media-gsmtc".to_string())
                .spawn(move || {
                    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                    let mut mgr: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
                    let mut last_sig = String::new();
                    let mut last_emit = Instant::now() - Duration::from_secs(10);
                    let mut playing = false;

                    while !stop_g.load(Ordering::Relaxed) {
                        if mgr.is_none() {
                            mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                                .ok()
                                .and_then(|op| await_op(op).ok());
                        }
                        if let Some(ref m) = mgr {
                            let polled = poll_gsmtc_session(m);
                            *lg.lock().unwrap() = (polled.clone(), Instant::now());
                            if let Some(obs) = polled {
                                playing = obs.is_playing;
                                let sig = format!("{}|{}|{}|{}|{}", obs.app, obs.is_open, obs.is_playing, obs.title, obs.artist);
                                if sig != last_sig || (obs.is_playing && last_emit.elapsed() >= Duration::from_millis(1500)) || last_emit.elapsed() >= Duration::from_secs(5) {
                                    last_sig = sig;
                                    last_emit = Instant::now();
                                    on_g(obs);
                                }
                            } else {
                                playing = false;
                                if last_sig != "NONE" || last_emit.elapsed() >= Duration::from_secs(5) {
                                    last_sig = "NONE".to_string();
                                    last_emit = Instant::now();
                                    on_g(ObservedMedia { source: "windows_gsmtc", ..Default::default() });
                                }
                            }
                        }
                        std::thread::sleep(Duration::from_millis(if playing { 450 } else { 1500 }));
                    }
                    if hr.is_ok() {
                        unsafe { CoUninitialize(); }
                    }
                });
        }

        // 2. Fast Spotify.exe EnumWindows title fallback (~500ms skip detection when active, 2s idle)
        let _ = std::thread::Builder::new()
            .name("arco-media-spotify".to_string())
            .spawn(move || {
            let mut prev_title = String::new();
            let mut spotify_seen = false;
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(if spotify_seen { 500 } else { 2000 }));
                let (open, title_str) = probe_spotify_window_title();
                let (g_fresh, g_playing) = {
                    let g = last_gsmtc.lock().unwrap();
                    let fresh = g.1.elapsed() < Duration::from_millis(2500)
                        && g.0.as_ref().map(|m| m.is_open).unwrap_or(false);
                    let playing = g.0.as_ref().map(|m| m.is_playing).unwrap_or(false);
                    (fresh, playing)
                };
                spotify_seen = open || g_fresh;
                if g_fresh {
                    if open && title_str != prev_title {
                        prev_title = title_str.clone();
                        if g_playing && title_str.contains(" - ") {
                            if let Some((artist, track)) = title_str.split_once(" - ") {
                                on_update(ObservedMedia {
                                    app: "Spotify".to_string(),
                                    is_open: true,
                                    is_playing: true,
                                    artist: artist.trim().to_string(),
                                    title: track.trim().to_string(),
                                    source: "spotify_window_fast",
                                    ..Default::default()
                                });
                            }
                        }
                    }
                    continue;
                }
                if !open {
                    if !prev_title.is_empty() {
                        prev_title.clear();
                        on_update(ObservedMedia { source: "windows_gsmtc", ..Default::default() });
                    }
                    continue;
                }
                if let Some((artist, track)) = title_str.split_once(" - ") {
                    if title_str != prev_title {
                        let a_clean = artist.trim().to_string();
                        let t_clean = track.trim().to_string();
                        prev_title = title_str;
                        on_update(ObservedMedia {
                            app: "Spotify".to_string(),
                            is_open: true,
                            is_playing: true,
                            artist: a_clean,
                            title: t_clean,
                            source: "spotify_window",
                            ..Default::default()
                        });
                    }
                } else if title_str != prev_title {
                    prev_title = title_str;
                    on_update(ObservedMedia {
                        app: "Spotify".to_string(),
                        is_open: true,
                        is_playing: false,
                        source: "spotify_window",
                        ..Default::default()
                    });
                }
            }
        });
    }
}

#[cfg(not(windows))]
mod imp {
    use super::ObservedMedia;
    use std::sync::{atomic::AtomicBool, Arc};

    pub fn spawn_platform_watcher<F>(_stop: Arc<AtomicBool>, _on_update: F)
    where
        F: Fn(ObservedMedia) + Send + Sync + 'static,
    {
    }
}

pub use imp::spawn_platform_watcher;
