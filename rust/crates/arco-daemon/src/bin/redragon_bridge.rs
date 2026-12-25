use anyhow::Result;

fn main() -> Result<()> {
    let addr = std::env::args().nth(1);
    arco_daemon::run_bridge_forever(addr.as_deref())
}
