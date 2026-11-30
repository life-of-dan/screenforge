//! The window a first start opens, before the editor.

use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value, json};
use tauri::{
    AppHandle, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent,
};

use crate::actions::{self, Action};
use crate::call::Call;
use crate::router::Context;
use crate::state::State;
use crate::windows;

pub const ONBOARDING: &str = "onboarding";

const WIDTH: f64 = 600.0;
/// Its first step's, so that the first picture is of the right size.
const FIRST_HEIGHT: f64 = 568.0;

/// Whether this start should open it. Those who used Screenforge before it existed never see it.
pub fn is_due(state: &State) -> bool {
    let record = &state.settings.load()["onboarding"];
    if record["completed"] == true {
        return false;
    }
    let resumes = record["resumeStep"].is_string();
    if state.ran_before && !resumes {
        complete(state);
        return false;
    }
    true
}

fn complete(state: &State) {
    let done = json!({ "onboarding": { "completed": true } });
    if let Err(error) = state.settings.save(&done) {
        let text = format!("[onboarding] could not be marked done: {error:#}");
        state.log.error(&text);
    }
}

pub fn open(app: &AppHandle, state: &Arc<State>) -> Result<WebviewWindow> {
    let page = WebviewUrl::App("index.html#onboarding".into());
    let builder = WebviewWindowBuilder::new(app, ONBOARDING, page)
        .title("Screenforge")
        .inner_size(WIDTH, FIRST_HEIGHT)
        .decorations(false)
        .center()
        .background_color(tauri::window::Color(11, 11, 13, 255));
    let window = windows::page_of_the_app(builder, state)?.build()?;
    fit(&window, FIRST_HEIGHT);
    let (app, state) = (app.clone(), Arc::clone(state));
    window.on_window_event(move |event| {
        // However it is closed, the editor opens, and before this last window is gone.
        if matches!(event, WindowEvent::CloseRequested { .. }) {
            end(&app, &state);
        }
    });
    Ok(window)
}

/// The first start is over: the editor opens, if it has not.
fn end(app: &AppHandle, state: &State) {
    complete(state);
    if app.get_webview_window(windows::MAIN).is_none()
        && let Err(error) = windows::open_main(app, state)
    {
        let text = format!("[onboarding] the editor could not open: {error:#}");
        state.log.error(&text);
    }
}

/// A window of one size, which Hyprland leaves floating.
fn fit(window: &WebviewWindow, height: f64) {
    let size = LogicalSize::new(WIDTH, height);
    let _ = window.set_min_size(Some(size));
    let _ = window.set_max_size(Some(size));
    let _ = window.set_size(size);
}

pub fn get_state(_context: &Context, _call: &Call) -> Result<Value> {
    // Nothing has to be allowed on Linux, so there is no step to come back to.
    Ok(json!({ "platform": "linux", "resumeStep": null }))
}

pub fn resize(context: &Context, call: &Call) -> Result<Value> {
    let height: f64 = call.get(0)?;
    if let Some(window) = context.app.get_webview_window(ONBOARDING)
        && height.is_finite()
    {
        fit(&window, height.round().clamp(480.0, 900.0));
    }
    Ok(Value::Null)
}

pub fn finish(context: &Context, call: &Call) -> Result<Value> {
    let outcome: String = call.get(0)?;
    end(&context.app, &context.state);
    if let Some(window) = context.app.get_webview_window(ONBOARDING) {
        window.close()?;
    }
    if outcome == "record" {
        actions::run(
            context.app.clone(),
            Arc::clone(&context.state),
            Action::Record,
        );
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_first_start_opens_it() {
        let dir = tempfile::tempdir().unwrap();
        let fresh = State::open_in(dir.path().join("data")).unwrap();
        assert!(is_due(&fresh));
        // Not answered yet, so the next start asks again.
        assert!(is_due(&fresh));
        complete(&fresh);
        assert!(!is_due(&fresh));
    }

    #[test]
    fn those_who_were_here_before_do_not_see_it() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("presets.json"), "[]").unwrap();
        let state = State::open_in(dir.path().to_owned()).unwrap();
        assert!(!is_due(&state));
        assert_eq!(state.settings.load()["onboarding"]["completed"], true);
    }
}
