use anyhow::{anyhow, Result};
use std::path::Path;

pub fn build_windows_task_xml(tray_exe: &Path, work_dir: &Path) -> String {
    let esc = |s: &str| {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    };
    let cmd = esc(&tray_exe.to_string_lossy());
    let dir = esc(&work_dir.to_string_lossy());
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Arcobocconotto RGB Fleet Controller &amp; System Tray (Signed Rust Native)</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>LeastPrivilege</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>true</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>true</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <RestartOnFailure>
      <Interval>PT1M</Interval>
      <Count>3</Count>
    </RestartOnFailure>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{cmd}</Command>
      <WorkingDirectory>{dir}</WorkingDirectory>
    </Exec>
  </Actions>
</Task>
"#
    )
}

pub fn build_linux_daemon_unit(bin_dir: &Path) -> String {
    let exe = bin_dir.join("arcobocconotto").to_string_lossy().replace('\\', "/");
    format!(
        "[Unit]\nDescription=Arcobocconotto RGB Controller API & Hardware Daemon\nAfter=network-online.target\n\n[Service]\nType=simple\nEnvironment=BIND_ADDR=127.0.0.1:8000\nExecStart={exe} server\nRestart=on-failure\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n"
    )
}

pub fn build_linux_tray_unit(bin_dir: &Path) -> String {
    let tray = bin_dir.join("rgb-tray").to_string_lossy().replace('\\', "/");
    format!(
        "[Unit]\nDescription=Arcobocconotto RGB System Tray\nAfter=arcobocconotto.service\nWants=arcobocconotto.service\n\n[Service]\nType=simple\nEnvironment=ARCOBOCCONOTTO_URL=http://127.0.0.1:8000\nExecStart={tray}\nRestart=always\nRestartSec=3\n\n[Install]\nWantedBy=default.target\n"
    )
}

pub fn build_linux_desktop_entry(bin_dir: &Path, icon_path: &Path) -> String {
    let tray = bin_dir.join("rgb-tray").to_string_lossy().replace('\\', "/");
    let icon = icon_path.to_string_lossy().replace('\\', "/");
    format!(
        "[Desktop Entry]\nType=Application\nVersion=1.0\nName=Arcobocconotto RGB Tray\nGenericName=RGB Lighting & Game Profile Controller\nComment=System Tray Controller for Arcobocconotto RGB Fleet, Weather & Per-Game Profiles\nExec={tray}\nTryExec={tray}\nIcon={icon}\nTerminal=false\nCategories=Utility;Settings;HardwareSettings;\nKeywords=rgb;led;keyboard;openrgb;clevo;redragon;lighting;tray;games;arcobocconotto;\nStartupNotify=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::process::Command;
    use std::time::Duration;
    use windows::core::{Interface, PCWSTR};
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
        KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

    fn wide_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn stop_target_processes(names: &[&str]) {
        let my_pid = std::process::id();
        let wanted: Vec<String> = names.iter().map(|n| n.to_lowercase()).collect();
        for _attempt in 0..3 {
            let mut killed_any = false;
            unsafe {
                let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
                    break;
                };
                let mut pe = PROCESSENTRY32W {
                    dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                    ..Default::default()
                };
                if Process32FirstW(snap, &mut pe).is_ok() {
                    loop {
                        if pe.th32ProcessID != my_pid && pe.th32ProcessID != 0 {
                            let end = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                            let exe = String::from_utf16_lossy(&pe.szExeFile[..end]).to_lowercase();
                            if wanted.iter().any(|w| *w == exe) {
                                if let Ok(hp) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pe.th32ProcessID) {
                                    let _ = TerminateProcess(hp, 0);
                                    let _ = WaitForSingleObject(hp, 1500);
                                    let _ = CloseHandle(hp);
                                    killed_any = true;
                                }
                            }
                        }
                        if Process32NextW(snap, &mut pe).is_err() {
                            break;
                        }
                    }
                }
                let _ = CloseHandle(snap);
            }
            if !killed_any {
                break;
            }
            std::thread::sleep(Duration::from_millis(350));
        }
    }

    pub fn set_run_registry_entry(tray_exe: &Path) -> Result<()> {
        let sub = wide_nul("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let name = wide_nul("ArcobocconottoRGB");
        let val_str = format!("\"{}\"", tray_exe.display());
        let val = wide_nul(&val_str);
        unsafe {
            let mut hkey = HKEY::default();
            let status = RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            );
            if status.is_err() {
                return Err(anyhow!("RegCreateKeyExW failed: {:?}", status));
            }
            let bytes = std::slice::from_raw_parts(val.as_ptr() as *const u8, val.len() * 2);
            let s2 = RegSetValueExW(hkey, PCWSTR(name.as_ptr()), Some(0), REG_SZ, Some(bytes));
            let _ = RegCloseKey(hkey);
            if s2.is_err() {
                return Err(anyhow!("RegSetValueExW failed: {:?}", s2));
            }
        }
        Ok(())
    }

    pub fn remove_run_registry_entry() {
        let sub = wide_nul("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let name = wide_nul("ArcobocconottoRGB");
        unsafe {
            let mut hkey = HKEY::default();
            if RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(sub.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
            .is_ok()
            {
                let _ = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
                let _ = RegCloseKey(hkey);
            }
        }
    }

    pub fn register_scheduled_task(tray_exe: &Path, work_dir: &Path) -> Result<()> {
        let xml = build_windows_task_xml(tray_exe, work_dir);
        let mut utf16: Vec<u8> = vec![0xFF, 0xFE]; // UTF-16LE BOM for schtasks XML
        for unit in xml.encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        let xml_path = std::env::temp_dir().join(format!("arco_task_{}.xml", std::process::id()));
        std::fs::write(&xml_path, &utf16)?;

        let out = Command::new("schtasks.exe")
            .args([
                "/Create",
                "/TN",
                "ArcobocconottoRGBTask",
                "/XML",
                &xml_path.to_string_lossy(),
                "/F",
            ])
            .creation_flags(0x0800_0000)
            .output();
        let _ = std::fs::remove_file(&xml_path);

        let out = out?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            let std = String::from_utf8_lossy(&out.stdout);
            return Err(anyhow!("schtasks /Create failed: {std} {err}"));
        }
        Ok(())
    }

    pub fn unregister_scheduled_task() {
        let _ = Command::new("schtasks.exe")
            .args(["/Delete", "/TN", "ArcobocconottoRGBTask", "/F"])
            .creation_flags(0x0800_0000)
            .output();
    }

    fn create_shortcut(lnk_path: &Path, target: &str, args: &str, work_dir: &str, icon: &str, desc: &str) -> Result<()> {
        let lnk_w: Vec<u16> = lnk_path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let target_w = wide_nul(target);
        let args_w = wide_nul(args);
        let dir_w = wide_nul(work_dir);
        let icon_w = wide_nul(icon);
        let desc_w = wide_nul(desc);
        unsafe {
            let hr_init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let res: Result<()> = (|| {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.SetPath(PCWSTR(target_w.as_ptr()))?;
                if !args.is_empty() {
                    link.SetArguments(PCWSTR(args_w.as_ptr()))?;
                }
                if !work_dir.is_empty() {
                    link.SetWorkingDirectory(PCWSTR(dir_w.as_ptr()))?;
                }
                if !icon.is_empty() {
                    link.SetIconLocation(PCWSTR(icon_w.as_ptr()), 0)?;
                }
                link.SetDescription(PCWSTR(desc_w.as_ptr()))?;
                let pf: IPersistFile = link.cast()?;
                pf.Save(PCWSTR(lnk_w.as_ptr()), true)?;
                Ok(())
            })();
            if hr_init.is_ok() {
                CoUninitialize();
            }
            res
        }
    }

    pub fn install_shortcuts(install_dir: &Path, ico_path: &Path) -> Result<()> {
        let appdata = std::env::var_os("APPDATA").ok_or_else(|| anyhow!("APPDATA not set"))?;
        let programs = Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs");
        std::fs::create_dir_all(&programs)?;

        let tray_exe = install_dir.join("rgb-tray.exe");
        let srv_exe = install_dir.join("arcobocconotto.exe");
        let ico = if ico_path.is_file() {
            ico_path.to_string_lossy().to_string()
        } else {
            tray_exe.to_string_lossy().to_string()
        };

        create_shortcut(
            &programs.join("Arcobocconotto RGB Tray.lnk"),
            &tray_exe.to_string_lossy(),
            "",
            &install_dir.to_string_lossy(),
            &ico,
            "Arcobocconotto RGB System Tray",
        )?;

        create_shortcut(
            &programs.join("Arcobocconotto RGB Controller.lnk"),
            "rundll32.exe",
            "url.dll,FileProtocolHandler http://127.0.0.1:8000/",
            &install_dir.to_string_lossy(),
            &ico,
            &format!("Open Arcobocconotto WebUI ({})", srv_exe.display()),
        )?;

        Ok(())
    }

    pub fn remove_shortcuts() {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let programs = Path::new(&appdata).join(r"Microsoft\Windows\Start Menu\Programs");
            let _ = std::fs::remove_file(programs.join("Arcobocconotto RGB Tray.lnk"));
            let _ = std::fs::remove_file(programs.join("Arcobocconotto RGB Controller.lnk"));
        }
    }

    pub fn launch_detached(exe: &Path, work_dir: &Path) -> Result<()> {
        Command::new(exe)
            .current_dir(work_dir)
            .creation_flags(0x0800_0000)
            .spawn()?;
        Ok(())
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::process::Command;

    pub fn stop_target_processes(names: &[&str]) {
        for n in names {
            let _ = Command::new("pkill").args(["-x", n]).output();
        }
        std::thread::sleep(std::time::Duration::from_millis(300));
    }

    pub fn setup_linux_services(install_dir: &Path, ico_path: &Path) -> Result<()> {
        let home = std::env::var("HOME")?;
        let sysd = Path::new(&home).join(".config/systemd/user");
        std::fs::create_dir_all(&sysd)?;
        std::fs::write(sysd.join("arcobocconotto.service"), build_linux_daemon_unit(install_dir))?;
        std::fs::write(sysd.join("rgb-tray.service"), build_linux_tray_unit(install_dir))?;

        let apps = Path::new(&home).join(".local/share/applications");
        std::fs::create_dir_all(&apps)?;
        let auto = Path::new(&home).join(".config/autostart");
        std::fs::create_dir_all(&auto)?;
        let desktop = build_linux_desktop_entry(install_dir, ico_path);
        std::fs::write(apps.join("rgb-tray.desktop"), &desktop)?;
        std::fs::write(auto.join("rgb-tray.desktop"), &desktop)?;

        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).output();
        let _ = Command::new("systemctl").args(["--user", "enable", "--now", "arcobocconotto", "rgb-tray"]).output();
        Ok(())
    }

    pub fn remove_linux_services() {
        let _ = Command::new("systemctl").args(["--user", "disable", "--now", "rgb-tray", "arcobocconotto"]).output();
        if let Ok(home) = std::env::var("HOME") {
            let p = Path::new(&home);
            let _ = std::fs::remove_file(p.join(".config/systemd/user/arcobocconotto.service"));
            let _ = std::fs::remove_file(p.join(".config/systemd/user/rgb-tray.service"));
            let _ = std::fs::remove_file(p.join(".local/share/applications/rgb-tray.desktop"));
            let _ = std::fs::remove_file(p.join(".config/autostart/rgb-tray.desktop"));
        }
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).output();
    }

    pub fn launch_detached(exe: &Path, work_dir: &Path) -> Result<()> {
        Command::new(exe).current_dir(work_dir).spawn()?;
        Ok(())
    }
}

pub use imp::*;
