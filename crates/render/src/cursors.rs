//! The cursor styles other than the usual one: a port of `src/lib/effects/cursor/styles.ts`.
//!
//! Each is drawn with its hotspot at 0, 0, in units that the usual cursor is 52 of across.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::Arc;

use anyhow::Result;

use crate::ink::{Bitmap, Layer, css};
use crate::motion::Pointer;
use crate::scene::color;
use crate::text::{Face, Pen, width};

const MAC_ARROW_OUTER: &str = "m7 .014a2 2 0 0 0-2 2.003l.026 18.127a2.003 2.003 0 0 0 1.999 1.998c.5 0 .991-.188 1.369-.541l2.463-2.311l2.377 5.516a2.006 2.006 0 0 0 1.836 1.208c.274 0 .549-.057.806-.169l2.406-1.059a1.998 1.998 0 0 0 1.013-2.661l-2.498-5.47l3.544-.322a1.998 1.998 0 0 0 1.187-3.451L8.367.554A1.999 1.999 0 0 0 7 .014z";
const MAC_ARROW_INNER: &str = "m7 2.014l13.162 12.328l-5.377.488l-.977.088l.406.894l3.263 7.145l-2.406 1.058l-3.113-7.222l-.391-.91l-.722.678l-3.819 3.582L7 2.014z";
const HAND_BODY: &str = "M149 59V283L120.5 248.5C47.3001 220.9 39.3334 284.333 44.5001 319.5L188 492.5H429.5L468.5 365C473.5 332.333 482.7 258.7 479.5 225.5C476.3 192.3 427.833 186.667 404 188C391.2 164.4 344 163.833 322 166.5C298 148.5 266.667 159 254 166.5V59C213.586 -11 167.161 29.8333 149 59Z";
const HAND_LINES: &str = "M201.143 36.5714C191.048 36.5714 182.428 40.1429 175.286 47.2857C168.143 54.4286 164.571 63.0476 164.571 73.1429V329.143L121.429 271.429C113.619 261.143 103.429 256 90.8571 256C80.9523 256 72.4761 259.619 65.4285 266.857C58.3809 274.095 54.8571 282.667 54.8571 292.571C54.8571 300.762 57.3333 308.095 62.2856 314.571L172 460.857C179.238 470.571 188.952 475.429 201.143 475.429H40ABOUT_TURN6C410.476 475.429 414.238 474.143 417.571 471.571C420.905 469 423.048 465.714 424 461.714L450.286 356.571C454.857 338.286 457.143 319.81 457.143 301.143V239.143C457.143 231.333 454.476 224.571 449.143 218.857C443.809 213.143 437.333 210.286 429.714 210.286C422.095 210.286 415.619 212.952 410.286 218.286C404.952 223.619 402.286 230.095 402.286 237.714H393.143V220.286C393.143 211.143 390.095 203.381 384 197C377.905 190.619 370.286 187.429 361.143 187.429C352.381 187.429 344.857 190.571 338.571 196.857C332.286 203.143 329.143 210.667 329.143 219.429V237.714H320V212C320 201.524 316.476 192.524 309.429 185C302.381 177.476 293.714 173.714 283.429 173.714C273.333 173.714 264.714 177.286 257.571 184.429C250.429 191.571 246.857 200.19 246.857 210.286V237.714H237.714V74.8571C237.714 64.381 234.19 55.381 227.143 47.8571C220.095 40.3333 211.429 36.5714 201.143 36.5714ZM201.143 0C221.524 0 238.809 7.38095 253 22.1429C267.19 36.9048 274.286 54.4762 274.286 74.8571V137.714C278.476 137.333 281.524 137.143 283.429 137.143C302.286 137.143 318.762 143.714 332.857 156.857C341.809 152.857 351.238 150.857 361.143 150.857C382.667 150.857 400.19 159.143 413.714 175.714C418.857 174.381 424.19 173.714 429.714 173.714C447.619 173.714 462.762 180.143 475.143 193C487.524 205.857 493.714 221.238 493.714 239.143V301.143C493.714 323.238 491.048 344.667 485.714 365.429L459.429 470.571C456.381 482.762 449.905 492.714 440 500.429C430.095 508.143 418.857 512 40ABOUT_TURN6 512H201.143C189.714 512 178.809 509.381 168.429 504.143C158.048 498.905 149.429 491.81 142.571 482.857L32.8571 336.571C23.1428 323.619 18.2856 308.952 18.2856 292.571C18.2856 272.571 25.3809 255.381 39.5714 241C53.7618 226.619 70.8571 219.429 90.8571 219.429C104.381 219.429 116.762 222.762 128 229.429V73.1429C128 52.9524 135.143 35.7143 149.429 21.4286C163.714 7.14286 180.952 0 201.143 0ZM237.714 402.286V292.571H228.571V402.286H237.714ZM310.857 402.286V292.571H301.714V402.286H310.857ZM384 402.286V292.571H374.857V402.286H384Z";
const I_BEAM: &str = "M192.012 68L193.459 68.0127C208.402 68.2588 223.067 72.1416 236.184 79.335C243.444 83.3166 250.103 88.2444 256 93.9648C261.897 88.2444 268.556 83.3166 275.816 79.335C289.356 71.9095 304.546 68.0114 319.988 68H352C359.426 68 366.548 70.9502 371.799 76.2012C377.05 81.4522 380 88.574 380 96C380 103.426 377.05 110.548 371.799 115.799C366.548 121.05 359.426 124 352 124H320C310.452 124 301.295 127.793 294.544 134.544C287.793 141.295 284 150.452 284 160V228H304C311.194 228 318.103 230.769 323.302 235.716L323.799 236.201L324.284 236.699C329.231 241.898 332 248.806 332 256C332 263.426 329.05 270.548 323.799 275.799C318.548 281.05 311.426 284 304 284H284V352C284 361.548 287.793 370.705 294.544 377.456C301.295 384.207 310.452 388 320 388H352C359.194 388 366.102 390.769 371.301 395.716L371.799 396.201L372.284 396.698C377.231 401.897 380 408.806 380 416C380 423.426 377.05 430.548 371.799 435.799C366.548 441.05 359.426 444 352 444H319.988C304.546 443.989 289.356 440.091 275.816 432.665C268.556 428.683 261.897 423.755 256 418.034C250.103 423.755 243.444 428.683 236.184 432.665C222.644 440.091 207.454 443.989 192.012 444H160C152.574 444 145.452 441.05 140.201 435.799C134.95 430.548 132 423.426 132 416C132 408.574 134.95 401.452 140.201 396.201L140.699 395.716C145.898 390.769 152.806 388 160 388H192C201.548 388 210.705 384.207 217.456 377.456C224.207 370.705 228 361.548 228 352V284H208C200.574 284 193.452 281.05 188.201 275.799C182.95 270.548 180 263.426 180 256C180 248.574 182.95 241.452 188.201 236.201L188.698 235.716C193.897 230.769 200.806 228 208 228H228V160C228 150.452 224.207 141.295 217.456 134.544C210.705 127.793 201.548 124 192 124H160C152.574 124 145.452 121.05 140.201 115.799C134.95 110.548 132 103.426 132 96C132 88.5739 134.95 81.4522 140.201 76.2012C145.452 70.9502 152.574 68 160 68H192.012Z";
const ARROW: &str = "M3 1.5V23.5L8.4 18.6L12 27.2L15.4 25.8L11.8 17.4H19Z";
const WEDGE: &str = "M3.5 2.8L21 10.2L12.6 12.6L10.2 21Z";
const WINDOWS_I_BEAM: &str = "M8.5 3.5h2.6c.5 0 .9.4.9.9 0-.5.4-.9.9-.9h2.6M12 4.4v15.2M8.5 20.5h2.6c.5 0 .9-.4.9-.9 0 .5.4.9.9.9h2.6";
const ROUNDED_POINTER: &str = "M3 3L24.5 11.2L14.2 14.6L10.6 24.8Z";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Style {
    MacosWhite,
    Windows,
    Touch,
    Wedge,
    Collaborator,
    Rounded,
    Gradient,
    Glitter,
    Glass,
    Sparkle,
}

impl Style {
    /// None for the usual cursor.
    pub fn read(name: &str) -> Option<Self> {
        Some(match name {
            "macos-white" => Self::MacosWhite,
            "windows" => Self::Windows,
            "touch" => Self::Touch,
            "wedge" => Self::Wedge,
            "collaborator" => Self::Collaborator,
            "rounded" => Self::Rounded,
            "gradient" => Self::Gradient,
            "glitter" => Self::Glitter,
            "glass" => Self::Glass,
            "sparkle" => Self::Sparkle,
            _ => return None,
        })
    }

    /// The compact ones read as still at the others' tilt, so they swing further.
    pub fn tilt(self) -> f64 {
        match self {
            Self::Wedge | Self::Collaborator | Self::Rounded => 1.8,
            _ => 1.0,
        }
    }

    fn twinkles(self) -> bool {
        matches!(self, Self::Glitter | Self::Sparkle)
    }
}

/// A path in its own units, and where it goes.
struct Shape {
    first: &'static str,
    second: Option<&'static str>,
    /// Whether the finish is on the second, with the first as its outline.
    finish_second: bool,
    stroke: f64,
    /// Left, top, right, bottom.
    area: [f64; 4],
    to: (f64, f64),
    scale: f64,
}

const MAC_ARROW: Shape = Shape {
    first: MAC_ARROW_OUTER,
    second: Some(MAC_ARROW_INNER),
    finish_second: true,
    stroke: 0.0,
    area: [5.0, 0.0, 22.3, 26.0],
    to: (-16.25, -3.25),
    scale: 2.0,
};
const HAND: Shape = Shape {
    first: HAND_BODY,
    second: Some(HAND_LINES),
    finish_second: false,
    stroke: 0.0,
    area: [18.0, 0.0, 494.0, 512.0],
    to: (-16.25, -3.25),
    scale: 52.0 / 512.0,
};
const TEXT_BEAM: Shape = Shape {
    first: I_BEAM,
    second: None,
    finish_second: false,
    stroke: 32.0,
    area: [116.0, 52.0, 396.0, 460.0],
    to: (-21.125, -21.125),
    scale: 52.0 / 512.0,
};
const PLAIN_ARROW: Shape = Shape {
    first: ARROW,
    second: None,
    finish_second: false,
    stroke: 1.4,
    area: [3.0, 1.5, 19.0, 27.2],
    to: (-3.0 * 1.85, -1.5 * 1.85),
    scale: 1.85,
};
const DART: Shape = Shape {
    first: WEDGE,
    second: None,
    finish_second: false,
    stroke: 1.8,
    area: [3.5, 2.8, 21.0, 21.0],
    to: (-3.5 * 2.1, -2.8 * 2.1),
    scale: 2.1,
};

/// The direction from a pointer's tip into its body: between its two edges.
fn axis(tip: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    let toward = |p: (f64, f64)| {
        let (x, y) = (p.0 - tip.0, p.1 - tip.1);
        let far = x.hypot(y);
        (x / far, y / far)
    };
    let (a, b) = (toward(a), toward(b));
    (a.1 + b.1).atan2(a.0 + b.0)
}

/// Darts lean 31 degrees from upright, whatever way they are drawn.
fn lean(tip: (f64, f64), a: (f64, f64), b: (f64, f64)) -> f64 {
    (90.0 - 31.0) * PI / 180.0 - axis(tip, a, b)
}

fn dart_turn() -> f64 {
    lean((3.5, 2.8), (21.0, 10.2), (10.2, 21.0))
}

fn rounded_turn() -> f64 {
    lean((3.0, 3.0), (24.5, 11.2), (10.6, 24.8))
}

/// The editor's whole turn, which is not quite one.
#[allow(clippy::approx_constant)]
pub const ABOUT_TURN: f64 = 6.28;

/// Noise from 0 to 1 that is the same every time.
pub fn hash01(a: i32, b: i32) -> f64 {
    let mut h = a.wrapping_mul(374_761_393)
        ^ b.wrapping_add(0x9e37_79b9_u32 as i32)
            .wrapping_mul(668_265_263);
    h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1_274_126_177);
    h ^= ((h as u32) >> 16) as i32;
    f64::from(h as u32) / 4_294_967_296.0
}

pub fn star(x: f64, y: f64, r: f64) -> String {
    let (top, right, bottom, left) = (y - r, x + r, y + r, x - r);
    format!(
        "M{x:.3} {top:.3}Q{x:.3} {y:.3} {right:.3} {y:.3}Q{x:.3} {y:.3} {x:.3} {bottom:.3}\
         Q{x:.3} {y:.3} {left:.3} {y:.3}Q{x:.3} {y:.3} {x:.3} {top:.3}Z"
    )
}

#[derive(Clone, Copy)]
enum Finish<'a> {
    Solid { fill: &'a str, outline: &'a str },
    Gradient,
    Glitter,
    Glass,
}

fn gradient(id: &str, area: [f64; 4], stops: &[(f64, &str, f64)]) -> String {
    let [x0, y0, x1, y1] = area;
    let stops: String = stops
        .iter()
        .map(|(at, color, alpha)| {
            format!("<stop offset='{at}' stop-color='{color}' stop-opacity='{alpha}'/>")
        })
        .collect();
    format!(
        "<linearGradient id='{id}' gradientUnits='userSpaceOnUse' x1='{x0}' y1='{y0}' x2='{x1}' \
         y2='{y1}'>{stops}</linearGradient>"
    )
}

/// A blurred dark copy of what it is put on.
fn shadow(id: &str, down: f64, blur: f64, alpha: f64) -> String {
    format!(
        "<filter id='{id}' x='-50%' y='-50%' width='200%' height='200%'><feDropShadow dx='0' \
         dy='{down}' stdDeviation='{blur}' flood-color='#000' flood-opacity='{alpha}'/></filter>"
    )
}

fn draw_shape(shape: &Shape, finish: Finish, time: f64) -> String {
    let finished = if shape.finish_second {
        shape.second.unwrap_or(shape.first)
    } else {
        shape.first
    };
    let outline = shape.second.map(|second| {
        if shape.finish_second {
            shape.first
        } else {
            second
        }
    });
    let (outline_color, outline_alpha) = match finish {
        Finish::Solid { outline, .. } => (outline, 1.0),
        Finish::Glass => ("#fff", 0.92),
        _ => ("#fff", 1.0),
    };
    let [x0, y0, x1, y1] = shape.area;
    let unit = (y1 - y0) / 26.0;
    let mut out = String::new();
    let mut add = |part: String| out.push_str(&part);

    add(format!(
        "<clipPath id='inside'><path d='{finished}'/></clipPath>"
    ));
    match finish {
        Finish::Glass => {
            add(shadow("float", 1.8 * unit, 4.5 * unit / 2.0, 0.42));
            add(format!(
                "<path d='{}' fill='#000' fill-opacity='0.3' filter='url(#float)'/>",
                shape.first
            ));
        }
        Finish::Solid { .. } => {}
        // Keeps light finishes legible on white pages.
        _ if shape.stroke > 0.0 => add(format!(
            "<path d='{finished}' fill='none' stroke='#000' stroke-opacity='0.22' \
             stroke-width='{}'/>",
            shape.stroke * 1.9
        )),
        _ => {}
    }
    if let Some(outline) = outline.filter(|_| shape.finish_second) {
        add(format!(
            "<path d='{outline}' fill='{outline_color}' fill-opacity='{outline_alpha}'/>"
        ));
    }
    match finish {
        Finish::Solid { fill, .. } => add(format!("<path d='{finished}' fill='{fill}'/>")),
        Finish::Gradient => {
            let stops = [
                (0.0, "#7C5CFF", 1.0),
                (0.5, "#FF5CA8", 1.0),
                (1.0, "#FFB547", 1.0),
            ];
            add(gradient("paint", shape.area, &stops));
            add(format!("<path d='{finished}' fill='url(#paint)'/>"));
        }
        Finish::Glitter => {
            let stops = [
                (0.0, "#3b1d6e", 1.0),
                (0.5, "#6d3fd6", 1.0),
                (1.0, "#b14fd8", 1.0),
            ];
            add(gradient("paint", shape.area, &stops));
            add(format!(
                "<path d='{finished}' fill='url(#paint)'/><g clip-path='url(#inside)'>"
            ));
            let sparks = ["#ffffff", "#FFE58A", "#FFC2EC", "#C9B8FF"];
            for i in 0..46 {
                let x = x0 + hash01(i, 1) * (x1 - x0);
                let y = y0 + hash01(i, 2) * (y1 - y0);
                let r = (0.45 + hash01(i, 3) * 1.15) * unit;
                let alpha = 0.3 + 0.7 * (time * 3.0 + hash01(i, 4) * ABOUT_TURN).sin().max(0.0);
                add(format!(
                    "<path d='{}' fill='{}' fill-opacity='{alpha:.3}'/>",
                    star(x, y, r),
                    sparks[i as usize % sparks.len()]
                ));
            }
            add("</g>".to_owned());
        }
        Finish::Glass => {
            add(format!(
                "<path d='{finished}' fill='#d6dcea' fill-opacity='0.5'/>\
                 <g clip-path='url(#inside)' fill='none'>"
            ));
            let thin = shape.stroke.max(unit) * 0.65;
            for (x, color) in [(0.25, "#ff46a0"), (-0.25, "#28c8ff")] {
                add(format!(
                    "<path d='{finished}' transform='translate({} 0)' stroke='{color}' \
                     stroke-opacity='0.4' stroke-width='{thin}'/>",
                    x * unit
                ));
            }
            let stops = [(0.0, "#fff", 1.0), (0.55, "#fff", 0.3), (1.0, "#fff", 0.8)];
            add(gradient("rim", shape.area, &stops));
            add(format!(
                "<path d='{finished}' stroke='url(#rim)' stroke-width='{}'/>",
                shape.stroke.max(unit) * 2.2
            ));
            add(format!(
                "<ellipse cx='{}' cy='{}' rx='{}' ry='{}' fill='#fff' fill-opacity='0.5'/></g>",
                x0 + (x1 - x0) * 0.16,
                y0 + (y1 - y0) * 0.3,
                0.9 * unit,
                5.0 * unit
            ));
        }
    }
    match outline {
        Some(outline) if !shape.finish_second => add(format!(
            "<path d='{outline}' fill='{outline_color}' fill-opacity='{outline_alpha}'/>"
        )),
        None if shape.stroke > 0.0 => {
            let width = match finish {
                Finish::Glass => shape.stroke * 0.8,
                _ => shape.stroke,
            };
            add(format!(
                "<path d='{finished}' fill='none' stroke='{outline_color}' \
                 stroke-opacity='{outline_alpha}' stroke-width='{width}'/>"
            ));
        }
        _ => {}
    }
    if matches!(finish, Finish::Glass) {
        add(format!(
            "<path d='{}' fill='none' stroke='#000' stroke-opacity='0.5' stroke-width='{}'/>",
            shape.first,
            shape.stroke.max(unit) * 0.45
        ));
    }
    let (x, y) = shape.to;
    format!(
        "<g transform='translate({x} {y}) scale({})' stroke-linejoin='round'>{out}</g>",
        shape.scale
    )
}

const BLACK_ON_WHITE: Finish = Finish::Solid {
    fill: "#000",
    outline: "#fff",
};
const WHITE_ON_BLACK: Finish = Finish::Solid {
    fill: "#fff",
    outline: "#000",
};

fn text_bar(color: &str) -> String {
    format!(
        "<rect x='-2.2' y='-14' width='4.4' height='28' rx='2.2' fill='{color}' stroke='#fff' \
         stroke-width='1.8'/>"
    )
}

fn rounded_pointer(color: &str) -> String {
    format!(
        "<g transform='scale(1.9) translate(-3 -3)' stroke-linejoin='round'>{}\
         <path d='{ROUNDED_POINTER}' fill='none' stroke='#fff' stroke-width='5.5' \
         filter='url(#under)'/><path d='{ROUNDED_POINTER}' fill='#fff'/>\
         <path d='{ROUNDED_POINTER}' fill='{color}' stroke='{color}' stroke-width='1.6'/></g>",
        shadow("under", 1.2, 3.5 / 2.0, 0.28)
    )
}

/// A name beside the cursor.
struct Tag {
    x: f64,
    y: f64,
    height: f64,
    radius: f64,
    padding: f64,
    size: f64,
    /// A white edge, or else a shadow.
    edged: bool,
}

const PILL: Tag = Tag {
    x: 24.0,
    y: 34.0,
    height: 31.0,
    radius: 15.5,
    padding: 15.0,
    size: 19.0,
    edged: true,
};
const BOX: Tag = Tag {
    x: 32.0,
    y: 36.0,
    height: 33.0,
    radius: 9.0,
    padding: 14.0,
    size: 20.0,
    edged: false,
};

impl Tag {
    fn draw(&self, color: &str, wide: f64) -> String {
        let look = if self.edged {
            "stroke='#fff' stroke-width='2.2'"
        } else {
            "filter='url(#tag)'"
        };
        format!(
            "{}<rect x='{}' y='{}' width='{wide}' height='{}' rx='{}' fill='{color}' {look}/>",
            shadow("tag", 1.5, 2.5, 0.22),
            self.x,
            self.y,
            self.height,
            self.radius
        )
    }
}

fn draw(style: Style, shape: Pointer, pressed: bool, color: &str, time: f64) -> String {
    let finished = |finish| match shape {
        Pointer::Pointer => draw_shape(&HAND, finish, time),
        Pointer::Text => draw_shape(&TEXT_BEAM, finish, time),
        Pointer::Default => draw_shape(&PLAIN_ARROW, finish, time),
    };
    match style {
        Style::MacosWhite => match shape {
            Pointer::Pointer => draw_shape(&HAND, BLACK_ON_WHITE, time),
            Pointer::Text => draw_shape(&TEXT_BEAM, WHITE_ON_BLACK, time),
            Pointer::Default => draw_shape(&MAC_ARROW, WHITE_ON_BLACK, time),
        },
        Style::Windows => match shape {
            Pointer::Pointer => draw_shape(&HAND, WHITE_ON_BLACK, time),
            Pointer::Text => format!(
                "<g transform='scale(1.9) translate(-12 -12)' fill='none' stroke-linecap='round'>\
                 <path d='{WINDOWS_I_BEAM}' stroke='#fff' stroke-width='3.4'/>\
                 <path d='{WINDOWS_I_BEAM}' stroke='#000' stroke-width='1.4'/></g>"
            ),
            Pointer::Default => draw_shape(&PLAIN_ARROW, WHITE_ON_BLACK, time),
        },
        Style::Touch => {
            let (radius, alpha) = if pressed { (13, 0.65) } else { (17, 0.45) };
            format!(
                "<circle r='{radius}' fill='#6e6e73' fill-opacity='{alpha}' stroke='#fff' \
                 stroke-opacity='0.9' stroke-width='2.5'/>"
            )
        }
        Style::Wedge | Style::Collaborator => {
            let fill = if style == Style::Wedge {
                "#111114"
            } else {
                color
            };
            match shape {
                Pointer::Text => text_bar(fill),
                _ => format!(
                    "<g transform='rotate({})'>{}</g>",
                    dart_turn().to_degrees(),
                    draw_shape(
                        &DART,
                        Finish::Solid {
                            fill,
                            outline: "#fff"
                        },
                        time
                    )
                ),
            }
        }
        Style::Rounded => match shape {
            Pointer::Text => text_bar(color),
            _ => format!(
                "<g transform='rotate({})'>{}</g>",
                rounded_turn().to_degrees(),
                rounded_pointer(color)
            ),
        },
        Style::Gradient => finished(Finish::Gradient),
        Style::Glitter => finished(Finish::Glitter),
        Style::Glass => finished(Finish::Glass),
        Style::Sparkle => {
            let body = match shape {
                Pointer::Pointer => draw_shape(&HAND, WHITE_ON_BLACK, time),
                Pointer::Text => draw_shape(&TEXT_BEAM, BLACK_ON_WHITE, time),
                Pointer::Default => draw_shape(&MAC_ARROW, BLACK_ON_WHITE, time),
            };
            let (x, y) = match shape {
                Pointer::Default => (25.0, 0.0),
                Pointer::Pointer => (33.0, 1.0),
                Pointer::Text => (15.0, -15.0),
            };
            let a = 0.75 + 0.25 * (time * 4.0).sin();
            let b = 0.6 + 0.4 * (time * 4.0 + 2.0).sin();
            format!(
                "{body}<path d='{}' fill='#A78BFA'/><path d='{}' fill='#FF8AD8'/>",
                star(x, y, 9.5 * a),
                star(x + 10.0, y + 12.0, 5.0 * b)
            )
        }
    }
}

/// More than any style paints around its hotspot, in units: left, top, right, bottom.
const REACH: [f64; 4] = [-36.0, -36.0, 60.0, 72.0];
/// Pixels to a unit: sharp at any size a cursor has.
const SHARPNESS: f64 = 6.0;

/// The pictures of a style, made as they are needed.
pub struct Cursors {
    style: Style,
    color: String,
    label: String,
    pen: Option<Pen>,
    made: HashMap<(Pointer, bool), Made>,
}

struct Made {
    picture: Arc<Bitmap>,
    at: f64,
}

/// A name tag is never longer.
const LONGEST_LABEL: usize = 18;

impl Cursors {
    pub fn new(style: Style, tint: &str, label: &str) -> Self {
        Self {
            style,
            color: css(color(tint)),
            label: label.trim().chars().take(LONGEST_LABEL).collect(),
            pen: None,
            made: HashMap::new(),
        }
    }

    pub fn style(&self) -> Style {
        self.style
    }

    fn tag(&self) -> Option<&'static Tag> {
        match self.style {
            _ if self.label.is_empty() => None,
            Style::Collaborator => Some(&PILL),
            Style::Rounded => Some(&BOX),
            _ => None,
        }
    }

    fn paint(&mut self, shape: Pointer, pressed: bool, time: f64) -> Result<Bitmap> {
        let mut content = draw(self.style, shape, pressed, &self.color, time);
        let mut reach = REACH;
        let mut letters = None;
        if let Some(tag) = self.tag() {
            let pen = self.pen.get_or_insert_with(Pen::new);
            let face = Face::new("Inter", 600);
            let size = (tag.size * SHARPNESS) as f32;
            let buffer = pen.shape(&self.label, &face, size);
            let wide = width(&buffer) / SHARPNESS + tag.padding * 2.0;
            content.push_str(&tag.draw(&self.color, wide));
            reach[2] = reach[2].max(tag.x + wide + 8.0);
            reach[3] = reach[3].max(tag.y + tag.height + 10.0);
            let (up, down) = pen.reach(&face, size);
            letters = Some((buffer, tag, (up - down) / 2.0));
        }
        let [left, top, right, bottom] = reach;
        let (w, h) = (right - left, bottom - top);
        let size = ((w * SHARPNESS) as u32, (h * SHARPNESS) as u32);
        let mut picture = Bitmap::of_svg(&content, [left, top, w, h], size)?;
        if let (Some((buffer, tag, below)), Some(pen)) = (letters, self.pen.as_mut()) {
            let x = (tag.x + tag.padding - left) * SHARPNESS;
            let y = (tag.y + tag.height / 2.0 + 1.0 - top) * SHARPNESS + below;
            pen.ink(&buffer, (x as f32, y as f32), [1.0; 4], &mut picture);
        }
        Ok(picture)
    }

    /// The cursor with its hotspot at `at`, `scale` canvas pixels to a unit.
    pub fn layer(
        &mut self,
        shape: Pointer,
        pressed: bool,
        time: f64,
        at: (f64, f64),
        scale: f64,
        turn: f64,
    ) -> Result<Layer> {
        let pressed = pressed && self.style == Style::Touch;
        let key = (shape, pressed);
        let stale = self
            .made
            .get(&key)
            .is_none_or(|made| self.style.twinkles() && (time - made.at).abs() >= 1.0 / 61.0);
        if stale {
            let picture = Arc::new(self.paint(shape, pressed, time)?);
            self.made.insert(key, Made { picture, at: time });
        }
        let picture = &self.made[&key].picture;
        let anchor = (-REACH[0] * SHARPNESS, -REACH[1] * SHARPNESS);
        Ok(Layer::turned(picture, anchor, at, scale / SHARPNESS, turn).moving())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES: [&str; 10] = [
        "macos-white",
        "windows",
        "touch",
        "wedge",
        "collaborator",
        "rounded",
        "gradient",
        "glitter",
        "glass",
        "sparkle",
    ];

    #[test]
    fn every_style_draws_every_shape_inside_its_picture() {
        for name in STYLES {
            let style = Style::read(name).unwrap();
            let mut cursors = Cursors::new(style, "#1D9BF0", "Someone");
            for shape in [Pointer::Default, Pointer::Pointer, Pointer::Text] {
                let layer = cursors
                    .layer(shape, false, 0.3, (0.0, 0.0), 1.0, 0.0)
                    .unwrap();
                let picture = &layer.picture;
                let alpha =
                    |x: u32, y: u32| picture.pixels[((y * picture.width + x) * 4 + 3) as usize];
                let inked = (0..picture.width * picture.height)
                    .filter(|at| picture.pixels[(at * 4 + 3) as usize] > 0)
                    .count();
                assert!(inked > 500, "{name} {shape:?}: {inked}");
                for x in 0..picture.width {
                    assert_eq!(alpha(x, 0), 0, "{name} {shape:?} is cut off");
                    assert_eq!(
                        alpha(x, picture.height - 1),
                        0,
                        "{name} {shape:?} is cut off"
                    );
                }
                for y in 0..picture.height {
                    assert_eq!(alpha(0, y), 0, "{name} {shape:?} is cut off");
                    assert_eq!(
                        alpha(picture.width - 1, y),
                        0,
                        "{name} {shape:?} is cut off"
                    );
                }
            }
        }
        assert!(Style::read("cursor01").is_none());
    }

    #[test]
    fn noise_is_the_editors() {
        // Worked out by the editor's own code.
        assert!(
            (hash01(0, 1) - EXPECTED[0]).abs() < 1e-12,
            "{}",
            hash01(0, 1)
        );
        assert!(
            (hash01(7, 12) - EXPECTED[1]).abs() < 1e-12,
            "{}",
            hash01(7, 12)
        );
        assert!(
            (hash01(3, 0) - EXPECTED[2]).abs() < 1e-12,
            "{}",
            hash01(3, 0)
        );
    }

    const EXPECTED: [f64; 3] = [0.786233814433217, 0.9216160802170634, 0.659970793640241];

    #[test]
    fn only_what_twinkles_is_drawn_again() {
        let again = |name: &str| {
            let mut cursors = Cursors::new(Style::read(name).unwrap(), "#fff", "");
            let mut at = |time| {
                cursors
                    .layer(Pointer::Default, false, time, (0.0, 0.0), 1.0, 0.0)
                    .unwrap()
                    .picture
            };
            !Arc::ptr_eq(&at(0.0), &at(0.5))
        };
        assert!(again("sparkle") && again("glitter"));
        assert!(!again("windows") && !again("glass"));
    }
}
