use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    LazyLock, Mutex,
};
use std::time::Instant;

use arco_hid::{
    consume_controller_button_events, ensure_controller_tracker_started, get_controller_status,
    is_controller_connected, read_copilot_ptt_state,
};

#[derive(Debug, Clone)]
pub struct RippleEvent {
    pub row: f64,
    pub col: f64,
    pub start: Instant,
    pub hue: f64,
}

#[derive(Debug, Clone)]
pub struct ReactiveSnapshot {
    pub now: Instant,
    pub last_press: [[Option<Instant>; 21]; 6],
    pub key_hue: [[f64; 21]; 6],
    pub heat: [[f64; 21]; 6],
    pub ripples: Vec<RippleEvent>,
    pub recent_trail: Vec<(f64, f64, Instant, f64)>,
    pub press_count: u64,
    pub cursor_row: f64,
    pub cursor_col: f64,
    pub last_key_time: Option<Instant>,
    pub last_mouse_click: Option<(Instant, f64)>,
    pub keys_per_sec: f64,
    pub shift_held: bool,
    pub shift_side: i8,
    pub caps_lock: bool,
}

static EVDEV_KEY_MAP: LazyLock<HashMap<u16, (usize, Vec<usize>)>> = LazyLock::new(|| {
    HashMap::from([
        // Row 0
        (1, (0, vec![0])), (59, (0, vec![1])), (60, (0, vec![2])), (61, (0, vec![3])),
        (62, (0, vec![4])), (63, (0, vec![5])), (64, (0, vec![6])), (65, (0, vec![7])),
        (66, (0, vec![8])), (67, (0, vec![9])), (68, (0, vec![10])), (87, (0, vec![11])),
        (88, (0, vec![12])), (99, (0, vec![13])), (70, (0, vec![13])), (110, (0, vec![14])),
        (111, (0, vec![15])), (102, (0, vec![16])), (107, (0, vec![17])), (104, (0, vec![18])),
        (109, (0, vec![19])),
        // Row 1
        (41, (1, vec![0])), (2, (1, vec![1])), (3, (1, vec![2])), (4, (1, vec![3])),
        (5, (1, vec![4])), (6, (1, vec![5])), (7, (1, vec![6])), (8, (1, vec![7])),
        (9, (1, vec![8])), (10, (1, vec![9])), (11, (1, vec![10])), (12, (1, vec![11])),
        (13, (1, vec![12, 13])), (14, (1, vec![14, 15])), (69, (1, vec![16])),
        (98, (1, vec![17])), (55, (1, vec![18])), (74, (1, vec![19])),
        // Row 2
        (15, (2, vec![0, 1])), (16, (2, vec![2])), (17, (2, vec![3])), (18, (2, vec![4])),
        (19, (2, vec![5])), (20, (2, vec![6])), (21, (2, vec![7])), (22, (2, vec![8])),
        (23, (2, vec![9])), (24, (2, vec![10])), (25, (2, vec![11])), (26, (2, vec![12])),
        (27, (2, vec![13])), (43, (2, vec![14, 15])), (71, (2, vec![16])), (72, (2, vec![17])),
        (73, (2, vec![18])), (78, (2, vec![19])),
        // Row 3
        (58, (3, vec![0, 1])), (30, (3, vec![2])), (31, (3, vec![3])), (32, (3, vec![4])),
        (33, (3, vec![5])), (34, (3, vec![6])), (35, (3, vec![7])), (36, (3, vec![8])),
        (37, (3, vec![9])), (38, (3, vec![10])), (39, (3, vec![11])), (40, (3, vec![12])),
        (28, (3, vec![13, 14, 15])), (75, (3, vec![16])), (76, (3, vec![17])), (77, (3, vec![18])),
        // Row 4
        (42, (4, vec![0, 1, 2])), (86, (4, vec![2])), (44, (4, vec![3])), (45, (4, vec![4])),
        (46, (4, vec![5])), (47, (4, vec![6])), (48, (4, vec![7])), (49, (4, vec![8])),
        (50, (4, vec![9])), (51, (4, vec![10])), (52, (4, vec![11])), (53, (4, vec![12])),
        (54, (4, vec![13, 14])), (103, (4, vec![15])), (79, (4, vec![16])), (80, (4, vec![17])),
        (81, (4, vec![18])), (96, (4, vec![19])),
        // Row 5
        (29, (5, vec![0, 1])), (125, (5, vec![3])), (56, (5, vec![4])),
        (57, (5, vec![5, 6, 7, 8, 9])), (100, (5, vec![10])), (127, (5, vec![11])),
        (193, (5, vec![11])), (194, (5, vec![11])), (583, (5, vec![11])),
        (97, (5, vec![12, 13])), (105, (5, vec![14])), (108, (5, vec![15])),
        (106, (5, vec![16])), (82, (5, vec![17])), (83, (5, vec![18])),
    ])
});

struct KeyTrackerInner {
    last_press: [[Option<Instant>; 21]; 6],
    key_hue: [[f64; 21]; 6],
    heat: [[f64; 21]; 6],
    heat_updated: Instant,
    ripples: Vec<RippleEvent>,
    recent_trail: Vec<(f64, f64, Instant, f64)>,
    press_count: u64,
    cursor_row: f64,
    cursor_col: f64,
    target_row: f64,
    target_col: f64,
    last_key_time: Option<Instant>,
    last_mouse_click: Option<(Instant, f64)>,
    hue_counter: f64,
    recent_times: Vec<Instant>,
}

impl KeyTrackerInner {
    fn new() -> Self {
        Self {
            last_press: [[None; 21]; 6],
            key_hue: [[0.0; 21]; 6],
            heat: [[0.0; 21]; 6],
            heat_updated: Instant::now(),
            ripples: Vec::new(),
            recent_trail: Vec::new(),
            press_count: 0,
            cursor_row: 2.5,
            cursor_col: 9.5,
            target_row: 2.5,
            target_col: 9.5,
            last_key_time: None,
            last_mouse_click: None,
            hue_counter: 0.0,
            recent_times: Vec::new(),
        }
    }

    fn record_key_press(&mut self, code: u16, is_initial_press: bool, now: Instant) {
        let Some((row, cols)) = EVDEV_KEY_MAP.get(&code) else {
            return;
        };
        if *row >= 6 || cols.is_empty() {
            return;
        }
        self.hue_counter = (self.hue_counter + 0.067) % 1.0;
        let hue = self.hue_counter;
        let mut col_sum = 0.0f64;
        for &col in cols {
            if col < 21 {
                self.last_press[*row][col] = Some(now);
                self.key_hue[*row][col] = hue;
                let boost = if is_initial_press { 0.34 } else { 0.14 };
                self.heat[*row][col] = (self.heat[*row][col] + boost).min(1.0);
                col_sum += col as f64;
            }
        }
        let avg_col = col_sum / cols.len() as f64;
        self.target_row = *row as f64;
        self.target_col = avg_col;
        self.last_key_time = Some(now);
        if is_initial_press {
            self.recent_times.push(now);
            self.press_count = self.press_count.wrapping_add(1);
            self.recent_trail.push((*row as f64, avg_col, now, hue));
            if self.recent_trail.len() > 16 {
                let drop = self.recent_trail.len() - 16;
                self.recent_trail.drain(..drop);
            }
            self.ripples.push(RippleEvent {
                row: *row as f64,
                col: avg_col,
                start: now,
                hue,
            });
            if self.ripples.len() > 24 {
                let drop = self.ripples.len() - 24;
                self.ripples.drain(..drop);
            }
        }
    }

    fn record_controller_press(&mut self, row: f64, col: f64, hue: f64, is_initial_press: bool, now: Instant) {
        let r_clamp = row.clamp(0.0, 5.0);
        let c_clamp = col.clamp(0.0, 20.0);
        let ri = r_clamp.round() as usize;
        let ci = c_clamp.round() as usize;
        self.last_press[ri][ci] = Some(now);
        self.key_hue[ri][ci] = hue;
        let boost = if is_initial_press { 0.36 } else { 0.12 };
        self.heat[ri][ci] = (self.heat[ri][ci] + boost).min(1.0);
        self.target_row = r_clamp;
        self.target_col = c_clamp;
        self.last_key_time = Some(now);
        if is_initial_press {
            self.recent_times.push(now);
            self.press_count = self.press_count.wrapping_add(1);
            self.recent_trail.push((r_clamp, c_clamp, now, hue));
            if self.recent_trail.len() > 16 {
                let drop = self.recent_trail.len() - 16;
                self.recent_trail.drain(..drop);
            }
            self.ripples.push(RippleEvent {
                row: r_clamp,
                col: c_clamp,
                start: now,
                hue,
            });
            if self.ripples.len() > 24 {
                let drop = self.ripples.len() - 24;
                self.ripples.drain(..drop);
            }
        }
    }

    fn record_mouse_click(&mut self, button_id: u16, is_initial_press: bool, now: Instant) {
        let (row, col, hue) = match button_id {
            0x01 | 272 => (2.5, 19.0, 0.52), // Left click: Cyan
            0x02 | 273 => (1.5, 19.5, 0.88), // Right click: Magenta
            0x04 | 274 => (2.5, 10.0, 0.14), // Middle click: Gold
            0x05 | 275 => (3.5, 18.5, 0.33), // XButton1 / Side: Emerald
            0x06 | 276 => (0.5, 18.5, 0.04), // XButton2 / Extra: Orange-Red
            _ => return,
        };
        self.record_controller_press(row, col, hue, is_initial_press, now);
        self.last_mouse_click = Some((now, hue));
    }

    fn snapshot(&mut self) -> ReactiveSnapshot {
        let now = Instant::now();
        let dt = now.duration_since(self.heat_updated).as_secs_f64();
        if dt > 0.0 {
            let decay = (-dt / 5.5).exp();
            for row in &mut self.heat {
                for cell in row.iter_mut() {
                    *cell *= decay;
                    if *cell < 0.01 {
                        *cell = 0.0;
                    }
                }
            }
            let lerp = (dt * 18.0).min(1.0);
            self.cursor_row += (self.target_row - self.cursor_row) * lerp;
            self.cursor_col += (self.target_col - self.cursor_col) * lerp;
            self.heat_updated = now;
        }
        self.ripples.retain(|rp| now.duration_since(rp.start).as_secs_f64() < 1.8);
        self.recent_trail.retain(|(_, _, ts, _)| now.duration_since(*ts).as_secs_f64() < 3.5);
        self.recent_times.retain(|t| now.duration_since(*t).as_secs_f64() < 4.0);
        let (shift_held, shift_side, caps_lock) = crate::modifiers::read_modifier_keys();
        ReactiveSnapshot {
            now,
            last_press: self.last_press,
            key_hue: self.key_hue,
            heat: self.heat,
            ripples: self.ripples.clone(),
            recent_trail: self.recent_trail.clone(),
            press_count: self.press_count,
            cursor_row: self.cursor_row,
            cursor_col: self.cursor_col,
            last_key_time: self.last_key_time,
            last_mouse_click: self.last_mouse_click,
            keys_per_sec: self.recent_times.len() as f64 / 4.0,
            shift_held,
            shift_side,
            caps_lock,
        }
    }
}

static TRACKER_STARTED: AtomicBool = AtomicBool::new(false);
static KEY_TRACKER: LazyLock<Mutex<KeyTrackerInner>> =
    LazyLock::new(|| Mutex::new(KeyTrackerInner::new()));

pub fn snapshot_reactive_keys() -> ReactiveSnapshot {
    KEY_TRACKER.lock().unwrap().snapshot()
}

pub fn record_controller_key_event(row: f64, col: f64, hue: f64, is_initial_press: bool) {
    KEY_TRACKER
        .lock()
        .unwrap()
        .record_controller_press(row, col, hue, is_initial_press, Instant::now());
}

pub fn ensure_key_tracker_started() {
    if TRACKER_STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    ensure_controller_tracker_started();
    std::thread::Builder::new()
        .name("arco-key-tracker".to_string())
        .spawn(run_platform_key_loop)
        .ok();
}

pub fn ps2_scancode_to_evdev(make_code: u16, is_e0: bool, vkey: u16) -> Option<u16> {
    if vkey == 0x86 {
        return Some(193);
    }
    if is_e0 {
        return match make_code {
            0x1C => Some(96),
            0x1D => Some(97),
            0x35 => Some(98),
            0x37 => Some(99),
            0x38 => Some(100),
            0x47 => Some(102),
            0x48 => Some(103),
            0x49 => Some(104),
            0x4B => Some(105),
            0x4D => Some(106),
            0x4F => Some(107),
            0x50 => Some(108),
            0x51 => Some(109),
            0x52 => Some(110),
            0x53 => Some(111),
            0x5B => Some(125),
            0x5C | 0x5D => Some(127),
            _ => None,
        };
    }
    if (1..=88).contains(&make_code) && EVDEV_KEY_MAP.contains_key(&make_code) {
        Some(make_code)
    } else {
        None
    }
}

pub fn raw_mouse_flags_to_buttons(flags: u16) -> Vec<u16> {
    let mut out = Vec::new();
    if (flags & 0x0001) != 0 { out.push(0x01); }
    if (flags & 0x0004) != 0 { out.push(0x02); }
    if (flags & 0x0010) != 0 { out.push(0x04); }
    if (flags & 0x0040) != 0 { out.push(0x05); }
    if (flags & 0x0100) != 0 { out.push(0x06); }
    out
}

#[cfg(windows)]
static RAW_KEY_DOWN: LazyLock<Mutex<HashMap<u16, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

#[cfg(windows)]
unsafe extern "system" fn raw_input_wndproc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use core::ffi::c_void;
    use windows::Win32::UI::Input::{
        GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTHEADER, RID_INPUT, RIM_TYPEKEYBOARD,
        RIM_TYPEMOUSE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, RI_KEY_BREAK, RI_KEY_E0, WM_INPUT,
    };

    if msg == WM_INPUT {
        let mut sz = 0u32;
        let hraw = HRAWINPUT(lparam.0 as *mut c_void);
        let hdr_sz = std::mem::size_of::<RAWINPUTHEADER>() as u32;
        let _ = unsafe { GetRawInputData(hraw, RID_INPUT, None, &mut sz, hdr_sz) };
        if sz > 0 && sz <= 4096 {
            let mut buf = vec![0u8; sz as usize];
            let got = unsafe {
                GetRawInputData(
                    hraw,
                    RID_INPUT,
                    Some(buf.as_mut_ptr() as *mut c_void),
                    &mut sz,
                    hdr_sz,
                )
            };
            if got != u32::MAX && (got as usize) >= std::mem::size_of::<RAWINPUTHEADER>() {
                let raw = unsafe { &*(buf.as_ptr() as *const RAWINPUT) };
                let now = Instant::now();
                if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
                    let kb = unsafe { raw.data.keyboard };
                    let flags = kb.Flags as u32;
                    let is_e0 = (flags & RI_KEY_E0) != 0;
                    let is_break = (flags & RI_KEY_BREAK) != 0;
                    if let Some(evdev) = ps2_scancode_to_evdev(kb.MakeCode, is_e0, kb.VKey) {
                        let mut down = RAW_KEY_DOWN.lock().unwrap();
                        if is_break {
                            down.remove(&evdev);
                        } else if let Some(prev) = down.get(&evdev).copied() {
                            if now.duration_since(prev).as_millis() >= 120 {
                                down.insert(evdev, now);
                                KEY_TRACKER.lock().unwrap().record_key_press(evdev, false, now);
                            }
                        } else {
                            down.insert(evdev, now);
                            KEY_TRACKER.lock().unwrap().record_key_press(evdev, true, now);
                        }
                    }
                } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
                    let btn_flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags };
                    let btns = raw_mouse_flags_to_buttons(btn_flags);
                    if !btns.is_empty() {
                        let mut kt = KEY_TRACKER.lock().unwrap();
                        for b in btns {
                            kt.record_mouse_click(b, true, now);
                        }
                    }
                }
            }
        }
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn run_platform_key_loop() {
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows::Win32::UI::Input::{
            RegisterRawInputDevices, RAWINPUTDEVICE, RIDEV_INPUTSINK,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DispatchMessageW, MsgWaitForMultipleObjectsEx, PeekMessageW,
            RegisterClassW, TranslateMessage, HWND_MESSAGE, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE,
            QS_ALLINPUT, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
        };

        let class_name: Vec<u16> = "ArcoRawInputSink\0".encode_utf16().collect();
        let hinst = unsafe { GetModuleHandleW(None) }.ok();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(raw_input_wndproc),
            hInstance: hinst.unwrap_or_default().into(),
            lpszClassName: PCWSTR(class_name.as_ptr()),
            ..Default::default()
        };
        unsafe { let _ = RegisterClassW(&wc); }
        let hwnd = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                PCWSTR(class_name.as_ptr()),
                PCWSTR(class_name.as_ptr()),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                hinst.map(|h| h.into()),
                None,
            )
        }
        .ok();

        if let Some(hw) = hwnd {
            let devices = [
                RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x06, // Keyboard
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hw,
                },
                RAWINPUTDEVICE {
                    usUsagePage: 0x01,
                    usUsage: 0x02, // Mouse
                    dwFlags: RIDEV_INPUTSINK,
                    hwndTarget: hw,
                },
            ];
            let _ = unsafe {
                RegisterRawInputDevices(&devices, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
            };
        }

        let mut was_short_active = false;
        let mut was_launch_active = false;
        let mut was_copilot_held = false;
        let mut last_ctl_seq = 0u64;
        let mut last_stick_pulse = Instant::now();

        loop {
            let ctl_connected = is_controller_connected();
            let wait_ms = if ctl_connected { 60 } else { 250 };
            unsafe {
                let _ = MsgWaitForMultipleObjectsEx(None, wait_ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            let now = Instant::now();
            {
                let mut kt = KEY_TRACKER.lock().unwrap();
                let ptt = read_copilot_ptt_state();
                if ptt.held && !was_copilot_held {
                    was_copilot_held = true;
                    kt.record_key_press(193, true, now);
                } else if !ptt.held {
                    was_copilot_held = false;
                }
                if ptt.short_press_active && !was_short_active {
                    was_short_active = true;
                    kt.record_key_press(193, true, now);
                } else if !ptt.short_press_active {
                    was_short_active = false;
                }
                if ptt.launch_active && !was_launch_active {
                    was_launch_active = true;
                    kt.record_key_press(193, true, now);
                } else if !ptt.launch_active {
                    was_launch_active = false;
                }
            }

            if ctl_connected {
                let (ctl_events, next_seq) = consume_controller_button_events(last_ctl_seq);
                last_ctl_seq = next_seq;
                if !ctl_events.is_empty() {
                    let mut kt = KEY_TRACKER.lock().unwrap();
                    for ev in ctl_events {
                        kt.record_controller_press(ev.row, ev.col, ev.hue, true, Instant::now());
                    }
                }

                if now.duration_since(last_stick_pulse).as_millis() >= 110 {
                    last_stick_pulse = now;
                    let ctl_st = get_controller_status();
                    let mode = ctl_st.config.influence_mode.as_str();
                    if mode != "off" && mode != "wake_only" {
                        let l_mag = ctl_st.input.left_stick_x.hypot(ctl_st.input.left_stick_y);
                        let r_mag = ctl_st.input.right_stick_x.hypot(ctl_st.input.right_stick_y);
                        if l_mag > 0.35 || r_mag > 0.35 {
                            let mut kt = KEY_TRACKER.lock().unwrap();
                            if l_mag > 0.35 {
                                let r = (3.0 - ctl_st.input.left_stick_y * 2.2).clamp(0.0, 5.0);
                                let c = (4.5 + ctl_st.input.left_stick_x * 4.2).clamp(0.0, 10.0);
                                kt.record_controller_press(r, c, 0.50, false, now);
                            }
                            if r_mag > 0.35 {
                                let r = (3.0 - ctl_st.input.right_stick_y * 2.2).clamp(0.0, 5.0);
                                let c = (15.0 + ctl_st.input.right_stick_x * 4.5).clamp(10.0, 20.0);
                                kt.record_controller_press(r, c, 0.84, false, now);
                            }
                        }
                    }
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        use std::collections::HashSet;
        use std::fs::{self, OpenOptions};
        use std::io::Read;
        use std::os::unix::fs::OpenOptionsExt;

        let mut opened: HashMap<String, std::fs::File> = HashMap::new();
        let mut last_scan = Instant::now() - std::time::Duration::from_secs(10);
        let mut last_ctl_seq = 0u64;
        loop {
            let now = Instant::now();
            if now.duration_since(last_scan).as_secs() >= 4 {
                last_scan = now;
                if let Ok(entries) = fs::read_dir("/sys/class/input") {
                    let mut found = HashSet::new();
                    for ent in entries.flatten() {
                        let name = ent.file_name().to_string_lossy().to_string();
                        if !name.starts_with("event") { continue; }
                        let dev_name_path = ent.path().join("device/name");
                        if let Ok(dev_name) = fs::read_to_string(&dev_name_path) {
                            let low = dev_name.to_lowercase();
                            if low.contains("keyboard")
                                || low.contains("kbd")
                                || low.contains("at translated")
                                || low.contains("mouse")
                                || low.contains("pointer")
                                || low.contains("razer")
                                || low.contains("basilisk")
                            {
                                let p = format!("/dev/input/{}", name);
                                found.insert(p.clone());
                                if !opened.contains_key(&p) {
                                    if let Ok(f) = OpenOptions::new().read(true).custom_flags(0o4000).open(&p) {
                                        opened.insert(p, f);
                                    }
                                }
                            }
                        }
                    }
                    opened.retain(|k, _| found.contains(k));
                }
            }
            let mut buf = [0u8; 24 * 16];
            for f in opened.values_mut() {
                if let Ok(n) = f.read(&mut buf) {
                    let mut i = 0;
                    while i + 24 <= n {
                        let ev_type = u16::from_le_bytes([buf[i + 16], buf[i + 17]]);
                        let code = u16::from_le_bytes([buf[i + 18], buf[i + 19]]);
                        let val = i32::from_le_bytes([buf[i + 20], buf[i + 21], buf[i + 22], buf[i + 23]]);
                        if ev_type == 1 && (code == 42 || code == 54) {
                            crate::modifiers::set_unix_shift_key(code == 54, val != 0);
                        }
                        if ev_type == 1 && val == 1 && (272..=276).contains(&code) {
                            KEY_TRACKER.lock().unwrap().record_mouse_click(code, true, Instant::now());
                        } else if ev_type == 1 && (val == 1 || val == 2) {
                            KEY_TRACKER.lock().unwrap().record_key_press(code, val == 1, Instant::now());
                        }
                        i += 24;
                    }
                }
            }
            let (ctl_events, next_seq) = consume_controller_button_events(last_ctl_seq);
            last_ctl_seq = next_seq;
            if !ctl_events.is_empty() {
                let mut kt = KEY_TRACKER.lock().unwrap();
                for ev in ctl_events {
                    kt.record_controller_press(ev.row, ev.col, ev.hue, true, Instant::now());
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mouse_click_records_ripple_and_flash_state() {
        let mut kt = KeyTrackerInner::new();
        let now = Instant::now();
        kt.record_mouse_click(0x01, true, now);
        assert_eq!(kt.ripples.len(), 1);
        assert!((kt.ripples[0].row - 2.5).abs() < 1e-6);
        assert!((kt.ripples[0].col - 19.0).abs() < 1e-6);
        let (ts, hue) = kt.last_mouse_click.expect("last_mouse_click set");
        assert_eq!(ts, now);
        assert!((hue - 0.52).abs() < 1e-6);
    }

    #[test]
    fn ps2_scancode_and_mouse_flags_map_cleanly() {
        assert_eq!(ps2_scancode_to_evdev(1, false, 0x1B), Some(1));
        assert_eq!(ps2_scancode_to_evdev(30, false, b'A' as u16), Some(30));
        assert_eq!(ps2_scancode_to_evdev(57, false, 0x20), Some(57));
        assert_eq!(ps2_scancode_to_evdev(0x48, true, 0x26), Some(103));
        assert_eq!(ps2_scancode_to_evdev(0x50, true, 0x28), Some(108));
        assert_eq!(ps2_scancode_to_evdev(0x6E, false, 0x86), Some(193));
        assert_eq!(ps2_scancode_to_evdev(0xFF, false, 0), None);
        assert_eq!(raw_mouse_flags_to_buttons(0x0001 | 0x0010), vec![0x01, 0x04]);
    }
}
