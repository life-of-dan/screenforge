//! The edits a project can be asked to make, as data: what the MCP server offers to Claude.

use std::collections::HashSet;
use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::project::{Clip, Extra, MaskClip, Project, TextClip, ZoomClip};
use crate::timeline::{self, Cut, MIN_CLIP};

/// One change to a project. Times are seconds on the edited timeline.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum EditOperation {
    /// Renames the project.
    Rename { name: String },
    /// Splits the clip under a time in two, so each part can be changed on its own.
    Split { time: f64 },
    /// Cuts a stretch out and closes the gap. Zooms, text, masks and camera clips follow.
    Cut { start: f64, end: f64 },
    /// Plays a segment faster (above 1) or slower (below 1). Everything after it moves.
    SetSpeed { segment_id: String, speed: f64 },
    /// Zooms in from `start` to `end`.
    AddZoom {
        start: f64,
        end: f64,
        /// How far to zoom in, 1 to 4. Default 2.
        scale: Option<f64>,
        /// Fixed center as fractions of the picture. Leave both out to follow the cursor.
        center_x: Option<f64>,
        center_y: Option<f64>,
        /// Seconds to zoom in and out. Defaults 0.6 and 0.8.
        ease_in: Option<f64>,
        ease_out: Option<f64>,
        /// Adds depth, tilt and background blur to the zoom.
        #[serde(default)]
        cinematic: bool,
    },
    /// Changes a zoom; what is left out stays as it is.
    UpdateZoom {
        id: String,
        start: Option<f64>,
        end: Option<f64>,
        scale: Option<f64>,
        center_x: Option<f64>,
        center_y: Option<f64>,
        ease_in: Option<f64>,
        ease_out: Option<f64>,
        /// True follows the cursor, false stays on the center.
        follow_cursor: Option<bool>,
    },
    /// Shows text over the video. Position and width are fractions of the picture.
    AddText {
        start: f64,
        end: f64,
        content: String,
        /// Left edge. Default 0.25.
        x: Option<f64>,
        /// Top edge. Default 0.8.
        y: Option<f64>,
        /// Default 0.5.
        width: Option<f64>,
        /// Size in pixels of a 1080p video. Default 48.
        font_size: Option<f64>,
        /// Text color such as "#ffffff".
        color: Option<String>,
        /// A box behind the text in this color; none when left out.
        background: Option<String>,
    },
    /// Changes a text clip; what is left out stays as it is.
    UpdateText {
        id: String,
        start: Option<f64>,
        end: Option<f64>,
        content: Option<String>,
        x: Option<f64>,
        y: Option<f64>,
        width: Option<f64>,
        font_size: Option<f64>,
        color: Option<String>,
    },
    /// Hides part of the picture, for example a password. Fractions of the picture.
    AddMask {
        start: f64,
        end: f64,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        /// A solid color such as "#000000"; blurs when left out.
        color: Option<String>,
        /// Blur strength in pixels, 4 to 40. Default 20.
        blur: Option<f64>,
    },
    /// Removes a zoom, text, mask or camera clip.
    RemoveClip { id: String },
    /// Changes settings that apply to the whole video. `changes` is merged into the group: only
    /// settings the group has can change, and only to a value of the same type.
    UpdateSettings {
        group: SettingsGroup,
        changes: Map<String, Value>,
    },
    /// Puts a transcription's captions in and shows them. Only a transcription makes one.
    #[schemars(skip)]
    SetCaptions {
        segments: Vec<Value>,
        model: String,
        language: String,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SettingsGroup {
    /// Background, padding, corners, shadow, crop and aspect ratio.
    Frame,
    Cursor,
    Camera,
    /// The keyboard shortcut overlay.
    Keyboard,
    /// How captions look, and whether they show.
    Captions,
}

impl SettingsGroup {
    pub fn key(self) -> &'static str {
        match self {
            Self::Frame => "frame",
            Self::Cursor => "cursor",
            Self::Camera => "camera",
            Self::Keyboard => "keyboard",
            Self::Captions => "captions",
        }
    }

    /// The settings the group can have, with the values a new project gets.
    pub fn defaults(self) -> Value {
        match self {
            Self::Frame => json!({
                "aspectRatioId": "original",
                "cropRect": { "x": 0, "y": 0, "width": 1, "height": 1 },
                "background": {
                    "type": "wallpaper", "solidColor": "#0f0f14", "gradientPresetId": "ocean",
                    "gradientFrom": "#0d1b2a", "gradientTo": "#1b4332", "gradientAngle": 135,
                    "padding": 0.2, "cornerRadius": 12, "shadowBlur": 24, "shadowOpacity": 0.5,
                    "wallpaperSeed": 0, "blurIntensity": 0.6
                }
            }),
            Self::Cursor => json!({
                "enabled": true, "style": "cursor01", "clickEffect": "none", "size": 100,
                "halflife": 0.06, "motionBlur": true, "maxTilt": 4, "hideWhenIdle": false,
                "idleHideSeconds": 5, "clickSound": "none", "clickSoundVolume": 0.5,
                "continuousTracking": true, "effect": "none", "clickShrink": false,
                "color": "#6366f1", "label": "You"
            }),
            Self::Camera => json!({
                "enabled": false, "x": 0.7, "y": 0.6, "size": 0.22, "shape": "square",
                "roundness": 0.66, "mirror": false, "zoomResponse": 0.15,
                "shadow": { "blur": 24, "opacity": 0.35 }, "backgroundBlur": 0,
                "fixedRadius": 80, "zoomRadiusScale": 1, "fixedPadding": 20
            }),
            Self::Keyboard => json!({
                "enabled": true, "position": "bottom-center", "opacity": 1, "size": "medium",
                "background": "dark"
            }),
            Self::Captions => json!({
                "captionsEnabled": false, "fontFamily": "Inter", "fontScale": 1, "bold": true,
                "italic": false, "textColor": "#ffffff", "highlightColor": "#ffffff",
                "textOpacity": 100, "backgroundEnabled": true, "backgroundColor": "#000000",
                "backgroundOpacity": 60, "backgroundRadius": 12, "position": "bottom"
            }),
        }
    }
}

/// Where a setting takes only some values: (path, allowed).
const CHOICES: &[(&str, &[&str])] = &[
    (
        "frame.aspectRatioId",
        &["original", "16:9", "9:16", "1:1", "4:5", "4:3"],
    ),
    (
        "frame.background.type",
        &["wallpaper", "gradient", "solid", "blur"],
    ),
    (
        "cursor.clickEffect",
        &["none", "ripple", "pulse", "sparkle", "confetti"],
    ),
    (
        "cursor.effect",
        &["none", "highlight", "spotlight", "magnifier", "glitter"],
    ),
    (
        "cursor.clickSound",
        &["none", "mouse", "mouse-2", "trackpad", "soft"],
    ),
    ("camera.shape", &["square", "horizontal", "vertical"]),
    ("keyboard.size", &["small", "medium", "large"]),
    ("keyboard.background", &["dark", "light"]),
    ("captions.position", &["bottom", "center", "top"]),
];

/// Where a number must stay in a range: (path, lowest, highest).
const RANGES: &[(&str, f64, f64)] = &[
    ("frame.cropRect.x", 0.0, 0.99),
    ("frame.cropRect.y", 0.0, 0.99),
    ("frame.cropRect.width", 0.01, 1.0),
    ("frame.cropRect.height", 0.01, 1.0),
    ("frame.background.padding", 0.0, 0.4),
    ("frame.background.cornerRadius", 0.0, 40.0),
    ("frame.background.shadowBlur", 0.0, 80.0),
    ("frame.background.shadowOpacity", 0.0, 1.0),
    ("frame.background.blurIntensity", 0.0, 1.0),
    ("frame.background.gradientAngle", 0.0, 360.0),
    ("cursor.size", 10.0, 400.0),
    ("cursor.halflife", 0.0, 1.0),
    ("cursor.maxTilt", 0.0, 45.0),
    ("cursor.clickSoundVolume", 0.0, 1.0),
    ("camera.x", 0.0, 1.0),
    ("camera.y", 0.0, 1.0),
    ("camera.size", 0.05, 1.0),
    ("camera.roundness", 0.0, 1.0),
    ("keyboard.opacity", 0.0, 1.0),
    ("captions.fontScale", 0.5, 2.0),
    ("captions.textOpacity", 0.0, 100.0),
    ("captions.backgroundOpacity", 0.0, 100.0),
    ("captions.backgroundRadius", 0.0, 100.0),
];

/// Why an edit could not be made, and which one of the batch it was.
#[derive(Debug, Clone, PartialEq)]
pub struct EditError {
    pub index: usize,
    pub message: String,
}

impl fmt::Display for EditError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "operation {}: {}", self.index, self.message)
    }
}

impl std::error::Error for EditError {}

/// Makes every edit in order, or none: on an error the project is left as it was.
///
/// Returns one line per edit saying what it did, with the ids of what it made.
pub fn apply_edits(
    project: &mut Project,
    operations: &[EditOperation],
) -> Result<Vec<String>, EditError> {
    let mut next = project.clone();
    let mut done = Vec::with_capacity(operations.len());
    for (index, operation) in operations.iter().enumerate() {
        done.push(apply(&mut next, operation).map_err(|message| EditError { index, message })?);
    }
    *project = next;
    Ok(done)
}

type Outcome = Result<String, String>;

fn apply(project: &mut Project, operation: &EditOperation) -> Outcome {
    use EditOperation as Op;
    match operation {
        Op::Rename { name } => {
            let name = name.trim();
            if name.is_empty() {
                return Err("the name is empty".into());
            }
            project.name = name.into();
            Ok(format!("renamed to \"{name}\""))
        }
        Op::Split { time } => {
            let mut segments = project.segments();
            if !timeline::split_segments(&mut segments, *time) {
                return Err(format!(
                    "{time} s is not inside a segment, or is within 0.1 s of its edge"
                ));
            }
            project.media_segments = Some(segments);
            Ok(format!("split at {time} s"))
        }
        Op::Cut { start, end } => cut(project, *start, *end),
        Op::SetSpeed { segment_id, speed } => set_speed(project, segment_id, *speed),
        Op::AddZoom {
            start,
            end,
            scale,
            center_x,
            center_y,
            ease_in,
            ease_out,
            cinematic,
        } => {
            check_span(project, *start, *end)?;
            let follow = match (center_x, center_y) {
                (None, None) => true,
                (Some(_), Some(_)) => false,
                _ => return Err("give both center_x and center_y, or neither".into()),
            };
            let clip = ZoomClip {
                id: new_id(project, "zoom"),
                start: *start,
                end: *end,
                scale: in_range("scale", scale.unwrap_or(2.0), 1.0, 4.0)?,
                cx: in_range("center_x", center_x.unwrap_or(0.5), 0.0, 1.0)?,
                cy: in_range("center_y", center_y.unwrap_or(0.5), 0.0, 1.0)?,
                ease_in: in_range("ease_in", ease_in.unwrap_or(0.6), 0.0, 5.0)?,
                ease_out: in_range("ease_out", ease_out.unwrap_or(0.8), 0.0, 5.0)?,
                mode: if follow { "auto" } else { "manual" }.into(),
                preset: if *cinematic { "cinematic" } else { "standard" }.into(),
                extra: object(json!({
                    "cinematicIntensity": 0.65, "cinematicDepth": 0.65, "cinematicFocus": 0.75,
                    "cinematicBackgroundFade": 0.75, "cinematicTilt": 0.65,
                    "cinematicMotionBlur": 0.2, "cinematicTiltMode": "follow",
                    "cinematicTiltDirection": "left"
                })),
            };
            check_overlap(&project.zoom_clips, &clip)?;
            let id = clip.id.clone();
            project.zoom_clips.push(clip);
            project
                .zoom_clips
                .sort_by(|a, b| a.start.total_cmp(&b.start));
            Ok(format!("added zoom {id}"))
        }
        Op::UpdateZoom {
            id,
            start,
            end,
            scale,
            center_x,
            center_y,
            ease_in,
            ease_out,
            follow_cursor,
        } => {
            let mut clip = find(&project.zoom_clips, id, "zoom")?.clone();
            clip.start = start.unwrap_or(clip.start);
            clip.end = end.unwrap_or(clip.end);
            check_span(project, clip.start, clip.end)?;
            clip.scale = in_range("scale", scale.unwrap_or(clip.scale), 1.0, 4.0)?;
            clip.cx = in_range("center_x", center_x.unwrap_or(clip.cx), 0.0, 1.0)?;
            clip.cy = in_range("center_y", center_y.unwrap_or(clip.cy), 0.0, 1.0)?;
            clip.ease_in = in_range("ease_in", ease_in.unwrap_or(clip.ease_in), 0.0, 5.0)?;
            clip.ease_out = in_range("ease_out", ease_out.unwrap_or(clip.ease_out), 0.0, 5.0)?;
            if let Some(follow) = follow_cursor {
                clip.mode = if *follow { "auto" } else { "manual" }.into();
            } else if center_x.is_some() || center_y.is_some() {
                clip.mode = "manual".into();
            }
            check_overlap(&project.zoom_clips, &clip)?;
            replace(&mut project.zoom_clips, clip);
            project
                .zoom_clips
                .sort_by(|a, b| a.start.total_cmp(&b.start));
            Ok(format!("updated zoom {id}"))
        }
        Op::AddText {
            start,
            end,
            content,
            x,
            y,
            width,
            font_size,
            color,
            background,
        } => {
            check_span(project, *start, *end)?;
            if content.trim().is_empty() {
                return Err("the text is empty".into());
            }
            let color = checked_color(color.as_deref().unwrap_or("#ffffff"))?;
            let boxed = background.as_deref().map(checked_color).transpose()?;
            let clip = TextClip {
                id: new_id(project, "text"),
                start: *start,
                end: *end,
                content: content.clone(),
                x: in_range("x", x.unwrap_or(0.25), 0.0, 1.0)?,
                y: in_range("y", y.unwrap_or(0.8), 0.0, 1.0)?,
                width: in_range("width", width.unwrap_or(0.5), 0.02, 1.0)?,
                extra: object(json!({
                    "fontFamily": "Inter",
                    "fontSize": in_range("font_size", font_size.unwrap_or(48.0), 8.0, 400.0)?,
                    "bold": true, "italic": false, "underline": false, "align": "center",
                    "verticalAlign": "middle", "color": color, "colorOpacity": 100,
                    "backgroundEnabled": boxed.is_some(),
                    "backgroundColor": boxed.unwrap_or_else(|| "#000000".into()),
                    "backgroundOpacity": 60, "backgroundRadius": 8, "backgroundPadding": 12,
                    "animationIn": "fade", "animationInDuration": 0.3, "animationOut": "fade",
                    "animationOutDuration": 0.3
                })),
            };
            let id = clip.id.clone();
            project.text_clips.push(clip);
            Ok(format!("added text {id}"))
        }
        Op::UpdateText {
            id,
            start,
            end,
            content,
            x,
            y,
            width,
            font_size,
            color,
        } => {
            let mut clip = find(&project.text_clips, id, "text clip")?.clone();
            clip.start = start.unwrap_or(clip.start);
            clip.end = end.unwrap_or(clip.end);
            check_span(project, clip.start, clip.end)?;
            if let Some(content) = content {
                if content.trim().is_empty() {
                    return Err("the text is empty".into());
                }
                clip.content = content.clone();
            }
            clip.x = in_range("x", x.unwrap_or(clip.x), 0.0, 1.0)?;
            clip.y = in_range("y", y.unwrap_or(clip.y), 0.0, 1.0)?;
            clip.width = in_range("width", width.unwrap_or(clip.width), 0.02, 1.0)?;
            if let Some(size) = font_size {
                clip.extra.insert(
                    "fontSize".into(),
                    json!(in_range("font_size", *size, 8.0, 400.0)?),
                );
            }
            if let Some(color) = color {
                clip.extra
                    .insert("color".into(), json!(checked_color(color)?));
            }
            replace(&mut project.text_clips, clip);
            Ok(format!("updated text {id}"))
        }
        Op::AddMask {
            start,
            end,
            x,
            y,
            width,
            height,
            color,
            blur,
        } => {
            check_span(project, *start, *end)?;
            let clip = MaskClip {
                id: new_id(project, "mask"),
                start: *start,
                end: *end,
                x: in_range("x", *x, 0.0, 1.0)?,
                y: in_range("y", *y, 0.0, 1.0)?,
                width: in_range("width", *width, 0.005, 1.0)?,
                height: in_range("height", *height, 0.005, 1.0)?,
                kind: if color.is_some() { "solid" } else { "blur" }.into(),
                blur_amount: in_range("blur", blur.unwrap_or(20.0), 4.0, 40.0)?,
                color: checked_color(color.as_deref().unwrap_or("#000000"))?,
                extra: Extra::new(),
            };
            let id = clip.id.clone();
            project.mask_clips.push(clip);
            Ok(format!("added mask {id}"))
        }
        Op::RemoveClip { id } => {
            let before = clip_count(project);
            project.zoom_clips.retain(|clip| &clip.id != id);
            project.text_clips.retain(|clip| &clip.id != id);
            project.mask_clips.retain(|clip| &clip.id != id);
            project.camera_clips.retain(|clip| &clip.id != id);
            if clip_count(project) == before {
                return Err(format!(
                    "there is no zoom, text, mask or camera clip \"{id}\""
                ));
            }
            Ok(format!("removed {id}"))
        }
        Op::UpdateSettings { group, changes } => update_settings(project, *group, changes),
        Op::SetCaptions {
            segments,
            model,
            language,
        } => {
            let group = SettingsGroup::Captions;
            let mut captions = group.defaults();
            let saved = project.extra.get(group.key()).cloned();
            merge(&mut captions, &saved.unwrap_or(Value::Null));
            captions["segments"] = json!(segments);
            captions["model"] = json!(model);
            captions["language"] = json!(language);
            captions["captionsEnabled"] = json!(true);
            project.extra.insert(group.key().into(), captions);
            Ok(format!("captioned, in {} lines", segments.len()))
        }
    }
}

fn cut(project: &mut Project, start: f64, end: f64) -> Outcome {
    let duration = project.timeline_duration();
    if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
        return Err("end must come after start".into());
    }
    if start >= duration {
        return Err(format!("the timeline ends at {duration:.3} s"));
    }
    let cut = Cut {
        start,
        end: end.min(duration),
    };
    let mut segments = project.segments();
    timeline::remove_range(&mut segments, cut);
    if segments.is_empty() {
        return Err("that would remove the whole video".into());
    }
    project.media_segments = Some(segments);
    timeline::ripple_clips(&mut project.zoom_clips, cut);
    timeline::ripple_clips(&mut project.text_clips, cut);
    timeline::ripple_clips(&mut project.mask_clips, cut);
    timeline::ripple_clips(&mut project.camera_clips, cut);
    ripple_untyped(project, cut);
    Ok(format!(
        "cut {:.3}-{:.3} s; the video is now {:.3} s",
        cut.start,
        cut.end,
        project.timeline_duration()
    ))
}

/// Music and motion clips, which only the editor reads in full: (list, start key, end key).
const UNTYPED_CLIPS: &[(&str, &str, &str)] = &[
    ("musicClips", "timelineStart", "timelineEnd"),
    ("motionClips", "start", "end"),
];

fn ripple_untyped(project: &mut Project, cut: Cut) {
    for (list, start_key, end_key) in UNTYPED_CLIPS {
        let Some(Value::Array(clips)) = project.extra.get_mut(*list) else {
            continue;
        };
        let length = cut.end - cut.start;
        let close = |time: f64| {
            if time <= cut.start {
                time
            } else if time >= cut.end {
                time - length
            } else {
                cut.start
            }
        };
        clips.retain_mut(|clip| {
            let (Some(start), Some(end)) = (
                clip.get(*start_key).and_then(Value::as_f64),
                clip.get(*end_key).and_then(Value::as_f64),
            ) else {
                return true;
            };
            let (start, end) = (close(start), close(end));
            clip[*start_key] = json!(start);
            clip[*end_key] = json!(end);
            end - start >= MIN_CLIP
        });
    }
}

fn set_speed(project: &mut Project, id: &str, speed: f64) -> Outcome {
    let speed = in_range("speed", speed, 0.25, 4.0)?;
    let mut segments = project.segments();
    let Some(index) = segments.iter().position(|segment| segment.id == id) else {
        return Err(format!("there is no segment \"{id}\""));
    };
    let (seg_start, old_end) = (segments[index].timeline_start, segments[index].timeline_end);
    let moved = timeline::set_segment_speed(&mut segments, index, speed);
    project.media_segments = Some(segments);
    // What sits inside the segment stays over the same picture; what is after it moves along.
    let ratio = (moved.end - seg_start) / (old_end - seg_start);
    let place = |time: f64| {
        if time <= seg_start {
            time
        } else if time >= old_end {
            time + (moved.end - old_end)
        } else {
            seg_start + (time - seg_start) * ratio
        }
    };
    fn each<C: Clip>(clips: &mut [C], place: &impl Fn(f64) -> f64) {
        for clip in clips {
            let (start, end) = clip.span();
            clip.set_span(place(start), place(end));
        }
    }
    each(&mut project.zoom_clips, &place);
    each(&mut project.text_clips, &place);
    each(&mut project.mask_clips, &place);
    each(&mut project.camera_clips, &place);
    Ok(format!(
        "{id} now plays at {speed}x and ends at {:.3} s",
        moved.end
    ))
}

fn update_settings(
    project: &mut Project,
    group: SettingsGroup,
    changes: &Map<String, Value>,
) -> Outcome {
    if changes.is_empty() {
        return Err("changes is empty".into());
    }
    let key = group.key();
    let mut merged = group.defaults();
    let saved = project.extra.get(key).cloned().unwrap_or(Value::Null);
    merge(&mut merged, &saved);
    let mut names = Vec::new();
    merge_checked(&mut merged, changes, key, &mut names)?;
    if group == SettingsGroup::Frame {
        let crop = &merged["cropRect"];
        let side = |name: &str| crop[name].as_f64().unwrap_or(0.0);
        if side("x") + side("width") > 1.0 + 1e-6 || side("y") + side("height") > 1.0 + 1e-6 {
            return Err("cropRect reaches outside the picture".into());
        }
    }
    if group == SettingsGroup::Captions && saved.is_null() {
        // The list a project without captions lacks; only transcription fills it.
        merged["segments"] = json!([]);
        merged["model"] = json!("base");
        merged["language"] = json!("en");
    }
    project.extra.insert(key.into(), merged);
    Ok(format!("set {}", names.join(", ")))
}

/// Puts `from` over `into`, key by key.
fn merge(into: &mut Value, from: &Value) {
    match (into, from) {
        (Value::Object(into), Value::Object(from)) => {
            for (key, value) in from {
                merge(into.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (into, from) if !from.is_null() => *into = from.clone(),
        _ => {}
    }
}

fn merge_checked(
    into: &mut Value,
    changes: &Map<String, Value>,
    path: &str,
    names: &mut Vec<String>,
) -> Result<(), String> {
    for (key, value) in changes {
        let path = format!("{path}.{key}");
        let Some(current) = into.get_mut(key) else {
            let known: Vec<_> = into
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default();
            return Err(format!(
                "there is no setting {path}; there are: {}",
                known.join(", ")
            ));
        };
        match (&*current, value) {
            (Value::Object(_), Value::Object(inner)) => {
                merge_checked(current, inner, &path, names)?;
                continue;
            }
            (Value::Bool(_), Value::Bool(_)) => {}
            (Value::Number(_), Value::Number(number)) => {
                if let Some((_, low, high)) = RANGES.iter().find(|(name, ..)| *name == path) {
                    in_range(&path, number.as_f64().unwrap_or(f64::NAN), *low, *high)?;
                }
            }
            (Value::String(old), Value::String(text)) => {
                if let Some((_, allowed)) = CHOICES.iter().find(|(name, _)| *name == path) {
                    if !allowed.contains(&text.as_str()) {
                        return Err(format!("{path} must be one of: {}", allowed.join(", ")));
                    }
                } else if old.starts_with('#') {
                    checked_color(text)?;
                }
            }
            _ => return Err(format!("{path} must be a {}", type_name(current))),
        }
        *current = value.clone();
        names.push(path);
    }
    Ok(())
}

fn type_name(value: &Value) -> &'static str {
    match value {
        Value::Null => "null",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) => "list",
        Value::Object(_) => "group of settings",
    }
}

fn object(value: Value) -> Extra {
    match value {
        Value::Object(map) => map,
        _ => Extra::new(),
    }
}

fn in_range(name: &str, value: f64, low: f64, high: f64) -> Result<f64, String> {
    if value.is_finite() && (low..=high).contains(&value) {
        Ok(value)
    } else {
        Err(format!("{name} must be from {low} to {high}"))
    }
}

fn checked_color(text: &str) -> Result<String, String> {
    let digits = text.strip_prefix('#').unwrap_or_default();
    if matches!(digits.len(), 3 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(text.to_lowercase())
    } else {
        Err(format!("\"{text}\" is not a color such as #1a2b3c"))
    }
}

fn check_span(project: &Project, start: f64, end: f64) -> Result<(), String> {
    let duration = project.timeline_duration();
    if !start.is_finite() || !end.is_finite() || start < 0.0 {
        return Err("start must be 0 or later".into());
    }
    if end - start < MIN_CLIP {
        return Err(format!("end must come at least {MIN_CLIP} s after start"));
    }
    if end > duration + 1e-6 {
        return Err(format!("the timeline ends at {duration:.3} s"));
    }
    Ok(())
}

fn check_overlap<C: Clip>(clips: &[C], new: &C) -> Result<(), String> {
    let (start, end) = new.span();
    let hit = clips.iter().find(|clip| {
        let span = clip.span();
        clip.id() != new.id() && span.0 < end - 1e-6 && start < span.1 - 1e-6
    });
    match hit {
        Some(clip) => {
            let span = clip.span();
            Err(format!(
                "it overlaps \"{}\" ({:.3}-{:.3} s)",
                clip.id(),
                span.0,
                span.1
            ))
        }
        None => Ok(()),
    }
}

fn find<'a, C: Clip>(clips: &'a [C], id: &str, what: &str) -> Result<&'a C, String> {
    clips
        .iter()
        .find(|clip| clip.id() == id)
        .ok_or_else(|| format!("there is no {what} \"{id}\""))
}

fn replace<C: Clip>(clips: &mut [C], new: C) {
    if let Some(slot) = clips.iter_mut().find(|clip| clip.id() == new.id()) {
        *slot = new;
    }
}

fn clip_count(project: &Project) -> usize {
    project.zoom_clips.len()
        + project.text_clips.len()
        + project.mask_clips.len()
        + project.camera_clips.len()
}

fn new_id(project: &Project, prefix: &str) -> String {
    let taken: HashSet<&str> = project
        .zoom_clips
        .iter()
        .map(|clip| clip.id.as_str())
        .chain(project.text_clips.iter().map(|clip| clip.id.as_str()))
        .chain(project.mask_clips.iter().map(|clip| clip.id.as_str()))
        .collect();
    (1..)
        .map(|n| format!("{prefix}-claude-{n}"))
        .find(|id| !taken.contains(id.as_str()))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        serde_json::from_value(json!({
            "id": "p", "name": "Demo",
            "result": { "filePath": "/a.mp4", "duration": 10.0, "mouseData": [] },
            "zoomClips": [], "frame": { "background": { "padding": 0.1 } },
            "motionClips": [{ "id": "m", "start": 6.0, "end": 8.0 }],
        }))
        .unwrap()
    }

    fn ops(value: Value) -> Vec<EditOperation> {
        serde_json::from_value(value).unwrap()
    }

    fn fails(value: Value) -> String {
        apply_edits(&mut project(), &ops(value))
            .unwrap_err()
            .to_string()
    }

    #[test]
    fn a_batch_is_all_or_nothing() {
        let mut project = project();
        let error = apply_edits(
            &mut project,
            &ops(json!([
                { "op": "rename", "name": "New" },
                { "op": "add_zoom", "start": 1, "end": 20 },
            ])),
        )
        .unwrap_err();
        assert_eq!(error.index, 1);
        assert!(error.message.contains("ends at 10"));
        assert_eq!(project.name, "Demo");
    }

    #[test]
    fn zooms_follow_the_cursor_unless_given_a_center() {
        let mut project = project();
        let done = apply_edits(
            &mut project,
            &ops(json!([
                { "op": "add_zoom", "start": 1, "end": 3 },
                { "op": "add_zoom", "start": 4, "end": 6, "center_x": 0.2, "center_y": 0.8, "scale": 3 },
            ])),
        )
        .unwrap();
        assert_eq!(
            done,
            ["added zoom zoom-claude-1", "added zoom zoom-claude-2"]
        );
        assert_eq!(project.zoom_clips[0].mode, "auto");
        assert_eq!(project.zoom_clips[1].mode, "manual");
        assert!(
            fails(json!([
                { "op": "add_zoom", "start": 1, "end": 3 },
                { "op": "add_zoom", "start": 2, "end": 4 },
            ]))
            .contains("overlaps \"zoom-claude-1\"")
        );
    }

    #[test]
    fn a_cut_moves_everything_after_it() {
        let mut project = project();
        apply_edits(
            &mut project,
            &ops(json!([
                { "op": "add_zoom", "start": 5, "end": 7 },
                { "op": "cut", "start": 1, "end": 3 },
            ])),
        )
        .unwrap();
        assert_eq!(project.timeline_duration(), 8.0);
        assert_eq!(project.zoom_clips[0].span(), (3.0, 5.0));
        assert_eq!(project.extra["motionClips"][0]["start"], 4.0);
        assert!(fails(json!([{ "op": "cut", "start": 0, "end": 10 }])).contains("whole video"));
    }

    #[test]
    fn speed_keeps_clips_over_the_same_picture() {
        let mut project = project();
        apply_edits(
            &mut project,
            &ops(json!([
                { "op": "add_zoom", "start": 4, "end": 6 },
                { "op": "set_speed", "segment_id": "video-segment-0", "speed": 2 },
            ])),
        )
        .unwrap();
        assert_eq!(project.zoom_clips[0].span(), (2.0, 3.0));
        assert_eq!(project.timeline_duration(), 5.0);
    }

    #[test]
    fn settings_keep_their_type_range_and_neighbors() {
        let mut project = project();
        apply_edits(
            &mut project,
            &ops(json!([{ "op": "update_settings", "group": "frame",
                "changes": { "background": { "type": "solid", "solidColor": "#112233" } } }])),
        )
        .unwrap();
        assert_eq!(project.extra["frame"]["background"]["padding"], 0.1);
        assert_eq!(
            project.extra["frame"]["background"]["solidColor"],
            "#112233"
        );
        let set = |changes: Value| {
            fails(json!([{ "op": "update_settings", "group": "frame", "changes": changes }]))
        };
        assert!(set(json!({ "background": { "padding": 3 } })).contains("from 0 to 0.4"));
        assert!(set(json!({ "background": { "padding": "big" } })).contains("must be a number"));
        assert!(set(json!({ "background": { "type": "video" } })).contains("one of: wallpaper"));
        assert!(set(json!({ "colour": "#fff" })).contains("there is no setting frame.colour"));
        assert!(set(json!({ "cropRect": { "x": 0.5 } })).contains("outside the picture"));
        assert!(set(json!({ "background": { "solidColor": "red" } })).contains("not a color"));
    }

    #[test]
    fn text_and_masks_are_checked() {
        let mut project = project();
        apply_edits(
            &mut project,
            &ops(json!([
                { "op": "add_text", "start": 0, "end": 2, "content": "Hi", "color": "#FFAA00" },
                { "op": "add_mask", "start": 0, "end": 2, "x": 0.1, "y": 0.1, "width": 0.2, "height": 0.1 },
                { "op": "update_text", "id": "text-claude-1", "content": "Hello" },
            ])),
        )
        .unwrap();
        assert_eq!(project.text_clips[0].content, "Hello");
        assert_eq!(project.text_clips[0].extra["color"], "#ffaa00");
        assert_eq!(project.mask_clips[0].kind, "blur");
        assert!(fails(json!([{ "op": "remove_clip", "id": "nope" }])).contains("there is no"));
    }

    #[test]
    fn unknown_operations_and_fields_are_refused() {
        assert!(serde_json::from_value::<EditOperation>(json!({ "op": "explode" })).is_err());
        assert!(
            serde_json::from_value::<EditOperation>(json!({ "op": "split", "time": 1, "x": 2 }))
                .is_err()
        );
    }

    #[test]
    fn a_transcription_is_put_in_and_shown() {
        let mut project = project();
        let lines = vec![json!({ "id": "c", "start": 0.0, "end": 1.0, "text": "Hi", "words": [] })];
        let captions = EditOperation::SetCaptions {
            segments: lines.clone(),
            model: "small".into(),
            language: "en".into(),
        };
        apply_edits(&mut project, &[captions]).unwrap();
        let captions = &project.extra["captions"];
        assert_eq!(captions["segments"], json!(lines));
        assert_eq!(captions["captionsEnabled"], true);
        // Claude is not offered it.
        let schema = schemars::schema_for!(EditOperation);
        let schema = serde_json::to_string(&schema).unwrap();
        assert!(schema.contains("add_zoom") && !schema.contains("set_captions"));
    }

    #[test]
    fn operations_survive_being_sent_on() {
        let sent = json!([{ "op": "add_zoom", "start": 1.0, "end": 2.0, "cinematic": true },
            { "op": "update_settings", "group": "cursor", "changes": { "size": 120 } }]);
        let read: Vec<EditOperation> = serde_json::from_value(sent).unwrap();
        let again: Vec<EditOperation> =
            serde_json::from_value(serde_json::to_value(&read).unwrap()).unwrap();
        assert_eq!(format!("{read:?}"), format!("{again:?}"));
    }
}
