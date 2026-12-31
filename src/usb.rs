use crate::{
    model::Computer,
    platform::{self, UsbDevices},
};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

pub fn worker(
    wake: impl Fn() + Send + 'static,
) -> (Sender<()>, Receiver<Result<UsbDevices, String>>) {
    let (request, requests) = mpsc::channel();
    let (reply, replies) = mpsc::channel();
    thread::spawn(move || {
        while requests.recv().is_ok() {
            if reply.send(platform::usb_devices()).is_err() {
                break;
            }
            wake();
        }
    });
    (request, replies)
}

#[derive(Default)]
pub struct UsbSwitch {
    baseline: Option<(Instant, UsbDevices)>,
    candidate: Option<(Instant, UsbDevices)>,
    present: Option<bool>,
    changed_at: Option<Instant>,
    last_seen: Option<Instant>,
    learning: bool,
}

pub enum Activity {
    Learned(Vec<String>),
    TimedOut,
    Moved { side: Computer, arrived: bool },
}

impl UsbSwitch {
    pub fn learn(&mut self) {
        *self = Self {
            learning: true,
            ..Self::default()
        };
    }

    pub fn learning(&self) -> bool {
        self.learning
    }

    pub fn reset_presence(&mut self) {
        self.present = None;
        self.changed_at = None;
        self.last_seen = None;
    }

    pub fn sample(
        &mut self,
        now: Instant,
        devices: UsbDevices,
        ids: &[String],
        home: Computer,
    ) -> Option<Activity> {
        if self.learning {
            return self.learn_from(now, devices);
        }
        if ids.is_empty() {
            return None;
        }
        if self
            .last_seen
            .is_some_and(|last| now.duration_since(last) > Duration::from_secs(5))
        {
            self.reset_presence();
        }
        self.last_seen = Some(now);
        let here = ids.iter().any(|id| devices.contains(id));
        let previous = *self.present.get_or_insert(here);
        if here == previous {
            self.changed_at = None;
            return None;
        }
        let since = *self.changed_at.get_or_insert(now);
        if now.duration_since(since) < Duration::from_millis(800) {
            return None;
        }
        self.present = Some(here);
        self.changed_at = None;
        Some(Activity::Moved {
            side: if here { home } else { home.other() },
            arrived: here,
        })
    }

    fn learn_from(&mut self, now: Instant, devices: UsbDevices) -> Option<Activity> {
        let (started, before) = self.baseline.get_or_insert_with(|| (now, devices.clone()));
        let removed: UsbDevices = before.difference(&devices).cloned().collect();
        let changed = if removed.is_empty() {
            devices.difference(before).cloned().collect()
        } else {
            removed
        };
        if changed.is_empty() {
            self.candidate = None;
        } else {
            let (since, previous) = self.candidate.get_or_insert_with(|| (now, changed.clone()));
            if *previous != changed {
                *since = now;
                *previous = changed.clone();
            }
            if now.duration_since(*since) >= Duration::from_millis(2_500) {
                *self = Self::default();
                return Some(Activity::Learned(changed.into_iter().collect()));
            }
        }
        if now.duration_since(*started) >= Duration::from_secs(30) {
            *self = Self::default();
            return Some(Activity::TimedOut);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn debounces_and_does_not_switch_after_sleep() {
        let now = Instant::now();
        let connected = UsbDevices::from(["switch".to_string()]);
        let ids = vec!["switch".into()];
        let mut state = UsbSwitch::default();
        assert!(state
            .sample(now, connected.clone(), &ids, Computer::Pc)
            .is_none());
        assert!(state
            .sample(
                now + Duration::from_secs(1),
                UsbDevices::new(),
                &ids,
                Computer::Pc
            )
            .is_none());
        assert!(matches!(
            state.sample(
                now + Duration::from_secs(2),
                UsbDevices::new(),
                &ids,
                Computer::Pc
            ),
            Some(Activity::Moved {
                side: Computer::Laptop,
                arrived: false
            })
        ));
        assert!(state
            .sample(now + Duration::from_secs(30), connected, &ids, Computer::Pc)
            .is_none());
    }
}
