use anyhow::{anyhow, Result};

#[derive(Debug, Clone)]
pub struct HidCapsInfo {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub usage_page: u16,
    pub usage: u16,
    pub feature_len: usize,
    pub output_len: usize,
    pub input_len: usize,
}

/// Matches a Windows HID device interface path against a vendor ID and optional product ID.
pub fn windows_hid_path_matches(path: &str, vid: u16, pid: Option<u16>) -> bool {
    let lower = path.to_ascii_lowercase();
    // Classic USB / 2.4G HID paths look like `hid#vid_2dc8&pid_310b&...`.
    // Bluetooth LE HID paths instead look like
    // `hid#{00001812-...}_dev_vid&<src><vid>_pid&<pid>_rev&...` where `<src>` is a
    // 2-hex-digit vendor-id source (0x12 = Bluetooth SIG, 0x02 = USB-IF, etc.).
    let classic_vid = format!("vid_{vid:04x}");
    let vid_hex = format!("{vid:04x}");
    let classic_matches = lower.contains(&classic_vid)
        && match pid {
            Some(p) => lower.contains(&format!("vid_{vid:04x}&pid_{p:04x}")),
            None => true,
        };
    if classic_matches {
        return true;
    }

    let mut search = lower.as_str();
    while let Some(pos) = search.find("dev_vid&") {
        let after = &search[pos + "dev_vid&".len()..];
        if after.len() >= 6 && after.as_bytes()[..6].iter().all(|b| b.is_ascii_hexdigit()) {
            let vid_slice = &after[2..6];
            if vid_slice == vid_hex {
                let rest = &after[6..];
                let pid_ok = match pid {
                    Some(p) => rest.starts_with(&format!("_pid&{p:04x}")),
                    None => true,
                };
                if pid_ok {
                    return true;
                }
            }
        }
        search = &after[after.len().min(1)..];
    }
    false
}

/// Enumerates HID device paths, pre-filtering by VID/PID on Windows before opening handles.
pub fn enumerate_hid_paths_filtered(vid: u16, pid: Option<u16>) -> Vec<String> {
    let paths = os::enumerate_hid_paths();
    #[cfg(windows)]
    {
        paths
            .into_iter()
            .filter(|p| windows_hid_path_matches(p, vid, pid))
            .collect()
    }
    #[cfg(not(windows))]
    {
        let _ = (vid, pid);
        paths
    }
}

/// Probes HID device descriptors and returns matches for the given Usage Page (and optional Usage).
/// Handles are opened with zero read/write access on Windows so active drivers are not disturbed.
pub fn enumerate_hid_by_usage_page(usage_page: u16, usage: Option<u16>) -> Vec<HidCapsInfo> {
    let mut out = Vec::new();
    for path in os::enumerate_hid_paths() {
        if let Ok(h) = os::open_hid_feature_device(&path) {
            if h.info.usage_page == usage_page && usage.map(|u| h.info.usage == u).unwrap_or(true) {
                out.push(h.info.clone());
            }
        }
    }
    out
}

#[cfg(windows)]
pub mod os {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;
    use windows::core::GUID;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_IO_PENDING, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    };
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE,
        OPEN_EXISTING,
    };
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};

    const GENERIC_READ: u32 = 0x8000_0000;
    const GENERIC_WRITE: u32 = 0x4000_0000;
    const DIGCF_PRESENT: u32 = 0x02;
    const DIGCF_DEVICEINTERFACE: u32 = 0x10;

    #[repr(C)]
    struct SpDeviceInterfaceData {
        cb_size: u32,
        interface_class_guid: GUID,
        flags: u32,
        reserved: usize,
    }

    #[repr(C)]
    struct HiddAttributes {
        size: u32,
        vendor_id: u16,
        product_id: u16,
        version_number: u16,
    }

    #[repr(C)]
    struct HidpCaps {
        usage: u16,
        usage_page: u16,
        input_report_byte_length: u16,
        output_report_byte_length: u16,
        feature_report_byte_length: u16,
        reserved: [u16; 17],
        number_link_collection_nodes: u16,
        number_input_button_caps: u16,
        number_input_value_caps: u16,
        number_input_data_indices: u16,
        number_output_button_caps: u16,
        number_output_value_caps: u16,
        number_output_data_indices: u16,
        number_feature_button_caps: u16,
        number_feature_value_caps: u16,
        number_feature_data_indices: u16,
    }

    #[link(name = "hid")]
    unsafe extern "system" {
        fn HidD_GetHidGuid(hid_guid: *mut GUID);
        fn HidD_GetAttributes(hid_dev_obj: HANDLE, attrs: *mut HiddAttributes) -> u8;
        fn HidD_GetPreparsedData(hid_dev_obj: HANDLE, preparsed_data: *mut *mut c_void) -> u8;
        fn HidD_FreePreparsedData(preparsed_data: *mut c_void) -> u8;
        fn HidD_SetFeature(hid_dev_obj: HANDLE, report_buf: *const u8, buf_len: u32) -> u8;
        fn HidD_SetOutputReport(hid_dev_obj: HANDLE, report_buf: *const u8, buf_len: u32) -> u8;
        fn HidP_GetCaps(preparsed_data: *mut c_void, caps: *mut HidpCaps) -> i32;
    }

    #[link(name = "setupapi")]
    unsafe extern "system" {
        fn SetupDiGetClassDevsW(
            class_guid: *const GUID,
            enumerator: *const u16,
            hwnd_parent: *mut c_void,
            flags: u32,
        ) -> *mut c_void;
        fn SetupDiEnumDeviceInterfaces(
            device_info_set: *mut c_void,
            device_info_data: *const c_void,
            interface_class_guid: *const GUID,
            member_index: u32,
            device_interface_data: *mut SpDeviceInterfaceData,
        ) -> i32;
        fn SetupDiGetDeviceInterfaceDetailW(
            device_info_set: *mut c_void,
            device_interface_data: *const SpDeviceInterfaceData,
            device_interface_detail_data: *mut c_void,
            device_interface_detail_data_size: u32,
            required_size: *mut u32,
            device_info_data: *mut c_void,
        ) -> i32;
        fn SetupDiDestroyDeviceInfoList(device_info_set: *mut c_void) -> i32;
    }

    pub struct HidHandle {
        pub handle: HANDLE,
        pub info: HidCapsInfo,
        overlapped: bool,
    }

    // Win32 HID handles are thread-safe kernel objects protected by caller Mutex.
    unsafe impl Send for HidHandle {}
    unsafe impl Sync for HidHandle {}

    impl Drop for HidHandle {
        fn drop(&mut self) {
            if !self.handle.is_invalid() {
                unsafe {
                    let _ = CloseHandle(self.handle);
                }
                self.handle = INVALID_HANDLE_VALUE;
            }
        }
    }

    impl HidHandle {
        pub fn set_feature(&self, report: &[u8]) -> Result<()> {
            let len = self.info.feature_len.max(report.len());
            let mut buf = vec![0u8; len];
            let copy_len = report.len().min(len);
            buf[..copy_len].copy_from_slice(&report[..copy_len]);
            let mut ok = unsafe { HidD_SetFeature(self.handle, buf.as_ptr(), len as u32) };
            if ok == 0 {
                std::thread::sleep(std::time::Duration::from_millis(2));
                ok = unsafe { HidD_SetFeature(self.handle, buf.as_ptr(), len as u32) };
            }
            if ok == 0 {
                return Err(anyhow!("HidD_SetFeature failed on {}", self.info.path));
            }
            Ok(())
        }

        pub fn set_output_report(&self, report: &[u8]) -> Result<()> {
            let len = self.info.output_len.max(report.len());
            let mut buf = vec![0u8; len];
            let copy_len = report.len().min(len);
            buf[..copy_len].copy_from_slice(&report[..copy_len]);
            let ok = unsafe { HidD_SetOutputReport(self.handle, buf.as_ptr(), len as u32) };
            if ok == 0 {
                return Err(anyhow!("HidD_SetOutputReport failed on {}", self.info.path));
            }
            Ok(())
        }

        pub fn write_file_report(&self, data: &[u8]) -> Result<()> {
            if self.overlapped {
                let ev = unsafe {
                    CreateEventW(None, true, false, None)
                        .map_err(|e| anyhow!("CreateEventW failed: {e}"))?
                };
                let mut ov = OVERLAPPED {
                    hEvent: ev,
                    ..Default::default()
                };
                let mut written = 0u32;
                let res = unsafe { WriteFile(self.handle, Some(data), Some(&mut written), Some(&mut ov)) };
                if let Err(e) = res {
                    let last = unsafe { GetLastError() };
                    if last != ERROR_IO_PENDING {
                        unsafe { let _ = CloseHandle(ev); }
                        return Err(anyhow!("WriteFile HID failed on {}: {e}", self.info.path));
                    }
                    let wait = unsafe { WaitForSingleObject(ev, 250) };
                    if wait != WAIT_OBJECT_0 {
                        unsafe {
                            let _ = CancelIo(self.handle);
                            let _ = CloseHandle(ev);
                        }
                        return Err(anyhow!("WriteFile HID timed out on {}", self.info.path));
                    }
                    let ok = unsafe { GetOverlappedResult(self.handle, &ov, &mut written, false) };
                    unsafe { let _ = CloseHandle(ev); }
                    ok.map_err(|e2| anyhow!("WriteFile GetOverlappedResult failed on {}: {e2}", self.info.path))?;
                    return Ok(());
                }
                unsafe { let _ = CloseHandle(ev); }
                return Ok(());
            }
            let mut written = 0u32;
            unsafe {
                WriteFile(self.handle, Some(data), Some(&mut written), None)
                    .map_err(|e| anyhow!("WriteFile HID failed on {}: {e}", self.info.path))?;
            }
            Ok(())
        }

        pub fn read_report_timeout(&self, buf: &mut [u8], timeout_ms: u32) -> Result<usize> {
            if buf.is_empty() {
                return Ok(0);
            }
            if !self.overlapped {
                let mut read_n = 0u32;
                unsafe {
                    ReadFile(self.handle, Some(buf), Some(&mut read_n), None)
                        .map_err(|e| anyhow!("ReadFile HID failed on {}: {e}", self.info.path))?;
                }
                return Ok(read_n as usize);
            }
            let ev = unsafe {
                CreateEventW(None, true, false, None)
                    .map_err(|e| anyhow!("CreateEventW failed: {e}"))?
            };
            let mut ov = OVERLAPPED {
                hEvent: ev,
                ..Default::default()
            };
            let mut read_n = 0u32;
            let res = unsafe { ReadFile(self.handle, Some(buf), Some(&mut read_n), Some(&mut ov)) };
            if let Err(e) = res {
                let last = unsafe { GetLastError() };
                if last != ERROR_IO_PENDING {
                    unsafe { let _ = CloseHandle(ev); }
                    return Err(anyhow!("ReadFile HID failed on {}: {e}", self.info.path));
                }
                let wait = unsafe { WaitForSingleObject(ev, timeout_ms) };
                if wait != WAIT_OBJECT_0 {
                    unsafe {
                        let _ = CancelIo(self.handle);
                        let _ = GetOverlappedResult(self.handle, &ov, &mut read_n, true);
                        let _ = CloseHandle(ev);
                    }
                    return Ok(0);
                }
                let ok = unsafe { GetOverlappedResult(self.handle, &ov, &mut read_n, false) };
                unsafe { let _ = CloseHandle(ev); }
                ok.map_err(|e2| anyhow!("ReadFile GetOverlappedResult failed on {}: {e2}", self.info.path))?;
                return Ok(read_n as usize);
            }
            unsafe { let _ = CloseHandle(ev); }
            Ok(read_n as usize)
        }
    }

    pub fn enumerate_hid_paths() -> Vec<String> {
        let mut out = Vec::new();
        unsafe {
            let mut guid = GUID::zeroed();
            HidD_GetHidGuid(&mut guid);
            let dev_info = SetupDiGetClassDevsW(&guid, ptr::null(), ptr::null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
            if dev_info.is_null() || dev_info == INVALID_HANDLE_VALUE.0 as *mut c_void {
                return out;
            }

            let mut idx = 0u32;
            loop {
                let mut if_data = SpDeviceInterfaceData {
                    cb_size: std::mem::size_of::<SpDeviceInterfaceData>() as u32,
                    interface_class_guid: GUID::zeroed(),
                    flags: 0,
                    reserved: 0,
                };
                if SetupDiEnumDeviceInterfaces(dev_info, ptr::null(), &guid, idx, &mut if_data) == 0 {
                    break;
                }
                idx += 1;

                let mut req_size = 0u32;
                let _ = SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &if_data,
                    ptr::null_mut(),
                    0,
                    &mut req_size,
                    ptr::null_mut(),
                );
                if req_size <= 4 || req_size > 4096 {
                    continue;
                }
                let mut detail_buf = vec![0u8; req_size as usize];
                // On 64-bit Windows SP_DEVICE_INTERFACE_DETAIL_DATA_W.cbSize is 8 bytes
                let cb_val: u32 = if cfg!(target_pointer_width = "64") { 8 } else { 6 };
                detail_buf[0..4].copy_from_slice(&cb_val.to_le_bytes());

                if SetupDiGetDeviceInterfaceDetailW(
                    dev_info,
                    &if_data,
                    detail_buf.as_mut_ptr() as *mut c_void,
                    req_size,
                    ptr::null_mut(),
                    ptr::null_mut(),
                ) != 0
                {
                    let u16_slice = std::slice::from_raw_parts(
                        detail_buf[4..].as_ptr() as *const u16,
                        (detail_buf.len() - 4) / 2,
                    );
                    let end = u16_slice.iter().position(|&c| c == 0).unwrap_or(u16_slice.len());
                    let path = String::from_utf16_lossy(&u16_slice[..end]);
                    if !path.is_empty() {
                        out.push(path);
                    }
                }
            }
            let _ = SetupDiDestroyDeviceInfoList(dev_info);
        }
        out
    }

    pub fn open_hid_feature_device(path: &str) -> Result<HidHandle> {
        open_hid_with_access(path, 0, false)
    }

    pub fn open_hid_device(path: &str, read_write: bool) -> Result<HidHandle> {
        let access = if read_write {
            GENERIC_READ | GENERIC_WRITE
        } else {
            GENERIC_WRITE
        };
        open_hid_with_access(path, access, false)
    }

    pub fn open_hid_device_overlapped(path: &str) -> Result<HidHandle> {
        open_hid_with_access(path, GENERIC_READ | GENERIC_WRITE, true)
    }

    fn open_hid_with_access(path: &str, access: u32, overlapped: bool) -> Result<HidHandle> {
        let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
        let flags = if overlapped { FILE_FLAG_OVERLAPPED } else { Default::default() };
        let handle = unsafe {
            CreateFileW(
                windows::core::PCWSTR(wide.as_ptr()),
                access,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                flags,
                None,
            )
            .map_err(|e| anyhow!("CreateFileW({path}): {e}"))?
        };

        let mut attrs = HiddAttributes {
            size: std::mem::size_of::<HiddAttributes>() as u32,
            vendor_id: 0,
            product_id: 0,
            version_number: 0,
        };
        unsafe {
            let _ = HidD_GetAttributes(handle, &mut attrs);
        }

        let mut info = HidCapsInfo {
            path: path.to_string(),
            vendor_id: attrs.vendor_id,
            product_id: attrs.product_id,
            usage_page: 0,
            usage: 0,
            feature_len: 0,
            output_len: 0,
            input_len: 0,
        };

        unsafe {
            let mut preparsed = ptr::null_mut();
            if HidD_GetPreparsedData(handle, &mut preparsed) != 0 && !preparsed.is_null() {
                let mut caps: HidpCaps = std::mem::zeroed();
                if HidP_GetCaps(preparsed, &mut caps) >= 0 {
                    info.usage_page = caps.usage_page;
                    info.usage = caps.usage;
                    info.feature_len = caps.feature_report_byte_length as usize;
                    info.output_len = caps.output_report_byte_length as usize;
                    info.input_len = caps.input_report_byte_length as usize;
                }
                let _ = HidD_FreePreparsedData(preparsed);
            }
        }

        Ok(HidHandle { handle, info, overlapped })
    }
}

#[cfg(unix)]
pub mod os {
    use super::*;
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::os::unix::io::AsRawFd;

    const HIDIOCGRAWINFO: libc_ulong = 0x8008_4803;
    const HIDIOCSFEATURE_BASE: libc_ulong = 0xC000_4806;

    #[allow(non_camel_case_types)]
    type libc_ulong = std::os::raw::c_ulong;

    #[repr(C)]
    struct HidrawDevinfo {
        bustype: u32,
        vendor: i16,
        product: i16,
    }

    const POLLIN: i16 = 0x0001;

    #[repr(C)]
    struct PollFd {
        fd: i32,
        events: i16,
        revents: i16,
    }

    unsafe extern "C" {
        fn ioctl(fd: i32, request: libc_ulong, ...) -> i32;
        fn poll(fds: *mut PollFd, nfds: usize, timeout: i32) -> i32;
    }

    pub struct HidHandle {
        file: File,
        pub info: HidCapsInfo,
    }

    impl HidHandle {
        pub fn set_feature(&self, report: &[u8]) -> Result<()> {
            let len = self.info.feature_len.max(report.len());
            let mut buf = vec![0u8; len];
            let copy_len = report.len().min(len);
            buf[..copy_len].copy_from_slice(&report[..copy_len]);
            let req = HIDIOCSFEATURE_BASE | ((len as libc_ulong) << 16);
            let rc = unsafe { ioctl(self.file.as_raw_fd(), req, buf.as_mut_ptr()) };
            if rc < 0 {
                return Err(anyhow!("HIDIOCSFEATURE failed on {}", self.info.path));
            }
            Ok(())
        }

        pub fn set_output_report(&self, report: &[u8]) -> Result<()> {
            self.write_file_report(report)
        }

        pub fn write_file_report(&self, data: &[u8]) -> Result<()> {
            let mut f = &self.file;
            f.write_all(data)?;
            Ok(())
        }

        pub fn read_report_timeout(&self, buf: &mut [u8], timeout_ms: u32) -> Result<usize> {
            use std::io::Read;
            let mut pfd = PollFd {
                fd: self.file.as_raw_fd(),
                events: POLLIN,
                revents: 0,
            };
            let rc = unsafe { poll(&mut pfd, 1, timeout_ms as i32) };
            if rc <= 0 || (pfd.revents & POLLIN) == 0 {
                return Ok(0);
            }
            let mut f = &self.file;
            Ok(f.read(buf)?)
        }
    }

    pub fn enumerate_hid_paths() -> Vec<String> {
        let mut out = Vec::new();
        for i in 0..32 {
            let p = format!("/dev/hidraw{i}");
            if std::path::Path::new(&p).exists() {
                out.push(p);
            }
        }
        out
    }

    pub fn open_hid_feature_device(path: &str) -> Result<HidHandle> {
        open_hid_device(path, true)
    }

    pub fn open_hid_device_overlapped(path: &str) -> Result<HidHandle> {
        open_hid_device(path, true)
    }

    pub fn open_hid_device(path: &str, _read_write: bool) -> Result<HidHandle> {
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let mut raw = HidrawDevinfo {
            bustype: 0,
            vendor: 0,
            product: 0,
        };
        let mut info = HidCapsInfo {
            path: path.to_string(),
            vendor_id: 0,
            product_id: 0,
            usage_page: 0,
            usage: 0,
            feature_len: 0,
            output_len: 0,
            input_len: 0,
        };
        if unsafe { ioctl(file.as_raw_fd(), HIDIOCGRAWINFO, &mut raw) } >= 0 {
            info.vendor_id = raw.vendor as u16;
            info.product_id = raw.product as u16;
        }
        Ok(HidHandle { file, info })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_hid_path_filter_matches_case_insensitively() {
        let p = r"\\?\hid#vid_258A&pid_019D&mi_01&col07#7&1234#";
        assert!(windows_hid_path_matches(p, 0x258a, Some(0x019d)));
        assert!(windows_hid_path_matches(p, 0x258a, None));
        assert!(!windows_hid_path_matches(p, 0x048d, Some(0x8910)));
        assert!(!windows_hid_path_matches(p, 0x258a, Some(0x0150)));

        // Real Windows path for the Ultimate 2 Wireless connected over Bluetooth LE.
        let ble = r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&122dc8_pid&6012_rev&0001_001122334455#9&2c636993&0&0000#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert!(windows_hid_path_matches(ble, 0x2dc8, Some(0x6012)));
        assert!(windows_hid_path_matches(ble, 0x2dc8, None));
        assert!(!windows_hid_path_matches(ble, 0x2dc8, Some(0x310b)));
        assert!(!windows_hid_path_matches(ble, 0x048d, Some(0x6012)));

        // Real Windows path for the Redragon K762 PRO connected over Bluetooth LE (USB-IF source 02).
        let rd_ble = r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02258a_pid&0040_rev&0300_ff24001fd9ea#8&38b40b4e&0&001e#{4d1e55b2-f16f-11cf-88cb-001111000030}";
        assert!(windows_hid_path_matches(rd_ble, 0x258a, Some(0x0040)));
        assert!(windows_hid_path_matches(rd_ble, 0x258a, None));
        assert!(!windows_hid_path_matches(rd_ble, 0x258a, Some(0x019d)));
    }
}
