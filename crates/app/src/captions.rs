//! Captions: transcription, and subtitles as a file.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context as _, Result, anyhow, bail};
use screenforge_captions::{Device, Model, Request, Stage, transcribe as listen};
use screenforge_core::paths;
use serde_json::{Value, json};
use tauri_plugin_dialog::DialogExt;

use crate::call::Call;
use crate::files;
use crate::router::Context;
use crate::state::{claim, lock};

fn model(name: &str) -> Result<Model> {
    Model::parse(name).with_context(|| format!("{name} is not a caption model"))
}

pub fn model_status(context: &Context, call: &Call) -> Result<Value> {
    let model = model(&call.get::<String>(0)?)?;
    Ok(json!({ "cached": model.is_here(&models(context)) }))
}

fn models(context: &Context) -> std::path::PathBuf {
    context.state.library.data_dir().join(paths::MODELS)
}

pub fn transcribe(context: &Context, call: &Call) -> Result<Value> {
    let recording: std::path::PathBuf = call.get(0)?;
    let model = model(&call.get::<String>(1)?)?;
    let language: String = call.get(2)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let Some(_running) = claim(&context.state.transcribing, Arc::clone(&cancel)) else {
        bail!("Captions are already being made");
    };
    let mut last = -1;
    let heard = listen(
        &Request {
            recording: &recording,
            model,
            language: Some(language.as_str()).filter(|code| *code != "auto"),
            models: &models(context),
            device: Device::Gpu,
        },
        &cancel,
        &mut |stage, done| {
            let percent = (done * 100.0) as i32;
            if percent != last {
                last = percent;
                let stage = match stage {
                    Stage::Model => "model-load",
                    Stage::Transcribing => "transcribing",
                };
                context.tell(
                    "captions:progress",
                    json!({ "stage": stage, "progress": done }),
                );
            }
        },
    )?;
    context.state.log.info(&format!(
        "[captions] {} lines, {} on {}",
        heard.captions.len(),
        model.name(),
        heard.device
    ));
    Ok(serde_json::to_value(heard.captions)?)
}

pub fn cancel(context: &Context, _call: &Call) -> Result<Value> {
    if let Some(running) = lock(&context.state.transcribing).as_ref() {
        running.store(true, Ordering::Relaxed);
    }
    Ok(Value::Null)
}

pub fn export_srt(context: &Context, call: &Call) -> Result<Value> {
    let text: String = call.get(0)?;
    let name: String = call.get(1)?;
    let picked = context
        .app
        .dialog()
        .file()
        .set_title("Save subtitles")
        .add_filter("SubRip Subtitle", &["srt"])
        .set_file_name(files::with_extension(&name, "srt"))
        .blocking_save_file();
    let Some(picked) = picked else {
        return Ok(Value::Null);
    };
    let path = picked.into_path().map_err(|error| anyhow!("{error}"))?;
    let path = files::ending_in(path, "srt");
    std::fs::write(&path, text).with_context(|| format!("writing {}", path.display()))?;
    Ok(json!(path))
}
