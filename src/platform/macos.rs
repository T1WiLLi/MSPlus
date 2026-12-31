use super::{Device, Devices, UsbDevices};
use crate::model::{
    layout_matches, validate_layout, Computer, DesktopDisplay, Monitor, Placement, Rotation,
};
use core_graphics::display::CGDisplay;
use ddc::{Ddc, DdcHost};
use ddc_macos::Monitor as DdcMonitor;
use plist::{Dictionary, Value};
use std::{
    collections::BTreeMap,
    env, fs,
    io::{self, Cursor},
    path::PathBuf,
    process::Command,
};

const INPUT_SOURCE: u8 = 0x60;
const APP_ID: &str = "io.github.t1willi.msplus";

struct MacMonitor {
    device: DdcMonitor,
    monitor: Monitor,
}

impl Device for MacMonitor {
    fn info(&self) -> &Monitor {
        &self.monitor
    }

    fn read(&mut self) -> Result<u8, String> {
        let result = self.device.get_vcp_feature(INPUT_SOURCE);
        self.device.sleep();
        result
            .map(|value| value.value() as u8)
            .map_err(|err| err.to_string())
    }

    fn write(&mut self, input: u8) -> Result<(), String> {
        let result = self.device.set_vcp_feature(INPUT_SOURCE, input.into());
        self.device.sleep();
        result.map_err(|err| err.to_string())
    }
}

pub fn monitors(_: bool) -> Result<Devices, String> {
    let mut candidates = Vec::new();
    let mut counts = BTreeMap::new();
    for device in DdcMonitor::enumerate().map_err(|err| err.to_string())? {
        let display = device.handle();
        if display.is_builtin() {
            continue;
        }
        let name = device.description();
        let serial = device.serial_number().unwrap_or_default();
        let key = format!(
            "{:04X}-{:04X}-{serial}",
            display.vendor_number(),
            display.model_number()
        );
        *counts.entry(key.clone()).or_insert(0) += 1;
        let monitor = Monitor {
            id: format!("MAC-{key}-{}", display.id),
            desktop_id: display_id(display),
            model: name.clone(),
            name,
            serial,
            x: display.bounds().origin.x as i32,
            current: Err("Input has not been read".into()),
            inputs: Vec::new(),
        };
        candidates.push((key, MacMonitor { device, monitor }));
    }
    Ok(candidates
        .into_iter()
        .map(|(key, mut device)| {
            if !device.monitor.serial.is_empty() && counts[&key] == 1 {
                device.monitor.id = format!("MAC-{key}");
            }
            Box::new(device) as Box<dyn Device>
        })
        .collect())
}

fn display_id(display: CGDisplay) -> String {
    let serial = display.serial_number();
    if serial == 0 {
        format!("MAC-OS-{}", display.id)
    } else {
        format!(
            "MAC-OS-{:04X}-{:04X}-{serial}",
            display.vendor_number(),
            display.model_number()
        )
    }
}

fn current_displays() -> Result<Vec<(CGDisplay, DesktopDisplay)>, String> {
    let ids =
        CGDisplay::active_displays().map_err(|error| format!("Quartz display error {error}"))?;
    Ok(ids
        .into_iter()
        .map(|id| {
            let display = CGDisplay::new(id);
            let bounds = display.bounds();
            let summary = DesktopDisplay {
                position: Placement {
                    id: display_id(display),
                    x: bounds.origin.x as i32,
                    y: bounds.origin.y as i32,
                    width: bounds.size.width as u32,
                    height: bounds.size.height as u32,
                    rotation: Some(
                        Rotation::ALL[(display.rotation() / 90.0).round().rem_euclid(4.0) as usize],
                    ),
                },
                name: if display.is_builtin() {
                    "Built-in display".into()
                } else {
                    format!("Display {id}")
                },
                primary: display.is_main(),
                mirrored: display.is_in_mirror_set(),
            };
            (display, summary)
        })
        .collect())
}

pub fn desktop_displays() -> Result<Vec<DesktopDisplay>, String> {
    Ok(current_displays()?
        .into_iter()
        .map(|(_, display)| display)
        .collect())
}

pub fn apply_positions(layout: &[Placement], persist: bool) -> Result<(), String> {
    use core_graphics::display::CGConfigureOption;
    validate_layout(layout)?;
    let entries = current_displays()?;
    let summaries: Vec<_> = entries.iter().map(|(_, display)| display.clone()).collect();
    if !layout_matches(layout, &summaries) {
        return Err(
            "The active macOS displays have changed or are mirrored. Reload the arrangement."
                .into(),
        );
    }
    if layout.iter().any(|position| {
        summaries.iter().any(|display| {
            display.position.id == position.id
                && position
                    .rotation
                    .is_some_and(|rotation| rotation != display.position.orientation())
        })
    }) {
        return Err(
            "Set the matching rotation in macOS Displays settings, then apply this layout.".into(),
        );
    }
    let main = CGDisplay::main();
    let quartz_error = |error| format!("Quartz display configuration error {error}");
    let config = main.begin_configuration().map_err(quartz_error)?;
    for (display, summary) in entries {
        let p = layout
            .iter()
            .find(|p| p.id == summary.position.id)
            .expect("layout was matched");
        if let Err(error) = display.configure_display_origin(&config, p.x, p.y) {
            let _ = main.cancel_configuration(&config);
            return Err(quartz_error(error));
        }
    }
    main.complete_configuration(
        &config,
        if persist {
            CGConfigureOption::ConfigurePermanently
        } else {
            CGConfigureOption::ConfigureForSession
        },
    )
    .map_err(quartz_error)
}

pub fn suggested_legacy() -> Computer {
    let battery = Command::new("/usr/sbin/ioreg")
        .args(["-r", "-c", "AppleSmartBattery"])
        .output();
    if battery.is_ok_and(|output| output.status.success() && !output.stdout.is_empty()) {
        Computer::Laptop
    } else {
        Computer::Pc
    }
}

pub fn usb_devices() -> Result<UsbDevices, String> {
    let output = Command::new("/usr/sbin/ioreg")
        .args(["-a", "-r", "-c", "IOUSBHostDevice", "-d", "1", "-l"])
        .output()
        .map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    let tree = Value::from_reader(Cursor::new(output.stdout)).map_err(|err| err.to_string())?;
    let mut ids = UsbDevices::new();
    collect_usb(&tree, &mut ids);
    Ok(ids)
}

fn collect_usb(value: &Value, ids: &mut UsbDevices) {
    if let Some(entries) = value.as_array() {
        for entry in entries {
            collect_usb(entry, ids);
        }
    }
    if let Some(device) = value.as_dictionary() {
        let number = |field| device.get(field).and_then(Value::as_unsigned_integer);
        if let (Some(location), Some(vendor), Some(product)) = (
            number("locationID"),
            number("idVendor"),
            number("idProduct"),
        ) {
            let serial = device
                .get("USB Serial Number")
                .and_then(Value::as_string)
                .unwrap_or("");
            ids.insert(format!(
                "{location:08X}:{vendor:04X}:{product:04X}:{serial}"
            ));
        }
        if let Some(children) = device.get("IORegistryEntryChildren") {
            collect_usb(children, ids);
        }
    }
}

fn startup_path() -> Result<PathBuf, String> {
    let home = env::var_os("HOME").ok_or("Could not identify the home directory")?;
    Ok(PathBuf::from(home)
        .join("Library/LaunchAgents")
        .join(format!("{APP_ID}.plist")))
}

pub fn startup_enabled() -> bool {
    startup_path().is_ok_and(|path| path.is_file())
}

pub fn set_startup(enabled: bool) -> Result<(), String> {
    let path = startup_path()?;
    if !enabled {
        return match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err.to_string()),
        };
    }
    let executable = env::current_exe().map_err(|err| err.to_string())?;
    let executable = executable
        .to_str()
        .ok_or("The application path is not valid UTF-8")?;
    let folder = path.parent().ok_or("Could not locate LaunchAgents")?;
    fs::create_dir_all(folder).map_err(|err| err.to_string())?;
    let mut agent = Dictionary::new();
    agent.insert("Label".into(), Value::String(APP_ID.into()));
    agent.insert("RunAtLoad".into(), Value::Boolean(true));
    agent.insert(
        "ProgramArguments".into(),
        Value::Array(vec![
            Value::String(executable.into()),
            Value::String("--minimized".into()),
        ]),
    );
    let temporary = tempfile::NamedTempFile::new_in(folder).map_err(|err| err.to_string())?;
    plist::to_writer_xml(temporary.as_file(), &agent).map_err(|err| err.to_string())?;
    temporary.persist(path).map_err(|err| err.to_string())?;
    Ok(())
}
