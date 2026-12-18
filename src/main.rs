#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod bench;
mod cli;
mod format;
mod i18n;
mod live;
mod model;
mod monitor;
mod nvidia;
mod platform;
mod scan;
mod settings;
#[cfg(test)]
mod testing;
mod usage;

use std::process::ExitCode;

fn main() -> ExitCode {
    match cli::parse(std::env::args().skip(1)) {
        Ok(cli::Command::Gui) => app::run(),
        Ok(command) => {
            platform::attach_console();
            cli::run(command)
        }
        Err(message) => {
            platform::attach_console();
            eprintln!("hardware-specs-os: {message}\n\n{}", cli::USAGE);
            ExitCode::from(2)
        }
    }
}
