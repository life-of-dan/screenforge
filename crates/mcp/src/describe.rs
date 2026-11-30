//! A project as Claude reads it: everything an edit can refer to, without raw input data.

use screenforge_core::edit::SettingsGroup;
use screenforge_core::library::saved_at;
use screenforge_core::project::Project;
use serde_json::{Value, json};

pub fn project(project: &Project) -> Value {
    let settings = |group: SettingsGroup| {
        let mut value = project
            .settings(group.key())
            .cloned()
            .unwrap_or(Value::Null);
        if let Some(object) = value.as_object_mut() {
            // The transcript has its own tool, and is long.
            object.remove("segments");
        }
        value
    };
    let source = project.result.extra.get("captureSource");
    let named = |key: &str| source.and_then(|source| source.get(key)).cloned();
    json!({
        "id": project.id,
        "name": project.name,
        "revision": saved_at(project),
        "duration": round(project.timeline_duration()),
        "recording": {
            "duration": round(project.result.duration),
            "width": project.result.recording_area.width,
            "height": project.result.recording_area.height,
            "has_camera": project.result.camera_path.is_some(),
            "app": named("appName"),
            "window_title": named("windowTitle"),
        },
        "segments": project.segments().iter().map(|segment| json!({
            "id": segment.id,
            "start": round(segment.timeline_start),
            "end": round(segment.timeline_end),
            "recorded_start": round(segment.source_start),
            "recorded_end": round(segment.source_end),
            "speed": segment.speed,
        })).collect::<Vec<_>>(),
        "zooms": project.zoom_clips.iter().map(|clip| json!({
            "id": clip.id, "start": round(clip.start), "end": round(clip.end),
            "scale": clip.scale, "follows_cursor": clip.mode == "auto",
            "center_x": clip.cx, "center_y": clip.cy, "ease_in": clip.ease_in,
            "ease_out": clip.ease_out, "cinematic": clip.preset == "cinematic",
        })).collect::<Vec<_>>(),
        "texts": project.text_clips.iter().map(|clip| json!({
            "id": clip.id, "start": round(clip.start), "end": round(clip.end),
            "content": clip.content, "x": clip.x, "y": clip.y, "width": clip.width,
        })).collect::<Vec<_>>(),
        "masks": project.mask_clips.iter().map(|clip| json!({
            "id": clip.id, "start": round(clip.start), "end": round(clip.end), "type": clip.kind,
            "x": clip.x, "y": clip.y, "width": clip.width, "height": clip.height,
        })).collect::<Vec<_>>(),
        "camera_clips": project.camera_clips.len(),
        "settings": {
            "frame": settings(SettingsGroup::Frame),
            "cursor": settings(SettingsGroup::Cursor),
            "camera": settings(SettingsGroup::Camera),
            "keyboard": settings(SettingsGroup::Keyboard),
            "captions": settings(SettingsGroup::Captions),
        },
    })
}

/// The spoken words, or `None` when the video was never transcribed.
/// Which version of a project this is.
pub fn revision(project: &Project) -> String {
    saved_at(project)
}

pub fn transcript(project: &Project) -> Option<Value> {
    let lines = project.settings("captions")?.get("segments")?.as_array()?;
    if lines.is_empty() {
        return None;
    }
    Some(json!(
        lines
            .iter()
            .map(|line| json!({ "start": line["start"], "end": line["end"], "text": line["text"] }))
            .collect::<Vec<_>>()
    ))
}

fn round(seconds: f64) -> f64 {
    (seconds * 1000.0).round() / 1000.0
}
