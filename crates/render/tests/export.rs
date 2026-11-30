//! Real exports, where there is a GPU and FFmpeg. Elsewhere these say that they were skipped.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use screenforge_core::project::Project;
use screenforge_media::{Ffmpeg, Quality};
use screenforge_render::export::{Format, Options, Resolution, export, still};
use screenforge_render::gpu::Gpu;
use serde_json::{Value, json};

fn available() -> bool {
    let missing = match (
        Gpu::open(),
        Ffmpeg::find().and_then(|ffmpeg| ffmpeg.encoder()),
    ) {
        (Err(error), _) => Some(error),
        (_, Err(error)) => Some(error),
        _ => None,
    };
    if let Some(error) = &missing {
        // Set where the machine is known to have both, so a skip cannot pass for a success.
        assert!(
            std::env::var_os("SCREENFORGE_REQUIRE_GPU").is_none(),
            "{error:#}"
        );
        eprintln!("SKIPPED: {error:#}");
    }
    missing.is_none()
}

fn media(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures/export/media")
        .join(name)
}

fn project(extra: Value) -> Project {
    let mut value = json!({
        "id": "test", "name": "Test",
        "result": { "filePath": media("screen-audio.mp4"), "duration": 3.0, "startTime": 1000,
            "mouseData": [], "recordingArea": { "x": 0, "y": 0, "width": 320, "height": 180 } },
        "frame": { "background": { "type": "solid", "solidColor": "#204060", "padding": 0.1,
            "cornerRadius": 10, "shadowBlur": 0, "shadowOpacity": 0 } },
    });
    for (key, item) in extra.as_object().unwrap() {
        value[key] = item.clone();
    }
    serde_json::from_value(value).unwrap()
}

fn options(output: PathBuf) -> Options {
    Options {
        format: Format::of(&output).unwrap(),
        output,
        resolution: Resolution::P720,
        fps: 30.0,
        quality: Quality::Fast,
        audio: true,
        audio_kbps: 128,
    }
}

fn streams(file: &Path) -> Vec<(String, f64)> {
    let output = Command::new("ffprobe")
        .args(["-v", "error", "-of", "json", "-show_streams"])
        .arg(file)
        .output()
        .unwrap();
    let parsed: Value = serde_json::from_slice(&output.stdout).unwrap();
    let streams = parsed["streams"].as_array().unwrap().iter();
    streams
        .map(|stream| {
            let seconds = stream["duration"].as_str().unwrap_or("0").parse().unwrap();
            (stream["codec_type"].as_str().unwrap().to_owned(), seconds)
        })
        .collect()
}

#[test]
fn picture_and_sound_last_as_long_as_the_timeline() {
    if !available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = project(json!({ "mediaSegments": [
        { "id": "a", "timelineStart": 0, "timelineEnd": 1, "sourceStart": 0, "sourceEnd": 2, "speed": 2 },
        { "id": "b", "timelineStart": 1.5, "timelineEnd": 2.5, "sourceStart": 2, "sourceEnd": 3 },
    ] }));
    let output = dir.path().join("video.mp4");
    let mut last = 0;
    let report = export(
        &project,
        &options(output.clone()),
        &AtomicBool::new(false),
        |done, _| last = done,
    )
    .unwrap();
    assert_eq!(
        (report.width, report.height, report.frames, last),
        (1280, 720, 75, 75)
    );
    let streams = streams(&output);
    assert_eq!(streams.len(), 2, "{streams:?}");
    for (kind, seconds) in streams {
        assert!((seconds - 2.5).abs() < 0.1, "{kind} lasts {seconds}");
    }
}

#[test]
fn a_cancelled_export_leaves_nothing() {
    if !available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let cancel = AtomicBool::new(false);
    let result = export(
        &project(json!({})),
        &options(dir.path().join("video.mp4")),
        &cancel,
        |done, _| {
            if done == 5 {
                cancel.store(true, Ordering::Relaxed);
            }
        },
    );
    assert!(result.unwrap_err().to_string().contains("cancelled"));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn says_why_the_video_could_not_be_written() {
    if !available() {
        return;
    }
    let error = export(
        &project(json!({})),
        &options(PathBuf::from("/nonexistent/video.mp4")),
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap_err();
    assert!(
        format!("{error:#}").contains("No such file or directory"),
        "{error:#}"
    );
}

#[test]
fn refuses_what_it_would_not_draw() {
    let dir = tempfile::tempdir().unwrap();
    let project = project(json!({ "zoomClips": [
        { "id": "z", "start": 0, "end": 1, "scale": 2, "cx": 0, "cy": 0, "easeIn": 0.1,
          "easeOut": 0.1, "mode": "manual", "preset": "spiral" }] }));
    let output = dir.path().join("video.mp4");
    let error = export(
        &project,
        &options(output.clone()),
        &AtomicBool::new(false),
        |_, _| {},
    )
    .unwrap_err();
    assert!(error.to_string().contains("the spiral zoom"), "{error}");
    assert!(!output.exists());
}

#[test]
fn other_formats_are_what_their_name_says() {
    if !available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let project = project(json!({ "mediaSegments": [
        { "id": "a", "timelineStart": 0, "timelineEnd": 1, "sourceStart": 0, "sourceEnd": 1 }] }));
    for (name, kinds) in [
        ("video.webm", vec!["video", "audio"]),
        ("video.mov", vec!["video", "audio"]),
        ("video.gif", vec!["video"]),
    ] {
        let output = dir.path().join(name);
        let options = Options {
            fps: 20.0,
            ..options(output.clone())
        };
        export(&project, &options, &AtomicBool::new(false), |_, _| {}).unwrap();
        let found: Vec<_> = streams(&output).into_iter().map(|(kind, _)| kind).collect();
        assert_eq!(found, kinds, "{name}");
        // Nothing else was left there.
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        std::fs::remove_file(output).unwrap();
    }
}

#[test]
fn the_camera_text_keys_and_the_cursor_are_drawn() {
    if !available() {
        return;
    }
    let extra = |camera: bool| {
        json!({
            "result": { "filePath": media("screen-audio.mp4"), "cameraPath": media("screen-audio.mp4"),
                "duration": 3.0, "startTime": 1000,
                "recordingArea": { "x": 0, "y": 0, "width": 320, "height": 180 },
                "mouseData": [
                    { "type": "move", "x": 160, "y": 90, "timestamp": 1000 },
                    { "type": "keydown", "keyCategory": "shortcut", "keyLabel": "S",
                      "modifiers": { "ctrl": true }, "timestamp": 1400 }] },
            "frame": { "background": { "type": "solid", "solidColor": "#000000", "padding": 0.5,
                "cornerRadius": 0, "shadowBlur": 0, "shadowOpacity": 0 } },
            "cursor": { "style": "touch", "size": 300 },
            "keyboard": { "enabled": true, "background": "light", "opacity": 1 },
            "camera": { "enabled": camera, "shape": "square", "roundness": 0, "shadow": { "blur": 0, "opacity": 0 } },
            "cameraClips": [{ "id": "c", "start": 0, "end": 3, "x": 0.02, "y": 0.02, "size": 0.2 }],
            "textClips": [{ "id": "t", "start": 0, "end": 3, "content": "", "x": 0.8, "y": 0.1,
                "width": 0.1, "height": 0.1, "fontSize": 40, "fontFamily": "sans-serif",
                "backgroundColor": "#00ff00", "backgroundOpacity": 100, "backgroundPadding": 0,
                "color": "#ffffff", "align": "left" }],
        })
    };
    let pixel = |picture: &screenforge_render::export::Still, x: f64, y: f64| {
        let at = ((y * 720.0) as usize * 1280 + (x * 1280.0) as usize) * 4;
        <[u8; 3]>::try_from(&picture.pixels[at..at + 3]).unwrap()
    };
    let with = still(&project(extra(true)), 1.0, Resolution::P720).unwrap();
    assert!(with.missing.is_empty(), "{:?}", with.missing);
    let without = still(&project(extra(false)), 1.0, Resolution::P720).unwrap();
    // The camera, in the corner, which is otherwise the background.
    assert_ne!(pixel(&with, 0.1, 0.15), [0, 0, 0]);
    assert_eq!(pixel(&without, 0.1, 0.15), [0, 0, 0]);
    // The text's box.
    assert_eq!(pixel(&with, 0.85, 0.15), [0, 255, 0]);
    // The keys' panel, at the bottom.
    let keys = pixel(&with, 0.5, 0.875);
    assert!(keys.iter().all(|part| *part > 180), "{keys:?}");
    // The touch cursor greys what is under it.
    let mut other = extra(false);
    other["cursor"]["enabled"] = json!(false);
    let bare = still(&project(other), 1.0, Resolution::P720).unwrap();
    assert_ne!(pixel(&without, 0.5, 0.5), pixel(&bare, 0.5, 0.5));
}

#[test]
fn a_still_shows_the_background_the_recording_and_a_mask() {
    if !available() {
        return;
    }
    let project = project(json!({ "maskClips": [
        { "id": "m", "start": 0, "end": 3, "x": 0.4, "y": 0.4, "width": 0.2, "height": 0.2,
          "type": "solid", "blurAmount": 8, "color": "#ff8000" }] }));
    let picture = still(&project, 1.0, Resolution::P720).unwrap();
    assert_eq!((picture.width, picture.height), (1280, 720));
    let pixel = |x: usize, y: usize| {
        let at = (y * 1280 + x) * 4;
        [
            picture.pixels[at],
            picture.pixels[at + 1],
            picture.pixels[at + 2],
        ]
    };
    assert_eq!(pixel(10, 10), [0x20, 0x40, 0x60]);
    assert_eq!(pixel(640, 360), [0xff, 0x80, 0x00]);
    assert_ne!(pixel(200, 200), [0x20, 0x40, 0x60]);
    assert!(picture.png().unwrap().starts_with(b"\x89PNG"));
}

#[test]
fn a_blur_mask_hides_detail() {
    if !available() {
        return;
    }
    let sharp = still(&project(json!({})), 1.0, Resolution::P720).unwrap();
    let masked = project(json!({ "maskClips": [
        { "id": "m", "start": 0, "end": 3, "x": 0, "y": 0, "width": 1, "height": 1,
          "type": "blur", "blurAmount": 40, "color": "#000000" }] }));
    let blurred = still(&masked, 1.0, Resolution::P720).unwrap();
    let detail = |pixels: &[u8]| -> u64 {
        let pixels = pixels.as_chunks::<4>().0;
        let pairs = pixels.iter().zip(&pixels[1..]);
        pairs
            .map(|(a, b)| u64::from(a[1].abs_diff(b[1])).pow(2))
            .sum()
    };
    let (before, after) = (detail(&sharp.pixels), detail(&blurred.pixels));
    assert!(after * 10 < before, "{before} to {after}");
}
