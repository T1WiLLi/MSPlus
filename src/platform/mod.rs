use crate::model::{Computer, Monitor};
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

#[cfg_attr(not(windows), allow(dead_code))]
pub fn connection_from_input(input: u8) -> Option<Computer> {
    match input {
        15 | 16 => Some(Computer::Laptop),
        17 | 18 => Some(Computer::Pc),
        _ => None,
    }
}
