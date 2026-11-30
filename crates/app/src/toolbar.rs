//! The toolbar's window: over all of a monitor, letting clicks through everywhere but the toolbar.

use anyhow::Result;
use screenforge_hypr::Rect;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use tauri::Manager;

use crate::call::Call;
use crate::overlay::{self, Keys, Part, Place, Spec};
use crate::pickers::pointed_at;
use crate::router::Context;
use crate::sources::hyprland;
use crate::state::lock;
use crate::windows::MAIN;

pub const TOOLBAR: &str = "toolbar";

/// Opens it on the monitor that has the pointer.
pub fn open(context: &Context) -> Result<()> {
    if hyprland().is_err() {
        crate::system::notify(
            context,
            "Recording needs Hyprland. You can import a video instead.",
        );
        return Ok(());
    }
    if let Some(main) = context.app.get_webview_window(MAIN) {
        main.hide()?;
    }
    let area = {
        let hyprland = hyprland()?;
        let monitors = hyprland.monitors()?;
        pointed_at(&monitors, hyprland.pointer().ok()).map(|monitor| monitor.area())
    };
    *lock(&context.state.stage.toolbar_on) = area;
    let already = context.app.get_webview_window(TOOLBAR);
    let size = area.map_or((1280.0, 720.0), |area| (area.width, area.height));
    let window = overlay::open(
        &context.app,
        &context.state,
        &Spec {
            label: TOOLBAR,
            page: "toolbar",
            title: "ScreenforgeToolbar",
            monitor: area,
            place: Place::Everywhere,
            size,
            keys: Keys::None,
        },
    )?;
    match (already, area) {
        (Some(_), Some(area)) => overlay::move_to(&window, area)?,
        // Until the page says where the toolbar is, nothing of it is in the way.
        (None, _) => overlay::set_input(&window, Some(Vec::new()))?,
        (Some(_), None) => {}
    }
    Ok(())
}

pub fn close(context: &Context) {
    overlay::close(&context.app, TOOLBAR);
    let stage = &context.state.stage;
    stage.busy.store(false, Ordering::Relaxed);
    *lock(&stage.toolbar_parts) = Default::default();
    *lock(&stage.microphone) = None;
    let _ = lock(&stage.camera).take();
}

/// Gets it out of the picture of a monitor: to another one, or out of sight.
pub fn make_way(context: &Context, recorded: Option<Rect>) -> Result<()> {
    let Some(window) = context.app.get_webview_window(TOOLBAR) else {
        return Ok(());
    };
    let Some(recorded) = recorded else {
        // A window is recorded without what is over it.
        return Ok(());
    };
    let stage = &context.state.stage;
    if *lock(&stage.toolbar_on) != Some(recorded) {
        return Ok(());
    }
    let others: Vec<_> = hyprland()?
        .monitors()?
        .iter()
        .map(|monitor| monitor.area())
        .filter(|area| *area != recorded)
        .collect();
    let nearest = others.into_iter().min_by(|a, b| {
        let far = |area: &Rect| (area.x - recorded.x).hypot(area.y - recorded.y);
        far(a).total_cmp(&far(b))
    });
    match nearest {
        Some(area) => {
            overlay::move_to(&window, area)?;
            *lock(&stage.toolbar_on) = Some(area);
        }
        None => overlay::hide(&window)?,
    }
    Ok(())
}

/// Shows it again after it made way.
pub fn come_back(context: &Context) -> Result<()> {
    if let Some(window) = context.app.get_webview_window(TOOLBAR) {
        overlay::show(&window)?;
        apply(context)?;
    }
    Ok(())
}

pub fn layout(_context: &Context, _call: &Call) -> Result<Value> {
    Ok(json!("overlay"))
}

/// Where in its window the toolbar is.
pub fn set_shape(context: &Context, call: &Call) -> Result<Value> {
    lock(&context.state.stage.toolbar_parts).0 = call.get::<Vec<Part>>(0)?;
    apply(context)?;
    Ok(Value::Null)
}

/// Whether the pointer is on the toolbar, or a menu of it is open: all of the window is then its.
pub fn set_interactive(context: &Context, call: &Call) -> Result<Value> {
    lock(&context.state.stage.toolbar_parts).1 = call.get(0)?;
    apply(context)?;
    Ok(Value::Null)
}

fn apply(context: &Context) -> Result<()> {
    let Some(window) = context.app.get_webview_window(TOOLBAR) else {
        return Ok(());
    };
    let (parts, whole) = lock(&context.state.stage.toolbar_parts).clone();
    overlay::set_input(&window, (!whole).then_some(parts))
}

pub fn show(context: &Context, _call: &Call) -> Result<Value> {
    open(context)?;
    Ok(Value::Null)
}

/// The editor, instead of the toolbar.
pub fn show_main(context: &Context, _call: &Call) -> Result<Value> {
    close(context);
    crate::windows::raise(&context.app);
    Ok(Value::Null)
}

/// Out of sight, but for the tray.
pub fn put_away(context: &Context, _call: &Call) -> Result<Value> {
    close(context);
    if let Some(main) = context.app.get_webview_window(MAIN) {
        main.hide()?;
    }
    Ok(Value::Null)
}

/// Whether the toolbar is counting down, recording or saving.
pub fn set_busy(context: &Context, call: &Call) -> Result<Value> {
    context
        .state
        .stage
        .busy
        .store(call.get(0)?, Ordering::Relaxed);
    Ok(Value::Null)
}
