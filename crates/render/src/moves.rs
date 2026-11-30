//! Motion clips: how the recording moves, scales, tilts and fades over the background.
//!
//! A port of `src/lib/animation/` (motionClips, sceneMotion, easing, migrateTransitions).

use screenforge_core::project::{MediaSegment, Project};
use serde_json::Value;

use crate::layout::Rect;

/// Where the recording is. Offsets are parts of the canvas, angles degrees.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pose {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
    pub rotation: f64,
    pub tilt_x: f64,
    pub tilt_y: f64,
    pub opacity: f64,
}

impl Pose {
    pub const REST: Self = Self {
        scale: 1.0,
        x: 0.0,
        y: 0.0,
        rotation: 0.0,
        tilt_x: 0.0,
        tilt_y: 0.0,
        opacity: 1.0,
    };

    fn clamped(self) -> Self {
        Self {
            scale: self.scale.clamp(0.2, 3.0),
            x: self.x.clamp(-1.0, 1.0),
            y: self.y.clamp(-1.0, 1.0),
            rotation: self.rotation.clamp(-180.0, 180.0),
            tilt_x: self.tilt_x.clamp(-60.0, 60.0),
            tilt_y: self.tilt_y.clamp(-60.0, 60.0),
            opacity: self.opacity.clamp(0.0, 1.0),
        }
    }

    /// `other` on top of this one: sizes and opacities multiply, the rest add.
    fn then(self, other: Self) -> Self {
        Self {
            scale: self.scale * other.scale,
            x: self.x + other.x,
            y: self.y + other.y,
            rotation: self.rotation + other.rotation,
            tilt_x: self.tilt_x + other.tilt_x,
            tilt_y: self.tilt_y + other.tilt_y,
            opacity: self.opacity * other.opacity,
        }
        .clamped()
    }

    fn each(self, other: Self, join: impl Fn(f64, f64) -> f64) -> Self {
        Self {
            scale: join(self.scale, other.scale),
            x: join(self.x, other.x),
            y: join(self.y, other.y),
            rotation: join(self.rotation, other.rotation),
            tilt_x: join(self.tilt_x, other.tilt_x),
            tilt_y: join(self.tilt_y, other.tilt_y),
            opacity: join(self.opacity, other.opacity),
        }
    }

    pub fn is_rest(self) -> bool {
        let apart = self.each(Self::REST, |a, b| (a - b).abs());
        [
            apart.scale,
            apart.x,
            apart.y,
            apart.rotation,
            apart.tilt_x,
            apart.tilt_y,
            apart.opacity,
        ]
        .iter()
        .all(|difference| *difference < 1e-4)
    }

    /// Reads a whole pose. None when any of it is missing, as the editor has it.
    fn read(value: &Value) -> Option<Self> {
        let number = |key: &str| value[key].as_f64().filter(|number| number.is_finite());
        Some(Self {
            scale: number("scale")?,
            x: number("x")?,
            y: number("y")?,
            rotation: number("rotation")?,
            tilt_x: number("tiltX")?,
            tilt_y: number("tiltY")?,
            opacity: number("opacity")?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Start,
    During,
    End,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Feel {
    Smooth,
    Snappy,
    Bouncy,
}

/// A looping move's pose, some seconds in, at some strength.
type Sway = fn(f64, f64) -> Pose;

/// A move by name: when it is used, the pose it starts or ends at, and how it loops if it does.
fn move_called(name: &str) -> Option<(Group, Pose, Option<Sway>)> {
    use Group::{During, End, Start};
    let rest = Pose::REST;
    let gone = Pose {
        opacity: 0.0,
        ..rest
    };
    let still = |group, pose| Some((group, pose, None));
    match name {
        "fadeIn" => still(Start, gone),
        "lift" => still(
            Start,
            Pose {
                y: 0.03,
                scale: 0.98,
                ..gone
            },
        ),
        "rise" => still(
            Start,
            Pose {
                y: 0.12,
                scale: 0.95,
                ..gone
            },
        ),
        "zoomIn" => still(
            Start,
            Pose {
                scale: 1.25,
                ..gone
            },
        ),
        "growIn" => still(
            Start,
            Pose {
                scale: 0.75,
                ..gone
            },
        ),
        "slideUpIn" => still(Start, Pose { y: 0.4, ..gone }),
        "slideDownIn" => still(Start, Pose { y: -0.4, ..gone }),
        "slideLeftIn" => still(Start, Pose { x: 0.4, ..gone }),
        "slideRightIn" => still(Start, Pose { x: -0.4, ..gone }),
        "tiltIn" => still(
            Start,
            Pose {
                scale: 0.8,
                tilt_x: 28.0,
                tilt_y: -18.0,
                ..gone
            },
        ),
        "swingIn" => still(
            Start,
            Pose {
                x: -0.12,
                scale: 0.9,
                tilt_y: -38.0,
                ..gone
            },
        ),
        "unfold" => still(
            Start,
            Pose {
                y: 0.08,
                scale: 0.92,
                tilt_x: 55.0,
                ..gone
            },
        ),
        "dropIn" => still(
            Start,
            Pose {
                y: -0.14,
                tilt_x: -14.0,
                ..gone
            },
        ),

        "breathe" => Some((
            During,
            rest,
            Some(|local, f| Pose {
                scale: 1.0 + 0.02 * f * (0.5 - 0.5 * (std::f64::consts::TAU * local / 6.0).cos()),
                ..Pose::REST
            }),
        )),
        "drift" => still(
            During,
            Pose {
                x: 0.025,
                y: -0.01,
                ..rest
            },
        ),
        "float" => Some((
            During,
            rest,
            Some(|local, f| {
                let turn = std::f64::consts::TAU * local / 5.0;
                Pose {
                    y: 0.012 * f * turn.sin(),
                    tilt_x: 2.0 * f * turn.cos(),
                    ..Pose::REST
                }
            }),
        )),
        "slowPush" => still(
            During,
            Pose {
                scale: 1.08,
                ..rest
            },
        ),
        "slowPull" => still(
            During,
            Pose {
                scale: 0.93,
                ..rest
            },
        ),
        "orbit" => Some((
            During,
            rest,
            Some(|local, f| Pose {
                tilt_x: 8.0 * f,
                tilt_y: 10.0 * f * (std::f64::consts::TAU * local / 8.0).sin(),
                scale: 1.0 - 0.12 * f,
                ..Pose::REST
            }),
        )),
        "panTilt" => still(
            During,
            Pose {
                tilt_x: 3.0,
                tilt_y: 9.0,
                ..rest
            },
        ),

        "fadeOut" => still(End, gone),
        "liftAway" => still(
            End,
            Pose {
                y: -0.03,
                scale: 0.98,
                ..gone
            },
        ),
        "sink" => still(
            End,
            Pose {
                y: 0.14,
                scale: 0.95,
                ..gone
            },
        ),
        "zoomOut" => still(
            End,
            Pose {
                scale: 0.75,
                ..gone
            },
        ),
        "slideUpOut" => still(End, Pose { y: -0.4, ..gone }),
        "slideDownOut" => still(End, Pose { y: 0.4, ..gone }),
        "slideLeftOut" => still(End, Pose { x: -0.4, ..gone }),
        "slideRightOut" => still(End, Pose { x: 0.4, ..gone }),
        "tiltAway" => still(
            End,
            Pose {
                scale: 0.8,
                tilt_x: -24.0,
                tilt_y: 18.0,
                ..gone
            },
        ),
        "swingOut" => still(
            End,
            Pose {
                x: 0.12,
                scale: 0.9,
                tilt_y: 38.0,
                ..gone
            },
        ),
        "foldDown" => still(
            End,
            Pose {
                y: 0.08,
                scale: 0.92,
                tilt_x: 55.0,
                ..gone
            },
        ),
        "pushThrough" => still(
            End,
            Pose {
                scale: 1.35,
                ..gone
            },
        ),
        _ => None,
    }
}

#[derive(Debug, Clone)]
struct Clip {
    group: Group,
    sway: Option<Sway>,
    segment: Option<String>,
    start: f64,
    end: f64,
    strength: f64,
    feel: Feel,
    from: Pose,
    to: Pose,
}

impl Clip {
    fn new(name: &str, start: f64, end: f64, segment: Option<String>) -> Option<Self> {
        Self::with(name, start, end, segment, 1.0, Feel::Smooth)
    }

    fn with(
        name: &str,
        start: f64,
        end: f64,
        segment: Option<String>,
        strength: f64,
        feel: Feel,
    ) -> Option<Self> {
        let (group, pose, sway) = move_called(name)?;
        // How far from rest goes with the amount.
        let offset = Pose::REST
            .each(pose, |rest, value| rest + (value - rest) * strength)
            .clamped();
        let (from, to) = match group {
            Group::Start => (offset, Pose::REST),
            _ => (Pose::REST, offset),
        };
        Some(Self {
            group,
            sway,
            segment,
            start,
            end,
            strength,
            feel,
            from,
            to,
        })
    }

    /// One as a project stores it. None when it is not valid, which the editor drops too.
    fn read(value: &Value) -> Option<Self> {
        value["id"].as_str()?;
        let (start, end) = (value["start"].as_f64()?, value["end"].as_f64()?);
        if end.partial_cmp(&start) != Some(std::cmp::Ordering::Greater) {
            return None;
        }
        let strength = match value["amount"].as_str() {
            Some("subtle") => 0.5,
            Some("strong") => 1.6,
            _ => 1.0,
        };
        let feel = match value["feel"].as_str() {
            Some("snappy") => Feel::Snappy,
            Some("bouncy") => Feel::Bouncy,
            _ => Feel::Smooth,
        };
        let segment = value["clipId"].as_str().map(str::to_owned);
        let name = value["move"].as_str()?;
        let mut clip = Self::with(name, start, end, segment, strength, feel)?;
        let custom = &value["custom"];
        if let (Some(from), Some(to)) = (Pose::read(&custom["from"]), Pose::read(&custom["to"])) {
            (clip.from, clip.to, clip.sway) = (from, to, None);
        }
        Some(clip)
    }

    fn pinned_to<'a>(&self, segments: &'a [Span]) -> Option<&'a Span> {
        match &self.segment {
            Some(id) => segments.iter().find(|segment| segment.id == *id),
            None if self.group == Group::Start => segments.first(),
            None => segments.last(),
        }
    }
}

/// A clip of the video on the timeline.
#[derive(Debug, Clone)]
struct Span {
    id: String,
    start: f64,
    end: f64,
}

/// A project's motion, laid out on its timeline.
#[derive(Debug, Clone, Default)]
pub struct Moves(Vec<Clip>);

const SHORTEST: f64 = 0.3;

impl Moves {
    pub fn read(project: &Project) -> Self {
        let segments = project.segments();
        let mut spans: Vec<_> = segments
            .iter()
            .map(|segment| Span {
                id: segment.id.clone(),
                start: segment.timeline_start,
                end: segment.timeline_end,
            })
            .collect();
        spans.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut clips: Vec<_> = project
            .extra
            .get("motionClips")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Clip::read)
            .collect();
        clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        let migrated = project
            .extra
            .get("motionVersion")
            .is_some_and(|version| version.as_f64().is_some_and(|number| number != 0.0));
        if !migrated {
            let added = from_transitions(&segments, &spans, &clips);
            clips.extend(added);
            clips.sort_by(|a, b| a.start.total_cmp(&b.start));
        }
        Self(lay_out(&clips, &spans))
    }

    /// The recording's pose at a moment of the timeline.
    pub fn at(&self, time: f64) -> Pose {
        let mut carry = Pose::REST;
        for clip in &self.0 {
            if time < clip.start {
                return carry;
            }
            // An entrance starts fresh; a move in between goes on from where the last one left.
            let base = if clip.group == Group::Start {
                Pose::REST
            } else {
                carry
            };
            let length = clip.end - clip.start;
            if time <= clip.end {
                let local = time - clip.start;
                if let Some(sway) = clip.sway {
                    let ramp = (length / 2.0).min(1.0);
                    let envelope = if ramp > 0.0 {
                        smoothstep(local.min(length - local) / ramp)
                    } else {
                        0.0
                    };
                    return base.then(sway(local, clip.strength * envelope));
                }
                let progress = if length > 0.0 { local / length } else { 1.0 };
                let eased = ease(clip.group, clip.feel, progress);
                return base.then(clip.from.each(clip.to, |a, b| a + (b - a) * eased));
            }
            carry = if clip.group == Group::End {
                Pose::REST
            } else {
                base.then(clip.to)
            };
        }
        carry
    }
}

/// Where each clip really is: entrances at their segment's start, exits at its end, both shortened
/// to fit, and the rest kept out of those.
fn lay_out(clips: &[Clip], segments: &[Span]) -> Vec<Clip> {
    let duration = segments
        .iter()
        .map(|segment| segment.end)
        .fold(0.0, f64::max);
    let mut laid: Vec<Clip> = Vec::new();
    for segment in segments {
        let first = |group| {
            clips.iter().find(|clip| {
                clip.group == group
                    && clip
                        .pinned_to(segments)
                        .is_some_and(|found| std::ptr::eq(found, segment))
            })
        };
        let (intro, outro) = (first(Group::Start), first(Group::End));
        let room = segment.end - segment.start;
        let length = |clip: Option<&Clip>| clip.map_or(0.0, |clip| room.min(clip.end - clip.start));
        let (mut opening, mut closing) = (length(intro), length(outro));
        if opening + closing > room && opening + closing > 0.0 {
            let fit = room / (opening + closing);
            opening *= fit;
            closing *= fit;
        }
        if let Some(intro) = intro {
            let (start, end) = (segment.start, segment.start + opening);
            laid.push(Clip {
                start,
                end,
                ..intro.clone()
            });
        }
        if let Some(outro) = outro {
            let (start, end) = (segment.end - closing, segment.end);
            laid.push(Clip {
                start,
                end,
                ..outro.clone()
            });
        }
    }
    let pinned: Vec<_> = laid.iter().map(|clip| (clip.start, clip.end)).collect();
    for clip in clips.iter().filter(|clip| clip.group == Group::During) {
        let (mut start, mut end) = (clip.start.max(0.0), clip.end.min(duration));
        for (from, to) in &pinned {
            if *from <= start && start < *to {
                start = *to;
            }
        }
        for (from, _) in &pinned {
            if start < *from && *from < end {
                end = *from;
            }
        }
        if end - start >= SHORTEST {
            laid.push(Clip {
                start,
                end,
                ..clip.clone()
            });
        }
    }
    laid.sort_by(|a, b| a.start.total_cmp(&b.start));
    laid
}

/// The moves that clip transitions became, for a project saved before they did.
fn from_transitions(segments: &[MediaSegment], spans: &[Span], clips: &[Clip]) -> Vec<Clip> {
    let mut added = Vec::new();
    let lone = spans.len() == 1;
    let has = |span: &Span, group| {
        clips.iter().any(|clip| {
            clip.group == group
                && clip
                    .pinned_to(spans)
                    .is_some_and(|found| found.id == span.id)
        })
    };
    for span in spans {
        let Some(segment) = segments.iter().find(|segment| segment.id == span.id) else {
            continue;
        };
        let room = span.end - span.start;
        let transition = |key: &str| {
            let found = segment.extra.get(key).filter(|found| found.is_object())?;
            let kind = found["type"].as_str().unwrap_or("none");
            let kind = if kind == "fade-black" { "fade" } else { kind };
            Some((kind.to_owned(), found["duration"].as_f64().unwrap_or(0.0)))
        };
        // A clip without one faded in by default.
        let (kind, length) = transition("transitionIn").unwrap_or(("fade".into(), 0.35));
        let name = match kind.as_str() {
            "fade" | "fade-white" | "blur" => "fadeIn",
            "slide-up" => "slideUpIn",
            "slide-down" => "slideDownIn",
            "slide-left" => "slideLeftIn",
            "slide-right" => "slideRightIn",
            "grow" => "growIn",
            "shrink" => "zoomIn",
            _ => "",
        };
        if length > 0.0 && !has(span, Group::Start) {
            let end = span.start + length.min(room);
            added.extend(Clip::new(name, span.start, end, Some(span.id.clone())));
        }
        let Some((kind, length)) = transition("transitionOut") else {
            continue;
        };
        let name = match kind.as_str() {
            "fade" | "fade-white" | "blur" => "fadeOut",
            "slide-up" => "slideUpOut",
            "slide-down" => "slideDownOut",
            "slide-left" => "slideLeftOut",
            "slide-right" => "slideRightOut",
            "grow" => "pushThrough",
            "shrink" => "zoomOut",
            _ => "",
        };
        let fades = matches!(kind.as_str(), "fade" | "fade-white");
        // What never showed stays out: a fade at the end of a lone clip. What always showed stays
        // in: the short fade that other transitions between clips had, even at no length.
        let only_fade = length == 0.0 && !lone && !fades;
        if (length > 0.0 || only_fade) && (!lone || !fades) && !has(span, Group::End) {
            let name = if only_fade && !name.is_empty() {
                "fadeOut"
            } else {
                name
            };
            let length = if only_fade { 0.18 } else { length }.min(room);
            let clip = Clip::new(name, span.end - length, span.end, Some(span.id.clone()));
            added.extend(clip.map(|mut clip| {
                if lone && kind != "blur" {
                    clip.to.opacity = 1.0;
                }
                clip
            }));
        }
    }
    added
}

fn smoothstep(value: f64) -> f64 {
    let c = value.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

/// Entrances slow down as they land, exits speed up as they leave, the rest eases both ways.
fn ease(group: Group, feel: Feel, p: f64) -> f64 {
    let overshoot = |p: f64| {
        let s = 0.8 + 2.4 * 0.25;
        let q = p - 1.0;
        1.0 + (s + 1.0) * q * q * q + s * q * q
    };
    match (group, feel) {
        (Group::Start, Feel::Smooth) => 1.0 - (1.0 - p).powf(4.0),
        (Group::Start, Feel::Snappy) => 1.0 - (1.0 - p).powf(6.0),
        (Group::During, Feel::Smooth) => {
            let sine = -((std::f64::consts::PI * p).cos() - 1.0) / 2.0;
            p + (sine - p) * 0.7
        }
        (Group::During, Feel::Snappy) => {
            if p < 0.5 {
                (2.0 * p).powf(7.0) / 2.0
            } else {
                1.0 - (2.0 * (1.0 - p)).powf(7.0) / 2.0
            }
        }
        (Group::End, Feel::Smooth) => p.powf(4.0),
        (Group::End, Feel::Snappy) => p.powf(6.0),
        (Group::End, Feel::Bouncy) => 1.0 - overshoot(1.0 - p),
        (_, Feel::Bouncy) => overshoot(p),
    }
}

/// A 3x3 matrix in rows: moves points of the plane, with perspective.
pub type Matrix = [[f64; 3]; 3];

pub const IDENTITY: Matrix = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// `a` after `b`.
pub fn multiply(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|row| {
        std::array::from_fn(|column| (0..3).map(|at| a[row][at] * b[at][column]).sum())
    })
}

pub fn inverse(m: &Matrix) -> Option<Matrix> {
    let minor = |row: usize, column: usize| {
        let at = |r: usize, c: usize| m[(row + r) % 3][(column + c) % 3];
        at(1, 1) * at(2, 2) - at(1, 2) * at(2, 1)
    };
    let determinant: f64 = (0..3).map(|column| m[0][column] * minor(0, column)).sum();
    if determinant.abs() < 1e-12 {
        return None;
    }
    Some(std::array::from_fn(|row| {
        std::array::from_fn(|column| minor(column, row) / determinant)
    }))
}

pub fn apply(m: &Matrix, (x, y): (f64, f64)) -> (f64, f64) {
    let [px, py, w] = [0, 1, 2].map(|row| m[row][0] * x + m[row][1] * y + m[row][2]);
    (px / w, py / w)
}

/// How a pose moves the canvas, whose size is given. `panel` is where the recording is on it.
pub fn placement(pose: Pose, (width, height): (f64, f64), panel: Rect) -> Matrix {
    let (cx, cy) = (width / 2.0, height / 2.0);
    let (sin, cos) = pose.rotation.to_radians().sin_cos();
    let (a, b) = (pose.scale * cos, pose.scale * sin);
    let flat = [
        [a, -b, cx + pose.x * width - a * cx + b * cy],
        [b, a, cy + pose.y * height - b * cx - a * cy],
        [0.0, 0.0, 1.0],
    ];
    if pose.tilt_x.abs() <= 0.01 && pose.tilt_y.abs() <= 0.01 {
        return flat;
    }
    // It turns around the middle of what shows of it.
    let corners = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(u, v)| {
        apply(
            &flat,
            (panel.x + u * panel.width, panel.y + v * panel.height),
        )
    });
    let middle = |of: fn(&(f64, f64)) -> f64, limit: f64| {
        let low = corners.iter().map(of).fold(f64::MAX, f64::min);
        let high = corners.iter().map(of).fold(f64::MIN, f64::max);
        (low.clamp(0.0, limit) + high.clamp(0.0, limit)) / 2.0
    };
    let (mx, my) = (middle(|p| p.0, width), middle(|p| p.1, height));
    let distance = (width.max(height) * pose.scale * 1.8).max(1.0);
    let (sx, cos_x) = pose.tilt_x.to_radians().sin_cos();
    let (sy, cos_y) = pose.tilt_y.to_radians().sin_cos();
    // Turned around the upright axis, then the level one, then seen from `distance` away.
    let turned = [
        [cos_y, 0.0, 0.0],
        [sx * sy, cos_x, 0.0],
        [sy * cos_x / distance, -sx / distance, 1.0],
    ];
    let to_middle = [[1.0, 0.0, -mx], [0.0, 1.0, -my], [0.0, 0.0, 1.0]];
    let and_back = [[1.0, 0.0, mx], [0.0, 1.0, my], [0.0, 0.0, 1.0]];
    let tilt = multiply(&and_back, &multiply(&turned, &to_middle));
    multiply(&tilt, &flat)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// What `src/lib/animation/moves.golden.test.ts` says the editor shows.
    const GOLDEN: &str = include_str!("../../../test/fixtures/render/moves.json");

    #[test]
    fn every_move_is_what_the_editor_shows() {
        let cases: Vec<Value> = serde_json::from_str(GOLDEN).unwrap();
        assert!(cases.len() > 30);
        for case in &cases {
            let mut project = json!({ "id": "p", "name": "p",
                "result": { "filePath": "/a", "duration": 12.0 },
                "mediaSegments": case["mediaSegments"], "motionClips": case["motionClips"] });
            if case["motionVersion"].is_number() {
                project["motionVersion"] = case["motionVersion"].clone();
            }
            let moves = Moves::read(&serde_json::from_value(project).unwrap());
            let times = case["times"].as_array().unwrap();
            for (time, wanted) in times.iter().zip(case["poses"].as_array().unwrap()) {
                let p = moves.at(time.as_f64().unwrap());
                let found = [p.scale, p.x, p.y, p.rotation, p.tilt_x, p.tilt_y, p.opacity];
                for (found, wanted) in found.iter().zip(wanted.as_array().unwrap()) {
                    assert!(
                        (found - wanted.as_f64().unwrap()).abs() < 2e-5,
                        "{} at {time}: {p:?} is not {wanted:?}",
                        case["name"]
                    );
                }
            }
        }
    }

    #[test]
    fn an_old_project_fades_in_as_it_did() {
        let project =
            json!({ "id": "p", "name": "p", "result": { "filePath": "/a", "duration": 4.0 } });
        let moves = Moves::read(&serde_json::from_value(project).unwrap());
        assert_eq!(moves.at(0.0).opacity, 0.0);
        assert!(moves.at(0.36).is_rest());
    }

    const SCREEN: (f64, f64) = (1000.0, 500.0);
    const PANEL: Rect = Rect {
        x: 100.0,
        y: 50.0,
        width: 800.0,
        height: 400.0,
    };

    fn near(a: (f64, f64), b: (f64, f64)) {
        assert!(
            (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6,
            "{a:?} is not {b:?}"
        );
    }

    #[test]
    fn a_pose_moves_turns_and_scales_around_the_middle() {
        let pose = Pose {
            scale: 2.0,
            x: 0.1,
            rotation: 90.0,
            ..Pose::REST
        };
        let matrix = placement(pose, SCREEN, PANEL);
        near(apply(&matrix, (500.0, 250.0)), (600.0, 250.0));
        // Turned clockwise: what was right of the middle is under it.
        near(apply(&matrix, (510.0, 250.0)), (600.0, 270.0));
        assert_eq!(placement(Pose::REST, SCREEN, PANEL), IDENTITY);
    }

    #[test]
    fn a_tilt_is_the_one_the_editors_shader_makes() {
        let pose = Pose {
            tilt_x: 28.0,
            tilt_y: -18.0,
            ..Pose::REST
        };
        let matrix = placement(pose, SCREEN, PANEL);
        let distance = 1000.0 * 1.8;
        for at in [(100.0, 50.0), (900.0, 450.0), (333.0, 400.0)] {
            // As SceneTiltFilter has it.
            let (lx, ly) = (at.0 - 500.0, at.1 - 250.0);
            let (sy, cy) = (-18.0_f64).to_radians().sin_cos();
            let (sx, cx) = 28.0_f64.to_radians().sin_cos();
            let (x, z) = (lx * cy, lx * sy);
            let (y, z) = (ly * cx + z * sx, z * cx - ly * sx);
            let w = (distance + z) / distance;
            near(apply(&matrix, at), (x / w + 500.0, y / w + 250.0));
        }
    }

    #[test]
    fn an_inverse_undoes_its_matrix() {
        let pose = Pose {
            scale: 0.8,
            x: 0.1,
            rotation: 20.0,
            tilt_x: 30.0,
            ..Pose::REST
        };
        let matrix = placement(pose, SCREEN, PANEL);
        let back = inverse(&matrix).unwrap();
        near(apply(&back, apply(&matrix, (123.0, 321.0))), (123.0, 321.0));
        assert!(inverse(&[[0.0; 3]; 3]).is_none());
    }
}
