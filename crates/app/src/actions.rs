//! What can be asked of the app from outside its windows: the tray, shortcuts, and starting it again
//! with a word of what to do (`screenforge record`).

use std::sync::Arc;
use std::sync::atomic::Ordering;

use anyhow::Result;
use screenforge_capture::shortcuts::Shortcuts;
use tauri::{AppHandle, Emitter, Manager};

use crate::call::Call;
use crate::router::Context;
use crate::state::{State, lock};
use crate::toolbar::{self, TOOLBAR};
use crate::windows::{self, MAIN};
use crate::{files, screenshot};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Open,
    Record,
    Stop,
    Pause,
    Screenshot,
    Import,
    Quit,
}

const WORDS: [(&str, Action); 7] = [
    ("open", Action::Open),
    ("record", Action::Record),
    ("stop", Action::Stop),
    ("pause", Action::Pause),
    ("screenshot", Action::Screenshot),
    ("import", Action::Import),
    ("quit", Action::Quit),
];

/// What can be bound to keys in Hyprland, as `screenforge:record`.
const SHORTCUTS: &[(&str, &str)] = &[
    ("record", "Open the recording toolbar"),
    ("stop", "Stop recording"),
    ("pause", "Pause or go on recording"),
    ("screenshot", "Take a screenshot of an area"),
];

/// The action that a word on the command line asks for.
pub fn of_words<'a>(words: impl IntoIterator<Item = &'a str>) -> Option<Action> {
    words.into_iter().find_map(of_word)
}

fn of_word(word: &str) -> Option<Action> {
    let word = word.trim_start_matches('-');
    WORDS
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, action)| *action)
}

/// Runs an action on a thread of its own.
pub fn run(app: AppHandle, state: Arc<State>, action: Action) {
    let _ = std::thread::Builder::new()
        .name("sf-action".into())
        .spawn(move || {
            let context = Context {
                app,
                window: "outside".to_owned(),
                state,
            };
            if let Err(error) = perform(&context, action) {
                context.state.log.error(&format!("[{action:?}] {error:#}"));
                crate::system::notify(&context, &format!("{error:#}"));
            }
        });
}

fn perform(context: &Context, action: Action) -> Result<()> {
    let stage = &context.state.stage;
    let recording = lock(&stage.active).is_some();
    let busy = recording || stage.busy.load(Ordering::Relaxed) || lock(&stage.pick).is_some();
    if context.app.get_webview_window(MAIN).is_none() && action != Action::Quit {
        // Still at the first start's window.
        windows::raise(&context.app);
        return Ok(());
    }
    match action {
        Action::Open => windows::raise(&context.app),
        Action::Record if !busy => {
            let open = context.app.get_webview_window(TOOLBAR).is_some();
            toolbar::open(context)?;
            if open {
                let channel = "capture-shortcuts:video-mode-requested";
                context.app.emit_to(TOOLBAR, channel, ())?;
            }
        }
        Action::Stop if recording => {
            context
                .app
                .emit_to(TOOLBAR, "recording:stop-requested", ())?;
        }
        Action::Pause if recording => {
            context
                .app
                .emit_to(TOOLBAR, "recording:pause-requested", ())?;
        }
        Action::Screenshot if !busy => {
            screenshot::take_area(context)?;
        }
        Action::Import if !busy => {
            windows::raise(&context.app);
            let picked = files::import(context, &Call::nothing("import:pick"))?;
            if !picked.is_null() {
                context.app.emit_to(MAIN, "import:trigger", picked)?;
            }
        }
        Action::Quit => context.app.exit(0),
        // What it would interrupt matters more.
        Action::Record | Action::Stop | Action::Pause | Action::Screenshot | Action::Import => {}
    }
    Ok(())
}

/// Offers the shortcuts to Hyprland.
pub fn offer_shortcuts(app: &AppHandle, state: &Arc<State>) {
    let (pressed_app, pressed_state) = (app.clone(), Arc::clone(state));
    let offered = Shortcuts::register(SHORTCUTS, move |name| {
        if let Some(action) = of_word(name) {
            run(pressed_app.clone(), Arc::clone(&pressed_state), action);
        }
    });
    match offered {
        Ok(shortcuts) => *lock(&state.shortcuts) = Some(shortcuts),
        Err(error) => state.log.info(&format!("[shortcuts] none: {error:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_ask_for_actions() {
        assert_eq!(of_words(["screenforge", "record"]), Some(Action::Record));
        assert_eq!(of_words(["screenforge", "--stop"]), Some(Action::Stop));
        assert_eq!(of_words(["screenforge"]), None);
        assert_eq!(of_words(["recording"]), None);
        for (name, _) in SHORTCUTS {
            assert!(of_word(name).is_some(), "{name}");
        }
    }
}
