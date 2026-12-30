use serde::{Deserialize, Serialize};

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
}

#[derive(Clone, Debug)]
pub struct Monitor {
    pub id: String,
    pub name: String,
    pub model: String,
    pub serial: String,
    pub x: i32,
    pub current: Result<u8, String>,
    pub inputs: Vec<u8>,
    pub connection: Option<Computer>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct MonitorSettings {
    pub name: String,
    #[serde(default)]
    pub serial: String,
    pub laptop: u8,
    pub pc: u8,
    #[serde(default)]
    pub inputs: Vec<u8>,
    #[serde(default)]
    pub can_return: Option<bool>,
}

impl MonitorSettings {
    pub fn detect(monitor: &Monitor) -> Self {
        let mut inputs = monitor.inputs.clone();
        if inputs.is_empty() {
            inputs.extend(COMMON_INPUTS);
        }
        if let Ok(current) = monitor.current {
            if !inputs.contains(&current) {
                inputs.push(current);
            }
        }
        let pick = |side, first, last| {
            if monitor.connection == Some(side) {
                if let Ok(current) = monitor.current {
                    if input_side(current).is_none_or(|kind| kind == side) {
                        return current;
                    }
                }
            }
            inputs
                .iter()
                .copied()
                .find(|id| (first..=last).contains(id))
                .unwrap_or(first)
        };
        Self {
            name: monitor.name.clone(),
            serial: monitor.serial.clone(),
            laptop: pick(Computer::Laptop, 15, 16),
            pc: pick(Computer::Pc, 17, 18),
            inputs,
            can_return: None,
        }
    }

    pub fn input(&self, side: Computer) -> u8 {
        match side {
            Computer::Laptop => self.laptop,
            Computer::Pc => self.pc,
        }
    }

    pub fn active(&self, input: u8) -> Option<Computer> {
        [Computer::Laptop, Computer::Pc]
            .into_iter()
            .find(|&side| self.input(side) == input)
    }
}

fn input_side(input: u8) -> Option<Computer> {
    match input {
        15 | 16 => Some(Computer::Laptop),
        17 | 18 => Some(Computer::Pc),
        _ => None,
    }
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
        let values = values
            .split_whitespace()
            .map(|value| u8::from_str_radix(value, 16));
        if let Ok(values) = values.collect() {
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
        assert!(capabilities_inputs("(vcp(60(01 0F)").contains(&15));
        assert!(capabilities_inputs("(vcp(60(01 gg)))").is_empty());
    }

    #[test]
    fn keeps_device_specific_input_for_the_connected_side() {
        let monitor = Monitor {
            id: "screen".into(),
            name: "Screen".into(),
            model: "Screen".into(),
            serial: String::new(),
            x: 0,
            current: Ok(27),
            inputs: vec![16, 18],
            connection: Some(Computer::Laptop),
        };
        let settings = MonitorSettings::detect(&monitor);
        assert_eq!((settings.laptop, settings.pc), (27, 18));
        assert_eq!(settings.active(18), Some(Computer::Pc));
    }
}
