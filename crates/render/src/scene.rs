//! What each frame of a project shows, worked out on the CPU and drawn on the GPU.

use anyhow::{Result, bail};
use screenforge_core::project::{MaskClip, MediaSegment, Project, ZoomClip};
use screenforge_core::timeline::segment_at;
use serde_json::{Value, json};

use crate::captions::{Captions, Shown};
use crate::layout::{self, FrameLayout, Geometry, Rect};
use crate::motion::{
    Camera, CameraRules, CameraTransform, Cursor, CursorRules, Pointer, Track, camera_target,
};
use crate::moves::{self, Matrix, Moves};

#[derive(Debug, Clone, PartialEq)]
pub enum Background {
    Solid([f32; 3]),
    Gradient {
        angle: f64,
        stops: Vec<(f32, [f32; 3])>,
    },
    /// Index of a built-in wallpaper.
    Wallpaper(usize),
}

/// A cursor drawn on the canvas, in its pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sprite {
    pub shape: Pointer,
    /// Where its hotspot is.
    pub at: (f64, f64),
    pub size: f64,
    pub rotation: f64,
    pub alpha: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ring {
    pub at: (f64, f64),
    pub radius: f64,
    pub width: f64,
    pub alpha: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cover {
    pub area: Rect,
    /// A color, or `None` to blur.
    pub color: Option<[f32; 3]>,
    /// The blur's standard deviation in pixels.
    pub sigma: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// The recording time shown; `None` is a black frame.
    pub source: Option<f64>,
    pub camera: CameraTransform,
    /// Where motion puts the recording, its cursor and its masks.
    pub place: Matrix,
    pub opacity: f64,
    pub rings: Vec<Ring>,
    pub sprites: Vec<Sprite>,
    pub covers: Vec<Cover>,
    pub sharpen: f64,
    pub caption: Option<Shown>,
}

/// The look that stays the same for the whole video.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub width: u32,
    pub height: u32,
    pub geometry: Geometry,
    /// The recording's size, scaled to the canvas, that the geometry is for.
    pub scaled_source: (f64, f64),
    pub background: Background,
    pub radius: f64,
    pub shadow_sigma: f64,
    pub shadow_offset: f64,
    pub shadow_opacity: f64,
}

pub struct Scene {
    pub look: Look,
    pub fps: f64,
    segments: Vec<MediaSegment>,
    zooms: Vec<ZoomClip>,
    masks: Vec<MaskClip>,
    moves: Moves,
    captions: Option<Captions>,
    frame: FrameLayout,
    /// The recording's size once scaled to the canvas.
    scaled: (f64, f64),
    /// How much smaller than the recording the canvas is.
    render_scale: f64,
    /// Where the canvas content starts, when rounding left a pixel over.
    shift: (f64, f64),
    track: Track,
    camera: Camera,
    camera_rules: CameraRules,
    cursor: Cursor,
    cursor_rules: Option<CursorRules>,
    cursor_size: f64,
    ripples: bool,
    duration: f64,
}

/// The wallpapers the editor offers, in its order.
pub const WALLPAPERS: usize = 13;

/// The editor's gradients: name, angle, colors.
type Gradient = (&'static str, f64, &'static [(f32, &'static str)]);

const GRADIENTS: &[Gradient] = &[
    ("ocean", 135.0, &[(0.0, "#0d1b2a"), (1.0, "#1b4332")]),
    (
        "sunset",
        145.0,
        &[(0.0, "#1a1028"), (0.5, "#3d1a3d"), (1.0, "#1a2840")],
    ),
    ("rose", 160.0, &[(0.0, "#1f0a1a"), (1.0, "#2a1028")]),
    (
        "aurora",
        120.0,
        &[(0.0, "#0a1628"), (0.5, "#0a2820"), (1.0, "#1e0a28")],
    ),
    ("ember", 150.0, &[(0.0, "#1a0a05"), (1.0, "#280d0a")]),
    ("slate", 135.0, &[(0.0, "#0a0f18"), (1.0, "#141e2d")]),
    ("forest", 140.0, &[(0.0, "#0a1a0f"), (1.0, "#1a2814")]),
    ("void", 180.0, &[(0.0, "#050508"), (1.0, "#0a0a14")]),
];

pub fn color(text: &str) -> [f32; 3] {
    let digits = text.trim_start_matches('#');
    let wide: String = match digits.len() {
        3 | 4 => digits.chars().flat_map(|digit| [digit, digit]).collect(),
        _ => digits.to_owned(),
    };
    let channel = |at: usize| {
        wide.get(at..at + 2)
            .and_then(|pair| u8::from_str_radix(pair, 16).ok())
            .unwrap_or(0)
    };
    [0, 2, 4].map(|at| f32::from(channel(at)) / 255.0)
}

/// The blur Pixi's BlurFilter makes: its five-tap kernel, repeated.
fn pixi_sigma(strength: f64, passes: f64) -> f64 {
    1.292 * strength / passes.sqrt()
}

/// Everything in a project this renderer cannot draw yet. An export that would lose some of it
/// must not go ahead.
pub fn not_supported(project: &Project) -> Vec<String> {
    let mut missing = Vec::new();
    let mut need = |when: bool, what: &str| {
        if when {
            missing.push(what.to_owned());
        }
    };
    let group = |name: &str| project.settings(name).cloned().unwrap_or(Value::Null);
    let filled = |name: &str| {
        project
            .extra
            .get(name)
            .and_then(Value::as_array)
            .is_some_and(|l| !l.is_empty())
    };
    let text = |value: &Value, key: &str, fallback: &str| {
        value[key].as_str().unwrap_or(fallback).to_owned()
    };

    let frame = group("frame");
    need(
        frame["background"]["type"] == "blur",
        "blurred video background",
    );
    need(
        frame["background"]["wallpaperSeed"]
            .as_f64()
            .is_some_and(|n| n < 0.0),
        "custom wallpaper",
    );
    let bar = text(&frame["windowBar"], "style", "none");
    need(
        frame["windowBar"]["enabled"] == true && bar != "none",
        "window bar",
    );

    need(
        project
            .zoom_clips
            .iter()
            .any(|clip| clip.preset == "cinematic"),
        "cinematic zoom",
    );
    need(
        group("camera")["enabled"] == true && project.result.camera_path.is_some(),
        "camera",
    );
    let shortcuts = project.result.mouse_data.iter().any(|event| {
        event.kind == "keydown"
            && event
                .extra
                .get("keyCategory")
                .and_then(Value::as_str)
                .is_some_and(|category| !matches!(category, "character" | "whitespace" | "unknown"))
    });
    need(
        group("keyboard")["enabled"] == true && shortcuts,
        "keyboard overlay",
    );
    need(!project.text_clips.is_empty(), "text");
    need(filled("musicClips"), "music");
    let cursor = group("cursor");
    let tracked = project
        .result
        .mouse_data
        .iter()
        .any(|event| event.kind == "move");
    if cursor["enabled"] != false && tracked {
        need(
            text(&cursor, "style", "cursor01") != "cursor01",
            "this cursor style",
        );
        need(text(&cursor, "effect", "none") != "none", "cursor effect");
        let click = text(&cursor, "clickEffect", "none");
        need(
            !matches!(click.as_str(), "none" | "ripple"),
            "this click effect",
        );
        need(
            text(&cursor, "clickSound", "none") != "none",
            "click sounds",
        );
    }
    missing
}

impl Scene {
    /// `source` is the recording's size, `size` the video's.
    pub fn new(project: &Project, source: (u32, u32), size: (u32, u32), fps: f64) -> Result<Self> {
        if fps <= 0.0 || !fps.is_finite() {
            bail!("the frame rate must be above 0");
        }
        let settings = project
            .settings("frame")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let frame = FrameLayout::read(&settings);
        let (source_w, source_h) = (f64::from(source.0.max(1)), f64::from(source.1.max(1)));
        let full = layout::geometry(&frame, source_w, source_h);
        let (width, height) = (f64::from(size.0), f64::from(size.1));
        let render_scale = (width / full.canvas.0.max(1.0)).min(height / full.canvas.1.max(1.0));
        let scaled = (
            (source_w * render_scale).ceil().max(1.0),
            (source_h * render_scale).ceil().max(1.0),
        );
        let mut geometry = layout::geometry(&frame, scaled.0, scaled.1);
        let shift = (
            ((width - geometry.canvas.0) / 2.0).floor(),
            ((height - geometry.canvas.1) / 2.0).floor(),
        );
        geometry.media.x += shift.0;
        geometry.media.y += shift.1;

        let background = &settings["background"];
        let number = |key: &str, fallback: f64| background[key].as_f64().unwrap_or(fallback);
        let unit = geometry.canvas.1 / 1080.0;
        let blur = number("shadowBlur", 24.0) * unit;
        let cursor = project
            .settings("cursor")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let setting = |key: &str, fallback: f64| cursor[key].as_f64().unwrap_or(fallback);
        let halflife = setting("halflife", 0.06);
        let mut zooms = project.zoom_clips.clone();
        zooms.sort_by(|a, b| a.start.total_cmp(&b.start));

        Ok(Self {
            look: Look {
                width: size.0,
                height: size.1,
                background: read_background(background),
                radius: (number("cornerRadius", 12.0) * unit)
                    .min(geometry.media.width.min(geometry.media.height) / 2.0),
                shadow_sigma: pixi_sigma(blur, 3.0),
                shadow_offset: blur * 0.25,
                shadow_opacity: if blur > 0.0 {
                    number("shadowOpacity", 0.5)
                } else {
                    0.0
                },
                geometry,
                scaled_source: scaled,
            },
            fps,
            segments: project.segments(),
            zooms,
            masks: project.mask_clips.clone(),
            moves: Moves::read(project),
            captions: Captions::read(
                project,
                Rect {
                    x: shift.0,
                    y: shift.1,
                    width: geometry.canvas.0,
                    height: geometry.canvas.1,
                },
            ),
            scaled,
            render_scale,
            shift,
            track: Track::read(project),
            camera: Camera::new(),
            camera_rules: CameraRules {
                padding: frame.padding,
                halflife,
                continuous: cursor["continuousTracking"] != false,
            },
            cursor: Cursor::default(),
            cursor_rules: (cursor["enabled"] != false).then(|| CursorRules {
                halflife,
                max_tilt: setting("maxTilt", 4.0),
                shrinks: cursor["clickShrink"] == true,
                motion_blur: cursor["motionBlur"] != false,
                hide_after: (cursor["hideWhenIdle"] == true)
                    .then(|| setting("idleHideSeconds", 5.0)),
            }),
            cursor_size: setting("size", 100.0),
            ripples: cursor["clickEffect"] == "ripple",
            duration: project.result.duration,
            frame,
        })
    }

    pub fn frame_count(&self) -> u64 {
        let end = self
            .segments
            .iter()
            .map(|segment| segment.timeline_end)
            .fold(0.0, f64::max);
        ((end * self.fps).round() as u64).max(1)
    }

    /// The segment a frame shows, if it shows video.
    pub fn segment_of(&self, index: u64) -> Option<&MediaSegment> {
        segment_at(&self.segments, index as f64 / self.fps).filter(|segment| segment.video_enabled)
    }

    pub fn source_time(&self, index: u64) -> Option<f64> {
        let segment = self.segment_of(index)?;
        let latest = (self.duration - 1.0 / 240.0).max(0.0);
        Some(
            segment
                .source_at(index as f64 / self.fps)
                .clamp(0.0, latest),
        )
    }

    /// Works out frame `index`. Frames must be asked for in order: movement builds on the last.
    pub fn frame(&mut self, index: u64) -> Frame {
        let dt = 1.0 / self.fps;
        let timeline = index as f64 / self.fps;
        let canvas = self.look.geometry.canvas;
        let Some(t) = self.source_time(index) else {
            return Frame {
                source: None,
                camera: CameraTransform::STILL,
                place: moves::IDENTITY,
                opacity: 1.0,
                rings: Vec::new(),
                sprites: Vec::new(),
                covers: Vec::new(),
                sharpen: 0.0,
                caption: None,
            };
        };
        let place = self.track.place(t).map(|place| (place.x, place.y));
        let in_crop = place.map(|place| self.frame.to_crop(place));
        let target = camera_target(&self.zooms, timeline, in_crop);
        let mut camera = self
            .camera
            .step(target, in_crop, self.camera_rules, dt, canvas);
        // The camera moves the content, which starts a pixel in when rounding left one over.
        camera.offset.0 += self.shift.0 * (1.0 - camera.scale);
        camera.offset.1 += self.shift.1 * (1.0 - camera.scale);
        let zoom = target.map_or(1.0, |target| target.scale);

        let mut sprites = Vec::new();
        let mut rings = Vec::new();
        let hidden = self
            .segment_of(index)
            .is_some_and(|segment| segment.extra.get("cursorEnabled") == Some(&json!(false)));
        if let Some(rules) = self.cursor_rules.filter(|_| !hidden) {
            self.draw_cursor(t, dt, zoom, camera, rules, &mut sprites, &mut rings);
        }

        let covers = self
            .masks
            .iter()
            .filter(|mask| timeline >= mask.start && timeline < mask.end)
            .map(|mask| {
                let at = camera.apply((
                    mask.x * canvas.0 + self.shift.0,
                    mask.y * canvas.1 + self.shift.1,
                ));
                Cover {
                    area: Rect {
                        x: at.0,
                        y: at.1,
                        width: mask.width * canvas.0 * camera.scale,
                        height: mask.height * canvas.1 * camera.scale,
                    },
                    color: (mask.kind == "solid").then(|| color(&mask.color)),
                    sigma: pixi_sigma(mask.blur_amount / 2.0, 4.0),
                }
            })
            .collect();

        let gate = crate::motion::smoother_step((camera.scale - 1.75) / 0.25);
        let base = ((1.0 - self.render_scale) * 0.9).max(0.0);
        let sharpen = (base + ((camera.scale - 1.0) * 1.2).max(0.0) * gate).min(2.0);
        let pose = self.moves.at(timeline);
        let (place, opacity) = if pose.is_rest() {
            (moves::IDENTITY, 1.0)
        } else {
            let media = self.look.geometry.media;
            let corner = camera.apply((media.x, media.y));
            let panel = Rect {
                x: corner.0,
                y: corner.1,
                width: media.width * camera.scale,
                height: media.height * camera.scale,
            };
            let size = (f64::from(self.look.width), f64::from(self.look.height));
            (moves::placement(pose, size, panel), pose.opacity)
        };
        Frame {
            source: Some(t),
            camera,
            place,
            opacity,
            rings,
            sprites,
            covers,
            sharpen,
            caption: self.captions.as_mut().and_then(|captions| captions.at(t)),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_cursor(
        &mut self,
        t: f64,
        dt: f64,
        zoom: f64,
        camera: CameraTransform,
        rules: CursorRules,
        sprites: &mut Vec<Sprite>,
        rings: &mut Vec<Ring>,
    ) {
        let g = self.look.geometry;
        let (fx, fy) = (
            g.media.width / g.crop.width.max(1.0),
            g.media.height / g.crop.height.max(1.0),
        );
        let frame_scale = (fx + fy) / 2.0;
        let scaled = self.scaled;
        let on_canvas = move |(x, y): (f64, f64)| {
            camera.apply((
                g.media.x + (x * scaled.0 - g.crop.x) * fx,
                g.media.y + (y * scaled.1 - g.crop.y) * fy,
            ))
        };
        let base = g.canvas.1 / 1080.0 * (self.cursor_size / 100.0) * frame_scale * zoom;
        let Some(state) = self.cursor.step(&self.track, t, dt, rules) else {
            return;
        };
        let velocity = (
            state.velocity.0 * scaled.0 * frame_scale * zoom,
            state.velocity.1 * scaled.1 * frame_scale * zoom,
        );
        let rotation = self.cursor.turn(velocity, rules.max_tilt, dt);
        if !state.visible {
            return;
        }
        let at = on_canvas((state.x, state.y));
        // The cursor images are 52 units across.
        let size = 52.0 * base * state.scale;
        let sprite = |shape, at, alpha| Sprite {
            shape,
            at,
            size,
            rotation,
            alpha,
        };

        let speed = velocity.0.hypot(velocity.1);
        if rules.motion_blur && speed >= 100.0 {
            let reach = (speed * dt * 3.0).min(36.0 * base);
            let shape = state.fading.map_or(state.shape, |(shape, _)| shape);
            for step in 1..=6 {
                let part = f64::from(step) / 6.0;
                let behind = (
                    at.0 - velocity.0 / speed * reach * part,
                    at.1 - velocity.1 / speed * reach * part,
                );
                if part < 1.0 {
                    sprites.push(sprite(shape, behind, (1.0 - part) * 0.18));
                }
            }
        }
        if self.ripples {
            for click in self
                .track
                .clicks
                .iter()
                .filter(|click| (0.0..=0.45).contains(&(t - click.0)))
            {
                let progress = (t - click.0) / 0.45;
                rings.push(Ring {
                    at: on_canvas((click.1, click.2)),
                    radius: 32.0 * base * progress,
                    width: 1.5 * base,
                    alpha: (1.0 - progress) * 0.55,
                });
            }
        }
        match state.fading {
            Some((old, progress)) => {
                sprites.push(sprite(old, at, 1.0 - progress));
                sprites.push(sprite(state.shape, at, progress));
            }
            None => sprites.push(sprite(state.shape, at, 1.0)),
        }
    }
}

fn read_background(value: &Value) -> Background {
    let text = |key: &str, fallback: &str| value[key].as_str().unwrap_or(fallback).to_owned();
    match value["type"].as_str().unwrap_or("wallpaper") {
        "solid" => Background::Solid(color(&text("solidColor", "#0f0f14"))),
        "gradient" => {
            let id = text("gradientPresetId", "ocean");
            if id == "custom" {
                return Background::Gradient {
                    angle: value["gradientAngle"].as_f64().unwrap_or(135.0),
                    stops: vec![
                        (0.0, color(&text("gradientFrom", "#0d1b2a"))),
                        (1.0, color(&text("gradientTo", "#1b4332"))),
                    ],
                };
            }
            let preset = GRADIENTS
                .iter()
                .find(|preset| preset.0 == id)
                .unwrap_or(&GRADIENTS[0]);
            Background::Gradient {
                angle: preset.1,
                stops: preset.2.iter().map(|(at, hex)| (*at, color(hex))).collect(),
            }
        }
        _ => {
            let seed = value["wallpaperSeed"].as_f64().unwrap_or(0.0).max(0.0) as usize;
            Background::Wallpaper(seed % WALLPAPERS)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(extra: Value) -> Project {
        let mut value = json!({ "id": "p", "name": "p",
            "result": { "filePath": "/a", "duration": 4.0, "startTime": 1000, "mouseData": [
                { "type": "move", "x": 50, "y": 50, "timestamp": 1000 }],
                "recordingArea": { "x": 0, "y": 0, "width": 100, "height": 100 } },
            "frame": { "background": { "type": "solid", "solidColor": "#ff0000", "padding": 0 } } });
        for (key, item) in extra.as_object().unwrap() {
            value[key] = item.clone();
        }
        serde_json::from_value(value).unwrap()
    }

    fn scene(extra: Value) -> Scene {
        Scene::new(&project(extra), (1920, 1080), (1920, 1080), 30.0).unwrap()
    }

    #[test]
    fn counts_frames_and_shows_black_in_gaps() {
        let mut scene = scene(json!({ "mediaSegments": [
            { "id": "a", "timelineStart": 0, "timelineEnd": 1, "sourceStart": 0, "sourceEnd": 2, "speed": 2 },
            { "id": "b", "timelineStart": 2, "timelineEnd": 3, "sourceStart": 2, "sourceEnd": 3 },
        ] }));
        assert_eq!(scene.frame_count(), 90);
        assert_eq!(scene.source_time(15), Some(1.0));
        assert_eq!(scene.frame(45).source, None);
        assert_eq!(scene.source_time(60), Some(2.0));
    }

    #[test]
    fn the_cursor_is_drawn_where_it_was() {
        let frame = scene(json!({})).frame(0);
        assert_eq!(frame.sprites.len(), 1);
        let sprite = frame.sprites[0];
        assert!((sprite.at.0 - 960.0).abs() < 0.5 && (sprite.at.1 - 540.0).abs() < 0.5);
        assert!((sprite.size - 52.0).abs() < 1e-6);
        assert!(
            scene(json!({ "cursor": { "enabled": false } }))
                .frame(0)
                .sprites
                .is_empty()
        );
    }

    #[test]
    fn masks_follow_the_zoom() {
        let mut scene = scene(json!({
            "zoomClips": [{ "id": "z", "start": 0, "end": 4, "scale": 2, "cx": 0, "cy": 0,
                "easeIn": 0.1, "easeOut": 0.1, "mode": "manual" }],
            "maskClips": [{ "id": "m", "start": 0, "end": 4, "x": 0.25, "y": 0.25, "width": 0.1,
                "height": 0.1, "type": "solid", "blurAmount": 8, "color": "#000000" }],
        }));
        let frame = (0..60).map(|index| scene.frame(index)).last().unwrap();
        assert_eq!(frame.camera.scale, 2.0);
        let area = frame.covers[0].area;
        assert!(
            (area.x - 960.0).abs() < 1.0 && (area.width - 384.0).abs() < 1e-6,
            "{area:?}"
        );
        assert_eq!(frame.covers[0].color, Some([0.0; 3]));
    }

    #[test]
    fn says_what_it_cannot_draw() {
        assert!(not_supported(&project(json!({}))).is_empty());
        let missing = not_supported(&project(json!({
            "textClips": [{ "id": "t", "start": 0, "end": 1, "content": "x", "x": 0, "y": 0, "width": 1 }],
            "cursor": { "effect": "spotlight" },
        })));
        assert_eq!(missing, ["text", "cursor effect"]);
    }

    #[test]
    fn reads_colors() {
        assert_eq!(color("#ff8000"), [1.0, 128.0 / 255.0, 0.0]);
        assert_eq!(color("#fff"), [1.0; 3]);
        assert_eq!(color("nonsense"), [0.0; 3]);
    }
}
