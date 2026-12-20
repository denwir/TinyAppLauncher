#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(windows)]
mod native;
#[cfg(windows)]
mod placement;
#[cfg(windows)]
fn main() {
    native::run()
}
#[cfg(not(windows))]
fn main() {
    eprintln!("AppLauncher requires Windows 11 x64.");
}
