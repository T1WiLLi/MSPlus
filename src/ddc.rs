use crate::{
    model::{DesktopDisplay, DeviceId, Monitor, Placement},
    platform::{self, Device, Devices},
};
use std::{
    collections::BTreeSet,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::Duration,
};

pub enum Command {
    Scan {
        known: BTreeSet<String>,
        manual: bool,
        reset: bool,
    },
    Switch {
        side: DeviceId,
        targets: Vec<(String, u8)>,
    },
    Test {
        id: String,
        home: u8,
        away: u8,
    },
    Layout {
        positions: Vec<Placement>,
        persist: bool,
        operation: LayoutOperation,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LayoutOperation {
    Preview,
    Keep,
    Revert,
    Restore,
}

pub enum Outcome {
    Scan {
        manual: bool,
        reset: bool,
        monitors: Result<Vec<Monitor>, String>,
        desktop: Result<Vec<DesktopDisplay>, String>,
    },
    Switch {
        side: DeviceId,
        results: Vec<SwitchResult>,
    },
    Test {
        id: String,
        result: Result<bool, String>,
    },
    Layout {
        operation: LayoutOperation,
        result: Result<(), String>,
    },
}

pub struct SwitchResult {
    pub id: String,
    pub result: Result<Option<u8>, String>,
}

pub fn worker(
    dry_run: bool,
    wake: impl Fn() + Send + 'static,
) -> (Sender<Command>, Receiver<Outcome>) {
    let (command_tx, command_rx) = mpsc::channel();
    let (outcome_tx, outcome_rx) = mpsc::channel();
    thread::spawn(move || {
        while let Ok(command) = command_rx.recv() {
            let result = match command {
                Command::Scan {
                    known,
                    manual,
                    reset,
                } => Outcome::Scan {
                    manual,
                    reset,
                    monitors: scan(known, manual),
                    desktop: platform::desktop_displays(),
                },
                Command::Switch { side, targets } => Outcome::Switch {
                    side,
                    results: switch(targets, dry_run),
                },
                Command::Test { id, home, away } => {
                    let result = test_return(&id, home, away, dry_run);
                    Outcome::Test { id, result }
                }
                Command::Layout {
                    positions,
                    persist,
                    operation,
                } => Outcome::Layout {
                    operation,
                    result: if dry_run {
                        Ok(())
                    } else {
                        platform::apply_positions(&positions, persist)
                    },
                },
            };
            if outcome_tx.send(result).is_err() {
                break;
            }
            wake();
        }
    });
    (command_tx, outcome_rx)
}

fn scan(known: BTreeSet<String>, refresh: bool) -> Result<Vec<Monitor>, String> {
    let mut monitors = Vec::new();
    for mut device in platform::monitors(refresh)? {
        let mut monitor = device.info().clone();
        monitor.current = read(device.as_mut());
        if monitor.current.is_ok() && !known.contains(&monitor.id) {
            monitor.inputs = device.inputs();
        }
        monitors.push(monitor);
    }
    monitors.sort_by_key(|monitor| (monitor.x, monitor.id.clone()));
    Ok(monitors)
}

fn switch(targets: Vec<(String, u8)>, dry_run: bool) -> Vec<SwitchResult> {
    let mut devices = platform::monitors(false);
    let mut results: Vec<_> = targets
        .iter()
        .map(|(id, input)| {
            let result = match &mut devices {
                Ok(devices) => find(devices, id)
                    .and_then(|device| write(device, *input, dry_run))
                    .map(|()| None),
                Err(err) => Err(err.clone()),
            };
            SwitchResult {
                id: id.clone(),
                result,
            }
        })
        .collect();
    if dry_run || !results.iter().any(|result| result.result.is_ok()) {
        return results;
    }
    thread::sleep(Duration::from_millis(1_500));
    for (entry, (_, input)) in results.iter_mut().zip(targets) {
        if entry.result.is_err() {
            continue;
        }
        let mut latest = None;
        for attempt in 0..3 {
            if attempt != 0 {
                thread::sleep(Duration::from_millis(500));
            }
            latest = devices
                .as_mut()
                .ok()
                .and_then(|devices| find(devices, &entry.id).ok())
                .and_then(|device| device.read().ok());
            if latest == Some(input) {
                break;
            }
        }
        entry.result = Ok(latest);
    }
    results
}

fn test_return(id: &str, home: u8, away: u8, dry_run: bool) -> Result<bool, String> {
    if dry_run {
        return Err("Dry run: no command sent".into());
    }
    if home == away {
        return Err("Choose two different input numbers first".into());
    }
    let mut before = platform::monitors(false)?;
    let original = find(&mut before, id)?;
    if read(original)? != home {
        return Err("The monitor must show this computer before starting the test".into());
    }
    write(original, away, dry_run)?;
    thread::sleep(Duration::from_secs(6));
    let mut after = platform::monitors(false).unwrap_or_default();
    let device = find(&mut after, id).unwrap_or(original);
    if device.read().ok() == Some(home) {
        return Err("The monitor already returned by itself, or never left this input".into());
    }
    for _ in 0..4 {
        let sent = write(device, home, dry_run).is_ok();
        thread::sleep(Duration::from_secs(2));
        if sent && read(device).ok() == Some(home) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn find<'a>(devices: &'a mut Devices, id: &str) -> Result<&'a mut (dyn Device + 'static), String> {
    devices
        .iter_mut()
        .find(|device| device.info().id == id)
        .map(Box::as_mut)
        .ok_or_else(|| "Monitor is no longer reachable from this computer".into())
}

fn read(device: &mut dyn Device) -> Result<u8, String> {
    retry(|| device.read())
}

fn write(device: &mut dyn Device, input: u8, dry_run: bool) -> Result<(), String> {
    if dry_run {
        return Ok(());
    }
    retry(|| device.write(input))
}

fn retry<T>(mut action: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    for _ in 0..2 {
        let result = action();
        if result.is_ok() {
            return result;
        }
        thread::sleep(Duration::from_millis(200));
    }
    action()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Simulated {
        monitor: Monitor,
        writes: Vec<u8>,
    }

    impl Device for Simulated {
        fn info(&self) -> &Monitor {
            &self.monitor
        }
        fn read(&mut self) -> Result<u8, String> {
            Ok(17)
        }
        fn write(&mut self, value: u8) -> Result<(), String> {
            self.writes.push(value);
            Ok(())
        }
    }

    #[test]
    fn simulation_never_invokes_the_write_backend() {
        let mut monitor = Simulated {
            monitor: Monitor {
                id: "one".into(),
                desktop_id: "one".into(),
                name: "One".into(),
                model: "One".into(),
                serial: String::new(),
                x: 0,
                current: Ok(17),
                inputs: vec![15, 17],
            },
            writes: Vec::new(),
        };
        write(&mut monitor, 15, true).unwrap();
        assert!(monitor.writes.is_empty());
        write(&mut monitor, 15, false).unwrap();
        assert_eq!(monitor.writes, [15]);
        assert!(test_return("one", 17, 15, true).is_err());
    }
}
