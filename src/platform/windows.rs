use super::{Device, Devices, UsbDevices};
use crate::model::{capabilities_inputs, Computer, Monitor};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    io,
    mem::{size_of, zeroed},
    ptr,
};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, Display::*},
    Foundation::{BOOL, HANDLE, LPARAM, RECT},
    Graphics::Gdi::*,
    UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, VK_CONTROL, VK_LMENU, VK_LWIN, VK_RMENU, VK_RWIN, VK_SHIFT,
    },
    UI::WindowsAndMessaging::{IsIconic, IsWindowVisible, PostMessageW, WM_PAINT},
};
use winreg::{
    enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
    RegKey,
};

const INPUT_SOURCE: u8 = 0x60;
// EnumDisplayDevicesW's EDD_GET_DEVICE_INTERFACE_NAME flag from wingdi.h.
const DEVICE_INTERFACE_NAME: u32 = 1;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_NAME: &str = "MSPlus";

struct WindowsMonitor {
    handle: HANDLE,
    monitor: Monitor,
}

impl Drop for WindowsMonitor {
    fn drop(&mut self) {
        unsafe { DestroyPhysicalMonitor(self.handle) };
    }
}

impl Device for WindowsMonitor {
    fn info(&self) -> &Monitor {
        &self.monitor
    }

    fn read(&mut self) -> Result<u8, String> {
        let mut current = 0;
        let mut max = 0;
        checked(unsafe {
            GetVCPFeatureAndVCPFeatureReply(
                self.handle,
                INPUT_SOURCE,
                ptr::null_mut(),
                &mut current,
                &mut max,
            )
        })?;
        Ok(current as u8)
    }

    fn write(&mut self, value: u8) -> Result<(), String> {
        checked(unsafe { SetVCPFeature(self.handle, INPUT_SOURCE, value.into()) })
    }

    fn inputs(&mut self) -> Vec<u8> {
        let mut len = 0;
        if unsafe { GetCapabilitiesStringLength(self.handle, &mut len) } == 0
            || !(1..=65_536).contains(&len)
        {
            return Vec::new();
        }
        let mut buffer = vec![0; len as usize];
        if unsafe { CapabilitiesRequestAndCapabilitiesReply(self.handle, buffer.as_mut_ptr(), len) }
            == 0
        {
            return Vec::new();
        }
        capabilities_inputs(&String::from_utf8_lossy(&buffer))
    }
}

#[derive(Clone)]
struct DisplayDetails {
    name: String,
    serial: String,
    technology: Option<DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY>,
}

thread_local! {
    static DISPLAY_DETAILS: RefCell<BTreeMap<String, DisplayDetails>> = const { RefCell::new(BTreeMap::new()) };
}

pub fn monitors(refresh: bool) -> Result<Devices, String> {
    let mut logical: Vec<(HMONITOR, i32)> = Vec::new();
    checked(unsafe {
        EnumDisplayMonitors(
            ptr::null_mut(),
            ptr::null(),
            Some(collect_monitor),
            (&mut logical as *mut Vec<_>) as LPARAM,
        )
    })?;
    DISPLAY_DETAILS.with_borrow_mut(|details| {
        if refresh {
            details.clear();
        }
        let mut result = Devices::new();
        let mut paths = None;
        for (handle, x) in logical {
            add_physical(&mut result, handle, x, &mut paths, details);
        }
        Ok(result)
    })
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _: HDC,
    rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let monitors = unsafe { &mut *(data as *mut Vec<(HMONITOR, i32)>) };
    monitors.push((monitor, unsafe { (*rect).left }));
    1
}

fn add_physical(
    result: &mut Devices,
    logical: HMONITOR,
    x: i32,
    paths: &mut Option<Vec<(String, DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY)>>,
    details: &mut BTreeMap<String, DisplayDetails>,
) {
    let mut info: MONITORINFOEXW = unsafe { zeroed() };
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    let mut count = 0;
    if unsafe { GetMonitorInfoW(logical, &mut info.monitorInfo) } == 0
        || unsafe { GetNumberOfPhysicalMonitorsFromHMONITOR(logical, &mut count) } == 0
        || count == 0
    {
        return;
    }

    let mut physical = vec![unsafe { zeroed::<PHYSICAL_MONITOR>() }; count as usize];
    if unsafe { GetPhysicalMonitorsFromHMONITOR(logical, count, physical.as_mut_ptr()) } == 0 {
        return;
    }
    let ids = display_devices(&info.szDevice);
    let source = wide(&info.szDevice);
    for (index, physical) in physical.into_iter().enumerate() {
        let physical_description = physical.szPhysicalMonitorDescription;
        let fallback = wide(&physical_description);
        let (id, interface, label) = ids
            .get(index)
            .cloned()
            .unwrap_or_else(|| (format!("{source}#{index}"), String::new(), fallback.clone()));
        let key = id.to_ascii_uppercase();
        let details = details.entry(key.clone()).or_insert_with(|| {
            let technology = paths
                .get_or_insert_with(active_display_paths)
                .iter()
                .find(|(path, _)| path.eq_ignore_ascii_case(&interface))
                .map(|&(_, technology)| technology);
            let (model, serial) = edid_details(&id).unwrap_or_default();
            let name = [model, label, fallback]
                .into_iter()
                .find(|name| !name.is_empty())
                .unwrap_or_else(|| "External monitor".into());
            DisplayDetails {
                name,
                serial,
                technology,
            }
        });
        if details.technology.is_some_and(is_internal) {
            unsafe { DestroyPhysicalMonitor(physical.hPhysicalMonitor) };
            continue;
        }
        result.push(Box::new(WindowsMonitor {
            handle: physical.hPhysicalMonitor,
            monitor: Monitor {
                id: key,
                model: details.name.clone(),
                name: details.name.clone(),
                serial: details.serial.clone(),
                x,
                current: Err("Input has not been read".into()),
                inputs: Vec::new(),
                connection: match details.technology {
                    Some(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_HDMI) => Some(Computer::Pc),
                    Some(DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EXTERNAL) => {
                        Some(Computer::Laptop)
                    }
                    _ => None,
                },
            },
        }));
    }
}

fn display_devices(source: &[u16]) -> Vec<(String, String, String)> {
    let mut devices = Vec::new();
    for index in 0.. {
        let mut device: DISPLAY_DEVICEW = unsafe { zeroed() };
        device.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe {
            EnumDisplayDevicesW(source.as_ptr(), index, &mut device, DEVICE_INTERFACE_NAME)
        } == 0
        {
            break;
        }
        if device.StateFlags & DISPLAY_DEVICE_ACTIVE == 0 {
            continue;
        }
        let interface = wide(&device.DeviceID);
        let fields: Vec<_> = interface.split('#').collect();
        let id = if fields.len() >= 3 {
            format!(r"DISPLAY\{}\{}_0", fields[1], fields[2])
        } else {
            interface.clone()
        };
        if !id.is_empty() {
            devices.push((id, interface, wide(&device.DeviceString)));
        }
    }
    devices
}

fn active_display_paths() -> Vec<(String, DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY)> {
    let mut path_count = 0;
    let mut mode_count = 0;
    if unsafe {
        GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
    } != 0
    {
        return Vec::new();
    }
    let mut paths = vec![unsafe { zeroed::<DISPLAYCONFIG_PATH_INFO>() }; path_count as usize];
    let mut modes = vec![unsafe { zeroed::<DISPLAYCONFIG_MODE_INFO>() }; mode_count as usize];
    if unsafe {
        QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut path_count,
            paths.as_mut_ptr(),
            &mut mode_count,
            modes.as_mut_ptr(),
            ptr::null_mut(),
        )
    } != 0
    {
        return Vec::new();
    }
    paths.truncate(path_count as usize);
    paths
        .into_iter()
        .filter_map(|path| {
            let target = path.targetInfo;
            let mut name: DISPLAYCONFIG_TARGET_DEVICE_NAME = unsafe { zeroed() };
            name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: target.adapterId,
                id: target.id,
            };
            (unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0)
                .then(|| (wide(&name.monitorDevicePath), target.outputTechnology))
        })
        .collect()
}

fn is_internal(technology: DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY) -> bool {
    matches!(
        technology,
        DISPLAYCONFIG_OUTPUT_TECHNOLOGY_INTERNAL
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_DISPLAYPORT_EMBEDDED
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_LVDS
            | DISPLAYCONFIG_OUTPUT_TECHNOLOGY_UDI_EMBEDDED
    )
}

fn edid_details(id: &str) -> Option<(String, String)> {
    let id = id.strip_suffix("_0")?;
    let key = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!(
            r"SYSTEM\CurrentControlSet\Enum\{id}\Device Parameters"
        ))
        .ok()?;
    let edid = key.get_raw_value("EDID").ok()?.bytes;
    if edid.len() < 128 || edid[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
        return None;
    }
    let descriptor = |kind| {
        edid[54..126]
            .chunks_exact(18)
            .find(|entry| entry[..4] == [0, 0, 0, kind])
            .map(|entry| {
                String::from_utf8_lossy(&entry[5..])
                    .trim_matches(|c: char| c.is_whitespace() || c == '\0')
                    .to_owned()
            })
            .unwrap_or_default()
    };
    let mut serial = descriptor(0xff);
    if serial.is_empty() {
        let number = u32::from_le_bytes(edid[12..16].try_into().ok()?);
        if number != 0 {
            serial = number.to_string();
        }
    }
    Some((descriptor(0xfc), serial))
}

pub fn usb_devices() -> Result<UsbDevices, String> {
    let filter = [b'U' as u16, b'S' as u16, b'B' as u16, 0];
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    for _ in 0..3 {
        let mut length = 0;
        let status = unsafe { CM_Get_Device_ID_List_SizeW(&mut length, filter.as_ptr(), flags) };
        if status != CR_SUCCESS {
            return Err(format!("USB enumeration failed (0x{status:X})"));
        }
        let mut ids = vec![0; length as usize];
        let status =
            unsafe { CM_Get_Device_ID_ListW(filter.as_ptr(), ids.as_mut_ptr(), length, flags) };
        if status == CR_SUCCESS {
            return Ok(ids
                .split(|&part| part == 0)
                .filter(|id| !id.is_empty())
                .map(wide)
                .collect());
        }
        if status != CR_BUFFER_SMALL {
            return Err(format!("USB enumeration failed (0x{status:X})"));
        }
    }
    Err("USB devices changed during enumeration".into())
}

pub fn startup_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN_KEY)
        .and_then(|key| key.get_value::<String, _>(STARTUP_NAME))
        .is_ok()
}

pub fn set_startup(enabled: bool) -> Result<(), String> {
    let result = (|| -> io::Result<()> {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN_KEY)?;
        if enabled {
            let executable = std::env::current_exe()?;
            key.set_value(
                STARTUP_NAME,
                &format!("\"{}\" --minimized", executable.display()),
            )?;
        } else if let Err(err) = key.delete_value(STARTUP_NAME) {
            if err.kind() != io::ErrorKind::NotFound {
                return Err(err);
            }
        }
        Ok(())
    })();
    result.map_err(|err| err.to_string())
}

pub fn pressed_hotkey() -> Option<Computer> {
    let held = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) < 0 };
    if !held(VK_CONTROL)
        || !held(VK_LMENU)
        || [VK_RMENU, VK_SHIFT, VK_LWIN, VK_RWIN].into_iter().any(held)
    {
        return None;
    }
    match (held(b'1'.into()), held(b'2'.into())) {
        (true, false) => Some(Computer::Laptop),
        (false, true) => Some(Computer::Pc),
        _ => None,
    }
}

pub fn wake_hidden_window(handle: isize) {
    let window = handle as _;
    // Winit's normal redraw request may be suppressed for hidden Windows windows.
    // Keep the UI event pump active for USB polling, tray actions, and activation.
    unsafe {
        if IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
            PostMessageW(window, WM_PAINT, 0, 0);
        }
    }
}

fn wide(value: &[u16]) -> String {
    String::from_utf16_lossy(value.split(|&unit| unit == 0).next().unwrap_or_default())
}

fn checked(result: BOOL) -> Result<(), String> {
    if result == 0 {
        Err(io::Error::last_os_error().to_string())
    } else {
        Ok(())
    }
}
