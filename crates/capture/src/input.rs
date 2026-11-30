//! Clicks, scrolls and keys, read from the input devices themselves: Wayland shows a program only
//! what happens in its own windows.
//!
//! libinput reads them, as it does for the compositor, so a tap on a touchpad is a click here too.
//! Devices are opened to read only, and not taken from anyone.

use std::fs::{File, OpenOptions};
use std::os::fd::{AsFd, AsRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use anyhow::{Result, anyhow, bail};
use input::event::keyboard::{KeyState, KeyboardEvent, KeyboardEventTrait};
use input::event::pointer::{Axis, ButtonState, PointerEvent, PointerScrollEvent};
use input::event::{DeviceEvent, EventTrait, PointerEvent as Pointer};
use input::{Event, Libinput, LibinputInterface};
use screenforge_core::threads::{self, Role};

use crate::clock::Nanos;
use input::event::pointer::PointerEventTrait;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum What {
    /// 1 is left, 2 right, 3 middle.
    Button { number: u32, down: bool },
    /// In notches of a wheel, or what is worth one. Down and right are positive.
    Scroll { x: f64, y: f64 },
    /// By its number in evdev.
    Key { code: u32, down: bool },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Happening {
    pub at: Nanos,
    pub what: What,
}

/// How far two fingers move for what a wheel's notch scrolls.
const NOTCH: f64 = 15.0;

struct Devices;

impl LibinputInterface for Devices {
    fn open_restricted(&mut self, path: &Path, _flags: i32) -> Result<OwnedFd, i32> {
        // libinput asks to write too, for lights and such, which watching has no use for.
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
            .map(OwnedFd::from)
            .map_err(|error| -error.raw_os_error().unwrap_or(libc::EIO))
    }

    fn close_restricted(&mut self, fd: OwnedFd) {
        drop(fd);
    }
}

/// Whether the input devices can be read: their group is `input`, which users need not be in.
pub fn is_readable() -> bool {
    let Ok(entries) = std::fs::read_dir("/dev/input") else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry.file_name().to_string_lossy().starts_with("event") && File::open(entry.path()).is_ok()
    })
}

/// Watches until dropped.
pub struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    /// `taps` is whether a tap on a touchpad is a click.
    pub fn start(taps: bool, mut tell: impl FnMut(Happening) + Send + 'static) -> Result<Self> {
        if !is_readable() {
            bail!("the input devices cannot be read: your user is not in the group \"input\"");
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let (ready, started) = std::sync::mpsc::channel();
        let thread = threads::spawn("sf-input", Role::Realtime, move || {
            let mut libinput = Libinput::new_with_udev(Devices);
            if libinput.udev_assign_seat("seat0").is_err() {
                let _ = ready.send(Err(anyhow!("the input devices cannot be listed")));
                return;
            }
            let _ = ready.send(Ok(()));
            while !stopped.load(Ordering::Relaxed) {
                let mut poll = libc::pollfd {
                    fd: libinput.as_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one valid pollfd.
                unsafe { libc::poll(&mut poll, 1, 50) };
                if libinput.dispatch().is_err() {
                    break;
                }
                for event in &mut libinput {
                    if let Event::Device(DeviceEvent::Added(added)) = &event {
                        let mut device = added.device();
                        if device.config_tap_finger_count() > 0 {
                            let _ = device.config_tap_set_enabled(taps);
                        }
                    }
                    if let Some(happening) = read(&event) {
                        tell(happening);
                    }
                }
            }
        })?;
        started.recv()??;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn read(event: &Event) -> Option<Happening> {
    match event {
        Event::Keyboard(KeyboardEvent::Key(key)) => Some(Happening {
            at: key.time_usec() * 1000,
            what: What::Key {
                code: key.key(),
                down: key.key_state() == KeyState::Pressed,
            },
        }),
        Event::Pointer(pointer) => {
            let at = pointer.time_usec() * 1000;
            let what = match pointer {
                Pointer::Button(button) => What::Button {
                    number: number(button.button())?,
                    down: button.button_state() == ButtonState::Pressed,
                },
                PointerEvent::ScrollWheel(wheel) => {
                    let turned = |axis| {
                        if wheel.has_axis(axis) {
                            wheel.scroll_value_v120(axis) / 120.0
                        } else {
                            0.0
                        }
                    };
                    scroll(turned(Axis::Horizontal), turned(Axis::Vertical))?
                }
                PointerEvent::ScrollFinger(fingers) => fingers_moved(fingers)?,
                PointerEvent::ScrollContinuous(steady) => fingers_moved(steady)?,
                _ => return None,
            };
            Some(Happening { at, what })
        }
        _ => None,
    }
}

fn fingers_moved(event: &impl PointerScrollEvent) -> Option<What> {
    let moved = |axis| {
        if event.has_axis(axis) {
            event.scroll_value(axis) / NOTCH
        } else {
            0.0
        }
    };
    scroll(moved(Axis::Horizontal), moved(Axis::Vertical))
}

/// Fingers lifted scroll by nothing, which says only that they were.
fn scroll(x: f64, y: f64) -> Option<What> {
    (x != 0.0 || y != 0.0).then_some(What::Scroll { x, y })
}

/// A button's number as recordings have it, from evdev's.
fn number(code: u32) -> Option<u32> {
    match code {
        0x110 => Some(1),
        0x111 => Some(2),
        0x112 => Some(3),
        0x113 => Some(4),
        0x114 => Some(5),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_have_their_numbers() {
        assert_eq!(number(0x110), Some(1));
        assert_eq!(number(0x112), Some(3));
        // A drawing tablet's pen.
        assert_eq!(number(0x140), None);
    }

    #[test]
    fn scrolling_by_nothing_is_not_scrolling() {
        assert_eq!(scroll(0.0, 0.0), None);
        assert_eq!(scroll(0.0, -1.0), Some(What::Scroll { x: 0.0, y: -1.0 }));
    }
}
