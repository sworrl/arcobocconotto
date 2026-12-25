#![cfg_attr(windows, windows_subsystem = "windows")]

fn main() {
    if let Err(e) = arco_tray::run_tray() {
        eprintln!("rgb-tray error: {e}");
        std::process::exit(1);
    }
}
