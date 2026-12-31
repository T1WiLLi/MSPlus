use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const COMMON_INPUTS: [u8; 4] = [15, 16, 17, 18];

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub enum Computer {
    Laptop,
    #[default]
    Pc,
}

impl Computer {
    pub fn other(self) -> Self {
        match self {
            Self::Laptop => Self::Pc,
            Self::Pc => Self::Laptop,
        }
    }

    pub fn device(self) -> DeviceId {
        match self {
            Self::Laptop => DeviceId(1),
            Self::Pc => DeviceId(2),
        }
    }

    pub fn slot(self) -> usize {
        match self {
            Self::Laptop => 0,
            Self::Pc => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(transparent)]
pub struct DeviceId(pub u64);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Source {
    pub id: DeviceId,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct Monitor {
    pub id: String,
    pub desktop_id: String,
    pub name: String,
    pub model: String,
    pub serial: String,
    pub x: i32,
    pub current: Result<u8, String>,
    pub inputs: Vec<u8>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct MonitorSettings {
    pub name: String,
    pub serial: String,
    pub bindings: BTreeMap<DeviceId, u8>,
    pub inputs: Vec<u8>,
    pub can_return: Option<bool>,
    pub learned_local: Option<(DeviceId, u8)>,
    #[serde(skip_serializing)]
    pub(crate) laptop: Option<u8>,
    #[serde(skip_serializing)]
    pub(crate) pc: Option<u8>,
}

impl MonitorSettings {
    pub fn detect(monitor: &Monitor) -> Self {
        let mut inputs = monitor.inputs.clone();
        if inputs.is_empty() {
            inputs.extend(COMMON_INPUTS);
        }
        if let Ok(current) = monitor.current {
            if current != 0 && !inputs.contains(&current) {
                inputs.push(current);
            }
        }
        inputs.sort_unstable();
        inputs.dedup();
        Self {
            name: monitor.name.clone(),
            serial: monitor.serial.clone(),
            inputs,
            ..Self::default()
        }
    }

    pub fn migrate(&mut self) {
        for (source, input) in [
            (Computer::Laptop.device(), self.laptop.take()),
            (Computer::Pc.device(), self.pc.take()),
        ] {
            if let Some(input) = input.filter(|&value| value != 0) {
                if !self.bindings.values().any(|&existing| existing == input) {
                    self.bindings.entry(source).or_insert(input);
                }
            }
        }
    }

    pub fn learn(&mut self, local: DeviceId, input: u8) -> bool {
        if input == 0 {
            return false;
        }
        let changed =
            self.learned_local != Some((local, input)) || self.input(local) != Some(input);
        if !changed {
            return false;
        }
        self.bindings
            .retain(|&source, port| source == local || *port != input);
        self.bindings.insert(local, input);
        self.learned_local = Some((local, input));
        self.can_return = None;
        if !self.inputs.contains(&input) {
            self.inputs.push(input);
            self.inputs.sort_unstable();
        }
        true
    }

    pub fn input(&self, source: DeviceId) -> Option<u8> {
        self.bindings.get(&source).copied()
    }

    pub fn active(
        &self,
        input: u8,
        local: Option<DeviceId>,
        desktop_active: bool,
    ) -> Option<DeviceId> {
        if desktop_active {
            if let Some(local) = local {
                if self.learned_local.is_none_or(|(source, _)| source != local) {
                    return Some(local);
                }
            }
        }
        self.bindings
            .iter()
            .find_map(|(&source, &port)| (port == input).then_some(source))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Placement {
    pub id: String,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DesktopDisplay {
    pub position: Placement,
    pub name: String,
    pub mirrored: bool,
    pub primary: bool,
}

pub fn layout_matches(layout: &[Placement], displays: &[DesktopDisplay]) -> bool {
    layout.len() == displays.len()
        && layout.iter().all(|p| {
            displays.iter().any(|d| {
                !d.mirrored
                    && d.position.id == p.id
                    && d.position.width == p.width
                    && d.position.height == p.height
            })
        })
}

pub fn validate_layout(layout: &[Placement]) -> Result<(), String> {
    if layout.is_empty() || layout.iter().filter(|p| p.x == 0 && p.y == 0).count() != 1 {
        return Err("Put the primary display at coordinates 0, 0.".into());
    }
    if layout.iter().any(|p| {
        p.width == 0
            || p.height == 0
            || p.x.abs_diff(0) > 100_000
            || p.y.abs_diff(0) > 100_000
            || p.width > 100_000
            || p.height > 100_000
    }) {
        return Err("A display position or size is out of range.".into());
    }
    let ids: BTreeSet<_> = layout.iter().map(|p| p.id.as_str()).collect();
    if ids.len() != layout.len() {
        return Err("The arrangement contains duplicate displays.".into());
    }
    for (index, a) in layout.iter().enumerate() {
        for b in &layout[index + 1..] {
            if intersection(a, b).0 > 0 && intersection(a, b).1 > 0 {
                return Err("Displays overlap. Move them so their edges meet.".into());
            }
        }
    }
    let mut connected = BTreeSet::from([0]);
    loop {
        let next = (0..layout.len()).find(|i| {
            !connected.contains(i)
                && connected.iter().any(|&j| {
                    let (x, y) = intersection(&layout[*i], &layout[j]);
                    (x == 0 && y > 0) || (y == 0 && x > 0)
                })
        });
        let Some(next) = next else { break };
        connected.insert(next);
    }
    if connected.len() != layout.len() {
        return Err("Each display needs to share an edge with the rest of the desktop.".into());
    }
    Ok(())
}

fn intersection(a: &Placement, b: &Placement) -> (i32, i32) {
    (
        (a.x + a.width as i32).min(b.x + b.width as i32) - a.x.max(b.x),
        (a.y + a.height as i32).min(b.y + b.height as i32) - a.y.max(b.y),
    )
}

pub fn input_name(input: u8) -> String {
    let name = match input {
        1 => "VGA 1",
        2 => "VGA 2",
        3 => "DVI 1",
        4 => "DVI 2",
        15 => "DisplayPort 1",
        16 => "DisplayPort 2",
        17 => "HDMI 1",
        18 => "HDMI 2",
        27 => "USB-C",
        _ => return format!("Input {input}"),
    };
    format!("{name} ({input})")
}

#[cfg(any(windows, test))]
pub fn capabilities_inputs(capabilities: &str) -> Vec<u8> {
    for (index, _) in capabilities.match_indices("60") {
        if index > 0 && capabilities.as_bytes()[index - 1].is_ascii_hexdigit() {
            continue;
        }
        let Some(values) = capabilities[index + 2..].trim_start().strip_prefix('(') else {
            continue;
        };
        let Some((values, _)) = values.split_once(')') else {
            continue;
        };
        if let Ok(values) = values
            .split_whitespace()
            .map(|value| u8::from_str_radix(value, 16))
            .collect()
        {
            return values;
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vcp_input_choices() {
        assert_eq!(
            capabilities_inputs("(vcp( 160(55) 10 60 (01 0F 11 1B) D6))"),
            [1, 15, 17, 27]
        );
        assert!(capabilities_inputs("(vcp(60(01 gg)))").is_empty());
    }

    #[test]
    fn learning_uses_the_current_port_instead_of_assuming_hdmi_or_displayport() {
        let mut output = MonitorSettings::default();
        output
            .bindings
            .extend([(DeviceId(1), 15), (DeviceId(2), 17), (DeviceId(3), 18)]);
        assert_eq!(
            output.active(15, Some(DeviceId(2)), true),
            Some(DeviceId(2))
        );
        assert!(output.learn(DeviceId(2), 15));
        assert_eq!(output.input(DeviceId(1)), None);
        assert_eq!(output.input(DeviceId(2)), Some(15));
        assert_eq!(
            output.active(18, Some(DeviceId(2)), true),
            Some(DeviceId(3))
        );
    }

    #[test]
    fn accepts_negative_origins_and_rejects_gaps_and_overlaps() {
        let primary = Placement {
            id: "primary".into(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let mut other = Placement {
            id: "other".into(),
            x: -1080,
            y: -400,
            width: 1080,
            height: 1920,
        };
        assert!(validate_layout(&[primary.clone(), other.clone()]).is_ok());
        other.x -= 1;
        assert!(validate_layout(&[primary.clone(), other.clone()]).is_err());
        other.x += 2;
        assert!(validate_layout(&[primary, other]).is_err());
    }
}
