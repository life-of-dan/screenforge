//! Where the camera's picture is: a port of `src/lib/effects/camera`.

use screenforge_core::project::{MediaSegment, Project};
use screenforge_core::timeline::segment_at;
use serde_json::{Value, json};

use crate::layout::Rect;
use crate::motion::clamp;
use crate::scene::pixi_sigma;

const SIDE: f64 = 0.3;
/// How close a zoom comes before the side camera has left its panel.
const POPPED_OUT: f64 = 1.3;
const HALF_CHANGE: f64 = 0.25;

fn ease(t: f64) -> f64 {
    let t = clamp(t, 0.0, 1.0);
    -((std::f64::consts::PI * t).cos() - 1.0) / 2.0
}

fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn mix_rect(a: Rect, b: Rect, t: f64) -> Rect {
    Rect {
        x: mix(a.x, b.x, t),
        y: mix(a.y, b.y, t),
        width: mix(a.width, b.width, t),
        height: mix(a.height, b.height, t),
    }
}

/// How far out of its panel a side camera is, at a zoom.
fn popped(zoom: f64) -> f64 {
    ease((zoom - 1.0) / (POPPED_OUT - 1.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    Corner,
    Full,
    Left,
    Right,
}

impl Layout {
    fn is_side(self) -> bool {
        matches!(self, Self::Left | Self::Right)
    }
}

#[derive(Debug, Clone)]
struct Clip {
    start: f64,
    end: f64,
    x: f64,
    y: f64,
    size: f64,
    layout: Layout,
}

/// The camera on a frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    pub area: Rect,
    pub radius: f64,
    pub shadow_sigma: f64,
    pub shadow_down: f64,
    pub shadow_alpha: f64,
    /// How blurred the picture itself is.
    pub blur: f64,
    pub mirror: bool,
    /// Where the recording goes beside it: its panel, and the space to leave around it.
    pub panel: Option<(Rect, f64)>,
}

/// A camera and all it shows.
pub struct Webcam {
    clips: Vec<Clip>,
    pub segments: Vec<MediaSegment>,
    aspect: f64,
    roundness: f64,
    mirror: bool,
    zoom_response: f64,
    shadow: (f64, f64),
    blur: f64,
    panel_radius: f64,
    zoom_radius: f64,
    panel_padding: f64,
    frame_shadow: (f64, f64),
}

impl Webcam {
    /// None when the project shows none.
    pub fn read(project: &Project) -> Option<Self> {
        let settings = project.settings("camera")?;
        project.result.camera_path.as_ref()?;
        if settings["enabled"] != true {
            return None;
        }
        let number = |key: &str, fallback: f64| settings[key].as_f64().unwrap_or(fallback);
        let mut clips: Vec<_> = project
            .camera_clips
            .iter()
            .map(|clip| Clip {
                start: clip.start,
                end: clip.end,
                x: clip.x,
                y: clip.y,
                size: clip.size,
                layout: match clip.extra.get("layout").and_then(Value::as_str) {
                    Some("full") => Layout::Full,
                    Some("left") => Layout::Left,
                    Some("right") => Layout::Right,
                    _ => Layout::Corner,
                },
            })
            .collect();
        if clips.is_empty() {
            return None;
        }
        clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        let frame = project
            .settings("frame")
            .map_or(json!({}), |frame| frame["background"].clone());
        Some(Self {
            clips,
            segments: segments(project),
            aspect: match settings["shape"].as_str() {
                Some("vertical") => 9.0 / 16.0,
                Some("horizontal") => 16.0 / 9.0,
                _ => 1.0,
            },
            roundness: number("roundness", 0.66),
            mirror: settings["mirror"] == true,
            zoom_response: number("zoomResponse", 0.15),
            shadow: (
                settings["shadow"]["blur"].as_f64().unwrap_or(24.0).max(0.0),
                clamp(
                    settings["shadow"]["opacity"].as_f64().unwrap_or(0.35),
                    0.0,
                    1.0,
                ),
            ),
            blur: number("backgroundBlur", 0.0).max(0.0),
            panel_radius: number("fixedRadius", 80.0).max(0.0),
            zoom_radius: number("zoomRadiusScale", 1.0),
            panel_padding: number("fixedPadding", 20.0),
            frame_shadow: (
                frame["shadowBlur"].as_f64().unwrap_or(24.0),
                frame["shadowOpacity"].as_f64().unwrap_or(0.5),
            ),
        })
    }

    /// The camera's time at one of the video's, if it has a picture then.
    pub fn source_at(&self, timeline: f64) -> Option<f64> {
        let segment = segment_at(&self.segments, timeline)?;
        Some(segment.source_at(timeline))
    }

    /// How much smaller the camera is in a zoom.
    fn shrink(&self, zoom: f64) -> f64 {
        let response = clamp(self.zoom_response, 0.0, 1.0);
        clamp(1.0 / (1.0 + response * (zoom.max(1.0) - 1.0)), 0.35, 1.0)
    }

    fn corner(&self, clip: &Clip, canvas: (f64, f64), zoom: f64) -> Rect {
        let (wide, high) = canvas;
        let (least, most) = (wide * 0.08, wide * 0.65);
        let tallest = high * 0.9;
        let fit = |width: f64| {
            let height = width / self.aspect;
            if height > tallest {
                (tallest * self.aspect, tallest)
            } else {
                (width, height)
            }
        };
        let base = fit(clamp(clip.size, 0.08, 0.65) * wide);
        let size = fit(clamp(base.0 * self.shrink(zoom), least, most));
        let keep = |at: f64, length: f64, room: f64| clamp(at, 0.0, (room - length).max(0.0));
        let x = keep(clip.x * wide, base.0, wide);
        let y = keep(clip.y * high, base.1, high);
        Rect {
            x: keep(x + (base.0 - size.0) / 2.0, size.0, wide),
            y: keep(y + (base.1 - size.1) / 2.0, size.1, high),
            width: size.0,
            height: size.1,
        }
    }

    fn area(&self, clip: &Clip, canvas: (f64, f64), zoom: f64) -> Rect {
        let (wide, high) = canvas;
        match clip.layout {
            Layout::Corner => self.corner(clip, canvas, zoom),
            Layout::Full => whole(canvas),
            Layout::Left | Layout::Right => {
                let side = wide * SIDE;
                let pad = self.panel_padding * (high / 1080.0);
                let left = if clip.layout == Layout::Left {
                    0.0
                } else {
                    wide - side
                };
                let panel = Rect {
                    x: left + pad,
                    y: pad,
                    width: side - pad * 2.0,
                    height: high - pad * 2.0,
                };
                let scale = self.shrink(zoom);
                let (w, h) = (panel.width * scale, panel.height * scale);
                let floating = Rect {
                    x: if clip.layout == Layout::Right {
                        panel.x + (panel.width - w)
                    } else {
                        panel.x
                    },
                    y: panel.y + (panel.height - h) / 2.0,
                    width: w,
                    height: h,
                };
                mix_rect(panel, floating, popped(zoom))
            }
        }
    }

    fn radius(&self, layout: Layout, area: Rect, canvas: (f64, f64), zoom: f64) -> f64 {
        match layout {
            Layout::Full => 0.0,
            Layout::Left | Layout::Right => {
                let panel = self.panel_radius * (canvas.1 / 1080.0);
                mix(panel, panel * self.zoom_radius, popped(zoom))
            }
            Layout::Corner => {
                let base = clamp(self.roundness, 0.0, 1.0) * (area.width.min(area.height) / 2.0);
                mix(base, base * self.zoom_radius, ease(zoom - 1.0))
            }
        }
    }

    /// Where the recording is beside a side camera: all of the canvas beside others.
    fn screen(&self, clip: &Clip, canvas: (f64, f64), zoom: f64) -> Rect {
        let side = canvas.0 * SIDE;
        let x = match clip.layout {
            Layout::Left => side,
            Layout::Right => 0.0,
            Layout::Corner | Layout::Full => return whole(canvas),
        };
        let panel = Rect {
            x,
            y: 0.0,
            width: canvas.0 - side,
            height: canvas.1,
        };
        mix_rect(panel, whole(canvas), popped(zoom))
    }

    /// What shows at a moment of the video.
    pub fn at(&self, t: f64, canvas: (f64, f64), zoom: f64) -> Option<Shown> {
        let last = self.clips.len() - 1;
        let index = self
            .clips
            .iter()
            .position(|clip| t >= clip.start && t < clip.end)
            .or_else(|| ((t - self.clips[last].end).abs() < 0.002).then_some(last))?;
        let clip = &self.clips[index];
        let next = self.clips.get(index + 1);
        let before = index.checked_sub(1).map(|before| &self.clips[before]);
        // Between two clips, and how far from the first to the second.
        let (from, to, part) = match (next, before) {
            (Some(next), _) if t >= clip.end - HALF_CHANGE => (
                clip,
                next,
                ease((t - (clip.end - HALF_CHANGE)) / (HALF_CHANGE * 2.0)),
            ),
            (_, Some(before)) if t <= clip.start + HALF_CHANGE => {
                let part = (t - clip.start + HALF_CHANGE) / (HALF_CHANGE * 2.0);
                (before, clip, ease(part))
            }
            _ => (clip, clip, 0.0),
        };
        let (a, b) = (self.area(from, canvas, zoom), self.area(to, canvas, zoom));
        let area = mix_rect(a, b, part);
        let screen = mix_rect(
            self.screen(from, canvas, zoom),
            self.screen(to, canvas, zoom),
            part,
        );
        let unit = canvas.1 / 1080.0;
        let is_side = clip.layout.is_side();
        let out = if is_side { popped(zoom) } else { 0.0 };
        let radius = if is_side {
            let panel = self.panel_radius * unit;
            mix(panel, panel * self.zoom_radius, out)
        } else {
            mix(
                self.radius(from.layout, a, canvas, zoom),
                self.radius(to.layout, b, canvas, zoom),
                part,
            )
        };
        let (blur, alpha) = if is_side {
            (
                mix(self.frame_shadow.0, self.shadow.0, out),
                clamp(mix(self.frame_shadow.1, self.shadow.1, out), 0.0, 1.0),
            )
        } else {
            (self.shadow.0, (self.shadow.1 * 1.15).min(1.0))
        };
        let blur = blur * unit;
        let is_whole = |rect: Rect| {
            rect.x.abs() < 0.5
                && rect.y.abs() < 0.5
                && (rect.width - canvas.0).abs() < 0.5
                && (rect.height - canvas.1).abs() < 0.5
        };
        Some(Shown {
            area,
            radius: radius.clamp(0.0, area.width.min(area.height).max(0.0) / 2.0),
            // The frame's shadow is a blurred shape, the corner's a drop shadow: they blur by
            // different filters.
            shadow_sigma: if is_side {
                pixi_sigma(blur, 3.0)
            } else {
                blur * 0.6
            },
            shadow_down: if is_side {
                blur * 0.25
            } else {
                (blur * 0.22).max(1.0)
            },
            shadow_alpha: if blur > 0.0 { alpha } else { 0.0 },
            blur: pixi_sigma(self.blur, 3.0),
            mirror: self.mirror,
            panel: (!is_whole(screen)).then(|| {
                let inset = self.panel_padding * (canvas.0.min(canvas.1) / 1080.0);
                (screen, inset)
            }),
        })
    }
}

fn whole(canvas: (f64, f64)) -> Rect {
    Rect {
        x: 0.0,
        y: 0.0,
        width: canvas.0,
        height: canvas.1,
    }
}

/// What of the camera's recording plays when: the recording's own cuts unless it has others.
fn segments(project: &Project) -> Vec<MediaSegment> {
    let own = project
        .extra
        .get("cameraMediaSegments")
        .and_then(|own| serde_json::from_value::<Vec<MediaSegment>>(own.clone()).ok())
        .filter(|own| !own.is_empty());
    let mut segments = own.unwrap_or_else(|| project.segments());
    segments.sort_by(|a, b| a.timeline_start.total_cmp(&b.timeline_start));
    segments
}

#[cfg(test)]
mod tests {
    use super::*;

    const CANVAS: (f64, f64) = (1920.0, 1080.0);

    fn webcam(clips: Value, extra: Value) -> Webcam {
        let mut camera = json!({
            "enabled": true, "x": 0.7, "y": 0.6, "size": 0.22, "shape": "square",
            "roundness": 0.5, "mirror": false, "zoomResponse": 0.5,
            "shadow": { "blur": 24, "opacity": 0.4 }, "backgroundBlur": 0, "fixedRadius": 80,
            "zoomRadiusScale": 0.5, "fixedPadding": 20
        });
        for (key, value) in extra.as_object().unwrap() {
            camera[key] = value.clone();
        }
        let project = json!({
            "id": "p", "name": "p", "camera": camera, "cameraClips": clips,
            "result": { "filePath": "/a", "cameraPath": "/c", "duration": 10.0 }
        });
        Webcam::read(&serde_json::from_value(project).unwrap()).unwrap()
    }

    fn clip(id: &str, start: f64, end: f64, layout: &str) -> Value {
        json!({ "id": id, "start": start, "end": end, "x": 0.7, "y": 0.6, "size": 0.2,
            "layout": layout })
    }

    #[test]
    fn it_is_where_its_clip_puts_it() {
        let webcam = webcam(json!([clip("a", 1.0, 4.0, "pip")]), json!({}));
        assert!(webcam.at(0.5, CANVAS, 1.0).is_none());
        let shown = webcam.at(2.0, CANVAS, 1.0).unwrap();
        assert_eq!(
            shown.area,
            Rect {
                x: 1344.0,
                y: 648.0,
                width: 384.0,
                height: 384.0
            }
        );
        assert_eq!(shown.radius, 96.0);
        assert!(shown.panel.is_none());
        assert_eq!(webcam.source_at(2.0), Some(2.0));
    }

    #[test]
    fn a_zoom_makes_it_smaller_and_less_round() {
        let webcam = webcam(json!([clip("a", 0.0, 4.0, "pip")]), json!({}));
        let shown = webcam.at(2.0, CANVAS, 2.0).unwrap();
        assert!((shown.area.width - 256.0).abs() < 1e-9);
        // In the same middle.
        assert!((shown.area.x + 128.0 - 1536.0).abs() < 1e-9);
        assert!((shown.radius - 32.0).abs() < 1e-9);
    }

    #[test]
    fn beside_the_recording_it_takes_a_panel_until_a_zoom() {
        let webcam = webcam(json!([clip("a", 0.0, 4.0, "right")]), json!({}));
        let shown = webcam.at(2.0, CANVAS, 1.0).unwrap();
        assert_eq!((shown.area.x, shown.area.y), (1364.0, 20.0));
        let (screen, inset) = shown.panel.unwrap();
        assert_eq!((screen.x, screen.width, inset), (0.0, 1344.0, 20.0));
        assert_eq!(shown.radius, 80.0);
        assert!(webcam.at(2.0, CANVAS, 1.5).unwrap().panel.is_none());
    }

    #[test]
    fn it_glides_from_clip_to_clip() {
        let mut other = clip("b", 4.0, 8.0, "pip");
        other["x"] = json!(0.1);
        let webcam = webcam(json!([clip("a", 0.0, 4.0, "pip"), other]), json!({}));
        let x = |t| webcam.at(t, CANVAS, 1.0).unwrap().area.x;
        assert_eq!(x(3.0), 1344.0);
        let middle = (1344.0 + 192.0) / 2.0;
        assert!((x(3.9999) - middle).abs() < 1.0 && (x(4.0) - middle).abs() < 1.0);
        assert_eq!(x(4.5), 192.0);
    }

    #[test]
    fn it_fills_the_canvas_when_asked_to() {
        let webcam = webcam(json!([clip("a", 0.0, 4.0, "full")]), json!({}));
        let shown = webcam.at(2.0, CANVAS, 1.0).unwrap();
        assert_eq!(shown.area, whole(CANVAS));
        assert_eq!(shown.radius, 0.0);
    }
}
