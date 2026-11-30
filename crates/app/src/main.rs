//! The Screenforge app: the pages in a webview, and everything they ask for.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod call;
mod captions;
mod export;
mod files;
mod log;
mod media;
mod projects;
mod router;
mod state;
mod system;
mod windows;

use std::sync::Arc;

use tauri::ipc::{InvokeBody, InvokeResponseBody, Request, Response};
use tauri::{AppHandle, Manager, WebviewWindow};

use crate::call::Call;
use crate::router::Context;
use crate::state::State;

/// Everything a page asks for comes through here.
#[tauri::command]
async fn bridge(
    app: AppHandle,
    window: WebviewWindow,
    state: tauri::State<'_, Arc<State>>,
    request: Request<'_>,
) -> Result<Response, String> {
    let message = match request.body() {
        InvokeBody::Raw(bytes) => bytes.clone(),
        // How bytes arrive when the webview's fast path is not there.
        InvokeBody::Json(value) => {
            serde_json::from_value(value.clone()).map_err(|error| error.to_string())?
        }
    };
    let context = Context {
        app,
        window: window.label().to_owned(),
        state: Arc::clone(&state),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let call = Call::unpack(&message)?;
        drop(message);
        let answer = router::handler(&call.channel).and_then(|handle| handle(&context, &call));
        if let Err(error) = &answer {
            let text = format!("[{}] {error:#}", call.channel);
            context.state.log.error(&text);
        }
        answer
    })
    .await
    .map_err(|error| format!("it crashed: {error}"))?
    .map(|value| Response::new(InvokeResponseBody::Json(value.to_string())))
    .map_err(|error| format!("{error:#}"))
}

fn main() {
    let app = tauri::Builder::default()
        // First, so that a second start only raises the window of this one.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            windows::raise(app);
        }))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![bridge])
        .setup(|app| {
            let state = Arc::new(State::open(windows::ui_font())?);
            state.log.info(&format!(
                "[app] Screenforge {} started",
                env!("CARGO_PKG_VERSION")
            ));
            app.manage(Arc::clone(&state));
            windows::open_main(app.handle(), &state)?;
            Ok(())
        })
        .run(tauri::generate_context!());
    if let Err(error) = app {
        eprintln!("Screenforge could not start: {error}");
        std::process::exit(1);
    }
}
