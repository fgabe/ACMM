#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod cli;
mod core;
mod ui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.is_empty() {
        std::process::exit(cli::run(&args));
    }
    if let Err(e) = ui::run() {
        eprintln!("Failed to start the GUI: {e}");
        std::process::exit(1);
    }
}
