use std::path::{Path, PathBuf};
use std::process::Command;

fn compile_win_res(out_dir: &Path, bin: &str, desc: &str, orig: &str) -> PathBuf {
    let rc = format!(
        r#"1 ICON "app.ico"

1 VERSIONINFO
FILEVERSION 3,0,1,0
PRODUCTVERSION 3,0,1,0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Falcon Technix\0"
      VALUE "FileDescription", "{desc}\0"
      VALUE "FileVersion", "3.0.1.0\0"
      VALUE "InternalName", "{bin}\0"
      VALUE "LegalCopyright", "Copyright (c) Falcon Technix\0"
      VALUE "OriginalFilename", "{orig}\0"
      VALUE "ProductName", "Arcobocconotto RGB Lighting Controller\0"
      VALUE "ProductVersion", "3.0.1.0\0"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
"#
    );
    let rc_name = format!("{bin}.rc");
    let obj_name = format!("{bin}_res.o");
    std::fs::write(out_dir.join(&rc_name), rc).expect("write rc");

    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "windres".to_string());
    let out = Command::new(&windres)
        .current_dir(out_dir)
        .args(["-O", "coff", "-i", &rc_name, "-o", &obj_name])
        .output();
    match out {
        Ok(o) if o.status.success() => out_dir.join(obj_name),
        Ok(o) => {
            println!(
                "cargo:warning=windres failed for {bin}: {}",
                String::from_utf8_lossy(&o.stderr)
            );
            panic!("windres failed for {bin}");
        }
        Err(e) => {
            println!("cargo:warning=failed to run {windres} for {bin}: {e}");
            panic!("failed to invoke windres: {e}");
        }
    }
}

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico_src = manifest_dir.join("../../../pkg/tray/icon.ico");
    println!("cargo:rerun-if-changed={}", ico_src.display());
    println!("cargo:rerun-if-changed=build.rs");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    std::fs::copy(&ico_src, out_dir.join("app.ico")).expect("copy icon.ico");

    let arco_obj = compile_win_res(
        &out_dir,
        "arcobocconotto",
        "Arcobocconotto RGB Lighting Daemon and WebUI Server",
        "arcobocconotto.exe",
    );
    println!("cargo:rustc-link-arg-bin=arcobocconotto={}", arco_obj.display());

    let bridge_obj = compile_win_res(
        &out_dir,
        "redragon-bridge",
        "Arcobocconotto Standalone Keyboard and LightBar HID Bridge",
        "redragon-bridge.exe",
    );
    println!("cargo:rustc-link-arg-bin=redragon-bridge={}", bridge_obj.display());
}
