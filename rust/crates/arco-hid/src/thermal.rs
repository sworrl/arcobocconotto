use std::sync::{Condvar, LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

static MANUAL_ACTIVITY: LazyLock<Mutex<Instant>> = LazyLock::new(|| Mutex::new(Instant::now()));

/// Records interactive activity (e.g. controller button presses, WebUI changes) so idle sleep wakes smoothly.
pub fn note_user_activity() {
    *MANUAL_ACTIVITY.lock().unwrap() = Instant::now();
}

pub fn manual_activity_elapsed() -> Duration {
    MANUAL_ACTIVITY.lock().unwrap().elapsed()
}

/// Hardware thermal snapshot (CPU °C, GPU °C, CPU Load %).
#[derive(Debug, Clone, Copy)]
pub struct ThermalReading {
    pub cpu_temp_c: f64,
    pub gpu_temp_c: f64,
    pub cpu_load_pct: f64,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{FILETIME, HMODULE};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::System::Threading::GetSystemTimes;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetLastInputInfo, LASTINPUTINFO};

    type FnGetDchuDataBuffer = unsafe extern "system" fn(u32, *mut u8) -> i32;
    type FnSetDchuData = unsafe extern "system" fn(u32, *const u8, i32) -> i32;
    type FnWriteAppSettings = unsafe extern "system" fn(i32, i32, i32, *const u8) -> i32;

    struct DchuApi {
        get_buffer: Option<FnGetDchuDataBuffer>,
        set_data: Option<FnSetDchuData>,
        write_settings: Option<FnWriteAppSettings>,
    }

    unsafe impl Send for DchuApi {}
    unsafe impl Sync for DchuApi {}

    static DCHU: OnceLock<DchuApi> = OnceLock::new();
    static DCHU_IO_MU: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));
    static LAST_DCHU_TEMPS: LazyLock<Mutex<(Option<f64>, Option<f64>)>> =
        LazyLock::new(|| Mutex::new((None, None)));
    static EC_SLEEP_REQ: LazyLock<(Mutex<(bool, bool)>, Condvar)> =
        LazyLock::new(|| (Mutex::new((false, false)), Condvar::new()));
    static EC_SLEEP_STARTED: OnceLock<()> = OnceLock::new();
    static LAST_SLEEP_ENQUEUE: LazyLock<Mutex<Option<Instant>>> =
        LazyLock::new(|| Mutex::new(None));
    static SYS_TIMES: LazyLock<Mutex<(u64, u64, f64)>> = LazyLock::new(|| Mutex::new((0, 0, 10.0)));

    fn to_wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn load_dchu() -> &'static DchuApi {
        DCHU.get_or_init(|| {
            let mut candidates: Vec<PathBuf> = Vec::new();
            // Prefer the newest Windows-installed ACPIBridge DriverStore copy so OS driver updates take effect.
            if let Ok(entries) = std::fs::read_dir(r"C:\Windows\System32\DriverStore\FileRepository") {
                let mut driver_dlls: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
                for ent in entries.flatten() {
                    let name = ent.file_name().to_string_lossy().to_lowercase();
                    if name.starts_with("acpibridge") {
                        let p = ent.path().join("InsydeDCHU.dll");
                        if p.exists() {
                            let mtime = std::fs::metadata(&p)
                                .and_then(|m| m.modified())
                                .unwrap_or(std::time::UNIX_EPOCH);
                            driver_dlls.push((mtime, p));
                        }
                    }
                }
                driver_dlls.sort_by(|a, b| b.0.cmp(&a.0));
                for (_, p) in driver_dlls {
                    candidates.push(p);
                }
            }
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join("InsydeDCHU.dll"));
                }
            }
            if let Ok(local) = std::env::var("LOCALAPPDATA") {
                candidates.push(PathBuf::from(local).join("Arcobocconotto").join("InsydeDCHU.dll"));
            }

            for path in candidates {
                if !path.exists() {
                    continue;
                }
                let wide = to_wide(path.as_os_str());
                let h: HMODULE = match unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) } {
                    Ok(m) if !m.is_invalid() => m,
                    _ => continue,
                };
                let get_buf = unsafe {
                    GetProcAddress(h, windows::core::s!("GetDCHU_Data_Buffer"))
                        .map(|p| std::mem::transmute::<_, FnGetDchuDataBuffer>(p))
                };
                if get_buf.is_none() {
                    continue;
                }
                let set_data = unsafe {
                    GetProcAddress(h, windows::core::s!("SetDCHU_Data"))
                        .map(|p| std::mem::transmute::<_, FnSetDchuData>(p))
                };
                let write_settings = unsafe {
                    GetProcAddress(h, windows::core::s!("WriteAppSettings"))
                        .map(|p| std::mem::transmute::<_, FnWriteAppSettings>(p))
                };
                return DchuApi { get_buffer: get_buf, set_data, write_settings };
            }
            DchuApi { get_buffer: None, set_data: None, write_settings: None }
        })
    }

    type FnNvmlInit = unsafe extern "C" fn() -> u32;
    type FnNvmlDevHandle = unsafe extern "C" fn(u32, *mut usize) -> u32;
    type FnNvmlTemp = unsafe extern "C" fn(usize, u32, *mut u32) -> u32;

    struct NvmlApi {
        dev: usize,
        get_temp: FnNvmlTemp,
    }

    static NVML: OnceLock<Option<NvmlApi>> = OnceLock::new();

    fn load_nvml() -> Option<&'static NvmlApi> {
        NVML.get_or_init(|| {
            let candidates = [
                r"C:\Windows\System32\nvml.dll",
                r"C:\Program Files\NVIDIA Corporation\NVSMI\nvml.dll",
            ];
            for c in candidates {
                let path = PathBuf::from(c);
                if !path.exists() {
                    continue;
                }
                let wide = to_wide(path.as_os_str());
                let Ok(h) = (unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }) else { continue };
                unsafe {
                    let Some(init_p) = GetProcAddress(h, windows::core::s!("nvmlInit_v2")) else { continue };
                    let Some(hand_p) = GetProcAddress(h, windows::core::s!("nvmlDeviceGetHandleByIndex_v2")) else { continue };
                    let Some(temp_p) = GetProcAddress(h, windows::core::s!("nvmlDeviceGetTemperature")) else { continue };
                    let init_fn: FnNvmlInit = std::mem::transmute(init_p);
                    if init_fn() != 0 {
                        continue;
                    }
                    let hand_fn: FnNvmlDevHandle = std::mem::transmute(hand_p);
                    let mut dev = 0usize;
                    if hand_fn(0, &mut dev) != 0 || dev == 0 {
                        continue;
                    }
                    return Some(NvmlApi {
                        dev,
                        get_temp: std::mem::transmute(temp_p),
                    });
                }
            }
            None
        })
        .as_ref()
    }

    pub fn disable_clevo_ec_keyboard_sleep_timer(force: bool) {
        let mut last = LAST_SLEEP_ENQUEUE.lock().unwrap();
        if let Some(prev) = *last {
            let min_gap = if force {
                Duration::from_secs(2)
            } else {
                Duration::from_secs(12)
            };
            if prev.elapsed() < min_gap {
                return;
            }
        }
        *last = Some(Instant::now());
        drop(last);

        EC_SLEEP_STARTED.get_or_init(|| {
            let _ = std::thread::Builder::new()
                .name("arco-ec-sleep-guard".to_string())
                .spawn(|| loop {
                    let (lock, cvar) = &*EC_SLEEP_REQ;
                    let mut g = lock.lock().unwrap();
                    while !g.0 {
                        g = cvar.wait(g).unwrap();
                    }
                    g.0 = false;
                    g.1 = false;
                    drop(g);

                    let _io_guard = DCHU_IO_MU.lock().unwrap();
                    let api = load_dchu();
                    if let Some(set_fn) = api.set_data {
                        let payload: [u8; 4] = [0x00, 0x00, 0x00, 0x18];
                        unsafe {
                            let _ = set_fn(0x79, payload.as_ptr(), 4);
                        }
                    }
                    if let Some(write_fn) = api.write_settings {
                        let off: u8 = 0;
                        unsafe {
                            let _ = write_fn(2, 0x24, 1, &off);
                        }
                    }
                });
        });

        let (lock, cvar) = &*EC_SLEEP_REQ;
        let mut g = lock.lock().unwrap();
        g.0 = true;
        g.1 |= force;
        cvar.notify_one();
    }

    pub fn get_user_idle_duration() -> Duration {
        let mut lii = LASTINPUTINFO {
            cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        let os_idle = unsafe {
            if GetLastInputInfo(&mut lii).as_bool() {
                let now_tick = GetTickCount();
                let ms = now_tick.wrapping_sub(lii.dwTime);
                Duration::from_millis(ms as u64)
            } else {
                Duration::ZERO
            }
        };
        os_idle.min(manual_activity_elapsed())
    }

    pub fn read_latch_keys() -> (bool, bool, bool) {
        unsafe {
            let caps = (GetKeyState(0x14) & 0x0001) != 0;   // VK_CAPITAL
            let num = (GetKeyState(0x90) & 0x0001) != 0;    // VK_NUMLOCK
            let scroll = (GetKeyState(0x91) & 0x0001) != 0; // VK_SCROLL
            (caps, num, scroll)
        }
    }

    fn ft_to_u64(ft: FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
    }

    pub fn read_thermal() -> ThermalReading {
        let mut cpu_temp = None;
        let mut gpu_temp = None;

        if let Some(get_buf) = load_dchu().get_buffer {
            if let Ok(_io_guard) = DCHU_IO_MU.try_lock() {
                let mut buf = [0u8; 256];
                unsafe {
                    let _ = get_buf(0x0C, buf.as_mut_ptr());
                }
                let c = buf[18] as f64;
                let g = buf[21] as f64;
                let mut cached = LAST_DCHU_TEMPS.lock().unwrap();
                if (20.0..=115.0).contains(&c) {
                    cpu_temp = Some(c);
                    cached.0 = Some(c);
                } else {
                    cpu_temp = cached.0;
                }
                if (20.0..=115.0).contains(&g) {
                    gpu_temp = Some(g);
                    cached.1 = Some(g);
                } else {
                    gpu_temp = cached.1;
                }
            } else {
                let cached = *LAST_DCHU_TEMPS.lock().unwrap();
                cpu_temp = cached.0;
                gpu_temp = cached.1;
            }
        }

        if gpu_temp.is_none() {
            if let Some(nv) = load_nvml() {
                let mut t: u32 = 0;
                if unsafe { (nv.get_temp)(nv.dev, 0, &mut t) } == 0 && (20..=115).contains(&t) {
                    gpu_temp = Some(t as f64);
                }
            }
        }

        let cpu_load_pct = {
            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            let mut guard = SYS_TIMES.lock().unwrap();
            if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
                let i = ft_to_u64(idle);
                let tot = ft_to_u64(kernel).saturating_add(ft_to_u64(user));
                let (pi, pt, last) = *guard;
                if pt > 0 && tot > pt {
                    let di = i.saturating_sub(pi) as f64;
                    let dt = (tot - pt) as f64;
                    let pct = (((dt - di) / dt) * 100.0).clamp(0.0, 100.0);
                    *guard = (i, tot, pct);
                    pct
                } else {
                    *guard = (i, tot, last);
                    last
                }
            } else {
                guard.2
            }
        };

        let c = cpu_temp.unwrap_or_else(|| gpu_temp.unwrap_or(45.0));
        let g = gpu_temp.unwrap_or(c);
        ThermalReading {
            cpu_temp_c: c,
            gpu_temp_c: g,
            cpu_load_pct,
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::fs;
    use std::path::Path;

    pub fn disable_clevo_ec_keyboard_sleep_timer(_force: bool) {}

    pub fn get_user_idle_duration() -> Duration {
        manual_activity_elapsed()
    }

    pub fn read_latch_keys() -> (bool, bool, bool) {
        let check_led = |suffix: &str| -> bool {
            let Ok(ents) = fs::read_dir("/sys/class/leds") else { return false };
            for ent in ents.flatten() {
                let name = ent.file_name().to_string_lossy().to_lowercase();
                if name.ends_with(suffix) {
                    if let Ok(val) = fs::read_to_string(ent.path().join("brightness")) {
                        if val.trim() == "1" {
                            return true;
                        }
                    }
                }
            }
            false
        };
        (check_led("capslock"), check_led("numlock"), check_led("scrolllock"))
    }

    pub fn read_thermal() -> ThermalReading {
        let mut cpu = None;
        let mut gpu = None;
        if let Ok(ents) = fs::read_dir("/sys/class/hwmon") {
            for ent in ents.flatten() {
                let base = ent.path();
                let name = fs::read_to_string(base.join("name"))
                    .unwrap_or_default()
                    .trim()
                    .to_lowercase();
                if matches!(name.as_str(), "coretemp" | "k10temp" | "zenpower") && cpu.is_none() {
                    if let Ok(milli) = fs::read_to_string(base.join("temp1_input"))
                        .unwrap_or_default()
                        .trim()
                        .parse::<f64>()
                    {
                        if (5000.0..=130000.0).contains(&milli) {
                            cpu = Some(milli / 1000.0);
                        }
                    }
                } else if (name.contains("nvidia") || name.contains("amdgpu")) && gpu.is_none() {
                    if let Ok(milli) = fs::read_to_string(base.join("temp1_input"))
                        .unwrap_or_default()
                        .trim()
                        .parse::<f64>()
                    {
                        if (5000.0..=130000.0).contains(&milli) {
                            gpu = Some(milli / 1000.0);
                        }
                    }
                }
            }
        }
        if gpu.is_none() {
            for p in ["/sys/class/thermal/thermal_zone4/temp", "/sys/class/thermal/thermal_zone3/temp"] {
                if Path::new(p).exists() {
                    if let Ok(milli) = fs::read_to_string(p).unwrap_or_default().trim().parse::<f64>() {
                        if (10000.0..=120000.0).contains(&milli) {
                            gpu = Some(milli / 1000.0);
                            break;
                        }
                    }
                }
            }
        }
        let load = fs::read_to_string("/proc/loadavg")
            .ok()
            .and_then(|s| s.split_whitespace().next()?.parse::<f64>().ok())
            .map(|l| ((l / 16.0) * 100.0).clamp(2.0, 100.0))
            .unwrap_or(10.0);

        let c = cpu.unwrap_or(45.0);
        ThermalReading {
            cpu_temp_c: c,
            gpu_temp_c: gpu.unwrap_or(c),
            cpu_load_pct: load,
        }
    }
}

pub use imp::{
    disable_clevo_ec_keyboard_sleep_timer, get_user_idle_duration, read_latch_keys, read_thermal,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ec_sleep_timer_enqueue_is_nonblocking() {
        let start = Instant::now();
        disable_clevo_ec_keyboard_sleep_timer(false);
        assert!(start.elapsed() < Duration::from_millis(100));
    }
}
