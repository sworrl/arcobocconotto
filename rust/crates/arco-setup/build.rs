use std::path::Path;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(arco_has_bundle)");
    println!("cargo:rerun-if-changed=assets");

    #[cfg(target_os = "windows")]
    let required = [
        "assets/arcobocconotto.exe",
        "assets/rgb-tray.exe",
        "assets/rgbctl.exe",
        "assets/redragon-bridge.exe",
    ];
    #[cfg(not(target_os = "windows"))]
    let required = [
        "assets/arcobocconotto",
        "assets/rgb-tray",
        "assets/rgbctl",
        "assets/redragon-bridge",
    ];

    for p in required {
        println!("cargo:rerun-if-changed={p}");
    }
    if required.iter().all(|p| Path::new(p).is_file()) {
        println!("cargo:rustc-cfg=arco_has_bundle");
    }
}
