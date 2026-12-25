use anyhow::Result;
use clap::Parser;

fn main() -> Result<()> {
    let cli = arco_setup::Cli::parse();
    arco_setup::run_setup(cli)
}
