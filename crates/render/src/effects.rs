//! Click effects and what goes with the cursor: a port of `src/lib/effects/cursor/effects.ts`.
//!
//! All of it follows from the clicks, the time and where the cursor was, so a frame looks the same
//! however it is come to. Sizes are in cursor units, and `scale` is canvas pixels to a unit.

use std::collections::VecDeque;
use std::f64::consts::{PI, TAU};
use std::fmt::Write;
use std::sync::Arc;

use anyhow::Result;

use crate::cursors::{ABOUT_TURN, hash01, star};
use crate::ink::{Bitmap, Layer};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    None,
    Ripple,
    Pulse,
    Sparkle,
    Confetti,
}

impl Click {
    pub fn read(name: &str) -> Self {
        match name {
            "ripple" => Self::Ripple,
            "pulse" => Self::Pulse,
            "sparkle" => Self::Sparkle,
            "confetti" => Self::Confetti,
            _ => Self::None,
        }
    }

    fn length(self) -> f64 {
        match self {
            Self::None => 0.0,
            Self::Ripple => 0.45,
            Self::Pulse => 0.55,
            Self::Sparkle => 0.7,
            Self::Confetti => 1.1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Around {
    None,
    Highlight,
    Spotlight,
    Magnifier,
    Glitter,
}

impl Around {
    pub fn read(name: &str) -> Self {
        match name {
            "highlight" => Self::Highlight,
            "spotlight" => Self::Spotlight,
            "magnifier" => Self::Magnifier,
            "glitter" => Self::Glitter,
            _ => Self::None,
        }
    }
}

/// Dims all but a circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub at: (f64, f64),
    pub radius: f64,
}

/// Enlarges what is under a circle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Lens {
    pub at: (f64, f64),
    pub radius: f64,
    pub zoom: f64,
}

const LENS_RADIUS: f64 = 66.0;
const LENS_ZOOM: f64 = 1.9;

struct Particle {
    x: f64,
    y: f64,
    size: f64,
    rotation: f64,
    alpha: f64,
    color: &'static str,
    is_star: bool,
}

const GLITTER: [&str; 5] = ["#F5B700", "#FFCF40", "#FF8AD8", "#A78BFA", "#FFE58A"];
const CONFETTI: [&str; 5] = ["#2F6FED", "#F2552C", "#16A34A", "#F5B700", "#7C5CFF"];

fn burst(click: Click, seed: i32, age: f64, scale: f64) -> Vec<Particle> {
    let length = click.length();
    if age < 0.0 || age > length {
        return Vec::new();
    }
    let life = 1.0 - age / length;
    match click {
        Click::Sparkle => {
            // Where drag leaves what started at a speed.
            let travelled = (1.0 - (-4.2 * age).exp()) / 4.2;
            (0..10)
                .map(|j| {
                    let noise = |n: i32| hash01(seed, j * 5 + n);
                    let angle = f64::from(j) / 10.0 * TAU + (noise(1) - 0.5) * 0.4;
                    let speed = 110.0 + noise(2) * 70.0;
                    Particle {
                        x: angle.cos() * speed * travelled * scale,
                        y: angle.sin() * speed * travelled * scale,
                        size: (3.5 + noise(4) * 3.2) * (0.6 + 0.4 * life) * scale,
                        rotation: 0.0,
                        alpha: life * (0.65 + 0.35 * (age * 25.0 + noise(3) * ABOUT_TURN).sin()),
                        color: GLITTER[j as usize % GLITTER.len()],
                        is_star: true,
                    }
                })
                .collect()
        }
        Click::Confetti => (0..16)
            .map(|j| {
                let noise = |n: i32| hash01(seed, j * 7 + n);
                let angle = -PI / 2.0 + (noise(1) - 0.5) * 2.4;
                let speed = 100.0 + noise(2) * 85.0;
                Particle {
                    x: angle.cos() * speed * age * scale,
                    y: (angle.sin() * speed * age + 0.5 * 310.0 * age * age) * scale,
                    size: 8.0 * scale,
                    rotation: noise(4) * ABOUT_TURN + (noise(3) - 0.5) * 12.0 * age,
                    alpha: (life * 2.0).min(1.0),
                    color: CONFETTI[j as usize % CONFETTI.len()],
                    is_star: false,
                }
            })
            .collect(),
        _ => Vec::new(),
    }
}

const TRAIL_STEP: f64 = 1.0 / 90.0;
const TRAIL_LIFE: f64 = 0.8;
const TRAIL_PROBE: f64 = 0.03;
const TRAIL_SLOWEST: f64 = 60.0;

/// Glitter is born at steps of time wherever the cursor was then.
fn trail(t: f64, at: impl Fn(f64) -> Option<(f64, f64)>, scale: f64) -> Vec<Particle> {
    let mut out = Vec::new();
    let first = (((t - TRAIL_LIFE) / TRAIL_STEP).floor() as i64 + 1).max(0);
    let last = (t / TRAIL_STEP).floor() as i64;
    for k in first..=last {
        let born = k as f64 * TRAIL_STEP;
        let age = t - born;
        let (Some(now), Some(before)) = (at(born), at(born - TRAIL_PROBE)) else {
            continue;
        };
        let speed = (now.0 - before.0).hypot(now.1 - before.1) / TRAIL_PROBE;
        if speed < TRAIL_SLOWEST * scale {
            continue;
        }
        let life = 1.0 - age / TRAIL_LIFE;
        for j in 0..2 {
            let n = |i: i32| hash01(k as i32, j * 8 + i);
            out.push(Particle {
                x: now.0 + ((n(1) - 0.5) * 12.0 + (n(2) - 0.5) * 10.0 * age) * scale,
                y: now.1 + ((n(3) - 0.5) * 12.0 + (12.0 + n(4) * 24.0) * age) * scale,
                size: (2.2 + n(5) * 3.6) * (0.6 + 0.4 * life) * scale,
                rotation: 0.0,
                alpha: life * (0.65 + 0.35 * (age * 25.0 + n(6) * ABOUT_TURN).sin()),
                color: GLITTER[(n(7) * GLITTER.len() as f64) as usize % GLITTER.len()],
                is_star: true,
            });
        }
    }
    out
}

/// Where the drawn cursor has been, in fractions of the recording.
#[derive(Default)]
pub struct Path(VecDeque<(f64, f64, f64)>);

impl Path {
    pub fn record(&mut self, t: f64, x: f64, y: f64) {
        match self.0.back() {
            Some(last) if t < last.0 => self.0.clear(),
            Some(last) if t == last.0 => {
                self.0.pop_back();
            }
            _ => {}
        }
        self.0.push_back((t, x, y));
        let oldest = t - (TRAIL_LIFE + TRAIL_PROBE + 0.1);
        while self.0.len() > 1 && self.0[1].0 <= oldest {
            self.0.pop_front();
        }
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    fn at(&self, t: f64) -> Option<(f64, f64)> {
        let (first, last) = (self.0.front()?, self.0.back()?);
        if t < first.0 || t > last.0 {
            return None;
        }
        let next = self.0.partition_point(|point| point.0 <= t);
        let a = self.0[next - 1];
        let Some(b) = self.0.get(next) else {
            return Some((a.1, a.2));
        };
        let part = (t - a.0) / (b.0 - a.0);
        Some((a.1 + (b.1 - a.1) * part, a.2 + (b.2 - a.2) * part))
    }
}

/// What a frame has of them.
pub struct Moment<'a> {
    pub t: f64,
    pub scale: f64,
    /// The canvas's height, which says how sharp soft things need to be.
    pub height: f64,
    /// The cursor's hotspot on the canvas.
    pub cursor: (f64, f64),
    /// When clicks were, and where on the canvas.
    pub clicks: &'a [(f64, (f64, f64))],
    pub path: &'a Path,
}

#[derive(Default)]
pub struct Shown {
    pub layers: Vec<Layer>,
    pub spot: Option<Spot>,
    pub lens: Option<Lens>,
}

pub struct Effects {
    pub click: Click,
    pub around: Around,
    /// The magnifier's glass, and the size it is for.
    glass: Option<(u32, Arc<Bitmap>)>,
}

impl Effects {
    pub fn new(click: Click, around: Around) -> Self {
        Self {
            click,
            around,
            glass: None,
        }
    }

    pub fn at(
        &mut self,
        moment: &Moment,
        on_canvas: impl Fn((f64, f64)) -> (f64, f64),
    ) -> Result<Shown> {
        let mut shown = Shown::default();
        let Moment {
            t, scale, cursor, ..
        } = *moment;
        match self.around {
            Around::Spotlight => {
                let mut since = moment.clicks.iter().rev().map(|click| t - click.0);
                let since = since.find(|since| *since >= 0.0);
                let tighten = since
                    .filter(|since| *since < 0.35)
                    .map_or(0.0, |since| 0.18 * (PI * since / 0.35).sin());
                shown.spot = Some(Spot {
                    at: (cursor.0 + 6.0 * scale, cursor.1 + 9.0 * scale),
                    radius: 80.0 * scale * (1.0 - tighten),
                });
            }
            Around::Magnifier => {
                let radius = LENS_RADIUS * scale;
                shown.lens = Some(Lens {
                    at: cursor,
                    radius,
                    zoom: LENS_ZOOM,
                });
                shown.layers.push(self.glass(cursor, radius, scale)?);
            }
            _ => {}
        }
        let mut page = Page::new(moment.height);
        if self.around == Around::Highlight {
            page.circle(cursor, 32.0 * scale, "#ef9f27", 0.35, None);
        }
        if self.around == Around::Glitter {
            let at = |time| moment.path.at(time).map(&on_canvas);
            page.particles((0.0, 0.0), &trail(t, at, scale));
        }
        for (index, (clicked, at)) in moment.clicks.iter().enumerate() {
            let age = t - clicked;
            if !(0.0..=self.click.length()).contains(&age) {
                continue;
            }
            match self.click {
                Click::Pulse => {
                    let p = age / self.click.length();
                    let eased = 1.0 - (1.0 - p) * (1.0 - p);
                    let alpha = 0.5 * (1.0 - p);
                    let edge = ("#000", alpha * 0.25, 1.2 * scale);
                    page.circle(*at, (8.0 + eased * 24.0) * scale, "#fff", alpha, Some(edge));
                }
                Click::Sparkle | Click::Confetti => {
                    let seed = index as i32 + 1;
                    page.particles(*at, &burst(self.click, seed, age, scale));
                }
                Click::None | Click::Ripple => {}
            }
        }
        shown.layers.extend(page.finish()?);
        Ok(shown)
    }

    fn glass(&mut self, at: (f64, f64), radius: f64, scale: f64) -> Result<Layer> {
        // Drawn for one size and scaled to those close to it.
        let side = ((radius / 8.0).ceil() as u32).max(1) * 8;
        let (r, s) = (f64::from(side), f64::from(side) * scale / radius);
        let out = r + 18.0 * s;
        if self.glass.as_ref().is_none_or(|(made, _)| *made != side) {
            let picture = draw_glass(r, s, out)?;
            self.glass = Some((side, Arc::new(picture)));
        }
        let picture = match &self.glass {
            Some((_, picture)) => picture,
            None => unreachable!("it was just made"),
        };
        let shrink = radius / r;
        let corner = (at.0 - out * shrink, at.1 - out * shrink);
        Ok(Layer::at(picture, corner, shrink).moving())
    }
}

fn draw_glass(r: f64, s: f64, out: f64) -> Result<Bitmap> {
    let shadow = r + 14.0 * s;
    let (x1, y1, x2, y2) = (
        r * 0.86 * (PI * 0.18).cos(),
        r * 0.86 * (PI * 0.18).sin(),
        r * 0.86 * (PI * 0.58).cos(),
        r * 0.86 * (PI * 0.58).sin(),
    );
    let content = format!(
        "<defs>\
         <radialGradient id='shadow' gradientUnits='userSpaceOnUse' cx='0' cy='{}' r='{shadow}'>\
         <stop offset='{}' stop-opacity='0.26'/><stop offset='1' stop-opacity='0'/></radialGradient>\
         <radialGradient id='edge' gradientUnits='userSpaceOnUse' cx='0' cy='0' r='{r}'>\
         <stop offset='0.72' stop-opacity='0'/><stop offset='1' stop-opacity='0.2'/></radialGradient>\
         <radialGradient id='shine' gradientUnits='userSpaceOnUse' cx='{}' cy='{}' r='{}'>\
         <stop offset='0' stop-color='#fff' stop-opacity='0.3'/>\
         <stop offset='1' stop-color='#fff' stop-opacity='0'/></radialGradient>\
         <linearGradient id='rim' gradientUnits='userSpaceOnUse' x1='-{r}' y1='-{r}' x2='{r}' y2='{r}'>\
         <stop offset='0' stop-color='#fff' stop-opacity='0.55'/>\
         <stop offset='0.5' stop-color='#fff' stop-opacity='0.14'/>\
         <stop offset='1' stop-color='#fff' stop-opacity='0.32'/></linearGradient>\
         </defs>\
         <path fill-rule='evenodd' fill='url(#shadow)' d='M-{shadow} 0a{shadow} {shadow} 0 1 0 {w} 0a{shadow} {shadow} 0 1 0 -{w} 0Z\
         M-{r} 0a{r} {r} 0 1 0 {d} 0a{r} {r} 0 1 0 -{d} 0Z'/>\
         <circle r='{r}' fill='url(#edge)'/><circle r='{r}' fill='url(#shine)'/>\
         <circle r='{}' fill='none' stroke='url(#rim)' stroke-width='{}'/>\
         <path d='M{x1} {y1}A{a} {a} 0 0 1 {x2} {y2}' fill='none' stroke='#fff' stroke-opacity='0.16' \
         stroke-width='{}' stroke-linecap='round'/>",
        2.0 * s,
        r * 0.96 / shadow,
        -r * 0.42,
        -r * 0.5,
        r * 0.75,
        r - 0.6 * s,
        1.4 * s,
        2.0 * s,
        w = shadow * 2.0,
        d = r * 2.0,
        a = r * 0.86,
    );
    let side = (out * 2.0).ceil() as u32;
    Bitmap::of_svg(&content, [-out, -out, out * 2.0, out * 2.0], (side, side))
}

/// Soft shapes on one picture just large enough for them.
struct Page {
    content: String,
    /// Left, top, right, bottom.
    area: [f64; 4],
    /// Pixels to a canvas pixel: they need no more than 1080p's.
    detail: f64,
}

impl Page {
    fn new(height: f64) -> Self {
        Self {
            content: String::new(),
            area: [f64::MAX, f64::MAX, f64::MIN, f64::MIN],
            detail: (1080.0 / height.max(1.0)).min(1.0),
        }
    }

    fn reach(&mut self, (x, y): (f64, f64), far: f64) {
        let [left, top, right, bottom] = &mut self.area;
        (*left, *top) = (left.min(x - far), top.min(y - far));
        (*right, *bottom) = (right.max(x + far), bottom.max(y + far));
    }

    fn circle(
        &mut self,
        at: (f64, f64),
        radius: f64,
        fill: &str,
        alpha: f64,
        edge: Option<(&str, f64, f64)>,
    ) {
        self.reach(at, radius + edge.map_or(0.0, |edge| edge.2) + 1.0);
        let edge = edge.map_or(String::new(), |(color, alpha, width)| {
            format!("stroke='{color}' stroke-opacity='{alpha:.4}' stroke-width='{width:.3}'")
        });
        let _ = write!(
            self.content,
            "<circle cx='{:.3}' cy='{:.3}' r='{radius:.3}' fill='{fill}' \
             fill-opacity='{alpha:.4}' {edge}/>",
            at.0, at.1
        );
    }

    fn particles(&mut self, origin: (f64, f64), particles: &[Particle]) {
        for particle in particles.iter().filter(|particle| particle.alpha > 0.0) {
            let (x, y) = (origin.0 + particle.x, origin.1 + particle.y);
            self.reach((x, y), particle.size + 1.0);
            let alpha = particle.alpha.min(1.0);
            let _ = if particle.is_star {
                write!(
                    self.content,
                    "<path d='{}' fill='{}' fill-opacity='{alpha:.3}'/>",
                    star(x, y, particle.size),
                    particle.color
                )
            } else {
                write!(
                    self.content,
                    "<rect x='{:.3}' y='{:.3}' width='{:.3}' height='{:.3}' fill='{}' \
                     fill-opacity='{alpha:.3}' transform='translate({x:.3} {y:.3}) rotate({:.3})'/>",
                    -particle.size / 2.0,
                    -particle.size / 4.0,
                    particle.size,
                    particle.size / 2.0,
                    particle.color,
                    particle.rotation.to_degrees()
                )
            };
        }
    }

    fn finish(self) -> Result<Option<Layer>> {
        if self.content.is_empty() {
            return Ok(None);
        }
        let [left, top] = [self.area[0].floor(), self.area[1].floor()];
        let size = (
            ((self.area[2] - left) * self.detail).ceil().max(1.0),
            ((self.area[3] - top) * self.detail).ceil().max(1.0),
        );
        let view = [left, top, size.0 / self.detail, size.1 / self.detail];
        let picture = Bitmap::of_svg(&self.content, view, (size.0 as u32, size.1 as u32))?;
        let layer = Layer::at(&Arc::new(picture), (left, top), 1.0 / self.detail);
        Ok(Some(layer.moving()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moment<'a>(t: f64, clicks: &'a [(f64, (f64, f64))], path: &'a Path) -> Moment<'a> {
        Moment {
            t,
            scale: 2.0,
            height: 1080.0,
            cursor: (500.0, 400.0),
            clicks,
            path,
        }
    }

    fn still(at: (f64, f64)) -> (f64, f64) {
        at
    }

    #[test]
    fn click_effects_last_as_long_as_they_do() {
        let path = Path::default();
        let clicks = [(1.0, (100.0, 100.0))];
        for (click, ends) in [
            (Click::Pulse, 1.56),
            (Click::Sparkle, 1.71),
            (Click::Confetti, 2.11),
        ] {
            let mut effects = Effects::new(click, Around::None);
            let count = |effects: &mut Effects, t| {
                effects
                    .at(&moment(t, &clicks, &path), still)
                    .unwrap()
                    .layers
                    .len()
            };
            assert_eq!(count(&mut effects, 0.9), 0);
            assert_eq!(count(&mut effects, 1.1), 1);
            assert_eq!(count(&mut effects, ends), 0);
        }
    }

    #[test]
    fn a_pulse_is_drawn_about_its_click() {
        let path = Path::default();
        let clicks = [(1.0, (100.0, 60.0))];
        let mut effects = Effects::new(Click::Pulse, Around::None);
        let shown = effects.at(&moment(1.1, &clicks, &path), still).unwrap();
        let layer = &shown.layers[0];
        let middle = (
            layer.place[0][2] + f64::from(layer.picture.width) / 2.0,
            layer.place[1][2] + f64::from(layer.picture.height) / 2.0,
        );
        assert!((middle.0 - 100.0).abs() < 2.0 && (middle.1 - 60.0).abs() < 2.0);
    }

    #[test]
    fn the_spotlight_tightens_at_a_click() {
        let path = Path::default();
        let mut effects = Effects::new(Click::None, Around::Spotlight);
        let radius = |effects: &mut Effects, clicks: &[(f64, (f64, f64))]| {
            let shown = effects.at(&moment(1.175, clicks, &path), still).unwrap();
            shown.spot.unwrap().radius
        };
        assert_eq!(radius(&mut effects, &[]), 160.0);
        let tight = radius(&mut effects, &[(1.0, (0.0, 0.0))]);
        assert!((tight - 160.0 * 0.82).abs() < 1e-9, "{tight}");
    }

    #[test]
    fn glitter_follows_a_cursor_that_moves() {
        let mut path = Path::default();
        for step in 0..60 {
            let t = f64::from(step) / 60.0;
            path.record(t, t * 1000.0, 10.0);
        }
        let mut effects = Effects::new(Click::None, Around::Glitter);
        let shown = effects.at(&moment(0.9, &[], &path), still).unwrap();
        assert_eq!(shown.layers.len(), 1);
        path.clear();
        assert!(
            effects
                .at(&moment(0.9, &[], &path), still)
                .unwrap()
                .layers
                .is_empty()
        );
    }

    #[test]
    fn the_path_is_read_between_its_points() {
        let mut path = Path::default();
        path.record(1.0, 0.0, 0.0);
        path.record(2.0, 1.0, 0.5);
        assert_eq!(path.at(1.5), Some((0.5, 0.25)));
        assert_eq!(path.at(0.5), None);
        // Going back starts over, as a seek does.
        path.record(0.5, 0.3, 0.3);
        assert_eq!(path.at(1.5), None);
    }

    #[test]
    fn the_magnifiers_glass_is_around_the_cursor() {
        let path = Path::default();
        let mut effects = Effects::new(Click::None, Around::Magnifier);
        let shown = effects.at(&moment(1.0, &[], &path), still).unwrap();
        assert_eq!(shown.lens.unwrap().radius, 132.0);
        let layer = &shown.layers[0];
        let middle = layer.place[0][2] + layer.place[0][0] * f64::from(layer.picture.width) / 2.0;
        assert!((middle - 500.0).abs() < 1.5, "{middle}");
    }
}
