//! Picking on the screen itself: which monitor, which window, what area. Each monitor is covered
//! with an overlay of its own.

use std::sync::mpsc::channel;
use std::time::Duration;

use anyhow::{Context as _, Result};
use screenforge_hypr::{Monitor, Point, Rect, Target, targets};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::Manager;

use crate::call::Call;
use crate::overlay::{self, Keys, Place, Spec};
use crate::router::Context;
use crate::sources::{describe, hyprland};
use crate::stage::{Pick, Picked, Shown};
use crate::state::lock;
use crate::toolbar::{self, TOOLBAR};

/// Longer than anyone takes over it; past that the overlays are in the way.
const PATIENCE: Duration = Duration::from_secs(10 * 60);

/// Covers the monitors `wanted` and waits for a pick. None when it is called off.
fn pick(
    context: &Context,
    page: &str,
    purpose: &str,
    wanted: impl Fn(&Monitor) -> bool,
) -> Result<Option<Picked>> {
    if lock(&context.state.stage.pick).is_some() {
        return Ok(None);
    }
    let monitors = hyprland()?.monitors()?;
    let shown: Vec<_> = monitors
        .iter()
        .filter(|monitor| wanted(monitor))
        .map(|monitor| {
            let shown = Shown {
                id: monitor.id,
                area: monitor.area(),
            };
            (format!("picker-{}", monitor.id), shown, monitor.focused)
        })
        .collect();
    let (answer, answered) = channel();
    *lock(&context.state.stage.pick) = Some(Pick {
        shown: shown
            .iter()
            .map(|(label, shown, _)| (label.clone(), shown.clone()))
            .collect(),
        purpose: purpose.to_owned(),
        answer,
    });
    // In the way of what is picked.
    let toolbar = context.app.get_webview_window(TOOLBAR);
    let hidden = toolbar.filter(|toolbar| toolbar.is_visible().unwrap_or(false));
    if let Some(toolbar) = &hidden {
        overlay::hide(toolbar)?;
    }
    let result = (|| {
        for (label, covered, focused) in &shown {
            overlay::open(
                &context.app,
                &context.state,
                &Spec {
                    label,
                    page,
                    title: "Screenforge",
                    monitor: Some(covered.area),
                    place: Place::Everywhere,
                    size: (covered.area.width, covered.area.height),
                    // Only one can have the keyboard: the monitor that had it.
                    keys: if *focused || shown.len() == 1 {
                        Keys::All
                    } else {
                        Keys::None
                    },
                },
            )?;
        }
        Ok(answered.recv_timeout(PATIENCE).unwrap_or(None))
    })();
    *lock(&context.state.stage.pick) = None;
    for (label, ..) in &shown {
        overlay::close(&context.app, label);
    }
    if hidden.is_some() {
        toolbar::come_back(context)?;
    }
    result
}

/// Answers the pick under way, if there is one.
fn answer(context: &Context, picked: impl FnOnce(&Pick) -> Option<Picked>) {
    if let Some(pick) = lock(&context.state.stage.pick).as_ref() {
        let _ = pick.answer.send(picked(pick));
    }
}

pub fn cancel(context: &Context, _call: &Call) -> Result<Value> {
    answer(context, |_| None);
    Ok(Value::Null)
}

/// What the overlay that asks covers.
fn covered<'a>(context: &Context, pick: &'a Pick) -> Option<(usize, &'a Shown)> {
    pick.shown
        .iter()
        .enumerate()
        .find(|(_, (label, _))| *label == context.window)
        .map(|(index, (_, shown))| (index, shown))
}

// ── Monitors ───────────────────────────────────────────────────────────────────

pub fn display(context: &Context, call: &Call) -> Result<Value> {
    let purpose: String = call.get(0)?;
    let picked = pick(context, "display-picker", &purpose, |_| true)?;
    Ok(match picked {
        Some(Picked::Display(id)) => json!(id),
        _ => Value::Null,
    })
}

pub fn display_target(context: &Context, _call: &Call) -> Result<Value> {
    let held = lock(&context.state.stage.pick);
    let Some((pick, (index, shown))) = held
        .as_ref()
        .and_then(|pick| covered(context, pick).map(|found| (pick, found)))
    else {
        return Ok(Value::Null);
    };
    let (id, count, purpose) = (shown.id, pick.shown.len(), pick.purpose.clone());
    drop(held);
    let monitors = hyprland()?.monitors()?;
    let monitor = monitors
        .iter()
        .find(|monitor| monitor.id == id)
        .context("that monitor is gone")?;
    Ok(json!({
        "display": describe(monitor),
        "number": index + 1,
        "count": count,
        "purpose": purpose,
    }))
}

/// The monitor of the overlay that asks, or the one with a number: keys go to one overlay only.
pub fn confirm_display(context: &Context, call: &Call) -> Result<Value> {
    let number: Option<usize> = call.get(0)?;
    answer(context, |pick| {
        let shown = match number {
            Some(number) => pick
                .shown
                .get(number.checked_sub(1)?)
                .map(|(_, shown)| shown),
            None => covered(context, pick).map(|(_, shown)| shown),
        };
        Some(Picked::Display(shown?.id))
    });
    Ok(Value::Null)
}

// ── Areas ──────────────────────────────────────────────────────────────────────

/// Drawn on a monitor, or on whichever of them it is drawn.
pub fn area(context: &Context, call: &Call) -> Result<Value> {
    let purpose: Option<String> = call.get(0)?;
    let display: Option<i64> = call.get(1)?;
    select_area(context, purpose.as_deref() == Some("screenshot"), display)
}

pub fn select_area(context: &Context, screenshot: bool, display: Option<i64>) -> Result<Value> {
    let page = if screenshot {
        "area-selector-screenshot"
    } else {
        "area-selector"
    };
    let picked = pick(context, page, "area", |monitor| {
        display.is_none_or(|id| monitor.id == id)
    })?;
    Ok(match picked {
        Some(Picked::Area(area)) => area,
        _ => Value::Null,
    })
}

pub fn confirm_area(context: &Context, call: &Call) -> Result<Value> {
    let drawn: Rect = call.get(0)?;
    answer(context, |pick| {
        let (_, shown) = covered(context, pick)?;
        Some(Picked::Area(json!({
            "x": drawn.x,
            "y": drawn.y,
            "width": drawn.width,
            "height": drawn.height,
            "display": {
                "id": shown.id,
                "width": shown.area.width.round(),
                "height": shown.area.height.round(),
            },
        })))
    });
    Ok(Value::Null)
}

/// An area as the selector gives it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Drawn {
    #[serde(flatten)]
    pub area: Rect,
    pub display: Option<On>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct On {
    pub id: i64,
    pub width: f64,
    pub height: f64,
}

impl Drawn {
    /// The monitor it is on, and the part of it, in fractions. Refused when the monitor changed
    /// since, as the area is then somewhere else on it.
    pub fn on<'a>(&self, monitors: &'a [Monitor]) -> Result<(&'a Monitor, Rect)> {
        let on = self.display.as_ref().context("the area has no monitor")?;
        let monitor = monitors
            .iter()
            .find(|monitor| monitor.id == on.id)
            .context("The display the area was selected on is gone")?;
        let whole = monitor.area();
        let same = (whole.width.round() - on.width).abs() < 2.0
            && (whole.height.round() - on.height).abs() < 2.0;
        if !same || self.area.width < 1.0 || self.area.height < 1.0 {
            anyhow::bail!("The display the area was selected on has changed");
        }
        Ok((
            monitor,
            Rect {
                x: self.area.x / whole.width,
                y: self.area.y / whole.height,
                width: self.area.width / whole.width,
                height: self.area.height / whole.height,
            },
        ))
    }
}

// ── Windows ────────────────────────────────────────────────────────────────────

/// A window, pointed at. Its source id.
pub fn window(context: &Context, _call: &Call) -> Result<Value> {
    Ok(match pick(context, "window-picker", "window", |_| true)? {
        Some(Picked::Window(address)) => json!(format!("window:{address}")),
        _ => Value::Null,
    })
}

/// The windows the overlay that asks covers, topmost first, in its coordinates.
pub fn windows_under(context: &Context, _call: &Call) -> Result<Value> {
    let Some(cover) = lock(&context.state.stage.pick)
        .as_ref()
        .and_then(|pick| covered(context, pick).map(|(_, shown)| shown.area))
    else {
        return Ok(json!([]));
    };
    let hyprland = hyprland()?;
    let open = targets(
        &hyprland.monitors()?,
        &hyprland.windows()?,
        i64::from(std::process::id()),
    );
    Ok(under(&open, cover))
}

fn under(open: &[Target], cover: Rect) -> Value {
    open.iter()
        .filter_map(|target| match target {
            Target::Window {
                address,
                app,
                title,
                area,
                ..
            } => {
                let seen = area.intersection(&cover)?;
                Some(json!({
                    "address": address, "app": app, "title": title,
                    "x": seen.x - cover.x, "y": seen.y - cover.y,
                    "width": seen.width, "height": seen.height,
                }))
            }
            Target::Monitor { .. } => None,
        })
        .collect()
}

pub fn confirm_window(context: &Context, call: &Call) -> Result<Value> {
    let address: String = call.get(0)?;
    answer(context, |_| Some(Picked::Window(address)));
    Ok(Value::Null)
}

/// The monitor that has the pointer.
pub fn pointed_at(monitors: &[Monitor], pointer: Option<Point>) -> Option<&Monitor> {
    let pointed = pointer.and_then(|pointer| {
        monitors
            .iter()
            .find(|monitor| monitor.area().contains(pointer))
    });
    pointed
        .or_else(|| monitors.iter().find(|monitor| monitor.focused))
        .or(monitors.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(id: i64, width: f64) -> Monitor {
        serde_json::from_value(json!({
            "id": id, "name": format!("DP-{id}"), "x": 0, "y": 0, "width": width, "height": 1000,
            "scale": 1, "activeWorkspace": { "id": 1 }
        }))
        .unwrap()
    }

    fn drawn(id: i64) -> Drawn {
        serde_json::from_value(json!({
            "x": 100, "y": 250, "width": 500, "height": 500,
            "display": { "id": id, "width": 2000, "height": 1000 }
        }))
        .unwrap()
    }

    #[test]
    fn an_area_is_a_part_of_its_monitor() {
        let monitors = [monitor(1, 2000.0), monitor(2, 1000.0)];
        let (found, part) = drawn(1).on(&monitors).unwrap();
        assert_eq!(found.id, 1);
        assert_eq!(
            (part.x, part.y, part.width, part.height),
            (0.05, 0.25, 0.25, 0.5)
        );
        // Gone, and another size by now.
        assert!(drawn(3).on(&monitors).is_err());
        assert!(drawn(2).on(&monitors).is_err());
    }

    #[test]
    fn windows_are_placed_on_the_overlay_that_covers_them() {
        let window = Target::Window {
            address: "0x1".into(),
            stable_id: String::new(),
            app: "app".into(),
            title: "title".into(),
            area: Rect {
                x: 1900.0,
                y: 10.0,
                width: 100.0,
                height: 100.0,
            },
            monitor: "DP-1".into(),
        };
        let cover = Rect {
            x: 1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        };
        let found = under(&[window], cover);
        assert_eq!(found[0]["x"], 0.0);
        assert_eq!(found[0]["width"], 80.0);
        assert_eq!(found[0]["y"], 10.0);
    }
}
