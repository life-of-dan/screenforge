//! Windows to keep an eye on while recording: the teleprompter, the scenes, the camera.
//!
//! A monitor's recording shows what is on it, and Hyprland can only black that out, so they open on
//! another monitor when there is one.

use anyhow::{Context as _, Result};
use screenforge_hypr::Rect;
use serde_json::{Value, json};
use tauri::{Emitter, Manager};

use crate::call::Call;
use crate::overlay::{self, Keys, Place, Spec};
use crate::router::Context;
use crate::sources::hyprland;
use crate::state::lock;
use crate::toolbar::TOOLBAR;
use crate::windows::MAIN;

pub const TELEPROMPTER: &str = "teleprompter";
pub const SCENES: &str = "scene-overlay";
pub const CAMERA: &str = "camera-preview";

const TELEPROMPTER_SIZE: (f64, f64) = (480.0, 320.0);
const SCENES_WIDTH: f64 = 300.0;
const CAMERA_SIDE: f64 = 200.0;

fn open(context: &Context, label: &str, place: Place, size: (f64, f64), keys: Keys) -> Result<()> {
    let spec = Spec {
        label,
        page: label,
        title: "Screenforge",
        monitor: monitor(context),
        place,
        size,
        keys,
    };
    overlay::open(&context.app, &context.state, &spec)?;
    Ok(())
}

/// The toolbar's monitor, which the recording stays off when it can.
fn monitor(context: &Context) -> Option<Rect> {
    let toolbar = *lock(&context.state.stage.toolbar_on);
    toolbar.or_else(|| {
        let monitors = hyprland().ok()?.monitors().ok()?;
        crate::pickers::pointed_at(&monitors, None).map(|monitor| monitor.area())
    })
}

fn tell(context: &Context, window: &str, channel: &str) {
    let _ = context.app.emit_to(window, channel, ());
}

pub fn toggle_teleprompter(context: &Context, _call: &Call) -> Result<Value> {
    if context.app.get_webview_window(TELEPROMPTER).is_some() {
        close_teleprompter(context);
    } else {
        open(
            context,
            TELEPROMPTER,
            Place::Middle,
            TELEPROMPTER_SIZE,
            Keys::Clicked,
        )?;
        tell(context, TOOLBAR, "teleprompter:ready");
    }
    Ok(Value::Null)
}

fn close_teleprompter(context: &Context) {
    overlay::close(&context.app, TELEPROMPTER);
    for window in [TOOLBAR, SCENES] {
        tell(context, window, "teleprompter:closed");
    }
}

pub fn teleprompter_close(context: &Context, _call: &Call) -> Result<Value> {
    close_teleprompter(context);
    Ok(Value::Null)
}

pub fn scenes_open(context: &Context, _call: &Call) -> Result<Value> {
    let place = Place::At { x: 16.0, y: 64.0 };
    open(context, SCENES, place, (SCENES_WIDTH, 200.0), Keys::Clicked)?;
    for window in [MAIN, TOOLBAR] {
        tell(context, window, "scene-overlay:ready");
    }
    Ok(Value::Null)
}

pub fn scenes_close(context: &Context, _call: &Call) -> Result<Value> {
    if context.app.get_webview_window(SCENES).is_some() {
        overlay::close(&context.app, SCENES);
        for window in [MAIN, TOOLBAR] {
            tell(context, window, "scene-overlay:closed");
        }
    }
    Ok(Value::Null)
}

pub fn scenes_resize(context: &Context, call: &Call) -> Result<Value> {
    let height: f64 = call.get(0)?;
    if let Some(window) = context.app.get_webview_window(SCENES) {
        overlay::resize(&window, SCENES_WIDTH, height.clamp(48.0, 2000.0).round())?;
    }
    Ok(Value::Null)
}

pub fn scene_changed(context: &Context, call: &Call) -> Result<Value> {
    let change: Value = call.get(0)?;
    context
        .app
        .emit_to(MAIN, "scene-overlay:on-scene-updated", change)?;
    Ok(Value::Null)
}

pub fn teleprompter_below(context: &Context, _call: &Call) -> Result<Value> {
    let height = context
        .app
        .get_webview_window(SCENES)
        .and_then(|window| window.inner_size().ok().zip(window.scale_factor().ok()))
        .map_or(200.0, |(size, scale)| f64::from(size.height) / scale);
    let place = Place::At {
        x: 16.0,
        y: 64.0 + height + 8.0,
    };
    open(
        context,
        TELEPROMPTER,
        place,
        TELEPROMPTER_SIZE,
        Keys::Clicked,
    )?;
    for window in [TOOLBAR, SCENES] {
        tell(context, window, "teleprompter:ready");
    }
    Ok(Value::Null)
}

pub fn open_camera(context: &Context) -> Result<()> {
    let place = Place::FromEnd { x: 20.0, y: 60.0 };
    open(
        context,
        CAMERA,
        place,
        (CAMERA_SIDE, CAMERA_SIDE),
        Keys::None,
    )
}

pub fn close_camera(context: &Context, _call: &Call) -> Result<Value> {
    overlay::close(&context.app, CAMERA);
    Ok(Value::Null)
}

/// The camera's last picture, newer than the one the page has.
pub fn camera_picture(context: &Context, call: &Call) -> Result<Value> {
    use base64::Engine;
    let seen: u64 = call.get(0)?;
    let camera = lock(&context.state.stage.camera)
        .clone()
        .context("no camera is open")?;
    Ok(match camera.small_after(seen) {
        Some((number, jpeg)) => json!({
            "number": number,
            "jpeg": base64::engine::general_purpose::STANDARD.encode(jpeg.as_slice()),
        }),
        None => Value::Null,
    })
}

/// Moves the window that asks by as much as it was dragged.
pub fn drag(context: &Context, call: &Call) -> Result<Value> {
    let (x, y): (f64, f64) = (call.get(0)?, call.get(1)?);
    if [TELEPROMPTER, SCENES, CAMERA].contains(&context.window.as_str())
        && let Some(window) = context.app.get_webview_window(&context.window)
    {
        overlay::drag(&window, x, y)?;
    }
    Ok(Value::Null)
}
