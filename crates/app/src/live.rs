//! Edits from outside, such as Claude's: made in the editor when the project is open there, where
//! they are seen at once and can be undone, and on disk otherwise.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow, bail};
use screenforge_core::live::{Request, listen};
use screenforge_core::project::Project;
use screenforge_core::{EditOperation, apply_edits};
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter};

use crate::call::Call;
use crate::router::Context;
use crate::state::{State, lock};
use crate::windows::MAIN;

/// What the editor answers: nothing when the project is not open in it.
type Answer = Result<Option<Value>, String>;

#[derive(Default)]
pub struct Live {
    /// Whether the editor listens.
    ready: AtomicBool,
    last: AtomicU64,
    waiting: Mutex<HashMap<u64, SyncSender<Answer>>>,
}

pub fn start(app: &AppHandle, state: &Arc<State>) {
    let (app, held) = (app.clone(), Arc::clone(state));
    let data = state.library.data_dir().to_owned();
    if let Err(error) = listen(&data, move |request| answer(&app, &held, &request)) {
        state
            .log
            .error(&format!("[live] no edits from outside: {error:#}"));
    }
}

fn answer(app: &AppHandle, state: &State, request: &Request) -> Result<Value> {
    if let Some(answer) = ask_editor(app, state, request)? {
        return Ok(answer);
    }
    let library = &state.library;
    let answer = match request {
        Request::Flush { .. } => return Ok(json!({ "open": false })),
        Request::Edit {
            project,
            revision,
            operations,
        } => serde_json::to_value(library.edit(project, revision, operations)?)?,
        Request::Undo { project } => json!({ "revision": library.undo_edit(project)? }),
    };
    // The editor's list of projects holds them as they were.
    app.emit_to(MAIN, "live:changed", ())?;
    Ok(answer)
}

/// None when the editor does not have the project open.
fn ask_editor(app: &AppHandle, state: &State, request: &Request) -> Result<Option<Value>> {
    let live = &state.live;
    if !live.ready.load(Ordering::Relaxed) {
        return Ok(None);
    }
    let number = live.last.fetch_add(1, Ordering::Relaxed);
    let (sender, receiver) = sync_channel(1);
    lock(&live.waiting).insert(number, sender);
    let mut asked = serde_json::to_value(request)?;
    asked["number"] = json!(number);
    app.emit_to(MAIN, "live:request", asked)?;
    let answer = receiver.recv_timeout(Duration::from_secs(20));
    lock(&live.waiting).remove(&number);
    answer
        .context("the editor does not answer")?
        .map_err(|why| anyhow!(why))
}

pub fn ready(context: &Context, _call: &Call) -> Result<Value> {
    if context.window == MAIN {
        context.state.live.ready.store(true, Ordering::Relaxed);
    }
    Ok(Value::Null)
}

/// The editor's answer to a request: a value, null when the project is not open, or what is wrong.
pub fn answered(context: &Context, call: &Call) -> Result<Value> {
    let number: u64 = call.get(0)?;
    let value: Option<Value> = call.get(1)?;
    let error: Option<String> = call.get(2)?;
    if let Some(waiting) = lock(&context.state.live.waiting).remove(&number) {
        let _ = waiting.try_send(match error {
            Some(error) => Err(error),
            None => Ok(value),
        });
    }
    Ok(Value::Null)
}

/// What edits make of a project as the editor has it.
pub fn apply(context: &Context, call: &Call) -> Result<Value> {
    let mut project: Project = call.get(0)?;
    let operations: Vec<EditOperation> = call.get(1)?;
    let revision: String = call.get(2)?;
    let found = context.state.library.revision(&project.id)?;
    if found != revision {
        bail!(
            "the project was saved again since you read it (now revision {found}, you had \
             {revision}); read it again and redo the edit"
        );
    }
    let done = apply_edits(&mut project, &operations)?;
    let duration = project.timeline_duration();
    Ok(json!({ "project": project, "done": done, "duration": duration }))
}

/// Saves what edits made of it, keeping the version before.
pub fn save(context: &Context, call: &Call) -> Result<Value> {
    let mut project: Project = call.get(0)?;
    let revision: String = call.get(1)?;
    context.state.library.save_edit(&mut project, &revision)?;
    Ok(serde_json::to_value(project)?)
}

/// Takes the last edit back on disk, and says what that leaves.
pub fn undo(context: &Context, call: &Call) -> Result<Value> {
    let id: String = call.get(0)?;
    let library = &context.state.library;
    library.undo_edit(&id)?;
    Ok(serde_json::to_value(library.load(&id)?)?)
}
