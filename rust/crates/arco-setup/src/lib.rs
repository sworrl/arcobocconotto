pub mod platform;

use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use arco_cli::{call_api, load_cli_config};
use arco_core::{config_dir, AuthManager};

static ICON_ICO: &[u8] = include_bytes!("../../../../pkg/tray/icon.ico");

#[cfg(all(arco_has_bundle, windows))]
const BUNDLED_BINS: &[(&str, &[u8])] = &[
    ("arcobocconotto.exe", include_bytes!("../assets/arcobocconotto.exe")),
    ("rgb-tray.exe", include_bytes!("../assets/rgb-tray.exe")),
    ("rgbctl.exe", include_bytes!("../assets/rgbctl.exe")),
    ("redragon-bridge.exe", include_bytes!("../assets/redragon-bridge.exe")),
];

#[cfg(all(arco_has_bundle, not(windows)))]
const BUNDLED_BINS: &[(&str, &[u8])] = &[
    ("arcobocconotto", include_bytes!("../assets/arcobocconotto")),
    ("rgb-tray", include_bytes!("../assets/rgb-tray")),
    ("rgbctl", include_bytes!("../assets/rgbctl")),
    ("redragon-bridge", include_bytes!("../assets/redragon-bridge")),
];

#[cfg(not(arco_has_bundle))]
const BUNDLED_BINS: &[(&str, &[u8])] = &[];

#[derive(Parser, Debug)]
#[command(name = "arcobocconotto-setup", version, about = "Arcobocconotto RGB v3 Installer & Updater")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Option<SetupCmd>,
}

#[derive(Subcommand, Debug)]
pub enum SetupCmd {
    /// Install or upgrade binaries, task/service registration, shortcuts, and start Arcobocconotto
    Install {
        /// Destination install directory (defaults to %LOCALAPPDATA%\Arcobocconotto or ~/.local/bin)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Optional external folder containing pre-built binaries (used if not bundled)
        #[arg(long)]
        from_dir: Option<PathBuf>,
        /// Optional WebUI admin username to create/update
        #[arg(long)]
        user: Option<String>,
        /// Optional WebUI password for --user
        #[arg(long)]
        password: Option<String>,
        /// Do not start daemon/tray after installing
        #[arg(long)]
        no_start: bool,
        /// Non-interactive mode (no prompt)
        #[arg(short, long)]
        quiet: bool,
    },
    /// Stop running services and remove autostart/shortcuts
    Uninstall {
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Also delete configuration & credentials folder
        #[arg(long)]
        purge: bool,
    },
    /// Inspect installed binaries and live API health
    Status {
        #[arg(long)]
        dir: Option<PathBuf>,
    },
}

pub fn default_install_dir() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(la) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(la).join("Arcobocconotto");
        }
        PathBuf::from(r"C:\Arcobocconotto")
    }
    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(".local/bin");
        }
        PathBuf::from("/usr/local/bin")
    }
}

pub fn binary_names() -> [&'static str; 4] {
    #[cfg(windows)]
    {
        ["arcobocconotto.exe", "rgb-tray.exe", "rgbctl.exe", "redragon-bridge.exe"]
    }
    #[cfg(not(windows))]
    {
        ["arcobocconotto", "rgb-tray", "rgbctl", "redragon-bridge"]
    }
}

pub fn write_atomic_binary(dest: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension("tmp");
    fs::write(&tmp, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o755))?;
    }
    // Retry rename briefly in case AV / file indexer holds a transient read lock
    let mut last_err = None;
    for _ in 0..8 {
        match fs::rename(&tmp, dest) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(anyhow!("failed to replace {}: {:?}", dest.display(), last_err))
}

pub fn ensure_config_defaults(cfg_root: &Path, user: Option<&str>, password: Option<&str>) -> Result<()> {
    fs::create_dir_all(cfg_root)?;
    let secrets_path = cfg_root.join("secrets.json");
    let auth = AuthManager::load_or_create(&secrets_path)?;
    if let (Some(u), Some(p)) = (user, password) {
        if !u.trim().is_empty() && !p.is_empty() {
            auth.set_user_password(u.trim(), p)?;
            println!("[setup] Configured Argon2id WebUI account '{}'", u.trim());
        }
    }
    let cfg_path = cfg_root.join("config.json");
    if !cfg_path.exists() {
        let initial = serde_json::json!({
            "base_url": "http://127.0.0.1:8000",
            "key_id": "local-cli"
        });
        fs::write(&cfg_path, serde_json::to_string_pretty(&initial)?)?;
    }
    Ok(())
}

pub fn run_setup(cli: Cli) -> Result<()> {
    let interactive = cli.command.is_none();
    let cmd = cli.command.unwrap_or(SetupCmd::Install {
        dir: None,
        from_dir: None,
        user: None,
        password: None,
        no_start: false,
        quiet: false,
    });

    match cmd {
        SetupCmd::Install {
            dir,
            from_dir,
            user,
            password,
            no_start,
            quiet,
        } => {
            let install_dir = dir.unwrap_or_else(default_install_dir);
            println!("=== Arcobocconotto RGB v3 Setup ===");
            println!("[1/5] Stopping running Arcobocconotto processes (if any)...");
            #[cfg(windows)]
            platform::stop_target_processes(&["rgb-tray.exe", "arcobocconotto.exe", "redragon-bridge.exe"]);
            #[cfg(not(windows))]
            platform::stop_target_processes(&["rgb-tray", "arcobocconotto", "redragon-bridge"]);

            println!("[2/5] Installing binaries into {}...", install_dir.display());
            fs::create_dir_all(&install_dir)?;

            if !BUNDLED_BINS.is_empty() && from_dir.is_none() {
                for (name, bytes) in BUNDLED_BINS {
                    let dst = install_dir.join(name);
                    write_atomic_binary(&dst, bytes)?;
                    let sum = hex::encode(Sha256::digest(bytes));
                    println!("      Installed {name} ({} KB, sha256: {}..)", bytes.len() / 1024, &sum[..12]);
                }
            } else {
                let src_dir = from_dir
                    .or_else(|| std::env::current_exe().ok().and_then(|p| p.parent().map(|x| x.to_path_buf())))
                    .ok_or_else(|| anyhow!("unable to locate source binaries (pass --from-dir)"))?;
                for name in binary_names() {
                    let src = src_dir.join(name);
                    if !src.is_file() {
                        return Err(anyhow!("missing binary {}", src.display()));
                    }
                    let bytes = fs::read(&src)?;
                    let dst = install_dir.join(name);
                    if src != dst {
                        write_atomic_binary(&dst, &bytes)?;
                    }
                    println!("      Installed {name} from {}", src_dir.display());
                }
            }

            let ico_path = install_dir.join("arcobocconotto.ico");
            write_atomic_binary(&ico_path, ICON_ICO)?;

            #[cfg(windows)]
            {
                // Clean stale old Go upgrade staging files if present
                for stale in ["arcobocconotto_new.exe", "rgb-tray_new.exe", "rgbctl_new.exe"] {
                    let _ = fs::remove_file(install_dir.join(stale));
                }
                // Also copy rgbctl.exe into %USERPROFILE%\.local\bin for terminal PATH convenience
                if let Some(home) = std::env::var_os("USERPROFILE") {
                    let local_bin = Path::new(&home).join(r".local\bin");
                    let _ = fs::create_dir_all(&local_bin);
                    if let Ok(bytes) = fs::read(install_dir.join("rgbctl.exe")) {
                        let _ = write_atomic_binary(&local_bin.join("rgbctl.exe"), &bytes);
                    }
                }
            }

            println!("[3/5] Preserving & initializing config in {}...", config_dir().display());
            ensure_config_defaults(&config_dir(), user.as_deref(), password.as_deref())?;

            println!("[4/5] Configuring logon startup & shortcuts...");
            #[cfg(windows)]
            {
                let tray_exe = install_dir.join("rgb-tray.exe");
                platform::set_run_registry_entry(&tray_exe)?;
                if let Err(e) = platform::register_scheduled_task(&tray_exe, &install_dir) {
                    eprintln!("      Note: Scheduled task update skipped (Run key startup configured): {e}");
                }
                platform::install_shortcuts(&install_dir, &ico_path)?;
            }
            #[cfg(not(windows))]
            {
                platform::setup_linux_services(&install_dir, &ico_path)?;
            }

            if !no_start {
                println!("[5/5] Launching Arcobocconotto daemon & system tray...");
                #[cfg(windows)]
                {
                    let tray_exe = install_dir.join("rgb-tray.exe");
                    platform::launch_detached(&tray_exe, &install_dir)?;
                }
                let start = Instant::now();
                let mut up = false;
                while start.elapsed() < Duration::from_secs(12) {
                    if TcpStream::connect_timeout(
                        &"127.0.0.1:8000".parse::<SocketAddr>().unwrap(),
                        Duration::from_millis(250),
                    )
                    .is_ok()
                    {
                        up = true;
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(300));
                }
                if up {
                    println!("      WebUI & API live at http://127.0.0.1:8000/");
                } else {
                    println!("      Started; API warming up at http://127.0.0.1:8000/");
                }
            } else {
                println!("[5/5] Skipped service launch (--no-start).");
            }

            println!("\nInstall complete.");
            if interactive && !quiet {
                print!("Press Enter to exit...");
                let _ = io::stdout().flush();
                let mut line = String::new();
                let _ = io::stdin().read_line(&mut line);
            }
        }
        SetupCmd::Uninstall { dir, purge } => {
            let install_dir = dir.unwrap_or_else(default_install_dir);
            println!("=== Arcobocconotto RGB Uninstall ===");
            #[cfg(windows)]
            {
                platform::stop_target_processes(&["rgb-tray.exe", "arcobocconotto.exe", "redragon-bridge.exe"]);
                platform::unregister_scheduled_task();
                platform::remove_run_registry_entry();
                platform::remove_shortcuts();
            }
            #[cfg(not(windows))]
            {
                platform::remove_linux_services();
                platform::stop_target_processes(&["rgb-tray", "arcobocconotto", "redragon-bridge"]);
            }
            for name in binary_names() {
                let _ = fs::remove_file(install_dir.join(name));
            }
            let _ = fs::remove_file(install_dir.join("arcobocconotto.ico"));
            if purge {
                let _ = fs::remove_dir_all(config_dir());
                println!("Purged config dir: {}", config_dir().display());
            }
            println!("Uninstall complete.");
        }
        SetupCmd::Status { dir } => {
            let install_dir = dir.unwrap_or_else(default_install_dir);
            println!("Install dir: {}", install_dir.display());
            for name in binary_names() {
                let p = install_dir.join(name);
                if let Ok(bytes) = fs::read(&p) {
                    let sum = hex::encode(Sha256::digest(&bytes));
                    println!("  [OK] {name:<22} {:>7} KB  sha256:{}", bytes.len() / 1024, &sum[..16]);
                } else {
                    println!("  [--] {name:<22} missing");
                }
            }
            if let Ok(cfg) = load_cli_config() {
                let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
                if let Ok((200, body)) = rt.block_on(call_api(&cfg, "GET", "/api/status", None)) {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&body) {
                        println!(
                            "Live API ({}): effect={}, zones={}, tray={}",
                            cfg.base_url,
                            v["current_effect"].as_str().unwrap_or("?"),
                            v["zones"].as_array().map(|a| a.len()).unwrap_or(0),
                            v["tray_running"].as_bool().unwrap_or(false)
                        );
                    }
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_xml_desktop_and_config_preservation() {
        let xml = platform::build_windows_task_xml(
            Path::new(r"C:\Users\Test\AppData\Local\Arcobocconotto\rgb-tray.exe"),
            Path::new(r"C:\Users\Test\AppData\Local\Arcobocconotto"),
        );
        assert!(xml.contains("rgb-tray.exe"));
        assert!(xml.contains("<Hidden>true</Hidden>"));
        assert!(!xml.contains("powershell"));

        let unit = platform::build_linux_daemon_unit(Path::new("/home/user/.local/bin"));
        assert!(unit.contains("ExecStart=/home/user/.local/bin/arcobocconotto server"));
        let desk = platform::build_linux_desktop_entry(
            Path::new("/home/user/.local/bin"),
            Path::new("/home/user/.local/bin/arcobocconotto.ico"),
        );
        assert!(desk.contains("Exec=/home/user/.local/bin/rgb-tray"));

        let dir = std::env::temp_dir().join(format!("arco_setup_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let existing_cfg = r#"{"base_url":"http://127.0.0.1:9999","key_id":"custom"}"#;
        fs::write(dir.join("config.json"), existing_cfg).unwrap();
        ensure_config_defaults(&dir, Some("admin"), Some("Pass123!")).unwrap();
        // Existing config.json must never be overwritten on upgrade
        assert_eq!(fs::read_to_string(dir.join("config.json")).unwrap(), existing_cfg);
        assert!(dir.join("secrets.json").is_file());
        let _ = fs::remove_dir_all(&dir);
    }
}
