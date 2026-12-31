use crate::model::Monitor;
#[cfg(not(any(windows, target_os = "macos")))]
use crate::model::{Computer, DesktopDisplay, Placement};
use std::collections::BTreeSet;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::*;

pub trait Device {
    fn info(&self) -> &Monitor;
    fn read(&mut self) -> Result<u8, String>;
    fn write(&mut self, value: u8) -> Result<(), String>;
    fn inputs(&mut self) -> Vec<u8> {
        Vec::new()
    }
}

pub type Devices = Vec<Box<dyn Device>>;
pub type UsbDevices = BTreeSet<String>;

#[cfg(not(any(windows, target_os = "macos")))]
pub fn monitors(_: bool) -> Result<Devices, String> {
    Ok(Vec::new())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn usb_devices() -> Result<UsbDevices, String> {
    Err("USB following is supported on Windows and macOS".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn startup_enabled() -> bool {
    false
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn set_startup(_: bool) -> Result<(), String> {
    Err("Start at login is supported on Windows and macOS".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn desktop_note() -> Option<&'static str> {
    Some("This build previews the application. DDC/CI is available on Windows and macOS.")
}

#[cfg(any(windows, target_os = "macos"))]
pub fn desktop_note() -> Option<&'static str> {
    None
}

pub fn host_name() -> String {
    #[cfg(windows)]
    let name = std::env::var("COMPUTERNAME").ok();
    #[cfg(not(windows))]
    let name = std::process::Command::new("/bin/hostname")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).trim().to_owned());
    name.filter(|value| !value.is_empty())
        .unwrap_or_else(|| "This computer".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn desktop_displays() -> Result<Vec<DesktopDisplay>, String> {
    Ok(Vec::new())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn apply_positions(_: &[Placement], _: bool) -> Result<(), String> {
    Err("Applying display arrangements requires Windows or macOS.".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn suggested_legacy() -> Computer {
    Computer::Pc
}
