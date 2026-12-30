use std::collections::HashMap;
use std::fs;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::mpsc::Sender;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow};
use evdev::{Device, EventType, KeyCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotkeyEvent {
    Start,
    Finish,
    Cancel,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    Idle,
    Pending { since: Instant },
    Active,
    CancelledUntilRelease,
}

pub struct HoldToTalk {
    trigger: KeyCode,
    hold_duration: Duration,
    state: State,
}

impl HoldToTalk {
    pub fn new(trigger: KeyCode, hold_ms: u64) -> Self {
        Self {
            trigger,
            hold_duration: Duration::from_millis(hold_ms),
            state: State::Idle,
        }
    }

    pub fn on_key(&mut self, key: KeyCode, value: i32, now: Instant) -> Option<HotkeyEvent> {
        // value: 0 = release, 1 = press, 2 = repeat
        if key == self.trigger {
            match value {
                1 => {
                    if self.state == State::Idle {
                        self.state = State::Pending { since: now };
                    }
                }
                0 => {
                    let prev = self.state;
                    self.state = State::Idle;
                    if prev == State::Active {
                        return Some(HotkeyEvent::Finish);
                    }
                }
                _ => {}
            }
            return None;
        }

        // Another key pressed while trigger is held cancels the utterance.
        if value == 1 {
            match self.state {
                State::Pending { .. } => {
                    self.state = State::CancelledUntilRelease;
                }
                State::Active => {
                    self.state = State::CancelledUntilRelease;
                    return Some(HotkeyEvent::Cancel);
                }
                State::Idle | State::CancelledUntilRelease => {}
            }
        }
        None
    }

    pub fn tick(&mut self, now: Instant) -> Option<HotkeyEvent> {
        if let State::Pending { since } = self.state
            && now.duration_since(since) >= self.hold_duration
        {
            self.state = State::Active;
            return Some(HotkeyEvent::Start);
        }
        None
    }
}

pub fn parse_key(name: &str) -> Result<KeyCode> {
    let trimmed = name.trim();
    if let Ok(key) = KeyCode::from_str(trimmed) {
        return Ok(key);
    }
    let upper = trimmed.to_ascii_uppercase();
    if let Ok(key) = KeyCode::from_str(&upper) {
        return Ok(key);
    }
    let with_prefix = format!("KEY_{upper}");
    KeyCode::from_str(&with_prefix)
        .map_err(|_| anyhow!("unknown evdev key name: {name} (example: KEY_RIGHTCTRL)"))
}

pub fn spawn_hotkey_listener(
    trigger: KeyCode,
    hold_ms: u64,
    tx: Sender<HotkeyEvent>,
) -> Result<()> {
    let initial = scan_keyboards()?;
    if initial.is_empty() {
        return Err(anyhow!(
            "no readable keyboard devices in /dev/input/event* (is your user in the `input` group?)"
        ));
    }

    thread::Builder::new()
        .name("tavo-hotkey".to_string())
        .spawn(move || listener_loop(trigger, hold_ms, initial, tx))
        .context("failed to spawn hotkey listener thread")?;
    Ok(())
}

fn listener_loop(
    trigger: KeyCode,
    hold_ms: u64,
    mut devices: HashMap<PathBuf, Device>,
    tx: Sender<HotkeyEvent>,
) {
    let mut fsm = HoldToTalk::new(trigger, hold_ms);
    let mut last_scan = Instant::now();
    let rescan_interval = Duration::from_secs(2);

    loop {
        let now = Instant::now();
        if let Some(ev) = fsm.tick(now)
            && tx.send(ev).is_err()
        {
            return;
        }

        // Periodically rescan /dev/input for hot-plugged keyboards.
        if now.duration_since(last_scan) >= rescan_interval {
            last_scan = now;
            if let Ok(found) = scan_keyboards() {
                for (path, dev) in found {
                    devices.entry(path).or_insert(dev);
                }
            }
        }

        let mut dead = Vec::new();
        for (path, dev) in devices.iter_mut() {
            match dev.fetch_events() {
                Ok(events) => {
                    for ev in events {
                        if ev.event_type() == EventType::KEY {
                            let code = KeyCode::new(ev.code());
                            if let Some(out) = fsm.on_key(code, ev.value(), Instant::now())
                                && tx.send(out).is_err()
                            {
                                return;
                            }
                        }
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => {
                    dead.push(path.clone());
                }
            }
        }
        for path in dead {
            devices.remove(&path);
        }

        thread::sleep(Duration::from_millis(10));
    }
}

fn scan_keyboards() -> Result<HashMap<PathBuf, Device>> {
    let mut out = HashMap::new();
    let entries = fs::read_dir("/dev/input").context("failed to read /dev/input")?;
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if !name.starts_with("event") {
            continue;
        }
        let Ok(dev) = open_nonblocking(&path) else {
            continue;
        };
        if !is_keyboard(&dev) {
            continue;
        }
        // Skip our own / xkb-type virtual keyboard to avoid self-triggering loops.
        if dev
            .name()
            .is_some_and(|n| n.starts_with("tavo-") || n == "whisrs virtual keyboard")
        {
            continue;
        }
        out.insert(path, dev);
    }
    Ok(out)
}

fn is_keyboard(dev: &Device) -> bool {
    let Some(keys) = dev.supported_keys() else {
        return false;
    };
    // A real keyboard exposes standard letter/control keys.
    keys.contains(KeyCode::KEY_A)
        && keys.contains(KeyCode::KEY_ENTER)
        && keys.contains(KeyCode::KEY_SPACE)
}

fn open_nonblocking(path: &Path) -> Result<Device> {
    let dev = Device::open(path)?;
    set_nonblocking(dev.as_raw_fd())?;
    Ok(dev)
}

fn set_nonblocking(fd: std::os::fd::RawFd) -> Result<()> {
    unsafe extern "C" {
        fn fcntl(fd: i32, cmd: i32, ...) -> i32;
    }
    const F_GETFL: i32 = 3;
    const F_SETFL: i32 = 4;
    const O_NONBLOCK: i32 = 0o4000;
    // SAFETY: valid open file descriptor from `evdev::Device`.
    unsafe {
        let flags = fcntl(fd, F_GETFL);
        if flags < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        if fcntl(fd, F_SETFL, flags | O_NONBLOCK) < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_and_release_emits_start_and_finish() {
        let mut fsm = HoldToTalk::new(KeyCode::KEY_RIGHTCTRL, 200);
        let t0 = Instant::now();
        assert_eq!(fsm.on_key(KeyCode::KEY_RIGHTCTRL, 1, t0), None);
        assert_eq!(fsm.tick(t0 + Duration::from_millis(100)), None);
        assert_eq!(
            fsm.tick(t0 + Duration::from_millis(200)),
            Some(HotkeyEvent::Start)
        );
        assert_eq!(
            fsm.on_key(KeyCode::KEY_RIGHTCTRL, 0, t0 + Duration::from_millis(500)),
            Some(HotkeyEvent::Finish)
        );
    }

    #[test]
    fn other_key_cancels_pending_and_active() {
        let mut fsm = HoldToTalk::new(KeyCode::KEY_RIGHTCTRL, 200);
        let t0 = Instant::now();
        assert_eq!(fsm.on_key(KeyCode::KEY_RIGHTCTRL, 1, t0), None);
        assert_eq!(fsm.on_key(KeyCode::KEY_C, 1, t0 + Duration::from_millis(50)), None);
        assert_eq!(fsm.tick(t0 + Duration::from_millis(300)), None);
        assert_eq!(
            fsm.on_key(KeyCode::KEY_RIGHTCTRL, 0, t0 + Duration::from_millis(350)),
            None
        );

        assert_eq!(fsm.on_key(KeyCode::KEY_RIGHTCTRL, 1, t0), None);
        assert_eq!(
            fsm.tick(t0 + Duration::from_millis(200)),
            Some(HotkeyEvent::Start)
        );
        assert_eq!(
            fsm.on_key(KeyCode::KEY_V, 1, t0 + Duration::from_millis(250)),
            Some(HotkeyEvent::Cancel)
        );
        assert_eq!(
            fsm.on_key(KeyCode::KEY_RIGHTCTRL, 0, t0 + Duration::from_millis(300)),
            None
        );
    }
}
