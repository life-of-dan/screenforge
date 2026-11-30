//! Exports, drawn by the `render` crate.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result, anyhow, bail};
use screenforge_core::Project;
use screenforge_media::{Ffmpeg, Quality};
use screenforge_render::export::{Format, Options, Resolution, check, export, still};
use serde::Deserialize;
use serde_json::{Value, json};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

use crate::call::Call;
use crate::router::Context;
use crate::state::{claim, lock};
use crate::{files, screenshot};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RenderRequest {
    job_id: String,
    output_path: PathBuf,
    settings: Settings,
    project: Project,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    quality: String,
    format: String,
    resolution: String,
    fps: f64,
    include_audio: bool,
    audio_bitrate_kbps: u32,
}

impl Settings {
    fn options(&self, output: PathBuf) -> Result<Options> {
        Ok(Options {
            output,
            format: match self.format.as_str() {
                "mp4" | "mov" => Format::Mp4,
                "webm" => Format::WebM,
                "gif" => Format::Gif,
                other => bail!("{other} is not a format to export to"),
            },
            resolution: match self.resolution.as_str() {
                "720p" => Resolution::P720,
                "4k" => Resolution::P2160,
                _ => Resolution::P1080,
            },
            fps: self.fps,
            quality: match self.quality.as_str() {
                "fast" => Quality::Fast,
                "high" => Quality::High,
                _ => Quality::Balanced,
            },
            audio: self.include_audio,
            audio_kbps: self.audio_bitrate_kbps,
        })
    }
}

pub fn render(context: &Context, call: &Call) -> Result<Value> {
    let mut request: RenderRequest = call.get(0)?;
    use_font(&mut request.project, context.state.ui_font.as_deref());
    let options = request.settings.options(request.output_path)?;
    check(&request.project)?;
    let cancel = Arc::new(AtomicBool::new(false));
    let job = (request.job_id.clone(), Arc::clone(&cancel));
    let Some(_running) = claim(&context.state.exporting, job) else {
        bail!("Another export is already running");
    };
    let mut told = Instant::now();
    let report = export(&request.project, &options, &cancel, |done, total| {
        if done == total || told.elapsed() > Duration::from_millis(100) {
            told = Instant::now();
            context.tell(
                "export:progress",
                json!({
                    "jobId": request.job_id,
                    "phase": "encoding",
                    "time": done as f64 / options.fps,
                    "duration": total as f64 / options.fps,
                    "percent": done as f64 / total.max(1) as f64,
                }),
            );
        }
    })?;
    context.state.log.info(&format!(
        "[export] {} frames, {}x{} with {} on {} in {:.1} s",
        report.frames,
        report.width,
        report.height,
        report.encoder,
        report.gpu,
        report.took.as_secs_f64()
    ));
    Ok(json!({ "jobId": request.job_id, "outputPath": report.output }))
}

/// A frame of a project, as large as it was recorded, in a file that the page reads and gives back.
pub fn frame(context: &Context, call: &Call) -> Result<Value> {
    let mut project: Project = call.get(0)?;
    let time: f64 = call.get(1)?;
    use_font(&mut project, context.state.ui_font.as_deref());
    let picture = still(&project, time, Resolution::Own)?;
    let file = screenshot::held(context, &picture.png()?)?;
    Ok(json!({ "file": file, "width": picture.width, "height": picture.height }))
}

/// Names the font the pages mean by `system-ui`, which only the desktop's settings say.
fn use_font(project: &mut Project, ui_font: Option<&str>) {
    let captions = project.extra.get_mut("captions");
    let family = captions.and_then(|captions| captions.get_mut("fontFamily"));
    if let (Some(family), Some(ui_font)) = (family, ui_font)
        && family == "system-ui"
    {
        *family = json!(ui_font);
    }
}

pub fn cancel(context: &Context, call: &Call) -> Result<Value> {
    let job: String = call.get(0)?;
    if let Some((running, cancel)) = lock(&context.state.exporting).as_ref()
        && *running == job
    {
        cancel.store(true, Ordering::Relaxed);
    }
    Ok(Value::Null)
}

pub fn suggest_path(context: &Context, call: &Call) -> Result<Value> {
    Ok(json!(suggestion(context, call)?))
}

/// What the dialog starts with, and what is used without one: name, format, folder.
fn suggestion(context: &Context, call: &Call) -> Result<PathBuf> {
    let name: String = call.get(0)?;
    let format: String = call.get(1)?;
    let folder: Option<PathBuf> = call.get(2)?;
    let paths = context.app.path();
    let folder = [
        folder,
        paths.video_dir().ok(),
        paths.download_dir().ok(),
        paths.home_dir().ok(),
    ]
    .into_iter()
    .flatten()
    .find(|folder| folder.is_dir())
    .context("there is no folder to export to")?;
    Ok(folder.join(files::with_extension(&file_name(&name), &format)))
}

/// A project's name as a file's, which can hold no folder.
fn file_name(name: &str) -> String {
    let name: String = name
        .trim()
        .chars()
        .map(|c| {
            if c == '/' || c == '\\' || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    match name.trim_start_matches('.') {
        "" => "screenforge-export".to_owned(),
        name => name.to_owned(),
    }
}

pub fn pick_path(context: &Context, call: &Call) -> Result<Value> {
    let suggested = suggestion(context, call)?;
    let format: String = call.get(1)?;
    let mut dialog = context
        .app
        .dialog()
        .file()
        .set_title("Export Video")
        .add_filter(format.to_uppercase(), &[format.as_str()]);
    if let Some(folder) = suggested.parent() {
        dialog = dialog.set_directory(folder);
    }
    if let Some(name) = suggested.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy());
    }
    let Some(picked) = dialog.blocking_save_file() else {
        return Ok(Value::Null);
    };
    let path = picked.into_path().map_err(|error| anyhow!("{error}"))?;
    Ok(json!(files::ending_in(path, &format)))
}

pub fn file_exists(_context: &Context, call: &Call) -> Result<Value> {
    Ok(json!(call.get::<PathBuf>(0)?.exists()))
}

pub fn reveal(_context: &Context, call: &Call) -> Result<Value> {
    tauri_plugin_opener::reveal_item_in_dir(call.get::<PathBuf>(0)?)?;
    Ok(Value::Null)
}

pub fn probe(_context: &Context, call: &Call) -> Result<Value> {
    Ok(probed(&call.get::<PathBuf>(0)?))
}

fn probed(file: &Path) -> Value {
    match Ffmpeg::find().and_then(|ffmpeg| ffmpeg.probe(file)) {
        Ok(probe) => json!({
            "fps": probe.fps, "width": probe.width, "height": probe.height,
            "duration": probe.duration
        }),
        Err(_) => json!({ "fps": null, "width": null, "height": null, "duration": null }),
    }
}

/// What the export window shows while it runs.
pub fn stats(context: &Context, _call: &Call) -> Result<Value> {
    let job = lock(&context.state.exporting)
        .as_ref()
        .map(|(job, _)| job.clone());
    Ok(json!({
        "jobId": job,
        "phase": "encoding",
        "memoryBytes": memory(),
        "sampledAt": SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |now| now.as_millis() as u64),
    }))
}

/// The memory this process holds. The page's processes and FFmpeg's are not in it.
fn memory() -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = status
        .lines()
        .find_map(|line| line.strip_prefix("VmRSS:"))?;
    let kilobytes: u64 = line.trim().trim_end_matches(" kB").trim().parse().ok()?;
    Some(kilobytes * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(format: &str, resolution: &str) -> Settings {
        serde_json::from_value(json!({
            "quality": "high", "format": format, "resolution": resolution, "fps": 60,
            "includeAudio": true, "audioBitrateKbps": 192, "burnCaptions": true
        }))
        .unwrap()
    }

    #[test]
    fn settings_become_export_options() {
        let options = settings("mp4", "4k").options("/a.mp4".into()).unwrap();
        assert_eq!(options.resolution, Resolution::P2160);
        assert_eq!((options.fps, options.audio_kbps), (60.0, 192));
        assert_eq!(options.quality, Quality::High);
        let format = |name| settings(name, "4k").options("/a".into()).map(|o| o.format);
        assert_eq!(format("webm").unwrap(), Format::WebM);
        assert_eq!(format("gif").unwrap(), Format::Gif);
        assert!(format("avi").is_err());
    }

    #[test]
    fn the_desktops_font_is_named() {
        let family = |wanted: &str, ui_font| {
            let mut project: Project = serde_json::from_value(json!({
                "id": "p", "name": "p", "result": { "filePath": "/a", "duration": 1.0 },
                "captions": { "fontFamily": wanted }
            }))
            .unwrap();
            use_font(&mut project, ui_font);
            project.extra["captions"]["fontFamily"].clone()
        };
        assert_eq!(family("system-ui", Some("Inter")), "Inter");
        assert_eq!(family("Georgia", Some("Inter")), "Georgia");
        assert_eq!(family("system-ui", None), "system-ui");
    }

    #[test]
    fn a_project_name_is_never_a_path() {
        assert_eq!(file_name("../../etc/passwd"), "-..-etc-passwd");
        assert_eq!(file_name(" My demo "), "My demo");
        assert_eq!(file_name(".."), "screenforge-export");
        assert_eq!(file_name("a\nb"), "a-b");
    }

    #[test]
    fn a_file_that_cannot_be_probed_is_unknown() {
        assert!(probed(Path::new("/nonexistent"))["duration"].is_null());
        assert!(memory().is_some_and(|bytes| bytes > 0));
    }
}
