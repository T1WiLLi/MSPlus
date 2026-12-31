use super::{Device, Devices, UsbDevices};
use crate::model::{
    capabilities_inputs, is_live_layout, layout_matches, validate_layout, Computer, DesktopDisplay,
    Monitor, Placement, Rotation,
};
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
                id: key.clone(),
                desktop_id: key,
                model: details.name.clone(),
                name: details.name.clone(),
                serial: details.serial.clone(),
                x,
                current: Err("Input has not been read".into()),
                inputs: Vec::new(),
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

fn query_display_config(
) -> Result<(Vec<DISPLAYCONFIG_PATH_INFO>, Vec<DISPLAYCONFIG_MODE_INFO>), String> {
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0, 0);
        check_config(unsafe {
            GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count)
                as i32
        })?;
        if path_count == 0 {
            return Ok((Vec::new(), Vec::new()));
        }
        let mut paths = vec![unsafe { zeroed::<DISPLAYCONFIG_PATH_INFO>() }; path_count as usize];
        let mut modes = vec![unsafe { zeroed::<DISPLAYCONFIG_MODE_INFO>() }; mode_count as usize];
        let result = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                ptr::null_mut(),
            )
        };
        if result == 122 {
            continue;
        }
        check_config(result as i32)?;
        paths.truncate(path_count as usize);
        modes.truncate(mode_count as usize);
        return Ok((paths, modes));
    }
    Err("The Windows display topology changed during detection.".into())
}

fn check_config(status: i32) -> Result<(), String> {
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status).to_string())
    }
}

fn target_name(path: &DISPLAYCONFIG_PATH_INFO) -> Option<DISPLAYCONFIG_TARGET_DEVICE_NAME> {
    let target = path.targetInfo;
    let mut name: DISPLAYCONFIG_TARGET_DEVICE_NAME = unsafe { zeroed() };
    name.header = DISPLAYCONFIG_DEVICE_INFO_HEADER {
        r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
        size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
        adapterId: target.adapterId,
        id: target.id,
    };
    (unsafe { DisplayConfigGetDeviceInfo(&mut name.header) } == 0).then_some(name)
}

fn display_id(interface: &str) -> String {
    let fields: Vec<_> = interface.split('#').collect();
    if fields.len() >= 3 {
        format!(r"DISPLAY\{}\{}_0", fields[1], fields[2]).to_ascii_uppercase()
    } else {
        interface.to_ascii_uppercase()
    }
}

fn active_display_paths() -> Vec<(String, DISPLAYCONFIG_VIDEO_OUTPUT_TECHNOLOGY)> {
    query_display_config()
        .map(|(paths, _)| {
            paths
                .iter()
                .filter_map(|path| {
                    target_name(path).map(|name| {
                        (
                            wide(&name.monitorDevicePath),
                            path.targetInfo.outputTechnology,
                        )
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn describe_paths(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
) -> Vec<(usize, DesktopDisplay)> {
    let mut counts = BTreeMap::new();
    for path in paths {
        *counts
            .entry(unsafe { path.sourceInfo.Anonymous.modeInfoIdx })
            .or_insert(0) += 1;
    }
    paths
        .iter()
        .filter_map(|path| {
            let index = unsafe { path.sourceInfo.Anonymous.modeInfoIdx } as usize;
            let mode = modes.get(index)?;
            if mode.infoType != DISPLAYCONFIG_MODE_INFO_TYPE_SOURCE {
                return None;
            }
            let source = unsafe { mode.Anonymous.sourceMode };
            let target = target_name(path);
            let id = target
                .as_ref()
                .map(|name| display_id(&wide(&name.monitorDevicePath)))
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| {
                    format!(
                        "WIN-{}-{}-{}",
                        path.targetInfo.adapterId.HighPart,
                        path.targetInfo.adapterId.LowPart,
                        path.targetInfo.id
                    )
                });
            let name = target
                .as_ref()
                .map(|name| wide(&name.monitorFriendlyDeviceName))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| format!("Display {}", path.sourceInfo.id + 1));
            Some((
                index,
                DesktopDisplay {
                    position: Placement {
                        id,
                        x: source.position.x,
                        y: source.position.y,
                        width: source.width,
                        height: source.height,
                        rotation: Some(match path.targetInfo.rotation {
                            DISPLAYCONFIG_ROTATION_ROTATE90 => Rotation::Right,
                            DISPLAYCONFIG_ROTATION_ROTATE180 => Rotation::Inverted,
                            DISPLAYCONFIG_ROTATION_ROTATE270 => Rotation::Left,
                            _ => Rotation::Landscape,
                        }),
                    },
                    name,
                    primary: source.position.x == 0 && source.position.y == 0,
                    mirrored: counts[&(index as u32)] > 1,
                },
            ))
        })
        .collect()
}

pub fn desktop_displays() -> Result<Vec<DesktopDisplay>, String> {
    let (paths, modes) = query_display_config()?;
    Ok(describe_paths(&paths, &modes)
        .into_iter()
        .map(|(_, display)| display)
        .collect())
}

pub fn apply_positions(layout: &[Placement], persist: bool) -> Result<(), String> {
    validate_layout(layout)?;
    let (mut paths, mut modes) = query_display_config()?;
    let entries = describe_paths(&paths, &modes);
    let displays: Vec<_> = entries.iter().map(|(_, display)| display.clone()).collect();
    if entries.len() != paths.len() || !layout_matches(layout, &displays) {
        return Err(
            "The active Windows displays have changed or are mirrored. Reload the arrangement."
                .into(),
        );
    }
    let rotates = layout.iter().any(|p| {
        displays.iter().any(|display| {
            p.id == display.position.id
                && p.rotation
                    .is_some_and(|rotation| rotation != display.position.orientation())
        })
    });
    let previous = rotates.then(|| (paths.clone(), modes.clone()));
    for ((index, display), path) in entries.into_iter().zip(&mut paths) {
        let p = layout
            .iter()
            .find(|p| p.id == display.position.id)
            .expect("layout was matched");
        let source = unsafe { &mut modes[index].Anonymous.sourceMode };
        source.position.x = p.x;
        source.position.y = p.y;
        source.width = p.width;
        source.height = p.height;
        if let Some(rotation) = p.rotation {
            path.targetInfo.rotation = match rotation {
                Rotation::Landscape => DISPLAYCONFIG_ROTATION_IDENTITY,
                Rotation::Right => DISPLAYCONFIG_ROTATION_ROTATE90,
                Rotation::Inverted => DISPLAYCONFIG_ROTATION_ROTATE180,
                Rotation::Left => DISPLAYCONFIG_ROTATION_ROTATE270,
            };
        }
    }
    let mut flags = SDC_USE_SUPPLIED_DISPLAY_CONFIG;
    let mut restore = None;
    if let Err(err) = set_display_config(&paths, &modes, flags | SDC_VALIDATE) {
        let Some(previous) = previous else {
            return Err(err);
        };
        // Some drivers need to renegotiate the timings on a quarter-turn.
        flags |= SDC_ALLOW_CHANGES;
        set_display_config(&paths, &modes, flags | SDC_VALIDATE)?;
        restore = Some(previous);
    }
    let apply = SDC_APPLY | if persist { SDC_SAVE_TO_DATABASE } else { 0 };
    set_display_config(&paths, &modes, flags | apply)?;
    if let Some((previous_paths, previous_modes)) =
        restore.filter(|_| !desktop_displays().is_ok_and(|live| is_live_layout(layout, &live)))
    {
        set_display_config(
            &previous_paths,
            &previous_modes,
            SDC_USE_SUPPLIED_DISPLAY_CONFIG | apply,
        )
        .map_err(|err| format!("Windows adjusted the requested layout and the previous layout could not be restored: {err}"))?;
        return Err(
            "Windows adjusted the requested layout. The previous layout was restored.".into(),
        );
    }
    Ok(())
}

fn set_display_config(
    paths: &[DISPLAYCONFIG_PATH_INFO],
    modes: &[DISPLAYCONFIG_MODE_INFO],
    flags: u32,
) -> Result<(), String> {
    check_config(unsafe {
        SetDisplayConfig(
            paths.len() as u32,
            paths.as_ptr(),
            modes.len() as u32,
            modes.as_ptr(),
            flags,
        )
    })
}

pub fn suggested_legacy() -> Computer {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut status: SYSTEM_POWER_STATUS = unsafe { zeroed() };
    if unsafe { GetSystemPowerStatus(&mut status) } != 0
        && status.BatteryFlag & 128 == 0
        && status.BatteryFlag != 255
    {
        Computer::Laptop
    } else {
        Computer::Pc
    }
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
