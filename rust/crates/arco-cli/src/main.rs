use arco_cli::run_cli_sync;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run_cli_sync(&args) {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
