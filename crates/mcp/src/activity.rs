//! What the person did while recording, in edited time: where zooms and cuts belong.

use screenforge_core::project::{InputEvent, MediaSegment, Project};
use serde::Serialize;
use serde_json::Value;

/// Clicks, shortcuts and scrolls closer together than this are one entry.
const JOIN: f64 = 0.6;
/// A stretch with no input at all for this long is worth cutting or speeding up.
const IDLE: f64 = 3.0;
/// Answers stay small enough to read in one go.
pub const MAX_ENTRIES: usize = 200;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Entry {
    pub start: f64,
    pub end: f64,
    pub kind: &'static str,
    /// Where, as fractions of the picture, when it has a place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[f64; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "is_one")]
    pub count: usize,
}

fn is_one(count: &usize) -> bool {
    *count == 1
}

/// Activity from `start` to `end` seconds of the timeline, and whether some was left out.
pub fn activity(project: &Project, start: f64, end: f64) -> (Vec<Entry>, bool) {
    let segments = project.segments();
    let mut entries: Vec<Entry> = Vec::new();
    let mut input_times = Vec::new();
    for event in &project.result.mouse_data {
        let source = (event.timestamp - project.result.start_time) / 1000.0;
        for time in shown_at(&segments, source) {
            if time < start || time > end {
                continue;
            }
            input_times.push(time);
            if let Some(entry) = entry(project, event, time) {
                join(&mut entries, entry);
            }
        }
    }
    entries.extend(idle(&mut input_times, start, end));
    entries.sort_by(|a, b| a.start.total_cmp(&b.start));
    let cut = entries.len() > MAX_ENTRIES;
    entries.truncate(MAX_ENTRIES);
    (entries, cut)
}

/// Every timeline time that shows a recorded moment: none if it was cut, several if repeated.
fn shown_at(segments: &[MediaSegment], source: f64) -> impl Iterator<Item = f64> + '_ {
    segments
        .iter()
        .filter(move |segment| source >= segment.source_start && source <= segment.source_end)
        .map(move |segment| {
            segment.timeline_start + (source - segment.source_start) / segment.speed
        })
}

fn entry(project: &Project, event: &InputEvent, time: f64) -> Option<Entry> {
    let text = |key: &str| {
        event
            .extra
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
    };
    let (kind, label) = match event.kind.as_str() {
        "mousedown" => ("click", None),
        "scroll" => ("scroll", None),
        // Only shortcuts carry a label; what was typed is never recorded.
        "keydown" => match text("keyCategory").as_deref() {
            Some("shortcut") => ("shortcut", text("keyLabel")),
            Some("modifier") => return None,
            _ => ("typing", None),
        },
        _ => return None,
    };
    let area = project.result.recording_area;
    let at = match (event.x, event.y) {
        (Some(x), Some(y)) if area.width > 0.0 && area.height > 0.0 => {
            let part = |value: f64| (value.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
            Some([
                part((x - area.x) / area.width),
                part((y - area.y) / area.height),
            ])
        }
        _ => None,
    };
    let time = (time * 1000.0).round() / 1000.0;
    Some(Entry {
        start: time,
        end: time,
        kind,
        at,
        label,
        count: 1,
    })
}

fn join(entries: &mut Vec<Entry>, new: Entry) {
    let near = |a: Option<[f64; 2]>, b: Option<[f64; 2]>| match (a, b) {
        (Some(a), Some(b)) => (a[0] - b[0]).abs() < 0.05 && (a[1] - b[1]).abs() < 0.05,
        _ => true,
    };
    let same = entries
        .iter_mut()
        .rev()
        .find(|entry| entry.kind == new.kind);
    match same {
        Some(last)
            if last.label == new.label
                && new.start - last.end <= JOIN
                && new.start >= last.start
                && (new.kind != "click" || near(last.at, new.at)) =>
        {
            last.end = new.end;
            last.count += 1;
        }
        _ => entries.push(new),
    }
}

fn idle(times: &mut [f64], start: f64, end: f64) -> Vec<Entry> {
    if times.is_empty() {
        // No input at all says nothing: the recording may have been imported.
        return Vec::new();
    }
    times.sort_by(f64::total_cmp);
    let edges = std::iter::once(start)
        .chain(times.iter().copied())
        .chain(std::iter::once(end));
    let edges: Vec<f64> = edges.collect();
    edges
        .windows(2)
        .filter(|pair| pair[1] - pair[0] >= IDLE)
        .map(|pair| Entry {
            start: (pair[0] * 1000.0).round() / 1000.0,
            end: (pair[1] * 1000.0).round() / 1000.0,
            kind: "idle",
            at: None,
            label: None,
            count: 1,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn project(events: Value, segments: Value) -> Project {
        serde_json::from_value(json!({
            "id": "p", "name": "p", "mediaSegments": segments,
            "result": { "filePath": "/a", "duration": 20.0, "startTime": 1000, "mouseData": events,
                "recordingArea": { "x": 100, "y": 0, "width": 1000, "height": 500 } }
        }))
        .unwrap()
    }

    fn whole() -> Value {
        json!([{ "id": "s", "timelineStart": 0, "timelineEnd": 20, "sourceStart": 0, "sourceEnd": 20 }])
    }

    #[test]
    fn joins_double_clicks_and_places_them() {
        let events = json!([
            { "type": "mousedown", "x": 600, "y": 250, "timestamp": 2000 },
            { "type": "mousedown", "x": 601, "y": 250, "timestamp": 2200 },
            { "type": "mousedown", "x": 1000, "y": 50, "timestamp": 2300 },
        ]);
        let (entries, cut) = activity(&project(events, whole()), 0.0, 3.0);
        assert!(!cut);
        assert_eq!(entries.len(), 2);
        assert_eq!((entries[0].start, entries[0].count), (1.0, 2));
        assert_eq!(entries[0].at, Some([0.5, 0.5]));
        assert_eq!(entries[1].at, Some([0.9, 0.1]));
    }

    #[test]
    fn typing_is_never_spelled_out() {
        let events = json!([
            { "type": "keydown", "timestamp": 2000, "keyCategory": "character" },
            { "type": "keydown", "timestamp": 2100, "keyCategory": "character" },
            { "type": "keydown", "timestamp": 2200, "keyCategory": "shortcut", "keyLabel": "Ctrl+C" },
        ]);
        let (entries, _) = activity(&project(events, whole()), 0.0, 3.0);
        let kinds: Vec<_> = entries
            .iter()
            .map(|e| (e.kind, e.label.as_deref()))
            .collect();
        assert_eq!(kinds, [("typing", None), ("shortcut", Some("Ctrl+C"))]);
    }

    #[test]
    fn follows_cuts_and_speed() {
        // The first 4 s were cut and the rest plays at double speed.
        let segments = json!([{ "id": "s", "timelineStart": 0, "timelineEnd": 8, "sourceStart": 4,
            "sourceEnd": 20, "speed": 2 }]);
        let events = json!([
            { "type": "mousedown", "x": 600, "y": 1, "timestamp": 3000 },
            { "type": "mousedown", "x": 600, "y": 1, "timestamp": 9000 },
        ]);
        let (entries, _) = activity(&project(events, segments), 0.0, 8.0);
        assert_eq!(
            entries.iter().find(|e| e.kind == "click").unwrap().start,
            2.0
        );
        assert_eq!(entries.iter().filter(|e| e.kind == "click").count(), 1);
    }

    #[test]
    fn finds_idle_stretches_only_when_there_was_input() {
        let events = json!([{ "type": "move", "x": 1, "y": 1, "timestamp": 6000 }]);
        let (entries, _) = activity(&project(events, whole()), 0.0, 20.0);
        let idle: Vec<_> = entries.iter().map(|e| (e.kind, e.start, e.end)).collect();
        assert_eq!(idle, [("idle", 0.0, 5.0), ("idle", 5.0, 20.0)]);
        assert!(
            activity(&project(json!([]), whole()), 0.0, 20.0)
                .0
                .is_empty()
        );
    }
}
