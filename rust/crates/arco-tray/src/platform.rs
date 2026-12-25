use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
pub fn init_windows_dark_theme() {
    use windows::core::PCWSTR;
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    };

    let mut is_dark = true;
    unsafe {
        let mut hkey = HKEY::default();
        let sub: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize\0"
            .encode_utf16()
            .collect();
        if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut hkey).is_ok() {
            let val_name: Vec<u16> = "SystemUsesLightTheme\0".encode_utf16().collect();
            let mut val: u32 = 0;
            let mut sz = std::mem::size_of::<u32>() as u32;
            if RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                None,
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut sz),
            )
            .is_ok()
            {
                is_dark = val == 0;
            }
            let _ = RegCloseKey(hkey);
        }
        let ux: Vec<u16> = "uxtheme.dll\0".encode_utf16().collect();
        if let Ok(hmod) = LoadLibraryW(PCWSTR(ux.as_ptr())) {
            // Ordinal 135: SetPreferredAppMode(ForceDark=2, ForceLight=3)
            if let Some(p135) = GetProcAddress(hmod, windows::core::PCSTR(135usize as *const u8)) {
                let func: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(p135);
                let _ = func(if is_dark { 2 } else { 3 });
            }
            // Ordinal 136: FlushMenuThemes()
            if let Some(p136) = GetProcAddress(hmod, windows::core::PCSTR(136usize as *const u8)) {
                let func: unsafe extern "system" fn() = std::mem::transmute(p136);
                func();
            }
        }
    }
}

#[cfg(not(windows))]
pub fn init_windows_dark_theme() {}

#[cfg(windows)]
pub fn wait_for_explorer_tray_ready() {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::FindWindowExW;

    let shell: Vec<u16> = "Shell_TrayWnd\0".encode_utf16().collect();
    let notify: Vec<u16> = "TrayNotifyWnd\0".encode_utf16().collect();
    let start = Instant::now();
    let mut waited = false;
    while start.elapsed() < Duration::from_secs(45) {
        let ready = unsafe {
            let sh = FindWindowExW(None, None, PCWSTR(shell.as_ptr()), None).unwrap_or_default();
            if sh.0.is_null() {
                false
            } else {
                let tn = FindWindowExW(Some(sh), None, PCWSTR(notify.as_ptr()), None).unwrap_or_default();
                !tn.0.is_null()
            }
        };
        if ready {
            break;
        }
        waited = true;
        std::thread::sleep(Duration::from_millis(250));
    }
    if waited {
        std::thread::sleep(Duration::from_millis(1200));
    }
}

#[cfg(not(windows))]
pub fn wait_for_explorer_tray_ready() {}

#[cfg(windows)]
pub fn acquire_single_instance() -> Option<windows::Win32::Foundation::HANDLE> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::GetLastError;
    use windows::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = "Local\\ArcobocconottoTraySingleInstance\0".encode_utf16().collect();
    let h = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }.ok()?;
    if unsafe { GetLastError() }.0 == 183 {
        // ERROR_ALREADY_EXISTS
        return None;
    }
    Some(h)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DaemonEnsureResult {
    AlreadyRunning,
    Launched,
    MissingBinary,
    LaunchFailed,
}

pub fn find_daemon_exe() -> Option<PathBuf> {
    let self_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("rgb-tray"));
    let dir = self_exe.parent().unwrap_or(std::path::Path::new(".")).to_path_buf();
    let local_app = std::env::var_os("LOCALAPPDATA")
        .map(|p| PathBuf::from(p).join("Arcobocconotto\\arcobocconotto.exe"))
        .unwrap_or_default();
    let local_bin = std::env::var_os("HOME")
        .map(|h| PathBuf::from(h).join(".local/bin/arcobocconotto"))
        .unwrap_or_default();
    let candidates = [
        dir.join("arcobocconotto.exe"),
        dir.join("arcobocconotto"),
        local_app,
        local_bin,
    ];
    candidates.into_iter().find(|c| c.is_file())
}

pub fn ensure_daemon_running() -> DaemonEnsureResult {
    if let Ok(addr) = "127.0.0.1:8000".parse::<SocketAddr>() {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(250)).is_ok() {
            return DaemonEnsureResult::AlreadyRunning;
        }
    }
    let Some(c) = find_daemon_exe() else {
        return DaemonEnsureResult::MissingBinary;
    };
    let mut cmd = Command::new(&c);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    if let Some(p) = c.parent() {
        cmd.current_dir(p);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    match cmd.spawn() {
        Ok(_) => DaemonEnsureResult::Launched,
        Err(_) => DaemonEnsureResult::LaunchFailed,
    }
}

pub fn open_url_in_browser(url: &str) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = Command::new("explorer.exe")
            .arg(url)
            .creation_flags(0x0800_0000)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = Command::new("xdg-open").arg(url).spawn();
    }
}

pub fn pump_os_events_once() -> bool {
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{
            DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, WM_QUIT,
        };
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return false;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    true
}
