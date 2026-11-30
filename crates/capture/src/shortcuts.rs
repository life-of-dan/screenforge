//! Shortcuts the compositor knows this program by, for the user to bind to keys. In Hyprland:
//!
//!   hl.bind("ALT + SHIFT + R", hl.dsp.global("screenforge:record"))

use std::os::fd::{AsFd, AsRawFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use anyhow::{Context, Result};
use screenforge_core::threads::{self, Role};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};
use wayland_protocols_hyprland::global_shortcuts::v1::client::{
    hyprland_global_shortcut_v1 as shortcut, hyprland_global_shortcuts_manager_v1 as manager,
};

struct State {
    pressed: Box<dyn FnMut(&'static str) + Send>,
}

/// Registered until dropped.
pub struct Shortcuts {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Shortcuts {
    /// `wanted` are names and what they do. `pressed` hears a name.
    pub fn register(
        wanted: &'static [(&'static str, &'static str)],
        pressed: impl FnMut(&'static str) + Send + 'static,
    ) -> Result<Self> {
        let connection = Connection::connect_to_env().context("there is no Wayland session")?;
        let (globals, mut queue) = registry_queue_init::<State>(&connection)?;
        let handle = queue.handle();
        let manager: manager::HyprlandGlobalShortcutsManagerV1 =
            globals
                .bind(&handle, 1..=1, ())
                .context("the compositor has no global shortcuts")?;
        for (name, description) in wanted {
            manager.register_shortcut(
                (*name).to_owned(),
                "screenforge".to_owned(),
                (*description).to_owned(),
                String::new(),
                &handle,
                *name,
            );
        }
        let mut state = State {
            pressed: Box::new(pressed),
        };
        queue
            .roundtrip(&mut state)
            .context("the shortcuts are taken")?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        let thread = threads::spawn("sf-shortcuts", Role::Background, move || {
            while !stopped.load(Ordering::Relaxed) {
                if queue.dispatch_pending(&mut state).is_err() || connection.flush().is_err() {
                    return;
                }
                let Some(guard) = queue.prepare_read() else {
                    continue;
                };
                let mut poll = libc::pollfd {
                    fd: connection.as_fd().as_raw_fd(),
                    events: libc::POLLIN,
                    revents: 0,
                };
                // SAFETY: one valid pollfd.
                let ready = unsafe { libc::poll(&mut poll, 1, 250) };
                if ready > 0 && guard.read().is_err() {
                    return;
                }
            }
        })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Shortcuts {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<shortcut::HyprlandGlobalShortcutV1, &'static str> for State {
    fn event(
        state: &mut Self,
        _: &shortcut::HyprlandGlobalShortcutV1,
        event: shortcut::Event,
        name: &&'static str,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let shortcut::Event::Pressed { .. } = event {
            (state.pressed)(name);
        }
    }
}

delegate_noop!(State: ignore manager::HyprlandGlobalShortcutsManagerV1);
