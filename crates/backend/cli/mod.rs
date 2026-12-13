mod ingest;

mod serve;

use std::path::PathBuf;

use clap::Parser;

#[derive(Parser)]
#[command(name = "birdcage")]
enum Cli {
    #[command(version, about)]
    Ingest {
        #[arg(long, required = true)]
        dir: Vec<PathBuf>,
    },
}

pub fn parse() {
    match Cli::parse() {
        Cli::Ingest { dir } => ingest::cli_ingest(dir),
    }
}
