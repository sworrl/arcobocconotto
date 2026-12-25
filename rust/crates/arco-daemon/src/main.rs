use anyhow::Result;
use std::path::Path;

fn exe_stem_lower(arg0: &str) -> String {
    Path::new(arg0)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let stem = args.first().map(|s| exe_stem_lower(s)).unwrap_or_default();

    if stem.contains("redragon-bridge") || stem == "bridge" {
        return arco_daemon::run_bridge_forever(args.get(1).map(|s| s.as_str()));
    }
    if stem.contains("rgbctl") {
        return arco_cli::run_cli_sync(&args[1..]);
    }

    if let Some(first) = args.get(1) {
        match first.to_lowercase().as_str() {
            "bridge" => return arco_daemon::run_bridge_forever(args.get(2).map(|s| s.as_str())),
            "server" | "serve" | "daemon" | "--daemon" => return arco_daemon::run_server_sync(),
            _ => return arco_cli::run_cli_sync(&args[1..]),
        }
    }

    arco_daemon::run_server_sync()
}
