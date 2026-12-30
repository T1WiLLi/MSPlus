use crate::model::{Computer, MonitorSettings};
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
    pub laptop_name: String,
    pub pc_name: String,
    pub this_computer: Option<Computer>,
    pub web_photos: bool,
    pub monitors: BTreeMap<String, MonitorSettings>,
    pub follow_usb: bool,
    pub usb_ids: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            laptop_name: "Laptop (DisplayPort)".into(),
            pc_name: "PC (HDMI)".into(),
            this_computer: None,
            web_photos: true,
            monitors: BTreeMap::new(),
            follow_usb: false,
            usb_ids: Vec::new(),
        }
    }
}

impl Settings {
    pub fn label(&self, side: Computer) -> &str {
        match side {
            Computer::Laptop => &self.laptop_name,
            Computer::Pc => &self.pc_name,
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
        settings.laptop_name = name;
    }
    if let Some(name) = legacy.pc_name {
        settings.pc_name = name;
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
                laptop: monitor.laptop_input,
                pc: monitor.pc_input,
                inputs: monitor.inputs,
                can_return: match monitor.can_return.as_deref() {
                    Some("yes") => Some(true),
                    Some("no") => Some(false),
                    _ => None,
                },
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
        assert_eq!(settings.monitors["SCREEN"].laptop, 27);
        assert_eq!(settings.monitors["SCREEN"].can_return, Some(true));
        assert!(settings.follow_usb);

        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.json");
        settings.save(&path).unwrap();
        settings.follow_usb = false;
        settings.save(&path).unwrap();
        assert!(!Settings::load(&path, None).unwrap().follow_usb);
    }
}
