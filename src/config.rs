use crate::model::{Computer, DeviceId, MonitorSettings, Placement, Source};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Deserialize, Serialize)]
#[serde(default)]
pub struct Settings {
    pub devices: Vec<Source>,
    pub local: Option<DeviceId>,
    pub shortcuts: [Option<DeviceId>; 2],
    pub usb_destination: Option<DeviceId>,
    pub layouts: BTreeMap<DeviceId, Vec<Placement>>,
    pub presets: BTreeMap<DeviceId, BTreeMap<String, Vec<Placement>>>,
    pub restore_layout: bool,
    #[serde(skip_serializing)]
    laptop_name: Option<String>,
    #[serde(skip_serializing)]
    pc_name: Option<String>,
    #[serde(skip_serializing)]
    this_computer: Option<Computer>,
    pub web_photos: bool,
    pub monitors: BTreeMap<String, MonitorSettings>,
    pub follow_usb: bool,
    pub usb_ids: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            devices: Vec::new(),
            local: None,
            shortcuts: [None; 2],
            usb_destination: None,
            layouts: BTreeMap::new(),
            presets: BTreeMap::new(),
            restore_layout: false,
            laptop_name: None,
            pc_name: None,
            this_computer: None,
            web_photos: true,
            monitors: BTreeMap::new(),
            follow_usb: false,
            usb_ids: Vec::new(),
        }
    }
}

impl Settings {
    pub fn label(&self, id: DeviceId) -> &str {
        self.devices
            .iter()
            .find(|source| source.id == id)
            .map(|source| source.name.as_str())
            .unwrap_or("Unknown device")
    }

    pub fn add_device(&mut self, name: String) -> DeviceId {
        let id = (3..)
            .map(DeviceId)
            .find(|id| !self.devices.iter().any(|source| source.id == *id))
            .expect("at least one device ID is available");
        self.devices.push(Source { id, name });
        id
    }

    pub fn upgrade(&mut self, host: &str, suggested_legacy: Computer) {
        let legacy = self.laptop_name.is_some()
            || self.pc_name.is_some()
            || self.this_computer.is_some()
            || self
                .monitors
                .values()
                .any(|screen| screen.laptop.is_some() || screen.pc.is_some());
        if self.devices.is_empty() && legacy {
            self.devices = vec![
                Source {
                    id: Computer::Laptop.device(),
                    name: self
                        .laptop_name
                        .take()
                        .filter(|name| name != "Laptop (DisplayPort)")
                        .unwrap_or_else(|| "Laptop".into()),
                },
                Source {
                    id: Computer::Pc.device(),
                    name: self
                        .pc_name
                        .take()
                        .filter(|name| name != "PC (HDMI)")
                        .unwrap_or_else(|| "PC".into()),
                },
            ];
            let local = self.this_computer.take().unwrap_or(suggested_legacy);
            self.local = Some(local.device());
            self.usb_destination = Some(local.other().device());
            self.shortcuts = [Some(Computer::Laptop.device()), Some(Computer::Pc.device())];
        }
        if self.devices.is_empty() {
            self.local = Some(self.add_device(host.to_owned()));
            self.shortcuts[0] = self.local;
        }
        for monitor in self.monitors.values_mut() {
            monitor.migrate();
        }
    }

    pub fn load(path: &Path, legacy: Option<&Path>) -> Result<Self, String> {
        match fs::read(path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|err| err.to_string()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                if let Some(legacy) = legacy {
                    let bytes = fs::read(legacy).map_err(|err| err.to_string())?;
                    import_legacy(&bytes, &std::env::var("COMPUTERNAME").unwrap_or_default())
                } else {
                    Ok(Self::default())
                }
            }
            Err(err) => Err(err.to_string()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path.parent().ok_or("Missing configuration directory")?;
        fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        let mut temporary =
            tempfile::NamedTempFile::new_in(parent).map_err(|err| err.to_string())?;
        serde_json::to_writer_pretty(temporary.as_file_mut(), self)
            .map_err(|err| err.to_string())?;
        temporary
            .as_file()
            .sync_all()
            .map_err(|err| err.to_string())?;
        temporary.persist(path).map_err(|err| err.to_string())?;
        Ok(())
    }
}

pub fn directory(dry_run: bool) -> Result<PathBuf, String> {
    let dirs = ProjectDirs::from("io", "T1WiLLi", "MSPlus")
        .ok_or("Could not locate the configuration directory")?;
    Ok(if dry_run {
        dirs.config_dir().join("dry-run")
    } else {
        dirs.config_dir().to_owned()
    })
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct LegacySettings {
    laptop_name: Option<String>,
    pc_name: Option<String>,
    web_photos: Option<bool>,
    monitors: Vec<LegacyMonitor>,
    computers: Vec<LegacyComputer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyMonitor {
    instance: String,
    computer: String,
    name: String,
    serial: Option<String>,
    laptop_input: u8,
    pc_input: u8,
    #[serde(default)]
    inputs: Vec<u8>,
    can_return: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct LegacyComputer {
    name: String,
    this_is: Option<Computer>,
    #[serde(default)]
    follow_usb: bool,
    #[serde(default)]
    usb_ids: Vec<String>,
}

fn import_legacy(bytes: &[u8], host: &str) -> Result<Settings, String> {
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    let legacy: LegacySettings = serde_json::from_slice(bytes).map_err(|err| err.to_string())?;
    let mut settings = Settings::default();
    if let Some(name) = legacy.laptop_name {
        settings.laptop_name = Some(name);
    }
    if let Some(name) = legacy.pc_name {
        settings.pc_name = Some(name);
    }
    settings.web_photos = legacy.web_photos.unwrap_or(settings.web_photos);
    for monitor in legacy
        .monitors
        .into_iter()
        .filter(|monitor| monitor.computer.eq_ignore_ascii_case(host))
    {
        settings.monitors.insert(
            monitor.instance.to_ascii_uppercase(),
            MonitorSettings {
                name: monitor.name,
                serial: monitor.serial.unwrap_or_default(),
                laptop: Some(monitor.laptop_input),
                pc: Some(monitor.pc_input),
                inputs: monitor.inputs,
                can_return: match monitor.can_return.as_deref() {
                    Some("yes") => Some(true),
                    Some("no") => Some(false),
                    _ => None,
                },
                ..MonitorSettings::default()
            },
        );
    }
    if let Some(computer) = legacy
        .computers
        .into_iter()
        .find(|computer| computer.name.eq_ignore_ascii_case(host))
    {
        settings.this_computer = computer.this_is;
        settings.follow_usb = computer.follow_usb;
        settings.usb_ids = computer.usb_ids;
    }
    Ok(settings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_only_this_computers_settings_and_replaces_saved_file() {
        let input = br#"{"Monitors":[
            {"Instance":"screen","Computer":"desk","Name":"Main","LaptopInput":27,"PcInput":18,"CanReturn":"yes"},
            {"Instance":"remote","Computer":"other","Name":"Other","LaptopInput":15,"PcInput":17}
          ],"Computers":[{"Name":"desk","ThisIs":"Pc","FollowUsb":true,"UsbIds":["device"]}]}"#;
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend(input);
        let mut settings = import_legacy(&bytes, "DESK").unwrap();
        assert_eq!(settings.monitors.len(), 1);
        settings.upgrade("DESK", Computer::Pc);
        assert_eq!(
            settings.monitors["SCREEN"].input(Computer::Laptop.device()),
            Some(27)
        );
        assert_eq!(settings.monitors["SCREEN"].can_return, Some(true));
        assert!(settings.follow_usb);

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        settings.save(&path).unwrap();
        settings.follow_usb = false;
        settings.save(&path).unwrap();
        assert!(!Settings::load(&path, None).unwrap().follow_usb);
    }

    #[test]
    fn saves_independent_bindings_for_more_than_two_devices_and_displays() {
        let mut settings = Settings::default();
        settings.upgrade("Desktop", Computer::Pc);
        let desktop = settings.local.unwrap();
        let laptop = settings.add_device("Laptop".into());
        let console = settings.add_device("Console".into());
        for index in 0..4 {
            let mut monitor = MonitorSettings {
                name: format!("Display {index}"),
                ..MonitorSettings::default()
            };
            monitor.bindings.insert(desktop, 15);
            monitor
                .bindings
                .insert(if index % 2 == 0 { laptop } else { console }, 17);
            settings.monitors.insert(index.to_string(), monitor);
        }
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        settings.save(&path).unwrap();
        let saved = Settings::load(&path, None).unwrap();
        assert_eq!(saved.devices.len(), 3);
        assert_eq!(saved.monitors.len(), 4);
        assert_eq!(saved.monitors["0"].input(console), None);
        assert_eq!(saved.monitors["3"].input(laptop), None);
        assert_eq!(saved.monitors["3"].input(console), Some(17));
    }

    #[test]
    fn keeps_named_presets_per_device_and_loads_layouts_saved_before_rotation() {
        use crate::model::Rotation;

        let mut settings: Settings = serde_json::from_str(
            r#"{
            "layouts": {"1": [{"id":"one","x":0,"y":0,"width":1080,"height":1920}]}
        }"#,
        )
        .unwrap();
        let laptop = Computer::Laptop.device();
        let desktop = Computer::Pc.device();
        let original = settings.layouts[&laptop][0].clone();
        assert_eq!(original.rotation, None);
        let portrait = Placement {
            rotation: Some(Rotation::Left),
            ..original
        };
        settings
            .presets
            .entry(laptop)
            .or_default()
            .insert("Work".into(), vec![portrait.clone()]);
        settings
            .presets
            .entry(laptop)
            .or_default()
            .insert("Gaming".into(), vec![portrait.clone()]);
        settings.presets.entry(desktop).or_default().insert(
            "Work".into(),
            vec![Placement {
                id: "other".into(),
                ..portrait.clone()
            }],
        );

        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        settings.save(&path).unwrap();
        let saved = Settings::load(&path, None).unwrap();
        assert_eq!(saved.presets[&laptop].len(), 2);
        assert_eq!(saved.presets[&laptop]["Work"], [portrait]);
        assert_eq!(saved.presets[&desktop]["Work"][0].id, "other");
        assert_eq!(saved.layouts[&laptop][0].rotation, None);
    }
}
