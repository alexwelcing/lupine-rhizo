//! Native Shell desktop entry point.

#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;
use std::process::{ExitCode, Termination};

const APP_ID: &str = "dev.lupine.Lupine";

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).collect::<Vec<_>>();
    if !args.is_empty() {
        return match lupine::cli::execute(&args) {
            Ok(message) => {
                println!("{message}");
                ExitCode::SUCCESS
            }
            Err(message) => {
                eprintln!("{message}");
                ExitCode::FAILURE
            }
        };
    }
    platform::run_app(
        platform::AppSource::Rust(platform::Root::of::<lupine::App>().app_id(APP_ID)),
        platform::AppOptions {
            title: "Lupine".to_owned(),
            app_id: APP_ID.to_owned(),
            size: (1180, 790),
            appearance: platform::Appearance::Light,
            ..Default::default()
        },
    )
    .report()
}
