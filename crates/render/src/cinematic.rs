//! Cinematic zoom: what is zoomed into turns a little, leans back, and darkens away from where it
//! is looked at. A port of `src/lib/effects/zoom/pixi.ts` and its `CinematicZoomFilter`.
//!
//! The filter also stretches the pixels around what the recording may cover, which nothing shows
//! but a smear of the shadow. That is left out.

use screenforge_core::project::ZoomClip;

use crate::layout::Rect;
use crate::motion::{CameraTransform, Spring, clamp, smoother_step};
use crate::moves::{self, Matrix};

/// The shortest it takes to begin or end.
const SHORTEST_RAMP: f64 = 0.26;
const DEFAULT_TILT: f64 = 0.65;
const FOCUS_HALFLIFE: f64 = 0.09;

/// The light on what is looked at.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Iris {
    /// From the unzoomed canvas to where the recording is before it leans back.
    pub flat: Matrix,
    pub at: (f64, f64),
    /// Where it starts to get darker, and how far until it is darkest.
    pub clear: f64,
    pub feather: f64,
    pub amount: f64,
    pub fade: f64,
    /// Which way is nearer, and how far it is to the other end.
    pub near: (f64, f64),
    pub far: f64,
    /// Left, top, right and bottom of what the recording may cover.
    pub bounds: [f64; 4],
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shown {
    /// Where it puts what the camera shows.
    pub warp: Matrix,
    pub iris: Option<Iris>,
}

impl Shown {
    pub const NOTHING: Self = Self {
        warp: moves::IDENTITY,
        iris: None,
    };
}

/// What it depends on besides the clip.
#[derive(Debug, Clone, Copy)]
pub struct Around {
    pub camera: CameraTransform,
    /// What the camera is centered on, from 0 to 1 of the recording.
    pub center: (f64, f64),
    /// The cursor, likewise.
    pub cursor: Option<(f64, f64)>,
    pub padding: f64,
    /// Where the content is on the canvas.
    pub content: Rect,
}

#[derive(Debug, Clone, Copy)]
pub struct Cinematic {
    focus: [Spring; 2],
    started: bool,
}

impl Default for Cinematic {
    fn default() -> Self {
        Self {
            focus: [Spring::at(0.5); 2],
            started: false,
        }
    }
}

struct Settings {
    depth: f64,
    focus: f64,
    fade: f64,
    strength: f64,
    leans_right: bool,
}

impl Settings {
    fn of(clip: &ZoomClip) -> Self {
        let number = |key: &str, fallback: f64| {
            let value = clip.extra.get(key).and_then(|value| value.as_f64());
            clamp(value.unwrap_or(fallback), 0.0, 1.0)
        };
        let tilt = number("cinematicTilt", DEFAULT_TILT);
        Self {
            depth: number("cinematicDepth", 0.65),
            focus: number("cinematicFocus", 0.75),
            fade: number("cinematicBackgroundFade", 0.75),
            strength: clamp(tilt / DEFAULT_TILT, 0.0, 1.35),
            leans_right: clip.extra.get("cinematicTiltDirection")
                == Some(&serde_json::json!("right")),
        }
    }
}

/// How far into it a clip is.
fn envelope(clip: &ZoomClip, t: f64) -> f64 {
    let duration = clip.end - clip.start;
    if duration <= 0.0 {
        return 0.0;
    }
    let ramp = |asked: f64| asked.max(SHORTEST_RAMP).min(duration / 2.0);
    let (elapsed, remaining) = (t - clip.start, clip.end - t);
    let (ease_in, ease_out) = (ramp(clip.ease_in), ramp(clip.ease_out));
    smoother_step(if elapsed < ease_in {
        elapsed / ease_in
    } else if remaining < ease_out {
        remaining / ease_out
    } else {
        1.0
    })
}

impl Cinematic {
    /// Ends it: nothing is zoomed into.
    pub fn rest(&mut self, center: (f64, f64)) {
        *self = Self {
            focus: [Spring::at(center.0), Spring::at(center.1)],
            started: false,
        };
    }

    /// `clip` is the zoom under way, of whichever kind.
    pub fn step(&mut self, clip: Option<&ZoomClip>, t: f64, dt: f64, around: &Around) -> Shown {
        let clip = clip.filter(|clip| clip.preset == "cinematic");
        let amount = clip.map_or(0.0, |clip| envelope(clip, t));
        let settings = clip.map(Settings::of);
        let lean = self.lean(amount, settings.as_ref(), dt);
        let (Some(clip), Some(settings)) = (clip, settings) else {
            return Shown::NOTHING;
        };
        let size = (around.content.width, around.content.height);
        let on_canvas = |(x, y): (f64, f64)| {
            let inside = |part: f64| around.padding / 2.0 + part * (1.0 - around.padding);
            (
                around.content.x + inside(x) * size.0,
                around.content.y + inside(y) * size.1,
            )
        };
        let turned = clamp(amount * 1.45, 0.0, 1.0) * settings.strength;
        let mut turn = moves::IDENTITY;
        if turned > 0.005 {
            let side = if settings.leans_right { 0.6 } else { -0.6 };
            let (sin, cos) = (-0.098 * side * turned).sin_cos();
            let (x, y) = on_canvas(around.center);
            turn = [
                [cos, -sin, x - cos * x + sin * y],
                [sin, cos, y - sin * x - cos * y],
                [0.0, 0.0, 1.0],
            ];
        }
        let CameraTransform { scale, offset } = around.camera;
        let zoom = [
            [scale, 0.0, offset.0],
            [0.0, scale, offset.1],
            [0.0, 0.0, 1.0],
        ];
        let flat = moves::multiply(&turn, &zoom);
        let mut shown = Shown {
            warp: turn,
            iris: None,
        };
        if amount < 0.003 {
            return shown;
        }
        if lean > 0.001 {
            let focus = [self.focus[0].position, self.focus[1].position];
            shown.warp = moves::multiply(&perspective(lean, focus, around.content), &turn);
        }
        if amount > 0.005 {
            let looked_at = around
                .cursor
                .filter(|_| clip.mode != "manual")
                .map_or((clip.cx, clip.cy), |(x, y)| {
                    (clamp(x, 0.0, 1.0), clamp(y, 0.0, 1.0))
                });
            let (x, y) = on_canvas(looked_at);
            let at = moves::apply(&flat, (x, y));
            shown.iris = Some(self.iris(amount, &settings, flat, at, around));
        }
        shown
    }

    /// How far it leans back. Which side it leans to is sprung.
    fn lean(&mut self, amount: f64, settings: Option<&Settings>, dt: f64) -> f64 {
        let wanted = settings
            .filter(|settings| amount > 0.005 && settings.strength > 0.005)
            .map(|settings| {
                let lean = clamp(amount * 0.4 * settings.strength, 0.0, 0.5);
                (lean, if settings.leans_right { 0.52 } else { 0.48 })
            })
            .filter(|(lean, _)| *lean > 0.005);
        let (lean, goals) = match wanted {
            Some((lean, side)) => (lean, [side, 0.5]),
            None => (0.0, self.focus.map(|spring| spring.position)),
        };
        if !std::mem::replace(&mut self.started, true) {
            self.focus = goals.map(Spring::at);
            return if lean > 0.003 { lean } else { 0.0 };
        }
        for (spring, goal) in self.focus.iter_mut().zip(goals) {
            spring.step(goal, FOCUS_HALFLIFE, clamp(dt, 0.0, 0.05));
            spring.position = clamp(spring.position, 0.0, 1.0);
        }
        clamp(lean, 0.0, 0.42)
    }

    fn iris(
        &self,
        amount: f64,
        settings: &Settings,
        flat: Matrix,
        at: (f64, f64),
        around: &Around,
    ) -> Iris {
        let canvas = around.content;
        let (left, top) = (canvas.x, canvas.y);
        let (right, bottom) = (left + canvas.width, top + canvas.height);
        let at = (clamp(at.0, left, right), clamp(at.1, top, bottom));
        let short = canvas.width.min(canvas.height);
        let radius = short * (0.09 + settings.focus * 0.2);

        // What the recording may cover, and a little more.
        let more = (short * 0.006).max(4.0);
        let inset = around.padding / 2.0;
        let box_of = |u: f64, v: f64| {
            let part = |side: f64| inset + side * (1.0 - 2.0 * inset);
            (
                left + part(u) * canvas.width + (u * 2.0 - 1.0) * more,
                top + part(v) * canvas.height + (v * 2.0 - 1.0) * more,
            )
        };
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
            .map(|(u, v)| moves::apply(&flat, box_of(u, v)));
        let edge = |of: fn(&(f64, f64)) -> f64, pick: fn(f64, f64) -> f64| {
            corners.iter().map(of).reduce(pick).unwrap_or(0.0)
        };
        let bounds = [
            edge(|p| p.0, f64::min),
            edge(|p| p.1, f64::min),
            edge(|p| p.0, f64::max),
            edge(|p| p.1, f64::max),
        ];

        let unit = |(x, y): (f64, f64)| {
            let length = x.hypot(y);
            (length > 0.001 * canvas.height).then(|| (x / length, y / length))
        };
        let middle = ((left + right) / 2.0, (top + bottom) / 2.0);
        let near = unit((at.0 - middle.0, at.1 - middle.1))
            .or_else(|| {
                let [x, y] = self.focus.map(|spring| clamp(spring.position, 0.02, 0.98));
                unit(((x - 0.5) * canvas.width, (y - 0.5) * canvas.height))
            })
            .unwrap_or((0.0, 0.0));
        // To the edge of what shows, the other way.
        let along = |direction: f64, from: f64, low: f64, high: f64| {
            if direction > 0.001 {
                (high - from) / direction
            } else if direction < -0.001 {
                (low - from) / direction
            } else {
                f64::MAX
            }
        };
        let seen = |low: f64, high: f64, start: f64, end: f64| {
            (clamp(low, start, end), clamp(high, start, end))
        };
        let (x0, x1) = seen(bounds[0], bounds[2], left, right);
        let (y0, y1) = seen(bounds[1], bounds[3], top, bottom);
        let far = along(-near.0, at.0, x0, x1).min(along(-near.1, at.1, y0, y1));
        Iris {
            flat,
            at,
            clear: (radius * 1.28).max(1.0),
            feather: (radius * 1.55).max(96.0),
            amount: clamp(
                amount * (0.48 + clamp(settings.depth * 1.6, 0.0, 2.0) * 0.38),
                0.0,
                1.0,
            ),
            fade: clamp(settings.fade * 1.65, 0.0, 2.0),
            near,
            far: clamp(far, 0.001, 1e6),
            bounds,
        }
    }
}

/// Leans the canvas back, and enlarges it so that its edges stay out of sight.
fn perspective(lean: f64, focus: [f64; 2], canvas: Rect) -> Matrix {
    let more = clamp(lean * 0.4, 0.0, 0.26);
    let [fx, fy] = focus.map(|part| clamp(part, 0.02, 0.98));
    let aspect = canvas.width / canvas.height.max(1.0);
    let (dx, dy) = ((fx - 0.5) * aspect, fy - 0.5);
    let length = dx.hypot(dy);
    let furthest = |focus: f64| {
        let after = (1.0 + more - focus) / (1.0 - focus).max(0.001);
        after.min((focus + more) / focus.max(0.001))
    };
    let furthest = furthest(fx).min(furthest(fy));
    // How far away a corner is. Between them the GPU goes straight.
    let away = |u: f64, v: f64| {
        if length <= 0.001 {
            return 1.0;
        }
        let (u, v) = (u * (1.0 + 2.0 * more) - more, v * (1.0 + 2.0 * more) - more);
        let along = ((u - fx) * aspect * dx + (v - fy) * dy) / length;
        clamp(1.0 - along * lean * 0.8, 0.65, furthest)
    };
    let start = away(0.0, 0.0);
    let (w, h) = (canvas.width, canvas.height);
    let depth = [
        (away(1.0, 0.0) - start) / w,
        (away(0.0, 1.0) - start) / h,
        start,
    ];
    let wide = 1.0 + 2.0 * more;
    let leaned: Matrix = [
        [
            w * fx * depth[0] + wide,
            w * fx * depth[1],
            w * (fx * depth[2] - more - fx),
        ],
        [
            h * fy * depth[0],
            h * fy * depth[1] + wide,
            h * (fy * depth[2] - more - fy),
        ],
        depth,
    ];
    let shift = |x: f64, y: f64| [[1.0, 0.0, x], [0.0, 1.0, y], [0.0, 0.0, 1.0]];
    moves::multiply(
        &shift(canvas.x, canvas.y),
        &moves::multiply(&leaned, &shift(-canvas.x, -canvas.y)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CANVAS: Rect = Rect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };

    fn clip() -> ZoomClip {
        serde_json::from_value(
            json!({ "id": "z", "start": 1, "end": 4, "scale": 2, "cx": 0.3,
            "cy": 0.5, "easeIn": 0.6, "easeOut": 0.8, "mode": "manual", "preset": "cinematic" }),
        )
        .unwrap()
    }

    fn around() -> Around {
        Around {
            camera: CameraTransform {
                scale: 2.0,
                offset: (-576.0, -540.0),
            },
            center: (0.3, 0.5),
            cursor: None,
            padding: 0.0,
            content: CANVAS,
        }
    }

    /// What `applyPerspectiveWarpToPoint` answers in the editor.
    fn editor(lean: f64, [fx, fy]: [f64; 2], (x, y): (f64, f64)) -> (f64, f64) {
        let more = (lean * 0.4).min(0.26);
        let wide = 1.0 + 2.0 * more;
        let (u, v) = (x / 1920.0 * wide - more, y / 1080.0 * wide - more);
        let side = (fx - 0.5).signum();
        let z = 1.0 - (u - fx) * (1920.0 / 1080.0) * side * lean * 0.8;
        ((fx + (u - fx) / z) * 1920.0, (fy + (v - fy) / z) * 1080.0)
    }

    #[test]
    fn it_leans_as_the_editor_does() {
        // The editor's function does not see that the GPU goes straight between the corners, whose
        // distance is limited, which tells from a lean of 0.053 on.
        let lean = perspective(0.05, [0.48, 0.5], CANVAS);
        for point in [
            (960.0, 540.0),
            (300.0, 200.0),
            (1500.0, 900.0),
            (1900.0, 10.0),
        ] {
            let (x, y) = moves::apply(&lean, point);
            let (ex, ey) = editor(0.05, [0.48, 0.5], point);
            assert!(
                (x - ex).abs() < 0.01 && (y - ey).abs() < 0.01,
                "{x} {y} {ex} {ey}"
            );
        }
        // And leaves no gap at any edge, however far it leans.
        for lean in [0.1, 0.26, 0.42] {
            let matrix = perspective(lean, [0.52, 0.5], CANVAS);
            let back = moves::inverse(&matrix).unwrap();
            for corner in [(0.0, 0.0), (1920.0, 0.0), (0.0, 1080.0), (1920.0, 1080.0)] {
                let (x, y) = moves::apply(&back, corner);
                assert!((-1.0..=1921.0).contains(&x), "{lean} {x}");
                assert!((-1.0..=1081.0).contains(&y), "{lean} {y}");
            }
        }
    }

    #[test]
    fn it_comes_and_goes_with_its_clip() {
        let clip = clip();
        assert_eq!(envelope(&clip, 1.0), 0.0);
        assert_eq!(envelope(&clip, 2.0), 1.0);
        assert_eq!(envelope(&clip, 4.0), 0.0);
        let mut cinematic = Cinematic::default();
        let shown = cinematic.step(Some(&clip), 2.0, 1.0 / 60.0, &around());
        let iris = shown.iris.unwrap();
        assert!(iris.amount > 0.8 && iris.fade > 1.2);
        // The left of the picture, which is looked at, is nearer.
        assert!(iris.near.0 < 0.0);
        assert_ne!(shown.warp, moves::IDENTITY);
        let usual = ZoomClip {
            preset: "standard".into(),
            ..clip
        };
        let shown = cinematic.step(Some(&usual), 2.0, 1.0 / 60.0, &around());
        assert_eq!(shown, Shown::NOTHING);
    }

    #[test]
    fn it_turns_to_the_side_it_is_set_to() {
        let mut right = clip();
        right
            .extra
            .insert("cinematicTiltDirection".into(), json!("right"));
        let turned = |clip: &ZoomClip| {
            let shown = Cinematic::default().step(Some(clip), 2.0, 1.0 / 60.0, &around());
            let iris = shown.iris.unwrap();
            iris.flat[1][0]
        };
        assert!(turned(&clip()) > 0.0);
        assert!(turned(&right) < 0.0);
    }
}
