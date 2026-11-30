//! The saved project, as `projects/<id>.json` stores it.
//!
//! Only what Rust code reads or edits is typed. Everything else lands in `extra` and is written
//! back untouched, so a project never loses settings an older build does not know.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub type Extra = Map<String, Value>;

fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: String,
    pub name: String,
    pub result: Recording,
    #[serde(default)]
    pub zoom_clips: Vec<ZoomClip>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub media_segments: Option<Vec<MediaSegment>>,
    #[serde(default)]
    pub camera_clips: Vec<CameraClip>,
    #[serde(default)]
    pub text_clips: Vec<TextClip>,
    #[serde(default)]
    pub mask_clips: Vec<MaskClip>,
    /// Frame, cursor, camera, keyboard and caption settings, and all else.
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Recording {
    pub file_path: String,
    #[serde(default)]
    pub mouse_data: Vec<InputEvent>,
    pub duration: f64,
    /// Unix milliseconds when recording began: what event timestamps count from.
    #[serde(default)]
    pub start_time: f64,
    #[serde(default)]
    pub recording_area: Area,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_path: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Area {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputEvent {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub y: Option<f64>,
    pub timestamp: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSegment {
    pub id: String,
    pub timeline_start: f64,
    pub timeline_end: f64,
    pub source_start: f64,
    pub source_end: f64,
    #[serde(default = "yes")]
    pub video_enabled: bool,
    #[serde(default = "yes")]
    pub audio_enabled: bool,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub speed: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

fn is_one(value: &f64) -> bool {
    *value == 1.0
}

impl MediaSegment {
    pub fn whole_recording(duration: f64) -> Self {
        Self {
            id: "video-segment-0".into(),
            timeline_start: 0.0,
            timeline_end: duration,
            source_start: 0.0,
            source_end: duration,
            video_enabled: true,
            audio_enabled: true,
            speed: 1.0,
            extra: Extra::new(),
        }
    }

    /// The recording time shown at a timeline time inside the segment.
    pub fn source_at(&self, timeline: f64) -> f64 {
        self.source_start + (timeline - self.timeline_start) * self.speed
    }
}

/// Something that sits on the timeline from `start` to `end`.
pub trait Clip: Clone {
    fn id(&self) -> &str;
    fn set_id(&mut self, id: String);
    fn span(&self) -> (f64, f64);
    fn set_span(&mut self, start: f64, end: f64);
}

macro_rules! clip {
    ($name:ident { $($(#[$meta:meta])* $field:ident : $ty:ty),* $(,)? }) => {
        #[derive(Debug, Clone, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub struct $name {
            pub id: String,
            pub start: f64,
            pub end: f64,
            $($(#[$meta])* pub $field: $ty,)*
            #[serde(flatten)]
            pub extra: Extra,
        }

        impl Clip for $name {
            fn id(&self) -> &str {
                &self.id
            }
            fn set_id(&mut self, id: String) {
                self.id = id;
            }
            fn span(&self) -> (f64, f64) {
                (self.start, self.end)
            }
            fn set_span(&mut self, start: f64, end: f64) {
                self.start = start;
                self.end = end;
            }
        }
    };
}

clip!(ZoomClip {
    scale: f64,
    cx: f64,
    cy: f64,
    ease_in: f64,
    ease_out: f64,
    /// "auto" follows the cursor, "manual" stays on cx/cy.
    mode: String,
    /// "standard" or "cinematic".
    #[serde(default = "standard")]
    preset: String,
});

fn standard() -> String {
    "standard".into()
}

clip!(CameraClip {
    x: f64,
    y: f64,
    size: f64
});

clip!(MaskClip {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    /// "blur" or "solid".
    #[serde(rename = "type")]
    kind: String,
    blur_amount: f64,
    color: String,
});

clip!(TextClip {
    content: String,
    x: f64,
    y: f64,
    width: f64
});

impl Project {
    /// The timeline's segments in order: the whole recording when none were saved.
    pub fn segments(&self) -> Vec<MediaSegment> {
        let mut segments = match &self.media_segments {
            Some(segments) if !segments.is_empty() => segments.clone(),
            _ if self.result.duration > 0.0 => {
                vec![MediaSegment::whole_recording(self.result.duration)]
            }
            _ => Vec::new(),
        };
        segments.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
        segments
    }

    /// Where the timeline ends, in seconds.
    pub fn timeline_duration(&self) -> f64 {
        self.segments()
            .iter()
            .map(|segment| segment.timeline_end)
            .fold(0.0, f64::max)
    }

    /// A settings group such as `frame` or `cursor`, when the project has it.
    pub fn settings(&self, group: &str) -> Option<&Value> {
        self.extra.get(group)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    pub(crate) fn sample() -> Value {
        json!({
            "id": "p1", "name": "Demo",
            "result": {
                "filePath": "/tmp/a.mp4", "duration": 10.0, "startTime": 1000,
                "recordingArea": { "x": 0, "y": 0, "width": 1920, "height": 1080 },
                "mouseData": [{ "type": "mousedown", "x": 5, "y": 6, "timestamp": 1500, "button": 1 }],
                "captureSource": { "kind": "window", "appName": "Firefox" }
            },
            "zoomClips": [{
                "id": "z1", "start": 1, "end": 3, "scale": 2, "cx": 0.5, "cy": 0.5, "easeIn": 0.6,
                "easeOut": 0.8, "mode": "auto", "preset": "cinematic", "cinematicDepth": 0.65
            }],
            "frame": { "aspectRatioId": "16:9", "somethingNew": [1, 2] },
            "cursor": { "size": 100 },
            "savedAt": "2026-01-01T00:00:00.000Z", "thumbnail": ""
        })
    }

    #[test]
    fn keeps_fields_it_does_not_know() {
        let project: Project = serde_json::from_value(sample()).unwrap();
        let written = serde_json::to_value(&project).unwrap();
        assert_eq!(written["frame"]["somethingNew"], json!([1, 2]));
        assert_eq!(written["zoomClips"][0]["cinematicDepth"], 0.65);
        assert_eq!(written["result"]["captureSource"]["appName"], "Firefox");
        assert_eq!(written["result"]["mouseData"][0]["button"], 1);
        assert_eq!(written["savedAt"], "2026-01-01T00:00:00.000Z");
    }

    #[test]
    fn a_project_without_segments_is_one_whole_recording() {
        let project: Project = serde_json::from_value(sample()).unwrap();
        assert_eq!(project.segments().len(), 1);
        assert_eq!(project.timeline_duration(), 10.0);
    }
}
