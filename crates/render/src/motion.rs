//! How the cursor and the camera move (ported from `src/lib/effects/cursor` and `.../zoom`).

use screenforge_core::project::{InputEvent, Project, ZoomClip};
use serde_json::Value;

pub fn clamp(value: f64, low: f64, high: f64) -> f64 {
    high.min(low.max(value))
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

pub fn smoother_step(t: f64) -> f64 {
    let c = clamp(t, 0.0, 1.0);
    c * c * c * (c * (c * 6.0 - 15.0) + 10.0)
}

pub fn ease_in_out(t: f64) -> f64 {
    let c = clamp(t, 0.0, 1.0);
    if c < 0.5 {
        2.0 * c * c
    } else {
        -1.0 + (4.0 - 2.0 * c) * c
    }
}

/// A critically damped spring.
#[derive(Debug, Clone, Copy, Default)]
pub struct Spring {
    pub position: f64,
    pub velocity: f64,
}

impl Spring {
    pub fn at(position: f64) -> Self {
        Self {
            position,
            velocity: 0.0,
        }
    }

    pub fn step(&mut self, target: f64, halflife: f64, dt: f64) {
        let y = std::f64::consts::LN_2 / halflife.max(1e-5);
        let j0 = self.position - target;
        let j1 = self.velocity + j0 * y;
        let decay = (-y * dt).exp();
        self.position = decay * (j0 + j1 * dt) + target;
        self.velocity = decay * (self.velocity - j1 * y * dt);
    }

    /// Takes speed off that would carry it past the target.
    fn hold_back(&mut self, target: f64, halflife: f64) {
        let y = std::f64::consts::LN_2 / halflife.max(1e-5);
        let error = self.position - target;
        if error > 0.0 && self.velocity < -error * y || error < 0.0 && self.velocity > -error * y {
            self.velocity = -error * y;
        }
        if error < 0.0 && self.velocity < 0.0 || error > 0.0 && self.velocity > 0.0 {
            self.velocity = 0.0;
        }
    }

    fn keep_inside(&mut self, low: f64, high: f64) {
        if self.position < low {
            self.position = low;
            self.velocity = self.velocity.max(0.0);
        } else if self.position > high {
            self.position = high;
            self.velocity = self.velocity.min(0.0);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Pointer {
    #[default]
    Default,
    Pointer,
    Text,
}

impl Pointer {
    /// `None` for shapes such as a resize arrow, which never change the drawn one.
    fn read(name: &str) -> Option<Self> {
        match name {
            "default" => Some(Self::Default),
            "pointer" => Some(Self::Pointer),
            "text" => Some(Self::Text),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Move {
    t: f64,
    x: f64,
    y: f64,
    shape: Option<Pointer>,
}

/// The pointer's track, in fractions of the recording and seconds of it.
#[derive(Debug, Clone, Default)]
pub struct Track {
    moves: Vec<Move>,
    pub clicks: Vec<(f64, f64, f64)>,
    presses: Vec<(f64, bool)>,
    activity: Vec<f64>,
}

/// Where the pointer was, and what it looked like.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub x: f64,
    pub y: f64,
    pub shape: Option<Pointer>,
}

/// A gap this long in the track is a pause or a cut: the pointer waits instead of gliding.
const LONGEST_GLIDE: f64 = 0.2;
/// Below this many pixels (squared) the pointer is taken to rest.
const REST: f64 = 64.0;

impl Track {
    pub fn read(project: &Project) -> Self {
        let recording = &project.result;
        let mut track = Self::default();
        if recording.start_time == 0.0 {
            return track;
        }
        let time = |event: &InputEvent| (event.timestamp - recording.start_time) / 1000.0;
        let mut rest: Option<(f64, f64)> = None;
        for event in &recording.mouse_data {
            let t = time(event);
            let at = match (event.x, event.y) {
                (Some(x), Some(y)) => Some((x, y, place(project, x, y, event.timestamp))),
                _ => None,
            };
            match (event.kind.as_str(), at) {
                ("move", Some((x, y, (nx, ny)))) => {
                    let name = event.extra.get("cursorType").and_then(Value::as_str);
                    track.moves.push(Move {
                        t,
                        x: nx,
                        y: ny,
                        shape: Pointer::read(name.unwrap_or("default")),
                    });
                    let moved =
                        rest.is_none_or(|(rx, ry)| (x - rx).powi(2) + (y - ry).powi(2) >= REST);
                    if moved {
                        rest = Some((x, y));
                        track.activity.push(t);
                    }
                }
                ("mousedown", at) => {
                    if let Some((_, _, (nx, ny))) = at {
                        track.clicks.push((t, nx, ny));
                    }
                    track.presses.push((t, true));
                    track.activity.push(t);
                }
                ("mouseup", _) => {
                    track.presses.push((t, false));
                    track.activity.push(t);
                }
                ("scroll" | "keydown" | "keyup", _) => track.activity.push(t),
                _ => {}
            }
        }
        track.moves = without_spikes(&track.moves);
        // Moments that were cut out must not pull the pointer.
        let segments = project.segments();
        let shown = |t: f64| {
            segments.iter().any(|segment| {
                segment.video_enabled
                    && t >= segment.source_start
                    && (t < segment.source_end || (t - segment.source_end).abs() <= 1e-4)
            })
        };
        track.moves.retain(|event| shown(event.t));
        track.clicks.retain(|event| shown(event.0));
        track.presses.retain(|event| shown(event.0));
        track.activity.retain(|t| shown(*t));
        track
    }

    pub fn place(&self, t: f64) -> Option<Place> {
        let moves = &self.moves;
        let (first, last) = (moves.first()?, moves.last()?);
        let still = |event: &Move| Place {
            x: event.x,
            y: event.y,
            shape: event.shape,
        };
        let next = moves.partition_point(|event| event.t <= t);
        if next == 0 {
            return Some(still(first));
        }
        if next == moves.len() {
            return Some(still(last));
        }
        let (a, b) = (&moves[next - 1], &moves[next]);
        let gap = b.t - a.t;
        if gap > LONGEST_GLIDE {
            return Some(still(a));
        }
        let before = match next.checked_sub(2).map(|i| &moves[i]) {
            Some(event) if a.t - event.t <= LONGEST_GLIDE => event,
            _ => a,
        };
        let after = match moves.get(next + 1) {
            Some(event) if event.t - b.t <= LONGEST_GLIDE => event,
            _ => b,
        };
        let u = (t - a.t) / gap;
        // A Catmull-Rom curve, kept between its ends so it cannot overshoot a sharp turn.
        let curve = |v0: f64, v1: f64, v2: f64, v3: f64| {
            let value = 0.5
                * (2.0 * v1
                    + (v2 - v0) * u
                    + (2.0 * v0 - 5.0 * v1 + 4.0 * v2 - v3) * u * u
                    + (3.0 * v1 - v0 - 3.0 * v2 + v3) * u * u * u);
            clamp(value, v1.min(v2), v1.max(v2))
        };
        Some(Place {
            x: curve(before.x, a.x, b.x, after.x),
            y: curve(before.y, a.y, b.y, after.y),
            shape: a.shape,
        })
    }

    /// When buttons went down, and up again.
    pub fn presses(&self) -> &[(f64, bool)] {
        &self.presses
    }

    pub fn pressed(&self, t: f64) -> bool {
        let next = self.presses.partition_point(|event| event.0 <= t);
        next > 0 && self.presses[next - 1].1
    }

    pub fn last_activity(&self, t: f64) -> Option<f64> {
        let next = self.activity.partition_point(|event| *event <= t);
        next.checked_sub(1).map(|index| self.activity[index])
    }
}

/// A screen position as fractions of what was recorded then (a recorded window can move).
fn place(project: &Project, x: f64, y: f64, timestamp: f64) -> (f64, f64) {
    let area = project.result.recording_area;
    let mut bounds = [area.x, area.y, area.width, area.height, 1.0];
    if let Some(Value::Array(samples)) = project.result.extra.get("captureBoundsTimeline") {
        let mut chosen = samples.first();
        for sample in samples {
            if sample["timestamp"]
                .as_f64()
                .is_some_and(|at| at > timestamp)
            {
                break;
            }
            chosen = Some(sample);
        }
        if let Some(sample) = chosen {
            let number = |key: &str, fallback: f64| sample[key].as_f64().unwrap_or(fallback);
            bounds = [
                number("x", area.x),
                number("y", area.y),
                number("width", area.width),
                number("height", area.height),
                number("scaleFactor", 1.0),
            ];
        }
    }
    let [left, top, width, height, scale] = bounds;
    let outside = |x: f64, y: f64| {
        (left - x).max(0.0)
            + (x - left - width).max(0.0)
            + (top - y).max(0.0)
            + (y - top - height).max(0.0)
    };
    // Some sources report pixels, not logical positions: whichever lands inside is right.
    let (mut px, mut py) = (x, y);
    if scale > 0.0 && scale != 1.0 && outside(x / scale, y / scale) < outside(x, y) {
        (px, py) = (x / scale, y / scale);
    }
    (
        clamp((px - left) / width.max(1.0), 0.0, 1.0),
        clamp((py - top) / height.max(1.0), 0.0, 1.0),
    )
}

/// A sliding median of five: single wrong samples vanish, real movement is kept.
fn without_spikes(moves: &[Move]) -> Vec<Move> {
    (0..moves.len())
        .map(|i| {
            let window = &moves[i.saturating_sub(2)..(i + 3).min(moves.len())];
            let median = |value: fn(&Move) -> f64| {
                let mut values: Vec<f64> = window.iter().map(value).collect();
                values.sort_by(f64::total_cmp);
                values[values.len() / 2]
            };
            Move {
                x: median(|event| event.x),
                y: median(|event| event.y),
                ..moves[i]
            }
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraTarget {
    pub scale: f64,
    pub x: f64,
    pub y: f64,
    pub follows: bool,
}

/// Zooms closer than this stay partly zoomed in between.
const BRIDGE: f64 = 0.6;

/// The camera center that puts `position` in the middle of the picture.
fn centered_on(position: f64, scale: f64) -> f64 {
    if scale <= 1.001 {
        position
    } else if scale < 2.0 {
        position + (position - 0.5) * smoother_step((scale - 1.0) / 0.55)
    } else {
        (scale * position - 0.5) / (scale - 1.0)
    }
}

fn bridge_scale(a: &ZoomClip, b: &ZoomClip, gap: f64) -> f64 {
    if !(0.001..=BRIDGE).contains(&gap) {
        return 1.0;
    }
    let carry = clamp(0.38 + (1.0 - gap / BRIDGE) * 0.42, 0.38, 0.8);
    1.0 + (a.scale.min(b.scale) - 1.0) * carry
}

/// Where the zooms want the camera. `clips` are in order and do not overlap.
pub fn camera_target(
    clips: &[ZoomClip],
    t: f64,
    cursor: Option<(f64, f64)>,
) -> Option<CameraTarget> {
    let next_index = clips.partition_point(|clip| clip.start < t);
    let next = clips.get(next_index);
    let prev = clips[..next_index].iter().rev().find(|clip| clip.end <= t);
    let Some(active) = clips.iter().find(|clip| t >= clip.start && t <= clip.end) else {
        let (prev, next) = (prev?, next?);
        let gap = next.start - prev.end;
        if gap <= 0.0 || gap > BRIDGE || t <= prev.end || t >= next.start {
            return None;
        }
        let scale = bridge_scale(prev, next, gap);
        let follows = !(prev.mode == "manual" && next.mode == "manual");
        let progress = clamp((t - prev.end) / gap, 0.0, 1.0);
        let (x, y) = match cursor.filter(|_| follows) {
            Some((x, y)) => (centered_on(x, scale), centered_on(y, scale)),
            None => (
                lerp(prev.cx, next.cx, progress),
                lerp(prev.cy, next.cy, progress),
            ),
        };
        return Some(CameraTarget {
            scale,
            x,
            y,
            follows,
        });
    };

    let duration = active.end - active.start;
    if duration <= 0.0 {
        return Some(CameraTarget {
            scale: 1.0,
            x: 0.5,
            y: 0.5,
            follows: false,
        });
    }
    let (elapsed, remaining) = (t - active.start, active.end - t);
    let total = active.ease_in + active.ease_out;
    let shrink = if total > duration {
        duration / total
    } else {
        1.0
    };
    let (ease_in, ease_out) = (active.ease_in * shrink, active.ease_out * shrink);
    let progress = if elapsed < ease_in {
        elapsed / ease_in
    } else if remaining < ease_out {
        remaining / ease_out
    } else {
        1.0
    };
    let mut scale = 1.0 + (active.scale - 1.0) * ease_in_out(progress);
    if let Some(next) = next.filter(|_| remaining < ease_out) {
        scale = scale.max(bridge_scale(active, next, next.start - active.end));
    }
    if let Some(prev) = prev.filter(|_| elapsed < ease_in) {
        scale = scale.max(bridge_scale(prev, active, active.start - prev.end));
    }
    let follows = active.mode != "manual";
    let (x, y) = match cursor.filter(|_| follows) {
        Some((x, y)) => (centered_on(x, scale), centered_on(y, scale)),
        None => (active.cx, active.cy),
    };
    Some(CameraTarget {
        scale,
        x,
        y,
        follows,
    })
}

const CAMERA_HALFLIFE: f64 = 0.08;

/// Follows one axis while the cursor is outside the middle of the picture.
#[derive(Debug, Clone, Copy, Default)]
struct Follow {
    direction: i8,
}

impl Follow {
    fn target(
        &mut self,
        on_screen: f64,
        in_content: f64,
        scale: f64,
        velocity: f64,
    ) -> Option<f64> {
        const LOOKAHEAD: f64 = 0.075;
        const SLACK: f64 = 0.03;
        let bias = clamp(velocity * LOOKAHEAD, -0.08, 0.08);
        let low = clamp(0.3 + bias, 0.12, 0.72);
        let high = clamp(0.7 + bias, low + 0.08, 0.88);
        self.direction = match self.direction {
            0 if on_screen < low - SLACK => -1,
            0 if on_screen > high + SLACK => 1,
            -1 if on_screen >= low + SLACK => 0,
            1 if on_screen <= high - SLACK => 0,
            direction => direction,
        };
        if scale <= 1.001 || self.direction == 0 {
            return None;
        }
        let lead = clamp(velocity * LOOKAHEAD, -0.06, 0.06);
        let edge = if self.direction < 0 { low } else { high };
        Some((scale * clamp(in_content + lead, 0.0, 1.0) - edge) / (scale - 1.0))
    }
}

/// How the picture is moved: canvas = content * scale + offset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraTransform {
    pub scale: f64,
    pub offset: (f64, f64),
}

impl CameraTransform {
    pub const STILL: Self = Self {
        scale: 1.0,
        offset: (0.0, 0.0),
    };

    pub fn apply(&self, (x, y): (f64, f64)) -> (f64, f64) {
        (
            x * self.scale + self.offset.0,
            y * self.scale + self.offset.1,
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct Camera {
    x: Spring,
    y: Spring,
    cursor_x: Spring,
    cursor_y: Spring,
    follow_x: Follow,
    follow_y: Follow,
}

/// What the camera's movement depends on besides time.
#[derive(Debug, Clone, Copy)]
pub struct CameraRules {
    pub padding: f64,
    pub halflife: f64,
    pub continuous: bool,
}

impl Camera {
    /// What it is centered on, from 0 to 1 of the recording.
    pub fn center(&self) -> (f64, f64) {
        (self.x.position, self.y.position)
    }

    pub fn new() -> Self {
        let middle = Spring::at(0.5);
        Self {
            x: middle,
            y: middle,
            cursor_x: middle,
            cursor_y: middle,
            ..Self::default()
        }
    }

    pub fn step(
        &mut self,
        target: Option<CameraTarget>,
        cursor: Option<(f64, f64)>,
        rules: CameraRules,
        dt: f64,
        canvas: (f64, f64),
    ) -> CameraTransform {
        let padding = clamp(rules.padding, 0.0, 0.95);
        let reach = padding / (2.0 * (1.0 - padding).max(0.05));
        let (low, high) = (-reach, 1.0 + reach);
        let Some(target) = target else {
            if let Some((x, y)) = cursor {
                let (x, y) = (
                    Spring::at(clamp(x, low, high)),
                    Spring::at(clamp(y, low, high)),
                );
                *self = Self {
                    x,
                    y,
                    cursor_x: x,
                    cursor_y: y,
                    ..Self::default()
                };
            }
            return CameraTransform::STILL;
        };
        let scale = target.scale;
        if let Some((x, y)) = cursor.filter(|_| dt > 0.0) {
            for (spring, goal) in [(&mut self.cursor_x, x), (&mut self.cursor_y, y)] {
                spring.hold_back(goal, rules.halflife);
                spring.step(goal, rules.halflife.max(1e-5), dt);
            }
        }
        let (mut x, mut y) = (target.x, target.y);
        if target.follows && cursor.is_some() && scale > 1.001 {
            (x, y) = (self.x.position, self.y.position);
            let blend = smoother_step((scale - 1.32) / (1.9 - 1.32));
            let on_screen = |cursor: f64, camera: f64| scale * cursor + camera * (1.0 - scale);
            let screen_x = on_screen(self.cursor_x.position, self.x.position);
            let screen_y = on_screen(self.cursor_y.position, self.y.position);
            if rules.continuous {
                if blend <= 0.001 {
                    (self.follow_x, self.follow_y) = (Follow::default(), Follow::default());
                } else {
                    let (cx, cy) = (self.cursor_x, self.cursor_y);
                    if let Some(goal) =
                        self.follow_x
                            .target(screen_x, cx.position, scale, cx.velocity)
                    {
                        x = lerp(x, goal, blend);
                    }
                    if let Some(goal) =
                        self.follow_y
                            .target(screen_y, cy.position, scale, cy.velocity)
                    {
                        y = lerp(y, goal, blend);
                    }
                }
            } else {
                (self.follow_x, self.follow_y) = (Follow::default(), Follow::default());
                // Only moves when the cursor would leave the picture.
                let pull = |camera: f64, cursor: f64, screen: f64| {
                    let edge = clamp(screen, 0.05, 0.95);
                    if edge == screen {
                        camera
                    } else {
                        lerp(camera, (scale * cursor - edge) / (scale - 1.0), blend)
                    }
                };
                x = pull(x, self.cursor_x.position, screen_x);
                y = pull(y, self.cursor_y.position, screen_y);
            }
        } else {
            (self.follow_x, self.follow_y) = (Follow::default(), Follow::default());
        }
        for (spring, goal) in [(&mut self.x, x), (&mut self.y, y)] {
            spring.step(clamp(goal, low, high), CAMERA_HALFLIFE, dt);
            spring.keep_inside(low, high);
        }
        let pivot = |position: f64, size: f64| {
            (padding / 2.0 + position * (1.0 - padding)) * size * (1.0 - scale)
        };
        CameraTransform {
            scale,
            offset: (
                pivot(self.x.position, canvas.0).round(),
                pivot(self.y.position, canvas.1).round(),
            ),
        }
    }
}

/// How the drawn cursor looks.
#[derive(Debug, Clone, Copy)]
pub struct CursorRules {
    pub halflife: f64,
    pub max_tilt: f64,
    pub shrinks: bool,
    pub motion_blur: bool,
    pub hide_after: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CursorState {
    /// Fractions of the recording.
    pub x: f64,
    pub y: f64,
    /// Speed in fractions of the recording a second, smoothed for looks.
    pub velocity: (f64, f64),
    /// Shrinks on a press.
    pub scale: f64,
    pub shape: Pointer,
    /// The shape fading out, and how far the fade has come.
    pub fading: Option<(Pointer, f64)>,
    pub visible: bool,
    pub pressed: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Cursor {
    started: bool,
    last: f64,
    x: Spring,
    y: Spring,
    smooth: (f64, f64),
    shown_velocity: (f64, f64),
    press: Spring,
    shape: Pointer,
    fading: Option<Pointer>,
    fade_started: f64,
    waiting: Option<(Pointer, f64)>,
    rotation: Spring,
}

const FADE: f64 = 0.12;

impl Cursor {
    pub fn step(
        &mut self,
        track: &Track,
        t: f64,
        dt: f64,
        rules: CursorRules,
    ) -> Option<CursorState> {
        let dt = clamp(dt, 0.0, 0.05);
        let jumped = self.started && (t - self.last).abs() > (dt * 3.0).max(0.1);
        self.last = t;
        let place = track.place(t)?;
        self.change_shape(place.shape, t);
        if !self.started || jumped {
            *self = Self {
                started: true,
                last: t,
                x: Spring::at(place.x),
                y: Spring::at(place.y),
                smooth: (place.x, place.y),
                press: Spring::at(1.0),
                shape: place.shape.unwrap_or_default(),
                fade_started: t,
                ..Self::default()
            };
        }
        let pressed = track.pressed(t)
            || track
                .clicks
                .iter()
                .any(|click| t >= click.0 && t - click.0 < 0.15);
        if dt > 0.0 {
            self.smooth.0 += (place.x - self.smooth.0) * 0.8;
            self.smooth.1 += (place.y - self.smooth.1) * 0.8;
            for (spring, goal) in [(&mut self.x, self.smooth.0), (&mut self.y, self.smooth.1)] {
                spring.hold_back(goal, rules.halflife);
                spring.step(goal, rules.halflife, dt);
            }
            self.shown_velocity.0 += (self.x.velocity - self.shown_velocity.0) * 0.15;
            self.shown_velocity.1 += (self.y.velocity - self.shown_velocity.1) * 0.15;
            let goal = match (pressed, rules.shrinks) {
                (true, true) => 0.8,
                (true, false) => 0.95,
                _ => 1.0,
            };
            self.press.step(goal, 0.04, dt);
        }
        let visible = rules.hide_after.is_none_or(|seconds| {
            track
                .last_activity(t)
                .is_some_and(|last| t - last <= seconds)
        });
        Some(CursorState {
            x: self.x.position,
            y: self.y.position,
            velocity: self.shown_velocity,
            scale: self.press.position,
            shape: self.shape,
            fading: self.fading.and_then(|shape| {
                let progress = (t - self.fade_started) / FADE;
                (progress < 1.0).then_some((shape, progress.max(0.0)))
            }),
            visible,
            pressed,
        })
    }

    /// Turns towards the direction of travel. `velocity` is in canvas pixels a second.
    pub fn turn(&mut self, velocity: (f64, f64), max_tilt: f64, dt: f64) -> f64 {
        let speed = velocity.0.hypot(velocity.1);
        let goal = if speed > 10.0 {
            velocity.1.atan2(velocity.0) * (speed / 600.0).min(1.0) * max_tilt.to_radians()
                / std::f64::consts::FRAC_PI_2
        } else {
            0.0
        };
        self.rotation.step(goal, 0.1, clamp(dt, 0.0, 0.05));
        self.rotation.position
    }

    /// A new shape has to last a moment before it shows, so passing over a link does not flicker.
    fn change_shape(&mut self, shape: Option<Pointer>, t: f64) {
        let Some(shape) = shape else {
            (self.fading, self.waiting) = (None, None);
            return;
        };
        if shape == self.shape {
            self.waiting = None;
            return;
        }
        match self.waiting {
            Some((waiting, since)) if waiting == shape => {
                let hold = if shape == Pointer::Default {
                    0.14
                } else {
                    0.075
                };
                if t - since >= hold {
                    self.fading = Some(self.shape);
                    self.shape = shape;
                    self.fade_started = t;
                    self.waiting = None;
                }
            }
            _ => self.waiting = Some((shape, t)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn zoom(start: f64, end: f64, scale: f64, mode: &str) -> ZoomClip {
        serde_json::from_value(
            json!({ "id": "z", "start": start, "end": end, "scale": scale,
            "cx": 0.25, "cy": 0.75, "easeIn": 0.5, "easeOut": 0.5, "mode": mode }),
        )
        .unwrap()
    }

    fn track(events: Value) -> Track {
        let project: Project = serde_json::from_value(json!({ "id": "p", "name": "p",
            "result": { "filePath": "/a", "duration": 10, "startTime": 1000, "mouseData": events,
                "recordingArea": { "x": 0, "y": 0, "width": 100, "height": 100 } } }))
        .unwrap();
        Track::read(&project)
    }

    #[test]
    fn a_spring_settles_without_passing_its_target() {
        let mut spring = Spring::at(0.0);
        let mut highest: f64 = 0.0;
        for _ in 0..600 {
            spring.step(1.0, 0.1, 1.0 / 60.0);
            highest = highest.max(spring.position);
        }
        assert!((spring.position - 1.0).abs() < 1e-6);
        assert!(highest <= 1.0 + 1e-9);
    }

    #[test]
    fn the_camera_eases_in_holds_and_eases_out() {
        let clips = [zoom(1.0, 4.0, 3.0, "manual")];
        let scale = |t| camera_target(&clips, t, None).map(|target| target.scale);
        assert_eq!(scale(0.5), None);
        assert_eq!(scale(1.0), Some(1.0));
        assert_eq!(scale(1.25), Some(2.0));
        assert_eq!(scale(2.0), Some(3.0));
        assert_eq!(scale(4.0), Some(1.0));
        assert_eq!(scale(4.1), None);
        let target = camera_target(&clips, 2.0, Some((0.9, 0.9))).unwrap();
        assert_eq!((target.x, target.y, target.follows), (0.25, 0.75, false));
    }

    #[test]
    fn close_zooms_do_not_fully_zoom_out_between() {
        let clips = [zoom(0.0, 2.0, 2.0, "manual"), zoom(2.3, 4.0, 2.0, "manual")];
        let between = camera_target(&clips, 2.15, None).unwrap();
        assert!(
            between.scale > 1.5 && between.scale < 2.0,
            "{}",
            between.scale
        );
        let apart = [zoom(0.0, 2.0, 2.0, "manual"), zoom(3.0, 4.0, 2.0, "manual")];
        assert_eq!(camera_target(&apart, 2.5, None), None);
    }

    #[test]
    fn a_manual_zoom_keeps_its_center_still() {
        let mut camera = Camera::new();
        let rules = CameraRules {
            padding: 0.0,
            halflife: 0.06,
            continuous: true,
        };
        let target = CameraTarget {
            scale: 2.0,
            x: 0.25,
            y: 0.5,
            follows: false,
        };
        let mut transform = CameraTransform::STILL;
        for _ in 0..240 {
            transform = camera.step(Some(target), None, rules, 1.0 / 60.0, (1000.0, 500.0));
        }
        // The point at a quarter of the width does not move.
        assert_eq!(transform.apply((250.0, 250.0)), (250.0, 250.0));
    }

    #[test]
    fn the_camera_follows_the_cursor_to_an_edge() {
        let mut camera = Camera::new();
        let rules = CameraRules {
            padding: 0.0,
            halflife: 0.06,
            continuous: true,
        };
        let cursor = Some((0.95, 0.5));
        let target = CameraTarget {
            scale: 2.5,
            x: 0.5,
            y: 0.5,
            follows: true,
        };
        let mut transform = CameraTransform::STILL;
        for _ in 0..300 {
            transform = camera.step(Some(target), cursor, rules, 1.0 / 60.0, (1000.0, 500.0));
        }
        let (x, _) = transform.apply((950.0, 250.0));
        assert!((0.0..=1000.0).contains(&x), "{x}");
        // Never past the recording's own edge.
        assert!(transform.apply((1000.0, 0.0)).0 >= 1000.0 - 1.0);
    }

    #[test]
    fn single_wrong_samples_vanish() {
        let events: Vec<_> = (0..9)
            .map(|i| {
                json!({ "type": "move", "x": if i == 4 { 99 } else { 10 + i }, "y": 50,
                "timestamp": 1000 + i * 16 })
            })
            .collect();
        let track = track(json!(events));
        let x = track.place(0.064).unwrap().x;
        assert!((0.12..=0.17).contains(&x), "{x}");
    }

    #[test]
    fn the_pointer_waits_through_a_pause() {
        let track = track(json!([
            { "type": "move", "x": 0, "y": 0, "timestamp": 1000 },
            { "type": "move", "x": 100, "y": 100, "timestamp": 3000 },
        ]));
        assert_eq!(track.place(1.0).unwrap().x, track.place(0.0).unwrap().x);
        assert!(track.place(0.0).is_some() && Track::default().place(1.0).is_none());
    }

    #[test]
    fn a_shape_must_last_before_it_shows() {
        let mut cursor = Cursor::default();
        cursor.change_shape(Some(Pointer::Text), 1.0);
        assert_eq!(cursor.shape, Pointer::Default);
        cursor.change_shape(Some(Pointer::Text), 1.05);
        assert_eq!(cursor.shape, Pointer::Default);
        cursor.change_shape(Some(Pointer::Text), 1.08);
        assert_eq!(
            (cursor.shape, cursor.fading),
            (Pointer::Text, Some(Pointer::Default))
        );
    }

    #[test]
    fn an_idle_cursor_hides() {
        let track = track(json!([{ "type": "move", "x": 5, "y": 5, "timestamp": 1000 }]));
        let rules = CursorRules {
            halflife: 0.06,
            max_tilt: 4.0,
            shrinks: false,
            motion_blur: true,
            hide_after: Some(2.0),
        };
        let mut cursor = Cursor::default();
        assert!(cursor.step(&track, 1.0, 1.0 / 60.0, rules).unwrap().visible);
        assert!(!cursor.step(&track, 3.0, 1.0 / 60.0, rules).unwrap().visible);
    }
}
