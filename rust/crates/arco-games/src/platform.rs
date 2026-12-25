#[derive(Debug, Clone)]
pub struct RunningProcess {
    pub pid: u32,
    pub exe_name: String,
    pub exe_lower: String,
    pub cmdline: String,
    pub window_title: String,
}

#[cfg(windows)]
mod imp {
    use super::RunningProcess;
    use std::path::{Path, PathBuf};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, MAX_PATH};
    use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_VALUE_TYPE,
    };
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible,
    };

    pub fn available_drives() -> Vec<PathBuf> {
        let mask = unsafe { GetLogicalDrives() };
        let mut drives = Vec::new();
        for i in 2..26u32 {
            if (mask & (1 << i)) != 0 {
                let root = format!("{}:\\", (b'A' + i as u8) as char);
                let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
                let dt = unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) };
                // Exclude DRIVE_REMOTE (4): disconnected SMB shares stall is_dir() for 15-20s each.
                if matches!(dt, 2 | 3) {
                    drives.push(PathBuf::from(root));
                }
            }
        }
        drives
    }

    pub fn read_steam_running_appid() -> Option<String> {
        let sub: Vec<u16> = "Software\\Valve\\Steam\0".encode_utf16().collect();
        let val_name: Vec<u16> = "RunningAppID\0".encode_utf16().collect();
        let mut hkey = HKEY::default();
        if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(sub.as_ptr()), Some(0), KEY_READ, &mut hkey) }.is_err() {
            return None;
        }
        let mut val_type = REG_VALUE_TYPE::default();
        let mut val: u32 = 0;
        let mut sz = 4u32;
        let ok = unsafe {
            RegQueryValueExW(
                hkey,
                PCWSTR(val_name.as_ptr()),
                None,
                Some(&mut val_type),
                Some(&mut val as *mut u32 as *mut u8),
                Some(&mut sz),
            )
        };
        let _ = unsafe { RegCloseKey(hkey) };
        if ok.is_ok() && val > 0 {
            Some(val.to_string())
        } else {
            None
        }
    }

    pub fn list_running_processes() -> Vec<RunningProcess> {
        let mut out = Vec::new();
        let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
            return out;
        };
        let mut pe = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        if unsafe { Process32FirstW(snap, &mut pe) }.is_ok() {
            loop {
                let pid = pe.th32ProcessID;
                let zero_idx = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                let exe_name = String::from_utf16_lossy(&pe.szExeFile[..zero_idx]);
                let exe_lower = exe_name.to_lowercase();
                if pid > 4 {
                    out.push(RunningProcess {
                        pid,
                        exe_name,
                        exe_lower,
                        cmdline: String::new(),
                        window_title: String::new(),
                    });
                }
                if unsafe { Process32NextW(snap, &mut pe) }.is_err() {
                    break;
                }
            }
        }
        let _ = unsafe { CloseHandle(snap) };
        out
    }

    pub fn list_visible_windows() -> Vec<(u32, String)> {
        unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
            if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
                return BOOL(1);
            }
            let mut buf = [0u16; 512];
            let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
            if n > 0 {
                let title = String::from_utf16_lossy(&buf[..n as usize]).trim().to_string();
                if !title.is_empty() {
                    let mut pid = 0u32;
                    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
                    if pid > 4 {
                        let list = unsafe { &mut *(lp.0 as *mut Vec<(u32, String)>) };
                        list.push((pid, title));
                    }
                }
            }
            BOOL(1)
        }
        let mut list = Vec::new();
        let _ = unsafe { EnumWindows(Some(cb), LPARAM(&mut list as *mut Vec<(u32, String)> as isize)) };
        list
    }

    pub fn foreground_window_process() -> Option<RunningProcess> {
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.is_invalid() {
            return None;
        }
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)); }
        if pid <= 4 {
            return None;
        }
        let mut tbuf = [0u16; 512];
        let tlen = unsafe { GetWindowTextW(hwnd, &mut tbuf) };
        let window_title = if tlen > 0 {
            String::from_utf16_lossy(&tbuf[..tlen as usize]).trim().to_string()
        } else {
            String::new()
        };
        let Ok(h_proc) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
            return None;
        };
        let mut pbuf = [0u16; MAX_PATH as usize * 2];
        let mut sz = pbuf.len() as u32;
        let ok = unsafe { QueryFullProcessImageNameW(h_proc, PROCESS_NAME_WIN32, PWSTR(pbuf.as_mut_ptr()), &mut sz) };
        let _ = unsafe { CloseHandle(h_proc) };
        if ok.is_err() || sz == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&pbuf[..sz as usize]);
        let exe_name = Path::new(&full)
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if exe_name.is_empty() {
            return None;
        }
        Some(RunningProcess {
            pid,
            exe_lower: exe_name.to_lowercase(),
            exe_name,
            cmdline: String::new(),
            window_title,
        })
    }
}

#[cfg(not(windows))]
mod imp {
    use super::RunningProcess;
    use std::fs;
    use std::path::PathBuf;

    pub fn available_drives() -> Vec<PathBuf> {
        Vec::new()
    }

    pub fn read_steam_running_appid() -> Option<String> {
        None
    }

    pub fn list_running_processes() -> Vec<RunningProcess> {
        let mut out = Vec::new();
        let Ok(ents) = fs::read_dir("/proc") else { return out };
        for ent in ents.flatten() {
            let Ok(pid) = ent.file_name().to_string_lossy().parse::<u32>() else { continue };
            let comm = fs::read_to_string(ent.path().join("comm")).unwrap_or_default().trim().to_string();
            if comm.is_empty() { continue; }
            let cmd = fs::read(ent.path().join("cmdline"))
                .map(|b| b.split(|&c| c == 0).map(|s| String::from_utf8_lossy(s).into_owned()).collect::<Vec<_>>().join(" "))
                .unwrap_or_default();
            out.push(RunningProcess {
                pid,
                exe_lower: comm.to_lowercase(),
                exe_name: comm,
                cmdline: cmd,
                window_title: String::new(),
            });
        }
        out
    }

    pub fn list_visible_windows() -> Vec<(u32, String)> {
        Vec::new()
    }

    pub fn foreground_window_process() -> Option<RunningProcess> {
        None
    }
}

pub use imp::{
    available_drives, foreground_window_process, list_running_processes, list_visible_windows,
    read_steam_running_appid,
};
