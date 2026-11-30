//! Recording: from the toolbar's Record to the file the editor opens.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use screenforge_capture::frames::Ended;
use screenforge_capture::record::{Finished, Plan, Recording};
use screenforge_capture::sound::{self, Listener};
use screenforge_capture::wayland::Target;
use screenforge_core::threads::{self, Role};
use screenforge_hypr::Rect;
use screenforge_media::{Ffmpeg, Joined, PixelRect};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager};

use crate::call::Call;
use crate::files::unique;
use crate::pickers::Drawn;
use crate::router::Context;
use crate::sources::{self, hyprland};
use crate::stage::Active;
use crate::state::{State, lock};
use crate::toolbar::{self, TOOLBAR};
use crate::windows::MAIN;
use crate::{overlay, tray, windows};

const FPS: f64 = 60.0;
/// What the compositor takes to show the screen without the toolbar.
const SETTLE: Duration = Duration::from_millis(120);

pub fn backend(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!(if hyprland().is_ok() {
        "native"
    } else {
        "unsupported"
    }))
}

pub fn system_audio(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(if sound::microphones().is_ok() {
        json!({ "supported": true })
    } else {
        json!({ "supported": false, "reason": "linux-not-supported" })
    })
}

/// What is recorded, worked out before anything starts.
struct Subject {
    target: Target,
    place: Rect,
    part: Option<Rect>,
    refresh: f64,
    /// The monitor whose picture this is, so the toolbar must not be on it.
    monitor: Option<Rect>,
}

fn subject(source: &str, area: Option<&Drawn>) -> Result<Subject> {
    if let Some(drawn) = area {
        let monitors = hyprland()?.monitors()?;
        let (monitor, part) = drawn.on(&monitors)?;
        let whole = monitor.area();
        return Ok(Subject {
            target: Target::Screen(monitor.name.clone()),
            place: Rect {
                x: whole.x + part.x * whole.width,
                y: whole.y + part.y * whole.height,
                width: part.width * whole.width,
                height: part.height * whole.height,
            },
            part: Some(part),
            refresh: monitor.refresh_rate,
            monitor: Some(whole),
        });
    }
    let source = sources::find(source)?;
    Ok(Subject {
        monitor: matches!(source.target, Target::Screen(_)).then_some(source.monitor),
        target: source.target,
        place: source.area,
        part: None,
        refresh: source.refresh,
    })
}

pub fn start(context: &Context, call: &Call) -> Result<Value> {
    let source: String = call.get(0)?;
    let area: Option<Drawn> = call.get(1)?;
    let stage = &context.state.stage;
    if lock(&stage.active).is_some() {
        bail!("A recording is already running");
    }
    let subject = subject(&source, area.as_ref())?;
    let folder = context.state.library.data_dir().join("recordings");
    std::fs::create_dir_all(&folder)?;
    let name = unique()?;
    let output = folder.join(format!("recording-{name}.mp4"));
    let camera = lock(&stage.camera).clone().map(|camera| {
        let file = folder.join(format!("recording-{name}-camera.mp4"));
        (camera, file)
    });
    let mut files = vec![output.clone()];
    files.extend(camera.iter().map(|(_, file)| file.clone()));

    // What is on the recorded monitor is in the picture.
    toolbar::make_way(context, subject.monitor)?;
    std::thread::sleep(SETTLE);
    let started = Recording::start(
        Plan {
            target: subject.target,
            place: subject.place,
            part: subject.part,
            fps: FPS,
            refresh: subject.refresh,
            output,
            microphone: lock(&stage.microphone).clone(),
            // Without a sound server there is nothing playing.
            playing: sound::microphones().is_ok(),
            camera,
        },
        hyprland().ok(),
    );
    let recording = match started {
        Ok(recording) => recording,
        Err(error) => {
            let _ = toolbar::come_back(context);
            return Err(error);
        }
    };
    context
        .state
        .log
        .info(&format!("[recording] started: {}", recording.describe()));
    *lock(&stage.active) = Some(Active { recording, files });
    watch(context.app.clone(), Arc::clone(&context.state))?;
    tray::recording(context, true);
    Ok(Value::Null)
}

/// Tells the toolbar when the recording cannot go on.
fn watch(app: AppHandle, state: Arc<State>) -> Result<()> {
    threads::spawn("sf-watch", Role::Background, move || {
        loop {
            std::thread::sleep(Duration::from_millis(200));
            let held = lock(&state.stage.active);
            let Some(active) = held.as_ref() else { return };
            if active.recording.stop_pressed() {
                let _ = app.emit_to(TOOLBAR, "recording:stop-requested", ());
            }
            let Some(ended) = active.recording.ended() else {
                continue;
            };
            drop(held);
            if let Ended::Failed(error) = &ended {
                state.log.error(&format!("[recording] stopped: {error}"));
            }
            let _ = app.emit_to(
                TOOLBAR,
                "recording:source-lost",
                json!({ "reason": "display-removed" }),
            );
            return;
        }
    })?;
    Ok(())
}

pub fn pause(context: &Context, _call: &Call) -> Result<Value> {
    if let Some(active) = lock(&context.state.stage.active).as_ref() {
        active.recording.pause();
    }
    Ok(Value::Null)
}

pub fn resume(context: &Context, _call: &Call) -> Result<Value> {
    if let Some(active) = lock(&context.state.stage.active).as_ref() {
        active.recording.resume();
    }
    Ok(Value::Null)
}

pub fn stop(context: &Context, _call: &Call) -> Result<Value> {
    let Some(active) = lock(&context.state.stage.active).take() else {
        bail!("Nothing is being recorded");
    };
    tray::recording(context, false);
    let finished = active.recording.stop()?;
    context.state.log.info(&format!(
        "[recording] {:.2} s, {} pictures, {} late, {} events",
        finished.duration,
        finished.pictures,
        finished.late,
        finished.events.len()
    ));
    if let Some(why) = &finished.blind {
        context
            .state
            .log
            .info(&format!("[recording] no clicks or keys: {why}"));
        if !context.state.told_blind.swap(true, Ordering::Relaxed) {
            crate::system::notify(
                context,
                &format!("Clicks and keys were not recorded: {why}"),
            );
        }
    }
    result(&finished)
}

/// As the toolbar takes it.
fn result(finished: &Finished) -> Result<Value> {
    Ok(json!({
        "mouseData": serde_json::to_value(&finished.events)?,
        "startTime": finished.started,
        "stopTime": finished.started + finished.duration * 1000.0,
        "durationMs": finished.duration * 1000.0,
        "recordingArea": finished.place,
        "captureBoundsTimeline": finished.bounds,
        "hasEmbeddedAudio": finished.has_sound,
        "filePath": finished.file,
        "cameraPath": finished.camera,
    }))
}

pub fn discard(context: &Context, _call: &Call) -> Result<Value> {
    context.state.stage.append.store(false, Ordering::Relaxed);
    let active = lock(&context.state.stage.active).take();
    if let Some(active) = active {
        tray::recording(context, false);
        active.recording.discard();
        for file in active.files {
            let _ = std::fs::remove_file(file);
        }
    }
    toolbar::come_back(context)?;
    Ok(Value::Null)
}

// ── What the windows do meanwhile ──────────────────────────────────────────────

/// Once it has begun, the toolbar has already made way.
pub fn under_way(context: &Context, _call: &Call) -> Result<Value> {
    let hidden = context
        .app
        .get_webview_window(TOOLBAR)
        .and_then(|toolbar| toolbar.is_visible().ok())
        == Some(false);
    if hidden {
        let sees_keys = lock(&context.state.stage.active)
            .as_ref()
            .is_some_and(|active| active.recording.sees_keys());
        let has_tray = lock(&context.state.tray).is_some();
        let how = how_to_stop(sees_keys, has_tray);
        crate::system::notify(context, &format!("Recording started. {how}"));
    }
    Ok(Value::Null)
}

fn how_to_stop(sees_keys: bool, has_tray: bool) -> &'static str {
    match (sees_keys, has_tray) {
        (true, true) => "Press F9 or click the tray icon to stop.",
        (true, false) => "Press F9 to stop.",
        (false, true) => "Click the tray icon to stop.",
        (false, false) => "Run \"screenforge stop\" to stop.",
    }
}

pub fn processing(context: &Context, _call: &Call) -> Result<Value> {
    close_camera_window(context);
    if let Some(toolbar) = context.app.get_webview_window(TOOLBAR) {
        overlay::hide(&toolbar)?;
    }
    context.app.emit_to(MAIN, "recording:processing", ())?;
    windows::raise(&context.app);
    Ok(Value::Null)
}

pub fn finished(context: &Context, call: &Call) -> Result<Value> {
    let result: Value = call.get(0)?;
    end(context);
    context.app.emit_to(MAIN, "recording:load", result)?;
    windows::raise(&context.app);
    Ok(Value::Null)
}

pub fn failed(context: &Context, call: &Call) -> Result<Value> {
    let message: String = call.get(0)?;
    context
        .state
        .log
        .error(&format!("[recording] failed: {message}"));
    end(context);
    context.app.emit_to(MAIN, "recording:failed", message)?;
    windows::raise(&context.app);
    Ok(Value::Null)
}

fn end(context: &Context) {
    tray::recording(context, false);
    close_camera_window(context);
    toolbar::close(context);
}

fn close_camera_window(context: &Context) {
    overlay::close(&context.app, crate::notes::CAMERA);
}

// ── Devices ────────────────────────────────────────────────────────────────────

pub fn microphones(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!(sound::microphones().unwrap_or_default()))
}

/// Starts listening to one, or to the usual one, and tells the toolbar how loud it is.
pub fn open_microphone(context: &Context, call: &Call) -> Result<Value> {
    let wanted: Option<String> = call.get(0)?;
    let found = sound::microphones()?;
    let chosen = found
        .iter()
        .find(|microphone| Some(&microphone.id) == wanted.as_ref())
        .or(found.first())
        .context("No microphone was found")?;
    let ear = Arc::new(Mutex::new(Listener::start(&chosen.id)?));
    let weak = Arc::downgrade(&ear);
    *lock(&context.state.stage.microphone) = Some(ear);
    let app = context.app.clone();
    threads::spawn("sf-level", Role::Background, move || {
        while let Some(ear) = weak.upgrade() {
            let level = lock(&ear).level();
            drop(ear);
            let _ = app.emit_to(TOOLBAR, "devices:level", level);
            std::thread::sleep(Duration::from_millis(50));
        }
    })?;
    Ok(json!({ "id": chosen.id }))
}

pub fn close_microphone(context: &Context, _call: &Call) -> Result<Value> {
    *lock(&context.state.stage.microphone) = None;
    Ok(Value::Null)
}

pub fn cameras(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!(screenforge_capture::camera::cameras()))
}

/// Opens one, or the first, and shows it in its window.
pub fn open_camera(context: &Context, call: &Call) -> Result<Value> {
    let wanted: Option<String> = call.get(0)?;
    let found = screenforge_capture::camera::cameras();
    let chosen = found
        .iter()
        .find(|camera| Some(&camera.id) == wanted.as_ref())
        .or(found.first())
        .context("No camera was found")?;
    // It can be open only once.
    let _ = lock(&context.state.stage.camera).take();
    let camera = Arc::new(screenforge_capture::camera::Camera::open(&chosen.id)?);
    *lock(&context.state.stage.camera) = Some(camera);
    crate::notes::open_camera(context)?;
    Ok(json!({ "id": chosen.id }))
}

pub fn close_camera(context: &Context, _call: &Call) -> Result<Value> {
    close_camera_window(context);
    let _ = lock(&context.state.stage.camera).take();
    Ok(Value::Null)
}

// ── Adding to a recording ──────────────────────────────────────────────────────

pub fn activate_append(context: &Context, _call: &Call) -> Result<Value> {
    context.state.stage.append.store(true, Ordering::Relaxed);
    Ok(Value::Null)
}

pub fn append(context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!(context.state.stage.append.load(Ordering::Relaxed)))
}

pub fn clear_append(context: &Context, _call: &Call) -> Result<Value> {
    context.state.stage.append.store(false, Ordering::Relaxed);
    Ok(Value::Null)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Placement {
    second_crop: Option<PixelRect>,
    target: Option<PixelRect>,
}

/// Two recordings as one, the second fitted to the first.
pub fn concat(context: &Context, call: &Call) -> Result<Value> {
    let (first, second): (PathBuf, PathBuf) = (call.get(0)?, call.get(1)?);
    let placement = call.get::<Option<Placement>>(2)?.unwrap_or_default();
    let folder = context.state.library.data_dir().join("recordings");
    std::fs::create_dir_all(&folder)?;
    let output = folder.join(format!("joined-{}.mp4", unique()?));
    Ffmpeg::find()?.join(&Joined {
        first,
        second,
        second_crop: placement.second_crop,
        target: placement.target,
        output: output.clone(),
    })?;
    Ok(json!(output))
}

/// Writes a recording again, in its place: for one no decoder reads any more.
pub fn reencode(context: &Context, call: &Call) -> Result<Value> {
    let file: PathBuf = call.get(0)?;
    let data = context.state.library.data_dir().canonicalize()?;
    let there = file.canonicalize()?;
    if !there.starts_with(data) {
        bail!("that recording is not the library's");
    }
    let ffmpeg = Ffmpeg::find()?;
    let partial = there.with_extension(format!("{}.mp4", unique()?));
    let written = ffmpeg.write_again(&there, &partial);
    if let Err(error) = written.and_then(|()| Ok(std::fs::rename(&partial, &there)?)) {
        let _ = std::fs::remove_file(&partial);
        return Err(error);
    }
    Ok(json!(file))
}

/// Removes recordings no project was made of, some days later.
pub fn forget_old(state: &State) {
    const DAYS: u64 = 7;
    let Ok(entries) = std::fs::read_dir(state.library.data_dir().join("recordings")) else {
        return;
    };
    for entry in entries.flatten() {
        let age = entry
            .metadata()
            .and_then(|data| data.modified())
            .ok()
            .and_then(|modified| modified.elapsed().ok());
        if age.is_some_and(|age| age > Duration::from_secs(DAYS * 24 * 3600)) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finished_recording_is_as_the_toolbar_takes_it() {
        let finished = Finished {
            file: "/r.mp4".into(),
            duration: 2.5,
            started: 1000.0,
            events: Vec::new(),
            place: Rect {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
            bounds: None,
            has_sound: true,
            camera: None,
            pictures: 150,
            late: 0,
            blind: None,
        };
        let result = result(&finished).unwrap();
        assert_eq!(result["stopTime"], 3500.0);
        assert_eq!(result["recordingArea"]["height"], 4.0);
        assert_eq!(result["captureBoundsTimeline"], Value::Null);
        assert_eq!(result["filePath"], "/r.mp4");
    }
}
