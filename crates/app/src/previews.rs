//! Smaller copies of large recordings, to edit with. A webview takes too long to draw a 4K picture to
//! play one at full rate. Exports use the recording itself.

use std::collections::HashSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context as _, Result};
use screenforge_core::threads::{self, Role};
use screenforge_media::Ffmpeg;
use serde_json::{Value, json};
use tauri::Emitter;

use crate::call::Call;
use crate::router::Context;
use crate::state::lock;
use crate::windows::MAIN;

/// The largest picture that plays at full rate as it is: 1920 by 1200.
const LARGEST: u64 = 1920 * 1200;
const LONG_SIDE: u32 = 1920;
/// How much room the copies may take.
const ROOM: u64 = 4 << 30;

#[derive(Default)]
pub struct Previews {
    /// Those being made.
    making: Mutex<HashSet<PathBuf>>,
    /// One at a time.
    turn: Mutex<()>,
}

/// The copy to show a recording with: itself, if there is none. One is made then, and the editor is
/// told of it.
pub fn source(context: &Context, call: &Call) -> Result<Value> {
    let recording: PathBuf = call.get(0)?;
    let folder = folder(context.state.library.data_dir());
    let Some(copy) = name(&recording).map(|name| folder.join(name)) else {
        return Ok(json!(recording));
    };
    if copy.is_file() {
        // It was used, so it is kept for longer.
        if let Ok(file) = std::fs::File::options().append(true).open(&copy) {
            let _ = file.set_modified(SystemTime::now());
        }
        return Ok(json!(copy));
    }
    make(context, &recording, copy)?;
    Ok(json!(recording))
}

fn folder(data: &Path) -> PathBuf {
    data.join("previews")
}

/// Of a file's contents, wherever it is moved to. None when it is not there.
fn name(recording: &Path) -> Option<String> {
    let found = recording.metadata().ok()?;
    Some(format!(
        "{:x}-{:x}-{:x}.mp4",
        found.ino(),
        found.len(),
        found.mtime_nsec() ^ (found.mtime() << 30)
    ))
}

fn make(context: &Context, recording: &Path, copy: PathBuf) -> Result<()> {
    let state = Arc::clone(&context.state);
    if !lock(&state.previews.making).insert(copy.clone()) {
        return Ok(());
    }
    let (app, recording) = (context.app.clone(), recording.to_owned());
    threads::spawn("sf-preview", Role::Background, move || {
        let turn = lock(&state.previews.turn);
        let made = write(&recording, &copy);
        drop(turn);
        lock(&state.previews.making).remove(&copy);
        match made {
            Ok(false) => {}
            Ok(true) => {
                forget(&folder(state.library.data_dir()), ROOM);
                let told = json!({ "recording": recording, "preview": copy });
                let _ = app.emit_to(MAIN, "preview:ready", told);
            }
            Err(error) => {
                let text = format!("[preview] {}: {error:#}", recording.display());
                state.log.error(&text);
            }
        }
    })
    .context("starting a preview")?;
    Ok(())
}

/// False when the recording is small enough to be shown as it is.
fn write(recording: &Path, copy: &Path) -> Result<bool> {
    let ffmpeg = Ffmpeg::find()?;
    let probe = ffmpeg.probe(recording)?;
    let Some(size) = size(probe.width, probe.height) else {
        return Ok(false);
    };
    if let Some(folder) = copy.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let partial = copy.with_extension("partial.mp4");
    ffmpeg.write_preview(recording, size, &partial)?;
    std::fs::rename(partial, copy)?;
    Ok(true)
}

/// How large a copy should be. None when there should be none.
fn size(width: u32, height: u32) -> Option<(u32, u32)> {
    if u64::from(width) * u64::from(height) <= LARGEST {
        return None;
    }
    let part = f64::from(LONG_SIDE) / f64::from(width.max(height));
    let even = |side: u32| ((f64::from(side) * part / 2.0).round() as u32 * 2).max(2);
    Some((even(width), even(height)))
}

/// Deletes copies, those not used for longest first, until the others take no more than `room`.
pub fn forget(folder: &Path, room: u64) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    let mut copies: Vec<_> = entries
        .flatten()
        .filter_map(|entry| {
            let found = entry.metadata().ok()?;
            Some((found.modified().ok()?, found.len(), entry.path()))
        })
        .collect();
    copies.sort_by_key(|copy| std::cmp::Reverse(copy.0));
    let mut taken = 0;
    for (_, size, path) in copies {
        taken += size;
        if taken > room {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// When the app starts: what was left half made, and too much of the rest.
pub fn tidy(data: &Path) {
    let folder = folder(data);
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        if entry
            .file_name()
            .to_string_lossy()
            .ends_with(".partial.mp4")
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    forget(&folder, ROOM);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_large_recordings_have_copies() {
        assert_eq!(size(1920, 1080), None);
        assert_eq!(size(1920, 1200), None);
        assert_eq!(size(3840, 2160), Some((1920, 1080)));
        assert_eq!(size(2160, 3840), Some((1080, 1920)));
        assert_eq!(size(3440, 1440), Some((1920, 804)));
    }

    #[test]
    fn a_copy_is_found_again_after_its_recording_moved() {
        let dir = tempfile::tempdir().unwrap();
        let (here, there) = (dir.path().join("a.mp4"), dir.path().join("b.mp4"));
        std::fs::write(&here, "one").unwrap();
        let first = name(&here);
        std::fs::hard_link(&here, &there).unwrap();
        assert_eq!(first, name(&there));
        std::fs::write(&here, "another").unwrap();
        assert_ne!(first, name(&here));
        assert_eq!(name(Path::new("/no/such/file")), None);
    }

    #[test]
    fn those_not_used_for_longest_go_first() {
        let dir = tempfile::tempdir().unwrap();
        let now = SystemTime::now();
        for (name, age) in [("old", 300), ("new", 100), ("middle", 200)] {
            let path = dir.path().join(name);
            std::fs::write(&path, [0; 100]).unwrap();
            let file = std::fs::File::options().append(true).open(path).unwrap();
            file.set_modified(now - Duration::from_secs(age)).unwrap();
        }
        forget(dir.path(), 250);
        assert!(!dir.path().join("old").exists());
        assert!(dir.path().join("middle").exists() && dir.path().join("new").exists());
    }
}
