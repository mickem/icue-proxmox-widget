//! Windowless build of `pvestatus serve`, for logon autostart.
#![cfg_attr(windows, windows_subsystem = "windows")]

use clap::Parser;
use pvestatus::{ServeArgs, run_server};

#[derive(Parser)]
#[command(version, about = "pvestatus daemon without a console window")]
struct Cli {
    #[command(flatten)]
    serve: ServeArgs,
}

fn main() {
    let cli = Cli::parse();
    if let Err(e) = run_server(&cli.serve) {
        // No console to print to; leave a trace next to the executable.
        if let Ok(exe) = std::env::current_exe() {
            let _ = std::fs::write(exe.with_file_name("pvestatusd-error.log"), e.to_string());
        }
        std::process::exit(1);
    }
}
