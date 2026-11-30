//! What the app holds while it runs.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::Result;
use screenforge_capture::shortcuts::Shortcuts;
use screenforge_core::{Library, Presets, Settings, paths};

use crate::live::Live;
use crate::log::Log;
use crate::media::MediaServer;
use crate::previews::Previews;
use crate::stage::Stage;
use crate::tray::AppTray;

pub struct State {
    pub library: Library,
    pub settings: Settings,
    pub presets: Presets,
    pub log: Log,
    pub media: MediaServer,
    /// The font the pages draw `system-ui` with, for exports to draw it with too.
    pub ui_font: Option<String>,
    /// Whether Screenforge had run here before, as it was when the app started.
    pub ran_before: bool,
    /// What stops the transcription under way.
    pub transcribing: Mutex<Option<Arc<AtomicBool>>>,
    /// What stops the export under way, and its name.
    pub exporting: Mutex<Option<(String, Arc<AtomicBool>)>>,
    pub stage: Stage,
    pub live: Live,
    pub previews: Previews,
    /// Whether the user was told that clicks and keys cannot be read. Once is enough.
    pub told_blind: AtomicBool,
    pub tray: Mutex<Option<ksni::blocking::Handle<AppTray>>>,
    pub shortcuts: Mutex<Option<Shortcuts>>,
    /// Where the last file was picked.
    pub last_folder: Mutex<Option<PathBuf>>,
}

/// Files that are there only once Screenforge has run. The first is Chromium's own.
const PRIOR_RUN_MARKERS: [&str; 5] = [
    "Local State",
    "settings.json",
    "analytics-id.txt",
    "presets.json",
    "projects",
];

impl State {
    pub fn open(ui_font: Option<String>) -> Result<Self> {
        Ok(Self {
            ui_font,
            ..Self::open_in(paths::data_dir())?
        })
    }

    pub fn open_in(data: PathBuf) -> Result<Self> {
        // Before anything is written there.
        let ran_before = PRIOR_RUN_MARKERS
            .iter()
            .any(|name| data.join(name).exists());
        std::fs::create_dir_all(data.join("projects"))?;
        let library = Library::open(&data);
        library.remove_telemetry_files();
        Ok(Self {
            settings: Settings::open(&data),
            presets: Presets::open(&data),
            log: Log::open(&data.join("logs")),
            media: MediaServer::start()?,
            library,
            ui_font: None,
            ran_before,
            transcribing: Mutex::default(),
            exporting: Mutex::default(),
            stage: Stage::default(),
            live: Live::default(),
            previews: Previews::default(),
            told_blind: AtomicBool::new(false),
            tray: Mutex::default(),
            shortcuts: Mutex::default(),
            last_folder: Mutex::default(),
        })
    }
}

/// Holds a slot until dropped, however the work in it ends.
pub struct Claim<'a, T>(&'a Mutex<Option<T>>);

impl<T> Drop for Claim<'_, T> {
    fn drop(&mut self) {
        *lock(self.0) = None;
    }
}

/// Takes a slot for `value`. None when it is taken.
pub fn claim<T>(slot: &Mutex<Option<T>>, value: T) -> Option<Claim<'_, T>> {
    let mut held = lock(slot);
    if held.is_some() {
        return None;
    }
    *held = Some(value);
    Some(Claim(slot))
}

/// A lock whose holder cannot have left it half done: every use here only swaps a value.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_free_again_even_after_a_crash() {
        let slot = Mutex::new(None);
        let held = claim(&slot, 1);
        assert!(held.is_some() && claim(&slot, 2).is_none());
        drop(held);
        let crashed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _held = claim(&slot, 3);
            panic!("it crashed");
        }));
        assert!(crashed.is_err() && claim(&slot, 4).is_some());
    }

    #[test]
    fn a_first_run_is_told_from_a_later_one() {
        let dir = tempfile::tempdir().unwrap();
        let data = dir.path().join("Screenforge");
        assert!(!State::open_in(data.clone()).unwrap().ran_before);
        assert!(State::open_in(data).unwrap().ran_before);
    }
}
